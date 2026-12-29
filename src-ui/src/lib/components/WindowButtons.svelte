<script lang="ts">
  import type { UiStrings } from '../i18n';
  import type { WindowStateInfo } from '../types';
  import Icon from './Icon.svelte';

  interface Props {
    strings: UiStrings;
    windowState: WindowStateInfo;
    onMinimize: () => void;
    onToggleMaximize: () => void;
    onToggleFullscreen: () => void;
    onCloseWindow: () => void;
  }

  let { strings, windowState, onMinimize, onToggleMaximize, onToggleFullscreen, onCloseWindow }: Props = $props();
</script>

<div class="flex items-center h-full shrink-0" role="group" aria-label={strings.windowControlsLabel}>
  {#if windowState.isFullscreen}
    <button
      type="button"
      onclick={onToggleFullscreen}
      aria-label={strings.exitFullscreen}
      title={strings.exitFullscreen}
      class="h-full w-[42px] max-[480px]:w-[34px] rounded-none inline-flex items-center justify-center cursor-pointer transition-colors hover:bg-[var(--pin-hover)]"
      style="color: var(--pin-accent-text);"
    >
      <Icon name="exitFullscreen" size={13} strokeWidth={1.35} />
    </button>
  {/if}

  <button
    type="button"
    onclick={onMinimize}
    aria-label={strings.minimize}
    title={strings.minimize}
    class="h-full w-[42px] max-[480px]:w-[34px] rounded-none inline-flex items-center justify-center cursor-pointer transition-colors hover:bg-[var(--pin-hover)] hover:text-[var(--pin-text)]"
    style="color: var(--pin-text-muted);"
  >
    <Icon name="minimize" size={13} strokeWidth={1.35} />
  </button>

  <button
    type="button"
    onclick={onToggleMaximize}
    aria-label={windowState.isMaximized ? strings.restore : strings.maximize}
    title={windowState.isMaximized ? strings.restore : strings.maximize}
    class="h-full w-[42px] max-[480px]:w-[34px] rounded-none inline-flex items-center justify-center cursor-pointer transition-colors hover:bg-[var(--pin-hover)] hover:text-[var(--pin-text)]"
    style="color: var(--pin-text-muted);"
  >
    <Icon name={windowState.isMaximized ? 'restore' : 'maximize'} size={12} strokeWidth={1.35} />
  </button>

  <button
    type="button"
    onclick={onCloseWindow}
    aria-label={strings.close}
    title={strings.close}
    class="h-full w-[42px] max-[480px]:w-[34px] rounded-none inline-flex items-center justify-center cursor-pointer transition-colors hover:bg-[#e81123] hover:text-white"
    style="color: var(--pin-text-muted);"
  >
    <Icon name="close" size={13} strokeWidth={1.35} />
  </button>
</div>
