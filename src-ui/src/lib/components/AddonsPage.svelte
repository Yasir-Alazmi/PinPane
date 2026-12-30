<script lang="ts">
  import { onMount, type Snippet } from 'svelte';
  import type { AddonInfo, ResolvedLocale, UiStrings } from '../i18n';
  import type { PackProgressEvent, PackRuntimeState, PackStatusInfo } from '../types';
  import { isTauriRuntime, packGuideImages, packSamplePath } from '../ipc';
  import Icon from './Icon.svelte';

  interface Props {
    packs: PackStatusInfo[];
    progress: Record<string, PackProgressEvent | null>;
    refreshing: boolean;
    strings: UiStrings;
    locale: ResolvedLocale;
    /** The add-on whose own page is open; a file that needs one opens it first. */
    openId: string | null;
    /** The add-on's own settings, once it is installed. */
    options: Snippet<[string]>;
    onRefresh?: () => Promise<void>;
    onInstall?: (packId: string) => Promise<void>;
    onUninstall?: (packId: string) => Promise<void>;
    onSetEnabled?: (packId: string, enabled: boolean) => Promise<void>;
    onStop?: (packId: string) => Promise<void>;
    onOpenFile?: (path: string) => Promise<void>;
  }

  let {
    packs,
    progress,
    refreshing,
    strings,
    locale,
    openId = $bindable(),
    options,
    onRefresh,
    onInstall,
    onUninstall,
    onSetEnabled,
    onStop,
    onOpenFile,
  }: Props = $props();

  let tab = $state<'installed' | 'official' | 'community'>('installed');
  let busy = $state<Record<string, boolean>>({});
  let sampleFailed = $state(false);
  let heading = $state<HTMLElement | null>(null);

  const installed = $derived(packs.filter((p) => p.installed || p.state === 'downloading'));
  const official = $derived(packs.filter((p) => p.kind === 'sidecarBinary'));
  const upcoming = $derived(packs.filter((p) => p.kind === 'comingSoon'));
  const pack = $derived(packs.find((p) => p.id === openId) ?? null);
  const inCatalog = $derived(Boolean(pack?.remoteVersion));
  const pictures = $derived(
    openId && isTauriRuntime() && inCatalog
      ? packGuideImages(openId, locale).catch(() => [])
      : Promise.resolve<string[]>([]),
  );

  // The settings page starts this one afresh for each add-on.
  onMount(() => heading?.focus());

  function size(bytes: number): string {
    return `${(bytes / 1_000_000).toFixed(1)} MB`;
  }

  function badge(state: PackRuntimeState): string {
    if (state === 'error') {
      return 'background-color: var(--pin-danger-soft); border-color: var(--pin-danger); color: var(--pin-danger);';
    }
    if (state === 'notInstalled' || state === 'disabled') {
      return 'background-color: var(--pin-surface); border-color: var(--pin-border); color: var(--pin-text-muted);';
    }
    return 'background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);';
  }

  function facts(p: PackStatusInfo, info: AddonInfo): Array<[string, string]> {
    const rows: Array<[string, string]> = [];
    if (p.installed && p.installedBytes > 0) rows.push([strings.addonFactOnDisk, size(p.installedBytes)]);
    else if (p.downloadBytes) rows.push([strings.addonFactDownload, size(p.downloadBytes)]);
    if (info.memoryOpen) {
      rows.push([strings.addonFactMemoryClosed, strings.addonNothing]);
      rows.push([strings.addonFactMemoryOpen, info.memoryOpen]);
    }
    if (info.internet) rows.push([strings.addonFactInternet, info.internet]);
    if (info.access) rows.push([strings.addonFactAccess, info.access]);
    return rows;
  }

  async function run(id: string, action: Promise<void> | undefined) {
    if (!action) return;
    busy = { ...busy, [id]: true };
    try {
      await action;
    } finally {
      busy = { ...busy, [id]: false };
    }
  }

  async function trySample(id: string) {
    sampleFailed = false;
    try {
      await onOpenFile?.(await packSamplePath(id, locale));
    } catch {
      sampleFailed = true;
    }
  }
</script>

