/**
 * Zero-dependency ES module runtime for the freestanding pure-Blood Brulion
 * WebAssembly shell (`brulion-blood.wasm`).
 *
 * Implements a drop-in `WasmBridge` matching `web/src/rpc/transports/wasm.ts` 1:1:
 *   rpc, subscribe, dispose, exportSnapshot, importSnapshot,
 *   listVaultFiles, readVaultFile, writeVaultFile, deleteVaultFile,
 *   reloadVault, persistenceRevision, buildId, plus `installGlobalBridge`.
 */

export const STATUS_OK = 0;
export const STATUS_INVALID_ARG = 1;
export const STATUS_INVALID_UTF8 = 2;
export const STATUS_RPC_ERROR = 3;
export const STATUS_INTERNAL = 4;
export const STATUS_NOT_FOUND = 5;
export const STATUS_BUFFER_TOO_SMALL = 6;

const DEFAULT_INITIAL_OUT_BYTES = 8192;
const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder('utf-8', { fatal: true });

export class BrulionWasmRpcError extends Error {
  constructor(message, code = 'rpc_error', rawJson = '') {
    super(message);
    this.name = 'BrulionWasmRpcError';
    this.code = code;
    this.rawJson = rawJson;
  }
}

function statusName(code) {
  switch (code) {
    case STATUS_OK:
      return 'STATUS_OK';
    case STATUS_INVALID_ARG:
      return 'STATUS_INVALID_ARG';
    case STATUS_INVALID_UTF8:
      return 'STATUS_INVALID_UTF8';
    case STATUS_RPC_ERROR:
      return 'STATUS_RPC_ERROR';
    case STATUS_INTERNAL:
      return 'STATUS_INTERNAL';
    case STATUS_NOT_FOUND:
      return 'STATUS_NOT_FOUND';
    case STATUS_BUFFER_TOO_SMALL:
      return 'STATUS_BUFFER_TOO_SMALL';
    default:
      return `STATUS_UNKNOWN(${code})`;
  }
}

async function resolveWasmModule(wasmBytesOrUrl) {
  if (wasmBytesOrUrl instanceof WebAssembly.Module) {
    return wasmBytesOrUrl;
  }
  if (wasmBytesOrUrl instanceof ArrayBuffer) {
    return WebAssembly.compile(wasmBytesOrUrl);
  }
  if (ArrayBuffer.isView(wasmBytesOrUrl)) {
    const slice = wasmBytesOrUrl.buffer.slice(
      wasmBytesOrUrl.byteOffset,
      wasmBytesOrUrl.byteOffset + wasmBytesOrUrl.byteLength,
    );
    return WebAssembly.compile(slice);
  }

  const isUrlObject = typeof URL !== 'undefined' && wasmBytesOrUrl instanceof URL;
  const spec = isUrlObject ? wasmBytesOrUrl.href : String(wasmBytesOrUrl);

  // Browser or HTTP(S) URL via fetch
  if (
    typeof fetch === 'function' &&
    (spec.startsWith('http://') ||
      spec.startsWith('https://') ||
      spec.startsWith('blob:') ||
      spec.startsWith('data:') ||
      (typeof window !== 'undefined' && !spec.startsWith('file://')))
  ) {
    const resp = await fetch(spec);
    if (!resp.ok) {
      throw new Error(`Failed to fetch WASM binary (${resp.status} ${resp.statusText}): ${spec}`);
    }
    const bytes = await resp.arrayBuffer();
    return WebAssembly.compile(bytes);
  }

  // Node.js local file path or file:// URL
  const { readFile } = await import('node:fs/promises');
  const target = isUrlObject || spec.startsWith('file://') ? new URL(spec) : spec;
  const bytes = await readFile(target);
  return WebAssembly.compile(bytes);
}

/**
 * Installs a `WasmBridge` onto `globalThis.__BRULION_WASM__` (and `window.__BRULION_WASM__`
 * when running in a browser) matching `web/src/rpc/transports/wasm.ts::getGlobalWasmBridge`.
 */
export function installGlobalBridge(bridge) {
  globalThis.__BRULION_WASM__ = bridge;
  if (typeof window !== 'undefined') {
    window.__BRULION_WASM__ = bridge;
  }
  return bridge;
}

/**
 * Loads `brulion-blood.wasm` and instantiates a live pure-Blood `WasmBridge`.
 *
 * @param {Uint8Array | ArrayBuffer | WebAssembly.Module | URL | string} wasmBytesOrUrl
 * @param {{ language?: string, initialOutBytes?: number, installGlobal?: boolean }} [options]
 */
