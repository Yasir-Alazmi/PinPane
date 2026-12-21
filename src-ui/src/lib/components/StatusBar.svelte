<script lang="ts">
  import type { UiStrings } from '../i18n';
  import type {
    ImageTelemetry,
    MarkdownTelemetry,
    OpenTab,
    OverlayState,
    SheetTelemetry,
    WindowPreset,
    WindowStateInfo,
  } from '../types';
  import Icon from './Icon.svelte';

  interface Props {
    activeTab: OpenTab | null;
    overlay: OverlayState;
    windowState: WindowStateInfo;
    visible: boolean;
    isRtl: boolean;
    strings: UiStrings;
    editMode?: boolean;
    editDirty?: boolean;
    sheetTelemetry: SheetTelemetry | null;
    markdownTelemetry: MarkdownTelemetry | null;
    imageTelemetry: ImageTelemetry | null;
    onToggleEditMode?: () => void;
    onToggleNoActivate: () => void;
    onDisableGhost: () => void;
    onResetOpacity: () => void;
    onApplyPreset: (preset: WindowPreset) => void;
    onToggleLanguage: () => void;
  }

  let {
    activeTab,
    overlay,
    windowState,
    visible,
    isRtl,
    strings,
    editMode = false,
    editDirty = false,
    sheetTelemetry,
    markdownTelemetry,
    imageTelemetry,
    onToggleEditMode,
    onToggleNoActivate,
    onDisableGhost,
    onResetOpacity,
    onApplyPreset,
    onToggleLanguage,
  }: Props = $props();

  const PRESETS: WindowPreset[] = [
    'compact',
    'sideRight',
    'sideLeft',
    'standard',
    'maximized',
    'fullscreen',
  ];

  let presetMenuOpen = $state(false);
  let presetBtnRef = $state<HTMLButtonElement | null>(null);
  let menuPos = $state({ bottom: 28, right: 12, left: 12 });

  function formatBytes(bytes: number): string {
    if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }

  let opacityPct = $derived(Math.round(overlay.opacity * 100));

  let leftTelemetry = $derived.by(() => {
    if (!activeTab) return [strings.readyStatus];
    const fmt = activeTab.meta.format.toUpperCase();
    const sizeText = formatBytes(activeTab.meta.fileSizeBytes);

    if (
      activeTab.meta.format === 'pdf' ||
      activeTab.meta.format === 'docx' ||
      activeTab.meta.format === 'pptx'
    ) {
      const total = Math.max(1, activeTab.meta.pageCount || activeTab.meta.pageDimensions?.length || 1);
      return [
        fmt,
        strings.pageOfTotal(activeTab.currentPage + 1, total),
        `${Math.round(activeTab.zoomPercent)}%`,
        sizeText,
      ];
    }

    if (
      activeTab.meta.format === 'xlsx' ||
      activeTab.meta.format === 'xls' ||
      activeTab.meta.format === 'ods' ||
      activeTab.meta.format === 'csv'
    ) {
      const parts = [fmt];
      if (sheetTelemetry) {
        if (sheetTelemetry.sheetName) parts.push(sheetTelemetry.sheetName);
        parts.push(strings.gridDims(sheetTelemetry.totalRows, sheetTelemetry.totalCols));
        parts.push(sheetTelemetry.isRtl ? strings.autoRtlShort : strings.autoLtrShort);
        if (sheetTelemetry.selectionSummary) parts.push(sheetTelemetry.selectionSummary);
      } else if (activeTab.activeSheet) {
        parts.push(activeTab.activeSheet);
      }
      parts.push(sizeText);
      return parts;
    }

    if (activeTab.meta.format === 'image') {
      const parts = [fmt];
      if (imageTelemetry && imageTelemetry.naturalWidth > 0) {
        parts.push(`${imageTelemetry.naturalWidth}×${imageTelemetry.naturalHeight}`);
        parts.push(
          imageTelemetry.fitMode === 'fit'
            ? `${strings.fitImage} (${imageTelemetry.zoomPercent}%)`
            : `${imageTelemetry.zoomPercent}%`,
        );
      }
      parts.push(sizeText);
      return parts;
    }

    const parts = [fmt];
    if (markdownTelemetry) {
      parts.push(strings.linesCount(markdownTelemetry.lineCount));
      parts.push(strings.wordsCount(markdownTelemetry.wordCount));
      parts.push(`${markdownTelemetry.fontSize}px`);
    }
    parts.push(sizeText);
    return parts;
  });

  function togglePresetMenu() {
    if (!presetMenuOpen && presetBtnRef) {
      const rect = presetBtnRef.getBoundingClientRect();
      const vw = typeof window !== 'undefined' ? window.innerWidth : 900;
      const menuW = 204;
      const left = Math.max(8, Math.min(rect.left, vw - menuW - 8));
      menuPos = { bottom: 28, left: Math.round(left), right: 8 };
      presetMenuOpen = true;
    } else {
      presetMenuOpen = false;
    }
  }

  function handleWindowPointerDown(e: PointerEvent) {
    if (!presetMenuOpen) return;
    const t = e.target;
    if (t instanceof Element && (t.closest('[data-status-preset-menu]') || t.closest('[data-status-preset-trigger]'))) {
      return;
    }
    presetMenuOpen = false;
  }
</script>

<svelte:window onpointerdown={handleWindowPointerDown} />

