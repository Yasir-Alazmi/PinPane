import type {
  LanguageMode,
  OpenFilterCategory,
  PackProgressPhase,
  PackRuntimeState,
  WindowPreset,
} from './types';
import type { PdfCommandId } from './pdfCommands';
import type { PdfTool } from './stores/pdfEdit.svelte';

export type ResolvedLocale = 'ar' | 'en';

/** What an add-on's page says before it is installed. Upcoming ones have no steps yet. */
export interface AddonInfo {
  title: string;
  summary: string;
  desc: string;
  /** What it does, then the file types it does it for. */
  formats?: Array<[string, string]>;
  steps?: string[];
  /** Keys, then what they do. */
  shortcuts?: Array<[string, string]>;
  memoryOpen?: string;
  internet?: string;
  access?: string;
  notYet?: string[];
}

export function resolveLocale(mode: LanguageMode): ResolvedLocale {
  if (mode === 'ar' || mode === 'en') {
    return mode;
  }
  if (typeof navigator !== 'undefined' && navigator.language.toLowerCase().startsWith('ar')) {
    return 'ar';
  }
  return 'en';
}

export interface UiStrings {
  appName: string;
  tagline: string;
  welcomeSubtitle: string;
  openFile: string;
  openFileShort: string;
  openSettings: string;
  closeTab: string;
  closeOtherTabs: string;
  closeTabsToRight: string;
  dropCueTitle: string;
  dropCueSubtitle: string;
  dropOverlayTitle: string;
  supportedSummary: string;
  recentFiles: string;
  clearRecent: string;

  // Titlebar & window controls
  search: string;
  searchPlaceholder: string;
  searchNoResults: string;
  searchSearching: string;
  searchPrevMatch: string;
  searchNextMatch: string;
  searchMatchOf: (current: number, total: number) => string;
  close: string;
  minimize: string;
  maximize: string;
  restore: string;
  fullscreen: string;
  exitFullscreen: string;
  alwaysOnTop: string;
  alwaysOnTopShort: string;
  pinned: string;
  pin: string;
  noActivate: string;
  noActivateHint: string;
  ghostMode: string;
  ghost: string;
  opacity: string;
  overlayPopoverTitle: string;
  windowPresets: string;
  moreActions: string;
  languageSwitch: string;
  languageSwitchShort: string;
  languageChip: string;
  windowControlsLabel: string;
  revealChrome: string;
  ghostBanner: string;
  disableGhost: string;

  presets: Record<WindowPreset, { label: string; hint: string }>;

  // Status Bar
  readyStatus: string;
  pageOfTotal: (current: number, total: number) => string;
  gridDims: (rows: number, cols: number) => string;
  autoRtlShort: string;
  autoLtrShort: string;

  // PDF & Document Viewport
  pdfToolbarLabel: string;
  thumbnails: string;
  viewContinuous: string;
  viewSingle: string;
  viewGrid: string;
  prevPage: string;
  nextPage: string;
  pageJumpLabel: string;
  pageLabel: (page: number) => string;
  fitWidth: string;
  fitPage: string;
  zoomOut: string;
  zoomIn: string;
  zoomPresetsLabel: string;
  rotate90: string;
  handPan: string;
  paperModeNormal: string;
  paperModeSepia: string;
  paperModeNight: string;
  retry: string;
  frameLoadError: string;
  imageLoadError: string;
  matchBadge: string;

  // Sheet Grid
  sheetTabsLabel: string;
  rowsCount: (n: number) => string;
  colsCount: (n: number) => string;
  freezeTopRow: string;
  denseRows: string;
  comfortableRows: string;
  autoRtl: string;
  copyMarkdown: string;
  copyCsv: string;
  copyCell: string;
  copiedMarkdown: string;
  copiedCsv: string;
  copiedCell: string;
  copiedSelection: string;
  loadingSheet: string;
  selectedCell: string;
  emptySelection: string;
  rangeStats: (count: number, sum: string, avg: string) => string;

