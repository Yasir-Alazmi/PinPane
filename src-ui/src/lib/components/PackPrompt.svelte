<script lang="ts">
  import type { UiStrings } from '../i18n';
  import type { PackProgressEvent, PackStatusInfo } from '../types';
  import Icon from './Icon.svelte';

  interface Props {
    strings: UiStrings;
    prompt: { packId: string; mode: 'required' | 'disabled'; errorMessage: string | null };
    pack: PackStatusInfo | null;
    progress: PackProgressEvent | null;
    resolving: boolean;
    onResolve: () => void;
    onManage: () => void;
    onClose: () => void;
  }

  let { strings, prompt, pack, progress, resolving, onResolve, onManage, onClose }: Props = $props();

  const title = $derived(strings.packCatalogInfo(prompt.packId).title);
  const busy = $derived(resolving || pack?.state === 'downloading');
  const percent = $derived(
    progress && progress.totalBytes && progress.totalBytes > 0
      ? Math.min(100, Math.round((progress.downloadedBytes / progress.totalBytes) * 100))
      : null,
  );

  function formatCompactMb(bytes: number | null | undefined): string {
    if (bytes === null || bytes === undefined || !Number.isFinite(bytes) || bytes <= 0) return '0 MB';
    if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }
</script>

<div
  class="shrink-0 px-3 py-2 border-b text-xs flex flex-col gap-2"
  style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-text);"
>
  <div class="flex flex-wrap items-center justify-between gap-2.5">
    <div class="flex items-start gap-2 min-w-0 flex-1">
      <span class="mt-0.5 shrink-0" style="color: var(--pin-accent-text);">
        <Icon name="packs" size={15} />
      </span>
      <div class="min-w-0 space-y-0.5">
        <div class="font-semibold flex flex-wrap items-center gap-1.5" style="color: var(--pin-accent-text);">
          <span>
            {prompt.mode === 'required'
              ? strings.packPromptRequiredTitle(title)
              : strings.packPromptDisabledTitle(title)}
          </span>
          {#if pack?.downloadBytes && prompt.mode === 'required'}
            <span
              class="px-1.5 py-0.5 rounded mono-data text-[10px] border"
              style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text-muted);"
            >
              {formatCompactMb(pack.downloadBytes)}
            </span>
          {/if}
        </div>
        <p class="text-[11px] leading-snug" style="color: var(--pin-text-muted);">
          {prompt.mode === 'required'
            ? strings.packPromptRequiredDesc
            : strings.packPromptDisabledDesc}
        </p>
      </div>
    </div>

    <div class="flex items-center gap-1.5 shrink-0">
      <button
        type="button"
        disabled={busy}
        onclick={onResolve}
        class="h-7 px-3 rounded-md inline-flex items-center gap-1.5 font-semibold cursor-pointer disabled:opacity-50"
        style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
      >
        <Icon name={prompt.mode === 'required' ? 'download' : 'check'} size={12} />
        <span>
          {busy
            ? strings.packPromptInstallingBtn
            : prompt.mode === 'required'
              ? strings.packPromptInstallBtn
              : strings.packPromptEnableBtn}
        </span>
      </button>
      {#if prompt.mode === 'disabled'}
        <button
          type="button"
          onclick={onManage}
          class="h-7 px-2.5 rounded-md border text-[11px] font-medium cursor-pointer hover:bg-[var(--pin-hover)]"
          style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
        >
          {strings.packPromptManageBtn}
        </button>
      {/if}
      {#if !busy}
        <button
          type="button"
          onclick={onClose}
          aria-label={strings.close}
          class="w-7 h-7 pin-btn-ghost shrink-0"
        >
          <Icon name="close" size={13} />
        </button>
      {/if}
    </div>
  </div>

  {#if busy || (progress && progress.phase !== 'ready' && progress.phase !== 'error')}
    <div class="space-y-1">
      <div class="flex items-center justify-between text-[10.5px]" style="color: var(--pin-accent-text);">
        <span>
          {#if progress}
            {strings.packProgressStatus(
              progress.phase,
              formatCompactMb(progress.downloadedBytes),
              progress.totalBytes ? formatCompactMb(progress.totalBytes) : null,
            )}
          {:else}
            {strings.packProgressPhaseLabel('downloading')}
          {/if}
        </span>
        {#if percent !== null}
          <span class="mono-data font-semibold">{percent}%</span>
        {/if}
      </div>
      <div class="w-full h-1.5 rounded-full overflow-hidden" style="background-color: var(--pin-canvas);">
        <div
          class="h-full transition-all"
          style={`width: ${percent ?? 35}%; background-color: var(--pin-accent);`}
        ></div>
      </div>
    </div>
  {/if}

  {#if prompt.errorMessage}
    <div class="text-[11px] font-medium" style="color: var(--pin-danger);">
      {prompt.errorMessage}
    </div>
  {/if}
</div>
