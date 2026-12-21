<script lang="ts">
  import type { UiStrings } from '../i18n';
  import type { OpenTab } from '../types';
  import Icon from './Icon.svelte';

  interface Props {
    open: boolean;
    dirtyTabs: OpenTab[];
    canSaveDirectly: boolean;
    strings: UiStrings;
    isRtl: boolean;
    onCancel: () => void;
    onDiscardAll: () => void;
    onSaveSelected?: (docIds: string[]) => Promise<void> | void;
  }

  let {
    open,
    dirtyTabs,
    canSaveDirectly,
    strings,
    isRtl,
    onCancel,
    onDiscardAll,
    onSaveSelected,
  }: Props = $props();

  let dialogRef = $state<HTMLDialogElement | null>(null);
  let selectedIds = $state<Record<string, boolean>>({});
  let busy = $state(false);

  $effect(() => {
    const dlg = dialogRef;
    if (!dlg) return;
    if (open) {
      const init: Record<string, boolean> = {};
      for (const t of dirtyTabs) init[t.meta.id] = true;
      selectedIds = init;
      if (!dlg.open) dlg.showModal();
    } else if (dlg.open) {
      dlg.close();
    }
  });

  async function handleSaveAction() {
    if (!onSaveSelected || busy) return;
    busy = true;
    try {
      const ids = dirtyTabs.filter((t) => selectedIds[t.meta.id]).map((t) => t.meta.id);
      await onSaveSelected(ids);
    } finally {
      busy = false;
    }
  }
</script>

<dialog
  bind:this={dialogRef}
  aria-labelledby="pinpane-unsaved-title"
  oncancel={(e) => {
    e.preventDefault();
    if (!busy) onCancel();
  }}
  class="m-auto p-0 border-0 max-w-[420px] w-[92vw] rounded-2xl overflow-hidden"
>
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    class="w-full flex flex-col rounded-2xl border p-4 gap-3 text-xs"
    style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text); box-shadow: var(--pin-shadow);"
  >
    <div class="flex items-start gap-2.5">
      <span
        class="w-8 h-8 rounded-lg shrink-0 inline-flex items-center justify-center"
        style="background-color: var(--pin-amber-soft); color: var(--pin-amber);"
      >
        <Icon name="info" size={16} />
      </span>
      <div class="min-w-0 flex-1 space-y-1">
        <h2 id="pinpane-unsaved-title" class="text-sm font-semibold leading-snug">
          {dirtyTabs.length === 1
            ? strings.unsavedTitleSingle(dirtyTabs[0].meta.title)
            : strings.unsavedTitleMulti(dirtyTabs.length)}
        </h2>
        <p class="text-[11.5px]" style="color: var(--pin-text-muted);">
          {strings.unsavedSubtitle}
        </p>
      </div>
    </div>

    {#if dirtyTabs.length > 1}
      <div class="pin-card-group max-h-40 overflow-y-auto">
        {#each dirtyTabs as t (t.meta.id)}
          <label class="px-3 py-2 flex items-center gap-2 cursor-pointer hover:bg-[var(--pin-hover)]">
            <input
              type="checkbox"
              checked={Boolean(selectedIds[t.meta.id])}
              onchange={(e) => {
                selectedIds = {
                  ...selectedIds,
                  [t.meta.id]: (e.currentTarget as HTMLInputElement).checked,
                };
              }}
            />
            <span class="truncate font-medium">{t.meta.title}</span>
          </label>
        {/each}
      </div>
    {/if}

    <div class="flex items-center justify-end gap-2 pt-1">
      <button
        type="button"
        disabled={busy}
        onclick={onCancel}
        class="h-8 px-3 pin-btn-surface"
      >
        {strings.cancel}
      </button>
      <button
        type="button"
        disabled={busy}
        onclick={onDiscardAll}
        class="h-8 px-3 rounded-lg font-semibold cursor-pointer"
        style="background-color: var(--pin-danger-soft); color: var(--pin-danger);"
      >
        {strings.dontSave}
      </button>
      {#if canSaveDirectly && onSaveSelected}
        <button
          type="button"
          disabled={busy || (dirtyTabs.length > 1 && !dirtyTabs.some((t) => selectedIds[t.meta.id]))}
          onclick={() => void handleSaveAction()}
          class="h-8 px-3.5 rounded-lg font-semibold cursor-pointer disabled:opacity-50"
          style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
        >
          {busy
            ? strings.savingLabel
            : dirtyTabs.length === 1
              ? strings.saveChanges
              : strings.saveSelected}
        </button>
      {/if}
    </div>
  </div>
</dialog>
