// SPDX-License-Identifier: MIT
//
// Opt-in UI flow test harness primitives (`docs/UI-FLOW-SPEC.md` §4.1, Phase F1 Wave B):
// - Explicit opt-in boot detection (100% inert on default/production browser sessions).
// - Synchronized browser `Date` mirror over native `globalThis.Date` paired with `setWasmFixedClock`.
// - Dedicated root motion-suppression attribute (`data-flow-no-motion="true"`) independent from
//   user theme settings (`data-reduce-motion`).
// - Upfront fail-closed `VaultSnapshot` v1 validation and frozen `window.__BRULION_FLOW_HARNESS__`
//   registration lifecycle.

import {
  getGlobalWasmBridge,
  isTauriRuntime,
  setWasmFixedClock,
  setWasmPersistenceHarnessBypass,
  type DestinationKind,
  type UiLanguage,
  type WasmBridge,
} from '@/rpc';

/** Root HTML attribute enabling harness-only CSS motion suppression (`tokens.css`). */
export const FLOW_NO_MOTION_ATTR = 'data-flow-no-motion';

/** Loopback-only query parameter activating opt-in flow harness boot (`?flowHarness=1`). */
export const FLOW_HARNESS_QUERY_PARAM = 'flowHarness';

/** Global window key exposing the frozen harness controller when harness boot is opted in. */
export const FLOW_HARNESS_GLOBAL_KEY = '__BRULION_FLOW_HARNESS__';

/** Pre-boot window key allowing test drivers (`page.addInitScript`) to opt into harness mode. */
export const FLOW_HARNESS_BOOT_KEY = '__BRULION_FLOW_HARNESS_BOOT__';

/** Maximum IANA / offset time-zone length accepted by `src-wasm/src/clock.rs`. */
const MAX_ZONE_NAME_LEN = 64;

/** Expected `VaultSnapshot` schema version matching `src-wasm/src/bridge.rs::SNAPSHOT_VERSION`. */
const EXPECTED_SNAPSHOT_VERSION = 1;

export interface FixedClockMirrorState {
  utcMs: number;
  timeZone: string | null;
}

export interface FlowHarnessBootConfig {
  /** Zero CSS animations/transitions in harness mode (defaults to `true` when harness is active). */
  motionSuppressed?: boolean;
  /** Optional deterministic UTC epoch milliseconds to pin before initial app bootstrap. */
  fixedClockUtcMs?: number;
  /** Optional IANA time zone or fixed UTC offset paired with `fixedClockUtcMs`. */
  fixedClockTimeZone?: string | null;
  /** Optional opt-in flag to eagerly load the scripted ACP browser harness during harness boot. */
  enableScriptedAcp?: boolean;
}

export interface FlowResetOptions {
  /**
   * Optional deterministic UTC timestamp (ms) synchronized across `brulion-wasm`'s `BrowserClock`
   * and the browser `Date` mirror. Pass `null` to explicitly clear the fixed clock and restore
   * live native `Date` + live `BrowserClock`. Omit (`undefined`) to preserve the current clock.
   */
  clockUtcMs?: number | null;
  /** Optional IANA time zone (e.g. `'Europe/Warsaw'`, `'UTC'`) or fixed UTC offset (`'+02:00'`). */
  timeZone?: string | null;
  /** Toggle opt-in harness CSS motion suppression (`data-flow-no-motion`). Omit to preserve. */
  suppressMotion?: boolean;
  /** Optional explicit `WasmBridge` override (primarily for unit tests). */
  bridge?: WasmBridge;
}

export interface FlowResetResult {
  ok: true;
  vaultPath: string;
  language: UiLanguage;
  dark: boolean;
  /** Milliseconds spent inside `bridge.importSnapshot(snapshotJson)` (pure Rust WASM reset). */
  backendResetMs: number;
  /** Milliseconds for the full `resetForFlow` call (cleanup + import + store settle). */
  totalResetMs: number;
}

