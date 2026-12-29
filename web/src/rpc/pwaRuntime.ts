/**
 * Browser / WASM Progressive Web App (PWA) runtime and Web Notifications sink
 * (`wasmnotifiersink.cpp` parity).
 *
 * Safe no-op inside native Tauri (desktop/Android) and headless jsdom tests.
 */

import type { BrulionClient } from './client';
import { isTauriRuntime } from './transports/tauri';

export type WebNotificationPermission = 'granted' | 'default' | 'denied' | 'unsupported';
export type PwaCacheState = 'ready' | 'pending' | 'none' | 'unsupported';

export interface PwaState {
  supported: boolean;
  installed: boolean;
  canInstall: boolean;
  offline: boolean;
  cacheState: PwaCacheState;
  cacheReady: boolean;
  cachedAt: string | undefined;
  cacheSize: string | undefined;
  updateWaiting: boolean;
  /** Persistent dismiss for the install prompt banner (`localStorage`). */
  dismissedInstall: boolean;
  /** Session-only dismiss for the update-ready banner (in-memory only). */
  dismissedUpdate: boolean;
  /** Back-compat alias equal to `dismissedInstall`. */
  dismissedBanner: boolean;
  notificationPermission: WebNotificationPermission;
  notificationsEnabled: boolean;
}

export interface PwaActionOutcome {
  ok: boolean;
  updateAvailable?: boolean;
  error?: string;
}

interface BeforeInstallPromptEvent extends Event {
  prompt: () => Promise<void>;
  userChoice: Promise<{ outcome: 'accepted' | 'dismissed'; platform: string }>;
}

const NOTIFY_PREF_KEY = 'brulion:web-notifications-enabled';
const DISMISS_INSTALL_KEY = 'brulion:pwa-install-dismissed';
const CACHED_AT_KEY = 'brulion:pwa-cached-at';

function isJsdomEnvironment(): boolean {
  return typeof navigator !== 'undefined' && /\bjsdom\b/i.test(navigator.userAgent || '');
}

function readNotificationPermission(): WebNotificationPermission {
  if (typeof window === 'undefined' || typeof Notification === 'undefined') {
    return 'unsupported';
  }
  const p = Notification.permission;
  if (p === 'granted' || p === 'denied' || p === 'default') return p;
  return 'unsupported';
}

function readStandaloneInstalled(): boolean {
  if (typeof window === 'undefined') return false;
  const nav = navigator as Navigator & { standalone?: boolean };
  if (nav.standalone === true) return true;
  if (typeof window.matchMedia === 'function') {
    return window.matchMedia('(display-mode: standalone)').matches;
  }
  return false;
}

function readBoolPref(key: string): boolean {
  try {
    return typeof localStorage !== 'undefined' && localStorage.getItem(key) === '1';
  } catch {
    return false;
  }
}

function writeBoolPref(key: string, val: boolean): void {
  try {
    if (typeof localStorage !== 'undefined') {
      if (val) localStorage.setItem(key, '1');
      else localStorage.removeItem(key);
    }
  } catch {
    // Ignore storage quota / private mode failures
  }
}

function readStringPref(key: string): string | undefined {
  try {
    if (typeof localStorage === 'undefined') return undefined;
    const raw = localStorage.getItem(key);
    return raw && raw.length > 0 ? raw : undefined;
  } catch {
    return undefined;
  }
}

function writeStringPref(key: string, val: string | undefined): void {
  try {
    if (typeof localStorage === 'undefined') return;
    if (val) localStorage.setItem(key, val);
    else localStorage.removeItem(key);
  } catch {
    // Ignore
  }
}

function formatByteSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 KB';
  if (bytes < 1024 * 1024) {
    return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function formatNowTime(): string {
  try {
    return new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  } catch {
    return new Date().toISOString().slice(11, 16);
  }
}

async function measureCacheSize(): Promise<string | undefined> {
  try {
    if (typeof navigator !== 'undefined' && navigator.storage?.estimate) {
      const est = await navigator.storage.estimate();
      if (typeof est.usage === 'number' && est.usage > 0) {
        return formatByteSize(est.usage);
      }
    }
  } catch {
    // Fallback below
  }
  return undefined;
}

let deferredInstallPrompt: BeforeInstallPromptEvent | null = null;
let swRegistration: ServiceWorkerRegistration | null = null;
let runtimeInitialized = false;
const listeners = new Set<(state: PwaState) => void>();
const installedListeners = new Set<() => void>();

function detectSwSupported(): boolean {
  return (
    !isTauriRuntime() &&
    typeof window !== 'undefined' &&
    typeof navigator !== 'undefined' &&
    'serviceWorker' in navigator
  );
}

function makeInitialState(): PwaState {
  const supported = detectSwSupported();
  const dismissedInstall = readBoolPref(DISMISS_INSTALL_KEY);
  return {
    supported,
    installed: readStandaloneInstalled(),
    canInstall: false,
    offline: typeof navigator !== 'undefined' ? navigator.onLine === false : false,
    cacheState: supported ? 'none' : 'unsupported',
    cacheReady: false,
    cachedAt: readStringPref(CACHED_AT_KEY),
    cacheSize: undefined,
    updateWaiting: false,
    dismissedInstall,
    dismissedUpdate: false,
    dismissedBanner: dismissedInstall,
    notificationPermission: readNotificationPermission(),
    notificationsEnabled: readBoolPref(NOTIFY_PREF_KEY),
  };
}

let currentState: PwaState = makeInitialState();

function setState(patch: Partial<PwaState>): void {
  const next: PwaState = { ...currentState, ...patch };
  if (patch.cacheState !== undefined && patch.cacheReady === undefined) {
    next.cacheReady = patch.cacheState === 'ready';
  } else if (patch.cacheReady !== undefined && patch.cacheState === undefined) {
    next.cacheState = patch.cacheReady ? 'ready' : next.supported ? 'none' : 'unsupported';
  }
  if (patch.dismissedInstall !== undefined) {
    next.dismissedBanner = patch.dismissedInstall;
  } else if (patch.dismissedBanner !== undefined) {
    next.dismissedInstall = patch.dismissedBanner;
  }
  currentState = next;
  for (const listener of listeners) {
    listener(currentState);
  }
}

export function getPwaState(): PwaState {
  return currentState;
}

export function subscribePwaState(listener: (state: PwaState) => void): () => void {
  listeners.add(listener);
  listener(currentState);
  return () => {
    listeners.delete(listener);
  };
}

export function subscribePwaInstalled(listener: () => void): () => void {
  installedListeners.add(listener);
  return () => {
    installedListeners.delete(listener);
  };
}

function notifyInstalled(): void {
  for (const listener of installedListeners) {
    listener();
  }
}

async function markCacheReady(): Promise<void> {
  const stamp = formatNowTime();
  writeStringPref(CACHED_AT_KEY, stamp);
  const size = await measureCacheSize();
  setState({
    cacheState: 'ready',
    cacheReady: true,
    cachedAt: stamp,
    ...(size ? { cacheSize: size } : {}),
  });
}

/**
 * Registers the offline Service Worker (`sw.js`), listens for `beforeinstallprompt`,
 * `appinstalled`, `online`/`offline`, and Service Worker updates.
 */
export function initPwaRuntime(): () => void {
  if (isTauriRuntime() || typeof window === 'undefined' || runtimeInitialized) {
    return () => {};
  }
  runtimeInitialized = true;

  const onOnline = () => setState({ offline: false });
  const onOffline = () => setState({ offline: true });
  const onBeforeInstall = (ev: Event) => {
    ev.preventDefault();
    deferredInstallPrompt = ev as BeforeInstallPromptEvent;
    setState({ canInstall: true });
  };
  const onAppInstalled = () => {
    deferredInstallPrompt = null;
    setState({ installed: true, canInstall: false });
    notifyInstalled();
  };

  window.addEventListener('online', onOnline);
  window.addEventListener('offline', onOffline);
  window.addEventListener('beforeinstallprompt', onBeforeInstall);
  window.addEventListener('appinstalled', onAppInstalled);

  if (
    !isJsdomEnvironment() &&
    typeof navigator !== 'undefined' &&
    'serviceWorker' in navigator
  ) {
    setState({ supported: true, cacheState: 'pending' });
    const swUrl = new URL('sw.js', document.baseURI || window.location.href).href;
    void navigator.serviceWorker
      .register(swUrl)
      .then((reg) => {
        swRegistration = reg;
        const active = Boolean(reg.active);
        setState({
          supported: true,
          cacheState: active ? 'ready' : reg.installing ? 'pending' : 'none',
          cacheReady: active,
          updateWaiting: Boolean(reg.waiting),
        });
        if (active) {
          void measureCacheSize().then((size) => {
            if (size) setState({ cacheSize: size });
          });
        }
        reg.addEventListener('updatefound', () => {
          const worker = reg.installing;
          if (!worker) return;
          if (!reg.active) setState({ cacheState: 'pending' });
          worker.addEventListener('statechange', () => {
            if (worker.state === 'installed') {
              if (navigator.serviceWorker.controller) {
                setState({ updateWaiting: true, dismissedUpdate: false });
              } else {
                void markCacheReady();
              }
            }
          });
        });
      })
      .catch(() => {
        setState({ supported: false, cacheState: 'unsupported', cacheReady: false });
      });
  }

  return () => {
    window.removeEventListener('online', onOnline);
    window.removeEventListener('offline', onOffline);
    window.removeEventListener('beforeinstallprompt', onBeforeInstall);
    window.removeEventListener('appinstalled', onAppInstalled);
    runtimeInitialized = false;
  };
}

export async function promptPwaInstall(): Promise<'accepted' | 'dismissed' | 'unavailable'> {
  if (!deferredInstallPrompt) return 'unavailable';
  const promptEv = deferredInstallPrompt;
  deferredInstallPrompt = null;
  await promptEv.prompt();
  const choice = await promptEv.userChoice;
  const accepted = choice.outcome === 'accepted';
  setState({
    canInstall: false,
    installed: accepted,
  });
  if (accepted) {
    notifyInstalled();
  }
  return choice.outcome;
}

export function dismissPwaBanner(variant: 'update' | 'install' = 'install'): void {
  if (variant === 'update') {
    // Session-only dismiss: StatusBar pill remains as the return path.
    setState({ dismissedUpdate: true });
    return;
  }
  writeBoolPref(DISMISS_INSTALL_KEY, true);
  setState({ dismissedInstall: true, dismissedBanner: true });
}

export async function checkPwaUpdate(): Promise<PwaActionOutcome> {
  if (!swRegistration) {
    return { ok: true, updateAvailable: currentState.updateWaiting };
  }
  try {
    await swRegistration.update();
    const waiting = Boolean(swRegistration.waiting);
    if (waiting) {
      setState({ updateWaiting: true, dismissedUpdate: false });
    }
    return { ok: true, updateAvailable: waiting };
  } catch (err) {
    return {
      ok: false,
      updateAvailable: false,
      error: err instanceof Error ? err.message : String(err),
    };
  }
}

export function applyPwaUpdate(): void {
  if (swRegistration?.waiting) {
    swRegistration.waiting.postMessage({ type: 'SKIP_WAITING' });
  }
  setState({ updateWaiting: false, dismissedUpdate: false });
  if (typeof window !== 'undefined' && !isJsdomEnvironment()) {
    window.location.reload();
  }
}

export interface ActivateWaitingServiceWorkerOptions {
  /** Maximum milliseconds to wait for an installing worker or `controllerchange`. Default: `3000`. */
  timeoutMs?: number;
  /** Clear `brulion-pwa-*` caches when no waiting worker exists to replace them. Default: `true`. */
  clearCachesIfNoWaiting?: boolean;
}

function waitForInstalledWorker(worker: ServiceWorker, timeoutMs: number): Promise<boolean> {
  if (worker.state === 'installed' || worker.state === 'activated') {
    return Promise.resolve(true);
  }
  if (worker.state === 'redundant') {
    return Promise.resolve(false);
  }
  return new Promise((resolve) => {
    let settled = false;
    const finish = (ok: boolean) => {
      if (settled) return;
      settled = true;
      window.clearTimeout(timer);
      worker.removeEventListener('statechange', onStateChange);
      resolve(ok);
    };
    const onStateChange = () => {
      if (worker.state === 'installed' || worker.state === 'activated') {
        finish(true);
      } else if (worker.state === 'redundant') {
        finish(false);
      }
    };
    const timer = window.setTimeout(() => finish(false), timeoutMs);
    worker.addEventListener('statechange', onStateChange);
  });
}

function waitForControllerChange(timeoutMs: number): Promise<void> {
  return new Promise((resolve) => {
    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      window.clearTimeout(timer);
      navigator.serviceWorker.removeEventListener('controllerchange', finish);
      resolve();
    };
    const timer = window.setTimeout(finish, timeoutMs);
    navigator.serviceWorker.addEventListener('controllerchange', finish, { once: true });
  });
}

