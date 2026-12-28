<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { isTauriRuntime } from '../ipc';
  import type { UiStrings } from '../i18n';
  import type { OpenTab, OverlayState, WindowPreset, WindowStateInfo } from '../types';
  import Icon from './Icon.svelte';

  interface Props {
    tabs: OpenTab[];
    activeTabId: string | null;
    overlay: OverlayState;
    windowState: WindowStateInfo;
    visible: boolean;
    autoHide: boolean;
    isRtl: boolean;
    strings: UiStrings;
    onSelectTab: (id: string) => void;
    onCloseTab: (id: string) => void;
    onCloseOtherTabs?: (id: string) => void;
    onCloseTabsToRight?: (id: string) => void;
    onToggleEditMode?: (id: string) => void;
    canEditTab?: (id: string) => boolean;
    onOpenInSplitView?: (id: string) => void;
    isTabEditing?: (id: string) => boolean;
    isTabDirty?: (id: string) => boolean;
    splitEnabled?: boolean;
    onToggleSplitView?: () => void;
    onOpenFile: () => void;
    onTogglePin: () => void;
    onToggleNoActivate: () => void;
    onToggleGhost: () => void;
    onOpacityChange: (value: number) => void;
    onToggleLanguage: () => void;
    onOpenSettings: () => void;
    onOpenPacks?: () => void;
    onOpenUpdates?: () => void;
    updateAvailableVersion?: string | null;
    /** Installed add-ons that have a newer version. */
    packUpdates?: number;
    onApplyPreset: (preset: WindowPreset) => void;
    onMinimize: () => void;
    onToggleMaximize: () => void;
    onToggleFullscreen: () => void;
    onCloseWindow: () => void;
    onMenuOpenChange?: (open: boolean) => void;
  }

  let {
    tabs,
    activeTabId,
    overlay,
    windowState,
    visible,
    autoHide,
    isRtl,
    strings,
    onSelectTab,
    onCloseTab,
    onCloseOtherTabs,
    onCloseTabsToRight,
    onToggleEditMode,
    canEditTab,
    onOpenInSplitView,
    isTabEditing,
    isTabDirty,
    splitEnabled = false,
    onToggleSplitView,
    onOpenFile,
    onTogglePin,
    onToggleNoActivate,
    onToggleGhost,
    onOpacityChange,
    onToggleLanguage,
    onOpenSettings,
    onOpenPacks,
    onOpenUpdates,
    updateAvailableVersion = null,
    packUpdates = 0,
    onApplyPreset,
    onMinimize,
    onToggleMaximize,
    onToggleFullscreen,
    onCloseWindow,
    onMenuOpenChange,
  }: Props = $props();

  const packsLabel = $derived(
    packUpdates > 0
      ? `${strings.packsMenuTitle}: ${strings.packsUpdatesReady(packUpdates)}`
      : strings.packsMenuTitle,
  );

  const PRESET_ORDER: WindowPreset[] = [
    'compact',
    'sideRight',
    'sideLeft',
    'standard',
    'maximized',
    'fullscreen',
  ];

  const OPACITY_CHIPS = [100, 85, 65, 40];

  let presetOpen = $state(false);
  let overlayMenuOpen = $state(false);
  let moreOpen = $state(false);
  let tabContextMenu = $state<{ tabId: string; index: number; left: number; top: number } | null>(
    null,
  );

  let presetBtnRef = $state<HTMLButtonElement | null>(null);
  let overlayBtnRef = $state<HTMLButtonElement | null>(null);
  let moreBtnRef = $state<HTMLButtonElement | null>(null);
  let tabScrollRef = $state<HTMLDivElement | null>(null);

  let presetMenuPos = $state({ top: 42, left: 8 });
  let overlayMenuPos = $state({ top: 42, left: 8 });
  let moreMenuPos = $state({ top: 42, left: 8 });

  let dragStartPoint = $state<{ x: number; y: number } | null>(null);

  let opacityPct = $derived(Math.round(overlay.opacity * 100));

  $effect(() => {
    onMenuOpenChange?.(presetOpen || overlayMenuOpen || moreOpen || tabContextMenu !== null);
  });

  function formatBadge(format: string): string {
    return format.slice(0, 3).toUpperCase();
  }

  function computeAnchoredPos(trigger: HTMLButtonElement | null, menuWidth: number) {
    if (!trigger) return { top: 42, left: 8 };
    const rect = trigger.getBoundingClientRect();
    const vw = typeof window !== 'undefined' ? window.innerWidth : 980;
    const rawLeft = isRtl ? rect.left : rect.right - menuWidth;
    const clampedLeft = Math.max(6, Math.min(rawLeft, vw - menuWidth - 6));
    return {
      top: Math.round(rect.bottom + 4),
      left: Math.round(clampedLeft),
    };
  }

  function closeMenus() {
    presetOpen = false;
    overlayMenuOpen = false;
    moreOpen = false;
    tabContextMenu = null;
  }

  function toggleOverlayMenu() {
    presetOpen = false;
    moreOpen = false;
    tabContextMenu = null;
    if (!overlayMenuOpen) {
      overlayMenuPos = computeAnchoredPos(overlayBtnRef, 256);
      overlayMenuOpen = true;
    } else {
      overlayMenuOpen = false;
    }
  }

  function togglePresetMenu() {
    overlayMenuOpen = false;
    moreOpen = false;
    tabContextMenu = null;
    if (!presetOpen) {
      presetMenuPos = computeAnchoredPos(presetBtnRef, 232);
      presetOpen = true;
    } else {
      presetOpen = false;
    }
  }

  function toggleMoreMenu() {
    presetOpen = false;
    overlayMenuOpen = false;
    tabContextMenu = null;
    if (!moreOpen) {
      moreMenuPos = computeAnchoredPos(moreBtnRef, 210);
      moreOpen = true;
    } else {
      moreOpen = false;
    }
  }

  function openTabContextMenu(e: MouseEvent, tabId: string, index: number) {
    e.preventDefault();
    e.stopPropagation();
    presetOpen = false;
    overlayMenuOpen = false;
    moreOpen = false;
    const vw = typeof window !== 'undefined' ? window.innerWidth : 980;
    const menuW = 176;
    const left = Math.max(6, Math.min(e.clientX, vw - menuW - 6));
    const top = Math.max(40, Math.round(e.clientY));
    tabContextMenu = { tabId, index, left, top };
  }

  function handleTabsWheel(e: WheelEvent) {
    const el = tabScrollRef;
    if (!el) return;
    if (el.scrollWidth > el.clientWidth && Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
      e.preventDefault();
      el.scrollLeft += e.deltaY;
    }
  }

  function stepOpacity(deltaPct: number) {
    const next = Math.min(100, Math.max(20, opacityPct + deltaPct)) / 100;
    onOpacityChange(next);
  }

  function isInteractiveTarget(target: EventTarget | null): boolean {
    if (!(target instanceof Element)) return false;
    return Boolean(target.closest('button, input, select, label, a, [data-no-drag]'));
  }

  function handleHeaderMouseDown(e: MouseEvent) {
    if (e.button !== 0 || isInteractiveTarget(e.target)) return;
    if (e.detail >= 2) {
      e.preventDefault();
      dragStartPoint = null;
      onToggleMaximize();
      return;
    }
    dragStartPoint = { x: e.clientX, y: e.clientY };
  }

  function handleHeaderMouseMove(e: MouseEvent) {
    if (!dragStartPoint) return;
    if ((e.buttons & 1) === 0) {
      dragStartPoint = null;
      return;
    }
    const dx = Math.abs(e.clientX - dragStartPoint.x);
    const dy = Math.abs(e.clientY - dragStartPoint.y);
    if (dx >= 4 || dy >= 4) {
      dragStartPoint = null;
      if (isTauriRuntime()) {
        void getCurrentWindow().startDragging().catch(() => undefined);
      }
    }
  }

  function handleHeaderMouseUp() {
    dragStartPoint = null;
  }

  function handleHeaderDblClick(e: MouseEvent) {
    if (isInteractiveTarget(e.target)) return;
    e.preventDefault();
    onToggleMaximize();
  }

  function handleWindowPointerDown(e: PointerEvent) {
    if (!presetOpen && !overlayMenuOpen && !moreOpen && !tabContextMenu) return;
    const target = e.target;
    if (target instanceof Element && target.closest('[data-titlebar-popover]')) {
      return;
    }
    if (
      target instanceof Element &&
      (target.closest('[data-preset-trigger]') ||
        target.closest('[data-overlay-trigger]') ||
        target.closest('[data-more-trigger]'))
    ) {
      return;
    }
    closeMenus();
  }

  function handleWindowKeyDown(e: KeyboardEvent) {
    if (e.key === 'Escape' && (presetOpen || overlayMenuOpen || moreOpen || tabContextMenu)) {
      e.stopPropagation();
      closeMenus();
    }
  }
