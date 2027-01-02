import { getVersion } from '@tauri-apps/api/app';
import { invoke } from '@tauri-apps/api/core';
import type {
  DocumentMeta,
  EditCapabilities,
  EditFileStatus,
  EditSessionMeta,
  LineEnding,
  OverlayState,
  PackStatusInfo,
  PdfDocumentDiffSummary,
  PdfEditOp,
  PdfPageContent,
  PdfPageAnnotationInspection,
  PdfPageDiffResult,
  PdfPageTextInspection,
  SavePdfResult,
  ShownPdf,
  PinPaneSettings,
  SaveAsTextResult,
  SavedSessionState,
  SaveTextResult,
  SheetWindow,
  TextEditPayload,
  TextEncoding,
  UpdateCheckResult,
  WindowPreset,
  WindowStateInfo,
} from './types';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export function isWindowsWebView(): boolean {
  return typeof navigator !== 'undefined' && navigator.userAgent.toLowerCase().includes('windows');
}

/**
 * Resolve custom protocol URL consistently across Windows WebView2 (`http://pinpane.localhost/...`)
 * and macOS/Linux (`pinpane://localhost/...`).
 */
export function buildFrameUrl(
  docId: string,
  pageIndex: number,
  widthPx: number,
  generation: number,
  rotationDeg = 0,
): string {
  const rot = ((rotationDeg % 360) + 360) % 360;
  const clampedWidth = Math.max(120, Math.min(3840, Math.round(widthPx)));
  const path = `frame/${encodeURIComponent(docId)}/${pageIndex}/${clampedWidth}?gen=${generation}&rot=${rot}`;
  return isWindowsWebView() ? `http://pinpane.localhost/${path}` : `pinpane://localhost/${path}`;
}

/** The quick wheel exists on Windows only. */
export function quickPreviewUrl(sessionId: number): string {
  return `http://pinpane.localhost/quick/${sessionId}`;
}

/** The file with the licences of PinPane and everything built into it. */
export async function licensesPath(): Promise<string> {
  return invoke<string>('licenses_path');
}

/** Bytes in memory right now. */
export interface MemoryNow {
  app: number;
  display: number;
  addons: number;
}

/** `null` where the system does not let the program count it. */
export async function memoryNow(): Promise<MemoryNow | null> {
  return invoke<MemoryNow | null>('memory_now');
}

export async function takePendingSettingsTab(): Promise<string | null> {
  return invoke<string | null>('take_pending_settings_tab');
}

export async function openDocument(
  path: string,
  password?: string | null,
): Promise<DocumentMeta> {
  return invoke<DocumentMeta>('open_document', { path, password: password ?? null });
}

export async function closeDocument(docId: string): Promise<void> {
  return invoke<void>('close_document', { docId });
}

export async function readSheetWindow(
  docId: string,
  sheetName: string | null,
  startRow: number,
  limit: number,
): Promise<SheetWindow> {
  return invoke<SheetWindow>('read_sheet_window', {
    docId,
    sheetName,
    startRow,
    limit,
  });
}

export async function readMarkdownText(docId: string): Promise<string> {
  return invoke<string>('read_markdown_text', { docId });
}

export async function searchPdfPage(
  docId: string,
  pageIndex: number,
  query: string,
): Promise<boolean> {
  return invoke<boolean>('search_pdf_page', { docId, pageIndex, query });
}

export async function searchDocumentPages(docId: string, query: string): Promise<number[]> {
  return invoke<number[]>('search_document_pages', { docId, query });
}

export async function exportSheetMarkdown(
  docId: string,
  sheetName: string | null,
  startRow: number,
  limit: number,
): Promise<string> {
  return invoke<string>('export_sheet_markdown', { docId, sheetName, startRow, limit });
}

export async function getOverlayState(): Promise<OverlayState> {
  return invoke<OverlayState>('get_overlay_state');
}

export async function setAlwaysOnTop(enabled: boolean): Promise<OverlayState> {
  return invoke<OverlayState>('set_always_on_top', { enabled });
}

export async function setNoActivate(enabled: boolean): Promise<OverlayState> {
  return invoke<OverlayState>('set_no_activate', { enabled });
}

export async function setGhostMode(enabled: boolean): Promise<OverlayState> {
  return invoke<OverlayState>('set_ghost_mode', { enabled });
}

export async function setOpacity(opacity: number): Promise<OverlayState> {
  return invoke<OverlayState>('set_opacity', { opacity });
}

export async function setSearchFocusOverride(active: boolean): Promise<OverlayState> {
  return invoke<OverlayState>('set_search_focus_override', { active });
}

export async function setSettingsFocusOverride(active: boolean): Promise<OverlayState> {
  return invoke<OverlayState>('set_settings_focus_override', { active });
}

export async function getSavedSession(): Promise<SavedSessionState> {
  return invoke<SavedSessionState>('get_saved_session');
}

export async function saveSessionState(session: SavedSessionState): Promise<void> {
  return invoke<void>('save_session_state', { session });
}

export async function clearSavedSession(): Promise<void> {
  return invoke<void>('clear_saved_session');
}

