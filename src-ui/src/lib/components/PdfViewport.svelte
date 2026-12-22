<script lang="ts">
  import { tick, untrack, type Component } from 'svelte';
  import { buildFrameUrl } from '../ipc';
  import type { UiStrings } from '../i18n';
  import type {
    PdfPageSlot,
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

  function pageAnnotationsFor(origPageIndex: number): PdfStudioAnnotation[] {
    if (!studioBridge) return [];
    const list = studioBridge.annotations.filter((a) => a.origPageIndex === origPageIndex);
    if (studioBridge.draftAnnotation && studioBridge.draftAnnotation.origPageIndex === origPageIndex) {
      return [...list, studioBridge.draftAnnotation];
    }
    return list;
  }

  function normalizedCoords(e: PointerEvent): { nx: number; ny: number } | null {
    const target = e.currentTarget as HTMLElement | null;
    if (!target) return null;
    const rect = target.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    return {
      nx: (e.clientX - rect.left) / rect.width,
      ny: (e.clientY - rect.top) / rect.height,
    };
  }

  function inkPointsToAttr(points: Array<{ x: number; y: number }> | undefined): string {
    if (!points || points.length === 0) return '';
    return points.map((p) => `${(p.x * 1000).toFixed(1)},${(p.y * 1000).toFixed(1)}`).join(' ');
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

  function getEffectiveDims(pageIndex: number, extraRotDeg = 0): { widthPt: number; heightPt: number } {
    const dims = tab.meta.pageDimensions;
    const found =
      dims && dims.length > 0
        ? (dims[pageIndex] ?? dims.find((d) => d.pageIndex === pageIndex) ?? dims[0])
        : null;
    const rawW = found && found.widthPt > 0 ? found.widthPt : 595;
    const rawH = found && found.heightPt > 0 ? found.heightPt : 842;
    const totalRot = tab.rotationDeg + extraRotDeg;
    const rotatedQuarterTurns = ((totalRot % 180) + 180) % 180 !== 0;
    return rotatedQuarterTurns
      ? { widthPt: rawH, heightPt: rawW }
      : { widthPt: rawW, heightPt: rawH };
  }

  function computeDisplayWidthPx(pageIndex: number, extraRotDeg = 0): number {
    const hPad = rootWidth < 520 ? 20 : 48;
    const vPad = rootWidth < 520 ? 20 : 40;
    const availW = Math.max(200, viewportWidth - hPad);
    const availH = Math.max(200, viewportHeight - vPad);
    const { widthPt, heightPt } = getEffectiveDims(pageIndex, extraRotDeg);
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
    const delta = active ? -34 : 34;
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
        {onShowToast}
        onExitComplete={() => onDiscardAndExitEdit?.()}
      />
    {/key}
  {/if}

  {#snippet renderPageStudioOverlay(origPageIndex: number)}
    {#if isEditingPdf && studioBridge}
      {@const anns = pageAnnotationsFor(origPageIndex)}
      {@const interactiveDraw = studioBridge.activeTool !== 'select'}
      {@const pendingText =
        studioBridge.pendingTextInput && studioBridge.pendingTextInput.origPageIndex === origPageIndex
          ? studioBridge.pendingTextInput
          : null}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        data-pdf-studio-overlay={origPageIndex}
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
          studioBridge?.onPagePointerDown(origPageIndex, coords.nx, coords.ny, e);
        }}
        onpointermove={(e) => {
          const coords = normalizedCoords(e);
          if (!coords) return;
          studioBridge?.onPagePointerMove(origPageIndex, coords.nx, coords.ny, e);
        }}
        onpointerup={(e) => {
          const coords = normalizedCoords(e);
          if (!coords) return;
          if ((e.currentTarget as HTMLElement).hasPointerCapture(e.pointerId)) {
            (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
          }
          studioBridge?.onPagePointerUp(origPageIndex, coords.nx, coords.ny, e);
        }}
        class="absolute inset-0 z-10 select-none"
        style={`cursor: ${
          studioBridge.activeTool === 'select'
            ? 'default'
            : studioBridge.activeTool === 'eraser'
              ? 'not-allowed'
              : studioBridge.activeTool === 'freeText'
                ? 'text'
                : 'crosshair'
        }; touch-action: ${interactiveDraw ? 'none' : 'auto'};`}
      >
        <svg
          viewBox="0 0 1000 1000"
          preserveAspectRatio="none"
          class="w-full h-full block overflow-visible pointer-events-none"
        >
          {#each anns as ann (ann.id)}
            {@const isSelected = studioBridge.selectedAnnId === ann.id}
            {#if ann.kind === 'highlight' && ann.rect}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <rect
                data-pdf-ann-interactive
                x={ann.rect[0] * 1000}
                y={ann.rect[1] * 1000}
                width={ann.rect[2] * 1000}
                height={ann.rect[3] * 1000}
                fill={ann.color}
                fill-opacity={ann.opacity}
                stroke={isSelected ? 'var(--pin-accent)' : 'none'}
                stroke-width={isSelected ? 4 : 0}
                class="pointer-events-auto cursor-pointer"
                onclick={(e) => {
                  e.stopPropagation();
                  studioBridge?.onSelectAnnotation(ann.id);
                }}
              />
            {:else if ann.kind === 'rect' && ann.rect}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <rect
                data-pdf-ann-interactive
                x={ann.rect[0] * 1000}
                y={ann.rect[1] * 1000}
                width={ann.rect[2] * 1000}
                height={ann.rect[3] * 1000}
                fill="none"
                stroke={ann.color}
                stroke-width={Math.max(2, ann.strokeWidth * 2)}
                stroke-dasharray={isSelected ? '8 4' : undefined}
                class="pointer-events-auto cursor-pointer"
                onclick={(e) => {
                  e.stopPropagation();
                  studioBridge?.onSelectAnnotation(ann.id);
                }}
              />
            {:else if ann.kind === 'ink' && ann.points && ann.points.length > 1}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <polyline
                data-pdf-ann-interactive
                points={inkPointsToAttr(ann.points)}
                fill="none"
                stroke={ann.color}
                stroke-width={Math.max(2, ann.strokeWidth * 2)}
                stroke-linecap="round"
                stroke-linejoin="round"
                class="pointer-events-auto cursor-pointer"
                onclick={(e) => {
                  e.stopPropagation();
                  studioBridge?.onSelectAnnotation(ann.id);
                }}
              />
            {/if}
          {/each}
        </svg>

        <!-- HTML overlays for FreeText stamps & Sticky Notes -->
        {#each anns as ann (ann.id)}
          {@const isSelected = studioBridge.selectedAnnId === ann.id}
          {#if ann.kind === 'freeText' && ann.rect}
            <button
              type="button"
              data-pdf-ann-interactive
              onclick={(e) => {
                e.stopPropagation();
                studioBridge?.onSelectAnnotation(ann.id);
              }}
              dir="auto"
              class="absolute text-start px-1.5 py-0.5 rounded cursor-pointer font-semibold leading-snug whitespace-pre-wrap"
              style={`left: ${(ann.rect[0] * 100).toFixed(2)}%; top: ${(ann.rect[1] * 100).toFixed(2)}%; max-width: ${Math.max(20, ann.rect[2] * 100).toFixed(1)}%; color: ${ann.color}; font-size: ${ann.fontSize ?? 16}px; ${
                isSelected ? 'outline: 1.5px dashed var(--pin-accent); background-color: rgb(255 255 255 / 0.72);' : ''
              }`}
            >
              {ann.text}
            </button>
          {:else if ann.kind === 'note' && ann.rect}
            <button
              type="button"
              data-pdf-ann-interactive
              title={ann.text ?? ''}
              onclick={(e) => {
                e.stopPropagation();
                studioBridge?.onSelectAnnotation(ann.id);
              }}
              class="absolute px-1.5 py-1 rounded-md border shadow-sm flex items-center gap-1 text-[11px] max-w-[180px] cursor-pointer"
              style={`left: ${(ann.rect[0] * 100).toFixed(2)}%; top: ${(ann.rect[1] * 100).toFixed(2)}%; background-color: var(--pin-amber-soft); border-color: ${ann.color}; color: var(--pin-text); ${
                isSelected ? 'outline: 2px solid var(--pin-accent);' : ''
              }`}
            >
              <Icon name="stickyNote" size={12} />
              <span class="truncate" dir="auto">{ann.text}</span>
            </button>
          {/if}
        {/each}

        <!-- Inline FreeText / Sticky Note Input Popover -->
        {#if pendingText}
          <div
            data-pdf-ann-interactive
            dir={isRtl ? 'rtl' : 'ltr'}
            class="absolute z-20 p-2 rounded-lg border flex flex-col gap-1.5 w-56 pin-popover"
            style={`left: ${Math.min(62, Math.max(2, pendingText.x * 100)).toFixed(1)}%; top: ${Math.min(78, Math.max(2, pendingText.y * 100)).toFixed(1)}%;`}
          >
            <textarea
              rows="2"
              dir="auto"
              value={pendingText.text}
              oninput={(e) => studioBridge?.onUpdatePendingText((e.currentTarget as HTMLTextAreaElement).value)}
              onkeydown={(e) => {
                if (e.key === 'Enter' && !e.shiftKey) {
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
            <div class="flex items-center justify-end gap-1">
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
        {/if}
      </div>
    {/if}
  {/snippet}

  <!-- Body: Collapsible Thumbnail Sidebar + Document Canvas -->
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
            {@const dims = getEffectiveDims(slot.origPageIndex, slot.extraRotDeg)}
            {@const isCurrent = tab.currentPage === idx}
            {@const isMatch = matchedSet.has(slot.origPageIndex)}
            {@const isActiveMatch = activeMatchPage === slot.origPageIndex}
            {@const thumbUrl = buildFrameUrl(
              tab.meta.id,
              slot.origPageIndex,
              220,
              tab.generation,
              (tab.rotationDeg + slot.extraRotDeg) % 360,
            )}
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
                {#if mountedThumbPages[idx] || Math.abs(idx - tab.currentPage) <= 2}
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
            {@const dims = getEffectiveDims(slot.origPageIndex, slot.extraRotDeg)}
            {@const displayW = computeDisplayWidthPx(slot.origPageIndex, slot.extraRotDeg)}
            {@const fetchW = computeFetchWidthPx(displayW)}
            {@const frameUrl = buildFrameUrl(
              tab.meta.id,
              slot.origPageIndex,
              fetchW,
              tab.generation,
              (tab.rotationDeg + slot.extraRotDeg) % 360,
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
                  {@render renderPageStudioOverlay(slot.origPageIndex)}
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
        {@const dims = getEffectiveDims(slot.origPageIndex, slot.extraRotDeg)}
        {@const displayW = computeDisplayWidthPx(slot.origPageIndex, slot.extraRotDeg)}
        {@const fetchW = computeFetchWidthPx(displayW)}
        {@const frameUrl = buildFrameUrl(
          tab.meta.id,
          slot.origPageIndex,
          fetchW,
          tab.generation,
          (tab.rotationDeg + slot.extraRotDeg) % 360,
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
                {@render renderPageStudioOverlay(slot.origPageIndex)}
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
            {@const dims = getEffectiveDims(slot.origPageIndex, slot.extraRotDeg)}
            {@const thumbUrl = buildFrameUrl(
              tab.meta.id,
              slot.origPageIndex,
              320,
              tab.generation,
              (tab.rotationDeg + slot.extraRotDeg) % 360,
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