export async function loadBrulionBloodWasm(wasmBytesOrUrl, options = {}) {
  const language = typeof options.language === 'string' ? options.language : 'en';
  const initialOutBytes =
    typeof options.initialOutBytes === 'number' && options.initialOutBytes >= 0
      ? Math.floor(options.initialOutBytes)
      : DEFAULT_INITIAL_OUT_BYTES;

  const module = await resolveWasmModule(wasmBytesOrUrl);
  const instance = await WebAssembly.instantiate(module, {});
  const exports = instance.exports;

  if (typeof exports.__wasm_call_ctors === 'function') {
    exports.__wasm_call_ctors();
  }
  if (!(exports.memory instanceof WebAssembly.Memory)) {
    throw new Error('brulion-blood.wasm does not export WebAssembly.Memory (`memory`)');
  }
  if (typeof exports.blood_alloc !== 'function' || typeof exports.blood_free !== 'function') {
    throw new Error('brulion-blood.wasm does not export `blood_alloc` / `blood_free`');
  }

  // Fresh memory view accessors — NEVER cache across WASM calls (safe across memory.grow!).
  const u8View = () => new Uint8Array(exports.memory.buffer);
  const dataView = () => new DataView(exports.memory.buffer);

  function alloc(size, align = 16) {
    if (size === 0) {
      return 0;
    }
    const ptr = exports.blood_alloc(size, align) >>> 0;
    if (ptr === 0) {
      throw new Error(`blood_alloc(${size}, ${align}) returned NULL`);
    }
    return ptr;
  }

  function free(ptr, size) {
    if (ptr !== 0 && size > 0) {
      exports.blood_free(ptr, size);
    }
  }

  function allocBytes(bytes) {
    const len = bytes.byteLength;
    if (len === 0) {
      return { ptr: 0, len: 0 };
    }
    const ptr = alloc(len, 16);
    u8View().set(bytes, ptr);
    return { ptr, len };
  }

  function allocUtf8(str) {
    return allocBytes(textEncoder.encode(str));
  }

  function readU64(ptr) {
    return dataView().getBigUint64(ptr, true);
  }

  function readU32(ptr) {
    return dataView().getUint32(ptr, true);
  }

  /**
   * Executes a two-phase `(mut out: [u8], mut needed: u64) -> u32` WASM call.
   * Re-fetches memory views after every WASM call so `memory.grow` is always safe.
   */
  function callTwoPhase(invoke, { allowRpcError = false, allowNotFound = false } = {}) {
    const neededPtr = alloc(8, 8);
    let outLen = initialOutBytes;
    let outPtr = alloc(outLen, 16);
    try {
      let status = invoke(outPtr, outLen, neededPtr) >>> 0;
      if (status === STATUS_BUFFER_TOO_SMALL) {
        const neededBig = readU64(neededPtr);
        const needed = Number(neededBig);
        free(outPtr, outLen);
        outPtr = 0;
        outLen = 0;
        outLen = needed;
        outPtr = alloc(outLen, 16);
        status = invoke(outPtr, outLen, neededPtr) >>> 0;
      }

      if (status === STATUS_NOT_FOUND && allowNotFound) {
        return { status, bytes: null };
      }

      const finalLen = Number(readU64(neededPtr));
      const payload = finalLen > 0 ? u8View().slice(outPtr, outPtr + finalLen) : new Uint8Array(0);

      if (status === STATUS_OK) {
        return { status, bytes: payload };
      }
      if (status === STATUS_RPC_ERROR && allowRpcError) {
        return { status, bytes: payload };
      }
      throw new Error(`brulion-blood-wasm call failed with ${statusName(status)}`);
    } finally {
      free(outPtr, outLen);
      free(neededPtr, 8);
    }
  }

  // Read embedded build ID before creating the session.
  const buildIdRes = callTwoPhase((outPtr, outLen, neededPtr) =>
    exports.brulion_wasm_build_id(outPtr, outLen, neededPtr),
  );
  const buildId = textDecoder.decode(buildIdRes.bytes);

  // Create session handle.
  let handle = 0n;
  {
    const langBuf = allocUtf8(language);
    const outHandlePtr = alloc(8, 8);
    try {
      const st = exports.brulion_wasm_new(langBuf.ptr, langBuf.len, outHandlePtr) >>> 0;
      if (st !== STATUS_OK) {
        throw new Error(`brulion_wasm_new('${language}') failed with ${statusName(st)}`);
      }
      handle = readU64(outHandlePtr);
      if (handle === 0n) {
        throw new Error('brulion_wasm_new returned zero handle');
      }
    } finally {
      free(outHandlePtr, 8);
      free(langBuf.ptr, langBuf.len);
    }
  }

  let disposed = false;
  let nextListenerId = 1;
  const listeners = new Map();

  function assertAlive() {
    if (disposed || handle === 0n) {
      throw new BrulionWasmRpcError(
        'brulion-blood-wasm bridge has been disposed',
        'bridge_disposed',
        JSON.stringify({
          code: 'bridge_disposed',
          message: 'brulion-blood-wasm bridge has been disposed',
        }),
      );
    }
  }

  function drainAndDeliverEvents() {
    if (disposed || handle === 0n) {
      return;
    }
    const drained = callTwoPhase((outPtr, outLen, neededPtr) =>
      exports.brulion_wasm_drain_events(handle, outPtr, outLen, neededPtr),
    );
    if (listeners.size === 0) {
      return;
    }
    const rawArrayJson = textDecoder.decode(drained.bytes);
    const parsedEvents = JSON.parse(rawArrayJson);
    if (!Array.isArray(parsedEvents) || parsedEvents.length === 0) {
      return;
    }
    // Snapshot listeners before invoking so subscribe/unsubscribe/rpc inside callbacks is safe.
    const callbacks = Array.from(listeners.values());
    for (const ev of parsedEvents) {
      const evJson = JSON.stringify(ev);
      for (const cb of callbacks) {
        cb(evJson);
      }
    }
  }

  function parseAndThrowRpcError(rawJson) {
    let code = 'rpc_error';
    let message = rawJson || 'Unknown RPC error';
    try {
      const obj = JSON.parse(rawJson);
      if (obj && typeof obj === 'object') {
        if (typeof obj.code === 'string' && obj.code.length > 0) {
          code = obj.code;
        }
        if (typeof obj.message === 'string' && obj.message.length > 0) {
          message = obj.message;
        }
      }
    } catch {
      // Preserve raw error text if payload was not JSON.
    }
    throw new BrulionWasmRpcError(message, code, rawJson);
  }

  const bridge = {
    buildId,

    /**
     * Dispatches any of the 230 canonical Brulion JSON-RPC methods and delivers any
     * emitted `HostEvent` JSON payloads to subscribed listeners (re-entrancy safe).
     */
    rpc(method, paramsJson = '{}') {
      assertAlive();
      const methodBuf = allocUtf8(String(method));
      const paramsBuf = allocUtf8(typeof paramsJson === 'string' ? paramsJson : JSON.stringify(paramsJson ?? {}));
      let res;
      try {
        res = callTwoPhase(
          (outPtr, outLen, neededPtr) =>
            exports.brulion_wasm_rpc(
              handle,
              methodBuf.ptr,
              methodBuf.len,
              paramsBuf.ptr,
              paramsBuf.len,
              outPtr,
              outLen,
              neededPtr,
            ),
          { allowRpcError: true },
        );
      } finally {
        free(paramsBuf.ptr, paramsBuf.len);
        free(methodBuf.ptr, methodBuf.len);
      }

      const text = textDecoder.decode(res.bytes);
      if (res.status === STATUS_RPC_ERROR) {
        parseAndThrowRpcError(text);
      }
      // Deliver events AFTER copying result and freeing buffers so listeners can call rpc() re-entrantly.
      drainAndDeliverEvents();
      return text;
    },

    /** Registers `(eventJson: string) => void` and returns an idempotent unsubscribe function. */
    subscribe(listener) {
      if (typeof listener !== 'function') {
        throw new TypeError('subscribe(listener) requires a function');
      }
      assertAlive();
      const id = nextListenerId++;
      listeners.set(id, listener);
      return () => {
        listeners.delete(id);
      };
    },

    /** Exports the entire in-memory vault as a deterministic JSON snapshot (`utf8` / `base64`). */
    exportSnapshot() {
      assertAlive();
      const res = callTwoPhase((outPtr, outLen, neededPtr) =>
        exports.brulion_wasm_export_snapshot(handle, outPtr, outLen, neededPtr),
      );
      return textDecoder.decode(res.bytes);
    },

    /** Atomically validates & imports a JSON snapshot, rebuilds `VaultIndex`, and notifies listeners. */
    importSnapshot(snapshotJson) {
      assertAlive();
      const snapBuf = allocUtf8(String(snapshotJson));
      try {
        const st = exports.brulion_wasm_import_snapshot(handle, snapBuf.ptr, snapBuf.len) >>> 0;
        if (st !== STATUS_OK) {
          throw new Error(`importSnapshot failed with ${statusName(st)}`);
        }
      } finally {
        free(snapBuf.ptr, snapBuf.len);
      }
      drainAndDeliverEvents();
    },

    /** Lists all syncable files in the active vault as a JSON array of `{ path, size, mtime }`. */
    listVaultFiles() {
      assertAlive();
      const res = callTwoPhase((outPtr, outLen, neededPtr) =>
        exports.brulion_wasm_list_vault_files(handle, outPtr, outLen, neededPtr),
      );
      return textDecoder.decode(res.bytes);
    },

    /** Reads raw bytes of a syncable relative file inside the active vault (`null` if absent). */
    readVaultFile(relPath) {
      assertAlive();
      const pathBuf = allocUtf8(String(relPath));
      try {
        const res = callTwoPhase(
          (outPtr, outLen, neededPtr) =>
            exports.brulion_wasm_read_vault_file(
              handle,
              pathBuf.ptr,
              pathBuf.len,
              outPtr,
              outLen,
              neededPtr,
            ),
          { allowNotFound: true },
        );
        return res.status === STATUS_NOT_FOUND ? null : res.bytes;
      } finally {
        free(pathBuf.ptr, pathBuf.len);
      }
    },

    /** Writes raw bytes to a syncable relative path inside the active vault. */
    writeVaultFile(relPath, bytes) {
      assertAlive();
      const payload = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
      const pathBuf = allocUtf8(String(relPath));
      const dataBuf = allocBytes(payload);
      try {
        const st =
          exports.brulion_wasm_write_vault_file(
            handle,
            pathBuf.ptr,
            pathBuf.len,
            dataBuf.ptr,
            dataBuf.len,
          ) >>> 0;
        if (st !== STATUS_OK) {
          throw new Error(`writeVaultFile('${relPath}') failed with ${statusName(st)}`);
        }
      } finally {
        free(dataBuf.ptr, dataBuf.len);
        free(pathBuf.ptr, pathBuf.len);
      }
    },

    /** Deletes a syncable relative file from the active vault (`true` if removed, `false` if absent). */
    deleteVaultFile(relPath) {
      assertAlive();
      const pathBuf = allocUtf8(String(relPath));
      const outDelPtr = alloc(4, 4);
      try {
        const st =
          exports.brulion_wasm_delete_vault_file(handle, pathBuf.ptr, pathBuf.len, outDelPtr) >>> 0;
        if (st !== STATUS_OK) {
          throw new Error(`deleteVaultFile('${relPath}') failed with ${statusName(st)}`);
        }
        return readU32(outDelPtr) !== 0;
      } finally {
        free(outDelPtr, 4);
        free(pathBuf.ptr, pathBuf.len);
      }
    },

    /** Re-opens the active vault so `VaultIndex` and event listeners observe direct vault writes. */
    reloadVault() {
      assertAlive();
      const st = exports.brulion_wasm_reload_vault(handle) >>> 0;
      if (st !== STATUS_OK) {
        throw new Error(`reloadVault failed with ${statusName(st)}`);
      }
      drainAndDeliverEvents();
    },

    /** Monotonic revision counter covering writes, snapshot imports, and mutating RPCs. */
    persistenceRevision() {
      assertAlive();
      const outRevPtr = alloc(8, 8);
      try {
        const st = exports.brulion_wasm_persistence_revision(handle, outRevPtr) >>> 0;
        if (st !== STATUS_OK) {
          throw new Error(`persistenceRevision failed with ${statusName(st)}`);
        }
        return Number(readU64(outRevPtr));
      } finally {
        free(outRevPtr, 8);
      }
    },

    /** Closes the vault, releases linear `MemoryVolume`, and retires the `std.hot` handle. */
    dispose() {
      if (disposed) {
        return;
      }
      disposed = true;
      listeners.clear();
      const h = handle;
      handle = 0n;
      if (h !== 0n) {
        const st = exports.brulion_wasm_dispose(h) >>> 0;
        if (st !== STATUS_OK) {
          throw new Error(`brulion_wasm_dispose failed with ${statusName(st)}`);
        }
      }
    },

    /** Low-level handle/exports accessor for diagnostics and E2E double-dispose checks. */
    _debug: {
      getHandle: () => handle,
      exports,
    },
  };

  if (options.installGlobal) {
    installGlobalBridge(bridge);
  }
  return bridge;
}
