import type { EditCapabilities, EditSessionMeta, LineEnding, TextEncoding } from '../types';

export interface TabEditEntry {
  editMode: boolean;
  hasEditor: boolean;
  isDirty: boolean;
  canUndo: boolean;
  canRedo: boolean;
  saving: boolean;
  dirtyConfirmOpen: boolean;
  capabilities: EditCapabilities | null;
  /** The file changed on disk under unsaved text; saving waits until the user picks a side. */
  externalConflict: boolean;
  /** How the unsaved text was opened, kept for when the tab's editor is mounted again. */
  textFormat: { encoding: TextEncoding; lineEnding: LineEnding } | null;
}

export interface TabEditorController {
  undo: () => void;
  redo: () => void;
  save: (options?: {
    exitAfter?: boolean;
    forcePrompt?: boolean;
    directReplace?: boolean;
  }) => Promise<boolean>;
  saveAs: () => Promise<boolean>;
}

const EMPTY_ENTRY: TabEditEntry = {
  editMode: false,
  hasEditor: false,
  isDirty: false,
  canUndo: false,
  canRedo: false,
  saving: false,
  dirtyConfirmOpen: false,
  capabilities: null,
  externalConflict: false,
  textFormat: null,
};

let byDocId = $state<Record<string, TabEditEntry>>({});
// Non-reactive active-session set: Svelte 5 teardown reads pre-transition `$state` via reverted_values.
const activeEditDocs = new Set<string>();
const draftStore = new Map<string, unknown>();
const controllerStore = new Map<string, TabEditorController>();
const fileOps = new Map<string, Promise<unknown>>();

export function isTabActivelyEditing(docId: string | null | undefined): boolean {
  if (!docId) return false;
  return activeEditDocs.has(docId);
}

export function getTabEdit(docId: string | null | undefined): TabEditEntry {
  if (!docId) return EMPTY_ENTRY;
  return byDocId[docId] ?? EMPTY_ENTRY;
}

export function setTabEditFromSession(session: EditSessionMeta): void {
  activeEditDocs.add(session.docId);
  const prev = byDocId[session.docId] ?? EMPTY_ENTRY;
  byDocId = {
    ...byDocId,
    [session.docId]: {
      ...prev,
      editMode: true,
      isDirty: session.dirty,
      canUndo: session.canUndo,
      canRedo: session.canRedo,
      dirtyConfirmOpen: false,
      capabilities: session.capabilities,
    },
  };
}

export function patchTabEdit(docId: string, patch: Partial<TabEditEntry>): void {
  if (!activeEditDocs.has(docId) && patch.editMode !== true) return;
  if (patch.editMode === true) {
    activeEditDocs.add(docId);
  } else if (patch.editMode === false) {
    activeEditDocs.delete(docId);
  }
  const prev = byDocId[docId] ?? EMPTY_ENTRY;
  byDocId = {
    ...byDocId,
    [docId]: {
      ...prev,
      ...patch,
    },
  };
}

export function clearTabEdit(docId: string): void {
  activeEditDocs.delete(docId);
  draftStore.delete(docId);
  controllerStore.delete(docId);
  if (!(docId in byDocId)) return;
  const next = { ...byDocId };
  delete next[docId];
  byDocId = next;
}

export function registerTabEditorController(docId: string, ctrl: TabEditorController): void {
  if (!activeEditDocs.has(docId)) return;
  controllerStore.set(docId, ctrl);
  patchTabEdit(docId, { hasEditor: true });
}

export function unregisterTabEditorController(
  docId: string,
  expectedCtrl?: TabEditorController,
): void {
  const current = controllerStore.get(docId);
  if (expectedCtrl && current !== expectedCtrl) {
    return;
  }
  controllerStore.delete(docId);
  if (activeEditDocs.has(docId) && docId in byDocId) {
    patchTabEdit(docId, { hasEditor: false });
  }
}

export function getTabEditorController(
  docId: string | null | undefined,
): TabEditorController | undefined {
  if (!docId) return undefined;
  return controllerStore.get(docId);
}

export function getDirtyDocIds(): string[] {
  return Object.entries(byDocId)
    .filter(([, entry]) => entry.isDirty)
    .map(([docId]) => docId);
}

export function getDraftSnapshot<T>(docId: string): T | undefined {
  return draftStore.get(docId) as T | undefined;
}

export function setDraftSnapshot<T>(docId: string, value: T): void {
  draftStore.set(docId, value);
}

/** Registers a save or reload so the tab's next editor can wait for it: switching tabs does not stop it. */
export function trackFileOp<T>(docId: string, op: Promise<T>): Promise<T> {
  fileOps.set(docId, op);
  const release = () => {
    if (fileOps.get(docId) === op) fileOps.delete(docId);
  };
  op.then(release, release);
  return op;
}

export async function fileOpsSettled(docId: string): Promise<void> {
  while (fileOps.has(docId)) {
    await fileOps.get(docId)?.catch(() => undefined);
  }
}
