<script lang="ts">
  import type { UiStrings } from '../../i18n';
  import Icon from '../Icon.svelte';

  export interface SaveExportChoice {
    ext: string;
    label: string;
  }

  interface Props {
    open: boolean;
    fileName: string;
    isReadOnly: boolean;
    warning?: string | null;
    busy?: boolean;
    exportFormats: SaveExportChoice[];
    strings: UiStrings;
    isRtl: boolean;
    onCancel: () => void;
    onReplaceOriginal: () => Promise<void> | void;
    onSaveAsNewFile: () => Promise<void> | void;
    onExportFormat: (ext: string) => Promise<void> | void;
  }

  let {
    open,
    fileName,
    isReadOnly,
    warning = null,
    busy = false,
    exportFormats,
    strings,
    isRtl,
    onCancel,
    onReplaceOriginal,
    onSaveAsNewFile,
    onExportFormat,
  }: Props = $props();

  let dialogRef = $state<HTMLDialogElement | null>(null);
  let selectedExportExt = $state('');

  $effect(() => {
    if (exportFormats.length > 0 && !exportFormats.some((f) => f.ext === selectedExportExt)) {
      selectedExportExt = exportFormats[0].ext;
    }
  });

  $effect(() => {
    const dlg = dialogRef;
    if (!dlg) return;
    if (open) {
      if (!dlg.open) dlg.showModal();
    } else if (dlg.open) {
      dlg.close();
    }
  });
</script>

<dialog
  bind:this={dialogRef}
  aria-labelledby="pinpane-save-decision-title"
  oncancel={(e) => {
    e.preventDefault();
    if (!busy) onCancel();
  }}
  class="m-auto p-0 border-0 max-w-[460px] w-[94vw] rounded-2xl overflow-hidden"
