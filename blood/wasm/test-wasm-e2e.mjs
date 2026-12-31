#!/usr/bin/env node
/**
 * Live Node 22 E2E test suite driving the freestanding pure-Blood WebAssembly
 * binary (`brulion-blood.wasm`) through `brulion-blood-wasm.mjs`.
 */

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { performance } from 'node:perf_hooks';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import {
  BrulionWasmRpcError,
  STATUS_INVALID_ARG,
  installGlobalBridge,
  loadBrulionBloodWasm,
} from './brulion-blood-wasm.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const wasmPath = process.argv[2] || path.join(__dirname, 'build', 'brulion-blood.wasm');

const wasmBytes = readFileSync(wasmPath);
const wasmModule = await WebAssembly.compile(wasmBytes);

let assertions = 0;
function check(cond, msg) {
  assert.ok(cond, msg);
  assertions++;
}
function checkEq(actual, expected, msg) {
  assert.deepStrictEqual(actual, expected, msg);
  assertions++;
}

const latenciesMs = [];
function timedRpc(bridge, method, params = {}) {
  const paramsJson = typeof params === 'string' ? params : JSON.stringify(params);
  const t0 = performance.now();
  const raw = bridge.rpc(method, paramsJson);
  const dt = performance.now() - t0;
  latenciesMs.push(dt);
  return JSON.parse(raw);
}

// ---------------------------------------------------------------------------
// 1. EN / PL / DE demo seeding + global bridge + buildId
// ---------------------------------------------------------------------------
{
  const enBridge = await loadBrulionBloodWasm(wasmModule, { language: 'en-US', installGlobal: true });
  checkEq(globalThis.__BRULION_WASM__, enBridge, 'installGlobal sets globalThis.__BRULION_WASM__');
  checkEq(enBridge.buildId, '0.55.0-blood-wasm', 'EN bridge buildId matches');

  const bootEn = timedRpc(enBridge, 'app.bootstrap');
  checkEq(bootEn.open, true, 'EN bootstrap open');
  checkEq(bootEn.language, 'en', 'EN bootstrap language');
  checkEq(bootEn.canonical_method_count, 237, 'canonical method count is 237');
  check(bootEn.page_count >= 5, `EN seeded >= 5 pages (got ${bootEn.page_count})`);

  const treeEn = timedRpc(enBridge, 'tree.list');
  check(treeEn.pages.includes('Welcome.md'), 'EN vault includes Welcome.md');
  check(treeEn.pages.includes('Flashcards.md'), 'EN vault includes Flashcards.md');
  check(treeEn.pages.some((p) => p.startsWith('journals/')), 'EN vault includes journals');

  const welcomeEn = timedRpc(enBridge, 'page.read', { pageId: 'Welcome.md' });
  check(welcomeEn.content.includes('```calc'), 'EN Welcome.md includes calc block');
  check(welcomeEn.content.includes('#habit'), 'EN Welcome.md includes #habit');
  enBridge.dispose();

  const deBridge = await loadBrulionBloodWasm(wasmModule, { language: 'de-DE' });
  const bootDe = timedRpc(deBridge, 'app.bootstrap');
  checkEq(bootDe.language, 'de', 'DE bootstrap language');
  const treeDe = timedRpc(deBridge, 'tree.list');
  check(treeDe.pages.includes('Willkommen.md'), 'DE vault includes Willkommen.md');
  check(treeDe.pages.includes('Lernkarten.md'), 'DE vault includes Lernkarten.md');
  const dueDe = timedRpc(deBridge, 'flashcards.due');
  check(dueDe.length >= 2, `DE demo has >= 2 due flashcards (got ${dueDe.length})`);
  const gymDe = timedRpc(deBridge, 'gym.summary');
  check(gymDe.session_count >= 1, `DE demo has >= 1 gym session (got ${gymDe.session_count})`);
  deBridge.dispose();
}

// ---------------------------------------------------------------------------
// 2. Full Polish session: RPCs, diacritic search, tasks, calc, FSRS, gym, QR, Vim, backups, crypto
// ---------------------------------------------------------------------------
const plBridge = await loadBrulionBloodWasm(wasmModule, { language: 'pl-PL' });
installGlobalBridge(plBridge);
checkEq(globalThis.__BRULION_WASM__, plBridge, 'installGlobalBridge replaces global');

const rev0 = plBridge.persistenceRevision();
check(rev0 >= 1, `initial persistenceRevision >= 1 (got ${rev0})`);

