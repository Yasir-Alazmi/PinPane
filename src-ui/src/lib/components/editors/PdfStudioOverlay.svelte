<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { open as openFileDialog, save as saveFileDialog } from '@tauri-apps/plugin-dialog';
  import {
    compressPdfDocument,
    exportPdfPagesAsImages,
    findPdfTextOccurrences,
    getOcrCapabilities,
    inspectPdfForms,
    inspectPdfPageAnnotations,
    inspectPdfPageText,
    isPdfProtected,
    ocrPdfPage,
    protectPdfDocument,
    savePdfEdits,
    savePdfEditsAs,
    setEditDirty,
    unlockPdfDocument,
  } from '../../ipc';
  import type { UiStrings } from '../../i18n';
  import {
    isTextEditModified,
    isTextEditRectChanged,
    PDF_FONT_FAMILIES,
    renderRichTextStampPng,
    type PdfActiveTextEdit,
    type PdfPageSlot,
    type PdfPendingTextInput,
    type PdfResizeHandle,
    type PdfSelectedItem,
    type PdfStudioAnnotation,
    type PdfStudioBridgeState,
    type PdfStudioTool,
    type PdfTextStyle,
  } from '../../pdf/renderTextStamp';
  import {
    isTabActivelyEditing,
    patchTabEdit,
    registerTabEditorController,
    setTabEditFromSession,
    unregisterTabEditorController,
  } from '../../stores/editState.svelte';
  import type {
    DocumentMeta,
    EditSaveMode,
    EditSessionMeta,
    OcrCapabilities,
    OpenTab,
    PdfAnnotation,
    PdfAnnotRemoval,
    PdfCompressPreset,
    PdfFormFieldInfo,
    PdfFormFieldUpdate,
    PdfHeaderFooterSpec,
    PdfPageOp,
    PdfPageTextInspection,
    PdfPoint,
    PdfSearchableOcrLine,
    PdfTextBlock,
    PdfTextMatchHit,
    PdfTextReplacement,
    PdfWatermarkSpec,
  } from '../../types';
  import Icon, { type IconName } from '../Icon.svelte';
  import PdfPageOrganizerModal from './PdfPageOrganizerModal.svelte';
  import SaveDecisionDialog from './SaveDecisionDialog.svelte';
  import SignaturePadModal from './SignaturePadModal.svelte';

  interface Props {
    tab: OpenTab;
    currentSlotIndex: number;
    strings: UiStrings;
    isRtl: boolean;
    editSaveMode?: EditSaveMode;
    onStudioStateChange: (state: PdfStudioBridgeState | null) => void;
    onCurrentSlotChange?: (slotIdx: number) => void;
    onTabMetaUpdated?: (meta: DocumentMeta, session?: EditSessionMeta | null) => void;
    onBumpGeneration?: () => void;
    onComparePdf?: () => void;
    onShowToast?: (message: string, tone?: 'error' | 'info') => void;
    onExitComplete?: () => void;
  }

  let {
    tab,
    currentSlotIndex,
    strings,
    isRtl,
    editSaveMode = 'safeCopyPrompt',
    onStudioStateChange,
    onCurrentSlotChange,
    onTabMetaUpdated,
    onBumpGeneration,
    onComparePdf,
    onShowToast,
    onExitComplete,
  }: Props = $props();

  interface MergedEntry {
    id: string;
    sourcePath: string;
    title: string;
    insertAt: number | null;
  }

  interface StudioSnapshot {
    pageSlots: PdfPageSlot[];
    mergedFiles: MergedEntry[];
    annotations: PdfStudioAnnotation[];
    removedExistingAnnots: Array<{ origPageIndex: number; annotIndex: number }>;
    textEdits: PdfActiveTextEdit[];
    ocrSearchablePages: Record<number, boolean>;
    formValues: Record<string, string>;
    flattenForms: boolean;
    watermark: PdfWatermarkSpec | null;
    headerFooter: PdfHeaderFooterSpec | null;
  }

  interface StampPresetDef {
    id: string;
    ar: string;
    en: string;
    color: string;
    fillColor: string;
    opacity: number;
  }

  const PRESET_STAMPS: StampPresetDef[] = [
    { id: 'approved', ar: 'معتمد', en: 'APPROVED', color: '#15803d', fillColor: '#dcfce7', opacity: 0.9 },
    { id: 'confidential', ar: 'سري', en: 'CONFIDENTIAL', color: '#b91c1c', fillColor: '#fee2e2', opacity: 0.9 },
    { id: 'draft', ar: 'مسودة', en: 'DRAFT', color: '#475569', fillColor: '#f1f5f9', opacity: 0.85 },
    { id: 'urgent', ar: 'عاجل', en: 'URGENT', color: '#c2410c', fillColor: '#ffedd5', opacity: 0.92 },
    { id: 'certified', ar: 'نسخة طبق الأصل', en: 'CERTIFIED COPY', color: '#1d4ed8', fillColor: '#dbeafe', opacity: 0.9 },
    { id: 'reviewed', ar: 'تمت المراجعة', en: 'REVIEWED', color: '#6d28d9', fillColor: '#ede9fe', opacity: 0.9 },
  ];

  const QUICK_SWATCHES = ['#111827', '#ef4444', '#f59e0b', '#10b981', '#2563eb', '#7c3aed'];
  const LINE_HEIGHTS = [1.15, 1.35, 1.6];

  const PRIMARY_TOOLS: Array<{ id: PdfStudioTool; icon: IconName }> = [
    { id: 'select', icon: 'hand' },
    { id: 'editText', icon: 'textCursor' },
    { id: 'freeText', icon: 'typeText' },
    { id: 'highlight', icon: 'highlighter' },
    { id: 'underline', icon: 'underline' },
    { id: 'strikeOut', icon: 'strikethrough' },
    { id: 'rect', icon: 'square' },
    { id: 'ellipse', icon: 'circle' },
    { id: 'line', icon: 'line' },
    { id: 'arrow', icon: 'arrowUpRight' },
    { id: 'ink', icon: 'pen' },
    { id: 'image', icon: 'image' },
    { id: 'signature', icon: 'signature' },
    { id: 'redact', icon: 'redact' },
    { id: 'note', icon: 'stickyNote' },
    { id: 'eraser', icon: 'eraser' },
  ];

  function initialSlotsForCount(count: number): PdfPageSlot[] {
    const n = Math.max(1, count);
    return Array.from({ length: n }, (_, i) => ({
      key: `orig-${i}`,
      origPageIndex: i,
      extraRotDeg: 0,
    }));
  }

  let mountedDocId = '';
  let baselinePageCount = $state(1);
  let activeTool = $state<PdfStudioTool>('editText');

  // Rich persistent formatting & property bar state
  let activeColor = $state<string>('#111827');
  let fillMode = $state<'transparent' | 'auto' | 'custom'>('transparent');
  let customFillColor = $state<string>('#ffffff');
  let borderMode = $state<'none' | 'custom'>('none');
  let customBorderColor = $state<string>('#f59e0b');
  let activeOpacity = $state<number>(1.0);
  let strokeWidth = $state<number>(2);
  let fontFamily = $state<string>('IBM Plex Sans Arabic');
  let fontSize = $state<number>(14);
  let isBold = $state<boolean>(false);
  let isItalic = $state<boolean>(false);
  let isUnderline = $state<boolean>(false);
  let isStrike = $state<boolean>(false);
  let textAlign = $state<'left' | 'center' | 'right'>('right');
  let textDir = $state<'auto' | 'rtl' | 'ltr'>('auto');
  let lineHeight = $state<number>(1.35);

  let pageSlots = $state<PdfPageSlot[]>([]);
  let mergedFiles = $state<MergedEntry[]>([]);
  let annotations = $state<PdfStudioAnnotation[]>([]);
  let removedExistingAnnots = $state<Array<{ origPageIndex: number; annotIndex: number }>>([]);
  let loadedAnnotPages = new Set<number>();
  let hideNativeAnnotsPages = $state<Record<number, boolean>>({});
  let draftAnnotation = $state<PdfStudioAnnotation | null>(null);
  let textEdits = $state<PdfActiveTextEdit[]>([]);
  let selectedItem = $state<PdfSelectedItem | null>(null);
  let activeInlineEditId = $state<string | null>(null);
  let pendingTextInput = $state<PdfPendingTextInput | null>(null);

  // Page text inspection & OCR state
  let inspectedPages = $state<Record<number, PdfPageTextInspection>>({});
  let inspectingPages = new Set<number>();
  let ocrCaps = $state<OcrCapabilities | null>(null);
  let selectedOcrLang = $state<string>('auto');
  let ocrBusy = $state(false);
  let ocrBatchProgress = $state<{ current: number; total: number } | null>(null);
  let ocrCancelRequested = false;
  let ocrSearchablePages = $state<Record<number, boolean>>({});
  let ocrCompletedPages = $state<Record<number, boolean>>({});

  // Interactive AcroForm state
  let formFields = $state<PdfFormFieldInfo[]>([]);
  let formValues = $state<Record<string, string>>({});
  let origFormValues = $state<Record<string, string>>({});
  let flattenForms = $state(false);

  // Search & Redact All popover state
  let searchRedactOpen = $state(false);
  let searchRedactQuery = $state('');
  let searchRedactCase = $state(false);
  let searchRedactWholeWord = $state(false);
  let searchRedactBusy = $state(false);
  let searchRedactSearched = $state(false);
  let searchRedactHits = $state<PdfTextMatchHit[]>([]);
  let searchRedactChecked = $state<Record<number, boolean>>({});

  // Modals & image picker
  let organizerOpen = $state(false);
  let stampsOpen = $state(false);
  let stampLang = $state<'ar' | 'en' | 'both'>('ar');
  let stampIncludeDate = $state(true);

  let watermarkOpen = $state(false);
  let watermark = $state<PdfWatermarkSpec | null>(null);
  let wmText = $state('سري — CONFIDENTIAL');
  let wmFontSize = $state(54);
  let wmColor = $state('#dc2626');
  let wmOpacity = $state(0.22);
  let wmAngle = $state(-45);
  let wmRangeMode = $state<'all' | 'current' | 'custom'>('all');
  let wmRangeText = $state('1-3');

  let headerFooterOpen = $state(false);
  let headerFooter = $state<PdfHeaderFooterSpec | null>(null);
  let hfHeaderLeft = $state('');
  let hfHeaderCenter = $state('');
  let hfHeaderRight = $state('');
  let hfFooterLeft = $state('');
  let hfFooterCenter = $state('صفحة {page} من {total}');
  let hfFooterRight = $state('');
  let hfFontSize = $state(10);
  let hfColor = $state('#475569');
  let hfMargin = $state(24);
  let hfStartNum = $state(1);
  let hfRangeMode = $state<'all' | 'current' | 'custom'>('all');
  let hfRangeText = $state('1-3');

  // v0.6.2 Export Images, Compress & AES-256 Security panels
  let exportImgOpen = $state(false);
  let exportImgFormat = $state<'png' | 'jpeg'>('png');
  let exportImgDpi = $state<150 | 300>(150);
  let exportImgRangeMode = $state<'all' | 'current' | 'custom'>('all');
  let exportImgRangeText = $state('1-3');
  let exportImgBusy = $state(false);

  let compressOpen = $state(false);
  let compressPreset = $state<PdfCompressPreset>('balanced');
  let compressBusy = $state(false);

  let securityOpen = $state(false);
  let docIsProtected = $state(false);
  let protectPw = $state('');
  let protectConfirm = $state('');
  let protectOwnerPw = $state('');
  let protectAllowPrint = $state(true);
  let protectAllowCopy = $state(true);
  let protectAllowModify = $state(false);
  let unlockPw = $state('');
  let securityBusy = $state(false);

  function closeAllSubPanels() {
    searchRedactOpen = false;
    stampsOpen = false;
    watermarkOpen = false;
    headerFooterOpen = false;
    exportImgOpen = false;
    compressOpen = false;
    securityOpen = false;
  }

  function toggleSubPanel(
    panel: 'searchRedact' | 'stamps' | 'watermark' | 'headerFooter' | 'exportImg' | 'compress' | 'security',
  ) {
    const wasOpen =
      (panel === 'searchRedact' && searchRedactOpen) ||
      (panel === 'stamps' && stampsOpen) ||
      (panel === 'watermark' && watermarkOpen) ||
      (panel === 'headerFooter' && headerFooterOpen) ||
      (panel === 'exportImg' && exportImgOpen) ||
      (panel === 'compress' && compressOpen) ||
      (panel === 'security' && securityOpen);
    closeAllSubPanels();
    if (!wasOpen) {
      if (panel === 'searchRedact') searchRedactOpen = true;
      else if (panel === 'stamps') stampsOpen = true;
      else if (panel === 'watermark') watermarkOpen = true;
      else if (panel === 'headerFooter') headerFooterOpen = true;
      else if (panel === 'exportImg') exportImgOpen = true;
      else if (panel === 'compress') compressOpen = true;
      else if (panel === 'security') securityOpen = true;
    }
  }

  let signatureModalOpen = $state(false);
  let imageFileInputRef = $state<HTMLInputElement | null>(null);
  let saveDecisionOpen = $state(false);
  let saveDecisionBusy = $state(false);
  let isReadOnly = $state(false);
  let externalConflictOpen = $state(false);
  let pendingExitAfterSave = $state(false);

  let undoStack = $state<StudioSnapshot[]>([]);
  let redoStack = $state<StudioSnapshot[]>([]);

  let dragOrigin: { slotKey: string; origPageIndex: number; x: number; y: number; points: PdfPoint[] } | null = null;
  let transformDrag: {
    mode: 'move' | 'resize';
    item: PdfSelectedItem;
    slotKey: string;
    origPageIndex: number;
    handle?: PdfResizeHandle;
    startNx: number;
    startNy: number;
    startRect: [number, number, number, number];
    startPoints?: PdfPoint[];
    pushedUndo: boolean;
  } | null = null;

  let lastSentDirty = false;
  let lastSentUndo = false;
  let lastSentRedo = false;
  let nextSeq = 1;

  function currentSlot(): PdfPageSlot | null {
    const idx = safeSlotIndex();
    return pageSlots[idx] ?? null;
  }

  function currentOrigPageIndex(): number {
    return currentSlot()?.origPageIndex ?? 0;
  }

  function currentSlotKey(): string {
    return currentSlot()?.key ?? 'orig-0';
  }

  let currentPageInspection = $derived(inspectedPages[currentOrigPageIndex()] ?? null);
  let currentPageHasOcr = $derived(Boolean(ocrCompletedPages[currentOrigPageIndex()]));
  let currentPageEmbedSearchable = $derived(Boolean(ocrSearchablePages[currentOrigPageIndex()]));

  let pageBlocksMap = $derived.by(() => {
    const map: Record<number, PdfTextBlock[]> = {};
    for (const [k, v] of Object.entries(inspectedPages)) {
      map[Number(k)] = v.blocks;
    }
    return map;
  });

  let pageScannedMap = $derived.by(() => {
    const map: Record<number, boolean> = {};
    for (const [k, v] of Object.entries(inspectedPages)) {
      map[Number(k)] = v.isScannedHint;
    }
    return map;
  });

  function getPageDimsPt(origPageIndex: number): { widthPt: number; heightPt: number } {
    const dims = tab.meta.pageDimensions;
    const found =
      dims && dims.length > 0
        ? (dims[origPageIndex] ?? dims.find((d) => d.pageIndex === origPageIndex) ?? dims[0])
        : null;
    return {
      widthPt: found && found.widthPt > 0 ? found.widthPt : 595,
      heightPt: found && found.heightPt > 0 ? found.heightPt : 842,
    };
  }

  function currentFillColorForStyle(paperFallback = '#ffffff'): string | null {
    if (fillMode === 'transparent') return null;
    if (fillMode === 'auto') return paperFallback;
    return customFillColor;
  }

  function currentTextStyle(paperFallback = '#ffffff'): PdfTextStyle {
    return {
      fontFamily,
      fontSizePt: fontSize,
      bold: isBold,
      italic: isItalic,
      underline: isUnderline,
      strikethrough: isStrike,
      color: activeColor,
      fillColor: currentFillColorForStyle(paperFallback),
      borderColor: borderMode === 'custom' ? customBorderColor : null,
      borderWidth: borderMode === 'custom' ? strokeWidth : 0,
      align: textAlign,
      direction: textDir,
      lineHeight,
      opacity: activeOpacity,
    };
  }

  function toolLabel(id: PdfStudioTool): string {
    switch (id) {
      case 'select':
        return strings.pdfToolSelect;
      case 'editText':
        return strings.pdfToolEditText;
      case 'freeText':
        return strings.pdfToolFreeText;
      case 'highlight':
        return strings.pdfToolHighlight;
      case 'underline':
        return strings.pdfToolUnderline;
      case 'strikeOut':
        return strings.pdfToolStrikeOut;
      case 'rect':
        return strings.pdfToolRect;
      case 'ellipse':
        return strings.pdfToolEllipse;
      case 'line':
        return strings.pdfToolLine;
      case 'arrow':
        return strings.pdfToolArrow;
      case 'ink':
        return strings.pdfToolInk;
      case 'image':
        return strings.pdfToolImage;
      case 'signature':
        return strings.pdfToolSignature;
      case 'redact':
        return strings.pdfToolRedact;
      case 'note':
        return strings.pdfToolNote;
      case 'eraser':
        return strings.pdfToolEraser;
    }
  }

  function cloneSnapshot(): StudioSnapshot {
    return {
      pageSlots: pageSlots.map((s) => ({
        ...s,
        blankSizePt: s.blankSizePt ? { ...s.blankSizePt } : null,
      })),
      mergedFiles: mergedFiles.map((m) => ({ ...m })),
      annotations: annotations.map((a) => ({
        ...a,
        rect: a.rect ? ([...a.rect] as [number, number, number, number]) : null,
        points: a.points ? a.points.map((p) => ({ ...p })) : undefined,
      })),
      removedExistingAnnots: removedExistingAnnots.map((r) => ({ ...r })),
      textEdits: textEdits.map((te) => ({
        ...te,
        origRect: [...te.origRect] as [number, number, number, number],
        rect: [...te.rect] as [number, number, number, number],
        origPdfRect: te.origPdfRect ? ([...te.origPdfRect] as [number, number, number, number]) : null,
        removeObjectIndices: [...te.removeObjectIndices],
        origStyle: { ...te.origStyle },
        style: { ...te.style },
      })),
      ocrSearchablePages: { ...ocrSearchablePages },
      formValues: { ...formValues },
      flattenForms,
      watermark: watermark ? { ...watermark, pageIndices: [...watermark.pageIndices] } : null,
      headerFooter: headerFooter
        ? { ...headerFooter, pageIndices: [...headerFooter.pageIndices] }
        : null,
    };
  }

  function hasFormChanges(): boolean {
    if (flattenForms && formFields.length > 0) return true;
    for (const f of formFields) {
      if ((formValues[f.id] ?? '') !== (origFormValues[f.id] ?? '')) return true;
    }
    return false;
  }

  function hasPendingChanges(): boolean {
    if (
      annotations.some((a) => a.existingAnnotIndex == null || a.modified) ||
      removedExistingAnnots.length > 0 ||
      mergedFiles.length > 0 ||
      textEdits.some(isTextEditModified) ||
      hasFormChanges() ||
      watermark !== null ||
      headerFooter !== null
    ) {
      return true;
    }
    if (Object.values(ocrSearchablePages).some(Boolean)) return true;
    if (pageSlots.length !== baselinePageCount) return true;
    for (let i = 0; i < pageSlots.length; i++) {
      if (
        pageSlots[i].origPageIndex !== i ||
        pageSlots[i].key !== `orig-${i}` ||
        pageSlots[i].extraRotDeg % 360 !== 0
      ) {
        return true;
      }
    }
    return false;
  }

  function syncDirtyState() {
    const docId = mountedDocId || tab.meta.id;
    if (!isTabActivelyEditing(docId)) return;
    const dirty = hasPendingChanges();
    const canUndo = undoStack.length > 0;
    const canRedo = redoStack.length > 0;
    patchTabEdit(docId, { isDirty: dirty, canUndo, canRedo, hasEditor: true });
    if (dirty !== lastSentDirty || canUndo !== lastSentUndo || canRedo !== lastSentRedo) {
      lastSentDirty = dirty;
      lastSentUndo = canUndo;
      lastSentRedo = canRedo;
      void setEditDirty(docId, dirty, canUndo, canRedo).catch(() => undefined);
    }
  }

  function pushUndo() {
    undoStack = [...undoStack.slice(-49), cloneSnapshot()];
    redoStack = [];
  }

  function applySnapshot(snap: StudioSnapshot) {
    pageSlots = snap.pageSlots;
    mergedFiles = snap.mergedFiles;
    annotations = snap.annotations;
    removedExistingAnnots = snap.removedExistingAnnots;
    textEdits = snap.textEdits;
    ocrSearchablePages = snap.ocrSearchablePages;
    formValues = snap.formValues;
    flattenForms = snap.flattenForms;
    watermark = snap.watermark;
    headerFooter = snap.headerFooter;
    selectedItem = null;
    activeInlineEditId = null;
    pendingTextInput = null;
    draftAnnotation = null;
    syncDirtyState();
  }

  function handleUndo() {
    if (undoStack.length === 0) return;
    const prev = undoStack[undoStack.length - 1];
    redoStack = [...redoStack, cloneSnapshot()];
    undoStack = undoStack.slice(0, -1);
    applySnapshot(prev);
  }

  function handleRedo() {
    if (redoStack.length === 0) return;
    const next = redoStack[redoStack.length - 1];
    undoStack = [...undoStack, cloneSnapshot()];
    redoStack = redoStack.slice(0, -1);
    applySnapshot(next);
  }

  function safeSlotIndex(): number {
    if (pageSlots.length === 0) return 0;
    return Math.max(0, Math.min(pageSlots.length - 1, currentSlotIndex));
  }

  async function ensurePageInspected(origPageIndex: number) {
    if (origPageIndex < 0) return;
    const docId = mountedDocId || tab.meta.id;
    if (!docId) return;

    const needText = !inspectedPages[origPageIndex] && !inspectingPages.has(origPageIndex);
    const needAnnots = !loadedAnnotPages.has(origPageIndex);
    if (!needText && !needAnnots) return;

    if (needText) inspectingPages.add(origPageIndex);
    if (needAnnots) loadedAnnotPages.add(origPageIndex);

    try {
      const [textRes, annotRes] = await Promise.all([
        needText ? inspectPdfPageText(docId, origPageIndex).catch(() => null) : Promise.resolve(null),
        needAnnots
          ? inspectPdfPageAnnotations(docId, origPageIndex).catch(() => null)
          : Promise.resolve(null),
      ]);
      if (!isTabActivelyEditing(docId)) return;
      if (textRes) {
        inspectedPages = { ...inspectedPages, [origPageIndex]: textRes };
      }
      if (annotRes) {
        if (annotRes.annotations.length > 0) {
          const existingKeys = new Set(
            annotations
              .filter((a) => a.origPageIndex === origPageIndex && a.existingAnnotIndex != null)
              .map((a) => a.existingAnnotIndex as number),
          );
          const loaded: PdfStudioAnnotation[] = annotRes.annotations
            .filter(
              (a) => a.existingAnnotIndex != null && !existingKeys.has(a.existingAnnotIndex),
            )
            .map((a) => ({
              ...a,
              origPageIndex,
              slotKey: `orig-${origPageIndex}`,
              existingAnnotIndex: a.existingAnnotIndex ?? null,
              modified: false,
            }));
          if (loaded.length > 0) {
            annotations = [...annotations, ...loaded];
          }
          hideNativeAnnotsPages = {
            ...hideNativeAnnotsPages,
            [origPageIndex]: annotRes.allSupported,
          };
        }
      }
    } finally {
      if (needText) inspectingPages.delete(origPageIndex);
    }
  }

  async function runOcrOnCurrentPage() {
    if (ocrBusy) return;
    if (ocrCaps && !ocrCaps.available) {
      onShowToast?.(strings.pdfOcrUnavailableToast, 'error');
      return;
    }
    const docId = mountedDocId || tab.meta.id;
    const origIdx = currentOrigPageIndex();
    ocrBusy = true;
    try {
      const res = await ocrPdfPage(docId, origIdx, selectedOcrLang === 'auto' ? null : selectedOcrLang);
      if (!isTabActivelyEditing(docId)) return;
      inspectedPages = { ...inspectedPages, [origIdx]: res };
      if (res.blocks.length > 0) {
        ocrCompletedPages = { ...ocrCompletedPages, [origIdx]: true };
        pushUndo();
        ocrSearchablePages = { ...ocrSearchablePages, [origIdx]: true };
        activeTool = 'editText';
        syncDirtyState();
        onShowToast?.(strings.pdfOcrFoundToast(res.blocks.length), 'info');
      } else {
        onShowToast?.(strings.pdfOcrEmptyToast, 'info');
      }
    } catch (err) {
      onShowToast?.(String(err), 'error');
    } finally {
      ocrBusy = false;
    }
  }

  async function runOcrAllPages() {
    if (ocrBusy) return;
    if (ocrCaps && !ocrCaps.available) {
      onShowToast?.(strings.pdfOcrUnavailableToast, 'error');
      return;
    }
    const docId = mountedDocId || tab.meta.id;
    const total = pageSlots.length;
    if (total === 0) return;

    ocrBusy = true;
    ocrCancelRequested = false;
    ocrBatchProgress = { current: 0, total };
    let pagesWithText = 0;
    let totalLines = 0;
    let pushedUndo = false;

    try {
      for (let i = 0; i < total; i++) {
        if (ocrCancelRequested || !isTabActivelyEditing(docId)) break;
        const origIdx = pageSlots[i].origPageIndex;
        if (origIdx < 0) continue;
        ocrBatchProgress = { current: i + 1, total };
        const res = await ocrPdfPage(
          docId,
          origIdx,
          selectedOcrLang === 'auto' ? null : selectedOcrLang,
        );
        if (!isTabActivelyEditing(docId)) break;
        inspectedPages = { ...inspectedPages, [origIdx]: res };
        if (res.blocks.length > 0) {
          if (!pushedUndo) {
            pushUndo();
            pushedUndo = true;
          }
          ocrCompletedPages = { ...ocrCompletedPages, [origIdx]: true };
          ocrSearchablePages = { ...ocrSearchablePages, [origIdx]: true };
          pagesWithText += 1;
          totalLines += res.blocks.length;
        }
      }
      if (isTabActivelyEditing(docId)) {
        if (pagesWithText > 0) {
          activeTool = 'editText';
          syncDirtyState();
          onShowToast?.(strings.pdfOcrAllDoneToast(pagesWithText, totalLines), 'info');
        } else {
          onShowToast?.(strings.pdfOcrEmptyToast, 'info');
        }
      }
    } catch (err) {
      onShowToast?.(String(err), 'error');
    } finally {
      ocrBusy = false;
      ocrBatchProgress = null;
      ocrCancelRequested = false;
    }
  }

  function onUpdateFormField(field: PdfFormFieldInfo, value: string) {
    if (field.readOnly) return;
    pushUndo();
    const next = { ...formValues };
    if (field.kind === 'radio') {
      for (const f of formFields) {
        if (f.kind === 'radio' && f.fieldName === field.fieldName) {
          next[f.id] = f.id === field.id ? value : '';
        }
      }
    } else {
      next[field.id] = value;
    }
    formValues = next;
    syncDirtyState();
  }

  async function runSearchRedactFind() {
    const q = searchRedactQuery.trim();
    if (!q || searchRedactBusy) return;
    const docId = mountedDocId || tab.meta.id;
    searchRedactBusy = true;
    searchRedactSearched = false;
    try {
      const hits = await findPdfTextOccurrences(
        docId,
        q,
        searchRedactCase,
        searchRedactWholeWord,
      );
      if (!isTabActivelyEditing(docId)) return;
      searchRedactHits = hits;
      const checked: Record<number, boolean> = {};
      for (let i = 0; i < hits.length; i++) checked[i] = true;
      searchRedactChecked = checked;
      searchRedactSearched = true;
    } catch (err) {
      onShowToast?.(String(err), 'error');
    } finally {
      searchRedactBusy = false;
    }
  }

  function applySelectedRedactions() {
    const selected = searchRedactHits.filter((_, idx) => searchRedactChecked[idx]);
    if (selected.length === 0) return;
    pushUndo();
    const added: PdfStudioAnnotation[] = selected.map((hit) => ({
      id: `ann-${Date.now()}-${nextSeq++}`,
      pageIndex: hit.pageIndex,
      origPageIndex: hit.pageIndex,
      slotKey: `orig-${hit.pageIndex}`,
      kind: 'redact',
      color: '#000000',
      opacity: 1,
      strokeWidth: 1,
      rect: [...hit.rect] as [number, number, number, number],
    }));
    annotations = [...annotations, ...added];
    searchRedactOpen = false;
    activeTool = 'redact';
    syncDirtyState();
  }

  async function loadDocumentForms() {
    const docId = mountedDocId || tab.meta.id;
    if (!docId) return;
    try {
      const fields = await inspectPdfForms(docId);
      if (!isTabActivelyEditing(docId)) return;
      formFields = fields;
      const initVals: Record<string, string> = {};
      for (const f of fields) {
        if (f.kind === 'checkbox') {
          initVals[f.id] = f.checked ? 'true' : 'false';
        } else if (f.kind === 'radio') {
          initVals[f.id] = f.checked ? f.onState : '';
        } else {
          initVals[f.id] = f.value ?? '';
        }
      }
      formValues = { ...initVals };
      origFormValues = { ...initVals };
    } catch {
      formFields = [];
      formValues = {};
      origFormValues = {};
    }
  }

  function toggleOcrSearchableForCurrentPage() {
    const origIdx = currentOrigPageIndex();
    pushUndo();
    ocrSearchablePages = {
      ...ocrSearchablePages,
      [origIdx]: !ocrSearchablePages[origIdx],
    };
    syncDirtyState();
  }

  function syncToolbarFromSelected(item: PdfSelectedItem | null) {
    if (!item) return;
    if (item.kind === 'textEdit') {
      const te = textEdits.find((t) => t.id === item.id);
      if (!te) return;
      activeColor = te.style.color;
      fontFamily = te.style.fontFamily;
      fontSize = Math.round(te.style.fontSizePt);
      isBold = te.style.bold;
      isItalic = te.style.italic;
      isUnderline = te.style.underline;
      isStrike = te.style.strikethrough;
      textAlign = te.style.align;
      textDir = te.style.direction;
      lineHeight = te.style.lineHeight;
      activeOpacity = te.style.opacity;
      if (!te.style.fillColor) {
        fillMode = 'transparent';
      } else if (te.style.fillColor.toLowerCase() === te.coverColor.toLowerCase()) {
        fillMode = 'auto';
      } else {
        fillMode = 'custom';
        customFillColor = te.style.fillColor;
      }
    } else {
      const ann = annotations.find((a) => a.id === item.id);
      if (!ann) return;
      activeColor = ann.color;
      activeOpacity = ann.opacity;
      strokeWidth = Math.round(ann.strokeWidth);
      if (ann.fontFamily) fontFamily = ann.fontFamily;
      if (ann.fontSize) fontSize = Math.round(ann.fontSize);
      if (typeof ann.bold === 'boolean') isBold = ann.bold;
      if (typeof ann.italic === 'boolean') isItalic = ann.italic;
      if (typeof ann.underline === 'boolean') isUnderline = ann.underline;
      if (typeof ann.strikethrough === 'boolean') isStrike = ann.strikethrough;
      if (ann.align) textAlign = ann.align;
      if (ann.direction) textDir = ann.direction;
      if (ann.lineHeight) lineHeight = ann.lineHeight;
      if (!ann.fillColor || ann.fillColor === 'transparent') {
        fillMode = 'transparent';
      } else {
        fillMode = 'custom';
        customFillColor = ann.fillColor;
      }
      if (!ann.borderColor || ann.borderColor === 'transparent' || ann.borderColor === 'none') {
        borderMode = 'none';
      } else {
        borderMode = 'custom';
        customBorderColor = ann.borderColor;
      }
    }
  }

  function applyStylePatchToSelected() {
    if (!selectedItem) return;
    if (selectedItem.kind === 'textEdit') {
      const id = selectedItem.id;
      const existing = textEdits.find((t) => t.id === id);
      if (!existing) return;
      pushUndo();
      textEdits = textEdits.map((t) =>
        t.id === id ? { ...t, style: currentTextStyle(t.coverColor) } : t,
      );
      syncDirtyState();
    } else {
      const id = selectedItem.id;
      const existing = annotations.find((a) => a.id === id);
      if (!existing) return;
      pushUndo();
      const fillVal = currentFillColorForStyle('#ffffff');
      annotations = annotations.map((a) =>
        a.id === id
          ? {
              ...a,
              color: activeColor,
              opacity: activeOpacity,
              strokeWidth,
              fillColor: fillVal,
              borderColor:
                a.kind === 'freeText'
                  ? borderMode === 'custom'
                    ? customBorderColor
                    : null
                  : a.borderColor,
              fontFamily,
              fontSize,
              bold: isBold,
              italic: isItalic,
              underline: isUnderline,
              strikethrough: isStrike,
              align: textAlign,
              direction: textDir,
              lineHeight,
              stampPngBase64: a.kind === 'freeText' ? null : a.stampPngBase64,
              modified: true,
            }
          : a,
      );
      syncDirtyState();
    }
  }

  function selectTool(tool: PdfStudioTool) {
    if (tool === 'image') {
      imageFileInputRef?.click();
      return;
    }
    if (tool === 'signature') {
      signatureModalOpen = true;
      return;
    }
    activeTool = tool;
    pendingTextInput = null;
    if (tool === 'highlight') {
      activeColor = '#f59e0b';
      activeOpacity = 0.35;
      void ensurePageInspected(currentOrigPageIndex());
    } else if (tool === 'underline' || tool === 'strikeOut') {
      activeOpacity = 1.0;
      void ensurePageInspected(currentOrigPageIndex());
    } else if (tool === 'redact') {
      activeColor = '#000000';
      activeOpacity = 1.0;
    } else if (tool === 'editText') {
      void ensurePageInspected(currentOrigPageIndex());
    } else if (activeOpacity < 0.5) {
      activeOpacity = 1.0;
    }
  }

  function handleImagePicked(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      const dataUrl = typeof reader.result === 'string' ? reader.result : '';
      if (!dataUrl) return;
      const img = new Image();
      img.onload = () => {
        const aspect = Math.max(0.25, Math.min(4, img.naturalWidth / Math.max(1, img.naturalHeight)));
        // Normalize to crisp PNG base64 (max 1600px) so lopdf always embeds cleanly.
        const maxSide = 1600;
        const scale = Math.min(1, maxSide / Math.max(img.naturalWidth, img.naturalHeight));
        const cw = Math.max(4, Math.round(img.naturalWidth * scale));
        const ch = Math.max(4, Math.round(img.naturalHeight * scale));
        const c = document.createElement('canvas');
        c.width = cw;
        c.height = ch;
        const ctx = c.getContext('2d');
        if (!ctx) return;
        ctx.drawImage(img, 0, 0, cw, ch);
        const pngUrl = c.toDataURL('image/png');
        const prefix = 'data:image/png;base64,';
        const base64 = pngUrl.startsWith(prefix) ? pngUrl.slice(prefix.length) : pngUrl;
        insertImageStamp(base64, aspect);
      };
      img.src = dataUrl;
    };
    reader.readAsDataURL(file);
  }

  function insertImageStamp(pngBase64: string, aspectRatio: number) {
    const slot = currentSlot();
    const origIdx = slot?.origPageIndex ?? 0;
    const slotKey = slot?.key ?? 'orig-0';
    const dims =
      origIdx < 0
        ? (slot?.blankSizePt ?? { widthPt: 595.28, heightPt: 841.89 })
        : getPageDimsPt(origIdx);
    const boxW = 0.28;
    const boxH = Math.max(0.05, Math.min(0.45, (boxW * dims.widthPt) / Math.max(0.2, aspectRatio) / dims.heightPt));
    const id = `ann-${Date.now()}-${nextSeq++}`;
    pushUndo();
    annotations = [
      ...annotations,
      {
        id,
        pageIndex: Math.max(0, origIdx),
        origPageIndex: origIdx,
        slotKey,
        kind: 'image',
        color: '#000000',
        opacity: 1,
        strokeWidth: 1,
        rect: [0.5 - boxW / 2, 0.35, boxW, boxH],
        stampPngBase64: pngBase64,
      },
    ];
    selectedItem = { kind: 'annotation', id };
    activeTool = 'select';
    syncDirtyState();
  }

  function insertPresetStamp(preset: StampPresetDef) {
    const slot = currentSlot();
    const origIdx = slot?.origPageIndex ?? 0;
    const slotKey = slot?.key ?? 'orig-0';
    const label =
      stampLang === 'ar'
        ? preset.ar
        : stampLang === 'en'
          ? preset.en
          : `${preset.ar} — ${preset.en}`;
    const today = new Date().toISOString().slice(0, 10);
    const fullText = stampIncludeDate ? `${label}\n${today}` : label;
    const boxW = stampLang === 'both' ? 0.38 : 0.28;
    const boxH = stampIncludeDate ? 0.095 : 0.062;
    const id = `ann-${Date.now()}-${nextSeq++}`;
    pushUndo();
    annotations = [
      ...annotations,
      {
        id,
        pageIndex: Math.max(0, origIdx),
        origPageIndex: origIdx,
        slotKey,
        kind: 'freeText',
        color: preset.color,
        fillColor: preset.fillColor,
        borderColor: preset.color,
        opacity: preset.opacity,
        strokeWidth: 2.5,
        rect: [0.5 - boxW / 2, 0.12, boxW, boxH],
        text: fullText,
        fontFamily: stampLang === 'en' ? 'Segoe UI' : 'IBM Plex Sans Arabic',
        fontSize: 15,
        bold: true,
        italic: false,
        underline: false,
        strikethrough: false,
        align: 'center',
        direction: 'auto',
        lineHeight: 1.25,
        stampPngBase64: null,
      },
    ];
    selectedItem = { kind: 'annotation', id };
    activeTool = 'select';
    stampsOpen = false;
    syncDirtyState();
  }

  function parsePageIndicesSpec(
    mode: 'all' | 'current' | 'custom',
    raw: string,
  ): number[] {
    if (mode === 'all') return [];
    if (mode === 'current') return [safeSlotIndex()];
    const maxPages = pageSlots.length;
    const set = new Set<number>();
    for (const part of raw.split(/[,;]+/)) {
      const t = part.trim();
      if (!t) continue;
      const dash = t.indexOf('-');
      if (dash >= 0) {
        const a = Number.parseInt(t.slice(0, dash).trim(), 10);
        const b = Number.parseInt(t.slice(dash + 1).trim(), 10);
        if (!Number.isFinite(a) || !Number.isFinite(b)) continue;
        const start = Math.max(1, Math.min(maxPages, Math.min(a, b)));
        const end = Math.max(1, Math.min(maxPages, Math.max(a, b)));
        for (let p = start; p <= end; p++) set.add(p - 1);
      } else {
        const n = Number.parseInt(t, 10);
        if (Number.isFinite(n) && n >= 1 && n <= maxPages) set.add(n - 1);
      }
    }
    return Array.from(set).sort((a, b) => a - b);
  }

  function applyWatermarkSpec() {
    const trimmed = wmText.trim();
    if (!trimmed) {
      clearWatermarkSpec();
      return;
    }
    pushUndo();
    watermark = {
      text: trimmed,
      fontSizePt: Math.max(12, Math.min(144, Number(wmFontSize) || 54)),
      color: wmColor || '#dc2626',
      opacity: Math.max(0.05, Math.min(0.85, Number(wmOpacity) || 0.22)),
      angleDeg: Number(wmAngle) || 0,
      fontFamily,
      pageIndices: parsePageIndicesSpec(wmRangeMode, wmRangeText),
    };
    syncDirtyState();
  }

  function clearWatermarkSpec() {
    if (!watermark) return;
    pushUndo();
    watermark = null;
    syncDirtyState();
  }

  function applyHeaderFooterSpec() {
    const hasAny = [
      hfHeaderLeft,
      hfHeaderCenter,
      hfHeaderRight,
      hfFooterLeft,
      hfFooterCenter,
      hfFooterRight,
    ].some((s) => s.trim().length > 0);
    if (!hasAny) {
      clearHeaderFooterSpec();
      return;
    }
    pushUndo();
    headerFooter = {
      headerLeft: hfHeaderLeft.trim(),
      headerCenter: hfHeaderCenter.trim(),
      headerRight: hfHeaderRight.trim(),
      footerLeft: hfFooterLeft.trim(),
      footerCenter: hfFooterCenter.trim(),
      footerRight: hfFooterRight.trim(),
      fontSizePt: Math.max(6, Math.min(36, Number(hfFontSize) || 10)),
      color: hfColor || '#475569',
      marginPt: Math.max(10, Math.min(96, Number(hfMargin) || 24)),
      startPageNumber: Math.max(0, Math.round(Number(hfStartNum) || 1)),
      fontFamily,
      pageIndices: parsePageIndicesSpec(hfRangeMode, hfRangeText),
    };
    syncDirtyState();
  }

  function clearHeaderFooterSpec() {
    if (!headerFooter) return;
    pushUndo();
    headerFooter = null;
    syncDirtyState();
  }

  function formatSizeCompact(bytes: number): string {
    if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  }

  async function handleExportImages() {
    if (exportImgBusy) return;
    const folder = await openFileDialog({ directory: true, multiple: false });
    if (!folder || typeof folder !== 'string') return;
    const docId = mountedDocId || tab.meta.id;
    const savedCount = Math.max(1, tab.meta.pageCount || baselinePageCount);
    let indices = parsePageIndicesSpec(exportImgRangeMode, exportImgRangeText).filter(
      (i) => i < savedCount,
    );
    if (exportImgRangeMode === 'all') {
      indices = Array.from({ length: savedCount }, (_, i) => i);
    }
    if (indices.length === 0) return;
    const baseName = (tab.meta.title || 'document').replace(/\.pdf$/i, '');
    exportImgBusy = true;
    try {
      const res = await exportPdfPagesAsImages(
        docId,
        folder,
        baseName,
        indices,
        exportImgFormat,
        exportImgDpi,
        88,
      );
      onShowToast?.(strings.pdfExportImgToast(res.exportedCount), 'info');
      exportImgOpen = false;
    } catch (err) {
      onShowToast?.(String(err), 'error');
    } finally {
      exportImgBusy = false;
    }
  }

  async function handleCompressPdf(inPlace: boolean) {
    if (compressBusy) return;
    const docId = mountedDocId || tab.meta.id;
    let targetPath: string | null = null;
    if (!inPlace) {
      const cur = tab.meta.path || tab.meta.title || 'document.pdf';
      const dot = cur.lastIndexOf('.');
      const defaultPath = dot > 0 ? `${cur.slice(0, dot)}-compressed.pdf` : `${cur}-compressed.pdf`;
      const chosen = await saveFileDialog({
        defaultPath,
        filters: [{ name: 'PDF', extensions: ['pdf'] }],
      });
      if (!chosen || typeof chosen !== 'string') return;
      targetPath = chosen;
    }
    compressBusy = true;
    try {
      const res = await compressPdfDocument(docId, targetPath, compressPreset);
      const pct =
        res.beforeBytes > 0 ? Math.max(0, Math.round((res.savedBytes * 100) / res.beforeBytes)) : 0;
      if (res.inPlace && res.meta) {
        onTabMetaUpdated?.(res.meta, res.session ?? null);
        if (res.session) setTabEditFromSession(res.session);
        onBumpGeneration?.();
      }
      onShowToast?.(
        strings.pdfCompressToast(
          formatSizeCompact(res.beforeBytes),
          formatSizeCompact(res.afterBytes),
          pct,
        ),
        'info',
      );
      compressOpen = false;
    } catch (err) {
      onShowToast?.(String(err), 'error');
    } finally {
      compressBusy = false;
    }
  }

  async function handleProtectPdf() {
    if (securityBusy) return;
    if (!protectPw) return;
    if (protectPw !== protectConfirm) {
      onShowToast?.(strings.pdfProtectMismatchError, 'error');
      return;
    }
    const cur = tab.meta.path || tab.meta.title || 'document.pdf';
    const dot = cur.lastIndexOf('.');
    const defaultPath = dot > 0 ? `${cur.slice(0, dot)}-protected.pdf` : `${cur}-protected.pdf`;
    const chosen = await saveFileDialog({
      defaultPath,
      filters: [{ name: 'PDF', extensions: ['pdf'] }],
    });
    if (!chosen || typeof chosen !== 'string') return;
    const docId = mountedDocId || tab.meta.id;
    securityBusy = true;
    try {
      const res = await protectPdfDocument(
        docId,
        chosen,
        protectPw,
        protectOwnerPw.trim() || null,
        protectAllowPrint,
        protectAllowCopy,
        protectAllowModify,
      );
      protectPw = '';
      protectConfirm = '';
      protectOwnerPw = '';
      onShowToast?.(strings.pdfProtectToast(res.savedPath), 'info');
      securityOpen = false;
    } catch (err) {
      onShowToast?.(String(err), 'error');
    } finally {
      securityBusy = false;
    }
  }

  async function handleUnlockPdf() {
    if (securityBusy) return;
    const cur = tab.meta.path || tab.meta.title || 'document.pdf';
    const dot = cur.lastIndexOf('.');
    const defaultPath = dot > 0 ? `${cur.slice(0, dot)}-unlocked.pdf` : `${cur}-unlocked.pdf`;
    const chosen = await saveFileDialog({
      defaultPath,
      filters: [{ name: 'PDF', extensions: ['pdf'] }],
    });
    if (!chosen || typeof chosen !== 'string') return;
    const docId = mountedDocId || tab.meta.id;
    securityBusy = true;
    try {
      const res = await unlockPdfDocument(docId, chosen, unlockPw);
      unlockPw = '';
      onShowToast?.(strings.pdfUnlockToast(res.savedPath), 'info');
      securityOpen = false;
    } catch (err) {
      const msg = String(err);
      onShowToast?.(
        msg.includes('INCORRECT_PASSWORD') ? strings.pdfPasswordWrongError : msg,
        'error',
      );
    } finally {
      securityBusy = false;
    }
  }

  function handleOrganizerRotate(indices: number[]) {
    if (indices.length === 0) return;
    const set = new Set(indices);
    pushUndo();
    pageSlots = pageSlots.map((slot, i) =>
      set.has(i) ? { ...slot, extraRotDeg: (slot.extraRotDeg + 90) % 360 } : slot,
    );
    syncDirtyState();
  }

  function handleOrganizerDuplicate(indices: number[]) {
    if (indices.length === 0) return;
    const sorted = [...indices].sort((a, b) => a - b);
    const insertPos = Math.min(pageSlots.length, sorted[sorted.length - 1] + 1);
    const copies: PdfPageSlot[] = sorted
      .map((i) => pageSlots[i])
      .filter((s): s is PdfPageSlot => Boolean(s))
      .map((s) => ({
        key: s.origPageIndex < 0 ? `blank-${Date.now()}-${nextSeq++}` : `dup-${Date.now()}-${nextSeq++}`,
        origPageIndex: s.origPageIndex,
        extraRotDeg: s.extraRotDeg,
        blankSizePt: s.blankSizePt ? { ...s.blankSizePt } : null,
      }));
    if (copies.length === 0) return;
    pushUndo();
    const next = [...pageSlots];
    next.splice(insertPos, 0, ...copies);
    pageSlots = next;
    syncDirtyState();
  }

  function handleOrganizerInsertBlank(afterIndex: number, size: 'a4' | 'letter' | 'match') {
    let blankSizePt = { widthPt: 595.28, heightPt: 841.89 };
    if (size === 'letter') {
      blankSizePt = { widthPt: 612, heightPt: 792 };
    } else if (size === 'match') {
      const refSlot = pageSlots[Math.max(0, Math.min(pageSlots.length - 1, afterIndex))];
      if (refSlot && refSlot.origPageIndex < 0 && refSlot.blankSizePt) {
        blankSizePt = { ...refSlot.blankSizePt };
      } else {
        blankSizePt = getPageDimsPt(refSlot?.origPageIndex ?? 0);
      }
    }
    const insertPos = Math.max(0, Math.min(pageSlots.length, afterIndex + 1));
    pushUndo();
    const next = [...pageSlots];
    next.splice(insertPos, 0, {
      key: `blank-${Date.now()}-${nextSeq++}`,
      origPageIndex: -1,
      extraRotDeg: 0,
      blankSizePt,
    });
    pageSlots = next;
    onCurrentSlotChange?.(insertPos);
    syncDirtyState();
  }

  function handleOrganizerDelete(indices: number[]) {
    if (indices.length === 0) return;
    if (pageSlots.length - indices.length < 1) {
      onShowToast?.(strings.pdfDeleteLastPageGuard, 'error');
      return;
    }
    const set = new Set(indices);
    pushUndo();
    const next = pageSlots.filter((_, i) => !set.has(i));
    pageSlots = next;
    onCurrentSlotChange?.(Math.min(safeSlotIndex(), next.length - 1));
    syncDirtyState();
  }

  function handleOrganizerReorder(fromIndices: number[], targetIndex: number) {
    if (fromIndices.length === 0) return;
    const fromSet = new Set(fromIndices);
    const moving = pageSlots.filter((_, i) => fromSet.has(i));
    const remaining = pageSlots.filter((_, i) => !fromSet.has(i));
    let adjustedTarget = targetIndex;
    for (const fi of fromSet) {
      if (fi < targetIndex) adjustedTarget -= 1;
    }
    adjustedTarget = Math.max(0, Math.min(remaining.length, adjustedTarget));
    const next = [...remaining];
    next.splice(adjustedTarget, 0, ...moving);
    const unchanged = next.every((s, i) => s.key === pageSlots[i]?.key);
    if (unchanged) return;
    pushUndo();
    pageSlots = next;
    onCurrentSlotChange?.(adjustedTarget);
    syncDirtyState();
  }

  function rotateCurrentPage() {
    const idx = safeSlotIndex();
    if (!pageSlots[idx]) return;
    pushUndo();
    pageSlots = pageSlots.map((slot, i) =>
      i === idx ? { ...slot, extraRotDeg: (slot.extraRotDeg + 90) % 360 } : slot,
    );
    syncDirtyState();
  }

  function moveCurrentPage(delta: -1 | 1) {
    const idx = safeSlotIndex();
    const target = idx + delta;
    if (target < 0 || target >= pageSlots.length) return;
    pushUndo();
    const next = [...pageSlots];
    const [moved] = next.splice(idx, 1);
    next.splice(target, 0, moved);
    pageSlots = next;
    onCurrentSlotChange?.(target);
    syncDirtyState();
  }

  function deleteCurrentPage() {
    if (pageSlots.length <= 1) {
      onShowToast?.(strings.pdfDeleteLastPageGuard, 'error');
      return;
    }
    const idx = safeSlotIndex();
    pushUndo();
    const next = pageSlots.filter((_, i) => i !== idx);
    pageSlots = next;
    onCurrentSlotChange?.(Math.min(idx, next.length - 1));
    syncDirtyState();
  }

  async function handleMergePdf() {
    const picked = await openFileDialog({
      multiple: false,
      filters: [{ name: 'PDF', extensions: ['pdf'] }],
    });
    if (!picked || typeof picked !== 'string') return;
    const docId = mountedDocId || tab.meta.id;
    if (!isTabActivelyEditing(docId)) return;
    const parts = picked.replaceAll('\\', '/').split('/');
    const title = parts[parts.length - 1] || picked;
    pushUndo();
    mergedFiles = [
      ...mergedFiles,
      {
        id: `merge-${Date.now()}-${nextSeq++}`,
        sourcePath: picked,
        title,
        insertAt: null,
      },
    ];
    syncDirtyState();
  }

  function clamp01(v: number): number {
    return Math.max(0, Math.min(1, v));
  }

  function onClickExistingBlock(block: PdfTextBlock) {
    const existing = textEdits.find(
      (te) => te.blockId === block.id && te.origPageIndex === block.pageIndex,
    );
    if (existing) {
      selectedItem = { kind: 'textEdit', id: existing.id };
      activeInlineEditId = existing.id;
      syncToolbarFromSelected(selectedItem);
      return;
    }

    const id = `edit-${Date.now()}-${nextSeq++}`;
    const style: PdfTextStyle = {
      fontFamily: block.fontFamily || (block.isRtl ? 'IBM Plex Sans Arabic' : 'Segoe UI'),
      fontSizePt: Math.max(6, Math.min(96, Math.round(block.fontSizePt * 10) / 10)),
      bold: block.bold,
      italic: block.italic,
      underline: false,
      strikethrough: false,
      color: block.color || '#111827',
      fillColor: null,
      borderColor: null,
      borderWidth: 0,
      align: block.isRtl ? 'right' : 'left',
      direction: block.isRtl ? 'rtl' : 'ltr',
      lineHeight: 1.25,
      opacity: 1,
    };

    const entry: PdfActiveTextEdit = {
      id,
      blockId: block.id,
      origPageIndex: block.pageIndex,
      source: block.source,
      origText: block.text,
      text: block.text,
      origRect: [...block.rect] as [number, number, number, number],
      rect: [...block.rect] as [number, number, number, number],
      origPdfRect: block.pdfRect ? ([...block.pdfRect] as [number, number, number, number]) : null,
      baselineYPt: block.baselineYPt ?? null,
      originXPt: block.originXPt ?? null,
      rightXPt: block.rightXPt ?? null,
      origFontName: block.origFontName ?? null,
      removeObjectIndices: [...block.objectIndices],
      paintCover: block.needsBackgroundPatch || block.source === 'ocr',
      coverColor: block.bgColor || '#ffffff',
      origStyle: { ...style },
      style,
    };
    textEdits = [...textEdits, entry];
    selectedItem = { kind: 'textEdit', id };
    activeInlineEditId = id;
    syncToolbarFromSelected(selectedItem);
    syncDirtyState();
  }

  function onUpdateTextEditText(editId: string, text: string) {
    const existing = textEdits.find((te) => te.id === editId);
    if (existing && !isTextEditModified(existing) && text !== existing.origText) {
      pushUndo();
    }
    textEdits = textEdits.map((te) => (te.id === editId ? { ...te, text } : te));
    syncDirtyState();
  }

  function onCommitInlineEdit() {
    if (!activeInlineEditId) return;
    const id = activeInlineEditId;
    activeInlineEditId = null;
    const te = textEdits.find((t) => t.id === id);
    if (!te) return;
    // Zero-destruction dirty guard: if the user clicked a text block and left it
    // untouched (same text, same position, same style), drop it so original PDF
    // glyphs and backgrounds are never touched.
    if (!isTextEditModified(te)) {
      textEdits = textEdits.filter((t) => t.id !== id);
      if (selectedItem?.kind === 'textEdit' && selectedItem.id === id) {
        selectedItem = null;
      }
    }
    syncDirtyState();
  }

  function onDoubleClickItem(item: PdfSelectedItem) {
    selectedItem = item;
    syncToolbarFromSelected(item);
    if (item.kind === 'textEdit') {
      activeInlineEditId = item.id;
      return;
    }
    const ann = annotations.find((a) => a.id === item.id);
    if (ann && (ann.kind === 'freeText' || ann.kind === 'note') && ann.rect) {
      // Non-destructive inline edit: keep annotation intact until user explicitly applies changes.
      pendingTextInput = {
        origPageIndex: ann.origPageIndex,
        slotKey: ann.slotKey ?? `orig-${ann.origPageIndex}`,
        kind: ann.kind,
        x: ann.rect[0],
        y: ann.rect[1],
        text: ann.text ?? '',
        editingId: ann.id,
      };
    }
  }

  function onStartMoveItem(
    item: PdfSelectedItem,
    slotKey: string,
    origPageIndex: number,
    nx: number,
    ny: number,
  ) {
    if (activeTool === 'eraser') {
      onDeleteItem(item);
      return;
    }
    selectedItem = item;
    activeInlineEditId = null;
    syncToolbarFromSelected(item);

    if (item.kind === 'textEdit') {
      const te = textEdits.find((t) => t.id === item.id);
      if (!te) return;
      transformDrag = {
        mode: 'move',
        item,
        slotKey,
        origPageIndex,
        startNx: clamp01(nx),
        startNy: clamp01(ny),
        startRect: [...te.rect] as [number, number, number, number],
        pushedUndo: false,
      };
    } else {
      const ann = annotations.find((a) => a.id === item.id);
      if (!ann) return;
      transformDrag = {
        mode: 'move',
        item,
        slotKey,
        origPageIndex,
        startNx: clamp01(nx),
        startNy: clamp01(ny),
        startRect: ann.rect
          ? ([...ann.rect] as [number, number, number, number])
          : [0, 0, 0.1, 0.1],
        startPoints: ann.points ? ann.points.map((p) => ({ ...p })) : undefined,
        pushedUndo: false,
      };
    }
  }

  function onStartResizeItem(
    item: PdfSelectedItem,
    slotKey: string,
    origPageIndex: number,
    handle: PdfResizeHandle,
    nx: number,
    ny: number,
  ) {
    selectedItem = item;
    activeInlineEditId = null;
    const rect =
      item.kind === 'textEdit'
        ? textEdits.find((t) => t.id === item.id)?.rect
        : annotations.find((a) => a.id === item.id)?.rect;
    if (!rect) return;
    transformDrag = {
      mode: 'resize',
      item,
      slotKey,
      origPageIndex,
      handle,
      startNx: clamp01(nx),
      startNy: clamp01(ny),
      startRect: [...rect] as [number, number, number, number],
      pushedUndo: false,
    };
  }

  function onPagePointerDown(
    slotKey: string,
    origPageIndex: number,
    nx: number,
    ny: number,
    _e: PointerEvent,
  ) {
    const x = clamp01(nx);
    const y = clamp01(ny);

    if (activeInlineEditId) {
      onCommitInlineEdit();
    }

    if (activeTool === 'select' || activeTool === 'eraser' || activeTool === 'editText') {
      selectedItem = null;
      return;
    }

    if (activeTool === 'freeText' || activeTool === 'note') {
      pendingTextInput = {
        origPageIndex,
        slotKey,
        kind: activeTool,
        x,
        y,
        text: '',
      };
      return;
    }

    dragOrigin = { slotKey, origPageIndex, x, y, points: [{ x, y }] };
    const id = `ann-${Date.now()}-${nextSeq++}`;
    const fillVal = currentFillColorForStyle('#ffffff');

    if (activeTool === 'ink') {
      draftAnnotation = {
        id,
        pageIndex: Math.max(0, origPageIndex),
        origPageIndex,
        slotKey,
        kind: 'ink',
        color: activeColor,
        opacity: activeOpacity,
        strokeWidth,
        rect: null,
        points: [{ x, y }],
      };
    } else if (activeTool === 'line' || activeTool === 'arrow') {
      draftAnnotation = {
        id,
        pageIndex: Math.max(0, origPageIndex),
        origPageIndex,
        slotKey,
        kind: 'line',
        color: activeColor,
        opacity: activeOpacity,
        strokeWidth,
        rect: null,
        points: [
          { x, y },
          { x, y },
        ],
        arrowEnd: activeTool === 'arrow',
      };
    } else {
      const kind =
        activeTool === 'highlight'
          ? 'highlight'
          : activeTool === 'underline'
            ? 'underline'
            : activeTool === 'strikeOut'
              ? 'strikeOut'
              : activeTool === 'ellipse'
                ? 'ellipse'
                : activeTool === 'redact'
                  ? 'redact'
                  : 'rect';
      draftAnnotation = {
        id,
        pageIndex: Math.max(0, origPageIndex),
        origPageIndex,
        slotKey,
        kind,
        color: kind === 'redact' ? activeColor || '#000000' : activeColor,
        opacity: kind === 'highlight' ? Math.min(activeOpacity, 0.45) : kind === 'redact' ? 1 : activeOpacity,
        strokeWidth,
        rect: [x, y, 0.001, 0.001],
        fillColor: kind === 'rect' || kind === 'ellipse' ? fillVal : null,
      };
    }
  }

  function onPagePointerMove(
    slotKey: string,
    _origPageIndex: number,
    nx: number,
    ny: number,
    _e: PointerEvent,
  ) {
    const x = clamp01(nx);
    const y = clamp01(ny);

    if (transformDrag && transformDrag.slotKey === slotKey) {
      const dx = x - transformDrag.startNx;
      const dy = y - transformDrag.startNy;
      if (!transformDrag.pushedUndo && (Math.abs(dx) > 0.002 || Math.abs(dy) > 0.002)) {
        pushUndo();
        transformDrag.pushedUndo = true;
      }
      if (!transformDrag.pushedUndo) return;

      if (transformDrag.mode === 'move') {
        if (transformDrag.item.kind === 'textEdit') {
          const [sx, sy, sw, sh] = transformDrag.startRect;
          const nextRect: [number, number, number, number] = [
            Math.max(0, Math.min(1 - sw, sx + dx)),
            Math.max(0, Math.min(1 - sh, sy + dy)),
            sw,
            sh,
          ];
          const tid = transformDrag.item.id;
          textEdits = textEdits.map((t) => (t.id === tid ? { ...t, rect: nextRect } : t));
        } else {
          const aid = transformDrag.item.id;
          const [sx, sy, sw, sh] = transformDrag.startRect;
          const nextRect: [number, number, number, number] = [
            Math.max(0, Math.min(1 - sw, sx + dx)),
            Math.max(0, Math.min(1 - sh, sy + dy)),
            sw,
            sh,
          ];
          const nextPts = transformDrag.startPoints?.map((p) => ({
            x: clamp01(p.x + dx),
            y: clamp01(p.y + dy),
          }));
          annotations = annotations.map((a) =>
            a.id === aid
              ? {
                  ...a,
                  rect: a.rect ? nextRect : a.rect,
                  points: nextPts ?? a.points,
                  modified: true,
                }
              : a,
          );
        }
      } else if (transformDrag.mode === 'resize' && transformDrag.handle) {
        const [sx, sy, sw, sh] = transformDrag.startRect;
        let x0 = sx;
        let y0 = sy;
        let x1 = sx + sw;
        let y1 = sy + sh;
        const h = transformDrag.handle;
        if (h.includes('w')) x0 = Math.min(x1 - 0.02, Math.max(0, sx + dx));
        if (h.includes('e')) x1 = Math.max(x0 + 0.02, Math.min(1, sx + sw + dx));
        if (h.includes('n')) y0 = Math.min(y1 - 0.015, Math.max(0, sy + dy));
        if (h.includes('s')) y1 = Math.max(y0 + 0.015, Math.min(1, sy + sh + dy));
        const nextRect: [number, number, number, number] = [x0, y0, x1 - x0, y1 - y0];
        if (transformDrag.item.kind === 'textEdit') {
          const tid = transformDrag.item.id;
          textEdits = textEdits.map((t) => (t.id === tid ? { ...t, rect: nextRect } : t));
        } else {
          const aid = transformDrag.item.id;
          annotations = annotations.map((a) =>
            a.id === aid
              ? {
                  ...a,
                  rect: nextRect,
                  stampPngBase64: a.kind === 'freeText' ? null : a.stampPngBase64,
                  modified: true,
                }
              : a,
          );
        }
      }
      return;
    }

    if (!dragOrigin || !draftAnnotation || dragOrigin.slotKey !== slotKey) return;

    if (draftAnnotation.kind === 'ink') {
      const pts = dragOrigin.points;
      const prev = pts[pts.length - 1];
      if (!prev || Math.hypot(x - prev.x, y - prev.y) >= 0.004) {
        dragOrigin.points = [...pts, { x, y }];
        draftAnnotation = { ...draftAnnotation, points: dragOrigin.points };
      }
    } else if (draftAnnotation.kind === 'line') {
      draftAnnotation = {
        ...draftAnnotation,
        points: [
          { x: dragOrigin.x, y: dragOrigin.y },
          { x, y },
        ],
      };
    } else {
      const rx = Math.min(dragOrigin.x, x);
      const ry = Math.min(dragOrigin.y, y);
      const rw = Math.abs(x - dragOrigin.x);
      const rh = Math.abs(y - dragOrigin.y);
      draftAnnotation = { ...draftAnnotation, rect: [rx, ry, rw, rh] };
    }
  }

  function onPagePointerUp(
    slotKey: string,
    origPageIndex: number,
    _nx: number,
    _ny: number,
    _e: PointerEvent,
  ) {
    if (transformDrag) {
      const didPush = transformDrag.pushedUndo;
      transformDrag = null;
      if (didPush) syncDirtyState();
      return;
    }

    if (!dragOrigin || !draftAnnotation || dragOrigin.slotKey !== slotKey) {
      dragOrigin = null;
      draftAnnotation = null;
      return;
    }
    const finalAnn = draftAnnotation;
    dragOrigin = null;
    draftAnnotation = null;

    // Smart Text-Snap for Highlight, Underline, and StrikeOut: snap cleanly to overlapped
    // digital text lines (multi-line drag emits one snapped markup per line in a single undo step).
    if (
      (finalAnn.kind === 'highlight' ||
        finalAnn.kind === 'underline' ||
        finalAnn.kind === 'strikeOut') &&
      finalAnn.rect
    ) {
      const [rx, ry, rw, rh] = finalAnn.rect;
      const blocks = inspectedPages[origPageIndex]?.blocks ?? [];
      const rx1 = rx + rw;
      const ry1 = ry + rh;
      const isClickSnap = rw < 0.015 && rh < 0.015;
      const hits = blocks
        .filter((blk) => {
          const [bx, by, bw, bh] = blk.rect;
          const bx1 = bx + bw;
          const by1 = by + bh;
          if (isClickSnap) {
            return rx >= bx - 0.004 && rx <= bx1 + 0.004 && ry >= by - 0.004 && ry <= by1 + 0.004;
          }
          const ix = Math.min(rx1, bx1) - Math.max(rx, bx);
          const iy = Math.min(ry1, by1) - Math.max(ry, by);
          const cy = by + bh * 0.5;
          const vertMatch = (cy >= ry && cy <= ry1) || (iy > 0 && iy >= bh * 0.3);
          return ix > 0.003 && vertMatch;
        })
        .sort((a, b) => a.rect[1] - b.rect[1]);

      if (hits.length > 0) {
        pushUndo();
        const snapped: PdfStudioAnnotation[] = hits.map((blk, i) => {
          const [bx, by, bw, bh] = blk.rect;
          const sx0 = isClickSnap ? bx : Math.max(bx, rx);
          const sx1 = isClickSnap ? bx + bw : Math.min(bx + bw, rx1);
          const sy0 = Math.max(0, by - 0.001);
          const sh = Math.min(1 - sy0, bh + 0.002);
          return {
            ...finalAnn,
            id: i === 0 ? finalAnn.id : `ann-${Date.now()}-${nextSeq++}`,
            rect: [sx0, sy0, Math.max(0.006, sx1 - sx0), sh],
          };
        });
        annotations = [...annotations, ...snapped];
        selectedItem = { kind: 'annotation', id: snapped[snapped.length - 1].id };
        syncDirtyState();
        return;
      }
    }

    if (finalAnn.kind === 'ink') {
      if (!finalAnn.points || finalAnn.points.length < 2) return;
    } else if (finalAnn.kind === 'line') {
      if (!finalAnn.points || finalAnn.points.length < 2) return;
      const [p0, p1] = finalAnn.points;
      if (Math.hypot(p1.x - p0.x, p1.y - p0.y) < 0.01) return;
    } else if (finalAnn.rect) {
      const [, , w, h] = finalAnn.rect;
      if (w < 0.008 && h < 0.008) return;
    }

    pushUndo();
    annotations = [...annotations, finalAnn];
    selectedItem = { kind: 'annotation', id: finalAnn.id };
    syncDirtyState();
  }

  function onSelectItem(item: PdfSelectedItem | null) {
    if (activeTool === 'eraser' && item) {
      onDeleteItem(item);
      return;
    }
    selectedItem = item;
    if (activeInlineEditId && (!item || item.id !== activeInlineEditId)) {
      onCommitInlineEdit();
    }
    syncToolbarFromSelected(item);
  }

  function onDeleteItem(item: PdfSelectedItem) {
    if (item.kind === 'textEdit') {
      if (!textEdits.some((t) => t.id === item.id)) return;
      pushUndo();
      // Restore original block by removing the textEdit entry
      textEdits = textEdits.filter((t) => t.id !== item.id);
      if (selectedItem?.id === item.id) selectedItem = null;
      if (activeInlineEditId === item.id) activeInlineEditId = null;
      syncDirtyState();
      return;
    }
    const target = annotations.find((a) => a.id === item.id);
    if (!target) return;
    pushUndo();
    if (target.existingAnnotIndex != null) {
      removedExistingAnnots = [
        ...removedExistingAnnots,
        { origPageIndex: target.origPageIndex, annotIndex: target.existingAnnotIndex },
      ];
    }
    annotations = annotations.filter((a) => a.id !== item.id);
    if (selectedItem?.id === item.id) selectedItem = null;
    syncDirtyState();
  }

  function handleDuplicateSelected() {
    if (!selectedItem || selectedItem.kind !== 'annotation') return;
    const orig = annotations.find((a) => a.id === selectedItem?.id);
    if (!orig) return;
    const id = `ann-${Date.now()}-${nextSeq++}`;
    pushUndo();
    const cloned: PdfStudioAnnotation = {
      ...orig,
      id,
      existingAnnotIndex: null,
      modified: true,
      rect: orig.rect
        ? ([
            Math.min(0.95, orig.rect[0] + 0.025),
            Math.min(0.95, orig.rect[1] + 0.025),
            orig.rect[2],
            orig.rect[3],
          ] as [number, number, number, number])
        : null,
      points: orig.points?.map((p) => ({ x: clamp01(p.x + 0.025), y: clamp01(p.y + 0.025) })),
    };
    annotations = [...annotations, cloned];
    selectedItem = { kind: 'annotation', id };
    syncDirtyState();
  }

  function onUpdatePendingText(text: string) {
    if (!pendingTextInput) return;
    pendingTextInput = { ...pendingTextInput, text };
  }

  function onCommitPendingText() {
    const pending = pendingTextInput;
    pendingTextInput = null;
    if (!pending) return;
    const text = pending.text.trim();

    if (pending.editingId) {
      const editId = pending.editingId;
      if (!text) {
        onDeleteItem({ kind: 'annotation', id: editId });
        return;
      }
      const orig = annotations.find((a) => a.id === editId);
      if (!orig) return;
      if ((orig.text ?? '').trim() === text) {
        selectedItem = { kind: 'annotation', id: orig.id };
        return;
      }
      pushUndo();
      let nextRect = orig.rect;
      if (orig.kind === 'freeText' && orig.rect) {
        const dims = getPageDimsPt(orig.origPageIndex);
        const curStyle: PdfTextStyle = {
          fontFamily: orig.fontFamily || fontFamily,
          fontSizePt: orig.fontSize ?? fontSize,
          bold: Boolean(orig.bold),
          italic: Boolean(orig.italic),
          underline: Boolean(orig.underline),
          strikethrough: Boolean(orig.strikethrough),
          color: orig.color,
          fillColor: orig.fillColor ?? null,
          borderColor: orig.borderColor ?? null,
          borderWidth: orig.borderColor ? orig.strokeWidth : 0,
          align: orig.align ?? textAlign,
          direction: orig.direction ?? textDir,
          lineHeight: orig.lineHeight ?? lineHeight,
          opacity: orig.opacity,
        };
        const widthPt = Math.max(48, orig.rect[2] * dims.widthPt);
        const stamp = renderRichTextStampPng(text, curStyle, widthPt);
        const neededH = stamp ? Math.min(0.85, Math.max(orig.rect[3], stamp.heightPt / dims.heightPt)) : orig.rect[3];
        nextRect = [orig.rect[0], orig.rect[1], orig.rect[2], Math.min(1 - orig.rect[1], neededH)];
      }
      annotations = annotations.map((a) =>
        a.id === editId
          ? {
              ...a,
              text,
              rect: nextRect,
              stampPngBase64: a.kind === 'freeText' ? null : a.stampPngBase64,
              modified: true,
            }
          : a,
      );
      selectedItem = { kind: 'annotation', id: editId };
      syncDirtyState();
      return;
    }

    if (!text) return;
    const id = `ann-${Date.now()}-${nextSeq++}`;

    pushUndo();
    if (pending.kind === 'freeText') {
      const style = currentTextStyle('#ffffff');
      const dims = getPageDimsPt(pending.origPageIndex);
      const defaultWidthPt = Math.min(dims.widthPt * 0.55, 280);
      const stamp = renderRichTextStampPng(text, style, defaultWidthPt);
      const boxW = stamp ? Math.min(0.85, Math.max(0.1, stamp.widthPt / dims.widthPt)) : 0.3;
      const boxH = stamp ? Math.min(0.5, Math.max(0.035, stamp.heightPt / dims.heightPt)) : 0.06;
      const clampedX = Math.min(pending.x, Math.max(0, 1 - boxW));
      const clampedY = Math.min(pending.y, Math.max(0, 1 - boxH));
      annotations = [
        ...annotations,
        {
          id,
          pageIndex: Math.max(0, pending.origPageIndex),
          origPageIndex: pending.origPageIndex,
          slotKey: pending.slotKey ?? currentSlotKey(),
          kind: 'freeText',
          color: style.color,
          opacity: style.opacity,
          strokeWidth: borderMode === 'custom' ? strokeWidth : 1,
          rect: [clampedX, clampedY, boxW, boxH],
          text,
          fontSize: style.fontSizePt,
          fontFamily: style.fontFamily,
          bold: style.bold,
          italic: style.italic,
          underline: style.underline,
          strikethrough: style.strikethrough,
          align: style.align,
          direction: style.direction,
          lineHeight: style.lineHeight,
          fillColor: style.fillColor,
          borderColor: style.borderColor,
          stampPngBase64: stamp?.base64 ?? null,
        },
      ];
    } else {
      annotations = [
        ...annotations,
        {
          id,
          pageIndex: Math.max(0, pending.origPageIndex),
          origPageIndex: pending.origPageIndex,
          slotKey: pending.slotKey ?? currentSlotKey(),
          kind: 'note',
          color: activeColor,
          opacity: 1,
          strokeWidth: 1,
          rect: [Math.min(pending.x, 0.94), Math.min(pending.y, 0.94), 0.04, 0.04],
          text,
          fontSize: 12,
        },
      ];
    }
    selectedItem = { kind: 'annotation', id };
    syncDirtyState();
  }

  function onCancelPendingText() {
    pendingTextInput = null;
  }

  function compileEditPlan(): {
    pageOps: PdfPageOp[];
    compiledAnnotations: PdfAnnotation[];
    removeAnnotIndices: PdfAnnotRemoval[];
    compiledReplacements: PdfTextReplacement[];
    compiledOcrLayers: PdfSearchableOcrLine[];
    compiledFormUpdates: PdfFormFieldUpdate[];
    flattenFormsFlag: boolean;
  } {
    if (activeInlineEditId) {
      onCommitInlineEdit();
    }

    const pageOps: PdfPageOp[] = [];
    const workingKeys: string[] = Array.from({ length: baselinePageCount }, (_, i) => `orig-${i}`);
    const claimedOrig = new Set<number>();
    const slotToWorkingKey = new Map<string, string>();

    // Pass 0: Claim primary original slots first (`orig-N`).
    for (const s of pageSlots) {
      if (s.origPageIndex >= 0 && s.key === `orig-${s.origPageIndex}`) {
        claimedOrig.add(s.origPageIndex);
        slotToWorkingKey.set(s.key, s.key);
      }
    }

    // Pass 1 (Duplicate): Map surviving duplicates (reusing original if orig-N was deleted).
    for (const s of pageSlots) {
      if (s.origPageIndex >= 0 && !slotToWorkingKey.has(s.key)) {
        const origKey = `orig-${s.origPageIndex}`;
        if (!claimedOrig.has(s.origPageIndex)) {
          claimedOrig.add(s.origPageIndex);
          slotToWorkingKey.set(s.key, origKey);
        } else {
          const curIdx = workingKeys.indexOf(origKey);
          if (curIdx >= 0) {
            pageOps.push({ op: 'duplicate', pageIndex: curIdx, insertAt: workingKeys.length });
            workingKeys.push(s.key);
            slotToWorkingKey.set(s.key, s.key);
          }
        }
      }
    }

    // Pass 2 (InsertBlank): Insert blank pages BEFORE deletes so deleting all original pages never fails.
    for (const s of pageSlots) {
      if (s.origPageIndex < 0) {
        pageOps.push({
          op: 'insertBlank',
          insertAt: workingKeys.length,
          widthPt: s.blankSizePt?.widthPt ?? 595.28,
          heightPt: s.blankSizePt?.heightPt ?? 841.89,
        });
        workingKeys.push(s.key);
        slotToWorkingKey.set(s.key, s.key);
      }
    }

    // Pass 3 (Delete): Remove unclaimed original pages from highest index downward.
    for (let i = workingKeys.length - 1; i >= 0; i--) {
      const wk = workingKeys[i];
      if (wk.startsWith('orig-')) {
        const origIdx = Number(wk.slice(5));
        if (!claimedOrig.has(origIdx)) {
          pageOps.push({ op: 'delete', pageIndex: i });
          workingKeys.splice(i, 1);
        }
      }
    }

    // Pass 4 (Reorder): Match exact final `pageSlots` order.
    const desiredOrder = pageSlots.map((s) =>
      workingKeys.indexOf(slotToWorkingKey.get(s.key) ?? s.key),
    );
    const isIdentity =
      desiredOrder.length === workingKeys.length &&
      desiredOrder.every((val, idx) => val === idx);
    if (!isIdentity && desiredOrder.length === workingKeys.length && desiredOrder.every((v) => v >= 0)) {
      pageOps.push({ op: 'reorder', order: desiredOrder });
    }

    // Pass 5 (Rotate): Apply per-slot rotations.
    for (let finalIdx = 0; finalIdx < pageSlots.length; finalIdx++) {
      const deg = ((pageSlots[finalIdx].extraRotDeg % 360) + 360) % 360;
      if (deg !== 0) {
        pageOps.push({ op: 'rotate', pageIndex: finalIdx, deltaDeg: deg });
      }
    }

    // Pass 6 (MergeFile): Append/insert merged PDFs.
    for (const m of mergedFiles) {
      pageOps.push({ op: 'mergeFile', sourcePath: m.sourcePath, insertAt: m.insertAt });
    }

    const findPrimarySlotIndex = (origIdx: number): number => {
      const exact = pageSlots.findIndex((s) => s.key === `orig-${origIdx}`);
      if (exact >= 0) return exact;
      return pageSlots.findIndex((s) => s.origPageIndex === origIdx);
    };

    const compiledAnnotations: PdfAnnotation[] = [];
    const removeAnnotIndices: PdfAnnotRemoval[] = [];
    for (const rem of removedExistingAnnots) {
      const finalIdx = findPrimarySlotIndex(rem.origPageIndex);
      if (finalIdx >= 0) {
        removeAnnotIndices.push({ pageIndex: finalIdx, annotIndex: rem.annotIndex });
      }
    }
    for (const ann of annotations) {
      const finalIdx = ann.slotKey
        ? pageSlots.findIndex((s) => s.key === ann.slotKey)
        : findPrimarySlotIndex(ann.origPageIndex);
      if (finalIdx < 0) continue;
      // Zero-destruction round-trip: leave untouched loaded PDF annotations byte-for-byte intact.
      if (ann.existingAnnotIndex != null && !ann.modified) {
        continue;
      }
      if (ann.existingAnnotIndex != null && ann.modified) {
        removeAnnotIndices.push({ pageIndex: finalIdx, annotIndex: ann.existingAnnotIndex });
      }
      let stamp = ann.stampPngBase64 ?? null;
      if (ann.kind === 'freeText' && ann.text) {
        // pack-pdf v0.5.1 renders FreeText as crisp vector TrueType outlines inside /AP Form XObjects.
        stamp = null;
      }
      compiledAnnotations.push({
        id: ann.id,
        pageIndex: finalIdx,
        origPageIndex: ann.origPageIndex,
        kind: ann.kind,
        color: ann.color,
        opacity: ann.opacity,
        strokeWidth: ann.strokeWidth,
        rect: ann.rect ?? null,
        points: ann.points,
        text: ann.text ?? null,
        fontSize: ann.fontSize ?? null,
        stampPngBase64: stamp,
        fillColor: ann.fillColor ?? null,
        borderColor: ann.borderColor ?? null,
        fontFamily: ann.fontFamily ?? null,
        bold: ann.bold ?? null,
        italic: ann.italic ?? null,
        underline: ann.underline ?? null,
        strikethrough: ann.strikethrough ?? null,
        align: ann.align ?? null,
        direction: ann.direction ?? null,
        lineHeight: ann.lineHeight ?? null,
        arrowEnd: ann.arrowEnd ?? null,
      });
    }

    const compiledReplacements: PdfTextReplacement[] = [];
    const editedBlockKeys = new Set<string>();
    for (const te of textEdits) {
      if (!isTextEditModified(te)) continue;
      const finalIdx = pageSlots.findIndex((s) => s.origPageIndex === te.origPageIndex);
      if (finalIdx < 0) continue;
      editedBlockKeys.add(`${te.origPageIndex}:${te.blockId}`);

      const trimmed = te.text.trim();
      const movedOrResized = isTextEditRectChanged(te);

      compiledReplacements.push({
        id: te.id,
        pageIndex: finalIdx,
        origPageIndex: te.origPageIndex,
        origRect: te.origRect,
        newRect: [...te.rect] as [number, number, number, number],
        removeObjectIndices: te.removeObjectIndices,
        paintCover: te.paintCover,
        coverColor: te.coverColor || '#ffffff',
        newText: trimmed,
        renderedPngBase64: null,
        fontSizePt: te.style.fontSizePt,
        origPdfRect: te.origPdfRect ?? null,
        baselineYPt: te.baselineYPt ?? null,
        originXPt: te.originXPt ?? null,
        rightXPt: te.rightXPt ?? null,
        origFontName: te.origFontName ?? null,
        fontFamily: te.style.fontFamily,
        bold: te.style.bold,
        italic: te.style.italic,
        underline: te.style.underline,
        strikethrough: te.style.strikethrough,
        color: te.style.color,
        fillColor: te.style.fillColor ?? null,
        align: te.style.align,
        direction: te.style.direction,
        lineHeight: te.style.lineHeight,
        opacity: te.style.opacity,
        movedOrResized,
      });
    }

    const compiledOcrLayers: PdfSearchableOcrLine[] = [];
    for (const [origKey, enabled] of Object.entries(ocrSearchablePages)) {
      if (!enabled) continue;
      const origIdx = Number(origKey);
      const finalIdx = pageSlots.findIndex((s) => s.origPageIndex === origIdx);
      if (finalIdx < 0) continue;
      const insp = inspectedPages[origIdx];
      if (!insp) continue;
      for (const blk of insp.blocks) {
        if (blk.source !== 'ocr') continue;
        // Skip blocks already emitted as textReplacements (which emit their own searchable layer).
        if (editedBlockKeys.has(`${origIdx}:${blk.id}`)) continue;
        compiledOcrLayers.push({
          pageIndex: finalIdx,
          rect: blk.rect,
          text: blk.text,
          fontSizePt: blk.fontSizePt,
        });
      }
    }

    const compiledFormUpdates: PdfFormFieldUpdate[] = [];
    for (const f of formFields) {
      const curVal = formValues[f.id] ?? '';
      const origVal = origFormValues[f.id] ?? '';
      if (curVal !== origVal || flattenForms) {
        const finalIdx = pageSlots.findIndex((s) => s.origPageIndex === f.pageIndex);
        if (finalIdx < 0) continue;
        compiledFormUpdates.push({
          pageIndex: finalIdx,
          annotIndex: f.annotIndex,
          fieldName: f.fieldName,
          value: curVal,
        });
      }
    }

    return {
      pageOps,
      compiledAnnotations,
      removeAnnotIndices,
      compiledReplacements,
      compiledOcrLayers,
      compiledFormUpdates,
      flattenFormsFlag: flattenForms,
    };
  }

  function resetAfterSave(nextPageCount: number) {
    baselinePageCount = Math.max(1, nextPageCount);
    pageSlots = initialSlotsForCount(baselinePageCount);
    mergedFiles = [];
    annotations = [];
    removedExistingAnnots = [];
    loadedAnnotPages.clear();
    hideNativeAnnotsPages = {};
    textEdits = [];
    inspectedPages = {};
    inspectingPages.clear();
    ocrSearchablePages = {};
    ocrCompletedPages = {};
    flattenForms = false;
    watermark = null;
    headerFooter = null;
    undoStack = [];
    redoStack = [];
    selectedItem = null;
    activeInlineEditId = null;
    pendingTextInput = null;
    draftAnnotation = null;
    externalConflictOpen = false;
    syncDirtyState();
    void ensurePageInspected(0);
    void loadDocumentForms();
  }

  function suggestSaveAsPath(): string {
    const cur = tab.meta.path || tab.meta.title || 'document.pdf';
    const dot = cur.lastIndexOf('.');
    if (dot > 0) {
      return `${cur.slice(0, dot)}-edited.pdf`;
    }
    return `${cur}-edited.pdf`;
  }

  async function performReplaceOriginal(forceOverwrite = false): Promise<boolean> {
    const docId = mountedDocId || tab.meta.id;
    const {
      pageOps,
      compiledAnnotations,
      removeAnnotIndices,
      compiledReplacements,
      compiledOcrLayers,
      compiledFormUpdates,
      flattenFormsFlag,
    } = compileEditPlan();
    saveDecisionBusy = true;
    patchTabEdit(docId, { saving: true });
    try {
      const res = await savePdfEdits(
        docId,
        pageOps,
        compiledAnnotations,
        forceOverwrite,
        compiledReplacements,
        compiledOcrLayers,
        removeAnnotIndices,
        compiledFormUpdates,
        flattenFormsFlag,
        watermark,
        headerFooter,
      );
      if (!isTabActivelyEditing(docId)) return false;

      if (res.status === 'saved') {
        const nextCount = res.pageCount ?? res.meta?.pageCount ?? pageSlots.length;
        resetAfterSave(nextCount);
        if (res.meta) {
          onTabMetaUpdated?.(res.meta, res.session ?? null);
        }
        if (res.session) {
          setTabEditFromSession(res.session);
        }
        onBumpGeneration?.();
        onShowToast?.(strings.pdfSavedToast, 'info');
        saveDecisionOpen = false;
        if (pendingExitAfterSave) {
          pendingExitAfterSave = false;
          onExitComplete?.();
        }
        return true;
      }
      if (res.status === 'externalConflict') {
        externalConflictOpen = true;
        saveDecisionOpen = false;
        onShowToast?.(strings.externalConflictNotice, 'error');
        return false;
      }
      if (res.status === 'readOnly') {
        isReadOnly = true;
        saveDecisionOpen = true;
        return false;
      }
      saveDecisionOpen = false;
      pendingExitAfterSave = false;
      onShowToast?.(strings.pdfSaveErrorToast(res.detail || 'unknown error'), 'error');
      return false;
    } catch (err) {
      saveDecisionOpen = false;
      pendingExitAfterSave = false;
      onShowToast?.(strings.pdfSaveErrorToast(String(err)), 'error');
      return false;
    } finally {
      saveDecisionBusy = false;
      patchTabEdit(docId, { saving: false });
    }
  }

  async function performSaveAsNewFile(rebindTab = true): Promise<boolean> {
    const docId = mountedDocId || tab.meta.id;
    const chosen = await saveFileDialog({
      defaultPath: suggestSaveAsPath(),
      filters: [{ name: 'PDF', extensions: ['pdf'] }],
    });
    if (!chosen || typeof chosen !== 'string') return false;
    if (!isTabActivelyEditing(docId)) return false;

    const {
      pageOps,
      compiledAnnotations,
      removeAnnotIndices,
      compiledReplacements,
      compiledOcrLayers,
      compiledFormUpdates,
      flattenFormsFlag,
    } = compileEditPlan();
    saveDecisionBusy = true;
    patchTabEdit(docId, { saving: true });
    try {
      const res = await savePdfEditsAs(
        docId,
        chosen,
        pageOps,
        compiledAnnotations,
        rebindTab,
        compiledReplacements,
        compiledOcrLayers,
        removeAnnotIndices,
        compiledFormUpdates,
        flattenFormsFlag,
        watermark,
        headerFooter,
      );
      if (!isTabActivelyEditing(docId)) return false;

      if (res.rebound) {
        resetAfterSave(res.pageCount);
        if (res.meta) {
          onTabMetaUpdated?.(res.meta, res.session ?? null);
        }
        if (res.session) {
          setTabEditFromSession(res.session);
        }
        onBumpGeneration?.();
      }
      onShowToast?.(strings.pdfSavedToast, 'info');
      saveDecisionOpen = false;
      if (rebindTab && pendingExitAfterSave) {
        pendingExitAfterSave = false;
        onExitComplete?.();
      }
      return true;
    } catch (err) {
      saveDecisionOpen = false;
      pendingExitAfterSave = false;
      onShowToast?.(strings.pdfSaveErrorToast(String(err)), 'error');
      return false;
    } finally {
      saveDecisionBusy = false;
      patchTabEdit(docId, { saving: false });
    }
  }

  async function handleControllerSave(options?: {
    exitAfter?: boolean;
    forcePrompt?: boolean;
    directReplace?: boolean;
  }): Promise<boolean> {
    pendingExitAfterSave = Boolean(options?.exitAfter);
    const direct =
      Boolean(options?.directReplace) ||
      (!options?.forcePrompt && editSaveMode === 'directSave' && !isReadOnly);
    if (direct) {
      return performReplaceOriginal(false);
    }
    saveDecisionOpen = true;
    return false;
  }

  const editorController = {
    undo: handleUndo,
    redo: handleRedo,
    save: (opts?: { exitAfter?: boolean; forcePrompt?: boolean; directReplace?: boolean }) =>
      handleControllerSave(opts),
    saveAs: () => performSaveAsNewFile(true),
  };

  function handleWindowKeyDown(e: KeyboardEvent) {
    const el = document.activeElement;
    const tag = el?.tagName.toLowerCase();
    const typing = tag === 'input' || tag === 'textarea' || tag === 'select';
    if (typing) return;

    if ((e.key === 'Delete' || e.key === 'Backspace') && selectedItem) {
      e.preventDefault();
      onDeleteItem(selectedItem);
    } else if (e.ctrlKey && e.key.toLowerCase() === 'd' && selectedItem) {
      e.preventDefault();
      handleDuplicateSelected();
    } else if (e.key === 'Escape') {
      if (activeInlineEditId) {
        onCommitInlineEdit();
      } else {
        selectedItem = null;
      }
    }
  }

  $effect(() => {
    const origIdx = currentOrigPageIndex();
    void ensurePageInspected(origIdx);
  });

  $effect(() => {
    onStudioStateChange({
      activeTool,
      pageSlots,
      annotations,
      draftAnnotation,
      textEdits,
      pageBlocks: pageBlocksMap,
      pageScannedHints: pageScannedMap,
      hideNativeAnnotsPages,
      selectedItem,
      activeInlineEditId,
      pendingTextInput,
      formFields,
      formValues,
      watermark,
      headerFooter,
      onUpdateFormField,
      onPagePointerDown,
      onPagePointerMove,
      onPagePointerUp,
      onSelectItem,
      onDeleteItem,
      onClickExistingBlock,
      onUpdateTextEditText,
      onCommitInlineEdit,
      onDoubleClickItem,
      onStartMoveItem,
      onStartResizeItem,
      onUpdatePendingText,
      onCommitPendingText,
      onCancelPendingText,
      onEnsurePageInspected: (idx) => {
        void ensurePageInspected(idx);
      },
      isTextEditModified,
    });
  });

  onMount(() => {
    mountedDocId = tab.meta.id;
    baselinePageCount = Math.max(1, tab.meta.pageCount || tab.meta.pageDimensions?.length || 1);
    pageSlots = initialSlotsForCount(baselinePageCount);
    textAlign = isRtl ? 'right' : 'left';
    registerTabEditorController(mountedDocId, editorController);
    syncDirtyState();
    void ensurePageInspected(currentOrigPageIndex());
    void loadDocumentForms();
    void getOcrCapabilities()
      .then((caps) => {
        ocrCaps = caps;
      })
      .catch(() => undefined);
    void isPdfProtected(mountedDocId)
      .then((prot) => {
        docIsProtected = prot;
      })
      .catch(() => undefined);
  });

  onDestroy(() => {
    const docId = mountedDocId || tab.meta.id;
    onStudioStateChange(null);
    unregisterTabEditorController(docId, editorController);
  });
