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
}

const AR: UiStrings = {
  appName: 'PinPane',
  tagline: 'عارض المستندات والمرجع العائم',
  welcomeSubtitle: 'اسحب أي ملف هنا لتثبيته فوق نوافذك، أو اختر ملفاً للفتح الفوري.',
  openFile: 'فتح مستند',
  openFileShort: 'فتح',
  openSettings: 'الإعدادات',
  closeTab: 'إغلاق التبويب',
  closeOtherTabs: 'إغلاق التبويبات الأخرى',
  closeTabsToRight: 'إغلاق التبويبات التالية',
  dropCueTitle: 'أفلت الملفات هنا للعرض',
  dropCueSubtitle: 'سحب وإفلات متعدد أو تصفح من الجهاز',
  dropOverlayTitle: 'أفلت لفتح المستند',
  supportedSummary: 'PDF · Word · PowerPoint · Excel · CSV · Markdown · الصور',
  recentFiles: 'الملفات الأخيرة',
  clearRecent: 'مسح',

  search: 'بحث',
  searchPlaceholder: 'ابحث في المستند أو الجدول أو النص...',
  searchNoResults: '0 نتائج',
  searchSearching: 'جاري البحث...',
  searchPrevMatch: 'النتيجة السابقة',
  searchNextMatch: 'النتيجة التالية',
  searchMatchOf: (current, total) => `${current} / ${total}`,
  close: 'إغلاق',
  minimize: 'تصغير',
  maximize: 'تكبير',
  restore: 'استعادة',
  fullscreen: 'ملء الشاشة (F11)',
  exitFullscreen: 'خروج من ملء الشاشة (Esc)',
  alwaysOnTop: 'تثبيت فوق النوافذ (Alt+Shift+T)',
  alwaysOnTopShort: 'تثبيت فوق النوافذ',
  pinned: 'مثبّت',
  pin: 'تثبيت',
  noActivate: 'عدم سرقة التركيز',
  noActivateHint: 'منع سرقة تركيز الكتابة من التطبيقات الخلفية',
  ghostMode: 'وضع الشبح — تمرير النقرات (Alt+Shift+G)',
  ghost: 'شبح',
  opacity: 'الشفافية',
  overlayPopoverTitle: 'الطفو والشفافية',
  windowPresets: 'أحجام وتخطيط النافذة',
  moreActions: 'خيارات إضافية',
  languageSwitch: 'تبديل اللغة والاتجاه',
  languageSwitchShort: 'EN',
  languageChip: 'AR · RTL',
  windowControlsLabel: 'أزرار النافذة',
  revealChrome: 'إظهار الشريط العلوي',
  ghostBanner: 'وضع الشبح مفعّل — النقرات تمرّ للنوافذ الخلفية (Alt+Shift+G للإلغاء)',
  disableGhost: 'إلغاء الشبح',

  presets: {
    compact: { label: 'بطاقة عائمة', hint: '420×560' },
    sideRight: { label: 'نصف الشاشة يمين', hint: '50% يمين' },
    sideLeft: { label: 'نصف الشاشة يسار', hint: '50% يسار' },
    standard: { label: 'نافذة قياسية', hint: '1120×760' },
    maximized: { label: 'مكبّرة', hint: 'ملء الشاشة' },
    fullscreen: { label: 'ملء الشاشة', hint: 'F11' },
  },

  readyStatus: 'جاهز',
  pageOfTotal: (current, total) => `صفحة ${current}/${total}`,
  gridDims: (rows, cols) => `${rows.toLocaleString('en-US')}×${cols.toLocaleString('en-US')}`,
  autoRtlShort: 'تلقائي RTL',
  autoLtrShort: 'تلقائي LTR',

  pdfToolbarLabel: 'أدوات عرض المستند',
  thumbnails: 'المصغّرات',
  viewContinuous: 'متصل',
  viewSingle: 'صفحة',
  viewGrid: 'شبكة',
  prevPage: 'الصفحة السابقة',
  nextPage: 'الصفحة التالية',
  pageJumpLabel: 'رقم الصفحة',
  pageLabel: (page) => `صفحة ${page}`,
  fitWidth: 'ملاءمة العرض',
  fitPage: 'ملاءمة الصفحة',
  zoomOut: 'تصغير',
  zoomIn: 'تكبير',
  zoomPresetsLabel: 'خيارات التكبير والملاءمة',
  rotate90: 'تدوير 90°',
  handPan: 'سحب الصفحة باليد (Space + سحب)',
  paperModeNormal: 'لون الورق: عادي',
  paperModeSepia: 'لون الورق: دافئ مريح للعين',
  paperModeNight: 'لون الورق: ليلي داكن',
  retry: 'إعادة المحاولة',
  frameLoadError: 'تعذّر تحميل إطار الصفحة. تأكد من توفر مكتبة PDFium وسلامة الملف.',
  matchBadge: 'تطابق',

  sheetTabsLabel: 'أوراق العمل',
  rowsCount: (n) => `${n.toLocaleString('en-US')} صف`,
  colsCount: (n) => `${n.toLocaleString('en-US')} عمود`,
  freezeTopRow: 'تثبيت الصف 1',
  denseRows: 'مضغوط',
  comfortableRows: 'مريح',
  autoRtl: 'RTL',
  copyMarkdown: 'نسخ MD',
  copyCsv: 'نسخ CSV',
  copyCell: 'نسخ',
  copiedMarkdown: 'تم نسخ MD',
  copiedCsv: 'تم نسخ CSV',
  copiedCell: 'تم نسخ الخلية',
  copiedSelection: 'تم نسخ التحديد',
  loadingSheet: 'جاري تحميل الجدول...',
  selectedCell: 'الخلية',
  emptySelection: 'انقر أو اسحب الخلايا للمعاينة · Ctrl+C للنسخ',
  rangeStats: (count, sum, avg) => `العدد ${count} · المجموع ${sum} · المتوسط ${avg}`,

  loadingDocument: 'جاري قراءة المستند...',
  fontSize: 'حجم الخط',
  decreaseFont: 'تصغير الخط',
  increaseFont: 'تكبير الخط',
  readingMeasure: '72ch',
  fullWidth: 'كامل',
  renderedView: 'منسّق',
  rawSourceView: 'المصدر',
  dirAuto: 'تلقائي',
  dirRtl: 'RTL',
  dirLtr: 'LTR',
  linesCount: (n) => `${n.toLocaleString('en-US')} سطر`,
  wordsCount: (n) => `${n.toLocaleString('en-US')} كلمة`,
  copyCode: 'نسخ',
  copiedCode: 'تم النسخ',
  copyAllMarkdown: 'نسخ النص',
  copiedAllMarkdown: 'تم النسخ',
  legacyOfficeNotice: 'ملف Office ثنائي قديم (.doc/.ppt) — يُعرض النص المستخرج فقط.',
  blockedRemoteImage: (alt) => `تم حظر صورة خارجية التزاماً بوضع الأمان المحلي (${alt || 'صورة'})`,

  fitImage: 'ملاءمة',
  actualSize: '100%',
  resetView: 'إعادة ضبط',
  flipHorizontal: 'قلب أفقي',
  flipVertical: 'قلب عمودي',
  bgCheckerDark: 'خلفية: مربعات داكنة',
  bgCheckerLight: 'خلفية: مربعات فاتحة',
  bgSolid: 'خلفية: صلبة',

  settingsTitle: 'الإعدادات',
  tabAppearance: 'المظهر',
  tabWindow: 'النافذة والطفو',
  tabViewers: 'عارضات المستندات',
  tabPacks: 'الإضافات',
  tabShortcuts: 'الاختصارات',
  tabStorageUpdates: 'التخزين والتحديثات',

  themeLabel: 'السمة',
  themeDark: 'داكن',
  themeLight: 'فاتح',
  themeSystem: 'النظام',
  languageLabel: 'اللغة والاتجاه',
  languageAr: 'العربية',
  languageEn: 'English',
  languageAuto: 'النظام',
  defaultPresetLabel: 'حجم النافذة عند التشغيل',
  defaultAlwaysOnTopLabel: 'التثبيت فوق النوافذ افتراضياً',
  defaultAlwaysOnTopDesc: 'إبقاء PinPane عائماً فوق التطبيقات الأخرى عند التشغيل',
  defaultNoActivateLabel: 'منع سرقة التركيز (No-Activate) افتراضياً',
  defaultNoActivateDesc: 'النقر والتمرير دون سحب مؤشر الكتابة من المحرر أو المتصفح',
  defaultOpacityLabel: 'الشفافية الافتراضية',
  autoHideChromeLabel: 'إخفاء الشريط العلوي تلقائياً',
  autoHideChromeDesc: 'تلاشي الشريط عند مغادرة المؤشر وإظهاره عند الاقتراب من الأعلى',
  rememberBoundsLabel: 'تذكّر موضع وحجم النافذة',
  rememberBoundsDesc: 'حفظ الأبعاد بين الجلسات مع الحماية من الشاشات المنفصلة',

  sectionPdf: 'PDF والمستندات المحوّلة',
  sectionSheetsMarkdown: 'الجداول وMarkdown',
  sectionOffice: 'تحويل ملفات Office',
  pdfViewModeLabel: 'نمط عرض الصفحات',
  pdfZoomModeLabel: 'نمط التكبير الافتراضي',
  pdfZoomModeCustom: 'مخصص',
  pdfDefaultZoomLabel: 'نسبة التكبير المخصصة',
  pdfShowThumbnailsLabel: 'إظهار شريط المصغّرات تلقائياً',
  pdfShowThumbnailsDesc: 'يعرض فهرس الصفحات جانبياً عند عرض نافذة ≥ 640px',
  officeHiddenSlidesLabel: 'تضمين شرائح PowerPoint المخفية',
  officeHiddenSlidesDesc: 'تحويل الشرائح المخفية عند فتح عروض PPTX',
  officeXlsxScriptLabel: 'خط واجهة جداول Excel المحوّلة',
  officeXlsxScriptLatin: 'لاتيني / عربي',
  officeXlsxScriptHangul: 'شرق آسيوي (Hangul)',

  sheetAutoRtlLabel: 'كشف اتجاه RTL تلقائياً للجداول',
  sheetAutoRtlDesc: 'تحويل اتجاه الجدول لليمين تلقائياً عند احتوائه على نص عربي',
  sheetDenseRowsLabel: 'صفوف مضغوطة افتراضياً',
  sheetDenseRowsDesc: 'تقليل ارتفاع الصفوف لعرض بيانات أكثر في الشاشة',
  markdownFontSizeLabel: 'حجم خط عارض Markdown',
  markdownSamplePreview: 'معاينة: يعرض PinPane النصوص العربية والإنجليزية بوضوح تام (12345).',

  shortcutsGlobalTitle: 'اختصارات النافذة العامة',
  shortcutsWorkspaceTitle: 'التنقل وأدوات العرض',
  globalShortcutItems: [
    { keys: 'Alt + Shift + P', desc: 'إظهار أو إخفاء نافذة PinPane من أي تطبيق' },
    { keys: 'Alt + Shift + T', desc: 'تبديل التثبيت فوق النوافذ' },
    { keys: 'Alt + Shift + G', desc: 'تبديل وضع الشبح (تمرير النقرات)' },
    { keys: 'Alt + Shift + ↑ / ↓', desc: 'تعديل شفافية النافذة' },
  ],
  workspaceShortcutItems: [
    { keys: 'Ctrl + O', desc: 'فتح مستند جديد' },
    { keys: 'Ctrl + E', desc: 'تبديل وضع القراءة / التحرير' },
    { keys: 'Ctrl + S', desc: 'حفظ التعديلات في وضع التحرير' },
    { keys: 'Ctrl + Shift + S', desc: 'حفظ باسم / تصدير نسخة جديدة' },
    { keys: 'Ctrl + F', desc: 'بحث داخل المستند أو الجدول أو المحرر' },
    { keys: 'Ctrl + H', desc: 'بحث واستبدال داخل محرر النصوص' },
    { keys: 'Ctrl + W', desc: 'إغلاق التبويب النشط' },
    { keys: 'Ctrl + Tab', desc: 'التنقل بين التبويبات' },
    { keys: 'Ctrl + = / - / 0', desc: 'تكبير أو تصغير أو إعادة ضبط العرض' },
    { keys: 'Home / End', desc: 'الانتقال لأول أو آخر صفحة' },
    { keys: 'F11', desc: 'تبديل ملء الشاشة' },
    { keys: 'Ctrl + Wheel', desc: 'تكبير وتصغير سلس' },
    { keys: 'Ctrl + Alt + Wheel', desc: 'تعديل شفافية النافذة مباشرة' },
    { keys: 'Esc', desc: 'إغلاق البحث أو الإعدادات أو الخروج من ملء الشاشة' },
  ],

  aboutTitle: 'حول PinPane والتراخيص',
  aboutDesc:
    'برنامج حر ومفتوح المصدر برخصة AGPL-3.0، ويأتي بلا أي ضمان. بُني بمكتبات مفتوحة المصدر، وتراخيصها كلها في ملف واحد.',
  sourceCodeLabel: 'الكود المصدري',
  openLicenses: 'افتح ملف التراخيص',
  licensesMissing: 'ملف التراخيص غير موجود في هذه النسخة. تجده مع الكود المصدري.',
  storageTitle: 'التخزين المؤقت وضبط الإعدادات',
  officeCacheDesc: 'تُحفظ ملفات PDF المحوّلة من DOCX وPPTX محلياً لسرعة الفتح دون إنترنت.',
  clearOfficeCache: 'مسح ذاكرة Office المؤقتة',
  clearingCache: 'جاري المسح...',
  cacheClearedMsg: (mb) => `تم تحرير ${mb} MB بنجاح.`,
  resetAllSettings: 'إعادة ضبط كل الإعدادات',
  confirmReset: 'تأكيد الضبط؟',
  cancel: 'إلغاء',

  updatesTitle: 'التحديثات',
  currentVersionLabel: 'الإصدار المثبّت',
  quickWheelTitle: 'عجلة المعاينة والتحويل',
  quickPacks: { 'office-engine': 'عارض Office', 'pdf-editor': 'محرر PDF' },
  quickLeave: 'إلغاء بلا تغيير',
  quickTrash: 'إلى سلة المحذوفات',
  quickTrashAsk: 'النقل إلى سلة المحذوفات؟',
  quickTrashYes: 'نقل',
  quickTrashNo: 'رجوع',
  quickLocked: 'محمي بكلمة مرور',
  quickCloudOnly: 'الملف في السحابة فقط',
  quickPreview: 'معاينة',
  quickPreviewing: 'جارٍ التجهيز…',
  quickDone: 'تم',
  quickOpen: 'فتح',
  quickReveal: 'إظهار في المجلد',
  quickFailed: 'تعذّر التحويل',
  quickErrorPassword: 'الملف محمي بكلمة مرور. افتحه في PinPane أولًا.',
  quickErrorNoText: 'لا يوجد نص في الملف، فقد يكون صورًا ممسوحة.',
  quickErrorTooLarge: 'الجدول أكبر من حد Excel.',
  quickErrorTooLong: 'الملف أطول من أن يُطبع PDF. جرّب HTML.',
  quickErrorNotTable: 'هذا الملف ليس جدولًا، فلا يصلح لـ Excel أو CSV.',
  quickErrorToml: 'صيغة TOML لا تقبل قائمة مفردة ولا قيمة فارغة.',
  quickErrorCodec: 'لا يملك ويندوز مفكّك هذه الصيغة. قد تجده في Microsoft Store.',
  quickErrorGeneric: 'قد يكون الملف تالفًا أو مفتوحًا في برنامج آخر.',
  wheelSectionTitle: 'العجلة السريعة',
  wheelIntro:
    'عاين أي ملف أو حوّل صيغته وأنت تسحبه، دون أن تفتح PinPane. تعمل على جهازك بلا إنترنت، وهي جزء من البرنامج فلا تحتاج إلى تثبيت.',
  wheelStepsTitle: 'كيف تستخدمها',
  wheelSteps: (key) => [
    `ابدأ بسحب ملف أو عدة ملفات من أي مجلد، ثم اضغط ${key} وأنت تسحب.`,
    'تظهر العجلة حول المؤشر، ومعاينة الملف في وسطها.',
    'أفلت الملف على الصيغة التي تريدها. يُحفظ ملف جديد بجانب الأصل، ولا يتغير الأصل.',
    'للإلغاء أفلته على ✕ في الأعلى. وللحذف أفلته على السلة في الأسفل، وسيسألك PinPane أولًا.',
  ],
  wheelFormatsTitle: 'ما الذي تحوّله',
  wheelFormats: [
    ['PDF', 'PNG, JPG, WEBP, DOCX, Markdown, TXT'],
    ['PNG, JPG, WEBP, GIF, BMP, TIFF', 'PDF, PNG, JPG, WEBP'],
    ['XLSX', 'CSV, JSON, HTML, Markdown, PDF'],
    ['XLS, ODS, CSV', 'XLSX, PDF, JSON, HTML, Markdown'],
    ['Markdown, TXT', 'PDF, HTML'],
    ['DOCX, PPTX', 'PDF, PNG, JPG, TXT'],
  ],
  wheelOfficeNote:
    'تحويل DOCX وPPTX، وتحويل XLSX إلى PDF، يحتاج إلى إضافة «عارض ملفات Office». وتحويل PDF إلى Word يحتاج إلى إضافة «محرر PDF».',
  wheelOfficeOpen: 'افتح صفحة الإضافة',
  wheelEnabledLabel: 'تفعيل العجلة السريعة',
  wheelEnabledDesc: 'اسحب ملفًا واضغط الزر المحدد، فتظهر معاينته وصيغ التحويل حول المؤشر',
  wheelTriggerLabel: 'زر إظهار العجلة أثناء السحب',
  wheelTriggerDesc: 'أي مفتاح أو حرف، أو أحد زري الفأرة الجانبيين',
  wheelTriggerPress: 'اضغط الزر الآن…',
  wheelTriggerRefused: 'ويندوز يُلغي السحب بهذا الزر. اختر زرًا آخر.',
  wheelExtraFormatsLabel: 'صيغ إضافية',
  wheelExtraFormatsDesc: 'الصوت والفيديو وصور الكاميرا وSVG وYAML وصيغ نادرة أخرى',
  runInBackgroundLabel: 'البقاء في الخلفية عند إغلاق النافذة',
  runInBackgroundDesc: 'تبقى العجلة جاهزة، وتجد PinPane بجانب الساعة. وللخروج نهائيًا اختر «خروج» من هناك',
  explorerMenuLabel: 'إضافة PinPane إلى قائمة الزر الأيمن',
  explorerMenuDesc: 'في ويندوز 11 تجده تحت «إظهار خيارات إضافية»',
  explorerThumbnailsLabel: 'صورة المحتوى على أيقونة الملف',
  explorerThumbnailsDesc: 'لملفات Markdown والنصوص وJSON وYAML وTOML وCSV في مستكشف ويندوز. يحفظ ويندوز هذه الصور على جهازك',
  startWithSystemLabel: 'التشغيل مع بدء ويندوز',
  startWithSystemDesc: 'يبدأ بجانب الساعة دون فتح نافذة',
  wheelOfferText: 'جديد: اسحب أي ملف واضغط Alt لتعاينه أو تحوّل صيغته. يبقى PinPane بجانب الساعة بعد إغلاق النافذة.',
  wheelOfferEnable: 'تفعيل',
  wheelOfferDismiss: 'ليس الآن',
  quickConvertTo: (format) => `تحويل إلى ${format}`,
  quickConverting: (format) => `جارٍ التحويل إلى ${format}`,
  quickNeedsPack: (format, pack) =>
    `${format}: يحتاج إلى أحدث إصدار من ${pack === 'pdf-editor' ? 'محرر PDF' : 'عارض ملفات Office'}`,
  quickMoreFiles: (count) => `و${count} غيره`,
  quickFilesDone: (count) => `عدد الملفات: ${count}`,
  quickLettersMissing: 'فيه حروف لا يذكر PDF نصها. تجد مكانها العلامة �',
  lettersMissing: (count) =>
    `حُفظ ملف Word، لكن فيه حروفًا مرسومة لا يذكر PDF نصها، وعددها: ${count}. ابحث عن العلامة � وأكمل مكانها من الأصل.`,
  wheelMouseButton: (button) => `زر الفأرة ${button}`,
  autoCheckUpdatesLabel: 'فحص التحديثات تلقائياً عند التشغيل',
  autoCheckUpdatesDesc: 'التحقق من إصدارات Yasir-Alazmi/PinPane الموقّعة',
  privateTokenDisclosure: 'رمز الوصول للمستودع الخاص PAT (اختياري)',
  privateTokenDesc:
    'يعمل الفحص تلقائياً عبر GitHub CLI (gh) عند تسجيل الدخول، أو الصق رمز قراءة فقط مؤقتاً.',
  privateTokenPlaceholder: 'github_pat_...',
  saveToken: 'حفظ',
  clearToken: 'مسح',
  checkUpdatesNow: 'فحص الآن',
  checkingUpdates: 'جاري الفحص...',
  updateNow: 'تنزيل وتثبيت',
  installingUpdate: 'جاري التثبيت...',
  updateDownloadingPct: (pct) => `تنزيل ${pct}%...`,
  updateAvailableTitle: (version) => `تحديث متاح: v${version}`,
  updateUpToDate: 'تستخدم أحدث إصدار متاح.',
  updateNoReleases: 'المستودع متصل ولا توجد حزمة إصدار منشورة بعد.',
  updateAuthRequired: 'المستودع خاص: سجّل عبر gh auth login أو أدخل رمز قراءة فقط.',
  updateErrorPrefix: 'تعذّر الفحص:',
  updateAuthSource: (source) =>
    source === 'gh-cli'
      ? 'GitHub CLI'
      : source === 'settings'
        ? 'رمز محلي'
        : source === 'env'
          ? 'متغير بيئة'
          : 'عام',
  updateBannerReady: (version) => `يتوفر تحديث PinPane v${version}`,
  dismiss: 'لاحقاً',

  readModeLabel: 'قراءة',
  editModeLabel: 'تحرير',
  editModeTooltip: 'التبديل بين وضع القراءة السريع ووضع التحرير (Ctrl+E)',
  switchToEditMode: 'التبديل إلى وضع التحرير (Ctrl+E)',
  returnToReadMode: 'العودة إلى وضع القراءة (Ctrl+E)',
  exitEditMode: 'العودة للقراءة',
  editToggleFromStatusHint: 'وضع التحرير مفعّل — انقر للعودة إلى وضع القراءة (Ctrl+E)',
  editBadge: 'تحرير',
  unsavedBadge: 'غير محفوظ',
  unsavedChanges: 'تعديلات غير محفوظة',
  focusEditChip: 'التركيز: تحرير',
  saveChanges: 'حفظ',
  saveAsCopy: 'حفظ باسم...',
  saveAndSwitch: 'حفظ وتبديل',
  discardChanges: 'تجاهل التعديلات',
  keepEditing: 'مواصلة التحرير',
  undoLabel: 'تراجع (Ctrl+Z)',
  redoLabel: 'إعادة (Ctrl+Y)',
  editModeReadyNotice: (format) => {
    const f = format.toLowerCase();
    if (f === 'xlsx' || f === 'xls' || f === 'ods' || f === 'csv') {
      return `وضع القراءة حالياً (${format.toUpperCase()}) — تحرير الجداول سيصل في إضافة «محرر Excel».`;
    }
    if (f === 'image') {
      return `وضع القراءة حالياً (${format.toUpperCase()}) — تعديل الصور غير متاح بعد.`;
    }
    if (f === 'docx' || f === 'pptx' || f === 'doc' || f === 'ppt') {
      return `وضع القراءة حالياً (${format.toUpperCase()}) — حزمة «محرك Office» مخصصة للتحويل والعرض؛ تحرير ملفات Office قادم لاحقاً.`;
    }
    return `وضع التحرير مفعّل (${format.toUpperCase()}) — أدوات التعديل لهذه الصيغة ستصل عبر حزمة مخصصة قريباً.`;
  },
  openFilters: {
    all_supported: 'كل المستندات المدعومة',
    pdf: 'مستندات PDF',
    sheets: 'الجداول والبيانات',
    text_md: 'Markdown والنصوص',
    office: 'Word و PowerPoint',
    images: 'الصور',
    all_files: 'كل الملفات',
  },
  unsavedTitleSingle: (title) => `هل تريد حفظ التعديلات على "${title}"؟`,
  unsavedTitleMulti: (count) => `توجد ${count} ملفات بها تعديلات غير محفوظة`,
  unsavedSubtitle: 'ستفقد تعديلاتك إذا أغلقت بدون حفظ.',
  saveSelected: 'حفظ المحدد',
  dontSave: 'عدم الحفظ',
  restoreSessionLabel: 'استئناف آخر ما فتحته تلقائياً',
  restoreSessionDesc: 'يعيد فتح آخر تبويبات ومواضع القراءة عند التشغيل (التبويبات الخلفية تبقى خاملة حتى تنقرها)',
  clearSavedSession: 'مسح الجلسة المحفوظة',
  sessionClearedMsg: 'تم مسح الجلسة المحفوظة.',
  sectionEditSafety: 'التحرير وحماية الملفات',
  editCreateBackupLabel: 'إنشاء نسخة احتياطية .bak قبل الحفظ',
  editCreateBackupDesc: 'يحفظ نسخة أصلية مجاورة عند الكتابة فوق الملف لتفادي أي فقدان',
  editBackupPolicyLabel: 'سياسة النسخة الاحتياطية .bak',
  editBackupPolicyDesc: 'حفظ النسخة الأصلية مرة واحدة أو تحديث .bak مع كل عملية حفظ',
  editBackupPolicyOnce: 'الأصلية مرة واحدة',
  editBackupPolicyEvery: 'عند كل حفظ',
  editConfirmDiscardLabel: 'تأكيد قبل تجاهل التعديلات غير المحفوظة',
  editConfirmDiscardDesc: 'يسأل قبل إغلاق تبويب أو نافذة أو الخروج من وضع التحرير عند وجود تعديلات',
  editSaveModeLabel: 'سلوك الحفظ الافتراضي عند التحرير',
  editSaveModeDesc: 'السؤال بين حفظ نسخة جديدة أو استبدال الأصل، أم الحفظ المباشر فوق الملف',
  editSaveModeSafeCopy: 'نسخة آمنة وسؤال',
  editSaveModeDirect: 'حفظ مباشر',
  missingFileNotice: (path) => `تعذّر العثور على الملف المحفوظ سابقاً: ${path}`,

  savingLabel: 'جاري الحفظ...',
  workingCopyBadge: 'نسخة عمل',
  workingCopyEditingHint: (format) => `تحرير مسودة عمل (${format.toUpperCase()}) · الأصل محمي حتى تحفظ`,
  splitView: 'مقسوم',
  sourceView: 'المصدر',
  previewView: 'معاينة',
  wordWrapLabel: 'التفاف الأسطر',
  formatJsonLabel: 'تنسيق (Pretty)',
  minifyJsonLabel: 'ضغط (Minify)',
  jsonValidBadge: '✓ JSON صالح',
  jsonInvalidBadge: 'خطأ في JSON',
  jumpToErrorLabel: 'الانتقال للخطأ',
  fmtHeading: 'عنوان',
  fmtBold: 'عريض',
  fmtItalic: 'مائل',
  fmtStrike: 'يتوسطه خط',
  fmtInlineCode: 'كود سطري',
  fmtCodeBlock: 'كتلة كود',
  fmtLink: 'رابط',
  fmtUl: 'قائمة نقطية',
  fmtOl: 'قائمة مرقمة',
  fmtTask: 'صندوق مهام',
  fmtQuote: 'اقتباس',
  fmtTable: 'جدول Markdown',
  saveDialogTitle: 'كيف تريد حفظ التعديلات؟',
  saveDialogWorkingCopyNote: 'تعديلاتك محفوظة في مسودة عمل آمنة — الملف الأصلي لم يتغير بعد.',
  saveReplaceOriginal: 'استبدال الملف الأصلي',
  saveReplaceOriginalDesc: 'يكتب فوق الملف الحالي بأمان مع الحفظ الذري والنسخة الاحتياطية',
  saveAsNewFile: 'حفظ باسم جديد...',
  saveAsNewFileDesc: 'يحفظ ملفاً جديداً مستقلاً وينتقل التبويب إليه دون المساس بالأصل',
  saveExportFormat: 'حفظ بصيغة أخرى...',
  saveExportFormatDesc: 'تصدير نسخة بصيغة مختلفة (مثل HTML أو TXT) مع إبقاء هذا التبويب كما هو',
  saveReadOnlyWarning: 'الملف الأصلي للقراءة فقط على القرص — اختر «حفظ باسم جديد».',
  saveDirectModeHint: 'وضع الحفظ المباشر مفعّل (Ctrl+S يحفظ فوق الملف مباشرة)',
  exportFormatSelectLabel: 'صيغة التصدير',
  recoveryDraftNotice: 'تم العثور على مسودة عمل غير محفوظة من جلسة سابقة لهذا الملف.',
  recoveryDraftStaleNotice:
    'توجد مسودة أقدم، وقد تغيّر الملف بعدها. إن استعدتها وحفظت، حلّت محل النص الموجود في الملف الآن.',
  draftWriteFailedToast: 'تعذر حفظ مسودة الاستعادة. احفظ الملف الآن.',
  updateBlockedDirtyNotice: 'احفظ تعديلاتك أو تجاهلها أولًا، ثم ثبّت التحديث.',
  restoreDraftBtn: 'استعادة المسودة',
  discardDraftBtn: 'تجاهل المسودة',
  externalConflictNotice: 'تغيّر الملف على القرص بواسطة برنامج آخر أثناء تعديلك.',
  reloadFromDiskBtn: 'إعادة التحميل من القرص',
  overwriteDiskBtn: 'استبدال الملف',
  saveAsCopyBtn: 'حفظ كنسخة',
  externalAutoReloadToast: 'تم تحديث الملف تلقائياً من القرص لعدم وجود تعديلات محلية.',
  savedToast: 'تم حفظ التعديلات بنجاح.',
  exportedToast: 'تم تصدير النسخة بنجاح.',
  invalidUtf8Notice: 'الملف ليس بترميز UTF-8 سليم؛ يمكنك فتحه بترميز Windows-1256 (العربي) دون فقدان.',
  openAsWindows1256Btn: 'فتح بترميز Windows-1256',
  encodingLossNotice: 'يحتوي النص على أحرف لا يدعمها الترميز الحالي — احفظ بترميز UTF-8 لتفادي فقدانها.',
  saveAsUtf8Btn: 'الحفظ بترميز UTF-8',
  fileTooLargeEditNotice: 'حجم الملف يتجاوز حد التحرير الكامل (32 MB) — سيبقى في وضع القراءة الآمن.',
  binaryFileEditNotice: 'يحتوي الملف على بايتات ثنائية (NUL) ولا يمكن فتحه كملف نصي للتحرير.',
  fileLockedNotice: 'الملف قيد الاستخدام من تطبيق آخر على النظام — استخدم «حفظ باسم» أو حاول مجدداً.',

  packsMenuTitle: 'الإضافات',
  packsUpdatesReady: (count) => (count === 1 ? 'تحديث جاهز لإضافة' : `إضافات لها تحديث: ${count}`),
  packsCoreBannerDesc:
    'البرنامج وحده يفتح ملفات PDF والصور والجداول وMarkdown. الإضافات للتحرير والمحركات الكبيرة، وتعمل عند الحاجة فقط.',
  packsUpcomingTitle: 'قادمة',
  packsRefreshBtn: 'تحديث القائمة',
  packsRefreshing: 'جارٍ التحديث...',
  packCatalogInfo: (id) => {
    switch (id) {
      case 'text-editor':
        return {
          title: 'محرر النصوص وMarkdown',
          summary: 'عدّل ملفات Markdown والنصوص',
          desc: 'يأتي مع البرنامج، ولا يُحمَّل إلا حين تبدأ التحرير.',
          formats: [
            ['يعدّل', 'MD, TXT, JSON, TOML, YAML, LOG, INI, CONF'],
          ],
          shortcuts: [
            ['Ctrl + E', 'بدء التحرير أو العودة للقراءة'],
            ['Ctrl + S', 'حفظ'],
            ['Ctrl + Shift + S', 'حفظ باسم'],
            ['Ctrl + F', 'بحث'],
            ['Ctrl + H', 'بحث واستبدال'],
          ],
        };
      case 'office-engine':
        return {
          title: 'عارض ملفات Office',
          summary: 'يعرض ملفات Word وPowerPoint',
          desc: 'يعرض ملفات Word وPowerPoint داخل البرنامج، ولو لم يكن Office مثبّتًا على جهازك. ملفات Excel وPDF والصور يعرضها البرنامج دون هذه الإضافة.',
          formats: [
            ['يعرض', 'DOCX, PPTX'],
            ['يعرض النص فقط من', 'DOC, PPT'],
          ],
          steps: [
            'ثبّت الإضافة، ثم افتح ملف Word أو PowerPoint كأي ملف آخر.',
            'تصفّح الصفحات وابحث داخلها.',
          ],
          shortcuts: [
            ['Ctrl + F', 'بحث داخل المستند'],
            ['Ctrl + Wheel', 'تكبير وتصغير'],
            ['Home / End', 'أول صفحة أو آخر صفحة'],
            ['Ctrl + \\', 'عرض ملفين جنبًا إلى جنب'],
          ],
          memoryOpen: '30 إلى 280 م.ب أثناء تجهيز الملف، ثم تُغلق',
          internet: 'لا، إلا عند تنزيلها',
          access: 'الملف الذي تفتحه',
          notYet: [
            'لا تعدّل الملف، بل تعرضه فقط.',
            'قد يختلف شكل المستندات المعقدة قليلًا عن Word.',
          ],
        };
      case 'pdf-editor':
        return {
          title: 'محرر PDF',
          summary: 'عدّل الملف واملأ نماذجه ووقّعه',
          desc: 'يعدّل ملف PDF نفسه: نصه وصوره، بالعربية والإنجليزية. ويملأ النماذج، ويضع توقيعك، ويظلّل ويرسم، ويرتّب الصفحات ويضيفها ويفصلها. ويحذف ما تريد إخفاءه من الملف نهائيًا، ويحفظ الملف بصيغة Word.',
          formats: [
            ['يعدّل', 'PDF'],
            ['يحوّل PDF إلى', 'DOCX'],
          ],
          steps: [
            'افتح ملف PDF، ثم اضغط «تحرير» في أعلى الصفحة.',
            'اختر «تعديل النص والصور» ثم اضغط سطرًا أو صورة، أو اختر التظليل أو الرسم أو الملاحظة.',
            'في النموذج، اكتب في الخانات مباشرة. ثم اضغط زر التوقيع لترسمه أو تختار صورته، واسحبه إلى مكانه.',
            'رتّب الصفحات بسحب صورها المصغّرة، أو أضف صفحات ملف آخر، ثم احفظ.',
            'لإخفاء اسم أو رقم قبل إرسال الملف، اختر «حجب نهائي» وارسم مربعًا فوقه. يُحذف من الملف نفسه عند الحفظ.',
          ],
          shortcuts: [
            ['Ctrl + E', 'بدء التحرير أو العودة للقراءة'],
            ['X', 'تعديل النص والصور'],
            ['F', 'تعبئة النموذج'],
            ['H', 'تظليل'],
            ['U', 'تسطير'],
            ['K', 'شطب'],
            ['D', 'رسم'],
            ['T', 'مربع نص'],
            ['N', 'ملاحظة'],
            ['E', 'ممحاة'],
            ['R', 'حجب نهائي'],
            ['V', 'مؤشر التحديد'],
            ['Ctrl + Z / Ctrl + Y', 'تراجع أو إعادة'],
            ['Ctrl + S', 'حفظ'],
          ],
          internet: 'لا، إلا عند تنزيلها',
          access: 'الملف الذي تعدّله',
          notYet: [
            'يُعدَّل النص سطرًا سطرًا، ولا تنتقل الكلمات الزائدة إلى السطر التالي.',
            'لا يتغير سطر فيه أكثر من لون أو خط، ولا نص الصفحات الممسوحة ضوئيًا.',
            'التوقيع مرئي فقط، وليس شهادة رقمية.',
            'لا تشغّل البرامج المكتوبة داخل النماذج.',
            'لا تعدّل الملفات المحمية بكلمة مرور ولا الموقّعة.',
          ],
        };
      case 'sheet-editor':
        return {
          title: 'محرر Excel',
          summary: 'عدّل الخلايا والمعادلات',
          desc: 'يكتب في الخلايا ويحفظ الملف بصيغته. عرض الجداول يعمل الآن بلا إضافة.',
        };
      case 'word-editor':
        return {
          title: 'محرر Word',
          summary: 'عدّل المستند واحفظه',
          desc: 'يعدّل مستند Word ويحفظه بصيغته.',
        };
      case 'slides-editor':
        return {
          title: 'محرر PowerPoint',
          summary: 'عدّل الشرائح واحفظها',
          desc: 'يعدّل نصوص الشرائح وصورها ويحفظ العرض بصيغته.',
        };
      case 'ocr':
        return {
          title: 'قراءة النص من الصور (OCR)',
          summary: 'حوّل الصورة أو الملف الممسوح إلى نص',
          desc: 'يقرأ النص من الصور والملفات الممسوحة ضوئيًا، على جهازك.',
        };
      case 'extra-file-change':
        return {
          title: 'Extra File Change',
          summary: 'صيغ صوت وفيديو نادرة',
          desc: 'يضيف إلى العجلة الصيغ التي لا يفتحها Windows، مثل OGG وOpus.',
        };
      default:
        return { title: id, summary: 'إضافة لبرنامج PinPane.', desc: 'إضافة لبرنامج PinPane.' };
    }
  },
  addonBack: 'كل الإضافات',
  addonFactDownload: 'حجم التنزيل',
  addonFactOnDisk: 'الحجم على القرص',
  addonFactMemoryClosed: 'الذاكرة وهي مغلقة',
  addonFactMemoryOpen: 'الذاكرة وهي تعمل',
  addonFactInternet: 'تتصل بالإنترنت؟',
  addonFactAccess: 'ما تصل إليه',
  addonFactFormats: 'الصيغ',
  addonNothing: 'صفر',
  addonNotYetTitle: 'ما لا تفعله بعد',
  addonGuideLater: 'يظهر الشرح بالخطوات حين تجهز الإضافة.',
  addonShortcutsTitle: 'الاختصارات',
  addonTrySample: 'جرّبها على ملف مثال',
  addonSampleFailed: 'تعذّر تنزيل ملف المثال. تحقّق من الاتصال ثم أعد المحاولة.',
  addonUntrusted: 'لم نتأكد أن قائمة الإضافات صادرة منّا، فلم يُثبَّت شيء. حدّث البرنامج ثم أعد المحاولة.',
  packStateLabel: (state) => {
    switch (state) {
      case 'notInstalled':
        return 'غير مثبّتة';
      case 'downloading':
        return 'جارٍ التثبيت';
      case 'installedIdle':
        return 'جاهزة';
      case 'running':
        return 'قيد التشغيل';
      case 'disabled':
        return 'معطّلة';
      case 'error':
        return 'خطأ';
    }
  },
  packProgressPhaseLabel: (phase) => {
    switch (phase) {
      case 'downloading':
        return 'جارٍ التنزيل...';
      case 'verifying':
        return 'التحقق من SHA-256...';
      case 'extracting':
        return 'فك الضغط والفحص...';
      case 'ready':
        return 'اكتمل التثبيت';
      case 'error':
        return 'فشل التثبيت';
    }
  },
  packInstallBtn: 'تثبيت',
  packUpdateBtn: 'تحديث',
  packUninstallBtn: 'إزالة',
  packEnableBtn: 'تفعيل',
  packDisableBtn: 'تعطيل',
  packStopBtn: 'إيقاف التشغيل',
  packComingSoonBadge: 'قريباً',
  packProgressStatus: (phase, dl, total) => {
    const base =
      phase === 'downloading'
        ? 'جارٍ التنزيل'
        : phase === 'verifying'
          ? 'التحقق من البصمة'
          : phase === 'extracting'
            ? 'فك الضغط والفحص'
            : phase === 'ready'
              ? 'جاهز'
              : 'خطأ';
    return total ? `${base}: ${dl} / ${total}` : `${base}: ${dl}`;
  },
  packPromptRequiredTitle: (packTitle) => `تحتاج إضافة «${packTitle}»`,
  packPromptDisabledTitle: (packTitle) => `إضافة «${packTitle}» معطّلة`,
  packPromptRequiredDesc:
    'بعد التثبيت نكمل ما كنت تفعله، دون إعادة تشغيل البرنامج.',
  packPromptDisabledDesc:
    'فعّلها لنكمل ما كنت تفعله.',
  packPromptInstallBtn: 'اعرف ما تفعله ثم ثبّتها',
  packPromptEnableBtn: 'تفعيل والمتابعة',
  packPromptInstallingBtn: 'جارٍ التجهيز...',
  packStoppedNotice: 'أُوقف التحويل.',
  packPromptManageBtn: 'إدارة الحزم',

  pdfToolNote: 'ملاحظة',
  pdfEditUnavailable: 'تحرير PDF إضافة قادمة، ولم تصدر لجهازك بعد. القراءة والبحث والنسخ تعمل.',
  pdfEdit: {
    toolbar: 'أدوات تعديل PDF',
    page: 'الصفحة الحالية',
    color: 'اللون',
    colorNames: ['أصفر', 'أخضر', 'أزرق', 'أحمر', 'أسود'],
    commands: {
      select: 'تحديد',
      content: 'تعديل النص والصور',
      form: 'تعبئة النموذج',
      highlight: 'تظليل النص',
      underline: 'خط تحت النص',
      strikeOut: 'شطب النص',
      draw: 'رسم حر',
      textBox: 'مربع نص',
      note: 'ملاحظة',
      erase: 'مسح تعليق',
      redact: 'حجب نهائي',
      rotatePage: 'تدوير الصفحة',
      pageUp: 'تقديم الصفحة',
      pageDown: 'تأخير الصفحة',
      deletePage: 'حذف الصفحة',
      sign: 'توقيع بالرسم أو بصورة',
      insertFile: 'إضافة ملف PDF بعد هذه الصفحة',
      extractPages: 'حفظ صفحات في ملف جديد',
      toWord: 'حفظ بصيغة Word',
    },
    hints: {
      select: 'اختر أداة، أو اسحب الصور المصغّرة لترتيب الصفحات.',
      content: 'اضغط سطرًا لتغيير كلماته، أو صورة لنقلها أو تكبيرها أو حذفها.',
      form: 'اكتب في الخانات واضغط المربعات. مفتاح Tab ينقلك إلى الخانة التالية.',
      highlight: 'حدّد النص بالفأرة فيُعلَّم مباشرة.',
      underline: 'حدّد النص بالفأرة فيُعلَّم مباشرة.',
      strikeOut: 'حدّد النص بالفأرة فيُعلَّم مباشرة.',
      draw: 'ارسم فوق الصفحة بالفأرة أو القلم.',
      textBox: 'اضغط مكان النص، أو اسحب لتحدد عرضه.',
      note: 'اضغط المكان الذي تريد الملاحظة فيه.',
      erase: 'اضغط التعليق الذي تريد مسحه.',
      redact: 'اسحب مربعًا فوق ما تريد حذفه من الملف نهائيًا، نصًا كان أو صورة. كل حرف يلمسه المربع يُحذف كاملًا.',
    },
    noText: 'هذه الصفحة بلا نص يمكن تحديده. استخدم الرسم الحر.',
    formPrograms: 'في هذا النموذج خانات تُحسب ببرنامج مكتوب داخله، ولا نشغّله. راجع المجاميع بنفسك.',
    placeholder: 'اكتب هنا...',
    add: 'إضافة',
    eraseThis: 'امسح هذا التعليق',
    lastPage: 'لا بد أن تبقى صفحة واحدة على الأقل.',
    imageHere: 'صورة',
    deleteImage: 'احذف الصورة',
    refused: {
      NO_TEXT_IN_DOCUMENT: 'لا يوجد نص في الملف، فقد يكون صورًا ممسوحة.',
      PDF_TEXT_TOO_LONG: 'النص الجديد أطول من مكانه في السطر. اختصره قليلًا.',
      PDF_TEXT_MIXED: 'في هذا السطر أكثر من لون أو حجم أو خط، فلا يمكن تعديله بلا تغيير شكله.',
      PDF_TEXT_SCANNED: 'هذه الصفحة صورة ممسوحة، والنص فيها مخفي خلف الصورة، فلا يمكن تعديله.',
      PDF_TEXT_VERSE: 'هذا السطر فيه آية بالرسم العثماني. لا نعيد كتابتها حتى لا يتغير تشكيلها.',
      PDF_TEXT_NO_LETTERS: 'في النص رموز لا يملكها أي خط متاح.',
      PDF_TEXT_UNREADABLE: 'لم نستطع قراءة هذا السطر من الملف بدقة، فتركناه كما هو.',
      PDF_IMAGE_FIXED: 'هذه الصورة جزء من رسم مركّب، فلا يمكن تعديلها وحدها.',
      PDF_REDACT_MARKED: 'في هذه الصفحة علامات حجب من برنامج آخر لم تُنفَّذ بعد. نفّذها أو احذفها في البرنامج الذي وضعها، ثم احجب هنا.',
      PDF_REDACT_UNSAFE: 'لا نستطيع أن نضمن حذف ما تحت المربع في هذه الصفحة، فلم نغيّر شيئًا.',
      PDF_INSERT_PROTECTED: 'الملف الذي اخترته محمي، فلا يمكن إضافة صفحاته.',
      PDF_INSERT_SIGNED: 'الملف الذي اخترته موقّع إلكترونيًا، وإضافة صفحاته تُبطل توقيعه، فلم نضفها.',
      PDF_INSERT_BROKEN: 'الملف الذي اخترته ليس PDF سليمًا.',
      PDF_FIELD_VALUE: 'هذه الخانة لا تقبل هذه القيمة. قد تطلب رقمًا أو تاريخًا أو طولًا محددًا.',
      PDF_PICTURE_BAD: 'تعذّرت قراءة هذه الصورة. جرّب صورة أخرى.',
      PDF_FIELD_LOCKED: 'صاحب النموذج أقفل هذه الخانة.',
      PDF_SAME_FILE: 'هذا هو الملف المفتوح نفسه. اختر اسمًا آخر حتى لا يُكتب فوقه.',
    },
    standInFont: (fonts) =>
      `الخط ${fonts.join('، ')} غير موجود على جهازك أو لا يسمح بالتضمين، فاستخدمنا خطًا قريبًا منه.`,
    protectedFile: 'هذا الملف محمي، فلا يمكن تعديله هنا. القراءة تعمل كالمعتاد.',
    signedFile: 'هذا الملف موقّع إلكترونيًا، وأي تعديل يُبطل التوقيع. لذلك لا يُعدَّل هنا.',
    redactedElsewhere: 'حُجب من الصفحة. وفي الملف فهرس أو تعليقات أو روابط أو مرفقات قد تحمل الكلام نفسه، فراجعها.',
    wordMade: 'حُفظ ملف Word. راجع شكله، فقد يختلف قليلًا عن الأصل.',
    redactedSave:
      'ما حجبته يُحذف من الملف المحفوظ ولا يعود، ولا نحتفظ بنسخة احتياطية منه. لكن أي نسخة أخرى عندك، ومنها ملفات ‎.bak القديمة، ما زالت تحمله.',
  },
  pdfPages: {
    title: 'حفظ صفحات في ملف جديد',
    onePart: 'صفحات أختارها، في ملف واحد',
    pagesLabel: (total) => `أرقام الصفحات من 1 إلى ${total}، مثل: 1-3, 5`,
    split: 'تقسيم الملف كله إلى عدة ملفات',
    sizeLabel: 'عدد الصفحات في كل ملف',
    wrong: (total) => `اكتب أرقامًا بين 1 و${total}.`,
    willMake: (files) => `عدد الملفات الجديدة: ${files}`,
    originalStays: 'ملفك الأصلي لا يتغير.',
    save: 'حفظ...',
    chooseFolder: 'اختيار المجلد...',
    made: (files) => (files === 1 ? 'حُفظت الصفحات في ملف جديد.' : `حُفظت الصفحات. عدد الملفات: ${files}`),
  },
  pdfSign: {
    title: 'توقيع الصفحة',
    ways: { saved: 'توقيعي المحفوظ', draw: 'أرسمه الآن', picture: 'صورة من جهازي' },
    drawHere: 'وقّع هنا بالفأرة أو القلم',
    preview: 'معاينة التوقيع',
    inks: ['حبر أسود', 'حبر أزرق'],
    clear: 'مسح',
    withoutPaper: 'أزل لون الورقة',
    remember: 'احفظه على هذا الجهاز لأستعمله مرة أخرى',
    forget: 'احذفه من الجهاز',
    noPicture: 'لم نجد توقيعًا في هذه الصورة. جرّب صورة أوضح، أو ألغِ إزالة لون الورقة.',
    notCertified: 'هذا توقيع مرئي، وليس شهادة رقمية تثبت هوية الموقّع.',
    place: 'ضعه في الصفحة',
  },
  pdfCopySelectionBtn: 'نسخ المحدد',

  pdfPasswordPromptTitle: 'ملف PDF محمي بكلمة مرور',
  pdfPasswordPromptDesc: (title) => `أدخل كلمة المرور لفتح "${title}"`,
  pdfPasswordPromptPlaceholder: 'كلمة المرور...',
  pdfPasswordPromptSubmit: 'فتح المستند',
  pdfPasswordWrongError: 'كلمة المرور غير صحيحة — حاول مجدداً.',
  pdfDiffToggleBtn: 'مقارنة بصرية',
  pdfDiffAnalyzing: 'جارٍ مقارنة الصفحات...',
  pdfDiffIdentical: 'الملفان متطابقان بصرياً 100%',
  pdfDiffChangedSummary: (changed, total) => `${changed} صفحة مختلفة من ${total}`,
  pdfDiffPrevBtn: 'الاختلاف السابق',
  pdfDiffNextBtn: 'الاختلاف التالي',
  pdfDiffOpacityLabel: 'شدة التظليل',
  pdfDiffPagePct: (pct) => `اختلاف الصفحة: ${pct}%`,

  splitViewToggle: 'تقسيم الشاشة',
  splitViewTooltip: 'تفعيل أو إغلاق عرض مستندين جنباً إلى جنب (Ctrl+\\)',
  openInSplitView: 'فتح في اللوحة الجانبية',
  swapPanes: 'تبديل اللوحتين',
  closeSplitView: 'إغلاق التقسيم',
  paneOneLabel: 'اللوحة 1',
  paneTwoLabel: 'اللوحة 2',
  splitEmptyTitle: 'اللوحة الجانبية فارغة',
  splitEmptySubtitle: 'افتح مستنداً هنا أو اختر من الملفات الأخيرة أو التبويبات المفتوحة للمقارنة جنباً إلى جنب.',
  splitSelectTabPlaceholder: 'اختر تبويباً...',
  splitSameDocEditingHint: 'هذا المستند مفتوح للتحرير في اللوحة الأخرى.',
};

