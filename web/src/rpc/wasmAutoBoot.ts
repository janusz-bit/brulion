/**
 * Optional runtime auto-boot helper for the `wasm-pack --target web` bundle generated from
 * `src-wasm/` (`npm run wasm:build` -> `web/src/wasm/brulion_wasm.js` + `brulion_wasm_bg.wasm`).
 *
 * Uses a runtime-constructed dynamic import specifier with `@vite-ignore` so standard Vite builds
 * (desktop Tauri v2, Android WebView, and preview builds where `web/src/wasm/` is not generated)
 * succeed with zero bundler errors and zero warnings, while browser WASM deployments can boot
 * `brulion_wasm` automatically on demand and fall back cleanly to the mock transport if absent.
 *
 * In versioned browser PWA builds (`VITE_WASM_BUILD_ID` / `__BRULION_WASM_BUILD_ID__`), both
 * `brulion_wasm.js` and `brulion_wasm_bg.wasm` are requested with `?v=<buildId>` and verified
 * against the WASM binary's `wasm_build_id()` export before `WasmAppShell` is instantiated.
 */

import { activateWaitingServiceWorker } from './pwaRuntime';
import { getGlobalWasmBridge, getGlobalWasmInitHook, type WasmBridge, type WasmInitHook } from './transports/wasm';
import { bootstrapWasmModule, type WasmPackModule } from './wasmLoader';

declare const __BRULION_WASM_BUILD_ID__: string | undefined;

export const WASM_BUILD_RELOAD_GUARD_KEY = 'brulion:wasm-build-reload';

export type DynamicModuleImporter = (specifier: string) => Promise<unknown>;

export type WasmBuildHandshakeStatus =
  | 'matched'
  | 'recovered_fresh'
  | 'reloading'
  | 'mismatch'
  | 'mismatch_offline';

export interface WasmBuildHandshake {
  frontendBuildId: string | null;
  wasmBuildId: string | null;
  matched: boolean;
  status: WasmBuildHandshakeStatus;
}

export interface BuildReloadGuardStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}

export class WasmBuildMismatchError extends Error {
  readonly expectedBuildId: string;
  readonly actualBuildId: string | null;
  readonly specifier: string;

  constructor(expectedBuildId: string, actualBuildId: string | null, specifier: string) {
    super(
      `WebAssembly build mismatch for "${specifier}": frontend expects "${expectedBuildId}", ` +
        `loaded WASM reported "${actualBuildId ?? '<unknown>'}"`,
    );
    this.name = 'WasmBuildMismatchError';
    this.expectedBuildId = expectedBuildId;
    this.actualBuildId = actualBuildId;
    this.specifier = specifier;
  }
}

export interface WasmAutoBootOptions {
  /**
   * Explicit URL or path to the generated `brulion_wasm.js` ES module.
   * When omitted, tries standard deployment paths (`<base>wasm/brulion_wasm.js`,
   * then `<base>src/wasm/brulion_wasm.js` for Vite dev after `npm run wasm:build`).
   */
  moduleUrl?: string;
  /** Base URL prefix (defaults to `import.meta.env.BASE_URL` or `'/'`). */
  baseUrl?: string;
  /**
   * Page base URI used to resolve relative `baseUrl` values (such as `'./'` from
   * `BRULION_BASE="./"`) against the HTML document rather than the bundled JS chunk under
   * `assets/`. Defaults to `document.baseURI` / `window.location.href`.
   */
  pageBaseUri?: string;
  /**
   * Expected build identifier shared between the frontend bundle and `brulion_wasm_bg.wasm`.
   * Defaults to build-time `__BRULION_WASM_BUILD_ID__` / `import.meta.env.VITE_WASM_BUILD_ID`.
   */
  buildId?: string;
  /** Optional UI language passed to `new WasmAppShell(language)`. */
  language?: string;
  /** Custom dynamic importer for tests or custom module loaders. */
  importer?: DynamicModuleImporter;
  /** Optional diagnostic callback invoked when no WASM module could be booted. */
  onUnavailable?: (errors: unknown[]) => void;
  /** Override offline detection (defaults to `navigator.onLine === false`). */
  isOffline?: () => boolean;
  /** Override waiting Service Worker activation during mismatch recovery. */
  activateWaitingWorker?: () => Promise<boolean>;
  /** Override page reload during one-shot mismatch recovery. */
  reloadPage?: () => void;
  /** Override storage used to guarantee mismatch recovery reloads at most once per build id. */
  reloadGuardStorage?: BuildReloadGuardStorage | null;
  /** Override cache-busting nonce generator for fresh retry fetches. */
  freshNonce?: () => string;
}

