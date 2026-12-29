import { normalizeRpcError, RpcCallError, type RpcTransport } from '../client';
import type { RpcMethodName, RpcParams, RpcResult, ShellEvent } from '../protocol';
import {
  createVaultAssetUrls,
  getActiveVaultAssetUrls,
  setActiveVaultAssetUrls,
  type ObjectUrlApi,
} from '../wasmVaultAssets';

/**
 * Clean seam implemented by `brulion-wasm` (`src-wasm/src/lib.rs::install_global_bridge`)
 * when running in a web browser without Tauri. All vault indexing, querying, and markdown
 * logic stays inside the Rust WASM binary; browser snapshot persistence hooks into
 * `exportSnapshot` / `importSnapshot`.
 */
export interface WasmBridge {
  rpc(method: string, paramsJson: string): Promise<string> | string;
  subscribe(listener: (eventJson: string) => void): () => void;
  dispose?(): void;
  exportSnapshot?(): string;
  importSnapshot?(snapshotJson: string): void;
  /** Bytes of one backup archive from the in-memory vault, for a browser download. */
  readBackupBytes?(backupName: string): Uint8Array;
  /** Monotonic revision covering filesystem writes and in-memory shell settings/state mutations. */
  persistenceRevision?(): number;
  /** JSON array of `{ path, size, mtime }` for all syncable files in the active user vault. */
  listVaultFiles?(): string;
  /** Raw bytes of a syncable relative file in the active user vault (`null` if absent). */
  readVaultFile?(relPath: string): Uint8Array | null;
  /** Write raw bytes to an exact syncable relative path inside the active user vault. */
  writeVaultFile?(relPath: string, bytes: Uint8Array): void;
  /** Delete a syncable relative file from the active user vault (`true` if removed). */
  deleteVaultFile?(relPath: string): boolean;
  /** Re-open the active user vault so `VaultIndex` and event listeners observe batch writes. */
  reloadVault?(): void;
  /** The scanner: the corners of the page on a photo, as JSON of `DocScanCornersDto`. */
  scanFindCorners?(jpeg: Uint8Array): string;
  /** The scanner: a page as a JPEG; the options are JSON of `DocScanPageOptions`. */
  scanRenderPage?(jpeg: Uint8Array, optionsJson: string): Uint8Array;
  /** The scanner: the pages (JPEGs) as one PDF. */
  scanPagesPdf?(pages: Uint8Array[]): Uint8Array;
  /**
   * Opt-in harness hook: pin the WASM shell clock to a deterministic UTC timestamp (ms) and
   * optional IANA time zone or fixed UTC offset (`+HH:MM` / `-HH:MM`), or pass `null` to restore
   * the live browser wall clock and time zone. Throws on invalid inputs.
   */
  setFixedClock?(utcMs: number | null, tzIana?: string | null): void;
}

/**
 * Optional async initializer hook exposed by a `wasm-pack` entrypoint so the app can boot
 * `WasmAppShell` + `install_global_bridge` on demand without requiring a static import of
 * `web/src/wasm/` during normal dev/Tauri builds.
 */
export type WasmInitHook = () => Promise<WasmBridge | void> | WasmBridge | void;

interface BrulionWasmGlobals {
  __BRULION_WASM__?: WasmBridge;
  __BRULION_INIT_WASM__?: WasmInitHook;
}

declare global {
  interface Window {
    __BRULION_WASM__?: WasmBridge;
    __BRULION_INIT_WASM__?: WasmInitHook;
  }
}

export interface WasmTransportOptions {
  onDispose?: () => void;
  /** `URL.createObjectURL` / `revokeObjectURL` for the notebook's pictures (tests pass their own). */
  objectUrls?: ObjectUrlApi | null;
}

/** Calls after which the shell has another notebook open (or none): its files' URLs are let go. */
const NOTEBOOK_SWITCH_METHODS: ReadonlySet<string> = new Set([
  'vault.open',
  'vault.openDocs',
  'vault.create',
  'vault.close',
  'vault.delete',
]);

export function getGlobalWasmBridge(): WasmBridge | undefined {
  if (typeof window !== 'undefined' && typeof window.__BRULION_WASM__ !== 'undefined') {
    return window.__BRULION_WASM__;
  }
  const g = globalThis as typeof globalThis & BrulionWasmGlobals;
  return g.__BRULION_WASM__;
}

