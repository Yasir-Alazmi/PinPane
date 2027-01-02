<script lang="ts">
  import type { UiStrings } from '../i18n';
  import type { PdfDraftAnswer, PdfDraftState } from '../stores/pdfEdit.svelte';

  interface Props {
    fileName: string;
    draft: PdfDraftState;
    strings: UiStrings;
    isRtl: boolean;
    onAnswer: (answer: PdfDraftAnswer) => void;
  }

  let { fileName, draft, strings, isRtl, onAnswer }: Props = $props();

  function open(dialog: HTMLDialogElement) {
    dialog.showModal();
  }
</script>

<!-- Esc decides nothing: the draft stays and editing does not begin. -->
<dialog
  use:open
  aria-labelledby="pinpane-pdf-draft-title"
  aria-describedby="pinpane-pdf-draft-text"
  oncancel={(e) => {
    e.preventDefault();
    onAnswer('later');
  }}
  class="m-auto p-0 border-0 max-w-[420px] w-[92vw] rounded-2xl overflow-hidden"
>
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    class="w-full flex flex-col rounded-2xl border p-4 gap-3 text-xs"
    style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
  >
    <h2 id="pinpane-pdf-draft-title" class="text-sm font-semibold leading-snug">
      {strings.pdfEdit.draftTitle}
    </h2>
    <p class="text-[11px] font-medium truncate mono-data" title={fileName}><bdi>{fileName}</bdi></p>
    <p id="pinpane-pdf-draft-text" class="leading-relaxed" style="color: var(--pin-text-muted);">
      {draft === 'fits' ? strings.pdfEdit.draftFits : strings.pdfEdit.draftFileChanged}
    </p>
    <div class="flex items-center justify-end gap-2 pt-1">
      <button type="button" onclick={() => onAnswer('later')} class="h-8 px-3 pin-btn-surface">
        {strings.cancel}
      </button>
      <button
        type="button"
        onclick={() => onAnswer('discard')}
        class="h-8 px-3 rounded-lg font-semibold cursor-pointer"
        style="background-color: var(--pin-danger-soft); color: var(--pin-danger);"
      >
        {strings.discardDraftBtn}
      </button>
      {#if draft === 'fits'}
        <!-- svelte-ignore a11y_autofocus -->
        <button
          type="button"
          autofocus
          onclick={() => onAnswer('restore')}
          class="h-8 px-3.5 rounded-lg font-semibold cursor-pointer"
          style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
        >
          {strings.restoreDraftBtn}
        </button>
      {/if}
    </div>
  </div>
</dialog>
