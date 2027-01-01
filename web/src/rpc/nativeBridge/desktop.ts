import { emitTo, listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { ShellEvent, ToastTone } from '../protocol';
import { isTauriRuntime, TAURI_EVENT_CHANNEL } from '../transports/tauri';
import { invokeTyped } from './internal';
import { safeUnlisten } from './runtime';

export const CLOSE_TO_TRAY_STORAGE_KEY = 'brulion.closeToTray';

/**
 * Reads the persisted desktop close-to-tray preference (defaults to `true`, matching Rust).
 */
export function getStoredCloseToTray(): boolean {
  try {
    if (typeof window === 'undefined' || !window.localStorage) {
      return true;
    }
    const raw = window.localStorage.getItem(CLOSE_TO_TRAY_STORAGE_KEY);
    if (raw === 'false' || raw === '0') {
      return false;
    }
    return true;
  } catch {
    return true;
  }
}

/**
 * Persists the close-to-tray setting locally and notifies the native Tauri tray state.
 */
export async function setCloseToTray(enabled: boolean): Promise<void> {
  try {
    if (typeof window !== 'undefined' && window.localStorage) {
      window.localStorage.setItem(CLOSE_TO_TRAY_STORAGE_KEY, enabled ? 'true' : 'false');
    }
  } catch {
    // Ignore restricted/private storage environments.
  }

  if (!isTauriRuntime()) {
    return;
  }

  try {
    await invokeTyped('set_close_to_tray', { enabled });
  } catch {
    // Ignore host errors when tray command is unavailable.
  }
}

/** Shows a message in the main window, from one that is about to close. */
export async function toastInMainWindow(
  id: string,
  message: string,
  tone: ToastTone = 'neutral',
): Promise<void> {
  if (!isTauriRuntime()) return;
  const event: ShellEvent = { type: 'toast', tone, id, message };
  await emitTo('main', TAURI_EVENT_CHANNEL, event);
}

// ---------------------------------------------------------------------------
// Milestone 5: Diagnostics (`brulion-log`/`brulion-app-diag`), Desktop Platform,
// Deep Links (`brulion://`), Multi-Window, Updates (`brulion-appupdate`), & IPC
// ---------------------------------------------------------------------------

export type TrayClickAction = 'show' | 'calendar' | 'capture';

export interface DiagLogEntryDto {
  seq: number;
  timestamp: string;
  timeMs: number;
  level: 'debug' | 'info' | 'warning' | 'error' | 'fatal' | string;
  category: string;
  group: string;
  message: string;
  repeat: number;
  earlier: boolean;
}

export interface DiagGetLogsRequest {
  category?: string;
  minLevel?: string;
  search?: string;
  includeEarlier?: boolean;
  limit?: number;
}

export interface DiagLogsSnapshotDto {
  entries: DiagLogEntryDto[];
  problemCount: number;
  totalCount: number;
  hasEarlier: boolean;
  detailed: boolean;
  logDir: string;
  categories: string[];
}

export interface DiagExportResultDto {
  ok: boolean;
  text: string;
  fileName: string;
  savedPath?: string;
  truncated: boolean;
}

export interface DeepLinkActionDto {
  rawUrl: string;
  kind: 'open' | 'today' | 'new' | 'capture' | 'pair' | 'navigate' | string;
  path?: string;
  page?: string;
  title?: string;
  folder?: string;
  content?: string;
  text?: string;
  target?: string;
  code?: string;
  host?: string;
  destination?: string;
  /**
   * The number of a link the app also keeps for a page that was not listening yet
   * (`desktopTakePendingDeepLinks`), so that a page which hears it and takes it acts once;
   * 0 or absent: a link that is only emitted.
   */
  seq?: number;
}

export interface DesktopSettingsDto {
  startAtLogin: boolean;
  closeToTray: boolean;
  trayClick: TrayClickAction;
  globalCaptureShortcut: string;
  shortcutRegistered: boolean;
  shortcutError?: string;
  remoteControl: boolean;
  checkUpdates: boolean;
  dismissedUpdateVersion: string;
  detailedLog: boolean;
  onboardingCompleted: boolean;
  trayLanguage: string;
  bloodToolchainPath: string;
  appVersion: string;
  sourceUrl: string;
  licenseUrl: string;
  defaultShortcut: string;
}

export interface DesktopSettingsPatch {
  startAtLogin?: boolean;
  closeToTray?: boolean;
  trayClick?: TrayClickAction;
  globalCaptureShortcut?: string;
  remoteControl?: boolean;
  checkUpdates?: boolean;
  dismissedUpdateVersion?: string;
  detailedLog?: boolean;
  onboardingCompleted?: boolean;
  trayLanguage?: string;
  bloodToolchainPath?: string;
}

export interface AppUpdateStatusDto {
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  releaseUrl: string;
  dismissedVersion: string;
  checkedAt: string;
  error?: string;
}

export interface IpcStatusDto {
  enabled: boolean;
  running: boolean;
  startedByFlag: boolean;
  instanceKey: string;
  socketPath: string;
  platform: string;
  protocolVersion: number;
  error?: string;
}

export interface IpcUiRequestPayload {
  reqId: number;
  method: string;
  params: Record<string, unknown>;
}

export interface IpcUiReplyPayload {
  reqId: number;
  ok: boolean;
  result?: unknown;
  errorCode?: string;
  errorMessage?: string;
  /** What the control protocol's error carries as `details` (the item, the selector, …). */
  errorDetails?: Record<string, unknown>;
}

export interface IpcActionTarget {
  destination?: string;
  pageId?: string;
  blockId?: string;
  threadId?: string;
  project?: string;
  tag?: string;
  date?: string;
  canvasId?: string;
  baseId?: string;
  filePath?: string;
  url?: string;
  extensionId?: string;
  viewId?: string;
  line?: number;
  heading?: string;
  query?: string;
}

export interface IpcActionPayload {
  action: string;
  destination?: string;
  path?: string;
  id?: string;
  side?: boolean;
  target?: IpcActionTarget;
  params?: Record<string, unknown>;
  /**
   * The number of an `open` or `navigate` the app also keeps for a page that was not listening
   * yet (`ipcTakePendingActions`), so that a page which hears it and takes it acts once;
   * 0 or absent: an action that is only emitted.
   */
  seq?: number;
}

const DIAG_CATEGORIES = ['sync', 'net', 'vault', 'index', 'reminders', 'io', 'app', 'system'];

const WEB_DESKTOP_SETTINGS_KEY = 'brulion.desktopSettings.v1';

// In-memory browser/WASM diagnostic ring fallback so LogsView works outside Tauri too.
let webDiagSeq = 1;

let webDiagDetailed = false;

const webDiagEntries: DiagLogEntryDto[] = [];

export const DEFAULT_DESKTOP_SETTINGS: DesktopSettingsDto = {
  startAtLogin: false,
  closeToTray: true,
  trayClick: 'show',
  globalCaptureShortcut: 'CommandOrControl+Shift+Space',
  shortcutRegistered: false,
  remoteControl: false,
  checkUpdates: true,
  dismissedUpdateVersion: '',
  detailedLog: false,
  onboardingCompleted: false,
  trayLanguage: '',
  bloodToolchainPath: '',
  appVersion: '0.54.0',
  sourceUrl: 'https://github.com/janusz-bit/brulion',
  licenseUrl: 'https://github.com/janusz-bit/brulion/blob/main/LICENSE',
  defaultShortcut: 'CommandOrControl+Shift+Space',
};

function loadWebDesktopSettings(): DesktopSettingsDto {
  try {
    const raw = localStorage.getItem(WEB_DESKTOP_SETTINGS_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<DesktopSettingsDto>;
      return { ...DEFAULT_DESKTOP_SETTINGS, ...parsed };
    }
  } catch {
    // ignore storage errors
  }
  return { ...DEFAULT_DESKTOP_SETTINGS, closeToTray: getStoredCloseToTray() };
}

function saveWebDesktopSettings(next: DesktopSettingsDto): void {
  try {
    localStorage.setItem(WEB_DESKTOP_SETTINGS_KEY, JSON.stringify(next));
  } catch {
    // ignore storage errors
  }
}

export async function diagGetLogs(request?: DiagGetLogsRequest): Promise<DiagLogsSnapshotDto> {
  if (!isTauriRuntime()) {
    const cat = request?.category?.trim().toLowerCase();
    const min = request?.minLevel?.trim().toLowerCase();
    const q = request?.search?.trim().toLowerCase();
    const levelRank = (lvl: string) =>
      lvl === 'debug' ? 0 : lvl === 'info' ? 1 : lvl === 'warning' ? 2 : 3;
    const minRank = min && min !== 'all' ? levelRank(min) : 0;
    const filtered = webDiagEntries.filter((e) => {
      if (cat && cat !== 'all' && e.group !== cat && e.category !== cat) return false;
      if (levelRank(e.level) < minRank) return false;
      if (q && !e.message.toLowerCase().includes(q) && !e.category.toLowerCase().includes(q)) {
        return false;
      }
      return true;
    });
    const problemCount = webDiagEntries.filter(
      (e) => e.level === 'warning' || e.level === 'error' || e.level === 'fatal',
    ).length;
    return {
      entries: filtered.slice(-(request?.limit ?? 500)),
      problemCount,
      totalCount: webDiagEntries.length,
      hasEarlier: false,
      detailed: webDiagDetailed,
      logDir: '',
      categories: [...DIAG_CATEGORIES],
    };
  }
  const res = await invokeTyped('diag_get_logs', { request });
  return {
    entries: Array.isArray(res?.entries) ? res.entries : [],
    problemCount: typeof res?.problemCount === 'number' ? res.problemCount : 0,
    totalCount: typeof res?.totalCount === 'number' ? res.totalCount : 0,
    hasEarlier: Boolean(res?.hasEarlier),
    detailed: Boolean(res?.detailed),
    logDir: typeof res?.logDir === 'string' ? res.logDir : '',
    categories: Array.isArray(res?.categories) ? res.categories : [...DIAG_CATEGORIES],
  };
}

export async function diagSetDetailed(enabled: boolean): Promise<DiagLogsSnapshotDto> {
  if (!isTauriRuntime()) {
    webDiagDetailed = enabled;
    return diagGetLogs();
  }
  return invokeTyped('diag_set_detailed', { enabled });
}

export async function diagClearLogs(): Promise<DiagLogsSnapshotDto> {
  if (!isTauriRuntime()) {
    webDiagEntries.length = 0;
    return diagGetLogs();
  }
  return invokeTyped('diag_clear_logs');
}

export async function diagExportLogs(request?: {
  destinationPath?: string;
  forClipboard?: boolean;
}): Promise<DiagExportResultDto> {
  if (!isTauriRuntime()) {
    const lines = webDiagEntries.map(
      (e) => `${e.timestamp} [${e.level.toUpperCase()}] ${e.category}: ${e.message}`,
    );
    const text = `Brulion — event log\n----\n${lines.join('\n')}\n`;
    return {
      ok: true,
      text,
      fileName: `brulion-log-${new Date().toISOString().slice(0, 10)}.txt`,
      truncated: false,
    };
  }
  return invokeTyped('diag_export_logs', { request });
}

export async function diagLogEvent(
  category: string,
  level: 'debug' | 'info' | 'warning' | 'error',
  message: string,
): Promise<void> {
  if (!isTauriRuntime()) {
    const now = Date.now();
    const grp = DIAG_CATEGORIES.includes(category) ? category : 'app';
    webDiagEntries.push({
      seq: webDiagSeq++,
      timestamp: new Date(now).toISOString().replace('T', ' ').slice(0, 23),
      timeMs: now,
      level,
      category: category.includes('.') ? category : `brulion.${grp}`,
      group: grp,
      message,
      repeat: 1,
      earlier: false,
    });
    if (webDiagEntries.length > 1000) webDiagEntries.shift();
    return;
  }
  try {
    await invokeTyped('diag_log_event', { request: { category, level, message } });
  } catch {
    // non-fatal
  }
}

export async function desktopGetSettings(): Promise<DesktopSettingsDto> {
  if (!isTauriRuntime()) {
    return loadWebDesktopSettings();
  }
  const res = await invokeTyped('desktop_get_settings');
  return { ...DEFAULT_DESKTOP_SETTINGS, ...res };
}

export async function desktopSaveSettings(
  patch: DesktopSettingsPatch,
): Promise<DesktopSettingsDto> {
  if (!isTauriRuntime()) {
    const next: DesktopSettingsDto = { ...loadWebDesktopSettings(), ...patch };
    saveWebDesktopSettings(next);
    if (typeof patch.closeToTray === 'boolean') {
      await setCloseToTray(patch.closeToTray);
    }
    return next;
  }
  const res = await invokeTyped('desktop_save_settings', { patch });
  return { ...DEFAULT_DESKTOP_SETTINGS, ...res };
}

export async function desktopTakePendingDeepLinks(): Promise<DeepLinkActionDto[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  try {
    const res = await invokeTyped('desktop_take_pending_deep_links');
    return Array.isArray(res) ? res : [];
  } catch {
    return [];
  }
}

export async function desktopOpenPageWindow(pageId: string, title?: string): Promise<string> {
  if (!isTauriRuntime()) {
    throw new Error('Separate OS windows require the desktop app.');
  }
  return invokeTyped('desktop_open_page_window', { pageId, title });
}

export async function desktopOpenQuickCapture(initialText?: string): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  await invokeTyped('desktop_open_quick_capture', { initialText });
}

