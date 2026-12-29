<script lang="ts">
  import type { UiStrings } from '../i18n';
  import { latinDigits } from '../pageRanges';
  import { readTools, type ReadCommands, type ReadToolId } from '../pdfCommands';
  import type { OpenTab, PaperCareMode, PinPaneSettings } from '../types';
  import Icon, { type IconName } from './Icon.svelte';

  interface Props {
    place: PinPaneSettings['readBarPlace'];
    tools: string[] | null;
    commands: ReadCommands;
    tab: OpenTab;
    totalPages: number;
    zoomPercent: number;
    paper: PaperCareMode;
    /** The tools that are switched on now. */
    on: Partial<Record<ReadToolId, boolean>>;
    dirty: boolean;
    busy: boolean;
    strings: UiStrings;
    isRtl: boolean;
    onCustomise?: () => void;
    onTypingFocusChange?: (focused: boolean) => void;
  }

  let {
    place,
    tools,
    commands,
    tab,
    totalPages,
    zoomPercent,
    paper,
    on,
    dirty,
    busy,
    strings,
    isRtl,
    onCustomise,
    onTypingFocusChange,
  }: Props = $props();

  const ZOOM_PRESETS = [50, 75, 100, 125, 150, 200];
  /** One button and the gap after it. */
  const STEP = 36;

  let width = $state(0);
  let height = $state(0);
  let typedPage = $state<string | null>(null);
  let menu = $state.raw<{ kind: 'zoom' | 'more'; at: string; from: HTMLElement } | null>(null);
  let menuRef = $state<HTMLElement | null>(null);

  let words = $derived(strings.readBar);
  let side = $derived(place === 'side');
  let named = $derived(!side && width >= 620);
  let shown = $derived.by(() => {
    const all = readTools(tools);
    const possible = all.shown.filter((tool) => commands[tool.id]);
    // The first tool without room takes everything after it to More, so the order stays the chosen one.
    let room = (side ? height : width) - (place === 'bottom' ? 38 : 18) - STEP;
    const cut = possible.findIndex((tool) => (room -= length(tool.id)) < 0);
    return cut < 0 ? possible : possible.slice(0, cut);
  });
  let waiting = $derived.by(() => {
    const all = readTools(tools);
    return [...all.shown, ...all.hidden].filter((tool) => commands[tool.id] && !shown.includes(tool));
  });

  function length(id: ReadToolId): number {
    if (id === 'page') return side ? 112 : 142;
    if (id === 'zoom') return side ? 100 : 122;
    if (id === 'viewMode') return 3 * STEP;
    return id === 'edit' && named ? 112 : STEP;
  }

  function label(id: ReadToolId): string {
    if (id === 'edit') return on.edit ? strings.returnToReadMode : strings.switchToEditMode;
    if (id === 'find') return `${words.tools.find} (Ctrl+F)`;
    if (id === 'split') return strings.splitViewTooltip;
    if (id === 'hand') return strings.handPan;
    if (id === 'rotate') return tab.rotationDeg ? `${strings.rotate90} (${tab.rotationDeg}°)` : strings.rotate90;
    if (id === 'paper') {
      return paper === 'sepia'
        ? strings.paperModeSepia
        : paper === 'night'
          ? strings.paperModeNight
          : strings.paperModeNormal;
    }
    return words.tools[id];
  }

  function picture(tool: { id: ReadToolId; icon: IconName }): IconName {
    if (tool.id !== 'paper' || paper === 'normal') return tool.icon;
    return paper === 'night' ? 'moon' : 'eyeCare';
  }

  function press(id: ReadToolId) {
    menu = null;
    // The commands that take a value have controls of their own.
    if (id !== 'page' && id !== 'zoom' && id !== 'viewMode') commands[id]?.();
  }

  function stepZoom(by: number) {
    commands.zoom(Math.round((zoomPercent + by) / 5) * 5);
  }

  function goToTyped() {
    const page = Number.parseInt(latinDigits(typedPage ?? ''), 10);
    typedPage = null;
    if (!Number.isNaN(page)) commands.page(page - 1);
  }

  function toggleMenu(kind: 'zoom' | 'more', from: HTMLElement) {
    if (menu?.kind === kind) {
      menu = null;
      return;
    }
    const box = from.getBoundingClientRect();
    const wide = kind === 'zoom' ? 168 : 264;
    const wanted = side ? (isRtl ? box.left - wide - 6 : box.right + 6) : isRtl ? box.left : box.right - wide;
    const left = Math.max(6, Math.min(wanted, window.innerWidth - wide - 6));
    const up = box.top > window.innerHeight / 2;
    const near = side ? (up ? box.bottom : box.top) : up ? box.top - 6 : box.bottom + 6;
    const vertical = up
      ? `bottom: ${window.innerHeight - near}px; max-height: ${near - 6}px`
      : `top: ${near}px; max-height: ${window.innerHeight - near - 6}px`;
    menu = { kind, from, at: `left: ${left}px; width: ${wide}px; ${vertical};` };
  }

  function closeOnEscape(event: KeyboardEvent) {
    if (!menu || event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    menu.from.focus();
    menu = null;
  }

  function closeOutside(event: PointerEvent) {
    if (!menu || !(event.target instanceof Node)) return;
    if (!menuRef?.contains(event.target) && !menu.from.contains(event.target)) menu = null;
  }
</script>

<svelte:window onkeydowncapture={closeOnEscape} onpointerdowncapture={closeOutside} onresize={() => (menu = null)} />

{#snippet plain(icon: IconName, name: string, act: () => void, pressed?: boolean, off = false)}
  <button
    type="button"
    class={['tool', pressed ? 'pin-btn-active' : 'pin-btn-ghost']}
    aria-label={name}
    title={name}
    aria-pressed={pressed}
    aria-disabled={off || undefined}
    onclick={() => {
      if (!off) act();
    }}
  >
    <Icon name={icon} size={16} />
  </button>
{/snippet}

{#snippet pageControl()}
  {@render plain('chevronUp', strings.prevPage, () => commands.page(tab.currentPage - 1), undefined, tab.currentPage <= 0)}
  <form
    class="page mono-data"
    dir="ltr"
    onsubmit={(event) => {
      event.preventDefault();
      goToTyped();
    }}
  >
    <input
      type="text"
      inputmode="numeric"
      aria-label={strings.pageJumpLabel}
      value={typedPage ?? tab.currentPage + 1}
      oninput={(event) => (typedPage = event.currentTarget.value)}
      onfocus={(event) => {
        onTypingFocusChange?.(true);
        event.currentTarget.select();
      }}
      onblur={() => {
        onTypingFocusChange?.(false);
        goToTyped();
      }}
    />
    <span>/ {totalPages}</span>
  </form>
  {@render plain('chevronDown', strings.nextPage, () => commands.page(tab.currentPage + 1), undefined, tab.currentPage + 1 >= totalPages)}
{/snippet}

{#snippet zoomControl(presets: boolean)}
  {@render plain('zoomOut', `${strings.zoomOut} (Ctrl+-)`, () => stepZoom(-15))}
  {#if presets}
    <button
      type="button"
      class="percent pin-btn-ghost mono-data"
      data-pdf-zoom-trigger
      aria-expanded={menu?.kind === 'zoom'}
      aria-label={strings.zoomPresetsLabel}
      title={strings.zoomPresetsLabel}
      onclick={(event) => toggleMenu('zoom', event.currentTarget)}
    >
      {zoomPercent}%
    </button>
  {:else}
    <span class="percent mono-data">{zoomPercent}%</span>
  {/if}
  {@render plain('zoomIn', `${strings.zoomIn} (Ctrl+=)`, () => stepZoom(15))}
{/snippet}

{#snippet viewControl()}
  {@render plain('continuous', strings.viewContinuous, () => commands.viewMode('continuous'), tab.viewMode === 'continuous')}
  {@render plain('singlePage', strings.viewSingle, () => commands.viewMode('single'), tab.viewMode === 'single')}
  {@render plain('grid', strings.viewGrid, () => commands.viewMode('grid'), tab.viewMode === 'grid')}
{/snippet}

{#snippet control(id: ReadToolId, presets: boolean)}
  {#if id === 'page'}{@render pageControl()}{:else if id === 'zoom'}{@render zoomControl(presets)}{:else}{@render viewControl()}{/if}
{/snippet}

<div class={['stand', place]} bind:clientWidth={width} bind:clientHeight={height}>
  <div class="bar" role="toolbar" aria-orientation={side ? 'vertical' : 'horizontal'} aria-label={strings.pdfToolbarLabel} data-reading-bar data-place={place}>
    {#each shown as tool (tool.id)}
      {#if tool.id === 'page' || tool.id === 'zoom' || tool.id === 'viewMode'}
        <div class="set" role="group" aria-label={words.tools[tool.id]} data-tool={tool.id}>
          {@render control(tool.id, true)}
        </div>
      {:else}
        <button
          type="button"
          class={['tool', on[tool.id] ? 'pin-btn-active' : 'pin-btn-ghost']}
          class:named={named && tool.id === 'edit'}
          data-tool={tool.id}
          aria-label={label(tool.id)}
          title={label(tool.id)}
          aria-pressed={tool.id === 'find' ? undefined : Boolean(on[tool.id])}
          disabled={tool.id === 'edit' && busy}
          onclick={() => press(tool.id)}
        >
          <Icon name={picture(tool)} size={16} />
          {#if named && tool.id === 'edit'}<span>{words.tools.edit}</span>{/if}
          {#if tool.id === 'edit' && dirty}<i class="dirty"></i>{/if}
        </button>
      {/if}
    {/each}
    <button
      type="button"
      class={['tool more', menu?.kind === 'more' ? 'pin-btn-active' : 'pin-btn-ghost']}
      data-bar-more
      aria-label={words.more}
      title={words.more}
      aria-expanded={menu?.kind === 'more'}
      onclick={(event) => toggleMenu('more', event.currentTarget)}
    >
      <Icon name="more" size={16} />
    </button>
  </div>

  {#if menu?.kind === 'more'}
    <div bind:this={menuRef} class="menu pin-popover" role="group" aria-label={words.more} style={menu.at} data-bar-menu>
      {#each waiting as tool (tool.id)}
        {#if tool.id === 'page' || tool.id === 'zoom' || tool.id === 'viewMode'}
          <div class="row" data-tool={tool.id} role="group" aria-label={words.tools[tool.id]}>
            <Icon name={tool.icon} size={16} />
            <span class="name">{words.tools[tool.id]}</span>
            {@render control(tool.id, false)}
          </div>
        {:else}
          <button
            type="button"
            class="row press"
            data-tool={tool.id}
            title={label(tool.id)}
            aria-pressed={tool.id === 'find' ? undefined : Boolean(on[tool.id])}
            disabled={tool.id === 'edit' && busy}
            onclick={() => press(tool.id)}
          >
            <Icon name={picture(tool)} size={16} />
            <span>{tool.id === 'paper' || tool.id === 'rotate' ? label(tool.id) : words.tools[tool.id]}</span>
            {#if on[tool.id]}<Icon name="check" size={14} />{/if}
          </button>
        {/if}
      {/each}
      {#if onCustomise}
        <button
          type="button"
          class="row press last"
          data-customise
          onclick={() => {
            menu = null;
            onCustomise();
          }}
        >
          <Icon name="settings" size={16} /><span>{words.customise}</span>
        </button>
      {/if}
    </div>
  {:else if menu}
    <div bind:this={menuRef} class="menu pin-popover" role="group" aria-label={strings.zoomPresetsLabel} style={menu.at} data-pdf-zoom-menu>
      {#each ['fitWidth', 'fitPage'] as const as fit (fit)}
        <button type="button" class="row press" aria-pressed={tab.zoomMode === fit} onclick={() => press(fit)}>
          <Icon name={fit} size={14} /><span>{words.tools[fit]}</span>
          {#if tab.zoomMode === fit}<Icon name="check" size={14} />{/if}
        </button>
      {/each}
      <div class="presets mono-data">
        {#each ZOOM_PRESETS as percent (percent)}
          <button
            type="button"
            class={tab.zoomMode === 'custom' && Math.round(tab.zoomPercent) === percent ? 'pin-btn-active' : 'pin-btn-surface'}
            onclick={() => {
              menu = null;
              commands.zoom(percent);
            }}
          >
            {percent}%
          </button>
        {/each}
      </div>
    </div>
  {/if}
</div>

<style>
  .stand {
    flex-shrink: 0;
    user-select: none;
  }
  .stand.side {
    width: 48px;
    height: 100%;
  }
  .stand.bottom {
    position: absolute;
    inset-inline: 0;
    bottom: 14px;
    z-index: 15;
    display: flex;
    justify-content: center;
    pointer-events: none;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 2px;
    background: var(--pin-canvas);
  }
  .top .bar {
    height: 44px;
    padding: 0 8px;
    border-bottom: 1px solid var(--pin-border-subtle);
  }
  .side .bar {
    width: 48px;
    height: 100%;
    flex-direction: column;
    padding: 6px 0;
    border-inline-end: 1px solid var(--pin-border-subtle);
  }
  .bottom .bar {
    padding: 5px 8px;
    border: 1px solid var(--pin-border);
    border-radius: 14px;
    background: var(--pin-chrome-elevated);
    box-shadow: var(--pin-shadow);
    pointer-events: auto;
  }
  .set {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .side .bar .set {
    flex-direction: column;
  }
  .tool {
    position: relative;
    width: 34px;
    height: 34px;
    flex-shrink: 0;
  }
  .tool.named {
    width: auto;
    gap: 7px;
    padding: 0 10px;
    color: var(--pin-text);
    font-size: 13px;
    white-space: nowrap;
  }
  .top .more {
    margin-inline-start: auto;
  }
  .side .more {
    margin-top: auto;
  }
  .page {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 3px;
    color: var(--pin-text-muted);
    font-size: 12px;
    white-space: nowrap;
  }
  .side .bar .page {
    flex-direction: column;
    gap: 0;
    line-height: 1.3;
  }
  .page input {
    width: 32px;
    height: 26px;
    border: 1px solid var(--pin-border-subtle);
    border-radius: 6px;
    background: var(--pin-control-bg);
    color: var(--pin-text);
    font-weight: 600;
    text-align: center;
  }
  .page span {
    min-width: 28px;
    text-align: center;
  }
  .percent {
    min-width: 46px;
    height: 28px;
    color: var(--pin-text);
    font-size: 11.5px;
    text-align: center;
  }
  span.percent {
    line-height: 28px;
  }
  .side .bar .percent {
    min-width: 44px;
    height: 24px;
  }
  .dirty {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--pin-amber);
  }
  .tool:not(.named) .dirty {
    position: absolute;
    inset-block-start: 5px;
    inset-inline-end: 5px;
  }
  .menu {
    position: fixed;
    z-index: 50;
    overflow-y: auto;
    padding: 6px;
    font-size: 13px;
    pointer-events: auto;
  }
  .row {
    display: flex;
    width: 100%;
    min-height: 36px;
    align-items: center;
    gap: 2px;
    padding: 0 10px;
    border-radius: 7px;
    text-align: start;
  }
  .name,
  .press > span {
    min-width: 0;
    flex: 1;
  }
  .name {
    margin-inline-start: 8px;
  }
  .press {
    gap: 10px;
    cursor: pointer;
  }
  .press:hover {
    background: var(--pin-hover);
  }
  .press[aria-pressed='true'] {
    color: var(--pin-accent-text);
  }
  .press:disabled {
    opacity: 0.5;
  }
  .last {
    margin-top: 4px;
    border-top: 1px solid var(--pin-border-subtle);
    border-radius: 0 0 7px 7px;
  }
  .presets {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 4px;
    margin-top: 6px;
  }
  .presets button {
    height: 28px;
    font-size: 11.5px;
  }
</style>
