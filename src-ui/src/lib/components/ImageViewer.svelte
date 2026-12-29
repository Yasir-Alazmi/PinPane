<script lang="ts">
  import { tick } from 'svelte';
  import { buildFrameUrl } from '../ipc';
  import type { UiStrings } from '../i18n';
  import type { TabEditEntry } from '../stores/editState.svelte';
  import type { ImageBgMode, ImageTelemetry, OpenTab } from '../types';
  import EditContextBar from './EditContextBar.svelte';
  import EditModeToggle from './EditModeToggle.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    tab: OpenTab;
    strings: UiStrings;
    isRtl: boolean;
    editState?: TabEditEntry;
    editBusy?: boolean;
    onTelemetryChange?: (telemetry: ImageTelemetry) => void;
    onEnterEdit?: () => void;
    onRequestExitEdit?: () => void;
    onDiscardAndExitEdit?: () => void;
    onKeepEditing?: () => void;
  }

  let {
    tab,
    strings,
    isRtl,
    editState,
    editBusy = false,
    onTelemetryChange,
    onEnterEdit,
    onRequestExitEdit,
    onDiscardAndExitEdit,
    onKeepEditing,
  }: Props = $props();

  let prevEditMode = false;

  $effect(() => {
    const active = Boolean(editState?.editMode);
    if (active === prevEditMode) return;
    const delta = active ? -34 : 34;
    prevEditMode = active;
    void tick().then(() => {
      if (scrollerRef && scrollerRef.scrollTop > 0) {
        scrollerRef.scrollTop = Math.max(0, scrollerRef.scrollTop + delta);
      }
    });
  });

  let scrollerRef = $state<HTMLDivElement | null>(null);
  let viewportW = $state(800);
  let viewportH = $state(600);

  let naturalW = $state(0);
  let naturalH = $state(0);

  let fitMode = $state<'fit' | 'custom'>('fit');
  let zoomPercent = $state(100);
  let rotationDeg = $state(0);
  let flipH = $state(false);
  let flipV = $state(false);
  let bgMode = $state<ImageBgMode>('dark');

  let failedSrc = $state<string | null>(null);
  let isPanning = $state(false);
  let panOrigin = { x: 0, y: 0, left: 0, top: 0 };

  let src = $derived(buildFrameUrl(tab.meta.id, 0, 1920, tab.generation, 0));

  $effect(() => {
    void tab.meta.id;
    fitMode = 'fit';
    zoomPercent = 100;
    rotationDeg = 0;
    flipH = false;
    flipV = false;
    naturalW = 0;
    naturalH = 0;
  });

  $effect(() => {
    const el = scrollerRef;
    if (!el) return;
    const ro = new ResizeObserver(() => {
      viewportW = el.clientWidth;
      viewportH = el.clientHeight;
    });
    viewportW = el.clientWidth;
    viewportH = el.clientHeight;
    ro.observe(el);
    return () => ro.disconnect();
  });

  let isQuarterTurn = $derived(((rotationDeg % 180) + 180) % 180 !== 0);
  let baseW = $derived(isQuarterTurn ? naturalH : naturalW);
  let baseH = $derived(isQuarterTurn ? naturalW : naturalH);

  let fitScale = $derived.by(() => {
    if (baseW <= 0 || baseH <= 0) return 1;
    const availW = Math.max(80, viewportW - 28);
    const availH = Math.max(80, viewportH - 28);
    return Math.max(0.05, Math.min(availW / baseW, availH / baseH));
  });

  let activeScale = $derived(fitMode === 'fit' ? fitScale : zoomPercent / 100);
  let effectiveZoomPercent = $derived(Math.max(5, Math.round(activeScale * 100)));

  let frameW = $derived(baseW > 0 ? Math.max(1, Math.round(baseW * activeScale)) : 0);
  let frameH = $derived(baseH > 0 ? Math.max(1, Math.round(baseH * activeScale)) : 0);
  let imgW = $derived(naturalW > 0 ? Math.max(1, Math.round(naturalW * activeScale)) : 0);
  let imgH = $derived(naturalH > 0 ? Math.max(1, Math.round(naturalH * activeScale)) : 0);

  $effect(() => {
    onTelemetryChange?.({
      naturalWidth: naturalW,
      naturalHeight: naturalH,
      zoomPercent: effectiveZoomPercent,
      fitMode,
    });
  });

  function stepZoom(deltaPct: number) {
    const base = effectiveZoomPercent;
    const next = Math.max(10, Math.min(500, Math.round((base + deltaPct) / 5) * 5));
    fitMode = 'custom';
    zoomPercent = next;
  }

  function handleWheel(e: WheelEvent) {
    if (e.ctrlKey && !e.altKey) {
      e.preventDefault();
      stepZoom(e.deltaY < 0 ? 15 : -15);
    }
  }

  function handleDoubleClick() {
    if (fitMode === 'fit') {
      fitMode = 'custom';
      zoomPercent = 100;
    } else {
      fitMode = 'fit';
      zoomPercent = 100;
    }
  }

  function handlePointerDown(e: PointerEvent) {
    if (e.button !== 0 && e.button !== 1) return;
    const el = scrollerRef;
    if (!el) return;
    e.preventDefault();
    isPanning = true;
    panOrigin = { x: e.clientX, y: e.clientY, left: el.scrollLeft, top: el.scrollTop };
    el.setPointerCapture(e.pointerId);
  }

  function handlePointerMove(e: PointerEvent) {
    if (!isPanning || !scrollerRef) return;
    scrollerRef.scrollLeft = panOrigin.left - (e.clientX - panOrigin.x);
    scrollerRef.scrollTop = panOrigin.top - (e.clientY - panOrigin.y);
  }

  function handlePointerUp(e: PointerEvent) {
    if (!isPanning) return;
    isPanning = false;
    if (scrollerRef?.hasPointerCapture(e.pointerId)) {
      scrollerRef.releasePointerCapture(e.pointerId);
    }
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (e.ctrlKey && (e.key === '=' || e.key === '+')) {
      e.preventDefault();
      stepZoom(15);
    } else if (e.ctrlKey && e.key === '-') {
      e.preventDefault();
      stepZoom(-15);
    } else if (e.ctrlKey && e.key === '0') {
      e.preventDefault();
      fitMode = 'fit';
      zoomPercent = 100;
    }
  }

  function cycleBgMode() {
    bgMode = bgMode === 'dark' ? 'light' : bgMode === 'light' ? 'solid' : 'dark';
  }

  function getBgTooltip(): string {
    if (bgMode === 'dark') return strings.bgCheckerDark;
    if (bgMode === 'light') return strings.bgCheckerLight;
    return strings.bgSolid;
  }

  function resetAll() {
    fitMode = 'fit';
    zoomPercent = 100;
    rotationDeg = 0;
    flipH = false;
    flipV = false;
  }
