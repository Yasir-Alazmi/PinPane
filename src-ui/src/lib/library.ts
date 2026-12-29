import { invoke } from '@tauri-apps/api/core';
import { isWindowsWebView } from './ipc';
import type { DocumentFormat, RecentFileEntry } from './types';

/** Mirrors `LibraryFile` in src-tauri/src/library.rs. */
export interface LibraryFile {
  name: string;
  path: string;
  format: DocumentFormat;
  size: number;
  modifiedMs: number;
  onlineOnly: boolean;
}

export interface LibraryFolder {
  name: string;
  path: string;
  place: 'documents' | 'downloads' | 'desktop' | null;
  missing: boolean;
}

export interface FolderListing {
  path: string;
  parent: string | null;
  folders: LibraryFolder[];
  files: LibraryFile[];
  other: number;
}

export type Look =
  | { kind: 'image'; url: string }
  | { kind: 'text'; text: string }
  | { kind: 'none' | 'office' | 'locked' | 'cloud' };

export const libraryFolders = () => invoke<LibraryFolder[]>('library_folders');
export const listFolder = (path: string) => invoke<FolderListing>('list_folder', { path });
export const describeFiles = (paths: string[]) =>
  invoke<Array<LibraryFile | null>>('describe_files', { paths });

const MAX_PEEKS = 2;
let running = 0;
const waiting: Array<() => void> = [];

/** The folders with one more, or `null` when nothing new was picked. */
export async function pickNewFolder(folders: LibraryFolder[]): Promise<string[] | null> {
  const { open } = await import('@tauri-apps/plugin-dialog');
  const picked = await open({ directory: true });
  if (typeof picked !== 'string' || folders.some((folder) => samePath(folder.path, picked))) return null;
  return [...folders.map((folder) => folder.path), picked];
}

/** What a file looks like. Two at a time, so a folder of pictures never holds up the program. */
export async function peek(path: string, signal: AbortSignal): Promise<Look | null> {
  if (running < MAX_PEEKS) running += 1;
  else await new Promise<void>((go) => waiting.push(go));
  try {
    if (signal.aborted) return null;
    const { id, look } = await invoke<{ id: string; look: { kind: string; text?: string } }>(
      'peek_file',
      { path },
    );
    if (look.kind !== 'image') return look as Look;
    const base = isWindowsWebView() ? 'http://pinpane.localhost' : 'pinpane://localhost';
    return { kind: 'image', url: `${base}/peek/${id}` };
  } catch {
    return { kind: 'none' };
  } finally {
    const next = waiting.shift();
    if (next) next();
    else running -= 1;
  }
}

const RECENT_KEY = 'pinpane-recent-files';
const MAX_RECENT = 30;

export function loadRecent(): RecentFileEntry[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]');
    return Array.isArray(saved) ? saved.slice(0, MAX_RECENT) : [];
  } catch {
    return [];
  }
}

export function saveRecent(list: RecentFileEntry[]): RecentFileEntry[] {
  const kept = list.slice(0, MAX_RECENT);
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(kept));
  } catch {
    // The list is a convenience; the program works without it.
  }
  return kept;
}

/** One spelling for the letters people type in different ways. */
export function searchable(text: string): string {
  return text
    .normalize('NFC')
    .toLowerCase()
    .replace(/[\u064b-\u065f\u0670\u0640]/g, '')
    .replace(/[أإآٱ]/g, 'ا')
    .replace(/ى/g, 'ي')
    .replace(/ة/g, 'ه');
}

export function samePath(a: string, b: string): boolean {
  const plain = (path: string) => path.replaceAll('\\', '/').toLowerCase();
  return plain(a) === plain(b);
}

export function folderOf(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).at(-2) ?? '';
}

export function withoutExtension(name: string): string {
  return name.replace(/(?<=.)\.[^.]+$/, '');
}

export function isSheet(format: DocumentFormat): boolean {
  return ['xlsx', 'xls', 'ods', 'csv'].includes(format);
}

export function fileLabel(name: string): string {
  const extension = /(?<=.)\.([^.]+)$/.exec(name)?.[1].toUpperCase() ?? 'TXT';
  if (extension === 'MARKDOWN') return 'MD';
  return extension.slice(0, 4);
}

/** The colours people already know each type by. */
export function fileColor(name: string, format: DocumentFormat): string {
  if (format === 'pdf') return 'var(--pin-type-pdf)';
  if (isSheet(format)) return 'var(--pin-type-sheet)';
  if (format === 'docx' || format === 'doc') return 'var(--pin-type-word)';
  if (format === 'pptx' || format === 'ppt') return 'var(--pin-type-slides)';
  if (format === 'image') return 'var(--pin-type-image)';
  if (/\.(json|toml|ya?ml|ini|conf)$/i.test(name)) return 'var(--pin-type-data)';
  return 'var(--pin-type-text)';
}

const startOfDay = (ms: number) => new Date(ms).setHours(0, 0, 0, 0);

/** "today", "yesterday", a weekday, then the date. */
export function dayText(ms: number, locale: string): string {
  const days = Math.round((startOfDay(Date.now()) - startOfDay(ms)) / 86_400_000);
  if (days === 0 || days === 1) {
    return new Intl.RelativeTimeFormat(locale, { numeric: 'auto' }).format(-days, 'day');
  }
  const date = new Date(ms);
  const words: Intl.DateTimeFormatOptions =
    days > 1 && days < 7
      ? { weekday: 'long' }
      : date.getFullYear() === new Date().getFullYear()
        ? { day: 'numeric', month: 'long' }
        : { day: 'numeric', month: 'long', year: 'numeric' };
  // Saudi settings would give Hijri dates, which the files' own dates in Windows are not.
  return new Intl.DateTimeFormat(`${locale}-u-ca-gregory-nu-latn`, words).format(date);
}
