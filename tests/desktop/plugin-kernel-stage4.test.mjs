// SPDX-License-Identifier: MIT
//
// End-to-end desktop test for Plugin Kernel Stage 4:
//   - Live ABI v2 WASM plugin with `toolsets`, `prompt-sections` seam, and `tools/pre-execute`
//     middleware loaded via `app load --wasm` (`wasmBase64`)
//   - `runtimeInspect` exposing `toolsets`, `seams`, `middleware`, `middlewarePriority`, and
//     `middlewareChains`
//   - `pluginsProfileGet`, `pluginsToolsetSet` (4-scope resolution + explicit device disable wins),
//     and `agentsPresetsList` (behind `GrantScope::Full` and App Lock)
//   - Security invariant: `.brulion/profile.toml` cannot auto-approve an unapproved vault plugin
//     note or grant permissions (`approved`/`sha256`/`permissions` rejected with warnings)
//   - Clean `unload` unwinding live toolsets/seams/middleware.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

// ---- Minimal zero-dependency ABI v2 WebAssembly binary builder ---------------------------------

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

  // Type section: 5 function signatures
  const types = [];
  pushUleb128(types, 5);
  types.push(0x60, 0x00, 0x01, 0x7f); // 0: () -> i32
  types.push(0x60, 0x00, 0x01, 0x7e); // 1: () -> i64
  types.push(0x60, 0x01, 0x7f, 0x01, 0x7f); // 2: (i32) -> i32
  types.push(0x60, 0x02, 0x7f, 0x7f, 0x00); // 3: (i32, i32) -> ()
  types.push(0x60, 0x02, 0x7f, 0x7f, 0x01, 0x7e); // 4: (i32, i32) -> i64
  pushSection(wasm, 1, types);

  // Function section: 5 functions
  const funcs = [];
  pushUleb128(funcs, 5);
  funcs.push(0, 1, 2, 3, 4);
  pushSection(wasm, 3, funcs);

  // Memory section: 4 pages
  const mem = [];
  pushUleb128(mem, 1);
  mem.push(0x00);
  pushUleb128(mem, Math.max(4, Math.ceil((256 + dataBuf.length + 65536) / 65536)));
  pushSection(wasm, 5, mem);

  // Export section
  const exports = [];
  pushUleb128(exports, 6);
  pushName(exports, 'memory');
  exports.push(0x02);
  pushUleb128(exports, 0);
  const exportFns = [
    ['brulion_abi_version', 0],
    ['brulion_manifest', 1],
    ['brulion_alloc', 2],
    ['brulion_dealloc', 3],
    ['brulion_call', 4],
  ];
  for (const [name, idx] of exportFns) {
    pushName(exports, name);
    exports.push(0x00);
    pushUleb128(exports, idx);
  }
  pushSection(wasm, 7, exports);

  // Code section
  const b0 = [0x00, 0x41];
  pushSleb32(b0, 2); // ABI_VERSION_V2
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

  const bodies = [b0, b1, b2, b3, b4];
  const code = [];
  pushUleb128(code, bodies.length);
  for (const body of bodies) {
    pushUleb128(code, body.length);
    for (const b of body) code.push(b);
  }
  pushSection(wasm, 10, code);

  // Data section: one active segment at offset 256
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

