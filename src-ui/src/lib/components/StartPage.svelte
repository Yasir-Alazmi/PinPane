<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import type { UiStrings } from '../i18n';
  import {
    dayText,
    describeFiles,
    folderOf,
    libraryFolders,
    listFolder,
    pickNewFolder,
    samePath,
    searchable,
    withoutExtension,
    type FolderListing,
    type LibraryFile,
    type LibraryFolder,
  } from '../library';
  import type { DocumentFormat, PinPaneSettings, RecentFileEntry } from '../types';
  import CustomiseStart from './CustomiseStart.svelte';
  import FileBadge from './FileBadge.svelte';
  import FileCard from './FileCard.svelte';
  import FilePicture from './FilePicture.svelte';
  import FolderView from './FolderView.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    strings: UiStrings;
    locale: string;
    settings: PinPaneSettings;
    recentFiles: RecentFileEntry[];
    /** Goes up each time the search key asks for the search box. */
    searchAsked: number;
    /** Opened from the settings to change how it looks. */
    customiseAsked: boolean;
    onPickFile: () => void;
    onOpenPath: (path: string) => void;
    onClearRecent: () => void;
    onUpdateSettings: (patch: Partial<PinPaneSettings>) => Promise<void>;
    onOpenPacks: () => void;
    onTypingFocusChange: (focused: boolean) => void;
  }

  let {
    strings,
    locale,
    settings,
    recentFiles,
    searchAsked,
    customiseAsked,
    onPickFile,
    onOpenPath,
    onClearRecent,
    onUpdateSettings,
    onOpenPacks,
    onTypingFocusChange,
  }: Props = $props();

  const MAX_FOUND = 50;
  const MIN_CARD = 124;
  const CARD_GAP = 20;
  const SHELF_ROWS = 2;
  const ANOTHER_FOLDER = '+';

  interface Found {
    name: string;
    path: string;
    format: DocumentFormat;
  }

  let words = $derived(strings.home);
  let folders = $state.raw<LibraryFolder[]>([]);
  let foldersLoaded = $state(false);
  /** The folder under the recent files: the chosen one, or the first that has something to show. */
  let shelf = $state.raw<{ folder: LibraryFolder; listing: FolderListing | null } | null>(null);
  let shelfWidth = $state(0);
  let onDisk = $state.raw(new Map<string, LibraryFile | null>());
  let view = $state.raw<'start' | 'recent' | LibraryFolder[]>('start');
  // svelte-ignore state_referenced_locally
  let customising = $state(customiseAsked);
  let query = $state('');
  let searchInput = $state<HTMLInputElement | null>(null);
  let searchFiles = $state.raw<LibraryFile[] | null>(null);

  let present = $derived(recentFiles.filter((file) => onDisk.get(file.path) !== null));
  let latest = $derived(settings.startShowRecent ? present.slice(0, settings.startRecentCount) : []);
  let hero = $derived(settings.startLayout === 'library' ? latest[0] : undefined);
  let shelfColumns = $derived(Math.max(3, Math.floor((shelfWidth + CARD_GAP) / (MIN_CARD + CARD_GAP))));
  let shelfFiles = $derived(
    [...(shelf?.listing?.files ?? [])].sort((a, b) => b.modifiedMs - a.modifiedMs).slice(0, shelfColumns * SHELF_ROWS),
  );
  let openFolder = $derived(Array.isArray(view) ? view.at(-1) : undefined);
  let found = $derived.by<Found[]>(() => {
    const parts = searchable(query).split(/\s+/).filter(Boolean);
    if (parts.length === 0) return [];
    const seen = new Set<string>();
    const all = [
      ...present.map((file) => ({ name: file.title, path: file.path, format: file.format })),
      ...(searchFiles ?? []),
    ];
    return all
      .filter((file) => {
        const key = file.path.replaceAll('\\', '/').toLowerCase();
        if (seen.has(key)) return false;
        seen.add(key);
        const name = searchable(file.name);
        return parts.every((part) => name.includes(part));
      })
      .slice(0, MAX_FOUND);
  });

  function folderName(folder: LibraryFolder): string {
    return folder.place ? words.places[folder.place] : folder.name;
  }

  function parentName(path: string): string {
    const known = folders.find((folder) => path.length > folder.path.length && samePath(path.slice(0, path.lastIndexOf(folder.path.includes('\\') ? '\\' : '/')), folder.path));
    return known ? folderName(known) : folderOf(path);
  }

  function note(file: RecentFileEntry): string {
    const place = parentName(file.path);
    return file.openedAt ? `${place} · ${dayText(file.openedAt, locale)}` : place;
  }

  function reached(file: RecentFileEntry): string {
    return file.page !== undefined && file.pageCount !== undefined && file.pageCount > 1
      ? words.reachedPage(file.page + 1, file.pageCount)
      : note(file);
  }

  /** A slow folder must not replace a newer choice. */
  let refreshes = 0;

  async function refresh() {
    const mine = ++refreshes;
    const paths = recentFiles.map((file) => file.path);
    void describeFiles(paths).then((files) => {
      onDisk = new Map(paths.map((path, at) => [path, files[at]]));
    });
    const read = await libraryFolders().catch(() => []);
    if (mine !== refreshes) return;
    folders = read;
    foldersLoaded = true;
    searchFiles = null;
    if (query) void readForSearch();
    const chosen = folders.find((folder) => settings.startFolder && samePath(folder.path, settings.startFolder));
    if (chosen) {
      const listing = await listFolder(chosen.path).catch(() => null);
      if (mine === refreshes) shelf = { folder: chosen, listing };
      return;
    }
    let empty: typeof shelf = null;
    for (const folder of folders) {
      if (folder.missing) continue;
      const listing = await listFolder(folder.path).catch(() => null);
      if (mine !== refreshes) return;
      if (listing && listing.files.length > 0) {
        shelf = { folder, listing };
        return;
      }
      empty ??= { folder, listing };
    }
    shelf = empty;
  }

  async function readForSearch() {
    const lists = await Promise.all(folders.map((f) => listFolder(f.path).catch(() => null)));
    searchFiles = lists.flatMap((list) => list?.files ?? []);
  }

  async function changeSettings(patch: Partial<PinPaneSettings>) {
    await onUpdateSettings(patch);
  }

  async function addFolder() {
    const next = await pickNewFolder(folders);
    if (next) await changeSettings({ libraryFolders: next });
  }

  async function chooseShelf(select: HTMLSelectElement) {
    const path = select.value;
    if (path !== ANOTHER_FOLDER) {
      await changeSettings({ startFolder: path || null });
      return;
    }
    select.value = settings.startFolder ?? '';
    const next = await pickNewFolder(folders);
    if (next) await changeSettings({ libraryFolders: next, startFolder: next.at(-1) ?? null });
  }

  function show(next: typeof view) {
    query = '';
    // While a folder is open, only that folder is read again.
    if (Array.isArray(view) && !Array.isArray(next)) void refresh();
    view = next;
  }

  onMount(() => () => onTypingFocusChange(false));

  // The folders can also change in the settings, which open over this page.
  let folderKey = $derived(JSON.stringify([settings.libraryFolders, settings.startFolder]));
  $effect(() => {
    void folderKey;
    untrack(() => void refresh());
  });

  $effect(() => {
    if (customiseAsked) customising = true;
  });

  $effect(() => {
    if (searchAsked === 0) return;
    // A folder has no search box.
    untrack(() => {
      if (Array.isArray(view)) show('start');
    });
    void tick().then(() => searchInput?.focus());
  });