export async function desktopOpenTrayCalendar(): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  await invokeTyped('desktop_open_tray_calendar');
}

export async function desktopReturnToMain(
  pageId?: string,
  closeWindowLabel?: string,
): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  await invokeTyped('desktop_return_to_main', { pageId, closeWindowLabel });
}

/**
 * The note's own window that calls it was asked to close, and asks the user first: the shell waits
 * for them, and not only as long as for a page that does not answer.
 */
export async function windowHold(): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  await invokeTyped('window_hold');
}

/** What the app notes when the page's process ended and it loaded the page again. */
export interface WebviewRecoveryNoticeDto {
  /** `memory`: the WebView ended the process for the memory it took; `crashed`: anything else. */
  reason: 'crashed' | 'memory';
  /** How many times the page was loaded again since it last asked. */
  times: number;
}

/**
 * What to tell the user after the app loaded this page again because its process had ended
 * (`src-tauri/src/webview_recovery.rs`), or `null` when it had not. The app gives it once.
 */
export async function takeWebviewRecoveryNotice(): Promise<WebviewRecoveryNoticeDto | null> {
  if (!isTauriRuntime()) {
    return null;
  }
  try {
    const res = await invokeTyped('webview_recovery_take');
    if (!res) {
      return null;
    }
    const times = Number(res.times);
    return {
      reason: res.reason === 'memory' ? 'memory' : 'crashed',
      times: Number.isFinite(times) && times >= 1 ? Math.floor(times) : 1,
    };
  } catch {
    return null;
  }
}

