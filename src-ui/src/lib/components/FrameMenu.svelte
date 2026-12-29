<script lang="ts">
  import type { UiStrings } from '../i18n';
  import type { OverlayState, WindowPreset, WindowStateInfo } from '../types';
  import BarMenu from './BarMenu.svelte';
  import Icon, { type IconName } from './Icon.svelte';

  interface Props {
    from: HTMLElement;
    overlay: OverlayState;
    windowState: WindowStateInfo;
    /** Installed add-ons that have a newer version. */
    packUpdates: number;
    splitOn: boolean;
    customiseName: string;
    strings: UiStrings;
    isRtl: boolean;
    onClose: () => void;
    onCustomise?: () => void;
    onOpenFile: () => void;
    onAddFolder: () => void;
    onToggleSplit?: () => void;
    onAddons: () => void;
    onPreset: (preset: WindowPreset) => void;
    onOpacity: (value: number) => void;
    onToggleGhost: () => void;
    onToggleNoActivate: () => void;
    onToggleLanguage: () => void;
    onSettings: () => void;
  }

  let {
    from,
    overlay,
    windowState,
    packUpdates,
    splitOn,
    customiseName,
    strings,
    isRtl,
    onClose,
    onCustomise,
    onOpenFile,
    onAddFolder,
    onToggleSplit,
    onAddons,
    onPreset,
    onOpacity,
    onToggleGhost,
    onToggleNoActivate,
    onToggleLanguage,
    onSettings,
  }: Props = $props();

  /** Where the window stands on the screen, in a 16 by 12 picture. */
  const PRESETS: Array<[WindowPreset, { x: number; y: number; width: number; height: number }]> = [
    ['compact', { x: 8.5, y: 2, width: 5.5, height: 7 }],
    ['standard', { x: 3, y: 2.2, width: 10, height: 7.6 }],
    ['maximized', { x: 1.5, y: 1.5, width: 13, height: 9 }],
    ['sideRight', { x: 8, y: 1.5, width: 6.5, height: 9 }],
    ['sideLeft', { x: 1.5, y: 1.5, width: 6.5, height: 9 }],
    ['fullscreen', { x: 0.5, y: 0.5, width: 15, height: 11 }],
  ];

  let opacity = $derived(Math.round(overlay.opacity * 100));
</script>

{#snippet row(icon: IconName, name: string, act: () => void, note = '', on?: boolean)}
  <button
    type="button"
    class="row press"
    aria-pressed={on}
    onclick={() => {
      onClose();
      act();
    }}
  >
    <Icon name={icon} size={16} /><span>{name}</span>
    {#if note}<small dir="auto">{note}</small>{/if}
  </button>
{/snippet}

{#snippet toggle(icon: IconName, name: string, hint: string, on: boolean, act: () => void)}
  <label class="row press" title={hint}>
    <Icon name={icon} size={16} /><span>{name}</span>
    <button type="button" class="pin-switch" role="switch" aria-label={name} aria-checked={on} onclick={act}>
      <span class="pin-switch-thumb"></span>
    </button>
  </label>
{/snippet}

<BarMenu {from} wide={288} {isRtl} {onClose} aria-label={strings.openSettings} data-frame-menu>
  {#if onCustomise}{@render row('palette', customiseName, onCustomise)}{/if}
  {@render row('plus', strings.openFile, onOpenFile, 'Ctrl+O')}
  {@render row('folder', strings.home.addFolder, onAddFolder)}
  {#if onToggleSplit}
    {@render row('splitPane', strings.readBar.tools.split, onToggleSplit, 'Ctrl+\\', splitOn)}
  {/if}
  {@render row('packs', strings.packsMenuTitle, onAddons, packUpdates > 0 ? strings.packsUpdatesReady(packUpdates) : '')}

  <div class="group">{strings.windowPresets}</div>
  <div class="window" role="group" aria-label={strings.windowPresets}>
    {#each PRESETS as [preset, box] (preset)}
      <button
        type="button"
        data-preset={preset}
        class={windowState.activePreset === preset ? 'pin-btn-active' : 'pin-btn-surface'}
        title={`${strings.presets[preset].label} (${strings.presets[preset].hint})`}
        aria-label={strings.presets[preset].label}
        aria-pressed={windowState.activePreset === preset}
        onclick={() => {
          onClose();
          onPreset(preset);
        }}
      >
        <svg width="24" height="18" viewBox="0 0 16 12" fill="none" aria-hidden="true">
          <rect x="0.75" y="0.75" width="14.5" height="10.5" rx="1.5" stroke="currentColor" opacity="0.45" />
          <rect {...box} rx="1" fill="currentColor" />
        </svg>
      </button>
    {/each}
  </div>
  <label class="row press">
    <Icon name="opacity" size={16} /><span>{strings.opacity}</span>
    <input
      type="range"
      class="pin-slider"
      min="20"
      max="100"
      value={opacity}
      oninput={(event) => onOpacity(Number(event.currentTarget.value) / 100)}
    />
    <small class="mono-data">{opacity}%</small>
  </label>
  {@render toggle('ghost', strings.ghost, strings.ghostMode, overlay.ghostMode, onToggleGhost)}
  {@render toggle('focusLock', strings.noActivate, strings.noActivateHint, overlay.noActivate, onToggleNoActivate)}

  <div class="foot">
    {@render row('language', strings.languageSwitchShort, onToggleLanguage)}
    {@render row('settings', strings.allSettings, onSettings, 'Ctrl+,')}
  </div>
</BarMenu>

<style>
  small {
    flex-shrink: 0;
    color: var(--pin-text-subtle);
    font-size: 11.5px;
  }
  .window {
    display: grid;
    grid-template-columns: repeat(6, 1fr);
    gap: 4px;
    padding: 4px;
  }
  .group {
    margin-top: 6px;
    padding: 8px 10px 2px;
    border-top: 1px solid var(--pin-border-subtle);
    color: var(--pin-text-muted);
    font-size: 12px;
    font-weight: 600;
  }
  .window button {
    height: 34px;
  }
  input {
    width: 124px;
  }
  .foot {
    margin-top: 6px;
    padding-top: 6px;
    border-top: 1px solid var(--pin-border-subtle);
  }
</style>
