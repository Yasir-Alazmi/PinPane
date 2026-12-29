import type { OpenFilterCategory } from './types';

export const FILTER_EXTENSIONS: Record<OpenFilterCategory, string[]> = {
  all_supported: [
    'pdf',
    'pptx',
    'xlsx',
    'xlsm',
    'xlsb',
    'xls',
    'ods',
    'csv',
    'tsv',
    'docx',
    'doc',
    'ppt',
    'md',
    'markdown',
    'txt',
    'json',
    'toml',
    'yaml',
    'yml',
    'log',
    'ini',
    'conf',
    'png',
    'jpg',
    'jpeg',
    'webp',
    'gif',
    'bmp',
  ],
  pdf: ['pdf'],
  sheets: ['xlsx', 'xlsm', 'xlsb', 'xls', 'ods', 'csv', 'tsv'],
  text_md: ['md', 'markdown', 'txt', 'json', 'toml', 'yaml', 'yml', 'log', 'ini', 'conf'],
  office: ['docx', 'pptx', 'doc', 'ppt'],
  images: ['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp'],
  all_files: ['*'],
};

export const FILTER_ORDER: OpenFilterCategory[] = [
  'all_supported',
  'pdf',
  'sheets',
  'text_md',
  'office',
  'images',
  'all_files',
];

export function extractParentDirectory(filePath: string): string {
  const idx = Math.max(filePath.lastIndexOf('\\'), filePath.lastIndexOf('/'));
  if (idx <= 0) return '';
  const dir = filePath.slice(0, idx);
  if (/^[A-Za-z]:$/.test(dir)) return `${dir}\\`;
  return dir;
}

export function inferFilterCategory(filePath: string): OpenFilterCategory {
  const slashIdx = Math.max(filePath.lastIndexOf('\\'), filePath.lastIndexOf('/'));
  const base = slashIdx >= 0 ? filePath.slice(slashIdx + 1) : filePath;
  const dotIdx = base.lastIndexOf('.');
  if (dotIdx <= 0 || dotIdx === base.length - 1) return 'all_files';
  const ext = base.slice(dotIdx + 1).toLowerCase();
  for (const cat of ['pdf', 'sheets', 'text_md', 'office', 'images'] as const) {
    if (FILTER_EXTENSIONS[cat].includes(ext)) return cat;
  }
  return 'all_files';
}

export function extractFileTitle(filePath: string): string {
  const normalized = filePath.replaceAll('\\', '/');
  const parts = normalized.split('/').filter(Boolean);
  return parts[parts.length - 1] ?? filePath;
}
