<script lang="ts">
  import { untrack } from 'svelte';
  import type { UiStrings } from '../i18n';
  import { commentRect, cssColor } from '../pdfPlaces';
  import type { PdfEditSession } from '../stores/pdfEdit.svelte';
  import type { PageRect, PdfAnnotation, PdfEditOp } from '../types';

  interface Props {
    session: PdfEditSession;
    page: number;
    /** The page as displayed, in points. */
    widthPt: number;
    heightPt: number;
    displayW: number;
    comments: PdfAnnotation[];
    strings: UiStrings;
    isRtl: boolean;
    onEdit: (op: PdfEditOp) => void;
    onTypingFocusChange?: (focused: boolean) => void;
  }

  let {
    session,
    page,
    widthPt,
    heightPt,
    displayW,
    comments,
    strings,
    isRtl,
    onEdit,
    onTypingFocusChange,
  }: Props = $props();

  const PEN_WIDTH_PT = 2;
  const TEXT_SIZE_PT = 14;
  const DEFAULT_BOX_WIDTH = 0.4;
  /** A shorter drag is a click. */
  const MIN_DRAG = 0.02;
  /** The same for a box to redact, in points: it may be as small as a letter. */
  const MIN_BOX_PT = 2;

  let layer = $state<HTMLDivElement | null>(null);
  let stroke = $state.raw<[number, number][]>([]);
  let dragFrom = $state.raw<[number, number] | null>(null);
  let dragTo = $state.raw<[number, number] | null>(null);
  let typing = $state.raw<{ kind: 'textBox' | 'note'; rect: [number, number, number, number] } | null>(null);
  let text = $state('');

  let scale = $derived(displayW / Math.max(1, widthPt));
  let ink = $derived(cssColor(session.inkColor));
  let placing = $derived(['draw', 'textBox', 'note', 'redact'].includes(session.tool));
  let pending = $derived(session.pending.filter((op) => 'page' in op && op.page === page));
  let dragWidth = $derived.by(() => {
    if (!dragFrom || !dragTo || session.tool !== 'textBox') return null;
    const x = Math.min(dragFrom[0], dragTo[0]);
    const width = Math.abs(dragFrom[0] - dragTo[0]);
    return width >= MIN_DRAG ? { x, width } : null;
  });

  let dragBox = $derived.by((): PageRect | null => {
    if (!dragFrom || !dragTo || session.tool !== 'redact') return null;
    const [w, h] = [Math.abs(dragFrom[0] - dragTo[0]), Math.abs(dragFrom[1] - dragTo[1])];
    if (w * widthPt < MIN_BOX_PT || h * heightPt < MIN_BOX_PT) return null;
    return [Math.min(dragFrom[0], dragTo[0]), Math.min(dragFrom[1], dragTo[1]), w, h];
  });

  function place(e: PointerEvent): [number, number] {
    const box = layer?.getBoundingClientRect();
    if (!box) return [0, 0];
    const part = (v: number) => Math.max(0, Math.min(1, v));
    return [part((e.clientX - box.left) / box.width), part((e.clientY - box.top) / box.height)];
  }

  function handleDown(e: PointerEvent) {
    if (e.button !== 0 || e.target !== layer) return;
    e.preventDefault();
    // Leaving an open box keeps its text; this press only closes it.
    if (typing) {
      commitText();
      return;
    }
    layer?.setPointerCapture(e.pointerId);
    dragFrom = dragTo = place(e);
    if (session.tool === 'draw') stroke = [dragFrom];
  }

  function handleMove(e: PointerEvent) {
    if (!dragFrom) return;
    dragTo = place(e);
    if (session.tool === 'draw') {
      const last = stroke[stroke.length - 1];
      const far = Math.hypot((dragTo[0] - last[0]) * widthPt, (dragTo[1] - last[1]) * heightPt);
      if (far >= 1) stroke = [...stroke, dragTo];
    }
  }

  function handleUp() {
    const from = dragFrom;
    const dragged = dragWidth;
    const box = dragBox;
    dragFrom = dragTo = null;
    if (!from) return;
    if (session.tool === 'draw') {
      onEdit({ op: 'draw', page, strokes: [stroke], width: PEN_WIDTH_PT, color: session.inkColor });
      stroke = [];
      return;
    }
    if (session.tool === 'redact') {
      if (box) onEdit({ op: 'redact', page, rects: [box] });
      return;
    }
    text = '';
    if (session.tool === 'note') {
      typing = { kind: 'note', rect: [from[0], from[1], 0, 0] };
    } else if (session.tool === 'textBox') {
      const width = dragged?.width ?? DEFAULT_BOX_WIDTH;
      const start = dragged?.x ?? (isRtl ? from[0] - width : from[0]);
      const x = Math.max(0, Math.min(1 - width, start));
      typing = { kind: 'textBox', rect: [x, from[1], width, (TEXT_SIZE_PT * 1.2 + 6) / heightPt] };
    }
  }

  function handleCancel() {
    dragFrom = dragTo = null;
    stroke = [];
  }

  function commitText() {
    const box = typing;
    const written = text.trim();
    typing = null;
    if (!box || !written) return;
    const color = session.inkColor;
    if (box.kind === 'note') onEdit({ op: 'note', page, at: [box.rect[0], box.rect[1]], text: written, color });
    else onEdit({ op: 'textBox', page, rect: box.rect, text: written, size: TEXT_SIZE_PT, color });
  }

  // Choosing another tool keeps what was typed.
  $effect(() => {
    void session.tool;
    untrack(commitText);
  });

  function handleTextKey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      typing = null;
    } else if (e.key === 'Enter' && e.ctrlKey) {
      e.preventDefault();
      commitText();
    }
  }

  function takeFocus(node: HTMLTextAreaElement) {
    node.focus();
    onTypingFocusChange?.(true);
    return { destroy: () => onTypingFocusChange?.(false) };
  }

  function linePath(points: [number, number][]): string {
    const at = points.map(([x, y]) => `${(x * widthPt).toFixed(1)} ${(y * heightPt).toFixed(1)}`);
    return at.length === 1 ? `M${at[0]}h0.01` : `M${at.join('L')}`;
  }

  const percent = (part: number) => `${(part * 100).toFixed(3)}%`;
