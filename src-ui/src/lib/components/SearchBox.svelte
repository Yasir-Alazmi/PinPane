<script lang="ts">
  import type { UiStrings } from '../i18n';
  import { setSearchFocusOverride } from '../ipc';
  import Icon from './Icon.svelte';

  interface Props {
    strings: UiStrings;
    belowChrome: boolean;
    query: string;
    input: HTMLInputElement | null;
    loading: boolean;
    total: number;
    current: number;
    onStep: (delta: number) => void;
    onClose: () => void;
  }

  let {
    strings,
    belowChrome,
    query = $bindable(),
    input = $bindable(),
    loading,
    total,
    current,
    onStep,
    onClose,
  }: Props = $props();
</script>

<div
  class={`fixed ${belowChrome ? 'top-[84px]' : 'top-2.5'} end-3 z-30 w-[min(360px,calc(100vw-24px))] rounded-xl px-2.5 py-1.5 flex items-center gap-1.5 text-xs pin-popover`}
  role="search"
  aria-label={strings.search}
>
  <Icon name="search" size={13} class="shrink-0 opacity-70" />
  <input
    bind:this={input}
    bind:value={query}
    onfocus={() => {
      void setSearchFocusOverride(true);
    }}
    onblur={() => {
      void setSearchFocusOverride(false);
    }}
    onkeydown={(e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        onStep(e.shiftKey ? -1 : 1);
      } else if (e.key === 'Escape') {
        e.preventDefault();
        onClose();
      }
    }}
    placeholder={strings.searchPlaceholder}
    aria-label={strings.searchPlaceholder}
    class="flex-1 min-w-0 bg-transparent text-xs focus:outline-none"
    style="color: var(--pin-text);"
  />

  {#if query.trim().length > 0}
    <span class="mono-data text-[10.5px] shrink-0" style="color: var(--pin-text-subtle);">
      {#if loading}
        {strings.searchSearching}
      {:else if total > 0}
        {strings.searchMatchOf(current, total)}
      {:else}
        {strings.searchNoResults}
      {/if}
    </span>
  {/if}

  <button
    type="button"
    disabled={total === 0}
    onclick={() => onStep(-1)}
    aria-label={strings.searchPrevMatch}
    title={strings.searchPrevMatch}
    class="w-6 h-6 pin-btn-ghost shrink-0"
  >
    <Icon name="chevronUp" size={13} />
  </button>
  <button
    type="button"
    disabled={total === 0}
    onclick={() => onStep(1)}
    aria-label={strings.searchNextMatch}
    title={strings.searchNextMatch}
    class="w-6 h-6 pin-btn-ghost shrink-0"
  >
    <Icon name="chevronDown" size={13} />
  </button>
  <button
    type="button"
    onclick={onClose}
    aria-label={strings.close}
    title={`${strings.close} (Esc)`}
    class="w-6 h-6 pin-btn-ghost shrink-0"
  >
    <Icon name="close" size={13} />
  </button>
</div>