export interface InstallWasmAutoBootOptions extends WasmAutoBootOptions {
  /** Overwrite an already-registered `window.__BRULION_INIT_WASM__` hook. Default: `false`. */
  force?: boolean;
}

const WASM_ENTRY_FILENAME = ['brulion', 'wasm.js'].join('_');
const WASM_BINARY_FILENAME = ['brulion', 'wasm_bg.wasm'].join('_');
const RELOAD_SETTLE_WAIT_MS = 3000;

let lastBuildHandshake: WasmBuildHandshake | null = null;

function readEnvBuildId(): string | undefined {
  if (typeof __BRULION_WASM_BUILD_ID__ === 'string' && __BRULION_WASM_BUILD_ID__.trim()) {
    return __BRULION_WASM_BUILD_ID__.trim();
  }
  const envVal = import.meta.env?.VITE_WASM_BUILD_ID;
  if (typeof envVal === 'string' && envVal.trim()) {
    return envVal.trim();
  }
  return undefined;
}

/**
 * Returns the build identifier expected by the active frontend bundle, or `undefined` in
 * unversioned development/test builds.
 */
export function getFrontendWasmBuildId(override?: string): string | undefined {
  if (override !== undefined) {
    const trimmed = override.trim();
    return trimmed || undefined;
  }
  return readEnvBuildId();
}

export function getWasmBuildHandshake(): WasmBuildHandshake | null {
  return lastBuildHandshake;
}

/** Test-only helper to clear module-level and global handshake state between Vitest runs. */
export function __resetWasmBuildHandshakeForTests(): void {
  lastBuildHandshake = null;
  if (typeof window !== 'undefined') {
    delete (window as Window & { __BRULION_BUILD__?: WasmBuildHandshake }).__BRULION_BUILD__;
  }
  if (typeof document !== 'undefined' && document.documentElement) {
    delete document.documentElement.dataset.brulionFrontendBuildId;
    delete document.documentElement.dataset.brulionWasmBuildId;
    delete document.documentElement.dataset.brulionBuildMatched;
  }
}

function recordWasmBuildHandshake(handshake: WasmBuildHandshake): void {
  const snapshot: WasmBuildHandshake = { ...handshake };
  lastBuildHandshake = snapshot;
  if (typeof window !== 'undefined') {
    (window as Window & { __BRULION_BUILD__?: WasmBuildHandshake }).__BRULION_BUILD__ = snapshot;
  }
  if (typeof document !== 'undefined' && document.documentElement) {
    if (snapshot.frontendBuildId) {
      document.documentElement.dataset.brulionFrontendBuildId = snapshot.frontendBuildId;
    } else {
      delete document.documentElement.dataset.brulionFrontendBuildId;
    }
    if (snapshot.wasmBuildId) {
      document.documentElement.dataset.brulionWasmBuildId = snapshot.wasmBuildId;
    } else {
      delete document.documentElement.dataset.brulionWasmBuildId;
    }
    document.documentElement.dataset.brulionBuildMatched = String(snapshot.matched);
  }
}

function normalizeBaseUrl(baseUrl?: string): string {
  const raw = baseUrl ?? (typeof import.meta.env?.BASE_URL === 'string' ? import.meta.env.BASE_URL : '/');
  if (!raw) return '/';
  return raw.endsWith('/') ? raw : `${raw}/`;
}

function isRelativeSpecifier(specifier: string): boolean {
  return !specifier.startsWith('/') && !/^[a-zA-Z][a-zA-Z\d+.-]*:/.test(specifier);
}

function resolveAgainstPage(specifier: string, pageBaseUri?: string): string {
  if (!isRelativeSpecifier(specifier)) {
    return specifier;
  }
  const docBase =
    pageBaseUri ??
    (typeof document !== 'undefined' && document.baseURI ? document.baseURI : undefined) ??
    (typeof window !== 'undefined' && window.location?.href ? window.location.href : undefined);
  if (!docBase) {
    return specifier;
  }
  try {
    return new URL(specifier, docBase).href;
  } catch {
    return specifier;
  }
}

