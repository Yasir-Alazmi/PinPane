<script lang="ts">
  import type { UiStrings } from '../i18n';
  import {
    PDF_FILE_ACTIONS,
    PDF_PAGE_ACTIONS,
    type PdfFileAction,
    type PdfPageAction,
  } from '../pdfCommands';
  import { cssColor } from '../pdfPlaces';
  import type { TabEditEntry } from '../stores/editState.svelte';
  import { offered, pdfEditTools, type PdfEditSession, type PdfTool } from '../stores/pdfEdit.svelte';
  import type { PdfRgb } from '../types';
  import BarMenu from './BarMenu.svelte';
  import Icon, { type IconName } from './Icon.svelte';

  interface Props {
    session: PdfEditSession;
    editState: TabEditEntry | undefined;
    strings: UiStrings;
    isRtl: boolean;
    currentPage: number;
    totalPages: number;
    thumbnailsOpen: boolean;
    onTool: (tool: PdfTool) => void;
    onPageAction: (action: PdfPageAction) => void;
    onFileAction: (action: PdfFileAction) => void;
    onThumbnails: () => void;
    onUndo: () => void;
    onRedo: () => void;
    onSave: () => void;
    onSaveAs: () => void;
    onDone: () => void;
  }

  let {
    session,
    editState,
    strings,
    isRtl,
    currentPage,
    totalPages,
    thumbnailsOpen,
    onTool,
    onPageAction,
    onFileAction,
    onThumbnails,
    onUndo,
    onRedo,
    onSave,
    onSaveAs,
    onDone,
  }: Props = $props();

  type BarTool = PdfTool | 'sign';

  // Same order as `strings.pdfEdit.colorNames`.
  const COLORS: PdfRgb[] = [
    [1, 0.85, 0.1],
    [0.3, 0.8, 0.4],
    [0.2, 0.55, 0.95],
    [0.86, 0.15, 0.15],
    [0.1, 0.1, 0.12],
  ];
  const WITHOUT_COLOR: PdfTool[] = ['select', 'content', 'form', 'erase', 'redact'];
  /** Reading order in the bar. A line stands after the ones in `LINE_AFTER`. */
  const ORDER: BarTool[] = [
    'select',
    'content',
    'form',
    'highlight',
    'underline',
    'strikeOut',
    'draw',
    'textBox',
    'note',
    'sign',
    'erase',
    'redact',
  ];
  const LINE_AFTER: BarTool[] = ['form', 'sign'];
  /** Which ones stay when there is little room. */
  const RANK: BarTool[] = [
    'select',
    'content',
    'highlight',
    'draw',
    'textBox',
    'form',
    'underline',
    'strikeOut',
    'note',
    'sign',
    'erase',
    'redact',
  ];
  /** One button and the gap after it. */
  const STEP = 36;

  let width = $state(0);
  let endWidth = $state(0);
  let menu = $state.raw<{ kind: 'color' | 'page' | 'more'; from: HTMLElement } | null>(null);

  let words = $derived(strings.pdfEdit);
  let compact = $derived(width < 720);
  /** Half of a small window. */
  let narrow = $derived(width < 300);
  let colored = $derived(!WITHOUT_COLOR.includes(session.tool));
  let color = $derived(session.tool === 'highlight' ? session.highlightColor : session.inkColor);
  let locked = $derived(session.busy || Boolean(editState?.saving));

  let tools = $derived.by(() => {
    const files = offered(session, PDF_FILE_ACTIONS).filter(({ id }) => id === 'sign');
    const all: Array<{ id: BarTool; icon: IconName; key?: string }> = [
      ...pdfEditTools(session),
      ...(files as Array<{ id: 'sign'; icon: IconName }>),
    ];
    return ORDER.flatMap((id) => all.filter((tool) => tool.id === id));
  });
  let shown = $derived.by(() => {
    // The room beside the end of the bar, the colour button and the two lines.
    const beside = narrow ? (colored ? STEP : 0) : compact ? STEP : STEP + 26;
    const room = Math.max(0, Math.floor((width - endWidth - 16 - beside) / STEP));
    const ranked = [...new Set<BarTool>([session.tool, ...RANK])].filter((id) => tools.some((t) => t.id === id));
    const kept = ranked.slice(0, room);
    return tools.filter((tool) => kept.includes(tool.id));
  });
  let waiting = $derived(tools.filter((tool) => !shown.includes(tool)));
  let pageFiles = $derived(
    offered(session, PDF_FILE_ACTIONS).filter(({ id }) => id === 'insertFile' || id === 'extractPages'),
  );
  let canWord = $derived(offered(session, PDF_FILE_ACTIONS).some(({ id }) => id === 'toWord'));

  function pickColor(next: PdfRgb) {
    if (session.tool === 'highlight') session.highlightColor = next;
    else session.inkColor = next;
    close();
  }

  function pickTool(id: BarTool) {
    if (id === 'sign') onFileAction(id);
    else onTool(id);
  }

  function unavailable(action: PdfPageAction): boolean {
    if (action === 'pageUp') return currentPage <= 0;
    if (action === 'pageDown') return currentPage + 1 >= totalPages;
    return action === 'deletePage' && totalPages <= 1;
  }

  function toggle(kind: 'color' | 'page' | 'more', from: HTMLElement) {
    menu = menu?.kind === kind ? null : { kind, from };
  }

  /** The names of undo and redo end with their keys, which a menu has no room for. */
  const withoutKeys = (name: string) => name.replace(/ \(.*\)$/, '');

  /** The keys of the tools work only while something in the file's area has the focus. */
  function close() {
    menu?.from.focus();
    menu = null;
  }

  /** A press here must not drop the text selected on the page. */
  function keepSelection(event: PointerEvent) {
    event.preventDefault();
  }
