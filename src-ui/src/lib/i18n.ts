import type {
  LanguageMode,
  OpenFilterCategory,
  PackProgressPhase,
  PackRuntimeState,
  WindowPreset,
} from './types';

export type ResolvedLocale = 'ar' | 'en';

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
  packsCoreBannerTitle: string;
  packsCoreBannerDesc: string;
  packsAvailableTitle: string;
  packsUpcomingTitle: string;
  packsRefreshBtn: string;
  packsRefreshing: string;
  packsNoCatalogHint: string;
  packCatalogInfo: (id: string) => { title: string; desc: string; kindLabel: string };
  packStateLabel: (state: PackRuntimeState) => string;
  packProgressPhaseLabel: (phase: PackProgressPhase) => string;
  packInstallBtn: string;
  packUpdateBtn: string;
  packUninstallBtn: string;
  packEnableBtn: string;
  packDisableBtn: string;
  packStopBtn: string;
  packComingSoonBadge: string;
  packPidBadge: (pid: number) => string;
  packSizeOnDisk: (size: string) => string;
  packDownloadSize: (size: string) => string;
  packProgressStatus: (phase: PackProgressPhase, dl: string, total: string | null) => string;
  packPromptRequiredTitle: (packTitle: string) => string;
  packPromptDisabledTitle: (packTitle: string) => string;
  packPromptRequiredDesc: (packTitle: string) => string;
  packPromptDisabledDesc: (packTitle: string) => string;
  packPromptInstallBtn: string;
  packPromptEnableBtn: string;
  packPromptInstallingBtn: string;
  packPromptManageBtn: string;

  // PDF Studio (v0.4.0 + v0.5.0 Pro)
  pdfToolSelect: string;
  pdfToolEditText: string;
  pdfToolHighlight: string;
  pdfToolUnderline: string;
  pdfToolStrikeOut: string;
  pdfToolFreeText: string;
  pdfToolNote: string;
  pdfToolRect: string;
  pdfToolEllipse: string;
  pdfToolLine: string;
  pdfToolArrow: string;
  pdfToolInk: string;
  pdfToolImage: string;
  pdfToolSignature: string;
  pdfToolRedact: string;
  pdfToolEraser: string;
  pdfStrokeWidthLabel: string;
  pdfFontFamilyLabel: string;
  pdfFontSizeLabel: string;
  pdfTextColorLabel: string;
  pdfFillColorLabel: string;
  pdfFillTransparent: string;
  pdfFillAutoPaper: string;
  pdfFillCustom: string;
  pdfBorderLabel: string;
  pdfBorderNone: string;
  pdfBorderColorLabel: string;
  pdfOpacityLabel: string;
  pdfLineHeightLabel: string;
  pdfAlignLeft: string;
  pdfAlignCenter: string;
  pdfAlignRight: string;
  pdfDirAuto: string;
  pdfDirRtl: string;
  pdfDirLtr: string;
  pdfDuplicateItemBtn: string;
  pdfRestoreOriginalTextBtn: string;
  pdfEditTextHint: string;
  pdfTextDeletedBadge: string;
  pdfOcrBtn: string;
  pdfOcrRunning: string;
  pdfOcrAutoLang: string;
  pdfOcrScannedBanner: string;
  pdfOcrFoundToast: (count: number) => string;
  pdfOcrEmptyToast: string;
  pdfOcrUnavailableToast: string;
  pdfOcrEmbedSearchableLabel: string;
  pdfOcrEmbedSearchableActive: string;
  pdfSignatureTitle: string;
  pdfSignatureDrawTab: string;
  pdfSignatureTypeTab: string;
  pdfSignatureClearBtn: string;
  pdfSignatureInsertBtn: string;
  pdfSignatureTypePlaceholder: string;
  pdfSignatureSavedTitle: string;
  pdfRotatePageBtn: string;
  pdfMovePageUpBtn: string;
  pdfMovePageDownBtn: string;
  pdfDeletePageBtn: string;
  pdfDeleteLastPageGuard: string;
  pdfMergeFileBtn: string;
  pdfMergedPendingBadge: (count: number) => string;
  pdfFreeTextPlaceholder: string;
  pdfNotePlaceholder: string;
  pdfApplyTextBtn: string;
  pdfCommitHint: string;
  pdfFormBannerText: (count: number) => string;
  pdfFormFillBtn: string;
  pdfFormFlattenLabel: string;
  pdfOcrAllBtn: string;
  pdfOcrAllProgress: (cur: number, total: number) => string;
  pdfOcrAllDoneToast: (pages: number, lines: number) => string;
  pdfSearchRedactBtn: string;
  pdfSearchRedactPlaceholder: string;
  pdfSearchRedactCaseLabel: string;
  pdfSearchRedactWordLabel: string;
  pdfSearchRedactFindBtn: string;
  pdfSearchRedactApplyBtn: (count: number) => string;
  pdfSearchRedactEmpty: string;
  pdfCopySelectionBtn: string;
  pdfDeleteAnnBtn: string;
  pdfSavedToast: string;
  pdfSaveErrorToast: (detail: string) => string;

  // PDF Studio v0.6.1: Page Organizer, Preset Stamps, Watermark, Header/Footer
  pdfOrganizerBtn: string;
  pdfOrganizerTitle: string;
  pdfOrganizerHint: string;
  pdfOrganizerSelectAll: string;
  pdfOrganizerClearSel: string;
  pdfOrganizerSelectedCount: (count: number) => string;
  pdfOrganizerRotateSel: string;
  pdfOrganizerDuplicateSel: string;
  pdfOrganizerInsertBlankBtn: string;
  pdfOrganizerBlankA4: string;
  pdfOrganizerBlankLetter: string;
  pdfOrganizerBlankMatch: string;
  pdfOrganizerDeleteSel: string;
  pdfOrganizerExtractBtn: string;
  pdfOrganizerExtractToast: (count: number, path: string) => string;
  pdfOrganizerSplitBtn: string;
  pdfOrganizerSplitEveryN: string;
  pdfOrganizerSplitCustomRanges: string;
  pdfOrganizerSplitEveryNLabel: string;
  pdfOrganizerSplitRangesPlaceholder: string;
  pdfOrganizerSplitPreview: (parts: number) => string;
  pdfOrganizerSplitRunBtn: string;
  pdfOrganizerSplitToast: (parts: number) => string;
  pdfOrganizerDiskNote: string;
  pdfOrganizerBlankBadge: string;
  pdfOrganizerCopyBadge: string;
  pdfOrganizerDoneBtn: string;
  pdfStampsBtn: string;
  pdfStampsLangAr: string;
  pdfStampsLangEn: string;
  pdfStampsLangBoth: string;
  pdfStampsIncludeDate: string;
  pdfWatermarkBtn: string;
  pdfWatermarkTextPlaceholder: string;
  pdfWatermarkSizeLabel: string;
  pdfWatermarkOpacityLabel: string;
  pdfWatermarkAngleLabel: string;
  pdfWatermarkRangeLabel: string;
  pdfRangeAll: string;
  pdfRangeCurrent: string;
  pdfRangeCustom: string;
  pdfRangeCustomPlaceholder: string;
  pdfWatermarkApplyBtn: string;
  pdfWatermarkClearBtn: string;
  pdfHeaderFooterBtn: string;
  pdfHfHeaderLeft: string;
  pdfHfHeaderCenter: string;
  pdfHfHeaderRight: string;
  pdfHfFooterLeft: string;
  pdfHfFooterCenter: string;
  pdfHfFooterRight: string;
  pdfHfStartNumLabel: string;
  pdfHfMarginLabel: string;
  pdfHfPresetAr: string;
  pdfHfPresetEn: string;
  pdfHfPresetNum: string;
  pdfHfApplyBtn: string;
  pdfHfClearBtn: string;

  // PDF Studio v0.6.2: Export Images, Compress, AES-256 Security, Visual PDF Diff
  pdfExportImgBtn: string;
  pdfExportImgRunBtn: string;
  pdfExportImgToast: (count: number) => string;
  pdfCompressBtn: string;
  pdfCompressLossless: string;
  pdfCompressBalanced: string;
  pdfCompressCompact: string;
  pdfCompressCopyBtn: string;
  pdfCompressInPlaceBtn: string;
  pdfCompressToast: (beforeMb: string, afterMb: string, pct: number) => string;
  pdfSecurityBtn: string;
  pdfProtectTitle: string;
  pdfProtectPasswordPlaceholder: string;
  pdfProtectConfirmPlaceholder: string;
  pdfProtectOwnerPlaceholder: string;
  pdfProtectMismatchError: string;
  pdfProtectAllowPrint: string;
  pdfProtectAllowCopy: string;
  pdfProtectAllowModify: string;
  pdfProtectSaveBtn: string;
  pdfProtectToast: (path: string) => string;
  pdfUnlockTitle: string;
  pdfUnlockPasswordPlaceholder: string;
  pdfUnlockSaveBtn: string;
  pdfUnlockToast: (path: string) => string;
  pdfPasswordPromptTitle: string;
  pdfPasswordPromptDesc: (title: string) => string;
  pdfPasswordPromptPlaceholder: string;
  pdfPasswordPromptSubmit: string;
  pdfPasswordWrongError: string;
  pdfDiffToggleBtn: string;
  pdfCompareFileBtn: string;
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
  tabPacks: 'الحزم والإضافات',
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
      return `وضع القراءة حالياً (${format.toUpperCase()}) — تحرير الجداول سيصل عبر حزمة «محرر الجداول (sheet-editor)» القادمة.`;
    }
    if (f === 'image') {
      return `وضع القراءة حالياً (${format.toUpperCase()}) — أدوات تعديل وتعليق الصور ستصل عبر حزمة «استوديو الصور (image-studio)» القادمة.`;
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

  packsMenuTitle: 'الحزم الإضافية',
  packsCoreBannerTitle: 'نواة خفيفة وحزم عند الطلب',
  packsCoreBannerDesc:
    'تبقى نواة PinPane خفيفة وسريعة لقراءة PDF والصور والجداول وMarkdown، بينما تُنزَّل المحركات الثقيلة وأدوات التحرير وتُشغَّل عند الحاجة فقط.',
  packsAvailableTitle: 'الحزم النشطة والمتوفرة',
  packsUpcomingTitle: 'حزم قادمة',
  packsRefreshBtn: 'تحديث القائمة',
  packsRefreshing: 'جارٍ التحديث...',
  packsNoCatalogHint: 'تحقّق من الاتصال لتحديث بيانات النسخة البعيدة.',
  packCatalogInfo: (id) => {
    switch (id) {
      case 'text-editor':
        return {
          title: 'محرر النصوص وMarkdown',
          desc: 'محرر CodeMirror 6 المدمج لملفات Markdown والنصوص وJSON/YAML — يُحمَّل عند دخول وضع التحرير فقط.',
          kindLabel: 'مدمج عند الطلب',
        };
      case 'office-engine':
        return {
          title: 'محرك مستندات Office (DOCX / PPTX)',
          desc: 'عملية جانبية منفصلة لتحويل عروض PowerPoint ومستندات Word بدقة دون زيادة حجم النواة أو ذاكرتها.',
          kindLabel: 'حزمة خارجية مستقلة',
        };
      case 'pdf-studio':
        return {
          title: 'استوديو PDF',
          desc: 'عملية جانبية منفصلة لتظليل وتعليق صفحات PDF، إضافة نصوص عربية وإنجليزية، الرسم الحر، تدوير/حذف/ترتيب ودمج الصفحات.',
          kindLabel: 'حزمة خارجية مستقلة',
        };
      case 'sheet-editor':
        return {
          title: 'محرر الجداول (CSV / XLSX)',
          desc: 'تعديل الخلايا، الصيغ السريعة، وحفظ الجداول بأمان.',
          kindLabel: 'قريباً',
        };
      case 'image-studio':
        return {
          title: 'استوديو الصور',
          desc: 'قص وتدوير وتعليق الصور والتقاط الشاشة مباشرة.',
          kindLabel: 'قريباً',
        };
      case 'format-converter':
        return {
          title: 'محوّل الصيغ الشامل',
          desc: 'تحويل متبادل بين PDF وMarkdown والصور والجداول.',
          kindLabel: 'قريباً',
        };
      default:
        return {
          title: id,
          desc: 'حزمة إضافية لـ PinPane.',
          kindLabel: 'حزمة',
        };
    }
  },
  packStateLabel: (state) => {
    switch (state) {
      case 'notInstalled':
        return 'غير مثبّتة';
      case 'downloading':
        return 'جارٍ التثبيت';
      case 'installedIdle':
        return 'جاهزة (خاملة)';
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
  packPidBadge: (pid) => `PID ${pid}`,
  packSizeOnDisk: (size) => `الحجم على القرص: ${size}`,
  packDownloadSize: (size) => `حجم التنزيل: ${size}`,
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
  packPromptRequiredTitle: (packTitle) => `يتطلب هذا الإجراء حزمة «${packTitle}»`,
  packPromptDisabledTitle: (packTitle) => `حزمة «${packTitle}» معطّلة حالياً`,
  packPromptRequiredDesc: (packTitle) =>
    `لفتح هذا الملف أو استخدام هذه الميزة، ثبّت حزمة «${packTitle}» بنقرة واحدة دون إعادة تشغيل النواة.`,
  packPromptDisabledDesc: (packTitle) =>
    `قم بإعادة تفعيل حزمة «${packTitle}» للمتابعة تلقائياً.`,
  packPromptInstallBtn: 'تثبيت والمتابعة',
  packPromptEnableBtn: 'تفعيل والمتابعة',
  packPromptInstallingBtn: 'جارٍ التجهيز...',
  packPromptManageBtn: 'إدارة الحزم',

  pdfToolSelect: 'تحديد',
  pdfToolEditText: 'تحرير النص',
  pdfToolHighlight: 'تظليل',
  pdfToolUnderline: 'تسطير',
  pdfToolStrikeOut: 'شطب',
  pdfToolFreeText: 'إضافة نص',
  pdfToolNote: 'ملاحظة',
  pdfToolRect: 'مستطيل',
  pdfToolEllipse: 'دائرة',
  pdfToolLine: 'خط',
  pdfToolArrow: 'سهم',
  pdfToolInk: 'قلم حر',
  pdfToolImage: 'صورة',
  pdfToolSignature: 'توقيع',
  pdfToolRedact: 'طمس دائم',
  pdfToolEraser: 'ممحاة',
  pdfStrokeWidthLabel: 'السماكة',
  pdfFontFamilyLabel: 'نوع الخط',
  pdfFontSizeLabel: 'حجم الخط',
  pdfTextColorLabel: 'لون النص / الرسم',
  pdfFillColorLabel: 'الخلفية / التعبئة',
  pdfFillTransparent: 'شفاف',
  pdfFillAutoPaper: 'لون الورقة',
  pdfFillCustom: 'لون مخصص',
  pdfBorderLabel: 'إطار',
  pdfBorderNone: 'بلا إطار',
  pdfBorderColorLabel: 'لون الإطار',
  pdfOpacityLabel: 'الشفافية',
  pdfLineHeightLabel: 'تباعد الأسطر',
  pdfAlignLeft: 'محاذاة لليسار',
  pdfAlignCenter: 'توسيط',
  pdfAlignRight: 'محاذاة لليمين',
  pdfDirAuto: 'اتجاه تلقائي',
  pdfDirRtl: 'عربي RTL',
  pdfDirLtr: 'إنجليزي LTR',
  pdfDuplicateItemBtn: 'تكرار (Ctrl+D)',
  pdfRestoreOriginalTextBtn: 'استعادة النص الأصلي',
  pdfEditTextHint: 'انقر فوق أي نص في الصفحة لتحريره مباشرة',
  pdfTextDeletedBadge: 'تم حذف النص',
  pdfOcrBtn: 'OCR',
  pdfOcrRunning: 'جارٍ التعرّف...',
  pdfOcrAutoLang: 'تلقائي (عربي + إنجليزي)',
  pdfOcrScannedBanner: 'صفحة مصوّرة — انقر OCR للتعرّف على النص وتعديله',
  pdfOcrFoundToast: (count) => `تم التعرّف على ${count} سطر نصي قابل للتعديل والبحث.`,
  pdfOcrEmptyToast: 'لم يتم العثور على نص واضح في هذه الصفحة.',
  pdfOcrUnavailableToast: 'محرك OCR المدمج بالنظام غير متوفر على هذا الجهاز.',
  pdfOcrEmbedSearchableLabel: 'تضمين للبحث',
  pdfOcrEmbedSearchableActive: 'سيُحفظ نص OCR للبحث (Ctrl+F)',
  pdfSignatureTitle: 'إدراج توقيع إلكتروني',
  pdfSignatureDrawTab: 'رسم التوقيع',
  pdfSignatureTypeTab: 'كتابة التوقيع',
  pdfSignatureClearBtn: 'مسح',
  pdfSignatureInsertBtn: 'إدراج التوقيع',
  pdfSignatureTypePlaceholder: 'اكتب اسمك هنا...',
  pdfSignatureSavedTitle: 'التوقيعات المحفوظة',
  pdfRotatePageBtn: 'تدوير الصفحة 90°',
  pdfMovePageUpBtn: 'نقل الصفحة للأعلى',
  pdfMovePageDownBtn: 'نقل الصفحة للأسفل',
  pdfDeletePageBtn: 'حذف الصفحة الحالية',
  pdfDeleteLastPageGuard: 'لا يمكن حذف آخر صفحة متبقية في ملف PDF.',
  pdfMergeFileBtn: 'دمج PDF...',
  pdfMergedPendingBadge: (count) => `دمج +${count}`,
  pdfFreeTextPlaceholder: 'اكتب النص هنا...',
  pdfNotePlaceholder: 'اكتب ملاحظة...',
  pdfApplyTextBtn: 'إدراج',
  pdfCommitHint: 'Ctrl+Enter للحفظ',
  pdfFormBannerText: (count) => `يحتوي هذا المستند على نموذج تفاعلي (${count} حقل)`,
  pdfFormFillBtn: 'تعبئة النموذج',
  pdfFormFlattenLabel: 'تثبيت الحقول (Flatten)',
  pdfOcrAllBtn: 'OCR الكل',
  pdfOcrAllProgress: (cur, total) => `OCR ${cur}/${total}`,
  pdfOcrAllDoneToast: (pages, lines) => `اكتمل OCR لـ ${pages} صفحة (${lines} سطر نصي قابل للبحث).`,
  pdfSearchRedactBtn: 'بحث وطمس',
  pdfSearchRedactPlaceholder: 'ابحث عن كلمة أو رقم لطمسه...',
  pdfSearchRedactCaseLabel: 'حساس للأحرف',
  pdfSearchRedactWordLabel: 'كلمة كاملة',
  pdfSearchRedactFindBtn: 'بحث',
  pdfSearchRedactApplyBtn: (count) => `طمس المحدد (${count})`,
  pdfSearchRedactEmpty: 'لا توجد نتائج مطابقة.',
  pdfCopySelectionBtn: 'نسخ المحدد',
  pdfDeleteAnnBtn: 'حذف العنصر',
  pdfSavedToast: 'تم حفظ تعديلات PDF بنجاح.',
  pdfSaveErrorToast: (detail) => `تعذّر حفظ تعديلات PDF: ${detail}`,

  pdfOrganizerBtn: 'تنظيم الصفحات',
  pdfOrganizerTitle: 'منظّم صفحات PDF',
  pdfOrganizerHint: 'اسحب الصفحات لإعادة الترتيب · Ctrl/Shift للتحديد المتعدد',
  pdfOrganizerSelectAll: 'تحديد الكل',
  pdfOrganizerClearSel: 'إلغاء التحديد',
  pdfOrganizerSelectedCount: (count) => `${count} محدد`,
  pdfOrganizerRotateSel: 'تدوير +90°',
  pdfOrganizerDuplicateSel: 'تكرار',
  pdfOrganizerInsertBlankBtn: 'صفحة فارغة',
  pdfOrganizerBlankA4: 'A4 عمودي',
  pdfOrganizerBlankLetter: 'Letter',
  pdfOrganizerBlankMatch: 'مطابق للحالية',
  pdfOrganizerDeleteSel: 'حذف',
  pdfOrganizerExtractBtn: 'استخراج...',
  pdfOrganizerExtractToast: (count, path) => `تم استخراج ${count} صفحة إلى: ${path}`,
  pdfOrganizerSplitBtn: 'تقسيم PDF',
  pdfOrganizerSplitEveryN: 'كل N صفحات',
  pdfOrganizerSplitCustomRanges: 'نطاقات مخصصة',
  pdfOrganizerSplitEveryNLabel: 'صفحات/ملف',
  pdfOrganizerSplitRangesPlaceholder: 'مثال: 1-3, 4-6, 7',
  pdfOrganizerSplitPreview: (parts) => `${parts} ملفات ناتجة`,
  pdfOrganizerSplitRunBtn: 'اختيار مجلد وتقسيم...',
  pdfOrganizerSplitToast: (parts) => `تم تقسيم المستند بنجاح إلى ${parts} ملفات PDF.`,
  pdfOrganizerDiskNote: 'الاستخراج والتقسيم يقرآن من الملف المحفوظ على القرص (احفظ أولاً لتضمين الصفحات المضافة).',
  pdfOrganizerBlankBadge: 'فارغة',
  pdfOrganizerCopyBadge: 'نسخة',
  pdfOrganizerDoneBtn: 'تم',
  pdfStampsBtn: 'أختام',
  pdfStampsLangAr: 'عربي',
  pdfStampsLangEn: 'EN',
  pdfStampsLangBoth: 'مزدوج',
  pdfStampsIncludeDate: 'تضمين التاريخ',
  pdfWatermarkBtn: 'علامة مائية',
  pdfWatermarkTextPlaceholder: 'نص العلامة المائية (مثل: سري — CONFIDENTIAL)',
  pdfWatermarkSizeLabel: 'الحجم',
  pdfWatermarkOpacityLabel: 'الشفافية',
  pdfWatermarkAngleLabel: 'الزاوية',
  pdfWatermarkRangeLabel: 'الصفحات',
  pdfRangeAll: 'الكل',
  pdfRangeCurrent: 'الحالية',
  pdfRangeCustom: 'مخصص',
  pdfRangeCustomPlaceholder: '1-3, 5',
  pdfWatermarkApplyBtn: 'تطبيق',
  pdfWatermarkClearBtn: 'إزالة',
  pdfHeaderFooterBtn: 'ترقيم/رأس',
  pdfHfHeaderLeft: 'رأس يسار',
  pdfHfHeaderCenter: 'رأس وسط',
  pdfHfHeaderRight: 'رأس يمين',
  pdfHfFooterLeft: 'تذييل يسار',
  pdfHfFooterCenter: 'تذييل وسط (مثل: صفحة {page} من {total})',
  pdfHfFooterRight: 'تذييل يمين',
  pdfHfStartNumLabel: 'يبدأ من',
  pdfHfMarginLabel: 'الهامش',
  pdfHfPresetAr: 'صفحة {page} من {total}',
  pdfHfPresetEn: 'Page {page} of {total}',
  pdfHfPresetNum: '{page}',
  pdfHfApplyBtn: 'تطبيق',
  pdfHfClearBtn: 'إزالة',

  pdfExportImgBtn: 'تصدير صور',
  pdfExportImgRunBtn: 'اختيار مجلد وتصدير...',
  pdfExportImgToast: (count) => `تم تصدير ${count} صفحة كصور بنجاح.`,
  pdfCompressBtn: 'ضغط PDF',
  pdfCompressLossless: 'بدون فقدان',
  pdfCompressBalanced: 'متوازن (موصى به)',
  pdfCompressCompact: 'أقصى ضغط',
  pdfCompressCopyBtn: 'حفظ نسخة مضغوطة...',
  pdfCompressInPlaceBtn: 'ضغط الملف الحالي',
  pdfCompressToast: (beforeMb, afterMb, pct) =>
    `تم الضغط بنجاح: ${beforeMb} ← ${afterMb} (توفير ${pct}%).`,
  pdfSecurityBtn: 'حماية / قفل',
  pdfProtectTitle: 'قفل بكلمة مرور (AES-256)',
  pdfProtectPasswordPlaceholder: 'كلمة مرور الفتح...',
  pdfProtectConfirmPlaceholder: 'تأكيد كلمة المرور...',
  pdfProtectOwnerPlaceholder: 'كلمة مرور المالك (اختياري)',
  pdfProtectMismatchError: 'كلمتا المرور غير متطابقتين.',
  pdfProtectAllowPrint: 'السماح بالطباعة',
  pdfProtectAllowCopy: 'السماح بنسخ النص',
  pdfProtectAllowModify: 'السماح بالتعديل',
  pdfProtectSaveBtn: 'حفظ نسخة محمية...',
  pdfProtectToast: (path) => `تم حفظ النسخة المحمية (AES-256): ${path}`,
  pdfUnlockTitle: 'فك قفل PDF (إزالة كلمة المرور)',
  pdfUnlockPasswordPlaceholder: 'كلمة المرور الحالية...',
  pdfUnlockSaveBtn: 'حفظ نسخة بدون قفل...',
  pdfUnlockToast: (path) => `تم فك القفل وحفظ النسخة المفتوحة: ${path}`,
  pdfPasswordPromptTitle: 'ملف PDF محمي بكلمة مرور',
  pdfPasswordPromptDesc: (title) => `أدخل كلمة المرور لفتح "${title}"`,
  pdfPasswordPromptPlaceholder: 'كلمة المرور...',
  pdfPasswordPromptSubmit: 'فتح المستند',
  pdfPasswordWrongError: 'كلمة المرور غير صحيحة — حاول مجدداً.',
  pdfDiffToggleBtn: 'مقارنة بصرية',
  pdfCompareFileBtn: 'مقارنة PDF...',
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
  tabPacks: 'Packs & Add-ons',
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
      return `Read-only for now (${format.toUpperCase()}) — spreadsheet editing arrives in the upcoming “sheet-editor” pack.`;
    }
    if (f === 'image') {
      return `Read-only for now (${format.toUpperCase()}) — image markup and editing arrive in the upcoming “image-studio” pack.`;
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

  packsMenuTitle: 'Feature Packs',
  packsCoreBannerTitle: 'Lean Core + On-Demand Packs',
  packsCoreBannerDesc:
    'PinPane Core stays tiny and instant for PDF, Images, Sheets, and Markdown reading. Heavy engines and editors download and run strictly on demand.',
  packsAvailableTitle: 'Available & Installed Packs',
  packsUpcomingTitle: 'Upcoming Packs',
  packsRefreshBtn: 'Refresh Catalog',
  packsRefreshing: 'Refreshing...',
  packsNoCatalogHint: 'Refresh catalog when online to fetch remote versions.',
  packCatalogInfo: (id) => {
    switch (id) {
      case 'text-editor':
        return {
          title: 'Text & Markdown Editor',
          desc: 'Built-in CodeMirror 6 editor for Markdown, text, and JSON/YAML — lazily loaded only when entering Edit Mode.',
          kindLabel: 'Built-in Lazy',
        };
      case 'office-engine':
        return {
          title: 'Office Document Engine (DOCX / PPTX)',
          desc: 'Isolated sidecar process for PowerPoint & Word conversion without inflating Core startup size or RAM.',
          kindLabel: 'On-Demand Sidecar',
        };
      case 'pdf-studio':
        return {
          title: 'PDF Studio',
          desc: 'Isolated sidecar for highlighting, Arabic/English FreeText stamps, sticky notes, freehand ink, page rotate/reorder/delete, and PDF merge.',
          kindLabel: 'On-Demand Sidecar',
        };
      case 'sheet-editor':
        return {
          title: 'Spreadsheet Editor (CSV / XLSX)',
          desc: 'Live cell editing, formulas, and atomic table saving.',
          kindLabel: 'Coming Soon',
        };
      case 'image-studio':
        return {
          title: 'Image Studio',
          desc: 'Crop, rotate, markup annotations, and instant capture.',
          kindLabel: 'Coming Soon',
        };
      case 'format-converter':
        return {
          title: 'Universal Converter',
          desc: 'Convert documents across PDF, Markdown, images, and sheets.',
          kindLabel: 'Coming Soon',
        };
      default:
        return {
          title: id,
          desc: 'PinPane modular capability pack.',
          kindLabel: 'Pack',
        };
    }
  },
  packStateLabel: (state) => {
    switch (state) {
      case 'notInstalled':
        return 'Not Installed';
      case 'downloading':
        return 'Installing';
      case 'installedIdle':
        return 'Ready (Idle)';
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
  packPidBadge: (pid) => `PID ${pid}`,
  packSizeOnDisk: (size) => `Installed: ${size}`,
  packDownloadSize: (size) => `Download: ${size}`,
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
  packPromptRequiredTitle: (packTitle) => `“${packTitle}” pack is required`,
  packPromptDisabledTitle: (packTitle) => `“${packTitle}” pack is disabled`,
  packPromptRequiredDesc: (packTitle) =>
    `Install the “${packTitle}” pack with one click to continue without inflating Core.`,
  packPromptDisabledDesc: (packTitle) =>
    `Re-enable the “${packTitle}” pack to automatically resume this action.`,
  packPromptInstallBtn: 'Install & Continue',
  packPromptEnableBtn: 'Enable & Continue',
  packPromptInstallingBtn: 'Installing...',
  packPromptManageBtn: 'Manage Packs',

  pdfToolSelect: 'Select',
  pdfToolEditText: 'Edit Text',
  pdfToolHighlight: 'Highlight',
  pdfToolUnderline: 'Underline',
  pdfToolStrikeOut: 'Strikeout',
  pdfToolFreeText: 'Add Text',
  pdfToolNote: 'Sticky Note',
  pdfToolRect: 'Rectangle',
  pdfToolEllipse: 'Ellipse',
  pdfToolLine: 'Line',
  pdfToolArrow: 'Arrow',
  pdfToolInk: 'Ink Pen',
  pdfToolImage: 'Image',
  pdfToolSignature: 'Signature',
  pdfToolRedact: 'Redact',
  pdfToolEraser: 'Eraser',
  pdfStrokeWidthLabel: 'Stroke',
  pdfFontFamilyLabel: 'Font Family',
  pdfFontSizeLabel: 'Font Size',
  pdfTextColorLabel: 'Text / Stroke Color',
  pdfFillColorLabel: 'Fill / Background',
  pdfFillTransparent: 'None',
  pdfFillAutoPaper: 'Auto Paper',
  pdfFillCustom: 'Custom',
  pdfBorderLabel: 'Border',
  pdfBorderNone: 'No border',
  pdfBorderColorLabel: 'Border color',
  pdfOpacityLabel: 'Opacity',
  pdfLineHeightLabel: 'Line Height',
  pdfAlignLeft: 'Align Left',
  pdfAlignCenter: 'Align Center',
  pdfAlignRight: 'Align Right',
  pdfDirAuto: 'Auto Dir',
  pdfDirRtl: 'RTL',
  pdfDirLtr: 'LTR',
  pdfDuplicateItemBtn: 'Duplicate (Ctrl+D)',
  pdfRestoreOriginalTextBtn: 'Restore Original Text',
  pdfEditTextHint: 'Click any existing text on the page to edit it in place',
  pdfTextDeletedBadge: 'Text Deleted',
  pdfOcrBtn: 'OCR',
  pdfOcrRunning: 'Scanning...',
  pdfOcrAutoLang: 'Auto (Arabic + English)',
  pdfOcrScannedBanner: 'Scanned page detected — click OCR to recognize & edit text',
  pdfOcrFoundToast: (count) => `Recognized ${count} editable & searchable text lines.`,
  pdfOcrEmptyToast: 'No readable text detected on this page.',
  pdfOcrUnavailableToast: 'Native OS OCR is unavailable on this platform.',
  pdfOcrEmbedSearchableLabel: 'Embed Searchable',
  pdfOcrEmbedSearchableActive: 'OCR text will be embedded for Ctrl+F search',
  pdfSignatureTitle: 'Insert Signature',
  pdfSignatureDrawTab: 'Draw Signature',
  pdfSignatureTypeTab: 'Type Signature',
  pdfSignatureClearBtn: 'Clear',
  pdfSignatureInsertBtn: 'Insert Signature',
  pdfSignatureTypePlaceholder: 'Type your signature...',
  pdfSignatureSavedTitle: 'Saved Signatures',
  pdfRotatePageBtn: 'Rotate Page 90°',
  pdfMovePageUpBtn: 'Move Page Up',
  pdfMovePageDownBtn: 'Move Page Down',
  pdfDeletePageBtn: 'Delete Current Page',
  pdfDeleteLastPageGuard: 'Cannot delete the last remaining page of a PDF.',
  pdfMergeFileBtn: 'Merge PDF...',
  pdfMergedPendingBadge: (count) => `Merge +${count}`,
  pdfFreeTextPlaceholder: 'Type text here...',
  pdfNotePlaceholder: 'Type sticky note...',
  pdfApplyTextBtn: 'Insert',
  pdfCommitHint: 'Ctrl+Enter to apply',
  pdfFormBannerText: (count) => `Interactive PDF form detected (${count} fields)`,
  pdfFormFillBtn: 'Fill Form',
  pdfFormFlattenLabel: 'Flatten Form',
  pdfOcrAllBtn: 'OCR All',
  pdfOcrAllProgress: (cur, total) => `OCR ${cur}/${total}`,
  pdfOcrAllDoneToast: (pages, lines) => `OCR completed across ${pages} pages (${lines} searchable lines).`,
  pdfSearchRedactBtn: 'Search & Redact',
  pdfSearchRedactPlaceholder: 'Find word or ID to redact...',
  pdfSearchRedactCaseLabel: 'Match case',
  pdfSearchRedactWordLabel: 'Whole word',
  pdfSearchRedactFindBtn: 'Find',
  pdfSearchRedactApplyBtn: (count) => `Redact Selected (${count})`,
  pdfSearchRedactEmpty: 'No matching occurrences found.',
  pdfCopySelectionBtn: 'Copy Selection',
  pdfDeleteAnnBtn: 'Delete Item',
  pdfSavedToast: 'PDF edits saved.',
  pdfSaveErrorToast: (detail) => `Failed to save PDF edits: ${detail}`,

  pdfOrganizerBtn: 'Organize',
  pdfOrganizerTitle: 'PDF Page Organizer',
  pdfOrganizerHint: 'Drag pages to reorder · Ctrl/Shift for multi-select',
  pdfOrganizerSelectAll: 'Select All',
  pdfOrganizerClearSel: 'Clear',
  pdfOrganizerSelectedCount: (count) => `${count} selected`,
  pdfOrganizerRotateSel: 'Rotate +90°',
  pdfOrganizerDuplicateSel: 'Duplicate',
  pdfOrganizerInsertBlankBtn: 'Blank Page',
  pdfOrganizerBlankA4: 'A4 Portrait',
  pdfOrganizerBlankLetter: 'US Letter',
  pdfOrganizerBlankMatch: 'Match Current',
  pdfOrganizerDeleteSel: 'Delete',
  pdfOrganizerExtractBtn: 'Extract...',
  pdfOrganizerExtractToast: (count, path) => `Extracted ${count} page(s) to: ${path}`,
  pdfOrganizerSplitBtn: 'Split PDF',
  pdfOrganizerSplitEveryN: 'Every N pages',
  pdfOrganizerSplitCustomRanges: 'Custom ranges',
  pdfOrganizerSplitEveryNLabel: 'Pages/file',
  pdfOrganizerSplitRangesPlaceholder: 'e.g. 1-3, 4-6, 7',
  pdfOrganizerSplitPreview: (parts) => `${parts} output file(s)`,
  pdfOrganizerSplitRunBtn: 'Choose Folder & Split...',
  pdfOrganizerSplitToast: (parts) => `Split PDF into ${parts} files successfully.`,
  pdfOrganizerDiskNote: 'Extract & Split read from the saved PDF on disk (save first to include new blank pages or edits).',
  pdfOrganizerBlankBadge: 'Blank',
  pdfOrganizerCopyBadge: 'Copy',
  pdfOrganizerDoneBtn: 'Done',
  pdfStampsBtn: 'Stamps',
  pdfStampsLangAr: 'AR',
  pdfStampsLangEn: 'EN',
  pdfStampsLangBoth: 'Both',
  pdfStampsIncludeDate: 'Include date',
  pdfWatermarkBtn: 'Watermark',
  pdfWatermarkTextPlaceholder: 'Watermark text (e.g. CONFIDENTIAL)',
  pdfWatermarkSizeLabel: 'Size',
  pdfWatermarkOpacityLabel: 'Opacity',
  pdfWatermarkAngleLabel: 'Angle',
  pdfWatermarkRangeLabel: 'Pages',
  pdfRangeAll: 'All',
  pdfRangeCurrent: 'Current',
  pdfRangeCustom: 'Custom',
  pdfRangeCustomPlaceholder: '1-3, 5',
  pdfWatermarkApplyBtn: 'Apply',
  pdfWatermarkClearBtn: 'Remove',
  pdfHeaderFooterBtn: 'Header/Footer',
  pdfHfHeaderLeft: 'Header Left',
  pdfHfHeaderCenter: 'Header Center',
  pdfHfHeaderRight: 'Header Right',
  pdfHfFooterLeft: 'Footer Left',
  pdfHfFooterCenter: 'Footer Center (e.g. Page {page} of {total})',
  pdfHfFooterRight: 'Footer Right',
  pdfHfStartNumLabel: 'Start #',
  pdfHfMarginLabel: 'Margin',
  pdfHfPresetAr: 'صفحة {page} من {total}',
  pdfHfPresetEn: 'Page {page} of {total}',
  pdfHfPresetNum: '{page}',
  pdfHfApplyBtn: 'Apply',
  pdfHfClearBtn: 'Remove',

  pdfExportImgBtn: 'Export Images',
  pdfExportImgRunBtn: 'Choose Folder & Export...',
  pdfExportImgToast: (count) => `Exported ${count} page(s) as images.`,
  pdfCompressBtn: 'Compress',
  pdfCompressLossless: 'Lossless',
  pdfCompressBalanced: 'Balanced (Recommended)',
  pdfCompressCompact: 'Maximum Compression',
  pdfCompressCopyBtn: 'Save Compressed Copy...',
  pdfCompressInPlaceBtn: 'Compress Current File',
  pdfCompressToast: (beforeMb, afterMb, pct) =>
    `Compressed: ${beforeMb} -> ${afterMb} (${pct}% saved).`,
  pdfSecurityBtn: 'Protect / Unlock',
  pdfProtectTitle: 'Password Protect (AES-256)',
  pdfProtectPasswordPlaceholder: 'Open password...',
  pdfProtectConfirmPlaceholder: 'Confirm password...',
  pdfProtectOwnerPlaceholder: 'Owner password (optional)',
  pdfProtectMismatchError: 'Passwords do not match.',
  pdfProtectAllowPrint: 'Allow Printing',
  pdfProtectAllowCopy: 'Allow Copy Text',
  pdfProtectAllowModify: 'Allow Modifying',
  pdfProtectSaveBtn: 'Save Protected Copy...',
  pdfProtectToast: (path) => `Saved AES-256 protected PDF: ${path}`,
  pdfUnlockTitle: 'Unlock PDF (Remove Password)',
  pdfUnlockPasswordPlaceholder: 'Current password...',
  pdfUnlockSaveBtn: 'Save Unlocked Copy...',
  pdfUnlockToast: (path) => `Saved unlocked PDF: ${path}`,
  pdfPasswordPromptTitle: 'Password-Protected PDF',
  pdfPasswordPromptDesc: (title) => `Enter password to open "${title}"`,
  pdfPasswordPromptPlaceholder: 'Password...',
  pdfPasswordPromptSubmit: 'Unlock & Open',
  pdfPasswordWrongError: 'Incorrect password — please try again.',
  pdfDiffToggleBtn: 'Visual Diff',
  pdfCompareFileBtn: 'Compare PDF...',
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
