// node scripts/licenses.mjs <crate> <output file>
// Writes the licence of PinPane and of everything built into <crate>.
// The app itself (crate "pinpane") also carries npm packages and PDFium, whose
// licence files scripts/fetch-pdfium leaves in target/pdfium-licenses.
import { execFileSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const [crate, output] = process.argv.slice(2);
if (!crate || !output) throw new Error('Usage: node scripts/licenses.mjs <crate> <output file>');
const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const read = (file) => readFileSync(file, 'utf8').replace(/\r\n/g, '\n').trim();

const lines = [];
const missing = [];
const texts = new Map(); // wording without spacing -> { text, names }

function add(name, licence, files) {
  lines.push(`${name} - ${licence}`);
  if (!files.length) missing.push(`${name} - ${licence}`);
  for (const file of files) {
    const text = read(file);
    const key = text.replace(/\s+/g, ' ');
    if (!texts.has(key)) texts.set(key, { text, names: new Set() });
    texts.get(key).names.add(name);
  }
}

function licenceFiles(dir) {
  return readdirSync(dir, { withFileTypes: true })
    .filter((f) => /^(licen[cs]e|copying|copyright|notice|unlicense)/i.test(f.name))
    .flatMap((f) => (f.isDirectory() ? readdirSync(join(dir, f.name)).map((n) => join(dir, f.name, n)) : [join(dir, f.name)]))
    .filter((f) => !/\.(rs|js|ts|html)$/i.test(f))
    .sort();
}

function addCrates() {
  const cargo = (...args) => execFileSync('cargo', args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });
  const linked = new Set(
    cargo('tree', '--locked', '-p', crate, '--target', 'all', '-e', 'normal,no-proc-macro', '--prefix', 'none', '--format', '{p}')
      .split('\n')
      .map((l) => l.trim().split(' ').slice(0, 2).join(' ')),
  );
  const { packages } = JSON.parse(cargo('metadata', '--locked', '--format-version', '1'));
  const ours = (p) => !p.source && !p.manifest_path.replaceAll('\\', '/').includes('/vendor/');
  for (const p of packages.sort((a, b) => (a.id < b.id ? -1 : 1))) {
    if (!linked.has(`${p.name} v${p.version}`) || ours(p)) continue;
    add(`${p.name} ${p.version}`, p.license ?? 'see its file', licenceFiles(dirname(p.manifest_path)));
  }
}

function addNpm() {
  const ui = join(root, 'src-ui');
  const seen = new Set();
  const visit = (from, name) => {
    let dir = from;
    while (!existsSync(join(dir, 'node_modules', name, 'package.json'))) {
      if (dirname(dir) === dir) throw new Error(`npm package not installed: ${name}`);
      dir = dirname(dir);
    }
    const real = realpathSync(join(dir, 'node_modules', name));
    if (seen.has(real)) return;
    seen.add(real);
    const pkg = JSON.parse(read(join(real, 'package.json')));
    add(`${pkg.name} ${pkg.version} (npm)`, pkg.license, licenceFiles(real));
    for (const dep of Object.keys(pkg.dependencies ?? {})) visit(real, dep);
  };
  // Svelte and Tailwind are build tools, but parts of them end up in the pages.
  const names = Object.keys(JSON.parse(read(join(ui, 'package.json'))).dependencies);
  for (const name of [...names, 'svelte', 'tailwindcss']) visit(ui, name);
}

function addPdfium() {
  const dir = join(root, 'target', 'pdfium-licenses');
  const files = existsSync(dir) ? readdirSync(dir).sort() : [];
  if (!files.includes('pdfium.txt')) throw new Error(`PDFium licences missing in ${dir}: run scripts/fetch-pdfium first`);
  for (const file of files) {
    const part = file === 'LICENSE' ? 'binary packaging' : basename(file).replace(/\.\w+$/, '');
    add(`PDFium: ${part}`, 'text below', [join(dir, file)]);
  }
}

addCrates();
if (crate === 'pinpane') {
  addNpm();
  addPdfium();
}
if (lines.length < 50) throw new Error(`Only ${lines.length} libraries found for ${crate}`);

const rule = '='.repeat(78);
const body = [read(join(root, 'NOTICE')), '', rule, 'PinPane is built with these libraries', rule, ...lines];
if (missing.length) body.push('', 'These ship no licence file; the licence named here applies:', ...missing);
body.push('', rule, 'PinPane', rule, read(join(root, 'LICENSE')));
for (const { text, names } of texts.values()) body.push('', rule, [...names].join(', '), rule, text);
writeFileSync(output, `${body.join('\n')}\n`);
console.log(`${output}: ${lines.length} libraries, ${texts.size} texts, ${missing.length} without a file`);
