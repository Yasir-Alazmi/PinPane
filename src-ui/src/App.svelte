<script lang="ts">
  import { onMount, untrack, type Component } from 'svelte';
  import { open } from '@tauri-apps/plugin-dialog';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import { listen } from '@tauri-apps/api/event';
  import TitleTabBar from './lib/components/TitleTabBar.svelte';
  import StatusBar from './lib/components/StatusBar.svelte';
  import Icon from './lib/components/Icon.svelte';
  import type { SettingsTab } from './lib/components/SettingsModal.svelte';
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
    installPack,
    installUpdate,
    isTauriRuntime,
    listPacks,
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
    stopPackRuntime,
    syncEditFocusOverride,
    takePendingOpenPaths,
    uninstallPack,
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
    writePdf,
    writePdfParts,
    writePdfAsWord,
    type PdfEditHost,
  } from './lib/stores/pdfEdit.svelte';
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

  const RECENT_STORAGE_KEY = 'pinpane-recent-files';
  const MAX_RECENT_FILES = 5;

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
  let settingsInitialTab = $state<SettingsTab>('appearance');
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

  let recentFiles = $state<RecentFileEntry[]>(loadRecentFiles());
  let statusNotice = $state<{ text: string; tone: 'error' | 'info' } | null>(null);
  let statusToastTimer: ReturnType<typeof setTimeout> | null = null;
  let searchInputRef = $state<HTMLInputElement | null>(null);
  let settingsLoaded = $state(false);
  let editBusyDocId = $state<string | null>(null);
  let packs = $state<PackStatusInfo[]>([]);
  let packProgress = $state<Record<string, PackProgressEvent | null>>({});
  let refreshingPacks = $state(false);
  let resolvingPackPrompt = $state(false);
  let missingPackPrompt = $state<{
    packId: string;
    mode: 'required' | 'disabled';
    retryAction: { kind: 'open'; path: string } | { kind: 'edit'; docId: string };
    errorMessage: string | null;
  } | null>(null);

  function upsertPackStatus(updated: PackStatusInfo) {
    const idx = packs.findIndex((p) => p.id === updated.id);
    if (idx >= 0) {
      packs = packs.map((p) => (p.id === updated.id ? updated : p));
    } else {
      packs = [...packs, updated];
    }
  }

  function parsePackError(err: unknown): { mode: 'required' | 'disabled'; packId: string } | null {
    const msg = String(err);
    const req = msg.match(/PACK_REQUIRED:([a-z0-9-]+)/i);
    if (req) return { mode: 'required', packId: req[1] };
    const dis = msg.match(/PACK_DISABLED:([a-z0-9-]+)/i);
    if (dis) return { mode: 'disabled', packId: dis[1] };
    return null;
  }

  function isPackStoppedError(err: unknown): boolean {
    return String(err).includes('PACK_STOPPED:');
  }

  function formatCompactMb(bytes: number | null | undefined): string {
    if (bytes === null || bytes === undefined || !Number.isFinite(bytes) || bytes <= 0) return '0 MB';
    if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  async function handleRefreshPacks() {
    if (!isTauriRuntime() || refreshingPacks) return;
    refreshingPacks = true;
    try {
      packs = await refreshPackCatalog();
    } catch (err) {
      showErrorStatus(packErrorText(err));
    } finally {
      refreshingPacks = false;
    }
  }

  async function handleInstallPack(packId: string) {
    packProgress = { ...packProgress, [packId]: null };
    try {
      const updated = await installPack(packId);
      upsertPackStatus(updated);
      const waiting = missingPackPrompt;
      if (waiting?.packId === packId && updated.enabled) {
        await closeSettingsModal();
        await resumeAfterPack(waiting.retryAction);
      }
    } catch (err) {
      showErrorStatus(packErrorText(err));
    }
  }

  async function handleUninstallPack(packId: string) {
    try {
      const updated = await uninstallPack(packId);
      upsertPackStatus(updated);
    } catch (err) {
      showErrorStatus(String(err));
    }
  }

  async function handleSetPackEnabled(packId: string, enabled: boolean) {
    try {
      const updated = await setPackEnabled(packId, enabled);
      upsertPackStatus(updated);
    } catch (err) {
      showErrorStatus(String(err));
    }
  }

  async function handleStopPackRuntime(packId: string) {
    try {
      const updated = await stopPackRuntime(packId);
      upsertPackStatus(updated);
    } catch (err) {
      showErrorStatus(String(err));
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
      await openSettingsModal('packs', prompt.packId);
      return;
    }
    resolvingPackPrompt = true;
    missingPackPrompt = { ...prompt, errorMessage: null };
    try {
      upsertPackStatus(await setPackEnabled(prompt.packId, true));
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
  let SettingsModalComp = $state<Component<any> | null>(null);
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

  let sessionReady = false;
  let startupOpenArrival = false;
  let sessionSaveTimer: ReturnType<typeof setTimeout> | null = null;

  const SPLIT_RATIO_STORAGE_KEY = 'pinpane-split-ratio';
  function loadSplitRatio(): number {
    try {
      const raw = Number(localStorage.getItem(SPLIT_RATIO_STORAGE_KEY));
      if (Number.isFinite(raw) && raw >= 0.25 && raw <= 0.75) return raw;
    } catch {
      // Ignore storage error
    }
    return 0.5;
  }

  let splitEnabled = $state(false);
  let secondaryTabId = $state<string | null>(null);
  let activePane = $state<'primary' | 'secondary'>('primary');
  let splitRatio = $state<number>(loadSplitRatio());
  let splitContainerRef = $state<HTMLDivElement | null>(null);
  let isDraggingSplit = $state(false);
  let splitDragState = { startX: 0, startRatio: 0.5 };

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

  function persistSplitRatio(ratio: number) {
    try {
      localStorage.setItem(SPLIT_RATIO_STORAGE_KEY, ratio.toFixed(3));
    } catch {
      // Ignore storage error
    }
  }

  function handleToggleSplitView() {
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

  function handleSplitPointerDown(e: PointerEvent) {
    if (e.button !== 0 || !splitContainerRef) return;
    e.preventDefault();
    isDraggingSplit = true;
    splitDragState = { startX: e.clientX, startRatio: splitRatio };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function handleSplitPointerMove(e: PointerEvent) {
    if (!isDraggingSplit || !splitContainerRef) return;
    const width = Math.max(200, splitContainerRef.clientWidth);
    const deltaPx = isRtl ? -(e.clientX - splitDragState.startX) : e.clientX - splitDragState.startX;
    splitRatio = Math.max(0.25, Math.min(0.75, splitDragState.startRatio + deltaPx / width));
  }

  function handleSplitPointerUp(e: PointerEvent) {
    if (!isDraggingSplit) return;
    isDraggingSplit = false;
    if ((e.currentTarget as HTMLElement).hasPointerCapture(e.pointerId)) {
      (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
    }
    persistSplitRatio(splitRatio);
  }
  let resolvedDark = $derived(
    settings.theme === 'dark' ? true : settings.theme === 'light' ? false : systemPrefersDark,
  );
  let wantedLocale = $derived(resolveLocale(settings.language));
  let locale = $derived(language.locale);
  let isRtl = $derived(locale === 'ar');
  let strings = $derived(language.strings);
  let isChromeShown = $derived(
    chromeVisible || !settings.autoHideChrome || activeTabEdit.editMode || hasDirtyTabs,
  );

  let activeMatchPage = $derived(
    matchedPages.length > 0 ? (matchedPages[matchCursor] ?? matchedPages[0] ?? null) : null,
  );

  let statusTab = $derived.by(() => {
    const target = focusedTab;
    if (!target) return null;
    if (isPagedTab(target) && pdfLiveZoomPercent !== null) {
      return { ...target, zoomPercent: pdfLiveZoomPercent };
    }
    return target;
  });

  function loadRecentFiles(): RecentFileEntry[] {
    try {
      const raw = localStorage.getItem(RECENT_STORAGE_KEY);
      if (!raw) return [];
      const parsed = JSON.parse(raw);
      if (!Array.isArray(parsed)) return [];
      return parsed.slice(0, MAX_RECENT_FILES);
    } catch {
      return [];
    }
  }

  function rememberRecentFile(entry: RecentFileEntry) {
    const next = [entry, ...recentFiles.filter((r) => r.path !== entry.path)].slice(
      0,
      MAX_RECENT_FILES,
    );
    recentFiles = next;
    try {
      localStorage.setItem(RECENT_STORAGE_KEY, JSON.stringify(next));
    } catch {
      // Ignore storage error
    }
  }

  function clearRecentFiles() {
    recentFiles = [];
    try {
      localStorage.removeItem(RECENT_STORAGE_KEY);
    } catch {
      // Ignore storage error
    }
  }

  function parentHint(fullPath: string): string {
    const normalized = fullPath.replaceAll('\\', '/');
    const parts = normalized.split('/').filter(Boolean);
    if (parts.length <= 1) return '';
    return parts.slice(Math.max(0, parts.length - 3), parts.length - 1).join('/');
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
      void saveSessionState(serializeSession()).catch(() => undefined);
    }, 350);
  }

  function flushSessionPersist(): Promise<void> | undefined {
    if (sessionSaveTimer !== null) {
      clearTimeout(sessionSaveTimer);
      sessionSaveTimer = null;
    }
    if (!sessionReady || !isTauriRuntime()) return undefined;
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
    if (settingsOpen && !SettingsModalComp) {
      void import('./lib/components/SettingsModal.svelte').then((m) => {
        SettingsModalComp = m.default;
      });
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

  function isSamePath(a: string, b: string): boolean {
    return a.replaceAll('\\', '/').toLowerCase() === b.replaceAll('\\', '/').toLowerCase();
  }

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

  const FILTER_EXTENSIONS: Record<OpenFilterCategory, string[]> = {
    all_supported: [
      'pdf',
      'pptx',
      'xlsx',
      'xlsm',
      'xlsb',
      'xls',
      'ods',
      'csv',
      'tsv',
      'docx',
      'doc',
      'ppt',
      'md',
      'markdown',
      'txt',
      'json',
      'toml',
      'yaml',
      'yml',
      'log',
      'ini',
      'conf',
      'png',
      'jpg',
      'jpeg',
      'webp',
      'gif',
      'bmp',
    ],
    pdf: ['pdf'],
    sheets: ['xlsx', 'xlsm', 'xlsb', 'xls', 'ods', 'csv', 'tsv'],
    text_md: ['md', 'markdown', 'txt', 'json', 'toml', 'yaml', 'yml', 'log', 'ini', 'conf'],
    office: ['docx', 'pptx', 'doc', 'ppt'],
    images: ['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp'],
    all_files: ['*'],
  };

  const FILTER_ORDER: OpenFilterCategory[] = [
    'all_supported',
    'pdf',
    'sheets',
    'text_md',
    'office',
    'images',
    'all_files',
  ];

  function extractParentDirectory(filePath: string): string {
    const idx = Math.max(filePath.lastIndexOf('\\'), filePath.lastIndexOf('/'));
    if (idx <= 0) return '';
    const dir = filePath.slice(0, idx);
    if (/^[A-Za-z]:$/.test(dir)) return `${dir}\\`;
    return dir;
  }

  function inferFilterCategory(filePath: string): OpenFilterCategory {
    const slashIdx = Math.max(filePath.lastIndexOf('\\'), filePath.lastIndexOf('/'));
    const base = slashIdx >= 0 ? filePath.slice(slashIdx + 1) : filePath;
    const dotIdx = base.lastIndexOf('.');
    if (dotIdx <= 0 || dotIdx === base.length - 1) return 'all_files';
    const ext = base.slice(dotIdx + 1).toLowerCase();
    for (const cat of ['pdf', 'sheets', 'text_md', 'office', 'images'] as const) {
      if (FILTER_EXTENSIONS[cat].includes(ext)) return cat;
    }
    return 'all_files';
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

  function extractFileTitle(filePath: string): string {
    const normalized = filePath.replaceAll('\\', '/');
    const parts = normalized.split('/').filter(Boolean);
    return parts[parts.length - 1] ?? filePath;
  }

  function isPdfPasswordRequiredError(err: unknown): boolean {
    const text = String(err ?? '');
    return text.includes('PDF_PASSWORD_REQUIRED');
  }

  async function handleOpenPath(filePath: string, password?: string | null): Promise<boolean> {
    startupOpenArrival = true;
    const existingLocal = tabs.find((t) => isSamePath(t.meta.path, filePath));
    if (existingLocal) {
      if (splitEnabled && activePane === 'secondary') {
        await handleAssignTabToPane('secondary', existingLocal.meta.id);
      } else {
        await handleSelectTab(existingLocal.meta.id);
      }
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
        clearStatusNotice();
        return true;
      }
      const newTab: OpenTab = {
        meta,
        currentPage: 0,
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
      if (next && next.hydrated === false) {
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
        if (packs.find((p) => p.id === packErr.packId)?.kind === 'comingSoon') {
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
    capabilities: () => packs.find((p) => p.id === 'pdf-editor')?.capabilities ?? [],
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
    const state = getTabEdit(docId);
    if (state.editMode) {
      await handleRequestExitEdit(docId);
    } else {
      await handleEnterEditForTab(docId);
    }
  }

  async function openSearchBox() {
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
    if (wheelEnabled) await openSettingsModal('wheel');
  }

  /** `asked` is a settings page, or one add-on's own page as `packs/<add-on>`. */
  function openAskedSettings(asked: string) {
    const [tab, packId] = asked.split('/');
    return openSettingsModal(tab as SettingsTab, packId ?? null);
  }

  async function openSettingsModal(tab: SettingsTab = 'appearance', packId: string | null = null) {
    settingsInitialTab = tab;
    settingsInitialPackId = packId;
    settingsOpen = true;
    overlay = await setSettingsFocusOverride(true);
    if (tab === 'packs') {
      // Local status first, so "stop" shows up even when the catalog request is slow or offline.
      packs = await listPacks().catch(() => packs);
      void handleRefreshPacks();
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
          authSource: 'none',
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

  async function closeSettingsModal() {
    settingsOpen = false;
    overlay = await setSettingsFocusOverride(false);
  }

  // Trigger multi-page search automatically on paged documents when query changes
  $effect(() => {
    const q = searchQuery.trim();
    const tab = activeTab;
    if (!searchOpen || !q || !isPagedTab(tab) || !tab) {
      matchedPages = [];
      matchCursor = 0;
      return;
    }

    const docId = tab.meta.id;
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
    const targetTabId = focusedTabId;
    const activeCtrl = targetTabId ? getTabEditorController(targetTabId) : undefined;
    const activeEditingWithEditor = Boolean(
      targetTabId &&
        getTabEdit(targetTabId).editMode &&
        getTabEdit(targetTabId).hasEditor &&
        activeCtrl,
    );

    if (e.key === 'F11') {
      e.preventDefault();
      void windowToggleFullscreen().then((ws) => {
        if (ws) windowState = ws;
      });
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
    } else if (e.ctrlKey && e.key.toLowerCase() === 'o') {
      e.preventDefault();
      void handlePickFile();
    } else if (e.ctrlKey && e.key === ',') {
      e.preventDefault();
      void openSettingsModal('appearance');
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
      } else if (settingsOpen) {
        e.preventDefault();
        void closeSettingsModal();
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
    void listPacks()
      .then((list) => {
        packs = list;
      })
      .catch(() => undefined);
    void getSettings().then(async (s) => {
      settings = s;
      settingsLoaded = true;
      const lastCheck = Number(localStorage.getItem(LAST_CHECK_KEY));
      if (s.autoCheckUpdates && Math.abs(Date.now() - lastCheck) > ONE_DAY_MS) {
        autoUpdateTimer = setTimeout(async () => {
          await handleCheckForUpdate(true);
          // Without internet the add-ons simply show no update.
          const list = await refreshPackCatalog().catch(() => null);
          if (list) packs = list;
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
              await hydrateTab(chosen);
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
      packs = ev.payload;
    });
    const unlistenPackProgress = listen<PackProgressEvent>('app://pack-progress', (ev) => {
      const evPayload = ev.payload;
      packProgress = {
        ...packProgress,
        [evPayload.packId]: evPayload.phase === 'ready' ? null : evPayload,
      };
      if (evPayload.phase === 'ready' || evPayload.phase === 'error') {
        void listPacks()
          .then((list) => {
            packs = list;
          })
          .catch(() => undefined);
      }
    });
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

  let activeSearchHasMatches = $derived(
    isPagedTab(activeTab) ? matchedPages.length > 0 : viewerMatches.total > 0,
  );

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
      tabs.length > 0 &&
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
    {activeTabId}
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
    {splitEnabled}
    onToggleSplitView={handleToggleSplitView}
    onOpenFile={handlePickFile}
    onTogglePin={async () => {
      overlay = await setAlwaysOnTop(!overlay.alwaysOnTop);
    }}
    onToggleNoActivate={async () => {
      overlay = await setNoActivate(!overlay.noActivate);
    }}
    onToggleGhost={async () => {
      overlay = await setGhostMode(!overlay.ghostMode);
    }}
    onOpacityChange={async (v) => {
      overlay = await setOpacity(v);
    }}
    onToggleLanguage={handleToggleLanguage}
    onOpenSettings={() => void openSettingsModal('appearance')}
    onOpenPacks={() => void openSettingsModal('packs')}
    onOpenUpdates={() => void openSettingsModal('storage')}
    packUpdates={packs.filter((p) => p.updateAvailable).length}
    updateAvailableVersion={updateCheck?.status === 'available' ? updateCheck.latestVersion : null}
    onApplyPreset={handleApplyPreset}
    onMinimize={() => void windowMinimize()}
    onToggleMaximize={async () => {
      const ws = await windowToggleMaximize();
      if (ws) windowState = ws;
    }}
    onToggleFullscreen={async () => {
      const ws = await windowToggleFullscreen();
      if (ws) windowState = ws;
    }}
    onCloseWindow={async () => {
      await flushSessionPersist();
      await windowClose();
    }}
    onMenuOpenChange={(open) => {
      menuOpen = open;
    }}
  />

  {#if settingsLoaded && !settings.wheelOfferSeen && !settings.wheelEnabled && isWindowsWebView()}
    <div
      class="shrink-0 px-3 py-1.5 text-xs flex flex-wrap items-center justify-between gap-2 border-b"
      style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border);"
    >
      <span>{strings.wheelOfferText}</span>
      <div class="flex items-center gap-1.5">
        <button
          type="button"
          class="h-7 px-2.5 font-medium pin-btn-surface"
          onclick={() => void answerWheelOffer(true)}
        >
          {strings.wheelOfferEnable}
        </button>
        <button
          type="button"
          class="h-7 px-2.5 pin-btn-surface"
          onclick={() => void answerWheelOffer(false)}
        >
          {strings.wheelOfferDismiss}
        </button>
      </div>
    </div>
  {/if}

  <!-- Ghost Mode Anti-Lockout Banner -->
  {#if overlay.ghostMode}
    <div
      class="shrink-0 px-3 py-1 text-[11px] font-medium flex items-center justify-between gap-2 border-b"
      style="background-color: var(--pin-amber-soft); border-color: var(--pin-amber-border); color: var(--pin-amber);"
    >
      <span class="truncate">{strings.ghostBanner}</span>
      <button
        type="button"
        onclick={async () => {
          overlay = await setGhostMode(false);
        }}
        class="px-2 py-0.5 rounded font-semibold shrink-0 cursor-pointer"
        style="background-color: var(--pin-amber); color: var(--pin-amber-contrast);"
      >
        {strings.disableGhost}
      </button>
    </div>
  {/if}

  <!-- In-App Auto-Update Banner -->
  {#if updateCheck?.status === 'available' && updateCheck.latestVersion && !updateBannerDismissed}
    {@const dlPct =
      updateProgress && updateProgress.totalBytes && updateProgress.totalBytes > 0
        ? Math.min(100, Math.round((updateProgress.downloadedBytes / updateProgress.totalBytes) * 100))
        : null}
    <div
      class="shrink-0 px-3 py-1.5 text-[11px] font-medium flex flex-wrap items-center justify-between gap-2 border-b"
      style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);"
    >
      <div class="flex items-center gap-2 min-w-0">
        <Icon name="download" size={13} />
        <span class="truncate font-semibold">{strings.updateBannerReady(updateCheck.latestVersion)}</span>
        {#if installingUpdate && dlPct !== null}
          <span class="mono-data text-[10px]">({dlPct}%)</span>
        {/if}
      </div>
      <div class="flex items-center gap-1.5 shrink-0">
        <button
          type="button"
          disabled={installingUpdate}
          onclick={() => void handleInstallUpdate()}
          class="px-2.5 py-0.5 rounded font-semibold cursor-pointer disabled:opacity-50"
          style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
        >
          {installingUpdate
            ? dlPct !== null
              ? strings.updateDownloadingPct(dlPct)
              : strings.installingUpdate
            : strings.updateNow}
        </button>
        {#if !installingUpdate}
          <button
            type="button"
            onclick={() => {
              updateBannerDismissed = true;
            }}
            class="px-2 py-0.5 rounded border cursor-pointer"
            style="background-color: var(--pin-chrome); border-color: var(--pin-border); color: var(--pin-text-muted);"
          >
            {strings.dismiss}
          </button>
        {/if}
      </div>
    </div>
  {/if}

  <!-- Error / Status Toast -->
  {#if statusNotice}
    <div
      class="shrink-0 px-3 py-1.5 border-b text-xs flex items-center justify-between gap-2"
      style={statusNotice.tone === 'info'
        ? 'background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);'
        : 'background-color: var(--pin-danger-soft); border-color: var(--pin-danger); color: var(--pin-danger);'}
    >
      <span class="inline-flex items-center gap-1.5 min-w-0">
        {#if statusNotice.tone === 'info'}
          <Icon name="check" size={13} class="shrink-0" />
        {:else}
          <Icon name="alert" size={13} class="shrink-0" />
        {/if}
        <span class="truncate font-medium">{statusNotice.text}</span>
      </span>
      <button type="button" onclick={clearStatusNotice} class="cursor-pointer shrink-0">
        <Icon name="close" size={13} />
      </button>
    </div>
  {/if}

  <!-- 1-Click Missing / Disabled Pack Prompt Card -->
  {#if missingPackPrompt}
    {@const promptPack = packs.find((p) => p.id === missingPackPrompt?.packId) ?? null}
    {@const promptInfo = strings.packCatalogInfo(missingPackPrompt.packId)}
    {@const promptProg = packProgress[missingPackPrompt.packId] ?? null}
    {@const promptBusy = resolvingPackPrompt || promptPack?.state === 'downloading'}
    {@const promptPct =
      promptProg && promptProg.totalBytes && promptProg.totalBytes > 0
        ? Math.min(100, Math.round((promptProg.downloadedBytes / promptProg.totalBytes) * 100))
        : null}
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
                {missingPackPrompt.mode === 'required'
                  ? strings.packPromptRequiredTitle(promptInfo.title)
                  : strings.packPromptDisabledTitle(promptInfo.title)}
              </span>
              {#if promptPack?.downloadBytes && missingPackPrompt.mode === 'required'}
                <span
                  class="px-1.5 py-0.5 rounded mono-data text-[10px] border"
                  style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text-muted);"
                >
                  {formatCompactMb(promptPack.downloadBytes)}
                </span>
              {/if}
            </div>
            <p class="text-[11px] leading-snug" style="color: var(--pin-text-muted);">
              {missingPackPrompt.mode === 'required'
                ? strings.packPromptRequiredDesc
                : strings.packPromptDisabledDesc}
            </p>
          </div>
        </div>

        <div class="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            disabled={promptBusy}
            onclick={() => void handleResolveMissingPackPrompt()}
            class="h-7 px-3 rounded-md inline-flex items-center gap-1.5 font-semibold cursor-pointer disabled:opacity-50"
            style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
          >
            <Icon name={missingPackPrompt.mode === 'required' ? 'download' : 'check'} size={12} />
            <span>
              {promptBusy
                ? strings.packPromptInstallingBtn
                : missingPackPrompt.mode === 'required'
                  ? strings.packPromptInstallBtn
                  : strings.packPromptEnableBtn}
            </span>
          </button>
          {#if missingPackPrompt.mode === 'disabled'}
            <button
              type="button"
              onclick={() => void openSettingsModal('packs')}
              class="h-7 px-2.5 rounded-md border text-[11px] font-medium cursor-pointer hover:bg-[var(--pin-hover)]"
              style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
            >
              {strings.packPromptManageBtn}
            </button>
          {/if}
          {#if !promptBusy}
            <button
              type="button"
              onclick={() => {
                missingPackPrompt = null;
              }}
              aria-label={strings.close}
              class="w-7 h-7 pin-btn-ghost shrink-0"
            >
              <Icon name="close" size={13} />
            </button>
          {/if}
        </div>
      </div>

      {#if promptBusy || (promptProg && promptProg.phase !== 'ready' && promptProg.phase !== 'error')}
        <div class="space-y-1">
          <div class="flex items-center justify-between text-[10.5px]" style="color: var(--pin-accent-text);">
            <span>
              {#if promptProg}
                {strings.packProgressStatus(
                  promptProg.phase,
                  formatCompactMb(promptProg.downloadedBytes),
                  promptProg.totalBytes ? formatCompactMb(promptProg.totalBytes) : null,
                )}
              {:else}
                {strings.packProgressPhaseLabel('downloading')}
              {/if}
            </span>
            {#if promptPct !== null}
              <span class="mono-data font-semibold">{promptPct}%</span>
            {/if}
          </div>
          <div class="w-full h-1.5 rounded-full overflow-hidden" style="background-color: var(--pin-canvas);">
            <div
              class="h-full transition-all"
              style={`width: ${promptPct ?? 35}%; background-color: var(--pin-accent);`}
            ></div>
          </div>
        </div>
      {/if}

      {#if missingPackPrompt.errorMessage}
        <div class="text-[11px] font-medium" style="color: var(--pin-danger);">
          {missingPackPrompt.errorMessage}
        </div>
      {/if}
    </div>
  {/if}

  <!-- Floating Find Pill (Never shifts document content) -->
  {#if searchOpen}
    <div
      class={`fixed ${isChromeShown ? 'top-[84px]' : 'top-2.5'} end-3 z-30 w-[min(360px,calc(100vw-24px))] rounded-xl px-2.5 py-1.5 flex items-center gap-1.5 text-xs pin-popover`}
      role="search"
      aria-label={strings.search}
    >
      <Icon name="search" size={13} class="shrink-0 opacity-70" />
      <input
        bind:this={searchInputRef}
        bind:value={searchQuery}
        onfocus={() => {
          void setSearchFocusOverride(true);
        }}
        onblur={() => {
          void setSearchFocusOverride(false);
        }}
        onkeydown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault();
            stepSearchMatch(e.shiftKey ? -1 : 1);
          } else if (e.key === 'Escape') {
            e.preventDefault();
            void closeSearchBox();
          }
        }}
        placeholder={strings.searchPlaceholder}
        aria-label={strings.searchPlaceholder}
        class="flex-1 min-w-0 bg-transparent text-xs focus:outline-none"
        style="color: var(--pin-text);"
      />

      {#if searchQuery.trim().length > 0}
        <span class="mono-data text-[10.5px] shrink-0" style="color: var(--pin-text-subtle);">
          {#if isPagedTab(activeTab)}
            {#if searchLoading}
              {strings.searchSearching}
            {:else if matchedPages.length > 0}
              {strings.searchMatchOf(matchCursor + 1, matchedPages.length)}
            {:else}
              {strings.searchNoResults}
            {/if}
          {:else if viewerMatches.total > 0}
            {strings.searchMatchOf(viewerMatches.current, viewerMatches.total)}
          {:else}
            {strings.searchNoResults}
          {/if}
        </span>
      {/if}

      <button
        type="button"
        disabled={!activeSearchHasMatches}
        onclick={() => stepSearchMatch(-1)}
        aria-label={strings.searchPrevMatch}
        title={strings.searchPrevMatch}
        class="w-6 h-6 pin-btn-ghost shrink-0"
      >
        <Icon name="chevronUp" size={13} />
      </button>
      <button
        type="button"
        disabled={!activeSearchHasMatches}
        onclick={() => stepSearchMatch(1)}
        aria-label={strings.searchNextMatch}
        title={strings.searchNextMatch}
        class="w-6 h-6 pin-btn-ghost shrink-0"
      >
        <Icon name="chevronDown" size={13} />
      </button>
      <button
        type="button"
        onclick={closeSearchBox}
        aria-label={strings.close}
        title={`${strings.close} (Esc)`}
        class="w-6 h-6 pin-btn-ghost shrink-0"
      >
        <Icon name="close" size={13} />
      </button>
    </div>
  {/if}

  {#snippet renderDocumentPane(paneTab: OpenTab | null, paneKind: 'primary' | 'secondary')}
    {#if !paneTab}
      {#if paneKind === 'secondary'}
        <div class="h-full w-full flex items-center justify-center p-4 overflow-y-auto" style="background-color: var(--pin-canvas);">
          <div class="max-w-[360px] w-full flex flex-col items-center text-center gap-3">
            <div
              class="w-10 h-10 rounded-xl border flex items-center justify-center"
              style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);"
            >
              <Icon name="splitPane" size={18} />
            </div>
            <div class="space-y-1">
              <div class="text-sm font-semibold">{strings.splitEmptyTitle}</div>
              <p class="text-[11px] leading-relaxed" style="color: var(--pin-text-muted);">
                {strings.splitEmptySubtitle}
              </p>
            </div>
            <button
              type="button"
              onclick={() => {
                activePane = 'secondary';
                void handlePickFile();
              }}
              class="h-8 px-4 rounded-lg text-xs font-semibold inline-flex items-center gap-1.5 cursor-pointer"
              style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
            >
              <Icon name="plus" size={13} />
              <span>{strings.openFile}</span>
            </button>
            {#if recentFiles.length > 0}
              <div class="w-full text-start pt-1">
                <div class="text-[10.5px] font-semibold uppercase tracking-wider px-1 mb-1" style="color: var(--pin-text-subtle);">
                  {strings.recentFiles}
                </div>
                <div class="pin-card-group">
                  {#each recentFiles as recent}
                    <button
                      type="button"
                      onclick={() => {
                        activePane = 'secondary';
                        void handleOpenPath(recent.path);
                      }}
                      title={recent.path}
                      class="w-full px-2.5 py-1.5 flex items-center justify-between gap-2 text-start text-xs cursor-pointer hover:bg-[var(--pin-hover)]"
                    >
                      <span class="truncate font-medium" style="color: var(--pin-text);">{recent.title}</span>
                      <span class="mono-data text-[9.5px] uppercase shrink-0" style="color: var(--pin-text-subtle);">
                        {recent.format}
                      </span>
                    </button>
                  {/each}
                </div>
              </div>
            {/if}
          </div>
        </div>
      {/if}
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
  {#if pdfDiffEnabled && canCompareSplitPdfs && activeTab && secondaryTab && PdfVisualDiffBarComp}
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
  <section class="flex-1 min-h-0 overflow-hidden relative">
    {#if !activeTab && !splitEnabled}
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
              onclick={handlePickFile}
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
                  onclick={clearRecentFiles}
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
                    onclick={() => void handleOpenPath(recent.path)}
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
    {:else if splitEnabled}
      <div bind:this={splitContainerRef} class="h-full w-full flex overflow-hidden">
        <!-- Pane 1 (Primary) -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          onpointerdown={() => {
            activePane = 'primary';
          }}
          class="h-full min-w-0 flex flex-col overflow-hidden"
          style={`width: ${(splitRatio * 100).toFixed(2)}%; ${
            activePane === 'primary' ? 'box-shadow: inset 0 2px 0 var(--pin-accent);' : ''
          }`}
        >
          <div
            class="h-[26px] shrink-0 px-2 border-b flex items-center justify-between gap-2 text-[10.5px] select-none"
            style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle); color: var(--pin-text-muted);"
          >
            <div class="flex items-center gap-1.5 min-w-0">
              <span
                class="px-1.5 py-0.5 rounded font-semibold shrink-0"
                style={activePane === 'primary'
                  ? 'background-color: var(--pin-accent-soft); color: var(--pin-accent-text);'
                  : 'background-color: var(--pin-surface); color: var(--pin-text-subtle);'}
              >
                {strings.paneOneLabel}
              </span>
              <select
                aria-label={strings.paneOneLabel}
                value={activeTabId ?? ''}
                onchange={(e) => void handleAssignTabToPane('primary', (e.currentTarget as HTMLSelectElement).value)}
                class="min-w-0 max-w-[200px] truncate bg-transparent text-[11px] font-medium outline-none cursor-pointer"
                style="color: var(--pin-text);"
              >
                {#if !activeTabId}
                  <option value="">{strings.splitSelectTabPlaceholder}</option>
                {/if}
                {#each tabs as t (t.meta.id)}
                  <option value={t.meta.id} style="background-color: var(--pin-chrome); color: var(--pin-text);">
                    {t.meta.title}
                  </option>
                {/each}
              </select>
            </div>
          </div>
          <div class="flex-1 min-h-0 overflow-hidden">
            {@render renderDocumentPane(activeTab, 'primary')}
          </div>
        </div>

        <!-- Draggable Resize Splitter (6px hit zone, double-click resets 50/50, RTL-aware) -->
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div
          role="separator"
          aria-orientation="vertical"
          aria-valuenow={Math.round(splitRatio * 100)}
          aria-valuemin={25}
          aria-valuemax={75}
          tabindex="0"
          data-split-divider
          onpointerdown={handleSplitPointerDown}
          onpointermove={handleSplitPointerMove}
          onpointerup={handleSplitPointerUp}
          onpointercancel={handleSplitPointerUp}
          ondblclick={() => {
            splitRatio = 0.5;
            persistSplitRatio(0.5);
          }}
          class="w-[6px] shrink-0 h-full cursor-col-resize flex items-center justify-center transition-colors hover:bg-[var(--pin-accent-soft)]"
          style="background-color: var(--pin-border-subtle);"
        >
          <span
            class="w-[2px] h-8 rounded-full"
            style={isDraggingSplit ? 'background-color: var(--pin-accent);' : 'background-color: var(--pin-border-strong);'}
          ></span>
        </div>

        <!-- Pane 2 (Secondary) -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          onpointerdown={() => {
            activePane = 'secondary';
          }}
          class="flex-1 h-full min-w-0 flex flex-col overflow-hidden"
          style={activePane === 'secondary' ? 'box-shadow: inset 0 2px 0 var(--pin-accent);' : ''}
        >
          <div
            class="h-[26px] shrink-0 px-2 border-b flex items-center justify-between gap-2 text-[10.5px] select-none"
            style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle); color: var(--pin-text-muted);"
          >
            <div class="flex items-center gap-1.5 min-w-0">
              <span
                class="px-1.5 py-0.5 rounded font-semibold shrink-0"
                style={activePane === 'secondary'
                  ? 'background-color: var(--pin-accent-soft); color: var(--pin-accent-text);'
                  : 'background-color: var(--pin-surface); color: var(--pin-text-subtle);'}
              >
                {strings.paneTwoLabel}
              </span>
              <select
                aria-label={strings.paneTwoLabel}
                value={secondaryTabId ?? ''}
                onchange={(e) => void handleAssignTabToPane('secondary', (e.currentTarget as HTMLSelectElement).value)}
                class="min-w-0 max-w-[200px] truncate bg-transparent text-[11px] font-medium outline-none cursor-pointer"
                style="color: var(--pin-text);"
              >
                <option value="" style="background-color: var(--pin-chrome); color: var(--pin-text-subtle);">
                  {strings.splitSelectTabPlaceholder}
                </option>
                {#each tabs as t (t.meta.id)}
                  <option value={t.meta.id} style="background-color: var(--pin-chrome); color: var(--pin-text);">
                    {t.meta.title}
                  </option>
                {/each}
              </select>
            </div>

            <div class="flex items-center gap-0.5 shrink-0">
              {#if canCompareSplitPdfs}
                <button
                  type="button"
                  onclick={() => {
                    pdfDiffEnabled = !pdfDiffEnabled;
                    if (!pdfDiffEnabled) {
                      pdfDiffOverlay = null;
                    } else if (
                      activeTab &&
                      secondaryTab &&
                      secondaryTab.currentPage !== activeTab.currentPage
                    ) {
                      jumpSeq += 1;
                      secondaryJumpTarget = { page: activeTab.currentPage, seq: jumpSeq };
                    }
                  }}
                  title={strings.pdfDiffToggleBtn}
                  class="h-5 px-1.5 rounded text-[10px] font-semibold inline-flex items-center gap-1 cursor-pointer transition-colors"
                  style={pdfDiffEnabled
                    ? 'background-color: var(--pin-accent); color: var(--pin-accent-contrast);'
                    : 'background-color: var(--pin-surface); color: var(--pin-text-muted); border: 1px solid var(--pin-border);'}
                >
                  <Icon name="diff" size={11} />
                  <span>{strings.pdfDiffToggleBtn}</span>
                </button>
              {/if}
              <button
                type="button"
                disabled={!secondaryTabId}
                onclick={handleSwapPanes}
                title={strings.swapPanes}
                aria-label={strings.swapPanes}
                class="w-5 h-5 pin-btn-ghost disabled:opacity-40"
              >
                <Icon name="swap" size={11} />
              </button>
              <button
                type="button"
                onclick={handleCloseSplitView}
                title={strings.closeSplitView}
                aria-label={strings.closeSplitView}
                class="w-5 h-5 pin-btn-ghost"
              >
                <Icon name="close" size={11} />
              </button>
            </div>
          </div>
          <div class="flex-1 min-h-0 overflow-hidden">
            {@render renderDocumentPane(secondaryTab, 'secondary')}
          </div>
        </div>
      </div>
    {:else}
      {@render renderDocumentPane(activeTab, 'primary')}
    {/if}
  </section>

  <!-- Unified 24px Bottom Status Bar -->
  <StatusBar
    activeTab={statusTab}
    {overlay}
    {windowState}
    visible={!windowState.isFullscreen && isChromeShown}
    {isRtl}
    {strings}
    editMode={activeTabEdit.editMode}
    editDirty={activeTabEdit.isDirty}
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
    onApplyPreset={handleApplyPreset}
    onToggleLanguage={handleToggleLanguage}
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

  {#if SettingsModalComp}
    <SettingsModalComp
      open={settingsOpen}
      initialTab={settingsInitialTab}
      initialPackId={settingsInitialPackId}
      {settings}
      {appVersion}
      {updateCheck}
      {checkingUpdate}
      {installingUpdate}
      {updateProgress}
      {packs}
      {packProgress}
      {refreshingPacks}
      {strings}
      {isRtl}
      onClose={closeSettingsModal}
      onUpdateSettings={async (next: PinPaneSettings) => {
        const wasRestoring = settings.restoreLastSession;
        const saved = await updateSettings(next);
        settings = saved;
        if (wasRestoring && !saved.restoreLastSession) {
          await clearSavedSession().catch(() => undefined);
        }
      }}
      onResetSettings={async () => {
        const saved = await resetSettings();
        settings = saved;
      }}
      onClearOfficeCache={clearOfficeCache}
      onClearSavedSession={clearSavedSession}
      onToggleAlwaysOnTopLive={async (enabled: boolean) => {
        overlay = await setAlwaysOnTop(enabled);
      }}
      onToggleNoActivateLive={async (enabled: boolean) => {
        overlay = await setNoActivate(enabled);
      }}
      onCheckForUpdate={() => handleCheckForUpdate(false)}
      onInstallUpdate={handleInstallUpdate}
      onRefreshPacks={handleRefreshPacks}
      onInstallPack={handleInstallPack}
      onUninstallPack={handleUninstallPack}
      onSetPackEnabled={handleSetPackEnabled}
      onStopPackRuntime={handleStopPackRuntime}
      onOpenPackSample={async (path: string) => {
        await closeSettingsModal();
        await handleOpenPath(path);
      }}
    />
  {/if}

  {#if pdfPasswordPrompt}
    <div
      class="fixed inset-0 z-50 flex items-center justify-center p-4"
      style="background-color: var(--pin-scrim);"
      role="dialog"
      aria-modal="true"
      aria-label={strings.pdfPasswordPromptTitle}
    >
      <form
        onsubmit={(e) => void handleSubmitPdfPassword(e)}
        class="w-full max-w-[360px] rounded-xl border p-4 space-y-3 pin-popover"
        style="background-color: var(--pin-chrome); border-color: var(--pin-border); color: var(--pin-text);"
      >
        <div class="flex items-center justify-between gap-2">
          <div class="flex items-center gap-2 min-w-0">
            <span style="color: var(--pin-accent-text);">
              <Icon name="lock" size={16} />
            </span>
            <h2 class="text-xs font-bold truncate">{strings.pdfPasswordPromptTitle}</h2>
          </div>
          <button
            type="button"
            onclick={() => {
              pdfPasswordPrompt = null;
            }}
            aria-label={strings.close}
            class="w-6 h-6 pin-btn-ghost shrink-0"
          >
            <Icon name="close" size={13} />
          </button>
        </div>

        <p class="text-[11px] leading-relaxed" style="color: var(--pin-text-muted);">
          {strings.pdfPasswordPromptDesc(pdfPasswordPrompt.title)}
        </p>

        <!-- svelte-ignore a11y_autofocus -->
        <input
          type="password"
          autofocus
          value={pdfPasswordPrompt.password}
          oninput={(e) => {
            if (pdfPasswordPrompt) {
              pdfPasswordPrompt = {
                ...pdfPasswordPrompt,
                password: (e.currentTarget as HTMLInputElement).value,
                error: null,
              };
            }
          }}
          placeholder={strings.pdfPasswordPromptPlaceholder}
          class="w-full h-8 px-2.5 rounded-lg border text-xs outline-none"
          style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
        />

        {#if pdfPasswordPrompt.error}
          <div class="text-[11px] font-medium" style="color: var(--pin-danger);">
            {pdfPasswordPrompt.error}
          </div>
        {/if}

        <div class="flex items-center justify-end gap-2 pt-1">
          <button
            type="button"
            onclick={() => {
              pdfPasswordPrompt = null;
            }}
            class="h-7 px-3 rounded-md border text-[11px] font-medium cursor-pointer"
            style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text-muted);"
          >
            {strings.close}
          </button>
          <button
            type="submit"
            disabled={pdfPasswordPrompt.submitting}
            class="h-7 px-3 rounded-md text-[11px] font-semibold inline-flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
            style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
          >
            <Icon name="unlock" size={12} />
            <span>{strings.pdfPasswordPromptSubmit}</span>
          </button>
        </div>
      </form>
    </div>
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
