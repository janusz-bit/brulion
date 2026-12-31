// SPDX-License-Identifier: MIT
//
// End-to-end desktop test for Plugin Kernel Stage 1:
//   - `load` with `wasmBase64` (`app load --wasm`)
//   - `runtimeInspect` reporting generation, ABI version, ephemeral flag, and effects
//   - atomic rollback when reloading invalid WASM (gen 1 stays live)
//   - `pluginDocsList` / `pluginDocsRead` (including Polish UTF-8 title & path-traversal refusal)
//   - `unload` unwinding the live WASM plugin cleanly.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const FIXTURE_WASM = path.resolve(
  import.meta.dirname,
  '../../rust/crates/brulion-wasm-plugins/tests/fixtures/example_hello.wasm',
);

test('Plugin Kernel Stage 1: live WASM load, rollback, inspect, docs, and unload', async () => {
  const app = await session.app();
  const wasmBytes = fs.readFileSync(FIXTURE_WASM);
  const validB64 = wasmBytes.toString('base64');

  // 1. Load live WASM plugin (gen 1).
  const loaded = await app.control.call('load', {
    id: 'pk-stage1-live',
    title: 'Wtyczka Żółć',
    wasmBase64: validB64,
    permissions: ['write'],
  });
  assert.equal(loaded.ok, true, `expected ok load: ${JSON.stringify(loaded)}`);
  assert.equal(loaded.abiVersion, 1);
  assert.ok(loaded.generation >= 1, `expected positive generation, got ${loaded.generation}`);
  const gen1 = loaded.generation;
  assert.ok(loaded.commands.includes('hello'), `expected hello command: ${JSON.stringify(loaded)}`);

  // 2. runtimeInspect reports the live ephemeral WASM plugin and ABI [1, 2].
  const inspect1 = await app.control.call('runtimeInspect', {});
  assert.deepEqual(inspect1.abiSupported, [1, 2]);
  const live1 = inspect1.plugins.find((p) => p.id === 'pk-stage1-live');
  assert.ok(live1, `expected pk-stage1-live in runtimeInspect: ${JSON.stringify(inspect1.plugins)}`);
  assert.equal(live1.ephemeral, true);
  assert.equal(live1.generation, gen1);

  // 3. Reload with invalid WASM fails AND keeps gen 1 active.
  const bad = await app.control.call('load', {
    id: 'pk-stage1-live',
    title: 'Broken',
    wasmBase64: Buffer.from('not-a-wasm-binary').toString('base64'),
    permissions: ['write'],
  });
  assert.equal(bad.ok, false);
  assert.equal(bad.generation, gen1);

  const inspectAfterFail = await app.control.call('runtimeInspect', {});
  const stillLive = inspectAfterFail.plugins.find((p) => p.id === 'pk-stage1-live');
  assert.ok(stillLive, 'gen 1 must remain active after failed WASM reload');
  assert.equal(stillLive.generation, gen1);

  // 4. Reload with valid WASM advances generation.
  const reloaded = await app.control.call('load', {
    id: 'pk-stage1-live',
    title: 'Wtyczka Żółć v2',
    wasmBase64: validB64,
    permissions: ['write'],
  });
  assert.equal(reloaded.ok, true);
  assert.ok(reloaded.generation > gen1, `expected generation > ${gen1}, got ${reloaded.generation}`);

  // 5. pluginDocsList and pluginDocsRead return Polish title and reject traversal topics.
  const docsList = await app.control.call('pluginDocsList', {});
  assert.ok(
    docsList.plugins.some((d) => d.id === 'pk-stage1-live'),
    `expected pk-stage1-live in pluginDocsList`,
  );
  const docRead = await app.control.call('pluginDocsRead', {
    id: 'pk-stage1-live',
    outline: false,
  });
  assert.ok(
    docRead.content.includes('Wtyczka Żółć v2'),
    `expected Polish title in doc content: ${docRead.content}`,
  );
  await assert.rejects(() =>
    app.control.call('pluginDocsRead', { id: 'pk-stage1-live', topic: '../secret' }),
  );

  // 6. Unload cleans up the live WASM plugin.
  const unloaded = await app.control.call('unload', { id: 'pk-stage1-live' });
  assert.equal(unloaded.unloaded, true);
  assert.ok(!unloaded.live.includes('pk-stage1-live'));

  const inspectAfterUnload = await app.control.call('runtimeInspect', {});
  assert.ok(
    !inspectAfterUnload.plugins.some((p) => p.id === 'pk-stage1-live'),
    'unloaded plugin must disappear from runtimeInspect',
  );
});
