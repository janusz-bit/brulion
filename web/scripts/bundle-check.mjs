#!/usr/bin/env node
// Checks the built web bundle (`npm run build` → web/dist) for what a start loads: the entry chunk
// and stylesheet must not carry the modules and rules that are loaded later on purpose
// (docs/PERFORMANCE.md "Cold start"), and index.html must not preload them. Prints the sizes of
// what a start fetches (raw and gzip).
//
// Usage: node scripts/bundle-check.mjs [distDir]   (default: dist)

import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { gzipSync } from 'node:zlib';

const dist = resolve(process.argv[2] ?? 'dist');
const html = readFileSync(join(dist, 'index.html'), 'utf8');
const assets = readdirSync(join(dist, 'assets'));
const failures = [];

/** Files index.html loads or preloads at start. */
const startFiles = [...html.matchAll(/(?:src|href)="\/?(?:[^"]*\/)?(assets\/[^"]+)"/g)].map((m) => m[1]);
const entryJs = [...html.matchAll(/<script type="module"[^>]*src="[^"]*(assets\/index-[^"]+\.js)"/g)].map((m) => m[1]);
const entryCss = startFiles.filter((f) => f.endsWith('.css'));
if (entryJs.length !== 1) failures.push(`expected one entry script in index.html, found ${entryJs.length}`);

/** Chunks that must exist on their own and never load at start. */
const LAZY_CHUNKS = [
  {
    name: 'browserParity',
    why: "the browser build's parity layer (loaded on the WASM path only)",
    markers: ['brulion:browser-sync-etags', 'brulion:browser-automation-rules'],
  },
  {
    name: 'wasmTabs',
    why: "the browser build's tab coordination (loaded on the WASM path only)",
    markers: ['The lock of the tab that saves could not be taken'],
  },
  {
    name: 'WasmPersistenceDialog',
    why: "the browser build's paused-saving dialog (loaded when saving is first paused)",
    markers: ['persistence-start-fresh', '.wp-dialog__actions'],
  },
  {
    name: 'ipcDomBridge',
    why: "the remote control's DOM bridge (loaded with its first request)",
    markers: ['The window does not answer'],
  },
];
/** Stylesheets of lazy views, and a selector each that must not be in the entry stylesheet. */
const LAZY_STYLES = [
  ['SettingsView', '.settings-nav'],
  ['AgentsView', '.agents-unified-switcher'],
  ['CalendarView', '.calendar-weekday'],
  ['GymView', '.gym-rest__time'],
];

const read = (file) => readFileSync(join(dist, file));
const entryText = entryJs.map((f) => read(f).toString('utf8')).join('\n');
const entryCssText = entryCss.map((f) => read(f).toString('utf8')).join('\n');

for (const chunk of LAZY_CHUNKS) {
  const files = assets.filter((f) => f.startsWith(`${chunk.name}-`) && f.endsWith('.js'));
  if (files.length !== 1) {
    failures.push(`${chunk.why}: expected a chunk ${chunk.name}-*.js of its own, found ${files.length}`);
    continue;
  }
  if (startFiles.includes(`assets/${files[0]}`)) {
    failures.push(`${chunk.why}: index.html loads or preloads assets/${files[0]}`);
  }
  for (const marker of chunk.markers) {
    if (entryText.includes(marker)) failures.push(`${chunk.why}: the entry chunk contains "${marker}"`);
  }
}
for (const [view, selector] of LAZY_STYLES) {
  const files = assets.filter((f) => f.startsWith(`${view}-`) && f.endsWith('.css'));
  if (files.length !== 1) failures.push(`${view}: expected a stylesheet ${view}-*.css of its own, found ${files.length}`);
  else if (startFiles.includes(`assets/${files[0]}`)) failures.push(`${view}: index.html loads assets/${files[0]}`);
  if (new RegExp(`${selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?![\\w-])`).test(entryCssText)) {
    failures.push(`${view}: the entry stylesheet contains ${selector}`);
  }
}

const kb = (n) => `${(n / 1000).toFixed(2)} kB`;
for (const file of [...entryJs, ...entryCss]) {
  if (!existsSync(join(dist, file))) continue;
  const bytes = read(file);
  console.log(`${file}  ${kb(bytes.length)}  (gzip ${kb(gzipSync(bytes, { level: 9 }).length)})`);
}
if (failures.length > 0) {
  console.error(`\nbundle-check: ${failures.length} problem(s):\n  ${failures.join('\n  ')}`);
  process.exit(1);
}
console.log('bundle-check: the entry chunk and stylesheet leave out what loads later');
