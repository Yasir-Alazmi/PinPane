<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { getStrings, resolveLocale } from '../lib/i18n';
  import { quickPreviewUrl } from '../lib/ipc';
  import type { QuickTarget, QuickView } from '../lib/types';

  // Same box and preview circle as DIAMETER and CENTER_SHARE in src-tauri/src/quick.rs.
  const C = 170;
  const OUTER = 164;
  const INNER = 94;
  const CLOSE_DONE_MS = 8000;

  const LABELS: Record<QuickTarget, string> = {
    pdf: 'PDF',
    png: 'PNG',
    jpg: 'JPG',
    webp: 'WebP',
    tiff: 'TIFF',
    bmp: 'BMP',
    gif: 'GIF',
    ico: 'ICO',
    txt: 'TXT',
    csv: 'CSV',
    tsv: 'TSV',
    xlsx: 'Excel',
    markdown: 'MD',
    html: 'HTML',
    json: 'JSON',
    yaml: 'YAML',
    toml: 'TOML',
    mp3: 'MP3',
    m4a: 'M4A',
    wav: 'WAV',
    flac: 'FLAC',
    wma: 'WMA',
    mp4: 'MP4',
    wmv: 'WMV',
  };

  let view = $state<QuickView | null>(null);
  let previewing = $state(false);
  let pointerInside = $state(false);

  const locale = $derived(resolveLocale(view?.language ?? 'ar'));
  const t = $derived(getStrings(locale));
  const choosing = $derived(view?.phase.kind === 'choose');

  function at(r: number, a: number): string {
    return `${(C + r * Math.cos(a)).toFixed(2)} ${(C + r * Math.sin(a)).toFixed(2)}`;
  }

  function wedge(i: number, n: number): { path: string; x: number; y: number } {
    const w = (2 * Math.PI) / n;
    const mid = -Math.PI / 2 + i * w;
    // A full circle has no arc of its own, so a lone segment stops a hair short.
    const half = Math.min(w / 2, Math.PI - 0.0005);
    const [a, b] = [mid - half, mid + half];
    const large = b - a > Math.PI ? 1 : 0;
    const mr = (OUTER + INNER) / 2;
    return {
      path: `M${at(OUTER, a)}A${OUTER} ${OUTER} 0 ${large} 1 ${at(OUTER, b)}L${at(INNER, b)}A${INNER} ${INNER} 0 ${large} 0 ${at(INNER, a)}Z`,
      x: C + mr * Math.cos(mid),
      y: C + mr * Math.sin(mid),
    };
  }

  function convert(target: QuickTarget) {
    if (choosing) void invoke('quick_convert', { target });
  }

  function close() {
    void invoke('quick_close');
  }

  function failureText(reason: string): string {
    if (reason.includes('PDF_PASSWORD_REQUIRED')) return t.quickErrorPassword;
    if (reason.includes('NO_TEXT_IN_DOCUMENT')) return t.quickErrorNoText;
    if (reason.includes('exceed the Excel limit')) return t.quickErrorTooLarge;
    if (reason.includes('TOO_LONG_TO_PRINT')) return t.quickErrorTooLong;
    if (reason.includes('NOT_A_TABLE')) return t.quickErrorNotTable;
    if (reason.includes('NOT_FOR_TOML')) return t.quickErrorToml;
    if (reason.includes('CODEC_MISSING')) return t.quickErrorCodec;
    return t.quickErrorGeneric;
  }

  function onKeydown(ev: KeyboardEvent) {
    if (ev.key === 'Escape') {
      close();
      return;
    }
    const segment = view?.segments[Number(ev.key) - 1];
    if (segment) convert(segment.target);
  }

  $effect(() => {
    document.documentElement.lang = locale;
    document.documentElement.dir = locale === 'ar' ? 'rtl' : 'ltr';
  });

  $effect(() => {
    const over = view?.phase.kind === 'done' || view?.phase.kind === 'failed';
    if (!over || pointerInside) return;
    const timer = setTimeout(close, CLOSE_DONE_MS);
    return () => clearTimeout(timer);
  });

  onMount(() => {
    const apply = (next: QuickView | null) => {
      // The first answer may arrive after a newer event.
      if (!next || (view && next.id < view.id)) return;
      if (next.id !== view?.id || next.preview.kind !== 'office') previewing = false;
      view = next;
    };
    const unlisten = listen<QuickView>('quick://view', (ev) => apply(ev.payload));
    void unlisten.then(() => invoke<QuickView | null>('quick_view')).then((first) => {
      if (!view) apply(first);
    });
    return () => void unlisten.then((fn) => fn());
  });
</script>

<svelte:window onkeydown={onKeydown} />

