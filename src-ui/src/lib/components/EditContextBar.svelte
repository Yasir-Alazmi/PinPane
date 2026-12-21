<script lang="ts">
  import type { UiStrings } from '../i18n';
  import type { TabEditEntry } from '../stores/editState.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    format: string;
    editState: TabEditEntry;
    strings: UiStrings;
    isRtl: boolean;
    hasEditor?: boolean;
    onExitEdit?: () => void;
    onUndo?: () => void;
    onRedo?: () => void;
    onSave?: () => void;
    onSaveAs?: () => void;
    onDiscardAndExit: () => void;
    onKeepEditing: () => void;
    onSaveAndExit?: () => void;
  }

  let {
    format,
    editState,
    strings,
    isRtl,
    hasEditor = false,
    onExitEdit,
    onUndo,
    onRedo,
    onSave,
    onSaveAs,
    onDiscardAndExit,
    onKeepEditing,
    onSaveAndExit,
  }: Props = $props();

  let editorActive = $derived(hasEditor || editState.hasEditor);
</script>

{#if editState.editMode}
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    class="h-[34px] shrink-0 px-2.5 border-b border-s-[3px] flex items-center justify-between gap-2 text-[11px] select-none overflow-x-auto no-scrollbar"
    style={editState.dirtyConfirmOpen
      ? 'background-color: var(--pin-amber-soft); border-bottom-color: var(--pin-amber-border); border-inline-start-color: var(--pin-amber); color: var(--pin-text);'
      : 'background-color: var(--pin-accent-soft); border-bottom-color: var(--pin-accent-border); border-inline-start-color: var(--pin-accent); color: var(--pin-text);'}
  >
    {#if editState.dirtyConfirmOpen}
      <div class="flex items-center justify-between gap-2 w-full">
        <span class="font-semibold truncate" style="color: var(--pin-amber);">
          {strings.unsavedChanges}
        </span>
        <div class="flex items-center gap-1.5 shrink-0">
          {#if onSaveAndExit}
            <button
              type="button"
              disabled={editState.saving}
              onclick={onSaveAndExit}
              class="h-6 px-2.5 rounded-md font-semibold cursor-pointer disabled:opacity-50"
              style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
            >
              {editState.saving ? strings.savingLabel : strings.saveAndSwitch}
            </button>
          {/if}
          <button
            type="button"
            disabled={editState.saving}
            onclick={onDiscardAndExit}
            class="h-6 px-2.5 rounded-md font-semibold cursor-pointer disabled:opacity-50"
            style="background-color: var(--pin-danger-soft); color: var(--pin-danger);"
          >
            {strings.discardChanges}
          </button>
          <button
            type="button"
            disabled={editState.saving}
            onclick={onKeepEditing}
            class="h-6 px-2 pin-btn-ghost disabled:opacity-50"
          >
            {strings.keepEditing}
          </button>
        </div>
      </div>
    {:else}
      <div class="flex items-center gap-2 min-w-0">
        {#if editorActive}
          <span
            class="px-1.5 py-0.5 rounded font-semibold mono-data text-[10px] shrink-0 inline-flex items-center gap-1"
            style={editState.isDirty
              ? 'background-color: var(--pin-amber); color: var(--pin-amber-contrast);'
              : 'background-color: var(--pin-accent); color: var(--pin-accent-contrast);'}
          >
            <Icon name="edit" size={10} />
            <span>{editState.isDirty ? strings.unsavedBadge : strings.workingCopyBadge}</span>
          </span>
          <span
            class="truncate font-medium"
            style="color: var(--pin-text);"
            title={strings.workingCopyEditingHint(format)}
          >
            {strings.workingCopyEditingHint(format)}
          </span>
        {:else}
          <span
            class="px-1.5 py-0.5 rounded font-semibold mono-data text-[10px] shrink-0 inline-flex items-center gap-1"
            style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
          >
            <Icon name="edit" size={10} />
            <span>{strings.editBadge}</span>
          </span>
          <span
            class="truncate font-medium"
            style="color: var(--pin-text);"
            title={strings.editModeReadyNotice(format)}
          >
            {strings.editModeReadyNotice(format)}
          </span>
        {/if}
      </div>

      <div class="flex items-center gap-1.5 shrink-0">
        {#if editorActive}
          <button
            type="button"
            disabled={!editState.canUndo || editState.saving}
            onclick={() => onUndo?.()}
            aria-label={strings.undoLabel}
            title={strings.undoLabel}
            class="h-6 px-1.5 pin-btn-ghost disabled:opacity-40"
          >
            <Icon name="undo" size={12} />
          </button>
          <button
            type="button"
            disabled={!editState.canRedo || editState.saving}
            onclick={() => onRedo?.()}
            aria-label={strings.redoLabel}
            title={strings.redoLabel}
            class="h-6 px-1.5 pin-btn-ghost disabled:opacity-40"
          >
            <Icon name="redo" size={12} />
          </button>
          <button
            type="button"
            disabled={editState.saving || !editState.isDirty}
            onclick={() => onSave?.()}
            title={`${strings.saveChanges} (Ctrl+S)`}
            class="h-6 px-2.5 rounded-md inline-flex items-center gap-1 font-semibold border cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed transition-colors"
            style={editState.isDirty
              ? 'background-color: var(--pin-accent); border-color: var(--pin-accent); color: var(--pin-accent-contrast);'
              : 'background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);'}
          >
            <Icon name="save" size={11} />
            <span>
              {editState.saving
                ? strings.savingLabel
                : editState.capabilities?.canSaveInPlace === false
                  ? strings.saveAsCopy
                  : strings.saveChanges}
            </span>
          </button>
          {#if onSaveAs}
            <button
              type="button"
              disabled={editState.saving}
              onclick={() => onSaveAs?.()}
              title={`${strings.saveAsCopy} (Ctrl+Shift+S)`}
              class="h-6 px-2 rounded-md inline-flex items-center gap-1 font-medium border cursor-pointer disabled:opacity-45 hover:bg-[var(--pin-hover)]"
              style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
            >
              <Icon name="export" size={11} />
              <span class="hidden sm:inline">{strings.saveAsCopy}</span>
            </button>
          {/if}
        {/if}
        <button
          type="button"
          disabled={editState.saving}
          onclick={() => (onExitEdit ? onExitEdit() : onDiscardAndExit())}
          title={strings.returnToReadMode}
          class="h-6 px-2.5 rounded-md inline-flex items-center gap-1 font-semibold border cursor-pointer transition-colors hover:bg-[var(--pin-hover)] disabled:opacity-45"
          style="background-color: var(--pin-canvas); border-color: var(--pin-accent-border); color: var(--pin-accent-text);"
        >
          <Icon name="lock" size={11} />
          <span>{strings.exitEditMode}</span>
        </button>
      </div>
    {/if}
  </div>
{/if}
