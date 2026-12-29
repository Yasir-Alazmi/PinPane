import type { IconName } from './components/Icon.svelte';
import type { PinPaneSettings } from './types';

export type SettingsSection =
  | 'general'
  | 'look'
  | 'window'
  | 'files'
  | 'read'
  | 'save'
  | 'wheel'
  | 'addons'
  | 'keys'
  | 'perf'
  | 'about';

/** The switches: settings that are simply on or off. */
export type SettingsFlag = {
  [K in keyof PinPaneSettings]: PinPaneSettings[K] extends boolean ? K : never;
}[keyof PinPaneSettings];

export type SettingsRow =
  | Exclude<SettingsFlag, 'wheelOfferSeen' | 'startShowRecent' | 'startShowFolders'>
  | 'language'
  | 'theme'
  | 'defaultWindowPreset'
  | 'defaultOpacity'
  | 'pdfViewMode'
  | 'pdfZoomMode'
  | 'pdfDefaultZoomPercent'
  | 'markdownFontSize'
  | 'editSaveMode'
  | 'editBackupPolicy'
  | 'wheelTrigger'
  | 'officeXlsxUiScript'
  | 'customise'
  | 'customiseTools'
  | 'addFolder'
  | 'memoryApp'
  | 'memoryDisplay'
  | 'memoryAddons'
  | 'memoryTotal'
  | 'officeCache'
  | 'history'
  | 'resetAll'
  | 'online'
  | 'source'
  | 'licences';

export const SETTINGS_GROUPS: Array<['app' | 'files' | 'more', Array<[SettingsSection, IconName]>]> = [
  ['app', [['general', 'language'], ['look', 'palette'], ['window', 'windowLayout']]],
  ['files', [['files', 'folder'], ['read', 'eye'], ['save', 'save'], ['wheel', 'wand']]],
  ['more', [['addons', 'packs'], ['keys', 'keyboard'], ['perf', 'history'], ['about', 'info']]],
];

/** The core asks for a page by the short name it has always used. */
export function sectionAskedFor(name: string): SettingsSection {
  if (name === 'packs') return 'addons';
  if (name === 'wheel' || name === 'window') return name;
  return 'general';
}
