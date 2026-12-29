<script lang="ts">
  import type { UiStrings } from '../i18n';
  import type { RecentFileEntry } from '../types';
  import Icon from './Icon.svelte';

  interface Props {
    strings: UiStrings;
    recentFiles: RecentFileEntry[];
    onPickFile: () => void;
    onOpenPath: (path: string) => void;
    onClearRecent: () => void;
  }

  let { strings, recentFiles, onPickFile, onOpenPath, onClearRecent }: Props = $props();

  function parentHint(fullPath: string): string {
    const normalized = fullPath.replaceAll('\\', '/');
    const parts = normalized.split('/').filter(Boolean);
    if (parts.length <= 1) return '';
    return parts.slice(Math.max(0, parts.length - 3), parts.length - 1).join('/');
  }
</script>

<div class="h-full w-full flex items-center justify-center p-4 overflow-y-auto" style="background-color: var(--pin-canvas);">
  <div class="max-w-[440px] w-full flex flex-col items-center text-center gap-4">
    <div class="flex flex-col items-center gap-1.5">
      <div
        class="w-11 h-11 rounded-xl border flex items-center justify-center"
        style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);"
      >
        <Icon name="pinpane" size={22} />
      </div>
      <h1 class="text-lg font-bold tracking-tight">{strings.appName}</h1>
      <p class="text-xs leading-snug max-w-[360px]" style="color: var(--pin-text-muted);">
        {strings.welcomeSubtitle}
      </p>
    </div>

    <!-- Primary Drop & Open Card -->
    <div
      class="w-full rounded-xl border border-dashed px-4 py-5 flex flex-col items-center gap-2.5"
      style="background-color: var(--pin-surface); border-color: var(--pin-border);"
    >
      <span style="color: var(--pin-accent-text);">
        <Icon name="upload" size={20} />
      </span>
      <div class="text-xs font-semibold">{strings.dropCueTitle}</div>
      <p class="text-[11px]" style="color: var(--pin-text-subtle);">
        {strings.dropCueSubtitle}
      </p>
      <button
        type="button"
        onclick={onPickFile}
        class="mt-1 h-8 px-4 rounded-lg text-xs font-semibold inline-flex items-center gap-1.5 cursor-pointer transition-opacity hover:opacity-95"
        style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
      >
        <Icon name="plus" size={14} />
        <span>{strings.openFile}</span>
        <span class="mono-data text-[10px] opacity-80">Ctrl+O</span>
      </button>
      <div class="text-[10.5px] pt-1" style="color: var(--pin-text-subtle);">
        {strings.supportedSummary}
      </div>
    </div>

    <!-- Recent Files (Max 5) -->
    {#if recentFiles.length > 0}
      <div class="w-full text-start space-y-1.5">
        <div class="flex items-center justify-between px-1 text-[11px]">
          <span class="inline-flex items-center gap-1.5 font-semibold" style="color: var(--pin-text-muted);">
            <Icon name="history" size={12} />
            <span>{strings.recentFiles}</span>
          </span>
          <button
            type="button"
            onclick={onClearRecent}
            class="text-[10.5px] cursor-pointer hover:underline"
            style="color: var(--pin-text-subtle);"
          >
            {strings.clearRecent}
          </button>
        </div>
        <div class="pin-card-group overflow-hidden">
          {#each recentFiles as recent (recent.path)}
            <button
              type="button"
              onclick={() => onOpenPath(recent.path)}
              title={recent.path}
              class="w-full px-3 py-1.5 flex items-center justify-between gap-2 text-start text-xs cursor-pointer transition-colors hover:bg-[var(--pin-hover)]"
            >
              <span class="flex items-center gap-2 min-w-0">
                <span
                  class="mono-data text-[9.5px] font-semibold px-1.5 py-0.5 rounded shrink-0"
                  style="background-color: var(--pin-control-bg); color: var(--pin-text-muted);"
                >
                  {recent.format.slice(0, 3).toUpperCase()}
                </span>
                <span class="truncate font-medium" style="color: var(--pin-text);">
                  {recent.title}
                </span>
              </span>
              <span class="truncate text-[10.5px] mono-data max-w-36" style="color: var(--pin-text-subtle);">
                {parentHint(recent.path)}
              </span>
            </button>
          {/each}
        </div>
      </div>
    {/if}
  </div>
</div>
