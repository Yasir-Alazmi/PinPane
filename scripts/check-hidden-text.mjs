// node scripts/check-hidden-text.mjs
// Refuses what a reviewer cannot see in a diff: invisible or order-changing characters, and compiled programs.
// Plain direction marks (U+200E, U+200F) and joiners (U+200C, U+200D) stay allowed, because Arabic text needs them.
import { execFileSync } from 'node:child_process';
import { lstatSync, readFileSync } from 'node:fs';

const hidden = /[\u00AD\u061C\u180E\u200B\u202A-\u202E\u2060-\u206F\uFE00-\uFE0F\uFEFF\u{E0000}-\u{E01EF}]/u;
// Windows, Linux and macOS programs and libraries.
const programs = ['4d5a', '7f454c46', 'cffaedfe', 'cefaedfe', 'cafebabe'];

function problem(bytes) {
  if (programs.some((magic) => bytes.subarray(0, magic.length / 2).toString('hex') === magic)) return 'is a compiled program';
  if (bytes.includes(0)) return null; // a picture or another data file
  const lines = bytes.toString('utf8').split('\n');
  const at = lines.findIndex((line) => hidden.test(line));
  if (at < 0) return null;
  const code = hidden.exec(lines[at])[0].codePointAt(0).toString(16).toUpperCase().padStart(4, '0');
  return `has the hidden character U+${code} on line ${at + 1}`;
}

// The check proves itself first, so a broken pattern cannot pass quietly.
const shown = ['let a = 1;', 'مرحبًا\u200E PinPane', 'MIT'].every((text) => problem(Buffer.from(text)) === null);
const caught = ['a\u202Eb', 'a\u200Bb', 'a\u{E0041}b', 'a\uFE01b', 'MZ\u0090'].every((text) => problem(Buffer.from(text)) !== null);
if (!shown || !caught) throw new Error('check-hidden-text.mjs no longer works');

const files = execFileSync('git', ['ls-files', '-z'], { encoding: 'utf8' }).split('\0').filter(Boolean);
const found = files
  .filter((file) => lstatSync(file, { throwIfNoEntry: false })?.isFile())
  .map((file) => [file, problem(readFileSync(file))])
  .filter(([, why]) => why);
for (const [file, why] of found) console.error(`${file} ${why}`);
if (found.length) process.exit(1);
console.log(`No hidden characters or programs in ${files.length} files`);
