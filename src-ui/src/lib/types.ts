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
  | 'plaintext'
  | 'pdf';

export type EditCapability =
  | 'fullNative'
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
  /** [row in this window, column, text] for cells that Excel shows differently from `rows`. */
  formatted: [number, number, string][];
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
  autoCheckUpdates: boolean;
  wheelEnabled: boolean;
  /** Windows virtual-key code. */
  wheelTrigger: number;
  wheelOfferSeen: boolean;
  wheelExtraFormats: boolean;
  runInBackground: boolean;
  explorerMenu: boolean;
  explorerThumbnails: boolean;
  startWithSystem: boolean;
  lastOpenDirectory: string;
  lastOpenFilter: OpenFilterCategory;
  /** `null` means Documents, Downloads and Desktop. */
  libraryFolders: string[] | null;
  /** The folder shown under the recent files. `null` means the first one that has files. */
  startFolder: string | null;
  startLayout: 'library' | 'cover';
  startShowRecent: boolean;
  startShowFolders: boolean;
  startRecentCount: number;
  readBarPlace: 'top' | 'side' | 'bottom';
  /** `null` means the usual tools. */
  readBarTools: string[] | null;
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
  autoCheckUpdates: true,
  wheelEnabled: false,
  wheelTrigger: 0x12,
  wheelOfferSeen: false,
  wheelExtraFormats: false,
  runInBackground: true,
  explorerMenu: false,
  explorerThumbnails: false,
  startWithSystem: false,
  lastOpenDirectory: '',
  lastOpenFilter: 'all_supported',
  libraryFolders: null,
  startFolder: null,
  startLayout: 'library',
  startShowRecent: true,
  startShowFolders: true,
  startRecentCount: 4,
  readBarPlace: 'top',
  readBarTools: null,
};

/** Same names as `Target` in crates/convert. */
export type QuickTarget =
  | 'pdf' | 'png' | 'jpg' | 'webp' | 'tiff' | 'bmp' | 'gif' | 'ico'
  | 'txt' | 'docx' | 'csv' | 'tsv' | 'xlsx' | 'markdown' | 'html' | 'json' | 'yaml' | 'toml'
  | 'mp3' | 'm4a' | 'wav' | 'flac' | 'wma' | 'mp4' | 'wmv';

/** What to look at again in a Word document made from a PDF. */
export interface PdfToWordResult {
  /** Letters the PDF draws without saying which they are: U+FFFD stands in their place. */
  nameless: number;
  /** Digits the PDF names as others, written as they are drawn. */
  redrawn: number;
}

/** Everything the quick wheel draws; mirrors `View` in src-tauri/src/quick.rs. */
export interface QuickView {
  id: number;
  name: string;
  badge: string;
  count: number;
  segments: Array<{ target: QuickTarget; needsPack: 'office-engine' | 'pdf-editor' | null }>;
  hover: 'cancel' | 'trash' | { segment: number } | null;
  phase:
    | { kind: 'choose' }
    | { kind: 'confirm' }
    | { kind: 'busy'; percent: number }
    | ({ kind: 'done'; name: string } & PdfToWordResult)
    | { kind: 'failed'; reason: string };
  preview: { kind: 'none' | 'image' | 'office' | 'locked' | 'cloud' } | { kind: 'text'; text: string };
  chosen: QuickTarget | null;
  language: LanguageMode;
  dark: boolean;
}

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

export type UpdateStatusKind = 'upToDate' | 'available' | 'error';

export interface UpdateCheckResult {
  status: UpdateStatusKind;
  currentVersion: string;
  latestVersion: string | null;
  notes: string | null;
  pubDate: string | null;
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
  openedAt?: number;
  /** Where reading stopped, for files that have pages. */
  page?: number;
  pageCount?: number;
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
  updateAvailable: boolean;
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
  | 'image';

export interface PdfPageSlot {
  key: string;
  origPageIndex: number;
}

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

/** Red, green, blue from 0 to 1. */
export type PdfRgb = [number, number, number];

/** `[x, y, width, height]` as fractions of the displayed page from its top-left corner. */
export type PageRect = [number, number, number, number];

/** What can be edited on a PDF page. Text comes in lines, or cells of a table. */
export interface PdfPageContent {
  texts: { rect: PageRect; text: string; size: number }[];
  images: PageRect[];
}

/** Places are fractions of the displayed page from its top-left corner; sizes and widths are points. */
export type PdfEditOp =
  | {
      op: 'markup';
      page: number;
      kind: 'highlight' | 'underline' | 'strikeOut';
      rects: [number, number, number, number][];
      color: PdfRgb;
    }
  | { op: 'note'; page: number; at: [number, number]; text: string; color: PdfRgb }
  | { op: 'draw'; page: number; strokes: [number, number][][]; width: number; color: PdfRgb }
  | {
      op: 'textBox';
      page: number;
      rect: [number, number, number, number];
      text: string;
      size: number;
      color: PdfRgb;
    }
  | { op: 'replaceText'; page: number; rect: PageRect; old: string; text: string }
  | { op: 'placeImage'; page: number; from: PageRect; to: PageRect }
  /** `png` is base64. */
  | { op: 'addImage'; page: number; rect: PageRect; png: string }
  | { op: 'deleteImage'; page: number; rect: PageRect }
  | { op: 'deleteComment'; page: number; index: number }
  /** Takes everything under `rects` out of the file for good. */
  | { op: 'redact'; page: number; rects: PageRect[] }
  | { op: 'movePages'; pages: number[]; to: number }
  | { op: 'rotatePages'; pages: number[]; degrees: number }
  | { op: 'deletePages'; pages: number[] }
  | { op: 'insertFile'; source: string; title: string; at: number }
  /** `page` is only for the app: where the field was filled. */
  | { op: 'setField'; page: number; name: string; value: PdfFieldValue };

export type PdfFieldValue =
  | { text: string }
  | { choice: number[] }
  | { press: { state: string; at: number } }
  | 'clear';

/** A form field that can be filled. */
export interface PdfField {
  name: string;
  kind: 'text' | 'check' | 'radio' | 'combo' | 'list';
  label: string | null;
  text: string;
  options: string[];
  selected: number[];
  maxLen: number | null;
  isRequired: boolean;
  isMultiline: boolean;
  isPassword: boolean;
  takesMany: boolean;
  takesOther: boolean;
  boxes: { page: number; rect: PageRect; at: number; state: string | null; isOn: boolean }[];
}

/** An edited PDF as it is shown now. */
export interface ShownPdf extends DocumentMeta {
  /** Fonts of edited text that another font stands in for. */
  standInFonts: string[];
  fields: PdfField[];
  hasFormPrograms: boolean;
  /** Redacted text may still be in a bookmark, a comment, a link or an attached file. */
  redactedTextElsewhere: boolean;
  /** The changes are shown, but would not come back after a crash. */
  draftFailed: boolean;
}

export interface SavePdfResult {
  status: 'saved' | 'externalConflict' | 'readOnly' | 'fileLocked';
  fileSizeBytes: number | null;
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
  isRtl: boolean;
  objectIndices: number[];
  pdfRect?: [number, number, number, number] | null;
  baselineYPt?: number | null;
  originXPt?: number | null;
  rightXPt?: number | null;
  angleDeg?: number;
}

export interface PdfPageAnnotationInspection {
  pageIndex: number;
  allSupported: boolean;
  annotations: PdfAnnotation[];
}

export interface PdfPageTextInspection {
  pageIndex: number;
  pageWidthPt: number;
  pageHeightPt: number;
  isScannedHint: boolean;
  blocks: PdfTextBlock[];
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
