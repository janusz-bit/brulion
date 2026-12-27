#!/usr/bin/env node
/**
 * Live Node 22 ABI v1 E2E verification suite for all 4 pure-Blood compiled
 * WebAssembly built-in plugins (`nawyki`, `silownia`, `fiszki`, `asystent`).
 *
 * Verifies:
 *   1. Strict WASM binary contract: ONLY `brulion.host_call` & `brulion.host_read_result`
 *      imports (ZERO `env`, ZERO WASI, ZERO memory/table/global imports), exact ABI v1
 *      function type signatures, ZERO SIMD128 `v128` types, and all 6 required guest
 *      exports (`memory`, `brulion_abi_version`, `brulion_alloc`, `brulion_dealloc`,
 *      `brulion_manifest`, `brulion_call`).
 *   2. Exact `wasmi` lifecycle (instantiated WITHOUT calling `__wasm_call_ctors()`).
 *   3. Memory safety & deallocation (`brulion_alloc` / `brulion_dealloc` boundary checks,
 *      200-cycle alloc/free stability, fail-closed invalid UTF-8 / malformed JSON).
 *   4. Trilingual PL / EN / DE manifests on all 4 plugins.
 *   5. Real commands, views, actions, macros, variables, store persistence, vault path
 *      jail enforcement (path traversal blocked), and fail-closed permission denials
 *      across all 4 plugins over live `brulion.host_call` / `brulion.host_read_result`.
 */

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const buildDir = process.argv[2] || path.join(__dirname, 'build');

const PLUGIN_IDS = ['nawyki', 'silownia', 'fiszki', 'asystent'];
const REQUIRED_EXPORTS = [
  { name: 'memory', kind: 'memory' },
  { name: 'brulion_abi_version', kind: 'function', sig: '() -> (i32)' },
  { name: 'brulion_alloc', kind: 'function', sig: '(i32) -> (i32)' },
  { name: 'brulion_dealloc', kind: 'function', sig: '(i32,i32) -> ()' },
  { name: 'brulion_manifest', kind: 'function', sig: '() -> (i64)' },
  { name: 'brulion_call', kind: 'function', sig: '(i32,i32) -> (i64)' },
];
const EXPECTED_IMPORTS = [
  { module: 'brulion', name: 'host_call', kind: 'function', sig: '(i32,i32,i32,i32) -> (i64)' },
  { module: 'brulion', name: 'host_read_result', kind: 'function', sig: '(i32,i32) -> (i32)' },
];

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder('utf-8', { fatal: true });

let assertions = 0;
function check(cond, msg) {
  assert.ok(cond, msg);
  assertions++;
}
function checkEq(actual, expected, msg) {
  assert.deepStrictEqual(actual, expected, msg);
  assertions++;
}

function packU32Pair(high, low) {
  return (BigInt(high >>> 0) << 32n) | BigInt(low >>> 0);
}
function unpackU32Pair(packed) {
  const bits = BigInt.asUintN(64, packed);
  return [Number(bits >> 32n), Number(bits & 0xffffffffn)];
}

/**
 * Parses Type, Import, Function, Export sections of a WASM binary to verify exact
 * ABI v1 function signatures and ensure zero SIMD128 `v128` (0x7b) value types.
 */
