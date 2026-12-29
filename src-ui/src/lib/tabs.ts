import type {
  DocumentMeta,
  OpenTab,
  PinPaneSettings,
  SavedSessionState,
  SavedSessionTab,
  SavedTabViewState,
} from './types';

export function isPagedTab(tab: OpenTab | null): boolean {
  if (!tab) return false;
  return tab.meta.format === 'pdf' || tab.meta.format === 'docx' || tab.meta.format === 'pptx';
}

export function isSheetTab(tab: OpenTab | null): boolean {
  if (!tab) return false;
  return (
    tab.meta.format === 'xlsx' ||
    tab.meta.format === 'xls' ||
    tab.meta.format === 'ods' ||
    tab.meta.format === 'csv'
  );
}

const widthAt = (zoomPercent: number) => Math.round(840 * (zoomPercent / 100));

/** A file that was just opened, shown the way the settings ask for. */
export function newTab(meta: DocumentMeta, settings: PinPaneSettings, currentPage = 0): OpenTab {
  return {
    meta,
    currentPage,
    zoomWidthPx: widthAt(settings.pdfDefaultZoomPercent),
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
}

/** Where the reader was in a file of the last session. */
export function savedView({ pdfViewMode, ...view }: SavedTabViewState) {
  return { ...view, viewMode: pdfViewMode, zoomWidthPx: widthAt(view.zoomPercent) };
}

/** A file of the last session. It is not read before it is asked for. */
export function waitingTab(saved: SavedSessionTab, index: number, settings: PinPaneSettings): OpenTab {
  const { path, title, format, viewState } = saved;
  const meta: DocumentMeta = {
    id: `lazy-${index}-${title}`,
    path,
    title,
    format,
    pageCount: 1,
    sheetNames: viewState.activeSheet ? [viewState.activeSheet] : [],
    isRtlHint: false,
    fileSizeBytes: 0,
    pageDimensions: [],
  };
  return {
    ...newTab(meta, settings),
    ...savedView(viewState),
    hydrated: false,
    savedViewState: viewState,
  };
}

export function sessionOf(tabs: OpenTab[], active: OpenTab | null): SavedSessionState {
  return {
    activePath: active?.meta.path ?? null,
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
