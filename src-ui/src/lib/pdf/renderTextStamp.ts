import type { PdfAnnotation } from '../types';

export type PdfStudioTool =
  | 'select'
  | 'highlight'
  | 'freeText'
  | 'note'
  | 'rect'
  | 'ink'
  | 'eraser';

export interface PdfPageSlot {
  key: string;
  origPageIndex: number;
  extraRotDeg: number;
}

export interface PdfStudioAnnotation extends PdfAnnotation {
  origPageIndex: number;
}

export interface PdfPendingTextInput {
  origPageIndex: number;
  kind: 'freeText' | 'note';
  x: number;
  y: number;
  text: string;
}

export interface PdfStudioBridgeState {
  activeTool: PdfStudioTool;
  pageSlots: PdfPageSlot[];
  annotations: PdfStudioAnnotation[];
  draftAnnotation: PdfStudioAnnotation | null;
  selectedAnnId: string | null;
  pendingTextInput: PdfPendingTextInput | null;
  onPagePointerDown: (origPageIndex: number, nx: number, ny: number, e: PointerEvent) => void;
  onPagePointerMove: (origPageIndex: number, nx: number, ny: number, e: PointerEvent) => void;
  onPagePointerUp: (origPageIndex: number, nx: number, ny: number, e: PointerEvent) => void;
  onSelectAnnotation: (annId: string | null) => void;
  onDeleteAnnotation: (annId: string) => void;
  onUpdatePendingText: (text: string) => void;
  onCommitPendingText: () => void;
  onCancelPendingText: () => void;
}

export interface RenderedTextStamp {
  base64: string;
  widthPx: number;
  heightPx: number;
}

const RTL_CHAR_RE = /[\u0590-\u05FF\u0600-\u06FF\u0750-\u077F\u08A0-\u08FF\uFB50-\uFDFF\uFE70-\uFEFF]/;

export function hasRtlChars(text: string): boolean {
  return RTL_CHAR_RE.test(text);
}

/**
 * Renders an Arabic/RTL or English FreeText label onto a 2x HiDPI HTMLCanvasElement
 * and returns a pure base64-encoded PNG (without data-URL prefix) for PDF embedding.
 */
export function renderTextStampPng(
  text: string,
  color: string,
  fontSizePx = 16,
  maxWidthPx = 420,
): RenderedTextStamp | null {
  if (typeof document === 'undefined') return null;
  const trimmed = text.trim();
  if (!trimmed) return null;

  const scale = 2;
  const padX = 10;
  const padY = 6;
  const lineHeight = Math.round(fontSizePx * 1.4);
  const fontSpec = `600 ${fontSizePx}px "Segoe UI", "IBM Plex Sans Arabic", "Noto Sans Arabic", system-ui, sans-serif`;
  const isRtl = hasRtlChars(trimmed);

  const measureCanvas = document.createElement('canvas');
  const mctx = measureCanvas.getContext('2d');
  if (!mctx) return null;
  mctx.font = fontSpec;

  const wrappedLines: string[] = [];
  for (const rawLine of trimmed.split(/\r?\n/)) {
    const words = rawLine.split(/\s+/).filter(Boolean);
    if (words.length === 0) {
      wrappedLines.push('');
      continue;
    }
    let current = words[0];
    for (let i = 1; i < words.length; i++) {
      const candidate = `${current} ${words[i]}`;
      if (mctx.measureText(candidate).width <= maxWidthPx - padX * 2) {
        current = candidate;
      } else {
        wrappedLines.push(current);
        current = words[i];
      }
    }
    wrappedLines.push(current);
  }

  let maxLineW = 48;
  for (const line of wrappedLines) {
    const w = mctx.measureText(line).width;
    if (w > maxLineW) maxLineW = w;
  }

  const widthPx = Math.min(maxWidthPx, Math.ceil(maxLineW + padX * 2));
  const heightPx = Math.max(lineHeight + padY * 2, wrappedLines.length * lineHeight + padY * 2);

  const canvas = document.createElement('canvas');
  canvas.width = widthPx * scale;
  canvas.height = heightPx * scale;
  const ctx = canvas.getContext('2d');
  if (!ctx) return null;

  ctx.scale(scale, scale);
  ctx.clearRect(0, 0, widthPx, heightPx);
  ctx.font = fontSpec;
  ctx.fillStyle = color || '#ef4444';
  ctx.textBaseline = 'top';
  ctx.direction = isRtl ? 'rtl' : 'ltr';
  ctx.textAlign = isRtl ? 'right' : 'left';

  const drawX = isRtl ? widthPx - padX : padX;
  for (let i = 0; i < wrappedLines.length; i++) {
    ctx.fillText(wrappedLines[i], drawX, padY + i * lineHeight);
  }

  const dataUrl = canvas.toDataURL('image/png');
  const prefix = 'data:image/png;base64,';
  const base64 = dataUrl.startsWith(prefix) ? dataUrl.slice(prefix.length) : dataUrl;
  return { base64, widthPx, heightPx };
}
