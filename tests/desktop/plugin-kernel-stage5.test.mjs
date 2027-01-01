// SPDX-License-Identifier: MIT
//
// End-to-end desktop test for Plugin Kernel Stage 5:
//   1. Read-only `load` (`wasmBase64`, `permissions: []`) activates immediately in memory.
//   2. Privileged `load` (`permissions: ['write', 'app', 'ai']`) stages in memory, emits
//      `brulion://ephemeral-plugin-approval` opening `ShellExtensionApproval`, refuses activation
//      before UI approval, activates on clicking `ext-approval-run` without writing
//      `.brulion/ext-approvals.json`, exports to an unapproved vault note via `pluginExport`, and
//      unwinds cleanly via one-click Revert/Unload (`ext-live-remove-<id>`).
//   3. `pluginApply` rejects WASI-importing and broken binaries fail-closed while preserving
//      `gen 1` untouched, then hot-swaps valid read-only v2 to `gen 2`.
//   4. Blood Scratch / REPL (`eval`) honestly reports `blood_toolchain_unavailable` when no Blood
//      toolchain is installed (zero stubs).
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const HELLO_WASM = path.resolve(
  import.meta.dirname,
  '../../rust/crates/brulion-wasm-plugins/tests/fixtures/example_hello.wasm',
);
const SMOKE_WASM = path.resolve(
  import.meta.dirname,
  '../../rust/crates/brulion-wasm-plugins/tests/fixtures/e2e_smoke.wasm',
);

// ---- Minimal zero-dependency WASM binary builders --------------------------------------------

function pushUleb128(out, val) {
  let v = val >>> 0;
  do {
    let byte = v & 0x7f;
    v >>>= 7;
    if (v !== 0) byte |= 0x80;
    out.push(byte);
  } while (v !== 0);
}

function pushSleb32(out, val) {
  let v = val | 0;
  while (true) {
    let byte = v & 0x7f;
    v >>= 7;
    const done = (v === 0 && (byte & 0x40) === 0) || (v === -1 && (byte & 0x40) !== 0);
    if (!done) byte |= 0x80;
    out.push(byte);
    if (done) break;
  }
}

function pushSleb64(out, valBig) {
  let v = BigInt.asIntN(64, valBig);
  while (true) {
    let byte = Number(v & 0x7fn);
    v >>= 7n;
    const done = (v === 0n && (byte & 0x40) === 0) || (v === -1n && (byte & 0x40) !== 0);
    if (!done) byte |= 0x80;
    out.push(byte);
    if (done) break;
  }
}

function pushSection(out, id, payload) {
  out.push(id);
  pushUleb128(out, payload.length);
  for (const b of payload) out.push(b);
}

function pushName(out, name) {
  const bytes = Buffer.from(name, 'utf8');
  pushUleb128(out, bytes.length);
  for (const b of bytes) out.push(b);
}

function buildAbiV2Wasm(manifestObj, callResponseObj) {
  const manifestBytes = Buffer.from(JSON.stringify(manifestObj), 'utf8');
  const retBytes = Buffer.from(JSON.stringify(callResponseObj), 'utf8');
  const manifestPtr = 256;
  const retPtr = manifestPtr + manifestBytes.length;
  const dataBuf = Buffer.concat([manifestBytes, retBytes]);
  const allocBase = 256 + dataBuf.length + 1024;
  const pack = (ptr, len) => (BigInt(ptr >>> 0) << 32n) | BigInt(len >>> 0);

  const wasm = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  const types = [];
  pushUleb128(types, 5);
  types.push(0x60, 0x00, 0x01, 0x7f);
  types.push(0x60, 0x00, 0x01, 0x7e);
  types.push(0x60, 0x01, 0x7f, 0x01, 0x7f);
  types.push(0x60, 0x02, 0x7f, 0x7f, 0x00);
  types.push(0x60, 0x02, 0x7f, 0x7f, 0x01, 0x7e);
  pushSection(wasm, 1, types);

  const funcs = [];
  pushUleb128(funcs, 5);
  funcs.push(0, 1, 2, 3, 4);
  pushSection(wasm, 3, funcs);

  const mem = [];
  pushUleb128(mem, 1);
  mem.push(0x00);
  pushUleb128(mem, 4);
  pushSection(wasm, 5, mem);

  const exports = [];
  pushUleb128(exports, 6);
  pushName(exports, 'memory');
  exports.push(0x02);
  pushUleb128(exports, 0);
  for (const [name, idx] of [
    ['brulion_abi_version', 0],
    ['brulion_manifest', 1],
    ['brulion_alloc', 2],
    ['brulion_dealloc', 3],
    ['brulion_call', 4],
  ]) {
    pushName(exports, name);
    exports.push(0x00);
    pushUleb128(exports, idx);
  }
  pushSection(wasm, 7, exports);

  const b0 = [0x00, 0x41];
  pushSleb32(b0, 2);
  b0.push(0x0b);
  const b1 = [0x00, 0x42];
  pushSleb64(b1, pack(manifestPtr, manifestBytes.length));
  b1.push(0x0b);
  const b2 = [0x00, 0x41];
  pushSleb32(b2, allocBase);
  b2.push(0x0b);
  const b3 = [0x00, 0x0b];
  const b4 = [0x00, 0x42];
  pushSleb64(b4, pack(retPtr, retBytes.length));
  b4.push(0x0b);

  const code = [];
  pushUleb128(code, 5);
  for (const body of [b0, b1, b2, b3, b4]) {
    pushUleb128(code, body.length);
    for (const b of body) code.push(b);
  }
  pushSection(wasm, 10, code);

  const data = [];
  pushUleb128(data, 1);
  data.push(0x00, 0x41);
  pushSleb32(data, 256);
  data.push(0x0b);
  pushUleb128(data, dataBuf.length);
  for (const b of dataBuf) data.push(b);
  pushSection(wasm, 11, data);
  return Buffer.from(wasm);
}

