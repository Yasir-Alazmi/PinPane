<script lang="ts">
  import { tick, untrack } from 'svelte';
  import {
    buildFrameUrl,
    inspectPdfPageAnnotations,
    inspectPdfPageText,
  } from '../ipc';
  import type { UiStrings } from '../i18n';
  import { type PdfFileAction, type PdfPageAction } from '../pdfCommands';
  import { selectedTextRects } from '../pdfPlaces';
  import { getTabEditorController, type TabEditEntry } from '../stores/editState.svelte';
  import {
    getPdfEdit,
    pdfEditTools,
    pdfPageRevision,
    settlePending,
    type PdfTool,
  } from '../stores/pdfEdit.svelte';
  import type {
    OpenTab,
    PaperCareMode,
    PdfAnnotation,
    PdfDiffOverlayState,
    PdfEditOp,
    PdfPageSlot,
    PdfTextBlock,
    PdfViewMode,
    PdfZoomMode,
  } from '../types';
  import EditContextBar from './EditContextBar.svelte';
  import EditModeToggle from './EditModeToggle.svelte';
  import SaveDecisionDialog from './editors/SaveDecisionDialog.svelte';
  import Icon from './Icon.svelte';
  import PdfEditBar from './PdfEditBar.svelte';
  import PdfContentLayer from './PdfContentLayer.svelte';
  import PdfEditLayer from './PdfEditLayer.svelte';
  import PdfFormLayer from './PdfFormLayer.svelte';
  import PdfPagesDialog from './PdfPagesDialog.svelte';
  import PdfSignDialog from './PdfSignDialog.svelte';
  import type { Picture } from '../signaturePicture';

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
    diffOverlay?: PdfDiffOverlayState | null;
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
    onShowToast?: (message: string, tone?: 'error' | 'info') => void;
    onEnterEdit?: () => void;
    onRequestExitEdit?: () => void;
    onDiscardAndExitEdit?: () => void;
    onKeepEditing?: () => void;
    onPdfEdit?: (op: PdfEditOp) => Promise<boolean>;
    onPdfInsert?: (at: number) => Promise<boolean>;
    onPdfParts?: (parts: number[][], suggested: string) => Promise<boolean>;
    onPdfToWord?: (suggested: string) => void;
    onPdfWrite?: (options: { copy?: string; force?: boolean; exitAfter?: boolean }) => void;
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
    diffOverlay = null,
    onPageChange,
    onViewStateChange,
    onOpenSearch,
    onTypingFocusChange,
    onLiveZoomChange,
    onScrollChange,
    onShowToast,
    onEnterEdit,
    onRequestExitEdit,
    onDiscardAndExitEdit,
    onKeepEditing,
    onPdfEdit,
    onPdfInsert,
    onPdfParts,
    onPdfToWord,
    onPdfWrite,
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

  let isPdfFormat = $derived(tab.meta.format === 'pdf');
  let pdfEdit = $derived(getPdfEdit(tab.meta.id));

  let rawTotalPages = $derived(Math.max(1, tab.meta.pageCount || tab.meta.pageDimensions?.length || 1));
  let activePageSlots = $derived<PdfPageSlot[]>(
    Array.from({ length: rawTotalPages }, (_, i) => ({ key: `raw-${i}`, origPageIndex: i })),
  );
  let totalPages = $derived(activePageSlots.length);
  let matchedSet = $derived(new Set(matchedPages));
  let isNarrowViewport = $derived(rootWidth < 640);
  let panReady = $derived(handPanMode || spaceHeld);

  // Read-Mode Sticky Note Reader Popover + Direct Text Selection state
  let pageComments = $state<Record<string, PdfAnnotation[]>>({});
  let openReadNote = $state<{ key: string; note: PdfAnnotation } | null>(null);
  let fetchingReadNotes = new Set<string>();

  let readModeBlocks = $state<Record<string, PdfTextBlock[]>>({});
  let fetchingReadBlocks = new Set<string>();
  let readSelectionText = $state('');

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
    return `${tab.meta.id}:${frameGeneration(pageIdx)}:${pageIdx}`;
  }

  /** Only the pages an edit changed are drawn again. */
  function frameGeneration(pageIdx: number): number {
    return tab.generation + pdfPageRevision(tab.meta.id, pageIdx);
  }

  async function ensureReadNotesForPage(pageIdx: number) {
    if (!isPdfFormat) return;
    const key = readNoteCacheKey(pageIdx);
    if (pageComments[key] || fetchingReadNotes.has(key)) return;
    fetchingReadNotes.add(key);
    try {
      const res = await inspectPdfPageAnnotations(tab.meta.id, pageIdx);
      pageComments = { ...pageComments, [key]: res.annotations };
    } catch {
      // ignore transient inspection error
    } finally {
      fetchingReadNotes.delete(key);
    }
  }

  async function ensureReadBlocksForPage(pageIdx: number) {
    if (!isPdfFormat) return;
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
    void tab.generation;
    const cur = tab.currentPage;
    const visibleMounted = Object.keys(mountedMainPages)
      .map(Number)
      .filter((n) => Number.isFinite(n) && mountedMainPages[n]);
    if (!isPdfFormat) {
      openReadNote = null;
      readSelectionText = '';
      return;
    }
    const pagesToCheck = new Set<number>([cur, ...visibleMounted]);
    for (const p of pagesToCheck) {
      void ensureReadNotesForPage(p);
      void ensureReadBlocksForPage(p);
    }
  });

  function chooseTool(tool: PdfTool) {
    if (!pdfEdit) return;
    pdfEdit.tool = tool;
    markSelectedText();
  }

  /** With a marking tool on, selected text is marked as soon as the selection ends. */
  function markSelectedText() {
    const session = pdfEdit;
    if (!session || !rootRef) return;
    const kind = session.tool;
    if (kind !== 'highlight' && kind !== 'underline' && kind !== 'strikeOut') return;
    const selection = window.getSelection();
    const color = kind === 'highlight' ? session.highlightColor : session.inkColor;
    // shortcut: a selection over several pages is one change per page, so undo takes one step for each.
    for (const [page, rects] of selectedTextRects(rootRef, selection)) {
      void onPdfEdit?.({ op: 'markup', page, kind, rects, color });
      selection?.removeAllRanges();
      readSelectionText = '';
    }
  }

  async function movePage(from: number, to: number) {
    if (from === to) return;
    if (await onPdfEdit?.({ op: 'movePages', pages: [from], to })) void jumpToPage(to);
  }

  async function handlePageAction(action: PdfPageAction) {
    const page = tab.currentPage;
    if (action === 'rotatePage') await onPdfEdit?.({ op: 'rotatePages', pages: [page], degrees: 90 });
    else if (action === 'pageUp') await movePage(page, page - 1);
    else if (action === 'pageDown') await movePage(page, page + 1);
    else if (await onPdfEdit?.({ op: 'deletePages', pages: [page] })) {
      onPageChange(Math.min(page, totalPages - 1));
    }
  }

  let pagesDialog = $state<'closed' | 'open' | 'writing'>('closed');

  async function handleFileAction(action: PdfFileAction) {
    const next = tab.currentPage + 1;
    if (action === 'sign') signing = true;
    else if (action === 'extractPages') pagesDialog = 'open';
    else if (action === 'toWord') onPdfToWord?.(tab.meta.path.replace(/\.pdf$/i, '.docx'));
    else if (await onPdfInsert?.(next)) void jumpToPage(next);
  }

  let signing = $state(false);

  /** Put it in the middle of what is seen of the page, ready to be moved and resized. */
  async function placeSignature({ url, ratio }: Picture) {
    signing = false;
    const page = tab.currentPage;
    const sheet = rootRef?.querySelector(`[data-page-index="${page}"]`)?.getBoundingClientRect();
    const seen = scrollRef?.getBoundingClientRect();
    if (!sheet || !seen) return;
    const w = Math.min(0.3, (0.12 * ratio * sheet.height) / sheet.width);
    const h = (w * sheet.width) / ratio / sheet.height;
    const middle = (Math.max(sheet.top, seen.top) + Math.min(sheet.bottom, seen.bottom)) / 2;
    const y = Math.max(0, Math.min(1 - h, (middle - sheet.top) / sheet.height - h / 2));
    const png = url.slice(url.indexOf(',') + 1);
    if (await onPdfEdit?.({ op: 'addImage', page, rect: [(1 - w) / 2, y, w, h], png })) chooseTool('content');
  }

  async function makeParts(parts: number[][]) {
    pagesDialog = 'writing';
    const stem = tab.meta.path.replace(/\.pdf$/i, '');
    const label = parts[0].length === 1 ? `${parts[0][0] + 1}` : `${parts[0][0] + 1}-${parts[0][parts[0].length - 1] + 1}`;
    const done = await onPdfParts?.(parts, `${stem} ${label}.pdf`);
    pagesDialog = done ? 'closed' : 'open';
  }

  // Dragging a thumbnail to another place. Pointer events: the window keeps file drops for itself.
  let thumbDrag = $state<{ from: number; to: number; startY: number; moved: boolean } | null>(null);

  function handleThumbDown(e: PointerEvent, idx: number) {
    if (!pdfEdit || e.button !== 0) return;
    thumbDrag = { from: idx, to: idx, startY: e.clientY, moved: false };
  }

  function handleThumbMove(e: PointerEvent) {
    if (!thumbDrag) return;
    if (!thumbDrag.moved && Math.abs(e.clientY - thumbDrag.startY) < 6) return;
    thumbDrag.moved = true;
    const over = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('[data-thumb-index]');
    if (over && thumbScrollRef?.contains(over)) thumbDrag.to = Number(over.dataset.thumbIndex);
  }

  function handleThumbUp() {
    const drag = thumbDrag;
    if (!drag) return;
    if (drag.moved) void movePage(drag.from, drag.to);
    // The click that follows this release must not jump to the dragged page.
    setTimeout(() => (thumbDrag = null));
  }

  function refreshReadSelection() {
    if (typeof window === 'undefined' || (pdfEdit && pdfEdit.tool !== 'select')) {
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
      if (scroller && scroller.clientWidth !== viewportWidth) keepPlace(scroller);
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

  /** Pages change height with the window, so the same line must be found again after. */
  function keepPlace(scroller: HTMLElement) {
    const slot = slotRefs[untrack(() => tab.currentPage)];
    if (!slot || !viewportMeasured || pendingPdfRestore) return;
    const before = slot.getBoundingClientRect();
    const share = (scroller.getBoundingClientRect().top - before.top) / before.height;
    suppressObserverUntil = performance.now() + 350;
    void tick().then(() => {
      const now = slot.getBoundingClientRect();
      scroller.scrollTop += now.top - scroller.getBoundingClientRect().top + share * now.height;
    });
  }

  function getEffectiveDims(pageIndex: number): { widthPt: number; heightPt: number } {
    const dims = tab.meta.pageDimensions;
    const found =
      dims && dims.length > 0
        ? (dims[pageIndex] ?? dims.find((d) => d.pageIndex === pageIndex) ?? dims[0])
        : null;
    const rawW = found && found.widthPt > 0 ? found.widthPt : 595;
    const rawH = found && found.heightPt > 0 ? found.heightPt : 842;
    const rotatedQuarterTurns = ((tab.rotationDeg % 180) + 180) % 180 !== 0;
    return rotatedQuarterTurns
      ? { widthPt: rawH, heightPt: rawW }
      : { widthPt: rawW, heightPt: rawH };
  }

  function computeDisplayWidthPx(pageIndex: number): number {
    const hPad = rootWidth < 520 ? 20 : 48;
    const vPad = rootWidth < 520 ? 20 : 40;
    const availW = Math.max(200, viewportWidth - hPad);
    const availH = Math.max(200, viewportHeight - vPad);
    const { widthPt, heightPt } = getEffectiveDims(pageIndex);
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
    // A new document starts at the top: the scroller still stands where the last one was.
    suppressObserverUntil = performance.now() + 450;
    pendingPdfRestore = { docId: id, scrollTop: savedScroll, page: savedPage };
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
        if (req.scrollTop === 0 && req.page > 0) void jumpToPage(req.page, false);
        else scrollRef.scrollTop = req.scrollTop;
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

  // Entering with Ctrl+E leaves the focus on the title bar or nowhere, and the tool keys need it here.
  $effect(() => {
    if (pdfEdit && !isEditableFocused() && !rootRef?.contains(document.activeElement)) {
      scrollRef?.focus({ preventScroll: true });
    }
  });

  function handleWindowKeyDown(e: KeyboardEvent) {
    // Under the start page.
    if (rootRef?.closest('[inert]')) return;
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
    } else if (pdfEdit && e.key === 'Escape') {
      pdfEdit.tool = 'select';
    } else if (pdfEdit && !e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey && !e.repeat) {
      const tool = pdfEditTools(pdfEdit).find((t) => e.code === `Key${t.key}`);
      if (tool && rootRef?.contains(document.activeElement)) {
        e.preventDefault();
        chooseTool(tool.id);
      }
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

  function markLoaded(url: string, page: number) {
    if (!loadedUrls[url]) {
      loadedUrls = { ...loadedUrls, [url]: true };
    }
    settlePending(tab.meta.id, page);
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
  onpointermove={handleThumbMove}
  onpointerup={() => {
    handleThumbUp();
    // The selection is final only after this event.
    if (pdfEdit) setTimeout(markSelectedText);
  }}
  onpointercancel={() => (thumbDrag = null)}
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

      {#if !pdfEdit}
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
      {/if}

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
      hasEditor={false}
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
  {#if pdfEdit}
    <PdfEditBar
      session={pdfEdit}
      {strings}
      {isRtl}
      currentPage={tab.currentPage}
      {totalPages}
      withoutText={readModeBlocks[readNoteCacheKey(tab.currentPage)]?.length === 0}
      onTool={chooseTool}
      onPageAction={(action) => void handlePageAction(action)}
      onFileAction={(action) => void handleFileAction(action)}
    />
    {#if pagesDialog !== 'closed'}
      <PdfPagesDialog
        currentPage={tab.currentPage}
        {totalPages}
        busy={pagesDialog === 'writing'}
        {strings}
        {isRtl}
        onCancel={() => (pagesDialog = 'closed')}
        onMake={(parts) => void makeParts(parts)}
      />
    {/if}
    {#if signing}
      <PdfSignDialog
        {strings}
        {isRtl}
        onCancel={() => (signing = false)}
        onPlace={(picture) => void placeSignature(picture)}
      />
    {/if}
    {#if editState?.externalConflict}
      <div
        role="alert"
        class="shrink-0 px-3 py-1.5 border-b flex flex-wrap items-center justify-between gap-2 text-[11px]"
        style="background-color: var(--pin-amber-soft); border-color: var(--pin-amber-border); color: var(--pin-amber);"
      >
        <span class="flex items-center gap-2 min-w-0 font-semibold">
          <Icon name="alert" size={13} />
          {strings.externalConflictNotice}
        </span>
        <span class="flex items-center gap-1.5 shrink-0">
          <button type="button" onclick={() => onPdfWrite?.({ force: true })} class="h-6 px-2 pin-btn-surface">
            {strings.overwriteDiskBtn}
          </button>
          <button
            type="button"
            onclick={() => onPdfWrite?.({ copy: tab.meta.path })}
            class="h-6 px-2 pin-btn-surface"
          >
            {strings.saveAsCopyBtn}
          </button>
        </span>
      </div>
    {/if}
    <SaveDecisionDialog
      open={pdfEdit.saveQuestion !== null}
      fileName={tab.meta.title}
      isReadOnly={pdfEdit.readOnly}
      warning={pdfEdit.saveQuestion?.redacted ? strings.pdfEdit.redactedSave : null}
      busy={pdfEdit.saving}
      exportFormats={[]}
      {strings}
      {isRtl}
      onCancel={() => {
        if (pdfEdit) pdfEdit.saveQuestion = null;
      }}
      onReplaceOriginal={() => onPdfWrite?.({ exitAfter: pdfEdit?.saveQuestion?.exitAfter })}
      onSaveAsNewFile={() =>
        onPdfWrite?.({ copy: tab.meta.path, exitAfter: pdfEdit?.saveQuestion?.exitAfter })}
      onExportFormat={() => undefined}
    />
  {/if}

  {#snippet renderReadOverlay(origPageIndex: number, dims: { widthPt: number; heightPt: number }, displayW: number)}
    {#if isPdfFormat}
      <!-- Read-Mode Direct Text Selection Layer + Sticky Note Reader Popover -->
      {@const rKey = readNoteCacheKey(origPageIndex)}
      {@const comments = pageComments[rKey] ?? []}
      {@const rNotes = comments.filter((a) => a.kind === 'note' && a.rect && (a.text ?? '').trim().length > 0)}
      {@const rBlocks = readModeBlocks[rKey] ?? []}
      {@const rPtToPx = displayW / Math.max(1, dims.widthPt)}
      {#if rBlocks.length > 0 && !panReady}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          onmouseup={refreshReadSelection}
          onkeyup={refreshReadSelection}
          data-text-page={origPageIndex}
          class="pin-pdf-text-layer absolute inset-0 z-[5] select-text cursor-text overflow-hidden"
        >
          {#each rBlocks as blk (blk.id)}
            {@const fPx = Math.max(6, blk.fontSizePt * rPtToPx)}
            {@const targetPx = Math.max(2, blk.rect[2] * displayW)}
            {@const measuredPx = measureTextWidthPx(blk.text, blk.fontFamily || 'Segoe UI', fPx, blk.bold, blk.italic)}
            {@const sx = Math.max(0.45, Math.min(2.2, targetPx / measuredPx))}
            <span
              dir={blk.isRtl ? 'rtl' : 'ltr'}
              style={`position: absolute; left: ${(blk.rect[0] * 100).toFixed(3)}%; top: ${(blk.rect[1] * 100).toFixed(3)}%; height: ${(blk.rect[3] * 100).toFixed(3)}%; font-size: ${fPx.toFixed(2)}px; font-family: "${blk.fontFamily || 'Segoe UI'}", "IBM Plex Sans Arabic", "Segoe UI", sans-serif; font-weight: ${blk.bold ? 700 : 400}; font-style: ${blk.italic ? 'italic' : 'normal'}; line-height: 1; white-space: pre; color: transparent; transform: scaleX(${sx.toFixed(4)}); transform-origin: left top;`}
            >{blk.text}</span>
          {/each}
        </div>
      {/if}
      {#if rNotes.length > 0 && (!pdfEdit || pdfEdit.tool === 'select')}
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
      {#if pdfEdit && !panReady}
        <PdfEditLayer
          session={pdfEdit}
          page={origPageIndex}
          widthPt={dims.widthPt}
          heightPt={dims.heightPt}
          {displayW}
          {comments}
          {strings}
          {isRtl}
          onEdit={(op) => void onPdfEdit?.(op)}
          {onTypingFocusChange}
        />
        {#if pdfEdit.tool === 'content'}
          <PdfContentLayer
            docId={tab.meta.id}
            page={origPageIndex}
            revision={pdfPageRevision(tab.meta.id, origPageIndex)}
            scale={displayW / Math.max(1, dims.widthPt)}
            busy={pdfEdit.busy}
            {strings}
            lastEdit={pdfEdit.ops.at(-1)}
            onEdit={(op) => void onPdfEdit?.(op)}
            {onTypingFocusChange}
          />
        {:else if pdfEdit.tool === 'form'}
          <PdfFormLayer
            session={pdfEdit}
            page={origPageIndex}
            height={displayW * (dims.heightPt / Math.max(1, dims.widthPt))}
            onEdit={(op) => void onPdfEdit?.(op)}
            {onTypingFocusChange}
          />
        {/if}
      {/if}
    {/if}
  {/snippet}

  <!-- Body: Collapsible Thumbnail Sidebar + Document Canvas -->
  {#if isPdfFormat && readSelectionText.length > 0 && (!pdfEdit || pdfEdit.tool === 'select')}
    <div
      dir={isRtl ? 'rtl' : 'ltr'}
      class="shrink-0 px-3 py-1 border-b text-[11px] flex items-center justify-end gap-2"
      style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);"
    >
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
            {@const dims = getEffectiveDims(slot.origPageIndex)}
            {@const isCurrent = tab.currentPage === idx}
            {@const isMatch = matchedSet.has(slot.origPageIndex)}
            {@const isActiveMatch = activeMatchPage === slot.origPageIndex}
            {@const thumbUrl = buildFrameUrl(
              tab.meta.id,
              slot.origPageIndex,
              220,
              frameGeneration(slot.origPageIndex),
              tab.rotationDeg % 360,
            )}
            <button
              use:registerThumb={idx}
              data-thumb-index={idx}
              type="button"
              onpointerdown={(e) => handleThumbDown(e, idx)}
              onclick={() => {
                if (thumbDrag?.moved) return;
                void jumpToPage(idx, true);
                if (isNarrowViewport) thumbnailsOpen = false;
              }}
              class="w-full rounded-lg p-1.5 flex flex-col items-center gap-1 cursor-pointer transition-all border text-center"
              class:opacity-50={thumbDrag?.moved && thumbDrag.from === idx}
              class:pin-thumb-before={thumbDrag?.moved && thumbDrag.to === idx && idx < thumbDrag.from}
              class:pin-thumb-after={thumbDrag?.moved && thumbDrag.to === idx && idx > thumbDrag.from}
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
                {#if mountedThumbPages[idx] || Math.abs(idx - tab.currentPage) <= 2}
                  <img
                    src={thumbUrl}
                    alt={strings.pageLabel(idx + 1)}
                    draggable="false"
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
            {@const dims = getEffectiveDims(slot.origPageIndex)}
            {@const displayW = computeDisplayWidthPx(slot.origPageIndex)}
            {@const fetchW = computeFetchWidthPx(displayW)}
            {@const frameUrl = buildFrameUrl(
              tab.meta.id,
              slot.origPageIndex,
              fetchW,
              frameGeneration(slot.origPageIndex),
              tab.rotationDeg % 360,
            )}
            {@const mounted = isPageMounted(idx)}
            {@const isMatch = matchedSet.has(slot.origPageIndex)}
            {@const isActiveMatch = activeMatchPage === slot.origPageIndex}
            {@const errMsg = failedUrls[frameUrl]}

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
                {:else if mounted}
                  {#if !loadedUrls[frameUrl] && !pdfEdit}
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
                    onload={() => markLoaded(frameUrl, slot.origPageIndex)}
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
                  {@render renderReadOverlay(slot.origPageIndex, dims, displayW)}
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
        {@const slot = activePageSlots[idx] ?? { key: 'raw-0', origPageIndex: 0 }}
        {@const dims = getEffectiveDims(slot.origPageIndex)}
        {@const displayW = computeDisplayWidthPx(slot.origPageIndex)}
        {@const fetchW = computeFetchWidthPx(displayW)}
        {@const frameUrl = buildFrameUrl(
          tab.meta.id,
          slot.origPageIndex,
          fetchW,
          frameGeneration(slot.origPageIndex),
          tab.rotationDeg % 360,
        )}
        {@const isMatch = matchedSet.has(slot.origPageIndex)}
        {@const errMsg = failedUrls[frameUrl]}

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
              {:else}
                {#if !loadedUrls[frameUrl] && !pdfEdit}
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
                  onload={() => markLoaded(frameUrl, slot.origPageIndex)}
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
                {@render renderReadOverlay(slot.origPageIndex, dims, displayW)}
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
            {@const dims = getEffectiveDims(slot.origPageIndex)}
            {@const thumbUrl = buildFrameUrl(
              tab.meta.id,
              slot.origPageIndex,
              320,
              frameGeneration(slot.origPageIndex),
              tab.rotationDeg % 360,
            )}
            {@const isCurrent = tab.currentPage === idx}
            {@const isMatch = matchedSet.has(slot.origPageIndex)}
            {@const isActiveMatch = activeMatchPage === slot.origPageIndex}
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
                {#if mountedMainPages[idx] || Math.abs(idx - tab.currentPage) <= 3}
                  <img
                    src={thumbUrl}
                    alt={strings.pageLabel(idx + 1)}
                    draggable="false"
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
  /* Where a dragged page will land. */
  .pin-thumb-before {
    box-shadow: 0 -5px 0 0 var(--pin-accent);
  }
  .pin-thumb-after {
    box-shadow: 0 5px 0 0 var(--pin-accent);
  }
</style>
