import type { EditCapabilities, EditSessionMeta } from '../types';

export interface TabEditEntry {
  editMode: boolean;
  hasEditor: boolean;
  isDirty: boolean;
  canUndo: boolean;
  canRedo: boolean;
  saving: boolean;
  dirtyConfirmOpen: boolean;
  capabilities: EditCapabilities | null;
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
};

let byDocId = $state<Record<string, TabEditEntry>>({});
const draftStore = new Map<string, unknown>();
const controllerStore = new Map<string, TabEditorController>();

export function getTabEdit(docId: string | null | undefined): TabEditEntry {
  if (!docId) return EMPTY_ENTRY;
  return byDocId[docId] ?? EMPTY_ENTRY;
}

export function setTabEditFromSession(session: EditSessionMeta): void {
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
  draftStore.delete(docId);
  controllerStore.delete(docId);
  if (!(docId in byDocId)) return;
  const next = { ...byDocId };
  delete next[docId];
  byDocId = next;
}

export function registerTabEditorController(docId: string, ctrl: TabEditorController): void {
  controllerStore.set(docId, ctrl);
  patchTabEdit(docId, { hasEditor: true });
}

export function unregisterTabEditorController(
  docId: string,
  expectedCtrl?: TabEditorController,
): void {
  const current = controllerStore.get(docId);
  if (expectedCtrl && current && current !== expectedCtrl) {
    return;
  }
  controllerStore.delete(docId);
  if (docId in byDocId) {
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
