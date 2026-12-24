export type DocumentFormat =
  | 'pdf'
  | 'docx'
  | 'pptx'
  | 'xlsx'
  | 'xls'
  | 'ods'
  | 'csv'
  | 'doc'
  | 'ppt'
  | 'image'
  | 'markdown'
  | 'plaintext';

export type EditSubFormat =
  | 'pdf'
  | 'docx'
  | 'pptx'
  | 'doc'
  | 'ppt'
  | 'xlsx'
  | 'xlsm'
  | 'xlsb'
  | 'xls'
  | 'ods'
  | 'csv'
  | 'tsv'
  | 'png'
  | 'jpg'
  | 'webp'
  | 'bmp'
  | 'gif'
  | 'markdown'
  | 'plaintext';

export type EditCapability =
  | 'fullNative'
  | 'structuralAndAnnot'
  | 'targetedTextPatch'
  | 'convertOnly';

export type EditSaveMode = 'safeCopyPrompt' | 'directSave';
export type TextEncoding = 'utf8' | 'utf8Bom' | 'utf16Le' | 'utf16Be' | 'windows1256';
export type LineEnding = 'lf' | 'crlf';
export type SaveTextStatus =
  | 'saved'
  | 'externalConflict'
  | 'readOnly'
  | 'fileLocked'
  | 'encodingLoss';

export interface TextEditPayload {
  docId: string;
  content: string;
  encoding: TextEncoding;
  lineEnding: LineEnding;
  hadBom: boolean;
  fileSizeBytes: number;
  isReadOnly: boolean;
  isLargeFile: boolean;
  baselineFingerprint: FileFingerprint;
  hasRecoveryDraft: boolean;
  recoveryDraftContent: string | null;
  recoveryDraftIsStale: boolean;
}

export interface SaveTextResult {
  status: SaveTextStatus;
  fileSizeBytes: number | null;
  baseline: FileFingerprint | null;
  encoding: TextEncoding | null;
  lineEnding: LineEnding | null;
  backupCreated: boolean;
  detail: string | null;
}

export interface SaveAsTextResult {
  savedPath: string;
  fileSizeBytes: number;
  rebound: boolean;
  meta: DocumentMeta | null;
  session: EditSessionMeta | null;
}

export interface EditFileStatus {
  matchesDisk: boolean;
  diskExists: boolean;
  diskReadOnly: boolean;
  diskSizeBytes: number;
}

export interface EditCapabilities {
  capability: EditCapability;
  subFormat: EditSubFormat;
  canSaveInPlace: boolean;
  canSaveAs: boolean;
  saveAsExtensions: string[];
  warnings: string[];
}

export interface FileFingerprint {
  modifiedMs: number;
  modifiedSubNanos: number;
  sizeBytes: number;
  blake3Hex: string;
}

export interface EditSessionMeta {
  docId: string;
  path: string;
  capabilities: EditCapabilities;
  baseline: FileFingerprint;
  dirty: boolean;
  canUndo: boolean;
  canRedo: boolean;
}

export interface PageDimension {
  pageIndex: number;
  widthPt: number;
  heightPt: number;
}

export interface DocumentMeta {
  id: string;
  path: string;
  title: string;
  format: DocumentFormat;
  pageCount: number;
  sheetNames: string[];
  isRtlHint: boolean;
  fileSizeBytes: number;
  pageDimensions: PageDimension[];
}

export interface OverlayState {
  alwaysOnTop: boolean;
  noActivate: boolean;
  searchFocusOverride: boolean;
  editFocusOverride: boolean;
  settingsFocusOverride: boolean;
  ghostMode: boolean;
  opacity: number;
  pinnedApp: string | null;
}

export interface SheetWindow {
  sheetName: string;
  totalRows: number;
  totalCols: number;
  startRow: number;
  rows: string[][];
  isRtlHint: boolean;
}

export type WindowPreset =
  | 'compact'
  | 'sideRight'
  | 'sideLeft'
  | 'standard'
  | 'maximized'
  | 'fullscreen';

export interface WindowStateInfo {
  isMaximized: boolean;
  isFullscreen: boolean;
  activePreset: WindowPreset;
}