{#snippet row(p: PackStatusInfo)}
  {@const info = strings.packCatalogInfo(p.id)}
  <button
    type="button"
    onclick={() => (openId = p.id)}
    class="w-full px-1 py-2.5 flex items-center gap-3 text-start cursor-pointer hover:bg-[var(--pin-hover)]"
  >
    <span class="min-w-0 flex-1">
      <span class="block font-semibold">{info.title}</span>
      <span class="block text-[13px]" style="color: var(--pin-text-muted);">{info.summary}</span>
    </span>
    {#if p.updateAvailable}
      <span
        class="px-2 py-0.5 rounded-full text-xs font-semibold shrink-0"
        style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
      >
        {strings.packUpdateBtn}
      </span>
    {/if}
    <span
      class="px-2 py-0.5 rounded-full border text-xs font-semibold shrink-0"
      style={badge(p.state)}
    >
      {p.kind === 'comingSoon' ? strings.packComingSoonBadge : strings.packStateLabel(p.state)}
    </span>
    <Icon name={locale === 'ar' ? 'chevronLeft' : 'chevronRight'} size={13} class="shrink-0" />
  </button>
{/snippet}

{#if pack}
  {@const info = strings.packCatalogInfo(pack.id)}
  {@const rows = facts(pack, info)}
  {@const prog = progress[pack.id] ?? null}
  {@const installing = pack.state === 'downloading'}
  {@const working = Boolean(busy[pack.id]) || installing}
  {@const pct = prog?.totalBytes
    ? Math.min(100, Math.round((prog.downloadedBytes / prog.totalBytes) * 100))
    : null}

  <div class="detail">
  <button
    type="button"
    onclick={() => (openId = null)}
    class="own-back h-7 px-2.5 gap-1 text-[13px] font-medium pin-btn-surface"
  >
    <Icon name={locale === 'ar' ? 'chevronRight' : 'chevronLeft'} size={12} />
    <span>{strings.addonBack}</span>
  </button>

  <header class="flex flex-wrap items-start justify-between gap-3">
    <div class="min-w-0 flex-1 basis-60 space-y-1">
      <h1 bind:this={heading} tabindex="-1">{info.title}</h1>
      <p class="leading-relaxed" style="color: var(--pin-text-muted);">{info.desc}</p>
    </div>
    <div class="flex flex-wrap items-center gap-1.5 shrink-0">
      {#if pack.kind === 'comingSoon'}
        <span class="px-2 py-0.5 rounded-full border text-xs font-semibold" style={badge(pack.state)}>
          {strings.packComingSoonBadge}
        </span>
      {:else}
        {#if pack.kind === 'sidecarBinary' && (!pack.installed || pack.updateAvailable)}
          <button
            type="button"
            disabled={working}
            onclick={() => void run(pack.id, onInstall?.(pack.id))}
            class="h-8 px-4 rounded-lg inline-flex items-center gap-1.5 font-semibold cursor-pointer disabled:opacity-50"
            style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
          >
            <Icon name="download" size={13} />
            <span>
              {pack.installed ? `${strings.packUpdateBtn} (${pack.remoteVersion})` : strings.packInstallBtn}
            </span>
          </button>
        {/if}
        {#if pack.installed}
          {#if pack.state === 'running'}
            <button
              type="button"
              disabled={working}
              onclick={() => void run(pack.id, onStop?.(pack.id))}
              class="h-8 px-2.5 text-[13px] font-medium pin-btn-surface disabled:opacity-50"
            >
              {strings.packStopBtn}
            </button>
          {/if}
          {#if pack.kind === 'sidecarBinary'}
            <button
              type="button"
              disabled={working}
              onclick={() => void run(pack.id, onUninstall?.(pack.id))}
              class="h-8 px-2.5 text-[13px] font-medium pin-btn-surface disabled:opacity-50"
              style="color: var(--pin-danger);"
            >
              {strings.packUninstallBtn}
            </button>
          {/if}
          <button
            type="button"
            role="switch"
            disabled={working}
            aria-checked={pack.enabled}
            aria-label={`${pack.enabled ? strings.packDisableBtn : strings.packEnableBtn} ${info.title}`}
            onclick={() => void run(pack.id, onSetEnabled?.(pack.id, !pack.enabled))}
            class="pin-switch disabled:opacity-50"
          >
            <span class="pin-switch-thumb"></span>
          </button>
        {/if}
      {/if}
    </div>
  </header>

  {#if installing}
    <div class="space-y-1.5" role="status">
      <div class="flex justify-between text-[13px] font-medium" style="color: var(--pin-accent-text);">
        <span>
          {prog
            ? strings.packProgressStatus(
                prog.phase,
                size(prog.downloadedBytes),
                prog.totalBytes ? size(prog.totalBytes) : null,
              )
            : strings.packProgressPhaseLabel('downloading')}
        </span>
        {#if pct !== null}<span class="mono-data">{pct}%</span>{/if}
      </div>
      <div class="h-1.5 rounded-full overflow-hidden" style="background-color: var(--pin-chrome);">
        <div class="h-full" style={`width: ${pct ?? 35}%; background-color: var(--pin-accent);`}></div>
      </div>
    </div>
  {/if}

  {#if pack.error}
    <p
      role="alert"
      class="p-2.5 rounded-lg border break-words"
      style="background-color: var(--pin-danger-soft); border-color: var(--pin-danger); color: var(--pin-danger);"
    >
      {pack.error.includes('PACK_CATALOG_UNTRUSTED') ? strings.addonUntrusted : pack.error}
    </p>
  {/if}

  {#if info.steps && pack.kind === 'sidecarBinary' && pack.installed && pack.enabled}
    <div class="flex flex-wrap items-center gap-2">
      <button
        type="button"
        onclick={() => void trySample(pack.id)}
        class="h-8 px-3 gap-1.5 font-medium pin-btn-surface"
      >
        <Icon name="file" size={13} />
        <span>{strings.addonTrySample}</span>
      </button>
      {#if sampleFailed}
        <span role="alert" style="color: var(--pin-danger);">{strings.addonSampleFailed}</span>
      {/if}
    </div>
  {/if}

  <div class="wide">
    {#if pack.installed}<div>{@render options(pack.id)}</div>{/if}

    {#if pack.kind === 'comingSoon'}
      <p style="color: var(--pin-text-muted);">{strings.addonGuideLater}</p>
    {/if}

    {#if info.formats}
      <dl class="pin-card-group">
        {#each info.formats as [does, types] (does)}
          <div class="px-3.5 py-2 flex justify-between gap-4">
            <dt class="font-medium">{does}</dt>
            <dd class="text-end mono-data" dir="ltr">{types}</dd>
          </div>
        {/each}
      </dl>
    {/if}

  </div>

  {#if info.steps}
    <ol class="wide">
      {#each info.steps as step, i (i)}
        <li class="flex flex-col gap-1.5">
          <span class="leading-relaxed">
            <b class="mono-data" style="color: var(--pin-accent-text);">{i + 1}.</b>
            {step}
          </span>
          {#await pictures then urls}
            {#if urls[i]}
              <img
                src={urls[i]}
                alt=""
                class="w-full rounded-lg border"
                style="border-color: var(--pin-border);"
              />
            {/if}
          {/await}
        </li>
      {/each}
    </ol>
  {/if}

  <div class="wide">
    {#if info.shortcuts}
      <section class="space-y-2">
        <h3 class="font-semibold">{strings.addonShortcutsTitle}</h3>
        <dl class="pin-card-group">
          {#each info.shortcuts as [keys, action] (action)}
            <div class="px-3.5 py-2 flex items-center justify-between gap-4">
              <dt style="color: var(--pin-text-muted);">{action}</dt>
              <dd>
                <kbd
                  dir="ltr"
                  class="px-2 py-0.5 rounded-md border text-[13px] mono-data shrink-0"
                  style="background-color: var(--pin-chrome); border-color: var(--pin-border); color: var(--pin-text);"
                >{keys}</kbd>
              </dd>
            </div>
          {/each}
        </dl>
      </section>
    {/if}

    <dl class="pin-card-group">
      {#each rows as [name, value] (name)}
        <div class="px-3.5 py-2 flex justify-between gap-4">
          <dt style="color: var(--pin-text-muted);">{name}</dt>
          <dd class="font-medium text-end"><bdi>{value}</bdi></dd>
        </div>
      {/each}
      {#if !info.formats}
        <div class="px-3.5 py-2 flex justify-between gap-4">
          <dt style="color: var(--pin-text-muted);">{strings.addonFactFormats}</dt>
          <dd class="font-medium text-end mono-data" dir="ltr">
            {pack.supportedExtensions.join(', ').toUpperCase()}
          </dd>
        </div>
      {/if}
    </dl>

    {#if info.notYet}
      <section class="space-y-1">
        <h3 class="font-semibold">{strings.addonNotYetTitle}</h3>
        <ul class="list-disc ps-4 space-y-0.5 leading-relaxed" style="color: var(--pin-text-muted);">
          {#each info.notYet as line (line)}<li>{line}</li>{/each}
        </ul>
      </section>
    {/if}
  </div>
  </div>
{:else}
  <div class="flex flex-wrap items-center justify-between gap-3">
    <h1 bind:this={heading} tabindex="-1">{strings.settings.sections.addons}</h1>
    <button
      type="button"
      disabled={refreshing}
      onclick={() => void onRefresh?.()}
      class="h-8 px-3 gap-1.5 font-medium pin-btn-surface shrink-0 disabled:opacity-50"
    >
      <Icon name="refresh" size={13} class={refreshing ? 'animate-spin' : ''} />
      <span>{refreshing ? strings.packsRefreshing : strings.packsRefreshBtn}</span>
    </button>
  </div>
  <div class="tabs" role="group" aria-label={strings.settings.sections.addons}>
    {#each [['installed', strings.addonsInstalled], ['official', strings.addonsOfficial], ['community', strings.addonsCommunity]] as const as [id, name] (id)}
      <button type="button" aria-pressed={tab === id} onclick={() => (tab = id)}>{name}</button>
    {/each}
  </div>
  {#if tab === 'installed'}
    <div class="list">
      <div class="px-1 py-2.5 flex items-center gap-3">
        <span class="min-w-0 flex-1">
          <span class="block font-semibold">{strings.addonsCore}</span>
          <span class="block text-[13px]" style="color: var(--pin-text-muted);">{strings.packsCoreBannerDesc}</span>
        </span>
        <Icon name="lock" size={14} class="shrink-0" />
      </div>
      {#each installed as p (p.id)}{@render row(p)}{/each}
    </div>
  {:else if tab === 'official'}
    <p class="note">{strings.addonsOfficialDesc}</p>
    <div class="list">
      {#each official as p (p.id)}{@render row(p)}{/each}
    </div>
    {#if upcoming.length > 0}
      <h2>{strings.packsUpcomingTitle}</h2>
      <div class="list">
        {#each upcoming as p (p.id)}{@render row(p)}{/each}
      </div>
    {/if}
  {:else}
    <h2>{strings.addonsCommunityTitle}</h2>
    <p class="note">{strings.addonsCommunityDesc}</p>
  {/if}
{/if}

<style>
  h1 {
    font-size: 22px;
    font-weight: 650;
    outline: none;
  }
  h2 {
    margin: 26px 0 4px;
    font-size: 15px;
    font-weight: 650;
  }
  .tabs {
    display: flex;
    gap: 4px;
    border-bottom: 1px solid var(--pin-border);
    margin: 10px 0 6px;
  }
  .tabs button {
    height: 40px;
    border-bottom: 2px solid transparent;
    padding: 0 14px;
    cursor: pointer;
  }
  .tabs button[aria-pressed='true'] {
    border-color: var(--pin-accent);
    font-weight: 600;
  }
  /* Side by side when the window is wide, one under the other when it is not. */
  .wide {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(430px, 100%), 1fr));
    gap: 16px 40px;
    align-items: start;
  }
  .wide:empty,
  .wide > div:empty {
    display: none;
  }
  .wide :global(h2:first-child) {
    margin-top: 0;
  }
  .list {
    columns: 2 430px;
    column-gap: 56px;
  }
  .list > :global(*) {
    break-inside: avoid;
  }
  .list > :global(*:not(:last-child)) {
    border-bottom: 1px solid var(--pin-border);
  }
  .note {
    max-width: 62ch;
    margin: 10px 0;
    color: var(--pin-text-muted);
    line-height: 1.6;
  }
  .detail > :global(* + *) {
    margin-top: 16px;
  }
  @media (max-width: 639px) {
    h1 {
      font-size: 19px;
    }
    .tabs button {
      padding: 0 10px;
    }
    /* The arrow in the window's own bar goes back one level. */
    .own-back {
      display: none;
    }
  }
</style>