/**
 * Checks for an updated Service Worker, activates any waiting worker via `SKIP_WAITING`,
 * and waits briefly for it to take control (`controllerchange`). Used during WASM build-id
 * mismatch recovery before a one-shot reload.
 */
export async function activateWaitingServiceWorker(
  options?: ActivateWaitingServiceWorkerOptions,
): Promise<boolean> {
  const timeoutMs = options?.timeoutMs ?? 3000;
  const clearCachesIfNoWaiting = options?.clearCachesIfNoWaiting ?? true;

  if (!detectSwSupported() || isJsdomEnvironment()) {
    return false;
  }

  let reg: ServiceWorkerRegistration | null = swRegistration;
  if (!reg) {
    try {
      reg = (await navigator.serviceWorker.getRegistration()) ?? null;
      if (reg) {
        swRegistration = reg;
      }
    } catch {
      reg = null;
    }
  }

  if (reg) {
    try {
      await reg.update();
    } catch {
      // Ignore update errors (e.g. transient network failure) and inspect existing workers.
    }

    let waiting = reg.waiting;
    if (!waiting && reg.installing) {
      await waitForInstalledWorker(reg.installing, timeoutMs);
      waiting = reg.waiting;
    }

    if (waiting) {
      const controllerChanged = waitForControllerChange(timeoutMs);
      waiting.postMessage({ type: 'SKIP_WAITING' });
      await controllerChanged;
      setState({ updateWaiting: false, dismissedUpdate: false });
      return true;
    }
  }

  if (clearCachesIfNoWaiting && typeof caches !== 'undefined') {
    try {
      const keys = await caches.keys();
      await Promise.all(
        keys.filter((key) => key.startsWith('brulion-pwa-')).map((key) => caches.delete(key)),
      );
    } catch {
      // Best-effort cache cleanup
    }
  }
  return false;
}

