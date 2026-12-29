<script lang="ts">
  import type { UiStrings } from '../i18n';
  import type { LibraryFolder } from '../library';
  import type { PinPaneSettings } from '../types';
  import Icon from './Icon.svelte';

  interface Props {
    settings: PinPaneSettings;
    folders: LibraryFolder[];
    strings: UiStrings;
    folderName: (folder: LibraryFolder) => string;
    onChange: (patch: Partial<PinPaneSettings>) => void;
    onAddFolder: () => void;
    onClose: () => void;
  }

  let { settings, folders, strings, folderName, onChange, onAddFolder, onClose }: Props = $props();
  let words = $derived(strings.home);
</script>

<aside aria-label={words.customise}>
  <header>
    <h2>{words.customise}</h2>
    <button type="button" class="pin-btn-ghost close" onclick={onClose} aria-label={strings.close} title={strings.close}>
      <Icon name="close" size={14} />
    </button>
  </header>

  <fieldset>
    <legend>{words.layout}</legend>
    {#each [{ id: 'library', name: words.library, hint: words.libraryHint }, { id: 'cover', name: words.cover, hint: words.coverHint }] as const as choice (choice.id)}
      <label class="layout" class:chosen={settings.startLayout === choice.id}>
        <input
          type="radio"
          name="start-layout"
          checked={settings.startLayout === choice.id}
          onchange={() => onChange({ startLayout: choice.id })}
        />
        <span><b>{choice.name}</b><small>{choice.hint}</small></span>
      </label>
    {/each}
  </fieldset>

  <fieldset>
    <legend>{words.shown}</legend>
    <label class="line">
      <span>{words.showRecent}</span>
      <input type="checkbox" checked={settings.startShowRecent} onchange={(e) => onChange({ startShowRecent: e.currentTarget.checked })} />
    </label>
    <label class="line">
      <span>{words.recentCount}</span>
      <select
        value={settings.startRecentCount}
        disabled={!settings.startShowRecent}
        onchange={(e) => onChange({ startRecentCount: Number(e.currentTarget.value) })}
      >
        {#each [...new Set([4, 7, 10, settings.startRecentCount])].sort((a, b) => a - b) as count (count)}
          <option value={count}>{count}</option>
        {/each}
      </select>
    </label>
    <label class="line">
      <span>{words.showFolders}</span>
      <input type="checkbox" checked={settings.startShowFolders} onchange={(e) => onChange({ startShowFolders: e.currentTarget.checked })} />
    </label>
  </fieldset>

  <fieldset>
    <legend>{words.myFolders}</legend>
    <ul>
      {#each folders as folder (folder.path)}
        <li>
          <span title={folder.path}><bdi>{folderName(folder)}</bdi></span>
          <button
            type="button"
            class="pin-btn-ghost close"
            aria-label={words.removeFolder(folderName(folder))}
            title={words.removeFolder(folderName(folder))}
            onclick={() => onChange({ libraryFolders: folders.filter((f) => f !== folder).map((f) => f.path) })}
          >
            <Icon name="close" size={12} />
          </button>
        </li>
      {/each}
    </ul>
    <button type="button" class="add" onclick={onAddFolder}><Icon name="plus" size={15} />{words.addFolder}</button>
    <p>{words.removeFolderHint}</p>
  </fieldset>

  <button
    type="button"
    class="pin-btn-surface reset"
    onclick={() =>
      onChange({
        startLayout: 'library',
        startShowRecent: true,
        startShowFolders: true,
        startRecentCount: 4,
        libraryFolders: null,
      })}
  >
    {words.original}
  </button>
</aside>

<style>
  aside {
    display: flex;
    width: 272px;
    max-width: 100%;
    flex-shrink: 0;
    flex-direction: column;
    gap: 20px;
    overflow-y: auto;
    padding: 16px;
    border-inline-start: 1px solid var(--pin-border);
    background: var(--pin-chrome);
    font-size: 13px;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  h2 {
    font-size: 14.5px;
    font-weight: 700;
  }
  .close {
    width: 26px;
    height: 26px;
    flex-shrink: 0;
  }
  fieldset {
    display: flex;
    min-width: 0;
    flex-direction: column;
    gap: 8px;
  }
  legend {
    margin-bottom: 8px;
    font-weight: 600;
  }
  .layout {
    display: flex;
    gap: 10px;
    padding: 10px 12px;
    border: 1px solid var(--pin-border);
    border-radius: 8px;
    background: var(--pin-card);
    cursor: pointer;
  }
  .layout.chosen {
    border-color: var(--pin-accent);
    background: var(--pin-accent-soft);
  }
  .layout input {
    margin-top: 4px;
  }
  small {
    display: block;
    margin-top: 2px;
    color: var(--pin-text-muted);
    font-size: 11.5px;
    line-height: 1.5;
  }
  .line {
    display: flex;
    min-height: 28px;
    align-items: center;
    justify-content: space-between;
    cursor: pointer;
  }
  .line input {
    width: 17px;
    height: 17px;
  }
  select {
    padding: 3px 8px;
    border: 1px solid var(--pin-border);
    border-radius: 6px;
    background: var(--pin-card);
    color: var(--pin-text);
  }
  li {
    display: flex;
    min-height: 30px;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  li span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .add {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--pin-accent-text);
    cursor: pointer;
  }
  p {
    color: var(--pin-text-muted);
    font-size: 11.5px;
  }
  .reset {
    min-height: 32px;
  }
  @media (max-width: 720px) {
    aside {
      position: absolute;
      inset: 0;
      z-index: 5;
      width: 100%;
    }
  }
</style>