</script>

{#snippet blackBox([x, y, w, h]: PageRect, opacity: number)}
  <rect x={x * widthPt} y={y * heightPt} width={w * widthPt} height={h * heightPt} fill="black" {opacity} />
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  bind:this={layer}
  class="absolute inset-0 z-[12]"
  style={`pointer-events: ${placing ? 'auto' : 'none'}; touch-action: ${placing ? 'none' : 'auto'}; cursor: ${
    session.tool === 'textBox' ? 'text' : placing ? 'crosshair' : 'auto'
  };`}
  onpointerdown={handleDown}
  onpointermove={handleMove}
  onpointerup={handleUp}
  onpointercancel={handleCancel}
>
  <svg
    aria-hidden="true"
    viewBox={`0 0 ${widthPt} ${heightPt}`}
    preserveAspectRatio="none"
    class="absolute inset-0 w-full h-full pointer-events-none"
    fill="none"
    stroke-linecap="round"
    stroke-linejoin="round"
  >
    {#each pending as op, i (i)}
      {#if op.op === 'draw'}
        {#each op.strokes as points, k (k)}
          <path d={linePath(points)} stroke={cssColor(op.color)} stroke-width={op.width} />
        {/each}
      {:else if op.op === 'markup'}
        {#each op.rects as [x, y, w, h], k (k)}
          {#if op.kind === 'highlight'}
            <rect
              x={x * widthPt}
              y={y * heightPt}
              width={w * widthPt}
              height={h * heightPt}
              fill={cssColor(op.color)}
              style="mix-blend-mode: multiply;"
            />
          {:else}
            {@const at = (y + h * (op.kind === 'underline' ? 0.95 : 0.55)) * heightPt}
            <path d={`M${x * widthPt} ${at}h${w * widthPt}`} stroke={cssColor(op.color)} stroke-width="1" />
          {/if}
        {/each}
      {:else if op.op === 'redact'}
        {#each op.rects as rect, k (k)}
          {@render blackBox(rect, 1)}
        {/each}
      {/if}
    {/each}
    {#if dragBox}
      {@render blackBox(dragBox, 0.55)}
    {/if}
    {#if stroke.length > 0}
      <path d={linePath(stroke)} stroke={ink} stroke-width={PEN_WIDTH_PT} />
    {/if}
    {#if dragWidth && dragFrom}
      <rect
        x={dragWidth.x * widthPt}
        y={dragFrom[1] * heightPt}
        width={dragWidth.width * widthPt}
        height={TEXT_SIZE_PT * 1.2 + 6}
        stroke="var(--pin-accent)"
        stroke-width="1"
      />
    {/if}
  </svg>

  {#each pending as op, i (i)}
    {#if op.op === 'textBox'}
      <div
        dir="auto"
        class="absolute whitespace-pre-wrap break-words pointer-events-none"
        style={`left: ${percent(op.rect[0])}; top: ${percent(op.rect[1])}; width: ${percent(op.rect[2])}; padding: ${2 * scale}px; font-size: ${op.size * scale}px; line-height: 1.2; color: ${cssColor(op.color)};`}
      >{op.text}</div>
    {/if}
  {/each}

  {#if session.tool === 'erase' && !session.busy}
    {#each comments as comment (comment.id)}
      {@const box = commentRect(comment)}
      {@const index = comment.existingAnnotIndex}
      {#if box && index !== null && index !== undefined}
        <button
          type="button"
          aria-label={strings.pdfEdit.eraseThis}
          title={strings.pdfEdit.eraseThis}
          onclick={() => onEdit({ op: 'deleteComment', page, index })}
          class="pin-pdf-erase absolute cursor-pointer rounded-[3px] pointer-events-auto"
          style={`left: ${percent(box[0])}; top: ${percent(box[1])}; width: max(16px, ${percent(box[2])}); height: max(16px, ${percent(box[3])});`}
        ></button>
      {/if}
    {/each}
  {/if}

  {#if typing?.kind === 'textBox'}
    <!-- Wraps where the page will: the same width, size and padding. -->
    <textarea
      use:takeFocus
      bind:value={text}
      dir="auto"
      rows="1"
      aria-label={strings.pdfEdit.commands.textBox}
      placeholder={strings.pdfEdit.placeholder}
      onkeydown={handleTextKey}
      onblur={commitText}
      class="pin-pdf-type absolute resize-none focus:outline-none"
      style={`left: ${percent(typing.rect[0])}; top: ${percent(typing.rect[1])}; width: ${percent(typing.rect[2])}; padding: ${2 * scale}px; font-size: ${TEXT_SIZE_PT * scale}px; line-height: 1.2; color: ${ink};`}
    ></textarea>
  {:else if typing?.kind === 'note'}
    <div
      dir={isRtl ? 'rtl' : 'ltr'}
      class="absolute w-60 max-w-[85%] p-2 flex flex-col gap-2 text-xs pin-popover cursor-default"
      style={`left: ${percent(Math.min(0.6, typing.rect[0]))}; top: ${percent(Math.min(0.8, typing.rect[1]))};`}
    >
      <textarea
        use:takeFocus
        bind:value={text}
        dir="auto"
        rows="3"
        aria-label={strings.pdfEdit.commands.note}
        placeholder={strings.pdfEdit.placeholder}
        onkeydown={handleTextKey}
        class="w-full resize-none rounded-md border p-1.5 focus:outline-none"
        style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
      ></textarea>
      <div class="flex items-center justify-end gap-1.5">
        <button type="button" onclick={() => (typing = null)} class="h-6 px-2 pin-btn-ghost">
          {strings.cancel}
        </button>
        <button
          type="button"
          disabled={!text.trim()}
          onclick={commitText}
          class="h-6 px-2.5 rounded-md font-semibold cursor-pointer disabled:opacity-45"
          style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
        >
          {strings.pdfEdit.add}
        </button>
      </div>
    </div>
  {/if}
</div>

<style>
  .pin-pdf-erase {
    background-color: color-mix(in srgb, var(--pin-danger) 14%, transparent);
    outline: 1.5px dashed var(--pin-danger);
  }
  .pin-pdf-erase:hover,
  .pin-pdf-erase:focus-visible {
    background-color: color-mix(in srgb, var(--pin-danger) 32%, transparent);
  }
  .pin-pdf-type {
    field-sizing: content;
    min-height: 1.2em;
    background-color: rgb(255 255 255 / 0.85);
    outline: 1px solid var(--pin-accent);
  }
</style>
