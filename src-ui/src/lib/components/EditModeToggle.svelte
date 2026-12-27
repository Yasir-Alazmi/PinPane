<script lang="ts">
  import type { UiStrings } from '../i18n';
  import Icon from './Icon.svelte';

  interface Props {
    editMode: boolean;
    isDirty?: boolean;
    busy?: boolean;
    strings: UiStrings;
    onEnterEdit?: () => void;
    onRequestExitEdit?: () => void;
  }

  let {
    editMode,
    isDirty = false,
    busy = false,
    strings,
    onEnterEdit,
    onRequestExitEdit,
  }: Props = $props();
</script>

{#if onEnterEdit}
  <div
    class="pin-segmented h-[26px] shrink-0"
    role="group"
    aria-label={strings.editModeTooltip}
    title={strings.editModeTooltip}
  >
    <button
      type="button"
      disabled={busy}
      aria-pressed={!editMode}
      aria-label={strings.returnToReadMode}
      title={strings.returnToReadMode}
      onclick={() => {
        if (!busy && editMode) onRequestExitEdit?.();
      }}
      class={`pin-segmented-item h-[20px] px-1.5 sm:px-2 text-[11px] disabled:opacity-50 ${
        busy ? 'cursor-wait' : ''
      }`}
    >
      <Icon name="lock" size={11} />
      <span class="hidden min-[440px]:inline">{strings.readModeLabel}</span>
    </button>

    <button
      type="button"
      disabled={busy}
      aria-pressed={editMode}
      aria-label={editMode ? strings.returnToReadMode : strings.switchToEditMode}
      title={editMode ? strings.returnToReadMode : strings.switchToEditMode}
      onclick={() => {
        if (busy) return;
        if (editMode) {
          onRequestExitEdit?.();
        } else {
          onEnterEdit?.();
        }
      }}
      class={`pin-segmented-item h-[20px] px-1.5 sm:px-2 text-[11px] disabled:opacity-50 relative ${
        busy ? 'cursor-wait' : ''
      }`}
      style={editMode
        ? 'background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text); font-weight: 600;'
        : ''}
    >
      <Icon name="edit" size={11} class={busy ? 'animate-pulse' : ''} />
      <span class="hidden min-[440px]:inline">{strings.editModeLabel}</span>
      {#if isDirty}
        <span
          class="w-1.5 h-1.5 rounded-full inline-block shrink-0"
          style="background-color: var(--pin-amber);"
          aria-hidden="true"
        ></span>
      {/if}
    </button>
  </div>
{/if}