export interface FlowHarnessStateSummary {
  ready: boolean;
  vaultPath: string;
  language: UiLanguage;
  dark: boolean;
  activeDestination: DestinationKind;
  activePageId: string | null;
  tabsCount: number;
  toastsCount: number;
  activeTimersCount: number;
  jsErrorsCount: number;
  qaCoverageDestinations: number;
  flowResetEpoch: number;
}

export interface FlowHarnessHandle {
  readonly version: 1;
  readonly isActive: () => boolean;
  readonly resetForFlow: (snapshotJson: string, opts?: FlowResetOptions) => Promise<FlowResetResult>;
  readonly setFixedClock: (utcMs: number | null, timeZone?: string | null) => void;
  readonly getFixedClock: () => FixedClockMirrorState | null;
  readonly setMotionSuppressed: (suppressed: boolean) => void;
  readonly isMotionSuppressed: () => boolean;
  readonly exportSnapshot: () => string;
  readonly getStateSummary: () => FlowHarnessStateSummary;
  readonly configureScriptedAcp?: (scenario?: Record<string, unknown>) => Promise<unknown>;
  readonly resetScriptedAcp?: () => void;
  readonly dispose: () => void;
}

export interface ParsedFlowSnapshotHeader {
  version: 1;
  vaultPath: string;
  language?: UiLanguage;
}

declare global {
  interface Window {
    __BRULION_FLOW_HARNESS__?: FlowHarnessHandle;
    __BRULION_FLOW_HARNESS_BOOT__?: boolean | FlowHarnessBootConfig;
  }
}

let harnessActive = false;
let activeHandle: FlowHarnessHandle | null = null;
let originalNativeDate: DateConstructor | null = null;
let installedDateProxy: DateConstructor | null = null;
let activeDateMirror: FixedClockMirrorState | null = null;

function isLoopbackHost(hostname: string): boolean {
  const normalized = hostname.trim().toLowerCase();
  return (
    normalized === '127.0.0.1' ||
    normalized === 'localhost' ||
    normalized === '[::1]' ||
    normalized === '::1'
  );
}

/**
 * Returns whether an explicit opt-in UI flow harness boot was requested.
 *
 * Strictly returns `false` on Tauri desktop/Android runtimes and on non-loopback public web
 * origins unless an explicit pre-boot `window.__BRULION_FLOW_HARNESS_BOOT__` flag was injected
 * before app scripts ran.
 */
export function isFlowHarnessBootRequested(locationOverride?: {
  search?: string;
  hostname?: string;
}): boolean {
  if (isTauriRuntime() || typeof window === 'undefined') {
    return false;
  }
  const preBoot = window.__BRULION_FLOW_HARNESS_BOOT__;
  if (preBoot === true || (typeof preBoot === 'object' && preBoot !== null)) {
    return true;
  }
  const search = locationOverride?.search ?? window.location?.search ?? '';
  const hostname = locationOverride?.hostname ?? window.location?.hostname ?? '';
  if (!search || !isLoopbackHost(hostname)) {
    return false;
  }
  const params = new URLSearchParams(search);
  const raw = params.get(FLOW_HARNESS_QUERY_PARAM);
  return raw === '1' || raw === 'true';
}

/**
 * Parses the opt-in flow harness boot configuration when requested, or returns `null` during
 * normal/production browser boot.
 */
export function readFlowHarnessBootConfig(locationOverride?: {
  search?: string;
  hostname?: string;
}): FlowHarnessBootConfig | null {
  if (!isFlowHarnessBootRequested(locationOverride)) {
    return null;
  }
  const preBoot = typeof window !== 'undefined' ? window.__BRULION_FLOW_HARNESS_BOOT__ : undefined;
  if (typeof preBoot === 'object' && preBoot !== null) {
    const config: FlowHarnessBootConfig = {
      motionSuppressed: preBoot.motionSuppressed !== false,
    };
    if (typeof preBoot.fixedClockUtcMs === 'number') {
      config.fixedClockUtcMs = preBoot.fixedClockUtcMs;
    }
    if (preBoot.fixedClockTimeZone !== undefined) {
      config.fixedClockTimeZone = preBoot.fixedClockTimeZone;
    }
    return config;
  }
  return { motionSuppressed: true };
}