</script>

<svelte:window onpointerdown={handleWindowPointerDown} onkeydown={handleWindowKeyDown} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<header
  dir={isRtl ? 'rtl' : 'ltr'}
  data-tauri-drag-region
  onmousedown={handleHeaderMouseDown}
  onmousemove={handleHeaderMouseMove}
  onmouseup={handleHeaderMouseUp}
  ondblclick={handleHeaderDblClick}
  class={`h-[38px] w-full shrink-0 flex items-center justify-between gap-1 ps-2 pe-0 border-b select-none transition-all duration-150 ${
    autoHide && !visible
      ? 'opacity-0 -translate-y-full pointer-events-none'
      : 'opacity-100 translate-y-0'
  }`}
  style="background-color: var(--pin-chrome); border-color: var(--pin-border); color: var(--pin-text);"
>
  <!-- Start: Brand Emblem, Connected Tabs, + Open Button & Empty Drag Region -->
  <div class="flex items-center min-w-0 flex-1 h-full gap-1" data-tauri-drag-region>
    <span
      class="inline-flex items-center justify-center w-6 h-6 rounded-md shrink-0"
      style="color: var(--pin-accent-text);"
      aria-hidden="true"
      data-tauri-drag-region
    >
      <Icon name="pinpane" size={15} />
    </span>

    {#if tabs.length > 0}
      <div
        bind:this={tabScrollRef}
        onwheel={handleTabsWheel}
        class="flex items-end h-full pt-[5px] gap-0.5 min-w-0 max-w-full overflow-x-auto no-scrollbar"
        role="tablist"
        aria-label="Open documents"
        data-tauri-drag-region
      >
        {#each tabs as tab, idx (tab.meta.id)}
          {@const isActive = tab.meta.id === activeTabId}
          {@const tabEditing = isTabEditing?.(tab.meta.id) ?? false}
          {@const tabDirty = isTabDirty?.(tab.meta.id) ?? false}
          {@const unhydrated = tab.hydrated === false}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            role="presentation"
            data-no-drag
            oncontextmenu={(e) => openTabContextMenu(e, tab.meta.id, idx)}
            onmousedown={(e) => {
              if (e.button === 1) e.preventDefault();
            }}
            onauxclick={(e) => {
              if (e.button === 1) {
                e.preventDefault();
                onCloseTab(tab.meta.id);
              }
            }}
            class={`group flex items-center gap-1 ps-2 pe-1 max-w-44 sm:max-w-52 shrink-0 transition-colors ${
              isActive
                ? 'h-[33px] rounded-t-[7px] -mb-px z-10 border-t border-x'
                : 'h-[30px] mb-[3px] rounded-[6px] hover:bg-[var(--pin-hover)]'
            } ${unhydrated ? 'opacity-75' : ''}`}
            style={isActive
              ? 'background-color: var(--pin-canvas); border-color: var(--pin-border); box-shadow: inset 0 2px 0 var(--pin-accent); color: var(--pin-text);'
              : 'background-color: transparent; color: var(--pin-text-muted);'}
          >
            <button
              type="button"
              role="tab"
              aria-selected={isActive}
              onclick={() => onSelectTab(tab.meta.id)}
              title={tabDirty ? `${tab.meta.title} • ${strings.unsavedChanges}` : tab.meta.title}
              aria-label={tabDirty ? `${tab.meta.title} — ${strings.unsavedChanges}` : tab.meta.title}
              class="flex items-center gap-1.5 min-w-0 flex-1 h-full text-start text-xs font-medium cursor-pointer"
            >
              {#if tabEditing}
                <span class="shrink-0" style="color: var(--pin-accent-text);" aria-hidden="true">
                  <Icon name="edit" size={10} />
                </span>
              {/if}
              <span
                class="hidden sm:inline-block text-[9.5px] leading-none px-1 py-0.5 rounded font-semibold mono-data shrink-0"
                style={isActive || tabEditing
                  ? 'background-color: var(--pin-accent-soft); color: var(--pin-accent-text);'
                  : 'background-color: var(--pin-control-bg); color: var(--pin-text-subtle);'}
              >
                {formatBadge(tab.meta.format)}
              </span>
              <span class="truncate">{tab.meta.title}</span>
            </button>
            <button
              type="button"
              onclick={(e) => {
                e.stopPropagation();
                onCloseTab(tab.meta.id);
              }}
              aria-label={`${strings.closeTab}: ${tab.meta.title}`}
              title={`${strings.closeTab} (Ctrl+W)`}
              class="w-5 h-5 rounded-[5px] inline-flex items-center justify-center opacity-75 group-hover:opacity-100 hover:bg-[var(--pin-hover)] cursor-pointer shrink-0 transition-opacity"
              style="color: var(--pin-text-subtle);"
            >
              {#if tabDirty}
                <span
                  class="w-2 h-2 rounded-full inline-block group-hover:hidden group-focus-within:hidden"
                  style="background-color: var(--pin-amber);"
                  aria-hidden="true"
                ></span>
                <span class="hidden group-hover:inline-flex group-focus-within:inline-flex">
                  <Icon name="close" size={11} />
                </span>
              {:else}
                <Icon name="close" size={11} />
              {/if}
            </button>
          </div>
        {/each}
      </div>
    {/if}

    <!-- Open Document (+) button immediately after tabs -->
    <button
      type="button"
      onclick={onOpenFile}
      aria-label={strings.openFile}
      title={`${strings.openFile} (Ctrl+O)`}
      class="w-7 h-7 pin-btn-ghost shrink-0"
    >
      <Icon name="plus" size={14} />
    </button>

    <!-- Guaranteed empty drag handle -->
    <div class="flex-1 min-w-[28px] h-full" data-tauri-drag-region></div>
  </div>

  <!-- End: Overlay Quick Controls, Presets, Language, Settings & Native Flush Caption Cluster -->
  <div class="flex items-center gap-0.5 shrink-0 h-full" data-no-drag>
    <!-- Always-on-Top Pin toggle (always visible) -->
    <button
      type="button"
      onclick={onTogglePin}
      aria-pressed={overlay.alwaysOnTop}
      aria-label={strings.alwaysOnTop}
      title={strings.alwaysOnTop}
      class={`h-7 px-1.5 min-[900px]:px-2 gap-1 text-xs font-medium ${
        overlay.alwaysOnTop ? 'pin-btn-active' : 'pin-btn-ghost'
      }`}
    >
      <Icon name={overlay.alwaysOnTop ? 'pinFilled' : 'pin'} size={13} />
      <span class="hidden min-[900px]:inline">{overlay.alwaysOnTop ? strings.pinned : strings.pin}</span>
    </button>

    <!-- Ghost Click-Through toggle (shown >= 520px) -->
    <button
      type="button"
      onclick={onToggleGhost}
      aria-pressed={overlay.ghostMode}
      aria-label={strings.ghostMode}
      title={strings.ghostMode}
      class={`hidden min-[520px]:inline-flex h-7 px-1.5 min-[900px]:px-2 gap-1 text-xs font-medium rounded-md border cursor-pointer transition-colors items-center justify-center ${
        overlay.ghostMode ? '' : 'pin-btn-ghost'
      }`}
      style={overlay.ghostMode
        ? 'background-color: var(--pin-amber-soft); border-color: var(--pin-amber-border); color: var(--pin-amber);'
        : ''}
    >
      <Icon name="ghost" size={13} />
      <span class="hidden min-[900px]:inline">{strings.ghost}</span>
    </button>

    <!-- No-Activate Focus Lock (shown >= 1024px) -->
    <button
      type="button"
      onclick={onToggleNoActivate}
      aria-pressed={overlay.noActivate}
      aria-label={strings.noActivate}
      title={strings.noActivateHint}
      class={`hidden lg:inline-flex w-7 h-7 ${overlay.noActivate ? 'pin-btn-active' : 'pin-btn-ghost'}`}
    >
      <Icon name="focusLock" size={14} />
    </button>

    <!-- Compact Overlay & Opacity Popover Trigger -->
    <button
      bind:this={overlayBtnRef}
      type="button"
      data-overlay-trigger
      onclick={toggleOverlayMenu}
      aria-expanded={overlayMenuOpen}
      aria-label={strings.overlayPopoverTitle}
      title={`${strings.overlayPopoverTitle} (${opacityPct}%)`}
      class={`relative h-7 px-1.5 gap-1 text-[11px] mono-data font-medium ${
        overlayMenuOpen || opacityPct < 100 ? 'pin-btn-active' : 'pin-btn-ghost'
      }`}
    >
      <Icon name="opacity" size={13} />
      <span>{opacityPct}%</span>
      {#if overlay.noActivate}
        <span
          class="lg:hidden absolute top-1 end-1 w-1.5 h-1.5 rounded-full"
          style="background-color: var(--pin-accent);"
          aria-hidden="true"
        ></span>
      {/if}
    </button>

    {#if onToggleSplitView}
      <!-- Split-Screen Dual-Document View toggle -->
      <button
        type="button"
        onclick={onToggleSplitView}
        aria-pressed={splitEnabled}
        aria-label={strings.splitViewToggle}
        title={strings.splitViewTooltip}
        class={`hidden min-[460px]:inline-flex w-7 h-7 ${splitEnabled ? 'pin-btn-active' : 'pin-btn-ghost'}`}
      >
        <Icon name="splitPane" size={14} />
      </button>
    {/if}

    <!-- Window Size Presets dropdown trigger -->
    <button
      bind:this={presetBtnRef}
      type="button"
      data-preset-trigger
      onclick={togglePresetMenu}
      aria-expanded={presetOpen}
      aria-label={strings.windowPresets}
      title={strings.windowPresets}
      class={`h-7 px-1.5 gap-0.5 ${presetOpen ? 'pin-btn-active' : 'pin-btn-ghost'}`}
    >
      <Icon name="windowLayout" size={14} />
      <Icon name="chevronDown" size={11} class="hidden sm:inline" />
    </button>

    <!-- Direct Language Switch (>= 720px) -->
    <button
      type="button"
      onclick={onToggleLanguage}
      aria-label={strings.languageSwitch}
      title={strings.languageSwitch}
      class="hidden min-[720px]:inline-flex h-7 px-1.5 gap-1 text-[11px] font-semibold pin-btn-ghost"
    >
      <Icon name="language" size={13} />
      <span>{strings.languageSwitchShort}</span>
    </button>

    <!-- Overflow menu trigger for compact windows (< 720px) -->
    <button
      bind:this={moreBtnRef}
      type="button"
      data-more-trigger
      onclick={toggleMoreMenu}
      aria-expanded={moreOpen}
      aria-label={strings.moreActions}
      title={strings.moreActions}
      class={`min-[720px]:hidden w-7 h-7 ${moreOpen ? 'pin-btn-active' : 'pin-btn-ghost'}`}
    >
      <Icon name="more" size={14} />
    </button>

    <!-- Update Available Pill -->
    {#if updateAvailableVersion && onOpenUpdates}
      <button
        type="button"
        onclick={onOpenUpdates}
        aria-label={strings.updateBannerReady(updateAvailableVersion)}
        title={strings.updateBannerReady(updateAvailableVersion)}
        class="h-7 px-2 rounded-md inline-flex items-center gap-1 text-[11px] font-semibold cursor-pointer border transition-colors"
        style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);"
      >
        <Icon name="download" size={12} />
        <span class="hidden sm:inline mono-data">v{updateAvailableVersion}</span>
      </button>
    {/if}

    <!-- Settings trigger -->
    <button
      type="button"
      onclick={onOpenSettings}
      aria-label={strings.openSettings}
      title={`${strings.openSettings} (Ctrl+,)`}
      class="w-7 h-7 pin-btn-ghost"
    >
      <Icon name="settings" size={14} />
    </button>

    {#if onOpenPacks}
      <!-- Packs & Add-ons trigger -->
      <button
        type="button"
        onclick={onOpenPacks}
        aria-label={packsLabel}
        title={packsLabel}
        class="relative hidden min-[520px]:inline-flex w-7 h-7 pin-btn-ghost"
      >
        <Icon name="packs" size={14} />
        {#if packUpdates > 0}
          <span
            class="absolute top-0.5 end-0.5 w-2 h-2 rounded-full"
            style="background-color: var(--pin-accent);"
          ></span>
        {/if}
      </button>
    {/if}

    <!-- Subtle hairline before native caption buttons -->
    <span
      class="w-px h-4 mx-1 shrink-0"
      style="background-color: var(--pin-border);"
      aria-hidden="true"
    ></span>

    <!-- Native Flush Caption Cluster (zero rounding, 3 buttons by default + Exit Fullscreen only in fullscreen) -->
    <div class="flex items-center h-full shrink-0" role="group" aria-label={strings.windowControlsLabel}>
      {#if windowState.isFullscreen}
        <button
          type="button"
          onclick={onToggleFullscreen}
          aria-label={strings.exitFullscreen}
          title={strings.exitFullscreen}
          class="h-full w-[42px] max-[480px]:w-[34px] rounded-none inline-flex items-center justify-center cursor-pointer transition-colors hover:bg-[var(--pin-hover)]"
          style="color: var(--pin-accent-text);"
        >
          <Icon name="exitFullscreen" size={13} strokeWidth={1.35} />
        </button>
      {/if}

      <button
        type="button"
        onclick={onMinimize}
        aria-label={strings.minimize}
        title={strings.minimize}
        class="h-full w-[42px] max-[480px]:w-[34px] rounded-none inline-flex items-center justify-center cursor-pointer transition-colors hover:bg-[var(--pin-hover)] hover:text-[var(--pin-text)]"
        style="color: var(--pin-text-muted);"
      >
        <Icon name="minimize" size={13} strokeWidth={1.35} />
      </button>

      <button
        type="button"
        onclick={onToggleMaximize}
        aria-label={windowState.isMaximized ? strings.restore : strings.maximize}
        title={windowState.isMaximized ? strings.restore : strings.maximize}
        class="h-full w-[42px] max-[480px]:w-[34px] rounded-none inline-flex items-center justify-center cursor-pointer transition-colors hover:bg-[var(--pin-hover)] hover:text-[var(--pin-text)]"
        style="color: var(--pin-text-muted);"
      >
        <Icon name={windowState.isMaximized ? 'restore' : 'maximize'} size={12} strokeWidth={1.35} />
      </button>

      <button
        type="button"
        onclick={onCloseWindow}
        aria-label={strings.close}
        title={strings.close}
        class="h-full w-[42px] max-[480px]:w-[34px] rounded-none inline-flex items-center justify-center cursor-pointer transition-colors hover:bg-[#e81123] hover:text-white"
        style="color: var(--pin-text-muted);"
      >
        <Icon name="close" size={13} strokeWidth={1.35} />
      </button>
    </div>
  </div>
</header>

<!-- Overlay & Opacity Popover (256px) -->
{#if overlayMenuOpen}
  <div
    data-titlebar-popover
    dir={isRtl ? 'rtl' : 'ltr'}
    class="fixed z-50 w-64 p-3 text-xs flex flex-col gap-3 pin-popover"
    style={`top: ${overlayMenuPos.top}px; left: ${overlayMenuPos.left}px;`}
  >
    <div class="flex flex-col gap-2">
      <div class="flex items-center justify-between">
        <span class="font-semibold text-[11px]" style="color: var(--pin-text);">{strings.opacity}</span>
        <span class="mono-data text-[11px] font-semibold" style="color: var(--pin-accent-text);">
          {opacityPct}%
        </span>
      </div>

      <div class="flex items-center gap-2">
        <button
          type="button"
          aria-label={strings.zoomOut}
          onclick={() => stepOpacity(-5)}
          class="w-6 h-6 pin-btn-surface shrink-0"
        >
          <Icon name="minus" size={12} />
        </button>
        <input
          type="range"
          min="20"
          max="100"
          step="1"
          value={opacityPct}
          aria-label={strings.opacity}
          oninput={(e) => onOpacityChange(Number((e.currentTarget as HTMLInputElement).value) / 100)}
          class="flex-1 pin-slider"
        />
        <button
          type="button"
          aria-label={strings.zoomIn}
          onclick={() => stepOpacity(5)}
          class="w-6 h-6 pin-btn-surface shrink-0"
        >
          <Icon name="plus" size={12} />
        </button>
      </div>

      <div class="grid grid-cols-4 gap-1">
        {#each OPACITY_CHIPS as chip}
          <button
            type="button"
            onclick={() => onOpacityChange(chip / 100)}
            class={`h-6 rounded text-[11px] mono-data font-medium cursor-pointer border transition-colors ${
              opacityPct === chip ? '' : 'pin-btn-ghost'
            }`}
            style={opacityPct === chip
              ? 'background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);'
              : 'border-color: var(--pin-border-subtle);'}
          >
            {chip}%
          </button>
        {/each}
      </div>
    </div>

    <div class="h-px" style="background-color: var(--pin-border-subtle);"></div>

    <div class="flex flex-col gap-2">
      <div class="flex items-center justify-between gap-2">
        <span class="flex items-center gap-2 text-xs" style="color: var(--pin-text);">
          <Icon name="pin" size={13} />
          <span>{strings.alwaysOnTopShort}</span>
        </span>
        <button
          type="button"
          role="switch"
          aria-checked={overlay.alwaysOnTop}
          aria-label={strings.alwaysOnTopShort}
          onclick={onTogglePin}
          class="pin-switch"
        >
          <span class="pin-switch-thumb"></span>
        </button>
      </div>

      <div class="flex items-center justify-between gap-2">
        <span class="flex items-center gap-2 text-xs" style="color: var(--pin-text);">
          <Icon name="focusLock" size={13} />
          <span>{strings.noActivate}</span>
        </span>
        <button
          type="button"
          role="switch"
          aria-checked={overlay.noActivate}
          aria-label={strings.noActivate}
          onclick={onToggleNoActivate}
          class="pin-switch"
        >
          <span class="pin-switch-thumb"></span>
        </button>
      </div>

      <div class="flex items-center justify-between gap-2">
        <span class="flex items-center gap-2 text-xs" style="color: var(--pin-text);">
          <Icon name="ghost" size={13} />
          <span>{strings.ghost}</span>
        </span>
        <button
          type="button"
          role="switch"
          aria-checked={overlay.ghostMode}
          aria-label={strings.ghost}
          onclick={onToggleGhost}
          class="pin-switch"
        >
          <span class="pin-switch-thumb"></span>
        </button>
      </div>
    </div>
  </div>
{/if}

<!-- Window Presets Popover -->
{#if presetOpen}
  <div
    data-titlebar-popover
    dir={isRtl ? 'rtl' : 'ltr'}
    class="fixed z-50 w-58 p-1.5 text-xs pin-popover"
    style={`top: ${presetMenuPos.top}px; left: ${presetMenuPos.left}px;`}
  >
    <div
      class="px-2 py-1 text-[10.5px] font-semibold border-b mb-1"
      style="color: var(--pin-text-subtle); border-color: var(--pin-border-subtle);"
    >
      {strings.windowPresets}
    </div>
    <div class="flex flex-col gap-0.5">
      {#each PRESET_ORDER as preset}
        {@const active = windowState.activePreset === preset}
        {@const info = strings.presets[preset]}
        <button
          type="button"
          onclick={() => {
            closeMenus();
            onApplyPreset(preset);
          }}
          class="w-full px-2 py-1.5 rounded-md flex items-center justify-between gap-2 text-start cursor-pointer transition-colors hover:bg-[var(--pin-hover)]"
          style={active
            ? 'background-color: var(--pin-accent-soft); color: var(--pin-accent-text);'
            : 'color: var(--pin-text);'}
        >
          <span class="flex items-center gap-2 min-w-0">
            <!-- Mini layout glyph -->
            <svg width="16" height="12" viewBox="0 0 16 12" fill="none" class="shrink-0 opacity-85" aria-hidden="true">
              <rect x="0.75" y="0.75" width="14.5" height="10.5" rx="1.5" stroke="currentColor" stroke-width="1" opacity="0.45" />
              {#if preset === 'compact'}
                <rect x="8.5" y="2" width="5.5" height="7" rx="1" fill="currentColor" />
              {:else if preset === 'sideRight'}
                <rect x="8" y="1.5" width="6.5" height="9" rx="0.8" fill="currentColor" />
              {:else if preset === 'sideLeft'}
                <rect x="1.5" y="1.5" width="6.5" height="9" rx="0.8" fill="currentColor" />
              {:else if preset === 'standard'}
                <rect x="3" y="2.2" width="10" height="7.6" rx="1" fill="currentColor" />
              {:else if preset === 'maximized'}
                <rect x="1.5" y="1.5" width="13" height="9" rx="0.8" fill="currentColor" />
              {:else}
                <rect x="0.5" y="0.5" width="15" height="11" rx="1.2" fill="currentColor" />
              {/if}
            </svg>
            <span class="font-medium truncate">{info.label}</span>
          </span>
          <span class="flex items-center gap-1 shrink-0 mono-data text-[10px]" style="color: var(--pin-text-subtle);">
            <span>{info.hint}</span>
            {#if active}
              <Icon name="check" size={12} />
            {/if}
          </span>
        </button>
      {/each}
    </div>
  </div>
{/if}

<!-- Compact Overflow Menu (< 720px) -->
{#if moreOpen}
  <div
    data-titlebar-popover
    dir={isRtl ? 'rtl' : 'ltr'}
    class="fixed z-50 w-52 p-1.5 text-xs flex flex-col gap-1 pin-popover"
    style={`top: ${moreMenuPos.top}px; left: ${moreMenuPos.left}px;`}
  >
    <button
      type="button"
      onclick={() => {
        onToggleGhost();
        closeMenus();
      }}
      aria-pressed={overlay.ghostMode}
      class="min-[520px]:hidden w-full px-2 py-1.5 rounded-md flex items-center justify-between gap-2 cursor-pointer hover:bg-[var(--pin-hover)]"
      style={overlay.ghostMode ? 'color: var(--pin-amber);' : 'color: var(--pin-text);'}
    >
      <span class="inline-flex items-center gap-2">
        <Icon name="ghost" size={13} />
        <span>{strings.ghost}</span>
      </span>
      <span class="mono-data text-[10px]">{overlay.ghostMode ? 'ON' : 'OFF'}</span>
    </button>

    <button
      type="button"
      onclick={() => {
        onToggleLanguage();
        closeMenus();
      }}
      class="w-full px-2 py-1.5 rounded-md flex items-center justify-between gap-2 cursor-pointer hover:bg-[var(--pin-hover)]"
      style="color: var(--pin-text);"
    >
      <span class="inline-flex items-center gap-2">
        <Icon name="language" size={13} />
        <span>{strings.languageSwitch}</span>
      </span>
      <span class="mono-data text-[10px]" style="color: var(--pin-text-subtle);">{strings.languageChip}</span>
    </button>

    {#if onOpenPacks}
      <button
        type="button"
        onclick={() => {
          closeMenus();
          onOpenPacks();
        }}
        class="min-[520px]:hidden w-full px-2 py-1.5 rounded-md flex items-center justify-between gap-2 cursor-pointer hover:bg-[var(--pin-hover)]"
        style="color: var(--pin-text);"
      >
        <span class="inline-flex items-center gap-2">
          <Icon name="packs" size={13} />
          <span>{packsLabel}</span>
        </span>
      </button>
    {/if}
  </div>
{/if}

<!-- Tab Right-Click Context Menu -->
{#if tabContextMenu}
  {@const ctx = tabContextMenu}
  {@const showEditItem = Boolean(onToggleEditMode) && (canEditTab?.(ctx.tabId) ?? true)}
  <div
    data-titlebar-popover
    role="menu"
    dir={isRtl ? 'rtl' : 'ltr'}
    class="fixed z-50 w-52 p-1 text-xs flex flex-col gap-0.5 pin-popover"
    style={`top: ${ctx.top}px; left: ${ctx.left}px;`}
  >
    {#if showEditItem}
      {@const ctxEditing = isTabEditing?.(ctx.tabId) ?? false}
      <button
        type="button"
        role="menuitem"
        onclick={() => {
          closeMenus();
          onToggleEditMode?.(ctx.tabId);
        }}
        class="w-full px-2.5 py-1.5 rounded-md text-start cursor-pointer hover:bg-[var(--pin-hover)] flex items-center gap-2 font-medium"
        style="color: var(--pin-accent-text);"
      >
        <Icon name={ctxEditing ? 'lock' : 'edit'} size={12} />
        <span class="truncate">{ctxEditing ? strings.returnToReadMode : strings.switchToEditMode}</span>
      </button>
    {/if}
    {#if onOpenInSplitView}
      <button
        type="button"
        role="menuitem"
        onclick={() => {
          closeMenus();
          onOpenInSplitView(ctx.tabId);
        }}
        class="w-full px-2.5 py-1.5 rounded-md text-start cursor-pointer hover:bg-[var(--pin-hover)] flex items-center gap-2 font-medium"
        style="color: var(--pin-text);"
      >
        <Icon name="splitPane" size={12} />
        <span class="truncate">{strings.openInSplitView}</span>
      </button>
    {/if}
    {#if showEditItem || onOpenInSplitView}
      <div class="my-0.5 h-px" style="background-color: var(--pin-border-subtle);"></div>
    {/if}
    <button
      type="button"
      role="menuitem"
      onclick={() => {
        closeMenus();
        onCloseTab(ctx.tabId);
      }}
      class="w-full px-2.5 py-1.5 rounded-md text-start cursor-pointer hover:bg-[var(--pin-hover)]"
      style="color: var(--pin-text);"
    >
      {strings.closeTab}
    </button>
    <button
      type="button"
      role="menuitem"
      disabled={tabs.length <= 1}
      onclick={() => {
        closeMenus();
        onCloseOtherTabs?.(ctx.tabId);
      }}
      class="w-full px-2.5 py-1.5 rounded-md text-start cursor-pointer hover:bg-[var(--pin-hover)] disabled:opacity-40 disabled:cursor-not-allowed"
      style="color: var(--pin-text);"
    >
      {strings.closeOtherTabs}
    </button>
    <button
      type="button"
      role="menuitem"
      disabled={ctx.index >= tabs.length - 1}
      onclick={() => {
        closeMenus();
        onCloseTabsToRight?.(ctx.tabId);
      }}
      class="w-full px-2.5 py-1.5 rounded-md text-start cursor-pointer hover:bg-[var(--pin-hover)] disabled:opacity-40 disabled:cursor-not-allowed"
      style="color: var(--pin-text);"
    >
      {strings.closeTabsToRight}
    </button>
  </div>
{/if}