function inspectWasmBinarySignatures(bytes) {
  let pos = 8;
  const uleb = () => {
    let res = 0;
    let shift = 0;
    while (true) {
      const byte = bytes[pos++];
      res |= (byte & 0x7f) << shift;
      if ((byte & 0x80) === 0) return res >>> 0;
      shift += 7;
    }
  };
  const VT = {
    0x7f: 'i32',
    0x7e: 'i64',
    0x7d: 'f32',
    0x7c: 'f64',
    0x7b: 'v128',
    0x70: 'funcref',
    0x6f: 'externref',
  };
  const types = [];
  const importSigs = new Map();
  const funcTypeIndices = [];
  const exportSigs = new Map();
  let importFuncCount = 0;
  let hasV128 = false;
  let totalFns = 0;
  let simdHits = 0;
  let atomicHits = 0;
  let gcHits = 0;
  const unknownOps = new Set();

  const sleb = () => {
    while (bytes[pos++] & 0x80) {}
  };

  while (pos < bytes.length) {
    const id = bytes[pos++];
    const size = uleb();
    const end = pos + size;
    if (id === 1) {
      const count = uleb();
      for (let i = 0; i < count; i++) {
        const form = bytes[pos++];
        assert.equal(form, 0x60, 'expected functype 0x60');
        const pn = uleb();
        const params = [];
        for (let j = 0; j < pn; j++) {
          const b = bytes[pos++];
          if (b === 0x7b) hasV128 = true;
          params.push(VT[b] || `0x${b.toString(16)}`);
        }
        const rn = uleb();
        const results = [];
        for (let j = 0; j < rn; j++) {
          const b = bytes[pos++];
          if (b === 0x7b) hasV128 = true;
          results.push(VT[b] || `0x${b.toString(16)}`);
        }
        types.push(`(${params.join(',')}) -> (${results.join(',')})`);
      }
    } else if (id === 2) {
      const count = uleb();
      for (let i = 0; i < count; i++) {
        const ml = uleb();
        const mod = textDecoder.decode(bytes.subarray(pos, pos + ml));
        pos += ml;
        const nl = uleb();
        const name = textDecoder.decode(bytes.subarray(pos, pos + nl));
        pos += nl;
        const kind = bytes[pos++];
        if (kind === 0) {
          const ti = uleb();
          importSigs.set(`${mod}.${name}`, types[ti]);
          importFuncCount++;
        } else {
          pos = end;
          break;
        }
      }
    } else if (id === 3) {
      const count = uleb();
      for (let i = 0; i < count; i++) {
        funcTypeIndices.push(uleb());
      }
    } else if (id === 7) {
      const count = uleb();
      for (let i = 0; i < count; i++) {
        const nl = uleb();
        const name = textDecoder.decode(bytes.subarray(pos, pos + nl));
        pos += nl;
        const kind = bytes[pos++];
        const idx = uleb();
        if (kind === 0) {
          const sig =
            idx < importFuncCount
              ? 'imported'
              : types[funcTypeIndices[idx - importFuncCount]];
          exportSigs.set(name, sig);
        } else if (kind === 2) {
          exportSigs.set(name, 'memory');
        }
      }
    } else if (id === 10) {
      const fnCount = uleb();
      totalFns = fnCount;
      for (let f = 0; f < fnCount; f++) {
        const bsz = uleb();
        const bend = pos + bsz;
        const lgroups = uleb();
        for (let g = 0; g < lgroups; g++) {
          uleb();
          const lt = bytes[pos++];
          if (lt === 0x7b) hasV128 = true;
        }
        while (pos < bend) {
          const op = bytes[pos++];
          if (
            op === 0x00 ||
            op === 0x01 ||
            op === 0x05 ||
            op === 0x0b ||
            op === 0x0f ||
            op === 0x1a ||
            op === 0x1b
          ) {
            continue;
          }
          if (op === 0x02 || op === 0x03 || op === 0x04) {
            const bt = bytes[pos];
            if (
              bt === 0x40 ||
              bt === 0x7f ||
              bt === 0x7e ||
              bt === 0x7d ||
              bt === 0x7c ||
              bt === 0x7b ||
              bt === 0x70 ||
              bt === 0x6f
            ) {
              pos++;
            } else {
              sleb();
            }
          } else if (op === 0x0c || op === 0x0d || op === 0x10 || op === 0x12) {
            uleb();
          } else if (op === 0x0e) {
            const n = uleb();
            for (let i = 0; i <= n; i++) uleb();
          } else if (op === 0x11 || op === 0x13) {
            uleb();
            uleb();
          } else if (op === 0x1c) {
            const n = uleb();
            pos += n;
          } else if (op >= 0x20 && op <= 0x26) {
            uleb();
          } else if (op >= 0x28 && op <= 0x3e) {
            uleb();
            uleb();
          } else if (op === 0x3f || op === 0x40) {
            uleb();
          } else if (op === 0x41 || op === 0x42) {
            sleb();
          } else if (op === 0x43) {
            pos += 4;
          } else if (op === 0x44) {
            pos += 8;
          } else if (op >= 0x45 && op <= 0xc4) {
            // Standard numeric + sign-extension opcodes (0 immediates)
          } else if (op === 0xd0) {
            pos++;
          } else if (op === 0xd1) {
            // ref.is_null
          } else if (op === 0xd2) {
            uleb();
          } else if (op === 0xfc) {
            const sub = uleb();
            if (sub === 8) {
              uleb();
              uleb();
            } else if (
              sub === 9 ||
              sub === 11 ||
              sub === 13 ||
              sub === 15 ||
              sub === 16 ||
              sub === 17
            ) {
              uleb();
            } else if (sub === 10 || sub === 12 || sub === 14) {
              uleb();
              uleb();
            }
          } else if (op === 0xfd) {
            simdHits++;
            pos = bend;
            break;
          } else if (op === 0xfe) {
            atomicHits++;
            pos = bend;
            break;
          } else if (op === 0xfb) {
            gcHits++;
            pos = bend;
            break;
          } else {
            unknownOps.add(`0x${op.toString(16)}`);
            pos = bend;
            break;
          }
        }
        pos = bend;
      }
    }
    pos = end;
  }
  return {
    importSigs,
    exportSigs,
    hasV128,
    totalFns,
    simdHits,
    atomicHits,
    gcHits,
    unknownOps: [...unknownOps],
  };
}

/**
 * Virtual Brulion Host implementing ABI v1 `brulion.host_call` + `brulion.host_read_result`.
 * Mirrors `rust/crates/brulion-wasm-plugins/src/host_dispatch.rs` & `FakePluginHost`.
 */
class VirtualBrulionHost {
  constructor(opts = {}) {
    this.today = opts.today || '2026-12-27';
    this.now = opts.now || '2026-12-27 10:00';
    this.lang = opts.lang || 'pl';
    this.uiLang = opts.uiLang || 'pl';
    this.rev = 1;
    this.permissions = new Set(opts.permissions || []);
    this.pages = new Map(Object.entries(opts.pages || {}));
    this.settings = new Map(Object.entries(opts.settings || {}));
    this.aiAnswers = [...(opts.aiAnswers || [])];
    this.appState = opts.appState || { view: 'journal', theme: 'nocny2', open: true };
    this.statuses = [];
    this.logs = [];
    this.callLog = [];
    this.responseBuf = new Uint8Array(0);
    this.memory = null;
  }

  requirePerm(perm, op) {
    if (!this.permissions.has(perm)) {
      return `brulion.${op}: permission denied: ${perm} (needs \`permissions: [${perm}]\`)`;
    }
    return null;
  }

  storeOk(val) {
    const enc = textEncoder.encode(JSON.stringify(val));
    this.responseBuf = enc;
    return packU32Pair(0, enc.length);
  }

  storeErr(msg) {
    const enc = textEncoder.encode(msg);
    this.responseBuf = enc;
    return packU32Pair(1, enc.length);
  }