export async function appCheckUpdate(): Promise<AppUpdateStatusDto> {
  if (!isTauriRuntime()) {
    const cfg = loadWebDesktopSettings();
    return {
      currentVersion: cfg.appVersion,
      latestVersion: cfg.appVersion,
      updateAvailable: false,
      releaseUrl: `${cfg.sourceUrl}/releases`,
      dismissedVersion: cfg.dismissedUpdateVersion,
      checkedAt: new Date().toISOString(),
    };
  }
  return invokeTyped('app_check_update');
}

export async function appDismissUpdate(version: string): Promise<DesktopSettingsDto> {
  if (!isTauriRuntime()) {
    return desktopSaveSettings({ dismissedUpdateVersion: version });
  }
  const res = await invokeTyped('app_dismiss_update', { version });
  return { ...DEFAULT_DESKTOP_SETTINGS, ...res };
}

export async function ipcGetStatus(): Promise<IpcStatusDto> {
  if (!isTauriRuntime()) {
    return {
      enabled: false,
      running: false,
      startedByFlag: false,
      instanceKey: '',
      socketPath: '',
      platform: 'web',
      protocolVersion: 1,
    };
  }
  const res = await invokeTyped('ipc_get_status');
  return {
    enabled: Boolean(res?.enabled),
    running: Boolean(res?.running),
    startedByFlag: Boolean(res?.startedByFlag),
    instanceKey: typeof res?.instanceKey === 'string' ? res.instanceKey : '',
    socketPath: typeof res?.socketPath === 'string' ? res.socketPath : '',
    platform: typeof res?.platform === 'string' ? res.platform : 'desktop',
    protocolVersion: typeof res?.protocolVersion === 'number' ? res.protocolVersion : 1,
    error: typeof res?.error === 'string' ? res.error : undefined,
  };
}