  // Markdown Viewer
  loadingDocument: string;
  fontSize: string;
  decreaseFont: string;
  increaseFont: string;
  readingMeasure: string;
  fullWidth: string;
  renderedView: string;
  rawSourceView: string;
  dirAuto: string;
  dirRtl: string;
  dirLtr: string;
  linesCount: (n: number) => string;
  wordsCount: (n: number) => string;
  copyCode: string;
  copiedCode: string;
  copyAllMarkdown: string;
  copiedAllMarkdown: string;
  legacyOfficeNotice: string;
  blockedRemoteImage: (alt: string) => string;

  // Image Viewer
  fitImage: string;
  actualSize: string;
  resetView: string;
  flipHorizontal: string;
  flipVertical: string;
  bgCheckerDark: string;
  bgCheckerLight: string;
  bgSolid: string;

  // Settings Modal
  settingsTitle: string;
  tabAppearance: string;
  tabWindow: string;
  tabViewers: string;
  tabPacks: string;
  tabShortcuts: string;
  tabStorageUpdates: string;

  themeLabel: string;
  themeDark: string;
  themeLight: string;
  themeSystem: string;
  languageLabel: string;
  languageAr: string;
  languageEn: string;
  languageAuto: string;
  defaultPresetLabel: string;
  defaultAlwaysOnTopLabel: string;
  defaultAlwaysOnTopDesc: string;
  defaultNoActivateLabel: string;
  defaultNoActivateDesc: string;
  defaultOpacityLabel: string;
  autoHideChromeLabel: string;
  autoHideChromeDesc: string;
  rememberBoundsLabel: string;
  rememberBoundsDesc: string;

  sectionPdf: string;
  sectionSheetsMarkdown: string;
  sectionOffice: string;
  pdfViewModeLabel: string;
  pdfZoomModeLabel: string;
  pdfZoomModeCustom: string;
  pdfDefaultZoomLabel: string;
  pdfShowThumbnailsLabel: string;
  pdfShowThumbnailsDesc: string;
  officeHiddenSlidesLabel: string;
  officeHiddenSlidesDesc: string;
  officeXlsxScriptLabel: string;
  officeXlsxScriptLatin: string;
  officeXlsxScriptHangul: string;

  sheetAutoRtlLabel: string;
  sheetAutoRtlDesc: string;
  sheetDenseRowsLabel: string;
  sheetDenseRowsDesc: string;
  markdownFontSizeLabel: string;
  markdownSamplePreview: string;

  shortcutsGlobalTitle: string;
  shortcutsWorkspaceTitle: string;
  globalShortcutItems: Array<{ keys: string; desc: string }>;
  workspaceShortcutItems: Array<{ keys: string; desc: string }>;

  aboutTitle: string;
  aboutDesc: string;
  sourceCodeLabel: string;
  openLicenses: string;
  licensesMissing: string;
  storageTitle: string;
  officeCacheDesc: string;
  clearOfficeCache: string;
  clearingCache: string;
  cacheClearedMsg: (mb: string) => string;
  resetAllSettings: string;
  confirmReset: string;
  cancel: string;

