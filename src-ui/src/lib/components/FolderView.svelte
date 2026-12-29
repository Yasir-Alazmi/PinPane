<script lang="ts">
  import { tick } from 'svelte';
  import type { UiStrings } from '../i18n';
  import { dayText, listFolder, type FolderListing, type LibraryFolder } from '../library';
  import FileCard from './FileCard.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    folder: LibraryFolder;
    title: string;
    strings: UiStrings;
    locale: string;
    onBack: () => void;
    onEnter: (folder: LibraryFolder) => void;
    onOpenPath: (path: string) => void;
  }

  let { folder, title, strings, locale, onBack, onEnter, onOpenPath }: Props = $props();

  const GAP = 20;
  const MIN_CARD = 118;
  const TEXT_HEIGHT = 46;
  const SHOWN_FOLDERS = 24;

  let listing = $state.raw<FolderListing | null>(null);
  let failure = $state<string | null>(null);
  let byName = $state(false);
  let allFolders = $state(false);
  let scroller = $state<HTMLElement | null>(null);
  let grid = $state<HTMLElement | null>(null);
  let gridWidth = $state(0);
  let viewHeight = $state(0);
  let scrollTop = $state(0);

  let order = $derived(new Intl.Collator(locale, { numeric: true, sensitivity: 'base' }));
  let files = $derived(
    [...(listing?.files ?? [])].sort((a, b) =>
      byName ? order.compare(a.name, b.name) : b.modifiedMs - a.modifiedMs,
    ),
  );
  let folders = $derived([...(listing?.folders ?? [])].sort((a, b) => order.compare(a.name, b.name)));
  let columns = $derived(Math.max(2, Math.floor((gridWidth + GAP) / (MIN_CARD + GAP))));
  let cardWidth = $derived((gridWidth - GAP * (columns - 1)) / columns);
  let rowHeight = $derived(cardWidth / 0.77 + TEXT_HEIGHT + GAP);
  let rowCount = $derived(Math.ceil(files.length / columns));
  // Only the rows on the screen exist, so a folder of thousands costs what a small one does.
  let first = $derived(
    Math.max(0, Math.floor((scrollTop - (grid?.offsetTop ?? 0)) / rowHeight) - 1),
  );
  let last = $derived(Math.min(rowCount, first + Math.ceil(viewHeight / rowHeight) + 3));
  let shown = $derived(gridWidth > 0 ? files.slice(first * columns, last * columns) : []);

  async function load(path: string) {
    try {
      const next = await listFolder(path);
      if (path !== folder.path) return;
      listing = next;
      failure = null;
    } catch (err) {
      if (path !== folder.path) return;
      listing = null;
      failure =
        String(err) === 'FOLDER_MISSING'
          ? strings.home.folderMissing
          : String(err) === 'FOLDER_DENIED'
            ? strings.home.folderDenied
            : String(err);
    }
  }

  $effect(() => {
    void load(folder.path);
  });

  async function moveFocus(event: KeyboardEvent) {
    const forward = document.documentElement.dir === 'rtl' ? 'ArrowLeft' : 'ArrowRight';
    const back = forward === 'ArrowLeft' ? 'ArrowRight' : 'ArrowLeft';
    const steps: Record<string, number> = {
      [forward]: 1,
      [back]: -1,
      ArrowDown: columns,
      ArrowUp: -columns,
    };
    const step = steps[event.key];
    const cell = (event.target as HTMLElement).closest<HTMLElement>('[data-index]');
    if (!step || !cell || !scroller || !grid) return;
    const next = Number(cell.dataset.index) + step;
    if (next < 0 || next >= files.length) return;
    event.preventDefault();
    const top = grid.offsetTop + Math.floor(next / columns) * rowHeight;
    if (top < scroller.scrollTop) scroller.scrollTop = top - GAP;
    else if (top + rowHeight > scroller.scrollTop + viewHeight) {
      scroller.scrollTop = top + rowHeight - viewHeight;
    }
    scrollTop = scroller.scrollTop;
    await tick();
    grid.querySelector<HTMLElement>(`[data-index="${next}"] [data-card]`)?.focus({ preventScroll: true });
  }
</script>

<svelte:window onfocus={() => void load(folder.path)} />

<div
  class="scroller"
  bind:this={scroller}
  bind:clientHeight={viewHeight}
  onscroll={(e) => {
    scrollTop = e.currentTarget.scrollTop;
  }}
