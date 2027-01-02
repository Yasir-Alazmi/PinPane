<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { exportSheetMarkdown, readSheetWindow } from '../ipc';
  import type { UiStrings } from '../i18n';
  import type { TabEditEntry } from '../stores/editState.svelte';
  import type { OpenTab, SheetTelemetry, SheetWindow } from '../types';
  import EditContextBar from './EditContextBar.svelte';
  import EditModeToggle from './EditModeToggle.svelte';
  import Icon from './Icon.svelte';

  interface CellCoord {
    row: number; // 0-based absolute row index
    col: number; // 0-based column index
  }

  interface Props {
    tab: OpenTab;
    searchQuery: string;
    searchStepRequest?: { seq: number; delta: number } | null;
    autoRtl: boolean;
    defaultDenseRows: boolean;
    strings: UiStrings;
    isRtl: boolean;
    editState?: TabEditEntry;
    editBusy?: boolean;
    onSheetChange: (sheetName: string) => void;
    onOpenSearch?: () => void;
    onTelemetryChange?: (telemetry: SheetTelemetry) => void;
    onSearchMatchesChange?: (info: { total: number; current: number }) => void;
    onScrollChange?: (scrollTop: number) => void;
    onEnterEdit?: () => void;
    onRequestExitEdit?: () => void;
    onDiscardAndExitEdit?: () => void;
    onKeepEditing?: () => void;
  }

  let {
    tab,
    searchQuery,
    searchStepRequest = null,
    autoRtl,
    defaultDenseRows,
    strings,
    isRtl,
    editState,
    editBusy = false,
    onSheetChange,
    onOpenSearch,
    onTelemetryChange,
    onSearchMatchesChange,
    onScrollChange,
    onEnterEdit,
    onRequestExitEdit,
    onDiscardAndExitEdit,
    onKeepEditing,
  }: Props = $props();

  const WINDOW_SIZE = 120;
  const COL_WIDTH = 142;
  // Up to this many columns all are drawn; a wider sheet draws only the ones in view.
  const ALL_COLS = 60;
  const COL_STEP = 10;

  let scrollerRef = $state<HTMLDivElement | null>(null);
  let denseRows = $state(false);
  let freezeTopRow = $state(true);
  let manualRtlOverride = $state<boolean | null>(null);
  let scrollTop = $state(0);
  let scrollStart = $state(0);
  let scrollerWidth = $state(0);
  let windowData = $state<SheetWindow | null>(null);
  let loadError = $state<string | null>(null);
  let frozenRow1 = $state<string[] | null>(null);
  // What the cells look like; `rows` and `frozenRow1` stay plain for sums, copying and the inspector.
  let frozenShown1 = $state<string[]>([]);
  let shownRows = $derived(windowData ? shownCells(windowData) : []);

  let selectionAnchor = $state<CellCoord | null>(null);
  let selectionFocus = $state<CellCoord | null>(null);
  let isDraggingSelection = $state(false);
  let copyNotice = $state<string | null>(null);

  let matchCursor = $state(0);
  let lastSearchStepSeq = -1;

  $effect(() => {
    denseRows = defaultDenseRows;
  });

  let prevEditMode = false;

  $effect(() => {
    const active = Boolean(editState?.editMode);
    if (active === prevEditMode) return;
    const delta = active ? -34 : 34;
    prevEditMode = active;
    void tick().then(() => {
      if (scrollerRef && scrollerRef.scrollTop > 0) {
        scrollerRef.scrollTop = Math.max(0, scrollerRef.scrollTop + delta);
      }
    });
  });

  let currentDocId = $derived(tab.meta.id);
  let currentSheet = $derived(tab.activeSheet || '');
  let metaRtlHint = $derived(Boolean(tab.meta.isRtlHint));
  let lastDocId = '';
  let lastSheet = '';
  let pendingRestoreScroll: number | null = null;

  $effect(() => {
    const docId = currentDocId;
    const sheet = currentSheet;
    if (docId === lastDocId && sheet === lastSheet) return;

    const docChanged = docId !== lastDocId;
    lastDocId = docId;
    lastSheet = sheet;

    manualRtlOverride = null;
    selectionAnchor = null;
    selectionFocus = null;
    frozenRow1 = null;
    windowData = null;
    loadError = null;

    // Only restore saved tab scroll on initial/tab switch; sheet changes reset to top.
    const savedScroll = docChanged ? untrack(() => tab.scrollTop ?? 0) : 0;
    scrollTop = savedScroll;
    scrollStart = 0;
    if (scrollerRef) scrollerRef.scrollLeft = 0;
    pendingRestoreScroll = savedScroll;
    if (scrollerRef && savedScroll === 0) {
      scrollerRef.scrollTop = 0;
    }
  });

  let rowHeight = $derived(denseRows ? 24 : 30);
  let startRow = $derived(Math.max(0, Math.floor(scrollTop / rowHeight) - 15));
  let gridRtl = $derived(
    manualRtlOverride !== null
      ? manualRtlOverride
      : autoRtl
        ? Boolean(windowData?.isRtlHint || metaRtlHint)
        : isRtl,
  );

  // Fetch active virtual window
  $effect(() => {
    const docId = currentDocId;
    const sheet = currentSheet || null;
    const start = startRow;

    let cancelled = false;
    void readSheetWindow(docId, sheet, start, WINDOW_SIZE)
      .then((res) => {
        if (cancelled) return;
        windowData = res;
        loadError = null;
        if (res.startRow === 0 && res.rows.length > 0) {
          frozenRow1 = res.rows[0];
          frozenShown1 = shownCells(res)[0];
        }
        if (pendingRestoreScroll !== null) {
          const restoreTo = pendingRestoreScroll;
          pendingRestoreScroll = null;
          void tick().then(() => {
            if (cancelled || !scrollerRef) return;
            scrollerRef.scrollTop = restoreTo;
            scrollTop = scrollerRef.scrollTop;
          });
        }
      })
      .catch((err) => {
        if (cancelled) return;
        pendingRestoreScroll = null;
        loadError = String(err).includes('SHEET_TOO_LARGE:') ? strings.sheetTooLarge : strings.quickErrorGeneric;
      });
    return () => {
      cancelled = true;
    };
  });

  // Ensure row 1 is cached for Freeze Top Row even when user scrolls deep
  $effect(() => {
    const docId = currentDocId;
    const sheet = currentSheet || null;
    if (!freezeTopRow || frozenRow1 !== null) return;

    let cancelled = false;
    void readSheetWindow(docId, sheet, 0, 1).then((res) => {
      if (cancelled) return;
      if (res.rows.length > 0) {
        frozenRow1 = res.rows[0];
        frozenShown1 = shownCells(res)[0];
      }
    });
    return () => {
      cancelled = true;
    };
  });

  function shownCells(res: SheetWindow): string[][] {
    const rows = res.rows.slice();
    for (const [row, col, text] of res.formatted) {
      if (rows[row] === res.rows[row]) rows[row] = rows[row].slice();
      rows[row][col] = text;
    }
    return rows;
  }

  function isSearchMatch(q: string, plain: string, shown: string): boolean {
    return q.length > 0 && (plain.toLowerCase().includes(q) || shown.toLowerCase().includes(q));
  }

  function colIndexToLetters(index: number): string {
    let n = index;
    let out = '';
    while (n >= 0) {
      out = String.fromCharCode((n % 26) + 65) + out;
      n = Math.floor(n / 26) - 1;
    }
    return out;
  }

  function formatCellAddr(coord: CellCoord): string {
    return `${colIndexToLetters(coord.col)}${coord.row + 1}`;
  }

  let totalCols = $derived.by(() => {
    const maxRowLen = windowData?.rows.reduce((m, r) => Math.max(m, r.length), 0) ?? 0;
    return Math.max(1, windowData?.totalCols ?? 0, maxRowLen, frozenRow1?.length ?? 0);
  });

  // Moves in steps, so scrolling sideways does not redraw on every pixel.
  let firstCol = $derived(
    totalCols <= ALL_COLS
      ? 0
      : Math.min(totalCols - 1, Math.max(0, Math.floor(scrollStart / COL_WIDTH / COL_STEP) - 1) * COL_STEP),
  );
  let endCol = $derived(
    totalCols <= ALL_COLS
      ? totalCols
      : Math.min(totalCols, firstCol + (Math.ceil(scrollerWidth / COL_WIDTH / COL_STEP) + 3) * COL_STEP),
  );
  let colIndices = $derived(Array.from({ length: endCol - firstCol }, (_, i) => firstCol + i));
  let colsBefore = $derived(firstCol > 0);
  let colsAfter = $derived(endCol < totalCols);
  let drawnCols = $derived(1 + colIndices.length + Number(colsBefore) + Number(colsAfter));

  let selectionBounds = $derived.by(() => {
    if (!selectionAnchor) return null;
    const focus = selectionFocus ?? selectionAnchor;
    return {
      minR: Math.min(selectionAnchor.row, focus.row),
      maxR: Math.max(selectionAnchor.row, focus.row),
      minC: Math.min(selectionAnchor.col, focus.col),
      maxC: Math.max(selectionAnchor.col, focus.col),
    };
  });

  function getCellValue(row0: number, col0: number): string {
    if (row0 === 0 && frozenRow1) {
      return frozenRow1[col0] ?? '';
    }
    if (!windowData) return '';
    const offset = row0 - windowData.startRow;
    if (offset >= 0 && offset < windowData.rows.length) {
      return windowData.rows[offset]?.[col0] ?? '';
    }
    return '';
  }

  let activeSelectionRef = $derived.by(() => {
    if (!selectionBounds) return '';
    const { minR, maxR, minC, maxC } = selectionBounds;
    if (minR === maxR && minC === maxC) {
      return formatCellAddr({ row: minR, col: minC });
    }
    return `${formatCellAddr({ row: minR, col: minC })}:${formatCellAddr({ row: maxR, col: maxC })}`;
  });

  let focusedCellText = $derived.by(() => {
    const c = selectionFocus ?? selectionAnchor;
    if (!c) return '';
    return getCellValue(c.row, c.col);
  });

  let rangeStats = $derived.by(() => {
    if (!selectionBounds) return null;
    const { minR, maxR, minC, maxC } = selectionBounds;
    const cellCount = (maxR - minR + 1) * (maxC - minC + 1);
    if (cellCount <= 1) return null;

    let numCount = 0;
    let sum = 0;
    for (let r = minR; r <= maxR; r++) {
      for (let c = minC; c <= maxC; c++) {
        const raw = getCellValue(r, c).trim().replaceAll(',', '');
        if (!raw) continue;
        const val = Number(raw);
        if (Number.isFinite(val)) {
          numCount += 1;
          sum += val;
        }
      }
    }
    if (numCount === 0) return null;
    const avg = sum / numCount;
    const fmt = (v: number) =>
      Number.isInteger(v) ? v.toLocaleString('en-US') : Number(v.toFixed(2)).toLocaleString('en-US');
    return strings.rangeStats(numCount, fmt(sum), fmt(avg));
  });

  // Search matches across loaded window (+ frozen row 1)
  let windowMatches = $derived.by(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q || !windowData) return [] as CellCoord[];
    const list: CellCoord[] = [];
    if (freezeTopRow && frozenRow1 && windowData.startRow > 0) {
      for (let c = 0; c < frozenRow1.length; c++) {
        if (isSearchMatch(q, frozenRow1[c] ?? '', frozenShown1[c] ?? '')) {
          list.push({ row: 0, col: c });
        }
      }
    }
    for (let rOff = 0; rOff < windowData.rows.length; rOff++) {
      const absR = windowData.startRow + rOff;
      if (freezeTopRow && absR === 0 && windowData.startRow > 0) continue;
      const row = windowData.rows[rOff] ?? [];
      for (let c = 0; c < row.length; c++) {
        if (isSearchMatch(q, row[c] ?? '', shownRows[rOff]?.[c] ?? '')) {
          list.push({ row: absR, col: c });
        }
      }
    }
    return list;
  });

  $effect(() => {
    if (windowMatches.length === 0) {
      matchCursor = 0;
      onSearchMatchesChange?.({ total: 0, current: 0 });
    } else {
      const clamped = Math.min(matchCursor, windowMatches.length - 1);
      if (clamped !== matchCursor) matchCursor = clamped;
      onSearchMatchesChange?.({ total: windowMatches.length, current: clamped + 1 });
    }
  });

  $effect(() => {
    if (!searchStepRequest || searchStepRequest.seq === lastSearchStepSeq) return;
    lastSearchStepSeq = searchStepRequest.seq;
    if (windowMatches.length === 0) return;
    const next = (matchCursor + searchStepRequest.delta + windowMatches.length) % windowMatches.length;
    matchCursor = next;
    const target = windowMatches[next];
    selectionAnchor = target;
    selectionFocus = target;
    if (scrollerRef && (target.col < untrack(() => firstCol) || target.col >= untrack(() => endCol))) {
      scrollStart = target.col * COL_WIDTH;
      scrollerRef.scrollLeft = untrack(() => gridRtl) ? -scrollStart : scrollStart;
    }
    void tick().then(() => {
      scrollerRef
        ?.querySelector<HTMLElement>(`[data-cell="${target.row}:${target.col}"]`)
        ?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    });
  });

  $effect(() => {
    if (!windowData) return;
    onTelemetryChange?.({
      sheetName: windowData.sheetName || currentSheet,
      totalRows: windowData.totalRows,
      totalCols: windowData.totalCols,
      isRtl: gridRtl,
      selectionSummary: rangeStats,
    });
  });

  function onScroll(e: Event) {
    const target = e.currentTarget as HTMLDivElement;
    scrollTop = target.scrollTop;
  }

  function showCopied(msg: string) {
    copyNotice = msg;
    setTimeout(() => {
      if (copyNotice === msg) copyNotice = null;
    }, 1800);
  }

  async function copyVisibleAsMarkdown() {
    if (!windowData) return;
    const md = await exportSheetMarkdown(
      tab.meta.id,
      tab.activeSheet || null,
      windowData.startRow,
      Math.min(50, windowData.rows.length),
    );
    await navigator.clipboard.writeText(md);
    showCopied(strings.copiedMarkdown);
  }

  async function copyVisibleAsCsv() {
    if (!windowData) return;
    const csv = windowData.rows
      .slice(0, 50)
      .map((r) =>
        r
          .map((cell) => {
            const escaped = cell.replaceAll('"', '""');
            return /[",\n\r]/.test(escaped) ? `"${escaped}"` : escaped;
          })
          .join(','),
      )
      .join('\n');
    await navigator.clipboard.writeText(csv);
    showCopied(strings.copiedCsv);
  }

  async function copySelectedToClipboard() {
    if (!selectionBounds) return;
    const { minR, maxR, minC, maxC } = selectionBounds;
    if (minR === maxR && minC === maxC) {
      const val = getCellValue(minR, minC);
      await navigator.clipboard.writeText(val).catch(() => undefined);
      showCopied(strings.copiedCell);
      return;
    }
    const lines: string[] = [];
    for (let r = minR; r <= maxR; r++) {
      const cols: string[] = [];
      for (let c = minC; c <= maxC; c++) {
        cols.push(getCellValue(r, c));
      }
      lines.push(cols.join('\t'));
    }
    await navigator.clipboard.writeText(lines.join('\n')).catch(() => undefined);
    showCopied(strings.copiedSelection);
  }

  function handleCellPointerDown(e: PointerEvent, row0: number, col0: number) {
    if (e.button !== 0) return;
    if (e.shiftKey && selectionAnchor) {
      e.preventDefault();
      selectionFocus = { row: row0, col: col0 };
      return;
    }
    selectionAnchor = { row: row0, col: col0 };
    selectionFocus = { row: row0, col: col0 };
    isDraggingSelection = true;
  }

  function handleCellPointerEnter(row0: number, col0: number) {
    if (!isDraggingSelection) return;
    selectionFocus = { row: row0, col: col0 };
  }

  function handleWindowPointerUp() {
    isDraggingSelection = false;
  }

  function handleGridKeyDown(e: KeyboardEvent) {
    if (e.ctrlKey && e.key.toLowerCase() === 'c' && selectionBounds) {
      const browserSel = typeof window !== 'undefined' ? window.getSelection()?.toString() : '';
      if (browserSel && browserSel.length > 0) return;
      e.preventDefault();
      void copySelectedToClipboard();
    }
  }

  function isCellSelected(row0: number, col0: number): boolean {
    if (!selectionBounds) return false;
    return (
      row0 >= selectionBounds.minR &&
      row0 <= selectionBounds.maxR &&
      col0 >= selectionBounds.minC &&
      col0 <= selectionBounds.maxC
    );
  }

  function isCellFocused(row0: number, col0: number): boolean {
    const f = selectionFocus ?? selectionAnchor;
    return Boolean(f && f.row === row0 && f.col === col0);
  }

  let effectiveRowsToRender = $derived.by(() => {
    if (!windowData) return [] as Array<{ absRowIdx: number; cells: string[]; shown: string[] }>;
    const list: Array<{ absRowIdx: number; cells: string[]; shown: string[] }> = [];
    for (let offset = 0; offset < windowData.rows.length; offset++) {
      const absRowIdx = windowData.startRow + offset;
      if (freezeTopRow && absRowIdx === 0) continue;
      list.push({ absRowIdx, cells: windowData.rows[offset] ?? [], shown: shownRows[offset] ?? [] });
    }
    return list;
  });

  let topSpacerPx = $derived.by(() => {
    if (!windowData) return 0;
    if (freezeTopRow) {
      return Math.max(0, windowData.startRow - 1) * rowHeight;
    }
    return windowData.startRow * rowHeight;
  });

  let bottomSpacerPx = $derived.by(() => {
    if (!windowData) return 0;
    const loadedEnd = windowData.startRow + windowData.rows.length;
    return Math.max(0, windowData.totalRows - loadedEnd) * rowHeight;
  });
</script>

<svelte:window onpointerup={handleWindowPointerUp} />

<div
  class="h-full w-full flex flex-col overflow-hidden"
  style="background-color: var(--pin-canvas); color: var(--pin-text);"
>
  <!-- Unified 36px Sub-Toolbar (ALWAYS matches App Locale Direction) -->
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    role="toolbar"
    aria-label={strings.sheetTabsLabel}
    class="h-9 shrink-0 px-2 border-b flex items-center justify-between gap-1.5 text-xs select-none"
    style="background-color: var(--pin-canvas); border-color: var(--pin-border-subtle);"
  >
    <div class="flex items-center justify-between gap-2 min-w-0 flex-1 h-full overflow-x-auto no-scrollbar">
    <!-- Underline Sheet Tabs -->
    <div class="flex items-end h-full gap-0.5 overflow-x-auto no-scrollbar min-w-0">
      {#each tab.meta.sheetNames as sheet}
        {@const active = tab.activeSheet === sheet}
        <button
          type="button"
          onclick={() => {
            if (!active) {
              onSheetChange(sheet);
              onScrollChange?.(0);
            }
          }}
          class={`h-[30px] px-2.5 rounded-t-[6px] shrink-0 text-[11px] font-medium cursor-pointer transition-colors ${
            active ? '' : 'hover:bg-[var(--pin-hover)]'
          }`}
          style={active
            ? 'background-color: var(--pin-surface); color: var(--pin-text); box-shadow: inset 0 -2px 0 var(--pin-accent);'
            : 'background-color: transparent; color: var(--pin-text-muted);'}
        >
          {sheet}
        </button>
      {/each}
    </div>

    <!-- Sheet Tools -->
    <div class="flex items-center gap-1 shrink-0 overflow-x-auto no-scrollbar mono-data text-[11px]">
      {#if copyNotice}
        <span
          class="px-2 py-0.5 rounded text-[10.5px] font-semibold"
          style="background-color: var(--pin-accent-soft); color: var(--pin-accent-text);"
        >
          {copyNotice}
        </span>
      {/if}

      <button
        type="button"
        aria-pressed={freezeTopRow}
        title={strings.freezeTopRow}
        onclick={() => (freezeTopRow = !freezeTopRow)}
        class={`h-[26px] px-1.5 sm:px-2 gap-1 text-[11px] ${
          freezeTopRow ? 'pin-btn-active' : 'pin-btn-ghost'
        }`}
      >
        <Icon name="freeze" size={13} />
        <span class="hidden md:inline">{strings.freezeTopRow}</span>
      </button>

      <button
        type="button"
        aria-pressed={denseRows}
        title={denseRows ? strings.denseRows : strings.comfortableRows}
        onclick={() => (denseRows = !denseRows)}
        class={`h-[26px] px-2 text-[11px] ${denseRows ? 'pin-btn-active' : 'pin-btn-ghost'}`}
      >
        {denseRows ? strings.denseRows : strings.comfortableRows}
      </button>

      <button
        type="button"
        onclick={() => (manualRtlOverride = !gridRtl)}
        title={strings.autoRtl}
        class="h-[26px] px-1.5 gap-1 text-[11px] pin-btn-ghost"
      >
        <Icon name="rtl" size={12} />
        <span>{gridRtl ? 'RTL' : 'LTR'}</span>
      </button>

      <button
        type="button"
        onclick={copyVisibleAsMarkdown}
        title={strings.copyMarkdown}
        class="hidden sm:inline-flex h-[26px] px-2 gap-1 text-[11px] pin-btn-ghost"
      >
        <Icon name="copy" size={12} />
        <span>{strings.copyMarkdown}</span>
      </button>

      <button
        type="button"
        onclick={copyVisibleAsCsv}
        title={strings.copyCsv}
        class="hidden sm:inline-flex h-[26px] px-2 text-[11px] pin-btn-ghost"
      >
        <span>{strings.copyCsv}</span>
      </button>

      {#if onOpenSearch}
        <button
          type="button"
          aria-label={strings.search}
          title={`${strings.search} (Ctrl+F)`}
          onclick={onOpenSearch}
          class="w-[26px] h-[26px] pin-btn-ghost"
        >
          <Icon name="search" size={13} />
        </button>
      {/if}
    </div>
    </div>

    <EditModeToggle
      editMode={Boolean(editState?.editMode)}
      isDirty={Boolean(editState?.isDirty)}
      busy={editBusy}
      {strings}
      {onEnterEdit}
      {onRequestExitEdit}
    />
  </div>

  {#if editState}
    <EditContextBar
      format={tab.meta.format}
      {editState}
      {strings}
      {isRtl}
      onExitEdit={() => onRequestExitEdit?.()}
      onDiscardAndExit={() => onDiscardAndExitEdit?.()}
      onKeepEditing={() => onKeepEditing?.()}
    />
  {/if}

  <!-- Multi-Line Cell Inspector Bar & Grid Container (Grid-Direction Isolated) -->
  <div dir={gridRtl ? 'rtl' : 'ltr'} class="flex-1 min-h-0 flex flex-col overflow-hidden">
    <div
      class="shrink-0 min-h-[28px] px-2.5 py-1 border-b flex items-center justify-between gap-2 text-[11px] mono-data"
      style="background-color: var(--pin-surface); border-color: var(--pin-border-subtle);"
    >
      <div class="flex items-start gap-2 min-w-0 flex-1">
        {#if selectionBounds}
          <span
            class="px-1.5 py-0.5 rounded text-[10px] font-bold shrink-0"
            style="background-color: var(--pin-accent-soft); color: var(--pin-accent-text);"
          >
            {activeSelectionRef}
          </span>
          <span
            class="min-w-0 flex-1 break-words max-h-16 overflow-y-auto select-text leading-snug"
            style="color: var(--pin-text);"
          >
            {focusedCellText || '—'}
          </span>
        {:else}
          <span style="color: var(--pin-text-subtle);">{strings.emptySelection}</span>
        {/if}
      </div>

      <div class="flex items-center gap-2 shrink-0">
        {#if rangeStats}
          <span
            class="px-2 py-0.5 rounded text-[10.5px] font-medium"
            style="background-color: var(--pin-control-bg); color: var(--pin-text-muted);"
          >
            {rangeStats}
          </span>
        {/if}

        {#if selectionBounds}
          <button
            type="button"
            onclick={() => void copySelectedToClipboard()}
            class="h-6 px-2 gap-1 text-[11px] pin-btn-surface"
            title="Ctrl+C"
          >
            <Icon name="copy" size={11} />
            <span>{strings.copyCell}</span>
          </button>
        {/if}
      </div>
    </div>

    <!-- Virtualized Spreadsheet Table -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      bind:this={scrollerRef}
      bind:clientWidth={scrollerWidth}
      tabindex="0"
      role="region"
      aria-label={windowData?.sheetName || currentSheet || tab.meta.title}
      onscroll={(e) => {
        scrollStart = Math.abs(e.currentTarget.scrollLeft);
        if (!windowData || pendingRestoreScroll !== null) return;
        onScroll(e);
        if (scrollerRef) onScrollChange?.(scrollerRef.scrollTop);
      }}
      onkeydown={handleGridKeyDown}
      class="flex-1 min-h-0 overflow-auto relative focus:outline-none"
      style="overscroll-behavior: contain; background-color: var(--pin-canvas);"
    >
      {#if loadError}
        <p role="alert" class="sticky start-0 top-0 z-40 m-0 p-3 text-xs" style="background-color: var(--pin-chrome); color: var(--pin-text);">{loadError}</p>
      {/if}
      {#if windowData}
        <table class="border-collapse text-xs mono-data w-max min-w-full table-fixed">
          <colgroup>
            <col style="width: 48px;" />
            {#if colsBefore}<col style={`width: ${firstCol * COL_WIDTH}px;`} />{/if}
            {#each colIndices as _c}
              <col style={`width: ${COL_WIDTH}px;`} />
            {/each}
            {#if colsAfter}<col style={`width: ${(totalCols - endCol) * COL_WIDTH}px;`} />{/if}
          </colgroup>

          <thead class="sticky top-0 z-20 select-none">
            <!-- Excel Column Letters Row (A, B, C...) -->
            <tr style="height: 24px; background-color: var(--pin-chrome);">
              <th
                scope="col"
                class="border-b border-e text-center text-[10px] font-semibold sticky start-0 z-30"
                style="background-color: var(--pin-chrome); border-color: var(--pin-border); color: var(--pin-text-subtle);"
              >
                #
              </th>
              {#if colsBefore}<td aria-hidden="true"></td>{/if}
              {#each colIndices as c}
                <th
                  scope="col"
                  class="border-b border-e px-2 text-center text-[10.5px] font-semibold"
                  style="background-color: var(--pin-chrome); border-color: var(--pin-border); color: var(--pin-text-muted);"
                >
                  {colIndexToLetters(c)}
                </th>
              {/each}
              {#if colsAfter}<td aria-hidden="true"></td>{/if}
            </tr>

            <!-- Frozen Row 1 -->
            {#if freezeTopRow && frozenRow1}
              <tr
                class="font-semibold"
                style={`height: ${rowHeight}px; background-color: var(--pin-surface);`}
              >
                <th
                  scope="row"
                  class="px-1.5 border-b border-e text-center text-[11px] sticky start-0 z-30"
                  style="background-color: var(--pin-chrome); border-color: var(--pin-border); color: var(--pin-text-subtle);"
                >
                  1
                </th>
                {#if colsBefore}<td aria-hidden="true"></td>{/if}
                {#each colIndices as c}
                  {@const cell = frozenShown1[c] ?? ''}
                  {@const isMatch = isSearchMatch(searchQuery.trim().toLowerCase(), frozenRow1[c] ?? '', cell)}
                  {@const selected = isCellSelected(0, c)}
                  {@const focused = isCellFocused(0, c)}
                  <td
                    data-cell={`0:${c}`}
                    onpointerdown={(e) => handleCellPointerDown(e, 0, c)}
                    onpointerenter={() => handleCellPointerEnter(0, c)}
                    class="px-2.5 border-b border-e truncate cursor-cell select-none"
                    style={`border-color: var(--pin-border); ${
                      selected
                        ? 'background-color: var(--pin-accent-soft);'
                        : isMatch
                          ? 'background-color: var(--pin-amber-soft); color: var(--pin-amber);'
                          : 'background-color: var(--pin-surface);'
                    } ${focused ? 'outline: 2px solid var(--pin-accent); outline-offset: -2px;' : ''}`}
                    title={cell}
                  >
                    {cell}
                  </td>
                {/each}
                {#if colsAfter}<td aria-hidden="true"></td>{/if}
              </tr>
            {/if}
          </thead>

          <tbody>
            {#if topSpacerPx > 0}
              <tr aria-hidden="true">
                <td colspan={drawnCols} style={`height: ${topSpacerPx}px; padding: 0; border: 0;`}></td>
              </tr>
            {/if}

            {#each effectiveRowsToRender as rowObj (rowObj.absRowIdx)}
              <tr
                class="border-b transition-colors hover:bg-[var(--pin-hover)]"
                style={`height: ${rowHeight}px; border-color: var(--pin-border-subtle);`}
              >
                <th
                  scope="row"
                  class="px-1.5 border-e text-center text-[11px] font-normal select-none sticky start-0 z-10"
                  style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle); color: var(--pin-text-subtle);"
                >
                  {rowObj.absRowIdx + 1}
                </th>
                {#if colsBefore}<td aria-hidden="true"></td>{/if}
                {#each colIndices as c}
                  {@const cell = rowObj.shown[c] ?? ''}
                  {@const isMatch = isSearchMatch(searchQuery.trim().toLowerCase(), rowObj.cells[c] ?? '', cell)}
                  {@const selected = isCellSelected(rowObj.absRowIdx, c)}
                  {@const focused = isCellFocused(rowObj.absRowIdx, c)}
                  <td
                    data-cell={`${rowObj.absRowIdx}:${c}`}
                    onpointerdown={(e) => handleCellPointerDown(e, rowObj.absRowIdx, c)}
                    onpointerenter={() => handleCellPointerEnter(rowObj.absRowIdx, c)}
                    class="px-2.5 border-e truncate cursor-cell select-none scroll-mt-14 scroll-ms-14"
                    style={`border-color: var(--pin-border-subtle); ${
                      selected
                        ? 'background-color: var(--pin-accent-soft);'
                        : isMatch
                          ? 'background-color: var(--pin-amber-soft); color: var(--pin-amber); font-weight: 600;'
                          : ''
                    } ${focused ? 'outline: 2px solid var(--pin-accent); outline-offset: -2px;' : ''}`}
                    title={cell}
                  >
                    {cell}
                  </td>
                {/each}
                {#if colsAfter}<td aria-hidden="true"></td>{/if}
              </tr>
            {/each}

            {#if bottomSpacerPx > 0}
              <tr aria-hidden="true">
                <td colspan={drawnCols} style={`height: ${bottomSpacerPx}px; padding: 0; border: 0;`}></td>
              </tr>
            {/if}
          </tbody>
        </table>
      {:else if !loadError}
        <div class="p-6 text-xs" style="color: var(--pin-text-subtle);">{strings.loadingSheet}</div>
      {/if}
    </div>
  </div>
</div>