const EN: UiStrings = {
  appName: 'PinPane',
  tagline: 'Floating Document & Reference Overlay',
  welcomeSubtitle: 'Drop any file here to pin it over your workspace, or open from disk.',
  openFile: 'Open Document',
  openFileShort: 'Open',
  openSettings: 'Settings',
  closeTab: 'Close tab',
  closeOtherTabs: 'Close Others',
  closeTabsToRight: 'Close to Right',
  dropCueTitle: 'Drop files here to open',
  dropCueSubtitle: 'Drag & drop one or multiple files',
  dropOverlayTitle: 'Drop to open',
  supportedSummary: 'PDF · Word · PowerPoint · Excel · CSV · Markdown · Images',
  recentFiles: 'Recent Files',
  clearRecent: 'Clear',

  search: 'Find',
  searchPlaceholder: 'Find in document, sheet, or text...',
  searchNoResults: '0 matches',
  searchSearching: 'Searching...',
  searchPrevMatch: 'Previous match',
  searchNextMatch: 'Next match',
  searchMatchOf: (current, total) => `${current} / ${total}`,
  close: 'Close',
  minimize: 'Minimize',
  maximize: 'Maximize',
  restore: 'Restore',
  fullscreen: 'Fullscreen (F11)',
  exitFullscreen: 'Exit Fullscreen (Esc)',
  alwaysOnTop: 'Always on Top (Alt+Shift+T)',
  alwaysOnTopShort: 'Always on Top',
  pinned: 'Pinned',
  pin: 'Pin',
  noActivate: 'No-Activate',
  noActivateHint: 'Avoid stealing keyboard focus from underlying apps',
  ghostMode: 'Ghost Click-Through Mode (Alt+Shift+G)',
  ghost: 'Ghost',
  opacity: 'Opacity',
  overlayPopoverTitle: 'Overlay & Opacity',
  windowPresets: 'Window Presets',
  moreActions: 'More actions',
  languageSwitch: 'Switch language / direction',
  languageSwitchShort: 'ع',
  languageChip: 'EN · LTR',
  windowControlsLabel: 'Window controls',
  revealChrome: 'Show top bar',
  ghostBanner: 'Ghost click-through enabled — clicks pass through (Alt+Shift+G to exit)',
  disableGhost: 'Exit Ghost',

  presets: {
    compact: { label: 'Compact Floating', hint: '420×560' },
    sideRight: { label: 'Side Right', hint: 'Right 50%' },
    sideLeft: { label: 'Side Left', hint: 'Left 50%' },
    standard: { label: 'Standard', hint: '1120×760' },
    maximized: { label: 'Maximized', hint: 'Fill Screen' },
    fullscreen: { label: 'Fullscreen', hint: 'F11' },
  },

  readyStatus: 'Ready',
  pageOfTotal: (current, total) => `Page ${current}/${total}`,
  gridDims: (rows, cols) => `${rows.toLocaleString('en-US')}×${cols.toLocaleString('en-US')}`,
  autoRtlShort: 'Auto RTL',
  autoLtrShort: 'Auto LTR',

  pdfToolbarLabel: 'Document controls',
  thumbnails: 'Thumbnails',
  viewContinuous: 'Continuous',
  viewSingle: 'Single',
  viewGrid: 'Grid',
  prevPage: 'Previous page',
  nextPage: 'Next page',
  pageJumpLabel: 'Jump to page',
  pageLabel: (page) => `Page ${page}`,
  fitWidth: 'Fit Width',
  fitPage: 'Fit Page',
  zoomOut: 'Zoom out',
  zoomIn: 'Zoom in',
  zoomPresetsLabel: 'Zoom & Fit options',
  rotate90: 'Rotate 90°',
  handPan: 'Hand pan (Hold Space + drag)',
  paperModeNormal: 'Paper: Normal',
  paperModeSepia: 'Paper: Sepia',
  paperModeNight: 'Paper: Night Invert',
  retry: 'Retry',
  frameLoadError: 'Unable to render page frame. Check PDFium runtime availability or file integrity.',
  matchBadge: 'Match',

  sheetTabsLabel: 'Sheets',
  rowsCount: (n) => `${n.toLocaleString('en-US')} rows`,
  colsCount: (n) => `${n.toLocaleString('en-US')} cols`,
  freezeTopRow: 'Freeze Row 1',
  denseRows: 'Dense',
  comfortableRows: 'Comfy',
  autoRtl: 'RTL',
  copyMarkdown: 'Copy MD',
  copyCsv: 'Copy CSV',
  copyCell: 'Copy',
  copiedMarkdown: 'Copied MD',
  copiedCsv: 'Copied CSV',
  copiedCell: 'Copied',
  copiedSelection: 'Range copied',
  loadingSheet: 'Loading spreadsheet...',
  selectedCell: 'Cell',
  emptySelection: 'Click or drag cells to inspect · Ctrl+C to copy',
  rangeStats: (count, sum, avg) => `Count ${count} · Sum ${sum} · Avg ${avg}`,

  loadingDocument: 'Loading document...',
  fontSize: 'Font size',
  decreaseFont: 'Decrease font size',
  increaseFont: 'Increase font size',
  readingMeasure: '72ch',
  fullWidth: 'Full',
  renderedView: 'Rendered',
  rawSourceView: 'Raw',
  dirAuto: 'Auto',
  dirRtl: 'RTL',
  dirLtr: 'LTR',
  linesCount: (n) => `${n.toLocaleString('en-US')} lines`,
  wordsCount: (n) => `${n.toLocaleString('en-US')} words`,
  copyCode: 'Copy',
  copiedCode: 'Copied',
  copyAllMarkdown: 'Copy Text',
  copiedAllMarkdown: 'Copied',
  legacyOfficeNotice: 'Legacy binary Office document (.doc/.ppt) — displaying extracted plain text.',
  blockedRemoteImage: (alt) => `Remote image blocked by offline CSP (${alt || 'image'})`,

  fitImage: 'Fit',
  actualSize: '100%',
  resetView: 'Reset',
  flipHorizontal: 'Flip Horizontal',
  flipVertical: 'Flip Vertical',
  bgCheckerDark: 'Background: Dark Check',
  bgCheckerLight: 'Background: Light Check',
  bgSolid: 'Background: Solid',

  settingsTitle: 'Settings',
  tabAppearance: 'Appearance',
  tabWindow: 'Window & Overlay',
  tabViewers: 'Document Viewers',
  tabPacks: 'Add-ons',
  tabShortcuts: 'Shortcuts',
  tabStorageUpdates: 'Storage & Updates',

  themeLabel: 'Theme',
  themeDark: 'Dark',
  themeLight: 'Light',
  themeSystem: 'System',
  languageLabel: 'Language & Direction',
  languageAr: 'العربية',
  languageEn: 'English',
  languageAuto: 'System',
  defaultPresetLabel: 'Startup Window Preset',
  defaultAlwaysOnTopLabel: 'Default Always on Top',
  defaultAlwaysOnTopDesc: 'Keep PinPane floating above other desktop windows at launch',
  defaultNoActivateLabel: 'Default No-Activate',
  defaultNoActivateDesc: 'Avoid stealing keyboard focus from your editor or browser',
  defaultOpacityLabel: 'Default Opacity',
  autoHideChromeLabel: 'Auto-Hide Chrome',
  autoHideChromeDesc: 'Fade out top bar when pointer leaves and reveal on top-edge hover',
  rememberBoundsLabel: 'Remember Window Bounds',
  rememberBoundsDesc: 'Restore window position and size across launches safely',

  sectionPdf: 'PDF & Converted Documents',
  sectionSheetsMarkdown: 'Sheets & Markdown',
  sectionOffice: 'Office Conversion',
  pdfViewModeLabel: 'Default Layout',
  pdfZoomModeLabel: 'Default Zoom Fit',
  pdfZoomModeCustom: 'Custom',
  pdfDefaultZoomLabel: 'Custom Zoom %',
  pdfShowThumbnailsLabel: 'Auto-Show Thumbnails',
  pdfShowThumbnailsDesc: 'Open thumbnail sidebar automatically when window width ≥ 640px',
  officeHiddenSlidesLabel: 'Include Hidden PPTX Slides',
  officeHiddenSlidesDesc: 'Include hidden slides when converting PowerPoint decks',
  officeXlsxScriptLabel: 'Excel UI Script',
  officeXlsxScriptLatin: 'Latin / Arabic',
  officeXlsxScriptHangul: 'Hangul',

  sheetAutoRtlLabel: 'Auto-RTL Spreadsheets',
  sheetAutoRtlDesc: 'Orient grids right-to-left when Arabic/Hebrew text is detected',
  sheetDenseRowsLabel: 'Dense Rows',
  sheetDenseRowsDesc: 'Use compact row height to fit more rows in view',
  markdownFontSizeLabel: 'Markdown Font Size',
  markdownSamplePreview: 'Preview: PinPane renders crisp typography in RTL & LTR (12345).',

  shortcutsGlobalTitle: 'Global Overlay Hotkeys',
  shortcutsWorkspaceTitle: 'Workspace & Viewer Navigation',
  globalShortcutItems: [
    { keys: 'Alt + Shift + P', desc: 'Show / hide PinPane from any app' },
    { keys: 'Alt + Shift + T', desc: 'Toggle Always on Top' },
    { keys: 'Alt + Shift + G', desc: 'Toggle Ghost click-through mode' },
    { keys: 'Alt + Shift + ↑ / ↓', desc: 'Adjust window opacity' },
  ],
  workspaceShortcutItems: [
    { keys: 'Ctrl + O', desc: 'Open document' },
    { keys: 'Ctrl + E', desc: 'Toggle Read / Edit mode' },
    { keys: 'Ctrl + S', desc: 'Save edits in Edit mode' },
    { keys: 'Ctrl + Shift + S', desc: 'Save As / export copy' },
    { keys: 'Ctrl + F', desc: 'Find in document, sheet, or editor' },
    { keys: 'Ctrl + H', desc: 'Find & Replace in text editor' },
    { keys: 'Ctrl + W', desc: 'Close active tab' },
    { keys: 'Ctrl + Tab', desc: 'Switch between tabs' },
    { keys: 'Ctrl + = / - / 0', desc: 'Zoom in, zoom out, or reset zoom' },
    { keys: 'Home / End', desc: 'Jump to first or last page' },
    { keys: 'F11', desc: 'Toggle Fullscreen' },
    { keys: 'Ctrl + Wheel', desc: 'Smooth zoom in PDF & Image viewers' },
    { keys: 'Ctrl + Alt + Wheel', desc: 'Adjust window opacity directly' },
    { keys: 'Esc', desc: 'Dismiss Find, Settings, or exit Fullscreen' },
  ],

  aboutTitle: 'About PinPane & Licences',
  aboutDesc:
    'Free and open-source software under the AGPL-3.0 licence, with no warranty. It is built with open-source libraries; all their licences are in one file.',
  sourceCodeLabel: 'Source code',
  openLicenses: 'Open the licences file',
  licensesMissing: 'This copy has no licences file. Find it with the source code.',
  storageTitle: 'Cache & Reset',
  officeCacheDesc: 'Converted DOCX/PPTX PDFs are cached locally for instant offline reopening.',
  clearOfficeCache: 'Clear Office Cache',
  clearingCache: 'Clearing...',
  cacheClearedMsg: (mb) => `Freed ${mb} MB of disk space.`,
  resetAllSettings: 'Reset All Settings',
  confirmReset: 'Confirm Reset?',
  cancel: 'Cancel',

  updatesTitle: 'Updates',
  currentVersionLabel: 'Installed',
  quickWheelTitle: 'Preview and conversion wheel',
  quickPacks: { 'office-engine': 'Office viewer', 'pdf-editor': 'PDF editor' },
  quickLeave: 'Cancel, change nothing',
  quickTrash: 'To the Recycle Bin',
  quickTrashAsk: 'Move to the Recycle Bin?',
  quickTrashYes: 'Move',
  quickTrashNo: 'Back',
  quickLocked: 'Password protected',
  quickCloudOnly: 'Stored online only',
  quickPreview: 'Preview',
  quickPreviewing: 'Preparing…',
  quickDone: 'Done',
  quickOpen: 'Open',
  quickReveal: 'Show in folder',
  quickFailed: 'Could not convert',
  quickErrorPassword: 'This file has a password. Open it in PinPane instead.',
  quickErrorNoText: 'No text found. The file may be a scan.',
  quickErrorTooLarge: 'The table is larger than Excel allows.',
  quickErrorTooLong: 'Too long to print as PDF. Try HTML.',
  quickErrorNotTable: 'This file is not a table, so Excel and CSV do not fit.',
  quickErrorToml: 'TOML cannot hold a bare list or an empty value.',
  quickErrorCodec: 'Windows has no decoder for this type. Microsoft Store may have one.',
  quickErrorGeneric: 'The file may be damaged or open in another app.',
  wheelSectionTitle: 'Quick wheel',
  wheelIntro:
    'Preview any file or change its format while you drag it, without opening PinPane. It works on your computer without internet, and it is part of the app, so there is nothing to install.',
  wheelStepsTitle: 'How to use it',
  wheelSteps: (key) => [
    `Start dragging one or more files from any folder, then press ${key} while you drag.`,
    'The wheel opens around the pointer, with a preview of the file in the middle.',
    'Drop the file on the format you want. A new file is saved next to the original, which does not change.',
    'To cancel, drop it on ✕ at the top. To delete it, drop it on the bin at the bottom; PinPane asks first.',
  ],
  wheelFormatsTitle: 'What it converts',
  wheelFormats: [
    ['PDF', 'PNG, JPG, WEBP, DOCX, Markdown, TXT'],
    ['PNG, JPG, WEBP, GIF, BMP, TIFF', 'PDF, PNG, JPG, WEBP'],
    ['XLSX', 'CSV, JSON, HTML, Markdown, PDF'],
    ['XLS, ODS, CSV', 'XLSX, PDF, JSON, HTML, Markdown'],
    ['Markdown, TXT', 'PDF, HTML'],
    ['DOCX, PPTX', 'PDF, PNG, JPG, TXT'],
  ],
  wheelOfficeNote:
    'Converting DOCX and PPTX, and XLSX to PDF, needs the Office file viewer add-on. PDF to Word needs the PDF editor add-on.',
  wheelOfficeOpen: 'Open the add-on page',
  wheelEnabledLabel: 'Turn on the quick wheel',
  wheelEnabledDesc: 'Drag a file and press the chosen key to preview it and pick a format',
  wheelTriggerLabel: 'Key that opens the wheel while dragging',
  wheelTriggerDesc: 'Any key or letter, or a side mouse button',
  wheelTriggerPress: 'Press it now…',
  wheelTriggerRefused: 'Windows cancels a drag with this button. Choose another.',
  wheelExtraFormatsLabel: 'Extra formats',
  wheelExtraFormatsDesc: 'Sound, video, camera pictures, SVG, YAML and other rare formats',
  runInBackgroundLabel: 'Keep running when the window is closed',
  runInBackgroundDesc: 'The wheel stays ready and PinPane sits next to the clock. Choose Quit there to exit',
  explorerMenuLabel: 'Add PinPane to the right-click menu',
  explorerMenuDesc: 'On Windows 11 it is under “Show more options”',
  explorerThumbnailsLabel: 'Show file content as its icon',
  explorerThumbnailsDesc: 'For Markdown, text, JSON, YAML, TOML and CSV files in File Explorer. Windows keeps these pictures on your PC',
  startWithSystemLabel: 'Start with Windows',
  startWithSystemDesc: 'Starts next to the clock without opening a window',
  wheelOfferText: 'New: drag any file and press Alt to preview or convert it. PinPane then stays next to the clock when you close the window.',
  wheelOfferEnable: 'Turn on',
  wheelOfferDismiss: 'Not now',
  quickConvertTo: (format) => `Convert to ${format}`,
  quickConverting: (format) => `Converting to ${format}`,
  quickNeedsPack: (format, pack) =>
    `${format}: needs the latest ${pack === 'pdf-editor' ? 'PDF editor' : 'Office file viewer'}`,
  quickMoreFiles: (count) => `and ${count} more`,
  quickFilesDone: (count) => `${count} files`,
  quickLettersMissing: 'The PDF does not say what some letters are. Look for the sign � in their place.',
  lettersMissing: (count) =>
    `The Word file was saved, but the PDF does not say what some of its letters are (${count} in all). Look for the sign � and fill them in from the original.`,
  wheelMouseButton: (button) => `Mouse ${button}`,
  autoCheckUpdatesLabel: 'Auto-Check on Launch',
  autoCheckUpdatesDesc: 'Checks signed releases on Yasir-Alazmi/PinPane quietly at startup',
  privateTokenDisclosure: 'Private Repo PAT Token (Optional)',
  privateTokenDesc:
    'Uses GitHub CLI (gh) automatically if logged in; otherwise paste a read-only token.',
  privateTokenPlaceholder: 'github_pat_...',
  saveToken: 'Save',
  clearToken: 'Clear',
  checkUpdatesNow: 'Check Now',
  checkingUpdates: 'Checking...',
  updateNow: 'Download & Install',
  installingUpdate: 'Installing...',
  updateDownloadingPct: (pct) => `Downloading ${pct}%...`,
  updateAvailableTitle: (version) => `Update Ready: v${version}`,
  updateUpToDate: 'You are on the latest version.',
  updateNoReleases: 'Connected to repository; no signed release is published yet.',
  updateAuthRequired: 'Private repository: sign in with gh auth login or add a read-only token.',
  updateErrorPrefix: 'Check failed:',
  updateAuthSource: (source) =>
    source === 'gh-cli'
      ? 'GitHub CLI'
      : source === 'settings'
        ? 'Local Token'
        : source === 'env'
          ? 'Env Token'
          : 'Public',
  updateBannerReady: (version) => `PinPane v${version} is ready`,
  dismiss: 'Later',

  readModeLabel: 'Read',
  editModeLabel: 'Edit',
  editModeTooltip: 'Toggle fast Read mode or Edit mode (Ctrl+E)',
  switchToEditMode: 'Switch to Edit Mode (Ctrl+E)',
  returnToReadMode: 'Return to Read Mode (Ctrl+E)',
  exitEditMode: 'Exit Edit',
  editToggleFromStatusHint: 'Edit mode active — click to return to Read mode (Ctrl+E)',
  editBadge: 'EDIT',
  unsavedBadge: 'UNSAVED',
  unsavedChanges: 'Unsaved changes',
  focusEditChip: 'Focus: Edit',
  saveChanges: 'Save',
  saveAsCopy: 'Save As...',
  saveAndSwitch: 'Save & Switch',
  discardChanges: 'Discard',
  keepEditing: 'Keep Editing',
  undoLabel: 'Undo (Ctrl+Z)',
  redoLabel: 'Redo (Ctrl+Y)',
  editModeReadyNotice: (format) => {
    const f = format.toLowerCase();
    if (f === 'xlsx' || f === 'xls' || f === 'ods' || f === 'csv') {
      return `Read-only for now (${format.toUpperCase()}) — spreadsheet editing will arrive in the “Excel editor” add-on.`;
    }
    if (f === 'image') {
      return `Read-only for now (${format.toUpperCase()}) — image editing is not available yet.`;
    }
    if (f === 'docx' || f === 'pptx' || f === 'doc' || f === 'ppt') {
      return `Read-only for now (${format.toUpperCase()}) — “office-engine” handles conversion/viewing; native Office editing arrives later.`;
    }
    return `Edit mode active (${format.toUpperCase()}) — format editing tools arrive in a dedicated pack soon.`;
  },
  openFilters: {
    all_supported: 'All Supported Documents',
    pdf: 'PDF Documents',
    sheets: 'Spreadsheets',
    text_md: 'Markdown & Text',
    office: 'Word & PowerPoint',
    images: 'Images',
    all_files: 'All Files',
  },
  unsavedTitleSingle: (title) => `Save changes to "${title}"?`,
  unsavedTitleMulti: (count) => `${count} open documents have unsaved edits`,
  unsavedSubtitle: 'Your edits will be lost if you close without saving.',
  saveSelected: 'Save Selected',
  dontSave: "Don't Save",
  restoreSessionLabel: 'Restore last open session on launch',
  restoreSessionDesc: 'Reopens previous tabs & viewports lazily (background tabs load on click)',
  clearSavedSession: 'Clear Saved Session',
  sessionClearedMsg: 'Saved session cleared.',
  sectionEditSafety: 'Editing & File Safety',
  editCreateBackupLabel: 'Create .bak backup before overwriting',
  editCreateBackupDesc: 'Preserves a sibling .bak copy on atomic save to guard original files',
  editBackupPolicyLabel: '.bak Backup Policy',
  editBackupPolicyDesc: 'Keep only the original .bak file or refresh .bak on every save',
  editBackupPolicyOnce: 'Original Once',
  editBackupPolicyEvery: 'Every Save',
  editConfirmDiscardLabel: 'Confirm before discarding unsaved edits',
  editConfirmDiscardDesc: 'Prompts before leaving Edit Mode or closing dirty tabs/window',
  editSaveModeLabel: 'Default Save Behavior',
  editSaveModeDesc: 'Ask whether to replace original or save a copy, or save directly in place',
  editSaveModeSafeCopy: 'Safe Copy & Ask',
  editSaveModeDirect: 'Direct Save',
  missingFileNotice: (path) => `Previously open file could not be found: ${path}`,

  savingLabel: 'Saving...',
  workingCopyBadge: 'WORKING COPY',
  workingCopyEditingHint: (format) => `Editing working copy (${format.toUpperCase()}) · original untouched until saved`,
  splitView: 'Split',
  sourceView: 'Source',
  previewView: 'Preview',
  wordWrapLabel: 'Word Wrap',
  formatJsonLabel: 'Format (Pretty)',
  minifyJsonLabel: 'Minify',
  jsonValidBadge: '✓ Valid JSON',
  jsonInvalidBadge: 'Invalid JSON',
  jumpToErrorLabel: 'Jump to Error',
  fmtHeading: 'Heading',
  fmtBold: 'Bold',
  fmtItalic: 'Italic',
  fmtStrike: 'Strikethrough',
  fmtInlineCode: 'Inline Code',
  fmtCodeBlock: 'Code Block',
  fmtLink: 'Link',
  fmtUl: 'Bullet List',
  fmtOl: 'Numbered List',
  fmtTask: 'Task List',
  fmtQuote: 'Quote',
  fmtTable: 'Markdown Table',
  saveDialogTitle: 'How would you like to save?',
  saveDialogWorkingCopyNote: 'Your edits live in a safe working copy — the original file is untouched.',
  saveReplaceOriginal: 'Replace Original File',
  saveReplaceOriginalDesc: 'Atomically overwrites the current file with backup protection',
  saveAsNewFile: 'Save As New File...',
  saveAsNewFileDesc: 'Writes a new file and switches this tab to it without modifying the original',
  saveExportFormat: 'Export in Another Format...',
  saveExportFormatDesc: 'Exports a copy (e.g. HTML or TXT) while keeping this tab unchanged',
  saveReadOnlyWarning: 'Original file is read-only on disk — choose Save As New File.',
  saveDirectModeHint: 'Direct Save enabled (Ctrl+S writes directly over the original file)',
  exportFormatSelectLabel: 'Target format',
  recoveryDraftNotice: 'An unsaved recovery draft from a previous session was found for this file.',
  recoveryDraftStaleNotice:
    "There's an older draft, and the file has changed since. If you restore it and save, it replaces what's in the file now.",
  draftWriteFailedToast: "Couldn't save the recovery draft. Save the file now.",
  updateBlockedDirtyNotice: 'Save or discard your changes first, then install the update.',
  restoreDraftBtn: 'Restore Draft',
  discardDraftBtn: 'Discard Draft',
  externalConflictNotice: 'This file was modified externally on disk while you were editing.',
  reloadFromDiskBtn: 'Reload from Disk',
  overwriteDiskBtn: 'Overwrite Disk',
  saveAsCopyBtn: 'Save As Copy',
  externalAutoReloadToast: 'Reloaded updated file from disk automatically (no local edits).',
  savedToast: 'Changes saved.',
  exportedToast: 'Exported copy saved.',
  invalidUtf8Notice: 'File is not valid UTF-8; open as Windows-1256 (Arabic) to avoid character loss.',
  openAsWindows1256Btn: 'Open as Windows-1256',
  encodingLossNotice: 'Content contains characters unsupported by the current encoding — save as UTF-8.',
  saveAsUtf8Btn: 'Save as UTF-8',
  fileTooLargeEditNotice: 'File exceeds the 32 MB full-buffer edit limit and remains read-only.',
  binaryFileEditNotice: 'File contains binary bytes (NUL) and cannot be edited as plain text.',
  fileLockedNotice: 'File is locked by another application — use Save As or retry.',

  packsMenuTitle: 'Add-ons',
  packsUpdatesReady: (count) => (count === 1 ? 'An add-on has an update' : `${count} add-ons have updates`),
  packsCoreBannerDesc:
    'The app opens PDF, pictures, sheets and Markdown by itself. Add-ons are for editing and large engines, and run only when needed.',
  packsUpcomingTitle: 'Coming later',
  packsRefreshBtn: 'Refresh Catalog',
  packsRefreshing: 'Refreshing...',
  packCatalogInfo: (id) => {
    switch (id) {
      case 'text-editor':
        return {
          title: 'Text and Markdown editor',
          summary: 'Edit Markdown and text files',
          desc: 'Comes with the app and loads only when you start editing.',
          formats: [
            ['Edits', 'MD, TXT, JSON, TOML, YAML, LOG, INI, CONF'],
          ],
          shortcuts: [
            ['Ctrl + E', 'Start editing, or return to reading'],
            ['Ctrl + S', 'Save'],
            ['Ctrl + Shift + S', 'Save as'],
            ['Ctrl + F', 'Find'],
            ['Ctrl + H', 'Find and replace'],
          ],
        };
      case 'office-engine':
        return {
          title: 'Office file viewer',
          summary: 'Shows Word and PowerPoint files',
          desc: 'Shows Word and PowerPoint files inside the app, even when Office is not installed on your computer. Excel sheets, PDFs and pictures are shown without this add-on.',
          formats: [
            ['Shows', 'DOCX, PPTX'],
            ['Shows only the text of', 'DOC, PPT'],
          ],
          steps: [
            'Install the add-on, then open a Word or PowerPoint file like any other file.',
            'Browse the pages and search inside them.',
          ],
          shortcuts: [
            ['Ctrl + F', 'Find in the document'],
            ['Ctrl + Wheel', 'Zoom in and out'],
            ['Home / End', 'First or last page'],
            ['Ctrl + \\', 'Show two files side by side'],
          ],
          memoryOpen: '30 to 280 MB while preparing the file, then it closes',
          internet: 'No, only to download it',
          access: 'The file you open',
          notYet: [
            'It does not edit the file; it only shows it.',
            'Complex documents may look slightly different from Word.',
          ],
        };
      case 'pdf-editor':
        return {
          title: 'PDF editor',
          summary: 'Edit the file, fill in its forms and sign it',
          desc: 'Edits the PDF itself: its text and pictures, in Arabic and English. It also fills in forms, places your signature, highlights, draws, and reorders, adds or splits off pages, takes out for good what you want hidden, and saves the file as a Word document.',
          formats: [
            ['Edits', 'PDF'],
            ['Turns a PDF into', 'DOCX'],
          ],
          steps: [
            'Open a PDF, then press Edit at the top of the page.',
            'Choose “Edit text and pictures” and press a line or a picture, or choose a highlight, drawing or note.',
            'In a form, type straight into its fields. Then press the signature button to draw yours or choose a picture of it, and drag it into place.',
            'Drag the thumbnails to reorder pages, or add the pages of another file, then save.',
            'To hide a name or a number before you send the file, choose “Redact for good” and drag a box over it. Saving takes it out of the file itself.',
          ],
          shortcuts: [
            ['Ctrl + E', 'Start editing, or return to reading'],
            ['X', 'Edit text and pictures'],
            ['F', 'Fill in the form'],
            ['H', 'Highlight'],
            ['U', 'Underline'],
            ['K', 'Strike out'],
            ['D', 'Draw'],
            ['T', 'Text box'],
            ['N', 'Note'],
            ['E', 'Eraser'],
            ['R', 'Redact for good'],
            ['V', 'Select'],
            ['Ctrl + Z / Ctrl + Y', 'Undo or redo'],
            ['Ctrl + S', 'Save'],
          ],
          internet: 'No, only to download it',
          access: 'The file you edit',
          notYet: [
            'Text changes one line at a time; extra words do not move to the next line.',
            'A line with more than one colour or font, and the text of scanned pages, cannot be changed.',
            'A signature is only a picture on the page, not a digital certificate.',
            'It does not run programs written inside forms.',
            'It does not edit password-protected or signed files.',
          ],
        };
      case 'sheet-editor':
        return {
          title: 'Excel editor',
          summary: 'Edit cells and formulas',
          desc: 'Writes into cells and saves the file in its own format. Viewing sheets already works without an add-on.',
        };
      case 'word-editor':
        return {
          title: 'Word editor',
          summary: 'Edit the document and save it',
          desc: 'Edits a Word document and saves it in its own format.',
        };
      case 'slides-editor':
        return {
          title: 'PowerPoint editor',
          summary: 'Edit slides and save them',
          desc: 'Edits text and pictures on slides and saves the presentation in its own format.',
        };
      case 'ocr':
        return {
          title: 'Read text from pictures (OCR)',
          summary: 'Turn a picture or a scan into text',
          desc: 'Reads text from pictures and scanned files, on your computer.',
        };
      case 'extra-file-change':
        return {
          title: 'Extra File Change',
          summary: 'Rare sound and video formats',
          desc: 'Adds formats Windows cannot open to the wheel, such as OGG and Opus.',
        };
      default:
        return { title: id, summary: 'An add-on for PinPane.', desc: 'An add-on for PinPane.' };
    }
  },
  addonBack: 'All add-ons',
  addonFactDownload: 'Download size',
  addonFactOnDisk: 'Size on disk',
  addonFactMemoryClosed: 'Memory while closed',
  addonFactMemoryOpen: 'Memory while working',
  addonFactInternet: 'Uses the internet?',
  addonFactAccess: 'What it can reach',
  addonFactFormats: 'Formats',
  addonNothing: 'None',
  addonNotYetTitle: 'What it does not do yet',
  addonGuideLater: 'The step-by-step guide appears when the add-on is ready.',
  addonShortcutsTitle: 'Shortcuts',
  addonTrySample: 'Try it on a sample file',
  addonSampleFailed: 'The sample file could not be downloaded. Check your connection and try again.',
  addonUntrusted: 'We could not confirm that the add-on list comes from us, so nothing was installed. Update the app and try again.',
  packStateLabel: (state) => {
    switch (state) {
      case 'notInstalled':
        return 'Not Installed';
      case 'downloading':
        return 'Installing';
      case 'installedIdle':
        return 'Ready';
      case 'running':
        return 'Running';
      case 'disabled':
        return 'Disabled';
      case 'error':
        return 'Error';
    }
  },
  packProgressPhaseLabel: (phase) => {
    switch (phase) {
      case 'downloading':
        return 'Downloading...';
      case 'verifying':
        return 'Verifying SHA-256...';
      case 'extracting':
        return 'Extracting & healthcheck...';
      case 'ready':
        return 'Ready';
      case 'error':
        return 'Failed';
    }
  },
  packInstallBtn: 'Install',
  packUpdateBtn: 'Update',
  packUninstallBtn: 'Uninstall',
  packEnableBtn: 'Enable',
  packDisableBtn: 'Disable',
  packStopBtn: 'Stop',
  packComingSoonBadge: 'Coming Soon',
  packProgressStatus: (phase, dl, total) => {
    const base =
      phase === 'downloading'
        ? 'Downloading'
        : phase === 'verifying'
          ? 'Verifying checksum'
          : phase === 'extracting'
            ? 'Extracting'
            : phase === 'ready'
              ? 'Ready'
              : 'Error';
    return total ? `${base}: ${dl} / ${total}` : `${base}: ${dl}`;
  },
  packPromptRequiredTitle: (packTitle) => `This needs the “${packTitle}” add-on`,
  packPromptDisabledTitle: (packTitle) => `The “${packTitle}” add-on is off`,
  packPromptRequiredDesc:
    'After installing, we continue what you were doing, without restarting the app.',
  packPromptDisabledDesc:
    'Turn it on and we continue what you were doing.',
  packPromptInstallBtn: 'See what it does, then install',
  packPromptEnableBtn: 'Enable & Continue',
  packPromptInstallingBtn: 'Installing...',
  packStoppedNotice: 'Conversion stopped.',
  packPromptManageBtn: 'Manage Packs',

  pdfToolNote: 'Sticky Note',
  pdfEditUnavailable: 'PDF editing is an add-on that is not out yet for this computer. Reading, search and copying work.',
  pdfEdit: {
    toolbar: 'PDF editing tools',
    page: 'Current page',
    color: 'Colour',
    colorNames: ['Yellow', 'Green', 'Blue', 'Red', 'Black'],
    commands: {
      select: 'Select',
      content: 'Edit text and pictures',
      form: 'Fill in the form',
      highlight: 'Highlight text',
      underline: 'Underline text',
      strikeOut: 'Strike out text',
      draw: 'Draw',
      textBox: 'Text box',
      note: 'Note',
      erase: 'Erase a comment',
      redact: 'Redact for good',
      rotatePage: 'Turn the page',
      pageUp: 'Move page up',
      pageDown: 'Move page down',
      deletePage: 'Delete the page',
      sign: 'Sign by drawing or with a picture',
      insertFile: 'Add a PDF after this page',
      extractPages: 'Save pages as a new file',
      toWord: 'Save as a Word document',
    },
    hints: {
      select: 'Choose a tool, or drag the thumbnails to reorder pages.',
      content: 'Click a line to change its words, or a picture to move, resize or delete it.',
      form: 'Type in the fields and click the boxes. Tab goes to the next field.',
      highlight: 'Select text with the mouse to mark it.',
      underline: 'Select text with the mouse to mark it.',
      strikeOut: 'Select text with the mouse to mark it.',
      draw: 'Draw on the page with the mouse or a pen.',
      textBox: 'Click where the text goes, or drag to set its width.',
      note: 'Click where the note goes.',
      erase: 'Click the comment you want to erase.',
      redact: 'Drag a box over the text or picture to take out of the file for good. A letter the box touches goes whole.',
    },
    noText: 'This page has no text to select. Use the drawing tool.',
    formPrograms: 'This form works out some fields with a program inside it, which we do not run. Check the totals yourself.',
    placeholder: 'Type here...',
    add: 'Add',
    eraseThis: 'Erase this comment',
    lastPage: 'At least one page has to stay.',
    imageHere: 'Picture',
    deleteImage: 'Delete the picture',
    refused: {
      NO_TEXT_IN_DOCUMENT: 'No text found. The file may be a scan.',
      PDF_TEXT_TOO_LONG: 'The new text is longer than its place in the line. Shorten it a little.',
      PDF_TEXT_MIXED:
        'This line has more than one colour, size or font, so changing it would change its look.',
      PDF_TEXT_SCANNED: 'This page is a scan with its text hidden behind the picture, so it cannot be changed.',
      PDF_TEXT_VERSE: 'This line holds a Quran verse. We do not write it again, to keep its signs exact.',
      PDF_TEXT_NO_LETTERS: 'The text has signs that no available font holds.',
      PDF_TEXT_UNREADABLE: 'We could not read this line from the file exactly, so we left it as it is.',
      PDF_IMAGE_FIXED: 'This picture is part of a larger drawing, so it cannot be changed alone.',
      PDF_REDACT_MARKED:
        'This page has redaction marks from another program that were never applied. Apply or delete them in that program, then redact here.',
      PDF_REDACT_UNSAFE: 'We cannot be sure that everything under the box would go on this page, so nothing was changed.',
      PDF_INSERT_PROTECTED: 'The file you chose is protected, so its pages cannot be added.',
      PDF_INSERT_SIGNED: 'The file you chose is signed, and adding its pages would break the signature, so we left it out.',
      PDF_INSERT_BROKEN: 'The file you chose is not a working PDF.',
      PDF_FIELD_VALUE: 'This field does not take that value. It may want a number, a date or a set length.',
      PDF_PICTURE_BAD: 'This picture could not be read. Try another one.',
      PDF_FIELD_LOCKED: 'The author of the form locked this field.',
      PDF_SAME_FILE: 'That is the open file itself. Choose another name so it is not overwritten.',
    },
    standInFont: (fonts) =>
      `${fonts.join(', ')} is not on your computer or may not be embedded, so we used a similar font.`,
    protectedFile: 'This file is protected, so it cannot be edited here. Reading works as usual.',
    signedFile: 'This file is signed, and any change would break the signature, so it is not edited here.',
    redactedElsewhere:
      'Taken off the page. The file also has bookmarks, comments, links or attachments that may hold the same words, so check them.',
    wordMade: 'The Word file was saved. Check its layout: it may differ a little from the original.',
    redactedSave:
      'What you redacted leaves the saved file for good, and we keep no backup of it. Any other copy you have, old .bak files included, still holds it.',
  },
  pdfPages: {
    title: 'Save pages as a new file',
    onePart: 'Pages I choose, in one file',
    pagesLabel: (total) => `Page numbers from 1 to ${total}, such as 1-3, 5`,
    split: 'Split the whole file into several',
    sizeLabel: 'Pages in each file',
    wrong: (total) => `Write numbers between 1 and ${total}.`,
    willMake: (files) => `New files: ${files}`,
    originalStays: 'Your original file does not change.',
    save: 'Save...',
    chooseFolder: 'Choose a folder...',
    made: (files) =>
      files === 1 ? 'The pages were saved as a new file.' : `The pages were saved in ${files} files.`,
  },
  pdfSign: {
    title: 'Sign the page',
    ways: { saved: 'My saved signature', draw: 'Draw it now', picture: 'A picture on my computer' },
    drawHere: 'Sign here with the mouse or a pen',
    preview: 'Preview of the signature',
    inks: ['Black ink', 'Blue ink'],
    clear: 'Clear',
    withoutPaper: 'Remove the paper colour',
    remember: 'Keep it on this computer to use again',
    forget: 'Delete it from this computer',
    noPicture: 'We found no signature in this picture. Try a clearer one, or keep the paper colour.',
    notCertified: 'This is a signature people can see, not a digital certificate that proves who signed.',
    place: 'Put it on the page',
  },
  pdfCopySelectionBtn: 'Copy Selection',

  pdfPasswordPromptTitle: 'Password-Protected PDF',
  pdfPasswordPromptDesc: (title) => `Enter password to open "${title}"`,
  pdfPasswordPromptPlaceholder: 'Password...',
  pdfPasswordPromptSubmit: 'Unlock & Open',
  pdfPasswordWrongError: 'Incorrect password — please try again.',
  pdfDiffToggleBtn: 'Visual Diff',
  pdfDiffAnalyzing: 'Comparing pages...',
  pdfDiffIdentical: 'Documents are 100% visually identical',
  pdfDiffChangedSummary: (changed, total) => `${changed} of ${total} page(s) differ`,
  pdfDiffPrevBtn: 'Previous Diff',
  pdfDiffNextBtn: 'Next Diff',
  pdfDiffOpacityLabel: 'Overlay',
  pdfDiffPagePct: (pct) => `Page diff: ${pct}%`,

  splitViewToggle: 'Split View',
  splitViewTooltip: 'Toggle side-by-side dual document view (Ctrl+\\)',
  openInSplitView: 'Open in Split View',
  swapPanes: 'Swap Panes',
  closeSplitView: 'Close Split',
  paneOneLabel: 'Pane 1',
  paneTwoLabel: 'Pane 2',
  splitEmptyTitle: 'Side Pane is Empty',
  splitEmptySubtitle: 'Open a document here, drop a file, or pick from recent files to compare side by side.',
  splitSelectTabPlaceholder: 'Select tab...',
  splitSameDocEditingHint: 'This document is currently being edited in the other pane.',
};

export function getStrings(locale: ResolvedLocale): UiStrings {
  return locale === 'ar' ? AR : EN;
}