{#if visible}
  <footer
    dir={isRtl ? 'rtl' : 'ltr'}
    class="h-6 shrink-0 px-2.5 border-t flex items-center justify-between gap-2 text-[11px] select-none"
    style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle); color: var(--pin-text-subtle);"
  >
    <!-- Start: Contextual Document Telemetry -->
    <div class="flex items-center gap-1.5 min-w-0 truncate mono-data">
      {#if editMode}
        <button
          type="button"
          onclick={() => onToggleEditMode?.()}
          title={strings.editToggleFromStatusHint}
          aria-label={strings.returnToReadMode}
          class="h-[18px] px-1.5 rounded inline-flex items-center gap-1 text-[9.5px] font-semibold shrink-0 cursor-pointer border transition-opacity hover:opacity-85"
          style={editDirty
            ? 'background-color: var(--pin-amber-soft); border-color: var(--pin-amber-border); color: var(--pin-amber);'
            : 'background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);'}
        >
          <Icon name="edit" size={9} />
          <span>{editDirty ? strings.unsavedBadge : strings.editBadge}</span>
        </button>
      {/if}
      {#each leftTelemetry as seg, idx}
        {#if idx > 0}
          <span aria-hidden="true" style="color: var(--pin-text-disabled);">·</span>
        {/if}
        <span class={idx === 0 && activeTab ? 'font-semibold' : ''} style={idx === 0 && activeTab ? 'color: var(--pin-text-muted);' : ''}>
          {seg}
        </span>
      {/each}
    </div>

    <!-- End: Quick Interactive Status Chips -->
    <div class="flex items-center gap-1 shrink-0 mono-data">
      {#if overlay.noActivate && overlay.editFocusOverride}
        <span
          class="h-[18px] px-1.5 rounded inline-flex items-center gap-1 text-[10px] font-medium"
          style="background-color: var(--pin-accent-soft); color: var(--pin-accent-text); border: 1px solid var(--pin-accent-border);"
        >
          <Icon name="edit" size={10} />
          <span class="hidden sm:inline">{strings.focusEditChip}</span>
        </span>
      {/if}
      {#if overlay.ghostMode}
        <button
          type="button"
          onclick={onDisableGhost}
          title={strings.ghostMode}
          class="h-[18px] px-1.5 rounded inline-flex items-center gap-1 text-[10px] font-semibold cursor-pointer"
          style="background-color: var(--pin-amber-soft); color: var(--pin-amber); border: 1px solid var(--pin-amber-border);"
        >
          <Icon name="ghost" size={11} />
          <span>{strings.ghost}</span>
        </button>
      {/if}

      {#if overlay.noActivate}
        <button
          type="button"
          onclick={onToggleNoActivate}
          title={strings.noActivateHint}
          class="h-[18px] px-1.5 rounded inline-flex items-center gap-1 text-[10px] font-medium cursor-pointer"
          style="background-color: var(--pin-accent-soft); color: var(--pin-accent-text); border: 1px solid var(--pin-accent-border);"
        >
          <Icon name="focusLock" size={11} />
          <span class="hidden sm:inline">{strings.noActivate}</span>
        </button>
      {/if}

      {#if opacityPct < 100}
        <button
          type="button"
          onclick={onResetOpacity}
          title={`${strings.opacity}: ${opacityPct}%`}
          class="h-[18px] px-1.5 rounded pin-btn-ghost text-[10px] gap-1"
        >
          <Icon name="opacity" size={11} />
          <span>{opacityPct}%</span>
        </button>
      {/if}

      <button
        bind:this={presetBtnRef}
        type="button"
        data-status-preset-trigger
        onclick={togglePresetMenu}
        title={strings.windowPresets}
        class="hidden min-[440px]:inline-flex h-[18px] px-1.5 rounded pin-btn-ghost text-[10px] gap-1"
      >
        <Icon name="windowLayout" size={11} />
        <span class="truncate max-w-28">{strings.presets[windowState.activePreset].label}</span>
      </button>

      <button
        type="button"
        onclick={onToggleLanguage}
        title={strings.languageSwitch}
        class="h-[18px] px-1.5 rounded pin-btn-ghost text-[10px] font-medium"
      >
        {strings.languageChip}
      </button>
    </div>
  </footer>
{/if}

{#if presetMenuOpen}
  <div
    data-status-preset-menu
    dir={isRtl ? 'rtl' : 'ltr'}
    class="fixed z-50 w-52 p-1 text-xs pin-popover"
    style={`bottom: ${menuPos.bottom}px; left: ${menuPos.left}px;`}
  >
    {#each PRESETS as preset}
      {@const active = windowState.activePreset === preset}
      <button
        type="button"
        onclick={() => {
          presetMenuOpen = false;
          onApplyPreset(preset);
        }}
        class="w-full px-2 py-1.5 rounded-md flex items-center justify-between gap-2 text-start cursor-pointer transition-colors"
        style={active
          ? 'background-color: var(--pin-accent-soft); color: var(--pin-accent-text);'
          : 'color: var(--pin-text);'}
      >
        <span class="truncate font-medium">{strings.presets[preset].label}</span>
        <span class="mono-data text-[10px] shrink-0 flex items-center gap-1" style="color: var(--pin-text-subtle);">
          <span>{strings.presets[preset].hint}</span>
          {#if active}
            <Icon name="check" size={11} />
          {/if}
        </span>
      </button>
    {/each}
  </div>
{/if}
