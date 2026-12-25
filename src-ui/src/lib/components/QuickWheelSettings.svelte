<script lang="ts">
  import type { UiStrings } from '../i18n';
  import type { PinPaneSettings } from '../types';
  import { isUsableWheelTrigger, mouseButtonToTrigger, wheelTriggerLabel } from '../wheelTrigger';

  interface Props {
    settings: PinPaneSettings;
    strings: UiStrings;
    onPatch: (patch: Partial<PinPaneSettings>) => Promise<void>;
  }

  let { settings, strings, onPatch }: Props = $props();

  type Flag =
    | 'wheelEnabled'
    | 'runInBackground'
    | 'explorerMenu'
    | 'startWithSystem'
    | 'wheelExtraFormats';

  let recording = $state(false);
  let refused = $state(false);

  const rows = $derived<Array<{ key: Flag; label: string; desc: string }>>([
    { key: 'wheelEnabled', label: strings.wheelEnabledLabel, desc: strings.wheelEnabledDesc },
    { key: 'runInBackground', label: strings.runInBackgroundLabel, desc: strings.runInBackgroundDesc },
    { key: 'explorerMenu', label: strings.explorerMenuLabel, desc: strings.explorerMenuDesc },
    { key: 'startWithSystem', label: strings.startWithSystemLabel, desc: strings.startWithSystemDesc },
    {
      key: 'wheelExtraFormats',
      label: strings.wheelExtraFormatsLabel,
      desc: strings.wheelExtraFormatsDesc,
    },
  ]);

  function record(trigger: number | null, ev: Event) {
    if (!recording) return;
    ev.preventDefault();
    ev.stopPropagation();
    if (trigger === null || !isUsableWheelTrigger(trigger)) {
      refused = true;
      return;
    }
    recording = false;
    refused = false;
    void onPatch({ wheelTrigger: trigger });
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

<!-- Capture phase: the dialog must not see the key that is being recorded. -->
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

{#snippet toggle(row: { key: Flag; label: string; desc: string })}
  <div class="p-3.5 flex items-center justify-between gap-4">
    <div>
      <div class="font-semibold">{row.label}</div>
      <div class="text-[11px]" style="color: var(--pin-text-subtle);">{row.desc}</div>
    </div>
    <button
      type="button"
      role="switch"
      aria-checked={settings[row.key]}
      aria-label={row.label}
      onclick={() => void onPatch({ [row.key]: !settings[row.key], wheelOfferSeen: true })}
      class="pin-switch"
    >
      <span class="pin-switch-thumb"></span>
    </button>
  </div>
{/snippet}

<section class="space-y-2">
  <h2
    class="text-[11px] font-semibold uppercase tracking-wider px-1"
    style="color: var(--pin-text-subtle);"
  >
    {strings.wheelSectionTitle}
  </h2>
  <div class="pin-card-group">
    {@render toggle(rows[0])}
    {#if settings.wheelEnabled}
      <div class="p-3.5 flex items-center justify-between gap-4">
        <div>
          <div class="font-semibold">{strings.wheelTriggerLabel}</div>
          <div class="text-[11px]" style="color: var(--pin-text-subtle);" aria-live="polite">
            {refused ? strings.wheelTriggerRefused : strings.wheelTriggerDesc}
          </div>
        </div>
        <button
          type="button"
          class="h-7 px-2.5 min-w-24 font-medium pin-btn-surface mono-data"
          aria-pressed={recording}
          aria-label={`${strings.wheelTriggerLabel}: ${wheelTriggerLabel(settings.wheelTrigger, strings)}`}
          onclick={() => {
            recording = !recording;
            refused = false;
          }}
          onblur={() => (recording = false)}
        >
          {recording ? strings.wheelTriggerPress : wheelTriggerLabel(settings.wheelTrigger, strings)}
        </button>
      </div>
      {@render toggle(rows[1])}
    {/if}
    {@render toggle(rows[2])}
    <!-- Applies to the wheel and to the right-click menu. -->
    {#if settings.wheelEnabled || settings.explorerMenu}
      {@render toggle(rows[4])}
    {/if}
    {@render toggle(rows[3])}
  </div>
</section>
