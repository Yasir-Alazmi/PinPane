<script lang="ts">
  import type { Snippet } from 'svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { isTauriRuntime } from '../ipc';
  import type { UiStrings } from '../i18n';
  import type { OpenTab, OverlayState, WindowStateInfo } from '../types';
  import FileBadge from './FileBadge.svelte';
  import Icon from './Icon.svelte';
  import WindowButtons from './WindowButtons.svelte';

  interface Props {
    tabs: OpenTab[];
    activeTabId: string | null;
    homeShown: boolean;
    onHome: () => void;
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
    onOpenFile: () => void;
    onTogglePin: () => void;
    onSearch: () => void;
    /** What the settings button opens. */
    menu: Snippet<[from: HTMLElement, close: () => void]>;
    onOpenUpdates?: () => void;
    updateAvailableVersion?: string | null;
    /** Installed add-ons that have a newer version. */
    packUpdates?: number;
    onMinimize: () => void;
    onToggleMaximize: () => void;
    onToggleFullscreen: () => void;
    onCloseWindow: () => void;
    onMenuOpenChange?: (open: boolean) => void;
  }

  let {
    tabs,
    activeTabId,
    homeShown,
    onHome,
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
    onOpenFile,
    onTogglePin,
    onSearch,
    menu,
    onOpenUpdates,
    updateAvailableVersion = null,
    packUpdates = 0,
    onMinimize,
    onToggleMaximize,
    onToggleFullscreen,
    onCloseWindow,
    onMenuOpenChange,
  }: Props = $props();

  let menuFrom = $state.raw<HTMLElement | null>(null);
  let tabContextMenu = $state<{ tabId: string; index: number; left: number; top: number } | null>(
    null,
  );

  let tabScrollRef = $state<HTMLDivElement | null>(null);

  let dragStartPoint = $state<{ x: number; y: number } | null>(null);

  $effect(() => {
    onMenuOpenChange?.(menuFrom !== null || tabContextMenu !== null);
  });

  function openTabContextMenu(e: MouseEvent, tabId: string, index: number) {
    e.preventDefault();
    e.stopPropagation();
    const vw = typeof window !== 'undefined' ? window.innerWidth : 980;
    const menuW = 176;
    const left = Math.max(6, Math.min(e.clientX, vw - menuW - 6));
    const top = Math.max(46, Math.round(e.clientY));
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
    if (!tabContextMenu) return;
    if (e.target instanceof Element && e.target.closest('[data-titlebar-popover]')) return;
    tabContextMenu = null;
  }

  function handleWindowKeyDown(e: KeyboardEvent) {
    if (e.key !== 'Escape' || !tabContextMenu) return;
    e.stopPropagation();
    tabContextMenu = null;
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
  class={`h-11 w-full shrink-0 flex items-center justify-between gap-1 ps-2 pe-0 border-b select-none transition-all duration-150 ${
    autoHide && !visible
      ? 'opacity-0 -translate-y-full pointer-events-none'
      : 'opacity-100 translate-y-0'
  }`}
  style="background-color: var(--pin-chrome); border-color: var(--pin-border); color: var(--pin-text);"
>
  <!-- Start: Brand Emblem, Connected Tabs, + Open Button & Empty Drag Region -->
  <div class="flex items-center min-w-0 flex-1 h-full gap-1" data-tauri-drag-region>
    <button
      type="button"
      data-no-drag
      onclick={onHome}
      aria-pressed={homeShown}
      aria-label={strings.home.title}
      title={`${strings.home.title} (Ctrl+K)`}
      class={`h-[34px] px-2.5 gap-2 text-[13px] font-semibold shrink-0 ${homeShown ? 'pin-btn-active' : 'pin-btn-ghost'}`}
    >
      <Icon name="grid" size={16} />
      <span class="hidden min-[900px]:inline">{strings.home.title}</span>
    </button>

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
            class={`group flex items-center gap-1 ps-2 pe-1 min-w-28 max-w-44 sm:max-w-52 transition-colors ${
              isActive
                ? 'h-[38px] rounded-t-[8px] -mb-px z-10 border-t border-x'
                : 'h-[34px] mb-[4px] rounded-[7px] hover:bg-[var(--pin-hover)]'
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
              class="flex items-center gap-1.5 min-w-0 flex-1 h-full text-start text-[13px] font-medium cursor-pointer"
            >
              {#if tabEditing}
                <span class="shrink-0" style="color: var(--pin-accent-text);" aria-hidden="true">
                  <Icon name="edit" size={10} />
                </span>
              {/if}
              <span class="hidden sm:inline-flex shrink-0">
                <FileBadge name={tab.meta.title} format={tab.meta.format} />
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
      class="hidden min-[480px]:inline-flex w-[34px] h-[34px] pin-btn-ghost shrink-0"
    >
      <Icon name="plus" size={16} />
    </button>

    <!-- Guaranteed empty drag handle -->
    <div class="flex-1 min-w-[12px] sm:min-w-[28px] h-full" data-tauri-drag-region></div>
  </div>

  <!-- End: search, pin, settings and the window's own buttons -->
  <div class="flex items-center gap-0.5 shrink-0 h-full" data-no-drag>
    <button
      type="button"
      data-frame="search"
      onclick={onSearch}
      aria-label={strings.home.searchHint}
      title={`${strings.home.searchHint} (Ctrl+K)`}
      class="h-[34px] w-[34px] min-[900px]:w-52 min-[900px]:px-3 gap-2 text-[13px] pin-btn-ghost min-[900px]:border-[var(--pin-border-subtle)] min-[900px]:bg-[var(--pin-control-bg)]"
    >
      <Icon name="search" size={16} />
      <span class="hidden min-[900px]:inline flex-1 truncate text-start">{strings.home.search}</span>
      <span class="hidden min-[900px]:inline shrink-0 mono-data text-[11px]" aria-hidden="true">Ctrl K</span>
    </button>
    <button
      type="button"
      data-frame="pin"
      onclick={onTogglePin}
      aria-pressed={overlay.alwaysOnTop}
      aria-label={strings.alwaysOnTop}
      title={strings.alwaysOnTop}
      class={`w-[34px] h-[34px] ${overlay.alwaysOnTop ? 'pin-btn-active' : 'pin-btn-ghost'}`}
    >
      <Icon name={overlay.alwaysOnTop ? 'pinFilled' : 'pin'} size={16} />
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

    <button
      type="button"
      data-frame="settings"
      onclick={(event) => (menuFrom = menuFrom ? null : event.currentTarget)}
      aria-expanded={menuFrom !== null}
      aria-label={strings.openSettings}
      title={packUpdates > 0 ? strings.packsUpdatesReady(packUpdates) : strings.openSettings}
      class={`relative w-[34px] h-[34px] ${menuFrom ? 'pin-btn-active' : 'pin-btn-ghost'}`}
    >
      <Icon name="settings" size={16} />
      {#if packUpdates > 0}
        <span class="absolute top-1 end-1 w-2 h-2 rounded-full" style="background-color: var(--pin-accent);"></span>
      {/if}
    </button>

    <!-- Subtle hairline before native caption buttons -->
    <span
      class="w-px h-4 mx-1 shrink-0"
      style="background-color: var(--pin-border);"
      aria-hidden="true"
    ></span>

    <WindowButtons {strings} {windowState} {onMinimize} {onToggleMaximize} {onToggleFullscreen} {onCloseWindow} />
  </div>
</header>

{#if menuFrom}{@render menu(menuFrom, () => (menuFrom = null))}{/if}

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
          tabContextMenu = null;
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
          tabContextMenu = null;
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
        tabContextMenu = null;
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
        tabContextMenu = null;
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
        tabContextMenu = null;
        onCloseTabsToRight?.(ctx.tabId);
      }}
      class="w-full px-2.5 py-1.5 rounded-md text-start cursor-pointer hover:bg-[var(--pin-hover)] disabled:opacity-40 disabled:cursor-not-allowed"
      style="color: var(--pin-text);"
    >
      {strings.closeTabsToRight}
    </button>
  </div>
{/if}