const bootPl = timedRpc(plBridge, 'app.bootstrap');
checkEq(bootPl.language, 'pl', 'PL bootstrap language');
checkEq(bootPl.open, true, 'PL vault open');
checkEq(plBridge.persistenceRevision(), rev0, 'read-only app.bootstrap does not bump revision');

const statusPl = timedRpc(plBridge, 'vault.status');
checkEq(statusPl.open, true, 'vault.status open');
checkEq(statusPl.vault_root, '/brulion-web', 'vault.status root is /brulion-web');
check(statusPl.page_count >= 5, `PL seeded >= 5 pages (got ${statusPl.page_count})`);

const treePl = timedRpc(plBridge, 'tree.list');
check(treePl.pages.includes('Powitanie.md'), 'PL vault has Powitanie.md');
check(treePl.pages.includes('Fiszki.md'), 'PL vault has Fiszki.md');
check(treePl.pages.filter((p) => p.startsWith('journals/')).length >= 2, 'PL has today & yesterday journals');

// page.create / page.read / page.write + persistenceRevision monotonicity
const created = timedRpc(plBridge, 'page.create', {
  path: 'Zażółć.md',
  content: '# Zażółć\n\nGęślą jaźń i mały żółw na łące.\n- [ ] Sprawdzić silnik WASM 📅 2026-12-26 ⏫\n',
});
checkEq(created.path, 'Zażółć.md', 'page.create path');
const revAfterCreate = plBridge.persistenceRevision();
check(revAfterCreate > rev0, `page.create bumps persistenceRevision (${rev0} -> ${revAfterCreate})`);

const readBack = timedRpc(plBridge, 'page.read', { pageId: 'Zażółć.md' });
check(readBack.content.includes('Gęślą jaźń'), 'page.read returns UTF-8 Polish content');

const written = timedRpc(plBridge, 'page.write', {
  pageId: 'Zażółć.md',
  content: '# Zażółć\n\nGęślą jaźń, żółw i świeżo zaktualizowana treść!\n- [ ] Sprawdzić silnik WASM 📅 2026-12-26 ⏫\n',
});
check(written.content.includes('świeżo zaktualizowana'), 'page.write updates content');
const revAfterWrite = plBridge.persistenceRevision();
check(revAfterWrite > revAfterCreate, 'page.write bumps persistenceRevision');

// search.query with Polish diacritic folding ("zazolc" / "zolw" matches "Zażółć" / "żółw")
const hitsAscii = timedRpc(plBridge, 'search.query', { query: 'zolw' });
check(hitsAscii.length >= 1, `ASCII search 'zolw' matches Polish 'żółw' (hits=${hitsAscii.length})`);
const hitsUtf8 = timedRpc(plBridge, 'search.query', { query: 'gęślą' });
check(hitsUtf8.some((h) => h.path === 'Zażółć.md'), 'UTF-8 search matches Zażółć.md');

// tasks.list & tasks.toggle
const tasksBefore = timedRpc(plBridge, 'tasks.list', { includeDone: false });
const wasmTask = tasksBefore.find((t) => t.path === 'Zażółć.md');
check(wasmTask !== undefined, 'tasks.list finds open task in Zażółć.md');
const toggled = timedRpc(plBridge, 'tasks.toggle', {
  pageId: wasmTask.path,
  lineIdx: wasmTask.line_idx,
});
checkEq(toggled.completed, true, 'tasks.toggle marks task completed');
const revAfterToggle = plBridge.persistenceRevision();
check(revAfterToggle > revAfterWrite, 'tasks.toggle bumps persistenceRevision');

// Habits summary from seeded #habit + habit:: daily
const habits = timedRpc(plBridge, 'habits.summary');
check(habits.length >= 1, `habits.summary finds seeded habit (got ${habits.length})`);
check(habits[0].current_streak >= 1, `seeded habit has streak >= 1 (got ${habits[0].current_streak})`);

// Calc block evaluation via canonical format.convert (mode: eval_calc)
const calcRes = timedRpc(plBridge, 'format.convert', {
  mode: 'eval_calc',
  text: 'budzet = 4200\nczynsz = 1850\nbudzet - czynsz',
});
check(calcRes.output.includes('2350'), `calc evaluation computes 4200 - 1850 = 2350 (got ${calcRes.output})`);

// Flashcards due from seeded Q:/A: deck
const duePl = timedRpc(plBridge, 'flashcards.due');
check(duePl.length >= 2, `flashcards.due returns >= 2 cards (got ${duePl.length})`);
check(duePl[0].question.includes('Q:'), 'flashcard preserves Q: prompt');
check(duePl[0].answer.includes('A:'), 'flashcard preserves A: answer');

