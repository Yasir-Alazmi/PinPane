import type { IconName } from './components/Icon.svelte';
import type { PdfTool } from './stores/pdfEdit.svelte';

export type PdfPageAction = 'rotatePage' | 'pageUp' | 'pageDown' | 'deletePage';
export type PdfCommandId = PdfTool | PdfPageAction;

interface PdfCommand<Id extends PdfCommandId> {
  id: Id;
  icon: IconName;
  /** Key position, so it also works with an Arabic keyboard. */
  key?: string;
}

/** The add-on's name for changing the page itself: only its newer versions do. */
export const CONTENT_CAPABILITY = 'editContent';

/** The PDF editing tools, in toolbar order. Names are in `strings.pdfEdit.commands`. */
export const PDF_TOOLS: PdfCommand<PdfTool>[] = [
  { id: 'select', icon: 'cursor', key: 'V' },
  { id: 'content', icon: 'edit', key: 'X' },
  { id: 'highlight', icon: 'highlighter', key: 'H' },
  { id: 'underline', icon: 'underline', key: 'U' },
  { id: 'strikeOut', icon: 'strikethrough', key: 'K' },
  { id: 'draw', icon: 'pen', key: 'D' },
  { id: 'textBox', icon: 'textBox', key: 'T' },
  { id: 'note', icon: 'stickyNote', key: 'N' },
  { id: 'erase', icon: 'eraser', key: 'E' },
];

export const PDF_PAGE_ACTIONS: PdfCommand<PdfPageAction>[] = [
  { id: 'rotatePage', icon: 'rotate' },
  { id: 'pageUp', icon: 'chevronUp' },
  { id: 'pageDown', icon: 'chevronDown' },
  { id: 'deletePage', icon: 'trash' },
];
