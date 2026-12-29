<script lang="ts">
  import type { UiStrings } from '../i18n';
  import { isUsableWheelTrigger, mouseButtonToTrigger, wheelTriggerLabel } from '../wheelTrigger';

  interface Props {
    trigger: number;
    strings: UiStrings;
    onPick: (trigger: number) => void;
  }

  let { trigger, strings, onPick }: Props = $props();

  let recording = $state(false);
  let refused = $state(false);

  function record(pressed: number | null, ev: Event) {
    if (!recording) return;
    ev.preventDefault();
    ev.stopPropagation();
    if (pressed === null || !isUsableWheelTrigger(pressed)) {
      refused = true;
      return;
    }
    recording = false;
    refused = false;
    onPick(pressed);
  }

  function onKeydown(ev: KeyboardEvent) {
    if (!recording) return;
    if (ev.key === 'Escape') {
      ev.preventDefault();
      ev.stopPropagation();
      recording = false;
      refused = false;
      return;
    }
    // On Windows `keyCode` is the virtual-key code that Rust watches, whatever the layout.
    record(ev.keyCode, ev);
  }
</script>

<!-- Capture phase: the settings page must not see the key that is being recorded. -->
<svelte:window
  onkeydowncapture={onKeydown}
  onmousedowncapture={(ev) => {
    if (ev.button !== 0) record(mouseButtonToTrigger(ev.button), ev);
  }}
  onmouseupcapture={(ev) => {
    // The side buttons also mean "back" and "forward".
    if (ev.button > 2) ev.preventDefault();
  }}
/>

{#if refused}<span role="alert">{strings.wheelTriggerRefused}</span>{/if}
<button
  type="button"
  class="pin-btn-surface h-[34px] min-w-24 px-3 font-medium"
  aria-pressed={recording}
  aria-label={`${strings.settings.rows.wheelTrigger[0]}: ${wheelTriggerLabel(trigger, strings)}`}
  onclick={() => {
    recording = !recording;
    refused = false;
  }}
  onblur={() => (recording = false)}
>
  {recording ? strings.wheelTriggerPress : wheelTriggerLabel(trigger, strings)}
</button>

<style>
  span {
    color: var(--pin-danger);
    font-size: 13px;
  }
</style>
