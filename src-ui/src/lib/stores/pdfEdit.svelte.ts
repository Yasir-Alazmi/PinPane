import { open as openFileDialog, save as saveFileDialog } from '@tauri-apps/plugin-dialog';
import type { UiStrings } from '../i18n';
import {
  applyPdfEdits,
  closePdfEdits,
  discardPdfDraft,
  enterEditMode,
  exitEditMode,
  extractPdfPages,
  findPdfDraft,
  pdfToWord,
  restorePdfDraft,
  savePdfEdits,
  setEditDirty,
  stagePdfInsert,
} from '../ipc';
import { PDF_TOOLS } from '../pdfCommands';
import type { DocumentMeta, PdfEditOp, PdfField, PdfRgb, ShownPdf } from '../types';
import { patchTabEdit, registerTabEditorController, setTabEditFromSession } from './editState.svelte';

export type PdfTool =
  | 'select'
  | 'content'
  | 'form'
  | 'highlight'
  | 'underline'
  | 'strikeOut'
  | 'draw'
  | 'textBox'
  | 'note'
  | 'erase'
  | 'redact';

export class PdfEditSession {
  /** Every change since the file was opened for editing; the add-on applies the whole list each time. */
  ops = $state.raw<PdfEditOp[]>([]);
  undone = $state.raw<PdfEditOp[]>([]);
  /** Changes on their way: drawn over the page until its new picture is there. */
  pending = $state.raw<PdfEditOp[]>([]);
  tool = $state<PdfTool>('select');
  highlightColor = $state.raw<PdfRgb>([1, 0.85, 0.1]);
  inkColor = $state.raw<PdfRgb>([0.86, 0.15, 0.15]);
  busy = $state(false);
  saving = $state(false);
  /** Open "where to save" question, and whether to leave editing after it. */
  saveQuestion = $state.raw<{ exitAfter: boolean; redacted?: boolean } | null>(null);
  readOnly = $state(false);
  /** What the installed add-on can do. */
  readonly capabilities: string[];
  /** The form fields of the shown file. */
  fields = $state.raw<PdfField[]>([]);
  /** The form works out some fields in a way that is not done here. */
  hasFormPrograms = $state(false);
  /** The shown page has no text the marking tools could use. */
  withoutText = $state(false);
  /** Fonts the user was already told about. */
  standInFonts: string[] = [];
  /** The last list of changes could not be kept for after a crash. */
  draftFailed = false;

  constructor(readOnly: boolean, capabilities: string[]) {
    this.readOnly = readOnly;
    this.capabilities = capabilities;
  }

  takeForm(shown: ShownPdf) {
    this.fields = shown.fields;
    this.hasFormPrograms = shown.hasFormPrograms;
  }
}

/** The commands of a list that the installed add-on knows. */
export function offered<T extends { needs?: string }>(session: PdfEditSession, commands: T[]): T[] {
  return commands.filter(({ needs }) => !needs || session.capabilities.includes(needs));
}

/** How the chosen tool is used. */
export function pdfEditHint(session: PdfEditSession, { pdfEdit }: UiStrings): string {
  const { tool } = session;
  if (session.withoutText && (tool === 'highlight' || tool === 'underline' || tool === 'strikeOut')) {
    return pdfEdit.noText;
  }
  return tool === 'form' && session.hasFormPrograms ? pdfEdit.formPrograms : pdfEdit.hints[tool];
}

export function pdfEditTools(session: PdfEditSession) {
  return offered(session, PDF_TOOLS).filter(({ id }) => id !== 'form' || session.fields.length > 0);
}

/** What the app does for an edited tab, also while another tab is shown. */
export interface PdfEditHost {
  strings: () => UiStrings;
  asksWhereToSave: () => boolean;
  capabilities: () => string[];
  onShown: (meta: DocumentMeta) => void;
  onExit: (docId: string) => Promise<void>;
  /** The changes went to another file: show that one. */
  onCopySaved: (path: string) => Promise<void>;
  toast: (message: string, tone: 'info' | 'error', ms?: number) => void;
}

const sessions = $state<Record<string, PdfEditSession>>({});
/** Goes up when a page's picture changes. Kept after editing ends so an address is never reused. */
const revisions = $state<Record<string, Record<number, number>>>({});
/** Changes the shown file already has. */
const applied = new WeakSet<PdfEditOp>();
/** `null`: changes came back after a crash, and which of them the file already has is not known. */
const savedOps = new Map<string, PdfEditOp[] | null>();
const queues = new Map<string, Promise<unknown>>();

