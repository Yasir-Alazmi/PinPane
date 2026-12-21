export type TableAlign = 'left' | 'center' | 'right';

export type MdBlock =
  | { kind: 'h1' | 'h2' | 'h3' | 'ul' | 'ol' | 'quote' | 'hr' | 'p'; text: string; sourceLine: number }
  | { kind: 'task'; checked: boolean; text: string; sourceLine: number }
  | { kind: 'code'; text: string; lang: string; sourceLine: number }
  | { kind: 'table'; headers: string[]; aligns: TableAlign[]; rows: string[][]; sourceLine: number };

export function splitTableRow(line: string): string[] {
  let s = line.trim();
  if (s.startsWith('|')) s = s.slice(1);
  if (s.endsWith('|')) s = s.slice(0, -1);
  return s.split('|').map((c) => c.trim());
}

export function parseTableAlignRow(line: string): TableAlign[] | null {
  const trimmed = line.trim();
  if (!trimmed.includes('|') && !trimmed.includes('-')) return null;
  const cells = splitTableRow(trimmed);
  if (cells.length === 0) return null;
  const aligns: TableAlign[] = [];
  for (const c of cells) {
    if (!/^:?-{2,}:?$/.test(c)) return null;
    if (c.startsWith(':') && c.endsWith(':')) aligns.push('center');
    else if (c.endsWith(':')) aligns.push('right');
    else aligns.push('left');
  }
  return aligns;
}

export function parseMarkdown(source: string): MdBlock[] {
  const lines = source.split(/\r?\n/);
  const blocks: MdBlock[] = [];
  let i = 0;

  while (i < lines.length) {
    const startLine = i;
    const line = lines[i];
    const trimmedStart = line.trimStart();

    if (trimmedStart.startsWith('```')) {
      const codeLang = trimmedStart.slice(3).trim();
      const codeLines: string[] = [];
      i += 1;
      while (i < lines.length && !lines[i].trimStart().startsWith('```')) {
        codeLines.push(lines[i]);
        i += 1;
      }
      blocks.push({ kind: 'code', text: codeLines.join('\n'), lang: codeLang, sourceLine: startLine });
      i += 1;
      continue;
    }

    // Markdown table detection (header + separator row)
    if (line.includes('|') && i + 1 < lines.length) {
      const aligns = parseTableAlignRow(lines[i + 1]);
      if (aligns && aligns.length > 0) {
        const headers = splitTableRow(line);
        const rows: string[][] = [];
        i += 2;
        while (i < lines.length && lines[i].trim() !== '' && lines[i].includes('|')) {
          rows.push(splitTableRow(lines[i]));
          i += 1;
        }
        blocks.push({ kind: 'table', headers, aligns, rows, sourceLine: startLine });
        continue;
      }
    }

    const trimmed = line.trim();
    if (trimmed === '---' || trimmed === '***' || trimmed === '___') {
      blocks.push({ kind: 'hr', text: '', sourceLine: startLine });
    } else if (line.startsWith('### ')) {
      blocks.push({ kind: 'h3', text: line.slice(4), sourceLine: startLine });
    } else if (line.startsWith('## ')) {
      blocks.push({ kind: 'h2', text: line.slice(3), sourceLine: startLine });
    } else if (line.startsWith('# ')) {
      blocks.push({ kind: 'h1', text: line.slice(2), sourceLine: startLine });
    } else if (line.startsWith('> ')) {
      blocks.push({ kind: 'quote', text: line.slice(2), sourceLine: startLine });
    } else if (/^[-*]\s+\[( |x|X)\]\s+/.test(trimmedStart)) {
      const m = trimmedStart.match(/^[-*]\s+\[( |x|X)\]\s+(.*)$/);
      if (m) {
        blocks.push({
          kind: 'task',
          checked: m[1].toLowerCase() === 'x',
          text: m[2],
          sourceLine: startLine,
        });
      }
    } else if (line.startsWith('- ') || line.startsWith('* ')) {
      blocks.push({ kind: 'ul', text: line.slice(2), sourceLine: startLine });
    } else if (/^\d+\.\s+/.test(line)) {
      blocks.push({ kind: 'ol', text: line, sourceLine: startLine });
    } else if (trimmed !== '') {
      blocks.push({ kind: 'p', text: line, sourceLine: startLine });
    }
    i += 1;
  }

  return blocks;
}