  dispatch(op, args) {
    this.callLog.push(op);

    switch (op) {
      case 'today':
        return this.storeOk(this.today);
      case 'now':
        return this.storeOk(this.now);
      case 'lang':
        return this.storeOk(this.lang);
      case 'uiLang':
        return this.storeOk(this.uiLang);
      case 'revision':
        return this.storeOk(this.rev);
      case 'weekStart':
        return this.storeOk(1);
      case 'pages': {
        const tag = typeof args.tag === 'string' ? args.tag : '';
        const needle = tag ? (tag.startsWith('#') ? tag : `#${tag}`) : '';
        const names = [];
        for (const [k, body] of this.pages.entries()) {
          if (!needle || body.includes(needle)) {
            names.push(k);
          }
        }
        names.sort();
        return this.storeOk(names);
      }
      case 'page': {
        const name = args.name;
        if (typeof name !== 'string') return this.storeErr('brulion.page: missing name');
        if (!this.pages.has(name)) return this.storeOk(null);
        return this.storeOk({ name, path: `${name}.md` });
      }
      case 'read': {
        const name = args.name;
        if (typeof name !== 'string') return this.storeErr('brulion.read: missing name');
        return this.storeOk(this.pages.has(name) ? this.pages.get(name) : null);
      }
      case 'write': {
        const deny = this.requirePerm('write', 'write');
        if (deny) return this.storeErr(deny);
        if (typeof args.name !== 'string' || typeof args.content !== 'string') {
          return this.storeErr('brulion.write: expected name and content');
        }
        this.pages.set(args.name, args.content);
        this.rev++;
        return this.storeOk(true);
      }
      case 'appendToPage': {
        const deny = this.requirePerm('write', 'appendToPage');
        if (deny) return this.storeErr(deny);
        const existing = this.pages.get(args.name) || '';
        const next = existing ? `${existing}\n${args.markdown}` : args.markdown;
        this.pages.set(args.name, next);
        this.rev++;
        return this.storeOk(null);
      }
      case 'appendToJournal': {
        const deny = this.requirePerm('write', 'appendToJournal');
        if (deny) return this.storeErr(deny);
        const jname = `journals/${args.date}`;
        const existing = this.pages.get(jname) || '';
        const next = existing ? `${existing}\n${args.markdown}` : args.markdown;
        this.pages.set(jname, next);
        this.rev++;
        return this.storeOk(null);
      }
      case 'deletePage': {
        const deny = this.requirePerm('write', 'deletePage');
        if (deny) return this.storeErr(deny);
        const existed = this.pages.delete(args.name);
        if (existed) this.rev++;
        return this.storeOk(existed);
      }
      case 'search': {
        const q = String(args.text || '').toLowerCase();
        const limit = typeof args.limit === 'number' ? args.limit : 20;
        const hits = [];
        const keys = [...this.pages.keys()].sort();
        for (const name of keys) {
          if (hits.length >= limit) break;
          const body = this.pages.get(name);
          for (const line of body.split('\n')) {
            if (hits.length >= limit) break;
            if (line.toLowerCase().includes(q)) {
              hits.push({ page: name, snippet: line });
            }
          }
        }
        return this.storeOk(hits);
      }
      case 'blocks': {
        const pageFilter = typeof args.page === 'string' ? args.page : '';
        const tagFilter = typeof args.tag === 'string' ? args.tag : '';
        const tagNeedle = tagFilter
          ? tagFilter.startsWith('#')
            ? tagFilter
            : `#${tagFilter}`
          : '';
        const out = [];
        for (const name of [...this.pages.keys()].sort()) {
          if (pageFilter && name !== pageFilter) continue;
          const lines = this.pages.get(name).split('\n');
          lines.forEach((rawLine, idx) => {
            const tr = rawLine.trim();
            if (!tr) return;
            if (tagNeedle && !tr.includes(tagNeedle)) return;
            let task = null;
            let text = tr;
            if (tr.startsWith('- [ ] ')) {
              task = 'open';
              text = tr.slice(6);
            } else if (tr.startsWith('- [x] ') || tr.startsWith('- [X] ')) {
              task = 'done';
              text = tr.slice(6);
            } else if (tr.startsWith('- [-] ')) {
              task = 'cancelled';
              text = tr.slice(6);
            }
            const entry = { ref: `${name}:${idx + 1}`, page: name, line: idx + 1, text };
            if (task) entry.task = task;
            out.push(entry);
          });
        }
        return this.storeOk(out);
      }
      case 'setting': {
        const key = args.key;
        return this.storeOk(this.settings.has(key) ? this.settings.get(key) : null);
      }
      case 'settings':
        return this.storeOk(Object.fromEntries(this.settings.entries()));
      case 'setSetting': {
        this.settings.set(args.key, args.value);
        return this.storeOk(null);
      }
      case 'status':
        this.statuses.push(String(args.text || ''));
        return this.storeOk(null);
      case 'log':
        this.logs.push(String(args.text || ''));
        return this.storeOk(null);
      case 'app.state': {
        const deny = this.requirePerm('app', 'app.state');
        if (deny) return this.storeErr(deny);
        return this.storeOk(this.appState);
      }
      case 'ai': {
        const deny = this.requirePerm('ai', 'ai');
        if (deny) return this.storeErr(deny);
        if (this.aiAnswers.length === 0) {
          return this.storeErr('brulion.ai: no mock AI response queued');
        }
        return this.storeOk(this.aiAnswers.shift());
      }
      default:
        return this.storeErr(`brulion.${op}: unknown host operation`);
    }
  }

  importsObject() {
    return {
      brulion: {
        host_call: (opPtr, opLen, argsPtr, argsLen) => {
          if (opPtr < 0 || opLen < 0 || argsPtr < 0 || argsLen < 0) {
            return this.storeErr('negative pointer or length');
          }
          const mem = new Uint8Array(this.memory.buffer);
          const op = textDecoder.decode(mem.subarray(opPtr >>> 0, (opPtr >>> 0) + (opLen >>> 0)));
          const argsStr =
            argsLen > 0
              ? textDecoder.decode(mem.subarray(argsPtr >>> 0, (argsPtr >>> 0) + (argsLen >>> 0)))
              : '{}';
          const args = argsStr ? JSON.parse(argsStr) : {};
          return this.dispatch(op, args);
        },
        host_read_result: (dstPtr, dstLen) => {
          if (dstPtr < 0 || dstLen <= 0) return 0;
          const mem = new Uint8Array(this.memory.buffer);
          const n = Math.min(this.responseBuf.length, dstLen >>> 0);
          if (n === 0) return 0;
          mem.set(this.responseBuf.subarray(0, n), dstPtr >>> 0);
          return n;
        },
      },
    };
  }
}

/**
 * Instantiates a compiled `.wasm` plugin module matching Rust `wasmi`'s exact ABI v1 protocol
 * (deliberately WITHOUT calling `__wasm_call_ctors()`).
 */
