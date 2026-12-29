import { webcrypto } from 'node:crypto';
import { existsSync, readFileSync, statSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe } from 'vitest';
import { BrulionClient, type RpcTransport } from '@/rpc/client';
import { createWasmTransport, setWasmFixedClock, type WasmBridge } from '@/rpc/transports/wasm';
import type { WasmAppShellInstance, WasmPackModule } from '@/rpc/wasmLoader';
import type { ObjectUrlApi } from '@/rpc/wasmVaultAssets';

const THIS_DIR = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(THIS_DIR, '..', '..', '..');

export const NODE_WASM_ENV_DIR = 'BRULION_WASM_NODE_DIR';
export const NODE_WASM_REQUIRE_ENV = 'BRULION_REQUIRE_WASM_VITEST';
export const NODE_WASM_BUILD_CMD = 'npm --prefix web run wasm:build:node';

const WASM_JS_FILE = 'brulion_wasm.js';
const WASM_BIN_FILE = 'brulion_wasm_bg.wasm';

const DEFAULT_SEARCH_DIRS = [
  resolve(REPO_ROOT, 'dist-wasm', 'node'),
  resolve(REPO_ROOT, 'web', 'src', 'wasm'),
  resolve(REPO_ROOT, 'dist-wasm-web', 'site', 'wasm'),
] as const;

export interface NodeWasmArtifactFound {
  readonly available: true;
  readonly dir: string;
  readonly jsPath: string;
  readonly wasmPath: string;
}

export interface NodeWasmArtifactMissing {
  readonly available: false;
  readonly reason: string;
  readonly searchedDirs: readonly string[];
}

export type NodeWasmArtifactStatus = NodeWasmArtifactFound | NodeWasmArtifactMissing;

export interface NodeWasmVaultFileEntry {
  path: string;
  size: number;
  mtime: number;
}

export type NodeWasmSnapshotEncoding =
  | { encoding: 'utf8'; data: string }
  | { encoding: 'base64'; data: string };

export interface MinimalSnapshotOptions {
  /** Active vault root inside `MemFs` (default: `'/brulion-web'`). */
  vaultPath?: string;
  /** UTF-8 text files (Markdown notes, `.base` files, JSON configs) keyed by relative vault path. */
  files?: Record<string, string>;
  /** Binary files keyed by relative vault path (encoded as base64 in the snapshot). */
  binaryFiles?: Record<string, Uint8Array>;
  /** Additional notebooks keyed by absolute virtual vault root path. */
  extraVaults?: Record<string, Record<string, string>>;
  /** Optional `AppSettingsSnapshot` overrides serialized directly into the snapshot. */
  settings?: Record<string, unknown>;
}

export interface NodeWasmHarnessOptions {
  /** Initial UI / demo notebook language (`'en'`, `'pl'`, or `'de'`). Default: `'en'`. */
  language?: 'en' | 'pl' | 'de';
  /** Optional explicit directory containing `brulion_wasm.js` and `brulion_wasm_bg.wasm`. */
  artifactDir?: string;
  /** Optional fixed UTC millisecond timestamp pinned immediately via `BrowserClock::set_fixed_utc_ms`. */
  fixedClockUtcMs?: number;
  /** Optional IANA time zone or fixed UTC offset (`+HH:MM` / `-HH:MM`) paired with `fixedClockUtcMs`. */
  fixedClockTz?: string | null;
  /** Optional `VaultSnapshot` v1 JSON string or object imported atomically on creation. */
  snapshot?: string | Record<string, unknown>;
  /**
   * When `true`, also expose the bridge on `globalThis.__BRULION_WASM__` (and `window.__BRULION_WASM__`)
   * until `dispose()` restores the previous value. Default: `false` (keeps parallel tests isolated).
   */
  installGlobal?: boolean;
  /** Optional object URL implementation forwarded to `createWasmTransport`. Default: `null` in Node/jsdom. */
  objectUrls?: ObjectUrlApi | null;
}

export interface NodeWasmHarness {
  readonly artifact: NodeWasmArtifactFound;
  readonly bridge: WasmBridge;
  readonly transport: RpcTransport;
  readonly client: BrulionClient;
  readonly buildId: string | null;
  setFixedClock(utcMs: number | null, tzIana?: string | null): void;
  exportSnapshot(): string;
  importSnapshot(snapshotJson: string): void;
  resetSnapshot(
    snapshot: string | Record<string, unknown>,
    clock?: { utcMs: number | null; tzIana?: string | null },
  ): void;
  listVaultFiles(): NodeWasmVaultFileEntry[];
  readVaultFile(relPath: string): Uint8Array | null;
  readVaultText(relPath: string): string | null;
  writeVaultFile(relPath: string, data: Uint8Array | string): void;
  deleteVaultFile(relPath: string): boolean;
  reloadVault(): void;
  persistenceRevision(): number;
  dispose(): void;
}

