<script lang="ts">
  import type { UiStrings } from '../i18n';
  import { fromFile, keep, kept, trimmed, type Picture } from '../signaturePicture';

  interface Props {
    strings: UiStrings;
    isRtl: boolean;
    onCancel: () => void;
    onPlace: (picture: Picture) => void;
  }

  let { strings, isRtl, onCancel, onPlace }: Props = $props();

  const INKS = ['#101828', '#1d4ed8'];
  /** The canvas has this many dots for one CSS pixel, so a signature stays sharp in print. */
  const SHARPNESS = 3;
  const SIZE = [396, 150];

  type Way = 'saved' | 'draw' | 'picture';

  let saved = $state.raw(kept());
  let ways = $derived<Way[]>(saved ? ['saved', 'draw', 'picture'] : ['draw', 'picture']);
  let way = $state<Way>(kept() ? 'saved' : 'draw');
  let ink = $state(INKS[0]);
  let canvas = $state<HTMLCanvasElement | null>(null);
  let drawn = $state(false);
  let last: [number, number] | null = null;
  let file = $state.raw<File | null>(null);
  let withoutPaper = $state(true);
  let picture = $state.raw<Picture | null>(null);
  let isBroken = $state(false);
  let remember = $state(false);

  let isReady = $derived(way === 'saved' ? saved !== null : way === 'draw' ? drawn : picture !== null);

  $effect(() => {
    const [chosen, clear] = [file, withoutPaper];
    let isCurrent = true;
    picture = null;
    isBroken = false;
    if (chosen) {
      fromFile(chosen, clear)
        .catch(() => null)
        .then((made) => {
          if (!isCurrent) return;
          picture = made;
          isBroken = !made;
        });
    }
    return () => {
      isCurrent = false;
    };
  });

  function open(dialog: HTMLDialogElement) {
    dialog.showModal();
  }

  function place(e: PointerEvent): [number, number] {
    const box = canvas?.getBoundingClientRect();
    if (!canvas || !box) return [0, 0];
    return [((e.clientX - box.left) / box.width) * canvas.width, ((e.clientY - box.top) / box.height) * canvas.height];
  }

  function draw(e: PointerEvent) {
    const ctx = canvas?.getContext('2d');
    if (!last || !ctx) return;
    ctx.strokeStyle = ink;
    ctx.lineWidth = 2.4 * SHARPNESS;
    ctx.lineCap = ctx.lineJoin = 'round';
    ctx.beginPath();
    ctx.moveTo(...last);
    // The points between two frames too: without them a quick stroke has corners.
    const steps = e.getCoalescedEvents?.() ?? [];
    for (const step of steps.length > 0 ? steps : [e]) {
      last = place(step);
      ctx.lineTo(...last);
    }
    ctx.stroke();
    drawn = true;
  }

  function clear() {
    canvas?.getContext('2d')?.clearRect(0, 0, canvas.width, canvas.height);
    drawn = false;
  }

  function submit(e: SubmitEvent) {
    e.preventDefault();
    const made = way === 'saved' ? saved : way === 'draw' ? canvas && trimmed(canvas) : picture;
    if (!made) return;
    if (remember && way !== 'saved') keep(made);
    onPlace(made);
  }

  function forget() {
    keep(null);
    saved = null;
    way = 'draw';
  }
</script>

<dialog
  use:open
  aria-labelledby="pinpane-pdf-sign-title"
  oncancel={(e) => {
    // Closing the file chooser says "cancel" as well.
    if (e.target !== e.currentTarget) return;
    e.preventDefault();
    onCancel();
  }}
  class="m-auto p-0 border-0 max-w-[430px] w-[94vw] rounded-2xl overflow-hidden"