>
  <header>
    <button type="button" class="pin-btn-ghost back" onclick={onBack} aria-label={strings.home.back} title={strings.home.back}>
      <Icon name="chevronLeft" size={18} />
    </button>
    <h1 title={folder.path}><bdi>{title}</bdi></h1>
    {#if listing}<span class="count">{strings.home.files(listing.files.length)}</span>{/if}
    <span class="pin-segmented sort">
      <button type="button" class="pin-segmented-item px-2.5 h-6 text-xs" aria-pressed={!byName} onclick={() => (byName = false)}>
        {strings.home.newestFirst}
      </button>
      <button type="button" class="pin-segmented-item px-2.5 h-6 text-xs" aria-pressed={byName} onclick={() => (byName = true)}>
        {strings.home.byName}
      </button>
    </span>
  </header>

  {#if failure}
    <div class="state" role="alert">
      <p>{failure}</p>
      <button type="button" class="pin-btn-surface" onclick={() => void load(folder.path)}>{strings.retry}</button>
    </div>
  {:else if listing}
    {#if folders.length > 0}
      <div class="folders">
        {#each allFolders ? folders : folders.slice(0, SHOWN_FOLDERS) as inner (inner.path)}
          <button type="button" onclick={() => onEnter(inner)} title={inner.path}>
            <Icon name="folder" size={16} /><bdi>{inner.name}</bdi>
          </button>
        {/each}
        {#if !allFolders && folders.length > SHOWN_FOLDERS}
          <button type="button" class="more" onclick={() => (allFolders = true)}>
            {strings.home.allFolders(folders.length)}
          </button>
        {/if}
      </div>
    {/if}
    {#if files.length === 0}
      <div class="state"><p>{strings.home.folderEmpty}</p></div>
    {/if}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="grid"
      bind:this={grid}
      bind:clientWidth={gridWidth}
      style:height={`${rowCount * rowHeight}px`}
      onkeydown={(e) => void moveFocus(e)}
    >
      {#each shown as file, at (file.path)}
        {@const index = first * columns + at}
        {@const column = index % columns}
        <div
          class="cell"
          data-index={index}
          style:width={`${cardWidth}px`}
          style:top={`${Math.floor(index / columns) * rowHeight}px`}
          style:inset-inline-start={`${column * (cardWidth + GAP)}px`}
        >
          <FileCard
            name={file.name}
            path={file.path}
            format={file.format}
            stamp={file.modifiedMs}
            note={file.onlineOnly ? strings.home.onlineOnly : dayText(file.modifiedMs, locale)}
            onOpen={() => onOpenPath(file.path)}
          />
        </div>
      {/each}
    </div>
    {#if listing.other > 0}<p class="other">{strings.home.otherFiles(listing.other)}</p>{/if}
  {/if}
</div>

<style>
  .scroller {
    position: relative;
    height: 100%;
    overflow-y: auto;
    padding: 20px 26px 28px;
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 18px;
  }
  .back {
    width: 30px;
    height: 30px;
    flex-shrink: 0;
  }
  .back:dir(rtl) {
    scale: -1 1;
  }
  h1 {
    min-width: 0;
    overflow: hidden;
    font-size: 17px;
    font-weight: 700;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count,
  .other {
    color: var(--pin-text-muted);
    font-size: 12px;
  }
  .count {
    flex-shrink: 0;
  }
  .sort {
    margin-inline-start: auto;
    flex-shrink: 0;
  }
  .folders {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 6px;
    margin-bottom: 22px;
  }
  .folders button {
    display: flex;
    min-width: 0;
    height: 34px;
    align-items: center;
    gap: 8px;
    padding: 0 10px;
    border-radius: 7px;
    background: var(--pin-surface);
    color: var(--pin-text);
    font-size: 12.5px;
    cursor: pointer;
  }
  .folders button:hover {
    background: var(--pin-control-hover);
  }
  .folders bdi {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .folders .more {
    color: var(--pin-accent-text);
  }
  .grid {
    position: relative;
  }
  .cell {
    position: absolute;
  }
  .state {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    padding: 48px 16px;
    color: var(--pin-text-muted);
    font-size: 13px;
    text-align: center;
  }
  .state button {
    height: 32px;
    padding: 0 14px;
  }
  @media (max-width: 720px) {
    .scroller {
      padding: 14px 14px 20px;
    }
  }
</style>
