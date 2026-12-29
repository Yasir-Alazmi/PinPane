export const latinDigits = (text: string) =>
  text.replace(/[٠-٩]/g, (d) => String(d.charCodeAt(0) - 0x660));

/** The pages of "1-3, 5" counting from 0, in the order written; null when something is not a page. */
export function parsePages(text: string, pageCount: number): number[] | null {
  const latin = latinDigits(text);
  const pages: number[] = [];
  for (const piece of latin.split(/[,،;؛]/)) {
    if (!piece.trim()) continue;
    const range = /^\s*(\d+)\s*(?:[-–—]\s*(\d+)\s*)?$/.exec(piece);
    if (!range) return null;
    const from = Number(range[1]);
    const to = Number(range[2] ?? range[1]);
    if (from < 1 || to > pageCount || to < from) return null;
    for (let page = from; page <= to; page++) if (!pages.includes(page - 1)) pages.push(page - 1);
  }
  return pages.length > 0 ? pages : null;
}

/** Every page, `size` pages to a part. */
export function splitEvery(size: number, pageCount: number): number[][] {
  const parts: number[][] = [];
  for (let at = 0; at < pageCount; at += size) {
    parts.push(Array.from({ length: Math.min(size, pageCount - at) }, (_, i) => at + i));
  }
  return parts;
}
