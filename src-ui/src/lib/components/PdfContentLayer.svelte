<script lang="ts">
  import type { UiStrings } from '../i18n';
  import { pdfPageContent } from '../ipc';
  import type { PageRect, PdfEditOp, PdfPageContent } from '../types';
  import Icon from './Icon.svelte';

  interface Props {
    docId: string;
    page: number;
    /** Goes up when the page changes: what is on it has to be read again. */
    revision: number;
    /** CSS pixels in a point. */
    scale: number;
    busy: boolean;
    strings: UiStrings;
    /** The last change made to the document, if any. */
    lastEdit: PdfEditOp | undefined;
    onEdit: (op: PdfEditOp) => void;
    onTypingFocusChange?: (focused: boolean) => void;
  }

  let { docId, page, revision, scale, busy, strings, lastEdit, onEdit, onTypingFocusChange }: Props = $props();

  /** An arrow key moves a picture this far, as a part of the page. */
  const NUDGE = 0.005;
  const SMALLEST = 0.01;

  let layer = $state<HTMLDivElement | null>(null);
  let content = $state.raw<PdfPageContent>({ texts: [], images: [] });
  let typing = $state.raw<PdfPageContent['texts'][number] | null>(null);
  let text = $state('');
  let picked = $state<number | null>(null);
  let drag = $state.raw<{ grab: 'body' | 'corner'; from: [number, number]; to: PageRect } | null>(null);

  $effect(() => {
    void revision;
    let isCurrent = true;
    picked = null;
    drag = null;
    pdfPageContent(docId, page)
      .catch(() => ({ texts: [], images: [] }))
      .then((found) => {
        if (!isCurrent) return;
        content = found;
        picked = justPlaced(found.images);
        // An earlier change was shown while the user was already typing in another line.
        const open = typing;
        typing =
          (open &&
            found.texts.find(
              (t) => t.text === open.text && Math.abs(t.rect[1] - open.rect[1]) < SMALLEST,
            )) ??
          null;
      });
    return () => {
      isCurrent = false;
    };
  });

  /** The picture that was added or moved last stays in hand. */
  function justPlaced(images: PageRect[]): number | null {
    if (lastEdit?.op !== 'addImage' && lastEdit?.op !== 'placeImage') return null;
    const at = lastEdit.op === 'addImage' ? lastEdit.rect : lastEdit.to;
    if (lastEdit.page !== page) return null;
    const index = images.findLastIndex((r) => r.every((v, i) => Math.abs(v - at[i]) < SMALLEST));
    return index < 0 ? null : index;
  }

  const percent = (part: number) => `${(part * 100).toFixed(3)}%`;
  const box = ([x, y, w, h]: PageRect) =>
    `left: ${percent(x)}; top: ${percent(y)}; width: ${percent(w)}; height: ${percent(h)};`;

  function commitText() {
    const line = typing;
    typing = null;
    const written = text.trim();
    if (!line || written === line.text) return;
    onEdit({ op: 'replaceText', page, rect: line.rect, old: line.text, text: written });
  }

  function handleTextKey(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === 'Escape') typing = null;
    else if (e.key === 'Enter') {
      e.preventDefault();
      commitText();
    } else return;
    keepFocus();
  }

  /** What had the focus goes away: without it the tool keys would not work any more. */
  function keepFocus() {
    layer?.focus({ preventScroll: true });
  }

  function deleteImage(index: number) {
    keepFocus();
    onEdit({ op: 'deleteImage', page, rect: content.images[index] });
  }

  function takeFocus(node: HTMLInputElement) {
    node.focus();
    onTypingFocusChange?.(true);
    return { destroy: () => onTypingFocusChange?.(false) };
  }

  function place(e: PointerEvent): [number, number] {
    const area = layer?.getBoundingClientRect();
    if (!area) return [0, 0];
    return [(e.clientX - area.left) / area.width, (e.clientY - area.top) / area.height];
  }

  function grabImage(e: PointerEvent, index: number, grab: 'body' | 'corner') {
    if (e.button !== 0 || busy) return;
    e.stopPropagation();
    picked = index;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drag = { grab, from: place(e), to: content.images[index] };
  }

  function dragImage(e: PointerEvent, index: number) {
    if (!drag) return;
    const [x, y, w, h] = content.images[index];
    const at = place(e);
    const [dx, dy] = [at[0] - drag.from[0], at[1] - drag.from[1]];
    if (drag.grab === 'body') {
      drag = { ...drag, to: [x + dx, y + dy, w, h] };
    } else {
      // The picture keeps its shape.
      const by = Math.max(SMALLEST / w, SMALLEST / h, 1 + (dx / w + dy / h) / 2);
      drag = { ...drag, to: [x, y, w * by, h * by] };
    }
  }

  function placeImage(index: number, to: PageRect) {
    const from = content.images[index];
    const isMoved = to.some((v, i) => Math.abs(v - from[i]) > 0.001);
    if (isMoved) onEdit({ op: 'placeImage', page, from, to });
  }

  function dropImage(index: number) {
    const to = drag?.to;
    drag = null;
    if (to) placeImage(index, to);
  }

  function handleImageKey(e: KeyboardEvent, index: number) {
    if (busy) return;
    const [x, y, w, h] = content.images[index];
    const steps: Record<string, [number, number]> = {
      ArrowLeft: [-NUDGE, 0],
      ArrowRight: [NUDGE, 0],
      ArrowUp: [0, -NUDGE],
      ArrowDown: [0, NUDGE],
    };
    const step = steps[e.key];
    if (step) placeImage(index, [x + step[0], y + step[1], w, h]);
    else if (e.key === 'Delete') deleteImage(index);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<div bind:this={layer} tabindex="-1" class="absolute inset-0 z-[12] pointer-events-none focus:outline-none">
  <!-- Out of sight while the page changes, but still there: the focus stays on a picture moved by keys. -->
  <div class:opacity-0={busy}>
    {#each content.images as image, i (i)}
      {@const shown = drag && picked === i ? drag.to : image}
      <!-- The one in hand is above the lines of text, which would catch the pointer. -->
      <div class="absolute" class:z-[1]={picked === i} style={box(shown)}>
        <button
          type="button"
          aria-label={strings.pdfEdit.imageHere}
          aria-pressed={picked === i}
          class="pin-pdf-item absolute inset-0 pointer-events-auto cursor-move touch-none"
          class:picked={picked === i}
          onclick={() => (picked = i)}
          onpointerdown={(e) => grabImage(e, i, 'body')}
          onpointermove={(e) => dragImage(e, i)}
          onpointerup={() => dropImage(i)}
          onpointercancel={() => (drag = null)}
          onkeydown={(e) => handleImageKey(e, i)}
        ></button>
        {#if picked === i}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <span
            class="pin-pdf-corner absolute pointer-events-auto touch-none"
            onpointerdown={(e) => grabImage(e, i, 'corner')}
            onpointermove={(e) => dragImage(e, i)}
            onpointerup={() => dropImage(i)}
            onpointercancel={() => (drag = null)}
          ></span>
          {#if !drag}
            <button
              type="button"
              aria-label={strings.pdfEdit.deleteImage}
              title={strings.pdfEdit.deleteImage}
              onclick={() => deleteImage(i)}
              class="absolute top-1 right-1 w-7 h-7 inline-flex items-center justify-center rounded-md cursor-pointer pointer-events-auto"
              style="background-color: var(--pin-canvas); color: var(--pin-danger); border: 1px solid var(--pin-border);"
            >
              <Icon name="trash" size={14} />
            </button>
          {/if}
        {/if}
      </div>
    {/each}
    {#each content.texts as line, i (i)}
      {#if typing !== line}
        <button
          type="button"
          aria-label={line.text}
          class="pin-pdf-item absolute pointer-events-auto cursor-text"
          style={box(line.rect)}
          onclick={() => {
            if (busy) return;
            picked = null;
            text = line.text;
            typing = line;
          }}
        ></button>
      {/if}
    {/each}
  </div>

  {#if typing}
    <!-- As wide as the line it covers, and wider when the new words need it, from the side they start at. -->
    {@const [x, y, w, h] = typing.rect}
    {@const isRtl = /^[^A-Za-z\u0600-\u06ff]*[\u0600-\u06ff]/.test(typing.text)}
    <input
      use:takeFocus
      bind:value={text}
      dir={isRtl ? 'rtl' : 'ltr'}
      aria-label={strings.pdfEdit.commands.content}
      onkeydown={handleTextKey}
      onblur={commitText}
      class="pin-pdf-line absolute pointer-events-auto focus:outline-none"
      style={`${isRtl ? `right: ${percent(1 - x - w)}` : `left: ${percent(x)}`}; top: ${percent(y)}; min-width: ${percent(w)}; height: max(24px, 1.6em, ${percent(h)}); font-size: ${Math.max(11, typing.size * scale)}px;`}
    />
  {/if}
</div>

<style>
  .pin-pdf-item {
    border-radius: 2px;
    outline: 1px dashed color-mix(in srgb, var(--pin-accent) 45%, transparent);
  }
  .pin-pdf-item:hover,
  .pin-pdf-item:focus-visible,
  .pin-pdf-item.picked {
    outline: 1.5px solid var(--pin-accent);
    background-color: color-mix(in srgb, var(--pin-accent) 10%, transparent);
  }
  .pin-pdf-corner {
    right: -6px;
    bottom: -6px;
    width: 12px;
    height: 12px;
    border-radius: 3px;
    background-color: var(--pin-accent);
    cursor: nwse-resize;
  }
  .pin-pdf-line {
    field-sizing: content;
    max-width: 100%;
    padding: 0 2px;
    line-height: 1.5;
    background-color: white;
    color: black;
    outline: 1.5px solid var(--pin-accent);
  }
</style>
