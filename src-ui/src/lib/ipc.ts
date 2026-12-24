import { getVersion } from '@tauri-apps/api/app';
import { invoke } from '@tauri-apps/api/core';
import type {
  DocumentMeta,
  EditCapabilities,
  EditFileStatus,
  EditSessionMeta,
  LineEnding,
  OcrCapabilities,
  OverlayState,
  PackStatusInfo,
  PdfAnnotation,
  PdfAnnotRemoval,
  PdfCompressCommandResult,
  PdfCompressPreset,
  PdfDocumentDiffSummary,
  PdfExportImagesResult,
  PdfExtractResult,
  PdfFormFieldInfo,
  PdfFormFieldUpdate,
  PdfHeaderFooterSpec,
  PdfPageAnnotationInspection,
  PdfPageDiffResult,
  PdfPageOp,
  PdfPageTextInspection,
  PdfSearchableOcrLine,
  PdfSplitResult,
  PdfTextMatchHit,
  PdfTextReplacement,
  PdfWatermarkSpec,
  PinPaneSettings,
  SaveAsPdfResult,
  SaveAsTextResult,
  SavedSessionState,
  SavePdfResult,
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

function isWindowsWebView(): boolean {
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
  hideAnnots = false,
): string {
  const rot = ((rotationDeg % 360) + 360) % 360;
  const clampedWidth = Math.max(120, Math.min(3840, Math.round(widthPx)));
  const extra = hideAnnots ? '&hideAnnots=1' : '';
  const path = `frame/${encodeURIComponent(docId)}/${pageIndex}/${clampedWidth}?gen=${generation}&rot=${rot}${extra}`;
  return isWindowsWebView() ? `http://pinpane.localhost/${path}` : `pinpane://localhost/${path}`;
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

export async function getOcrCapabilities(): Promise<OcrCapabilities> {
  return invoke<OcrCapabilities>('get_ocr_capabilities');
}

export async function ocrPdfPage(
  docId: string,
  pageIndex: number,
  languageTag?: string | null,
): Promise<PdfPageTextInspection> {
  return invoke<PdfPageTextInspection>('ocr_pdf_page', {
    docId,
    pageIndex,
    languageTag: languageTag ?? null,
  });
}

export async function inspectPdfForms(docId: string): Promise<PdfFormFieldInfo[]> {
  return invoke<PdfFormFieldInfo[]>('inspect_pdf_forms', { docId });
}

export async function findPdfTextOccurrences(
  docId: string,
  query: string,
  caseSensitive = false,
  wholeWord = false,
): Promise<PdfTextMatchHit[]> {
  return invoke<PdfTextMatchHit[]>('find_pdf_text_occurrences', {
    docId,
    query,
    caseSensitive,
    wholeWord,
  });
}

export async function savePdfEdits(
  docId: string,
  pageOps: PdfPageOp[],
  annotations: PdfAnnotation[],
  forceOverwrite = false,
  textReplacements: PdfTextReplacement[] = [],
  ocrTextLayers: PdfSearchableOcrLine[] = [],
  removeAnnotIndices: PdfAnnotRemoval[] = [],
  formFieldUpdates: PdfFormFieldUpdate[] = [],
  flattenForms = false,
  watermark: PdfWatermarkSpec | null = null,
  headerFooter: PdfHeaderFooterSpec | null = null,
): Promise<SavePdfResult> {
  return invoke<SavePdfResult>('save_pdf_edits', {
    docId,
    pageOps,
    annotations,
    removeAnnotIndices,
    textReplacements,
    ocrTextLayers,
    formFieldUpdates,
    flattenForms,
    watermark,
    headerFooter,
    forceOverwrite,
  });
}

export async function savePdfEditsAs(
  docId: string,
  targetPath: string,
  pageOps: PdfPageOp[],
  annotations: PdfAnnotation[],
  rebindTab = true,
  textReplacements: PdfTextReplacement[] = [],
  ocrTextLayers: PdfSearchableOcrLine[] = [],
  removeAnnotIndices: PdfAnnotRemoval[] = [],
  formFieldUpdates: PdfFormFieldUpdate[] = [],
  flattenForms = false,
  watermark: PdfWatermarkSpec | null = null,
  headerFooter: PdfHeaderFooterSpec | null = null,
): Promise<SaveAsPdfResult> {
  return invoke<SaveAsPdfResult>('save_pdf_edits_as', {
    docId,
    targetPath,
    pageOps,
    annotations,
    removeAnnotIndices,
    textReplacements,
    ocrTextLayers,
    formFieldUpdates,
    flattenForms,
    watermark,
    headerFooter,
    rebindTab,
  });
}

export async function extractPdfPages(
  docId: string,
  targetPath: string,
  pageIndices: number[],
): Promise<PdfExtractResult> {
  return invoke<PdfExtractResult>('extract_pdf_pages', {
    docId,
    targetPath,
    pageIndices,
  });
}

export async function splitPdfPages(
  docId: string,
  outputDir: string,
  baseName: string,
  ranges: number[][],
): Promise<PdfSplitResult> {
  return invoke<PdfSplitResult>('split_pdf_pages', {
    docId,
    outputDir,
    baseName,
    ranges,
  });
}

export async function exportPdfPagesAsImages(
  docId: string,
  outputDir: string,
  baseName: string,
  pageIndices: number[],
  format: 'png' | 'jpeg',
  dpi: number,
  jpegQuality = 88,
): Promise<PdfExportImagesResult> {
  return invoke<PdfExportImagesResult>('export_pdf_pages_as_images', {
    docId,
    outputDir,
    baseName,
    pageIndices,
    format,
    dpi,
    jpegQuality,
  });
}

export async function compressPdfDocument(
  docId: string,
  targetPath: string | null,
  preset: PdfCompressPreset,
): Promise<PdfCompressCommandResult> {
  return invoke<PdfCompressCommandResult>('compress_pdf_document', {
    docId,
    targetPath,
    preset,
  });
}

export async function protectPdfDocument(
  docId: string,
  targetPath: string,
  userPassword: string,
  ownerPassword: string | null,
  allowPrint: boolean,
  allowCopy: boolean,
  allowModify: boolean,
): Promise<PdfExtractResult> {
  return invoke<PdfExtractResult>('protect_pdf_document', {
    docId,
    targetPath,
    userPassword,
    ownerPassword,
    allowPrint,
    allowCopy,
    allowModify,
  });
}

export async function unlockPdfDocument(
  docId: string,
  targetPath: string,
  password: string,
): Promise<PdfExtractResult> {
  return invoke<PdfExtractResult>('unlock_pdf_document', {
    docId,
    targetPath,
    password,
  });
}

export async function isPdfProtected(docId: string): Promise<boolean> {
  return invoke<boolean>('is_pdf_protected', { docId });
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