// Gym stats / summary from seeded workout log
const gymPl = timedRpc(plBridge, 'gym.summary');
check(gymPl.session_count >= 1, `gym.summary session_count >= 1 (got ${gymPl.session_count})`);
check(gymPl.total_tonnage_kg > 0, `gym.summary total_tonnage_kg > 0 (got ${gymPl.total_tonnage_kg})`);

// QR code encoding
const qr = timedRpc(plBridge, 'qr.encode', { data: 'https://brulion.app/wasm' });
check(typeof qr.svg === 'string' && qr.svg.includes('<svg'), 'qr.encode produces SVG');

// Modal Vim feed
const vim = timedRpc(plBridge, 'vim.feed', { text: 'Pierwsza linia\nDruga linia', keys: 'jdd' });
checkEq(vim.lines, ['Pierwsza linia'], 'vim.feed deletes second line with jdd');

// Backups create
const backup = timedRpc(plBridge, 'backups.create', {});
check(typeof backup.id === 'string' && backup.id.length > 0, `backups.create returns manifest id (${backup.id})`);
const revAfterBackup = plBridge.persistenceRevision();
check(revAfterBackup > revAfterToggle, 'backups.create bumps persistenceRevision');

// Fail-closed RustCryptoFfi (encryption.status & lock.status -> delegate_rust_ffi)
for (const cryptoMethod of ['encryption.status', 'lock.status']) {
  let caught = null;
  try {
    plBridge.rpc(cryptoMethod, '{}');
  } catch (err) {
    caught = err;
  }
  check(caught instanceof BrulionWasmRpcError, `${cryptoMethod} throws BrulionWasmRpcError`);
  checkEq(caught.code, 'delegate_rust_ffi', `${cryptoMethod} fails closed with delegate_rust_ffi`);
  check(caught.message.includes('contracts/brulion_ffi.h'), `${cryptoMethod} names contracts/brulion_ffi.h`);
}
checkEq(
  plBridge.persistenceRevision(),
  revAfterBackup,
  'fail-closed crypto RPCs do not bump persistenceRevision',
);

// ---------------------------------------------------------------------------
// 3. Re-entrant subscribe listener calling rpc() synchronously inside callback
// ---------------------------------------------------------------------------
{
  const observedEvents = [];
  let reentrantReadTitle = '';
  const unsub = plBridge.subscribe((eventJson) => {
    const ev = JSON.parse(eventJson);
    observedEvents.push(ev);
    if (ev.kind === 'PageCreated') {
      // Synchronous re-entrant RPC call inside subscriber callback!
      const detail = JSON.parse(plBridge.rpc('page.read', JSON.stringify({ pageId: 'Reentrancy.md' })));
      reentrantReadTitle = detail.title;
    }
  });

  timedRpc(plBridge, 'page.create', {
    path: 'Reentrancy.md',
    content: '# Reentrancy\nSynchronous callback read works!\n',
  });
  check(observedEvents.some((e) => e.kind === 'PageCreated'), 'subscribe received PageCreated event');
  checkEq(reentrantReadTitle, 'Reentrancy', 're-entrant rpc() inside subscribe succeeded');
  unsub();

  const countBefore = observedEvents.length;
  timedRpc(plBridge, 'page.write', { path: 'Reentrancy.md', content: '# Reentrancy\nAfter unsub\n' });
  checkEq(observedEvents.length, countBefore, 'unsubscribed listener receives no more events');
}

// ---------------------------------------------------------------------------
// 4. Vault file binary I/O + Snapshot export -> fresh WASM session import roundtrip
// ---------------------------------------------------------------------------
const samplePngBytes = new Uint8Array([
  0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a,
  0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
  0xff, 0xfe, 0x80, 0x7f, 0x01, 0x02, 0xde, 0xad, 0xbe, 0xef,
]);

const revBeforeBin = plBridge.persistenceRevision();
plBridge.writeVaultFile('assets/logo.png', samplePngBytes);
check(plBridge.persistenceRevision() > revBeforeBin, 'writeVaultFile bumps persistenceRevision');

const readPng = plBridge.readVaultFile('assets/logo.png');
check(readPng instanceof Uint8Array, 'readVaultFile returns Uint8Array');
checkEq(Array.from(readPng), Array.from(samplePngBytes), 'binary PNG bytes roundtrip in vault');
checkEq(plBridge.readVaultFile('assets/does-not-exist.png'), null, 'missing file returns null');