>
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    class="w-full flex flex-col rounded-2xl border p-4 gap-3 text-xs"
    style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text); box-shadow: var(--pin-shadow);"
  >
    <div class="flex items-start justify-between gap-2.5">
      <div class="flex items-start gap-2.5 min-w-0">
        <span
          class="w-8 h-8 rounded-lg shrink-0 inline-flex items-center justify-center"
          style="background-color: var(--pin-accent-soft); color: var(--pin-accent-text);"
        >
          <Icon name="save" size={16} />
        </span>
        <div class="min-w-0 space-y-1">
          <div class="flex items-center gap-2 flex-wrap">
            <h2 id="pinpane-save-decision-title" class="text-sm font-semibold leading-snug">
              {strings.saveDialogTitle}
            </h2>
            <span
              class="px-1.5 py-0.5 rounded text-[10px] font-semibold"
              style="background-color: var(--pin-accent-soft); color: var(--pin-accent-text);"
            >
              {strings.workingCopyBadge}
            </span>
          </div>
          <p class="text-[11px] font-medium truncate mono-data" style="color: var(--pin-text);" title={fileName}>
            {fileName}
          </p>
          <p class="text-[11px] leading-relaxed" style="color: var(--pin-text-muted);">
            {strings.saveDialogWorkingCopyNote}
          </p>
        </div>
      </div>

      <button
        type="button"
        disabled={busy}
        aria-label={strings.close}
        onclick={onCancel}
        class="w-7 h-7 pin-btn-ghost shrink-0"
      >
        <Icon name="close" size={14} />
      </button>
    </div>

    {#if isReadOnly}
      <div
        class="px-3 py-2 rounded-lg border flex items-center gap-2 text-[11px]"
        style="background-color: var(--pin-amber-soft); border-color: var(--pin-amber-border); color: var(--pin-amber);"
      >
        <Icon name="alert" size={14} class="shrink-0" />
        <span>{strings.saveReadOnlyWarning}</span>
      </div>
    {/if}

    {#if warning}
      <div
        class="px-3 py-2 rounded-lg border flex items-start gap-2 text-[11px] leading-relaxed"
        style="background-color: var(--pin-amber-soft); border-color: var(--pin-amber-border); color: var(--pin-amber);"
      >
        <Icon name="alert" size={14} class="shrink-0 mt-0.5" />
        <span>{warning}</span>
      </div>
    {/if}

    <div class="pin-card-group overflow-hidden">
      <!-- Option 1: Replace Original -->
      <button
        type="button"
        disabled={busy || isReadOnly}
        onclick={() => void onReplaceOriginal()}
        class="w-full px-3.5 py-2.5 flex items-start gap-2.5 text-start cursor-pointer transition-colors hover:bg-[var(--pin-hover)] disabled:opacity-45 disabled:cursor-not-allowed border-b"
        style="border-color: var(--pin-border-subtle);"
      >
        <span
          class="w-7 h-7 rounded-md shrink-0 inline-flex items-center justify-center mt-0.5"
          style="background-color: var(--pin-accent-soft); color: var(--pin-accent-text);"
        >
          <Icon name="save" size={14} />
        </span>
        <span class="min-w-0 flex-1 space-y-0.5">
          <span class="block text-xs font-semibold" style="color: var(--pin-text);">
            {strings.saveReplaceOriginal}
          </span>
          <!-- It promises a backup, which a file with a warning may not get. -->
          {#if !warning}
            <span class="block text-[11px] leading-snug" style="color: var(--pin-text-muted);">
              {strings.saveReplaceOriginalDesc}
            </span>
          {/if}
        </span>
      </button>

      <!-- Option 2: Save As New File -->
      <button
        type="button"
        disabled={busy}
        onclick={() => void onSaveAsNewFile()}
        class="w-full px-3.5 py-2.5 flex items-start gap-2.5 text-start cursor-pointer transition-colors hover:bg-[var(--pin-hover)] disabled:opacity-45 border-b"
        style="border-color: var(--pin-border-subtle);"
      >
        <span
          class="w-7 h-7 rounded-md shrink-0 inline-flex items-center justify-center mt-0.5"
          style="background-color: var(--pin-control-bg); color: var(--pin-text);"
        >
          <Icon name="file" size={14} />
        </span>
        <span class="min-w-0 flex-1 space-y-0.5">
          <span class="block text-xs font-semibold" style="color: var(--pin-text);">
            {strings.saveAsNewFile}
          </span>
          <span class="block text-[11px] leading-snug" style="color: var(--pin-text-muted);">
            {strings.saveAsNewFileDesc}
          </span>
        </span>
      </button>

      <!-- Option 3: Save / Export in Another Format -->
      {#if exportFormats.length > 0}
      <div class="px-3.5 py-2.5 flex flex-col gap-2">
        <div class="flex items-start gap-2.5">
          <span
            class="w-7 h-7 rounded-md shrink-0 inline-flex items-center justify-center mt-0.5"
            style="background-color: var(--pin-control-bg); color: var(--pin-text);"
          >
            <Icon name="export" size={14} />
          </span>
          <div class="min-w-0 flex-1 space-y-0.5">
            <div class="text-xs font-semibold" style="color: var(--pin-text);">
              {strings.saveExportFormat}
            </div>
            <div class="text-[11px] leading-snug" style="color: var(--pin-text-muted);">
              {strings.saveExportFormatDesc}
            </div>
          </div>
        </div>

        {#if exportFormats.length > 0}
          <div class="flex items-center justify-between gap-2 ps-9">
            <div class="flex items-center gap-1 flex-wrap">
              {#each exportFormats as choice (choice.ext)}
                <button
                  type="button"
                  disabled={busy}
                  aria-pressed={selectedExportExt === choice.ext}
                  onclick={() => (selectedExportExt = choice.ext)}
                  class={`h-6 px-2 rounded text-[11px] mono-data font-medium cursor-pointer border transition-colors ${
                    selectedExportExt === choice.ext ? 'pin-btn-active' : 'pin-btn-ghost'
                  }`}
                  style={selectedExportExt === choice.ext
                    ? ''
                    : 'border-color: var(--pin-border-subtle);'}
                >
                  {choice.label}
                </button>
              {/each}
            </div>

            <button
              type="button"
              disabled={busy || !selectedExportExt}
              onclick={() => void onExportFormat(selectedExportExt)}
              class="h-7 px-3 rounded-md font-semibold cursor-pointer shrink-0 disabled:opacity-45"
              style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
            >
              {strings.saveExportFormat}
            </button>
          </div>
        {/if}
      </div>
      {/if}
    </div>

    <div class="flex items-center justify-between gap-2 pt-0.5">
      <span class="text-[10.5px]" style="color: var(--pin-text-subtle);">
        {strings.saveDirectModeHint}
      </span>
      <button
        type="button"
        disabled={busy}
        onclick={onCancel}
        class="h-7 px-3 pin-btn-surface shrink-0"
      >
        {strings.cancel}
      </button>
    </div>
  </div>
</dialog>