export type PdfDraftState = 'fits' | 'fileChanged';
export type PdfDraftAnswer = 'restore' | 'discard' | 'later';
/** Open questions about changes a crash left unsaved. */
const draftQuestions = $state<
  Record<string, { draft: PdfDraftState; answer: (answer: PdfDraftAnswer) => void }>
>({});

export function getPdfDraftQuestion(docId: string) {
  return draftQuestions[docId];
}

async function askAboutDraft(docId: string, draft: PdfDraftState): Promise<PdfDraftAnswer> {
  const answer = await new Promise<PdfDraftAnswer>((resolve) => {
    draftQuestions[docId] = { draft, answer: resolve };
  });
  delete draftQuestions[docId];
  return answer;
}

export function getPdfEdit(docId: string): PdfEditSession | undefined {
  return sessions[docId];
}

export function pdfPageRevision(docId: string, page: number): number {
  return revisions[docId]?.[page] ?? 0;
}

/** Steps of one document run one after the other. */
function inTurn<T>(docId: string, step: () => Promise<T>): Promise<T> {
  const turn = (queues.get(docId) ?? Promise.resolve()).then(step, step);
  queues.set(docId, turn);
  return turn;
}

export function pdfEditErrorText(err: unknown, strings: UiStrings): string {
  const text = String(err);
  if (text.includes('PDF_PROTECTED')) return strings.pdfEdit.protectedFile;
  if (text.includes('PDF_SIGNED')) return strings.pdfEdit.signedFile;
  for (const [code, reason] of Object.entries(strings.pdfEdit.refused)) {
    if (text.includes(code)) return reason;
  }
  if (text.includes('PACK_STOPPED')) return strings.packStoppedNotice;
  return text;
}

function redacts(ops?: PdfEditOp[] | null): boolean {
  return (ops ?? []).some(({ op }) => op === 'redact');
}

function sameOps(a: PdfEditOp[], b: PdfEditOp[]): boolean {
  return a.length === b.length && a.every((op, i) => op === b[i]);
}

function isUnsaved(docId: string, ops: PdfEditOp[]): boolean {
  const saved = savedOps.get(docId);
  return saved === null || !sameOps(ops, saved ?? []);
}

function touchPages(docId: string, changed: PdfEditOp[], pageCount: number) {
  const next = { ...revisions[docId] };
  const pages = new Set<number>();
  for (const op of changed) {
    if (op.op === 'setField') {
      // Other fields may be worked out from this one.
      for (const { boxes } of sessions[docId]?.fields ?? []) for (const box of boxes) pages.add(box.page);
      pages.add(op.page);
      // A redacted form field also goes from its other pages.
    } else if ('page' in op && op.op !== 'redact') pages.add(op.page);
    else for (let i = 0; i < pageCount; i++) pages.add(i);
  }
  for (const page of pages) next[page] = (next[page] ?? 0) + 1;
  revisions[docId] = next;
}

function reportState(docId: string) {
  const s = sessions[docId];
  if (!s) return;
  const isDirty = isUnsaved(docId, s.ops);
  const canUndo = s.ops.length > 0;
  const canRedo = s.undone.length > 0;
  patchTabEdit(docId, { isDirty, canUndo, canRedo, saving: s.saving });
  void setEditDirty(docId, isDirty, canUndo, canRedo).catch(() => undefined);
}

/** Said once, not after every change. */
function warnAboutDraft(docId: string, host: PdfEditHost, failed: boolean) {
  const s = sessions[docId];
  if (!s) return;
  if (failed && !s.draftFailed) host.toast(host.strings().draftWriteFailedToast, 'error');
  s.draftFailed = failed;
}

/** Show the document with another list of changes. `next` returns null when there is nothing to do. */
function change(
  docId: string,
  host: PdfEditHost,
  next: (s: PdfEditSession) => { ops: PdfEditOp[]; undone: PdfEditOp[]; changed: PdfEditOp[] } | null,
  pending?: PdfEditOp,
): Promise<boolean> {
  const session = sessions[docId];
  if (session && pending) session.pending = [...session.pending, pending];
  return inTurn(docId, async () => {
    const s = sessions[docId];
    const step = s && next(s);
    if (!s || !step) return false;
    s.busy = true;
    try {
      const meta = await applyPdfEdits(docId, step.ops, isUnsaved(docId, step.ops));
      s.ops = step.ops;
      s.undone = step.undone;
      for (const op of s.ops) applied.add(op);
      touchPages(docId, step.changed, meta.pageCount);
      s.takeForm(meta);
      host.onShown(meta);
      reportState(docId);
      warnAboutDraft(docId, host, meta.draftFailed);
      const fonts = meta.standInFonts.filter((font) => !s.standInFonts.includes(font));
      s.standInFonts = meta.standInFonts;
      if (fonts.length > 0) host.toast(host.strings().pdfEdit.standInFont(fonts), 'info');
      if (meta.redactedTextElsewhere && step.changed.some((op) => op.op === 'redact' && s.ops.includes(op))) {
        host.toast(host.strings().pdfEdit.redactedElsewhere, 'info');
      }
      return true;
    } catch (err) {
      if (pending) s.pending = s.pending.filter((op) => op !== pending);
      host.toast(pdfEditErrorText(err, host.strings()), 'error');
      return false;
    } finally {
      s.busy = false;
    }
  });
}

