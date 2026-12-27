<script lang="ts">
  import type { UiStrings } from '../i18n';
  import { PDF_FILE_ACTIONS, PDF_PAGE_ACTIONS, type PdfFileAction, type PdfPageAction } from '../pdfCommands';
  import { offered, pdfEditTools, type PdfEditSession, type PdfTool } from '../stores/pdfEdit.svelte';
  import type { PdfRgb } from '../types';
  import { cssColor } from '../pdfPlaces';
  import Icon from './Icon.svelte';

  interface Props {
    session: PdfEditSession;
    strings: UiStrings;
    isRtl: boolean;
    currentPage: number;
    totalPages: number;
    /** The page has no text the marking tools could use. */
    withoutText: boolean;
    onTool: (tool: PdfTool) => void;
    onPageAction: (action: PdfPageAction) => void;
    onFileAction: (action: PdfFileAction) => void;
  }

  let {
    session,
    strings,
    isRtl,
    currentPage,
    totalPages,
    withoutText,
    onTool,
    onPageAction,
    onFileAction,
  }: Props = $props();

  // Same order as `strings.pdfEdit.colorNames`.
  const COLORS: PdfRgb[] = [
    [1, 0.85, 0.1],
    [0.3, 0.8, 0.4],
    [0.2, 0.55, 0.95],
    [0.86, 0.15, 0.15],
    [0.1, 0.1, 0.12],
  ];

  let color = $derived(session.tool === 'highlight' ? session.highlightColor : session.inkColor);
  let marking = $derived(['highlight', 'underline', 'strikeOut'].includes(session.tool));
  let hint = $derived(
    marking && withoutText
      ? strings.pdfEdit.noText
      : session.tool === 'form' && session.hasFormPrograms
        ? strings.pdfEdit.formPrograms
        : strings.pdfEdit.hints[session.tool],
  );

  function pickColor(next: PdfRgb) {
    if (session.tool === 'highlight') session.highlightColor = next;
    else session.inkColor = next;
  }

  function unavailable(action: PdfPageAction): boolean {
    if (action === 'pageUp') return currentPage <= 0;
    if (action === 'pageDown') return currentPage + 1 >= totalPages;
    return action === 'deletePage' && totalPages <= 1;
  }
</script>

<div
  role="toolbar"
  aria-label={strings.pdfEdit.toolbar}
  dir={isRtl ? 'rtl' : 'ltr'}
  class="h-[38px] shrink-0 px-2.5 border-b flex items-center gap-2.5 text-[11px] select-none overflow-x-auto no-scrollbar"
  style="background-color: var(--pin-canvas); border-color: var(--pin-border-subtle); color: var(--pin-text);"
>
  <div class="flex items-center gap-0.5 shrink-0">
    {#each pdfEditTools(session) as tool (tool.id)}
      {@const label = strings.pdfEdit.commands[tool.id]}
      <button
        type="button"
        aria-pressed={session.tool === tool.id}
        aria-label={label}
        title={`${label} (${tool.key})`}
        onpointerdown={(e) => e.preventDefault()}
        onclick={() => onTool(tool.id)}
        class={`w-[28px] h-[28px] ${session.tool === tool.id ? 'pin-btn-active' : 'pin-btn-ghost'}`}
      >
        <Icon name={tool.icon} size={15} />
      </button>
    {/each}
  </div>

  {#if !['select', 'content', 'form', 'erase', 'redact'].includes(session.tool)}
    <div
      class="flex items-center gap-1 shrink-0 ps-2.5 border-s"
      style="border-color: var(--pin-border-subtle);"
      role="group"
      aria-label={strings.pdfEdit.color}
    >
      {#each COLORS as choice, i (i)}
        {@const picked = choice.every((part, k) => part === color[k])}
        <button
          type="button"
          aria-pressed={picked}
          aria-label={strings.pdfEdit.colorNames[i]}
          title={strings.pdfEdit.colorNames[i]}
          onpointerdown={(e) => e.preventDefault()}
          onclick={() => pickColor(choice)}
          class="w-6 h-6 rounded-full inline-flex items-center justify-center cursor-pointer border-2"
          style={`border-color: ${picked ? 'var(--pin-accent)' : 'transparent'};`}
        >
          <span
            class="w-4 h-4 rounded-full border"
            style={`background-color: ${cssColor(choice)}; border-color: var(--pin-border);`}
          ></span>
        </button>
      {/each}
    </div>
  {/if}

  <span class="min-w-0 flex-1 truncate" style="color: var(--pin-text-muted);" title={hint}>{hint}</span>

  <div class="flex items-center gap-0.5 shrink-0">
    {#each offered(session, PDF_FILE_ACTIONS) as action (action.id)}
      {@const label = strings.pdfEdit.commands[action.id]}
      <button
        type="button"
        aria-label={label}
        title={label}
        disabled={session.busy}
        onclick={() => onFileAction(action.id)}
        class="w-[28px] h-[28px] pin-btn-ghost disabled:opacity-40"
      >
        <Icon name={action.icon} size={15} />
      </button>
    {/each}
  </div>

  <div class="flex items-center gap-0.5 shrink-0" role="group" aria-label={strings.pdfEdit.page}>
    <span class="px-1 mono-data" style="color: var(--pin-text-subtle);">
      {strings.pageLabel(currentPage + 1)}
    </span>
    {#each PDF_PAGE_ACTIONS as action (action.id)}
      {@const label = strings.pdfEdit.commands[action.id]}
      <button
        type="button"
        aria-label={label}
        title={action.id === 'deletePage' && totalPages <= 1 ? strings.pdfEdit.lastPage : label}
        disabled={session.busy || unavailable(action.id)}
        onclick={() => onPageAction(action.id)}
        class="w-[28px] h-[28px] pin-btn-ghost disabled:opacity-40"
      >
        <Icon name={action.icon} size={14} />
      </button>
    {/each}
  </div>
</div>