  // Auto-Updater
  updatesTitle: string;
  currentVersionLabel: string;
  quickWheelTitle: string;
  quickPacks: Record<'office-engine' | 'pdf-editor', string>;
  quickLeave: string;
  quickTrash: string;
  quickTrashAsk: string;
  quickTrashYes: string;
  quickTrashNo: string;
  quickLocked: string;
  quickCloudOnly: string;
  quickPreview: string;
  quickPreviewing: string;
  quickDone: string;
  quickOpen: string;
  quickReveal: string;
  quickFailed: string;
  quickErrorPassword: string;
  quickErrorNoText: string;
  quickErrorTooLarge: string;
  quickErrorTooLong: string;
  quickErrorNotTable: string;
  quickErrorToml: string;
  quickErrorCodec: string;
  quickErrorGeneric: string;
  wheelSectionTitle: string;
  wheelIntro: string;
  wheelStepsTitle: string;
  wheelSteps: (key: string) => string[];
  wheelFormatsTitle: string;
  /** From, then to. */
  wheelFormats: Array<[string, string]>;
  wheelOfficeNote: string;
  wheelOfficeOpen: string;
  wheelEnabledLabel: string;
  wheelEnabledDesc: string;
  wheelTriggerLabel: string;
  wheelTriggerDesc: string;
  wheelTriggerPress: string;
  wheelTriggerRefused: string;
  wheelExtraFormatsLabel: string;
  wheelExtraFormatsDesc: string;
  runInBackgroundLabel: string;
  runInBackgroundDesc: string;
  explorerMenuLabel: string;
  explorerMenuDesc: string;
  explorerThumbnailsLabel: string;
  explorerThumbnailsDesc: string;
  startWithSystemLabel: string;
  startWithSystemDesc: string;
  wheelOfferText: string;
  wheelOfferEnable: string;
  wheelOfferDismiss: string;
  quickConvertTo: (format: string) => string;
  quickConverting: (format: string) => string;
  quickNeedsPack: (format: string, pack: 'office-engine' | 'pdf-editor') => string;
  quickMoreFiles: (count: number) => string;
  quickFilesDone: (count: string) => string;
  quickLettersMissing: string;
  lettersMissing: (count: number) => string;
  wheelMouseButton: (button: number) => string;
  autoCheckUpdatesLabel: string;
  autoCheckUpdatesDesc: string;
  privateTokenDisclosure: string;
  privateTokenDesc: string;
  privateTokenPlaceholder: string;
  saveToken: string;
  clearToken: string;
  checkUpdatesNow: string;
  checkingUpdates: string;
  updateNow: string;
  installingUpdate: string;
  updateDownloadingPct: (pct: number) => string;
  updateAvailableTitle: (version: string) => string;
  updateUpToDate: string;
  updateNoReleases: string;
  updateAuthRequired: string;
  updateErrorPrefix: string;
  updateAuthSource: (source: string) => string;
  updateBannerReady: (version: string) => string;
  dismiss: string;

  // Session Restore & Opt-in Edit Mode (Phase 0)
  readModeLabel: string;
  editModeLabel: string;
  editModeTooltip: string;
  switchToEditMode: string;
  returnToReadMode: string;
  exitEditMode: string;
  editToggleFromStatusHint: string;
  editBadge: string;
  unsavedBadge: string;
  unsavedChanges: string;
  focusEditChip: string;
  saveChanges: string;
  saveAsCopy: string;
  saveAndSwitch: string;
  discardChanges: string;
  keepEditing: string;
  undoLabel: string;
  redoLabel: string;
  editModeReadyNotice: (format: string) => string;
  openFilters: Record<OpenFilterCategory, string>;
  unsavedTitleSingle: (title: string) => string;
  unsavedTitleMulti: (count: number) => string;
  unsavedSubtitle: string;
  saveSelected: string;
  dontSave: string;
  restoreSessionLabel: string;
  restoreSessionDesc: string;
  clearSavedSession: string;
  sessionClearedMsg: string;
  sectionEditSafety: string;
  editCreateBackupLabel: string;
  editCreateBackupDesc: string;
  editBackupPolicyLabel: string;
  editBackupPolicyDesc: string;
  editBackupPolicyOnce: string;
  editBackupPolicyEvery: string;
  editConfirmDiscardLabel: string;
  editConfirmDiscardDesc: string;
  editSaveModeLabel: string;
  editSaveModeDesc: string;
  editSaveModeSafeCopy: string;
  editSaveModeDirect: string;
  missingFileNotice: (path: string) => string;

