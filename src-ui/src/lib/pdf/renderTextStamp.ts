import type {
  PdfAnnotation,
  PdfFormFieldInfo,
  PdfHeaderFooterSpec,
  PdfTextBlock,
  PdfWatermarkSpec,
} from '../types';

export type PdfStudioTool =
  | 'select'
  | 'editText'
  | 'freeText'
  | 'highlight'
  | 'underline'
  | 'strikeOut'
  | 'rect'
  | 'ellipse'
  | 'line'
  | 'arrow'
  | 'ink'
  | 'image'
  | 'signature'
  | 'redact'
  | 'note'
  | 'eraser';

export type PdfResizeHandle = 'nw' | 'ne' | 'sw' | 'se' | 'e' | 'w';

export interface PdfPageSlot {
  key: string;
  origPageIndex: number;
  extraRotDeg: number;
  blankSizePt?: { widthPt: number; heightPt: number } | null;
}

export interface PdfStudioAnnotation extends PdfAnnotation {
  origPageIndex: number;
  slotKey?: string | null;
  existingAnnotIndex?: number | null;
  modified?: boolean;
}

export interface PdfTextStyle {
  fontFamily: string;
  fontSizePt: number;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  strikethrough: boolean;
  color: string;
  fillColor: string | null; // null = transparent
  borderColor: string | null;
  borderWidth: number;
  align: 'left' | 'center' | 'right';
  direction: 'auto' | 'rtl' | 'ltr';
  lineHeight: number;
  opacity: number;
}

export interface PdfActiveTextEdit {
  id: string;
  blockId: string;
  origPageIndex: number;
  source: 'pdfium' | 'ocr' | string;
  origText: string;
  text: string;
  origRect: [number, number, number, number];
  rect: [number, number, number, number];
  origPdfRect?: [number, number, number, number] | null;
  baselineYPt?: number | null;
  originXPt?: number | null;
  rightXPt?: number | null;
  origFontName?: string | null;
  removeObjectIndices: number[];
  paintCover: boolean;
  coverColor: string;
  origStyle: PdfTextStyle;
  style: PdfTextStyle;
}

export interface PdfPendingTextInput {
  origPageIndex: number;
  slotKey?: string | null;
  kind: 'freeText' | 'note';
  x: number;
  y: number;
  text: string;
  editingId?: string | null;
}

export interface PdfSelectedItem {
  kind: 'annotation' | 'textEdit';
  id: string;
}

export interface PdfStudioBridgeState {
  activeTool: PdfStudioTool;
  pageSlots: PdfPageSlot[];
  annotations: PdfStudioAnnotation[];
  draftAnnotation: PdfStudioAnnotation | null;
  textEdits: PdfActiveTextEdit[];
  pageBlocks: Record<number, PdfTextBlock[]>;
  pageScannedHints: Record<number, boolean>;
  hideNativeAnnotsPages: Record<number, boolean>;
  selectedItem: PdfSelectedItem | null;
  activeInlineEditId: string | null;
  pendingTextInput: PdfPendingTextInput | null;
  formFields: PdfFormFieldInfo[];
  formValues: Record<string, string>;
  watermark: PdfWatermarkSpec | null;
  headerFooter: PdfHeaderFooterSpec | null;
  onUpdateFormField: (field: PdfFormFieldInfo, value: string) => void;
  onPagePointerDown: (
    slotKey: string,
    origPageIndex: number,
    nx: number,
    ny: number,
    e: PointerEvent,
  ) => void;
  onPagePointerMove: (
    slotKey: string,
    origPageIndex: number,
    nx: number,
    ny: number,
    e: PointerEvent,
  ) => void;
  onPagePointerUp: (
    slotKey: string,
    origPageIndex: number,
    nx: number,
    ny: number,
    e: PointerEvent,
  ) => void;
  onSelectItem: (item: PdfSelectedItem | null) => void;
  onDeleteItem: (item: PdfSelectedItem) => void;
  onClickExistingBlock: (block: PdfTextBlock) => void;
  onUpdateTextEditText: (editId: string, text: string) => void;
  onCommitInlineEdit: () => void;
  onDoubleClickItem: (item: PdfSelectedItem) => void;
  onStartMoveItem: (
    item: PdfSelectedItem,
    slotKey: string,
    origPageIndex: number,
    nx: number,
    ny: number,
  ) => void;
  onStartResizeItem: (
    item: PdfSelectedItem,
    slotKey: string,
    origPageIndex: number,
    handle: PdfResizeHandle,
    nx: number,
    ny: number,
  ) => void;
  onUpdatePendingText: (text: string) => void;
  onCommitPendingText: () => void;
  onCancelPendingText: () => void;
  onEnsurePageInspected: (origPageIndex: number) => void;
  isTextEditModified: (te: PdfActiveTextEdit) => boolean;
}