function instantiatePlugin(module, host) {
  const instance = new WebAssembly.Instance(module, host.importsObject());
  const exports = instance.exports;
  host.memory = exports.memory;

  function readPackedAndDealloc(packed) {
    const [ptr, len] = unpackU32Pair(packed);
    if (len === 0) return '';
    const mem = new Uint8Array(exports.memory.buffer);
    const slice = mem.slice(ptr, ptr + len);
    exports.brulion_dealloc(ptr, len);
    return textDecoder.decode(slice);
  }

  return {
    exports,
    abiVersion() {
      return exports.brulion_abi_version();
    },
    manifest() {
      const raw = readPackedAndDealloc(exports.brulion_manifest());
      return JSON.parse(raw);
    },
    callRawBytes(rawBytes) {
      const ptr = exports.brulion_alloc(rawBytes.length);
      if (rawBytes.length > 0) {
        check(ptr > 0, `brulion_alloc(${rawBytes.length}) returned > 0 (got ${ptr})`);
        new Uint8Array(exports.memory.buffer).set(rawBytes, ptr >>> 0);
      }
      const packed = exports.brulion_call(ptr, rawBytes.length);
      if (ptr > 0 && rawBytes.length > 0) {
        exports.brulion_dealloc(ptr, rawBytes.length);
      }
      return JSON.parse(readPackedAndDealloc(packed));
    },
    call(reqObj) {
      const encoded = textEncoder.encode(JSON.stringify(reqObj));
      return this.callRawBytes(encoded);
    },
    callOk(reqObj, label) {
      const resp = this.call(reqObj);
      checkEq(resp.ok, true, `${label}: expected ok:true (error=${resp.error || ''})`);
      return resp.value;
    },
    callErr(reqObj, label) {
      const resp = this.call(reqObj);
      checkEq(resp.ok, false, `${label}: expected ok:false`);
      check(typeof resp.error === 'string' && resp.error.length > 0, `${label}: non-empty error`);
      return resp.error;
    },
  };
}

function validateViewNode(node) {
  if (!node || typeof node !== 'object' || Array.isArray(node)) return false;
  if (typeof node.type !== 'string' || node.type.length === 0) return false;
  if (Array.isArray(node.children)) {
    for (const child of node.children) {
      if (!validateViewNode(child)) return false;
    }
  }
  return true;
}

// ===========================================================================
// 1. Static Binary Contract Audit (Imports, Exports, Exact Signatures, No SIMD)
// ===========================================================================
const compiledModules = new Map();

for (const id of PLUGIN_IDS) {
  const wasmPath = path.join(buildDir, `${id}.wasm`);
  const bytes = readFileSync(wasmPath);
  check(bytes.length > 8, `${id}.wasm exists and is non-empty (${bytes.length} bytes)`);
  checkEq(
    Array.from(bytes.subarray(0, 8)),
    [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00],
    `${id}.wasm has valid WASM v1 header`,
  );

  const mod = new WebAssembly.Module(bytes);
  compiledModules.set(id, mod);

  const imports = WebAssembly.Module.imports(mod);
  checkEq(imports.length, 2, `${id}.wasm has strictly 2 imports`);
  const importMap = new Map(imports.map((i) => [`${i.module}.${i.name}`, i]));
  for (const exp of EXPECTED_IMPORTS) {
    const key = `${exp.module}.${exp.name}`;
    const found = importMap.get(key);
    check(found !== undefined, `${id}.wasm imports ${key}`);
    checkEq(found.kind, exp.kind, `${id}.wasm import ${key} is kind=${exp.kind}`);
  }
  for (const imp of imports) {
    checkEq(imp.module, 'brulion', `${id}.wasm import module is strictly 'brulion' (no env/WASI)`);
  }

  const exports = WebAssembly.Module.exports(mod);
  const exportMap = new Map(exports.map((e) => [e.name, e]));
  for (const req of REQUIRED_EXPORTS) {
    const found = exportMap.get(req.name);
    check(found !== undefined, `${id}.wasm exports ${req.name}`);
    checkEq(found.kind, req.kind, `${id}.wasm export ${req.name} is kind=${req.kind}`);
  }

  const sigs = inspectWasmBinarySignatures(bytes);
  check(sigs.totalFns > 0, `${id}.wasm has compiled Code-section functions (${sigs.totalFns})`);
  checkEq(sigs.hasV128, false, `${id}.wasm has zero SIMD128 v128 types/locals (wasmi compatible)`);
  checkEq(sigs.simdHits, 0, `${id}.wasm has zero 0xfd SIMD128 opcodes (BLOOD_CPU=-mno-simd128)`);
  checkEq(sigs.atomicHits, 0, `${id}.wasm has zero 0xfe atomic opcodes`);
  checkEq(sigs.gcHits, 0, `${id}.wasm has zero 0xfb GC opcodes`);
  checkEq(sigs.unknownOps.length, 0, `${id}.wasm has zero unknown opcodes (${sigs.unknownOps.join(',')})`);
  for (const exp of EXPECTED_IMPORTS) {
    const key = `${exp.module}.${exp.name}`;
    checkEq(sigs.importSigs.get(key), exp.sig, `${id}.wasm import ${key} exact sig`);
  }
  for (const req of REQUIRED_EXPORTS) {
    if (req.kind === 'function') {
      checkEq(sigs.exportSigs.get(req.name), req.sig, `${id}.wasm export ${req.name} exact sig`);
    }
  }
}

