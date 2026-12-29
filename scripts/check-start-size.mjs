// What the window reads before it can show anything must stay small. Run after building src-ui.
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';

const LIMIT = 320_000;
const dist = process.argv[2] ?? join(import.meta.dirname, '../src-ui/dist');
const assets = join(dist, 'assets');
const size = (name) => statSync(join(assets, name)).size;

const read = new Set();
function follow(name) {
  if (read.has(name)) return;
  read.add(name);
  if (!name.endsWith('.js')) return;
  // Only `import … from "./x.js"` and `import "./x.js"`: `import("./x.js")` waits until it is needed.
  const code = readFileSync(join(assets, name), 'utf8');
  for (const [, next] of code.matchAll(/(?:from|import)\s*"\.\/([^"]+\.js)"/g)) follow(next);
}
const page = readFileSync(join(dist, 'index.html'), 'utf8');
for (const [, name] of page.matchAll(/(?:src|href)="\/assets\/([^"]+)"/g)) follow(name);

const languages = readdirSync(assets).filter((name) => /^i18n\.(ar|en)-/.test(name));
if (read.size === 0 || languages.length !== 2 || languages.some((name) => read.has(name))) {
  console.error(`Start code not recognised: read ${[...read]}, languages ${languages}`);
  process.exit(1);
}
const total = [...read].reduce((sum, name) => sum + size(name), Math.max(...languages.map(size)));
console.log(`Start code: ${total} of ${LIMIT} bytes (${[...read].join(', ')} and one language)`);
if (total > LIMIT) {
  console.error('Load something later, or agree on a new limit.');
  process.exit(1);
}