interface NodeWasmModule extends WasmPackModule {
  initSync?: (options: { module: WebAssembly.Module } | WebAssembly.Module) => unknown;
}

interface CachedWasmModule {
  readonly cacheKey: string;
  readonly mod: NodeWasmModule;
}

const moduleCache = new Map<string, CachedWasmModule>();
const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder('utf-8');
const loggedSkipReasons = new Set<string>();

/** Returns `true` when `BRULION_REQUIRE_WASM_VITEST` forces WASM integration tests to fail instead of skipping. */
export function isWasmVitestRequired(env: NodeJS.ProcessEnv = process.env): boolean {
  const raw = env[NODE_WASM_REQUIRE_ENV]?.trim().toLowerCase();
  return raw === '1' || raw === 'true';
}

function inspectArtifactDir(dir: string): {
  found: NodeWasmArtifactFound | null;
  missing: string[];
} {
  const jsPath = resolve(dir, WASM_JS_FILE);
  const wasmPath = resolve(dir, WASM_BIN_FILE);
  const missing: string[] = [];
  if (!existsSync(jsPath) || statSync(jsPath).size === 0) {
    missing.push(WASM_JS_FILE);
  }
  if (!existsSync(wasmPath) || statSync(wasmPath).size === 0) {
    missing.push(WASM_BIN_FILE);
  }
  if (missing.length > 0) {
    return { found: null, missing };
  }
  return {
    found: {
      available: true,
      dir,
      jsPath,
      wasmPath,
    },
    missing: [],
  };
}

/**
 * Resolves the compiled `brulion-wasm` artifact directory without falling back silently when
 * `BRULION_WASM_NODE_DIR` (or `explicitDir`) is set.
 */
export function resolveNodeWasmArtifact(options?: {
  artifactDir?: string;
  env?: NodeJS.ProcessEnv;
}): NodeWasmArtifactStatus {
  const env = options?.env ?? process.env;
  const overrideRaw = options?.artifactDir ?? env[NODE_WASM_ENV_DIR]?.trim();

  if (overrideRaw) {
    const resolvedDir = resolve(overrideRaw);
    const { found, missing } = inspectArtifactDir(resolvedDir);
    if (found) {
      return found;
    }
    return {
      available: false,
      searchedDirs: [resolvedDir],
      reason: `Node brulion-wasm artifact is missing or empty in explicit directory ${resolvedDir} (missing: ${missing.join(', ')}). Build it with: ${NODE_WASM_BUILD_CMD}`,
    };
  }

  for (const dir of DEFAULT_SEARCH_DIRS) {
    const { found } = inspectArtifactDir(dir);
    if (found) {
      return found;
    }
  }

  return {
    available: false,
    searchedDirs: DEFAULT_SEARCH_DIRS,
    reason: `No compiled brulion-wasm artifact found in: ${DEFAULT_SEARCH_DIRS.join(', ')}. Build it with: ${NODE_WASM_BUILD_CMD}`,
  };
}

/**
 * Returns the resolved `brulion-wasm` artifact or throws an explicit, actionable error when missing.
 */
export function assertNodeWasmArtifact(options?: {
  artifactDir?: string;
  env?: NodeJS.ProcessEnv;
}): NodeWasmArtifactFound {
  const status = resolveNodeWasmArtifact(options);
  if (!status.available) {
    throw new Error(
      `[brulion-wasm-vitest] ${NODE_WASM_REQUIRE_ENV}=1 requires a compiled brulion-wasm module. ${status.reason}`,
    );
  }
  return status;
}

/**
 * Vitest helper for integration suites backed by real `brulion-wasm`:
 * - When the artifact is present, registers the suite normally via `describe(name, fn)`.
 * - When missing and `BRULION_REQUIRE_WASM_VITEST=1`, throws loudly so CI/explicit runs never skip silently.
 * - When missing and optional, logs the exact skip reason once and registers `describe.skip(name, fn)`.
 */
export function describeWithNodeWasm(name: string, fn: () => void): void {
  const status = resolveNodeWasmArtifact();
  if (!status.available) {
    if (isWasmVitestRequired()) {
      throw new Error(
        `[brulion-wasm-vitest] ${NODE_WASM_REQUIRE_ENV}=1 is set but suite "${name}" cannot run: ${status.reason}`,
      );
    }
    const notice = `[brulion-wasm-vitest] SKIPPED "${name}": ${status.reason} (set ${NODE_WASM_REQUIRE_ENV}=1 to fail instead of skipping).`;
    if (!loggedSkipReasons.has(notice)) {
      loggedSkipReasons.add(notice);
      console.info(notice);
    }
    describe.skip(name, fn);
    return;
  }
  describe(name, fn);
}