/** Whether opt-in UI flow test harness mode is currently active. Always `false` in production. */
export function isFlowHarnessActive(): boolean {
  return harnessActive;
}

/** Explicitly enables or disables opt-in flow harness mode. */
export function setFlowHarnessActive(active: boolean): void {
  harnessActive = Boolean(active);
}

/** Throws an explicit error when a harness-only operation is invoked outside harness mode. */
export function assertFlowHarnessActive(operation: string): void {
  if (!harnessActive) {
    throw new Error(
      `${operation} is only available when the UI flow test harness is explicitly enabled`,
    );
  }
}

/**
 * Validates fixed-clock arguments upfront using the same rules as `src-wasm/src/clock.rs` and
 * `setWasmFixedClock` so malformed inputs fail before mutating either WASM or browser `Date`.
 */
export function validateFixedClockInputs(
  utcMs: number | null,
  timeZone: string | null = null,
): void {
  if (utcMs === null) {
    if (timeZone !== null && timeZone !== undefined) {
      throw new Error('Cannot set a fixed time zone without a fixed UTC timestamp');
    }
    return;
  }
  if (typeof utcMs !== 'number' || !Number.isFinite(utcMs) || !Number.isSafeInteger(utcMs)) {
    throw new RangeError(`Invalid fixed clock UTC timestamp: ${String(utcMs)}`);
  }
  if (timeZone !== null && timeZone !== undefined) {
    if (
      typeof timeZone !== 'string' ||
      timeZone.length === 0 ||
      timeZone.trim() !== timeZone ||
      timeZone.length > MAX_ZONE_NAME_LEN ||
      !/^[\x20-\x7e]+$/.test(timeZone)
    ) {
      throw new TypeError(`Invalid fixed clock time zone: ${String(timeZone)}`);
    }
  }
}

function assignGlobalDate(ctor: DateConstructor): void {
  globalThis.Date = ctor;
  if (typeof window !== 'undefined' && (window as unknown) !== (globalThis as unknown)) {
    window.Date = ctor;
  }
}

/**
 * Installs (or updates) an opt-in browser `Date` mirror pinned to `utcMs`.
 *
 * - `Date.now()` returns `utcMs`.
 * - `new Date()` (0 args) constructs a genuine native `Date` instance pinned to `utcMs`.
 * - `Date()` (called without `new`) returns the string for `utcMs`.
 * - Explicit `new Date(arg, ...)`, `Date.parse(...)`, and `Date.UTC(...)` delegate untouched to
 *   the native `Date` constructor.
 * - Never touches `globalThis.Date` unless explicitly called.
 */
export function installFixedDateMirror(utcMs: number, timeZone: string | null = null): void {
  validateFixedClockInputs(utcMs, timeZone);
  const nextState: FixedClockMirrorState = { utcMs, timeZone: timeZone ?? null };
  activeDateMirror = nextState;

  if (installedDateProxy !== null) {
    return;
  }

  const nativeDate = globalThis.Date;
  originalNativeDate = nativeDate;

  const proxy: DateConstructor = new Proxy(nativeDate, {
    get(target: DateConstructor, prop: string | symbol): unknown {
      if (prop === 'now') {
        return () => (activeDateMirror ? activeDateMirror.utcMs : target.now());
      }
      return Reflect.get(target, prop, target);
    },
    construct(target: DateConstructor, args: unknown[], newTarget: Function): Date {
      const resolvedNewTarget: Function = newTarget === proxy ? target : newTarget;
      if (args.length === 0 && activeDateMirror !== null) {
        return Reflect.construct(target, [activeDateMirror.utcMs], resolvedNewTarget) as Date;
      }
      return Reflect.construct(target, args, resolvedNewTarget) as Date;
    },
    apply(target: DateConstructor, _thisArg: unknown, _args: unknown[]): string {
      if (activeDateMirror !== null) {
        return new target(activeDateMirror.utcMs).toString();
      }
      return target();
    },
  });

  installedDateProxy = proxy;
  assignGlobalDate(proxy);
}

/**
 * Restores the exact original native `globalThis.Date` constructor reference and clears the
 * active browser `Date` mirror state. Safe and idempotent when no mirror is installed.
 */
