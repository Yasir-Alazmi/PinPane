<script lang="ts">
  import type { UiStrings } from '../i18n';
  import type {
    BackupPolicy,
    EditSaveMode,
    LanguageMode,
    PackProgressEvent,
    PackStatusInfo,
    PdfViewMode,
    PdfZoomMode,
    PinPaneSettings,
    ThemeMode,
    UpdateCheckResult,
    UpdateProgressEvent,
    WindowPreset,
    XlsxUiScript,
  } from '../types';
  import { isWindowsWebView, licensesPath } from '../ipc';
  import AddonsPage from './AddonsPage.svelte';
  import QuickWheelSettings from './QuickWheelSettings.svelte';
  import Icon, { type IconName } from './Icon.svelte';

  export type SettingsTab =
    | 'appearance'
    | 'window'
    | 'wheel'
    | 'viewers'
    | 'packs'
    | 'shortcuts'
    | 'storage';

  interface Props {
    open: boolean;
    initialTab?: SettingsTab;
    initialPackId?: string | null;
    settings: PinPaneSettings;
    appVersion: string;
    updateCheck: UpdateCheckResult | null;
    checkingUpdate: boolean;
    installingUpdate: boolean;
    updateProgress: UpdateProgressEvent | null;
    packs?: PackStatusInfo[];
    packProgress?: Record<string, PackProgressEvent | null>;
    refreshingPacks?: boolean;
    strings: UiStrings;
    isRtl: boolean;
    onClose: () => void;
    onUpdateSettings: (next: PinPaneSettings) => Promise<void>;
    onResetSettings: () => Promise<void>;
    onClearOfficeCache: () => Promise<number>;
    onClearSavedSession?: () => Promise<void>;
    onToggleAlwaysOnTopLive: (enabled: boolean) => Promise<void>;
    onToggleNoActivateLive: (enabled: boolean) => Promise<void>;
    onCheckForUpdate: () => Promise<void>;
    onInstallUpdate: () => Promise<void>;
    onRefreshPacks?: () => Promise<void>;
    onInstallPack?: (packId: string) => Promise<void>;
    onUninstallPack?: (packId: string) => Promise<void>;
    onSetPackEnabled?: (packId: string, enabled: boolean) => Promise<void>;
    onStopPackRuntime?: (packId: string) => Promise<void>;
    onOpenPackSample?: (path: string) => Promise<void>;
  }

  let {
    open,
    initialTab = 'appearance',
    initialPackId = null,
    settings,
    appVersion,
    updateCheck,
    checkingUpdate,
    installingUpdate,
    updateProgress,
    packs = [],
    packProgress = {},
    refreshingPacks = false,
    strings,
    isRtl,
    onClose,
    onUpdateSettings,
    onResetSettings,
    onClearOfficeCache,
    onClearSavedSession,
    onToggleAlwaysOnTopLive,
    onToggleNoActivateLive,
    onCheckForUpdate,
    onInstallUpdate,
    onRefreshPacks,
    onInstallPack,
    onUninstallPack,
    onSetPackEnabled,
    onStopPackRuntime,
    onOpenPackSample,
  }: Props = $props();

  let dialogRef = $state<HTMLDialogElement | null>(null);
  let activeTab = $state<SettingsTab>('appearance');
  let openPackId = $state<string | null>(null);
  let clearingCache = $state(false);
  let cacheNotice = $state<string | null>(null);
  let sessionNotice = $state<string | null>(null);
  let tokenDraft = $state('');
  let licensesFailed = $state(false);
  let resetArmed = $state(false);
  let resetTimer: ReturnType<typeof setTimeout> | null = null;
  let pressedOutside = false;

  const PRESET_LIST: WindowPreset[] = [
    'compact',
    'sideRight',
    'sideLeft',
    'standard',
    'maximized',
    'fullscreen',
  ];

  const NAV_ITEMS: Array<{ id: SettingsTab; icon: IconName }> = [
    { id: 'appearance', icon: 'palette' },
    { id: 'window', icon: 'windowLayout' },
    { id: 'wheel', icon: 'wand' },
    { id: 'viewers', icon: 'file' },
    { id: 'packs', icon: 'packs' },
    { id: 'shortcuts', icon: 'keyboard' },
    { id: 'storage', icon: 'download' },
  ];

  function tabLabel(id: SettingsTab): string {
    if (id === 'appearance') return strings.tabAppearance;
    if (id === 'window') return strings.tabWindow;
    if (id === 'wheel') return strings.wheelSectionTitle;
    if (id === 'viewers') return strings.tabViewers;
    if (id === 'packs') return strings.tabPacks;
    if (id === 'shortcuts') return strings.tabShortcuts;
    return strings.tabStorageUpdates;
  }

  function clearResetArm() {
    resetArmed = false;
    if (resetTimer !== null) {
      clearTimeout(resetTimer);
      resetTimer = null;
    }
  }

  $effect(() => {
    const dlg = dialogRef;
    if (!dlg) return;
    if (open && !dlg.open) {
      cacheNotice = null;
      sessionNotice = null;
      licensesFailed = false;
      clearResetArm();
      activeTab = initialTab;
      openPackId = initialPackId;
      tokenDraft = settings.githubUpdateToken;
      dlg.showModal();
    } else if (!open && dlg.open) {
      clearResetArm();
      dlg.close();
    }
  });

  async function patchSettings(patch: Partial<PinPaneSettings>) {
    const next: PinPaneSettings = { ...settings, ...patch };
    await onUpdateSettings(next);
  }

  async function handleClearCache() {
    clearingCache = true;
    try {
      const freedBytes = await onClearOfficeCache();
      const mb = (freedBytes / (1024 * 1024)).toFixed(2);
      cacheNotice = strings.cacheClearedMsg(mb);
    } finally {
      clearingCache = false;
    }
  }

  async function openLicenses() {
    try {
      await onOpenPackSample?.(await licensesPath());
    } catch {
      licensesFailed = true;
    }
  }

  function armReset() {
    clearResetArm();
    resetArmed = true;
    resetTimer = setTimeout(() => {
      resetArmed = false;
      resetTimer = null;
    }, 4000);
  }

  async function confirmReset() {
    clearResetArm();
    await onResetSettings();
  }

  function isPointerOutsideDialog(e: PointerEvent, dlg: HTMLDialogElement): boolean {
    const r = dlg.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }
