<script lang="ts">
  import { onMount, tick, type Snippet } from 'svelte';
  import type { UiStrings } from '../i18n';
  import { isWindowsWebView, licensesPath, memoryNow, type MemoryNow } from '../ipc';
  import { libraryFolders, pickNewFolder, searchable, type LibraryFolder } from '../library';
  import { SETTINGS_GROUPS, type SettingsFlag, type SettingsRow, type SettingsSection } from '../settingsMap';
  import type {
    PackProgressEvent,
    PackStatusInfo,
    PinPaneSettings,
    UpdateCheckResult,
    UpdateProgressEvent,
    WindowPreset,
    WindowStateInfo,
  } from '../types';
  import AddonsPage from './AddonsPage.svelte';
  import Icon from './Icon.svelte';
  import NoticeLine from './NoticeLine.svelte';
  import SettingRow from './SettingRow.svelte';
  import WheelGuide from './WheelGuide.svelte';
  import WheelKey from './WheelKey.svelte';
  import WheelPicture from './WheelPicture.svelte';
  import WindowButtons from './WindowButtons.svelte';

  type Slider = 'defaultOpacity' | 'pdfDefaultZoomPercent' | 'markdownFontSize';

  interface Row {
    id: string;
    title: string;
    hint?: string;
    detail?: string;
    off?: boolean;
    flag?: SettingsFlag;
    pick?: { key: keyof PinPaneSettings; options: Array<[string, string]> };
    slide?: { key: Slider; min: number; max: number; step?: number; unit: string; scale?: number };
    keys?: string;
    control?: Snippet;
    folder?: LibraryFolder;
  }

  interface Part {
    title?: string;
    rows: Row[];
  }

  interface Props {
    /** `null` asks for the list of sections in a small window, and for the first one in a large window. */
    initialSection: SettingsSection | null;
    initialPackId: string | null;
    settings: PinPaneSettings;
    appVersion: string;
    windowState: WindowStateInfo;
    updateCheck: UpdateCheckResult | null;
    checkingUpdate: boolean;
    installingUpdate: boolean;
    updateProgress: UpdateProgressEvent | null;
    packs: PackStatusInfo[];
    packProgress: Record<string, PackProgressEvent | null>;
    refreshingPacks: boolean;
    /** The window's own message line is behind this page. */
    notice: { text: string; tone: 'error' | 'info' } | null;
    onDismissNotice: () => void;
    strings: UiStrings;
    isRtl: boolean;
    onClose: () => void;
    onMinimize: () => void;
    onToggleMaximize: () => void;
    onToggleFullscreen: () => void;
    onCloseWindow: () => void;
    onChange: (patch: Partial<PinPaneSettings>) => Promise<void>;
    onReset: () => Promise<void>;
    onCustomise: (what: 'start' | 'tools') => void;
    onClearOfficeCache: () => Promise<number>;
    onClearHistory: () => Promise<void>;
    onCheckForUpdate: () => Promise<void>;
    onInstallUpdate: () => Promise<void>;
    onRefreshPacks: () => Promise<void>;
    onInstallPack: (packId: string) => Promise<void>;
    onUninstallPack: (packId: string) => Promise<void>;
    onSetPackEnabled: (packId: string, enabled: boolean) => Promise<void>;
    onStopPack: (packId: string) => Promise<void>;
    onOpenFile: (path: string) => Promise<void>;
  }

  let {
    initialSection,
    initialPackId,
    settings,
    appVersion,
    windowState,
    updateCheck,
    checkingUpdate,
    installingUpdate,
    updateProgress,
    packs,
    packProgress,
    refreshingPacks,
    notice,
    onDismissNotice,
    strings,
    isRtl,
    onClose,
    onMinimize,
    onToggleMaximize,
    onToggleFullscreen,
    onCloseWindow,
    onChange,
    onReset,
    onCustomise,
    onClearOfficeCache,
    onClearHistory,
    onCheckForUpdate,
    onInstallUpdate,
    onRefreshPacks,
    onInstallPack,
    onUninstallPack,
    onSetPackEnabled,
    onStopPack,
    onOpenFile,
  }: Props = $props();

  const onWindows = isWindowsWebView();
  const PRESETS: WindowPreset[] = ['compact', 'sideRight', 'sideLeft', 'standard', 'maximized', 'fullscreen'];

  let words = $derived(strings.settings);
  let dialog = $state<HTMLDialogElement | null>(null);
  let heading = $state<HTMLElement | null>(null);
  let width = $state(window.innerWidth);
  // svelte-ignore state_referenced_locally
  let chosen = $state<SettingsSection | null>(initialSection);
  // svelte-ignore state_referenced_locally
  let packId = $state<string | null>(initialPackId);
  let query = $state('');
  let folders = $state.raw<LibraryFolder[]>([]);
  let memory = $state.raw<MemoryNow | null>(null);
  let cache = $state<'full' | 'clearing' | 'empty'>('full');
  let historyCleared = $state(false);
  let resetArmed = $state(false);
  let licencesMissing = $state(false);

  let small = $derived(width < 640);
  let section = $derived<SettingsSection | null>(chosen ?? (small ? null : 'general'));
  let downloaded = $derived(
    updateProgress?.totalBytes
      ? Math.min(100, Math.round((updateProgress.downloadedBytes / updateProgress.totalBytes) * 100))
      : null,
  );
  let updateReady = $derived(updateCheck?.status === 'available' && Boolean(updateCheck.latestVersion));
  let versionHint = $derived.by(() => {
    if (!updateCheck) return words.notChecked;
    if (updateCheck.status === 'error') return words.checkFailed(updateCheck.message ?? '');
    return updateCheck.latestVersion && updateReady ? words.updateReady(updateCheck.latestVersion) : words.upToDate;
  });

  function row(id: SettingsRow, more: Partial<Row> = {}): Row {
    const [title, hint] = words.rows[id];
    return { id, title, hint, ...more };
  }
  const flag = (id: SettingsFlag & SettingsRow, off = false) => row(id, { flag: id, off });
  const pick = (id: SettingsRow & keyof PinPaneSettings, options: Array<[string, string]>, off = false) =>
    row(id, { pick: { key: id, options }, off });
  const keys = ([pressed, does]: [string, string]): Row => ({ id: pressed, title: does, keys: pressed });
  const folderName = (folder: LibraryFolder) =>
    folder.place ? strings.home.places[folder.place] : folder.name;

  let officeOptions = $derived([
    flag('officeRenderHiddenSlides'),
    pick('officeXlsxUiScript', [['latin', words.options.latin], ['hangul', words.options.hangul]]),
  ]);

  let parts = $derived.by<Record<SettingsSection, Part[]>>(() => {
    const say = words.options;
    const name = words.parts;
    return {
      general: [
        {
          rows: [
            pick('language', [['ar', say.ar], ['en', say.en], ['auto', say.auto]]),
            flag('restoreLastSession'),
          ],
        },
        ...(onWindows
          ? [
              {
                title: name.clock,
                rows: [
                  flag('startWithSystem'),
                  flag('runInBackground', !settings.wheelEnabled && !settings.startWithSystem),
                ],
              },
            ]
          : []),
      ],
      look: [
        {
          rows: [
            pick('theme', [['light', say.light], ['dark', say.dark], ['system', say.system]]),
            row('customise', { control: customiseControl }),
            row('customiseTools', { control: customiseToolsControl }),
            flag('autoHideChrome'),
          ],
        },
      ],
      window: [
        {
          title: name.opening,
          rows: [
            row('defaultWindowPreset', { control: presetControl, off: settings.rememberWindowBounds }),
            flag('rememberWindowBounds'),
          ],
        },
        {
          title: name.above,
          rows: [
            flag('defaultAlwaysOnTop'),
            flag('defaultNoActivate'),
            row('defaultOpacity', { slide: { key: 'defaultOpacity', min: 20, max: 100, unit: '%', scale: 100 } }),
          ],
        },
      ],
      files: [
        {
          title: name.folders,
          rows: [
            ...folders.map((folder) => ({
              id: folder.path,
              title: folderName(folder),
              hint: folder.missing ? strings.home.folderMissing : folder.path,
              folder,
            })),
            row('addFolder', { control: addFolderControl }),
          ],
        },
        ...(onWindows ? [{ title: name.explorer, rows: [flag('explorerThumbnails')] }] : []),
      ],
      read: [
        {
          title: name.pdf,
          rows: [
            pick('pdfViewMode', [
              ['continuous', strings.viewContinuous],
              ['single', strings.viewSingle],
              ['grid', strings.viewGrid],
            ]),
            pick('pdfZoomMode', [['fitWidth', say.fitWidth], ['fitPage', say.fitPage], ['custom', say.custom]]),
            row('pdfDefaultZoomPercent', {
              slide: { key: 'pdfDefaultZoomPercent', min: 50, max: 300, step: 5, unit: '%' },
              off: settings.pdfZoomMode !== 'custom',
            }),
            flag('pdfShowThumbnails'),
          ],
        },
        { title: name.tables, rows: [flag('sheetAutoRtl'), flag('sheetDenseRows')] },
        {
          title: name.text,
          rows: [row('markdownFontSize', { slide: { key: 'markdownFontSize', min: 12, max: 24, unit: ' px' } })],
        },
      ],
      save: [
        {
          title: name.saving,
          rows: [
            pick('editSaveMode', [['safeCopyPrompt', say.ask], ['directSave', say.direct]]),
            flag('editCreateBackup'),
            pick('editBackupPolicy', [['originalOnce', say.once], ['everySave', say.every]], !settings.editCreateBackup),
          ],
        },
        { title: name.closing, rows: [flag('editConfirmBeforeDiscard')] },
      ],
      wheel: onWindows
        ? [
            {
              rows: [
                flag('wheelEnabled'),
                row('wheelTrigger', { control: wheelKeyControl, off: !settings.wheelEnabled }),
                // Applies to the wheel and to the right-click menu.
                flag('wheelExtraFormats', !settings.wheelEnabled && !settings.explorerMenu),
              ],
            },
            { title: name.explorer, rows: [flag('explorerMenu')] },
          ]
        : [],
      // The page itself lists the add-ons; these are here for the search, and on the add-on's own page.
      addons: [{ title: name.office, rows: officeOptions }],
      keys: [
        { title: name.anywhere, rows: words.keysAnywhere.map(keys) },
        { title: name.inWindow, rows: words.keysInWindow.map(keys) },
      ],
      perf: [
        ...(memory
          ? [
              {
                title: name.memory,
                rows: [
                  row('memoryApp', { control: memoryApp }),
                  row('memoryDisplay', { control: memoryDisplay }),
                  row('memoryAddons', { control: memoryAddons }),
                  row('memoryTotal', { control: memoryTotal }),
                ],
              },
            ]
          : []),
        {
          title: name.disk,
          rows: [row('officeCache', { control: cacheControl }), row('history', { control: historyControl })],
        },
        { title: name.reset, rows: [row('resetAll', { control: resetControl })] },
      ],
      about: [
        {
          title: name.updates,
          rows: [
            {
              id: 'version',
              title: words.version(appVersion),
              hint: versionHint,
              detail: updateReady ? (updateCheck?.notes ?? '') : '',
              control: versionControl,
            },
            flag('autoCheckUpdates'),
          ],
        },
        {
          title: name.about,
          rows: [
            row('online'),
            row('source', { control: sourceControl }),
            row('licences', {
              control: licencesControl,
              ...(licencesMissing ? { hint: words.noLicences } : {}),
            }),
          ],
        },
      ],
    };
  });

  let sections = $derived(
    SETTINGS_GROUPS.flatMap(([, list]) => list.map(([id]) => id)).filter((id) => onWindows || id !== 'wheel'),
  );
  let found = $derived.by(() => {
    const asked = searchable(query).split(/\s+/).filter(Boolean);
    if (asked.length === 0) return null;
    return sections
      .map((id) => ({
        id,
        rows: parts[id]
          .flatMap((part) => part.rows)
          .filter((one) => {
            const text = searchable(`${words.sections[id]} ${one.title} ${one.hint ?? ''} ${one.keys ?? ''}`);
            return asked.every((word) => text.includes(word));
          }),
      }))
      .filter((group) => group.rows.length > 0 || asked.every((word) => searchable(words.sections[group.id]).includes(word)));
  });

  async function readMemory() {
    memory = await memoryNow().catch(() => null);
  }

  function show(next: SettingsSection | null, pack: string | null = null) {
    query = '';
    chosen = next;
    packId = pack;
    resetArmed = false;
    if (next === 'perf') void readMemory();
    if (next === 'addons') void onRefreshPacks();
    void tick().then(() => heading?.focus());
  }

  /** One level at a time: the search, an add-on's page, the section, then the settings. */
  function back() {
    if (query) query = '';
    else if (packId && section === 'addons') show('addons');
    else if (small && chosen) show(null);
    else onClose();
  }

  async function change(patch: Partial<PinPaneSettings>) {
    // Whoever has found these switches no longer needs the offer to turn the wheel on.
    await onChange('wheelEnabled' in patch || 'explorerMenu' in patch ? { ...patch, wheelOfferSeen: true } : patch);
    if ('libraryFolders' in patch) folders = await libraryFolders().catch(() => folders);
  }

  async function addFolder() {
    const next = await pickNewFolder(folders);
    if (next) await change({ libraryFolders: next });
  }

  async function clearCache() {
    cache = 'clearing';
    try {
      await onClearOfficeCache();
      cache = 'empty';
    } catch {
      cache = 'full';
    }
  }

  onMount(() => {
    dialog?.showModal();
    void libraryFolders()
      .then((list) => (folders = list))
      .catch(() => undefined);
    void readMemory();
  });
