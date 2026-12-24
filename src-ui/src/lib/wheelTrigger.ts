import type { UiStrings } from './i18n';

// Windows virtual-key codes that have a name of their own.
const NAMES: Record<number, string> = {
  0x08: 'Backspace',
  0x09: 'Tab',
  0x0d: 'Enter',
  0x10: 'Shift',
  0x11: 'Ctrl',
  0x12: 'Alt',
  0x14: 'Caps Lock',
  0x20: 'Space',
  0x21: 'Page Up',
  0x22: 'Page Down',
  0x23: 'End',
  0x24: 'Home',
  0x25: '←',
  0x26: '↑',
  0x27: '→',
  0x28: '↓',
  0x2d: 'Insert',
  0x2e: 'Delete',
  0x5b: 'Win',
  0xba: ';',
  0xbb: '=',
  0xbc: ',',
  0xbd: '-',
  0xbe: '.',
  0xbf: '/',
  0xc0: '`',
  0xdb: '[',
  0xdc: '\\',
  0xdd: ']',
  0xde: "'",
};

/** Same rule as `is_usable_trigger` in overlay-os: these end a drag in Windows. */
export function isUsableWheelTrigger(vk: number): boolean {
  return vk > 4 && vk !== 7 && vk !== 0x1b && vk < 0xff && vk !== 229;
}

/** Only the two side buttons work: Windows cancels a drag on the middle and right ones. */
export function mouseButtonToTrigger(button: number): number | null {
  if (button === 3) return 5;
  if (button === 4) return 6;
  return null;
}

export function wheelTriggerLabel(vk: number, strings: UiStrings): string {
  if (vk === 5 || vk === 6) return strings.wheelMouseButton(vk - 1);
  if (vk >= 0x70 && vk <= 0x87) return `F${vk - 0x6f}`;
  if (vk >= 0x60 && vk <= 0x69) return `Num ${vk - 0x60}`;
  if ((vk >= 0x30 && vk <= 0x39) || (vk >= 0x41 && vk <= 0x5a)) return String.fromCharCode(vk);
  return NAMES[vk] ?? `#${vk}`;
}
