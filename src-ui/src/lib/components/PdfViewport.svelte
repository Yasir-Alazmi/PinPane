<script lang="ts">
  import { tick, untrack, type Component } from 'svelte';
  import {
    buildFrameUrl,
    inspectPdfForms,
    inspectPdfPageAnnotations,
    inspectPdfPageText,
  } from '../ipc';
  import type { UiStrings } from '../i18n';
  import type {
    PdfActiveTextEdit,
    PdfPageSlot,
    PdfResizeHandle,
    PdfSelectedItem,
    PdfStudioAnnotation,
    PdfStudioBridgeState,
  } from '../pdf/renderTextStamp';
  import { getTabEditorController, type TabEditEntry } from '../stores/editState.svelte';
  import type {
    DocumentMeta,
    EditSaveMode,
    EditSessionMeta,
    OpenTab,
    PaperCareMode,
    PdfAnnotation,
    PdfDiffOverlayState,
    PdfFormFieldInfo,
    PdfTextBlock,
    PdfViewMode,
    PdfZoomMode,
  } from '../types';
  import EditContextBar from './EditContextBar.svelte';
  import EditModeToggle from './EditModeToggle.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    tab: OpenTab;
    strings: UiStrings;
    isRtl: boolean;
    defaultShowThumbnails: boolean;
    matchedPages: number[];
    activeMatchPage: number | null;
    jumpTarget: { page: number; seq: number } | null;
    editState?: TabEditEntry;
    editBusy?: boolean;
    editSaveMode?: EditSaveMode;
    diffOverlay?: PdfDiffOverlayState | null;
    onComparePdf?: () => void;
    onPageChange: (pageIndex: number) => void;
    onViewStateChange: (patch: {
      viewMode?: PdfViewMode;
      zoomMode?: PdfZoomMode;
      zoomPercent?: number;
      zoomWidthPx?: number;
      rotationDeg?: number;
      bumpGeneration?: boolean;
    }) => void;
    onOpenSearch?: () => void;
    onTypingFocusChange?: (focused: boolean) => void;
    onLiveZoomChange?: (zoomPercent: number) => void;
    onScrollChange?: (scrollTop: number) => void;
    onTabMetaUpdated?: (meta: DocumentMeta, session?: EditSessionMeta | null) => void;
    onShowToast?: (message: string, tone?: 'error' | 'info') => void;
    onEnterEdit?: () => void;
    onRequestExitEdit?: () => void;
    onDiscardAndExitEdit?: () => void;
    onKeepEditing?: () => void;
  }

  let {
    tab,
    strings,
    isRtl,
    defaultShowThumbnails,
    matchedPages,
    activeMatchPage,
    jumpTarget,
    editState,
    editBusy = false,
    editSaveMode = 'safeCopyPrompt',
    diffOverlay = null,
    onComparePdf,
    onPageChange,
    onViewStateChange,
    onOpenSearch,
    onTypingFocusChange,
    onLiveZoomChange,
    onScrollChange,
    onTabMetaUpdated,
    onShowToast,
    onEnterEdit,
    onRequestExitEdit,
    onDiscardAndExitEdit,
    onKeepEditing,
  }: Props = $props();

  const REF_WIDTH_PX = 840;
  const ZOOM_PRESETS = [50, 75, 100, 125, 150, 200];

  let rootRef = $state<HTMLDivElement | null>(null);
  let scrollRef = $state<HTMLDivElement | null>(null);
  let thumbScrollRef = $state<HTMLDivElement | null>(null);
  let zoomBtnRef = $state<HTMLButtonElement | null>(null);

  let rootWidth = $state(900);
  let viewportWidth = $state(860);
  let viewportHeight = $state(620);
  let viewportMeasured = $state(false);

  let thumbnailsOpen = $state(false);
  let userToggledThumbnails = $state(false);
  let lastThumbTabId = $state<string | null>(null);

  let pageInputText = $state('1');
  let pageInputFocused = $state(false);

  let zoomMenuOpen = $state(false);
  let zoomMenuPos = $state({ top: 76, left: 16 });
  let paperMode = $state<PaperCareMode>('normal');
  let handPanMode = $state(false);
  let spaceHeld = $state(false);
  let isPanning = $state(false);
  let panState = { startX: 0, startY: 0, scrollLeft: 0, scrollTop: 0 };

  let mountedMainPages = $state<Record<number, boolean>>({ 0: true, 1: true });
  let mountedThumbPages = $state<Record<number, boolean>>({ 0: true, 1: true, 2: true });
  let loadedUrls = $state<Record<string, boolean>>({});
  let failedUrls = $state<Record<string, string>>({});

  let slotRefs: Record<number, HTMLElement | undefined> = {};
  let thumbRefs: Record<number, HTMLElement | undefined> = {};

  let suppressObserverUntil = 0;
  let lastJumpSeq = -1;

  let PdfStudioComp = $state<Component<any> | null>(null);
  let studioBridge = $state<PdfStudioBridgeState | null>(null);

  let isPdfFormat = $derived(tab.meta.format === 'pdf');
  let isEditingPdf = $derived(Boolean(editState?.editMode) && isPdfFormat);

  $effect(() => {
    if (isEditingPdf) {
      if (!PdfStudioComp) {
        void import('./editors/PdfStudioOverlay.svelte').then((m) => {
          PdfStudioComp = m.default;
        });
      }
    } else {
      studioBridge = null;
    }
  });

  let rawTotalPages = $derived(Math.max(1, tab.meta.pageCount || tab.meta.pageDimensions?.length || 1));
  let activePageSlots = $derived<PdfPageSlot[]>(
    isEditingPdf && studioBridge && studioBridge.pageSlots.length > 0
      ? studioBridge.pageSlots
      : Array.from({ length: rawTotalPages }, (_, i) => ({
          key: `raw-${i}`,
          origPageIndex: i,
          extraRotDeg: 0,
        })),
  );
  let totalPages = $derived(activePageSlots.length);
  let matchedSet = $derived(new Set(matchedPages));
  let isNarrowViewport = $derived(rootWidth < 640);
  let panReady = $derived(
    (handPanMode || spaceHeld) && !(isEditingPdf && studioBridge && studioBridge.activeTool !== 'select'),
  );

  function pageAnnotationsFor(slot: PdfPageSlot): PdfStudioAnnotation[] {
    if (!studioBridge) return [];
    const matchesSlot = (a: PdfStudioAnnotation) =>
      a.slotKey
        ? a.slotKey === slot.key
        : slot.origPageIndex >= 0 &&
          a.origPageIndex === slot.origPageIndex &&
          slot.key === `orig-${slot.origPageIndex}`;
    const list = studioBridge.annotations.filter(matchesSlot);
    if (studioBridge.draftAnnotation && matchesSlot(studioBridge.draftAnnotation)) {
      return [...list, studioBridge.draftAnnotation];
    }
    return list;
  }

  function pageTextEditsFor(slot: PdfPageSlot): PdfActiveTextEdit[] {
    if (!studioBridge || slot.origPageIndex < 0 || slot.key !== `orig-${slot.origPageIndex}`) {
      return [];
    }
    return studioBridge.textEdits.filter((te) => te.origPageIndex === slot.origPageIndex);
  }

  function isSelectedItem(kind: 'annotation' | 'textEdit', id: string): boolean {
    return studioBridge?.selectedItem?.kind === kind && studioBridge?.selectedItem?.id === id;
  }

  function normalizedCoordsInOverlay(overlayEl: Element | null, e: PointerEvent): { nx: number; ny: number } | null {
    if (!overlayEl) return null;
    const rect = overlayEl.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    return {
      nx: (e.clientX - rect.left) / rect.width,
      ny: (e.clientY - rect.top) / rect.height,
    };
  }

  function normalizedCoords(e: PointerEvent): { nx: number; ny: number } | null {
    return normalizedCoordsInOverlay(e.currentTarget as Element | null, e);
  }

  function textDecorationCss(u?: boolean | null, s?: boolean | null): string {
    if (u && s) return 'underline line-through';
    if (u) return 'underline';
    if (s) return 'line-through';
    return 'none';
  }

  function arrowGeometry(x0: number, y0: number, x1: number, y1: number, strokeW: number): {
    shaftX1: number;
    shaftY1: number;
    headPoints: string;
  } {
    const dx = x1 - x0;
    const dy = y1 - y0;
    const len = Math.hypot(dx, dy) || 1;
    const ux = dx / len;
    const uy = dy / len;
    const headLen = Math.max(8, Math.min(22, strokeW * 3.8));
    const headW = headLen * 0.45;
    const bx = x1 - ux * headLen;
    const by = y1 - uy * headLen;
    const px = -uy * headW;
    const py = ux * headW;
    const shorten = len > headLen * 0.8 ? headLen * 0.72 : 0;
    return {
      shaftX1: x1 - ux * shorten,
      shaftY1: y1 - uy * shorten,
      headPoints: `${x1.toFixed(2)},${y1.toFixed(2)} ${(bx + px).toFixed(2)},${(by + py).toFixed(2)} ${(bx - px).toFixed(2)},${(by - py).toFixed(2)}`,
    };
  }

  function autofocusNode(node: HTMLElement) {
    requestAnimationFrame(() => {
      node.focus();
    });
  }

  const RESIZE_HANDLES: Array<{ id: PdfResizeHandle; style: string; cursor: string }> = [
    { id: 'nw', style: 'left: -4px; top: -4px;', cursor: 'nwse-resize' },
    { id: 'ne', style: 'right: -4px; top: -4px;', cursor: 'nesw-resize' },
    { id: 'sw', style: 'left: -4px; bottom: -4px;', cursor: 'nesw-resize' },
    { id: 'se', style: 'right: -4px; bottom: -4px;', cursor: 'nwse-resize' },
    { id: 'w', style: 'left: -4px; top: calc(50% - 4px);', cursor: 'ew-resize' },
    { id: 'e', style: 'right: -4px; top: calc(50% - 4px);', cursor: 'ew-resize' },
  ];

  function inkPointsToSmoothPath(
    points: Array<{ x: number; y: number }> | undefined,
    pageW: number,
    pageH: number,
  ): string {
    if (!points || points.length === 0) return '';
    const p0x = points[0].x * pageW;
    const p0y = points[0].y * pageH;
    if (points.length === 1) {
      return `M ${p0x.toFixed(2)} ${p0y.toFixed(2)} L ${(p0x + 0.5).toFixed(2)} ${p0y.toFixed(2)}`;
    }
    if (points.length === 2) {
      return `M ${p0x.toFixed(2)} ${p0y.toFixed(2)} L ${(points[1].x * pageW).toFixed(2)} ${(points[1].y * pageH).toFixed(2)}`;
    }
    let d = `M ${p0x.toFixed(2)} ${p0y.toFixed(2)}`;
    for (let i = 1; i < points.length - 1; i++) {
      const cx = points[i].x * pageW;
      const cy = points[i].y * pageH;
      const nx = points[i + 1].x * pageW;
      const ny = points[i + 1].y * pageH;
      const mx = (cx + nx) * 0.5;
      const my = (cy + ny) * 0.5;
      d += ` Q ${cx.toFixed(2)} ${cy.toFixed(2)} ${mx.toFixed(2)} ${my.toFixed(2)}`;
    }
    const last = points[points.length - 1];
    d += ` L ${(last.x * pageW).toFixed(2)} ${(last.y * pageH).toFixed(2)}`;
    return d;
  }

  // Read-Mode Sticky Note Reader Popover + Direct Text Selection + AcroForm Banner state (0 B Edit-Mode JS loaded)
  let readModeNotes = $state<Record<string, PdfAnnotation[]>>({});
  let openReadNote = $state<{ key: string; note: PdfAnnotation } | null>(null);
  let fetchingReadNotes = new Set<string>();

  let readModeBlocks = $state<Record<string, PdfTextBlock[]>>({});
  let fetchingReadBlocks = new Set<string>();
  let readSelectionText = $state('');

  let readModeFormCount = $state(0);
  let lastFormProbeKey = '';

  let measureCtx: CanvasRenderingContext2D | null = null;
  function measureTextWidthPx(
    text: string,
    fontFamily: string,
    fontSizePx: number,
    bold: boolean,
    italic: boolean,
  ): number {
    if (typeof document === 'undefined' || !text) return 1;
    if (!measureCtx) {
      const c = document.createElement('canvas');
      measureCtx = c.getContext('2d');
    }
    if (!measureCtx) return Math.max(1, text.length * fontSizePx * 0.55);
    measureCtx.font = `${italic ? 'italic ' : ''}${bold ? '700 ' : '400 '}${fontSizePx.toFixed(2)}px "${fontFamily}", "IBM Plex Sans Arabic", "Segoe UI", sans-serif`;
    return Math.max(1, measureCtx.measureText(text).width);
  }

  function readNoteCacheKey(pageIdx: number): string {
    return `${tab.meta.id}:${tab.generation}:${pageIdx}`;
  }

  async function ensureReadNotesForPage(pageIdx: number) {
    if (!isPdfFormat || isEditingPdf) return;
    const key = readNoteCacheKey(pageIdx);
    if (readModeNotes[key] || fetchingReadNotes.has(key)) return;
    fetchingReadNotes.add(key);
    try {
      const res = await inspectPdfPageAnnotations(tab.meta.id, pageIdx);
      const notes = res.annotations.filter((a) => a.kind === 'note' && a.rect && (a.text ?? '').trim().length > 0);
      readModeNotes = { ...readModeNotes, [key]: notes };
    } catch {
      // ignore transient inspection error
    } finally {
      fetchingReadNotes.delete(key);
    }
  }

  async function ensureReadBlocksForPage(pageIdx: number) {
    if (!isPdfFormat || isEditingPdf) return;
    const key = readNoteCacheKey(pageIdx);
    if (readModeBlocks[key] || fetchingReadBlocks.has(key)) return;
    fetchingReadBlocks.add(key);
    try {
      const res = await inspectPdfPageText(tab.meta.id, pageIdx);
      readModeBlocks = { ...readModeBlocks, [key]: res.blocks ?? [] };
    } catch {
      // ignore transient inspection error
    } finally {
      fetchingReadBlocks.delete(key);
    }
  }

  $effect(() => {
    const _gen = tab.generation;
    const cur = tab.currentPage;
    const visibleMounted = Object.keys(mountedMainPages)
      .map(Number)
      .filter((n) => Number.isFinite(n) && mountedMainPages[n]);
    if (!isPdfFormat || isEditingPdf) {
      openReadNote = null;
      readSelectionText = '';
      return;
    }
    const pagesToCheck = new Set<number>([cur, ...visibleMounted]);
    for (const p of pagesToCheck) {
      void ensureReadNotesForPage(p);
      void ensureReadBlocksForPage(p);
    }
    const formKey = `${tab.meta.id}:${_gen}`;
    if (formKey !== lastFormProbeKey) {
      lastFormProbeKey = formKey;
      void inspectPdfForms(tab.meta.id)
        .then((fields) => {
          if (lastFormProbeKey === formKey) {
            readModeFormCount = fields.length;
          }
        })
        .catch(() => {
          if (lastFormProbeKey === formKey) readModeFormCount = 0;
        });
    }
  });

  function refreshReadSelection() {
    if (isEditingPdf || typeof window === 'undefined') {
      readSelectionText = '';
      return;
    }
    const sel = window.getSelection();
    const txt = sel?.toString().trim() ?? '';
    readSelectionText = txt;
  }

  $effect(() => {
    const tabId = tab.meta.id;
    if (lastThumbTabId !== tabId) {
      lastThumbTabId = tabId;
      userToggledThumbnails = false;
      thumbnailsOpen = defaultShowThumbnails && rootWidth >= 640;
    }
  });

  $effect(() => {
    if (rootWidth < 640 && !userToggledThumbnails && thumbnailsOpen) {
      thumbnailsOpen = false;
    }
  });

  $effect(() => {
    if (!pageInputFocused) {
      pageInputText = String(tab.currentPage + 1);
    }
  });

  $effect(() => {
    const rootEl = rootRef;
    const scroller = scrollRef;
    if (!rootEl && !scroller) return;

    const ro = new ResizeObserver(() => {
      if (rootEl) rootWidth = rootEl.clientWidth;
      if (scroller) {
        viewportWidth = scroller.clientWidth;
        viewportHeight = scroller.clientHeight;
        if (scroller.clientWidth > 0 && scroller.clientHeight > 0) {
          viewportMeasured = true;
        }
      }
    });
    if (rootEl) {
      rootWidth = rootEl.clientWidth;
      ro.observe(rootEl);
    }
    if (scroller) {
      viewportWidth = scroller.clientWidth;
      viewportHeight = scroller.clientHeight;
      if (scroller.clientWidth > 0 && scroller.clientHeight > 0) {
        viewportMeasured = true;
      }
      ro.observe(scroller);
    }
    return () => ro.disconnect();
  });

  function getEffectiveDims(
    pageIndex: number,
    extraRotDeg = 0,
    blankSizePt?: { widthPt: number; heightPt: number } | null,
  ): { widthPt: number; heightPt: number } {
    let rawW = 595;
    let rawH = 842;
    if (pageIndex < 0 || blankSizePt) {
      rawW = blankSizePt?.widthPt ?? 595.28;
      rawH = blankSizePt?.heightPt ?? 841.89;
    } else {
      const dims = tab.meta.pageDimensions;
      const found =
        dims && dims.length > 0
          ? (dims[pageIndex] ?? dims.find((d) => d.pageIndex === pageIndex) ?? dims[0])
          : null;
      rawW = found && found.widthPt > 0 ? found.widthPt : 595;
      rawH = found && found.heightPt > 0 ? found.heightPt : 842;
    }
    const totalRot = tab.rotationDeg + extraRotDeg;
    const rotatedQuarterTurns = ((totalRot % 180) + 180) % 180 !== 0;
    return rotatedQuarterTurns
      ? { widthPt: rawH, heightPt: rawW }
      : { widthPt: rawW, heightPt: rawH };
  }

  function computeDisplayWidthPx(
    pageIndex: number,
    extraRotDeg = 0,
    blankSizePt?: { widthPt: number; heightPt: number } | null,
  ): number {
    const hPad = rootWidth < 520 ? 20 : 48;
    const vPad = rootWidth < 520 ? 20 : 40;
    const availW = Math.max(200, viewportWidth - hPad);
    const availH = Math.max(200, viewportHeight - vPad);
    const { widthPt, heightPt } = getEffectiveDims(pageIndex, extraRotDeg, blankSizePt);
    const aspect = widthPt / Math.max(1, heightPt);

    if (tab.zoomMode === 'fitWidth') {
      return Math.round(availW);
    }
    if (tab.zoomMode === 'fitPage') {
      return Math.round(Math.max(180, Math.min(availW, availH * aspect)));
    }
    return Math.round(Math.max(180, REF_WIDTH_PX * (tab.zoomPercent / 100)));
  }

  function computeFetchWidthPx(displayWidthPx: number): number {
    const dpr = typeof window !== 'undefined' ? Math.min(window.devicePixelRatio || 1, 1.5) : 1;
    const raw = displayWidthPx * dpr;
    const quantized = Math.round(raw / 48) * 48;
    return Math.max(240, Math.min(2880, quantized));
  }

  let currentPageDisplayWidth = $derived(computeDisplayWidthPx(tab.currentPage));
  let effectiveZoomPercent = $derived(
    tab.zoomMode === 'custom'
      ? Math.round(tab.zoomPercent)
      : Math.max(25, Math.min(400, Math.round((currentPageDisplayWidth / REF_WIDTH_PX) * 100))),
  );

  $effect(() => {
    onLiveZoomChange?.(effectiveZoomPercent);
  });

  // IntersectionObserver for main viewport (continuous + grid modes)
  $effect(() => {
    const scroller = scrollRef;
    const mode = tab.viewMode;
    const docId = tab.meta.id;
    const count = totalPages;
    if (!scroller || mode === 'single') return;

    void docId;
    void count;

    const ratios = new Map<number, number>();
    const io = new IntersectionObserver(
      (entries) => {
        const nextMounted: Record<number, boolean> = { ...mountedMainPages };
        let changedMount = false;

        for (const entry of entries) {
          const idxAttr = (entry.target as HTMLElement).dataset.pageIndex;
          if (!idxAttr) continue;
          const idx = Number(idxAttr);
          if (entry.isIntersecting) {
            if (!nextMounted[idx]) {
              nextMounted[idx] = true;
              changedMount = true;
            }
            ratios.set(idx, entry.intersectionRatio);
          } else {
            ratios.delete(idx);
            if (Math.abs(idx - tab.currentPage) > 4 && nextMounted[idx]) {
              delete nextMounted[idx];
              changedMount = true;
            }
          }
        }

        if (changedMount) {
          mountedMainPages = nextMounted;
        }

        if (mode === 'continuous' && performance.now() >= suppressObserverUntil && ratios.size > 0) {
          let bestIdx = tab.currentPage;
          let bestRatio = -1;
          for (const [idx, r] of ratios.entries()) {
            if (r > bestRatio + 0.02 || (Math.abs(r - bestRatio) <= 0.02 && idx < bestIdx)) {
              bestRatio = r;
              bestIdx = idx;
            }
          }
          if (bestIdx !== tab.currentPage) {
            onPageChange(bestIdx);
          }
        }
      },
      {
        root: scroller,
        rootMargin: mode === 'continuous' ? '650px 0px' : '380px 0px',
        threshold: [0, 0.15, 0.4, 0.7, 0.95],
      },
    );

    for (let i = 0; i < count; i++) {
      const el = slotRefs[i];
      if (el) io.observe(el);
    }

    return () => io.disconnect();
  });

  // IntersectionObserver for Thumbnail Sidebar
  $effect(() => {
    const thumbRoot = thumbScrollRef;
    const count = totalPages;
    if (!thumbnailsOpen || !thumbRoot) return;

    const io = new IntersectionObserver(
      (entries) => {
        const next: Record<number, boolean> = { ...mountedThumbPages };
        let changed = false;
        for (const entry of entries) {
          const idxAttr = (entry.target as HTMLElement).dataset.thumbIndex;
          if (!idxAttr) continue;
          const idx = Number(idxAttr);
          if (entry.isIntersecting && !next[idx]) {
            next[idx] = true;
            changed = true;
          }
        }
        if (changed) mountedThumbPages = next;
      },
      { root: thumbRoot, rootMargin: '260px 0px', threshold: 0 },
    );

    for (let i = 0; i < count; i++) {
      const el = thumbRefs[i];
      if (el) io.observe(el);
    }

    return () => io.disconnect();
  });

  $effect(() => {
    if (!thumbnailsOpen) return;
    const activeThumb = thumbRefs[tab.currentPage];
    if (activeThumb) {
      activeThumb.scrollIntoView({ block: 'nearest', behavior: 'auto' });
    }
  });

  $effect(() => {
    if (!jumpTarget || jumpTarget.seq === lastJumpSeq) return;
    lastJumpSeq = jumpTarget.seq;
    void jumpToPage(jumpTarget.page, tab.viewMode === 'grid');
  });

  let prevEditMode = false;
  let lastRestoredPdfDocId = '';
  let pendingPdfRestore = $state<{ docId: string; scrollTop: number; page: number } | null>(null);

  $effect(() => {
    const active = Boolean(editState?.editMode);
    if (active === prevEditMode) return;
    const delta = active ? -72 : 72;
    prevEditMode = active;
    void tick().then(() => {
      if (scrollRef && scrollRef.scrollTop > 0) {
        scrollRef.scrollTop = Math.max(0, scrollRef.scrollTop + delta);
      }
    });
  });

  $effect(() => {
    const id = tab.meta.id;
    if (id === lastRestoredPdfDocId) return;
    lastRestoredPdfDocId = id;
    const savedScroll = untrack(() => tab.scrollTop ?? 0);
    const savedPage = untrack(() => tab.currentPage);
    if (savedScroll > 0 || savedPage > 0) {
      suppressObserverUntil = performance.now() + 450;
      pendingPdfRestore = { docId: id, scrollTop: savedScroll, page: savedPage };
    } else {
      pendingPdfRestore = null;
    }
  });

  $effect(() => {
    const req = pendingPdfRestore;
    const scroller = scrollRef;
    if (!req || !scroller || !viewportMeasured) return;
    let cancelled = false;
    suppressObserverUntil = performance.now() + 350;
    void tick().then(() => {
      requestAnimationFrame(() => {
        if (cancelled || !scrollRef || tab.meta.id !== req.docId) return;
        suppressObserverUntil = performance.now() + 350;
        if (req.scrollTop > 0) {
          scrollRef.scrollTop = req.scrollTop;
        } else if (req.page > 0) {
          void jumpToPage(req.page, false);
        }
        pendingPdfRestore = null;
      });
    });
    return () => {
      cancelled = true;
    };
  });

  function isPageMounted(idx: number): boolean {
    return Boolean(mountedMainPages[idx]) || Math.abs(idx - tab.currentPage) <= 1;
  }

  async function jumpToPage(pageIndex: number, switchToContinuous = false) {
    const clamped = Math.max(0, Math.min(totalPages - 1, pageIndex));
    suppressObserverUntil = performance.now() + 260;
    if (switchToContinuous && tab.viewMode === 'grid') {
      onViewStateChange({ viewMode: 'continuous' });
    }
    if (clamped !== tab.currentPage) {
      onPageChange(clamped);
    }
    mountedMainPages = {
      ...mountedMainPages,
      [Math.max(0, clamped - 1)]: true,
      [clamped]: true,
      [Math.min(totalPages - 1, clamped + 1)]: true,
    };
    await tick();
    const slot = slotRefs[clamped];
    if (slot) {
      slot.scrollIntoView({ behavior: 'auto', block: 'start' });
    }
  }

  function handlePageInputSubmit() {
    const parsed = Number.parseInt(pageInputText, 10);
    if (!Number.isNaN(parsed)) {
      void jumpToPage(parsed - 1);
    } else {
      pageInputText = String(tab.currentPage + 1);
    }
  }

  function applyCustomZoom(nextPercent: number) {
    const clamped = Math.max(50, Math.min(300, Math.round(nextPercent)));
    const nextWidth = Math.round(REF_WIDTH_PX * (clamped / 100));
    onViewStateChange({
      zoomMode: 'custom',
      zoomPercent: clamped,
      zoomWidthPx: nextWidth,
      bumpGeneration: true,
    });
  }

  function stepZoom(deltaPercent: number) {
    const base = effectiveZoomPercent;
    const nextPercent = Math.max(50, Math.min(300, Math.round((base + deltaPercent) / 5) * 5));
    applyCustomZoom(nextPercent);
  }

  function setZoomMode(mode: PdfZoomMode) {
    if (mode === 'fitWidth' || mode === 'fitPage') {
      onViewStateChange({
        zoomMode: mode,
        zoomWidthPx: computeFetchWidthPx(computeDisplayWidthPx(tab.currentPage)),
        bumpGeneration: true,
      });
    } else {
      applyCustomZoom(effectiveZoomPercent);
    }
  }

  function handleRotate90() {
    const nextRot = (tab.rotationDeg + 90) % 360;
    onViewStateChange({
      rotationDeg: nextRot,
      bumpGeneration: true,
    });
  }

  function cyclePaperMode() {
    paperMode = paperMode === 'normal' ? 'sepia' : paperMode === 'sepia' ? 'night' : 'normal';
  }

  function getPaperFilterStyle(): string {
    if (paperMode === 'sepia') {
      return 'filter: sepia(0.32) contrast(0.95) brightness(0.97);';
    }
    if (paperMode === 'night') {
      return 'filter: invert(0.88) hue-rotate(180deg) contrast(0.94);';
    }
    return '';
  }

  function getPaperLabel(): string {
    if (paperMode === 'sepia') return strings.paperModeSepia;
    if (paperMode === 'night') return strings.paperModeNight;
    return strings.paperModeNormal;
  }

  function toggleZoomMenu() {
    if (!zoomMenuOpen && zoomBtnRef) {
      const rect = zoomBtnRef.getBoundingClientRect();
      const vw = typeof window !== 'undefined' ? window.innerWidth : 900;
      const menuW = 168;
      const rawLeft = isRtl ? rect.left : rect.right - menuW;
      zoomMenuPos = {
        top: Math.round(rect.bottom + 4),
        left: Math.max(6, Math.min(Math.round(rawLeft), vw - menuW - 6)),
      };
      zoomMenuOpen = true;
    } else {
      zoomMenuOpen = false;
    }
  }

  function handleViewportWheel(e: WheelEvent) {
    if (e.ctrlKey && !e.altKey) {
      e.preventDefault();
      stepZoom(e.deltaY < 0 ? 10 : -10);
    }
  }

  function handleViewportPointerDown(e: PointerEvent) {
    const scroller = scrollRef;
    if (!scroller) return;
    const isMiddle = e.button === 1;
    const isPanDrag = (e.button === 0 && panReady) || isMiddle;
    if (!isPanDrag) return;
    if (e.target instanceof Element && e.target.closest('button, input')) return;
    e.preventDefault();
    isPanning = true;
    panState = {
      startX: e.clientX,
      startY: e.clientY,
      scrollLeft: scroller.scrollLeft,
      scrollTop: scroller.scrollTop,
    };
    scroller.setPointerCapture(e.pointerId);
  }

  function handleViewportPointerMove(e: PointerEvent) {
    if (!isPanning || !scrollRef) return;
    scrollRef.scrollLeft = panState.scrollLeft - (e.clientX - panState.startX);
    scrollRef.scrollTop = panState.scrollTop - (e.clientY - panState.startY);
  }

  function handleViewportPointerUp(e: PointerEvent) {
    if (!isPanning) return;
    isPanning = false;
    if (scrollRef?.hasPointerCapture(e.pointerId)) {
      scrollRef.releasePointerCapture(e.pointerId);
    }
  }

  function isEditableFocused(): boolean {
    const el = document.activeElement;
    if (!el) return false;
    const tag = el.tagName.toLowerCase();
    return tag === 'input' || tag === 'textarea' || tag === 'select';
  }

  function handleWindowKeyDown(e: KeyboardEvent) {
    if (e.key === 'Escape' && zoomMenuOpen) {
      zoomMenuOpen = false;
      return;
    }
    if (pageInputFocused || isEditableFocused()) return;

    if (e.code === 'Space' && !e.ctrlKey && !e.altKey && !e.metaKey) {
      if (document.activeElement === scrollRef || rootRef?.contains(document.activeElement)) {
        e.preventDefault();
        spaceHeld = true;
      }
      return;
    }

    if (e.ctrlKey && (e.key === '=' || e.key === '+')) {
      e.preventDefault();
      stepZoom(15);
    } else if (e.ctrlKey && e.key === '-') {
      e.preventDefault();
      stepZoom(-15);
    } else if (e.ctrlKey && e.key === '0') {
      e.preventDefault();
      setZoomMode('fitWidth');
    } else if (e.key === 'Home') {
      e.preventDefault();
      void jumpToPage(0);
    } else if (e.key === 'End') {
      e.preventDefault();
      void jumpToPage(totalPages - 1);
    }
  }

  function handleWindowKeyUp(e: KeyboardEvent) {
    if (e.code === 'Space') {
      spaceHeld = false;
    }
  }

  function handleWindowPointerDown(e: PointerEvent) {
    if (!zoomMenuOpen) return;
    const t = e.target;
    if (t instanceof Element && (t.closest('[data-pdf-zoom-menu]') || t.closest('[data-pdf-zoom-trigger]'))) {
      return;
    }
    zoomMenuOpen = false;
  }

  function handleViewportKeyDown(e: KeyboardEvent) {
    if (pageInputFocused) return;
    if (tab.viewMode === 'single') {
      if (e.key === 'ArrowRight') {
        e.preventDefault();
        void jumpToPage(isRtl ? tab.currentPage - 1 : tab.currentPage + 1);
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        void jumpToPage(isRtl ? tab.currentPage + 1 : tab.currentPage - 1);
      } else if (e.key === 'PageDown') {
        e.preventDefault();
        void jumpToPage(tab.currentPage + 1);
      } else if (e.key === 'PageUp') {
        e.preventDefault();
        void jumpToPage(tab.currentPage - 1);
      }
    }
  }

  function markLoaded(url: string) {
    if (!loadedUrls[url]) {
      loadedUrls = { ...loadedUrls, [url]: true };
    }
    if (failedUrls[url]) {
      const copy = { ...failedUrls };
      delete copy[url];
      failedUrls = copy;
    }
  }

  function markFailed(url: string) {
    failedUrls = { ...failedUrls, [url]: strings.frameLoadError };
  }

  function registerSlot(node: HTMLElement, idx: number) {
    slotRefs[idx] = node;
    return {
      destroy() {
        if (slotRefs[idx] === node) delete slotRefs[idx];
      },
    };
  }

  function registerThumb(node: HTMLElement, idx: number) {
    thumbRefs[idx] = node;
    return {
      destroy() {
        if (thumbRefs[idx] === node) delete thumbRefs[idx];
      },
    };
  }