  // Phase 1: Markdown & Text Editor
  savingLabel: string;
  workingCopyBadge: string;
  workingCopyEditingHint: (format: string) => string;
  splitView: string;
  sourceView: string;
  previewView: string;
  wordWrapLabel: string;
  formatJsonLabel: string;
  minifyJsonLabel: string;
  jsonValidBadge: string;
  jsonInvalidBadge: string;
  jumpToErrorLabel: string;
  fmtHeading: string;
  fmtBold: string;
  fmtItalic: string;
  fmtStrike: string;
  fmtInlineCode: string;
  fmtCodeBlock: string;
  fmtLink: string;
  fmtUl: string;
  fmtOl: string;
  fmtTask: string;
  fmtQuote: string;
  fmtTable: string;
  saveDialogTitle: string;
  saveDialogWorkingCopyNote: string;
  saveReplaceOriginal: string;
  saveReplaceOriginalDesc: string;
  saveAsNewFile: string;
  saveAsNewFileDesc: string;
  saveExportFormat: string;
  saveExportFormatDesc: string;
  saveReadOnlyWarning: string;
  saveDirectModeHint: string;
  exportFormatSelectLabel: string;
  recoveryDraftNotice: string;
  recoveryDraftStaleNotice: string;
  draftWriteFailedToast: string;
  updateBlockedDirtyNotice: string;
  restoreDraftBtn: string;
  discardDraftBtn: string;
  externalConflictNotice: string;
  reloadFromDiskBtn: string;
  overwriteDiskBtn: string;
  saveAsCopyBtn: string;
  externalAutoReloadToast: string;
  savedToast: string;
  exportedToast: string;
  invalidUtf8Notice: string;
  openAsWindows1256Btn: string;
  encodingLossNotice: string;
  saveAsUtf8Btn: string;
  fileTooLargeEditNotice: string;
  binaryFileEditNotice: string;
  fileLockedNotice: string;

  // Modular Pack System (v0.3.0)
  packsMenuTitle: string;
  packsUpdatesReady: (count: number) => string;
  packsCoreBannerDesc: string;
  packsUpcomingTitle: string;
  packsRefreshBtn: string;
  packsRefreshing: string;
  packCatalogInfo: (id: string) => AddonInfo;
  addonBack: string;
  addonFactDownload: string;
  addonFactOnDisk: string;
  addonFactMemoryClosed: string;
  addonFactMemoryOpen: string;
  addonFactInternet: string;
  addonFactAccess: string;
  addonFactFormats: string;
  addonNothing: string;
  addonNotYetTitle: string;
  addonGuideLater: string;
  addonShortcutsTitle: string;
  addonTrySample: string;
  addonSampleFailed: string;
  addonUntrusted: string;
  packStateLabel: (state: PackRuntimeState) => string;
  packProgressPhaseLabel: (phase: PackProgressPhase) => string;
  packInstallBtn: string;
  packUpdateBtn: string;
  packUninstallBtn: string;
  packEnableBtn: string;
  packDisableBtn: string;
  packStopBtn: string;
  packComingSoonBadge: string;
  packProgressStatus: (phase: PackProgressPhase, dl: string, total: string | null) => string;
  packPromptRequiredTitle: (packTitle: string) => string;
  packPromptDisabledTitle: (packTitle: string) => string;
  packPromptRequiredDesc: string;
  packPromptDisabledDesc: string;
  packPromptInstallBtn: string;
  packPromptEnableBtn: string;
  packPromptInstallingBtn: string;
  packStoppedNotice: string;
  packPromptManageBtn: string;