</script>

<svelte:window onkeydown={handleWindowKeyDown} />

<!-- Hidden file picker for Insert Image (PNG/JPG/WebP) -->
<input
  bind:this={imageFileInputRef}
  type="file"
  accept="image/png,image/jpeg,image/webp"
  class="hidden"
  onchange={handleImagePicked}
/>

<!-- Row 1: Primary PDF Studio Tools, Native OCR & Page Operations (36px) -->
<div
  dir={isRtl ? 'rtl' : 'ltr'}
  role="toolbar"
  aria-label="PDF Studio tools"
  class="min-h-[36px] shrink-0 px-2.5 py-1 border-b flex items-center justify-between gap-2 text-[11px] select-none overflow-x-auto no-scrollbar"
  style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle); color: var(--pin-text);"
>
  <div class="flex items-center gap-1 shrink-0">
    <div class="pin-segmented h-[26px]" role="group" aria-label="PDF editing tools">
      {#each PRIMARY_TOOLS as tool}
        <button
          type="button"
          aria-pressed={activeTool === tool.id}
          aria-label={toolLabel(tool.id)}
          title={toolLabel(tool.id)}
          onclick={() => selectTool(tool.id)}
          class="pin-segmented-item h-[20px] px-1.5 text-[11px]"
        >
          <Icon name={tool.icon} size={12} />
          {#if tool.id === 'editText' || tool.id === 'freeText' || tool.id === 'signature'}
            <span class="hidden xl:inline">{toolLabel(tool.id)}</span>
          {/if}
        </button>
      {/each}
    </div>

    <span class="w-px h-4 mx-0.5 shrink-0" style="background-color: var(--pin-border);" aria-hidden="true"></span>

    <!-- Native OS OCR Group -->
    <div class="flex items-center gap-1 shrink-0">
      <button
        type="button"
        disabled={ocrBusy}
        onclick={() => void runOcrOnCurrentPage()}
        title={currentPageInspection?.isScannedHint ? strings.pdfOcrScannedBanner : strings.pdfOcrBtn}
        class={`h-[26px] px-2 gap-1 text-[11px] font-semibold rounded-md cursor-pointer inline-flex items-center disabled:opacity-50 ${
          currentPageInspection?.isScannedHint && !currentPageHasOcr ? 'border' : 'pin-btn-surface'
        }`}
        style={currentPageInspection?.isScannedHint && !currentPageHasOcr
          ? 'background-color: var(--pin-amber-soft); border-color: var(--pin-amber-border); color: var(--pin-amber);'
          : ''}
      >
        <Icon name="scanText" size={12} />
        <span>{ocrBusy ? (ocrBatchProgress ? strings.pdfOcrAllProgress(ocrBatchProgress.current, ocrBatchProgress.total) : strings.pdfOcrRunning) : strings.pdfOcrBtn}</span>
      </button>

      {#if pageSlots.length > 1 && !ocrBatchProgress}
        <button
          type="button"
          disabled={ocrBusy}
          onclick={() => void runOcrAllPages()}
          title={strings.pdfOcrAllBtn}
          class="h-[26px] px-2 gap-1 text-[10px] font-medium pin-btn-ghost disabled:opacity-50"
        >
          <span>{strings.pdfOcrAllBtn}</span>
        </button>
      {:else if ocrBatchProgress}
        <button
          type="button"
          onclick={() => {
            ocrCancelRequested = true;
          }}
          title={strings.cancel}
          class="h-[26px] px-1.5 text-[10px] font-medium rounded-md cursor-pointer"
          style="background-color: var(--pin-danger-soft); color: var(--pin-danger);"
        >
          {strings.cancel}
        </button>
      {/if}

      <button
        type="button"
        aria-pressed={searchRedactOpen}
        onclick={() => toggleSubPanel('searchRedact')}
        title={strings.pdfSearchRedactBtn}
        class={`h-[26px] px-2 gap-1 text-[10px] font-medium ${
          searchRedactOpen ? 'pin-btn-active' : 'pin-btn-ghost'
        }`}
      >
        <Icon name="redact" size={11} />
        <span class="hidden lg:inline">{strings.pdfSearchRedactBtn}</span>
      </button>

      {#if formFields.length > 0}
        <label
          class="h-[26px] px-2 rounded-md border inline-flex items-center gap-1.5 text-[10px] font-medium cursor-pointer"
          style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);"
        >
          <input
            type="checkbox"
            checked={flattenForms}
            onchange={(e) => {
              pushUndo();
              flattenForms = (e.currentTarget as HTMLInputElement).checked;
              syncDirtyState();
            }}
            class="accent-[var(--pin-accent)] cursor-pointer"
          />
          <span>{strings.pdfFormFlattenLabel}</span>
        </label>
      {/if}

      {#if ocrCaps?.available && ocrCaps.languages.length > 0}
        <select
          aria-label="OCR language"
          bind:value={selectedOcrLang}
          class="h-[26px] px-1.5 rounded-md border text-[10px] outline-none cursor-pointer"
          style="background-color: var(--pin-control-bg); border-color: var(--pin-border-subtle); color: var(--pin-text);"
        >
          <option value="auto">{strings.pdfOcrAutoLang}</option>
          {#each ocrCaps.languages as lang}
            <option value={lang.tag}>{lang.nativeName} ({lang.tag})</option>
          {/each}
        </select>
      {/if}

      {#if currentPageHasOcr}
        <button
          type="button"
          aria-pressed={currentPageEmbedSearchable}
          onclick={toggleOcrSearchableForCurrentPage}
          title={strings.pdfOcrEmbedSearchableActive}
          class={`h-[26px] px-2 gap-1 text-[10px] font-medium ${
            currentPageEmbedSearchable ? 'pin-btn-active' : 'pin-btn-ghost'
          }`}
        >
          <Icon name="search" size={11} />
          <span class="hidden lg:inline">{strings.pdfOcrEmbedSearchableLabel}</span>
        </button>
      {/if}
    </div>
  </div>

  <!-- Page Operations & Merge PDF -->
  <div class="flex items-center gap-1 shrink-0">
    <button
      type="button"
      onclick={rotateCurrentPage}
      title={strings.pdfRotatePageBtn}
      aria-label={strings.pdfRotatePageBtn}
      class="w-[26px] h-[26px] pin-btn-ghost"
    >
      <Icon name="rotate" size={12} />
    </button>

    <button
      type="button"
      disabled={safeSlotIndex() <= 0}
      onclick={() => moveCurrentPage(-1)}
      title={strings.pdfMovePageUpBtn}
      aria-label={strings.pdfMovePageUpBtn}
      class="w-[26px] h-[26px] pin-btn-ghost disabled:opacity-40"
    >
      <Icon name="arrowUp" size={12} />
    </button>

    <button
      type="button"
      disabled={safeSlotIndex() >= pageSlots.length - 1}
      onclick={() => moveCurrentPage(1)}
      title={strings.pdfMovePageDownBtn}
      aria-label={strings.pdfMovePageDownBtn}
      class="w-[26px] h-[26px] pin-btn-ghost disabled:opacity-40"
    >
      <Icon name="arrowDown" size={12} />
    </button>

    <button
      type="button"
      disabled={pageSlots.length <= 1}
      onclick={deleteCurrentPage}
      title={strings.pdfDeletePageBtn}
      aria-label={strings.pdfDeletePageBtn}
      class="w-[26px] h-[26px] pin-btn-ghost disabled:opacity-40"
      style="color: var(--pin-danger);"
    >
      <Icon name="trash" size={12} />
    </button>

    <span class="w-px h-4 mx-0.5 shrink-0" style="background-color: var(--pin-border);" aria-hidden="true"></span>

    <!-- Stamps, Watermark, Header/Footer, Export, Compress, Security, Compare & Organizer -->
    <button
      type="button"
      aria-pressed={stampsOpen}
      onclick={() => toggleSubPanel('stamps')}
      title={strings.pdfStampsBtn}
      class={`h-[26px] px-2 gap-1 text-[10.5px] font-medium ${
        stampsOpen ? 'pin-btn-active' : 'pin-btn-ghost'
      }`}
    >
      <Icon name="stamp" size={12} />
      <span class="hidden 2xl:inline">{strings.pdfStampsBtn}</span>
    </button>

    <button
      type="button"
      aria-pressed={watermarkOpen || watermark !== null}
      onclick={() => toggleSubPanel('watermark')}
      title={strings.pdfWatermarkBtn}
      class={`h-[26px] px-2 gap-1 text-[10.5px] font-medium ${
        watermarkOpen || watermark !== null ? 'pin-btn-active' : 'pin-btn-ghost'
      }`}
    >
      <Icon name="droplet" size={12} />
      <span class="hidden 2xl:inline">{strings.pdfWatermarkBtn}</span>
    </button>

    <button
      type="button"
      aria-pressed={headerFooterOpen || headerFooter !== null}
      onclick={() => toggleSubPanel('headerFooter')}
      title={strings.pdfHeaderFooterBtn}
      class={`h-[26px] px-2 gap-1 text-[10.5px] font-medium ${
        headerFooterOpen || headerFooter !== null ? 'pin-btn-active' : 'pin-btn-ghost'
      }`}
    >
      <Icon name="hash" size={12} />
      <span class="hidden 2xl:inline">{strings.pdfHeaderFooterBtn}</span>
    </button>

    <button
      type="button"
      aria-pressed={exportImgOpen}
      onclick={() => toggleSubPanel('exportImg')}
      title={strings.pdfExportImgBtn}
      class={`h-[26px] px-2 gap-1 text-[10.5px] font-medium ${
        exportImgOpen ? 'pin-btn-active' : 'pin-btn-ghost'
      }`}
    >
      <Icon name="imageDown" size={12} />
      <span class="hidden 2xl:inline">{strings.pdfExportImgBtn}</span>
    </button>

    <button
      type="button"
      aria-pressed={compressOpen}
      onclick={() => toggleSubPanel('compress')}
      title={strings.pdfCompressBtn}
      class={`h-[26px] px-2 gap-1 text-[10.5px] font-medium ${
        compressOpen ? 'pin-btn-active' : 'pin-btn-ghost'
      }`}
    >
      <Icon name="compress" size={12} />
      <span class="hidden 2xl:inline">{strings.pdfCompressBtn}</span>
    </button>

    <button
      type="button"
      aria-pressed={securityOpen}
      onclick={() => toggleSubPanel('security')}
      title={strings.pdfSecurityBtn}
      class={`h-[26px] px-2 gap-1 text-[10.5px] font-medium ${
        securityOpen ? 'pin-btn-active' : 'pin-btn-ghost'
      }`}
    >
      <Icon name={docIsProtected ? 'unlock' : 'shield'} size={12} />
      <span class="hidden 2xl:inline">{strings.pdfSecurityBtn}</span>
    </button>

    {#if onComparePdf}
      <button
        type="button"
        onclick={onComparePdf}
        title={strings.pdfCompareFileBtn}
        class="h-[26px] px-2 gap-1 text-[10.5px] font-medium pin-btn-ghost"
      >
        <Icon name="diff" size={12} />
        <span class="hidden 2xl:inline">{strings.pdfCompareFileBtn}</span>
      </button>
    {/if}

    <button
      type="button"
      onclick={() => {
        organizerOpen = true;
      }}
      title={strings.pdfOrganizerBtn}
      class="h-[26px] px-2 gap-1 text-[11px] font-medium pin-btn-surface"
    >
      <Icon name="grid" size={12} />
      <span class="hidden sm:inline">{strings.pdfOrganizerBtn}</span>
    </button>

    <button
      type="button"
      onclick={() => void handleMergePdf()}
      title={strings.pdfMergeFileBtn}
      class="h-[26px] px-2 gap-1 text-[11px] font-medium pin-btn-surface"
    >
      <Icon name="merge" size={12} />
      <span class="hidden md:inline">{strings.pdfMergeFileBtn}</span>
    </button>

    {#if mergedFiles.length > 0}
      <span
        class="px-1.5 py-0.5 rounded mono-data text-[10px] font-semibold border"
        style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);"
        title={mergedFiles.map((m) => m.title).join(', ')}
      >
        {strings.pdfMergedPendingBadge(mergedFiles.length)}
      </span>
    {/if}
  </div>
</div>

<!-- Row 2: Always-Visible Persistent Formatting, Typography & Color Properties Bar (36px) -->
<div
  dir={isRtl ? 'rtl' : 'ltr'}
  role="toolbar"
  aria-label="Formatting and properties"
  class="min-h-[36px] shrink-0 px-2.5 py-1 border-b flex items-center justify-between gap-2 text-[11px] select-none overflow-x-auto no-scrollbar"
  style="background-color: var(--pin-canvas); border-color: var(--pin-border-subtle); color: var(--pin-text);"
>
  <div class="flex items-center gap-1.5 shrink-0">
    <!-- Font Family -->
    <select
      aria-label={strings.pdfFontFamilyLabel}
      title={strings.pdfFontFamilyLabel}
      bind:value={fontFamily}
      onchange={applyStylePatchToSelected}
      class="h-[24px] px-1.5 rounded-md border text-[11px] outline-none cursor-pointer max-w-[140px]"
      style="background-color: var(--pin-control-bg); border-color: var(--pin-border-subtle); color: var(--pin-text);"
    >
      {#if fontFamily && !(PDF_FONT_FAMILIES as readonly string[]).includes(fontFamily)}
        <option value={fontFamily}>{fontFamily}</option>
      {/if}
      {#each PDF_FONT_FAMILIES as fam}
        <option value={fam}>{fam}</option>
      {/each}
    </select>

    <!-- Exact Numeric Font Size (6-96pt) -->
    <div
      class="inline-flex items-center h-[24px] rounded-md border mono-data"
      style="background-color: var(--pin-control-bg); border-color: var(--pin-border-subtle);"
      title={strings.pdfFontSizeLabel}
    >
      <button
        type="button"
        aria-label="Decrease font size"
        onclick={() => {
          fontSize = Math.max(6, fontSize - 1);
          applyStylePatchToSelected();
        }}
        class="w-5 h-full inline-flex items-center justify-center cursor-pointer hover:bg-[var(--pin-hover)]"
      >
        <Icon name="minus" size={10} />
      </button>
      <input
        type="number"
        min="6"
        max="96"
        aria-label={strings.pdfFontSizeLabel}
        bind:value={fontSize}
        onchange={() => {
          fontSize = Math.max(6, Math.min(96, Math.round(Number(fontSize) || 14)));
          applyStylePatchToSelected();
        }}
        class="w-8 bg-transparent text-center text-[11px] font-semibold outline-none [appearance:textfield] [&::-webkit-outer-spin-button]:appearance-none [&::-webkit-inner-spin-button]:appearance-none"
      />
      <button
        type="button"
        aria-label="Increase font size"
        onclick={() => {
          fontSize = Math.min(96, fontSize + 1);
          applyStylePatchToSelected();
        }}
        class="w-5 h-full inline-flex items-center justify-center cursor-pointer hover:bg-[var(--pin-hover)]"
      >
        <Icon name="plus" size={10} />
      </button>
    </div>

    <!-- Bold / Italic / Underline / Strike -->
    <div class="pin-segmented h-[24px]" role="group" aria-label="Text style">
      <button
        type="button"
        aria-pressed={isBold}
        title={strings.fmtBold}
        onclick={() => {
          isBold = !isBold;
          applyStylePatchToSelected();
        }}
        class="pin-segmented-item h-[18px] w-6"
      >
        <Icon name="bold" size={11} />
      </button>
      <button
        type="button"
        aria-pressed={isItalic}
        title={strings.fmtItalic}
        onclick={() => {
          isItalic = !isItalic;
          applyStylePatchToSelected();
        }}
        class="pin-segmented-item h-[18px] w-6"
      >
        <Icon name="italic" size={11} />
      </button>
      <button
        type="button"
        aria-pressed={isUnderline}
        title={strings.pdfToolUnderline}
        onclick={() => {
          isUnderline = !isUnderline;
          applyStylePatchToSelected();
        }}
        class="pin-segmented-item h-[18px] w-6"
      >
        <Icon name="underline" size={11} />
      </button>
      <button
        type="button"
        aria-pressed={isStrike}
        title={strings.fmtStrike}
        onclick={() => {
          isStrike = !isStrike;
          applyStylePatchToSelected();
        }}
        class="pin-segmented-item h-[18px] w-6"
      >
        <Icon name="strikethrough" size={11} />
      </button>
    </div>

    <!-- Alignment + Direction -->
    <div class="pin-segmented h-[24px]" role="group" aria-label="Alignment">
      <button
        type="button"
        aria-pressed={textAlign === 'right'}
        title={strings.pdfAlignRight}
        onclick={() => {
          textAlign = 'right';
          applyStylePatchToSelected();
        }}
        class="pin-segmented-item h-[18px] w-6"
      >
        <Icon name="alignRight" size={11} />
      </button>
      <button
        type="button"
        aria-pressed={textAlign === 'center'}
        title={strings.pdfAlignCenter}
        onclick={() => {
          textAlign = 'center';
          applyStylePatchToSelected();
        }}
        class="pin-segmented-item h-[18px] w-6"
      >
        <Icon name="alignCenter" size={11} />
      </button>
      <button
        type="button"
        aria-pressed={textAlign === 'left'}
        title={strings.pdfAlignLeft}
        onclick={() => {
          textAlign = 'left';
          applyStylePatchToSelected();
        }}
        class="pin-segmented-item h-[18px] w-6"
      >
        <Icon name="alignLeft" size={11} />
      </button>
    </div>

    <select
      aria-label="Direction"
      bind:value={textDir}
      onchange={applyStylePatchToSelected}
      class="h-[24px] px-1 rounded-md border text-[10px] outline-none cursor-pointer"
      style="background-color: var(--pin-control-bg); border-color: var(--pin-border-subtle); color: var(--pin-text);"
    >
      <option value="auto">{strings.pdfDirAuto}</option>
      <option value="rtl">{strings.pdfDirRtl}</option>
      <option value="ltr">{strings.pdfDirLtr}</option>
    </select>

    <select
      aria-label={strings.pdfLineHeightLabel}
      title={strings.pdfLineHeightLabel}
      bind:value={lineHeight}
      onchange={applyStylePatchToSelected}
      class="h-[24px] px-1 rounded-md border text-[10px] mono-data outline-none cursor-pointer"
      style="background-color: var(--pin-control-bg); border-color: var(--pin-border-subtle); color: var(--pin-text);"
    >
      {#each LINE_HEIGHTS as lh}
        <option value={lh}>{lh}×</option>
      {/each}
    </select>

    <span class="w-px h-4 mx-0.5 shrink-0" style="background-color: var(--pin-border);" aria-hidden="true"></span>

    <!-- Full Text / Stroke Color Picker + Quick Swatches -->
    <div class="flex items-center gap-1" title={strings.pdfTextColorLabel}>
      <label
        class="h-[24px] px-1.5 rounded-md border inline-flex items-center gap-1 cursor-pointer"
        style="background-color: var(--pin-control-bg); border-color: var(--pin-border-subtle);"
      >
        <input
          type="color"
          aria-label={strings.pdfTextColorLabel}
          bind:value={activeColor}
          oninput={applyStylePatchToSelected}
          class="w-4 h-4 p-0 border-0 bg-transparent cursor-pointer"
        />
        <span class="mono-data text-[10px] hidden 2xl:inline uppercase">{activeColor}</span>
      </label>
      {#each QUICK_SWATCHES as sw}
        <button
          type="button"
          aria-label={sw}
          onclick={() => {
            activeColor = sw;
            applyStylePatchToSelected();
          }}
          class="w-3.5 h-3.5 rounded-full cursor-pointer"
          style={`background-color: ${sw}; ${
            activeColor.toLowerCase() === sw.toLowerCase()
              ? 'outline: 2px solid var(--pin-accent); outline-offset: 1px;'
              : 'border: 1px solid var(--pin-border-strong);'
          }`}
        ></button>
      {/each}
    </div>

    <span class="w-px h-4 mx-0.5 shrink-0" style="background-color: var(--pin-border);" aria-hidden="true"></span>

    <!-- Fill / Background Picker -->
    <div class="flex items-center gap-1" title={strings.pdfFillColorLabel}>
      <div class="pin-segmented h-[24px]">
        <button
          type="button"
          aria-pressed={fillMode === 'transparent'}
          onclick={() => {
            fillMode = 'transparent';
            applyStylePatchToSelected();
          }}
          class="pin-segmented-item h-[18px] px-1.5 text-[10px]"
        >
          {strings.pdfFillTransparent}
        </button>
        <button
          type="button"
          aria-pressed={fillMode === 'auto'}
          onclick={() => {
            fillMode = 'auto';
            applyStylePatchToSelected();
          }}
          class="pin-segmented-item h-[18px] px-1.5 text-[10px]"
        >
          {strings.pdfFillAutoPaper}
        </button>
      </div>
      <label
        class="w-[24px] h-[24px] rounded-md border inline-flex items-center justify-center cursor-pointer"
        style={`background-color: var(--pin-control-bg); border-color: ${
          fillMode === 'custom' ? 'var(--pin-accent)' : 'var(--pin-border-subtle)'
        };`}
        title={strings.pdfFillCustom}
      >
        <input
          type="color"
          aria-label={strings.pdfFillCustom}
          bind:value={customFillColor}
          oninput={() => {
            fillMode = 'custom';
            applyStylePatchToSelected();
          }}
          class="w-4 h-4 p-0 border-0 bg-transparent cursor-pointer"
        />
      </label>
    </div>

    <!-- FreeText Border Toggle & Color Picker -->
    <div class="flex items-center gap-1" title={strings.pdfBorderColorLabel}>
      <button
        type="button"
        aria-pressed={borderMode === 'custom'}
        title={borderMode === 'custom' ? strings.pdfBorderNone : strings.pdfBorderLabel}
        onclick={() => {
          borderMode = borderMode === 'custom' ? 'none' : 'custom';
          applyStylePatchToSelected();
        }}
        class={`h-[24px] px-1.5 rounded-md border text-[10px] font-medium cursor-pointer inline-flex items-center ${
          borderMode === 'custom' ? 'pin-btn-active' : 'pin-btn-ghost'
        }`}
        style="border-color: var(--pin-border-subtle);"
      >
        {strings.pdfBorderLabel}
      </button>
      <label
        class="w-[24px] h-[24px] rounded-md border inline-flex items-center justify-center cursor-pointer"
        style={`background-color: var(--pin-control-bg); border-color: ${
          borderMode === 'custom' ? 'var(--pin-accent)' : 'var(--pin-border-subtle)'
        };`}
        title={strings.pdfBorderColorLabel}
      >
        <input
          type="color"
          aria-label={strings.pdfBorderColorLabel}
          bind:value={customBorderColor}
          oninput={() => {
            borderMode = 'custom';
            applyStylePatchToSelected();
          }}
          class="w-4 h-4 p-0 border-0 bg-transparent cursor-pointer"
        />
      </label>
    </div>

    <!-- Opacity & Stroke Width -->
    <div class="flex items-center gap-1 mono-data" title={strings.pdfOpacityLabel}>
      <input
        type="range"
        min="0.1"
        max="1"
        step="0.05"
        aria-label={strings.pdfOpacityLabel}
        bind:value={activeOpacity}
        oninput={applyStylePatchToSelected}
        class="w-12 accent-[var(--pin-accent)] cursor-pointer"
      />
      <span class="text-[10px] w-7">{Math.round(activeOpacity * 100)}%</span>
    </div>

    <div
      class="inline-flex items-center h-[24px] rounded-md border mono-data"
      style="background-color: var(--pin-control-bg); border-color: var(--pin-border-subtle);"
      title={strings.pdfStrokeWidthLabel}
    >
      <button
        type="button"
        aria-label="Decrease stroke"
        onclick={() => {
          strokeWidth = Math.max(1, strokeWidth - 1);
          applyStylePatchToSelected();
        }}
        class="w-4 h-full inline-flex items-center justify-center cursor-pointer hover:bg-[var(--pin-hover)]"
      >
        <Icon name="minus" size={9} />
      </button>
      <span class="px-1 text-[10px]">{strokeWidth}px</span>
      <button
        type="button"
        aria-label="Increase stroke"
        onclick={() => {
          strokeWidth = Math.min(16, strokeWidth + 1);
          applyStylePatchToSelected();
        }}
        class="w-4 h-full inline-flex items-center justify-center cursor-pointer hover:bg-[var(--pin-hover)]"
      >
        <Icon name="plus" size={9} />
      </button>
    </div>
  </div>

  <!-- Selected Item Quick Actions -->
  <div class="flex items-center gap-1 shrink-0">
    {#if selectedItem?.kind === 'annotation'}
      <button
        type="button"
        onclick={handleDuplicateSelected}
        title={strings.pdfDuplicateItemBtn}
        class="h-[24px] px-1.5 gap-1 text-[10px] pin-btn-ghost"
      >
        <Icon name="duplicate" size={11} />
      </button>
    {/if}
    {#if selectedItem?.kind === 'textEdit'}
      <button
        type="button"
        onclick={() => selectedItem && onDeleteItem(selectedItem)}
        title={strings.pdfRestoreOriginalTextBtn}
        class="h-[24px] px-2 gap-1 text-[10px] font-medium pin-btn-surface"
      >
        <Icon name="reset" size={11} />
        <span class="hidden md:inline">{strings.pdfRestoreOriginalTextBtn}</span>
      </button>
    {:else if selectedItem}
      <button
        type="button"
        onclick={() => selectedItem && onDeleteItem(selectedItem)}
        title={strings.pdfDeleteAnnBtn}
        class="h-[24px] px-2 gap-1 text-[10px] font-medium rounded-md cursor-pointer inline-flex items-center"
        style="background-color: var(--pin-danger-soft); color: var(--pin-danger);"
      >
        <Icon name="trash" size={11} />
        <span class="hidden md:inline">{strings.pdfDeleteAnnBtn}</span>
      </button>
    {/if}
  </div>
</div>

<!-- Preset Vector Stamps Panel -->
{#if stampsOpen}
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    class="shrink-0 px-3 py-2 border-b flex flex-wrap items-center gap-2 text-[11px]"
    style="background-color: var(--pin-surface); border-color: var(--pin-border-subtle); color: var(--pin-text);"
  >
    <div class="pin-segmented h-6">
      <button
        type="button"
        aria-pressed={stampLang === 'ar'}
        onclick={() => (stampLang = 'ar')}
        class="pin-segmented-item h-[18px] px-2 text-[10px]"
      >
        {strings.pdfStampsLangAr}
      </button>
      <button
        type="button"
        aria-pressed={stampLang === 'en'}
        onclick={() => (stampLang = 'en')}
        class="pin-segmented-item h-[18px] px-2 text-[10px]"
      >
        {strings.pdfStampsLangEn}
      </button>
      <button
        type="button"
        aria-pressed={stampLang === 'both'}
        onclick={() => (stampLang = 'both')}
        class="pin-segmented-item h-[18px] px-2 text-[10px]"
      >
        {strings.pdfStampsLangBoth}
      </button>
    </div>

    <label class="inline-flex items-center gap-1 cursor-pointer select-none">
      <input type="checkbox" bind:checked={stampIncludeDate} class="accent-[var(--pin-accent)]" />
      <span>{strings.pdfStampsIncludeDate}</span>
    </label>

    <div class="flex flex-wrap items-center gap-1.5">
      {#each PRESET_STAMPS as st (st.id)}
        <button
          type="button"
          onclick={() => insertPresetStamp(st)}
          class="h-6 px-2.5 rounded-md border-2 font-bold text-[10.5px] cursor-pointer transition-transform hover:scale-[1.03]"
          style={`color: ${st.color}; border-color: ${st.color}; background-color: ${st.fillColor};`}
        >
          {stampLang === 'ar' ? st.ar : stampLang === 'en' ? st.en : `${st.ar} · ${st.en}`}
        </button>
      {/each}
    </div>

    <button
      type="button"
      aria-label={strings.close}
      onclick={() => (stampsOpen = false)}
      class="ms-auto w-6 h-6 pin-btn-ghost"
    >
      <Icon name="close" size={11} />
    </button>
  </div>
{/if}

<!-- Document Vector Watermark Panel -->
{#if watermarkOpen}
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    class="shrink-0 px-3 py-2 border-b flex flex-wrap items-center gap-2 text-[11px]"
    style="background-color: var(--pin-surface); border-color: var(--pin-border-subtle); color: var(--pin-text);"
  >
    <input
      type="text"
      bind:value={wmText}
      placeholder={strings.pdfWatermarkTextPlaceholder}
      class="h-7 px-2.5 rounded-md border text-xs outline-none w-52"
      style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
    />
    <label class="inline-flex items-center gap-1">
      <span class="opacity-75">{strings.pdfWatermarkSizeLabel}</span>
      <input
        type="number"
        min="12"
        max="144"
        bind:value={wmFontSize}
        class="w-14 h-7 px-1.5 rounded-md border mono-data outline-none"
        style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
      />
    </label>
    <input
      type="color"
      bind:value={wmColor}
      aria-label={strings.pdfTextColorLabel}
      class="w-7 h-7 p-0.5 rounded-md border cursor-pointer"
      style="background-color: var(--pin-canvas); border-color: var(--pin-border);"
    />
    <label class="inline-flex items-center gap-1 mono-data">
      <span class="opacity-75">{strings.pdfWatermarkOpacityLabel}</span>
      <input type="range" min="0.08" max="0.7" step="0.02" bind:value={wmOpacity} class="w-16 accent-[var(--pin-accent)]" />
      <span class="w-7">{Math.round(wmOpacity * 100)}%</span>
    </label>
    <div class="pin-segmented h-7" title={strings.pdfWatermarkAngleLabel}>
      {#each [-45, 0, 45] as ang}
        <button
          type="button"
          aria-pressed={wmAngle === ang}
          onclick={() => (wmAngle = ang)}
          class="pin-segmented-item h-[22px] px-2 text-[10px] mono-data"
        >
          {ang}°
        </button>
      {/each}
    </div>
    <select
      bind:value={wmRangeMode}
      aria-label={strings.pdfWatermarkRangeLabel}
      class="h-7 px-1.5 rounded-md border text-[11px] outline-none"
      style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
    >
      <option value="all">{strings.pdfRangeAll}</option>
      <option value="current">{strings.pdfRangeCurrent}</option>
      <option value="custom">{strings.pdfRangeCustom}</option>
    </select>
    {#if wmRangeMode === 'custom'}
      <input
        type="text"
        bind:value={wmRangeText}
        placeholder={strings.pdfRangeCustomPlaceholder}
        class="w-24 h-7 px-2 rounded-md border mono-data outline-none"
        style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
      />
    {/if}
    <button
      type="button"
      onclick={applyWatermarkSpec}
      class="h-7 px-3 rounded-md font-semibold cursor-pointer"
      style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
    >
      {strings.pdfWatermarkApplyBtn}
    </button>
    {#if watermark}
      <button
        type="button"
        onclick={clearWatermarkSpec}
        class="h-7 px-2.5 rounded-md font-medium cursor-pointer"
        style="background-color: var(--pin-danger-soft); color: var(--pin-danger);"
      >
        {strings.pdfWatermarkClearBtn}
      </button>
    {/if}
    <button
      type="button"
      aria-label={strings.close}
      onclick={() => (watermarkOpen = false)}
      class="ms-auto w-6 h-6 pin-btn-ghost"
    >
      <Icon name="close" size={11} />
    </button>
  </div>
{/if}

<!-- Document Vector Header / Footer & Page Numbers Panel -->
{#if headerFooterOpen}
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    class="shrink-0 px-3 py-2 border-b flex flex-col gap-2 text-[11px]"
    style="background-color: var(--pin-surface); border-color: var(--pin-border-subtle); color: var(--pin-text);"
  >
    <div dir="ltr" class="grid grid-cols-3 gap-1.5">
      <input type="text" dir="auto" bind:value={hfHeaderLeft} placeholder={strings.pdfHfHeaderLeft} class="h-7 px-2 rounded-md border text-[11px] outline-none" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);" />
      <input type="text" dir="auto" bind:value={hfHeaderCenter} placeholder={strings.pdfHfHeaderCenter} class="h-7 px-2 rounded-md border text-[11px] outline-none" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);" />
      <input type="text" dir="auto" bind:value={hfHeaderRight} placeholder={strings.pdfHfHeaderRight} class="h-7 px-2 rounded-md border text-[11px] outline-none" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);" />
      <input type="text" dir="auto" bind:value={hfFooterLeft} placeholder={strings.pdfHfFooterLeft} class="h-7 px-2 rounded-md border text-[11px] outline-none" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);" />
      <input type="text" dir="auto" bind:value={hfFooterCenter} placeholder={strings.pdfHfFooterCenter} class="h-7 px-2 rounded-md border text-[11px] outline-none" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);" />
      <input type="text" dir="auto" bind:value={hfFooterRight} placeholder={strings.pdfHfFooterRight} class="h-7 px-2 rounded-md border text-[11px] outline-none" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);" />
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <button type="button" onclick={() => (hfFooterCenter = strings.pdfHfPresetAr)} class="h-6 px-2 rounded border text-[10px] pin-btn-ghost">{strings.pdfHfPresetAr}</button>
      <button type="button" onclick={() => (hfFooterCenter = strings.pdfHfPresetEn)} class="h-6 px-2 rounded border text-[10px] pin-btn-ghost">{strings.pdfHfPresetEn}</button>
      <button type="button" onclick={() => (hfFooterCenter = strings.pdfHfPresetNum)} class="h-6 px-2 rounded border text-[10px] mono-data pin-btn-ghost">{strings.pdfHfPresetNum}</button>
      <label class="inline-flex items-center gap-1">
        <span class="opacity-75">{strings.pdfHfStartNumLabel}</span>
        <input type="number" min="0" max="9999" bind:value={hfStartNum} class="w-14 h-6 px-1.5 rounded border mono-data outline-none" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);" />
      </label>
      <label class="inline-flex items-center gap-1">
        <span class="opacity-75">{strings.pdfWatermarkSizeLabel}</span>
        <input type="number" min="6" max="36" bind:value={hfFontSize} class="w-12 h-6 px-1.5 rounded border mono-data outline-none" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);" />
      </label>
      <label class="inline-flex items-center gap-1">
        <span class="opacity-75">{strings.pdfHfMarginLabel}</span>
        <input type="number" min="10" max="96" bind:value={hfMargin} class="w-12 h-6 px-1.5 rounded border mono-data outline-none" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);" />
      </label>
      <input type="color" bind:value={hfColor} class="w-6 h-6 p-0.5 rounded border cursor-pointer" style="background-color: var(--pin-canvas); border-color: var(--pin-border);" />
      <select bind:value={hfRangeMode} class="h-6 px-1.5 rounded border text-[10.5px] outline-none" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);">
        <option value="all">{strings.pdfRangeAll}</option>
        <option value="current">{strings.pdfRangeCurrent}</option>
        <option value="custom">{strings.pdfRangeCustom}</option>
      </select>
      {#if hfRangeMode === 'custom'}
        <input type="text" bind:value={hfRangeText} placeholder={strings.pdfRangeCustomPlaceholder} class="w-24 h-6 px-2 rounded border mono-data outline-none" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);" />
      {/if}
      <button
        type="button"
        onclick={applyHeaderFooterSpec}
        class="h-6 px-3 rounded-md font-semibold cursor-pointer"
        style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
      >
        {strings.pdfHfApplyBtn}
      </button>
      {#if headerFooter}
        <button
          type="button"
          onclick={clearHeaderFooterSpec}
          class="h-6 px-2.5 rounded-md font-medium cursor-pointer"
          style="background-color: var(--pin-danger-soft); color: var(--pin-danger);"
        >
          {strings.pdfHfClearBtn}
        </button>
      {/if}
      <button
        type="button"
        aria-label={strings.close}
        onclick={() => (headerFooterOpen = false)}
        class="ms-auto w-6 h-6 pin-btn-ghost"
      >
        <Icon name="close" size={11} />
      </button>
    </div>
  </div>
{/if}

<!-- Export Pages as PNG / JPEG Panel -->
{#if exportImgOpen}
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    class="shrink-0 px-3 py-2 border-b flex flex-wrap items-center gap-2 text-[11px]"
    style="background-color: var(--pin-surface); border-color: var(--pin-border-subtle); color: var(--pin-text);"
  >
    <div class="pin-segmented h-7">
      <button type="button" aria-pressed={exportImgFormat === 'png'} onclick={() => (exportImgFormat = 'png')} class="pin-segmented-item h-[22px] px-2.5 text-[11px] mono-data">PNG</button>
      <button type="button" aria-pressed={exportImgFormat === 'jpeg'} onclick={() => (exportImgFormat = 'jpeg')} class="pin-segmented-item h-[22px] px-2.5 text-[11px] mono-data">JPEG</button>
    </div>
    <div class="pin-segmented h-7">
      <button type="button" aria-pressed={exportImgDpi === 150} onclick={() => (exportImgDpi = 150)} class="pin-segmented-item h-[22px] px-2.5 text-[11px] mono-data">150 DPI</button>
      <button type="button" aria-pressed={exportImgDpi === 300} onclick={() => (exportImgDpi = 300)} class="pin-segmented-item h-[22px] px-2.5 text-[11px] mono-data">300 DPI</button>
    </div>
    <select bind:value={exportImgRangeMode} class="h-7 px-2 rounded-md border text-[11px] outline-none" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);">
      <option value="all">{strings.pdfRangeAll}</option>
      <option value="current">{strings.pdfRangeCurrent}</option>
      <option value="custom">{strings.pdfRangeCustom}</option>
    </select>
    {#if exportImgRangeMode === 'custom'}
      <input type="text" bind:value={exportImgRangeText} placeholder={strings.pdfRangeCustomPlaceholder} class="w-24 h-7 px-2 rounded-md border mono-data outline-none" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);" />
    {/if}
    <button
      type="button"
      disabled={exportImgBusy}
      onclick={() => void handleExportImages()}
      class="h-7 px-3 rounded-md font-semibold cursor-pointer disabled:opacity-40"
      style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
    >
      {exportImgBusy ? '...' : strings.pdfExportImgRunBtn}
    </button>
    <button type="button" aria-label={strings.close} onclick={() => (exportImgOpen = false)} class="ms-auto w-6 h-6 pin-btn-ghost">
      <Icon name="close" size={11} />
    </button>
  </div>
{/if}

<!-- Compress / Optimize PDF Panel -->
{#if compressOpen}
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    class="shrink-0 px-3 py-2 border-b flex flex-wrap items-center gap-2 text-[11px]"
    style="background-color: var(--pin-surface); border-color: var(--pin-border-subtle); color: var(--pin-text);"
  >
    <div class="pin-segmented h-7">
      <button type="button" aria-pressed={compressPreset === 'lossless'} onclick={() => (compressPreset = 'lossless')} class="pin-segmented-item h-[22px] px-2.5 text-[11px]">{strings.pdfCompressLossless}</button>
      <button type="button" aria-pressed={compressPreset === 'balanced'} onclick={() => (compressPreset = 'balanced')} class="pin-segmented-item h-[22px] px-2.5 text-[11px]">{strings.pdfCompressBalanced}</button>
      <button type="button" aria-pressed={compressPreset === 'compact'} onclick={() => (compressPreset = 'compact')} class="pin-segmented-item h-[22px] px-2.5 text-[11px]">{strings.pdfCompressCompact}</button>
    </div>
    <button
      type="button"
      disabled={compressBusy}
      onclick={() => void handleCompressPdf(false)}
      class="h-7 px-3 rounded-md font-semibold cursor-pointer disabled:opacity-40"
      style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
    >
      {compressBusy ? '...' : strings.pdfCompressCopyBtn}
    </button>
    <button
      type="button"
      disabled={compressBusy}
      onclick={() => void handleCompressPdf(true)}
      class="h-7 px-2.5 font-medium pin-btn-surface disabled:opacity-40"
    >
      {strings.pdfCompressInPlaceBtn}
    </button>
    <button type="button" aria-label={strings.close} onclick={() => (compressOpen = false)} class="ms-auto w-6 h-6 pin-btn-ghost">
      <Icon name="close" size={11} />
    </button>
  </div>
{/if}

<!-- Password Protect (AES-256) & Unlock Panel -->
{#if securityOpen}
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    class="shrink-0 px-3 py-2 border-b flex flex-col gap-2 text-[11px]"
    style="background-color: var(--pin-surface); border-color: var(--pin-border-subtle); color: var(--pin-text);"
  >
    <div class="flex flex-wrap items-center gap-2">
      <span class="font-semibold inline-flex items-center gap-1" style="color: var(--pin-accent-text);">
        <Icon name="shield" size={12} />
        <span>{strings.pdfProtectTitle}</span>
      </span>
      <input type="password" bind:value={protectPw} placeholder={strings.pdfProtectPasswordPlaceholder} class="h-7 px-2 rounded-md border text-xs outline-none w-36" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);" />
      <input type="password" bind:value={protectConfirm} placeholder={strings.pdfProtectConfirmPlaceholder} class="h-7 px-2 rounded-md border text-xs outline-none w-36" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);" />
      <input type="password" bind:value={protectOwnerPw} placeholder={strings.pdfProtectOwnerPlaceholder} class="h-7 px-2 rounded-md border text-xs outline-none w-36" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);" />
      <label class="inline-flex items-center gap-1 cursor-pointer"><input type="checkbox" bind:checked={protectAllowPrint} class="accent-[var(--pin-accent)]" /><span>{strings.pdfProtectAllowPrint}</span></label>
      <label class="inline-flex items-center gap-1 cursor-pointer"><input type="checkbox" bind:checked={protectAllowCopy} class="accent-[var(--pin-accent)]" /><span>{strings.pdfProtectAllowCopy}</span></label>
      <label class="inline-flex items-center gap-1 cursor-pointer"><input type="checkbox" bind:checked={protectAllowModify} class="accent-[var(--pin-accent)]" /><span>{strings.pdfProtectAllowModify}</span></label>
      <button
        type="button"
        disabled={securityBusy || !protectPw}
        onclick={() => void handleProtectPdf()}
        class="h-7 px-3 rounded-md font-semibold cursor-pointer disabled:opacity-40"
        style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
      >
        {securityBusy ? '...' : strings.pdfProtectSaveBtn}
      </button>
      <button type="button" aria-label={strings.close} onclick={() => (securityOpen = false)} class="ms-auto w-6 h-6 pin-btn-ghost">
        <Icon name="close" size={11} />
      </button>
    </div>
    <div class="flex flex-wrap items-center gap-2 pt-1.5 border-t" style="border-color: var(--pin-border-subtle);">
      <span class="font-semibold inline-flex items-center gap-1 opacity-85">
        <Icon name="unlock" size={12} />
        <span>{strings.pdfUnlockTitle}</span>
      </span>
      <input type="password" bind:value={unlockPw} placeholder={strings.pdfUnlockPasswordPlaceholder} class="h-7 px-2 rounded-md border text-xs outline-none w-44" style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);" />
      <button
        type="button"
        disabled={securityBusy}
        onclick={() => void handleUnlockPdf()}
        class="h-7 px-3 font-medium pin-btn-surface disabled:opacity-40"
      >
        {securityBusy ? '...' : strings.pdfUnlockSaveBtn}
      </button>
    </div>
  </div>
{/if}

<!-- Search & Redact All Panel -->
{#if searchRedactOpen}
  {@const checkedCount = searchRedactHits.filter((_, idx) => searchRedactChecked[idx]).length}
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    class="shrink-0 px-3 py-2 border-b flex flex-col gap-2 text-[11px]"
    style="background-color: var(--pin-surface); border-color: var(--pin-border-subtle); color: var(--pin-text);"
  >
    <div class="flex flex-wrap items-center gap-2">
      <input
        type="text"
        bind:value={searchRedactQuery}
        placeholder={strings.pdfSearchRedactPlaceholder}
        onkeydown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault();
            void runSearchRedactFind();
          } else if (e.key === 'Escape') {
            searchRedactOpen = false;
          }
        }}
        class="h-7 px-2.5 rounded-md border text-xs outline-none w-56"
        style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
      />
      <label class="inline-flex items-center gap-1 cursor-pointer select-none">
        <input type="checkbox" bind:checked={searchRedactCase} class="accent-[var(--pin-accent)]" />
        <span>{strings.pdfSearchRedactCaseLabel}</span>
      </label>
      <label class="inline-flex items-center gap-1 cursor-pointer select-none">
        <input type="checkbox" bind:checked={searchRedactWholeWord} class="accent-[var(--pin-accent)]" />
        <span>{strings.pdfSearchRedactWordLabel}</span>
      </label>
      <button
        type="button"
        disabled={searchRedactBusy || !searchRedactQuery.trim()}
        onclick={() => void runSearchRedactFind()}
        class="h-7 px-3 rounded-md font-semibold cursor-pointer disabled:opacity-50"
        style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
      >
        {searchRedactBusy ? '...' : strings.pdfSearchRedactFindBtn}
      </button>
      {#if searchRedactHits.length > 0}
        <button
          type="button"
          disabled={checkedCount === 0}
          onclick={applySelectedRedactions}
          class="h-7 px-3 rounded-md font-semibold cursor-pointer disabled:opacity-50"
          style="background-color: var(--pin-danger); color: #ffffff;"
        >
          {strings.pdfSearchRedactApplyBtn(checkedCount)}
        </button>
      {/if}
      <button
        type="button"
        aria-label={strings.close}
        onclick={() => {
          searchRedactOpen = false;
        }}
        class="ms-auto w-6 h-6 pin-btn-ghost"
      >
        <Icon name="close" size={11} />
      </button>
    </div>

    {#if searchRedactSearched}
      {#if searchRedactHits.length === 0}
        <div class="text-[11px] opacity-70">{strings.pdfSearchRedactEmpty}</div>
      {:else}
        <div class="max-h-36 overflow-y-auto flex flex-col gap-1 pe-1">
          {#each searchRedactHits as hit, i}
            <div class="flex items-center gap-2 px-2 py-1 rounded border" style="background-color: var(--pin-canvas); border-color: var(--pin-border-subtle);">
              <input
                type="checkbox"
                checked={Boolean(searchRedactChecked[i])}
                onchange={(e) => {
                  searchRedactChecked = {
                    ...searchRedactChecked,
                    [i]: (e.currentTarget as HTMLInputElement).checked,
                  };
                }}
                class="accent-[var(--pin-danger)] cursor-pointer"
              />
              <button
                type="button"
                onclick={() => {
                  const slotIdx = pageSlots.findIndex((s) => s.origPageIndex === hit.pageIndex);
                  if (slotIdx >= 0) onCurrentSlotChange?.(slotIdx);
                }}
                class="flex-1 text-start truncate cursor-pointer hover:underline"
              >
                <span class="mono-data font-semibold me-1.5" style="color: var(--pin-accent-text);">
                  P{hit.pageIndex + 1}
                </span>
                <span class="opacity-85">{hit.snippet}</span>
              </button>
            </div>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
{/if}

<!-- Scanned Page Subtle Action Banner -->
{#if currentPageInspection?.isScannedHint && !currentPageHasOcr}
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    class="shrink-0 px-3 py-1 border-b text-[11px] flex items-center justify-between gap-2"
    style="background-color: var(--pin-amber-soft); border-color: var(--pin-amber-border); color: var(--pin-amber);"
  >
    <span class="inline-flex items-center gap-1.5 font-medium">
      <Icon name="scanText" size={13} />
      <span>{strings.pdfOcrScannedBanner}</span>
    </span>
    <button
      type="button"
      disabled={ocrBusy}
      onclick={() => void runOcrOnCurrentPage()}
      class="h-6 px-2.5 rounded-md font-semibold cursor-pointer disabled:opacity-50"
      style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
    >
      {ocrBusy ? strings.pdfOcrRunning : strings.pdfOcrBtn}
    </button>
  </div>
{/if}

{#if externalConflictOpen}
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    class="shrink-0 px-3 py-1.5 border-b text-[11px] flex flex-wrap items-center justify-between gap-2"
    style="background-color: var(--pin-amber-soft); border-color: var(--pin-amber-border); color: var(--pin-amber);"
  >
    <span class="font-medium">{strings.externalConflictNotice}</span>
    <div class="flex items-center gap-1.5 shrink-0">
      <button
        type="button"
        onclick={() => void performReplaceOriginal(true)}
        class="h-6 px-2.5 rounded-md font-semibold cursor-pointer"
        style="background-color: var(--pin-danger-soft); color: var(--pin-danger);"
      >
        {strings.overwriteDiskBtn}
      </button>
      <button
        type="button"
        onclick={() => void performSaveAsNewFile(true)}
        class="h-6 px-2.5 rounded-md font-semibold cursor-pointer"
        style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
      >
        {strings.saveAsCopyBtn}
      </button>
    </div>
  </div>
{/if}

<PdfPageOrganizerModal
  open={organizerOpen}
  {tab}
  {pageSlots}
  currentSlotIndex={safeSlotIndex()}
  hasUnsavedEdits={hasPendingChanges()}
  {strings}
  {isRtl}
  onClose={() => (organizerOpen = false)}
  onRotateIndices={handleOrganizerRotate}
  onDuplicateIndices={handleOrganizerDuplicate}
  onInsertBlank={handleOrganizerInsertBlank}
  onDeleteIndices={handleOrganizerDelete}
  onReorderSlots={handleOrganizerReorder}
  onJumpToSlot={(slotIdx) => onCurrentSlotChange?.(slotIdx)}
  {onShowToast}
/>

<SignaturePadModal
  open={signatureModalOpen}
  {strings}
  {isRtl}
  onCancel={() => (signatureModalOpen = false)}
  onInsert={(b64, aspect) => {
    signatureModalOpen = false;
    insertImageStamp(b64, aspect);
  }}
/>

<SaveDecisionDialog
  open={saveDecisionOpen}
  fileName={tab.meta.title}
  {isReadOnly}
  busy={saveDecisionBusy}
  exportFormats={[]}
  {strings}
  {isRtl}
  onCancel={() => {
    saveDecisionOpen = false;
    pendingExitAfterSave = false;
  }}
  onReplaceOriginal={async () => {
    await performReplaceOriginal(false);
  }}
  onSaveAsNewFile={async () => {
    await performSaveAsNewFile(true);
  }}
  onExportFormat={async () => {
    await performSaveAsNewFile(false);
  }}
/>