function validateSnapshotRelativePath(relPath: string): string {
  const trimmed = relPath.trim();
  if (!trimmed) {
    throw new Error('Snapshot relative path must not be empty');
  }
  if (trimmed.includes('\0') || trimmed.includes('\\')) {
    throw new Error(`Invalid snapshot relative path: '${relPath}'`);
  }
  if (trimmed.startsWith('/')) {
    throw new Error(`Snapshot relative path must not be absolute: '${relPath}'`);
  }
  const segments = trimmed.split('/');
  if (segments.some((segment) => segment === '' || segment === '.' || segment === '..')) {
    throw new Error(`Snapshot relative path contains invalid segment: '${relPath}'`);
  }
  return trimmed;
}

function bytesToBase64(bytes: Uint8Array): string {
  return Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength).toString('base64');
}

/**
 * Builds a deterministic `VaultSnapshot` v1 JSON document for `MemFs` seeding and `resetSnapshot`.
 * Rejects empty, absolute, backslash, NUL, or path-traversal (`..`) keys immediately.
 */
export function buildMinimalSnapshot(options: MinimalSnapshotOptions = {}): string {
  const vaultPath = options.vaultPath ?? '/brulion-web';
  if (!vaultPath.startsWith('/') || vaultPath.includes('\0') || vaultPath.includes('..')) {
    throw new Error(`Invalid snapshot vaultPath: '${vaultPath}'`);
  }

  const files: Record<string, NodeWasmSnapshotEncoding> = {};
  for (const [relPath, content] of Object.entries(options.files ?? {})) {
    const safePath = validateSnapshotRelativePath(relPath);
    files[safePath] = { encoding: 'utf8', data: content };
  }
  for (const [relPath, bytes] of Object.entries(options.binaryFiles ?? {})) {
    const safePath = validateSnapshotRelativePath(relPath);
    files[safePath] = { encoding: 'base64', data: bytesToBase64(bytes) };
  }

  const snapshot: Record<string, unknown> = {
    version: 1,
    vaultPath,
    files,
  };

  if (options.extraVaults && Object.keys(options.extraVaults).length > 0) {
    const extra: Record<string, Record<string, NodeWasmSnapshotEncoding>> = {};
    for (const [extraRoot, extraFiles] of Object.entries(options.extraVaults)) {
      if (!extraRoot.startsWith('/') || extraRoot.includes('\0') || extraRoot.includes('..')) {
        throw new Error(`Invalid snapshot extraVault root: '${extraRoot}'`);
      }
      const mapped: Record<string, NodeWasmSnapshotEncoding> = {};
      for (const [relPath, content] of Object.entries(extraFiles)) {
        mapped[validateSnapshotRelativePath(relPath)] = { encoding: 'utf8', data: content };
      }
      extra[extraRoot] = mapped;
    }
    snapshot.extraVaults = extra;
  }

  if (options.settings) {
    snapshot.settings = options.settings;
  }

  return JSON.stringify(snapshot);
}

function ensureWebCrypto(): void {
  const g = globalThis as { crypto?: Crypto };
  if (typeof g.crypto?.getRandomValues === 'function') {
    return;
  }
  Object.defineProperty(globalThis, 'crypto', {
    value: webcrypto,
    configurable: true,
    writable: true,
  });
}

const nodeRequire = createRequire(import.meta.url);

async function loadNodeWasmModule(artifact: NodeWasmArtifactFound): Promise<NodeWasmModule> {
  ensureWebCrypto();
  const jsStat = statSync(artifact.jsPath);
  const wasmStat = statSync(artifact.wasmPath);
  const cacheKey = `${artifact.jsPath}:${jsStat.mtimeMs}:${jsStat.size}|${artifact.wasmPath}:${wasmStat.mtimeMs}:${wasmStat.size}`;
  const cached = moduleCache.get(artifact.dir);
  if (cached && cached.cacheKey === cacheKey) {
    return cached.mod;
  }

  const wasmBytes = readFileSync(artifact.wasmPath);
  const wasmModule = new WebAssembly.Module(wasmBytes);
  if (cached && nodeRequire.cache[artifact.jsPath]) {
    delete nodeRequire.cache[artifact.jsPath];
  }
  // Load via Node 22's `require(esm)` rather than `import()`: Vite's Vitest module runner rejects
  // `file://` URLs outside `web/` and Vitest's `vm` context lacks a dynamic import callback.
  const mod = nodeRequire(artifact.jsPath) as NodeWasmModule;

  if (typeof mod.initSync === 'function') {
    mod.initSync({ module: wasmModule });
  } else if (typeof mod.default === 'function') {
    await mod.default({ module_or_path: wasmModule });
  } else {
    throw new Error(
      `[brulion-wasm-vitest] ${artifact.jsPath} exports neither initSync nor default initializer`,
    );
  }

  moduleCache.set(artifact.dir, { cacheKey, mod });
  return mod;
}