// ===========================================================================
// 2. ABI Version, Alloc/Dealloc Safety, Fail-Closed Malformed Input, Trilingual Manifests
// ===========================================================================
for (const id of PLUGIN_IDS) {
  const host = new VirtualBrulionHost({ lang: 'pl', uiLang: 'pl' });
  const plugin = instantiatePlugin(compiledModules.get(id), host);

  checkEq(plugin.abiVersion(), 1, `${id}: brulion_abi_version() === 1`);

  // Alloc/dealloc edge cases & 200-iteration stability check
  checkEq(plugin.exports.brulion_alloc(0), 0, `${id}: brulion_alloc(0) === 0`);
  checkEq(plugin.exports.brulion_alloc(-16), 0, `${id}: brulion_alloc(-16) === 0`);
  plugin.exports.brulion_dealloc(0, 0);
  plugin.exports.brulion_dealloc(-1, 64);
  assertions += 2;

  const memPagesBefore = plugin.exports.memory.buffer.byteLength / 65536;
  for (let i = 0; i < 200; i++) {
    const sz = 256 + (i % 16) * 128;
    const p = plugin.exports.brulion_alloc(sz);
    assert.ok(p > 0, `${id}: alloc #${i} > 0`);
    const u8 = new Uint8Array(plugin.exports.memory.buffer);
    u8[p] = i & 0xff;
    u8[p + sz - 1] = (i ^ 0xaa) & 0xff;
    plugin.exports.brulion_dealloc(p, sz);
  }
  const memPagesAfter = plugin.exports.memory.buffer.byteLength / 65536;
  check(
    memPagesAfter <= memPagesBefore + 4,
    `${id}: 200 alloc/dealloc cycles stay bounded (pages ${memPagesBefore} -> ${memPagesAfter})`,
  );

  // Fail-closed malformed JSON & invalid UTF-8 bytes
  const badJsonResp = plugin.callRawBytes(textEncoder.encode('{not valid json'));
  checkEq(badJsonResp.ok, false, `${id}: malformed JSON returns ok:false`);
  const badUtf8Resp = plugin.callRawBytes(new Uint8Array([0xff, 0xfe, 0x80]));
  checkEq(badUtf8Resp.ok, false, `${id}: invalid UTF-8 returns ok:false`);
  check(
    badUtf8Resp.error.toLowerCase().includes('utf-8'),
    `${id}: invalid UTF-8 reports UTF-8 error`,
  );

  // Trilingual PL / EN / DE manifests
  const names = [];
  for (const lang of ['pl', 'en', 'de']) {
    host.uiLang = lang;
    host.lang = lang;
    const m = plugin.manifest();
    checkEq(m.id, id, `${id} (${lang}): manifest.id === ${id}`);
    check(typeof m.name === 'string' && m.name.length > 0, `${id} (${lang}): non-empty name`);
    check(
      typeof m.description === 'string' && m.description.length > 0,
      `${id} (${lang}): non-empty description`,
    );
    check(Array.isArray(m.permissions) && m.permissions.length > 0, `${id} (${lang}): permissions`);
    check(Array.isArray(m.commands) && m.commands.length > 0, `${id} (${lang}): commands`);
    names.push(m.name);
  }
  checkEq(new Set(names).size, 3, `${id}: distinct PL/EN/DE localized names (${names.join(' / ')})`);
}

// ===========================================================================
// 3. Live E2E: `nawyki` (Habits)
// ===========================================================================
{
  const host = new VirtualBrulionHost({
    today: '2026-12-27',
    lang: 'pl',
    uiLang: 'pl',
    permissions: ['write'],
    pages: {
      'journals/2026-12-23': '- [x] Medytacja #nawyk\n',
      'journals/2026-12-24': '- [-] Medytacja #nawyk\n',
      'journals/2026-12-25': '- [x] Medytacja #nawyk\n',
      'journals/2026-12-26': '- [x] Medytacja #nawyk\n',
    },
  });
  const nawyki = instantiatePlugin(compiledModules.get('nawyki'), host);

  // Schedule parsing in PL & DE + invalid rejection
  const sPl = nawyki.callOk(
    { kind: 'command', name: 'schedule', params: { text: 'pn, śr, pt' } },
    'nawyki schedule PL',
  );
  checkEq(sPl.kind, 'weekdays', 'nawyki PL schedule kind');
  const sDe = nawyki.callOk(
    { kind: 'command', name: 'schedule', params: { text: '3-mal pro Woche' } },
    'nawyki schedule DE',
  );
  checkEq(sDe.kind, 'times', 'nawyki DE schedule kind');
  nawyki.callErr(
    { kind: 'command', name: 'schedule', params: { text: 'zupełny nonsens' } },
    'nawyki invalid schedule',
  );

  // Create habits & verify path traversal is blocked
  const c1 = nawyki.callOk(
    {
      kind: 'action',
      name: 'nawyki',
      action: 'create',
      params: { name: 'Medytacja', schedule: 'codziennie' },
    },
    'nawyki create Medytacja',
  );
  checkEq(c1.created, true, 'nawyki Medytacja created');
  const c2 = nawyki.callOk(
    {
      kind: 'action',
      name: 'nawyki',
      action: 'create',
      params: { name: 'Bieganie', schedule: 'pn, śr, pt' },
    },
    'nawyki create Bieganie',
  );
  checkEq(c2.created, true, 'nawyki Bieganie created');

  const travErr = nawyki.callErr(
    {
      kind: 'action',
      name: 'nawyki',
      action: 'create',
      params: { name: 'Zły', schedule: 'codziennie', page: '../escape' },
    },
    'nawyki path traversal',
  );
  check(travErr.includes('unsafe vault path'), `nawyki path traversal blocked: ${travErr}`);

  // Toggle Medytacja today -> streak becomes 4
  const toggled = nawyki.callOk(
    { kind: 'action', name: 'nawyki', action: 'toggle', params: { habit: 'Medytacja' } },
    'nawyki toggle Medytacja',
  );
  checkEq(toggled.state, 'done', 'nawyki toggle marks done');

  const summary = nawyki.callOk({ kind: 'command', name: 'summary', params: {} }, 'nawyki summary');
  checkEq(summary.doneToday, 1, 'nawyki doneToday === 1');
  checkEq(summary.totalHabits, 2, 'nawyki totalHabits === 2');

  // Trilingual `seria` macro
  const mPl = nawyki.callOk(
    { kind: 'macro', name: 'seria', params: { args: ['Medytacja'] } },
    'nawyki macro PL',
  );
  check(mPl.includes('Seria: 4'), `nawyki PL macro has Seria: 4 (got ${mPl})`);
  host.uiLang = 'en';
  host.lang = 'en';
  const mEn = nawyki.callOk(
    { kind: 'macro', name: 'seria', params: { args: ['Medytacja'] } },
    'nawyki macro EN',
  );
  check(mEn.includes('Streak: 4'), `nawyki EN macro has Streak: 4 (got ${mEn})`);
  host.uiLang = 'de';
  host.lang = 'de';
  const mDe = nawyki.callOk(
    { kind: 'macro', name: 'seria', params: { args: ['Medytacja'] } },
    'nawyki macro DE',
  );
  check(mDe.includes('Serie: 4'), `nawyki DE macro has Serie: 4 (got ${mDe})`);

  // Views across PL/EN/DE
  for (const lang of ['pl', 'en', 'de']) {
    host.uiLang = lang;
    host.lang = lang;
    for (const v of ['nawyki', 'month', 'dzien']) {
      const tree = nawyki.callOk({ kind: 'view', name: v, params: {} }, `nawyki view ${v} (${lang})`);
      check(validateViewNode(tree), `nawyki view ${v} (${lang}) is valid UI tree`);
    }
  }

  // Log with note & delete
  host.uiLang = 'pl';
  host.lang = 'pl';
  const logged = nawyki.callOk(
    { kind: 'action', name: 'nawyki', action: 'log', params: { habit: 'Bieganie', note: '5 km' } },
    'nawyki log note',
  );
  check(String(logged.line).includes('5 km'), 'nawyki log stores note');
  const del = nawyki.callOk(
    { kind: 'action', name: 'nawyki', action: 'delete', params: { habit: 'Bieganie' } },
    'nawyki delete Bieganie',
  );
  checkEq(del.deleted, true, 'nawyki delete succeeds');
  const afterList = nawyki.callOk({ kind: 'command', name: 'list', params: {} }, 'nawyki list after delete');
  checkEq(afterList.length, 1, 'nawyki list has 1 habit remaining');

  // Permission denial fails closed without mutating vault
  host.permissions.delete('write');
  const revBefore = host.rev;
  const denyErr = nawyki.callErr(
    { kind: 'action', name: 'nawyki', action: 'toggle', params: { habit: 'Medytacja' } },
    'nawyki write denied',
  );
  check(denyErr.includes('permission denied: write'), `nawyki write denial message: ${denyErr}`);
  checkEq(host.rev, revBefore, 'nawyki write denial leaves revision unchanged');
}