</script>

{#snippet row(id: string, icon: IconName, name: string, act: () => void, off = false, why = name)}
  <button
    type="button"
    class="row press"
    data-tool={id}
    title={why}
    disabled={off}
    onpointerdown={keepSelection}
    onclick={() => {
      close();
      act();
    }}
  >
    <Icon name={icon} size={16} /><span>{name}</span>
  </button>
{/snippet}

{#snippet pageRows()}
  <button
    type="button"
    class="row press"
    data-tool="thumbnails"
    aria-pressed={thumbnailsOpen}
    onclick={() => {
      close();
      onThumbnails();
    }}
  >
    <Icon name="sidebar" size={16} /><span>{strings.thumbnails}</span>
  </button>
  {#each PDF_PAGE_ACTIONS.filter(({ id }) => id !== 'deletePage') as action (action.id)}
    {@render row(action.id, action.icon, words.commands[action.id], () => onPageAction(action.id), locked || unavailable(action.id))}
  {/each}
  {#each pageFiles as action (action.id)}
    {@render row(action.id, action.icon, words.commands[action.id], () => onFileAction(action.id), locked)}
  {/each}
  {@render row(
    'deletePage',
    'trash',
    words.commands.deletePage,
    () => onPageAction('deletePage'),
    locked || unavailable('deletePage'),
    totalPages <= 1 ? words.lastPage : undefined,
  )}
{/snippet}

<div
  role="toolbar"
  aria-label={words.toolbar}
  dir={isRtl ? 'rtl' : 'ltr'}
  class="bar"
  data-edit-bar
  bind:clientWidth={width}
>
  {#each shown as tool, i (tool.id)}
    {@const name = words.commands[tool.id]}
    <button
      type="button"
      class={['tool', session.tool === tool.id ? 'pin-btn-active' : 'pin-btn-ghost']}
      data-tool={tool.id}
      aria-pressed={tool.id === 'sign' ? undefined : session.tool === tool.id}
      aria-label={name}
      title={tool.key ? `${name} (${tool.key})` : name}
      disabled={tool.id === 'sign' && locked}
      onpointerdown={keepSelection}
      onclick={() => pickTool(tool.id)}
    >
      <Icon name={tool.icon} size={16} />
    </button>
    {#if !compact && LINE_AFTER.includes(tool.id) && i < shown.length - 1}<i class="line"></i>{/if}
  {/each}

  {#if colored}
    <button
      type="button"
      class="tool pin-btn-ghost"
      data-color
      aria-expanded={menu?.kind === 'color'}
      aria-label={words.color}
      title={words.color}
      onpointerdown={keepSelection}
      onclick={(event) => toggle('color', event.currentTarget)}
    >
      <span class="dot" style:background={cssColor(color)}></span>
    </button>
  {/if}

  <div class="end" bind:clientWidth={endWidth}>
    {#if !compact}
      <button
        type="button"
        class={['named', menu?.kind === 'page' ? 'pin-btn-active' : 'pin-btn-ghost']}
        data-edit-page
        aria-expanded={menu?.kind === 'page'}
        onclick={(event) => toggle('page', event.currentTarget)}
      >
        <span>{words.thisPage(currentPage + 1)}</span><Icon name="chevronDown" size={13} />
      </button>
    {/if}
    <button
      type="button"
      class={['tool', menu?.kind === 'more' ? 'pin-btn-active' : 'pin-btn-ghost']}
      data-edit-more
      aria-expanded={menu?.kind === 'more'}
      aria-label={strings.readBar.more}
      title={strings.readBar.more}
      onpointerdown={keepSelection}
      onclick={(event) => toggle('more', event.currentTarget)}
    >
      <Icon name="more" size={16} />
    </button>
    {#if !compact}<i class="line"></i>{/if}
    {#if !narrow}
      <button
        type="button"
        class="tool pin-btn-ghost"
        data-undo
        aria-label={strings.undoLabel}
        title={strings.undoLabel}
        disabled={!editState?.canUndo || editState.saving}
        onclick={onUndo}
      >
        <Icon name="undo" size={16} />
      </button>
    {/if}
    {#if !compact}
      <button
        type="button"
        class="tool pin-btn-ghost"
        aria-label={strings.redoLabel}
        title={strings.redoLabel}
        disabled={!editState?.canRedo || editState.saving}
        onclick={onRedo}
      >
        <Icon name="redo" size={16} />
      </button>
    {/if}
    <button
      type="button"
      class={['named save', editState?.isDirty ? 'ready' : 'pin-btn-surface']}
      data-save
      title={`${strings.saveChanges} (Ctrl+S)`}
      disabled={!editState?.isDirty || editState.saving}
      onclick={onSave}
    >
      {editState?.saving
        ? strings.savingLabel
        : editState?.capabilities?.canSaveInPlace === false
          ? strings.saveAsCopy
          : strings.saveChanges}
    </button>
    <button
      type="button"
      class="named done pin-btn-ghost"
      data-done
      title={strings.returnToReadMode}
      disabled={editState?.saving}
      onclick={onDone}
    >
      {words.done}
    </button>
  </div>
</div>

{#if menu?.kind === 'color'}
  <BarMenu from={menu.from} wide={196} {isRtl} onClose={() => (menu = null)} aria-label={words.color} data-colors>
    <div class="colors">
      {#each COLORS as choice, i (i)}
        {@const picked = choice.every((part, k) => part === color[k])}
        <button
          type="button"
          class={['color', picked && 'picked']}
          aria-pressed={picked}
          aria-label={words.colorNames[i]}
          title={words.colorNames[i]}
          onpointerdown={keepSelection}
          onclick={() => pickColor(choice)}
        >
          <span class="dot" style:background={cssColor(choice)}></span>
        </button>
      {/each}
    </div>
  </BarMenu>
{:else if menu?.kind === 'page'}
  <BarMenu from={menu.from} wide={264} {isRtl} onClose={() => (menu = null)} aria-label={words.page} data-edit-menu>
    {@render pageRows()}
  </BarMenu>
{:else if menu}
  <BarMenu
    from={menu.from}
    wide={compact ? 400 : 264}
    {isRtl}
    onClose={() => (menu = null)}
    aria-label={strings.readBar.more}
    data-edit-menu
  >
    {#if waiting.length > 0}
      {#if compact}<div class="group">{words.tools}</div>{/if}
      <div class={{ two: compact }}>
        {#each waiting as tool (tool.id)}
          {@render row(tool.id, tool.icon, words.commands[tool.id], () => pickTool(tool.id), tool.id === 'sign' && locked)}
        {/each}
      </div>
    {/if}
    {#if compact}
      <div class="group">{words.thisPage(currentPage + 1)}</div>
      <div class="two">{@render pageRows()}</div>
      <div class="group">{words.file}</div>
    {/if}
    <div class={{ two: compact }}>
      {#if narrow}
        {@render row('undo', 'undo', withoutKeys(strings.undoLabel), onUndo, !editState?.canUndo || editState.saving, strings.undoLabel)}
      {/if}
      {#if compact}
        {@render row('redo', 'redo', withoutKeys(strings.redoLabel), onRedo, !editState?.canRedo || editState.saving, strings.redoLabel)}
      {/if}
      {@render row('saveAs', 'save', strings.saveAsCopy, onSaveAs, editState?.saving, `${strings.saveAsCopy} (Ctrl+Shift+S)`)}
      {#if canWord}
        {@render row('toWord', 'fileWord', words.commands.toWord, () => onFileAction('toWord'), locked)}
      {/if}
    </div>
  </BarMenu>
{/if}

<style>
  .bar {
    display: flex;
    height: 44px;
    flex-shrink: 0;
    align-items: center;
    gap: 2px;
    overflow-x: auto;
    scrollbar-width: none;
    padding: 0 8px;
    border-bottom: 1px solid var(--pin-border-subtle);
    background: var(--pin-canvas);
    color: var(--pin-text);
    user-select: none;
  }
  .tool {
    width: 34px;
    height: 34px;
    flex-shrink: 0;
  }
  .line {
    width: 1px;
    height: 18px;
    flex-shrink: 0;
    margin: 0 6px;
    background: var(--pin-border-subtle);
  }
  .end {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    gap: 2px;
    margin-inline-start: auto;
  }
  .named {
    height: 32px;
    gap: 6px;
    padding: 0 10px;
    font-size: 13px;
    white-space: nowrap;
  }
  .save {
    display: inline-flex;
    align-items: center;
    margin-inline-start: 4px;
    padding: 0 14px;
    border-radius: 7px;
    font-weight: 600;
  }
  .save:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .save.ready {
    background: var(--pin-accent);
    color: var(--pin-accent-contrast);
    cursor: pointer;
  }
  .done {
    color: var(--pin-accent-text);
    font-weight: 600;
  }
  .dot {
    width: 18px;
    height: 18px;
    border: 1px solid var(--pin-border);
    border-radius: 50%;
  }
  .colors {
    display: flex;
    justify-content: space-between;
  }
  .color {
    display: inline-flex;
    width: 34px;
    height: 34px;
    align-items: center;
    justify-content: center;
    border: 2px solid transparent;
    border-radius: 50%;
    cursor: pointer;
  }
  .color.picked {
    border-color: var(--pin-accent);
  }
  .two {
    display: grid;
    grid-template-columns: 1fr 1fr;
  }
  .group {
    padding: 8px 10px 2px;
    color: var(--pin-text-muted);
    font-size: 12px;
    font-weight: 600;
  }
</style>