{#if view}
  <main onpointerenter={() => (pointerInside = true)} onpointerleave={() => (pointerInside = false)}>
    <svg viewBox="0 0 340 340" aria-label={t.quickWheelTitle}>
      {#if view.segments.length === 0}
        <circle class="ring" cx={C} cy={C} r={(OUTER + INNER) / 2} />
      {/if}
      {#each view.segments as segment, i (segment.target)}
        {@const w = wedge(i, view.segments.length)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <g
          class="segment"
          class:hover={view.hover === i}
          class:off={!choosing}
          class:locked={segment.needsPack}
          role="button"
          tabindex={choosing ? 0 : -1}
          aria-disabled={!choosing}
          aria-label={segment.needsPack
            ? t.quickNeedsPack(LABELS[segment.target])
            : t.quickConvertTo(LABELS[segment.target])}
          onclick={() => convert(segment.target)}
          onkeydown={(ev) => {
            if (ev.key === 'Enter' || ev.key === ' ') convert(segment.target);
          }}
        >
          <path d={w.path} />
          <text x={w.x} y={w.y + 6}>{LABELS[segment.target]}</text>
          {#if segment.needsPack}
            <text class="hint" x={w.x} y={w.y + 23}>{t.quickOfficePack}</text>
          {/if}
        </g>
      {/each}
    </svg>

    <section class="center" aria-live="polite">
      {#if view.phase.kind === 'choose'}
        {#if view.preview.kind === 'image'}
          <img src={quickPreviewUrl(view.id)} alt="" />
        {:else if view.preview.kind === 'text'}
          <pre dir="auto">{view.preview.text}</pre>
        {:else}
          <span class="badge">{view.badge}</span>
          {#if view.preview.kind === 'locked'}
            <span>{t.quickLocked}</span>
          {:else if view.preview.kind === 'cloud'}
            <span>{t.quickCloudOnly}</span>
          {:else if view.preview.kind === 'office'}
            <button
              type="button"
              disabled={previewing}
              onclick={() => {
                previewing = true;
                void invoke('quick_office_preview');
              }}
            >
              {previewing ? t.quickPreviewing : t.quickPreview}
            </button>
          {/if}
        {/if}
        <span class="name" title={view.name}><bdi>{view.name}</bdi></span>
        {#if view.count > 1}<span class="more">{t.quickMoreFiles(view.count - 1)}</span>{/if}
      {:else if view.phase.kind === 'busy'}
        <span class="name"><bdi>{view.name}</bdi></span>
        <span>{t.quickConverting}</span>
        <progress max="100" value={view.phase.percent} aria-label={t.quickConverting}></progress>
        <button type="button" class="quiet" onclick={close}>{t.cancel}</button>
      {:else if view.phase.kind === 'done'}
        <strong>{t.quickDone}</strong>
        <span class="name" title={view.phase.name}>
          <bdi>{view.count > 1 ? t.quickFilesDone(view.phase.name) : view.phase.name}</bdi>
        </span>
        <button type="button" onclick={() => void invoke('quick_result', { reveal: false })}>
          {t.quickOpen}
        </button>
        <button
          type="button"
          class="quiet"
          onclick={() => void invoke('quick_result', { reveal: true })}
        >
          {t.quickReveal}
        </button>
      {:else}
        <strong>{t.quickFailed}</strong>
        <span class="reason">{failureText(view.phase.reason)}</span>
        <button type="button" class="quiet" onclick={close}>{t.close}</button>
      {/if}
    </section>
  </main>
{/if}

<style>
  :global(html, body) {
    margin: 0;
    height: 100%;
    overflow: hidden;
    background: transparent;
    font: 13px/1.45 'IBM Plex Sans Arabic', 'Segoe UI Variable', 'Segoe UI', system-ui, sans-serif;
    color: #f1f2f3;
    user-select: none;
  }

  main {
    position: relative;
    width: 100vw;
    height: 100vh;
  }

  svg {
    display: block;
    width: 100%;
    height: 100%;
  }

  .ring {
    fill: none;
    stroke: #232326;
    stroke-width: 70;
  }

  .segment {
    cursor: pointer;
    outline: none;
  }

  .segment path {
    fill: #232326;
    stroke: #5b5e66;
    stroke-width: 1.5;
    transition: fill 0.1s;
  }

  .segment text {
    fill: #f1f2f3;
    font-size: 16px;
    font-weight: 600;
    text-anchor: middle;
    pointer-events: none;
  }

  .segment .hint {
    fill: #c3c6cc;
    font-size: 10.5px;
    font-weight: 400;
  }

  .segment.hover path,
  .segment:not(.off):hover path {
    fill: #0b7a55;
  }

  .segment:focus-visible path {
    fill: #0b7a55;
    stroke: #fff;
    stroke-width: 3;
  }

  .segment.locked path {
    fill: #35363b;
  }

  .segment.off {
    cursor: default;
  }

  .segment.off text {
    fill: #aeb2b8;
  }

  .center {
    position: absolute;
    inset: 22.2%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 5px;
    padding: 12px;
    box-sizing: border-box;
    border-radius: 50%;
    background: #19191b;
    text-align: center;
    overflow: hidden;
  }

  img {
    max-width: 108px;
    max-height: 104px;
    border-radius: 2px;
    background: #fff;
  }

  pre {
    width: 124px;
    max-height: 96px;
    margin: 0;
    padding: 5px 6px;
    box-sizing: border-box;
    overflow: hidden;
    border-radius: 3px;
    background: #fff;
    color: #1b1d21;
    font: 7px/1.5 'Segoe UI', sans-serif;
    text-align: start;
  }

  .badge {
    padding: 12px 10px;
    border-radius: 6px;
    background: #2f5fa8;
    font-weight: 700;
  }

  .name {
    max-width: 132px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .more {
    font-size: 11px;
    color: #c3c6cc;
    margin-top: -4px;
  }

  .reason {
    font-size: 12px;
  }

  progress {
    width: 112px;
    height: 6px;
    accent-color: #0e9f6e;
  }

  button {
    font: inherit;
    border: 0;
    border-radius: 6px;
    padding: 3px 12px;
    background: #0b7a55;
    color: #fff;
    cursor: pointer;
    flex-shrink: 0;
  }

  button:hover:not(:disabled) {
    background: #096848;
  }

  button.quiet {
    background: #3a3b40;
  }

  button.quiet:hover {
    background: #4a4b51;
  }

  button:disabled {
    opacity: 0.6;
    cursor: default;
  }

  button:focus-visible {
    outline: 2px solid #fff;
    outline-offset: 1px;
  }

  @media (prefers-reduced-motion: reduce) {
    .segment path {
      transition: none;
    }
  }
</style>