// ===========================================================================
// 4. Live E2E: `silownia` (Gym Log)
// ===========================================================================
{
  const host = new VirtualBrulionHost({
    today: '2026-12-27',
    lang: 'pl',
    uiLang: 'pl',
    permissions: ['write'],
    pages: {
      'Plan FBW':
        '# Plan FBW #plan-treningowy\n- [[Przysiad]] 3×5\n- [[Wyciskanie sztangi na ławce poziomej]] 3×8\n',
    },
  });
  const silownia = instantiatePlugin(compiledModules.get('silownia'), host);

  // Full 61-exercise catalog + Polish query
  const catAll = silownia.callOk(
    { kind: 'command', name: 'catalog-search', params: {} },
    'silownia catalog all',
  );
  checkEq(catAll.length, 61, 'silownia catalog has 61 exercises');
  const catSq = silownia.callOk(
    { kind: 'command', name: 'catalog-search', params: { query: 'Przysiad' } },
    'silownia catalog Przysiad',
  );
  check(catSq.length >= 1, 'silownia catalog matches Polish Przysiad');

  // Log sets & verify Epley/Brzycki 1RM
  const set1 = silownia.callOk(
    {
      kind: 'action',
      name: 'silownia',
      action: 'log_set',
      params: { exercise: 'Przysiad', weight: 100, sets: 5, reps: 5, date: '2026-12-25' },
    },
    'silownia log_set Squat',
  );
  checkEq(set1.logged, true, 'silownia set1 logged');
  check(set1.epley1rmKg > 116, `silownia epley1rmKg > 116 (got ${set1.epley1rmKg})`);
  check(set1.brzycki1rmKg > 112, `silownia brzycki1rmKg > 112 (got ${set1.brzycki1rmKg})`);

  silownia.callOk(
    {
      kind: 'action',
      name: 'silownia',
      action: 'log_set',
      params: {
        exercise: 'Wyciskanie sztangi na ławce poziomej',
        weight: 80,
        sets: 3,
        reps: 8,
        date: '2026-12-27',
      },
    },
    'silownia log_set Bench',
  );

  // Body weight EWMA trend across 3 days
  silownia.callOk(
    { kind: 'action', name: 'silownia', action: 'log_weight', params: { weight: 82.0, date: '2026-12-25' } },
    'silownia weight 1',
  );
  silownia.callOk(
    { kind: 'action', name: 'silownia', action: 'log_weight', params: { weight: 81.5, date: '2026-12-26' } },
    'silownia weight 2',
  );
  silownia.callOk(
    {
      kind: 'action',
      name: 'silownia',
      action: 'log_weight',
      params: { weight: 81.0, bodyFat: 16.5, date: '2026-12-27' },
    },
    'silownia weight 3',
  );

  const weights = silownia.callOk({ kind: 'command', name: 'weights', params: {} }, 'silownia weights');
  checkEq(weights.count, 3, 'silownia weight history has 3 entries');
  check(weights.ewmaTrendKg > 80.0, `silownia EWMA trend > 80 (got ${weights.ewmaTrendKg})`);

  const vol = silownia.callOk(
    { kind: 'command', name: 'volume-report', params: {} },
    'silownia volume-report',
  );
  check(Array.isArray(vol) && vol.length >= 1, 'silownia volume report non-empty');

  // Inline macros (`rekord`, `sesje`, `waga`)
  const mRec = silownia.callOk(
    { kind: 'macro', name: 'rekord', params: { args: ['Przysiad'] } },
    'silownia macro rekord',
  );
  check(mRec.includes('100 kg'), `silownia rekord contains 100 kg (got ${mRec})`);
  const mSes = silownia.callOk(
    { kind: 'macro', name: 'sesje', params: { args: ['Przysiad', '30'] } },
    'silownia macro sesje',
  );
  check(mSes.includes('1 sesja'), `silownia sesje contains 1 sesja (got ${mSes})`);
  const mWag = silownia.callOk({ kind: 'macro', name: 'waga', params: {} }, 'silownia macro waga');
  check(mWag.includes('81 kg') && mWag.includes('trend'), `silownia waga: ${mWag}`);

  // Plan variable + start_plan + path traversal block
  const varPlan = silownia.callOk(
    { kind: 'variable', name: 'plan', params: { args: ['Plan FBW'] } },
    'silownia var plan',
  );
  check(varPlan.includes('100 kg'), 'silownia plan variable carries over previous 100 kg Squat');
  const started = silownia.callOk(
    { kind: 'action', name: 'silownia', action: 'start_plan', params: { plan: 'Plan FBW' } },
    'silownia start_plan',
  );
  checkEq(started.started, true, 'silownia start_plan succeeds');

  const travErr = silownia.callErr(
    { kind: 'variable', name: 'plan', params: { args: ['../secret'] } },
    'silownia path traversal',
  );
  check(travErr.includes('unsafe vault path'), `silownia path traversal blocked: ${travErr}`);

  const createdEx = silownia.callOk(
    { kind: 'action', name: 'cwiczenia', action: 'createPage', params: { id: 'back-squat' } },
    'silownia createPage back-squat',
  );
  checkEq(createdEx.created, true, 'silownia createPage succeeds');

  // All 7 views across PL & EN
  for (const lang of ['pl', 'en']) {
    host.uiLang = lang;
    host.lang = lang;
    for (const v of ['silownia', 'cwiczenia', 'today', 'progress', 'volume', 'weight', 'catalog']) {
      const tree = silownia.callOk({ kind: 'view', name: v, params: {} }, `silownia view ${v} (${lang})`);
      check(validateViewNode(tree), `silownia view ${v} (${lang}) is valid UI tree`);
    }
  }

  // Permission denial
  host.permissions.delete('write');
  const revBefore = host.rev;
  const denyErr = silownia.callErr(
    {
      kind: 'action',
      name: 'silownia',
      action: 'log_set',
      params: { exercise: 'Squat', weight: 100, reps: 5 },
    },
    'silownia write denied',
  );
  check(denyErr.includes('permission denied: write'), `silownia write denial: ${denyErr}`);
  checkEq(host.rev, revBefore, 'silownia write denial leaves revision unchanged');
}