export function clearFixedDateMirror(): void {
  activeDateMirror = null;
  if (originalNativeDate !== null) {
    const nativeDate = originalNativeDate;
    originalNativeDate = null;
    installedDateProxy = null;
    assignGlobalDate(nativeDate);
  }
}

/** Returns a snapshot of the active browser `Date` mirror, or `null` when live native `Date` is active. */
export function getFixedDateMirror(): FixedClockMirrorState | null {
  return activeDateMirror ? { ...activeDateMirror } : null;
}

/**
 * Synchronized harness clock control: updates BOTH `brulion-wasm`'s `BrowserClock` and the browser
 * `Date` mirror atomically.
 *
 * Calls `setWasmFixedClock` first so any bridge/Rust validation error leaves `globalThis.Date`
 * completely unchanged. Passing `utcMs = null` clears both WASM and browser overrides and restores
 * the exact original native `Date` constructor.
 */
export function setFlowFixedClock(
  utcMs: number | null,
  timeZone: string | null = null,
  bridge?: WasmBridge,
): void {
  assertFlowHarnessActive('setFlowFixedClock');
  validateFixedClockInputs(utcMs, timeZone);
  setWasmFixedClock(utcMs, timeZone ?? null, bridge);
  if (utcMs === null) {
    clearFixedDateMirror();
  } else {
    installFixedDateMirror(utcMs, timeZone ?? null);
  }
}

/**
 * Toggles the opt-in harness CSS motion-suppression root attribute (`data-flow-no-motion="true"`).
 * Kept separate from user `data-reduce-motion` so theme updates never overwrite harness settings.
 */
export function setFlowMotionSuppressed(suppressed: boolean): void {
  if (typeof document === 'undefined' || !document.documentElement) {
    return;
  }
  if (suppressed) {
    document.documentElement.setAttribute(FLOW_NO_MOTION_ATTR, 'true');
  } else {
    document.documentElement.removeAttribute(FLOW_NO_MOTION_ATTR);
  }
}

/** Returns whether opt-in harness CSS motion suppression is currently enabled on `:root`. */
export function isFlowMotionSuppressed(): boolean {
  if (typeof document === 'undefined' || !document.documentElement) {
    return false;
  }
  return document.documentElement.getAttribute(FLOW_NO_MOTION_ATTR) === 'true';
}

/**
 * Upfront structural validation of a `VaultSnapshot` v1 JSON payload before mutating live store
 * state. Rejects empty strings, invalid JSON, non-objects, unsupported versions, and malformed
 * `files` / `vaultPath` fields with explicit errors.
 */
export function parseAndValidateFlowSnapshot(snapshotJson: string): ParsedFlowSnapshotHeader {
  if (typeof snapshotJson !== 'string' || snapshotJson.trim().length === 0) {
    throw new TypeError('resetForFlow requires a non-empty VaultSnapshot JSON string');
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(snapshotJson);
  } catch (err) {
    const detail = err instanceof Error ? err.message : String(err);
    throw new SyntaxError(`Invalid VaultSnapshot JSON: ${detail}`);
  }
  if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
    throw new TypeError('Invalid VaultSnapshot: expected a JSON object');
  }
  const record = parsed as Record<string, unknown>;
  if (record.version !== EXPECTED_SNAPSHOT_VERSION) {
    throw new RangeError(
      `Unsupported VaultSnapshot version: ${String(record.version)} (expected ${EXPECTED_SNAPSHOT_VERSION})`,
    );
  }
  if (typeof record.vaultPath !== 'string') {
    throw new TypeError('Invalid VaultSnapshot: vaultPath must be a string');
  }
  if (typeof record.files !== 'object' || record.files === null || Array.isArray(record.files)) {
    throw new TypeError('Invalid VaultSnapshot: files must be a non-null object');
  }

  let language: UiLanguage | undefined;
  if (typeof record.settings === 'object' && record.settings !== null && !Array.isArray(record.settings)) {
    const rawLang = (record.settings as Record<string, unknown>).language;
    if (rawLang === 'pl' || rawLang === 'en' || rawLang === 'de') {
      language = rawLang;
    }
  }

  return {
    version: EXPECTED_SNAPSHOT_VERSION,
    vaultPath: record.vaultPath,
    language,
  };
}