// Vault file jail checks
for (const badPath of ['../escape.md', '/etc/passwd', '.brulion/chats/secret.json', 'a\\b.md']) {
  assert.throws(() => plBridge.writeVaultFile(badPath, new Uint8Array([1, 2, 3])), `writeVaultFile rejects ${badPath}`);
  assertions++;
  assert.throws(() => plBridge.readVaultFile(badPath), `readVaultFile rejects ${badPath}`);
  assertions++;
}

const listed = JSON.parse(plBridge.listVaultFiles());
check(listed.some((f) => f.path === 'assets/logo.png' && f.size === samplePngBytes.length), 'listVaultFiles includes binary asset');
check(listed.every((f) => !f.path.toLowerCase().startsWith('.brulion/chats')), 'listVaultFiles excludes .brulion/chats');

const exportedSnapshotJson = plBridge.exportSnapshot();
const exportedSnapObj = JSON.parse(exportedSnapshotJson);
checkEq(exportedSnapObj.version, 1, 'exported snapshot version is 1');
checkEq(exportedSnapObj.vault_path, '/brulion-web', 'exported snapshot vault_path');
const pngEntry = exportedSnapObj.entries.find((e) => e.path === 'assets/logo.png');
check(pngEntry && pngEntry.encoding === 'base64', 'binary PNG encoded as base64 in snapshot');
const plEntry = exportedSnapObj.entries.find((e) => e.path === 'Zażółć.md');
check(plEntry && plEntry.encoding === 'utf8' && plEntry.content.includes('Gęślą jaźń'), 'Polish note encoded as utf8 in snapshot');

// Fresh WASM session with TINY initialOutBytes=8 to stress-test two-phase STATUS_BUFFER_TOO_SMALL on every call!
const restoredBridge = await loadBrulionBloodWasm(wasmModule, {
  language: 'en',
  initialOutBytes: 8,
});
const restoredEvents = [];
restoredBridge.subscribe((evJson) => restoredEvents.push(JSON.parse(evJson)));

const revBeforeImport = restoredBridge.persistenceRevision();
restoredBridge.importSnapshot(exportedSnapshotJson);
const revAfterImport = restoredBridge.persistenceRevision();
check(revAfterImport > revBeforeImport, 'importSnapshot bumps persistenceRevision');
check(restoredEvents.some((e) => e.kind === 'VaultOpened'), 'importSnapshot emits VaultOpened event (even under 8-byte buffer retry)');

const restoredPl = timedRpc(restoredBridge, 'page.read', { pageId: 'Zażółć.md' });
check(restoredPl.content.includes('świeżo zaktualizowana'), 'restored session preserves Polish UTF-8 note');
const restoredPng = restoredBridge.readVaultFile('assets/logo.png');
checkEq(Array.from(restoredPng), Array.from(samplePngBytes), 'restored session preserves binary PNG byte-for-byte');

// Mutating RPC under 8-byte buffer MUST NOT execute twice!
const twoPhaseCreate = timedRpc(restoredBridge, 'page.create', {
  path: 'TwoPhaseOnce.md',
  content: '# TwoPhaseOnce\nCreated exactly once even with 8-byte initial buffer!\n',
});
checkEq(twoPhaseCreate.path, 'TwoPhaseOnce.md', 'two-phase mutating page.create executes exactly once');

// Direct file write + reloadVault + deleteVaultFile
restoredBridge.writeVaultFile('DirectSync.md', new TextEncoder().encode('# DirectSync\nWritten via sync API\n'));
restoredBridge.reloadVault();
const directRead = timedRpc(restoredBridge, 'page.read', { pageId: 'DirectSync.md' });
check(directRead.content.includes('Written via sync API'), 'reloadVault indexes direct file writes');
checkEq(restoredBridge.deleteVaultFile('DirectSync.md'), true, 'deleteVaultFile returns true for existing file');
checkEq(restoredBridge.deleteVaultFile('DirectSync.md'), false, 'deleteVaultFile returns false when absent');

// ---------------------------------------------------------------------------
// 5. Atomic Snapshot Jail Rejection (malicious snapshot leaves vault 100% untouched!)
// ---------------------------------------------------------------------------
const snapshotBeforeAttacks = restoredBridge.exportSnapshot();
const revBeforeAttacks = restoredBridge.persistenceRevision();

