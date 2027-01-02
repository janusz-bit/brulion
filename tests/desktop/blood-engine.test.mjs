// SPDX-License-Identifier: MIT
//
// Embedded Blood C11 ABI engine telemetry and live UI RPC routing in the real Tauri v2 desktop
// app (`src-tauri/src/blood_engine.rs`).
//
// Works on BOTH default Tauri builds (where `bloodEngine.available === false` unless
// `BRULION_BLOOD_LIB` is set) AND `--features blood-engine` builds (where `libbrulion_blood` is
// linked directly and handles contract-exact RPCs like `dates.parse` from live React 19 typing).
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const EXPECTED_RUST_TCB_METHODS = [
  'encryption.status',
  'encryption.unlockNote',
  'encryption.lockNote',
  'encryption.encryptNote',
  'encryption.decryptNotePermanently',
  'encryption.encryptInline',
  'encryption.decryptInline',
  'lock.status',
  'lock.configure',
  'lock.lock',
  'lock.unlock',
  'lock.activity',
];

function shiftIso(iso, days) {
  const d = new Date(`${iso}T00:00:00Z`);
  d.setUTCDate(d.getUTCDate() + days);
  return d.toISOString().slice(0, 10);
}

test('app state exposes Blood engine telemetry with all 12 audited Rust TCB methods pinned', async () => {
  const app = await session.app();
  const state = await app.state();

  assert.ok(state.bloodEngine && typeof state.bloodEngine === 'object', JSON.stringify(state));
  const be = state.bloodEngine;
  assert.equal(typeof be.available, 'boolean');
  assert.equal(be.lastTrapCode, 0);
  assert.deepEqual(be.routedMethods, [
    'writing.diff',
    'qr.encode',
    'dates.parse',
    'writing.presets',
    'writing.request',
    'writing.finish',
    'editor.inputRule',
    'editor.pasteHtml',
    'io.formats',
    'page.qr',
    'tags.list',
    'editor.headings',
  ]);
  assert.deepEqual(be.rustTcbPinnedMethods, EXPECTED_RUST_TCB_METHODS);

  if (!be.available) {
    assert.equal(be.linkMode, 'unavailable');
    assert.equal(be.mode, 'off');
    assert.equal(be.routedCalls, 0);
    return;
  }

  assert.equal(be.abiVersion, 1);
  assert.match(be.bloodVersion, /^\d+\.\d+\.\d+/);
  assert.ok(
    be.linkMode === 'compile-time-feature' || be.linkMode === 'dynamic-runtime',
    JSON.stringify(be),
  );
  assert.equal(be.mode, 'active');
  assert.equal(be.activeVaultSynced, true);
  assert.ok(be.syncedPageCount >= 1, JSON.stringify(be));
});

test('typing a natural Polish date in the journal routes live dates.parse through Blood when available', async () => {
  const app = await session.app();
  const initial = (await app.state()).bloodEngine;
  if (!initial?.available || initial.mode !== 'active') {
    return;
  }

  const beforeCalls = initial.routedCalls;
  const expectedTomorrow = shiftIso(await app.today(), 1);

  await app.openBlock({
    text: 'Witaj w Brulionie — to Twój dzisiejszy dziennik #start',
    exact: true,
  });
  await app.key('End');
  await app.type(' ⏰ jutro o 16');

  const afterState = await until(
    async () => {
      const st = await app.state();
      return st.bloodEngine?.routedCalls > beforeCalls ? st : null;
    },
    'live ⏰ jutro o 16 typing triggers Blood dates.parse',
    15_000,
  );

  assert.ok(
    afterState.bloodEngine.routedCalls > beforeCalls,
    `expected routedCalls > ${beforeCalls}, got ${afterState.bloodEngine.routedCalls}`,
  );
  assert.equal(afterState.bloodEngine.lastTrapCode, 0);

  // Confirm the React 19 autocomplete menu rendered the exact date+time parsed by Blood.
  await app.waitFor({ text: `${expectedTomorrow} 16:00` }, 10_000);

  // Dismiss autocomplete & edit cleanly without leaving errors.
  await app.key('Escape');
  await app.key('Escape');
  await app.idle();
  const finalState = await app.state();
  assert.equal(finalState.bloodEngine.lastTrapCode, 0);
  assert.equal(finalState.jsErrors.count, 0, JSON.stringify(finalState.jsErrors.entries));
});