export function getGlobalWasmInitHook(): WasmInitHook | undefined {
  if (typeof window !== 'undefined' && typeof window.__BRULION_INIT_WASM__ === 'function') {
    return window.__BRULION_INIT_WASM__;
  }
  const g = globalThis as typeof globalThis & BrulionWasmGlobals;
  return typeof g.__BRULION_INIT_WASM__ === 'function' ? g.__BRULION_INIT_WASM__ : undefined;
}

export function isWasmRuntime(): boolean {
  return typeof getGlobalWasmBridge() !== 'undefined';
}

/**
 * Validates and forwards an opt-in fixed clock override to the active `WasmBridge`.
 * Throws an explicit error when the bridge is missing, unsupported, or given invalid arguments —
 * never silently succeeds.
 */
export function setWasmFixedClock(
  utcMs: number | null,
  tzIana: string | null = null,
  bridge?: WasmBridge,
): void {
  if (utcMs === null) {
    if (tzIana !== null && tzIana !== undefined) {
      throw new Error('Cannot set a fixed time zone without a fixed UTC timestamp');
    }
  } else {
    if (typeof utcMs !== 'number' || !Number.isFinite(utcMs) || !Number.isSafeInteger(utcMs)) {
      throw new RangeError(`Invalid fixed clock UTC timestamp: ${String(utcMs)}`);
    }
    if (tzIana !== null && tzIana !== undefined && (typeof tzIana !== 'string' || !tzIana.trim())) {
      throw new TypeError(`Invalid fixed clock time zone: ${String(tzIana)}`);
    }
  }

  const activeBridge = bridge ?? getGlobalWasmBridge();
  if (!activeBridge) {
    throw new Error('brulion-wasm bridge is not initialized');
  }
  if (typeof activeBridge.setFixedClock !== 'function') {
    throw new Error('brulion-wasm bridge does not support setFixedClock');
  }
  activeBridge.setFixedClock(utcMs, tzIana ?? null);
}

export function createWasmTransport(
  bridge?: WasmBridge,
  options?: WasmTransportOptions,
): RpcTransport {
  const activeBridge = bridge ?? getGlobalWasmBridge();
  if (!activeBridge) {
    throw new Error('brulion-wasm bridge is not initialized');
  }

  let disposed = false;
  const unsubscribers = new Set<() => void>();
  // The notebook's pictures, PDFs and sounds as `blob:` URLs (the web server has none of them).
  const assetUrls =
    options && 'objectUrls' in options
      ? createVaultAssetUrls(activeBridge, options.objectUrls)
      : createVaultAssetUrls(activeBridge);
  setActiveVaultAssetUrls(assetUrls);

  return {
    kind: 'wasm',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (disposed) {
        throw new RpcCallError('brulion-wasm transport has been disposed', 'transport_disposed');
      }
      try {
        const raw = await activeBridge.rpc(method, JSON.stringify(params ?? {}));
        const result = JSON.parse(raw) as RpcResult<M>;
        if (disposed) {
          return result;
        }
        if (method === 'attachments.list') {
          assetUrls.enrichAttachments(
            result as RpcResult<'attachments.list'>,
            params as RpcParams<'attachments.list'>,
          );
        } else if (NOTEBOOK_SWITCH_METHODS.has(method)) {
          assetUrls.clear();
        }
        return result;
      } catch (err) {
        throw normalizeRpcError(err);
      }
    },
    subscribe(listener) {
      if (disposed) {
        return () => {};
      }
      const rawUnsub = activeBridge.subscribe((eventJson) => {
        if (disposed) {
          return;
        }
        const parsed = JSON.parse(eventJson) as ShellEvent;
        listener(parsed);
      });
      let active = true;
      const unsub = () => {
        if (!active) {
          return;
        }
        active = false;
        unsubscribers.delete(unsub);
        rawUnsub();
      };
      unsubscribers.add(unsub);
      return unsub;
    },
    dispose() {
      if (disposed) {
        return;
      }
      disposed = true;
      for (const unsub of Array.from(unsubscribers)) {
        unsub();
      }
      unsubscribers.clear();
      assetUrls.clear();
      if (getActiveVaultAssetUrls() === assetUrls) {
        setActiveVaultAssetUrls(null);
      }
      options?.onDispose?.();
      activeBridge.dispose?.();
    },
  };
}