export type ThemeMode = 'dark' | 'light' | 'system';
export type LanguageMode = 'ar' | 'en' | 'auto';
export type PdfViewMode = 'continuous' | 'single' | 'grid';
export type PdfZoomMode = 'fitWidth' | 'fitPage' | 'custom';
export type XlsxUiScript = 'latin' | 'hangul';
export type OpenFilterCategory =
  | 'all_supported'
  | 'pdf'
  | 'sheets'
  | 'text_md'
  | 'office'
  | 'images'
  | 'all_files';

export type BackupPolicy = 'originalOnce' | 'everySave';

export interface PinPaneSettings {
  theme: ThemeMode;
  language: LanguageMode;
  defaultWindowPreset: WindowPreset;
  autoHideChrome: boolean;
  defaultAlwaysOnTop: boolean;
  defaultNoActivate: boolean;
  defaultOpacity: number;
  rememberWindowBounds: boolean;
  restoreLastSession: boolean;
  pdfViewMode: PdfViewMode;
  pdfZoomMode: PdfZoomMode;
  pdfDefaultZoomPercent: number;
  pdfShowThumbnails: boolean;
  officeRenderHiddenSlides: boolean;
  officeXlsxUiScript: XlsxUiScript;
  sheetAutoRtl: boolean;
  sheetDenseRows: boolean;
  markdownFontSize: number;
  editCreateBackup: boolean;
  editBackupPolicy: BackupPolicy;
  editConfirmBeforeDiscard: boolean;
  editSaveMode: EditSaveMode;
  editImageJpegQuality: number;
  autoCheckUpdates: boolean;
  githubUpdateToken: string;
  lastOpenDirectory: string;
  lastOpenFilter: OpenFilterCategory;
}

export const DEFAULT_SETTINGS: PinPaneSettings = {
  theme: 'dark',
  language: 'ar',
  defaultWindowPreset: 'standard',
  autoHideChrome: false,
  defaultAlwaysOnTop: false,
  defaultNoActivate: false,
  defaultOpacity: 1.0,
  rememberWindowBounds: true,
  restoreLastSession: true,
  pdfViewMode: 'continuous',
  pdfZoomMode: 'fitWidth',
  pdfDefaultZoomPercent: 100,
  pdfShowThumbnails: false,
  officeRenderHiddenSlides: false,
  officeXlsxUiScript: 'latin',
  sheetAutoRtl: true,
  sheetDenseRows: false,
  markdownFontSize: 15,
  editCreateBackup: true,
  editBackupPolicy: 'originalOnce',
  editConfirmBeforeDiscard: true,
  editSaveMode: 'safeCopyPrompt',
  editImageJpegQuality: 92,
  autoCheckUpdates: true,
  githubUpdateToken: '',
  lastOpenDirectory: '',
  lastOpenFilter: 'all_supported',
};

export interface SavedTabViewState {
  currentPage: number;
  pdfViewMode: PdfViewMode;
  zoomMode: PdfZoomMode;
  zoomPercent: number;
  rotationDeg: number;
  activeSheet: string;
  scrollTop: number;
  markdownViewMode: 'rendered' | 'raw' | null;
}

export interface SavedSessionTab {
  path: string;
  title: string;
  format: DocumentFormat;
  viewState: SavedTabViewState;
}

export interface SavedSessionState {
  activePath: string | null;
  tabs: SavedSessionTab[];
}

export type UpdateStatusKind = 'upToDate' | 'available' | 'authRequired' | 'error';

export interface UpdateCheckResult {
  status: UpdateStatusKind;
  currentVersion: string;
  latestVersion: string | null;
  notes: string | null;
  pubDate: string | null;
  authSource: string;
  message: string | null;
}

export interface UpdateProgressEvent {
  phase: 'downloading' | 'installing' | 'completed';
  downloadedBytes: number;
  totalBytes: number | null;
}

export type PaperCareMode = 'normal' | 'sepia' | 'night';
export type ImageBgMode = 'dark' | 'light' | 'solid';
export type MarkdownDirMode = 'auto' | 'rtl' | 'ltr';

export interface SheetTelemetry {
  sheetName: string;
  totalRows: number;
  totalCols: number;
  isRtl: boolean;
  selectionSummary: string | null;
}

export interface MarkdownTelemetry {
  lineCount: number;
  wordCount: number;
  fontSize: number;
}

export interface ImageTelemetry {
  naturalWidth: number;
  naturalHeight: number;
  zoomPercent: number;
  fitMode: 'fit' | 'custom';
}

