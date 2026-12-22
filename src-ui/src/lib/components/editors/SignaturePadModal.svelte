<script lang="ts">
  import { onMount } from 'svelte';
  import type { UiStrings } from '../../i18n';
  import Icon from '../Icon.svelte';

  interface Props {
    open: boolean;
    strings: UiStrings;
    isRtl: boolean;
    onCancel: () => void;
    onInsert: (pngBase64: string, aspectRatio: number) => void;
  }

  let { open, strings, isRtl, onCancel, onInsert }: Props = $props();

  const STORAGE_KEY = 'pinpane_saved_signatures_v1';
  const INK_COLORS = ['#0f172a', '#1d4ed8', '#b91c1c'];
  const SCRIPT_FONTS = [
    { label: 'Classic', css: 'italic 46px "Segoe Script", "Brush Script MT", Georgia, serif' },
    { label: 'Modern', css: 'italic 44px "Cairo", "IBM Plex Sans Arabic", "Segoe UI", sans-serif' },
    { label: 'Serif', css: 'italic 600 44px "Georgia", "Times New Roman", serif' },
  ];

  interface SavedSig {
    id: string;
    base64: string;
    aspect: number;
  }

  let mode = $state<'draw' | 'type'>('draw');
  let inkColor = $state('#0f172a');
  let penSize = $state(3);
  let typedText = $state('');
  let scriptIdx = $state(0);
  let savedSigs = $state<SavedSig[]>([]);
  let hasDrawing = $state(false);

  let canvasRef = $state<HTMLCanvasElement | null>(null);
  let drawing = false;
  let lastPt: { x: number; y: number } | null = null;

  function loadSaved() {
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      if (!raw) return;
      const parsed = JSON.parse(raw);
      if (Array.isArray(parsed)) {
        savedSigs = parsed.slice(0, 6);
      }
    } catch {
      savedSigs = [];
    }
  }

  function persistSaved(next: SavedSig[]) {
    savedSigs = next.slice(0, 6);
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(savedSigs));
    } catch {
      // ignore storage quota errors
    }
  }

  function clearCanvas() {
    const c = canvasRef;
    if (!c) return;
    const ctx = c.getContext('2d');
    if (ctx) {
      ctx.clearRect(0, 0, c.width, c.height);
    }
    hasDrawing = false;
  }

  function canvasPoint(e: PointerEvent): { x: number; y: number } | null {
    const c = canvasRef;
    if (!c) return null;
    const rect = c.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    return {
      x: ((e.clientX - rect.left) / rect.width) * c.width,
      y: ((e.clientY - rect.top) / rect.height) * c.height,
    };
  }

  function onPadDown(e: PointerEvent) {
    if (e.button !== 0 || !canvasRef) return;
    const pt = canvasPoint(e);
    if (!pt) return;
    canvasRef.setPointerCapture(e.pointerId);
    drawing = true;
    lastPt = pt;
    hasDrawing = true;
    const ctx = canvasRef.getContext('2d');
    if (ctx) {
      ctx.fillStyle = inkColor;
      ctx.beginPath();
      ctx.arc(pt.x, pt.y, penSize * 1.1, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  function onPadMove(e: PointerEvent) {
    if (!drawing || !lastPt || !canvasRef) return;
    const pt = canvasPoint(e);
    if (!pt) return;
    const ctx = canvasRef.getContext('2d');
    if (ctx) {
      ctx.strokeStyle = inkColor;
      ctx.lineWidth = penSize * 2.2;
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      ctx.beginPath();
      ctx.moveTo(lastPt.x, lastPt.y);
      ctx.lineTo(pt.x, pt.y);
      ctx.stroke();
    }
    lastPt = pt;
  }

  function onPadUp(e: PointerEvent) {
    if (!drawing) return;
    drawing = false;
    lastPt = null;
    if (canvasRef?.hasPointerCapture(e.pointerId)) {
      canvasRef.releasePointerCapture(e.pointerId);
    }
  }

  function cropCanvasToPng(source: HTMLCanvasElement): { base64: string; aspect: number } | null {
    const ctx = source.getContext('2d');
    if (!ctx) return null;
    const { width, height } = source;
    const data = ctx.getImageData(0, 0, width, height).data;
    let minX = width;
    let minY = height;
    let maxX = -1;
    let maxY = -1;
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        if (data[(y * width + x) * 4 + 3] > 10) {
          if (x < minX) minX = x;
          if (y < minY) minY = y;
          if (x > maxX) maxX = x;
          if (y > maxY) maxY = y;
        }
      }
    }
    if (maxX < minX || maxY < minY) return null;
    const pad = 12;
    const sx = Math.max(0, minX - pad);
    const sy = Math.max(0, minY - pad);
    const sw = Math.min(width - sx, maxX - minX + 1 + pad * 2);
    const sh = Math.min(height - sy, maxY - minY + 1 + pad * 2);

    const out = document.createElement('canvas');
    out.width = sw;
    out.height = sh;
    const octx = out.getContext('2d');
    if (!octx) return null;
    octx.drawImage(source, sx, sy, sw, sh, 0, 0, sw, sh);
    const url = out.toDataURL('image/png');
    const prefix = 'data:image/png;base64,';
    return {
      base64: url.startsWith(prefix) ? url.slice(prefix.length) : url,
      aspect: Math.max(0.4, Math.min(6, sw / Math.max(1, sh))),
    };
  }

  function buildTypedSignature(): { base64: string; aspect: number } | null {
    const text = typedText.trim();
    if (!text) return null;
    const c = document.createElement('canvas');
    c.width = 900;
    c.height = 240;
    const ctx = c.getContext('2d');
    if (!ctx) return null;
    const font = SCRIPT_FONTS[scriptIdx]?.css ?? SCRIPT_FONTS[0].css;
    ctx.font = font;
    ctx.fillStyle = inkColor;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(text, c.width / 2, c.height / 2);
    return cropCanvasToPng(c);
  }

  function handleConfirm() {
    const res =
      mode === 'draw'
        ? canvasRef
          ? cropCanvasToPng(canvasRef)
          : null
        : buildTypedSignature();
    if (!res) return;
    const entry: SavedSig = {
      id: `sig-${Date.now()}`,
      base64: res.base64,
      aspect: res.aspect,
    };
    persistSaved([entry, ...savedSigs.filter((s) => s.base64 !== res.base64)]);
    clearCanvas();
    typedText = '';
    onInsert(res.base64, res.aspect);
  }

  onMount(() => {
    loadSaved();
  });
</script>

{#if open}
  <div
    role="dialog"
    aria-modal="true"
    aria-label={strings.pdfSignatureTitle}
    dir={isRtl ? 'rtl' : 'ltr'}
    class="fixed inset-0 z-50 flex items-center justify-center p-4"
    style="background-color: var(--pin-scrim);"
  >
    <div
      class="w-full max-w-lg rounded-xl border p-4 flex flex-col gap-3 pin-popover"
      style="background-color: var(--pin-chrome); border-color: var(--pin-border); color: var(--pin-text);"
    >
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-2 font-semibold text-sm">
          <Icon name="signature" size={16} />
          <span>{strings.pdfSignatureTitle}</span>
        </div>
        <button
          type="button"
          onclick={onCancel}
          aria-label={strings.close}
          class="w-7 h-7 pin-btn-ghost"
        >
          <Icon name="close" size={14} />
        </button>
      </div>

      <!-- Mode Switcher & Ink Controls -->
      <div class="flex items-center justify-between gap-2 flex-wrap">
        <div class="pin-segmented h-7">
          <button
            type="button"
            aria-pressed={mode === 'draw'}
            onclick={() => (mode = 'draw')}
            class="pin-segmented-item h-[22px] px-2.5 text-xs"
          >
            {strings.pdfSignatureDrawTab}
          </button>
          <button
            type="button"
            aria-pressed={mode === 'type'}
            onclick={() => (mode = 'type')}
            class="pin-segmented-item h-[22px] px-2.5 text-xs"
          >
            {strings.pdfSignatureTypeTab}
          </button>
        </div>

        <div class="flex items-center gap-2">
          {#each INK_COLORS as col}
            <button
              type="button"
              aria-label={col}
              onclick={() => (inkColor = col)}
              class="w-4 h-4 rounded-full cursor-pointer"
              style={`background-color: ${col}; ${
                inkColor === col
                  ? 'outline: 2px solid var(--pin-accent); outline-offset: 1.5px;'
                  : 'border: 1px solid var(--pin-border-strong);'
              }`}
            ></button>
          {/each}
          {#if mode === 'draw'}
            <input
              type="range"
              min="1"
              max="6"
              bind:value={penSize}
              class="w-16 accent-[var(--pin-accent)]"
              title={strings.pdfStrokeWidthLabel}
            />
          {/if}
        </div>
      </div>

      {#if mode === 'draw'}
        <div
          class="rounded-lg border overflow-hidden relative"
          style="background-color: #ffffff; border-color: var(--pin-border);"
        >
          <canvas
            bind:this={canvasRef}
            width="840"
            height="280"
            onpointerdown={onPadDown}
            onpointermove={onPadMove}
            onpointerup={onPadUp}
            onpointercancel={onPadUp}
            class="w-full h-36 block cursor-crosshair touch-none"
          ></canvas>
          <div
            class="absolute inset-x-6 bottom-6 border-b border-dashed pointer-events-none"
            style="border-color: #cbd5e1;"
          ></div>
        </div>
      {:else}
        <div class="flex flex-col gap-2">
          <input
            type="text"
            dir="auto"
            bind:value={typedText}
            placeholder={strings.pdfSignatureTypePlaceholder}
            class="w-full h-10 px-3 rounded-lg border text-base outline-none"
            style="background-color: var(--pin-canvas); border-color: var(--pin-border); color: var(--pin-text);"
          />
          <div class="grid grid-cols-3 gap-1.5">
            {#each SCRIPT_FONTS as sf, i}
              <button
                type="button"
                onclick={() => (scriptIdx = i)}
                class="h-12 px-2 rounded-lg border flex items-center justify-center overflow-hidden cursor-pointer"
                style={`background-color: #ffffff; color: ${inkColor}; border-color: ${
                  scriptIdx === i ? 'var(--pin-accent)' : 'var(--pin-border)'
                }; font: ${sf.css.replace('46px', '18px').replace('44px', '17px')};`}
              >
                <span class="truncate">{typedText.trim() || sf.label}</span>
              </button>
            {/each}
          </div>
        </div>
      {/if}

      {#if savedSigs.length > 0}
        <div class="flex flex-col gap-1">
          <span class="text-[11px] font-medium" style="color: var(--pin-text-muted);">
            {strings.pdfSignatureSavedTitle}
          </span>
          <div class="flex items-center gap-1.5 overflow-x-auto pb-1">
            {#each savedSigs as sig (sig.id)}
              <div
                class="relative shrink-0 h-11 px-2 rounded-md border flex items-center justify-center group"
                style="background-color: #ffffff; border-color: var(--pin-border);"
              >
                <button
                  type="button"
                  onclick={() => onInsert(sig.base64, sig.aspect)}
                  class="h-full flex items-center justify-center cursor-pointer"
                >
                  <img
                    src={`data:image/png;base64,${sig.base64}`}
                    alt="Saved signature"
                    class="max-h-9 max-w-[100px] object-contain"
                  />
                </button>
                <button
                  type="button"
                  aria-label={strings.pdfDeleteAnnBtn}
                  onclick={() => persistSaved(savedSigs.filter((s) => s.id !== sig.id))}
                  class="absolute -top-1.5 -end-1.5 w-4 h-4 rounded-full text-[9px] hidden group-hover:flex items-center justify-center cursor-pointer"
                  style="background-color: var(--pin-danger); color: #ffffff;"
                >
                  ×
                </button>
              </div>
            {/each}
          </div>
        </div>
      {/if}

      <div class="flex items-center justify-between gap-2 pt-1">
        <div>
          {#if mode === 'draw'}
            <button type="button" onclick={clearCanvas} class="h-7 px-2.5 text-xs pin-btn-ghost">
              {strings.pdfSignatureClearBtn}
            </button>
          {/if}
        </div>
        <div class="flex items-center gap-2">
          <button type="button" onclick={onCancel} class="h-7 px-3 text-xs pin-btn-ghost">
            {strings.cancel}
          </button>
          <button
            type="button"
            disabled={mode === 'draw' ? !hasDrawing : !typedText.trim()}
            onclick={handleConfirm}
            class="h-7 px-3.5 rounded-md text-xs font-semibold cursor-pointer disabled:opacity-40"
            style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
          >
            {strings.pdfSignatureInsertBtn}
          </button>
        </div>
      </div>
    </div>
  </div>
{/if}
