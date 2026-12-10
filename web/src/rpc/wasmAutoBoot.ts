/**
 * Optional runtime auto-boot helper for the `wasm-pack --target web` bundle generated from
 * `src-wasm/` (`npm run wasm:build` -> `web/src/wasm/brulion_wasm.js` + `brulion_wasm_bg.wasm`).
 *
 * Uses a runtime-constructed dynamic import specifier with `@vite-ignore` so standard Vite builds
 * (desktop Tauri v2, Android WebView, and preview builds where `web/src/wasm/` is not generated)
 * succeed with zero bundler errors and zero warnings, while browser WASM deployments can boot
 * `brulion_wasm` automatically on demand and fall back cleanly to the mock transport if absent.
 */

import { getGlobalWasmBridge, getGlobalWasmInitHook, type WasmBridge, type WasmInitHook } from './transports/wasm';
import { bootstrapWasmModule, type WasmPackModule } from './wasmLoader';

export type DynamicModuleImporter = (specifier: string) => Promise<unknown>;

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
  /** Optional UI language passed to `new WasmAppShell(language)`. */
  language?: string;
  /** Custom dynamic importer for tests or custom module loaders. */
  importer?: DynamicModuleImporter;
  /** Optional diagnostic callback invoked when no WASM module could be booted. */
  onUnavailable?: (errors: unknown[]) => void;
}

export interface InstallWasmAutoBootOptions extends WasmAutoBootOptions {
  /** Overwrite an already-registered `window.__BRULION_INIT_WASM__` hook. Default: `false`. */
  force?: boolean;
}

const WASM_ENTRY_FILENAME = ['brulion', 'wasm.js'].join('_');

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

/**
 * Resolves the runtime module specifiers checked for `wasm-pack`'s `brulion_wasm.js`.
 * Specifier strings are assembled dynamically at runtime so Rollup/Vite never emit
 * static unresolved-import warnings when `web/src/wasm/` is absent.
 *
 * When `baseUrl` is relative (e.g. `'./'` from `BRULION_BASE="./"`), specifiers are resolved
 * against the page's base URI (`document.baseURI`) so `import()` inside a Vite-bundled chunk
 * (`assets/index-*.js`) loads `<page>/wasm/brulion_wasm.js` rather than
 * `<page>/assets/wasm/brulion_wasm.js`.
 */
export function resolveWasmModuleSpecifiers(
  options?: Pick<WasmAutoBootOptions, 'moduleUrl' | 'baseUrl' | 'pageBaseUri'>,
): string[] {
  if (options?.moduleUrl) {
    return [resolveAgainstPage(options.moduleUrl, options.pageBaseUri)];
  }
  const base = normalizeBaseUrl(options?.baseUrl);
  return [
    resolveAgainstPage(`${base}wasm/${WASM_ENTRY_FILENAME}`, options?.pageBaseUri),
    resolveAgainstPage(`${base}src/wasm/${WASM_ENTRY_FILENAME}`, options?.pageBaseUri),
  ];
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

/**
 * Attempts to dynamically import `brulion_wasm.js`, instantiate `WasmAppShell`, and install
 * the global `WasmBridge` via `bootstrapWasmModule`.
 *
 * Returns the active `WasmBridge` if already installed or booted cleanly, or `undefined`
 * if no WASM bundle is available (allowing `initWebRuntime()` to fall back to mock mode).
 */
export async function tryAutoBootWasm(options?: WasmAutoBootOptions): Promise<WasmBridge | undefined> {
  const existing = getGlobalWasmBridge();
  if (existing) {
    return existing;
  }

  const importer = options?.importer ?? defaultRuntimeImport;
  const candidates = resolveWasmModuleSpecifiers(options);
  const errors: unknown[] = [];

  for (const specifier of candidates) {
    try {
      const loaded = await importer(specifier);
      if (!isWasmPackModule(loaded)) {
        errors.push(new Error(`Module at "${specifier}" does not export a valid brulion_wasm API`));
        continue;
      }
      return await bootstrapWasmModule(loaded, options?.language);
    } catch (err) {
      errors.push(err);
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
