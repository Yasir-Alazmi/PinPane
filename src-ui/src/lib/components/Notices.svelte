<script lang="ts">
  import type { UiStrings } from '../i18n';
  import type { UpdateProgressEvent } from '../types';
  import Icon from './Icon.svelte';

  interface Props {
    strings: UiStrings;
    offerWheel: boolean;
    ghostMode: boolean;
    /** The version that waits to be installed. */
    updateVersion: string | null;
    installingUpdate: boolean;
    updateProgress: UpdateProgressEvent | null;
    notice: { text: string; tone: 'error' | 'info' } | null;
    onAnswerWheelOffer: (enabled: boolean) => void;
    onDisableGhost: () => void;
    onInstallUpdate: () => void;
    onDismissUpdate: () => void;
    onDismissNotice: () => void;
  }

  let {
    strings,
    offerWheel,
    ghostMode,
    updateVersion,
    installingUpdate,
    updateProgress,
    notice,
    onAnswerWheelOffer,
    onDisableGhost,
    onInstallUpdate,
    onDismissUpdate,
    onDismissNotice,
  }: Props = $props();
</script>

{#if offerWheel}
  <div
    class="shrink-0 px-3 py-1.5 text-xs flex flex-wrap items-center justify-between gap-2 border-b"
    style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border);"
  >
    <span>{strings.wheelOfferText}</span>
    <div class="flex items-center gap-1.5">
      <button
        type="button"
        class="h-7 px-2.5 font-medium pin-btn-surface"
        onclick={() => onAnswerWheelOffer(true)}
      >
        {strings.wheelOfferEnable}
      </button>
      <button
        type="button"
        class="h-7 px-2.5 pin-btn-surface"
        onclick={() => onAnswerWheelOffer(false)}
      >
        {strings.wheelOfferDismiss}
      </button>
    </div>
  </div>
{/if}

<!-- Ghost Mode Anti-Lockout Banner -->
{#if ghostMode}
  <div
    class="shrink-0 px-3 py-1 text-[11px] font-medium flex items-center justify-between gap-2 border-b"
    style="background-color: var(--pin-amber-soft); border-color: var(--pin-amber-border); color: var(--pin-amber);"
  >
    <span class="truncate">{strings.ghostBanner}</span>
    <button
      type="button"
      onclick={onDisableGhost}
      class="px-2 py-0.5 rounded font-semibold shrink-0 cursor-pointer"
      style="background-color: var(--pin-amber); color: var(--pin-amber-contrast);"
    >
      {strings.disableGhost}
    </button>
  </div>
{/if}

<!-- In-App Auto-Update Banner -->
{#if updateVersion}
  {@const dlPct =
    updateProgress && updateProgress.totalBytes && updateProgress.totalBytes > 0
      ? Math.min(100, Math.round((updateProgress.downloadedBytes / updateProgress.totalBytes) * 100))
      : null}
  <div
    class="shrink-0 px-3 py-1.5 text-[11px] font-medium flex flex-wrap items-center justify-between gap-2 border-b"
    style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);"
  >
    <div class="flex items-center gap-2 min-w-0">
      <Icon name="download" size={13} />
      <span class="truncate font-semibold">{strings.updateBannerReady(updateVersion)}</span>
      {#if installingUpdate && dlPct !== null}
        <span class="mono-data text-[10px]">({dlPct}%)</span>
      {/if}
    </div>
    <div class="flex items-center gap-1.5 shrink-0">
      <button
        type="button"
        disabled={installingUpdate}
        onclick={onInstallUpdate}
        class="px-2.5 py-0.5 rounded font-semibold cursor-pointer disabled:opacity-50"
        style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
      >
        {installingUpdate
          ? dlPct !== null
            ? strings.updateDownloadingPct(dlPct)
            : strings.installingUpdate
          : strings.updateNow}
      </button>
      {#if !installingUpdate}
        <button
          type="button"
          onclick={onDismissUpdate}
          class="px-2 py-0.5 rounded border cursor-pointer"
          style="background-color: var(--pin-chrome); border-color: var(--pin-border); color: var(--pin-text-muted);"
        >
          {strings.dismiss}
        </button>
      {/if}
    </div>
  </div>
{/if}

<!-- Error / Status Toast -->
{#if notice}
  <div
    class="shrink-0 px-3 py-1.5 border-b text-xs flex items-center justify-between gap-2"
    style={notice.tone === 'info'
      ? 'background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);'
      : 'background-color: var(--pin-danger-soft); border-color: var(--pin-danger); color: var(--pin-danger);'}
  >
    <span class="inline-flex items-center gap-1.5 min-w-0">
      {#if notice.tone === 'info'}
        <Icon name="check" size={13} class="shrink-0" />
      {:else}
        <Icon name="alert" size={13} class="shrink-0" />
      {/if}
      <span class="truncate font-medium">{notice.text}</span>
    </span>
    <button type="button" onclick={onDismissNotice} class="cursor-pointer shrink-0">
      <Icon name="close" size={13} />
    </button>
  </div>
{/if}