  // PDF viewing
  pdfToolNote: string;
  pdfEditUnavailable: string;
  pdfEdit: {
    toolbar: string;
    page: string;
    color: string;
    colorNames: string[];
    commands: Record<PdfCommandId, string>;
    hints: Record<PdfTool, string>;
    noText: string;
    formPrograms: string;
    placeholder: string;
    add: string;
    eraseThis: string;
    lastPage: string;
    imageHere: string;
    deleteImage: string;
    /** The words by which the add-on names why it left the page as it was. */
    refused: Record<string, string>;
    standInFont: (fonts: string[]) => string;
    protectedFile: string;
    signedFile: string;
    redactedElsewhere: string;
    redactedSave: string;
    wordMade: string;
  };
  /** Saving pages of the edited PDF as new files. */
  pdfPages: {
    title: string;
    onePart: string;
    pagesLabel: (total: number) => string;
    split: string;
    sizeLabel: string;
    wrong: (total: number) => string;
    willMake: (files: number) => string;
    originalStays: string;
    save: string;
    chooseFolder: string;
    made: (files: number) => string;
  };
  /** Putting a drawn or photographed signature on a page. */
  pdfSign: {
    title: string;
    ways: Record<'saved' | 'draw' | 'picture', string>;
    drawHere: string;
    preview: string;
    inks: string[];
    clear: string;
    withoutPaper: string;
    remember: string;
    forget: string;
    noPicture: string;
    notCertified: string;
    place: string;
  };
  pdfCopySelectionBtn: string;
  pdfPasswordPromptTitle: string;
  pdfPasswordPromptDesc: (title: string) => string;
  pdfPasswordPromptPlaceholder: string;
  pdfPasswordPromptSubmit: string;
  pdfPasswordWrongError: string;
  pdfDiffToggleBtn: string;
  pdfDiffAnalyzing: string;
  pdfDiffIdentical: string;
  pdfDiffChangedSummary: (changed: number, total: number) => string;
  pdfDiffPrevBtn: string;
  pdfDiffNextBtn: string;
  pdfDiffOpacityLabel: string;
  pdfDiffPagePct: (pct: number) => string;

  // Split-Screen Dual-Document View (v0.4.0)
  splitViewToggle: string;
  splitViewTooltip: string;
  openInSplitView: string;
  swapPanes: string;
  closeSplitView: string;
  paneOneLabel: string;
  paneTwoLabel: string;
  splitEmptyTitle: string;
  splitEmptySubtitle: string;
  splitSelectTabPlaceholder: string;
  splitSameDocEditingHint: string;
  home: {
    title: string;
    start: string;
    recent: string;
    allRecent: string;
    myFolders: string;
    addFolder: string;
    addons: string;
    places: Record<'documents' | 'downloads' | 'desktop', string>;
    whatToday: string;
    searchHint: string;
    searchScope: string;
    found: (count: number) => string;
    continueTitle: string;
    continueReading: string;
    reachedPage: (page: number, count: number) => string;
    nothingYet: string;
    files: (count: number) => string;
    otherFiles: (count: number) => string;
    allFolders: (count: number) => string;
    openFolder: string;
    back: string;
    newestFirst: string;
    byName: string;
    missing: string;
    onlineOnly: string;
    folderEmpty: string;
    folderMissing: string;
    folderDenied: string;
    customise: string;
    layout: string;
    library: string;
    libraryHint: string;
    cover: string;
    coverHint: string;
    shown: string;
    showRecent: string;
    showFolders: string;
    recentCount: string;
    removeFolder: (name: string) => string;
    removeFolderHint: string;
    original: string;
  };
}

export interface Language {
  locale: ResolvedLocale;
  strings: UiStrings;
}

/** Only the language in use is read: the other one would only make starting slower. */
export async function loadLanguage(locale: ResolvedLocale): Promise<Language> {
  const { strings } = await (locale === 'ar' ? import('./i18n.ar') : import('./i18n.en'));
  return { locale, strings };
}

const REMEMBERED = 'pinpane-language';

/** The language of the last start, so that the first paint does not wait for the settings. */
export function loadFirstLanguage(): Promise<Language> {
  return loadLanguage(localStorage.getItem(REMEMBERED) === 'en' ? 'en' : 'ar');
}

export function rememberLanguage(locale: ResolvedLocale) {
  localStorage.setItem(REMEMBERED, locale);
}