/**
 * Pre-runtime initialization invoked by `main.tsx` ONLY when `readFlowHarnessBootConfig()` returns
 * a non-null opt-in harness config. Activates harness mode, enables IndexedDB persistence bypass
 * before `initWebRuntime()`, applies opt-in motion suppression, and mirrors a pre-boot fixed clock
 * if configured.
 */
export function prepareFlowHarnessBoot(config: FlowHarnessBootConfig): void {
  setFlowHarnessActive(true);
  setWasmPersistenceHarnessBypass(true);
  if (config.motionSuppressed !== false) {
    setFlowMotionSuppressed(true);
  }
  if (typeof config.fixedClockUtcMs === 'number') {
    installFixedDateMirror(config.fixedClockUtcMs, config.fixedClockTimeZone ?? null);
  }
}

/** Registers the frozen `window.__BRULION_FLOW_HARNESS__` handle in harness mode. */
export function installFlowHarnessHandle(handle: FlowHarnessHandle): FlowHarnessHandle {
  const frozen = Object.freeze(handle);
  activeHandle = frozen;
  if (typeof window !== 'undefined') {
    window.__BRULION_FLOW_HARNESS__ = frozen;
  }
  return frozen;
}

/** Removes the registered `window.__BRULION_FLOW_HARNESS__` handle. */
export function uninstallFlowHarnessHandle(): void {
  activeHandle = null;
  if (typeof window !== 'undefined') {
    delete window.__BRULION_FLOW_HARNESS__;
  }
}

/** Returns the active `FlowHarnessHandle`, or `null` when harness mode is inactive. */
export function getFlowHarnessHandle(): FlowHarnessHandle | null {
  return activeHandle;
}

/**
 * Lazily loads and configures the opt-in scripted ACP browser harness ONLY when flow harness mode
 * is active. Dynamically imported so production bundles never evaluate `scriptedAcpHarness.ts`.
 */
export async function configureScriptedAcpForFlowHarness(
  scenario?: Record<string, unknown>,
): Promise<unknown> {
  assertFlowHarnessActive('configureScriptedAcpForFlowHarness');
  const mod = await import('../rpc/scriptedAcpHarness');
  const controller = mod.installGlobalScriptedAcpHarness(
    scenario as Parameters<typeof mod.installGlobalScriptedAcpHarness>[0],
  );
  return controller.getThreadSession(
    typeof scenario?.threadId === 'string' && scenario.threadId.length > 0
      ? scenario.threadId
      : 'acp-flow-thread',
  );
}

/** Resets the active scripted ACP harness if present; no-op when inactive. */
export function resetScriptedAcpForFlowHarness(): void {
  if (typeof window === 'undefined') return;
  const ctrl = (
    window as Window & { __BRULION_SCRIPTED_ACP__?: { reset?: () => void } }
  ).__BRULION_SCRIPTED_ACP__;
  ctrl?.reset?.();
}

/** Tears down all harness overrides (Date mirror, motion flag, persistence bypass, scripted ACP, WASM clock, global handle). */
export function teardownFlowHarnessRuntime(): void {
  if (typeof window !== 'undefined') {
    const ctrl = (
      window as Window & { __BRULION_SCRIPTED_ACP__?: { dispose?: () => void } }
    ).__BRULION_SCRIPTED_ACP__;
    ctrl?.dispose?.();
  }
  clearFixedDateMirror();
  setFlowMotionSuppressed(false);
  setWasmPersistenceHarnessBypass(false);
  setFlowHarnessActive(false);
  uninstallFlowHarnessHandle();
  const bridge = getGlobalWasmBridge();
  if (bridge && typeof bridge.setFixedClock === 'function') {
    try {
      bridge.setFixedClock(null, null);
    } catch (err) {
      console.warn('[brulion-flow-harness] failed to clear WASM fixed clock during teardown:', err);
    }
  }
}