export function escapeHtml(text: string): string {
  return text
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

export function highlightEscapedText(escaped: string, query: string): string {
  const q = query.trim();
  if (!q) return escaped;
  const escQ = escapeHtml(q);
  if (!escQ) return escaped;
  const regexSafe = escQ.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const re = new RegExp(`(${regexSafe})`, 'gi');
  return escaped.replace(
    re,
    '<mark class="pin-md-mark rounded px-0.5" style="background-color: var(--pin-amber-soft); color: var(--pin-amber);">$1</mark>',
  );
}

export function sanitizeHref(rawUrl: string): string | null {
  const trimmed = rawUrl.trim();
  if (/^(https?:\/\/|mailto:)/i.test(trimmed)) {
    return trimmed;
  }
  return null;
}

function formatPlainSegment(segment: string, query: string): string {
  // Handle strikethrough (~~...~~), bold (**...**), and italic (*...*) safely
  let out = '';
  let idx = 0;
  const styleRe = /~~([^~]+)~~|\*\*([^*]+)\*\*|\*([^*]+)\*/g;
  let m: RegExpExecArray | null;
  while ((m = styleRe.exec(segment)) !== null) {
    if (m.index > idx) {
      out += highlightEscapedText(escapeHtml(segment.slice(idx, m.index)), query);
    }
    if (m[1] !== undefined) {
      out += `<del>${highlightEscapedText(escapeHtml(m[1]), query)}</del>`;
    } else if (m[2] !== undefined) {
      out += `<strong>${highlightEscapedText(escapeHtml(m[2]), query)}</strong>`;
    } else if (m[3] !== undefined) {
      out += `<em>${highlightEscapedText(escapeHtml(m[3]), query)}</em>`;
    }
    idx = styleRe.lastIndex;
  }
  if (idx < segment.length) {
    out += highlightEscapedText(escapeHtml(segment.slice(idx)), query);
  }
  return out;
}

export function formatInlineSafe(
  raw: string,
  query: string,
  blockedRemoteImageLabel: (alt: string) => string,
): string {
  // Block remote images safely per offline CSP
  const noRemoteImages = raw.replace(
    /!\[([^\]]*)\]\((https?:\/\/[^)]+)\)/gi,
    (_m, alt: string) => `[${blockedRemoteImageLabel(alt)}]`,
  );

  // Tokenize inline code (`...`) and links ([label](url)) first so HTML tags/attrs stay untouched by <mark>
  const tokenRe = /`([^`]+)`|\[([^\]]+)\]\(([^)]+)\)/g;
  let out = '';
  let lastIdx = 0;
  let m: RegExpExecArray | null;
  while ((m = tokenRe.exec(noRemoteImages)) !== null) {
    if (m.index > lastIdx) {
      out += formatPlainSegment(noRemoteImages.slice(lastIdx, m.index), query);
    }
    if (m[1] !== undefined) {
      out += `<code class="px-1.5 py-0.5 rounded mono-data text-[0.88em]" style="background-color: var(--pin-control-bg); border: 1px solid var(--pin-border-subtle);">${highlightEscapedText(escapeHtml(m[1]), query)}</code>`;
    } else if (m[2] !== undefined && m[3] !== undefined) {
      const safeHref = sanitizeHref(m[3]);
      const labelHtml = formatPlainSegment(m[2], query);
      if (safeHref) {
        out += `<a href="${escapeHtml(safeHref)}" target="_blank" rel="noopener noreferrer" class="underline underline-offset-2 hover:opacity-80" style="color: var(--pin-accent-text);">${labelHtml}</a>`;
      } else {
        out += labelHtml;
      }
    }
    lastIdx = tokenRe.lastIndex;
  }
  if (lastIdx < noRemoteImages.length) {
    out += formatPlainSegment(noRemoteImages.slice(lastIdx), query);
  }
  return out;
}

/** Toggle a `- [ ]` / `- [x]` checkbox on `lineText` preserving indentation and bullet style. */
export function toggleTaskCheckboxLine(lineText: string): string | null {
  const m = lineText.match(/^(\s*[-*]\s+\[)( |x|X)(\]\s+.*)$/);
  if (!m) return null;
  const nextMark = m[2] === ' ' ? 'x' : ' ';
  return `${m[1]}${nextMark}${m[3]}`;
}

/** Render a standalone self-contained offline HTML export with zero external links or images. */
export function renderStandaloneHtml(
  title: string,
  source: string,
  isRtl: boolean,
  blockedRemoteImageLabel: (alt: string) => string = (alt) => (alt ? `Blocked image: ${alt}` : 'Blocked image'),
): string {
  const blocks = parseMarkdown(source);
  const inline = (text: string) => formatInlineSafe(text, '', blockedRemoteImageLabel);

  const bodyParts: string[] = [];
  for (const b of blocks) {
    switch (b.kind) {
      case 'h1':
        bodyParts.push(`<h1>${inline(b.text)}</h1>`);
        break;
      case 'h2':
        bodyParts.push(`<h2>${inline(b.text)}</h2>`);
        break;
      case 'h3':
        bodyParts.push(`<h3>${inline(b.text)}</h3>`);
        break;
      case 'quote':
        bodyParts.push(`<blockquote>${inline(b.text)}</blockquote>`);
        break;
      case 'hr':
        bodyParts.push('<hr />');
        break;
      case 'task':
        bodyParts.push(
          `<div class="task"><input type="checkbox" disabled ${b.checked ? 'checked' : ''} /><span class="${b.checked ? 'done' : ''}">${inline(b.text)}</span></div>`,
        );
        break;
      case 'ul':
        bodyParts.push(`<p class="ul"><span class="bullet">•</span> ${inline(b.text)}</p>`);
        break;
      case 'ol':
        bodyParts.push(`<p class="ol">${inline(b.text)}</p>`);
        break;
      case 'code':
        bodyParts.push(
          `<pre dir="ltr"><code>${escapeHtml(b.text)}</code></pre>`,
        );
        break;
      case 'table': {
        const ths = b.headers
          .map((h, ci) => `<th style="text-align:${b.aligns[ci] ?? 'start'}">${inline(h)}</th>`)
          .join('');
        const trs = b.rows
          .map((r) => {
            const tds = b.headers
              .map((_, ci) => `<td style="text-align:${b.aligns[ci] ?? 'start'}">${inline(r[ci] ?? '')}</td>`)
              .join('');
            return `<tr>${tds}</tr>`;
          })
          .join('');
        bodyParts.push(`<div class="table-wrap"><table><thead><tr>${ths}</tr></thead><tbody>${trs}</tbody></table></div>`);
        break;
      }
      case 'p':
        bodyParts.push(`<p>${inline(b.text)}</p>`);
        break;
    }
  }

  const safeTitle = escapeHtml(title);
  const dirAttr = isRtl ? 'rtl' : 'ltr';
  const langAttr = isRtl ? 'ar' : 'en';

  return `<!DOCTYPE html>