export async function refreshPwaCache(): Promise<PwaActionOutcome> {
  if (!currentState.supported && typeof caches === 'undefined') {
    return { ok: false, error: 'Offline cache is not supported in this browser.' };
  }
  try {
    setState({ cacheState: 'pending' });
    if (swRegistration?.active) {
      swRegistration.active.postMessage({ type: 'CLEAR_CACHES' });
    }
    if (typeof caches !== 'undefined') {
      const keys = await caches.keys();
      await Promise.all(keys.map((k) => caches.delete(k)));
    }
    if (swRegistration) {
      await swRegistration.update();
    }
    await markCacheReady();
    return { ok: true };
  } catch (err) {
    setState({ cacheState: currentState.supported ? 'none' : 'unsupported' });
    return {
      ok: false,
      error: err instanceof Error ? err.message : String(err),
    };
  }
}

/* -------------------------------------------------------------------------- */
/* Web Notifications Sink (`wasmnotifiersink.cpp` parity)                     */
/* -------------------------------------------------------------------------- */

export function getWebNotificationPermission(): WebNotificationPermission {
  const perm = readNotificationPermission();
  if (perm !== currentState.notificationPermission) {
    setState({ notificationPermission: perm });
  }
  return perm;
}

export async function requestWebNotificationPermission(): Promise<WebNotificationPermission> {
  if (typeof window === 'undefined' || typeof Notification === 'undefined') {
    setState({ notificationPermission: 'unsupported', notificationsEnabled: false });
    return 'unsupported';
  }
  try {
    const result = await Notification.requestPermission();
    const perm: WebNotificationPermission =
      result === 'granted' || result === 'denied' || result === 'default' ? result : 'unsupported';
    const enabled = perm === 'granted';
    writeBoolPref(NOTIFY_PREF_KEY, enabled);
    setState({ notificationPermission: perm, notificationsEnabled: enabled });
    return perm;
  } catch {
    return readNotificationPermission();
  }
}