export interface RecentFileEntry {
  path: string;
  title: string;
  format: DocumentFormat;
}

export type PackKind = 'sidecarBinary' | 'builtinLazy' | 'comingSoon';
export type PackRuntimeState =
  | 'notInstalled'
  | 'downloading'
  | 'installedIdle'
  | 'running'
  | 'disabled'
  | 'error';
export type PackProgressPhase = 'downloading' | 'verifying' | 'extracting' | 'ready' | 'error';

export interface PackStatusInfo {
  id: string;
  kind: PackKind;
  version: string | null;
  remoteVersion: string | null;
  installed: boolean;
  enabled: boolean;
  state: PackRuntimeState;
  pid: number | null;
  installedBytes: number;
  downloadBytes: number | null;
  supportedExtensions: string[];
  capabilities: string[];
  error: string | null;
}

export interface PackProgressEvent {
  packId: string;
  phase: PackProgressPhase;
  downloadedBytes: number;
  totalBytes: number | null;
  message: string | null;
}

export type PdfAnnotationKind =
  | 'highlight'
  | 'underline'
  | 'strikeOut'
  | 'freeText'
  | 'note'
  | 'rect'
  | 'ellipse'
  | 'line'
  | 'ink'
  | 'image'
  | 'redact';

export interface PdfPoint {
  x: number;
  y: number;
}

export interface PdfAnnotation {
  id: string;
  pageIndex: number;
  origPageIndex?: number | null;
  existingAnnotIndex?: number | null;
  kind: PdfAnnotationKind;
  color: string;
  opacity: number;
  strokeWidth: number;
  rect?: [number, number, number, number] | null;
  points?: PdfPoint[];
  text?: string | null;
  fontSize?: number | null;
  stampPngBase64?: string | null;
  fillColor?: string | null;
  borderColor?: string | null;
  fontFamily?: string | null;
  bold?: boolean | null;
  italic?: boolean | null;
  underline?: boolean | null;
  strikethrough?: boolean | null;
  align?: 'left' | 'center' | 'right' | null;
  direction?: 'auto' | 'rtl' | 'ltr' | null;
  lineHeight?: number | null;
  arrowEnd?: boolean | null;
}

export interface PdfTextBlock {
  id: string;
  pageIndex: number;
  source: 'pdfium' | 'ocr' | string;
  text: string;
  rect: [number, number, number, number];
  fontSizePt: number;
  fontFamily: string;
  origFontName?: string | null;
  bold: boolean;
  italic: boolean;
  color: string;
  bgColor: string;
  isRtl: boolean;
  objectIndices: number[];
  needsBackgroundPatch: boolean;
  pdfRect?: [number, number, number, number] | null;
  baselineYPt?: number | null;
  originXPt?: number | null;
  rightXPt?: number | null;
  angleDeg?: number;
}

export interface PdfAnnotRemoval {
  pageIndex: number;
  annotIndex: number;
}

export interface PdfPageAnnotationInspection {
  pageIndex: number;
  allSupported: boolean;
  annotations: PdfAnnotation[];
}

export interface PdfFormFieldInfo {
  id: string;
  pageIndex: number;
  annotIndex: number;
  fieldName: string;
  kind: 'text' | 'checkbox' | 'radio' | 'choice' | string;
  rect: [number, number, number, number];
  value: string;
  checked: boolean;
  onState: string;
  options: string[];
  multiline: boolean;
  readOnly: boolean;
  maxLen?: number | null;
  fontSizePt: number;
  align: 'left' | 'center' | 'right' | string;
}

export interface PdfFormFieldUpdate {
  pageIndex: number;
  annotIndex: number;
  fieldName: string;
  value: string;
}

export interface PdfTextMatchHit {
  pageIndex: number;
  rect: [number, number, number, number];
  matchedText: string;
  snippet: string;
}

export interface PdfPageTextInspection {
  pageIndex: number;
  pageWidthPt: number;
  pageHeightPt: number;
  isScannedHint: boolean;
  blocks: PdfTextBlock[];
}

export interface OcrLanguageInfo {
  tag: string;
  displayName: string;
  nativeName: string;
}

export interface OcrCapabilities {
  available: boolean;
  engine: string;
  languages: OcrLanguageInfo[];
  defaultLanguage: string | null;
}