export async function ipcSetEnabled(enabled: boolean): Promise<IpcStatusDto> {
  if (!isTauriRuntime()) {
    return ipcGetStatus();
  }
  return invokeTyped('ipc_set_enabled', { enabled });
}

export async function ipcUiReply(reply: IpcUiReplyPayload): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    await invokeTyped('ipc_ui_reply', { reply });
  } catch {
    // non-fatal
  }
}

/**
 * The control socket's `open` and `navigate` the app kept for the page (it may not have been
 * listening when they were emitted), oldest first; the app keeps them no longer.
 */
export async function ipcTakePendingActions(): Promise<IpcActionPayload[]> {
  if (!isTauriRuntime()) return [];
  try {
    const res = await invokeTyped('ipc_take_pending_actions');
    // Rust returns `Vec<serde_json::Value>` for queued remote-control actions.
    return Array.isArray(res)
      ? (res.filter((item) => item !== null && typeof item === 'object') as IpcActionPayload[])
      : [];
  } catch {
    return [];
  }
}

export interface IpcLiveUiStatePayload {
  destination: string;
  pageId: string;
  pageTitle: string;
  focused: boolean;
  sidePanel?: boolean;
  width?: number;
  height?: number;
  touch?: boolean;
  date?: string;
  tag?: string;
  extensionId?: string;
  viewId?: string;
}