export async function getSettings(): Promise<PinPaneSettings> {
  return invoke<PinPaneSettings>('get_settings');
}

export async function updateSettings(settings: PinPaneSettings): Promise<PinPaneSettings> {
  return invoke<PinPaneSettings>('update_settings', { settings });
}

export async function resetSettings(): Promise<PinPaneSettings> {
  return invoke<PinPaneSettings>('reset_settings');
}

export async function clearOfficeCache(): Promise<number> {
  const result = await invoke<number | { freedBytes?: number; freedMb?: number }>('clear_office_cache');
  if (typeof result === 'number') {
    return result;
  }
  if (result && typeof result === 'object') {
    if (typeof result.freedBytes === 'number') return result.freedBytes;
    if (typeof result.freedMb === 'number') return result.freedMb * 1024 * 1024;
  }
  return 0;
}

export async function listPacks(): Promise<PackStatusInfo[]> {
  return invoke<PackStatusInfo[]>('list_packs');
}

export async function refreshPackCatalog(): Promise<PackStatusInfo[]> {
  return invoke<PackStatusInfo[]>('refresh_pack_catalog');
}

/** Checked pictures for an add-on's page, one per step; empty when the catalog has none. */
export async function packGuideImages(packId: string, locale: string): Promise<string[]> {
  return invoke<string[]>('pack_guide_images', { packId, locale });
}

export async function packSamplePath(packId: string, locale: string): Promise<string> {
  return invoke<string>('pack_sample_path', { packId, locale });
}

export async function installPack(packId: string): Promise<PackStatusInfo> {
  return invoke<PackStatusInfo>('install_pack', { packId });
}

export async function uninstallPack(packId: string): Promise<PackStatusInfo> {
  return invoke<PackStatusInfo>('uninstall_pack', { packId });
}

export async function setPackEnabled(packId: string, enabled: boolean): Promise<PackStatusInfo> {
  return invoke<PackStatusInfo>('set_pack_enabled', { packId, enabled });
}

export async function stopPackRuntime(packId: string): Promise<PackStatusInfo> {
  return invoke<PackStatusInfo>('stop_pack_runtime', { packId });
}

export async function getWindowState(): Promise<WindowStateInfo> {
  return invoke<WindowStateInfo>('get_window_state');
}

export async function applyWindowPreset(preset: WindowPreset): Promise<WindowStateInfo> {
  return invoke<WindowStateInfo>('apply_window_preset', { preset });
}

export async function windowMinimize(): Promise<void> {
  return invoke<void>('window_minimize');
}

export async function windowToggleMaximize(): Promise<WindowStateInfo | void> {
  return invoke<WindowStateInfo | void>('window_toggle_maximize');
}

export async function windowToggleFullscreen(): Promise<WindowStateInfo | void> {
  return invoke<WindowStateInfo | void>('window_toggle_fullscreen');
}

export async function windowClose(): Promise<void> {
  return invoke<void>('window_close');
}

export async function forceWindowClose(): Promise<void> {
  return invoke<void>('force_window_close');
}

export async function probeEditCapabilities(docId: string): Promise<EditCapabilities> {
  return invoke<EditCapabilities>('probe_edit_capabilities', { docId });
}

export async function enterEditMode(docId: string): Promise<EditSessionMeta> {
  return invoke<EditSessionMeta>('enter_edit_mode', { docId });
}

export async function exitEditMode(docId: string, discardChanges = false): Promise<void> {
  return invoke<void>('exit_edit_mode', { docId, discardChanges });
}

export async function setEditDirty(
  docId: string,
  dirty: boolean,
  canUndo = false,
  canRedo = false,
): Promise<EditSessionMeta> {
  return invoke<EditSessionMeta>('set_edit_dirty', { docId, dirty, canUndo, canRedo });
}

export async function syncEditFocusOverride(active: boolean): Promise<OverlayState> {
  return invoke<OverlayState>('sync_edit_focus_override', { active });
}

export async function listDirtyDocIds(): Promise<string[]> {
  return invoke<string[]>('list_dirty_doc_ids');
}

export async function readTextDocumentForEdit(
  docId: string,
  encodingOverride?: TextEncoding | null,
): Promise<TextEditPayload> {
  return invoke<TextEditPayload>('read_text_document_for_edit', {
    docId,
    encodingOverride: encodingOverride ?? null,
  });
}

export async function writeTextRecoveryDraft(
  docId: string,
  content: string,
  conflictsWithDisk: boolean,
): Promise<void> {
  return invoke<void>('write_text_recovery_draft', { docId, content, conflictsWithDisk });
}

export async function clearTextRecoveryDraft(docId: string): Promise<void> {
  return invoke<void>('clear_text_recovery_draft', { docId });
}

export async function saveTextDocument(
  docId: string,
  content: string,
  forceOverwrite = false,
  lineEnding?: LineEnding | null,
  encoding?: TextEncoding | null,
): Promise<SaveTextResult> {
  return invoke<SaveTextResult>('save_text_document', {
    docId,
    content,
    forceOverwrite,
    lineEnding: lineEnding ?? null,
    encoding: encoding ?? null,
  });
}

