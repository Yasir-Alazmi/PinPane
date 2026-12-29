<script lang="ts">
  import { onMount, untrack, type Component } from 'svelte';
  import { open } from '@tauri-apps/plugin-dialog';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import { listen } from '@tauri-apps/api/event';
  import TitleTabBar from './lib/components/TitleTabBar.svelte';
  import StatusBar from './lib/components/StatusBar.svelte';
  import Icon from './lib/components/Icon.svelte';
  import Notices from './lib/components/Notices.svelte';
  import SearchBox from './lib/components/SearchBox.svelte';
  import { sectionAskedFor, type SettingsSection } from './lib/settingsMap';
  import { libraryFolders, loadRecent, pickNewFolder, samePath as isSamePath, saveRecent } from './lib/library';
  import {
    extractFileTitle,
    extractParentDirectory,
    FILTER_EXTENSIONS,
    FILTER_ORDER,
    inferFilterCategory,
  } from './lib/openFilters';
  import { loadLanguage, rememberLanguage, resolveLocale, type Language } from './lib/i18n';
  import {
    applyWindowPreset,
    checkForUpdate,
    clearOfficeCache,
    clearSavedSession,
    closeDocument,
    enterEditMode,
    exitEditMode,
    forceWindowClose,
    getAppVersion,
    getOverlayState,
    getSavedSession,
    isWindowsWebView,
    takePendingSettingsTab,
    getSettings,
    getWindowState,
    installUpdate,
    isTauriRuntime,
    openDocument,
    refreshPackCatalog,
    resetSettings,
    saveSessionState,
    searchDocumentPages,
    setAlwaysOnTop,
    setGhostMode,
    setNoActivate,
    setOpacity,
    setPackEnabled,
    setSearchFocusOverride,
    setSettingsFocusOverride,
    syncEditFocusOverride,
    takePendingOpenPaths,
    updateSettings,
    windowClose,
    windowMinimize,
    windowToggleFullscreen,
    windowToggleMaximize,
  } from './lib/ipc';
  import {
    clearTabEdit,
    getTabEdit,
    getTabEditorController,
    patchTabEdit,
    setTabEditFromSession,
  } from './lib/stores/editState.svelte';
  import {
    addPdfEdit,
    closePdfEdit,
    forgetPdfEdit,
    getPdfEdit,
    insertPdfFiles,
    openPdfEdit,
    pdfEditErrorText,
    pdfEditHint,
    writePdf,
    writePdfParts,
    writePdfAsWord,
    type PdfEditHost,
  } from './lib/stores/pdfEdit.svelte';
  import { isPackStoppedError, PackList, parsePackError } from './lib/stores/packs.svelte';
  import {
    DEFAULT_SETTINGS,
    type DocumentFormat,
    type DocumentMeta,
    type EditSessionMeta,
    type ImageTelemetry,
    type MarkdownTelemetry,
    type OpenFilterCategory,
    type OpenTab,
    type OverlayState,
    type PackProgressEvent,
    type PackStatusInfo,
    type PdfDiffOverlayState,
    type PdfEditOp,
    type PinPaneSettings,
    type RecentFileEntry,
    type SavedSessionState,
    type SavedTabViewState,
    type SheetTelemetry,
    type UpdateCheckResult,
    type UpdateProgressEvent,
    type WindowPreset,
    type WindowStateInfo,
  } from './lib/types';

  const LAST_CHECK_KEY = 'pinpane-last-check';
  const ONE_DAY_MS = 24 * 60 * 60 * 1000;

  let { firstLanguage }: { firstLanguage: Language } = $props();

  let language = $state.raw(untrack(() => firstLanguage));
  let tabs = $state<OpenTab[]>([]);
  let activeTabId = $state<string | null>(null);
  let settings = $state<PinPaneSettings>({ ...DEFAULT_SETTINGS });
  let systemPrefersDark = $state(
    typeof window !== 'undefined' && window.matchMedia('(prefers-color-scheme: dark)').matches,
  );
  let overlay = $state<OverlayState>({
    alwaysOnTop: false,
    noActivate: false,
    searchFocusOverride: false,
    editFocusOverride: false,
    settingsFocusOverride: false,
    ghostMode: false,
    opacity: 1.0,
    pinnedApp: null,
  });
  let windowState = $state<WindowStateInfo>({
    isMaximized: false,
    isFullscreen: false,
    activePreset: 'standard',
  });

  let chromeVisible = $state(true);
  let menuOpen = $state(false);
  let isDragOver = $state(false);
  let settingsOpen = $state(false);
  let settingsInitialSection = $state<SettingsSection | null>(null);
  let settingsInitialPackId = $state<string | null>(null);
  let appVersion = $state('0.1.0');
  let updateCheck = $state<UpdateCheckResult | null>(null);
  let checkingUpdate = $state(false);
  let installingUpdate = $state(false);
  let updateProgress = $state<UpdateProgressEvent | null>(null);
  let updateBannerDismissed = $state(false);

  let searchOpen = $state(false);
  let searchQuery = $state('');
  let searchLoading = $state(false);
  let matchedPages = $state<number[]>([]);
  let matchCursor = $state(0);
  let jumpTarget = $state<{ page: number; seq: number } | null>(null);
  let secondaryJumpTarget = $state<{ page: number; seq: number } | null>(null);
  let jumpSeq = 0;

  let viewerMatches = $state<{ total: number; current: number }>({ total: 0, current: 0 });
  let viewerSearchStep = $state<{ seq: number; delta: number } | null>(null);
  let viewerStepSeq = 0;

  let pdfLiveZoomPercent = $state<number | null>(null);
  let sheetTelemetry = $state<SheetTelemetry | null>(null);
  let markdownTelemetry = $state<MarkdownTelemetry | null>(null);
  let imageTelemetry = $state<ImageTelemetry | null>(null);

  let recentFiles = $state.raw<RecentFileEntry[]>(loadRecent());
  /** The start page lies over the open documents, which keep their place and unsaved work. */
  let homeOpen = $state(false);
  let searchAsked = $state(0);
  let customiseAsked = $state(false);
  let customisingTools = $state(false);
  let statusNotice = $state<{ text: string; tone: 'error' | 'info' } | null>(null);
  let statusToastTimer: ReturnType<typeof setTimeout> | null = null;
  let searchInputRef = $state<HTMLInputElement | null>(null);
  let settingsLoaded = $state(false);
  let editBusyDocId = $state<string | null>(null);
  const packs = new PackList((err) => showErrorStatus(packErrorText(err)));
  let resolvingPackPrompt = $state(false);
  let missingPackPrompt = $state<{
    packId: string;
    mode: 'required' | 'disabled';
    retryAction: { kind: 'open'; path: string } | { kind: 'edit'; docId: string };
    errorMessage: string | null;
  } | null>(null);

  async function handleInstallPack(packId: string) {
    const updated = await packs.install(packId);
    const waiting = missingPackPrompt;
    if (!updated?.enabled || waiting?.packId !== packId) return;
    try {
      await closeSettings();
      await resumeAfterPack(waiting.retryAction);
    } catch (err) {
      showErrorStatus(packErrorText(err));
    }
  }

  async function resumeAfterPack(retry: { kind: 'open'; path: string } | { kind: 'edit'; docId: string }) {
    missingPackPrompt = null;
    if (retry.kind === 'open') {
      await handleOpenPath(retry.path);
    } else {
      await handleEnterEditForTab(retry.docId);
    }
  }

  async function handleResolveMissingPackPrompt() {
    const prompt = missingPackPrompt;
    if (!prompt || resolvingPackPrompt) return;
    if (prompt.mode === 'required') {
      // Nothing is installed before its page has been seen.
      await openSettings('addons', prompt.packId);
      return;
    }
    resolvingPackPrompt = true;
    missingPackPrompt = { ...prompt, errorMessage: null };
    try {
      packs.put(await setPackEnabled(prompt.packId, true));
      await resumeAfterPack(prompt.retryAction);
    } catch (err) {
      if (missingPackPrompt?.packId === prompt.packId) {
        missingPackPrompt = { ...missingPackPrompt, errorMessage: String(err) };
      }
    } finally {
      resolvingPackPrompt = false;
    }
  }

  function packErrorText(err: unknown): string {
    const text = String(err);
    return text.includes('PACK_CATALOG_UNTRUSTED') ? strings.addonUntrusted : text;
  }

  function showErrorStatus(text: string) {
    if (statusToastTimer !== null) {
      clearTimeout(statusToastTimer);
      statusToastTimer = null;
    }
    statusNotice = { text, tone: 'error' };
  }

  function showInfoToast(text: string, durationMs = 2600) {
    if (statusToastTimer !== null) {
      clearTimeout(statusToastTimer);
      statusToastTimer = null;
    }
    statusNotice = { text, tone: 'info' };
    statusToastTimer = setTimeout(() => {
      if (statusNotice?.tone === 'info' && statusNotice.text === text) {
        statusNotice = null;
      }
      statusToastTimer = null;
    }, durationMs);
  }

  function clearStatusNotice() {
    if (statusToastTimer !== null) {
      clearTimeout(statusToastTimer);
      statusToastTimer = null;
    }
    statusNotice = null;
  }

  let pendingClose = $state<{
    kind: 'tab' | 'others' | 'right' | 'window';
    targetId?: string;
    dirtyTabs: OpenTab[];
  } | null>(null);

  let PdfViewportComp = $state<Component<any> | null>(null);
  let VirtualSheetGridComp = $state<Component<any> | null>(null);
  let MarkdownViewerComp = $state<Component<any> | null>(null);
  let ImageViewerComp = $state<Component<any> | null>(null);
  let UnsavedCloseDialogComp = $state<Component<any> | null>(null);
  let PdfVisualDiffBarComp = $state<Component<any> | null>(null);

  let pdfPasswordPrompt = $state<{
    filePath: string;
    title: string;
    password: string;
    error: string | null;
    submitting: boolean;
  } | null>(null);
  let pdfDiffEnabled = $state(false);
  let pdfDiffOverlay = $state<PdfDiffOverlayState | null>(null);

  let sessionReady = $state(false);
  let startupOpenArrival = false;
  let sessionSaveTimer: ReturnType<typeof setTimeout> | null = null;

  let splitEnabled = $state(false);
  let secondaryTabId = $state<string | null>(null);
  let activePane = $state<'primary' | 'secondary'>('primary');

  let activeTab = $derived(tabs.find((t) => t.meta.id === activeTabId) ?? null);
  // One file never gets two live editors: the second pane stays empty instead of repeating the first.
  let secondaryTab = $derived(
    secondaryTabId === activeTabId
      ? null
      : (tabs.find((t) => t.meta.id === secondaryTabId) ?? null),
  );
  let canCompareSplitPdfs = $derived(
    splitEnabled &&
      activeTab !== null &&
      secondaryTab !== null &&
      activeTab.hydrated !== false &&
      secondaryTab.hydrated !== false &&
      activeTab.meta.format === 'pdf' &&
      secondaryTab.meta.format === 'pdf' &&
      activeTab.meta.id !== secondaryTab.meta.id,
  );
  let focusedTabId = $derived(
    splitEnabled && activePane === 'secondary' && secondaryTab ? secondaryTab.meta.id : activeTabId,
  );
  let focusedTab = $derived(tabs.find((t) => t.meta.id === focusedTabId) ?? activeTab);
  let activeTabEdit = $derived(getTabEdit(focusedTabId));
  let hasDirtyTabs = $derived(tabs.some((t) => getTabEdit(t.meta.id).isDirty));

  function handleToggleSplitView() {
    homeOpen = false;
    if (splitEnabled) {
      splitEnabled = false;
      activePane = 'primary';
      return;
    }
    splitEnabled = true;
    if (!secondaryTabId || secondaryTabId === activeTabId || !tabs.some((t) => t.meta.id === secondaryTabId)) {
      const candidate = tabs.find((t) => t.meta.id !== activeTabId) ?? null;
      secondaryTabId = candidate?.meta.id ?? null;
      if (candidate && candidate.hydrated === false) {
        void hydrateTab(candidate);
      }
    }
  }

  async function handleOpenInSplitView(docId: string) {
    homeOpen = false;
    splitEnabled = true;
    if (docId === activeTabId) {
      activePane = 'primary';
      if (!secondaryTabId || secondaryTabId === docId) {
        secondaryTabId = tabs.find((t) => t.meta.id !== docId)?.meta.id ?? null;
      }
      return;
    }
    secondaryTabId = docId;
    activePane = 'secondary';
    const target = tabs.find((t) => t.meta.id === docId);
    if (target && target.hydrated === false) {
      await hydrateTab(target);
    }
  }

  function handleSwapPanes() {
    if (!splitEnabled || !secondaryTabId) return;
    const prevPrimary = activeTabId;
    activeTabId = secondaryTabId;
    secondaryTabId = prevPrimary;
    activePane = activePane === 'primary' ? 'secondary' : 'primary';
  }

  function toggleCompare() {
    pdfDiffEnabled = !pdfDiffEnabled;
    if (!pdfDiffEnabled) {
      pdfDiffOverlay = null;
    } else if (activeTab && secondaryTab && secondaryTab.currentPage !== activeTab.currentPage) {
      jumpSeq += 1;
      secondaryJumpTarget = { page: activeTab.currentPage, seq: jumpSeq };
    }
  }

  function handleCloseSplitView() {
    splitEnabled = false;
    activePane = 'primary';
  }

  async function handleAssignTabToPane(paneKind: 'primary' | 'secondary', docId: string) {
    if (!docId) return;
    if (paneKind === 'primary') {
      if (splitEnabled && secondaryTabId === docId) {
        activePane = 'secondary';
        if (getTabEdit(docId).editMode) {
          showInfoToast(strings.splitSameDocEditingHint);
        }
        return;
      }
      activePane = 'primary';
      await handleSelectTab(docId);
      return;
    }
    if (activeTabId === docId) {
      activePane = 'primary';
      if (getTabEdit(docId).editMode) {
        showInfoToast(strings.splitSameDocEditingHint);
      }
      return;
    }
    secondaryTabId = docId;
    activePane = 'secondary';
    const target = tabs.find((t) => t.meta.id === docId);
    if (target && target.hydrated === false) {
      await hydrateTab(target);
    }
  }

  let resolvedDark = $derived(
    settings.theme === 'dark' ? true : settings.theme === 'light' ? false : systemPrefersDark,
  );
  let wantedLocale = $derived(resolveLocale(settings.language));
  let locale = $derived(language.locale);
  let isRtl = $derived(locale === 'ar');
  let strings = $derived(language.strings);
  let homeShown = $derived(homeOpen || (!activeTab && !splitEnabled));

  let isChromeShown = $derived(
    homeShown || chromeVisible || !settings.autoHideChrome || activeTabEdit.editMode || hasDirtyTabs,
  );

  let activeMatchPage = $derived(
    matchedPages.length > 0 ? (matchedPages[matchCursor] ?? matchedPages[0] ?? null) : null,
  );

  let editSession = $derived(!homeShown && focusedTabId ? getPdfEdit(focusedTabId) : undefined);

  let statusTab = $derived.by(() => {
    const target = focusedTab;
    if (!target) return null;
    if (isPagedTab(target) && pdfLiveZoomPercent !== null) {
      return { ...target, zoomPercent: pdfLiveZoomPercent };
    }
    return target;
  });

  function rememberRecentFile(entry: RecentFileEntry) {
    const old = recentFiles.find((r) => isSamePath(r.path, entry.path));
    recentFiles = saveRecent([
      { ...old, ...entry, openedAt: Date.now() },
      ...recentFiles.filter((r) => r !== old),
    ]);
  }

  /** The start page offers to go on from the page each file was left at. */
  function rememberProgress() {
    let changed = false;
    const next = recentFiles.map((file) => {
      const tab = tabs.find(
        (t) => t.hydrated !== false && isPagedTab(t) && isSamePath(t.meta.path, file.path),
      );
      if (!tab || (file.page === tab.currentPage && file.pageCount === tab.meta.pageCount)) return file;
      changed = true;
      return { ...file, page: tab.currentPage, pageCount: tab.meta.pageCount };
    });
    if (changed) recentFiles = saveRecent(next);
  }

  function showHome(search = false) {
    rememberProgress();
    homeOpen = true;
    if (searchOpen) void closeSearchBox();
    searchAsked = search ? searchAsked + 1 : 0;
    customiseAsked = false;
    customisingTools = false;
  }

  /** Opens the panel over what it changes. */
  function customise(what: 'start' | 'tools') {
    if (what === 'tools' && isPagedTab(activeTab)) homeOpen = false;
    else showHome();
    customiseAsked = what === 'start';
    customisingTools = what === 'tools';
  }

  async function addLibraryFolder() {
    const next = await pickNewFolder(await libraryFolders());
    if (!next) return;
    settings = await updateSettings({ ...settings, libraryFolders: next });
    showHome();
  }

  // The words arrive in their own file, so the old language stays until the new one is here.
  $effect(() => {
    if (!settingsLoaded && isTauriRuntime()) return;
    const wanted = wantedLocale;
    rememberLanguage(wanted);
    if (wanted === locale) return;
    void loadLanguage(wanted).then((next) => {
      if (wanted === wantedLocale) language = next;
    });
  });

  // Sync DOM theme (`dark` / `light` + `localStorage`) whenever settings or OS scheme changes
  $effect(() => {
    if (typeof document !== 'undefined') {
      document.documentElement.dir = isRtl ? 'rtl' : 'ltr';
      document.documentElement.lang = locale;
    }
    if (!settingsLoaded && isTauriRuntime()) return;
    const mode = settings.theme;
    const dark = resolvedDark;
    if (typeof document !== 'undefined') {
      document.documentElement.classList.toggle('dark', dark);
      document.documentElement.classList.toggle('light', !dark);
      document.documentElement.dataset.theme = dark ? 'dark' : 'light';
    }
    try {
      localStorage.setItem('pinpane-theme', mode);
    } catch {
      // Ignore storage error
    }
  });

  // Reset per-viewer telemetry when active tab switches
  $effect(() => {
    void activeTabId;
    pdfLiveZoomPercent = null;
    sheetTelemetry = null;
    markdownTelemetry = null;
    imageTelemetry = null;
    viewerMatches = { total: 0, current: 0 };
  });

  function isPagedTab(tab: OpenTab | null): boolean {
    if (!tab) return false;
    return tab.meta.format === 'pdf' || tab.meta.format === 'docx' || tab.meta.format === 'pptx';
  }

  function isSheetTab(tab: OpenTab | null): boolean {
    if (!tab) return false;
    return (
      tab.meta.format === 'xlsx' ||
      tab.meta.format === 'xls' ||
      tab.meta.format === 'ods' ||
      tab.meta.format === 'csv'
    );
  }

  function serializeSession(): SavedSessionState {
    return {
      activePath: activeTab?.meta.path ?? null,
      tabs: tabs
        .filter((t) => !t.error)
        .map((t) => ({
          path: t.meta.path,
          title: t.meta.title,
          format: t.meta.format,
          viewState: {
            currentPage: t.currentPage,
            pdfViewMode: t.viewMode,
            zoomMode: t.zoomMode,
            zoomPercent: t.zoomPercent,
            rotationDeg: t.rotationDeg,
            activeSheet: t.activeSheet,
            scrollTop: t.scrollTop ?? 0,
            markdownViewMode: t.markdownViewMode ?? null,
          },
        })),
    };
  }

  function scheduleSessionPersist() {
    if (!sessionReady || !isTauriRuntime()) return;
    if (sessionSaveTimer !== null) clearTimeout(sessionSaveTimer);
    sessionSaveTimer = setTimeout(() => {
      sessionSaveTimer = null;
      rememberProgress();
      void saveSessionState(serializeSession()).catch(() => undefined);
    }, 350);
  }

  function flushSessionPersist(): Promise<void> | undefined {
    if (sessionSaveTimer !== null) {
      clearTimeout(sessionSaveTimer);
      sessionSaveTimer = null;
    }
    if (!sessionReady || !isTauriRuntime()) return undefined;
    rememberProgress();
    return saveSessionState(serializeSession()).catch(() => undefined);
  }

  $effect(() => {
    void activeTabId;
    void tabs;
    void settings.restoreLastSession;
    scheduleSessionPersist();
  });

  // Lazily load ONLY the viewer component chunks needed by visible pane(s).
  $effect(() => {
    const visibleTabs = splitEnabled ? [activeTab, secondaryTab] : [activeTab];
    for (const vt of visibleTabs) {
      if (!vt || vt.hydrated === false) continue;
      if (isPagedTab(vt)) {
        if (!PdfViewportComp) {
          void import('./lib/components/PdfViewport.svelte').then((m) => {
            PdfViewportComp = m.default;
          });
        }
      } else if (isSheetTab(vt)) {
        if (!VirtualSheetGridComp) {
          void import('./lib/components/VirtualSheetGrid.svelte').then((m) => {
            VirtualSheetGridComp = m.default;
          });
        }
      } else if (vt.meta.format === 'image') {
        if (!ImageViewerComp) {
          void import('./lib/components/ImageViewer.svelte').then((m) => {
            ImageViewerComp = m.default;
          });
        }
      } else if (!MarkdownViewerComp) {
        void import('./lib/components/MarkdownViewer.svelte').then((m) => {
          MarkdownViewerComp = m.default;
        });
      }
    }
  });

  $effect(() => {
    if (pendingClose && !UnsavedCloseDialogComp) {
      void import('./lib/components/UnsavedCloseDialog.svelte').then((m) => {
        UnsavedCloseDialogComp = m.default;
      });
    }
  });

  $effect(() => {
    if (!canCompareSplitPdfs) {
      if (pdfDiffEnabled) pdfDiffEnabled = false;
      if (pdfDiffOverlay) pdfDiffOverlay = null;
      return;
    }
    if (pdfDiffEnabled && !PdfVisualDiffBarComp) {
      void import('./lib/components/editors/PdfVisualDiffBar.svelte').then((m) => {
        PdfVisualDiffBarComp = m.default;
      });
    }
  });

  function viewStateToTabPatch(vs: SavedTabViewState | null | undefined) {
    if (!vs) return {};
    return {
      currentPage: vs.currentPage ?? 0,
      viewMode: vs.pdfViewMode ?? settings.pdfViewMode,
      zoomMode: vs.zoomMode ?? settings.pdfZoomMode,
      zoomPercent: vs.zoomPercent ?? settings.pdfDefaultZoomPercent,
      zoomWidthPx: Math.round(840 * ((vs.zoomPercent ?? settings.pdfDefaultZoomPercent) / 100)),
      rotationDeg: vs.rotationDeg ?? 0,
      activeSheet: vs.activeSheet ?? '',
      scrollTop: vs.scrollTop ?? 0,
      markdownViewMode: vs.markdownViewMode ?? null,
    };
  }

  async function hydrateTab(target: OpenTab): Promise<string | null> {
    if (target.hydrated !== false) return target.meta.id;
    const oldId = target.meta.id;
    if (target.error) {
      tabs = tabs.map((t) => (t.meta.id === oldId ? { ...t, error: null } : t));
    }
    try {
      const meta = await openDocument(target.meta.path);
      const vsPatch = viewStateToTabPatch(target.savedViewState);
      tabs = tabs.map((t) =>
        t.meta.id === oldId
          ? {
              ...t,
              ...vsPatch,
              meta,
              activeSheet: vsPatch.activeSheet || meta.sheetNames[0] || '',
              hydrated: true,
              error: null,
            }
          : t,
      );
      if (activeTabId === oldId) {
        activeTabId = meta.id;
      }
      return meta.id;
    } catch (err) {
      if (isPackStoppedError(err)) {
        tabs = tabs.map((t) =>
          t.meta.id === oldId ? { ...t, error: strings.packStoppedNotice } : t,
        );
        return null;
      }
      tabs = tabs.filter((t) => t.meta.id !== oldId);
      if (activeTabId === oldId) {
        activeTabId = tabs[0]?.meta.id ?? null;
      }
      const packErr = parsePackError(err);
      if (packErr) {
        clearStatusNotice();
        missingPackPrompt = {
          packId: packErr.packId,
          mode: packErr.mode,
          retryAction: { kind: 'open', path: target.meta.path },
          errorMessage: null,
        };
        return null;
      }
      showErrorStatus(strings.missingFileNotice(target.meta.path));
      return null;
    }
  }

  async function handleSelectTab(id: string) {
    homeOpen = false;
    activeTabId = id;
    const chosen = tabs.find((t) => t.meta.id === id);
    let effectiveId = id;
    if (chosen && chosen.hydrated === false) {
      const hydratedId = await hydrateTab(chosen);
      if (hydratedId) effectiveId = hydratedId;
    }
    if (isTauriRuntime()) {
      overlay = await syncEditFocusOverride(getTabEdit(effectiveId).editMode).catch(() => overlay);
    }
  }

  async function rememberOpenedLocation(openedPaths: string[]) {
    if (openedPaths.length === 0 || !isTauriRuntime() || !settingsLoaded) return;
    const firstDir = extractParentDirectory(openedPaths[0]);
    const categories = new Set(openedPaths.map(inferFilterCategory));
    const inferredFilter: OpenFilterCategory =
      categories.size === 1 ? [...categories][0] : 'all_supported';
    const nextDir = firstDir || settings.lastOpenDirectory;
    const nextFilter = inferredFilter === 'all_files' ? settings.lastOpenFilter : inferredFilter;
    if (nextDir === settings.lastOpenDirectory && nextFilter === settings.lastOpenFilter) {
      return;
    }
    const updated = await updateSettings({
      ...settings,
      lastOpenDirectory: nextDir,
      lastOpenFilter: nextFilter,
    }).catch(() => null);
    if (updated) settings = updated;
  }

  function isPdfPasswordRequiredError(err: unknown): boolean {
    const text = String(err ?? '');
    return text.includes('PDF_PASSWORD_REQUIRED');
  }

  async function handleOpenPath(
    filePath: string,
    password?: string | null,
    resume = false,
  ): Promise<boolean> {
    startupOpenArrival = true;
    const existingLocal = tabs.find((t) => isSamePath(t.meta.path, filePath));
    if (existingLocal) {
      if (splitEnabled && activePane === 'secondary') {
        await handleAssignTabToPane('secondary', existingLocal.meta.id);
      } else {
        await handleSelectTab(existingLocal.meta.id);
      }
      homeOpen = false;
      clearStatusNotice();
      return true;
    }
    try {
      const meta = await openDocument(filePath, password ?? null);
      rememberRecentFile({
        path: meta.path,
        title: meta.title,
        format: meta.format,
      });
      const existing = tabs.find((t) => t.meta.id === meta.id || isSamePath(t.meta.path, meta.path));
      if (existing) {
        await handleSelectTab(existing.meta.id);
        homeOpen = false;
        clearStatusNotice();
        return true;
      }
      const newTab: OpenTab = {
        meta,
        currentPage: resume
          ? Math.min(recentFiles[0]?.page ?? 0, Math.max(0, meta.pageCount - 1))
          : 0,
        zoomWidthPx: Math.round(840 * (settings.pdfDefaultZoomPercent / 100)),
        zoomMode: settings.pdfZoomMode,
        zoomPercent: settings.pdfDefaultZoomPercent,
        viewMode: settings.pdfViewMode,
        rotationDeg: 0,
        generation: 1,
        activeSheet: meta.sheetNames[0] ?? '',
        scrollTop: 0,
        markdownViewMode: null,
        hydrated: true,
        savedViewState: null,
        error: null,
      };
      tabs = [...tabs, newTab];
      if (splitEnabled && activePane === 'secondary') {
        secondaryTabId = meta.id;
      } else {
        activeTabId = meta.id;
      }
      if (isTauriRuntime()) {
        overlay = await syncEditFocusOverride(false).catch(() => overlay);
      }
      homeOpen = false;
      clearStatusNotice();
      return true;
    } catch (err) {
      if (isPdfPasswordRequiredError(err)) {
        clearStatusNotice();
        pdfPasswordPrompt = {
          filePath,
          title: extractFileTitle(filePath),
          password: '',
          error: password ? strings.pdfPasswordWrongError : null,
          submitting: false,
        };
        return false;
      }
      const packErr = parsePackError(err);
      if (packErr) {
        clearStatusNotice();
        missingPackPrompt = {
          packId: packErr.packId,
          mode: packErr.mode,
          retryAction: { kind: 'open', path: filePath },
          errorMessage: null,
        };
        return false;
      }
      showErrorStatus(isPackStoppedError(err) ? strings.packStoppedNotice : String(err));
      return false;
    }
  }

  async function handleSubmitPdfPassword(e?: Event) {
    e?.preventDefault();
    const prompt = pdfPasswordPrompt;
    if (!prompt || prompt.submitting) return;
    if (!prompt.password) {
      pdfPasswordPrompt = { ...prompt, error: strings.pdfPasswordWrongError };
      return;
    }
    pdfPasswordPrompt = { ...prompt, submitting: true, error: null };
    const ok = await handleOpenPath(prompt.filePath, prompt.password);
    if (ok) {
      pdfPasswordPrompt = null;
    }
  }

  async function handlePickFile() {
    if (!isTauriRuntime()) return;
    const preferred = FILTER_ORDER.includes(settings.lastOpenFilter)
      ? settings.lastOpenFilter
      : 'all_supported';
    const orderedCategories = [preferred, ...FILTER_ORDER.filter((c) => c !== preferred)];
    const selected = await open({
      multiple: true,
      defaultPath: settings.lastOpenDirectory || undefined,
      filters: orderedCategories.map((cat) => ({
        name: strings.openFilters[cat],
        extensions: FILTER_EXTENSIONS[cat],
      })),
    });
    const picked =
      typeof selected === 'string' ? [selected] : Array.isArray(selected) ? selected : [];
    const succeeded: string[] = [];
    for (const p of picked) {
      if (await handleOpenPath(p)) {
        succeeded.push(p);
      }
    }
    await rememberOpenedLocation(succeeded);
  }

  async function performCloseSingleTab(docId: string, forceDiscard = false) {
    const tab = tabs.find((t) => t.meta.id === docId);
    if (tab && tab.hydrated !== false) {
      if (forceDiscard && getTabEdit(docId).editMode) {
        await exitEditMode(docId, true).catch(() => undefined);
      }
      await closeDocument(docId).catch(() => undefined);
    }
    forgetPdfEdit(docId);
    clearTabEdit(docId);
    const idx = tabs.findIndex((t) => t.meta.id === docId);
    tabs = tabs.filter((t) => t.meta.id !== docId);
    if (secondaryTabId === docId) {
      const replacement = tabs.find((t) => t.meta.id !== activeTabId) ?? null;
      secondaryTabId = replacement?.meta.id ?? null;
      if (tabs.length === 0) {
        splitEnabled = false;
        activePane = 'primary';
      }
    }
    if (activeTabId === docId) {
      const next = tabs[Math.max(0, idx - 1)] ?? null;
      activeTabId = next?.meta.id ?? null;
      if (splitEnabled && activeTabId && secondaryTabId === activeTabId) {
        secondaryTabId = tabs.find((t) => t.meta.id !== activeTabId)?.meta.id ?? null;
      }
      if (next && next.hydrated === false && !homeOpen) {
        await hydrateTab(next);
      }
      const nextActiveId = activeTabId;
      if (isTauriRuntime()) {
        overlay = await syncEditFocusOverride(getTabEdit(nextActiveId).editMode).catch(() => overlay);
      }
    }
    matchedPages = [];
    matchCursor = 0;
  }

  async function handleCloseTab(docId: string) {
    const target = tabs.find((t) => t.meta.id === docId);
    if (!target) return;
    if (settings.editConfirmBeforeDiscard && getTabEdit(docId).isDirty) {
      if (activeTabId !== docId) {
        await handleSelectTab(docId);
      }
      pendingClose = { kind: 'tab', targetId: docId, dirtyTabs: [target] };
      return;
    }
    await performCloseSingleTab(docId, true);
  }

  async function handleCloseOtherTabs(keepDocId: string) {
    const toClose = tabs.filter((t) => t.meta.id !== keepDocId);
    const dirty = toClose.filter((t) => getTabEdit(t.meta.id).isDirty);
    if (settings.editConfirmBeforeDiscard && dirty.length > 0) {
      pendingClose = { kind: 'others', targetId: keepDocId, dirtyTabs: dirty };
      return;
    }
    for (const t of toClose) {
      await performCloseSingleTab(t.meta.id, true);
    }
    await handleSelectTab(keepDocId);
  }

  async function handleCloseTabsToRight(anchorDocId: string) {
    const idx = tabs.findIndex((t) => t.meta.id === anchorDocId);
    if (idx < 0) return;
    const toClose = tabs.slice(idx + 1);
    const dirty = toClose.filter((t) => getTabEdit(t.meta.id).isDirty);
    if (settings.editConfirmBeforeDiscard && dirty.length > 0) {
      pendingClose = { kind: 'right', targetId: anchorDocId, dirtyTabs: dirty };
      return;
    }
    for (const t of toClose) {
      await performCloseSingleTab(t.meta.id, true);
    }
  }

  async function executePendingClose(req: NonNullable<typeof pendingClose>) {
    if (req.kind === 'window') {
      for (const t of req.dirtyTabs) {
        await exitEditMode(t.meta.id, true).catch(() => undefined);
        clearTabEdit(t.meta.id);
      }
      await flushSessionPersist();
      await forceWindowClose();
      return;
    }
    if (req.kind === 'tab' && req.targetId) {
      await performCloseSingleTab(req.targetId, true);
    } else if (req.kind === 'others' && req.targetId) {
      const toClose = tabs.filter((t) => t.meta.id !== req.targetId);
      for (const t of toClose) {
        await performCloseSingleTab(t.meta.id, true);
      }
      await handleSelectTab(req.targetId);
    } else if (req.kind === 'right' && req.targetId) {
      const idx = tabs.findIndex((t) => t.meta.id === req.targetId);
      if (idx >= 0) {
        const toClose = tabs.slice(idx + 1);
        for (const t of toClose) {
          await performCloseSingleTab(t.meta.id, true);
        }
      }
    }
  }

  async function handleConfirmDiscardPendingClose() {
    const req = pendingClose;
    pendingClose = null;
    if (!req) return;
    await executePendingClose(req);
  }

  async function handleSaveSelectedPendingClose(selectedIds: string[]) {
    const req = pendingClose;
    if (!req) return;
    for (const id of selectedIds) {
      const ctrl = getTabEditorController(id);
      if (!ctrl) {
        pendingClose = null;
        await handleSelectTab(id);
        return;
      }
      const ok = await ctrl.save({ exitAfter: false, directReplace: true });
      if (!ok) {
        pendingClose = null;
        await handleSelectTab(id);
        return;
      }
    }
    pendingClose = null;
    await executePendingClose(req);
  }

  function handleTabMetaUpdated(nextMeta: DocumentMeta) {
    tabs = tabs.map((t) =>
      t.meta.id === nextMeta.id
        ? {
            ...t,
            meta: nextMeta,
          }
        : t,
    );
    rememberRecentFile({
      path: nextMeta.path,
      title: nextMeta.title,
      format: nextMeta.format,
    });
  }

  /** Word, Excel, slides and pictures have no editor yet, so nothing offers to edit them. */
  function hasEditor(format?: DocumentFormat): boolean {
    return format === 'pdf' || format === 'markdown' || format === 'plaintext';
  }

  async function handleEnterEditForTab(docId: string) {
    const target = tabs.find((t) => t.meta.id === docId);
    if (!target || !hasEditor(target.meta.format)) return;
    editBusyDocId = docId;
    let resolvedId = docId;
    try {
      if (target.hydrated === false) {
        const hydratedId = await hydrateTab(target);
        if (!hydratedId) return;
        resolvedId = hydratedId;
      }
      if (activeTabId !== resolvedId) {
        activeTabId = resolvedId;
      }
      if (
        searchOpen &&
        (target.meta.format === 'markdown' || target.meta.format === 'plaintext')
      ) {
        await closeSearchBox();
      }
      editBusyDocId = resolvedId;
      const meta = tabs.find((t) => t.meta.id === resolvedId)?.meta;
      if (meta?.format === 'pdf') {
        await openPdfEdit(meta, pdfEditHost);
        tabs = tabs.map((t) =>
          t.meta.id === resolvedId && t.rotationDeg !== 0
            ? { ...t, rotationDeg: 0, generation: t.generation + 1 }
            : t,
        );
      } else {
        setTabEditFromSession(await enterEditMode(resolvedId));
      }
      clearStatusNotice();
    } catch (err) {
      const packErr = parsePackError(err);
      if (packErr) {
        if (packs.all.find((p) => p.id === packErr.packId)?.kind === 'comingSoon') {
          showInfoToast(strings.pdfEditUnavailable);
          return;
        }
        clearStatusNotice();
        missingPackPrompt = {
          packId: packErr.packId,
          mode: packErr.mode,
          retryAction: { kind: 'edit', docId: resolvedId },
          errorMessage: null,
        };
        return;
      }
      showErrorStatus(pdfEditErrorText(err, strings));
    } finally {
      editBusyDocId = null;
    }
  }

  const pdfEditHost: PdfEditHost = {
    strings: () => strings,
    asksWhereToSave: () => settings.editSaveMode === 'safeCopyPrompt',
    capabilities: () => packs.all.find((p) => p.id === 'pdf-editor')?.capabilities ?? [],
    onShown: (meta) => {
      // What an earlier step was refused for is past once a step works.
      if (statusNotice?.tone === 'error') statusNotice = null;
      tabs = tabs.map((t) =>
        t.meta.id === meta.id
          ? { ...t, meta, currentPage: Math.min(t.currentPage, Math.max(0, meta.pageCount - 1)) }
          : t,
      );
    },
    onExit: (docId) => handleDiscardAndExitEdit(docId),
    onCopySaved: async (path) => void (await handleOpenPath(path)),
    toast: (message, tone) => (tone === 'error' ? showErrorStatus(message) : showInfoToast(message)),
  };

  async function handleDiscardAndExitEdit(docId: string) {
    await closePdfEdit(docId, pdfEditHost);
    await exitEditMode(docId, true).catch(() => undefined);
    clearTabEdit(docId);
  }

  async function handleRequestExitEdit(docId: string) {
    const state = getTabEdit(docId);
    if (!state.editMode) return;
    if (state.isDirty && settings.editConfirmBeforeDiscard) {
      if (activeTabId !== docId) {
        activeTabId = docId;
      }
      patchTabEdit(docId, { dirtyConfirmOpen: true });
      return;
    }
    await handleDiscardAndExitEdit(docId);
  }

  async function handleToggleEditMode(docId: string) {
    homeOpen = false;
    const state = getTabEdit(docId);
    if (state.editMode) {
      await handleRequestExitEdit(docId);
    } else {
      await handleEnterEditForTab(docId);
    }
  }

  async function openSearchBox() {
    if (homeShown) {
      searchAsked += 1;
      return;
    }
    if (!activeTab || activeTab.meta.format === 'image') return;
    searchOpen = true;
    overlay = await setSearchFocusOverride(true);
    queueMicrotask(() => {
      searchInputRef?.focus();
      searchInputRef?.select();
    });
  }

  async function closeSearchBox() {
    searchOpen = false;
    searchQuery = '';
    matchedPages = [];
    matchCursor = 0;
    viewerMatches = { total: 0, current: 0 };
    overlay = await setSearchFocusOverride(false);
  }

  async function answerWheelOffer(wheelEnabled: boolean) {
    settings = await updateSettings({ ...settings, wheelEnabled, wheelOfferSeen: true });
    if (wheelEnabled) await openSettings('wheel');
  }

  /** `asked` is a settings page, or one add-on's own page as `packs/<add-on>`. */
  function openAskedSettings(asked: string) {
    const [tab, packId] = asked.split('/');
    return openSettings(sectionAskedFor(tab), packId ?? null);
  }

  async function openSettings(section: SettingsSection | null = null, packId: string | null = null) {
    settingsInitialSection = section;
    settingsInitialPackId = packId;
    settingsOpen = true;
    overlay = await setSettingsFocusOverride(true);
    if (section === 'addons') {
      // Local status first, so "stop" shows up even when the catalog request is slow or offline.
      await packs.load();
      void packs.refresh();
    }
  }

  async function handleCheckForUpdate(silent = false) {
    if (checkingUpdate || installingUpdate) return;
    checkingUpdate = true;
    try {
      const res = await checkForUpdate();
      updateCheck = res;
      if (res.status === 'available') {
        updateBannerDismissed = false;
      }
    } catch (err) {
      if (!silent) {
        updateCheck = {
          status: 'error',
          currentVersion: appVersion,
          latestVersion: null,
          notes: null,
          pubDate: null,
          message: String(err),
        };
      }
    } finally {
      checkingUpdate = false;
    }
  }

  async function handleInstallUpdate() {
    if (installingUpdate) return;
    installingUpdate = true;
    updateProgress = { phase: 'downloading', downloadedBytes: 0, totalBytes: null };
    try {
      await installUpdate();
    } catch (err) {
      const message = String(err);
      showErrorStatus(
        message.includes('UPDATE_BLOCKED_DIRTY') ? strings.updateBlockedDirtyNotice : message,
      );
    } finally {
      installingUpdate = false;
    }
  }

  async function handleToggleMaximize() {
    windowState = (await windowToggleMaximize()) ?? windowState;
  }

  async function handleToggleFullscreen() {
    windowState = (await windowToggleFullscreen()) ?? windowState;
  }

  async function handleCloseWindow() {
    await flushSessionPersist();
    await windowClose();
  }

  /** Settings about the window itself are also applied to the open one. */
  async function handleSettingsChange(patch: Partial<PinPaneSettings>) {
    settings = await updateSettings({ ...settings, ...patch });
    if (patch.restoreLastSession === false) await clearSavedSession().catch(() => undefined);
    if (patch.defaultAlwaysOnTop !== undefined) overlay = await setAlwaysOnTop(patch.defaultAlwaysOnTop);
    if (patch.defaultNoActivate !== undefined) overlay = await setNoActivate(patch.defaultNoActivate);
    if (patch.defaultOpacity !== undefined) overlay = await setOpacity(patch.defaultOpacity);
  }

  async function closeSettings() {
    settingsOpen = false;
    overlay = await setSettingsFocusOverride(false);
  }

  // Plain values: the tab object changes on every page turn, and searching again would jump back
  // to the first match.
  let searchedDocId = $derived(activeTab && isPagedTab(activeTab) ? activeTab.meta.id : null);
  let searchedGeneration = $derived(activeTab?.generation);

  // Trigger multi-page search automatically on paged documents when query changes
  $effect(() => {
    const q = searchQuery.trim();
    const docId = searchedDocId;
    void searchedGeneration;
    if (!searchOpen || !q || !docId) {
      matchedPages = [];
      matchCursor = 0;
      return;
    }

    let cancelled = false;
    searchLoading = true;
    const handle = setTimeout(() => {
      void searchDocumentPages(docId, q)
        .then((pages) => {
          if (cancelled) return;
          matchedPages = pages;
          matchCursor = 0;
          if (pages.length > 0) {
            jumpToMatchedPage(pages[0]);
          }
        })
        .catch(() => {
          if (!cancelled) matchedPages = [];
        })
        .finally(() => {
          if (!cancelled) searchLoading = false;
        });
    }, 180);

    return () => {
      cancelled = true;
      clearTimeout(handle);
    };
  });

  function jumpToMatchedPage(pageIndex: number) {
    jumpSeq += 1;
    jumpTarget = { page: pageIndex, seq: jumpSeq };
  }

  function stepSearchMatch(delta: number) {
    if (isPagedTab(activeTab)) {
      if (matchedPages.length === 0) return;
      const next = (matchCursor + delta + matchedPages.length) % matchedPages.length;
      matchCursor = next;
      jumpToMatchedPage(matchedPages[next]);
    } else {
      viewerStepSeq += 1;
      viewerSearchStep = { seq: viewerStepSeq, delta };
    }
  }

  function handleWheel(e: WheelEvent) {
    if (e.ctrlKey && e.altKey && !overlay.ghostMode) {
      e.preventDefault();
      const delta = e.deltaY < 0 ? 0.05 : -0.05;
      const next = Math.min(1, Math.max(0.2, overlay.opacity + delta));
      void setOpacity(next).then((res) => {
        overlay = res;
      });
    }
  }

  function handleKeyDown(e: KeyboardEvent) {
    // The settings cover the document, so its keys must not reach it.
    if (settingsOpen && e.key !== 'F11') return;
    const targetTabId = homeShown ? null : focusedTabId;
    const activeCtrl = targetTabId ? getTabEditorController(targetTabId) : undefined;
    const activeEditingWithEditor = Boolean(
      targetTabId &&
        getTabEdit(targetTabId).editMode &&
        getTabEdit(targetTabId).hasEditor &&
        activeCtrl,
    );

    if (e.key === 'F11') {
      e.preventDefault();
      void handleToggleFullscreen();
    } else if (e.ctrlKey && !e.altKey && (e.key === '\\' || e.code === 'Backslash')) {
      e.preventDefault();
      handleToggleSplitView();
    } else if (e.ctrlKey && !e.altKey && e.key.toLowerCase() === 's') {
      if (activeEditingWithEditor && activeCtrl) {
        e.preventDefault();
        if (e.shiftKey) {
          void activeCtrl.saveAs();
        } else {
          void activeCtrl.save({ exitAfter: false });
        }
      }
    } else if (
      e.ctrlKey &&
      !e.altKey &&
      (e.code === 'KeyZ' || e.code === 'KeyY') &&
      activeCtrl &&
      targetTabId &&
      getPdfEdit(targetTabId) &&
      !(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement)
    ) {
      e.preventDefault();
      if (e.code === 'KeyY' || e.shiftKey) activeCtrl.redo();
      else activeCtrl.undo();
    } else if (e.ctrlKey && !e.altKey && e.key.toLowerCase() === 'e' && targetTabId) {
      e.preventDefault();
      void handleToggleEditMode(targetTabId);
    } else if (e.ctrlKey && !e.altKey && (e.key.toLowerCase() === 'f' || e.key.toLowerCase() === 'h')) {
      if (activeEditingWithEditor) {
        return;
      }
      if (e.key.toLowerCase() === 'f') {
        e.preventDefault();
        void openSearchBox();
      }
    } else if (e.ctrlKey && !e.altKey && e.key.toLowerCase() === 'k' && !activeEditingWithEditor) {
      e.preventDefault();
      showHome(true);
    } else if (e.ctrlKey && e.key.toLowerCase() === 'o') {
      e.preventDefault();
      void handlePickFile();
    } else if (e.ctrlKey && e.key === ',') {
      e.preventDefault();
      void openSettings();
    } else if (e.ctrlKey && e.key.toLowerCase() === 'w' && targetTabId) {
      e.preventDefault();
      void handleCloseTab(targetTabId);
    } else if (e.ctrlKey && e.key === 'Tab' && tabs.length > 1 && activeTabId) {
      e.preventDefault();
      const idx = tabs.findIndex((t) => t.meta.id === activeTabId);
      const step = e.shiftKey ? -1 : 1;
      const nextIdx = (idx + step + tabs.length) % tabs.length;
      void handleSelectTab(tabs[nextIdx].meta.id);
    } else if (e.key === 'Escape') {
      if (pdfPasswordPrompt) {
        e.preventDefault();
        pdfPasswordPrompt = null;
      } else if (pendingClose) {
        e.preventDefault();
        pendingClose = null;
      } else if (targetTabId && getTabEdit(targetTabId).dirtyConfirmOpen) {
        e.preventDefault();
        patchTabEdit(targetTabId, { dirtyConfirmOpen: false });
      } else if (searchOpen) {
        e.preventDefault();
        void closeSearchBox();
      } else if (windowState.isFullscreen) {
        e.preventDefault();
        void windowToggleFullscreen().then((ws) => {
          if (ws) windowState = ws;
        });
      }
    }
  }

  async function openPendingPaths() {
    for (const p of await takePendingOpenPaths().catch(() => [])) {
      await handleOpenPath(p);
    }
  }

  async function handleToggleLanguage() {
    const nextLang = locale === 'ar' ? 'en' : 'ar';
    const next = await updateSettings({ ...settings, language: nextLang });
    settings = next;
  }

  async function handleApplyPreset(preset: WindowPreset) {
    const ws = await applyWindowPreset(preset);
    windowState = ws;
  }

  onMount(() => {
    const mq = typeof window !== 'undefined' ? window.matchMedia('(prefers-color-scheme: dark)') : null;
    const onMqChange = (ev: MediaQueryListEvent) => {
      systemPrefersDark = ev.matches;
    };
    mq?.addEventListener('change', onMqChange);

    if (!isTauriRuntime()) {
      return () => mq?.removeEventListener('change', onMqChange);
    }

    let autoUpdateTimer: ReturnType<typeof setTimeout> | null = null;

    void getAppVersion().then((v) => {
      appVersion = v;
    });
    void packs.load();
    void getSettings().then(async (s) => {
      settings = s;
      settingsLoaded = true;
      const lastCheck = Number(localStorage.getItem(LAST_CHECK_KEY));
      if (s.autoCheckUpdates && Math.abs(Date.now() - lastCheck) > ONE_DAY_MS) {
        autoUpdateTimer = setTimeout(async () => {
          await handleCheckForUpdate(true);
          // Without internet the add-ons simply show no update.
          const list = await refreshPackCatalog().catch(() => null);
          if (list) packs.all = list;
          // A waiting update, or no internet, is worth asking about at the next start too.
          if (updateCheck?.status === 'upToDate' && list && !list.some((p) => p.updateAvailable)) {
            localStorage.setItem(LAST_CHECK_KEY, String(Date.now()));
          }
        }, 2500);
      }
      // Serialize cold-launch CLI arguments BEFORE session restore so opened files stay active.
      // Listening first: a file that arrives from here on is announced.
      await unlistenOpen.catch(() => undefined);
      await openPendingPaths();
      {
        // Empty when the user turned restoring off, unless the app only waited in the background.
        const saved = await getSavedSession().catch(() => ({ activePath: null, tabs: [] }));
        if (saved.tabs.length > 0) {
          const restoredTabs: OpenTab[] = saved.tabs
            .filter((st) => !tabs.some((existing) => isSamePath(existing.meta.path, st.path)))
            .map((st, idx) => {
              const vs = viewStateToTabPatch(st.viewState);
              return {
                meta: {
                  id: `lazy-${idx}-${st.title}`,
                  path: st.path,
                  title: st.title,
                  format: st.format,
                  pageCount: 1,
                  sheetNames: vs.activeSheet ? [vs.activeSheet] : [],
                  isRtlHint: false,
                  fileSizeBytes: 0,
                  pageDimensions: [],
                },
                currentPage: vs.currentPage ?? 0,
                zoomWidthPx: vs.zoomWidthPx ?? 840,
                zoomMode: vs.zoomMode ?? s.pdfZoomMode,
                zoomPercent: vs.zoomPercent ?? s.pdfDefaultZoomPercent,
                viewMode: vs.viewMode ?? s.pdfViewMode,
                rotationDeg: vs.rotationDeg ?? 0,
                generation: 1,
                activeSheet: vs.activeSheet ?? '',
                scrollTop: vs.scrollTop ?? 0,
                markdownViewMode: vs.markdownViewMode ?? null,
                hydrated: false,
                savedViewState: st.viewState,
                error: null,
              };
            });

          if (restoredTabs.length > 0) {
            if (startupOpenArrival && tabs.length > 0) {
              // CLI file already opened at launch: prepend restored tabs quietly without stealing focus.
              tabs = [...restoredTabs, ...tabs];
            } else {
              tabs = restoredTabs;
              const chosen =
                (saved.activePath
                  ? restoredTabs.find((t) => isSamePath(t.meta.path, saved.activePath as string))
                  : undefined) ?? restoredTabs[0];
              activeTabId = chosen.meta.id;
              // Earlier files wait as tabs; none is read before it is asked for.
              homeOpen = true;
            }
          }
        }
      }
      sessionReady = true;
      // Files opened while starting were not recorded yet.
      scheduleSessionPersist();
      const asked = await takePendingSettingsTab().catch(() => null);
      if (asked) await openAskedSettings(asked);
    });
    void getOverlayState().then((s) => {
      overlay = s;
    });
    void getWindowState().then((ws) => {
      windowState = ws;
    });

    const unlistenOverlay = listen<OverlayState>('overlay://state-changed', (ev) => {
      overlay = ev.payload;
    });
    const unlistenSettings = listen<PinPaneSettings>('app://settings-changed', (ev) => {
      settings = ev.payload;
    });
    const unlistenWindowState = listen<WindowStateInfo>('app://window-state-changed', (ev) => {
      windowState = ev.payload;
    });
    const unlistenOpenSettings = listen<string>('app://open-settings', (ev) => {
      void openAskedSettings(ev.payload);
    });
    const unlistenOpen = listen('app://open-path', () => void openPendingPaths());
    const unlistenUpdateProgress = listen<UpdateProgressEvent>('app://update-progress', (ev) => {
      updateProgress = ev.payload;
    });
    const unlistenPacksChanged = listen<PackStatusInfo[]>('app://packs-changed', (ev) => {
      packs.all = ev.payload;
    });
    const unlistenPackProgress = listen<PackProgressEvent>('app://pack-progress', (ev) =>
      packs.report(ev.payload),
    );
    const unlistenConfirmClose = listen<string[]>('app://confirm-close-dirty', (ev) => {
      const dirtyTabs = tabs.filter((t) => ev.payload.includes(t.meta.id));
      if (dirtyTabs.length > 0) {
        pendingClose = { kind: 'window', dirtyTabs };
      } else {
        void forceWindowClose();
      }
    });

    const unlistenDrop = getCurrentWebview().onDragDropEvent((ev) => {
      if (ev.payload.type === 'enter' || ev.payload.type === 'over') {
        isDragOver = true;
      } else if (ev.payload.type === 'leave') {
        isDragOver = false;
      } else if (ev.payload.type === 'drop') {
        isDragOver = false;
        const droppedPaths = ev.payload.paths;
        void (async () => {
          const succeeded: string[] = [];
          for (const p of droppedPaths) {
            if (await handleOpenPath(p)) {
              succeeded.push(p);
            }
          }
          await rememberOpenedLocation(succeeded);
        })();
      }
    });

    return () => {
      mq?.removeEventListener('change', onMqChange);
      if (sessionSaveTimer !== null) clearTimeout(sessionSaveTimer);
      if (autoUpdateTimer !== null) clearTimeout(autoUpdateTimer);
      if (statusToastTimer !== null) clearTimeout(statusToastTimer);
      void unlistenOverlay.then((fn) => fn());
      void unlistenSettings.then((fn) => fn());
      void unlistenWindowState.then((fn) => fn());
      void unlistenOpenSettings.then((fn) => fn());
      void unlistenOpen.then((fn) => fn());
      void unlistenUpdateProgress.then((fn) => fn());
      void unlistenPacksChanged.then((fn) => fn());
      void unlistenPackProgress.then((fn) => fn());
      void unlistenConfirmClose.then((fn) => fn());
      void unlistenDrop.then((fn) => fn());
    };
  });

  let windowFrameStyle = $derived.by(() => {
    const base = 'background-color: var(--pin-canvas); color: var(--pin-text);';
    if (windowState.isFullscreen || windowState.isMaximized) {
      return `${base} border: none;`;
    }
    if (overlay.ghostMode) {
      return `${base} border: 1px solid var(--pin-amber); box-shadow: inset 0 2px 0 var(--pin-amber);`;
    }
    return `${base} border: 1px solid var(--pin-border);`;
  });