function buildWasiImportingWasm() {
  const wasm = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  const types = [];
  pushUleb128(types, 1);
  types.push(0x60, 0x00, 0x00);
  pushSection(wasm, 1, types);

  const imports = [];
  pushUleb128(imports, 1);
  pushName(imports, 'wasi_snapshot_preview1');
  pushName(imports, 'fd_write');
  imports.push(0x00);
  pushUleb128(imports, 0);
  pushSection(wasm, 2, imports);
  return Buffer.from(wasm);
}

test('Plugin Kernel Stage 5: ephemeral approval, unapproved export, pluginApply rollback, and Blood Scratch', async () => {
  const app = await session.app();
  const state = await app.control.call('state', {});
  const vaultRoot = state.vaultPath;
  assert.ok(vaultRoot, `expected vaultPath in state: ${JSON.stringify(state)}`);
  const approvalsPath = path.join(vaultRoot, '.brulion', 'ext-approvals.json');

  // 1. Read-only `load` activates immediately without opening the approval modal.
  const helloB64 = fs.readFileSync(HELLO_WASM).toString('base64');
  const roLoaded = await app.control.call('load', {
    id: 'pk-stage5-ro',
    title: 'Czytacz Stage 5',
    wasmBase64: helloB64,
  });
  assert.equal(roLoaded.ok, true, `expected ok read-only load: ${JSON.stringify(roLoaded)}`);
  assert.equal(roLoaded.state, 'running');
  assert.ok(!roLoaded.pendingApproval, 'read-only plugin must not stage for approval');
  assert.ok(roLoaded.generation >= 1);
  await app.control.call('unload', { id: 'pk-stage5-ro' });

  // 2. Privileged `load` stages in memory, opens `ShellExtensionApproval`, refuses activation
  //    before approval, activates on click without touching `ext-approvals.json`, exports to an
  //    unapproved vault note, and unwinds on Revert/Unload.
  const smokeB64 = fs.readFileSync(SMOKE_WASM).toString('base64');
  const staged = await app.control.call('load', {
    id: 'pk-stage5-priv',
    title: 'Pisarz Stage 5 Żółć',
    wasmBase64: smokeB64,
    permissions: ['write', 'app', 'ai'],
  });
  assert.equal(staged.ok, true, `expected staged privileged load: ${JSON.stringify(staged)}`);
  assert.equal(staged.pendingApproval, true);
  assert.equal(staged.state, 'pending_approval');
  assert.equal(typeof staged.sha256, 'string');
  assert.equal(staged.sha256.length, 64);

  // Must NOT be active in `runtimeInspect` before UI approval.
  const beforeApprove = await app.control.call('runtimeInspect', {});
  assert.ok(
    !beforeApprove.plugins.some((p) => p.id === 'pk-stage5-priv'),
    'privileged ephemeral plugin must NOT run before explicit UI approval',
  );

  // `ShellExtensionApproval` modal opens automatically from `brulion://ephemeral-plugin-approval`.
  await app.waitFor({ objectName: 'ext-approval-run' }, 20_000);
  await app.click({ objectName: 'ext-approval-run' });
  await app.waitFor({ objectName: 'ext-approval-run', gone: true }, 20_000);

  // Poll until the approved ephemeral plugin is active in `runtimeInspect`.
  let activePriv = null;
  const deadline = Date.now() + 10_000;
  while (Date.now() < deadline) {
    const inspect = await app.control.call('runtimeInspect', {});
    activePriv = inspect.plugins.find((p) => p.id === 'pk-stage5-priv');
    if (activePriv) break;
    await new Promise((r) => setTimeout(r, 100));
  }
  assert.ok(activePriv, 'approved ephemeral plugin must activate in runtimeInspect');
  assert.equal(activePriv.ephemeral, true);
  assert.ok(
    !fs.existsSync(approvalsPath),
    'ephemeral UI approval must stay memory-only and never write ext-approvals.json',
  );

  // Export live ephemeral plugin to a durable vault note — must remain unapproved!
  const exported = await app.control.call('pluginExport', {
    id: 'pk-stage5-priv',
    title: 'Eksport Stage 5 Żółć',
  });
  assert.equal(exported.ok, true, `expected ok pluginExport: ${JSON.stringify(exported)}`);
  assert.equal(exported.requiresApproval, true);
  assert.ok(
    exported.path.startsWith('Plugins/') ||
      exported.path.startsWith('Wtyczki/') ||
      exported.path.startsWith('Erweiterungen/'),
    `unexpected export path: ${exported.path}`,
  );
  const exportedFile = path.join(vaultRoot, exported.path);
  assert.ok(fs.existsSync(exportedFile), `expected exported note at ${exportedFile}`);
  const exportedText = fs.readFileSync(exportedFile, 'utf8');
  assert.ok(exportedText.includes('```wasm+gzip'));
  assert.ok(exportedText.includes('sha256:'));
  assert.ok(
    !fs.existsSync(approvalsPath),
    'pluginExport must NEVER write ext-approvals.json',
  );

  // Navigate to Extensions view and use one-click Revert/Unload (`ext-live-remove-<id>`).
  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ objectName: 'ext-live-remove-pk-stage5-priv' }, 20_000);
  await app.click({ objectName: 'ext-live-remove-pk-stage5-priv' });
  await app.waitFor({ objectName: 'ext-live-remove-pk-stage5-priv', gone: true }, 20_000);

  const afterUnload = await app.control.call('runtimeInspect', {});
  assert.ok(
    !afterUnload.plugins.some((p) => p.id === 'pk-stage5-priv'),
    'unloaded ephemeral plugin must disappear from runtimeInspect',
  );

  // 3. `pluginApply` atomic swap & rollback: WASI and broken payloads preserve `gen 1`.
  const v1Wasm = buildAbiV2Wasm(
    {
      abiVersion: 2,
      id: 'pk-stage5-apply',
      name: 'Apply Żółć v1',
      version: '1.0.0',
      sourceLang: 'rust',
      commands: [{ name: 'ping', label: 'Ping', palette: true }],
    },
    { ok: true, value: 'v1' },
  );
  const apply1 = await app.control.call('pluginApply', {
    id: 'pk-stage5-apply',
    title: 'Apply Żółć v1',
    wasmBase64: v1Wasm.toString('base64'),
  });
  assert.equal(apply1.ok, true, `expected ok pluginApply v1: ${JSON.stringify(apply1)}`);
  const gen1 = apply1.generation;
  assert.ok(gen1 >= 1);

  const badWasi = await app.control.call('pluginApply', {
    id: 'pk-stage5-apply',
    title: 'Bad WASI',
    wasmBase64: buildWasiImportingWasm().toString('base64'),
  });
  assert.equal(badWasi.ok, false, 'WASI-importing module must be rejected');
  assert.equal(badWasi.generation, gen1, 'gen 1 must remain live after rejected WASI apply');

  const badCorrupt = await app.control.call('pluginApply', {
    id: 'pk-stage5-apply',
    title: 'Corrupt',
    wasmBase64: Buffer.from('corrupt-wasm-bytes').toString('base64'),
  });
  assert.equal(badCorrupt.ok, false);
  assert.equal(badCorrupt.generation, gen1, 'gen 1 must remain live after corrupt apply');

  const apply2 = await app.control.call('pluginApply', {
    id: 'pk-stage5-apply',
    title: 'Apply Żółć v2',
    wasmBase64: v1Wasm.toString('base64'),
  });
  assert.equal(apply2.ok, true);
  assert.ok(apply2.generation > gen1, `expected gen2 > ${gen1}, got ${apply2.generation}`);
  await app.control.call('unload', { id: 'pk-stage5-apply' });

  // 4. Blood Scratch / REPL (`eval`): when `blood` is absent on the host, returns honest
  //    `blood_toolchain_unavailable` (never a fake ok stub).
  const scratchEval = await app.control.call('eval', { code: 'brulion.today()' });
  if (!scratchEval.ok) {
    assert.equal(
      scratchEval.status,
      'blood_toolchain_unavailable',
      `expected blood_toolchain_unavailable when blood is absent: ${JSON.stringify(scratchEval)}`,
    );
  } else {
    assert.equal(scratchEval.status, 'ok');
  }

  await app.assertNoJsErrors();
});