// ===========================================================================
// 5. Live E2E: `fiszki` (Flashcards FSRS-6)
// ===========================================================================
{
  const host = new VirtualBrulionHost({
    today: '2026-12-27',
    lang: 'pl',
    uiLang: 'pl',
    permissions: ['write'],
    pages: {
      Biologia:
        '#fiszki/biologia\n\nStolica Polski::Warszawa\nATP:::Energia komórkowa\n\nCo to jest mitoza?\n?\nPodział jądra komórkowego\n\nDNA\n??\nKwas deoksyrybonukleinowy\n\nMitochondrium to ==elektrownia== komórki\n![[komorka.png]] %%occlusion 10,10,20,20%%\n',
      Historia: '---\ntags:\n  - review\n---\n# Powtórka historii\nRok 966 — chrzest Polski.\n',
    },
  });
  const fiszki = instantiatePlugin(compiledModules.get('fiszki'), host);

  const cnt = fiszki.callOk({ kind: 'command', name: 'count', params: {} }, 'fiszki count');
  checkEq(cnt.total, 7, 'fiszki scanned 7 cards');
  checkEq(cnt.occlusions, 1, 'fiszki scanned 1 occlusion');

  const sched = fiszki.callOk({ kind: 'command', name: 'schedule', params: {} }, 'fiszki schedule');
  check(sched.easyDays >= 1, `fiszki FSRS-6 easyDays >= 1 (got ${sched.easyDays})`);

  const revAct = fiszki.callOk(
    { kind: 'action', name: 'fiszki', action: 'show_answer', params: {} },
    'fiszki show_answer',
  );
  checkEq(revAct.revealed, true, 'fiszki show_answer revealed');
  check(typeof revAct.id === 'string' && revAct.id.length > 0, 'fiszki returned card id');

  const vRev = fiszki.callOk({ kind: 'view', name: 'fiszki', params: {} }, 'fiszki review view');
  check(validateViewNode(vRev), 'fiszki review view valid UI tree');
  check(JSON.stringify(vRev).includes('rate_3'), 'fiszki review view includes rate_3');

  // Rate Easy -> persists <!--SR:...--> in Markdown AND updates store
  const graded = fiszki.callOk(
    { kind: 'action', name: 'fiszki', action: 'rate_4', params: { id: revAct.id } },
    'fiszki rate_4',
  );
  checkEq(graded.reps, 1, 'fiszki graded reps === 1');
  check(graded.stability > 0, 'fiszki graded stability > 0');
  checkEq(graded.reviewsToday, 1, 'fiszki reviewsToday === 1');
  check(host.pages.get('Biologia').includes('<!--SR:'), 'fiszki persisted <!--SR:--> in Biologia');
  check(
    host.settings.has('fiszki_schedule') && host.settings.get('fiszki_schedule')[revAct.id],
    'fiszki persisted schedule in plugin store',
  );

  // Bury decreases due count by 1
  const dueBefore = fiszki.callOk({ kind: 'command', name: 'list', params: {} }, 'fiszki list before bury');
  const buried = fiszki.callOk(
    { kind: 'action', name: 'fiszki', action: 'bury', params: {} },
    'fiszki bury',
  );
  checkEq(buried.buried, true, 'fiszki bury succeeds');
  const dueAfter = fiszki.callOk({ kind: 'command', name: 'list', params: {} }, 'fiszki list after bury');
  checkEq(dueAfter.length + 1, dueBefore.length, 'fiszki bury reduces due count by 1');

  // Whole-note `#review` grading + path traversal block
  const noteRes = fiszki.callOk(
    { kind: 'action', name: 'notatki', action: 'rate_3', params: { page: 'Historia' } },
    'fiszki review note Historia',
  );
  check(typeof noteRes.due === 'string' && noteRes.due.length > 0, 'fiszki note review returns due date');
  check(
    host.pages.get('Historia').includes('sr-due:') && host.pages.get('Historia').includes('sr-ease:'),
    'fiszki wrote YAML sr-due & sr-ease to Historia',
  );

  const travErr = fiszki.callErr(
    { kind: 'action', name: 'notatki', action: 'rate_3', params: { page: '../../etc/passwd' } },
    'fiszki path traversal',
  );
  check(travErr.includes('unsafe vault path'), `fiszki path traversal blocked: ${travErr}`);

  // All 7 views across PL & EN
  for (const lang of ['pl', 'en']) {
    host.uiLang = lang;
    host.lang = lang;
    for (const v of ['fiszki', 'talie', 'notatki', 'review', 'decks', 'notes', 'stats']) {
      const tree = fiszki.callOk({ kind: 'view', name: v, params: {} }, `fiszki view ${v} (${lang})`);
      check(validateViewNode(tree), `fiszki view ${v} (${lang}) valid UI tree`);
    }
  }

  // Permission denial
  host.permissions.delete('write');
  const revBefore = host.rev;
  const denyErr = fiszki.callErr(
    { kind: 'action', name: 'fiszki', action: 'rate_3', params: {} },
    'fiszki write denied',
  );
  check(denyErr.includes('permission denied: write'), `fiszki write denial: ${denyErr}`);
  checkEq(host.rev, revBefore, 'fiszki write denial leaves revision unchanged');
}

