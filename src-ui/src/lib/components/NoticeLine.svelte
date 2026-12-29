<script lang="ts">
  import type { UiStrings } from '../i18n';
  import Icon from './Icon.svelte';

  interface Props {
    strings: UiStrings;
    notice: { text: string; tone: 'error' | 'info' };
    onDismiss: () => void;
  }

  let { strings, notice, onDismiss }: Props = $props();
</script>

<div
  role={notice.tone === 'error' ? 'alert' : 'status'}
  class="shrink-0 px-3 py-1.5 border-b text-xs flex items-center justify-between gap-2"
  style={notice.tone === 'info'
    ? 'background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);'
    : 'background-color: var(--pin-danger-soft); border-color: var(--pin-danger); color: var(--pin-danger);'}
>
  <span class="inline-flex items-center gap-1.5 min-w-0">
    <Icon name={notice.tone === 'info' ? 'check' : 'alert'} size={13} class="shrink-0" />
    <span class="truncate font-medium" title={notice.text}>{notice.text}</span>
  </span>
  <button type="button" onclick={onDismiss} aria-label={strings.close} class="cursor-pointer shrink-0">
    <Icon name="close" size={13} />
  </button>
</div>