</script>

<svelte:window
  onkeydown={handleWindowKeyDown}
  onkeyup={handleWindowKeyUp}
  onpointerdown={handleWindowPointerDown}
/>

<div
  bind:this={rootRef}
  dir={isRtl ? 'rtl' : 'ltr'}
  class="h-full w-full flex flex-col relative overflow-hidden"
  style="background-color: var(--pin-viewport); color: var(--pin-text);"
>
  <!-- Unified 36px Document Sub-Toolbar -->
  <div
    role="toolbar"
    aria-label={strings.pdfToolbarLabel}
    class="h-9 shrink-0 w-full px-2 border-b flex items-center justify-between gap-1.5 text-xs select-none"
    style="background-color: var(--pin-canvas); border-color: var(--pin-border-subtle);"
  >
    <div class="flex items-center justify-between gap-1.5 min-w-0 flex-1 overflow-x-auto no-scrollbar">
    <!-- Start Group: Thumbnails Toggle + View Mode Switcher -->
    <div class="flex items-center gap-1.5 shrink-0" role="group" aria-label={strings.thumbnails}>
      <button
        type="button"
        aria-pressed={thumbnailsOpen}
        aria-label={strings.thumbnails}
        title={strings.thumbnails}
        onclick={() => {
          userToggledThumbnails = true;
          thumbnailsOpen = !thumbnailsOpen;
        }}
        class={`h-[26px] px-1.5 min-[900px]:px-2 gap-1 text-[11px] font-medium ${
          thumbnailsOpen ? 'pin-btn-active' : 'pin-btn-ghost'
        }`}
      >
        <Icon name="sidebar" size={14} />
        <span class="hidden min-[900px]:inline">{strings.thumbnails}</span>
      </button>

      <div class="pin-segmented h-[26px]" role="group" aria-label={strings.pdfViewModeLabel}>
        <button
          type="button"
          aria-pressed={tab.viewMode === 'continuous'}
          aria-label={strings.viewContinuous}
          title={strings.viewContinuous}
          onclick={() => onViewStateChange({ viewMode: 'continuous' })}
          class="pin-segmented-item h-[20px] px-1.5 min-[900px]:px-2 text-[11px]"
        >
          <Icon name="continuous" size={12} />
          <span class="hidden min-[900px]:inline">{strings.viewContinuous}</span>
        </button>

        <button
          type="button"
          aria-pressed={tab.viewMode === 'single'}
          aria-label={strings.viewSingle}
          title={strings.viewSingle}
          onclick={() => onViewStateChange({ viewMode: 'single' })}
          class="pin-segmented-item h-[20px] px-1.5 min-[900px]:px-2 text-[11px]"
        >
          <Icon name="singlePage" size={12} />
          <span class="hidden min-[900px]:inline">{strings.viewSingle}</span>
        </button>

        <button
          type="button"
          aria-pressed={tab.viewMode === 'grid'}
          aria-label={strings.viewGrid}
          title={strings.viewGrid}
          onclick={() => onViewStateChange({ viewMode: 'grid' })}
          class="pin-segmented-item h-[20px] px-1.5 min-[900px]:px-2 text-[11px]"
        >
          <Icon name="grid" size={12} />
          <span class="hidden min-[900px]:inline">{strings.viewGrid}</span>
        </button>
      </div>
    </div>

    <!-- Center Group: Prev / Page Input / Next -->
    <div class="flex items-center gap-0.5 mono-data shrink-0" role="group" aria-label={strings.pageJumpLabel}>
      <button
        type="button"
        aria-label={strings.prevPage}
        title={strings.prevPage}
        aria-disabled={tab.currentPage <= 0}
        onclick={() => {
          if (tab.currentPage > 0) void jumpToPage(tab.currentPage - 1);
        }}
        class="w-[26px] h-[26px] pin-btn-ghost"
      >
        <Icon name={isRtl ? 'chevronRight' : 'chevronLeft'} size={13} />
      </button>

      <form
        onsubmit={(e) => {
          e.preventDefault();
          handlePageInputSubmit();
        }}
        class="inline-flex items-center gap-1 px-1.5 h-[26px] rounded-[6px] border"
        style="background-color: var(--pin-control-bg); border-color: var(--pin-border-subtle);"
      >
        <input
          type="number"
          min="1"
          max={totalPages}
          aria-label={strings.pageJumpLabel}
          bind:value={pageInputText}
          onfocus={(e) => {
            pageInputFocused = true;
            onTypingFocusChange?.(true);
            (e.currentTarget as HTMLInputElement).select();
          }}
          onblur={() => {
            pageInputFocused = false;
            onTypingFocusChange?.(false);
            handlePageInputSubmit();
          }}
          class="w-9 bg-transparent text-center text-[11px] font-semibold focus:outline-none [appearance:textfield] [&::-webkit-outer-spin-button]:appearance-none [&::-webkit-inner-spin-button]:appearance-none"
          style="color: var(--pin-text);"
        />
        <span class="text-[11px]" style="color: var(--pin-text-subtle);">/ {totalPages}</span>
      </form>

      <button
        type="button"
        aria-label={strings.nextPage}
        title={strings.nextPage}
        aria-disabled={tab.currentPage + 1 >= totalPages}
        onclick={() => {
          if (tab.currentPage + 1 < totalPages) void jumpToPage(tab.currentPage + 1);
        }}
        class="w-[26px] h-[26px] pin-btn-ghost"
      >
        <Icon name={isRtl ? 'chevronLeft' : 'chevronRight'} size={13} />
      </button>
    </div>

    <!-- End Group: Fit Width / Fit Page / Zoom Capsule / Hand Pan / Paper Care / Rotate / Find -->
    <div class="flex items-center gap-1 shrink-0" role="group" aria-label={strings.zoomPresetsLabel}>
      <button
        type="button"
        aria-pressed={tab.zoomMode === 'fitWidth'}
        title={strings.fitWidth}
        onclick={() => setZoomMode('fitWidth')}
        class={`hidden md:inline-flex h-[26px] px-2 gap-1 text-[11px] font-medium ${
          tab.zoomMode === 'fitWidth' ? 'pin-btn-active' : 'pin-btn-ghost'
        }`}
      >
        <Icon name="fitWidth" size={13} />
        <span class="hidden xl:inline">{strings.fitWidth}</span>
      </button>

      <button
        type="button"
        aria-pressed={tab.zoomMode === 'fitPage'}
        title={strings.fitPage}
        onclick={() => setZoomMode('fitPage')}
        class={`hidden md:inline-flex h-[26px] px-2 gap-1 text-[11px] font-medium ${
          tab.zoomMode === 'fitPage' ? 'pin-btn-active' : 'pin-btn-ghost'
        }`}
      >
        <Icon name="fitPage" size={13} />
        <span class="hidden xl:inline">{strings.fitPage}</span>
      </button>

      <!-- Unified Zoom Capsule -->
      <div
        class="inline-flex items-center h-[26px] rounded-[6px] border mono-data"
        style="background-color: var(--pin-control-bg); border-color: var(--pin-border-subtle);"
      >
        <button
          type="button"
          aria-label={strings.zoomOut}
          title={`${strings.zoomOut} (Ctrl+-)`}
          onclick={() => stepZoom(-15)}
          class="w-[24px] h-full inline-flex items-center justify-center rounded-s-[5px] cursor-pointer hover:bg-[var(--pin-hover)]"
          style="color: var(--pin-text-muted);"
        >
          <Icon name="minus" size={12} />
        </button>
        <button
          bind:this={zoomBtnRef}
          type="button"
          data-pdf-zoom-trigger
          aria-expanded={zoomMenuOpen}
          aria-label={strings.zoomPresetsLabel}
          title={strings.zoomPresetsLabel}
          onclick={toggleZoomMenu}
          class="px-1.5 h-full inline-flex items-center gap-0.5 text-[11px] font-semibold cursor-pointer hover:bg-[var(--pin-hover)]"
          style="color: var(--pin-text);"
        >
          <span>{effectiveZoomPercent}%</span>
          <Icon name="chevronDown" size={10} />
        </button>
        <button
          type="button"
          aria-label={strings.zoomIn}
          title={`${strings.zoomIn} (Ctrl+=)`}
          onclick={() => stepZoom(15)}
          class="w-[24px] h-full inline-flex items-center justify-center rounded-e-[5px] cursor-pointer hover:bg-[var(--pin-hover)]"
          style="color: var(--pin-text-muted);"
        >
          <Icon name="plus" size={12} />
        </button>
      </div>

      <button
        type="button"
        aria-pressed={handPanMode}
        aria-label={strings.handPan}
        title={strings.handPan}
        onclick={() => (handPanMode = !handPanMode)}
        class={`w-[26px] h-[26px] ${handPanMode ? 'pin-btn-active' : 'pin-btn-ghost'}`}
      >
        <Icon name="hand" size={13} />
      </button>

      <button
        type="button"
        aria-pressed={paperMode !== 'normal'}
        aria-label={getPaperLabel()}
        title={getPaperLabel()}
        onclick={cyclePaperMode}
        class={`w-[26px] h-[26px] ${paperMode !== 'normal' ? 'pin-btn-active' : 'pin-btn-ghost'}`}
      >
        <Icon name={paperMode === 'night' ? 'moon' : paperMode === 'sepia' ? 'eyeCare' : 'sun'} size={13} />
      </button>

      <button
        type="button"
        aria-label={strings.rotate90}
        title={`${strings.rotate90} (${tab.rotationDeg}°)`}
        onclick={handleRotate90}
        class={`h-[26px] px-1.5 gap-1 text-[11px] ${tab.rotationDeg !== 0 ? 'pin-btn-active' : 'pin-btn-ghost'}`}
      >
        <Icon name="rotate" size={13} />
        {#if tab.rotationDeg !== 0}
          <span class="mono-data text-[10px]">{tab.rotationDeg}°</span>
        {/if}
      </button>

      {#if onOpenSearch}
        <button
          type="button"
          aria-label={strings.search}
          title={`${strings.search} (Ctrl+F)`}
          onclick={onOpenSearch}
          class="w-[26px] h-[26px] pin-btn-ghost"
        >
          <Icon name="search" size={13} />
        </button>
      {/if}
    </div>
    </div>

    <EditModeToggle
      editMode={Boolean(editState?.editMode)}
      isDirty={Boolean(editState?.isDirty)}
      busy={editBusy}
      {strings}
      {onEnterEdit}
      {onRequestExitEdit}
    />
  </div>

  {#if editState}
    <EditContextBar
      format={tab.meta.format}
      {editState}
      {strings}
      {isRtl}
      hasEditor={isPdfFormat}
      onUndo={() => getTabEditorController(tab.meta.id)?.undo()}
      onRedo={() => getTabEditorController(tab.meta.id)?.redo()}
      onSave={() => void getTabEditorController(tab.meta.id)?.save({ exitAfter: false })}
      onSaveAs={() => void getTabEditorController(tab.meta.id)?.saveAs()}
      onSaveAndExit={() =>
        void getTabEditorController(tab.meta.id)?.save({ exitAfter: true, forcePrompt: false })}
      onExitEdit={() => onRequestExitEdit?.()}
      onDiscardAndExit={() => onDiscardAndExitEdit?.()}
      onKeepEditing={() => onKeepEditing?.()}
    />
  {/if}

  {#if isEditingPdf && PdfStudioComp}
    {#key tab.meta.id}
      <PdfStudioComp
        {tab}
        currentSlotIndex={tab.currentPage}
        {strings}
        {isRtl}
        {editSaveMode}
        onStudioStateChange={(next: PdfStudioBridgeState | null) => {
          studioBridge = next;
        }}
        onCurrentSlotChange={(slotIdx: number) => {
          onPageChange(slotIdx);
        }}
        {onTabMetaUpdated}
        onBumpGeneration={() => onViewStateChange({ bumpGeneration: true })}
        {onComparePdf}
        {onShowToast}
        onExitComplete={() => onDiscardAndExitEdit?.()}
      />
    {/key}
  {/if}

  {#snippet renderResizeHandles(item: PdfSelectedItem, slotKey: string, origPageIndex: number)}
    {#each RESIZE_HANDLES as h}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        data-pdf-ann-interactive
        onpointerdown={(e) => {
          if (e.button !== 0) return;
          e.stopPropagation();
          const overlayEl = (e.currentTarget as Element).closest('[data-pdf-studio-overlay]');
          const coords = normalizedCoordsInOverlay(overlayEl, e);
          if (!coords) return;
          if (overlayEl instanceof HTMLElement) {
            overlayEl.setPointerCapture(e.pointerId);
          }
          studioBridge?.onStartResizeItem(item, slotKey, origPageIndex, h.id, coords.nx, coords.ny);
        }}
        class="absolute w-2 h-2 rounded-[2px] border z-30"
        style={`${h.style} cursor: ${h.cursor}; background-color: #ffffff; border-color: var(--pin-accent);`}
      ></div>
    {/each}
  {/snippet}

  {#snippet renderPageStudioOverlay(slot: PdfPageSlot, slotIndex: number, dims: { widthPt: number; heightPt: number }, displayW: number)}
    {@const origPageIndex = slot.origPageIndex}
    {@const slotKey = slot.key}
    {#if isEditingPdf && studioBridge}
      {@const anns = pageAnnotationsFor(slot)}
      {@const edits = pageTextEditsFor(slot)}
      {@const editedBlockIds = new Set(edits.map((t) => t.blockId))}
      {@const isPrimaryOrigSlot = origPageIndex >= 0 && slotKey === `orig-${origPageIndex}`}
      {@const existingBlocks = isPrimaryOrigSlot
        ? (studioBridge.pageBlocks[origPageIndex] ?? []).filter((b) => !editedBlockIds.has(b.id))
        : []}
      {@const ptToPx = displayW / Math.max(1, dims.widthPt)}
      {@const pw = Math.max(1, dims.widthPt)}
      {@const ph = Math.max(1, dims.heightPt)}
      {@const annInteractive =
        studioBridge.activeTool === 'select' || studioBridge.activeTool === 'eraser'}
      {@const textEditInteractive = annInteractive || studioBridge.activeTool === 'editText'}
      {@const annHitClass = annInteractive
        ? studioBridge.activeTool === 'eraser'
          ? 'pointer-events-auto cursor-not-allowed'
          : 'pointer-events-auto cursor-move'
        : 'pointer-events-none'}
      {@const interactiveDraw =
        studioBridge.activeTool !== 'select' && studioBridge.activeTool !== 'editText'}
      {@const pendingText =
        studioBridge.pendingTextInput &&
        (studioBridge.pendingTextInput.slotKey
          ? studioBridge.pendingTextInput.slotKey === slotKey
          : studioBridge.pendingTextInput.origPageIndex === origPageIndex)
          ? studioBridge.pendingTextInput
          : null}
      {@const wmPreview =
        studioBridge.watermark &&
        studioBridge.watermark.text.trim().length > 0 &&
        (studioBridge.watermark.pageIndices.length === 0 ||
          studioBridge.watermark.pageIndices.includes(slotIndex))
          ? studioBridge.watermark
          : null}
      {@const hfPreview =
        studioBridge.headerFooter &&
        (studioBridge.headerFooter.pageIndices.length === 0 ||
          studioBridge.headerFooter.pageIndices.includes(slotIndex))
          ? studioBridge.headerFooter
          : null}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        data-pdf-studio-overlay={slotKey}
        onpointerdown={(e) => {
          if (e.button !== 0) return;
          const targetEl = e.target as Element | null;
          if (targetEl?.closest('[data-pdf-ann-interactive]')) return;
          const coords = normalizedCoords(e);
          if (!coords) return;
          if (interactiveDraw) {
            e.stopPropagation();
            (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
          }
          studioBridge?.onPagePointerDown(slotKey, origPageIndex, coords.nx, coords.ny, e);
        }}
        onpointermove={(e) => {
          const coords = normalizedCoords(e);
          if (!coords) return;
          studioBridge?.onPagePointerMove(slotKey, origPageIndex, coords.nx, coords.ny, e);
        }}
        onpointerup={(e) => {
          const coords = normalizedCoords(e);
          if (!coords) return;
          if ((e.currentTarget as HTMLElement).hasPointerCapture(e.pointerId)) {
            (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
          }
          studioBridge?.onPagePointerUp(slotKey, origPageIndex, coords.nx, coords.ny, e);
        }}
        class="absolute inset-0 z-10 select-none"
        style={`cursor: ${
          studioBridge.activeTool === 'select'
            ? 'default'
            : studioBridge.activeTool === 'eraser'
              ? 'not-allowed'
              : studioBridge.activeTool === 'freeText' || studioBridge.activeTool === 'editText'
                ? 'text'
                : 'crosshair'
        }; touch-action: ${interactiveDraw ? 'none' : 'auto'};`}
      >
        <!-- Layer 1: Existing Digital / OCR Text Block Hit-Boxes (when Edit Text tool is active) -->
        {#if studioBridge.activeTool === 'editText'}
          {#each existingBlocks as blk (blk.id)}
            <button
              type="button"
              data-pdf-ann-interactive
              title={strings.pdfEditTextHint}
              onclick={(e) => {
                e.stopPropagation();
                studioBridge?.onClickExistingBlock(blk);
              }}
              class="absolute rounded-[2px] cursor-text transition-colors hover:bg-blue-500/10 hover:outline hover:outline-1 hover:outline-dashed hover:outline-[var(--pin-accent)]"
              style={`left: ${(blk.rect[0] * 100).toFixed(3)}%; top: ${(blk.rect[1] * 100).toFixed(3)}%; width: ${(blk.rect[2] * 100).toFixed(3)}%; height: ${(blk.rect[3] * 100).toFixed(3)}%;`}
            ></button>
          {/each}
        {/if}

        <!-- Layer 2: Active In-Place Text Edits (cover patch + WYSIWYG editor / styled preview) -->
        {#each edits as te (te.id)}
          {@const selected = isSelectedItem('textEdit', te.id)}
          {@const inlineEditing = studioBridge.activeInlineEditId === te.id}
          {@const modified = studioBridge.isTextEditModified(te)}
          {@const scaledFontPx = Math.max(8, te.style.fontSizePt * ptToPx)}
          {@const lineCount = Math.max(1, te.text.split(/\r?\n/).length)}
          {@const longestLine = Math.max(1, ...te.text.split(/\r?\n/).map((l) => l.length))}
          {@const isNarrowCol = te.origRect[2] < 0.52}
          {@const colMaxPct = isNarrowCol
            ? Math.min(100 - te.rect[0] * 100, te.origRect[2] * 100 + 3)
            : Math.min(100 - te.rect[0] * 100, 92)}
          {@const autoWidthPct = Math.min(
            colMaxPct,
            Math.max(te.rect[2] * 100, (longestLine * scaledFontPx * 0.62) / Math.max(1, displayW) * 100 + 2),
          )}
          {@const userResizedWidth = Math.abs(te.rect[2] - te.origRect[2]) > 0.004}
          {@const effectiveWidthPct = userResizedWidth ? te.rect[2] * 100 : autoWidthPct}
          <!-- Opaque paper cover hiding original text only when actively editing or modified -->
          {#if inlineEditing || modified}
            <div
              class="absolute pointer-events-none"
              style={`left: ${(te.origRect[0] * 100).toFixed(3)}%; top: ${(te.origRect[1] * 100).toFixed(3)}%; width: ${(te.origRect[2] * 100).toFixed(3)}%; height: ${(te.origRect[3] * 100).toFixed(3)}%; background-color: ${te.coverColor || '#ffffff'};`}
            ></div>
          {/if}

          {#if inlineEditing}
            <!-- Live WYSIWYG in-place textarea with tight baseline & horizontal auto-expand -->
            <div
              data-pdf-ann-interactive
              class="absolute z-20"
              style={`left: ${(te.rect[0] * 100).toFixed(3)}%; top: ${(te.rect[1] * 100).toFixed(3)}%; width: ${effectiveWidthPct.toFixed(3)}%; min-height: ${(te.rect[3] * 100).toFixed(3)}%;`}
            >
              <textarea
                use:autofocusNode
                rows={lineCount}
                dir={te.style.direction}
                value={te.text}
                oninput={(e) =>
                  studioBridge?.onUpdateTextEditText(
                    te.id,
                    (e.currentTarget as HTMLTextAreaElement).value,
                  )}
                onkeydown={(e) => {
                  if (e.key === 'Escape') {
                    e.preventDefault();
                    studioBridge?.onCommitInlineEdit();
                  }
                }}
                class="w-full h-full min-h-[1.15em] p-0 m-0 rounded-[2px] outline-2 outline-[var(--pin-accent)] resize-both overflow-hidden"
                style={`font-family: "${te.style.fontFamily}", "IBM Plex Sans Arabic", "Segoe UI", sans-serif; font-size: ${scaledFontPx.toFixed(1)}px; font-weight: ${te.style.bold ? 700 : 400}; font-style: ${te.style.italic ? 'italic' : 'normal'}; text-decoration: ${textDecorationCss(te.style.underline, te.style.strikethrough)}; color: ${te.style.color}; background-color: ${te.style.fillColor || te.coverColor || '#ffffff'}; text-align: ${te.style.align}; line-height: 1.12; opacity: ${te.style.opacity};`}
              ></textarea>
            </div>
          {:else if modified}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div
              data-pdf-ann-interactive
              onpointerdown={(e) => {
                if (!textEditInteractive || e.button !== 0) return;
                e.stopPropagation();
                const overlayEl = (e.currentTarget as Element).closest('[data-pdf-studio-overlay]');
                const coords = normalizedCoordsInOverlay(overlayEl, e);
                if (!coords) return;
                if (overlayEl instanceof HTMLElement) {
                  overlayEl.setPointerCapture(e.pointerId);
                }
                studioBridge?.onStartMoveItem(
                  { kind: 'textEdit', id: te.id },
                  slotKey,
                  origPageIndex,
                  coords.nx,
                  coords.ny,
                );
              }}
              ondblclick={(e) => {
                if (!textEditInteractive) return;
                e.stopPropagation();
                studioBridge?.onDoubleClickItem({ kind: 'textEdit', id: te.id });
              }}
              dir={te.style.direction}
              class={`absolute z-15 whitespace-pre-wrap break-words ${textEditInteractive ? 'pointer-events-auto cursor-move' : 'pointer-events-none'}`}
              style={`left: ${(te.rect[0] * 100).toFixed(3)}%; top: ${(te.rect[1] * 100).toFixed(3)}%; width: ${effectiveWidthPct.toFixed(3)}%; min-height: ${(te.rect[3] * 100).toFixed(3)}%; font-family: "${te.style.fontFamily}", "IBM Plex Sans Arabic", "Segoe UI", sans-serif; font-size: ${scaledFontPx.toFixed(1)}px; font-weight: ${te.style.bold ? 700 : 400}; font-style: ${te.style.italic ? 'italic' : 'normal'}; text-decoration: ${textDecorationCss(te.style.underline, te.style.strikethrough)}; color: ${te.style.color}; background-color: ${te.style.fillColor || 'transparent'}; text-align: ${te.style.align}; line-height: ${te.style.lineHeight}; opacity: ${te.style.opacity}; ${
                selected
                  ? 'outline: 1.5px solid var(--pin-accent); outline-offset: 1px;'
                  : studioBridge.activeTool === 'editText'
                    ? 'outline: 1px dashed var(--pin-accent-border);'
                    : ''
              }`}
            >
              {#if te.text.trim().length > 0}
                {te.text}
              {:else if selected || studioBridge.activeTool === 'editText'}
                <span
                  class="inline-block px-1 py-0.5 rounded text-[9px] font-medium"
                  style="background-color: var(--pin-danger-soft); color: var(--pin-danger);"
                >
                  {strings.pdfTextDeletedBadge}
                </span>
              {/if}
              {#if selected}
                {@render renderResizeHandles({ kind: 'textEdit', id: te.id }, slotKey, origPageIndex)}
              {/if}
            </div>
          {/if}
        {/each}

        <!-- Layer 3: SVG Vector Annotations (Exact PDF-point viewBox: 1:1 aspect & stroke parity) -->
        <svg
          viewBox={`0 0 ${pw} ${ph}`}
          class="w-full h-full block overflow-visible pointer-events-none"
        >
          {#each anns as ann (ann.id)}
            {@const isSelected = isSelectedItem('annotation', ann.id)}
            {#if ann.kind === 'highlight' && ann.rect}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <rect
                data-pdf-ann-interactive
                x={ann.rect[0] * pw}
                y={ann.rect[1] * ph}
                width={ann.rect[2] * pw}
                height={ann.rect[3] * ph}
                fill={ann.color}
                fill-opacity={ann.opacity}
                stroke={isSelected ? 'var(--pin-accent)' : 'none'}
                stroke-width={isSelected ? 1.5 : 0}
                style="mix-blend-mode: multiply;"
                class={annHitClass}
                onpointerdown={(e) => {
                  if (!annInteractive || e.button !== 0) return;
                  e.stopPropagation();
                  const overlayEl = (e.currentTarget as Element).closest('[data-pdf-studio-overlay]');
                  const coords = normalizedCoordsInOverlay(overlayEl, e);
                  if (!coords) return;
                  if (overlayEl instanceof HTMLElement) overlayEl.setPointerCapture(e.pointerId);
                  studioBridge?.onStartMoveItem({ kind: 'annotation', id: ann.id }, slotKey, origPageIndex, coords.nx, coords.ny);
                }}
              />
            {:else if ann.kind === 'underline' && ann.rect}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <g
                data-pdf-ann-interactive
                class={annHitClass}
                onpointerdown={(e) => {
                  if (!annInteractive || e.button !== 0) return;
                  e.stopPropagation();
                  const overlayEl = (e.currentTarget as Element).closest('[data-pdf-studio-overlay]');
                  const coords = normalizedCoordsInOverlay(overlayEl, e);
                  if (!coords) return;
                  if (overlayEl instanceof HTMLElement) overlayEl.setPointerCapture(e.pointerId);
                  studioBridge?.onStartMoveItem({ kind: 'annotation', id: ann.id }, slotKey, origPageIndex, coords.nx, coords.ny);
                }}
              >
                <rect
                  x={ann.rect[0] * pw}
                  y={ann.rect[1] * ph}
                  width={ann.rect[2] * pw}
                  height={Math.max(4, ann.rect[3] * ph)}
                  fill="transparent"
                  stroke={isSelected ? 'var(--pin-accent)' : 'none'}
                  stroke-dasharray="4 2"
                  stroke-width={isSelected ? 1 : 0}
                />
                <line
                  x1={ann.rect[0] * pw}
                  y1={(ann.rect[1] + ann.rect[3]) * ph}
                  x2={(ann.rect[0] + ann.rect[2]) * pw}
                  y2={(ann.rect[1] + ann.rect[3]) * ph}
                  stroke={ann.color}
                  stroke-opacity={ann.opacity}
                  stroke-width={Math.max(1, Math.min(6, ann.strokeWidth))}
                />
              </g>
            {:else if ann.kind === 'strikeOut' && ann.rect}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <g
                data-pdf-ann-interactive
                class={annHitClass}
                onpointerdown={(e) => {
                  if (!annInteractive || e.button !== 0) return;
                  e.stopPropagation();
                  const overlayEl = (e.currentTarget as Element).closest('[data-pdf-studio-overlay]');
                  const coords = normalizedCoordsInOverlay(overlayEl, e);
                  if (!coords) return;
                  if (overlayEl instanceof HTMLElement) overlayEl.setPointerCapture(e.pointerId);
                  studioBridge?.onStartMoveItem({ kind: 'annotation', id: ann.id }, slotKey, origPageIndex, coords.nx, coords.ny);
                }}
              >
                <rect
                  x={ann.rect[0] * pw}
                  y={ann.rect[1] * ph}
                  width={ann.rect[2] * pw}
                  height={Math.max(4, ann.rect[3] * ph)}
                  fill="transparent"
                  stroke={isSelected ? 'var(--pin-accent)' : 'none'}
                  stroke-dasharray="4 2"
                  stroke-width={isSelected ? 1 : 0}
                />
                <line
                  x1={ann.rect[0] * pw}
                  y1={(ann.rect[1] + ann.rect[3] * 0.5) * ph}
                  x2={(ann.rect[0] + ann.rect[2]) * pw}
                  y2={(ann.rect[1] + ann.rect[3] * 0.5) * ph}
                  stroke={ann.color}
                  stroke-opacity={ann.opacity}
                  stroke-width={Math.max(1, Math.min(6, ann.strokeWidth))}
                />
              </g>
            {:else if ann.kind === 'rect' && ann.rect}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <rect
                data-pdf-ann-interactive
                x={ann.rect[0] * pw}
                y={ann.rect[1] * ph}
                width={ann.rect[2] * pw}
                height={ann.rect[3] * ph}
                fill={ann.fillColor && ann.fillColor !== 'transparent' ? ann.fillColor : 'none'}
                fill-opacity={ann.opacity}
                stroke={ann.color}
                stroke-opacity={ann.opacity}
                stroke-width={Math.max(1, ann.strokeWidth)}
                stroke-dasharray={isSelected ? '5 3' : undefined}
                class={annHitClass}
                onpointerdown={(e) => {
                  if (!annInteractive || e.button !== 0) return;
                  e.stopPropagation();
                  const overlayEl = (e.currentTarget as Element).closest('[data-pdf-studio-overlay]');
                  const coords = normalizedCoordsInOverlay(overlayEl, e);
                  if (!coords) return;
                  if (overlayEl instanceof HTMLElement) overlayEl.setPointerCapture(e.pointerId);
                  studioBridge?.onStartMoveItem({ kind: 'annotation', id: ann.id }, slotKey, origPageIndex, coords.nx, coords.ny);
                }}
              />
            {:else if ann.kind === 'ellipse' && ann.rect}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <ellipse
                data-pdf-ann-interactive
                cx={(ann.rect[0] + ann.rect[2] / 2) * pw}
                cy={(ann.rect[1] + ann.rect[3] / 2) * ph}
                rx={(ann.rect[2] / 2) * pw}
                ry={(ann.rect[3] / 2) * ph}
                fill={ann.fillColor && ann.fillColor !== 'transparent' ? ann.fillColor : 'none'}
                fill-opacity={ann.opacity}
                stroke={ann.color}
                stroke-opacity={ann.opacity}
                stroke-width={Math.max(1, ann.strokeWidth)}
                stroke-dasharray={isSelected ? '5 3' : undefined}
                class={annHitClass}
                onpointerdown={(e) => {
                  if (!annInteractive || e.button !== 0) return;
                  e.stopPropagation();
                  const overlayEl = (e.currentTarget as Element).closest('[data-pdf-studio-overlay]');
                  const coords = normalizedCoordsInOverlay(overlayEl, e);
                  if (!coords) return;
                  if (overlayEl instanceof HTMLElement) overlayEl.setPointerCapture(e.pointerId);
                  studioBridge?.onStartMoveItem({ kind: 'annotation', id: ann.id }, slotKey, origPageIndex, coords.nx, coords.ny);
                }}
              />
            {:else if ann.kind === 'line' && ann.points && ann.points.length >= 2}
              {@const x0 = ann.points[0].x * pw}
              {@const y0 = ann.points[0].y * ph}
              {@const x1 = ann.points[1].x * pw}
              {@const y1 = ann.points[1].y * ph}
              {@const ag = ann.arrowEnd ? arrowGeometry(x0, y0, x1, y1, ann.strokeWidth) : null}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <g
                data-pdf-ann-interactive
                class={annHitClass}
                onpointerdown={(e) => {
                  if (!annInteractive || e.button !== 0) return;
                  e.stopPropagation();
                  const overlayEl = (e.currentTarget as Element).closest('[data-pdf-studio-overlay]');
                  const coords = normalizedCoordsInOverlay(overlayEl, e);
                  if (!coords) return;
                  if (overlayEl instanceof HTMLElement) overlayEl.setPointerCapture(e.pointerId);
                  studioBridge?.onStartMoveItem({ kind: 'annotation', id: ann.id }, slotKey, origPageIndex, coords.nx, coords.ny);
                }}
              >
                <line
                  x1={x0}
                  y1={y0}
                  x2={ag ? ag.shaftX1 : x1}
                  y2={ag ? ag.shaftY1 : y1}
                  stroke={ann.color}
                  stroke-opacity={ann.opacity}
                  stroke-width={Math.max(1, ann.strokeWidth)}
                  stroke-linecap="round"
                  stroke-dasharray={isSelected ? '5 3' : undefined}
                />
                {#if ag}
                  <polygon
                    points={ag.headPoints}
                    fill={ann.color}
                    fill-opacity={ann.opacity}
                  />
                {/if}
              </g>
            {:else if ann.kind === 'ink' && ann.points && ann.points.length > 1}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <path
                data-pdf-ann-interactive
                d={inkPointsToSmoothPath(ann.points, pw, ph)}
                fill="none"
                stroke={ann.color}
                stroke-opacity={ann.opacity}
                stroke-width={Math.max(1, ann.strokeWidth)}
                stroke-linecap="round"
                stroke-linejoin="round"
                class={annHitClass}
                onpointerdown={(e) => {
                  if (!annInteractive || e.button !== 0) return;
                  e.stopPropagation();
                  const overlayEl = (e.currentTarget as Element).closest('[data-pdf-studio-overlay]');
                  const coords = normalizedCoordsInOverlay(overlayEl, e);
                  if (!coords) return;
                  if (overlayEl instanceof HTMLElement) overlayEl.setPointerCapture(e.pointerId);
                  studioBridge?.onStartMoveItem({ kind: 'annotation', id: ann.id }, slotKey, origPageIndex, coords.nx, coords.ny);
                }}
              />
            {:else if ann.kind === 'redact' && ann.rect}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <rect
                data-pdf-ann-interactive
                x={ann.rect[0] * pw}
                y={ann.rect[1] * ph}
                width={ann.rect[2] * pw}
                height={ann.rect[3] * ph}
                fill={ann.color || '#000000'}
                stroke={isSelected ? 'var(--pin-accent)' : '#ef4444'}
                stroke-width={isSelected ? 1.8 : 1}
                stroke-dasharray={isSelected ? undefined : '4 3'}
                class={annHitClass}
                onpointerdown={(e) => {
                  if (!annInteractive || e.button !== 0) return;
                  e.stopPropagation();
                  const overlayEl = (e.currentTarget as Element).closest('[data-pdf-studio-overlay]');
                  const coords = normalizedCoordsInOverlay(overlayEl, e);
                  if (!coords) return;
                  if (overlayEl instanceof HTMLElement) overlayEl.setPointerCapture(e.pointerId);
                  studioBridge?.onStartMoveItem({ kind: 'annotation', id: ann.id }, slotKey, origPageIndex, coords.nx, coords.ny);
                }}
              />
            {/if}
          {/each}
        </svg>

        <!-- Layer 4: Resize Handle Frames for Selected SVG Rect-based Annotations -->
        {#each anns as ann (ann.id)}
          {#if isSelectedItem('annotation', ann.id) && ann.rect && (ann.kind === 'rect' || ann.kind === 'ellipse' || ann.kind === 'highlight' || ann.kind === 'underline' || ann.kind === 'strikeOut' || ann.kind === 'redact')}
            <div
              class="absolute pointer-events-none z-20"
              style={`left: ${(ann.rect[0] * 100).toFixed(3)}%; top: ${(ann.rect[1] * 100).toFixed(3)}%; width: ${(ann.rect[2] * 100).toFixed(3)}%; height: ${(ann.rect[3] * 100).toFixed(3)}%; outline: 1px solid var(--pin-accent);`}
            >
              {@render renderResizeHandles({ kind: 'annotation', id: ann.id }, slotKey, origPageIndex)}
            </div>
          {/if}
        {/each}

        <!-- Layer 5: HTML Overlays for Rich FreeText, Image/Signature, and Sticky Notes -->
        {#each anns as ann (ann.id)}
          {@const isSelected = isSelectedItem('annotation', ann.id)}
          {#if ann.kind === 'freeText' && ann.rect && pendingText?.editingId !== ann.id}
            {@const scaledPx = Math.max(8, (ann.fontSize ?? 14) * ptToPx)}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div
              data-pdf-ann-interactive
              onpointerdown={(e) => {
                if (!annInteractive || e.button !== 0) return;
                e.stopPropagation();
                const overlayEl = (e.currentTarget as Element).closest('[data-pdf-studio-overlay]');
                const coords = normalizedCoordsInOverlay(overlayEl, e);
                if (!coords) return;
                if (overlayEl instanceof HTMLElement) overlayEl.setPointerCapture(e.pointerId);
                studioBridge?.onStartMoveItem({ kind: 'annotation', id: ann.id }, slotKey, origPageIndex, coords.nx, coords.ny);
              }}
              ondblclick={(e) => {
                if (!annInteractive) return;
                e.stopPropagation();
                studioBridge?.onDoubleClickItem({ kind: 'annotation', id: ann.id });
              }}
              dir={ann.direction ?? 'auto'}
              class={`absolute px-1 py-0.5 rounded-[2px] whitespace-pre-wrap break-words ${annHitClass}`}
              style={`left: ${(ann.rect[0] * 100).toFixed(3)}%; top: ${(ann.rect[1] * 100).toFixed(3)}%; width: ${(ann.rect[2] * 100).toFixed(3)}%; min-height: ${(ann.rect[3] * 100).toFixed(3)}%; font-family: "${ann.fontFamily || 'IBM Plex Sans Arabic'}", "IBM Plex Sans Arabic", "Segoe UI", sans-serif; font-size: ${scaledPx.toFixed(1)}px; font-weight: ${ann.bold ? 700 : 400}; font-style: ${ann.italic ? 'italic' : 'normal'}; text-decoration: ${textDecorationCss(ann.underline, ann.strikethrough)}; color: ${ann.color}; background-color: ${ann.fillColor && ann.fillColor !== 'transparent' ? ann.fillColor : 'transparent'}; ${
                ann.borderColor && ann.borderColor !== 'transparent'
                  ? `border: ${Math.max(1, ann.strokeWidth)}px solid ${ann.borderColor};`
                  : ''
              } text-align: ${ann.align ?? 'start'}; line-height: ${ann.lineHeight ?? 1.35}; opacity: ${ann.opacity}; ${
                isSelected ? 'outline: 1.5px solid var(--pin-accent); outline-offset: 1px;' : ''
              }`}
            >
              {ann.text}
              {#if isSelected}
                {@render renderResizeHandles({ kind: 'annotation', id: ann.id }, slotKey, origPageIndex)}
              {/if}
            </div>
          {:else if ann.kind === 'image' && ann.rect && ann.stampPngBase64}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div
              data-pdf-ann-interactive
              onpointerdown={(e) => {
                if (!annInteractive || e.button !== 0) return;
                e.stopPropagation();
                const overlayEl = (e.currentTarget as Element).closest('[data-pdf-studio-overlay]');
                const coords = normalizedCoordsInOverlay(overlayEl, e);
                if (!coords) return;
                if (overlayEl instanceof HTMLElement) overlayEl.setPointerCapture(e.pointerId);
                studioBridge?.onStartMoveItem({ kind: 'annotation', id: ann.id }, slotKey, origPageIndex, coords.nx, coords.ny);
              }}
              class={`absolute ${annHitClass}`}
              style={`left: ${(ann.rect[0] * 100).toFixed(3)}%; top: ${(ann.rect[1] * 100).toFixed(3)}%; width: ${(ann.rect[2] * 100).toFixed(3)}%; height: ${(ann.rect[3] * 100).toFixed(3)}%; opacity: ${ann.opacity}; ${
                isSelected ? 'outline: 1.5px solid var(--pin-accent); outline-offset: 1px;' : ''
              }`}
            >
              <img
                src={`data:image/png;base64,${ann.stampPngBase64}`}
                alt="Inserted graphic"
                draggable="false"
                class="w-full h-full object-contain block pointer-events-none"
              />
              {#if isSelected}
                {@render renderResizeHandles({ kind: 'annotation', id: ann.id }, slotKey, origPageIndex)}
              {/if}
            </div>
          {:else if ann.kind === 'note' && ann.rect && pendingText?.editingId !== ann.id}
            <button
              type="button"
              data-pdf-ann-interactive
              title={ann.text ?? ''}
              onpointerdown={(e) => {
                if (!annInteractive || e.button !== 0) return;
                e.stopPropagation();
                const overlayEl = (e.currentTarget as Element).closest('[data-pdf-studio-overlay]');
                const coords = normalizedCoordsInOverlay(overlayEl, e);
                if (!coords) return;
                if (overlayEl instanceof HTMLElement) overlayEl.setPointerCapture(e.pointerId);
                studioBridge?.onStartMoveItem({ kind: 'annotation', id: ann.id }, slotKey, origPageIndex, coords.nx, coords.ny);
              }}
              ondblclick={(e) => {
                if (!annInteractive) return;
                e.stopPropagation();
                studioBridge?.onDoubleClickItem({ kind: 'annotation', id: ann.id });
              }}
              class={`absolute px-1.5 py-1 rounded-md border shadow-sm flex items-center gap-1 text-[11px] max-w-[180px] ${annHitClass}`}
              style={`left: ${(ann.rect[0] * 100).toFixed(2)}%; top: ${(ann.rect[1] * 100).toFixed(2)}%; background-color: var(--pin-amber-soft); border-color: ${ann.color}; color: var(--pin-text); ${
                isSelected ? 'outline: 2px solid var(--pin-accent);' : ''
              }`}
            >
              <Icon name="stickyNote" size={12} />
              <span class="truncate" dir="auto">{ann.text}</span>
            </button>
          {/if}
        {/each}

        <!-- Layer 6: Interactive AcroForm Fields in Edit Mode -->
        {#each (isPrimaryOrigSlot ? (studioBridge.formFields ?? []).filter((f) => f.pageIndex === origPageIndex) : []) as field (field.id)}
          {@const fVal = studioBridge.formValues[field.id] ?? ''}
          {@const fFontPx = Math.max(9, Math.min(28, field.fontSizePt * ptToPx))}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            data-pdf-ann-interactive
            onpointerdown={(e) => e.stopPropagation()}
            class="absolute z-20 flex items-center"
            style={`left: ${(field.rect[0] * 100).toFixed(3)}%; top: ${(field.rect[1] * 100).toFixed(3)}%; width: ${(field.rect[2] * 100).toFixed(3)}%; height: ${(field.rect[3] * 100).toFixed(3)}%;`}
          >
            {#if field.kind === 'text'}
              {#if field.multiline}
                <textarea
                  dir="auto"
                  readonly={field.readOnly}
                  maxlength={field.maxLen ?? undefined}
                  value={fVal}
                  oninput={(e) =>
                    studioBridge?.onUpdateFormField(field, (e.currentTarget as HTMLTextAreaElement).value)}
                  class="w-full h-full px-1 py-0.5 rounded-[2px] border outline-none resize-none focus:ring-2 focus:ring-[var(--pin-accent)]"
                  style={`font-size: ${fFontPx.toFixed(1)}px; text-align: ${field.align}; background-color: rgba(219, 234, 254, 0.55); border-color: rgba(37, 99, 235, 0.55); color: #0f172a;`}
                ></textarea>
              {:else}
                <input
                  type="text"
                  dir="auto"
                  readonly={field.readOnly}
                  maxlength={field.maxLen ?? undefined}
                  value={fVal}
                  oninput={(e) =>
                    studioBridge?.onUpdateFormField(field, (e.currentTarget as HTMLInputElement).value)}
                  class="w-full h-full px-1 rounded-[2px] border outline-none focus:ring-2 focus:ring-[var(--pin-accent)]"
                  style={`font-size: ${fFontPx.toFixed(1)}px; text-align: ${field.align}; background-color: rgba(219, 234, 254, 0.55); border-color: rgba(37, 99, 235, 0.55); color: #0f172a;`}
                />
              {/if}
            {:else if field.kind === 'checkbox'}
              <input
                type="checkbox"
                disabled={field.readOnly}
                checked={fVal === 'true' || fVal === field.onState}
                onchange={(e) =>
                  studioBridge?.onUpdateFormField(
                    field,
                    (e.currentTarget as HTMLInputElement).checked ? 'true' : 'false',
                  )}
                class="w-full h-full m-0 accent-[var(--pin-accent)] cursor-pointer"
              />
            {:else if field.kind === 'radio'}
              <input
                type="radio"
                name={`pin-form-radio-${field.fieldName}`}
                disabled={field.readOnly}
                checked={fVal !== '' && fVal === field.onState}
                onchange={() => studioBridge?.onUpdateFormField(field, field.onState)}
                class="w-full h-full m-0 accent-[var(--pin-accent)] cursor-pointer"
              />
            {:else if field.kind === 'choice'}
              <select
                disabled={field.readOnly}
                value={fVal}
                onchange={(e) =>
                  studioBridge?.onUpdateFormField(field, (e.currentTarget as HTMLSelectElement).value)}
                class="w-full h-full px-1 rounded-[2px] border outline-none cursor-pointer focus:ring-2 focus:ring-[var(--pin-accent)]"
                style={`font-size: ${fFontPx.toFixed(1)}px; background-color: rgba(219, 234, 254, 0.75); border-color: rgba(37, 99, 235, 0.55); color: #0f172a;`}
              >
                {#if fVal && !field.options.includes(fVal)}
                  <option value={fVal}>{fVal}</option>
                {/if}
                {#each field.options as opt}
                  <option value={opt}>{opt}</option>
                {/each}
              </select>
            {/if}
          </div>
        {/each}

        <!-- Layer 7: Live Non-Interactive Watermark & Header/Footer WYSIWYG Preview -->
        {#if wmPreview}
          <div class="absolute inset-0 z-[18] pointer-events-none flex items-center justify-center overflow-hidden">
            <span
              dir="auto"
              class="font-bold whitespace-nowrap select-none"
              style={`color: ${wmPreview.color}; opacity: ${wmPreview.opacity}; font-size: ${(wmPreview.fontSizePt * ptToPx).toFixed(1)}px; font-family: "${wmPreview.fontFamily || 'IBM Plex Sans Arabic'}", "Segoe UI", sans-serif; transform: rotate(${wmPreview.angleDeg}deg);`}
            >
              {wmPreview.text}
            </span>
          </div>
        {/if}

        {#if hfPreview}
          {@const pageNumStr = String(hfPreview.startPageNumber + slotIndex)}
          {@const totalStr = String(activePageSlots.length)}
          {@const expandHf = (raw: string) =>
            raw.replaceAll('{page}', pageNumStr).replaceAll('{total}', totalStr)}
          {@const hfMarginPx = Math.max(6, hfPreview.marginPt * ptToPx)}
          {@const hfFontPx = Math.max(7, hfPreview.fontSizePt * ptToPx)}
          <div
            class="absolute inset-x-0 z-[18] pointer-events-none flex items-center justify-between gap-2"
            style={`top: ${hfMarginPx.toFixed(1)}px; padding-inline: ${Math.max(12, hfMarginPx).toFixed(1)}px; color: ${hfPreview.color}; font-size: ${hfFontPx.toFixed(1)}px; font-family: "${hfPreview.fontFamily || 'IBM Plex Sans Arabic'}", "Segoe UI", sans-serif;`}
          >
            <span class="flex-1 text-left truncate" dir="auto">{expandHf(hfPreview.headerLeft)}</span>
            <span class="flex-1 text-center truncate" dir="auto">{expandHf(hfPreview.headerCenter)}</span>
            <span class="flex-1 text-right truncate" dir="auto">{expandHf(hfPreview.headerRight)}</span>
          </div>
          <div
            class="absolute inset-x-0 z-[18] pointer-events-none flex items-center justify-between gap-2"
            style={`bottom: ${hfMarginPx.toFixed(1)}px; padding-inline: ${Math.max(12, hfMarginPx).toFixed(1)}px; color: ${hfPreview.color}; font-size: ${hfFontPx.toFixed(1)}px; font-family: "${hfPreview.fontFamily || 'IBM Plex Sans Arabic'}", "Segoe UI", sans-serif;`}
          >
            <span class="flex-1 text-left truncate" dir="auto">{expandHf(hfPreview.footerLeft)}</span>
            <span class="flex-1 text-center truncate" dir="auto">{expandHf(hfPreview.footerCenter)}</span>
            <span class="flex-1 text-right truncate" dir="auto">{expandHf(hfPreview.footerRight)}</span>
          </div>
        {/if}

        <!-- Inline FreeText / Sticky Note Input Popover -->
        {#if pendingText}
          <div
            data-pdf-ann-interactive
            dir={isRtl ? 'rtl' : 'ltr'}
            class="absolute z-20 p-2 rounded-lg border flex flex-col gap-1.5 w-60 pin-popover"
            style={`left: ${Math.min(60, Math.max(2, pendingText.x * 100)).toFixed(1)}%; top: ${Math.min(76, Math.max(2, pendingText.y * 100)).toFixed(1)}%;`}
          >
            <textarea
              use:autofocusNode
              rows="3"
              dir="auto"
              value={pendingText.text}
              oninput={(e) => studioBridge?.onUpdatePendingText((e.currentTarget as HTMLTextAreaElement).value)}
              onkeydown={(e) => {
                if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
                  e.preventDefault();
                  studioBridge?.onCommitPendingText();
                } else if (e.key === 'Escape') {
                  e.preventDefault();
                  studioBridge?.onCancelPendingText();
                }
              }}
              placeholder={pendingText.kind === 'freeText'
                ? strings.pdfFreeTextPlaceholder
                : strings.pdfNotePlaceholder}
              class="w-full px-2 py-1 rounded border text-xs resize-none outline-none"
              style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
            ></textarea>
            <div class="flex items-center justify-between gap-1">
              <span class="text-[9.5px] opacity-65 select-none">{strings.pdfCommitHint}</span>
              <div class="flex items-center gap-1">
                <button
                  type="button"
                  onclick={() => studioBridge?.onCancelPendingText()}
                  class="h-6 px-2 text-[11px] pin-btn-ghost"
                >
                  {strings.cancel}
                </button>
                <button
                  type="button"
                  onclick={() => studioBridge?.onCommitPendingText()}
                  class="h-6 px-2.5 rounded text-[11px] font-semibold cursor-pointer"
                  style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
                >
                  {strings.pdfApplyTextBtn}
                </button>
              </div>
            </div>
          </div>
        {/if}
      </div>
    {:else if isPdfFormat}
      <!-- Read-Mode Direct Text Selection Layer + Sticky Note Reader Popover (0 B Edit-Mode JS overhead) -->
      {@const rKey = readNoteCacheKey(origPageIndex)}
      {@const rNotes = readModeNotes[rKey] ?? []}
      {@const rBlocks = readModeBlocks[rKey] ?? []}
      {@const rPtToPx = displayW / Math.max(1, dims.widthPt)}
      {#if rBlocks.length > 0 && !panReady}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          onmouseup={refreshReadSelection}
          onkeyup={refreshReadSelection}
          class="pin-pdf-text-layer absolute inset-0 z-[5] select-text cursor-text overflow-hidden"
        >
          {#each rBlocks as blk (blk.id)}
            {@const fPx = Math.max(6, blk.fontSizePt * rPtToPx)}
            {@const targetPx = Math.max(2, blk.rect[2] * displayW)}
            {@const measuredPx = measureTextWidthPx(blk.text, blk.fontFamily || 'Segoe UI', fPx, blk.bold, blk.italic)}
            {@const sx = Math.max(0.45, Math.min(2.2, targetPx / measuredPx))}
            <span
              dir={blk.isRtl ? 'rtl' : 'ltr'}
              style={`position: absolute; left: ${(blk.rect[0] * 100).toFixed(3)}%; top: ${(blk.rect[1] * 100).toFixed(3)}%; height: ${(blk.rect[3] * 100).toFixed(3)}%; font-size: ${fPx.toFixed(2)}px; font-family: "${blk.fontFamily || 'Segoe UI'}", "IBM Plex Sans Arabic", "Segoe UI", sans-serif; font-weight: ${blk.bold ? 700 : 400}; font-style: ${blk.italic ? 'italic' : 'normal'}; line-height: 1; white-space: pre; color: transparent; transform: scaleX(${sx.toFixed(4)}); transform-origin: ${blk.isRtl ? 'right top' : 'left top'};`}
            >{blk.text}</span>
          {/each}
        </div>
      {/if}
      {#if rNotes.length > 0}
        <div class="absolute inset-0 z-20 pointer-events-none">
          {#each rNotes as note (note.id)}
            {#if note.rect}
              {@const isOpen = openReadNote?.key === rKey && openReadNote.note.id === note.id}
              <button
                type="button"
                title={note.text ?? ''}
                aria-label={note.text ?? 'Sticky Note'}
                onclick={(e) => {
                  e.stopPropagation();
                  openReadNote = isOpen ? null : { key: rKey, note };
                }}
                class="absolute pointer-events-auto cursor-pointer rounded-[3px] transition-shadow hover:outline hover:outline-2 hover:outline-[var(--pin-accent)]"
                style={`left: ${(note.rect[0] * 100).toFixed(3)}%; top: ${(note.rect[1] * 100).toFixed(3)}%; width: ${Math.max(2.5, note.rect[2] * 100).toFixed(3)}%; height: ${Math.max(2.5, note.rect[3] * 100).toFixed(3)}%; background-color: transparent;`}
              ></button>
              {#if isOpen}
                <div
                  dir="auto"
                  class="absolute z-30 pointer-events-auto p-2.5 rounded-lg border shadow-lg w-64 max-w-[85%] text-xs flex flex-col gap-2 pin-popover"
                  style={`left: ${Math.min(62, Math.max(2, note.rect[0] * 100)).toFixed(1)}%; top: ${Math.min(72, Math.max(2, (note.rect[1] + note.rect[3]) * 100 + 1)).toFixed(1)}%;`}
                >
                  <div class="flex items-center justify-between gap-2 pb-1 border-b" style="border-color: var(--pin-border-subtle);">
                    <span class="inline-flex items-center gap-1 font-semibold text-[11px]" style="color: var(--pin-amber);">
                      <Icon name="stickyNote" size={12} />
                      <span>{strings.pdfToolNote}</span>
                    </span>
                    <div class="flex items-center gap-1">
                      <button
                        type="button"
                        onclick={(e) => {
                          e.stopPropagation();
                          if (note.text && typeof navigator !== 'undefined' && navigator.clipboard) {
                            void navigator.clipboard.writeText(note.text);
                          }
                        }}
                        class="h-5 px-1.5 rounded text-[10px] pin-btn-ghost"
                      >
                        {strings.copyCode}
                      </button>
                      <button
                        type="button"
                        aria-label={strings.close}
                        onclick={(e) => {
                          e.stopPropagation();
                          openReadNote = null;
                        }}
                        class="w-5 h-5 pin-btn-ghost"
                      >
                        <Icon name="close" size={11} />
                      </button>
                    </div>
                  </div>
                  <p class="whitespace-pre-wrap break-words leading-relaxed" style="color: var(--pin-text);">
                    {note.text}
                  </p>
                </div>
              {/if}
            {/if}
          {/each}
        </div>
      {/if}
    {/if}
  {/snippet}

  <!-- Body: Collapsible Thumbnail Sidebar + Document Canvas -->
  {#if isPdfFormat && !isEditingPdf && (readModeFormCount > 0 || readSelectionText.length > 0)}
    <div
      dir={isRtl ? 'rtl' : 'ltr'}
      class="shrink-0 px-3 py-1 border-b text-[11px] flex items-center justify-between gap-2"
      style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);"
    >
      <div class="flex items-center gap-2 min-w-0">
        {#if readModeFormCount > 0}
          <span class="font-medium truncate">{strings.pdfFormBannerText(readModeFormCount)}</span>
          <button
            type="button"
            onclick={() => onEnterEdit?.()}
            class="h-6 px-2.5 rounded-md font-semibold cursor-pointer shrink-0"
            style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
          >
            {strings.pdfFormFillBtn}
          </button>
        {/if}
      </div>
      {#if readSelectionText.length > 0}
        <button
          type="button"
          onclick={() => {
            if (typeof navigator !== 'undefined' && navigator.clipboard) {
              void navigator.clipboard.writeText(readSelectionText);
              onShowToast?.(strings.copyCode, 'info');
            }
          }}
          class="h-6 px-2.5 rounded-md font-semibold cursor-pointer shrink-0"
          style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
        >
          {strings.pdfCopySelectionBtn}
        </button>
      {/if}
    </div>
  {/if}
  <div class="flex-1 min-h-0 flex relative overflow-hidden">
    {#if thumbnailsOpen}
      {#if isNarrowViewport}
        <button
          type="button"
          aria-label={strings.close}
          onclick={() => {
            thumbnailsOpen = false;
          }}
          class="absolute inset-0 z-20 cursor-pointer"
          style="background-color: var(--pin-scrim);"
        ></button>
      {/if}

      <aside
        aria-label={strings.thumbnails}
        class={`${
          isNarrowViewport ? 'absolute inset-y-0 start-0 z-30' : 'relative shrink-0'
        } w-44 h-full border-e flex flex-col`}
        style={`background-color: var(--pin-chrome); border-color: var(--pin-border); ${
          isNarrowViewport ? 'box-shadow: var(--pin-shadow);' : ''
        }`}
      >
        <div
          class="px-2.5 py-1.5 border-b flex items-center justify-between text-[11px] font-semibold"
          style="border-color: var(--pin-border-subtle); color: var(--pin-text-muted);"
        >
          <span>{strings.thumbnails}</span>
          <span class="mono-data">{totalPages}</span>
        </div>

        <div
          bind:this={thumbScrollRef}
          class="flex-1 overflow-y-auto p-2 flex flex-col gap-2.5"
          style="overscroll-behavior: contain;"
        >
          {#each activePageSlots as slot, idx (slot.key)}
            {@const dims = getEffectiveDims(slot.origPageIndex, slot.extraRotDeg, slot.blankSizePt)}
            {@const isCurrent = tab.currentPage === idx}
            {@const isBlank = slot.origPageIndex < 0}
            {@const isMatch = !isBlank && matchedSet.has(slot.origPageIndex)}
            {@const isActiveMatch = !isBlank && activeMatchPage === slot.origPageIndex}
            {@const thumbUrl = !isBlank
              ? buildFrameUrl(
                  tab.meta.id,
                  slot.origPageIndex,
                  220,
                  tab.generation,
                  (tab.rotationDeg + slot.extraRotDeg) % 360,
                )
              : ''}
            <button
              use:registerThumb={idx}
              data-thumb-index={idx}
              type="button"
              onclick={() => {
                void jumpToPage(idx, true);
                if (isNarrowViewport) thumbnailsOpen = false;
              }}
              class="w-full rounded-lg p-1.5 flex flex-col items-center gap-1 cursor-pointer transition-all border text-center"
              style={isCurrent
                ? 'background-color: var(--pin-accent-soft); border-color: var(--pin-accent);'
                : isActiveMatch || isMatch
                  ? 'background-color: var(--pin-amber-soft); border-color: var(--pin-amber-border);'
                  : 'background-color: var(--pin-surface); border-color: var(--pin-border-subtle);'}
            >
              <div
                class="w-full rounded-[3px] overflow-hidden flex items-center justify-center"
                style={`aspect-ratio: ${dims.widthPt} / ${dims.heightPt}; background-color: ${
                  paperMode === 'night' ? '#1c1c20' : '#ffffff'
                }; box-shadow: var(--pin-page-shadow);`}
              >
                {#if isBlank}
                  <span class="text-[9px] opacity-60">{strings.pdfOrganizerBlankBadge}</span>
                {:else if mountedThumbPages[idx] || Math.abs(idx - tab.currentPage) <= 2}
                  <img
                    src={thumbUrl}
                    alt={strings.pageLabel(idx + 1)}
                    class="w-full h-full object-contain block"
                    style={getPaperFilterStyle()}
                    loading="lazy"
                  />
                {:else}
                  <span class="text-[10px] mono-data" style="color: var(--pin-text-subtle);">
                    {idx + 1}
                  </span>
                {/if}
              </div>
              <div class="w-full flex items-center justify-between px-1 text-[10px] mono-data">
                <span style={isCurrent ? 'color: var(--pin-accent-text); font-weight: 700;' : 'color: var(--pin-text-muted);'}>
                  {idx + 1}
                </span>
                {#if isMatch}
                  <span
                    class="px-1 rounded text-[9px] font-semibold"
                    style="background-color: var(--pin-amber); color: var(--pin-amber-contrast);"
                  >
                    {strings.matchBadge}
                  </span>
                {/if}
              </div>
            </button>
          {/each}
        </div>
      </aside>
    {/if}

    <!-- Main Scrollable Viewport -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      bind:this={scrollRef}
      tabindex="0"
      role="region"
      aria-label={tab.meta.title}
      onscroll={() => {
        if (scrollRef && !pendingPdfRestore) onScrollChange?.(scrollRef.scrollTop);
      }}
      onwheel={handleViewportWheel}
      onkeydown={handleViewportKeyDown}
      onpointerdown={handleViewportPointerDown}
      onpointermove={handleViewportPointerMove}
      onpointerup={handleViewportPointerUp}
      onpointercancel={handleViewportPointerUp}
      class="flex-1 min-w-0 h-full overflow-auto p-2.5 sm:p-4 focus:outline-none"
      style={`overscroll-behavior: contain; cursor: ${
        isPanning ? 'grabbing' : panReady ? 'grab' : 'auto'
      };`}
    >
      {#if tab.viewMode === 'continuous'}
        <div class="w-full min-h-full flex flex-col items-center gap-3.5 sm:gap-4 pb-6">
          {#each activePageSlots as slot, idx (slot.key)}
            {@const isBlank = slot.origPageIndex < 0}
            {@const dims = getEffectiveDims(slot.origPageIndex, slot.extraRotDeg, slot.blankSizePt)}
            {@const displayW = computeDisplayWidthPx(slot.origPageIndex, slot.extraRotDeg, slot.blankSizePt)}
            {@const fetchW = computeFetchWidthPx(displayW)}
            {@const frameUrl = !isBlank
              ? buildFrameUrl(
                  tab.meta.id,
                  slot.origPageIndex,
                  fetchW,
                  tab.generation,
                  (tab.rotationDeg + slot.extraRotDeg) % 360,
                  Boolean(isEditingPdf && studioBridge?.hideNativeAnnotsPages[slot.origPageIndex]),
                )
              : ''}
            {@const mounted = isPageMounted(idx)}
            {@const isMatch = !isBlank && matchedSet.has(slot.origPageIndex)}
            {@const isActiveMatch = !isBlank && activeMatchPage === slot.origPageIndex}
            {@const errMsg = !isBlank ? failedUrls[frameUrl] : undefined}

            <div
              use:registerSlot={idx}
              data-page-index={idx}
              class="shrink-0 flex flex-col items-stretch"
              style={`width: ${displayW}px; max-width: none;`}
            >
              {#if isMatch}
                <div class="flex items-center justify-end pb-1">
                  <span
                    class="px-1.5 py-0.5 rounded text-[10px] font-semibold mono-data"
                    style="background-color: var(--pin-amber); color: var(--pin-amber-contrast);"
                  >
                    {strings.matchBadge} · {idx + 1}
                  </span>
                </div>
              {/if}

              <div
                class="relative w-full rounded-[3px] overflow-hidden transition-shadow"
                style={`aspect-ratio: ${dims.widthPt} / ${dims.heightPt}; background-color: ${
                  paperMode === 'night' ? '#1c1c20' : '#ffffff'
                }; box-shadow: var(--pin-page-shadow); ${
                  isActiveMatch
                    ? 'outline: 2.5px solid var(--pin-amber); outline-offset: 2px;'
                    : isMatch
                      ? 'outline: 2px solid var(--pin-amber-border); outline-offset: 1px;'
                      : ''
                }`}
              >
                {#if errMsg}
                  <div
                    class="w-full h-full flex flex-col items-center justify-center gap-2 p-4 text-center text-xs"
                    style="background-color: var(--pin-surface); color: var(--pin-danger);"
                  >
                    <p>{errMsg}</p>
                    <button
                      type="button"
                      onclick={() => onViewStateChange({ bumpGeneration: true })}
                      class="px-3 py-1 rounded-md font-medium cursor-pointer"
                      style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
                    >
                      {strings.retry}
                    </button>
                  </div>
                {:else if isBlank}
                  <div class="w-full h-full"></div>
                  {@render renderPageStudioOverlay(slot, idx, dims, displayW)}
                {:else if mounted}
                  {#if !loadedUrls[frameUrl]}
                    <div
                      class="absolute inset-0 flex items-center justify-center mono-data text-xs"
                      style="background-color: var(--pin-surface); color: var(--pin-text-subtle);"
                    >
                      {strings.pageLabel(idx + 1)}
                    </div>
                  {/if}
                  <img
                    src={frameUrl}
                    alt={`${tab.meta.title} — ${strings.pageLabel(idx + 1)}`}
                    draggable="false"
                    class="w-full h-full object-contain block select-none"
                    style={getPaperFilterStyle()}
                    onload={() => markLoaded(frameUrl)}
                    onerror={() => markFailed(frameUrl)}
                  />
                  {#if diffOverlay && diffOverlay.pageIndex === idx}
                    <img
                      src={`data:image/png;base64,${diffOverlay.pngBase64}`}
                      alt="Visual diff overlay"
                      draggable="false"
                      class="absolute inset-0 w-full h-full object-contain pointer-events-none z-[15]"
                      style={`opacity: ${diffOverlay.opacity};`}
                    />
                  {/if}
                  {@render renderPageStudioOverlay(slot, idx, dims, displayW)}
                {:else}
                  <div
                    class="w-full h-full flex items-center justify-center mono-data text-xs"
                    style="background-color: var(--pin-surface); color: var(--pin-text-subtle);"
                  >
                    {idx + 1}
                  </div>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {:else if tab.viewMode === 'single'}
        {@const idx = Math.max(0, Math.min(activePageSlots.length - 1, tab.currentPage))}
        {@const slot = activePageSlots[idx] ?? { key: 'raw-0', origPageIndex: 0, extraRotDeg: 0 }}
        {@const isBlank = slot.origPageIndex < 0}
        {@const dims = getEffectiveDims(slot.origPageIndex, slot.extraRotDeg, slot.blankSizePt)}
        {@const displayW = computeDisplayWidthPx(slot.origPageIndex, slot.extraRotDeg, slot.blankSizePt)}
        {@const fetchW = computeFetchWidthPx(displayW)}
        {@const frameUrl = !isBlank
          ? buildFrameUrl(
              tab.meta.id,
              slot.origPageIndex,
              fetchW,
              tab.generation,
              (tab.rotationDeg + slot.extraRotDeg) % 360,
              Boolean(isEditingPdf && studioBridge?.hideNativeAnnotsPages[slot.origPageIndex]),
            )
          : ''}
        {@const isMatch = !isBlank && matchedSet.has(slot.origPageIndex)}
        {@const errMsg = !isBlank ? failedUrls[frameUrl] : undefined}

        <div class="w-full min-h-full flex flex-col items-center justify-start">
          <div class="shrink-0 flex flex-col items-stretch" style={`width: ${displayW}px; max-width: none;`}>
            {#if isMatch}
              <div class="flex items-center justify-end pb-1">
                <span
                  class="px-1.5 py-0.5 rounded text-[10px] font-semibold mono-data"
                  style="background-color: var(--pin-amber); color: var(--pin-amber-contrast);"
                >
                  {strings.matchBadge} · {idx + 1}
                </span>
              </div>
            {/if}
            <div
              class="relative w-full rounded-[3px] overflow-hidden"
              style={`aspect-ratio: ${dims.widthPt} / ${dims.heightPt}; background-color: ${
                paperMode === 'night' ? '#1c1c20' : '#ffffff'
              }; box-shadow: var(--pin-page-shadow); ${
                isMatch ? 'outline: 2.5px solid var(--pin-amber); outline-offset: 2px;' : ''
              }`}
            >
              {#if errMsg}
                <div
                  class="w-full h-full flex flex-col items-center justify-center gap-2 p-4 text-center text-xs"
                  style="background-color: var(--pin-surface); color: var(--pin-danger);"
                >
                  <p>{errMsg}</p>
                  <button
                    type="button"
                    onclick={() => onViewStateChange({ bumpGeneration: true })}
                    class="px-3 py-1 rounded-md font-medium cursor-pointer"
                    style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
                  >
                    {strings.retry}
                  </button>
                </div>
              {:else if isBlank}
                <div class="w-full h-full"></div>
                {@render renderPageStudioOverlay(slot, idx, dims, displayW)}
              {:else}
                {#if !loadedUrls[frameUrl]}
                  <div
                    class="absolute inset-0 flex items-center justify-center mono-data text-xs"
                    style="background-color: var(--pin-surface); color: var(--pin-text-subtle);"
                  >
                    {strings.pageLabel(idx + 1)}
                  </div>
                {/if}
                <img
                  src={frameUrl}
                  alt={`${tab.meta.title} — ${strings.pageLabel(idx + 1)}`}
                  draggable="false"
                  class="w-full h-full object-contain block select-none"
                  style={getPaperFilterStyle()}
                  onload={() => markLoaded(frameUrl)}
                  onerror={() => markFailed(frameUrl)}
                />
                {#if diffOverlay && diffOverlay.pageIndex === idx}
                  <img
                    src={`data:image/png;base64,${diffOverlay.pngBase64}`}
                    alt="Visual diff overlay"
                    draggable="false"
                    class="absolute inset-0 w-full h-full object-contain pointer-events-none z-[15]"
                    style={`opacity: ${diffOverlay.opacity};`}
                  />
                {/if}
                {@render renderPageStudioOverlay(slot, idx, dims, displayW)}
              {/if}
            </div>
          </div>
        </div>
      {:else}
        <div
          class="grid gap-3 pb-6"
          style="grid-template-columns: repeat(auto-fill, minmax(148px, 1fr));"
        >
          {#each activePageSlots as slot, idx (slot.key)}
            {@const isBlank = slot.origPageIndex < 0}
            {@const dims = getEffectiveDims(slot.origPageIndex, slot.extraRotDeg, slot.blankSizePt)}
            {@const thumbUrl = !isBlank
              ? buildFrameUrl(
                  tab.meta.id,
                  slot.origPageIndex,
                  320,
                  tab.generation,
                  (tab.rotationDeg + slot.extraRotDeg) % 360,
                )
              : ''}
            {@const isCurrent = tab.currentPage === idx}
            {@const isMatch = !isBlank && matchedSet.has(slot.origPageIndex)}
            {@const isActiveMatch = !isBlank && activeMatchPage === slot.origPageIndex}
            <button
              use:registerSlot={idx}
              data-page-index={idx}
              type="button"
              onclick={() => void jumpToPage(idx, true)}
              class="group rounded-xl p-2 border flex flex-col gap-1.5 text-center cursor-pointer transition-all hover:scale-[1.01]"
              style={isCurrent
                ? 'background-color: var(--pin-accent-soft); border-color: var(--pin-accent);'
                : isActiveMatch || isMatch
                  ? 'background-color: var(--pin-amber-soft); border-color: var(--pin-amber);'
                  : 'background-color: var(--pin-surface); border-color: var(--pin-border-subtle);'}
            >
              <div
                class="w-full rounded-[3px] overflow-hidden flex items-center justify-center"
                style={`aspect-ratio: ${dims.widthPt} / ${dims.heightPt}; background-color: ${
                  paperMode === 'night' ? '#1c1c20' : '#ffffff'
                }; box-shadow: var(--pin-page-shadow);`}
              >
                {#if isBlank}
                  <span class="text-xs opacity-60">{strings.pdfOrganizerBlankBadge}</span>
                {:else if mountedMainPages[idx] || Math.abs(idx - tab.currentPage) <= 3}
                  <img
                    src={thumbUrl}
                    alt={strings.pageLabel(idx + 1)}
                    class="w-full h-full object-contain block"
                    style={getPaperFilterStyle()}
                    loading="lazy"
                  />
                {:else}
                  <span class="text-xs mono-data" style="color: var(--pin-text-subtle);">
                    {idx + 1}
                  </span>
                {/if}
              </div>
              <div class="w-full flex items-center justify-between px-1 text-[11px] mono-data">
                <span style={isCurrent ? 'color: var(--pin-accent-text); font-weight: 700;' : 'color: var(--pin-text-muted);'}>
                  {strings.pageLabel(idx + 1)}
                </span>
                {#if isMatch}
                  <span
                    class="px-1.5 py-0.5 rounded text-[9px] font-semibold"
                    style="background-color: var(--pin-amber); color: var(--pin-amber-contrast);"
                  >
                    {strings.matchBadge}
                  </span>
                {/if}
              </div>
            </button>
          {/each}
        </div>
      {/if}
    </div>
  </div>
</div>

<!-- Zoom & Fit Popover -->
{#if zoomMenuOpen}
  <div
    data-pdf-zoom-menu
    dir={isRtl ? 'rtl' : 'ltr'}
    class="fixed z-50 w-42 p-1.5 text-xs flex flex-col gap-0.5 pin-popover"
    style={`top: ${zoomMenuPos.top}px; left: ${zoomMenuPos.left}px;`}
  >
    <button
      type="button"
      onclick={() => {
        zoomMenuOpen = false;
        setZoomMode('fitWidth');
      }}
      class="w-full px-2 py-1.5 rounded-md flex items-center justify-between gap-2 cursor-pointer hover:bg-[var(--pin-hover)]"
      style={tab.zoomMode === 'fitWidth' ? 'color: var(--pin-accent-text); font-weight: 600;' : 'color: var(--pin-text);'}
    >
      <span class="inline-flex items-center gap-1.5">
        <Icon name="fitWidth" size={12} />
        <span>{strings.fitWidth}</span>
      </span>
      {#if tab.zoomMode === 'fitWidth'}
        <Icon name="check" size={12} />
      {/if}
    </button>

    <button
      type="button"
      onclick={() => {
        zoomMenuOpen = false;
        setZoomMode('fitPage');
      }}
      class="w-full px-2 py-1.5 rounded-md flex items-center justify-between gap-2 cursor-pointer hover:bg-[var(--pin-hover)]"
      style={tab.zoomMode === 'fitPage' ? 'color: var(--pin-accent-text); font-weight: 600;' : 'color: var(--pin-text);'}
    >
      <span class="inline-flex items-center gap-1.5">
        <Icon name="fitPage" size={12} />
        <span>{strings.fitPage}</span>
      </span>
      {#if tab.zoomMode === 'fitPage'}
        <Icon name="check" size={12} />
      {/if}
    </button>

    <div class="my-1 h-px" style="background-color: var(--pin-border-subtle);"></div>

    <div class="grid grid-cols-3 gap-1">
      {#each ZOOM_PRESETS as pct}
        <button
          type="button"
          onclick={() => {
            zoomMenuOpen = false;
            applyCustomZoom(pct);
          }}
          class="h-6 rounded text-[11px] mono-data font-medium cursor-pointer border transition-colors hover:bg-[var(--pin-hover)]"
          style={tab.zoomMode === 'custom' && Math.round(tab.zoomPercent) === pct
            ? 'background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);'
            : 'border-color: var(--pin-border-subtle); color: var(--pin-text);'}
        >
          {pct}%
        </button>
      {/each}
    </div>
  </div>
{/if}

<style>
  .pin-pdf-text-layer :global(::selection) {
    background-color: rgba(59, 130, 246, 0.32);
    color: transparent;
  }
</style>