interface SavedGlobalBridge {
  hadGlobal: boolean;
  globalValue: unknown;
  hadWindow: boolean;
  windowValue: unknown;
}

function captureGlobalBridge(): SavedGlobalBridge {
  const g = globalThis as Record<string, unknown>;
  const hasWin = typeof window !== 'undefined';
  const w = hasWin ? (window as unknown as Record<string, unknown>) : null;
  return {
    hadGlobal: '__BRULION_WASM__' in g,
    globalValue: g.__BRULION_WASM__,
    hadWindow: w !== null && '__BRULION_WASM__' in w,
    windowValue: w?.__BRULION_WASM__,
  };
}

function restoreGlobalBridge(saved: SavedGlobalBridge): void {
  const g = globalThis as Record<string, unknown>;
  if (saved.hadGlobal) {
    g.__BRULION_WASM__ = saved.globalValue;
  } else {
    delete g.__BRULION_WASM__;
  }
  if (typeof window !== 'undefined') {
    const w = window as unknown as Record<string, unknown>;
    if (saved.hadWindow) {
      w.__BRULION_WASM__ = saved.windowValue;
    } else {
      delete w.__BRULION_WASM__;
    }
  }
}

function readInstalledGlobalBridge(): WasmBridge | undefined {
  const g = globalThis as { __BRULION_WASM__?: WasmBridge };
  return g.__BRULION_WASM__;
}

function wrapDirectShellBridge(shell: WasmAppShellInstance, buildId: string | null): WasmBridge {
  const bridge: WasmBridge = {
    rpc: (method, paramsJson) => shell.rpc(method, paramsJson),
    subscribe: (listener) => {
      const id = shell.subscribe(listener);
      return () => shell.unsubscribe(id);
    },
    exportSnapshot: () => shell.export_snapshot(),
    importSnapshot: (snapshotJson) => shell.import_snapshot(snapshotJson),
    listVaultFiles:
      typeof shell.list_vault_files === 'function' ? () => shell.list_vault_files!() : undefined,
    readVaultFile:
      typeof shell.read_vault_file === 'function'
        ? (relPath) => shell.read_vault_file!(relPath) ?? null
        : undefined,
    writeVaultFile:
      typeof shell.write_vault_file === 'function'
        ? (relPath, bytes) => shell.write_vault_file!(relPath, bytes)
        : undefined,
    deleteVaultFile:
      typeof shell.delete_vault_file === 'function'
        ? (relPath) => shell.delete_vault_file!(relPath)
        : undefined,
    reloadVault:
      typeof shell.reload_vault === 'function' ? () => shell.reload_vault!() : undefined,
    setFixedClock:
      typeof shell.set_fixed_clock_utc_ms === 'function'
        ? (utcMs, tzIana = null) => {
            shell.set_fixed_clock_utc_ms!(utcMs ?? undefined, tzIana ?? undefined);
          }
        : undefined,
    dispose: () => {
      shell.dispose();
      shell.free?.();
    },
  };
  if (buildId) {
    Object.assign(bridge, { buildId });
  }
  return bridge;
}

function normalizeSnapshotArg(snapshot: string | Record<string, unknown>): string {
  return typeof snapshot === 'string' ? snapshot : JSON.stringify(snapshot);
}

/**
 * Instantiates an isolated `brulion-wasm` shell running the real Rust `brulion-app-shell` over
 * `MemFs` inside Node 22 / Vitest.
 *
 * Uses `install_global_bridge` so event listeners (e.g. `appStore`'s `vault.changed` handler) can
 * re-enter `rpc()` / `exportSnapshot()` synchronously without hitting `wasm-bindgen`'s `FnMut`
 * borrow trap, while saving and restoring `globalThis.__BRULION_WASM__` unless `installGlobal` is
 * explicitly requested.
 */