export interface PdfTextReplacement {
  id: string;
  pageIndex: number;
  origPageIndex: number;
  origRect: [number, number, number, number];
  newRect: [number, number, number, number];
  removeObjectIndices: number[];
  paintCover: boolean;
  coverColor: string;
  newText: string;
  renderedPngBase64?: string | null;
  fontSizePt?: number | null;
  origPdfRect?: [number, number, number, number] | null;
  baselineYPt?: number | null;
  originXPt?: number | null;
  rightXPt?: number | null;
  origFontName?: string | null;
  fontFamily?: string | null;
  bold?: boolean | null;
  italic?: boolean | null;
  underline?: boolean | null;
  strikethrough?: boolean | null;
  color?: string | null;
  fillColor?: string | null;
  align?: 'left' | 'center' | 'right' | null;
  direction?: 'auto' | 'rtl' | 'ltr' | null;
  lineHeight?: number | null;
  opacity?: number | null;
  movedOrResized?: boolean;
}

export interface PdfSearchableOcrLine {
  pageIndex: number;
  rect: [number, number, number, number];
  text: string;
  fontSizePt: number;
}

export type PdfPageOp =
  | { op: 'rotate'; pageIndex: number; deltaDeg: number }
  | { op: 'delete'; pageIndex: number }
  | { op: 'reorder'; order: number[] }
  | { op: 'mergeFile'; sourcePath: string; insertAt?: number | null }
  | { op: 'duplicate'; pageIndex: number; insertAt?: number | null }
  | { op: 'insertBlank'; insertAt: number; widthPt: number; heightPt: number };

export interface PdfWatermarkSpec {
  text: string;
  fontSizePt: number;
  color: string;
  opacity: number;
  angleDeg: number;
  fontFamily?: string | null;
  pageIndices: number[];
}

export interface PdfHeaderFooterSpec {
  headerLeft: string;
  headerCenter: string;
  headerRight: string;
  footerLeft: string;
  footerCenter: string;
  footerRight: string;
  fontSizePt: number;
  color: string;
  marginPt: number;
  startPageNumber: number;
  fontFamily?: string | null;
  pageIndices: number[];
}

export interface PdfExtractResult {
  savedPath: string;
  fileSizeBytes: number;
  pageCount: number;
}

export interface PdfSplitResult {
  createdPaths: string[];
  partCount: number;
}

export type PdfCompressPreset = 'lossless' | 'balanced' | 'compact';

export interface PdfExportImagesResult {
  createdPaths: string[];
  exportedCount: number;
}

export interface PdfCompressCommandResult {
  savedPath: string;
  beforeBytes: number;
  afterBytes: number;
  savedBytes: number;
  recompressedImages: number;
  inPlace: boolean;
  meta: DocumentMeta | null;
  session: EditSessionMeta | null;
}

export interface PdfDocumentDiffSummary {
  leftPageCount: number;
  rightPageCount: number;
  comparedPages: number;
  changedPages: number[];
  pageDiffPercents: number[];
}

export interface PdfPageDiffResult {
  pageIndex: number;
  diffPercent: number;
  changedPixelCount: number;
  totalPixelCount: number;
  width: number;
  height: number;
  diffPngBase64?: string | null;
}

export interface PdfDiffOverlayState {
  pageIndex: number;
  pngBase64: string;
  opacity: number;
}

export type SavePdfStatus = 'saved' | 'externalConflict' | 'readOnly' | 'error';

export interface SavePdfResult {
  status: SavePdfStatus;
  fileSizeBytes: number | null;
  pageCount: number | null;
  meta: DocumentMeta | null;
  session: EditSessionMeta | null;
  backupCreated: boolean;
  detail: string | null;
}

export interface SaveAsPdfResult {
  savedPath: string;
  fileSizeBytes: number;
  pageCount: number;
  rebound: boolean;
  meta: DocumentMeta | null;
  session: EditSessionMeta | null;
}

export interface OpenTab {
  meta: DocumentMeta;
  currentPage: number;
  zoomWidthPx: number;
  zoomMode: PdfZoomMode;
  zoomPercent: number;
  viewMode: PdfViewMode;
  rotationDeg: number;
  generation: number;
  activeSheet: string;
  scrollTop?: number;
  markdownViewMode?: 'rendered' | 'raw' | null;
  hydrated?: boolean;
  savedViewState?: SavedTabViewState | null;
  error: string | null;
}
