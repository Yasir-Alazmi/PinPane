<script lang="ts">
  import { untrack } from 'svelte';
  import { open as openFileDialog, save as saveFileDialog } from '@tauri-apps/plugin-dialog';
  import { buildFrameUrl, extractPdfPages, splitPdfPages } from '../../ipc';
  import type { UiStrings } from '../../i18n';
  import type { PdfPageSlot } from '../../pdf/renderTextStamp';
  import type { OpenTab } from '../../types';
  import Icon from '../Icon.svelte';

  interface Props {
    open: boolean;
    tab: OpenTab;
    pageSlots: PdfPageSlot[];
    currentSlotIndex: number;
    hasUnsavedEdits: boolean;
    strings: UiStrings;
    isRtl: boolean;
    onClose: () => void;
    onRotateIndices: (indices: number[]) => void;
    onDuplicateIndices: (indices: number[]) => void;
    onInsertBlank: (afterIndex: number, size: 'a4' | 'letter' | 'match') => void;
    onDeleteIndices: (indices: number[]) => void;
    onReorderSlots: (fromIndices: number[], targetIndex: number) => void;
    onJumpToSlot: (slotIndex: number) => void;
    onShowToast?: (message: string, tone?: 'error' | 'info') => void;
  }

  let {
    open,
    tab,
    pageSlots,
    currentSlotIndex,
    hasUnsavedEdits,
    strings,
    isRtl,
    onClose,
    onRotateIndices,
    onDuplicateIndices,
    onInsertBlank,
    onDeleteIndices,
    onReorderSlots,
    onJumpToSlot,
    onShowToast,
  }: Props = $props();

  let selectedKeys = $state<Record<string, boolean>>({});
  let lastAnchorIdx = $state<number>(0);
  let dragFromIndices = $state<number[]>([]);
  let dropTargetIdx = $state<number | null>(null);
  let blankMenuOpen = $state(false);
  let splitBarOpen = $state(false);
  let splitMode = $state<'everyN' | 'ranges'>('everyN');
  let splitEveryN = $state<number>(2);
  let splitRangesText = $state<string>('1-2, 3-4');
  let busy = $state(false);

  let selectedIndices = $derived.by(() => {
    const out: number[] = [];
    for (let i = 0; i < pageSlots.length; i++) {
      if (selectedKeys[pageSlots[i].key]) out.push(i);
    }
    return out;
  });

  let selectedOrigIndices = $derived.by(() => {
    const out: number[] = [];
    for (const idx of selectedIndices) {
      const slot = pageSlots[idx];
      if (slot && slot.origPageIndex >= 0) {
        out.push(slot.origPageIndex);
      }
    }
    return out;
  });

  let savedPageCount = $derived(
    Math.max(1, tab.meta.pageCount || tab.meta.pageDimensions?.length || 1),
  );

  function parseSplitRanges(raw: string, maxPages: number): number[][] {
    const parts: number[][] = [];
    for (const chunk of raw.split(/[,;]+/)) {
      const trimmed = chunk.trim();
      if (!trimmed) continue;
      const dash = trimmed.indexOf('-');
      if (dash >= 0) {
        const a = Number.parseInt(trimmed.slice(0, dash).trim(), 10);
        const b = Number.parseInt(trimmed.slice(dash + 1).trim(), 10);
        if (!Number.isFinite(a) || !Number.isFinite(b)) continue;
        const start = Math.max(1, Math.min(maxPages, Math.min(a, b)));
        const end = Math.max(1, Math.min(maxPages, Math.max(a, b)));
        const list: number[] = [];
        for (let p = start; p <= end; p++) list.push(p - 1);
        if (list.length > 0) parts.push(list);
      } else {
        const single = Number.parseInt(trimmed, 10);
        if (Number.isFinite(single) && single >= 1 && single <= maxPages) {
          parts.push([single - 1]);
        }
      }
    }
    return parts;
  }

  let computedSplitRanges = $derived.by(() => {
    if (splitMode === 'everyN') {
      const step = Math.max(1, Math.min(savedPageCount, Math.round(Number(splitEveryN) || 1)));
      const parts: number[][] = [];
      for (let i = 0; i < savedPageCount; i += step) {
        const group: number[] = [];
        for (let j = i; j < Math.min(savedPageCount, i + step); j++) {
          group.push(j);
        }
        parts.push(group);
      }
      return parts;
    }
    return parseSplitRanges(splitRangesText, savedPageCount);
  });

  let wasOpen = false;
  $effect(() => {
    const isNowOpen = open;
    if (isNowOpen && !wasOpen) {
      untrack(() => {
        const safe = Math.max(0, Math.min(pageSlots.length - 1, currentSlotIndex));
        const key = pageSlots[safe]?.key;
        selectedKeys = key ? { [key]: true } : {};
        lastAnchorIdx = safe;
        blankMenuOpen = false;
      });
    }
    wasOpen = isNowOpen;
  });

  function getSlotDims(slot: PdfPageSlot): { widthPt: number; heightPt: number } {
    if (slot.origPageIndex < 0) {
      const w = slot.blankSizePt?.widthPt ?? 595.28;
      const h = slot.blankSizePt?.heightPt ?? 841.89;
      const quarter = (((tab.rotationDeg + slot.extraRotDeg) % 180) + 180) % 180 !== 0;
      return quarter ? { widthPt: h, heightPt: w } : { widthPt: w, heightPt: h };
    }
    const dims = tab.meta.pageDimensions;
    const found =
      dims && dims.length > 0
        ? (dims[slot.origPageIndex] ?? dims.find((d) => d.pageIndex === slot.origPageIndex) ?? dims[0])
        : null;
    const rawW = found && found.widthPt > 0 ? found.widthPt : 595;
    const rawH = found && found.heightPt > 0 ? found.heightPt : 842;
    const quarter = (((tab.rotationDeg + slot.extraRotDeg) % 180) + 180) % 180 !== 0;
    return quarter ? { widthPt: rawH, heightPt: rawW } : { widthPt: rawW, heightPt: rawH };
  }

  function handleCardClick(idx: number, e: MouseEvent) {
    const slot = pageSlots[idx];
    if (!slot) return;
    if (e.shiftKey) {
      const start = Math.min(lastAnchorIdx, idx);
      const end = Math.max(lastAnchorIdx, idx);
      const next: Record<string, boolean> = { ...selectedKeys };
      for (let i = start; i <= end; i++) {
        if (pageSlots[i]) next[pageSlots[i].key] = true;
      }
      selectedKeys = next;
    } else if (e.ctrlKey || e.metaKey) {
      const next = { ...selectedKeys };
      if (next[slot.key]) delete next[slot.key];
      else next[slot.key] = true;
      selectedKeys = next;
      lastAnchorIdx = idx;
    } else {
      selectedKeys = { [slot.key]: true };
      lastAnchorIdx = idx;
    }
  }

  function toggleCheckbox(idx: number, e: Event) {
    e.stopPropagation();
    const slot = pageSlots[idx];
    if (!slot) return;
    const next = { ...selectedKeys };
    if (next[slot.key]) delete next[slot.key];
    else next[slot.key] = true;
    selectedKeys = next;
    lastAnchorIdx = idx;
  }

  function selectAll() {
    const next: Record<string, boolean> = {};
    for (const s of pageSlots) next[s.key] = true;
    selectedKeys = next;
  }

  function clearSelection() {
    selectedKeys = {};
  }

  function handleDragStart(idx: number, e: DragEvent) {
    const slot = pageSlots[idx];
    if (!slot) return;
    if (selectedKeys[slot.key] && selectedIndices.length > 0) {
      dragFromIndices = [...selectedIndices];
    } else {
      dragFromIndices = [idx];
      selectedKeys = { [slot.key]: true };
      lastAnchorIdx = idx;
    }
    if (e.dataTransfer) {
      e.dataTransfer.effectAllowed = 'move';
      e.dataTransfer.setData('text/plain', String(idx));
    }
  }

  function handleDragOver(idx: number, e: DragEvent) {
    if (dragFromIndices.length === 0) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
    dropTargetIdx = idx;
  }

  function handleDrop(idx: number, e: DragEvent) {
    e.preventDefault();
    if (dragFromIndices.length > 0) {
      onReorderSlots(dragFromIndices, idx);
    }
    dragFromIndices = [];
    dropTargetIdx = null;
  }

  function handleDragEnd() {
    dragFromIndices = [];
    dropTargetIdx = null;
  }

  async function handleExtractSelected() {
    if (busy || selectedOrigIndices.length === 0) return;
    const cur = tab.meta.path || tab.meta.title || 'document.pdf';
    const dot = cur.lastIndexOf('.');
    const defaultPath = dot > 0 ? `${cur.slice(0, dot)}-extracted.pdf` : `${cur}-extracted.pdf`;
    const chosen = await saveFileDialog({
      defaultPath,
      filters: [{ name: 'PDF', extensions: ['pdf'] }],
    });
    if (!chosen || typeof chosen !== 'string') return;
    busy = true;
    try {
      const res = await extractPdfPages(tab.meta.id, chosen, selectedOrigIndices);
      onShowToast?.(strings.pdfOrganizerExtractToast(res.pageCount, res.savedPath), 'info');
    } catch (err) {
      onShowToast?.(String(err), 'error');
    } finally {
      busy = false;
    }
  }

  async function handleSplitPdf() {
    if (busy || computedSplitRanges.length === 0) return;
    const folder = await openFileDialog({
      directory: true,
      multiple: false,
    });
    if (!folder || typeof folder !== 'string') return;
    const baseName = (tab.meta.title || 'document').replace(/\.pdf$/i, '');
    busy = true;
    try {
      const res = await splitPdfPages(tab.meta.id, folder, baseName, computedSplitRanges);
      onShowToast?.(strings.pdfOrganizerSplitToast(res.partCount), 'info');
      splitBarOpen = false;
    } catch (err) {
      onShowToast?.(String(err), 'error');
    } finally {
      busy = false;
    }
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (!open) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleKeyDown} />