</script>

<svelte:window bind:innerWidth={width} />

{#snippet button(label: string, press: () => void, off = false)}
  <button type="button" class="pin-btn-surface push" disabled={off} onclick={press}>{label}</button>
{/snippet}
{#snippet customiseControl()}{@render button(words.openCustomise, () => onCustomise('start'))}{/snippet}
{#snippet customiseToolsControl()}{@render button(words.openCustomise, () => onCustomise('tools'))}{/snippet}
{#snippet addFolderControl()}{@render button(strings.home.addFolder, () => void addFolder())}{/snippet}
{#snippet cacheControl()}
  {@render button(
    cache === 'full' ? words.clear : cache === 'empty' ? words.cleared : words.clearing,
    () => void clearCache(),
    cache !== 'full',
  )}
{/snippet}
{#snippet historyControl()}
  {@render button(
    historyCleared ? words.cleared : words.clear,
    () => void onClearHistory().then(() => (historyCleared = true)),
    historyCleared,
  )}
{/snippet}
{#snippet licencesControl()}
  {@render button(words.openLicences, () => {
    void licensesPath()
      .then(onOpenFile)
      .catch(() => (licencesMissing = true));
  })}
{/snippet}
{#snippet resetControl()}
  {#if resetArmed}
    <button
      type="button"
      class="push sure"
      onclick={() => {
        resetArmed = false;
        void onReset();
      }}>{strings.confirmReset}</button
    >
    {@render button(strings.cancel, () => (resetArmed = false))}
  {:else}
    {@render button(words.reset, () => (resetArmed = true))}
  {/if}
{/snippet}
{#snippet versionControl()}
  {#if updateReady}
    <button type="button" class="push main" disabled={installingUpdate} onclick={() => void onInstallUpdate()}>
      {installingUpdate
        ? downloaded === null
          ? strings.installingUpdate
          : strings.updateDownloadingPct(downloaded)
        : strings.updateNow}
    </button>
  {:else}
    {@render button(checkingUpdate ? words.checking : words.checkNow, () => void onCheckForUpdate(), checkingUpdate)}
  {/if}
{/snippet}
{#snippet sourceControl()}<bdi class="select-text" dir="ltr">github.com/Yasir-Alazmi/PinPane</bdi>{/snippet}
{#snippet size(bytes: number)}<span class="number" dir="ltr">{Math.round(bytes / 1024 / 1024)} MB</span>{/snippet}
{#snippet memoryApp()}{@render size(memory?.app ?? 0)}{/snippet}
{#snippet memoryDisplay()}{@render size(memory?.display ?? 0)}{/snippet}
{#snippet memoryAddons()}{@render size(memory?.addons ?? 0)}{/snippet}
{#snippet memoryTotal()}
  {@render size((memory?.app ?? 0) + (memory?.display ?? 0) + (memory?.addons ?? 0))}
  {@render button(words.readAgain, () => void readMemory())}
{/snippet}
{#snippet wheelKeyControl()}
  <WheelKey trigger={settings.wheelTrigger} {strings} onPick={(wheelTrigger) => void change({ wheelTrigger })} />
{/snippet}
{#snippet presetControl()}
  <select
    aria-label={words.rows.defaultWindowPreset[0]}
    value={settings.defaultWindowPreset}
    onchange={(e) => void change({ defaultWindowPreset: e.currentTarget.value as WindowPreset })}
  >
    {#each PRESETS as preset (preset)}<option value={preset}>{strings.presets[preset].label}</option>{/each}
  </select>
{/snippet}

{#snippet lines(rows: Row[])}
  <ul>
    {#each rows as one (one.id)}
      <SettingRow title={one.title} hint={one.hint} detail={one.detail} off={one.off}>
        {#if one.flag}
          {@const key = one.flag}
          <button
            type="button"
            role="switch"
            class="pin-switch"
            aria-checked={settings[key]}
            aria-label={one.title}
            onclick={() => void change({ [key]: !settings[key] })}
          >
            <span class="pin-switch-thumb"></span>
          </button>
        {:else if one.pick}
          {@const { key, options } = one.pick}
          <div class="pin-segmented" role="group" aria-label={one.title}>
            {#each options as [value, label] (value)}
              <button
                type="button"
                class="pin-segmented-item choice"
                aria-pressed={settings[key] === value}
                onclick={() => void change({ [key]: value })}>{label}</button
              >
            {/each}
          </div>
        {:else if one.slide}
          {@const { key, min, max, step = 1, unit, scale = 1 } = one.slide}
          {@const value = Math.round(settings[key] * scale)}
          <span class="slide">
            <input
              type="range"
              class="pin-slider"
              {min}
              {max}
              {step}
              {value}
              aria-label={one.title}
              aria-valuetext={`${value}${unit}`}
              onchange={(e) => void change({ [key]: Number(e.currentTarget.value) / scale })}
            />
            <span class="number" dir="ltr">{value}{unit}</span>
          </span>
        {:else if one.keys}
          <kbd dir="ltr">{one.keys}</kbd>
        {:else if one.folder}
          {@const folder = one.folder}
          <button
            type="button"
            class="pin-btn-ghost remove"
            aria-label={strings.home.removeFolder(one.title)}
            title={strings.home.removeFolder(one.title)}
            onclick={() => void change({ libraryFolders: folders.filter((f) => f !== folder).map((f) => f.path) })}
          >
            <Icon name="close" size={13} />
          </button>
        {:else}
          {@render one.control?.()}
        {/if}
      </SettingRow>
    {/each}
  </ul>
{/snippet}

{#snippet sectionList()}
  <nav aria-label={words.title}>
    {#each SETTINGS_GROUPS as [group, list] (group)}
      <h2>{words.groups[group]}</h2>
      {#each list.filter(([id]) => sections.includes(id)) as [id, icon] (id)}
        <button type="button" aria-current={!found && section === id ? 'page' : undefined} onclick={() => show(id)}>
          <Icon name={icon} size={16} />
          <span>{words.sections[id]}</span>
          {#if (id === 'about' && updateReady) || (id === 'addons' && packs.some((p) => p.state === 'downloading' || p.updateAvailable))}
            <i aria-label={strings.packUpdateBtn} role="img"></i>
          {/if}
        </button>
      {/each}
    {/each}
  </nav>
{/snippet}

<!-- Modal, so the document behind it takes no keys and no focus. -->
<dialog
  bind:this={dialog}
  dir={isRtl ? 'rtl' : 'ltr'}
  aria-labelledby="settings-title"
  onclose={onClose}
  onkeydown={(e) => {
    if (e.key !== 'Escape' || e.defaultPrevented) return;
    e.preventDefault();
    e.stopPropagation();
    back();
  }}
>
  <header data-tauri-drag-region>
    <button
      type="button"
      class="pin-btn-ghost back"
      onclick={() => (small ? back() : onClose())}
      aria-label={strings.home.back}
      title={strings.home.back}
    >
      <Icon name={isRtl ? 'chevronRight' : 'chevronLeft'} size={16} />
    </button>
    <h1 id="settings-title" class:hidden={small} data-tauri-drag-region>{words.title}</h1>
    <div class="middle" data-tauri-drag-region>
      <label>
        <Icon name="search" size={15} />
        <input type="search" bind:value={query} placeholder={words.search} aria-label={words.search} />
      </label>
    </div>
    <WindowButtons {strings} {windowState} {onMinimize} {onToggleMaximize} {onToggleFullscreen} {onCloseWindow} />
  </header>

  {#if notice}
    <NoticeLine {strings} {notice} onDismiss={onDismissNotice} />
  {/if}

  <div class="body">
    {#if !small}<aside>{@render sectionList()}</aside>{/if}
    {#if small && !section && !found}
      <div class="page list">{@render sectionList()}</div>
    {:else}
      {#key found ? 'search' : `${section}/${packId}`}
        <div class="page">
          <div class="column">
            {#if found}
              <div class="flow">
                {#each found as group (group.id)}
                  <h2 class="where">
                    <button type="button" title={words.toPart(words.sections[group.id])} onclick={() => show(group.id)}>
                      {words.sections[group.id]}
                      <Icon name={isRtl ? 'chevronLeft' : 'chevronRight'} size={13} />
                    </button>
                  </h2>
                  {@render lines(group.rows)}
                {:else}
                  <p class="lead" role="status">{words.noResults(query.trim())}</p>
                {/each}
              </div>
            {:else if section === 'addons'}
              <AddonsPage
                {packs}
                progress={packProgress}
                refreshing={refreshingPacks}
                {strings}
                locale={isRtl ? 'ar' : 'en'}
                bind:openId={packId}
                onRefresh={onRefreshPacks}
                onInstall={onInstallPack}
                onUninstall={onUninstallPack}
                onSetEnabled={onSetPackEnabled}
                onStop={onStopPack}
                {onOpenFile}
              >
                {#snippet options(id)}
                  {#if id === 'office-engine'}
                    <h2>{words.parts.office}</h2>
                    {@render lines(officeOptions)}
                  {/if}
                {/snippet}
              </AddonsPage>
            {:else if section}
              <h1 bind:this={heading} tabindex="-1">{words.sections[section]}</h1>
              {#if section === 'wheel'}
                <div class="intro">
                  <p class="lead">{strings.wheelIntro}</p>
                  <div><WheelPicture /></div>
                </div>
              {/if}
              <div class="flow">
                {#each parts[section] as part, at (at)}
                  {#if part.title}<h2>{part.title}</h2>{/if}
                  {@render lines(part.rows)}
                {/each}
              </div>
              {#if section === 'wheel'}
                <WheelGuide
                  trigger={settings.wheelTrigger}
                  {strings}
                  onOpenOffice={() => show('addons', 'office-engine')}
                />
              {/if}
            {/if}
          </div>
        </div>
      {/key}
    {/if}
  </div>
</dialog>

<style>
  dialog {
    position: fixed;
    inset: 0;
    width: 100vw;
    max-width: none;
    height: 100vh;
    max-height: none;
    flex-direction: column;
    border: 0;
    margin: 0;
    padding: 0;
    background: var(--pin-canvas);
    color: var(--pin-text);
    font-size: 14px;
    line-height: 1.5;
  }
  dialog[open] {
    display: flex;
  }
  header {
    display: flex;
    height: 44px;
    flex: none;
    align-items: center;
    gap: 6px;
    padding-inline-start: 8px;
    background: var(--pin-chrome);
    user-select: none;
  }
  header h1 {
    width: 150px;
    font-weight: 600;
  }
  header h1.hidden {
    display: none;
  }
  .back {
    width: 32px;
    height: 32px;
    flex: none;
  }
  .middle {
    display: flex;
    min-width: 0;
    flex: 1;
    justify-content: center;
  }
  label {
    display: flex;
    width: 260px;
    min-width: 0;
    height: 32px;
    align-items: center;
    gap: 8px;
    border: 1px solid var(--pin-border);
    border-radius: 8px;
    padding: 0 10px;
    background: var(--pin-canvas);
    color: var(--pin-text-muted);
  }
  label:focus-within {
    outline: 2px solid var(--pin-accent);
    outline-offset: 1px;
  }
  label input {
    min-width: 0;
    flex: 1;
    border: 0;
    background: none;
    color: var(--pin-text);
    outline: 0;
  }
  label input::placeholder {
    color: var(--pin-text-muted);
    opacity: 1;
  }
  .body {
    display: flex;
    min-height: 0;
    flex: 1;
  }
  aside {
    width: 216px;
    flex: none;
    overflow-y: auto;
    padding: 8px;
    background: var(--pin-chrome);
  }
  nav h2 {
    margin: 14px 10px 4px;
    color: var(--pin-text-muted);
    font-size: 12.5px;
    font-weight: 600;
  }
  nav h2:first-child {
    margin-top: 4px;
  }
  nav button {
    display: flex;
    width: 100%;
    min-height: 36px;
    align-items: center;
    gap: 10px;
    border-radius: 8px;
    padding: 0 10px;
    text-align: start;
    cursor: pointer;
  }
  nav button:hover {
    background: var(--pin-hover);
  }
  nav button[aria-current] {
    background: var(--pin-accent-soft);
    color: var(--pin-accent-text);
    font-weight: 600;
  }
  nav span {
    flex: 1;
  }
  nav i {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--pin-accent);
  }
  .page {
    min-width: 0;
    flex: 1;
    overflow-y: auto;
    padding: 24px 36px 36px;
    overscroll-behavior: contain;
  }
  .column {
    max-width: 1160px;
    margin-inline: auto;
  }
  /* One column in a normal window, two side by side in a wide one. */
  .flow {
    columns: 2 430px;
    column-gap: 56px;
  }
  .column h1 {
    margin-bottom: 10px;
    font-size: 22px;
    font-weight: 650;
    outline: none;
  }
  .column h2 {
    margin: 26px 0 4px;
    font-size: 15px;
    font-weight: 650;
    break-after: avoid;
  }
  .flow > h2:first-child {
    margin-top: 0;
  }
  .where button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    border-radius: 4px;
    cursor: pointer;
  }
  .where button:hover {
    color: var(--pin-accent-text);
  }
  .lead {
    max-width: 62ch;
    color: var(--pin-text-muted);
    line-height: 1.65;
  }
  .intro {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px 24px;
  }
  .intro p {
    flex: 1 1 260px;
  }
  .intro div {
    width: 150px;
    margin-inline: auto;
  }
  .push,
  select {
    height: 34px;
    padding: 0 12px;
    font-weight: 500;
  }
  .push:disabled {
    opacity: 0.6;
    cursor: default;
  }
  .main,
  .sure {
    border-radius: 6px;
    cursor: pointer;
    font-weight: 600;
  }
  .main {
    background: var(--pin-accent-strong);
    color: #fff;
  }
  .sure {
    background: var(--pin-danger-hover);
    color: #fff;
  }
  select {
    max-width: 220px;
    border: 1px solid var(--pin-border);
    border-radius: 6px;
    background: var(--pin-canvas);
    color: var(--pin-text);
    cursor: pointer;
  }
  .choice {
    height: 30px;
    padding: 0 12px;
  }
  .slide {
    display: flex;
    width: 220px;
    align-items: center;
    gap: 10px;
  }
  .slide input {
    min-width: 0;
    flex: 1;
  }
  .slide .number {
    min-width: 46px;
    text-align: end;
  }
  .number {
    font-variant-numeric: tabular-nums;
    font-weight: 600;
  }
  kbd {
    color: var(--pin-text-muted);
    font: inherit;
    font-size: 13px;
  }
  .remove {
    width: 32px;
    height: 32px;
  }
  @media (max-width: 639px) {
    label {
      width: 100%;
    }
    .page {
      padding: 14px 16px 24px;
    }
    .list {
      padding: 8px 10px;
    }
    .list nav button {
      min-height: 40px;
    }
    .column h1 {
      font-size: 19px;
    }
    .choice {
      padding: 0 10px;
    }
  }
</style>