>
  <form
    onsubmit={submit}
    dir={isRtl ? 'rtl' : 'ltr'}
    class="w-full flex flex-col rounded-2xl border p-4 gap-3 text-xs"
    style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
  >
    <h2 id="pinpane-pdf-sign-title" class="text-sm font-semibold">{strings.pdfSign.title}</h2>

    <div class="flex items-center gap-4 flex-wrap">
      {#each ways as choice (choice)}
        <label class="flex items-center gap-1.5 cursor-pointer">
          <input type="radio" bind:group={way} value={choice} />
          {strings.pdfSign.ways[choice]}
        </label>
      {/each}
    </div>

    <!-- White in both themes, as the page will be. -->
    <div class="relative rounded-lg border bg-white" style="border-color: var(--pin-border); height: 150px;">
      <canvas
        bind:this={canvas}
        width={SIZE[0] * SHARPNESS}
        height={SIZE[1] * SHARPNESS}
        aria-label={strings.pdfSign.drawHere}
        class="absolute inset-0 w-full h-full touch-none cursor-crosshair"
        class:hidden={way !== 'draw'}
        onpointerdown={(e) => {
          if (e.button !== 0) return;
          canvas?.setPointerCapture(e.pointerId);
          last = place(e);
          draw(e);
        }}
        onpointermove={draw}
        onpointerup={() => (last = null)}
        onpointercancel={() => (last = null)}
      ></canvas>
      {#if way === 'draw' && !drawn}
        <p class="absolute inset-0 flex items-center justify-center pointer-events-none text-[#667085]">
          {strings.pdfSign.drawHere}
        </p>
      {:else if way !== 'draw'}
        {@const shown = way === 'saved' ? saved : picture}
        {#if shown}
          <img src={shown.url} alt={strings.pdfSign.preview} class="absolute inset-0 w-full h-full object-contain p-2" />
        {/if}
      {/if}
    </div>

    <div class="flex items-center gap-3 min-h-8">
      {#if way === 'draw'}
        {#each INKS as color, i (color)}
          <label class="flex items-center gap-1.5 cursor-pointer">
            <input type="radio" bind:group={ink} value={color} />
            {strings.pdfSign.inks[i]}
          </label>
        {/each}
        <button type="button" disabled={!drawn} onclick={clear} class="ms-auto h-7 px-2.5 pin-btn-ghost disabled:opacity-45">
          {strings.pdfSign.clear}
        </button>
      {:else if way === 'picture'}
        <input
          type="file"
          accept="image/png,image/jpeg,image/webp,image/bmp"
          aria-label={strings.pdfSign.ways.picture}
          onchange={(e) => (file = e.currentTarget.files?.[0] ?? null)}
          class="min-w-0 flex-1"
        />
        <label class="flex items-center gap-1.5 cursor-pointer shrink-0">
          <input type="checkbox" bind:checked={withoutPaper} />
          {strings.pdfSign.withoutPaper}
        </label>
      {:else}
        <button type="button" onclick={forget} class="ms-auto h-7 px-2.5 pin-btn-ghost" style="color: var(--pin-danger);">
          {strings.pdfSign.forget}
        </button>
      {/if}
    </div>

    {#if way !== 'saved'}
      <label class="flex items-center gap-1.5 cursor-pointer">
        <input type="checkbox" bind:checked={remember} />
        {strings.pdfSign.remember}
      </label>
    {/if}
    <p role="status" class="text-[11.5px]" style={`color: var(${isBroken ? '--pin-danger' : '--pin-text-muted'});`}>
      {isBroken ? strings.pdfSign.noPicture : strings.pdfSign.notCertified}
    </p>

    <div class="flex items-center justify-end gap-2">
      <button type="button" onclick={onCancel} class="h-8 px-3 pin-btn-surface">{strings.cancel}</button>
      <button
        type="submit"
        disabled={!isReady}
        class="h-8 px-3.5 rounded-lg font-semibold cursor-pointer disabled:opacity-50"
        style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
      >
        {strings.pdfSign.place}
      </button>
    </div>
  </form>
</dialog>