export interface RenderedTextStamp {
  base64: string;
  widthPt: number;
  heightPt: number;
}

export const PDF_FONT_FAMILIES = [
  'IBM Plex Sans Arabic',
  'Cairo',
  'Tajawal',
  'Amiri',
  'Segoe UI',
  'Arial',
  'Calibri',
  'Cambria',
  'Tahoma',
  'Times New Roman',
  'Georgia',
  'Consolas',
] as const;

export function isTextEditRectChanged(te: PdfActiveTextEdit): boolean {
  return (
    Math.abs(te.rect[0] - te.origRect[0]) >= 0.002 ||
    Math.abs(te.rect[1] - te.origRect[1]) >= 0.002 ||
    Math.abs(te.rect[2] - te.origRect[2]) >= 0.002 ||
    Math.abs(te.rect[3] - te.origRect[3]) >= 0.002
  );
}

export function isTextEditModified(te: PdfActiveTextEdit): boolean {
  if (te.text !== te.origText) return true;
  if (isTextEditRectChanged(te)) return true;
  const a = te.style;
  const b = te.origStyle;
  if (!b) return true;
  return (
    a.fontFamily !== b.fontFamily ||
    Math.abs(a.fontSizePt - b.fontSizePt) >= 0.25 ||
    a.bold !== b.bold ||
    a.italic !== b.italic ||
    a.underline !== b.underline ||
    a.strikethrough !== b.strikethrough ||
    a.color.toLowerCase() !== b.color.toLowerCase() ||
    (a.fillColor ?? '').toLowerCase() !== (b.fillColor ?? '').toLowerCase() ||
    a.align !== b.align ||
    a.direction !== b.direction ||
    Math.abs(a.lineHeight - b.lineHeight) >= 0.02 ||
    Math.abs(a.opacity - b.opacity) >= 0.02
  );
}

const RTL_CHAR_RE = /[\u0590-\u05FF\u0600-\u06FF\u0750-\u077F\u08A0-\u08FF\uFB50-\uFDFF\uFE70-\uFEFF]/;

export function hasRtlChars(text: string): boolean {
  return RTL_CHAR_RE.test(text);
}

export function resolveTextDirection(text: string, pref: 'auto' | 'rtl' | 'ltr'): 'rtl' | 'ltr' {
  if (pref === 'rtl' || pref === 'ltr') return pref;
  return hasRtlChars(text) ? 'rtl' : 'ltr';
}

export function buildCssFontFamily(family: string): string {
  const clean = family.trim() || 'IBM Plex Sans Arabic';
  return `"${clean}", "IBM Plex Sans Arabic", "Segoe UI", "Noto Sans Arabic", system-ui, sans-serif`;
}

/**
 * Renders an Arabic/RTL or English formatted text block onto a 4x HiDPI HTMLCanvasElement
 * (~288–360 DPI) using PDF-point-accurate dimensions, supporting font family, bold, italic,
 * underline, strikethrough, text color, optional background fill, optional border, alignment,
 * direction, and line height.
 */