export async function ipcReportUiState(state: IpcLiveUiStatePayload): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    await invokeTyped('ipc_report_ui_state', { state });
  } catch {
    // non-fatal
  }
}

export function subscribeDeepLink(cb: (action: DeepLinkActionDto) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<DeepLinkActionDto>('brulion://deep-link', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {
      // Ignore event plugin errors outside a full Tauri webview.
    });
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

/**
 * Reveals a vault-relative note, folder, or root (`""`) in the desktop OS file manager.
 * Rejects explicitly outside desktop Tauri instead of faking success.
 */
export async function vaultRevealPath(relPath: string): Promise<boolean> {
  if (!isTauriRuntime()) {
    throw new Error('Revealing paths in the file manager is only supported on desktop.');
  }
  return invokeTyped('vault_reveal_path', { relPath });
}

/**
 * Opens a regular vault-relative file in the desktop OS default application.
 * Rejects explicitly outside desktop Tauri instead of faking success.
 */
export async function vaultOpenExternalFile(relPath: string): Promise<boolean> {
  if (!isTauriRuntime()) {
    throw new Error('Opening files in an external application is only supported on desktop.');
  }
  return invokeTyped('vault_open_external_file', { relPath });
}

export function subscribeTrayAction(
  cb: (payload: { action: string; pageId?: string }) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<{ action: string; pageId?: string }>('brulion://tray-action', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {
      // Ignore event plugin errors outside a full Tauri webview.
    });
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export function subscribeIpcUiRequest(cb: (payload: IpcUiRequestPayload) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<IpcUiRequestPayload>('brulion://ipc-ui-request', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {
      // Ignore event plugin errors outside a full Tauri webview.
    });
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export function subscribeIpcAction(cb: (payload: IpcActionPayload) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<IpcActionPayload>('brulion://ipc-action', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {
      // Ignore event plugin errors outside a full Tauri webview.
    });
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}
