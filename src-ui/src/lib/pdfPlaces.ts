import type { PdfAnnotation, PdfRgb } from './types';

type Rect = [number, number, number, number];

export function cssColor([r, g, b]: PdfRgb): string {
  return `rgb(${[r, g, b].map((part) => Math.round(part * 255)).join(' ')})`;
}

/**
 * Where the selected text of each page is, one rectangle per piece of a line, as fractions of the
 * page. `root` holds the pages' text layers, each marked with `data-text-page`.
 */
export function selectedTextRects(root: HTMLElement, selection: Selection | null): Map<number, Rect[]> {
  const found = new Map<number, Rect[]>();
  if (!selection || selection.isCollapsed || selection.rangeCount === 0) return found;
  const range = selection.getRangeAt(0);
  for (const layer of root.querySelectorAll<HTMLElement>('[data-text-page]')) {
    if (!range.intersectsNode(layer)) continue;
    const page = layer.getBoundingClientRect();
    const rects: Rect[] = [];
    for (const line of layer.children) {
      if (!range.intersectsNode(line)) continue;
      const part = document.createRange();
      part.selectNodeContents(line);
      if (line.contains(range.startContainer)) part.setStart(range.startContainer, range.startOffset);
      if (line.contains(range.endContainer)) part.setEnd(range.endContainer, range.endOffset);
      // The glyphs of the browser's font reach further up or down than the line on the page.
      const { top, height } = line.getBoundingClientRect();
      for (const box of part.getClientRects()) {
        if (box.width < 1) continue;
        rects.push([
          (box.left - page.left) / page.width,
          (top - page.top) / page.height,
          box.width / page.width,
          height / page.height,
        ]);
      }
    }
    if (rects.length > 0) found.set(Number(layer.dataset.textPage), rects);
  }
  return found;
}

/** The part of the page a comment covers. Drawings are listed by their points. */
export function commentRect(comment: PdfAnnotation): Rect | null {
  if (comment.rect) return comment.rect;
  const points = comment.points ?? [];
  if (points.length === 0) return null;
  const xs = points.map((p) => p.x);
  const ys = points.map((p) => p.y);
  const [x, y] = [Math.min(...xs), Math.min(...ys)];
  return [x, y, Math.max(...xs) - x, Math.max(...ys) - y];
}