export function renderRichTextStampPng(
  text: string,
  style: PdfTextStyle,
  boxWidthPt: number,
  minHeightPt?: number,
): RenderedTextStamp | null {
  if (typeof document === 'undefined') return null;
  const trimmed = text.replace(/\s+$/, '');
  if (!trimmed.trim()) return null;

  const scale = 4; // 4x HiDPI (288 DPI at 1pt = 1 CSS px) -> razor-sharp at 300% zoom
  const fontSize = Math.max(6, Math.min(96, style.fontSizePt || 14));
  const lh = Math.max(1.05, Math.min(2.2, style.lineHeight || 1.3));
  const lineHeightPt = fontSize * lh;
  const hasBoxDecor = Boolean(style.fillColor || style.borderColor);
  const padX = hasBoxDecor ? Math.max(3, fontSize * 0.25) : 2;
  const padY = hasBoxDecor ? Math.max(2, fontSize * 0.16) : 1;

  const fontStyle = style.italic ? 'italic' : 'normal';
  const fontWeight = style.bold ? '700' : '400';
  const fontSpec = `${fontStyle} ${fontWeight} ${fontSize}px ${buildCssFontFamily(style.fontFamily)}`;
  const dir = resolveTextDirection(trimmed, style.direction);
  const align = style.align;

  const measureCanvas = document.createElement('canvas');
  const mctx = measureCanvas.getContext('2d');
  if (!mctx) return null;
  mctx.font = fontSpec;

  const targetWidthPt = Math.max(24, Math.min(1200, boxWidthPt));
  const maxTextW = Math.max(12, targetWidthPt - padX * 2);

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
      if (mctx.measureText(candidate).width <= maxTextW) {
        current = candidate;
      } else {
        wrappedLines.push(current);
        current = words[i];
      }
    }
    wrappedLines.push(current);
  }

  let widestLine = 16;
  for (const line of wrappedLines) {
    const w = mctx.measureText(line).width;
    if (w > widestLine) widestLine = w;
  }

  const finalWidthPt = Math.max(targetWidthPt, Math.ceil(widestLine + padX * 2));
  const contentHeightPt = wrappedLines.length * lineHeightPt + padY * 2;
  const finalHeightPt = Math.max(minHeightPt ?? 0, contentHeightPt, fontSize + padY * 2);

  const canvas = document.createElement('canvas');
  canvas.width = Math.max(4, Math.ceil(finalWidthPt * scale));
  canvas.height = Math.max(4, Math.ceil(finalHeightPt * scale));
  const ctx = canvas.getContext('2d');
  if (!ctx) return null;

  ctx.scale(scale, scale);
  ctx.clearRect(0, 0, finalWidthPt, finalHeightPt);
  ctx.globalAlpha = Math.max(0.05, Math.min(1, style.opacity ?? 1));

  if (style.fillColor && style.fillColor !== 'transparent') {
    ctx.fillStyle = style.fillColor;
    ctx.fillRect(0, 0, finalWidthPt, finalHeightPt);
  }

  if (style.borderColor && style.borderColor !== 'transparent' && style.borderWidth > 0) {
    const bw = Math.max(0.5, style.borderWidth);
    ctx.strokeStyle = style.borderColor;
    ctx.lineWidth = bw;
    ctx.strokeRect(bw / 2, bw / 2, Math.max(1, finalWidthPt - bw), Math.max(1, finalHeightPt - bw));
  }

  ctx.font = fontSpec;
  ctx.fillStyle = style.color || '#111827';
  ctx.textBaseline = 'top';
  ctx.direction = dir;
  ctx.textAlign = align;

  const drawX =
    align === 'center'
      ? finalWidthPt / 2
      : align === 'right'
        ? finalWidthPt - padX
        : padX;

  const decorThickness = Math.max(0.9, fontSize * 0.065);
  ctx.strokeStyle = style.color || '#111827';
  ctx.lineWidth = decorThickness;

  for (let i = 0; i < wrappedLines.length; i++) {
    const line = wrappedLines[i];
    if (!line) continue;
    const y = padY + i * lineHeightPt;
    ctx.fillText(line, drawX, y);

    if (style.underline || style.strikethrough) {
      const lw = ctx.measureText(line).width;
      const lx0 =
        align === 'center'
          ? drawX - lw / 2
          : align === 'right'
            ? drawX - lw
            : drawX;
      const lx1 = lx0 + lw;

      if (style.underline) {
        const uy = y + fontSize * 1.04;
        ctx.beginPath();
        ctx.moveTo(lx0, uy);
        ctx.lineTo(lx1, uy);
        ctx.stroke();
      }
      if (style.strikethrough) {
        const sy = y + fontSize * 0.56;
        ctx.beginPath();
        ctx.moveTo(lx0, sy);
        ctx.lineTo(lx1, sy);
        ctx.stroke();
      }
    }
  }

  const dataUrl = canvas.toDataURL('image/png');
  const prefix = 'data:image/png;base64,';
  const base64 = dataUrl.startsWith(prefix) ? dataUrl.slice(prefix.length) : dataUrl;
  return { base64, widthPt: finalWidthPt, heightPt: finalHeightPt };
}