</script>

<svelte:window onfocus={() => !Array.isArray(view) && void refresh()} />

{#snippet searchBox()}
  <div class="search" role="search">
    <Icon name="search" size={17} />
    <input
      bind:this={searchInput}
      bind:value={query}
      type="search"
      placeholder={words.searchHint}
      aria-label={words.searchHint}
      onfocus={() => onTypingFocusChange(true)}
      onblur={() => onTypingFocusChange(false)}
      oninput={() => {
        if (searchFiles === null) {
          searchFiles = [];
          void readForSearch();
        }
      }}
      onkeydown={(e) => {
        if (e.key === 'Enter' && found.length > 0) onOpenPath(found[0].path);
        else if (e.key === 'Escape' && query) {
          e.stopPropagation();
          query = '';
        }
      }}
    />
    <button type="button" onclick={onPickFile} title={`${strings.openFile} (Ctrl+O)`}>
      <Icon name="fileAdd" size={17} /><span>{strings.openFile}</span>
    </button>
  </div>
{/snippet}

{#snippet fileRow(file: Found, detail: string, missing = false)}
  <button type="button" class="row" class:missing title={file.path} onclick={() => onOpenPath(file.path)}>
    <span class="badge"><FileBadge name={file.name} format={file.format} /></span>
    <span class="grow"><bdi>{withoutExtension(file.name)}</bdi></span>
    <span class="detail">{detail}</span>
  </button>
{/snippet}

{#snippet folderRows()}
  <section>
    <h2>{words.myFolders}</h2>
    {#each folders as folder (folder.path)}
      <button type="button" class="row" class:missing={folder.missing} title={folder.path} onclick={() => show([folder])}>
        <Icon name="folder" size={17} />
        <span class="grow"><bdi>{folderName(folder)}</bdi></span>
        {#if folder.missing}<span class="detail">{words.missing}</span>{/if}
        <span class="arrow"><Icon name="chevronRight" size={15} /></span>
      </button>
    {/each}
    <button type="button" class="row add" onclick={() => void addFolder()}>
      <Icon name="plus" size={17} /><span class="grow">{words.addFolder}</span>
    </button>
  </section>
{/snippet}

{#snippet customiseButton()}
  <button type="button" class="customise" aria-expanded={customising} onclick={() => (customising = !customising)} title={words.customise}>
    <Icon name="palette" size={16} /><span>{words.customise}</span>
  </button>
{/snippet}

{#snippet welcome()}
  <section class="welcome">
    <h2>{words.nothingYet}</h2>
    <p>{strings.welcomeSubtitle}</p>
    <button type="button" class="primary" onclick={onPickFile}>{strings.openFile}</button>
    <small>{strings.supportedSummary}</small>
  </section>
{/snippet}

<div class="page">
  {#if settings.startLayout === 'library'}
    <nav aria-label={words.title}>
      <button type="button" aria-current={view === 'start' ? 'page' : undefined} onclick={() => show('start')}>
        <Icon name="grid" size={16} />{words.start}
      </button>
      <button type="button" aria-current={view === 'recent' ? 'page' : undefined} onclick={() => show('recent')}>
        <Icon name="history" size={16} />{words.recent}
      </button>
      {#if settings.startShowFolders}
        <h2>{words.myFolders}</h2>
        {#each folders as folder (folder.path)}
          <button
            type="button"
            class:missing={folder.missing}
            title={folder.path}
            aria-current={Array.isArray(view) && view[0].path === folder.path ? 'page' : undefined}
            onclick={() => show([folder])}
          >
            <Icon name="folder" size={16} /><bdi>{folderName(folder)}</bdi>
          </button>
        {/each}
        <button type="button" onclick={() => void addFolder()}><Icon name="plus" size={16} />{words.addFolder}</button>
      {/if}
      <button type="button" class="last" onclick={onOpenPacks}><Icon name="packs" size={16} />{words.addons}</button>
    </nav>
  {/if}

  <div class="main">
    {#if openFolder}
      <FolderView
        folder={openFolder}
        title={folderName(openFolder)}
        {strings}
        {locale}
        onBack={() => {
          if (Array.isArray(view)) show(view.length > 1 ? view.slice(0, -1) : 'start');
        }}
        onEnter={(folder) => {
          if (Array.isArray(view)) show([...view, folder]);
        }}
        {onOpenPath}
      />
    {:else}
      <div class="scroll">
        {#if settings.startLayout === 'cover'}
          <div class="band" class:flat={query || latest.length === 0 || view !== 'start'}>
            <div class="bandhead">
              <h1>{words.whatToday}</h1>
              {@render customiseButton()}
            </div>
            {@render searchBox()}
          </div>
        {:else}
          <div class="top">{@render searchBox()}{@render customiseButton()}</div>
        {/if}

        <div class="body" class:cover={settings.startLayout === 'cover'}>
          {#if query.trim()}
            <section class="list" aria-live="polite">
              <h2>{words.found(found.length)}</h2>
              {#each found as file (file.path)}
                {@render fileRow(file, parentName(file.path))}
              {/each}
              <p class="quiet">{words.searchScope}</p>
            </section>
          {:else if view === 'recent'}
            <section class="list">
              <div class="head">
                <h2>{words.recent}</h2>
                {#if recentFiles.length > 0}
                  <button type="button" class="link" onclick={onClearRecent}>{strings.clearRecent}</button>
                {/if}
              </div>
              {#each recentFiles as file (file.path)}
                {@const missing = onDisk.get(file.path) === null}
                {@render fileRow(
                  { name: file.title, path: file.path, format: file.format },
                  missing ? words.missing : note(file),
                  missing,
                )}
              {:else}
                <p class="quiet">{words.nothingYet}</p>
              {/each}
            </section>
          {:else}
            {#if settings.startShowRecent && latest.length === 0}
              {@render welcome()}
            {:else if hero}
              <section>
                <div class="head">
                  <h2>{words.continueTitle}</h2>
                  {#if present.length > latest.length}
                    <button type="button" class="link" onclick={() => show('recent')}>{words.allRecent}</button>
                  {/if}
                </div>
                <div class="resume">
                  <button type="button" class="hero" title={hero.path} onclick={() => onOpenPath(hero.path)}>
                    <span class="about">
                      <span><FileBadge name={hero.title} format={hero.format} /></span>
                      <strong><bdi>{withoutExtension(hero.title)}</bdi></strong>
                      <span class="where">{reached(hero)}</span>
                      <span class="primary">{words.continueReading}</span>
                    </span>
                    <span class="heropicture">
                      <FilePicture name={hero.title} path={hero.path} format={hero.format} stamp={onDisk.get(hero.path)?.modifiedMs} badge={false} />
                    </span>
                  </button>
                  <div class="cards three">
                    {#each latest.slice(1) as file (file.path)}
                      <FileCard name={file.title} path={file.path} format={file.format} note={note(file)} stamp={onDisk.get(file.path)?.modifiedMs} onOpen={() => onOpenPath(file.path)} />
                    {/each}
                  </div>
                </div>
              </section>
            {:else if latest.length > 0}
              <div class="film">
                {#each latest as file, at (file.path)}
                  <div class:big={at === 0}>
                    <FileCard snug name={file.title} path={file.path} format={file.format} note={at === 0 ? reached(file) : note(file)} stamp={onDisk.get(file.path)?.modifiedMs} onOpen={() => onOpenPath(file.path)} />
                  </div>
                {/each}
              </div>
            {/if}

            {#if settings.startShowFolders && foldersLoaded}
              {#if shelf && settings.startLayout === 'library'}
                {@const folder = shelf.folder}
                <section>
                  <div class="head">
                    <h2><bdi>{folderName(folder)}</bdi></h2>
                    {#if shelf.listing}<span class="quiet">{words.files(shelf.listing.files.length)}</span>{/if}
                    <select
                      class="pick"
                      aria-label={words.shelfFolder}
                      title={words.shelfFolder}
                      value={folders.find((f) => settings.startFolder && samePath(f.path, settings.startFolder))?.path ?? ''}
                      onchange={(e) => void chooseShelf(e.currentTarget)}
                    >
                      <option value="">{words.shelfAuto}</option>
                      {#each folders as choice (choice.path)}<option value={choice.path}>{folderName(choice)}</option>{/each}
                      <option value={ANOTHER_FOLDER}>{words.addFolder}</option>
                    </select>
                    <button type="button" class="link" onclick={() => show([folder])}>{words.openFolder}</button>
                  </div>
                  {#if !shelf.listing}
                    <p class="quiet">{words.folderMissing}</p>
                  {:else if shelfFiles.length === 0}
                    <p class="quiet">{words.folderEmpty}</p>
                    <div class="inner">
                      {#each shelf.listing.folders.slice(0, shelfColumns * SHELF_ROWS) as inside (inside.path)}
                        <button type="button" title={inside.path} onclick={() => show([folder, inside])}>
                          <Icon name="folder" size={16} /><bdi>{inside.name}</bdi>
                        </button>
                      {/each}
                    </div>
                  {/if}
                  <div class="cards" bind:clientWidth={shelfWidth} style:grid-template-columns={`repeat(${shelfColumns}, minmax(0, 1fr))`}>
                    {#each shelfFiles as file (file.path)}
                      <FileCard name={file.name} path={file.path} format={file.format} stamp={file.modifiedMs} note={file.onlineOnly ? words.onlineOnly : ''} onOpen={() => onOpenPath(file.path)} />
                    {/each}
                  </div>
                </section>
              {/if}
              <div class:onlysmall={settings.startLayout === 'library'}>{@render folderRows()}</div>
            {/if}
          {/if}
        </div>
      </div>
    {/if}
  </div>

  {#if customising}
    <CustomiseStart
      {settings}
      {folders}
      {strings}
      {folderName}
      onChange={(patch) => void changeSettings(patch)}
      onAddFolder={() => void addFolder()}
      onClose={() => (customising = false)}
    />
  {/if}
</div>

<style>
  .page {
    position: relative;
    display: flex;
    height: 100%;
    background: var(--pin-canvas);
  }
  .main {
    min-width: 0;
    flex: 1;
  }
  .scroll {
    height: 100%;
    overflow-y: auto;
  }
  button {
    cursor: pointer;
  }
  bdi {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  h2 {
    font-size: 15.5px;
    font-weight: 700;
  }

  nav {
    display: flex;
    width: 200px;
    flex-shrink: 0;
    flex-direction: column;
    gap: 2px;
    overflow-y: auto;
    padding: 10px 8px;
    background: var(--pin-chrome);
  }
  nav h2 {
    padding: 14px 10px 6px;
    color: var(--pin-text-muted);
    font-size: 12px;
    font-weight: 600;
  }
  nav button {
    display: flex;
    min-height: 34px;
    align-items: center;
    gap: 10px;
    padding: 0 10px;
    border-radius: 7px;
    color: var(--pin-text);
    font-size: 13px;
    text-align: start;
  }
  nav button:hover {
    background: var(--pin-hover);
  }
  nav button[aria-current] {
    background: var(--pin-accent-soft);
    color: var(--pin-accent-text);
    font-weight: 600;
  }
  nav .last {
    margin-top: auto;
  }

  .top {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 16px 26px 0;
  }
  .search {
    display: flex;
    min-width: 0;
    height: 38px;
    flex: 1;
    align-items: center;
    gap: 10px;
    padding-inline: 12px 4px;
    border: 1px solid var(--pin-border);
    border-radius: 9px;
    background: var(--pin-card);
    color: var(--pin-text-muted);
  }
  .search:focus-within {
    border-color: var(--pin-accent);
  }
  .search input {
    min-width: 0;
    height: 100%;
    flex: 1;
    background: none;
    color: var(--pin-text);
    font-size: 13.5px;
    outline: none;
  }
  .search input::placeholder {
    color: var(--pin-text-muted);
  }
  .search button,
  .customise {
    display: flex;
    height: 30px;
    flex-shrink: 0;
    align-items: center;
    gap: 7px;
    padding: 0 10px;
    border-radius: 6px;
    font-size: 12.5px;
  }
  .search button:hover,
  .customise:hover {
    background: var(--pin-hover);
  }
  .customise {
    color: var(--pin-accent-text);
  }

  .list {
    columns: 2 430px;
    column-gap: 40px;
  }
  .list > h2,
  .list > .head,
  .list > .quiet {
    column-span: all;
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: 30px;
    padding: 22px 26px 32px;
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: 10px;
    margin-bottom: 12px;
  }
  .head .link {
    margin-inline-start: auto;
  }
  .link {
    color: var(--pin-accent-text);
    font-size: 12.5px;
  }
  .link:hover {
    text-decoration: underline;
  }
  .quiet {
    color: var(--pin-text-muted);
    font-size: 12px;
  }

  .resume {
    display: grid;
    grid-template-columns: minmax(290px, 1fr) min(54%, 590px);
    gap: 24px;
    align-items: start;
  }
  .hero {
    display: flex;
    min-width: 0;
    min-height: 236px;
    justify-content: space-between;
    gap: 16px;
    padding: 18px;
    border-radius: 10px;
    background: var(--pin-accent-soft);
    text-align: start;
  }
  .about {
    display: flex;
    min-width: 0;
    flex: 1;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
  }
  .about strong {
    display: -webkit-box;
    max-width: 100%;
    overflow: hidden;
    font-size: 18px;
    line-height: 1.35;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }
  .about bdi {
    white-space: normal;
  }
  .where {
    color: var(--pin-text-muted);
    font-size: 12.5px;
  }
  .heropicture {
    width: 46%;
    max-width: 156px;
    flex-shrink: 0;
    align-self: center;
  }
  .primary {
    margin-top: auto;
    padding: 8px 15px;
    border-radius: 7px;
    background: var(--pin-accent-strong);
    color: #fff;
    font-size: 13px;
    font-weight: 600;
  }
  .cards {
    display: grid;
    gap: 20px;
  }
  .three {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  .pick {
    max-width: 220px;
    padding: 3px 8px;
    border: 1px solid var(--pin-border);
    border-radius: 6px;
    background: var(--pin-card);
    color: var(--pin-text);
    font-size: 12.5px;
    cursor: pointer;
  }
  .inner {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 6px;
    margin-top: 12px;
  }
  .inner button {
    display: flex;
    min-width: 0;
    height: 34px;
    align-items: center;
    gap: 8px;
    padding: 0 10px;
    border-radius: 7px;
    background: var(--pin-surface);
    font-size: 12.5px;
  }
  .inner button:hover {
    background: var(--pin-control-hover);
  }

  .row {
    display: flex;
    width: 100%;
    min-height: 40px;
    align-items: center;
    gap: 12px;
    border-bottom: 1px solid var(--pin-border-subtle);
    break-inside: avoid;
    font-size: 13px;
    text-align: start;
  }
  .row:hover {
    background: var(--pin-hover);
  }
  .badge {
    width: 46px;
    flex-shrink: 0;
  }
  .grow {
    min-width: 0;
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .detail {
    overflow: hidden;
    max-width: 45%;
    color: var(--pin-text-muted);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .missing {
    color: var(--pin-text-muted);
  }
  .add {
    border: 0;
    color: var(--pin-accent-text);
  }
  .arrow:dir(rtl) {
    scale: -1 1;
  }
  .onlysmall {
    display: none;
  }

  .band {
    padding: 26px 36px 128px;
    background: #0a3f2e;
  }
  :global(.dark) .band {
    background: #07291f;
  }
  .band.flat {
    padding-bottom: 26px;
  }
  .bandhead {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 14px;
    color: #fff;
  }
  .bandhead h1 {
    font-size: 25px;
    font-weight: 700;
  }
  .band .customise {
    color: #d5efe4;
  }
  .band .customise:hover {
    background: rgb(255 255 255 / 0.1);
  }
  .band .search {
    max-width: 760px;
    height: 50px;
    border-color: transparent;
    border-radius: 11px;
    padding-inline: 16px 9px;
  }
  .band .search input {
    font-size: 15px;
  }
  .cover {
    padding-inline: 36px;
  }
  .film {
    display: flex;
    align-items: flex-end;
    gap: 28px;
    margin: -126px -10px 0;
    padding: 6px 10px 4px;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .film > div {
    width: 132px;
    flex-shrink: 0;
  }
  .film > .big {
    width: 184px;
  }

  .welcome {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 36px 20px;
    border: 1px dashed var(--pin-border-strong);
    border-radius: 12px;
    text-align: center;
  }
  .welcome p,
  .welcome small {
    max-width: 42ch;
    color: var(--pin-text-muted);
    font-size: 12.5px;
  }
  .welcome .primary {
    margin-block: 6px;
  }

  @media (max-width: 940px) {
    .resume {
      grid-template-columns: 1fr;
    }
  }
  @media (max-width: 720px) {
    nav,
    .customise span,
    .search button span {
      display: none;
    }
    .onlysmall {
      display: block;
    }
    .top {
      padding: 12px 14px 0;
    }
    .body,
    .cover {
      gap: 24px;
      padding: 16px 14px 24px;
    }
    .cards {
      gap: 14px;
    }
    .hero {
      min-height: 180px;
      padding: 14px;
    }
    .heropicture {
      max-width: 118px;
    }
    .band {
      padding: 14px 14px 96px;
    }
    .band.flat {
      padding-bottom: 16px;
    }
    .bandhead {
      margin-bottom: 8px;
    }
    .bandhead h1 {
      font-size: 19px;
    }
    .band .search {
      height: 42px;
    }
    .film {
      gap: 16px;
      margin-top: -92px;
    }
    .film > div {
      width: 100px;
    }
    .film > .big {
      width: 122px;
    }
  }
</style>