function appendQueryParam(
  specifier: string,
  key: string,
  value: string,
  opts?: { skipIfPresent?: boolean },
): string {
  const hashIdx = specifier.indexOf('#');
  const hash = hashIdx >= 0 ? specifier.slice(hashIdx) : '';
  const withoutHash = hashIdx >= 0 ? specifier.slice(0, hashIdx) : specifier;
  const queryIdx = withoutHash.indexOf('?');
  const basePath = queryIdx >= 0 ? withoutHash.slice(0, queryIdx) : withoutHash;
  const rawQuery = queryIdx >= 0 ? withoutHash.slice(queryIdx + 1) : '';
  const params = new URLSearchParams(rawQuery);
  if (opts?.skipIfPresent && params.has(key)) {
    return specifier;
  }
  params.set(key, value);
  return `${basePath}?${params.toString()}${hash}`;
}

/**
 * Resolves the runtime module specifiers checked for `wasm-pack`'s `brulion_wasm.js`.
 * Specifier strings are assembled dynamically at runtime so Rollup/Vite never emit
 * static unresolved-import warnings when `web/src/wasm/` is absent.
 *
 * When `baseUrl` is relative (e.g. `'./'` from `BRULION_BASE="./"`), specifiers are resolved
 * against the page's base URI (`document.baseURI`) so `import()` inside a Vite-bundled chunk
 * (`assets/index-*.js`) loads `<page>/wasm/brulion_wasm.js` rather than
 * `<page>/assets/wasm/brulion_wasm.js`.
 *
 * When a build identifier is active (`options.buildId` or `__BRULION_WASM_BUILD_ID__`), appends
 * `?v=<buildId>` so Service Worker and HTTP caches key the WASM pair per build.
 */
export function resolveWasmModuleSpecifiers(
  options?: Pick<WasmAutoBootOptions, 'moduleUrl' | 'baseUrl' | 'pageBaseUri' | 'buildId'>,
): string[] {
  const buildId = getFrontendWasmBuildId(options?.buildId);
  const stamp = (url: string): string =>
    buildId ? appendQueryParam(url, 'v', buildId, { skipIfPresent: true }) : url;

  if (options?.moduleUrl) {
    return [stamp(resolveAgainstPage(options.moduleUrl, options.pageBaseUri))];
  }
  const base = normalizeBaseUrl(options?.baseUrl);
  return [
    stamp(resolveAgainstPage(`${base}wasm/${WASM_ENTRY_FILENAME}`, options?.pageBaseUri)),
    stamp(resolveAgainstPage(`${base}src/wasm/${WASM_ENTRY_FILENAME}`, options?.pageBaseUri)),
  ];
}

/**
 * Derives the sibling `brulion_wasm_bg.wasm` binary URL carrying the exact query string
 * (`?v=<buildId>`, `&fresh=...`) of a versioned `brulion_wasm.js` module specifier.
 *
 * Returns `undefined` when `moduleSpecifier` carries no query parameters so `wasm-bindgen`'s
 * default `new URL('brulion_wasm_bg.wasm', import.meta.url)` remains unchanged in unversioned
 * dev/test setups.
 */
export function resolveWasmBinaryUrl(moduleSpecifier: string): string | undefined {
  const hashIdx = moduleSpecifier.indexOf('#');
  const withoutHash = hashIdx >= 0 ? moduleSpecifier.slice(0, hashIdx) : moduleSpecifier;
  const queryIdx = withoutHash.indexOf('?');
  if (queryIdx < 0) {
    return undefined;
  }
  const basePath = withoutHash.slice(0, queryIdx);
  const rawQuery = withoutHash.slice(queryIdx + 1);
  if (!rawQuery) {
    return undefined;
  }
  if (basePath.endsWith(`/${WASM_ENTRY_FILENAME}`) || basePath === WASM_ENTRY_FILENAME) {
    const wasmPath = `${basePath.slice(0, -WASM_ENTRY_FILENAME.length)}${WASM_BINARY_FILENAME}`;
    return `${wasmPath}?${rawQuery}`;
  }
  if (basePath.endsWith('.js')) {
    return `${basePath.slice(0, -3)}_bg.wasm?${rawQuery}`;
  }
  return undefined;
}

/**
 * Runtime structural guard verifying an imported module matches `wasm-pack --target web` output.
 */
export function isWasmPackModule(candidate: unknown): candidate is WasmPackModule {
  if (candidate === null || typeof candidate !== 'object') {
    return false;
  }
  const mod = candidate as Partial<WasmPackModule>;
  return typeof mod.default === 'function' && typeof mod.WasmAppShell === 'function';
}

function defaultRuntimeImport(specifier: string): Promise<unknown> {
  return import(/* @vite-ignore */ specifier);
}