</script>

<svelte:window
  onkeydown={handleKeyDown}
  onwheel={handleWheel}
  onpagehide={() => void flushSessionPersist()}
  onbeforeunload={() => void flushSessionPersist()}
/>

<main
  dir={isRtl ? 'rtl' : 'ltr'}
  class="h-screen w-screen flex flex-col overflow-hidden relative"
  style={windowFrameStyle}
  onmouseenter={() => {
    chromeVisible = true;
  }}
  onmouseleave={() => {
    if (
      settings.autoHideChrome &&
      !homeShown &&
      !searchOpen &&
      !settingsOpen &&
      !menuOpen &&
      !activeTabEdit.editMode &&
      !hasDirtyTabs
    ) {
      chromeVisible = false;
    }
  }}
>
  <!-- Top Reveal Trigger when Zen Auto-Hide is active -->
  {#if settings.autoHideChrome && !chromeVisible}
    <button
      type="button"
      class="absolute top-0 inset-x-0 h-2.5 z-40 flex items-center justify-center border-0 bg-transparent p-0 cursor-pointer focus:outline-none"
      aria-label={strings.revealChrome}
      title={strings.revealChrome}
      onclick={() => {
        chromeVisible = true;
      }}
      onmouseenter={() => {
        chromeVisible = true;
      }}
    >
      <span
        class="w-14 h-1 rounded-full opacity-60"
        style="background-color: var(--pin-accent);"
      ></span>
    </button>
  {/if}

  <TitleTabBar
    {tabs}
    activeTabId={homeShown ? null : activeTabId}
    {homeShown}
    onHome={() => {
      if (homeOpen && activeTabId) void handleSelectTab(activeTabId);
      else showHome();
    }}
    {overlay}
    {windowState}
    visible={isChromeShown}
    autoHide={settings.autoHideChrome}
    {isRtl}
    {strings}
    onSelectTab={(id) => void handleSelectTab(id)}
    onCloseTab={handleCloseTab}
    onCloseOtherTabs={handleCloseOtherTabs}
    onCloseTabsToRight={handleCloseTabsToRight}
    onToggleEditMode={(id) => void handleToggleEditMode(id)}
    canEditTab={(id) => hasEditor(tabs.find((t) => t.meta.id === id)?.meta.format)}
    onOpenInSplitView={(id) => void handleOpenInSplitView(id)}
    isTabEditing={(id) => getTabEdit(id).editMode}
    isTabDirty={(id) => getTabEdit(id).isDirty}
    onOpenFile={handlePickFile}
    onSearch={() => showHome(true)}
    onTogglePin={async () => {
      overlay = await setAlwaysOnTop(!overlay.alwaysOnTop);
    }}
    onOpenUpdates={() => void openSettings('about')}
    packUpdates={packs.updates}
    updateAvailableVersion={updateCheck?.status === 'available' ? updateCheck.latestVersion : null}
    onMinimize={() => void windowMinimize()}
    onToggleMaximize={() => void handleToggleMaximize()}
    onToggleFullscreen={() => void handleToggleFullscreen()}
    onCloseWindow={() => void handleCloseWindow()}
    onMenuOpenChange={(open) => {
      menuOpen = open;
    }}
  >
    {#snippet menu(from, close)}
      {@const paged = !homeShown && isPagedTab(activeTab)}
      {#await import('./lib/components/FrameMenu.svelte') then { default: FrameMenu }}
        <FrameMenu
          {from}
          {overlay}
          {windowState}
          packUpdates={packs.updates}
          splitOn={splitEnabled}
          customiseName={paged ? strings.readBar.customise : strings.home.customise}
          {strings}
          {isRtl}
          onClose={close}
          onCustomise={paged && activeTabEdit.editMode ? undefined : () => customise(paged ? 'tools' : 'start')}
          onOpenFile={() => void handlePickFile()}
          onAddFolder={() => void addLibraryFolder()}
          onToggleSplit={homeShown || paged ? undefined : handleToggleSplitView}
          onAddons={() => void openSettings('addons')}
          onPreset={handleApplyPreset}
          onOpacity={async (value) => {
            overlay = await setOpacity(value);
          }}
          onToggleGhost={async () => {
            overlay = await setGhostMode(!overlay.ghostMode);
          }}
          onToggleNoActivate={async () => {
            overlay = await setNoActivate(!overlay.noActivate);
          }}
          onToggleLanguage={handleToggleLanguage}
          onSettings={() => void openSettings()}
        />
      {/await}
    {/snippet}
  </TitleTabBar>

  <Notices
    {strings}
    offerWheel={settingsLoaded && !settings.wheelOfferSeen && !settings.wheelEnabled && isWindowsWebView()}
    ghostMode={overlay.ghostMode}
    updateVersion={updateCheck?.status === 'available' && !updateBannerDismissed ? updateCheck.latestVersion : null}
    {installingUpdate}
    {updateProgress}
    notice={statusNotice}
    onAnswerWheelOffer={(enabled) => void answerWheelOffer(enabled)}
    onDisableGhost={async () => {
      overlay = await setGhostMode(false);
    }}
    onInstallUpdate={() => void handleInstallUpdate()}
    onDismissUpdate={() => {
      updateBannerDismissed = true;
    }}
    onDismissNotice={clearStatusNotice}
  />

  {#if missingPackPrompt}
    {#await import('./lib/components/PackPrompt.svelte') then { default: PackPrompt }}
      {#if missingPackPrompt}
        <PackPrompt
          {strings}
          prompt={missingPackPrompt}
          pack={packs.all.find((p) => p.id === missingPackPrompt?.packId) ?? null}
          progress={packs.progress[missingPackPrompt.packId] ?? null}
          resolving={resolvingPackPrompt}
          onResolve={() => void handleResolveMissingPackPrompt()}
          onManage={() => void openSettings('addons')}
          onClose={() => {
            missingPackPrompt = null;
          }}
        />
      {/if}
    {/await}
  {/if}

  {#if searchOpen}
    <SearchBox
      {strings}
      belowChrome={isChromeShown}
      bind:query={searchQuery}
      bind:input={searchInputRef}
      loading={isPagedTab(activeTab) && searchLoading}
      total={isPagedTab(activeTab) ? matchedPages.length : viewerMatches.total}
      current={isPagedTab(activeTab) ? matchCursor + 1 : viewerMatches.current}
      onStep={stepSearchMatch}
      onClose={() => void closeSearchBox()}
    />
  {/if}

  {#snippet renderDocumentPane(paneTab: OpenTab | null, paneKind: 'primary' | 'secondary')}
    {#if !paneTab}
      <!-- Nothing open: the start page, or what the split view offers. -->
    {:else if paneTab.hydrated === false}
      <div class="h-full w-full flex flex-col items-center justify-center gap-2 p-4 text-xs" style="background-color: var(--pin-canvas); color: var(--pin-text-subtle);">
        {#if paneTab.error}
          <p role="alert">{paneTab.error}</p>
          <button
            type="button"
            onclick={() => void hydrateTab(paneTab)}
            class="px-3 py-1 rounded-md font-medium cursor-pointer"
            style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
          >
            {strings.retry}
          </button>
        {:else}
          {strings.loadingDocument}
        {/if}
      </div>
    {:else}
      {@const paneEdit = getTabEdit(paneTab.meta.id)}
      {#if isPagedTab(paneTab)}
        {#if PdfViewportComp}
          <PdfViewportComp
            tab={paneTab}
            {strings}
            {isRtl}
            defaultShowThumbnails={settings.pdfShowThumbnails}
            barPlace={settings.readBarPlace}
            barTools={settings.readBarTools}
            splitOn={splitEnabled}
            onToggleSplit={handleToggleSplitView}
            onCustomiseTools={() => (customisingTools = true)}
            matchedPages={paneTab.meta.id === activeTabId ? matchedPages : []}
            activeMatchPage={paneTab.meta.id === activeTabId ? activeMatchPage : null}
            jumpTarget={paneKind === 'secondary'
              ? (pdfDiffEnabled ? secondaryJumpTarget : null)
              : (paneTab.meta.id === activeTabId ? jumpTarget : null)}
            editState={paneEdit}
            editBusy={editBusyDocId === paneTab.meta.id}
            diffOverlay={paneKind === 'secondary' && pdfDiffEnabled ? pdfDiffOverlay : null}
            onPageChange={(page: number) => {
              tabs = tabs.map((t) =>
                t.meta.id === paneTab.meta.id ? { ...t, currentPage: page } : t,
              );
              if (
                pdfDiffEnabled &&
                paneKind === 'primary' &&
                secondaryTab &&
                secondaryTab.currentPage !== page
              ) {
                jumpSeq += 1;
                secondaryJumpTarget = { page, seq: jumpSeq };
              }
            }}
            onViewStateChange={(patch: {
              viewMode?: OpenTab['viewMode'];
              zoomMode?: OpenTab['zoomMode'];
              zoomPercent?: number;
              zoomWidthPx?: number;
              rotationDeg?: number;
              bumpGeneration?: boolean;
            }) => {
              tabs = tabs.map((t) =>
                t.meta.id === paneTab.meta.id
                  ? {
                      ...t,
                      viewMode: patch.viewMode ?? t.viewMode,
                      zoomMode: patch.zoomMode ?? t.zoomMode,
                      zoomPercent: patch.zoomPercent ?? t.zoomPercent,
                      zoomWidthPx: patch.zoomWidthPx ?? t.zoomWidthPx,
                      rotationDeg: patch.rotationDeg ?? t.rotationDeg,
                      generation: patch.bumpGeneration ? t.generation + 1 : t.generation,
                    }
                  : t,
              );
            }}
            onScrollChange={(scrollTop: number) => {
              tabs = tabs.map((t) =>
                t.meta.id === paneTab.meta.id ? { ...t, scrollTop } : t,
              );
            }}
            onOpenSearch={openSearchBox}
            onLiveZoomChange={(pct: number) => {
              if (paneTab.meta.id === focusedTabId) pdfLiveZoomPercent = pct;
            }}
            onTypingFocusChange={(focused: boolean) => {
              void setSearchFocusOverride(focused);
            }}
            onShowToast={(msg: string, tone: 'info' | 'error' = 'info') => {
              if (tone === 'error') {
                showErrorStatus(msg);
              } else {
                showInfoToast(msg);
              }
            }}
            onEnterEdit={hasEditor(paneTab.meta.format)
              ? () => void handleEnterEditForTab(paneTab.meta.id)
              : undefined}
            onRequestExitEdit={() => void handleRequestExitEdit(paneTab.meta.id)}
            onDiscardAndExitEdit={() => void handleDiscardAndExitEdit(paneTab.meta.id)}
            onKeepEditing={() => patchTabEdit(paneTab.meta.id, { dirtyConfirmOpen: false })}
            onPdfEdit={(op: PdfEditOp) => addPdfEdit(paneTab.meta.id, pdfEditHost, op)}
            onPdfInsert={(at: number) => insertPdfFiles(paneTab.meta.id, pdfEditHost, at)}
            onPdfParts={(parts: number[][], suggested: string) =>
              writePdfParts(paneTab.meta.id, pdfEditHost, parts, suggested)}
            onPdfToWord={(suggested: string) =>
              void writePdfAsWord(paneTab.meta.id, pdfEditHost, suggested)}
            onPdfWrite={(options: { copy?: string; force?: boolean; exitAfter?: boolean }) =>
              void writePdf(paneTab.meta.id, pdfEditHost, options)}
          />
        {/if}
      {:else if isSheetTab(paneTab)}
        {#if VirtualSheetGridComp}
          <VirtualSheetGridComp
            tab={paneTab}
            searchQuery={paneTab.meta.id === focusedTabId ? searchQuery : ''}
            searchStepRequest={paneTab.meta.id === focusedTabId ? viewerSearchStep : null}
            autoRtl={settings.sheetAutoRtl}
            defaultDenseRows={settings.sheetDenseRows}
            {strings}
            {isRtl}
            editState={paneEdit}
            editBusy={editBusyDocId === paneTab.meta.id}
            onOpenSearch={openSearchBox}
            onTelemetryChange={(t: SheetTelemetry) => {
              if (paneTab.meta.id === focusedTabId) sheetTelemetry = t;
            }}
            onSearchMatchesChange={(info: { total: number; current: number }) => {
              if (paneTab.meta.id === focusedTabId) viewerMatches = info;
            }}
            onScrollChange={(scrollTop: number) => {
              tabs = tabs.map((t) =>
                t.meta.id === paneTab.meta.id ? { ...t, scrollTop } : t,
              );
            }}
            onSheetChange={(sheetName: string) => {
              tabs = tabs.map((t) =>
                t.meta.id === paneTab.meta.id ? { ...t, activeSheet: sheetName } : t,
              );
            }}
            onRequestExitEdit={() => void handleRequestExitEdit(paneTab.meta.id)}
            onDiscardAndExitEdit={() => void handleDiscardAndExitEdit(paneTab.meta.id)}
            onKeepEditing={() => patchTabEdit(paneTab.meta.id, { dirtyConfirmOpen: false })}
          />
        {/if}
      {:else if paneTab.meta.format === 'image'}
        {#if ImageViewerComp}
          <ImageViewerComp
            tab={paneTab}
            {strings}
            {isRtl}
            editState={paneEdit}
            editBusy={editBusyDocId === paneTab.meta.id}
            onTelemetryChange={(t: ImageTelemetry) => {
              if (paneTab.meta.id === focusedTabId) imageTelemetry = t;
            }}
            onRequestExitEdit={() => void handleRequestExitEdit(paneTab.meta.id)}
            onDiscardAndExitEdit={() => void handleDiscardAndExitEdit(paneTab.meta.id)}
            onKeepEditing={() => patchTabEdit(paneTab.meta.id, { dirtyConfirmOpen: false })}
          />
        {/if}
      {:else}
        {#if MarkdownViewerComp}
          <MarkdownViewerComp
            tab={paneTab}
            searchQuery={paneTab.meta.id === focusedTabId ? searchQuery : ''}
            searchStepRequest={paneTab.meta.id === focusedTabId ? viewerSearchStep : null}
            defaultFontSize={settings.markdownFontSize}
            {strings}
            {isRtl}
            isDark={resolvedDark}
            editSaveMode={settings.editSaveMode}
            editState={paneEdit}
            editBusy={editBusyDocId === paneTab.meta.id}
            onOpenSearch={openSearchBox}
            onTelemetryChange={(t: MarkdownTelemetry) => {
              if (paneTab.meta.id === focusedTabId) markdownTelemetry = t;
            }}
            onSearchMatchesChange={(info: { total: number; current: number }) => {
              if (paneTab.meta.id === focusedTabId) viewerMatches = info;
            }}
            onScrollChange={(scrollTop: number) => {
              tabs = tabs.map((t) =>
                t.meta.id === paneTab.meta.id ? { ...t, scrollTop } : t,
              );
            }}
            onViewModeChange={(markdownViewMode: 'rendered' | 'raw') => {
              tabs = tabs.map((t) =>
                t.meta.id === paneTab.meta.id ? { ...t, markdownViewMode } : t,
              );
            }}
            onTabMetaUpdated={handleTabMetaUpdated}
            onShowToast={(msg: string, tone: 'info' | 'error' = 'info') => {
              if (tone === 'error') {
                showErrorStatus(msg);
              } else {
                showInfoToast(msg);
              }
            }}
            onEnterEdit={() => void handleEnterEditForTab(paneTab.meta.id)}
            onRequestExitEdit={() => void handleRequestExitEdit(paneTab.meta.id)}
            onDiscardAndExitEdit={() => void handleDiscardAndExitEdit(paneTab.meta.id)}
            onKeepEditing={() => patchTabEdit(paneTab.meta.id, { dirtyConfirmOpen: false })}
          />
        {/if}
      {/if}
    {/if}
  {/snippet}

  <!-- Visual PDF Diff Bar (lazy-loaded only when comparing two PDFs in Split View) -->
  {#if !homeShown && pdfDiffEnabled && canCompareSplitPdfs && activeTab && secondaryTab && PdfVisualDiffBarComp}
    <PdfVisualDiffBarComp
      leftDocId={activeTab.meta.id}
      rightDocId={secondaryTab.meta.id}
      currentPage={activeTab.currentPage}
      {strings}
      {isRtl}
      onSyncPage={(pageIndex: number) => {
        tabs = tabs.map((t) =>
          t.meta.id === activeTab.meta.id || t.meta.id === secondaryTab.meta.id
            ? { ...t, currentPage: pageIndex }
            : t,
        );
        jumpSeq += 1;
        jumpTarget = { page: pageIndex, seq: jumpSeq };
        secondaryJumpTarget = { page: pageIndex, seq: jumpSeq };
      }}
      onDiffOverlayChange={(next: PdfDiffOverlayState | null) => {
        pdfDiffOverlay = next;
      }}
      onClose={() => {
        pdfDiffEnabled = false;
        pdfDiffOverlay = null;
      }}
    />
  {/if}

  <!-- Main Workspace Viewport -->
  <div class="flex-1 min-h-0 flex relative">
  <!-- Its own layer, so that a panel over a small window covers what floats on the page. -->
  <section class="flex-1 min-w-0 overflow-hidden relative isolate">
    <div class="h-full w-full" inert={homeShown}>
    {#if splitEnabled}
      {#await import('./lib/components/SplitView.svelte') then { default: SplitView }}
        <SplitView
          {tabs}
          first={activeTab}
          second={secondaryTab}
          {activePane}
          {recentFiles}
          comparing={canCompareSplitPdfs ? pdfDiffEnabled : null}
          {strings}
          {isRtl}
          pane={renderDocumentPane}
          onFocusPane={(pane) => (activePane = pane)}
          onChoose={handleAssignTabToPane}
          onToggleCompare={toggleCompare}
          onSwap={handleSwapPanes}
          onClose={handleCloseSplitView}
          onPickFile={() => void handlePickFile()}
          onOpenPath={(path) => void handleOpenPath(path)}
        />
      {/await}
    {:else}
      {@render renderDocumentPane(activeTab, 'primary')}
    {/if}
    </div>
    <!-- A file opened from outside must not wait for a start page nobody sees. -->
    {#if homeShown && sessionReady}
      <div class="absolute inset-0">
        {#await import('./lib/components/StartPage.svelte') then { default: StartPage }}
          <StartPage
            {strings}
            {locale}
            {settings}
            {recentFiles}
            {searchAsked}
            {customiseAsked}
            onPickFile={() => void handlePickFile()}
            onOpenPath={(path) => void handleOpenPath(path, null, true)}
            onClearRecent={() => {
              recentFiles = saveRecent([]);
            }}
            onUpdateSettings={async (patch) => {
              settings = await updateSettings({ ...settings, ...patch });
            }}
            onOpenPacks={() => void openSettings('addons')}
            onTypingFocusChange={(focused) => {
              void setSearchFocusOverride(focused).then((next) => {
                overlay = next;
              });
            }}
          />
        {/await}
      </div>
    {/if}
  </section>
  {#if customisingTools && (homeShown || isPagedTab(activeTab))}
    {#await import('./lib/components/CustomiseTools.svelte') then { default: CustomiseTools }}
      <CustomiseTools
        {settings}
        {strings}
        onChange={async (patch) => {
          settings = await updateSettings({ ...settings, ...patch });
        }}
        onClose={() => (customisingTools = false)}
      />
    {/await}
  {/if}
  </div>

  <!-- Unified 24px Bottom Status Bar -->
  <StatusBar
    activeTab={homeShown ? null : statusTab}
    {overlay}
    visible={!windowState.isFullscreen && isChromeShown}
    {isRtl}
    {strings}
    editMode={!homeShown && activeTabEdit.editMode}
    editDirty={activeTabEdit.isDirty}
    editHint={editSession && pdfEditHint(editSession, strings)}
    {sheetTelemetry}
    {markdownTelemetry}
    {imageTelemetry}
    onToggleEditMode={() => {
      if (activeTabId) void handleToggleEditMode(activeTabId);
    }}
    onToggleNoActivate={async () => {
      overlay = await setNoActivate(!overlay.noActivate);
    }}
    onDisableGhost={async () => {
      overlay = await setGhostMode(false);
    }}
    onResetOpacity={async () => {
      overlay = await setOpacity(1.0);
    }}
  />

  <!-- Global Drag-Drop Hover Overlay -->
  {#if isDragOver}
    <div
      class="pointer-events-none fixed inset-0 z-50 p-3 flex items-center justify-center"
      style="background-color: var(--pin-scrim);"
    >
      <div
        class="w-full h-full rounded-xl border-2 border-dashed flex items-center justify-center"
        style="border-color: var(--pin-accent); background-color: var(--pin-accent-soft);"
      >
        <div class="px-5 py-3 rounded-xl flex items-center gap-2.5 text-sm font-semibold pin-popover">
          <span style="color: var(--pin-accent-text);">
            <Icon name="upload" size={18} />
          </span>
          <span>{strings.dropOverlayTitle}</span>
        </div>
      </div>
    </div>
  {/if}

  {#if settingsOpen}
    {#await import('./lib/components/SettingsPage.svelte') then { default: SettingsPage }}
      <!-- Asked for again from the wheel while open: go to that page. -->
      {#key `${settingsInitialSection}/${settingsInitialPackId}`}
        <SettingsPage
          initialSection={settingsInitialSection}
          initialPackId={settingsInitialPackId}
          {settings}
          {appVersion}
          {windowState}
          {updateCheck}
          {checkingUpdate}
          {installingUpdate}
          {updateProgress}
          packs={packs.all}
          packProgress={packs.progress}
          refreshingPacks={packs.refreshing}
          {strings}
          {isRtl}
          onClose={() => void closeSettings()}
          onMinimize={() => void windowMinimize()}
          onToggleMaximize={() => void handleToggleMaximize()}
          onToggleFullscreen={() => void handleToggleFullscreen()}
          onCloseWindow={() => void handleCloseWindow()}
          onChange={handleSettingsChange}
          onReset={async () => {
            settings = await resetSettings();
          }}
          onCustomise={(what) => {
            void closeSettings();
            customise(what);
          }}
          onClearOfficeCache={clearOfficeCache}
          onClearHistory={async () => {
            recentFiles = saveRecent([]);
            await clearSavedSession();
          }}
          onCheckForUpdate={() => handleCheckForUpdate(false)}
          onInstallUpdate={handleInstallUpdate}
          onRefreshPacks={() => packs.refresh()}
          onInstallPack={handleInstallPack}
          onUninstallPack={(id) => packs.uninstall(id)}
          onSetPackEnabled={(id, on) => packs.enable(id, on)}
          onStopPack={(id) => packs.stop(id)}
          onOpenFile={async (path) => {
            await closeSettings();
            await handleOpenPath(path);
          }}
        />
      {/key}
    {/await}
  {/if}

  {#if pdfPasswordPrompt}
    {#await import('./lib/components/PasswordDialog.svelte') then { default: PasswordDialog }}
      {#if pdfPasswordPrompt}
        <PasswordDialog
          {strings}
          title={pdfPasswordPrompt.title}
          error={pdfPasswordPrompt.error}
          submitting={pdfPasswordPrompt.submitting}
          bind:password={
            () => pdfPasswordPrompt?.password ?? '',
            (password) => {
              if (pdfPasswordPrompt) pdfPasswordPrompt = { ...pdfPasswordPrompt, password, error: null };
            }
          }
          onSubmit={(e) => void handleSubmitPdfPassword(e)}
          onClose={() => {
            pdfPasswordPrompt = null;
          }}
        />
      {/if}
    {/await}
  {/if}

  {#if UnsavedCloseDialogComp && pendingClose}
    <UnsavedCloseDialogComp
      open={Boolean(pendingClose)}
      dirtyTabs={pendingClose.dirtyTabs}
      canSaveDirectly={pendingClose.dirtyTabs.some(
        (t) => getTabEdit(t.meta.id).hasEditor && Boolean(getTabEditorController(t.meta.id)),
      )}
      {strings}
      {isRtl}
      onCancel={() => {
        pendingClose = null;
      }}
      onDiscardAll={() => void handleConfirmDiscardPendingClose()}
      onSaveSelected={handleSaveSelectedPendingClose}
    />
  {/if}
</main>