export function addPdfEdit(docId: string, host: PdfEditHost, op: PdfEditOp): Promise<boolean> {
  return change(
    docId,
    host,
    (s) => ({ ops: [...s.ops, op], undone: [], changed: [op] }),
    'page' in op ? op : undefined,
  );
}

/** Ask for PDFs and add their pages before page `at`. True when any were added. */
export async function insertPdfFiles(docId: string, host: PdfEditHost, at: number): Promise<boolean> {
  const picked = await openFileDialog({
    multiple: true,
    filters: [{ name: 'PDF', extensions: ['pdf'] }],
  });
  let added = false;
  // The last one first, each at the same place, so they end up in the order chosen.
  for (const path of [...(picked ?? [])].reverse()) {
    const title = (path.split(/[\\/]/).pop() ?? path).replace(/\.pdf$/i, '');
    try {
      const source = await stagePdfInsert(docId, path);
      added = (await addPdfEdit(docId, host, { op: 'insertFile', source, title, at })) || added;
    } catch (err) {
      host.toast(pdfEditErrorText(err, host.strings()), 'error');
    }
  }
  return added;
}

/** Ask where, and write pages to new files. True when they were written. */
export async function writePdfParts(
  docId: string,
  host: PdfEditHost,
  parts: number[][],
  suggested: string,
): Promise<boolean> {
  const target =
    parts.length === 1
      ? await saveFileDialog({
          defaultPath: suggested,
          filters: [{ name: 'PDF', extensions: ['pdf'] }],
        })
      : await openFileDialog({ directory: true });
  if (!target) return false;
  return inTurn(docId, async () => {
    try {
      const files = await extractPdfPages(docId, parts, target);
      host.toast(host.strings().pdfPages.made(files.length), 'info');
      return true;
    } catch (err) {
      host.toast(pdfEditErrorText(err, host.strings()), 'error');
      return false;
    }
  });
}

/** Ask where, and write what is shown as a Word document. */
export async function writePdfAsWord(docId: string, host: PdfEditHost, suggested: string) {
  const target = await saveFileDialog({
    defaultPath: suggested,
    filters: [{ name: 'Word', extensions: ['docx'] }],
  });
  const s = sessions[docId];
  if (!target || !s) return;
  await inTurn(docId, async () => {
    s.busy = true;
    try {
      const { nameless, redrawn } = await pdfToWord(docId, target);
      const t = host.strings();
      // One notice shows at a time, so both are said in one.
      const notes = [
        nameless ? t.lettersMissing(nameless) : t.pdfEdit.wordMade,
        redrawn ? t.digitsCorrected(redrawn) : '',
      ];
      host.toast(notes.filter(Boolean).join(' '), nameless ? 'error' : 'info', redrawn ? 8000 : undefined);
    } catch (err) {
      host.toast(pdfEditErrorText(err, host.strings()), 'error');
    } finally {
      s.busy = false;
    }
  });
}

/** A page's new picture is on screen: its changes no longer need drawing over it. */
export function settlePending(docId: string, page: number) {
  const s = sessions[docId];
  if (!s || s.pending.length === 0) return;
  const left = s.pending.filter((op) => !('page' in op) || op.page !== page || !applied.has(op));
  if (left.length !== s.pending.length) s.pending = left;
}

function undo(docId: string, host: PdfEditHost) {
  void change(docId, host, (s) => {
    const last = s.ops.at(-1);
    return last ? { ops: s.ops.slice(0, -1), undone: [...s.undone, last], changed: [last] } : null;
  });
}

function redo(docId: string, host: PdfEditHost) {
  void change(docId, host, (s) => {
    const last = s.undone.at(-1);
    return last ? { ops: [...s.ops, last], undone: s.undone.slice(0, -1), changed: [last] } : null;
  });
}

