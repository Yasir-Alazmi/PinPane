<script lang="ts">
  import { comparePdfDocumentsSummary, renderPdfPageDiff } from '../../ipc';
  import type { UiStrings } from '../../i18n';
  import type { PdfDiffOverlayState, PdfDocumentDiffSummary } from '../../types';
  import Icon from '../Icon.svelte';

  interface Props {
    leftDocId: string;
    rightDocId: string;
    currentPage: number;
    strings: UiStrings;
    isRtl: boolean;
    onSyncPage: (pageIndex: number) => void;
    onDiffOverlayChange: (overlay: PdfDiffOverlayState | null) => void;
    onClose: () => void;
  }

  let {
    leftDocId,
    rightDocId,
    currentPage,
    strings,
    isRtl,
    onSyncPage,
    onDiffOverlayChange,
    onClose,
  }: Props = $props();

  let loadingSummary = $state(false);
  let summary = $state<PdfDocumentDiffSummary | null>(null);
  let errorText = $state<string | null>(null);
  let overlayOpacity = $state(0.75);
  let lastOverlayPng = $state<string | null>(null);
  let lastOverlayPage = $state<number>(-1);
  let lastPairKey = '';
  let renderSeq = 0;

  $effect(() => {
    const pairKey = `${leftDocId}::${rightDocId}`;
    if (pairKey === lastPairKey) return;
    lastPairKey = pairKey;
    summary = null;
    errorText = null;
    loadingSummary = true;
    void comparePdfDocumentsSummary(leftDocId, rightDocId)
      .then((res) => {
        if (lastPairKey !== pairKey) return;
        summary = res;
        if (res.changedPages.length > 0 && !res.changedPages.includes(currentPage)) {
          onSyncPage(res.changedPages[0]);
        }
      })
      .catch((err) => {
        if (lastPairKey !== pairKey) return;
        errorText = String(err);
      })
      .finally(() => {
        if (lastPairKey === pairKey) loadingSummary = false;
      });
  });

  $effect(() => {
    const lId = leftDocId;
    const rId = rightDocId;
    const page = currentPage;
    const sum = summary;
    if (!sum || page < 0 || page >= sum.comparedPages) {
      lastOverlayPng = null;
      lastOverlayPage = -1;
      onDiffOverlayChange(null);
      return;
    }
    const seq = ++renderSeq;
    void renderPdfPageDiff(lId, rId, page, 1100)
      .then((res) => {
        if (seq !== renderSeq) return;
        lastOverlayPng = res.diffPngBase64 ?? null;
        lastOverlayPage = page;
        if (res.diffPngBase64) {
          onDiffOverlayChange({
            pageIndex: page,
            pngBase64: res.diffPngBase64,
            opacity: overlayOpacity,
          });
        } else {
          onDiffOverlayChange(null);
        }
      })
      .catch(() => {
        if (seq === renderSeq) onDiffOverlayChange(null);
      });
  });

  $effect(() => {
    const op = overlayOpacity;
    if (lastOverlayPng && lastOverlayPage >= 0) {
      onDiffOverlayChange({
        pageIndex: lastOverlayPage,
        pngBase64: lastOverlayPng,
        opacity: op,
      });
    }
  });

  function stepChangedPage(delta: -1 | 1) {
    if (!summary || summary.changedPages.length === 0) return;
    const list = summary.changedPages;
    let idx = list.indexOf(currentPage);
    if (idx < 0) {
      idx = delta > 0 ? 0 : list.length - 1;
    } else {
      idx = (idx + delta + list.length) % list.length;
    }
    onSyncPage(list[idx]);
  }
</script>

<div
  dir={isRtl ? 'rtl' : 'ltr'}
  class="shrink-0 px-3 py-1.5 border-b flex flex-wrap items-center justify-between gap-2 text-[11px]"
  style="background-color: var(--pin-surface); border-color: var(--pin-border-subtle); color: var(--pin-text);"
>
  <div class="flex items-center gap-2 min-w-0">
    <span class="inline-flex items-center gap-1 font-semibold" style="color: var(--pin-accent-text);">
      <Icon name="diff" size={12} />
      <span>{strings.pdfDiffToggleBtn}</span>
    </span>

    {#if loadingSummary}
      <span class="opacity-75">{strings.pdfDiffAnalyzing}</span>
    {:else if errorText}
      <span style="color: var(--pin-danger);">{errorText}</span>
    {:else if summary}
      {#if summary.changedPages.length === 0}
        <span class="px-2 py-0.5 rounded font-medium" style="background-color: var(--pin-accent-soft); color: var(--pin-accent-text);">
          {strings.pdfDiffIdentical}
        </span>
      {:else}
        <span class="px-2 py-0.5 rounded font-semibold" style="background-color: rgba(236,72,153,0.16); color: #ec4899;">
          {strings.pdfDiffChangedSummary(summary.changedPages.length, summary.comparedPages)}
        </span>
        {#if summary.pageDiffPercents[currentPage] !== undefined}
          <span class="mono-data opacity-80">
            {strings.pdfDiffPagePct(summary.pageDiffPercents[currentPage])}
          </span>
        {/if}
      {/if}
    {/if}
  </div>

  <div class="flex items-center gap-2 shrink-0">
    {#if summary && summary.changedPages.length > 0}
      <button
        type="button"
        onclick={() => stepChangedPage(-1)}
        title={strings.pdfDiffPrevBtn}
        class="h-6 px-2 text-[10.5px] pin-btn-surface"
      >
        {strings.pdfDiffPrevBtn}
      </button>
      <button
        type="button"
        onclick={() => stepChangedPage(1)}
        title={strings.pdfDiffNextBtn}
        class="h-6 px-2 text-[10.5px] pin-btn-surface"
      >
        {strings.pdfDiffNextBtn}
      </button>
    {/if}

    <label class="inline-flex items-center gap-1 mono-data text-[10px]">
      <span class="opacity-75">{strings.pdfDiffOpacityLabel}</span>
      <input
        type="range"
        min="0.2"
        max="1"
        step="0.05"
        bind:value={overlayOpacity}
        class="w-16 accent-[#ec4899] cursor-pointer"
      />
      <span class="w-7">{Math.round(overlayOpacity * 100)}%</span>
    </label>

    <button
      type="button"
      aria-label={strings.close}
      onclick={() => {
        onDiffOverlayChange(null);
        onClose();
      }}
      class="w-6 h-6 pin-btn-ghost"
    >
      <Icon name="close" size={11} />
    </button>
  </div>
</div>
