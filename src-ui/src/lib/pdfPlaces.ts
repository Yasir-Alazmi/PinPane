import type { PdfAnnotation, PdfRgb } from './types';

type Rect = [number, number, number, number];

export function cssColor([r, g, b]: PdfRgb): string {
  return `rgb(${[r, g, b].map((part) => Math.round(part * 255)).join(' ')})`;
}

/** Pieces side by side: fonts and Arabic vowel marks split one line into several. */
function sameLine(a: DOMRect, b: DOMRect): boolean {
  const shared = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
  const gap = Math.max(a.left, b.left) - Math.min(a.right, b.right);
  return shared > Math.min(a.height, b.height) * 0.7 && gap < Math.max(a.height, b.height);
}

function union(a: DOMRect, b: DOMRect): DOMRect {
  const [left, top] = [Math.min(a.left, b.left), Math.min(a.top, b.top)];
  return new DOMRect(left, top, Math.max(a.right, b.right) - left, Math.max(a.bottom, b.bottom) - top);
}

/**
 * Where the selected text of each page is, one rectangle per line, as fractions of the page. `root` holds the pages' text layers, each marked with `data-text-page`.
 */
export function selectedTextRects(root: HTMLElement, selection: Selection | null): Map<number, Rect[]> {
  const found = new Map<number, Rect[]>();
  if (!selection || selection.isCollapsed || selection.rangeCount === 0) return found;
  const range = selection.getRangeAt(0);
  for (const layer of root.querySelectorAll<HTMLElement>('[data-text-page]')) {
    if (!range.intersectsNode(layer)) continue;
    const page = layer.getBoundingClientRect();
    const lines: DOMRect[] = [];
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
        const piece = new DOMRect(box.left, top, box.width, height);
        const near = lines.findIndex((other) => sameLine(other, piece));
        if (near < 0) lines.push(piece);
        else lines[near] = union(lines[near], piece);
      }
    }
    if (lines.length === 0) continue;
    found.set(
      Number(layer.dataset.textPage),
      lines.map((line) => [
        (line.left - page.left) / page.width,
        (line.top - page.top) / page.height,
        line.width / page.width,
        line.height / page.height,
      ]),
    );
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
