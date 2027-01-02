<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { loadLanguage, resolveLocale, type Language } from '../lib/i18n';
  import { quickPreviewUrl } from '../lib/ipc';
  import type { QuickTarget, QuickView } from '../lib/types';

  // Same box and preview circle as DIAMETER and CENTER_SHARE in src-tauri/src/quick.rs.
  const C = 170;
  const EDGE = 165;
  const INNER = 94;
  const LABEL = 129.5;
  // The green highlight: inset from the ring, with its corners rounded by a stroke this thick.
  const ROUND = 8;
  const HIGHLIGHT_OUTER = 161 - ROUND;
  const HIGHLIGHT_INNER = 98 + ROUND;
  const TOP = -Math.PI / 2;
  // Half the angle of cancel (top) and the bin (bottom); the same as FIXED in quick.rs.
  const FIXED = Math.PI / 8;
  // Percent of the circle that the progress band may use beside the cancel button.
  const ROOM = 100 * (1 - FIXED / Math.PI);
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
    docx: 'Word',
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

  let { firstLanguage }: { firstLanguage: Language } = $props();

  let language = $state.raw(untrack(() => firstLanguage));
  let view = $state<QuickView | null>(null);
  let previewing = $state(false);
  let pointerInside = $state(false);
  let wheel = $state<HTMLElement>();
  // The highlighted slot, and how far the highlight has turned to reach it. It keeps counting past
  // a full turn, so that it always takes the short way round.
  let hot = $state<number | null>(null);
  let turn = $state(0);
  let appearing = $state(true);

  interface Action {
    key: string;
    label: string;
    /** Spoken name, also shown in the middle while a format is being chosen. */
    name: string;
    /** The add-on a locked format waits for. */
    hint?: string;
    look?: 'locked' | 'cancel' | 'trash' | 'danger';
    run: () => void;
  }

  /** An action with its place on the ring, in radians clockwise from the top. */
  interface Slot extends Action {
    middle: number;
    width: number;
  }

  const wantedLocale = $derived(view ? resolveLocale(view.language) : null);
  const locale = $derived(language.locale);
  const t = $derived(language.strings);
  const choosing = $derived(view?.phase.kind === 'choose');
  const viewId = $derived(view?.id);

  /** Down the right side, then up the left; `zone_at` in quick.rs reads the ring the same way. */
  function arrange(actions: Action[], bottom: number): Slot[] {
    const right = Math.ceil(actions.length / 2);
    return actions.map((action, i) => {
      const onRight = i < right;
      const width = (Math.PI - FIXED - bottom) / (onRight ? right : actions.length - right);
      const start = onRight ? FIXED : Math.PI + bottom;
      return { ...action, width, middle: start + ((onRight ? i : i - right) + 0.5) * width };
    });
  }

  /** What the ring offers now: formats at first, then what to do with the result. */
  const slots = $derived.by((): Slot[] => {
    if (!view) return [];
    const cancel: Slot = {
      key: 'cancel',
      label: '',
      name: view.phase.kind === 'choose' ? t.quickLeave : view.phase.kind === 'busy' ? t.cancel : t.close,
      look: 'cancel',
      run: close,
      middle: 0,
      width: 2 * FIXED,
    };
    if (view.phase.kind === 'choose') {
      const formats = view.segments.map(
        ({ target, needsPack }): Action => ({
          key: target,
          label: LABELS[target],
          name: needsPack ? t.quickNeedsPack(LABELS[target], needsPack) : t.quickConvertTo(LABELS[target]),
          look: needsPack ? 'locked' : undefined,
          hint: needsPack ? t.quickPacks[needsPack] : undefined,
          run: () => convert(target),
        }),
      );
      const trash: Slot = {
        key: 'trash',
        label: '',
        name: t.quickTrash,
        look: 'trash',
        run: () => bin('ask'),
        middle: Math.PI,
        width: 2 * FIXED,
      };
      return [...arrange(formats, FIXED), trash, cancel];
    }
    if (view.phase.kind === 'confirm') {
      const answers: Action[] = [
        { key: 'move', label: t.quickTrashYes, name: t.quickTrashYes, look: 'danger', run: () => bin('move') },
        { key: 'keep', label: t.quickTrashNo, name: t.quickTrashNo, run: () => bin('keep') },
      ];
      return [...arrange(answers, 0), cancel];
    }
    if (view.phase.kind === 'done') {
      const next: Action[] = [
        { key: 'open', label: t.quickOpen, name: t.quickOpen, run: () => result(false) },
        { key: 'reveal', label: t.quickReveal, name: t.quickReveal, run: () => result(true) },
      ];
      return [...arrange(next, 0), cancel];
    }
    return [cancel];
  });
  /** Neighbours share an edge, which must be drawn once. */
  const borders = $derived.by(() => {
    if (view?.phase.kind === 'busy') return [];
    const turn = 2 * Math.PI;
    const sides = slots.flatMap((s) => [s.middle - s.width / 2, s.middle + s.width / 2]);
    return [...new Set(sides.map((a) => Number(((a + turn) % turn).toFixed(4))))];
  });
  const aim = $derived(hot === null ? undefined : slots[hot]);
  // Stays behind while the highlight fades, so that it does not change shape on its way out.
  let shape = $state<{ width: number; look: Action['look'] }>({ width: 1, look: undefined });

  function at(r: number, a: number): string {
    return `${(C + r * Math.cos(a)).toFixed(2)} ${(C + r * Math.sin(a)).toFixed(2)}`;
  }

  /** A slot this wide at the top of the ring; `gap` is the space left on either side of it. */
  function wedge(width: number, outer: number, inner: number, gap: number): string {
    const o = width / 2 - Math.asin(gap / outer);
    const i = width / 2 - Math.asin(gap / inner);
    return `M${at(outer, TOP - o)}A${outer} ${outer} 0 0 1 ${at(outer, TOP + o)}L${at(inner, TOP + i)}A${inner} ${inner} 0 0 0 ${at(inner, TOP - i)}Z`;
  }

  function degrees(angle: number): number {
    return (angle * 180) / Math.PI;
  }

  /** A label too long for the ring goes on two lines. */
  function lines(label: string): string[] {
    const cut = label.lastIndexOf(' ');
    return cut < 0 ? [label] : [label.slice(0, cut), label.slice(cut + 1)];
  }

  function point(next: number | null) {
    const slot = next === null ? undefined : slots[next];
    if (slot) {
      const to = degrees(slot.middle);
      appearing = hot === null;
      turn = appearing ? to : turn + ((((to - turn) % 360) + 540) % 360) - 180;
      shape = { width: slot.width, look: slot.look };
    }
    hot = next;
  }

  function pointAtZone(zone: QuickView['hover']) {
    if (zone === null) return point(null);
    const key = typeof zone === 'string' ? zone : view?.segments[zone.segment]?.target;
    const found = slots.findIndex((slot) => slot.key === key);
    point(found < 0 ? null : found);
  }

  function bin(step: 'ask' | 'keep' | 'move') {
    void invoke('quick_trash', { step });
  }

  function result(reveal: boolean) {
    void invoke('quick_result', { reveal });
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
    const wanted = wantedLocale;
    if (!wanted || wanted === locale) return;
    void loadLanguage(wanted).then((next) => {
      if (wanted === wantedLocale) language = next;
    });
  });

  $effect(() => {
    document.documentElement.lang = locale;
    document.documentElement.dir = locale === 'ar' ? 'rtl' : 'ltr';
  });

  // The window comes up in one step, so the page itself plays the entrance.
  $effect(() => {
    if (viewId === undefined || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    wheel?.animate([{ transform: 'scale(0.94)' }, {}], {
      duration: 90,
      easing: 'cubic-bezier(0.2, 0.8, 0.3, 1)',
    });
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
      const other = next.id !== view?.id || next.phase.kind !== view?.phase.kind;
      const moved = JSON.stringify(next.hover) !== JSON.stringify(view?.hover ?? null);
      view = next;
      if (other) hot = null;
      if (moved || (other && next.hover !== null)) pointAtZone(next.hover);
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
  <main
    bind:this={wheel}
    class:dark={view.dark}
    onpointerenter={() => (pointerInside = true)}
    onpointerleave={() => (pointerInside = false)}
  >
    <svg viewBox="0 0 340 340" aria-label={t.quickWheelTitle}>
      <circle class="surface" cx={C} cy={C} r={EDGE} />
      <circle class="middle" cx={C} cy={C} r={INNER} />
      {#if view.phase.kind === 'busy'}
        <g transform="rotate({degrees(FIXED) - 90} {C} {C})">
          <circle class="track" cx={C} cy={C} r={LABEL} pathLength="100" stroke-dasharray="{ROOM} 100" />
          <circle
            class="progress"
            class:waiting={view.phase.percent === 0}
            cx={C}
            cy={C}
            r={LABEL}
            pathLength="100"
            stroke-dasharray="{ROOM * Math.max(view.phase.percent / 100, 0.1)} 100"
          />
        </g>
      {/if}
      <path
        class={['highlight', shape.look, { on: hot !== null, appearing }]}
        stroke-width={2 * ROUND}
        style:transform="rotate({turn}deg)"
        style:d="path('{wedge(shape.width, HIGHLIGHT_OUTER, HIGHLIGHT_INNER, 2 + ROUND)}')"
      />
      {#each borders as side (side)}
        <path class="divider" d="M{at(108, TOP + side)}L{at(151, TOP + side)}" />
      {/each}
      {#each slots as slot, i (slot.key)}
        {@const x = C + LABEL * Math.sin(slot.middle)}
        {@const y = C - LABEL * Math.cos(slot.middle)}
        <g
          class={['slot', slot.look, { hot: hot === i }]}
          role="button"
          tabindex="0"
          aria-label={slot.name}
          onpointerenter={() => point(i)}
          onpointerleave={() => point(null)}
          onfocus={() => point(i)}
          onblur={() => point(null)}
          onclick={(ev) => {
            // The second half of a double click must not press what has just appeared here.
            if (ev.detail < 2) slot.run();
          }}
          onkeydown={(ev) => {
            if (ev.key === 'Enter' || ev.key === ' ') slot.run();
          }}
        >
          <path
            class="hit"
            d={wedge(slot.width, EDGE, INNER, 0)}
            transform="rotate({degrees(slot.middle)} {C} {C})"
          />
          {#if slot.look === 'cancel'}
            <path class="icon" d="M{x - 8} {y - 8}l16 16m0-16l-16 16" />
          {:else if slot.look === 'trash'}
            <path
              class="icon"
              d="M{x - 10} {y - 6}h20M{x - 4} {y - 6}v-4h8v4M{x - 7.5} {y - 6}l1.2 16h12.6l1.2-16M{x - 2.5} {y - 1}v6.5M{x + 2.5} {y - 1}v6.5"
            />
          {:else}
            {@const [first, second] = lines(slot.label)}
            {@const hint = slot.hint}
            <text class:small={second !== undefined} {x} y={y + (second ? -3 : hint ? 1 : 6)}>{first}</text>
            {#if second}<text class="small" {x} y={y + 15}>{second}</text>{/if}
            {#if hint}<text class="hint" {x} y={y + 16}>{hint}</text>{/if}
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
        {#if aim}
          <span class={['name', 'aim', aim.look]}>{aim.look === 'locked' ? aim.label : aim.name}</span>
        {:else}
          <span class="name" title={view.name}><bdi>{view.name}</bdi></span>
        {/if}
        {#if view.count > 1}<span class="more">{t.quickMoreFiles(view.count - 1)}</span>{/if}
      {:else if view.phase.kind === 'confirm'}
        <strong>{t.quickTrashAsk}</strong>
        <span class="name" title={view.name}><bdi>{view.name}</bdi></span>
        {#if view.count > 1}<span class="more">{t.quickMoreFiles(view.count - 1)}</span>{/if}
      {:else if view.phase.kind === 'busy'}
        {#if view.phase.percent > 0}<span class="percent" dir="ltr">{view.phase.percent}%</span>{/if}
        <span class="muted">{t.quickConverting(view.chosen ? LABELS[view.chosen] : '')}</span>
      {:else if view.phase.kind === 'done'}
        <svg class="sign" viewBox="0 0 46 40" aria-hidden="true">
          {#if view.phase.nameless}
            <path class="warning" d="M23 6 39 34H7ZM23 16v8M23 28.5v.5" />
          {:else}
            <path class="tick" d="M9 21 19 31 37 10" />
          {/if}
        </svg>
        <strong>{t.quickDone}</strong>
        <!-- Both notes below fill the circle. -->
        {#if !view.phase.nameless || !view.phase.redrawn}
          <span class="name" title={view.phase.name}>
            <bdi>{view.count > 1 ? t.quickFilesDone(view.phase.name) : view.phase.name}</bdi>
          </span>
        {/if}
        {#if view.phase.nameless}<span class="reason">{t.quickLettersMissing}</span>{/if}
        {#if view.phase.redrawn}<span class="reason">{t.quickDigitsCorrected(view.phase.redrawn)}</span>{/if}
      {:else if view.phase.kind === 'failed'}
        <svg class="sign" viewBox="0 0 46 40" aria-hidden="true">
          <path class="warning" d="M23 6 39 34H7ZM23 16v8M23 28.5v.5" />
        </svg>
        <strong>{t.quickFailed}</strong>
        <span class="reason">{failureText(view.phase.reason)}</span>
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
    user-select: none;
  }

  /* The --surface colours are also SURFACE_COLORS in crates/overlay-os/src/drag_windows.rs. */
  main {
    --surface: #ffffff;
    --middle: #f2f2f5;
    --line: rgb(0 0 0 / 0.13);
    --edge: rgb(0 0 0 / 0.24);
    --quiet: rgb(0 0 0 / 0.07);
    --quiet-hover: rgb(0 0 0 / 0.12);
    --text: #18181b;
    --muted: #52525b;
    --locked: #6e6e78;
    --accent: #047857;
    --on-accent: #ffffff;
    --warning: #b45309;
    --danger: #dc2626;
    --danger-text: #b91c1c;
    --neutral: #52525b;
    position: relative;
    width: 100vw;
    height: 100vh;
    color: var(--text);
  }

  main.dark {
    --surface: #232327;
    --middle: #1b1b1e;
    --line: rgb(255 255 255 / 0.16);
    --edge: rgb(255 255 255 / 0.24);
    --quiet: rgb(255 255 255 / 0.09);
    --quiet-hover: rgb(255 255 255 / 0.15);
    --text: #ededf0;
    --muted: #a1a1aa;
    --locked: #91919c;
    --accent: #10b981;
    --on-accent: #032217;
    --warning: #f59e0b;
    --danger: #e11d48;
    --danger-text: #fb7185;
    --neutral: #5b5b66;
  }

  svg {
    display: block;
    width: 100%;
    height: 100%;
  }

  /* The window is cut to a circle just outside the edge, so the shadow has to stay this small. */
  .surface {
    fill: var(--surface);
    stroke: var(--edge);
    filter: drop-shadow(0 0 2px rgb(0 0 0 / 0.35));
  }

  .middle {
    fill: var(--middle);
  }

  .divider {
    stroke: var(--line);
    pointer-events: none;
  }

  .highlight {
    fill: var(--accent);
    stroke: var(--accent);
    stroke-linejoin: round;
    opacity: 0;
    pointer-events: none;
    transform-origin: 170px 170px;
    transition:
      d 0.14s cubic-bezier(0.2, 0.8, 0.3, 1),
      fill 0.14s,
      stroke 0.14s,
      transform 0.14s cubic-bezier(0.2, 0.8, 0.3, 1),
      opacity 0.08s;
  }

  .highlight.cancel {
    fill: var(--neutral);
    stroke: var(--neutral);
  }

  .highlight.trash,
  .highlight.danger {
    fill: var(--danger);
    stroke: var(--danger);
  }

  .highlight.on {
    opacity: 1;
  }

  .highlight.appearing {
    transition-property: opacity;
  }

  .track,
  .progress {
    fill: none;
    stroke: var(--quiet);
    stroke-width: 59;
  }

  .progress {
    stroke: var(--accent);
    transition: stroke-dasharray 0.2s linear;
  }

  .progress.waiting {
    animation: waiting 1.4s ease-in-out infinite alternate;
  }

  @keyframes waiting {
    to {
      opacity: 0.55;
    }
  }

  .slot {
    cursor: pointer;
    outline: none;
  }

  .hit {
    fill: transparent;
  }

  .slot:focus-visible .hit {
    stroke: var(--text);
    stroke-width: 2;
  }

  .slot text {
    fill: var(--text);
    font-size: 16px;
    font-weight: 600;
    text-anchor: middle;
    pointer-events: none;
    transition: fill 0.09s;
  }

  .slot .small {
    font-size: 14px;
  }

  .icon {
    fill: none;
    stroke: var(--muted);
    stroke-width: 2.2;
    stroke-linecap: round;
    stroke-linejoin: round;
    pointer-events: none;
    transition: stroke 0.09s;
  }

  .slot.hot .icon {
    stroke: #fff;
  }

  .slot .hint {
    fill: var(--muted);
    font-size: 10.5px;
    font-weight: 400;
  }

  .slot.locked text {
    fill: var(--locked);
  }

  .slot.hot text {
    fill: var(--on-accent);
  }

  .slot.hot.danger text {
    fill: #fff;
  }

  .center {
    position: absolute;
    inset: 22.4%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 8px;
    box-sizing: border-box;
    border-radius: 50%;
    text-align: center;
    overflow: hidden;
  }

  img {
    max-width: 124px;
    max-height: 112px;
    border-radius: 3px;
    background: #fff;
    box-shadow:
      0 1px 2px rgb(0 0 0 / 0.25),
      0 5px 14px rgb(0 0 0 / 0.16);
  }

  pre {
    width: 130px;
    max-height: 100px;
    margin: 0;
    padding: 6px 7px;
    box-sizing: border-box;
    overflow: hidden;
    border-radius: 3px;
    background: #fff;
    color: #1b1d21;
    box-shadow:
      0 1px 2px rgb(0 0 0 / 0.25),
      0 5px 14px rgb(0 0 0 / 0.16);
    font: 7px/1.5 'Segoe UI', sans-serif;
    text-align: start;
  }

  .badge {
    display: grid;
    place-items: center;
    min-width: 62px;
    height: 72px;
    padding: 0 6px;
    box-sizing: border-box;
    border-radius: 6px 20px 6px 6px;
    background: #2f5fa8;
    color: #fff;
    font-size: 15px;
    font-weight: 700;
  }

  .name {
    max-width: 146px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .name.aim {
    color: var(--accent);
    font-weight: 600;
  }

  .name.aim.cancel {
    color: var(--muted);
  }

  .name.aim.trash {
    color: var(--danger-text);
  }

  .more {
    font-size: 11px;
    color: var(--muted);
    margin-top: -5px;
  }

  .percent {
    font-size: 34px;
    font-weight: 600;
    line-height: 1.1;
    font-variant-numeric: tabular-nums;
  }

  .muted {
    color: var(--muted);
  }

  .reason {
    max-width: 144px;
    font-size: 12px;
    color: var(--muted);
  }

  .sign {
    width: 46px;
    height: 40px;
    flex-shrink: 0;
    fill: none;
    stroke-width: 3.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .tick {
    stroke: var(--accent);
    stroke-dasharray: 44;
    animation: tick 0.26s cubic-bezier(0.3, 0.7, 0.3, 1);
  }

  @keyframes tick {
    from {
      stroke-dashoffset: 44;
    }
  }

  .warning {
    stroke: var(--warning);
  }

  button {
    font: inherit;
    border: 0;
    border-radius: 7px;
    padding: 4px 14px;
    background: var(--quiet);
    color: inherit;
    cursor: pointer;
    flex-shrink: 0;
  }

  button:hover:not(:disabled) {
    background: var(--quiet-hover);
  }

  button:disabled {
    opacity: 0.6;
    cursor: default;
  }

  button:focus-visible {
    outline: 2px solid var(--text);
    outline-offset: 1px;
  }

  @media (prefers-reduced-motion: reduce) {
    .highlight,
    .progress,
    .slot text {
      transition: none;
    }

    .progress.waiting,
    .tick {
      animation: none;
    }
  }
</style>
