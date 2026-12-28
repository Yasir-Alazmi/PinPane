import type { IconName } from './components/Icon.svelte';
import type { PdfTool } from './stores/pdfEdit.svelte';

export type PdfPageAction = 'rotatePage' | 'pageUp' | 'pageDown' | 'deletePage';
export type PdfFileAction = 'sign' | 'insertFile' | 'extractPages' | 'toWord';
export type PdfCommandId = PdfTool | PdfPageAction | PdfFileAction;

interface PdfCommand<Id extends PdfCommandId> {
  id: Id;
  icon: IconName;
  /** Key position, so it also works with an Arabic keyboard. */
  key?: string;
  /** The add-on's name for it, when only its newer versions can do this. */
  needs?: string;
}

/** The PDF editing tools, in toolbar order. Names are in `strings.pdfEdit.commands`. */
export const PDF_TOOLS: PdfCommand<PdfTool>[] = [
  { id: 'select', icon: 'cursor', key: 'V' },
  { id: 'content', icon: 'edit', key: 'X', needs: 'editContent' },
  { id: 'form', icon: 'form', key: 'F', needs: 'forms' },
  { id: 'highlight', icon: 'highlighter', key: 'H' },
  { id: 'underline', icon: 'underline', key: 'U' },
  { id: 'strikeOut', icon: 'strikethrough', key: 'K' },
  { id: 'draw', icon: 'pen', key: 'D' },
  { id: 'textBox', icon: 'textBox', key: 'T' },
  { id: 'note', icon: 'stickyNote', key: 'N' },
  { id: 'erase', icon: 'eraser', key: 'E' },
  { id: 'redact', icon: 'redact', key: 'R', needs: 'redact' },
];

export const PDF_FILE_ACTIONS: PdfCommand<PdfFileAction>[] = [
  { id: 'sign', icon: 'signature', needs: 'sign' },
  { id: 'insertFile', icon: 'fileAdd', needs: 'files' },
  { id: 'extractPages', icon: 'fileOut', needs: 'files' },
  { id: 'toWord', icon: 'fileWord', needs: 'toWord' },
];

export const PDF_PAGE_ACTIONS: PdfCommand<PdfPageAction>[] = [
  { id: 'rotatePage', icon: 'rotate' },
  { id: 'pageUp', icon: 'chevronUp' },
  { id: 'pageDown', icon: 'chevronDown' },
  { id: 'deletePage', icon: 'trash' },
];