{#if open}
  {@const canDelete =
    selectedIndices.length > 0 && pageSlots.length - selectedIndices.length >= 1}
  {@const insertAfter =
    selectedIndices.length > 0
      ? selectedIndices[selectedIndices.length - 1]
      : pageSlots.length - 1}
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    role="dialog"
    aria-modal="true"
    aria-label={strings.pdfOrganizerTitle}
    class="fixed inset-0 z-50 flex items-center justify-center p-4"
    style="background-color: var(--pin-scrim);"
  >
    <div
      class="w-full max-w-4xl max-h-[86vh] rounded-xl border flex flex-col overflow-hidden"
      style="background-color: var(--pin-surface); border-color: var(--pin-border); color: var(--pin-text); box-shadow: var(--pin-shadow);"
    >
      <!-- Header -->
      <div
        class="px-4 py-2.5 border-b flex items-center justify-between gap-3 shrink-0"
        style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle);"
      >
        <div class="flex flex-col min-w-0">
          <div class="flex items-center gap-2">
            <Icon name="grid" size={14} />
            <h2 class="text-sm font-semibold truncate">{strings.pdfOrganizerTitle}</h2>
            <span class="px-1.5 py-0.5 rounded text-[10px] mono-data" style="background-color: var(--pin-surface); color: var(--pin-text-muted);">
              {pageSlots.length}
            </span>
            {#if selectedIndices.length > 0}
              <span
                class="px-1.5 py-0.5 rounded text-[10px] font-semibold"
                style="background-color: var(--pin-accent-soft); color: var(--pin-accent-text);"
              >
                {strings.pdfOrganizerSelectedCount(selectedIndices.length)}
              </span>
            {/if}
          </div>
          <p class="text-[11px] opacity-70 truncate">{strings.pdfOrganizerHint}</p>
        </div>

        <div class="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            onclick={selectAll}
            class="h-7 px-2 text-[11px] pin-btn-ghost"
          >
            {strings.pdfOrganizerSelectAll}
          </button>
          <button
            type="button"
            disabled={selectedIndices.length === 0}
            onclick={clearSelection}
            class="h-7 px-2 text-[11px] pin-btn-ghost disabled:opacity-40"
          >
            {strings.pdfOrganizerClearSel}
          </button>
          <button
            type="button"
            onclick={onClose}
            class="h-7 px-3 rounded-md text-xs font-semibold cursor-pointer"
            style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
          >
            {strings.pdfOrganizerDoneBtn}
          </button>
        </div>
      </div>

      <!-- Action Toolbar -->
      <div
        class="px-4 py-2 border-b flex flex-wrap items-center gap-1.5 text-[11px] shrink-0"
        style="background-color: var(--pin-canvas); border-color: var(--pin-border-subtle);"
      >
        <button
          type="button"
          disabled={selectedIndices.length === 0}
          onclick={() => onRotateIndices(selectedIndices)}
          class="h-7 px-2.5 gap-1.5 font-medium pin-btn-surface disabled:opacity-40"
        >
          <Icon name="rotate" size={12} />
          <span>{strings.pdfOrganizerRotateSel}</span>
        </button>

        <button
          type="button"
          disabled={selectedIndices.length === 0}
          onclick={() => onDuplicateIndices(selectedIndices)}
          class="h-7 px-2.5 gap-1.5 font-medium pin-btn-surface disabled:opacity-40"
        >
          <Icon name="duplicate" size={12} />
          <span>{strings.pdfOrganizerDuplicateSel}</span>
        </button>

        <!-- Insert Blank Page picker -->
        <div class="relative">
          <button
            type="button"
            aria-expanded={blankMenuOpen}
            onclick={() => {
              blankMenuOpen = !blankMenuOpen;
            }}
            class="h-7 px-2.5 gap-1.5 font-medium pin-btn-surface"
          >
            <Icon name="filePlus" size={12} />
            <span>{strings.pdfOrganizerInsertBlankBtn}</span>
            <Icon name="chevronDown" size={10} />
          </button>
          {#if blankMenuOpen}
            <div
              class="absolute top-8 start-0 z-30 w-40 p-1 rounded-lg border flex flex-col gap-0.5 pin-popover"
            >
              <button
                type="button"
                onclick={() => {
                  blankMenuOpen = false;
                  onInsertBlank(insertAfter, 'a4');
                }}
                class="w-full px-2.5 py-1.5 rounded text-start text-[11px] cursor-pointer hover:bg-[var(--pin-hover)]"
              >
                {strings.pdfOrganizerBlankA4}
              </button>
              <button
                type="button"
                onclick={() => {
                  blankMenuOpen = false;
                  onInsertBlank(insertAfter, 'letter');
                }}
                class="w-full px-2.5 py-1.5 rounded text-start text-[11px] cursor-pointer hover:bg-[var(--pin-hover)]"
              >
                {strings.pdfOrganizerBlankLetter}
              </button>
              <button
                type="button"
                onclick={() => {
                  blankMenuOpen = false;
                  onInsertBlank(insertAfter, 'match');
                }}
                class="w-full px-2.5 py-1.5 rounded text-start text-[11px] cursor-pointer hover:bg-[var(--pin-hover)]"
              >
                {strings.pdfOrganizerBlankMatch}
              </button>
            </div>
          {/if}
        </div>

        <button
          type="button"
          disabled={!canDelete}
          onclick={() => {
            onDeleteIndices(selectedIndices);
            selectedKeys = {};
          }}
          class="h-7 px-2.5 gap-1.5 font-medium rounded-md cursor-pointer inline-flex items-center disabled:opacity-40"
          style="background-color: var(--pin-danger-soft); color: var(--pin-danger);"
        >
          <Icon name="trash" size={12} />
          <span>{strings.pdfOrganizerDeleteSel}</span>
        </button>

        <span class="w-px h-5 mx-1" style="background-color: var(--pin-border);" aria-hidden="true"></span>

        <button
          type="button"
          disabled={busy || selectedOrigIndices.length === 0}
          onclick={() => void handleExtractSelected()}
          class="h-7 px-2.5 gap-1.5 font-medium pin-btn-surface disabled:opacity-40"
        >
          <Icon name="export" size={12} />
          <span>{strings.pdfOrganizerExtractBtn}</span>
        </button>

        <button
          type="button"
          aria-pressed={splitBarOpen}
          disabled={busy}
          onclick={() => {
            splitBarOpen = !splitBarOpen;
          }}
          class={`h-7 px-2.5 gap-1.5 font-medium ${
            splitBarOpen ? 'pin-btn-active' : 'pin-btn-surface'
          }`}
        >
          <Icon name="scissors" size={12} />
          <span>{strings.pdfOrganizerSplitBtn}</span>
        </button>
      </div>

      <!-- Optional Split PDF Inline Bar -->
      {#if splitBarOpen}
        <div
          class="px-4 py-2.5 border-b flex flex-wrap items-center gap-2 text-[11px] shrink-0"
          style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle);"
        >
          <div class="pin-segmented h-7">
            <button
              type="button"
              aria-pressed={splitMode === 'everyN'}
              onclick={() => (splitMode = 'everyN')}
              class="pin-segmented-item h-[22px] px-2 text-[11px]"
            >
              {strings.pdfOrganizerSplitEveryN}
            </button>
            <button
              type="button"
              aria-pressed={splitMode === 'ranges'}
              onclick={() => (splitMode = 'ranges')}
              class="pin-segmented-item h-[22px] px-2 text-[11px]"
            >
              {strings.pdfOrganizerSplitCustomRanges}
            </button>
          </div>

          {#if splitMode === 'everyN'}
            <label class="inline-flex items-center gap-1.5">
              <span class="opacity-80">{strings.pdfOrganizerSplitEveryNLabel}:</span>
              <input
                type="number"
                min="1"
                max={savedPageCount}
                bind:value={splitEveryN}
                class="w-16 h-7 px-2 rounded-md border mono-data outline-none"
                style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
              />
            </label>
          {:else}
            <input
              type="text"
              bind:value={splitRangesText}
              placeholder={strings.pdfOrganizerSplitRangesPlaceholder}
              class="h-7 px-2.5 rounded-md border mono-data text-xs outline-none w-52"
              style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
            />
          {/if}

          <span
            class="px-2 py-0.5 rounded text-[10px] font-semibold mono-data"
            style="background-color: var(--pin-accent-soft); color: var(--pin-accent-text);"
          >
            {strings.pdfOrganizerSplitPreview(computedSplitRanges.length)}
          </span>

          <button
            type="button"
            disabled={busy || computedSplitRanges.length === 0}
            onclick={() => void handleSplitPdf()}
            class="h-7 px-3 rounded-md font-semibold cursor-pointer disabled:opacity-40"
            style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
          >
            {busy ? '...' : strings.pdfOrganizerSplitRunBtn}
          </button>
        </div>
      {/if}

      {#if hasUnsavedEdits}
        <div
          class="px-4 py-1 border-b text-[10.5px] opacity-80 shrink-0"
          style="background-color: var(--pin-amber-soft); border-color: var(--pin-amber-border); color: var(--pin-amber);"
        >
          {strings.pdfOrganizerDiskNote}
        </div>
      {/if}

      <!-- Thumbnail Grid -->
      <div class="flex-1 overflow-y-auto p-4">
        <div
          class="grid gap-3"
          style="grid-template-columns: repeat(auto-fill, minmax(136px, 1fr));"
        >
          {#each pageSlots as slot, idx (slot.key)}
            {@const dims = getSlotDims(slot)}
            {@const isSelected = Boolean(selectedKeys[slot.key])}
            {@const isDrop = dropTargetIdx === idx}
            {@const isBlank = slot.origPageIndex < 0}
            {@const isCopy = !isBlank && slot.key !== `orig-${slot.origPageIndex}`}
            {@const thumbUrl = !isBlank
              ? buildFrameUrl(
                  tab.meta.id,
                  slot.origPageIndex,
                  240,
                  tab.generation,
                  (tab.rotationDeg + slot.extraRotDeg) % 360,
                )
              : ''}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
            <div
              draggable="true"
              onclick={(e) => handleCardClick(idx, e)}
              ondblclick={() => {
                onJumpToSlot(idx);
                onClose();
              }}
              ondragstart={(e) => handleDragStart(idx, e)}
              ondragover={(e) => handleDragOver(idx, e)}
              ondrop={(e) => handleDrop(idx, e)}
              ondragend={handleDragEnd}
              class="group relative rounded-xl p-2 border flex flex-col gap-1.5 cursor-grab active:cursor-grabbing select-none transition-all"
              style={`${
                isDrop
                  ? 'border-color: var(--pin-accent); outline: 2px dashed var(--pin-accent); outline-offset: 2px; background-color: var(--pin-accent-soft);'
                  : isSelected
                    ? 'border-color: var(--pin-accent); background-color: var(--pin-accent-soft);'
                    : 'border-color: var(--pin-border-subtle); background-color: var(--pin-canvas);'
              }`}
            >
              <!-- Selection checkbox -->
              <input
                type="checkbox"
                checked={isSelected}
                onclick={(e) => e.stopPropagation()}
                onchange={(e) => toggleCheckbox(idx, e)}
                aria-label={strings.pageLabel(idx + 1)}
                class="absolute top-3 start-3 z-10 w-3.5 h-3.5 accent-[var(--pin-accent)] cursor-pointer"
              />

              <!-- Page Preview -->
              <div
                class="w-full rounded-[3px] overflow-hidden flex items-center justify-center bg-white"
                style={`aspect-ratio: ${dims.widthPt} / ${dims.heightPt}; box-shadow: var(--pin-page-shadow);`}
              >
                {#if isBlank}
                  <div class="w-full h-full flex flex-col items-center justify-center gap-1 border border-dashed border-slate-300 text-slate-400 text-[10px]">
                    <Icon name="filePlus" size={18} />
                    <span>{strings.pdfOrganizerBlankBadge}</span>
                  </div>
                {:else}
                  <img
                    src={thumbUrl}
                    alt={strings.pageLabel(idx + 1)}
                    draggable="false"
                    loading="lazy"
                    class="w-full h-full object-contain block pointer-events-none"
                  />
                {/if}
              </div>

              <!-- Footer Badges -->
              <div class="flex items-center justify-between gap-1 px-0.5 text-[10px] mono-data">
                <span class="font-semibold" style={isSelected ? 'color: var(--pin-accent-text);' : 'color: var(--pin-text-muted);'}>
                  {idx + 1}
                </span>
                <div class="flex items-center gap-1">
                  {#if slot.extraRotDeg % 360 !== 0}
                    <span dir="ltr" class="px-1 rounded text-[9px]" style="background-color: var(--pin-chrome); color: var(--pin-text-muted);">
                      +{((slot.extraRotDeg % 360) + 360) % 360}°
                    </span>
                  {/if}
                  {#if isBlank}
                    <span class="px-1 rounded text-[9px] font-semibold" style="background-color: var(--pin-accent-soft); color: var(--pin-accent-text);">
                      {strings.pdfOrganizerBlankBadge}
                    </span>
                  {:else if isCopy}
                    <span class="px-1 rounded text-[9px] font-semibold" style="background-color: var(--pin-amber-soft); color: var(--pin-amber);">
                      {strings.pdfOrganizerCopyBadge}
                    </span>
                  {/if}
                </div>
              </div>
            </div>
          {/each}
        </div>
      </div>
    </div>
  </div>
{/if}
