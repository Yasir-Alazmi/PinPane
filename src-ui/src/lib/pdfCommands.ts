import type { IconName } from './components/Icon.svelte';
import type { PdfTool } from './stores/pdfEdit.svelte';
import type { PdfViewMode } from './types';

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

/**
 * What can be done to an open file while reading, and what each command takes.
 * The bar, its menu and the keys all go through these. One that is missing is not possible now.
 */
export interface ReadCommands {
  /** Counted from 0. */
  page: (index: number) => void;
  /** Percent. */
  zoom: (percent: number) => void;
  find?: () => void;
  edit?: () => void;
  fitWidth: () => void;
  split?: () => void;
  fitPage: () => void;
  viewMode: (mode: PdfViewMode) => void;
  thumbnails: () => void;
  hand: () => void;
  paper: () => void;
  rotate?: () => void;
}
/** Saved in the settings, so a name never changes its meaning. */
export type ReadToolId = keyof ReadCommands;

export const READ_TOOLS: Array<{ id: ReadToolId; icon: IconName }> = [
  { id: 'page', icon: 'singlePage' },
  { id: 'zoom', icon: 'zoomIn' },
  { id: 'find', icon: 'search' },
  { id: 'edit', icon: 'edit' },
  { id: 'fitWidth', icon: 'fitWidth' },
  { id: 'split', icon: 'splitPane' },
  { id: 'fitPage', icon: 'fitPage' },
  { id: 'viewMode', icon: 'continuous' },
  { id: 'thumbnails', icon: 'sidebar' },
  { id: 'hand', icon: 'hand' },
  { id: 'paper', icon: 'sun' },
  { id: 'rotate', icon: 'rotate' },
];

const USUAL: ReadToolId[] = ['page', 'zoom', 'find', 'edit', 'fitWidth', 'split'];

/** The tools for the bar, in order, then the ones that wait under More. */
export function readTools(saved: string[] | null) {
  const wanted: string[] = saved ?? USUAL;
  const shown = wanted.flatMap((id) => READ_TOOLS.filter((tool) => tool.id === id));
  return { shown, hidden: READ_TOOLS.filter((tool) => !shown.includes(tool)) };
}
