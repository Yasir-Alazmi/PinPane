<script lang="ts">
  import type { UiStrings } from '../i18n';
  import type {
    BackupPolicy,
    EditSaveMode,
    LanguageMode,
    PackProgressEvent,
    PackRuntimeState,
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
  import { isWindowsWebView } from '../ipc';
  import QuickWheelSettings from './QuickWheelSettings.svelte';
  import Icon, { type IconName } from './Icon.svelte';

  export type SettingsTab =
    | 'appearance'
    | 'window'
    | 'viewers'
    | 'packs'
    | 'shortcuts'
    | 'storage';

  interface Props {
    open: boolean;
    initialTab?: SettingsTab;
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
  }

  let {
    open,
    initialTab = 'appearance',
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
  }: Props = $props();

  let dialogRef = $state<HTMLDialogElement | null>(null);
  let activeTab = $state<SettingsTab>('appearance');
  let clearingCache = $state(false);
  let cacheNotice = $state<string | null>(null);
  let sessionNotice = $state<string | null>(null);
  let tokenDraft = $state('');
  let resetArmed = $state(false);
  let resetTimer: ReturnType<typeof setTimeout> | null = null;
  let pressedOutside = false;
  let pendingPackOps = $state<Record<string, boolean>>({});

  function formatPackBytes(bytes: number | null | undefined): string {
    if (bytes === null || bytes === undefined || !Number.isFinite(bytes) || bytes <= 0) {
      return '0 MB';
    }
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function packBadgeStyle(state: PackRuntimeState): string {
    if (state === 'running' || state === 'downloading') {
      return 'background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);';
    }
    if (state === 'installedIdle') {
      return 'background-color: var(--pin-surface); border-color: var(--pin-accent-border); color: var(--pin-accent-text);';
    }
    if (state === 'error') {
      return 'background-color: var(--pin-danger-soft); border-color: var(--pin-danger); color: var(--pin-danger);';
    }
    return 'background-color: var(--pin-surface); border-color: var(--pin-border); color: var(--pin-text-muted);';
  }

  async function runPackAction(packId: string, fn?: () => Promise<void> | undefined) {
    if (!fn || pendingPackOps[packId]) return;
    pendingPackOps = { ...pendingPackOps, [packId]: true };
    try {
      await fn();
    } finally {
      pendingPackOps = { ...pendingPackOps, [packId]: false };
    }
  }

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
    { id: 'viewers', icon: 'file' },
    { id: 'packs', icon: 'packs' },
    { id: 'shortcuts', icon: 'keyboard' },
    { id: 'storage', icon: 'download' },
  ];

  function tabLabel(id: SettingsTab): string {
    if (id === 'appearance') return strings.tabAppearance;
    if (id === 'window') return strings.tabWindow;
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
      clearResetArm();
      activeTab = initialTab;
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
        {#each NAV_ITEMS as nav}
          {@const active = activeTab === nav.id}
          <button
            type="button"
            onclick={() => {
              activeTab = nav.id;
              if (nav.id === 'packs') {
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
            {#if (nav.id === 'storage' && updateCheck?.status === 'available') || (nav.id === 'packs' && packs.some((p) => p.state === 'downloading'))}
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
          {#if isWindowsWebView()}
            <QuickWheelSettings {settings} {strings} onPatch={patchSettings} />
          {/if}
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
          {@const activePacks = packs.filter((p) => p.kind !== 'comingSoon')}
          {@const upcomingPacks = packs.filter((p) => p.kind === 'comingSoon')}

          <!-- Core-Independence Banner -->
          <div
            class="p-3.5 rounded-xl border flex flex-col sm:flex-row sm:items-center justify-between gap-3"
            style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border);"
          >
            <div class="space-y-0.5 min-w-0">
              <div class="font-semibold flex items-center gap-1.5" style="color: var(--pin-accent-text);">
                <Icon name="packs" size={14} />
                <span>{strings.packsCoreBannerTitle}</span>
              </div>
              <p class="text-[11px] leading-relaxed" style="color: var(--pin-text-muted);">
                {strings.packsCoreBannerDesc}
              </p>
            </div>
            <button
              type="button"
              disabled={refreshingPacks}
              onclick={() => void onRefreshPacks?.()}
              class="h-8 px-3 gap-1.5 font-medium pin-btn-surface shrink-0 disabled:opacity-50"
            >
              <Icon name="refresh" size={13} class={refreshingPacks ? 'animate-spin' : ''} />
              <span>{refreshingPacks ? strings.packsRefreshing : strings.packsRefreshBtn}</span>
            </button>
          </div>

          <!-- Available & Installed Packs -->
          <section class="space-y-2">
            <h2 class="text-[11px] font-semibold uppercase tracking-wider px-1" style="color: var(--pin-text-subtle);">
              {strings.packsAvailableTitle}
            </h2>
            <div class="space-y-2.5">
              {#each activePacks as pack (pack.id)}
                {@const info = strings.packCatalogInfo(pack.id)}
                {@const prog = packProgress[pack.id] ?? null}
                {@const isBusy = Boolean(pendingPackOps[pack.id]) || pack.state === 'downloading'}
                {@const pct =
                  prog && prog.totalBytes && prog.totalBytes > 0
                    ? Math.min(100, Math.round((prog.downloadedBytes / prog.totalBytes) * 100))
                    : null}
                {@const hasUpdate =
                  pack.kind === 'sidecarBinary' &&
                  pack.installed &&
                  pack.remoteVersion &&
                  pack.version &&
                  pack.remoteVersion !== pack.version}

                <div class="pin-card-group p-3.5 space-y-2.5">
                  <div class="flex flex-wrap items-start justify-between gap-2.5">
                    <div class="space-y-1 min-w-0 flex-1">
                      <div class="flex flex-wrap items-center gap-1.5">
                        <span class="font-semibold text-[13px]" style="color: var(--pin-text);">
                          {info.title}
                        </span>
                        <span
                          class="px-1.5 py-0.5 rounded text-[10px] font-medium border"
                          style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle); color: var(--pin-text-muted);"
                        >
                          {info.kindLabel}
                        </span>
                        {#if pack.version || pack.remoteVersion}
                          <span
                            class="px-1.5 py-0.5 rounded mono-data text-[10px] font-semibold border"
                            style="background-color: var(--pin-surface); border-color: var(--pin-border); color: var(--pin-text-subtle);"
                          >
                            v{pack.version ?? pack.remoteVersion}
                          </span>
                        {/if}
                        <span
                          class="px-2 py-0.5 rounded-full border text-[10px] font-semibold inline-flex items-center gap-1"
                          style={packBadgeStyle(pack.state)}
                        >
                          {#if pack.state === 'running'}
                            <span
                              class="w-1.5 h-1.5 rounded-full"
                              style="background-color: var(--pin-accent);"
                            ></span>
                          {/if}
                          <span>{strings.packStateLabel(pack.state)}</span>
                          {#if pack.state === 'running' && pack.pid}
                            <span class="mono-data opacity-85">({strings.packPidBadge(pack.pid)})</span>
                          {/if}
                        </span>
                      </div>
                      <p class="text-[11px] leading-relaxed" style="color: var(--pin-text-subtle);">
                        {info.desc}
                      </p>
                    </div>

                    <div class="flex items-center gap-1.5 shrink-0">
                      {#if pack.kind === 'sidecarBinary'}
                        {#if !pack.installed}
                          <button
                            type="button"
                            disabled={isBusy}
                            onclick={() => void runPackAction(pack.id, () => onInstallPack?.(pack.id))}
                            class="h-8 px-3 rounded-lg inline-flex items-center gap-1.5 font-semibold cursor-pointer disabled:opacity-50"
                            style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
                          >
                            <Icon name="download" size={13} />
                            <span>{strings.packInstallBtn}</span>
                          </button>
                        {:else}
                          {#if pack.state === 'running'}
                            <button
                              type="button"
                              disabled={isBusy}
                              onclick={() => void runPackAction(pack.id, () => onStopPackRuntime?.(pack.id))}
                              class="h-7 px-2.5 gap-1 text-[11px] font-medium pin-btn-surface disabled:opacity-50"
                            >
                              <span>{strings.packStopBtn}</span>
                            </button>
                          {/if}
                          {#if hasUpdate}
                            <button
                              type="button"
                              disabled={isBusy}
                              onclick={() => void runPackAction(pack.id, () => onInstallPack?.(pack.id))}
                              class="h-7 px-2.5 rounded-md inline-flex items-center gap-1 text-[11px] font-semibold cursor-pointer disabled:opacity-50"
                              style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
                            >
                              <Icon name="download" size={12} />
                              <span>{strings.packUpdateBtn} (v{pack.remoteVersion})</span>
                            </button>
                          {/if}
                          <button
                            type="button"
                            role="switch"
                            disabled={isBusy}
                            aria-checked={pack.enabled}
                            aria-label={`${pack.enabled ? strings.packDisableBtn : strings.packEnableBtn} ${info.title}`}
                            onclick={() =>
                              void runPackAction(pack.id, () => onSetPackEnabled?.(pack.id, !pack.enabled))}
                            class="pin-switch disabled:opacity-50"
                          >
                            <span class="pin-switch-thumb"></span>
                          </button>
                          <button
                            type="button"
                            disabled={isBusy}
                            onclick={() => void runPackAction(pack.id, () => onUninstallPack?.(pack.id))}
                            aria-label={`${strings.packUninstallBtn} ${info.title}`}
                            title={strings.packUninstallBtn}
                            class="h-7 px-2 gap-1 text-[11px] font-medium pin-btn-surface disabled:opacity-50"
                            style="color: var(--pin-danger);"
                          >
                            <Icon name="trash" size={12} />
                            <span class="hidden sm:inline">{strings.packUninstallBtn}</span>
                          </button>
                        {/if}
                      {:else if pack.kind === 'builtinLazy'}
                        <button
                          type="button"
                          role="switch"
                          disabled={isBusy}
                          aria-checked={pack.enabled}
                          aria-label={`${pack.enabled ? strings.packDisableBtn : strings.packEnableBtn} ${info.title}`}
                          onclick={() =>
                            void runPackAction(pack.id, () => onSetPackEnabled?.(pack.id, !pack.enabled))}
                          class="pin-switch disabled:opacity-50"
                        >
                          <span class="pin-switch-thumb"></span>
                        </button>
                      {/if}
                    </div>
                  </div>

                  <!-- Metadata & Extension Badges -->
                  <div class="flex flex-wrap items-center justify-between gap-2 text-[10.5px]" style="color: var(--pin-text-muted);">
                    <div class="flex flex-wrap items-center gap-1">
                      {#each pack.supportedExtensions as ext}
                        <span
                          class="px-1.5 py-0.5 rounded mono-data border"
                          style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle);"
                        >
                          .{ext}
                        </span>
                      {/each}
                    </div>
                    <div class="mono-data flex items-center gap-2">
                      {#if pack.installed && pack.installedBytes > 0}
                        <span>{strings.packSizeOnDisk(formatPackBytes(pack.installedBytes))}</span>
                      {:else if pack.downloadBytes}
                        <span>{strings.packDownloadSize(formatPackBytes(pack.downloadBytes))}</span>
                      {:else if pack.kind === 'sidecarBinary' && !pack.remoteVersion}
                        <span style="color: var(--pin-text-subtle);">{strings.packsNoCatalogHint}</span>
                      {/if}
                    </div>
                  </div>

                  <!-- Live Install Progress Bar -->
                  {#if pack.state === 'downloading' || (prog && prog.phase !== 'ready' && prog.phase !== 'error')}
                    <div class="space-y-1.5 pt-1">
                      <div class="flex items-center justify-between text-[11px]" style="color: var(--pin-accent-text);">
                        <span class="font-medium">
                          {#if prog}
                            {strings.packProgressStatus(
                              prog.phase,
                              formatPackBytes(prog.downloadedBytes),
                              prog.totalBytes ? formatPackBytes(prog.totalBytes) : null,
                            )}
                          {:else}
                            {strings.packProgressPhaseLabel('downloading')}
                          {/if}
                        </span>
                        {#if pct !== null}
                          <span class="mono-data font-semibold">{pct}%</span>
                        {/if}
                      </div>
                      <div class="w-full h-1.5 rounded-full overflow-hidden" style="background-color: var(--pin-chrome);">
                        <div
                          class="h-full transition-all"
                          style={`width: ${pct ?? 35}%; background-color: var(--pin-accent);`}
                        ></div>
                      </div>
                    </div>
                  {/if}

                  {#if pack.error}
                    <div
                      class="p-2 rounded-lg border text-[11px] flex items-center gap-1.5"
                      style="background-color: var(--pin-danger-soft); border-color: var(--pin-danger); color: var(--pin-danger);"
                    >
                      <Icon name="alert" size={13} class="shrink-0" />
                      <span class="break-words">{pack.error}</span>
                    </div>
                  {/if}
                </div>
              {/each}
            </div>
          </section>

          <!-- Upcoming Packs -->
          {#if upcomingPacks.length > 0}
            <section class="space-y-2">
              <h2 class="text-[11px] font-semibold uppercase tracking-wider px-1" style="color: var(--pin-text-subtle);">
                {strings.packsUpcomingTitle}
              </h2>
              <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                {#each upcomingPacks as pack (pack.id)}
                  {@const info = strings.packCatalogInfo(pack.id)}
                  <div
                    class="rounded-xl border p-3 space-y-1.5 opacity-85"
                    style="background-color: var(--pin-surface); border-color: var(--pin-border-subtle);"
                  >
                    <div class="flex items-center justify-between gap-2">
                      <span class="font-semibold text-xs truncate" style="color: var(--pin-text);">
                        {info.title}
                      </span>
                      <span
                        class="px-2 py-0.5 rounded-full border text-[10px] font-semibold shrink-0"
                        style="background-color: var(--pin-chrome); border-color: var(--pin-border); color: var(--pin-text-subtle);"
                      >
                        {strings.packComingSoonBadge}
                      </span>
                    </div>
                    <p class="text-[11px] leading-relaxed" style="color: var(--pin-text-subtle);">
                      {info.desc}
                    </p>
                    {#if pack.supportedExtensions.length > 0}
                      <div class="flex flex-wrap gap-1 pt-0.5">
                        {#each pack.supportedExtensions as ext}
                          <span
                            class="px-1.5 py-0.5 rounded mono-data text-[9.5px]"
                            style="background-color: var(--pin-chrome); color: var(--pin-text-muted);"
                          >
                            .{ext}
                          </span>
                        {/each}
                      </div>
                    {/if}
                  </div>
                {/each}
              </div>
            </section>
          {/if}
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