<html lang="${langAttr}" dir="${dirAttr}">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>${safeTitle}</title>
<style>
  :root { color-scheme: light dark; }
  body {
    margin: 0;
    padding: 2.5rem 1.25rem;
    font-family: "IBM Plex Sans Arabic", "Segoe UI", system-ui, -apple-system, sans-serif;
    line-height: 1.7;
    color: #18181b;
    background: #ffffff;
  }
  @media (prefers-color-scheme: dark) {
    body { color: #ededf0; background: #1c1c20; }
    blockquote, pre, th { background: #27272b; border-color: #3a3a42; }
    td, th, h1, hr { border-color: #3a3a42; }
    code { background: #2e2e34; }
  }
  main { max-width: 74ch; margin: 0 auto; }
  h1 { font-size: 1.65em; border-bottom: 1px solid #e4e4e7; padding-bottom: 0.35em; }
  h2 { font-size: 1.3em; margin-top: 1.4em; }
  h3 { font-size: 1.1em; margin-top: 1.2em; }
  p, blockquote, pre, .task, .table-wrap { margin: 0.85em 0; }
  blockquote {
    padding: 0.55em 0.9em;
    border-inline-start: 3px solid #059669;
    background: #f7f7f9;
    border-radius: 0.4rem;
  }
  pre {
    padding: 0.85em 1em;
    background: #f7f7f9;
    border: 1px solid #e4e4e7;
    border-radius: 0.65rem;
    overflow-x: auto;
    font-family: "JetBrains Mono", "Cascadia Code", ui-monospace, monospace;
    font-size: 0.88em;
  }
  code {
    padding: 0.12em 0.35em;
    border-radius: 0.3rem;
    background: #f2f2f5;
    font-family: "JetBrains Mono", "Cascadia Code", ui-monospace, monospace;
    font-size: 0.9em;
  }
  pre code { background: none; padding: 0; }
  .task { display: flex; align-items: flex-start; gap: 0.5em; }
  .task .done { text-decoration: line-through; opacity: 0.7; }
  .ul { padding-inline-start: 1.1em; }
  .bullet { opacity: 0.65; }
  .table-wrap { overflow-x: auto; }
  table { width: 100%; border-collapse: collapse; font-size: 0.92em; }
  th, td { padding: 0.45em 0.75em; border: 1px solid #e4e4e7; }
  th { background: #f7f7f9; font-weight: 600; }
  hr { border: 0; border-top: 1px solid #e4e4e7; margin: 1.5em 0; }
  a { color: #059669; }
</style>
</head>
<body>
<main>
${bodyParts.join('\n')}
</main>
</body>
</html>
`;
}