export async function createNodeWasmHarness(
  options: NodeWasmHarnessOptions = {},
): Promise<NodeWasmHarness> {
  const artifact = assertNodeWasmArtifact({ artifactDir: options.artifactDir });
  const mod = await loadNodeWasmModule(artifact);
  const language = options.language ?? 'en';
  const shell = new mod.WasmAppShell(language);
  const buildId =
    (typeof mod.wasm_build_id === 'function' ? mod.wasm_build_id().trim() : '') ||
    (typeof shell.build_id === 'function' ? shell.build_id().trim() : '') ||
    null;

  const savedGlobal = captureGlobalBridge();
  let bridge: WasmBridge;
  if (typeof mod.install_global_bridge === 'function') {
    mod.install_global_bridge(shell);
    const installed = readInstalledGlobalBridge();
    if (!installed) {
      restoreGlobalBridge(savedGlobal);
      shell.dispose();
      shell.free?.();
      throw new Error(
        '[brulion-wasm-vitest] install_global_bridge did not attach globalThis.__BRULION_WASM__',
      );
    }
    bridge = installed;
    if (!options.installGlobal) {
      restoreGlobalBridge(savedGlobal);
    } else if (typeof window !== 'undefined') {
      window.__BRULION_WASM__ = bridge;
    }
  } else {
    bridge = wrapDirectShellBridge(shell, buildId);
    if (options.installGlobal) {
      (globalThis as { __BRULION_WASM__?: WasmBridge }).__BRULION_WASM__ = bridge;
      if (typeof window !== 'undefined') {
        window.__BRULION_WASM__ = bridge;
      }
    }
  }

  let disposed = false;
  const cleanupGlobal = () => {
    if (options.installGlobal) {
      restoreGlobalBridge(savedGlobal);
    }
  };

  if (options.fixedClockUtcMs !== undefined) {
    try {
      setWasmFixedClock(options.fixedClockUtcMs, options.fixedClockTz ?? null, bridge);
    } catch (err) {
      bridge.dispose?.();
      cleanupGlobal();
      throw err;
    }
  }

  if (options.snapshot !== undefined) {
    if (typeof bridge.importSnapshot !== 'function') {
      bridge.dispose?.();
      cleanupGlobal();
      throw new Error('[brulion-wasm-vitest] brulion-wasm bridge does not support importSnapshot');
    }
    try {
      bridge.importSnapshot(normalizeSnapshotArg(options.snapshot));
    } catch (err) {
      bridge.dispose?.();
      cleanupGlobal();
      throw err;
    }
  }

  const transport = createWasmTransport(bridge, {
    objectUrls: options.objectUrls ?? null,
    onDispose: () => {
      if (!disposed) {
        disposed = true;
        cleanupGlobal();
      }
    },
  });
  const client = new BrulionClient(transport);

  const requireCapability = <K extends keyof WasmBridge>(
    key: K,
  ): NonNullable<WasmBridge[K]> => {
    const fn = bridge[key];
    if (typeof fn !== 'function') {
      throw new Error(`[brulion-wasm-vitest] brulion-wasm bridge does not support ${String(key)}`);
    }
    return fn as NonNullable<WasmBridge[K]>;
  };

  return {
    artifact,
    bridge,
    transport,
    client,
    buildId,
    setFixedClock(utcMs, tzIana = null) {
      setWasmFixedClock(utcMs, tzIana, bridge);
    },
    exportSnapshot() {
      return requireCapability('exportSnapshot')();
    },
    importSnapshot(snapshotJson) {
      requireCapability('importSnapshot')(snapshotJson);
    },
    resetSnapshot(snapshot, clock) {
      if (clock) {
        setWasmFixedClock(clock.utcMs, clock.tzIana ?? null, bridge);
      }
      requireCapability('importSnapshot')(normalizeSnapshotArg(snapshot));
    },
    listVaultFiles() {
      const raw = requireCapability('listVaultFiles')();
      return JSON.parse(raw) as NodeWasmVaultFileEntry[];
    },
    readVaultFile(relPath) {
      return requireCapability('readVaultFile')(relPath);
    },
    readVaultText(relPath) {
      const bytes = requireCapability('readVaultFile')(relPath);
      return bytes ? textDecoder.decode(bytes) : null;
    },
    writeVaultFile(relPath, data) {
      const bytes = typeof data === 'string' ? textEncoder.encode(data) : data;
      requireCapability('writeVaultFile')(relPath, bytes);
    },
    deleteVaultFile(relPath) {
      return requireCapability('deleteVaultFile')(relPath);
    },
    reloadVault() {
      requireCapability('reloadVault')();
    },
    persistenceRevision() {
      return requireCapability('persistenceRevision')();
    },
    dispose() {
      client.dispose();
    },
  };
}