/** Write what is shown to the file, or to a copy the user names. True when nothing is left unsaved. */
export function writePdf(
  docId: string,
  host: PdfEditHost,
  options: { copy?: string; force?: boolean; exitAfter?: boolean } = {},
): Promise<boolean> {
  let target: string | null = null;
  return inTurn(docId, async () => {
    const s = sessions[docId];
    if (!s) return false;
    const strings = host.strings();
    s.saving = true;
    reportState(docId);
    try {
      if (options.copy) {
        target = await saveFileDialog({
          defaultPath: options.copy,
          filters: [{ name: 'PDF', extensions: ['pdf'] }],
        });
        if (!target) return false;
      }
      const result = await savePdfEdits(docId, target, Boolean(options.force));
      if (result.status === 'saved') {
        savedOps.set(docId, s.ops);
        s.saveQuestion = null;
        patchTabEdit(docId, { externalConflict: false });
        host.toast(target ? strings.exportedToast : strings.savedToast, 'info');
      } else if (result.status === 'readOnly') {
        s.readOnly = true;
        s.saveQuestion ??= { exitAfter: Boolean(options.exitAfter) };
      } else if (result.status === 'externalConflict') {
        s.saveQuestion = null;
        patchTabEdit(docId, { externalConflict: true });
      } else {
        host.toast(strings.fileLockedNotice, 'error');
      }
      return result.status === 'saved';
    } catch (err) {
      host.toast(String(err), 'error');
      return false;
    } finally {
      s.saving = false;
      reportState(docId);
    }
  }).then(async (saved) => {
    const copy = target !== options.copy ? target : null;
    if (saved && (options.exitAfter || copy)) await host.onExit(docId);
    if (saved && copy) await host.onCopySaved(copy);
    return saved;
  });
}

export async function openPdfEdit(meta: DocumentMeta, host: PdfEditHost): Promise<void> {
  const docId = meta.id;
  if (draftQuestions[docId]) return;
  const session = await enterEditMode(docId);
  let shown: ShownPdf;
  let ops: PdfEditOp[] = [];
  try {
    const draft = await findPdfDraft(docId);
    const answer = draft && (await askAboutDraft(docId, draft));
    if (answer === 'later') {
      await exitEditMode(docId, true);
      return;
    }
    if (answer === 'restore') ops = await restorePdfDraft(docId);
    else if (answer === 'discard') await discardPdfDraft(docId);
    // Also an empty list: the add-on says here whether this file can be edited at all.
    shown = await applyPdfEdits(docId, ops, ops.length > 0);
    host.onShown(shown);
    // Kept anew by now, unless that failed: then the old one is all there is.
    if (ops.length > 0 && !shown.draftFailed) await discardPdfDraft(docId).catch(() => undefined);
  } catch (err) {
    await closePdfEdits(docId).catch(() => undefined);
    await exitEditMode(docId, true).catch(() => undefined);
    throw err;
  }
  if (ops.length > 0) savedOps.set(docId, null);
  else savedOps.delete(docId);
  const s = new PdfEditSession(!session.capabilities.canSaveInPlace, host.capabilities());
  s.takeForm(shown);
  if (pdfEditTools(s).some(({ id }) => id === 'form')) s.tool = 'form';
  s.ops = ops;
  for (const op of ops) applied.add(op);
  s.standInFonts = shown.standInFonts;
  sessions[docId] = s;
  setTabEditFromSession(session);
  if (ops.length > 0) {
    touchPages(docId, [{ op: 'deletePages', pages: [] }], shown.pageCount);
    reportState(docId);
    warnAboutDraft(docId, host, shown.draftFailed);
  }
  registerTabEditorController(docId, {
    undo: () => undo(docId, host),
    redo: () => redo(docId, host),
    save: async (options) => {
      const s = sessions[docId];
      if (!s) return false;
      const exitAfter = Boolean(options?.exitAfter);
      const ask = options?.forcePrompt || host.asksWhereToSave() || s.readOnly;
      // Nothing brings redacted text back once the file is replaced, so that is always asked.
      const redacted = redacts(s.ops) && !redacts(savedOps.get(docId));
      if (redacted || (ask && !options?.directReplace)) {
        s.saveQuestion = { exitAfter, redacted };
        return false;
      }
      return writePdf(docId, host, { exitAfter });
    },
    saveAs: () => writePdf(docId, host, { copy: meta.path }),
  });
}

/** Leave editing and show the file itself again. */
export async function closePdfEdit(docId: string, host: PdfEditHost): Promise<void> {
  const s = sessions[docId];
  if (!s) return;
  await inTurn(docId, async () => {
    const shown = await closePdfEdits(docId);
    touchPages(docId, [{ op: 'deletePages', pages: [] }], shown.pageCount);
    host.onShown(shown);
  }).catch((err) => host.toast(String(err), 'error'));
  forgetPdfEdit(docId);
}

export function forgetPdfEdit(docId: string) {
  draftQuestions[docId]?.answer('later');
  delete sessions[docId];
  savedOps.delete(docId);
  queues.delete(docId);
}