// ===========================================================================
// 6. Live E2E: `asystent` (AI Assistant)
// ===========================================================================
{
  const host = new VirtualBrulionHost({
    today: '2026-12-27',
    lang: 'pl',
    uiLang: 'pl',
    permissions: ['ai', 'app', 'write'],
    pages: {
      Zakupy: '# Zakupy\n- [ ] Mleko\n- [x] Chleb\n',
      Dluga: 'Zażółć gęślą jaźń ąćęłńóśźż '.repeat(80),
    },
  });
  const asystent = instantiatePlugin(compiledModules.get('asystent'), host);

  // Empty chat guidance in PL / EN / DE
  for (const [lang, expectedWord] of [
    ['pl', 'czacie'],
    ['en', 'chat'],
    ['de', 'Chat'],
  ]) {
    host.uiLang = lang;
    host.lang = lang;
    const msg = asystent.callOk({ kind: 'command', name: 'chat', params: {} }, `asystent empty (${lang})`);
    check(String(msg).includes(expectedWord), `asystent empty guidance (${lang}) contains ${expectedWord}`);
  }
  host.uiLang = 'pl';
  host.lang = 'pl';

  // Multi-step tool orchestration: read/search/tasks/app_state -> append_to_page -> final reply
  host.aiAnswers.push(
    {
      text: '',
      toolCalls: [
        { id: 'c1', name: 'list_pages', input: {} },
        { id: 'c2', name: 'read_page', input: { page: 'Zakupy' } },
        { id: 'c3', name: 'search_notes', input: { query: 'Mleko' } },
        { id: 'c4', name: 'list_tasks', input: {} },
        { id: 'c5', name: 'app_state', input: {} },
      ],
    },
    {
      text: '',
      toolCalls: [
        { id: 'c6', name: 'append_to_page', input: { page: 'Zakupy', markdown: '- [ ] Kawa' } },
      ],
    },
    { text: 'Dopisałem kawę do [[Zakupy]].' },
  );

  const chatRes = asystent.callOk(
    {
      kind: 'command',
      name: 'chat',
      params: { messages: [{ role: 'user', content: 'Dopisz kawę do Zakupów' }] },
    },
    'asystent multi-step tool loop',
  );
  checkEq(chatRes.steps, 3, 'asystent executed 3 steps');
  checkEq(chatRes.toolCallsExecuted, 6, 'asystent executed 6 tool calls');
  checkEq(chatRes.capped, false, 'asystent not capped');
  check(host.pages.get('Zakupy').includes('- [ ] Kawa'), 'asystent appended Kawa to Zakupy');

  // fewerTools setting + direct complete mode + UTF-8 excerpt truncation
  host.settings.set('fewerTools', true);
  host.aiAnswers.push({ text: 'Podsumowanie.' });
  const truncRes = asystent.callOk(
    {
      kind: 'command',
      name: 'chat',
      params: { mode: 'complete', page: 'Dluga', maxExcerptBytes: 128, prompt: 'Streść' },
    },
    'asystent complete + truncation',
  );
  checkEq(truncRes.fewerTools, true, 'asystent reads fewerTools setting');
  checkEq(truncRes.contextTruncated, true, 'asystent truncates long multi-byte Polish excerpt');
  checkEq(truncRes.reply, 'Podsumowanie.', 'asystent returns direct completion reply');

  // Bounded <= 8 step cap
  for (let i = 0; i < 12; i++) {
    host.aiAnswers.push({
      text: '',
      toolCalls: [{ id: `loop-${i}`, name: 'list_pages', input: {} }],
    });
  }
  const cappedRes = asystent.callOk(
    { kind: 'command', name: 'chat', params: { prompt: 'Szukaj bez końca' } },
    'asystent bounded 8-step cap',
  );
  checkEq(cappedRes.steps, 8, 'asystent stops strictly at 8 steps');
  checkEq(cappedRes.capped, true, 'asystent marks capped=true');

  // Path traversal blocked (context page AND tool call)
  host.aiAnswers = [];
  const ctxTravErr = asystent.callErr(
    { kind: 'command', name: 'chat', params: { page: '../secrets', prompt: 'Pokaż' } },
    'asystent context path traversal',
  );
  check(ctxTravErr.includes('unsafe vault path'), `asystent context traversal blocked: ${ctxTravErr}`);

  host.aiAnswers.push({
    text: '',
    toolCalls: [{ id: 'bad', name: 'read_page', input: { page: '../../etc/passwd' } }],
  });
  const toolTravErr = asystent.callErr(
    { kind: 'command', name: 'chat', params: { prompt: 'Czytaj /etc/passwd' } },
    'asystent tool path traversal',
  );
  check(toolTravErr.includes('unsafe vault path'), `asystent tool traversal blocked: ${toolTravErr}`);

  // Permission denials (`ai` and `write`)
  host.permissions.delete('ai');
  const aiDeny = asystent.callErr(
    { kind: 'command', name: 'chat', params: { prompt: 'Hej' } },
    'asystent ai permission denied',
  );
  check(aiDeny.includes('permission denied: ai'), `asystent ai denial: ${aiDeny}`);

  host.permissions.add('ai');
  host.permissions.delete('write');
  const revBefore = host.rev;
  host.aiAnswers = [
    {
      text: '',
      toolCalls: [
        { id: 'w1', name: 'write_page', input: { page: 'Zakupy', content: 'HACKED' } },
      ],
    },
  ];
  const writeDeny = asystent.callErr(
    { kind: 'command', name: 'chat', params: { prompt: 'Nadpisz Zakupy' } },
    'asystent write permission denied',
  );
  check(writeDeny.includes('permission denied: write'), `asystent write denial: ${writeDeny}`);
  checkEq(host.rev, revBefore, 'asystent write denial leaves revision unchanged');
}

console.log(`OK: All 4 pure-Blood WASM ABI v1 plugins passed live Node ${process.version} E2E (${assertions} assertions)!`);