</script>

<div
  class="h-full w-full flex flex-col overflow-hidden"
  dir={isRtl ? 'rtl' : 'ltr'}
  style="background-color: var(--pin-viewport); color: var(--pin-text);"
>
  <!-- Unified 36px Sub-Toolbar (No duplicate title; compact for 360px panes) -->
  <div
    role="toolbar"
    aria-label="Image controls"
    class="h-9 shrink-0 px-2 border-b flex items-center justify-between gap-1 text-xs select-none"
    style="background-color: var(--pin-canvas); border-color: var(--pin-border-subtle);"
  >
    <div class="flex items-center justify-between gap-1 min-w-0 flex-1 overflow-x-auto no-scrollbar">
      <div class="flex items-center gap-1 shrink-0">
        <div class="pin-segmented h-[26px]" role="group" aria-label={strings.zoomPresetsLabel}>
          <button
            type="button"
            aria-pressed={fitMode === 'fit'}
            onclick={() => {
              fitMode = 'fit';
              zoomPercent = 100;
            }}
            class="pin-segmented-item h-[20px] px-2 text-[11px]"
          >
            {strings.fitImage}
          </button>

          <button
            type="button"
            aria-pressed={fitMode === 'custom' && zoomPercent === 100}
            onclick={() => {
              fitMode = 'custom';
              zoomPercent = 100;
            }}
            class="pin-segmented-item h-[20px] px-2 text-[11px] mono-data"
          >
            {strings.actualSize}
          </button>
        </div>

        <div
          class="inline-flex items-center h-[26px] rounded-[6px] border mono-data"
          style="background-color: var(--pin-control-bg); border-color: var(--pin-border-subtle);"
        >
          <button
            type="button"
            aria-label={strings.zoomOut}
            title={strings.zoomOut}
            onclick={() => stepZoom(-20)}
            class="w-[24px] h-full inline-flex items-center justify-center rounded-s-[5px] cursor-pointer hover:bg-[var(--pin-hover)]"
            style="color: var(--pin-text-muted);"
          >
            <Icon name="minus" size={12} />
          </button>
          <span class="px-1.5 text-[11px] font-semibold min-w-11 text-center" style="color: var(--pin-text);">
            {effectiveZoomPercent}%
          </span>
          <button
            type="button"
            aria-label={strings.zoomIn}
            title={strings.zoomIn}
            onclick={() => stepZoom(20)}
            class="w-[24px] h-full inline-flex items-center justify-center rounded-e-[5px] cursor-pointer hover:bg-[var(--pin-hover)]"
            style="color: var(--pin-text-muted);"
          >
            <Icon name="plus" size={12} />
          </button>
        </div>
      </div>

      <div class="flex items-center gap-0.5 shrink-0">
        <button
          type="button"
          aria-label={strings.rotate90}
          title={strings.rotate90}
          onclick={() => (rotationDeg = (rotationDeg + 90) % 360)}
          class={`w-[26px] h-[26px] ${rotationDeg !== 0 ? 'pin-btn-active' : 'pin-btn-ghost'}`}
        >
          <Icon name="rotate" size={13} />
        </button>

        <button
          type="button"
          aria-pressed={flipH}
          aria-label={strings.flipHorizontal}
          title={strings.flipHorizontal}
          onclick={() => (flipH = !flipH)}
          class={`w-[26px] h-[26px] ${flipH ? 'pin-btn-active' : 'pin-btn-ghost'}`}
        >
          <Icon name="flipH" size={13} />
        </button>

        <button
          type="button"
          aria-pressed={flipV}
          aria-label={strings.flipVertical}
          title={strings.flipVertical}
          onclick={() => (flipV = !flipV)}
          class={`w-[26px] h-[26px] ${flipV ? 'pin-btn-active' : 'pin-btn-ghost'}`}
        >
          <Icon name="flipV" size={13} />
        </button>

        <button
          type="button"
          aria-label={getBgTooltip()}
          title={getBgTooltip()}
          onclick={cycleBgMode}
          class={`w-[26px] h-[26px] ${bgMode !== 'dark' ? 'pin-btn-active' : 'pin-btn-ghost'}`}
        >
          <Icon name="checkerboard" size={13} />
        </button>

        <button
          type="button"
          onclick={resetAll}
          title={strings.resetView}
          class="h-[26px] px-1.5 text-[11px] pin-btn-ghost"
        >
          {strings.resetView}
        </button>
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
      onExitEdit={() => onRequestExitEdit?.()}
      onDiscardAndExit={() => onDiscardAndExitEdit?.()}
      onKeepEditing={() => onKeepEditing?.()}
    />
  {/if}

  <!-- Scrollable & Pannable Viewport (Zero CSS scale clipping) -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    bind:this={scrollerRef}
    tabindex="0"
    role="region"
    aria-label={tab.meta.title}
    onwheel={handleWheel}
    onkeydown={handleKeyDown}
    ondblclick={handleDoubleClick}
    onpointerdown={handlePointerDown}
    onpointermove={handlePointerMove}
    onpointerup={handlePointerUp}
    onpointercancel={handlePointerUp}
    class="flex-1 overflow-auto focus:outline-none"
    style={`overscroll-behavior: contain; cursor: ${isPanning ? 'grabbing' : 'grab'};`}
  >
    <div class="min-w-full min-h-full flex p-3.5">
      <div
        class={`relative m-auto rounded-[3px] overflow-hidden flex items-center justify-center shrink-0 ${
          bgMode === 'dark'
            ? 'pin-checkerboard-dark'
            : bgMode === 'light'
              ? 'pin-checkerboard-light'
              : ''
        }`}
        style={`${
          frameW > 0 && frameH > 0 ? `width: ${frameW}px; height: ${frameH}px;` : ''
        } ${bgMode === 'solid' ? 'background-color: var(--pin-canvas);' : ''} box-shadow: var(--pin-page-shadow);`}
      >
        {#if failedSrc === src}
          <p role="alert" class="p-6 text-sm text-center text-[var(--pin-text)]">{strings.imageLoadError}</p>
        {/if}
        <img
          src={src}
          alt={tab.meta.title}
          draggable="false"
          hidden={failedSrc === src}
          onerror={() => (failedSrc = src)}
          onload={(e) => {
            const img = e.currentTarget as HTMLImageElement;
            naturalW = img.naturalWidth;
            naturalH = img.naturalHeight;
          }}
          class="block select-none shrink-0 max-w-none"
          style={`${
            imgW > 0 && imgH > 0 ? `width: ${imgW}px; height: ${imgH}px;` : 'max-width: 100%; max-height: 100%;'
          } transform: rotate(${rotationDeg}deg) scaleX(${flipH ? -1 : 1}) scaleY(${flipV ? -1 : 1});`}
        />
      </div>
    </div>
  </div>
</div>