function defaultIsOffline(): boolean {
  return typeof navigator !== 'undefined' && navigator.onLine === false;
}

function defaultReloadPage(): void {
  if (typeof window !== 'undefined') {
    window.location.reload();
  }
}

function getDefaultReloadGuardStorage(): BuildReloadGuardStorage | null {
  try {
    if (typeof window !== 'undefined' && window.sessionStorage) {
      return window.sessionStorage;
    }
  } catch {
    // Private browsing or blocked storage
  }
  return null;
}

function readReloadGuard(storage: BuildReloadGuardStorage | null): string | null {
  if (!storage) return null;
  try {
    return storage.getItem(WASM_BUILD_RELOAD_GUARD_KEY);
  } catch {
    return null;
  }
}

function writeReloadGuard(storage: BuildReloadGuardStorage | null, buildId: string): boolean {
  if (!storage) return false;
  try {
    storage.setItem(WASM_BUILD_RELOAD_GUARD_KEY, buildId);
    return storage.getItem(WASM_BUILD_RELOAD_GUARD_KEY) === buildId;
  } catch {
    return false;
  }
}

function clearReloadGuard(storage: BuildReloadGuardStorage | null): void {
  if (!storage) return;
  try {
    storage.removeItem(WASM_BUILD_RELOAD_GUARD_KEY);
  } catch {
    // Ignore storage errors
  }
}

function readWasmModuleBuildId(mod: WasmPackModule): string | null {
  if (typeof mod.wasm_build_id !== 'function') {
    return null;
  }
  try {
    const raw = mod.wasm_build_id();
    return typeof raw === 'string' && raw.trim() ? raw.trim() : null;
  } catch {
    return null;
  }
}

function isWasmLinkError(err: unknown): boolean {
  return typeof WebAssembly !== 'undefined' && err instanceof WebAssembly.LinkError;
}

async function bootCandidateSpecifier(
  specifier: string,
  importer: DynamicModuleImporter,
  expectedBuildId: string | undefined,
  language: string | undefined,
): Promise<{ bridge: WasmBridge; wasmBuildId: string | null }> {
  const loaded = await importer(specifier);
  if (!isWasmPackModule(loaded)) {
    throw new Error(`Module at "${specifier}" does not export a valid brulion_wasm API`);
  }

  let observedWasmBuildId: string | null = null;
  const wasmUrl = resolveWasmBinaryUrl(specifier);
  const bridge = await bootstrapWasmModule(loaded, language, {
    wasmUrl,
    onModuleInitialized: (mod) => {
      observedWasmBuildId = readWasmModuleBuildId(mod);
      if (expectedBuildId && observedWasmBuildId !== expectedBuildId) {
        throw new WasmBuildMismatchError(expectedBuildId, observedWasmBuildId, specifier);
      }
    },
  });

  return { bridge, wasmBuildId: observedWasmBuildId };
}

/**
 * Attempts to dynamically import `brulion_wasm.js`, verify its build id against the frontend's
 * expected build id, instantiate `WasmAppShell`, and install the global `WasmBridge` via
 * `bootstrapWasmModule`.
 *
 * When a build-id mismatch is detected while online:
 * 1. Retries once with a cache-busting `&fresh=<nonce>` query on both `.js` and `.wasm` URLs.
 * 2. If the mismatch persists and we have not already reloaded for this build id, activates any
 *    waiting Service Worker and reloads the page once (guarded in `sessionStorage` to prevent
 *    reload loops).
 *
 * Returns the active `WasmBridge` if already installed or booted cleanly, `undefined` if no WASM
 * bundle is available (or a one-shot reload was triggered in tests), or rejects with
 * `WasmBuildMismatchError` when a build mismatch cannot be resolved.
 */