</script>

<dialog
  bind:this={dialogRef}
  aria-labelledby="pinpane-settings-title"
  oncancel={(e) => {
    e.preventDefault();
    onClose();
  }}
  onpointerdown={(e) => {
    pressedOutside = dialogRef ? isPointerOutsideDialog(e, dialogRef) : false;
  }}
  onpointerup={(e) => {
    if (pressedOutside && dialogRef && isPointerOutsideDialog(e, dialogRef)) {
      onClose();
    }
    pressedOutside = false;
  }}
  class="m-auto p-0 border-0 max-w-[740px] w-[94vw] h-[min(560px,86vh)] rounded-2xl overflow-hidden"
>
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    class="w-full h-full flex flex-col rounded-2xl border text-xs overflow-hidden"
    style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text); box-shadow: var(--pin-shadow);"
  >
    <!-- Clean 48px Header -->
    <header
      class="h-12 px-4 border-b flex items-center justify-between gap-3 shrink-0"
      style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle);"
    >
      <div class="flex items-center gap-2 min-w-0">
        <span style="color: var(--pin-accent-text);">
          <Icon name="settings" size={16} />
        </span>
        <h1 id="pinpane-settings-title" class="text-sm font-semibold truncate">
          {strings.settingsTitle}
        </h1>
      </div>

      <button
        type="button"
        onclick={onClose}
        aria-label={strings.close}
        title={`${strings.close} (Esc)`}
        class="w-7 h-7 pin-btn-ghost shrink-0"
      >
        <Icon name="close" size={15} />
      </button>
    </header>

    <!-- Body: 188px Desktop Sidebar + Auto-Applied Content -->
    <div class="flex-1 min-h-0 flex flex-col sm:flex-row overflow-hidden">
      <nav
        aria-label="Settings sections"
        class="shrink-0 sm:w-[188px] border-b sm:border-b-0 sm:border-e p-2 flex sm:flex-col gap-1 overflow-x-auto no-scrollbar"
        style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle);"
      >
        {#each NAV_ITEMS.filter((n) => n.id !== 'wheel' || isWindowsWebView()) as nav (nav.id)}
          {@const active = activeTab === nav.id}
          <button
            type="button"
            onclick={() => {
              activeTab = nav.id;
              if (nav.id === 'packs') {
                openPackId = null;
                void onRefreshPacks?.();
              }
            }}
            aria-current={active ? 'page' : undefined}
            class={`px-2.5 py-2 rounded-lg flex items-center justify-between gap-2 text-start font-medium shrink-0 cursor-pointer transition-colors ${
              active ? '' : 'hover:bg-[var(--pin-hover)]'
            }`}
            style={active
              ? 'background-color: var(--pin-accent-soft); color: var(--pin-accent-text);'
              : 'color: var(--pin-text-muted);'}
          >
            <span class="inline-flex items-center gap-2 min-w-0">
              <Icon name={nav.icon} size={14} />
              <span class="truncate">{tabLabel(nav.id)}</span>
            </span>
            {#if (nav.id === 'storage' && updateCheck?.status === 'available') || (nav.id === 'packs' && packs.some((p) => p.state === 'downloading' || p.updateAvailable))}
              <span
                class="w-2 h-2 rounded-full shrink-0"
                style="background-color: var(--pin-accent);"
              ></span>
            {/if}
          </button>
        {/each}
      </nav>

      <div class="flex-1 overflow-y-auto p-4 sm:p-5 space-y-5" style="overscroll-behavior: contain;">
        {#if activeTab === 'appearance'}
          <div class="pin-card-group">
            <!-- Theme -->
            <div class="p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <span class="font-semibold">{strings.themeLabel}</span>
              <div class="pin-segmented" role="group" aria-label={strings.themeLabel}>
                {#each [
                  { id: 'dark' as ThemeMode, label: strings.themeDark, icon: 'moon' as const },
                  { id: 'light' as ThemeMode, label: strings.themeLight, icon: 'sun' as const },
                  { id: 'system' as ThemeMode, label: strings.themeSystem, icon: 'monitor' as const },
                ] as item}
                  <button
                    type="button"
                    aria-pressed={settings.theme === item.id}
                    onclick={() => void patchSettings({ theme: item.id })}
                    class="pin-segmented-item h-7 px-3 text-xs"
                  >
                    <Icon name={item.icon} size={13} />
                    <span>{item.label}</span>
                  </button>
                {/each}
              </div>
            </div>

            <!-- Language -->
            <div class="p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <span class="font-semibold">{strings.languageLabel}</span>
              <div class="pin-segmented" role="group" aria-label={strings.languageLabel}>
                {#each [
                  { id: 'ar' as LanguageMode, label: strings.languageAr },
                  { id: 'en' as LanguageMode, label: strings.languageEn },
                  { id: 'auto' as LanguageMode, label: strings.languageAuto },
                ] as item}
                  <button
                    type="button"
                    aria-pressed={settings.language === item.id}
                    onclick={() => void patchSettings({ language: item.id })}
                    class="pin-segmented-item h-7 px-3 text-xs"
                  >
                    <span>{item.label}</span>
                  </button>
                {/each}
              </div>
            </div>

            {#if isWindowsWebView()}
              <div class="p-3.5 flex items-center justify-between gap-4">
                <div>
                  <div class="font-semibold">{strings.explorerThumbnailsLabel}</div>
                  <div class="text-[11px]" style="color: var(--pin-text-subtle);">
                    {strings.explorerThumbnailsDesc}
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.explorerThumbnails}
                  aria-label={strings.explorerThumbnailsLabel}
                  onclick={() => void patchSettings({ explorerThumbnails: !settings.explorerThumbnails })}
                  class="pin-switch"
                >
                  <span class="pin-switch-thumb"></span>
                </button>
              </div>
            {/if}
          </div>
        {:else if activeTab === 'window'}
          <div class="pin-card-group">
            <div class="p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-2.5">
              <label for="default-preset-select" class="font-semibold">
                {strings.defaultPresetLabel}
              </label>
              <select
                id="default-preset-select"
                value={settings.defaultWindowPreset}
                onchange={(e) =>
                  void patchSettings({
                    defaultWindowPreset: (e.currentTarget as HTMLSelectElement).value as WindowPreset,
                  })}
                class="sm:w-56 px-2.5 py-1.5 rounded-lg border text-xs cursor-pointer"
                style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
              >
                {#each PRESET_LIST as p}
                  <option value={p}>{strings.presets[p].label} ({strings.presets[p].hint})</option>
                {/each}
              </select>
            </div>

            <div class="p-3.5 flex items-center justify-between gap-4">
              <div>
                <div class="font-semibold">{strings.rememberBoundsLabel}</div>
                <div class="text-[11px]" style="color: var(--pin-text-subtle);">
                  {strings.rememberBoundsDesc}
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={settings.rememberWindowBounds}
                aria-label={strings.rememberBoundsLabel}
                onclick={() => void patchSettings({ rememberWindowBounds: !settings.rememberWindowBounds })}
                class="pin-switch"
              >
                <span class="pin-switch-thumb"></span>
              </button>
            </div>

            <div class="p-3.5 flex items-center justify-between gap-4">
              <div>
                <div class="font-semibold">{strings.restoreSessionLabel}</div>
                <div class="text-[11px]" style="color: var(--pin-text-subtle);">
                  {strings.restoreSessionDesc}
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={settings.restoreLastSession}
                aria-label={strings.restoreSessionLabel}
                onclick={() => void patchSettings({ restoreLastSession: !settings.restoreLastSession })}
                class="pin-switch"
              >
                <span class="pin-switch-thumb"></span>
              </button>
            </div>

            <div class="p-3.5 flex items-center justify-between gap-4">
              <div>
                <div class="font-semibold">{strings.autoHideChromeLabel}</div>
                <div class="text-[11px]" style="color: var(--pin-text-subtle);">
                  {strings.autoHideChromeDesc}
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={settings.autoHideChrome}
                aria-label={strings.autoHideChromeLabel}
                onclick={() => void patchSettings({ autoHideChrome: !settings.autoHideChrome })}
                class="pin-switch"
              >
                <span class="pin-switch-thumb"></span>
              </button>
            </div>
          </div>

          <div class="pin-card-group">
            <div class="p-3.5 flex items-center justify-between gap-4">
              <div>
                <div class="font-semibold">{strings.defaultAlwaysOnTopLabel}</div>
                <div class="text-[11px]" style="color: var(--pin-text-subtle);">
                  {strings.defaultAlwaysOnTopDesc}
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={settings.defaultAlwaysOnTop}
                aria-label={strings.defaultAlwaysOnTopLabel}
                onclick={() => {
                  const next = !settings.defaultAlwaysOnTop;
                  void patchSettings({ defaultAlwaysOnTop: next });
                  void onToggleAlwaysOnTopLive(next);
                }}
                class="pin-switch"
              >
                <span class="pin-switch-thumb"></span>
              </button>
            </div>

            <div class="p-3.5 flex items-center justify-between gap-4">
              <div>
                <div class="font-semibold">{strings.defaultNoActivateLabel}</div>
                <div class="text-[11px]" style="color: var(--pin-text-subtle);">
                  {strings.defaultNoActivateDesc}
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={settings.defaultNoActivate}
                aria-label={strings.defaultNoActivateLabel}
                onclick={() => {
                  const next = !settings.defaultNoActivate;
                  void patchSettings({ defaultNoActivate: next });
                  void onToggleNoActivateLive(next);
                }}
                class="pin-switch"
              >
                <span class="pin-switch-thumb"></span>
              </button>
            </div>

            <div class="p-3.5 space-y-2">
              <div class="flex items-center justify-between">
                <span class="font-semibold">{strings.defaultOpacityLabel}</span>
                <span class="mono-data font-semibold" style="color: var(--pin-accent-text);">
                  {Math.round(settings.defaultOpacity * 100)}%
                </span>
              </div>
              <input
                type="range"
                min="20"
                max="100"
                value={Math.round(settings.defaultOpacity * 100)}
                aria-label={strings.defaultOpacityLabel}
                onchange={(e) =>
                  void patchSettings({
                    defaultOpacity: Number((e.currentTarget as HTMLInputElement).value) / 100,
                  })}
                class="w-full pin-slider"
              />
            </div>
          </div>
        {:else if activeTab === 'wheel'}
          <QuickWheelSettings
            {settings}
            {strings}
            onPatch={patchSettings}
            onOpenOffice={() => {
              openPackId = 'office-engine';
              activeTab = 'packs';
              void onRefreshPacks?.();
            }}
          />
        {:else if activeTab === 'viewers'}
          <!-- PDF Section -->
          <section class="space-y-2">
            <h2 class="text-[11px] font-semibold uppercase tracking-wider px-1" style="color: var(--pin-text-subtle);">
              {strings.sectionPdf}
            </h2>
            <div class="pin-card-group">
              <div class="p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-2.5">
                <span class="font-semibold">{strings.pdfViewModeLabel}</span>
                <div class="pin-segmented" role="group" aria-label={strings.pdfViewModeLabel}>
                  {#each [
                    { id: 'continuous' as PdfViewMode, label: strings.viewContinuous, icon: 'continuous' as const },
                    { id: 'single' as PdfViewMode, label: strings.viewSingle, icon: 'singlePage' as const },
                    { id: 'grid' as PdfViewMode, label: strings.viewGrid, icon: 'grid' as const },
                  ] as item}
                    <button
                      type="button"
                      aria-pressed={settings.pdfViewMode === item.id}
                      onclick={() => void patchSettings({ pdfViewMode: item.id })}
                      class="pin-segmented-item h-7 px-2.5 text-xs"
                    >
                      <Icon name={item.icon} size={13} />
                      <span>{item.label}</span>
                    </button>
                  {/each}
                </div>
              </div>

              <div class="p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-2.5">
                <span class="font-semibold">{strings.pdfZoomModeLabel}</span>
                <div class="pin-segmented" role="group" aria-label={strings.pdfZoomModeLabel}>
                  {#each [
                    { id: 'fitWidth' as PdfZoomMode, label: strings.fitWidth },
                    { id: 'fitPage' as PdfZoomMode, label: strings.fitPage },
                    { id: 'custom' as PdfZoomMode, label: strings.pdfZoomModeCustom },
                  ] as item}
                    <button
                      type="button"
                      aria-pressed={settings.pdfZoomMode === item.id}
                      onclick={() => void patchSettings({ pdfZoomMode: item.id })}
                      class="pin-segmented-item h-7 px-2.5 text-xs"
                    >
                      <span>{item.label}</span>
                    </button>
                  {/each}
                </div>
              </div>

              <div
                class={`p-3.5 space-y-2 transition-opacity ${
                  settings.pdfZoomMode !== 'custom' ? 'opacity-45' : ''
                }`}
              >
                <div class="flex items-center justify-between">
                  <span class="font-semibold">{strings.pdfDefaultZoomLabel}</span>
                  <span class="mono-data font-semibold" style="color: var(--pin-accent-text);">
                    {settings.pdfDefaultZoomPercent}%
                  </span>
                </div>
                <input
                  type="range"
                  min="50"
                  max="300"
                  step="5"
                  disabled={settings.pdfZoomMode !== 'custom'}
                  value={settings.pdfDefaultZoomPercent}
                  aria-label={strings.pdfDefaultZoomLabel}
                  onchange={(e) =>
                    void patchSettings({
                      pdfDefaultZoomPercent: Number((e.currentTarget as HTMLInputElement).value),
                    })}
                  class="w-full pin-slider"
                />
              </div>

              <div class="p-3.5 flex items-center justify-between gap-4">
                <div>
                  <div class="font-semibold">{strings.pdfShowThumbnailsLabel}</div>
                  <div class="text-[11px]" style="color: var(--pin-text-subtle);">
                    {strings.pdfShowThumbnailsDesc}
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.pdfShowThumbnails}
                  aria-label={strings.pdfShowThumbnailsLabel}
                  onclick={() => void patchSettings({ pdfShowThumbnails: !settings.pdfShowThumbnails })}
                  class="pin-switch"
                >
                  <span class="pin-switch-thumb"></span>
                </button>
              </div>
            </div>
          </section>

          <!-- Sheets & Markdown Section -->
          <section class="space-y-2">
            <h2 class="text-[11px] font-semibold uppercase tracking-wider px-1" style="color: var(--pin-text-subtle);">
              {strings.sectionSheetsMarkdown}
            </h2>
            <div class="pin-card-group">
              <div class="p-3.5 flex items-center justify-between gap-4">
                <div>
                  <div class="font-semibold">{strings.sheetAutoRtlLabel}</div>
                  <div class="text-[11px]" style="color: var(--pin-text-subtle);">
                    {strings.sheetAutoRtlDesc}
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.sheetAutoRtl}
                  aria-label={strings.sheetAutoRtlLabel}
                  onclick={() => void patchSettings({ sheetAutoRtl: !settings.sheetAutoRtl })}
                  class="pin-switch"
                >
                  <span class="pin-switch-thumb"></span>
                </button>
              </div>

              <div class="p-3.5 flex items-center justify-between gap-4">
                <div>
                  <div class="font-semibold">{strings.sheetDenseRowsLabel}</div>
                  <div class="text-[11px]" style="color: var(--pin-text-subtle);">
                    {strings.sheetDenseRowsDesc}
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.sheetDenseRows}
                  aria-label={strings.sheetDenseRowsLabel}
                  onclick={() => void patchSettings({ sheetDenseRows: !settings.sheetDenseRows })}
                  class="pin-switch"
                >
                  <span class="pin-switch-thumb"></span>
                </button>
              </div>

              <div class="p-3.5 space-y-2">
                <div class="flex items-center justify-between">
                  <span class="font-semibold">{strings.markdownFontSizeLabel}</span>
                  <span class="mono-data font-semibold" style="color: var(--pin-accent-text);">
                    {settings.markdownFontSize} px
                  </span>
                </div>
                <input
                  type="range"
                  min="12"
                  max="24"
                  value={settings.markdownFontSize}
                  aria-label={strings.markdownFontSizeLabel}
                  onchange={(e) =>
                    void patchSettings({
                      markdownFontSize: Number((e.currentTarget as HTMLInputElement).value),
                    })}
                  class="w-full pin-slider"
                />
                <p
                  class="pt-1 leading-relaxed"
                  style={`font-size: ${settings.markdownFontSize}px; color: var(--pin-text-muted);`}
                >
                  {strings.markdownSamplePreview}
                </p>
              </div>
            </div>
          </section>

          <!-- Office Conversion Section -->
          <section class="space-y-2">
            <h2 class="text-[11px] font-semibold uppercase tracking-wider px-1" style="color: var(--pin-text-subtle);">
              {strings.sectionOffice}
            </h2>
            <div class="pin-card-group">
              <div class="p-3.5 flex items-center justify-between gap-4">
                <div>
                  <div class="font-semibold">{strings.officeHiddenSlidesLabel}</div>
                  <div class="text-[11px]" style="color: var(--pin-text-subtle);">
                    {strings.officeHiddenSlidesDesc}
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.officeRenderHiddenSlides}
                  aria-label={strings.officeHiddenSlidesLabel}
                  onclick={() =>
                    void patchSettings({ officeRenderHiddenSlides: !settings.officeRenderHiddenSlides })}
                  class="pin-switch"
                >
                  <span class="pin-switch-thumb"></span>
                </button>
              </div>

              <div class="p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-2.5">
                <span class="font-semibold">{strings.officeXlsxScriptLabel}</span>
                <div class="pin-segmented" role="group" aria-label={strings.officeXlsxScriptLabel}>
                  {#each [
                    { id: 'latin' as XlsxUiScript, label: strings.officeXlsxScriptLatin },
                    { id: 'hangul' as XlsxUiScript, label: strings.officeXlsxScriptHangul },
                  ] as item}
                    <button
                      type="button"
                      aria-pressed={settings.officeXlsxUiScript === item.id}
                      onclick={() => void patchSettings({ officeXlsxUiScript: item.id })}
                      class="pin-segmented-item h-7 px-3 text-xs"
                    >
                      <span>{item.label}</span>
                    </button>
                  {/each}
                </div>
              </div>
            </div>
          </section>

          <!-- Editing & File Safety Section -->
          <section class="space-y-2">
            <h2 class="text-[11px] font-semibold uppercase tracking-wider px-1" style="color: var(--pin-text-subtle);">
              {strings.sectionEditSafety}
            </h2>
            <div class="pin-card-group">
              <div class="p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-2.5">
                <div>
                  <div class="font-semibold">{strings.editSaveModeLabel}</div>
                  <div class="text-[11px]" style="color: var(--pin-text-subtle);">
                    {strings.editSaveModeDesc}
                  </div>
                </div>
                <div class="pin-segmented shrink-0" role="group" aria-label={strings.editSaveModeLabel}>
                  {#each [
                    { id: 'safeCopyPrompt' as EditSaveMode, label: strings.editSaveModeSafeCopy },
                    { id: 'directSave' as EditSaveMode, label: strings.editSaveModeDirect },
                  ] as item}
                    <button
                      type="button"
                      aria-pressed={settings.editSaveMode === item.id}
                      onclick={() => void patchSettings({ editSaveMode: item.id })}
                      class="pin-segmented-item h-7 px-2.5 text-xs"
                    >
                      <span>{item.label}</span>
                    </button>
                  {/each}
                </div>
              </div>

              <div class="p-3.5 flex items-center justify-between gap-4">
                <div>
                  <div class="font-semibold">{strings.editCreateBackupLabel}</div>
                  <div class="text-[11px]" style="color: var(--pin-text-subtle);">
                    {strings.editCreateBackupDesc}
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.editCreateBackup}
                  aria-label={strings.editCreateBackupLabel}
                  onclick={() => void patchSettings({ editCreateBackup: !settings.editCreateBackup })}
                  class="pin-switch"
                >
                  <span class="pin-switch-thumb"></span>
                </button>
              </div>

              {#if settings.editCreateBackup}
                <div class="p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-2.5">
                  <div>
                    <div class="font-semibold">{strings.editBackupPolicyLabel}</div>
                    <div class="text-[11px]" style="color: var(--pin-text-subtle);">
                      {strings.editBackupPolicyDesc}
                    </div>
                  </div>
                  <div class="pin-segmented shrink-0" role="group" aria-label={strings.editBackupPolicyLabel}>
                    {#each [
                      { id: 'originalOnce' as BackupPolicy, label: strings.editBackupPolicyOnce },
                      { id: 'everySave' as BackupPolicy, label: strings.editBackupPolicyEvery },
                    ] as item}
                      <button
                        type="button"
                        aria-pressed={settings.editBackupPolicy === item.id}
                        onclick={() => void patchSettings({ editBackupPolicy: item.id })}
                        class="pin-segmented-item h-7 px-2.5 text-xs"
                      >
                        <span>{item.label}</span>
                      </button>
                    {/each}
                  </div>
                </div>
              {/if}

              <div class="p-3.5 flex items-center justify-between gap-4">
                <div>
                  <div class="font-semibold">{strings.editConfirmDiscardLabel}</div>
                  <div class="text-[11px]" style="color: var(--pin-text-subtle);">
                    {strings.editConfirmDiscardDesc}
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.editConfirmBeforeDiscard}
                  aria-label={strings.editConfirmDiscardLabel}
                  onclick={() =>
                    void patchSettings({ editConfirmBeforeDiscard: !settings.editConfirmBeforeDiscard })}
                  class="pin-switch"
                >
                  <span class="pin-switch-thumb"></span>
                </button>
              </div>
            </div>
          </section>
        {:else if activeTab === 'packs'}
          <AddonsPage
            {packs}
            progress={packProgress}
            refreshing={refreshingPacks}
            {strings}
            locale={isRtl ? 'ar' : 'en'}
            initialId={openPackId}
            onRefresh={onRefreshPacks}
            onInstall={onInstallPack}
            onUninstall={onUninstallPack}
            onSetEnabled={onSetPackEnabled}
            onStop={onStopPackRuntime}
            onOpenFile={onOpenPackSample}
          />
        {:else if activeTab === 'shortcuts'}
          <section class="space-y-2">
            <h2 class="text-[11px] font-semibold uppercase tracking-wider px-1" style="color: var(--pin-text-subtle);">
              {strings.shortcutsGlobalTitle}
            </h2>
            <div class="pin-card-group">
              {#each strings.globalShortcutItems as item}
                <div class="px-3.5 py-2.5 flex items-center justify-between gap-3">
                  <span style="color: var(--pin-text-muted);">{item.desc}</span>
                  <kbd
                    class="px-2 py-0.5 rounded-md border text-[11px] mono-data shrink-0"
                    style="background-color: var(--pin-chrome); border-color: var(--pin-border); color: var(--pin-text);"
                  >
                    {item.keys}
                  </kbd>
                </div>
              {/each}
            </div>
          </section>

          <section class="space-y-2">
            <h2 class="text-[11px] font-semibold uppercase tracking-wider px-1" style="color: var(--pin-text-subtle);">
              {strings.shortcutsWorkspaceTitle}
            </h2>
            <div class="pin-card-group">
              {#each strings.workspaceShortcutItems as item}
                <div class="px-3.5 py-2.5 flex items-center justify-between gap-3">
                  <span style="color: var(--pin-text-muted);">{item.desc}</span>
                  <kbd
                    class="px-2 py-0.5 rounded-md border text-[11px] mono-data shrink-0"
                    style="background-color: var(--pin-chrome); border-color: var(--pin-border); color: var(--pin-text);"
                  >
                    {item.keys}
                  </kbd>
                </div>
              {/each}
            </div>
          </section>
        {:else}
          {@const dlPct =
            updateProgress && updateProgress.totalBytes && updateProgress.totalBytes > 0
              ? Math.min(
                  100,
                  Math.round((updateProgress.downloadedBytes / updateProgress.totalBytes) * 100),
                )
              : null}

          <section class="space-y-2">
            <h2 class="text-[11px] font-semibold uppercase tracking-wider px-1" style="color: var(--pin-text-subtle);">
              {strings.updatesTitle}
            </h2>
            <div class="pin-card-group">
              <div class="p-3.5 flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2">
                  <span class="font-semibold">{strings.currentVersionLabel}</span>
                  <span
                    class="px-2 py-0.5 rounded-full border mono-data text-[11px] font-semibold"
                    style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);"
                  >
                    v{appVersion}
                  </span>
                </div>

                <div class="flex items-center gap-2">
                  {#if updateCheck}
                    <span class="text-[11px] mono-data" style="color: var(--pin-text-subtle);">
                      {strings.updateAuthSource(updateCheck.authSource)}
                    </span>
                  {/if}
                  <button
                    type="button"
                    disabled={checkingUpdate || installingUpdate}
                    onclick={() => void onCheckForUpdate()}
                    class="h-7 px-2.5 gap-1.5 font-medium pin-btn-surface disabled:opacity-50"
                  >
                    <Icon name="refresh" size={13} />
                    <span>{checkingUpdate ? strings.checkingUpdates : strings.checkUpdatesNow}</span>
                  </button>
                </div>
              </div>

              <div class="p-3.5 flex items-center justify-between gap-4">
                <div>
                  <div class="font-semibold">{strings.autoCheckUpdatesLabel}</div>
                  <div class="text-[11px]" style="color: var(--pin-text-subtle);">
                    {strings.autoCheckUpdatesDesc}
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.autoCheckUpdates}
                  aria-label={strings.autoCheckUpdatesLabel}
                  onclick={() => void patchSettings({ autoCheckUpdates: !settings.autoCheckUpdates })}
                  class="pin-switch"
                >
                  <span class="pin-switch-thumb"></span>
                </button>
              </div>

              {#if updateCheck}
                <div class="p-3.5 space-y-2">
                  {#if updateCheck.status === 'available' && updateCheck.latestVersion}
                    <div
                      class="p-3 rounded-lg border space-y-2"
                      style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border);"
                    >
                      <div class="flex flex-wrap items-center justify-between gap-2">
                        <span class="font-bold" style="color: var(--pin-accent-text);">
                          {strings.updateAvailableTitle(updateCheck.latestVersion)}
                        </span>
                        <button
                          type="button"
                          disabled={installingUpdate}
                          onclick={() => void onInstallUpdate()}
                          class="px-3 py-1.5 rounded-lg inline-flex items-center gap-1.5 font-semibold cursor-pointer disabled:opacity-50"
                          style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
                        >
                          <Icon name="download" size={13} />
                          <span>
                            {#if installingUpdate}
                              {dlPct !== null
                                ? strings.updateDownloadingPct(dlPct)
                                : strings.installingUpdate}
                            {:else}
                              {strings.updateNow}
                            {/if}
                          </span>
                        </button>
                      </div>
                      {#if updateCheck.notes}
                        <pre
                          class="text-[11px] whitespace-pre-wrap leading-relaxed font-sans"
                          style="color: var(--pin-text-muted);"
                        >{updateCheck.notes}</pre>
                      {/if}
                      {#if installingUpdate && dlPct !== null}
                        <div class="w-full h-1.5 rounded-full overflow-hidden" style="background-color: var(--pin-canvas);">
                          <div
                            class="h-full transition-all"
                            style={`width: ${dlPct}%; background-color: var(--pin-accent);`}
                          ></div>
                        </div>
                      {/if}
                    </div>
                  {:else if updateCheck.status === 'upToDate'}
                    <p class="text-[11px] font-medium" style="color: var(--pin-text-muted);">
                      {updateCheck.message === 'no_releases_published'
                        ? strings.updateNoReleases
                        : strings.updateUpToDate}
                    </p>
                  {:else if updateCheck.status === 'authRequired'}
                    <p class="text-[11px] font-medium" style="color: var(--pin-amber);">
                      {strings.updateAuthRequired}
                    </p>
                  {:else}
                    <p class="text-[11px] font-medium" style="color: var(--pin-danger);">
                      {strings.updateErrorPrefix} {updateCheck.message ?? 'Unknown error'}
                    </p>
                  {/if}
                </div>
              {/if}

              <details class="p-3.5 group">
                <summary class="font-medium cursor-pointer select-none list-none [&::-webkit-details-marker]:hidden flex items-center justify-between gap-2" style="color: var(--pin-text-muted);">
                  <span>{strings.privateTokenDisclosure}</span>
                  <Icon name="chevronDown" size={13} class="transition-transform group-open:rotate-180" />
                </summary>
                <div class="mt-2.5 space-y-2">
                  <p class="text-[11px]" style="color: var(--pin-text-subtle);">
                    {strings.privateTokenDesc}
                  </p>
                  <div class="flex items-center gap-2">
                    <input
                      id="pinpane-gh-token"
                      type="password"
                      autocomplete="off"
                      bind:value={tokenDraft}
                      aria-label={strings.privateTokenDisclosure}
                      placeholder={strings.privateTokenPlaceholder}
                      class="flex-1 px-2.5 py-1.5 rounded-lg border text-xs outline-none mono-data"
                      style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
                    />
                    <button
                      type="button"
                      onclick={() => void patchSettings({ githubUpdateToken: tokenDraft.trim() })}
                      class="px-3 py-1.5 rounded-lg font-medium cursor-pointer"
                      style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
                    >
                      {strings.saveToken}
                    </button>
                    {#if settings.githubUpdateToken}
                      <button
                        type="button"
                        onclick={() => {
                          tokenDraft = '';
                          void patchSettings({ githubUpdateToken: '' });
                        }}
                        class="px-2.5 py-1.5 pin-btn-surface"
                      >
                        {strings.clearToken}
                      </button>
                    {/if}
                  </div>
                </div>
              </details>
            </div>
          </section>

          <section class="space-y-2">
            <h2 class="text-[11px] font-semibold uppercase tracking-wider px-1" style="color: var(--pin-text-subtle);">
              {strings.aboutTitle}
            </h2>
            <div class="pin-card-group">
              <div class="p-3.5 space-y-2.5">
                <p class="text-[11px]" style="color: var(--pin-text-subtle);">{strings.aboutDesc}</p>
                <p class="text-[11px]" style="color: var(--pin-text-muted);">
                  {strings.sourceCodeLabel}:
                  <bdi class="select-text mono-data">github.com/Yasir-Alazmi/PinPane</bdi>
                </p>
                <button
                  type="button"
                  onclick={() => void openLicenses()}
                  class="h-8 px-3 gap-1.5 font-medium pin-btn-surface"
                >
                  <Icon name="file" size={13} />
                  <span>{strings.openLicenses}</span>
                </button>
                {#if licensesFailed}
                  <p role="alert" class="text-[11px] font-medium" style="color: var(--pin-danger);">
                    {strings.licensesMissing}
                  </p>
                {/if}
              </div>
            </div>
          </section>

          <section class="space-y-2">
            <h2 class="text-[11px] font-semibold uppercase tracking-wider px-1" style="color: var(--pin-text-subtle);">
              {strings.storageTitle}
            </h2>
            <div class="pin-card-group">
              <div class="p-3.5 space-y-2.5">
                <p class="text-[11px]" style="color: var(--pin-text-subtle);">
                  {strings.officeCacheDesc}
                </p>
                <div class="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    disabled={clearingCache}
                    onclick={handleClearCache}
                    class="h-8 px-3 gap-1.5 font-medium pin-btn-surface disabled:opacity-50"
                  >
                    <Icon name="trash" size={13} />
                    <span>{clearingCache ? strings.clearingCache : strings.clearOfficeCache}</span>
                  </button>
                  {#if cacheNotice}
                    <span class="text-[11px] font-medium" style="color: var(--pin-accent-text);">
                      {cacheNotice}
                    </span>
                  {/if}
                  {#if onClearSavedSession}
                    <button
                      type="button"
                      onclick={async () => {
                        await onClearSavedSession();
                        sessionNotice = strings.sessionClearedMsg;
                      }}
                      class="h-8 px-3 gap-1.5 font-medium pin-btn-surface"
                    >
                      <Icon name="history" size={13} />
                      <span>{strings.clearSavedSession}</span>
                    </button>
                  {/if}
                  {#if sessionNotice}
                    <span class="text-[11px] font-medium" style="color: var(--pin-accent-text);">
                      {sessionNotice}
                    </span>
                  {/if}
                </div>
              </div>

              <div class="p-3.5 flex flex-wrap items-center justify-between gap-2">
                <span class="font-semibold">{strings.resetAllSettings}</span>
                {#if !resetArmed}
                  <button
                    type="button"
                    onclick={armReset}
                    class="h-8 px-3 gap-1.5 font-medium pin-btn-surface"
                    style="color: var(--pin-danger);"
                  >
                    <Icon name="refresh" size={13} />
                    <span>{strings.resetAllSettings}</span>
                  </button>
                {:else}
                  <div class="flex items-center gap-1.5">
                    <button
                      type="button"
                      onclick={() => void confirmReset()}
                      class="h-8 px-3 rounded-lg font-semibold cursor-pointer"
                      style="background-color: var(--pin-danger); color: #ffffff;"
                    >
                      {strings.confirmReset}
                    </button>
                    <button
                      type="button"
                      onclick={clearResetArm}
                      class="h-8 px-2.5 font-medium pin-btn-surface"
                    >
                      {strings.cancel}
                    </button>
                  </div>
                {/if}
              </div>
            </div>
          </section>
        {/if}
      </div>
    </div>
  </div>
</dialog>
