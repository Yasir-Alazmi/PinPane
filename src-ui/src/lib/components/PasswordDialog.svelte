<script lang="ts">
  import type { UiStrings } from '../i18n';
  import Icon from './Icon.svelte';

  interface Props {
    strings: UiStrings;
    title: string;
    password: string;
    error: string | null;
    submitting: boolean;
    onSubmit: (e: SubmitEvent) => void;
    onClose: () => void;
  }

  let { strings, title, password = $bindable(), error, submitting, onSubmit, onClose }: Props = $props();
</script>

<div
  class="fixed inset-0 z-50 flex items-center justify-center p-4"
  style="background-color: var(--pin-scrim);"
  role="dialog"
  aria-modal="true"
  aria-label={strings.pdfPasswordPromptTitle}
>
  <form
    onsubmit={onSubmit}
    class="w-full max-w-[360px] rounded-xl border p-4 space-y-3 pin-popover"
    style="background-color: var(--pin-chrome); border-color: var(--pin-border); color: var(--pin-text);"
  >
    <div class="flex items-center justify-between gap-2">
      <div class="flex items-center gap-2 min-w-0">
        <span style="color: var(--pin-accent-text);">
          <Icon name="lock" size={16} />
        </span>
        <h2 class="text-xs font-bold truncate">{strings.pdfPasswordPromptTitle}</h2>
      </div>
      <button
        type="button"
        onclick={onClose}
        aria-label={strings.close}
        class="w-6 h-6 pin-btn-ghost shrink-0"
      >
        <Icon name="close" size={13} />
      </button>
    </div>

    <p class="text-[11px] leading-relaxed" style="color: var(--pin-text-muted);">
      {strings.pdfPasswordPromptDesc(title)}
    </p>

    <!-- svelte-ignore a11y_autofocus -->
    <input
      type="password"
      autofocus
      bind:value={password}
      placeholder={strings.pdfPasswordPromptPlaceholder}
      class="w-full h-8 px-2.5 rounded-lg border text-xs outline-none"
      style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
    />

    {#if error}
      <div class="text-[11px] font-medium" style="color: var(--pin-danger);">
        {error}
      </div>
    {/if}

    <div class="flex items-center justify-end gap-2 pt-1">
      <button
        type="button"
        onclick={onClose}
        class="h-7 px-3 rounded-md border text-[11px] font-medium cursor-pointer"
        style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text-muted);"
      >
        {strings.close}
      </button>
      <button
        type="submit"
        disabled={submitting}
        class="h-7 px-3 rounded-md text-[11px] font-semibold inline-flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
        style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
      >
        <Icon name="unlock" size={12} />
        <span>{strings.pdfPasswordPromptSubmit}</span>
      </button>
    </div>
  </form>
</div>