export async function saveTextDocumentAs(
  docId: string,
  targetPath: string,
  content: string,
  rebindTab: boolean,
  lineEnding?: LineEnding | null,
  encoding?: TextEncoding | null,
): Promise<SaveAsTextResult> {
  return invoke<SaveAsTextResult>('save_text_document_as', {
    docId,
    targetPath,
    content,
    rebindTab,
    lineEnding: lineEnding ?? null,
    encoding: encoding ?? null,
  });
}

export async function reloadTextDocument(
  docId: string,
  encodingOverride?: TextEncoding | null,
): Promise<TextEditPayload> {
  return invoke<TextEditPayload>('reload_text_document', {
    docId,
    encodingOverride: encodingOverride ?? null,
  });
}

export async function checkEditFileStatus(docId: string): Promise<EditFileStatus> {
  return invoke<EditFileStatus>('check_edit_file_status', { docId });
}

/** Show the PDF with all of `ops` applied to the file as it was opened. `unsaved` ones are kept for after a crash. */
export async function applyPdfEdits(
  docId: string,
  ops: PdfEditOp[],
  unsaved: boolean,
): Promise<ShownPdf> {
  return invoke('apply_pdf_edits', { docId, ops, unsaved });
}

/** Changes that were not saved when PinPane stopped. */
export async function findPdfDraft(docId: string): Promise<'fits' | 'fileChanged' | null> {
  return invoke('find_pdf_draft', { docId });
}

/** The changes of the draft. It stays until it is discarded. */
export async function restorePdfDraft(docId: string): Promise<PdfEditOp[]> {
  return invoke<PdfEditOp[]>('restore_pdf_draft', { docId });
}

export async function discardPdfDraft(docId: string): Promise<void> {
  return invoke<void>('discard_pdf_draft', { docId });
}

export async function pdfPageContent(docId: string, pageIndex: number): Promise<PdfPageContent> {
  return invoke<PdfPageContent>('pdf_page_content', { docId, pageIndex });
}

export async function savePdfEdits(
  docId: string,
  copyTo: string | null,
  forceOverwrite: boolean,
): Promise<SavePdfResult> {
  return invoke<SavePdfResult>('save_pdf_edits', { docId, copyTo, forceOverwrite });
}

/** A private copy of a PDF whose pages are being added. */
export async function stagePdfInsert(docId: string, path: string): Promise<string> {
  return invoke<string>('stage_pdf_insert', { docId, path });
}

/** Write pages to new files: one part to the file `target`, several into the folder `target`. */
export async function extractPdfPages(
  docId: string,
  parts: number[][],
  target: string,
): Promise<string[]> {
  return invoke<string[]>('extract_pdf_pages', { docId, parts, target });
}

/**
 * Write the PDF, as shown now, to `target` as a Word document. Gives how many letters the PDF
 * draws without saying which they are: U+FFFD stands in their place.
 */
export async function pdfToWord(docId: string, target: string): Promise<number> {
  return invoke<number>('pdf_to_word', { docId, target });
}

export async function closePdfEdits(docId: string): Promise<DocumentMeta> {
  return invoke<DocumentMeta>('close_pdf_edits', { docId });
}

export async function inspectPdfPageText(
  docId: string,
  pageIndex: number,
): Promise<PdfPageTextInspection> {
  return invoke<PdfPageTextInspection>('inspect_pdf_page_text', {
    docId,
    pageIndex,
  });
}

export async function inspectPdfPageAnnotations(
  docId: string,
  pageIndex: number,
): Promise<PdfPageAnnotationInspection> {
  return invoke<PdfPageAnnotationInspection>('inspect_pdf_page_annotations', {
    docId,
    pageIndex,
  });
}

export async function comparePdfDocumentsSummary(
  leftDocId: string,
  rightDocId: string,
): Promise<PdfDocumentDiffSummary> {
  return invoke<PdfDocumentDiffSummary>('compare_pdf_documents_summary', {
    leftDocId,
    rightDocId,
  });
}

export async function renderPdfPageDiff(
  leftDocId: string,
  rightDocId: string,
  pageIndex: number,
  targetWidthPx = 1100,
): Promise<PdfPageDiffResult> {
  return invoke<PdfPageDiffResult>('render_pdf_page_diff', {
    leftDocId,
    rightDocId,
    pageIndex,
    targetWidthPx,
  });
}

export async function takePendingOpenPaths(): Promise<string[]> {
  return invoke<string[]>('take_pending_open_paths');
}

export async function getAppVersion(): Promise<string> {
  try {
    return await getVersion();
  } catch {
    return '0.1.0';
  }
}

export async function checkForUpdate(): Promise<UpdateCheckResult> {
  return invoke<UpdateCheckResult>('check_for_update');
}

export async function installUpdate(): Promise<void> {
  return invoke<void>('install_update');
}

export async function benchmarkBinaryProtocol(): Promise<ArrayBuffer> {
  return invoke<ArrayBuffer>('benchmark_binary_frame');
}
