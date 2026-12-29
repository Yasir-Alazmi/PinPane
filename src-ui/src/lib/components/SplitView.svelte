<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { UiStrings } from '../i18n';
  import type { OpenTab, RecentFileEntry } from '../types';
  import Icon from './Icon.svelte';

  type Pane = 'primary' | 'secondary';

  interface Props {
    tabs: OpenTab[];
    first: OpenTab | null;
    second: OpenTab | null;
    activePane: Pane;
    recentFiles: RecentFileEntry[];
    /** Whether two PDFs are being compared. `null` when these two files cannot be. */
    comparing: boolean | null;
    strings: UiStrings;
    isRtl: boolean;
    pane: Snippet<[OpenTab | null, Pane]>;
    onFocusPane: (pane: Pane) => void;
    onChoose: (pane: Pane, docId: string) => Promise<void>;
    onToggleCompare: () => void;
    onSwap: () => void;
    onClose: () => void;
    onPickFile: () => void;
    onOpenPath: (path: string) => void;
  }

  let {
    tabs,
    first,
    second,
    activePane,
    recentFiles,
    comparing,
    strings,
    isRtl,
    pane,
    onFocusPane,
    onChoose,
    onToggleCompare,
    onSwap,
    onClose,
    onPickFile,
    onOpenPath,
  }: Props = $props();

  const RATIO_KEY = 'pinpane-split-ratio';

  function loadRatio(): number {
    try {
      const raw = Number(localStorage.getItem(RATIO_KEY));
      if (Number.isFinite(raw) && raw >= 0.25 && raw <= 0.75) return raw;
    } catch {
      // Ignore storage error
    }
    return 0.5;
  }

  let ratio = $state(loadRatio());
  let dragging = $state(false);
  let dragFrom = { x: 0, ratio: 0.5 };
  let root = $state<HTMLDivElement | null>(null);

  function keepRatio() {
    try {
      localStorage.setItem(RATIO_KEY, ratio.toFixed(3));
    } catch {
      // Ignore storage error
    }
  }

  function handleDown(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    dragging = true;
    dragFrom = { x: e.clientX, ratio };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function handleMove(e: PointerEvent) {
    if (!dragging || !root) return;
    const moved = (e.clientX - dragFrom.x) * (isRtl ? -1 : 1);
    ratio = Math.max(0.25, Math.min(0.75, dragFrom.ratio + moved / Math.max(200, root.clientWidth)));
  }

  function handleUp(e: PointerEvent) {
    if (!dragging) return;
    dragging = false;
    const divider = e.currentTarget as HTMLElement;
    if (divider.hasPointerCapture(e.pointerId)) divider.releasePointerCapture(e.pointerId);
    keepRatio();
  }

  const shown = (kind: Pane) => (kind === 'primary' ? first : second)?.meta.id ?? '';

  /** A choice that is not taken, such as the file of the other half, must not stay in the list. */
  async function choose(kind: Pane, list: HTMLSelectElement) {
    await onChoose(kind, list.value);
    list.value = shown(kind);
  }
</script>

{#snippet chooser(kind: Pane, label: string)}
  <div class="flex items-center gap-1.5 min-w-0">
    <span
      class="px-1.5 py-0.5 rounded font-semibold shrink-0"
      style={activePane === kind
        ? 'background-color: var(--pin-accent-soft); color: var(--pin-accent-text);'
        : 'background-color: var(--pin-surface); color: var(--pin-text-subtle);'}
    >
      {label}
    </span>
    <select
      aria-label={label}
      value={shown(kind)}
      onchange={(e) => void choose(kind, e.currentTarget)}
      class="min-w-0 max-w-[200px] truncate bg-transparent text-[11px] font-medium outline-none cursor-pointer"
      style="color: var(--pin-text);"
    >
      {#if kind === 'secondary' || !first}
        <option value="" style="background-color: var(--pin-chrome); color: var(--pin-text-subtle);">
          {strings.splitSelectTabPlaceholder}
        </option>
      {/if}
      {#each tabs as t (t.meta.id)}
        <option value={t.meta.id} style="background-color: var(--pin-chrome); color: var(--pin-text);">
          {t.meta.title}
        </option>
      {/each}
    </select>
  </div>
{/snippet}

<div bind:this={root} class="h-full w-full flex overflow-hidden">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    onpointerdown={() => onFocusPane('primary')}
    class="h-full min-w-0 flex flex-col overflow-hidden"
    style={`width: ${(ratio * 100).toFixed(2)}%; ${
      activePane === 'primary' ? 'box-shadow: inset 0 2px 0 var(--pin-accent);' : ''
    }`}
  >
    <div
      class="h-[26px] shrink-0 px-2 border-b flex items-center justify-between gap-2 text-[10.5px] select-none"
      style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle); color: var(--pin-text-muted);"
    >
      {@render chooser('primary', strings.paneOneLabel)}
    </div>
    <div class="flex-1 min-h-0 overflow-hidden">
      {@render pane(first, 'primary')}
    </div>
  </div>

  <!-- Two clicks bring it back to the middle. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    role="separator"
    aria-orientation="vertical"
    aria-valuenow={Math.round(ratio * 100)}
    aria-valuemin={25}
    aria-valuemax={75}
    tabindex="0"
    data-split-divider
    onpointerdown={handleDown}
    onpointermove={handleMove}
    onpointerup={handleUp}
    onpointercancel={handleUp}
    ondblclick={() => {
      ratio = 0.5;
      keepRatio();
    }}
    class="w-[6px] shrink-0 h-full cursor-col-resize flex items-center justify-center transition-colors hover:bg-[var(--pin-accent-soft)]"
    style="background-color: var(--pin-border-subtle);"
  >
    <span
      class="w-[2px] h-8 rounded-full"
      style={dragging ? 'background-color: var(--pin-accent);' : 'background-color: var(--pin-border-strong);'}
    ></span>
  </div>

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    onpointerdown={() => onFocusPane('secondary')}
    class="flex-1 h-full min-w-0 flex flex-col overflow-hidden"
    style={activePane === 'secondary' ? 'box-shadow: inset 0 2px 0 var(--pin-accent);' : ''}
  >
    <div
      class="h-[26px] shrink-0 px-2 border-b flex items-center justify-between gap-2 text-[10.5px] select-none"
      style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle); color: var(--pin-text-muted);"
    >
      {@render chooser('secondary', strings.paneTwoLabel)}
      <div class="flex items-center gap-0.5 shrink-0">
        {#if comparing !== null}
          <button
            type="button"
            onclick={onToggleCompare}
            title={strings.pdfDiffToggleBtn}
            class="h-5 px-1.5 rounded text-[10px] font-semibold inline-flex items-center gap-1 cursor-pointer transition-colors"
            style={comparing
              ? 'background-color: var(--pin-accent); color: var(--pin-accent-contrast);'
              : 'background-color: var(--pin-surface); color: var(--pin-text-muted); border: 1px solid var(--pin-border);'}
          >
            <Icon name="diff" size={11} />
            <span>{strings.pdfDiffToggleBtn}</span>
          </button>
        {/if}
        <button
          type="button"
          disabled={!second}
          onclick={onSwap}
          title={strings.swapPanes}
          aria-label={strings.swapPanes}
          class="w-5 h-5 pin-btn-ghost disabled:opacity-40"
        >
          <Icon name="swap" size={11} />
        </button>
        <button
          type="button"
          onclick={onClose}
          title={strings.closeSplitView}
          aria-label={strings.closeSplitView}
          class="w-5 h-5 pin-btn-ghost"
        >
          <Icon name="close" size={11} />
        </button>
      </div>
    </div>
    <div class="flex-1 min-h-0 overflow-hidden">
      {#if second}
        {@render pane(second, 'secondary')}
      {:else}
        <div class="h-full w-full flex items-center justify-center p-4 overflow-y-auto" style="background-color: var(--pin-canvas);">
          <div class="max-w-[360px] w-full flex flex-col items-center text-center gap-3">
            <div
              class="w-10 h-10 rounded-xl border flex items-center justify-center"
              style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);"
            >
              <Icon name="splitPane" size={18} />
            </div>
            <div class="space-y-1">
              <div class="text-sm font-semibold">{strings.splitEmptyTitle}</div>
              <p class="text-[11px] leading-relaxed" style="color: var(--pin-text-muted);">
                {strings.splitEmptySubtitle}
              </p>
            </div>
            <button
              type="button"
              onclick={() => {
                onFocusPane('secondary');
                onPickFile();
              }}
              class="h-8 px-4 rounded-lg text-xs font-semibold inline-flex items-center gap-1.5 cursor-pointer"
              style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
            >
              <Icon name="plus" size={13} />
              <span>{strings.openFile}</span>
            </button>
            {#if recentFiles.length > 0}
              <div class="w-full text-start pt-1">
                <div class="text-[10.5px] font-semibold uppercase tracking-wider px-1 mb-1" style="color: var(--pin-text-subtle);">
                  {strings.recentFiles}
                </div>
                <div class="pin-card-group">
                  {#each recentFiles.slice(0, 5) as recent (recent.path)}
                    <button
                      type="button"
                      onclick={() => {
                        onFocusPane('secondary');
                        onOpenPath(recent.path);
                      }}
                      title={recent.path}
                      class="w-full px-2.5 py-1.5 flex items-center justify-between gap-2 text-start text-xs cursor-pointer hover:bg-[var(--pin-hover)]"
                    >
                      <span class="truncate font-medium" style="color: var(--pin-text);">{recent.title}</span>
                      <span class="mono-data text-[9.5px] uppercase shrink-0" style="color: var(--pin-text-subtle);">
                        {recent.format}
                      </span>
                    </button>
                  {/each}
                </div>
              </div>
            {/if}
          </div>
        </div>
      {/if}
    </div>
  </div>
</div>