export function setWebNotificationsEnabled(enabled: boolean): void {
  writeBoolPref(NOTIFY_PREF_KEY, enabled);
  setState({ notificationsEnabled: enabled });
}

export async function sendWebNotification(opts: {
  title: string;
  body?: string;
  tag?: string;
  url?: string;
}): Promise<boolean> {
  if (typeof window === 'undefined' || typeof Notification === 'undefined') {
    return false;
  }
  if (Notification.permission !== 'granted') {
    return false;
  }
  try {
    if (swRegistration && typeof swRegistration.showNotification === 'function') {
      await swRegistration.showNotification(opts.title, {
        body: opts.body,
        tag: opts.tag,
        icon: 'icons/icon-192.png',
        data: { url: opts.url ?? './' },
      });
      return true;
    }
    const n = new Notification(opts.title, {
      body: opts.body,
      tag: opts.tag,
      icon: 'icons/icon-192.png',
    });
    n.onclick = () => {
      window.focus();
      n.close();
    };
    return true;
  } catch {
    return false;
  }
}

/** Formats a Date as local wall-clock YYYY-MM-DD (never UTC toISOString). */
export function formatLocalIsoDate(date: Date): string {
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
}

/**
 * Browser reminder watcher (`wasmnotifiersink.cpp` parity).
 * Polls `calendar.range` when running outside Tauri with Web Notifications enabled,
 * firing browser notifications for newly due reminders & alarms.
 */
export function startWebReminderWatcher(
  client: BrulionClient,
  intervalMs = 30_000,
): () => void {
  if (isTauriRuntime() || typeof window === 'undefined' || isJsdomEnvironment()) {
    return () => {};
  }
  const firedIds = new Set<string>();
  let disposed = false;

  const tick = async () => {
    if (disposed || !currentState.notificationsEnabled) return;
    if (readNotificationPermission() !== 'granted') return;
    try {
      const lockBefore = (await client.call('lock.status', {})) as { locked?: boolean } | null;
      if (lockBefore?.locked) return;
      const now = new Date();
      const todayIso = formatLocalIsoDate(now);
      const hhmm = `${String(now.getHours()).padStart(2, '0')}:${String(now.getMinutes()).padStart(2, '0')}`;
      const res = await client.call('calendar.range', { start: todayIso, end: todayIso });
      for (const item of res.items) {
        if ((item.kind !== 'reminder' && item.kind !== 'alarm') || item.done || !item.time) {
          continue;
        }
        const key = `${item.id}@${item.date}T${item.time}`;
        if (firedIds.has(key)) continue;
        if (item.date === todayIso && item.time <= hhmm) {
          const lockAtSend = (await client.call('lock.status', {})) as { locked?: boolean } | null;
          if (lockAtSend?.locked) return;
          firedIds.add(key);
          await sendWebNotification({
            title: item.title,
            body: `${item.date} ${item.time}`,
            tag: key,
          });
        }
      }
    } catch {
      // Ignore transient RPC errors while vault is loading
    }
  };

  void tick();
  const handle = window.setInterval(() => {
    void tick();
  }, intervalMs);

  return () => {
    disposed = true;
    window.clearInterval(handle);
  };
}

/** Test-only helper to reset module-level PWA state cleanly between Vitest tests. */
export function __resetPwaRuntimeForTests(patch?: Partial<PwaState>): void {
  deferredInstallPrompt = null;
  swRegistration = null;
  runtimeInitialized = false;
  const cacheReady = patch?.cacheReady ?? false;
  const supported = patch?.supported ?? true;
  const cacheState: PwaCacheState =
    patch?.cacheState ?? (cacheReady ? 'ready' : supported ? 'none' : 'unsupported');
  const dismissedInstall = patch?.dismissedInstall ?? patch?.dismissedBanner ?? false;
  currentState = {
    supported,
    installed: false,
    canInstall: false,
    offline: false,
    cacheState,
    cacheReady: cacheState === 'ready',
    cachedAt: undefined,
    cacheSize: undefined,
    updateWaiting: false,
    dismissedInstall,
    dismissedUpdate: false,
    dismissedBanner: dismissedInstall,
    notificationPermission: readNotificationPermission(),
    notificationsEnabled: false,
    ...patch,
  };
  for (const listener of listeners) {
    listener(currentState);
  }
}