export async function tryAutoBootWasm(options?: WasmAutoBootOptions): Promise<WasmBridge | undefined> {
  const existing = getGlobalWasmBridge();
  if (existing) {
    return existing;
  }

  const importer = options?.importer ?? defaultRuntimeImport;
  const expectedBuildId = getFrontendWasmBuildId(options?.buildId);
  const isOffline = options?.isOffline ?? defaultIsOffline;
  const activateWaitingWorker = options?.activateWaitingWorker ?? activateWaitingServiceWorker;
  const reloadPage = options?.reloadPage ?? defaultReloadPage;
  const guardStorage =
    options?.reloadGuardStorage !== undefined
      ? options.reloadGuardStorage
      : getDefaultReloadGuardStorage();
  const freshNonce = options?.freshNonce ?? (() => String(Date.now()));
  const candidates = resolveWasmModuleSpecifiers(options);
  const errors: unknown[] = [];

  for (const specifier of candidates) {
    try {
      const { bridge, wasmBuildId } = await bootCandidateSpecifier(
        specifier,
        importer,
        expectedBuildId,
        options?.language,
      );
      if (expectedBuildId) {
        clearReloadGuard(guardStorage);
      }
      recordWasmBuildHandshake({
        frontendBuildId: expectedBuildId ?? null,
        wasmBuildId,
        matched: !expectedBuildId || wasmBuildId === expectedBuildId,
        status: 'matched',
      });
      return bridge;
    } catch (err) {
      errors.push(err);
      const isMismatch =
        err instanceof WasmBuildMismatchError || (Boolean(expectedBuildId) && isWasmLinkError(err));
      if (!isMismatch || !expectedBuildId) {
        continue;
      }

      const initialMismatch =
        err instanceof WasmBuildMismatchError
          ? err
          : new WasmBuildMismatchError(expectedBuildId, null, specifier);

      if (isOffline()) {
        recordWasmBuildHandshake({
          frontendBuildId: expectedBuildId,
          wasmBuildId: initialMismatch.actualBuildId,
          matched: false,
          status: 'mismatch_offline',
        });
        options?.onUnavailable?.(errors);
        throw initialMismatch;
      }

      // Online mismatch: first attempt a cache-bypassed fresh fetch for both .js and .wasm.
      const freshSpecifier = appendQueryParam(specifier, 'fresh', freshNonce());
      let latestMismatch = initialMismatch;
      try {
        const freshResult = await bootCandidateSpecifier(
          freshSpecifier,
          importer,
          expectedBuildId,
          options?.language,
        );
        clearReloadGuard(guardStorage);
        recordWasmBuildHandshake({
          frontendBuildId: expectedBuildId,
          wasmBuildId: freshResult.wasmBuildId,
          matched: true,
          status: 'recovered_fresh',
        });
        return freshResult.bridge;
      } catch (freshErr) {
        errors.push(freshErr);
        if (freshErr instanceof WasmBuildMismatchError) {
          latestMismatch = freshErr;
        }
      }

      // Fresh fetch did not resolve the mismatch: activate waiting SW and reload at most once.
      const alreadyReloaded = readReloadGuard(guardStorage) === expectedBuildId;
      if (!alreadyReloaded && writeReloadGuard(guardStorage, expectedBuildId)) {
        recordWasmBuildHandshake({
          frontendBuildId: expectedBuildId,
          wasmBuildId: latestMismatch.actualBuildId,
          matched: false,
          status: 'reloading',
        });
        try {
          await activateWaitingWorker();
        } catch {
          // Proceed with the one-shot reload even if SW activation failed.
        }
        reloadPage();
        if (!options?.reloadPage && typeof window !== 'undefined') {
          await new Promise<void>((resolveWait) => {
            window.setTimeout(resolveWait, RELOAD_SETTLE_WAIT_MS);
          });
          throw latestMismatch;
        }
        return undefined;
      }

      recordWasmBuildHandshake({
        frontendBuildId: expectedBuildId,
        wasmBuildId: latestMismatch.actualBuildId,
        matched: false,
        status: 'mismatch',
      });
      options?.onUnavailable?.(errors);
      throw latestMismatch;
    }
  }

  options?.onUnavailable?.(errors);
  return undefined;
}

/**
 * Creates a `WasmInitHook` compatible with `window.__BRULION_INIT_WASM__` and
 * `initWebRuntime({ initWasm })`.
 */
export function createWasmAutoBootHook(options?: WasmAutoBootOptions): WasmInitHook {
  return () => tryAutoBootWasm(options);
}

/**
 * Registers the optional WASM auto-boot hook on `globalThis.__BRULION_INIT_WASM__` (or `window`)
 * without overwriting an existing custom host hook unless `force: true`.
 */
export function installWasmAutoBoot(options?: InstallWasmAutoBootOptions): WasmInitHook {
  const existing = getGlobalWasmInitHook();
  if (existing && !options?.force) {
    return existing;
  }
  const hook = createWasmAutoBootHook(options);
  if (typeof window !== 'undefined') {
    window.__BRULION_INIT_WASM__ = hook;
  } else {
    const g = globalThis as typeof globalThis & { __BRULION_INIT_WASM__?: WasmInitHook };
    g.__BRULION_INIT_WASM__ = hook;
  }
  return hook;
}