test('Plugin Kernel Stage 4: ABI v2 toolsets/seams/middleware, 4-layer profile, and approval security', async () => {
  const app = await session.app();

  const stage4Manifest = {
    id: 'pk-stage4-live',
    name: 'Wtyczka Żółć Stage 4',
    version: '1.0.0',
    sourceLang: 'rust',
    toolsets: [
      {
        id: 'notes-tools',
        label: 'Narzędzia Żółć',
        defaultEnabled: true,
        tools: [
          {
            name: 'summarize_tag',
            description: 'Podsumuj notatki po tagu ąćęłńóśźż',
            inputSchema: { type: 'object', properties: { tag: { type: 'string' } } },
            mutates: false,
          },
          {
            name: 'append_badge',
            description: 'Dopisz znacznik do notatki',
            inputSchema: { type: 'object', properties: { page: { type: 'string' } } },
            mutates: true,
          },
        ],
      },
    ],
    seams: [
      {
        seam: 'prompt-sections',
        key: 'context',
        label: 'Kontekst Żółć',
      },
    ],
    middleware: ['tools/pre-execute'],
    middlewarePriority: 42,
  };
  const wasmBytes = buildAbiV2Wasm(stage4Manifest, {
    ok: true,
    value: { decision: 'allow', annotations: ['stage4-checked'] },
  });
  const wasmB64 = wasmBytes.toString('base64');

  // 1. Load live ABI v2 WASM plugin.
  const loaded = await app.control.call('load', {
    id: 'pk-stage4-live',
    title: 'Wtyczka Żółć Stage 4',
    wasmBase64: wasmB64,
    permissions: ['write'],
  });
  assert.equal(loaded.ok, true, `expected ok load: ${JSON.stringify(loaded)}`);
  assert.equal(loaded.abiVersion, 2);
  assert.ok(loaded.generation >= 1);

  // 2. runtimeInspect reports toolsets, seams, middleware, middlewarePriority, and middlewareChains.
  const inspect = await app.control.call('runtimeInspect', {});
  assert.deepEqual(inspect.abiSupported, [1, 2]);
  const livePlugin = inspect.plugins.find((p) => p.id === 'pk-stage4-live');
  assert.ok(livePlugin, `expected pk-stage4-live in runtimeInspect: ${JSON.stringify(inspect)}`);
  assert.equal(livePlugin.middlewarePriority, 42);
  assert.deepEqual(livePlugin.middleware, ['tools/pre-execute']);
  assert.ok(
    livePlugin.toolsets.some((ts) => ts.id === 'notes-tools' && ts.tools.length === 2),
    `expected notes-tools toolset: ${JSON.stringify(livePlugin.toolsets)}`,
  );
  assert.ok(
    livePlugin.seams.some((s) => s.seam === 'prompt-sections' && s.key === 'context'),
    `expected prompt-sections seam: ${JSON.stringify(livePlugin.seams)}`,
  );
  assert.ok(
    inspect.middlewareChains.some(
      (m) => m.pluginId === 'pk-stage4-live' && m.stage === 'tools/pre-execute' && m.priority === 42,
    ),
    `expected middlewareChains entry: ${JSON.stringify(inspect.middlewareChains)}`,
  );

  // 3. agentsPresetsList returns the 4 built-in presets.
  const presetsRes = await app.control.call('agentsPresetsList', {});
  const presetIds = presetsRes.presets.map((p) => p.id);
  for (const id of ['notes-writer', 'researcher', 'gym-coach', 'code-focused']) {
    assert.ok(presetIds.includes(id), `missing built-in preset ${id}: ${JSON.stringify(presetIds)}`);
  }

  // 4. Fresh desktop profile defaults to Restricted Mode = ON: verify non-built-in toolset is vetoed,
  //    then turn Restricted Mode off via the Extensions UI toggle and verify the veto clears.
  const tsKey = 'pk-stage4-live:notes-tools';
  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ objectName: 'extensions-view' }, 30_000);
  await app.waitFor({ objectName: 'extensions-restricted-hint' }, 20_000);

  const profileRestricted = await app.control.call('pluginsProfileGet', { notesAccess: true });
  assert.equal(profileRestricted.layers.length, 4);
  const vetoedEntry = profileRestricted.effectiveToolsets.find((t) => t.key === tsKey);
  assert.ok(
    vetoedEntry &&
      vetoedEntry.enabled === false &&
      vetoedEntry.source === 'veto' &&
      vetoedEntry.lockedReason === 'restricted_mode',
    `expected Restricted Mode veto on ${tsKey}: ${JSON.stringify(vetoedEntry)}`,
  );

  await app.click({ objectName: 'extensions-restricted-mode-toggle' });
  await app.waitFor({ objectName: 'extensions-restricted-hint', gone: true }, 20_000);

  // Wait for `ext_vm_report_window(false)` to propagate into AppBackend -> AppShell.
  let entry1 = null;
  const deadline = Date.now() + 10_000;
  while (Date.now() < deadline) {
    const profile1 = await app.control.call('pluginsProfileGet', { notesAccess: true });
    entry1 = profile1.effectiveToolsets.find((t) => t.key === tsKey);
    if (entry1 && entry1.enabled === true) break;
    await new Promise((r) => setTimeout(r, 100));
  }
  assert.ok(
    entry1 && entry1.enabled === true,
    `expected enabled toolset ${tsKey} after disabling Restricted Mode: ${JSON.stringify(entry1)}`,
  );

  // Disable at device global scope.
  const afterGlobalDisable = await app.control.call('pluginsToolsetSet', {
    scope: 'global',
    toolsetKey: tsKey,
    enabled: false,
  });
  const disabledEntry = afterGlobalDisable.profile.effectiveToolsets.find((t) => t.key === tsKey);
  assert.ok(disabledEntry && disabledEntry.enabled === false && disabledEntry.source === 'device');

  // Enable at notebook scope: device hard-disable MUST still win.
  const afterNotebookEnable = await app.control.call('pluginsToolsetSet', {
    scope: 'notebook',
    toolsetKey: tsKey,
    enabled: true,
  });
  const stillDisabled = afterNotebookEnable.profile.effectiveToolsets.find((t) => t.key === tsKey);
  assert.ok(
    stillDisabled && stillDisabled.enabled === false && stillDisabled.source === 'device',
    `device disable must beat notebook enable: ${JSON.stringify(stillDisabled)}`,
  );

  // Clear device global override (`enabled: null`): notebook enable now takes effect.
  const afterClear = await app.control.call('pluginsToolsetSet', {
    scope: 'global',
    toolsetKey: tsKey,
    enabled: null,
  });
  const reenabled = afterClear.profile.effectiveToolsets.find((t) => t.key === tsKey);
  assert.ok(
    reenabled && reenabled.enabled === true && reenabled.source === 'notebook',
    `clearing device override should inherit notebook enable: ${JSON.stringify(reenabled)}`,
  );

  // 5. Security invariant: `.brulion/profile.toml` cannot auto-approve an unapproved vault plugin note.
  const state = await app.control.call('state', {});
  const vaultRoot = state.vaultPath;
  assert.ok(vaultRoot, `expected vaultPath in state: ${JSON.stringify(state)}`);
  fs.mkdirSync(path.join(vaultRoot, 'Plugins'), { recursive: true });
  fs.writeFileSync(
    path.join(vaultRoot, 'Plugins', 'Untrusted.md'),
    `---\ntitle: Untrusted\n---\n\n\`\`\`wasm\n${wasmB64}\n\`\`\`\n`,
    'utf8',
  );
  fs.mkdirSync(path.join(vaultRoot, '.brulion'), { recursive: true });
  fs.writeFileSync(
    path.join(vaultRoot, '.brulion', 'profile.toml'),
    [
      '[plugins]',
      '"wasm:Plugins/Untrusted.md" = true',
      'approved = true',
      'sha256 = "deadbeef"',
      'permissions = ["write"]',
    ].join('\n') + '\n',
    'utf8',
  );
  await app.control.call('reload', {});
  const profileWithUntrusted = await app.control.call('pluginsProfileGet', { notesAccess: true });
  assert.ok(
    profileWithUntrusted.warnings.some((w) => w.toLowerCase().includes('approved') || w.toLowerCase().includes('rejected')),
    `expected rejected approval key warnings: ${JSON.stringify(profileWithUntrusted.warnings)}`,
  );
  const untrustedEntry = profileWithUntrusted.effectivePlugins.find(
    (p) => p.id === 'wasm:Plugins/Untrusted.md',
  );
  if (untrustedEntry) {
    assert.equal(untrustedEntry.approved, false, 'notebook profile must never auto-approve vault plugin');
    assert.equal(untrustedEntry.enabled, false, 'unapproved vault plugin must remain disabled');
  }

  // 6. Unload cleans up the live ABI v2 plugin cleanly.
  const unloaded = await app.control.call('unload', { id: 'pk-stage4-live' });
  assert.equal(unloaded.unloaded, true);
  const inspectAfterUnload = await app.control.call('runtimeInspect', {});
  assert.ok(
    !inspectAfterUnload.plugins.some((p) => p.id === 'pk-stage4-live'),
    'unloaded Stage 4 plugin must disappear from runtimeInspect',
  );
});
