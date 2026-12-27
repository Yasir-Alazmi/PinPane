<script lang="ts">
  import { untrack } from 'svelte';
  import type { UiStrings } from '../i18n';
  import { parsePages, splitEvery } from '../pageRanges';

  interface Props {
    currentPage: number;
    totalPages: number;
    busy: boolean;
    strings: UiStrings;
    isRtl: boolean;
    onCancel: () => void;
    onMake: (parts: number[][]) => void;
  }

  let { currentPage, totalPages, busy, strings, isRtl, onCancel, onMake }: Props = $props();

  let way = $state<'pages' | 'split'>('pages');
  let written = $state(untrack(() => String(currentPage + 1)));
  let size = $state<number | null>(1);

  let parts = $derived.by(() => {
    if (way === 'pages') {
      const pages = parsePages(written, totalPages);
      return pages ? [pages] : null;
    }
    const whole = size !== null && Number.isInteger(size) && size >= 1 && size < totalPages;
    return whole ? splitEvery(size as number, totalPages) : null;
  });

  function open(dialog: HTMLDialogElement) {
    dialog.showModal();
  }

  function submit(e: SubmitEvent) {
    e.preventDefault();
    if (parts && !busy) onMake(parts);
  }
</script>

<dialog
  use:open
  aria-labelledby="pinpane-pdf-pages-title"
  oncancel={(e) => {
    e.preventDefault();
    if (!busy) onCancel();
  }}
  class="m-auto p-0 border-0 max-w-[400px] w-[92vw] rounded-2xl overflow-hidden"
>
  <form
    onsubmit={submit}
    dir={isRtl ? 'rtl' : 'ltr'}
    class="w-full flex flex-col rounded-2xl border p-4 gap-3 text-xs"
    style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
  >
    <h2 id="pinpane-pdf-pages-title" class="text-sm font-semibold">{strings.pdfPages.title}</h2>

    <label class="flex items-center gap-2 cursor-pointer">
      <input type="radio" bind:group={way} value="pages" />
      {strings.pdfPages.onePart}
    </label>
    {#if way === 'pages'}
      <label class="flex flex-col gap-1 ps-6">
        <span style="color: var(--pin-text-muted);">{strings.pdfPages.pagesLabel(totalPages)}</span>
        <input
          type="text"
          dir="ltr"
          bind:value={written}
          aria-invalid={!parts}
          class="h-8 px-2.5 rounded-lg border outline-none focus-visible:border-[var(--pin-accent)]"
          style="background-color: var(--pin-canvas); border-color: var(--pin-border);"
        />
      </label>
    {/if}

    <label class="flex items-center gap-2 cursor-pointer" class:opacity-50={totalPages < 2}>
      <input type="radio" bind:group={way} value="split" disabled={totalPages < 2} />
      {strings.pdfPages.split}
    </label>
    {#if way === 'split'}
      <label class="flex items-center gap-2 ps-6">
        <span style="color: var(--pin-text-muted);">{strings.pdfPages.sizeLabel}</span>
        <input
          type="number"
          min="1"
          max={totalPages - 1}
          bind:value={size}
          aria-invalid={!parts}
          class="h-8 w-20 px-2.5 rounded-lg border outline-none focus-visible:border-[var(--pin-accent)]"
          style="background-color: var(--pin-canvas); border-color: var(--pin-border);"
        />
      </label>
    {/if}

    <p role="status" class="text-[11.5px]" style={`color: var(${parts ? '--pin-text-muted' : '--pin-danger'});`}>
      {#if !parts}
        {strings.pdfPages.wrong(totalPages)}
      {:else if parts.length > 1}
        {strings.pdfPages.willMake(parts.length)}
      {:else}
        {strings.pdfPages.originalStays}
      {/if}
    </p>

    <div class="flex items-center justify-end gap-2">
      <button type="button" disabled={busy} onclick={onCancel} class="h-8 px-3 pin-btn-surface">
        {strings.cancel}
      </button>
      <button
        type="submit"
        disabled={busy || !parts}
        class="h-8 px-3.5 rounded-lg font-semibold cursor-pointer disabled:opacity-50"
        style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
      >
        {parts && parts.length > 1 ? strings.pdfPages.chooseFolder : strings.pdfPages.save}
      </button>
    </div>
  </form>
</dialog>