const maliciousSnapshots = [
  {
    label: 'traversal ../pwn.md with decoy',
    json: JSON.stringify({
      version: 1,
      vault_path: '/brulion-web',
      entries: [
        { path: 'Decoy.md', encoding: 'utf8', content: 'MUST NOT BE WRITTEN' },
        { path: '../pwn.md', encoding: 'utf8', content: 'pwned' },
      ],
    }),
  },
  {
    label: 'private .brulion/chats/x.json with decoy',
    json: JSON.stringify({
      version: 1,
      vault_path: '/brulion-web',
      entries: [
        { path: 'Decoy.md', encoding: 'utf8', content: 'MUST NOT BE WRITTEN' },
        { path: '.brulion/chats/x.json', encoding: 'utf8', content: '{"secret":true}' },
      ],
    }),
  },
  {
    label: 'absolute /etc/passwd',
    json: JSON.stringify({
      version: 1,
      vault_path: '/brulion-web',
      entries: [{ path: '/etc/passwd', encoding: 'utf8', content: 'root' }],
    }),
  },
  {
    label: 'NUL byte path',
    json: JSON.stringify({
      version: 1,
      vault_path: '/brulion-web',
      entries: [{ path: 'a\u0000b.md', encoding: 'utf8', content: 'nul' }],
    }),
  },
  {
    label: 'Windows drive letter C:/evil.md',
    json: JSON.stringify({
      version: 1,
      vault_path: '/brulion-web',
      entries: [{ path: 'C:/evil.md', encoding: 'utf8', content: 'win' }],
    }),
  },
  {
    label: 'unsupported version 99',
    json: JSON.stringify({ version: 99, vault_path: '/brulion-web', entries: [] }),
  },
  {
    label: 'invalid base64 payload',
    json: JSON.stringify({
      version: 1,
      vault_path: '/brulion-web',
      entries: [{ path: 'bad.bin', encoding: 'base64', content: '!!!not-base64!!!' }],
    }),
  },
];

for (const attack of maliciousSnapshots) {
  assert.throws(
    () => restoredBridge.importSnapshot(attack.json),
    `importSnapshot must reject ${attack.label}`,
  );
  assertions++;
}

checkEq(
  restoredBridge.persistenceRevision(),
  revBeforeAttacks,
  'rejected snapshot attacks never bump persistenceRevision',
);
checkEq(
  restoredBridge.exportSnapshot(),
  snapshotBeforeAttacks,
  'rejected snapshot attacks leave vault 100% byte-for-byte unmodified',
);
checkEq(restoredBridge.readVaultFile('Decoy.md'), null, 'decoy file from rejected snapshot was never written');

// ---------------------------------------------------------------------------
// 6. Dispose safety & raw double-dispose immunity (STATUS_INVALID_ARG, never traps)
// ---------------------------------------------------------------------------
const rawHandle = restoredBridge._debug.getHandle();
const rawExports = restoredBridge._debug.exports;
restoredBridge.dispose();
restoredBridge.dispose(); // idempotent JS dispose
const doubleDisposeStatus = rawExports.brulion_wasm_dispose(rawHandle) >>> 0;
checkEq(doubleDisposeStatus, STATUS_INVALID_ARG, 'raw double-dispose returns STATUS_INVALID_ARG');
const zeroDisposeStatus = rawExports.brulion_wasm_dispose(0n) >>> 0;
checkEq(zeroDisposeStatus, STATUS_INVALID_ARG, 'zero handle dispose returns STATUS_INVALID_ARG');

assert.throws(
  () => restoredBridge.rpc('vault.status', '{}'),
  (err) => err instanceof BrulionWasmRpcError && err.code === 'bridge_disposed',
  'rpc after dispose throws bridge_disposed',
);
assertions++;

plBridge.dispose();

// ---------------------------------------------------------------------------
// Latency Summary
// ---------------------------------------------------------------------------
const sorted = [...latenciesMs].sort((a, b) => a - b);
const avg = sorted.reduce((acc, v) => acc + v, 0) / sorted.length;
const p50 = sorted[Math.floor(sorted.length * 0.5)];
const p95 = sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95))];
const max = sorted[sorted.length - 1];

console.log(
  `PASS: brulion-blood-wasm Node 22 E2E — ${assertions} assertions passed, ` +
    `${sorted.length} live RPC calls (avg=${avg.toFixed(2)}ms, p50=${p50.toFixed(2)}ms, ` +
    `p95=${p95.toFixed(2)}ms, max=${max.toFixed(2)}ms)`,
);
