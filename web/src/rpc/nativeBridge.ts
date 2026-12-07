import {
  addPluginListener,
  convertFileSrc,
  invoke,
  type PluginListener,
} from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { CalendarItem, PlatformKind } from './protocol';
import { isTauriRuntime } from './transports/tauri';

export const CLOSE_TO_TRAY_STORAGE_KEY = 'brulion.closeToTray';
export const QUIT_REQUESTED_EVENT = 'brulion://quit-requested';
export const ANDROID_PLUGIN_NAME = 'brulion-android';
export const ANDROID_ACTIVATION_EVENT = 'notification-activated';
export const ANDROID_SHARED_VAULT_PATH = '/storage/emulated/0/Brulion';

const SAFE_EXTERNAL_URL_PREFIXES = ['https://', 'http://', 'mailto:'] as const;
const PASSTHROUGH_ASSET_URL_PREFIXES = ['data:', 'blob:', 'http:', 'https:', 'asset:'] as const;

export interface PickVaultDirectoryOptions {
  defaultPath?: string;
  title?: string;
}

export interface PickImportFileOptions {
  defaultPath?: string;
  title?: string;
  extensions?: string[];
  filterName?: string;
}

export interface ImporterCapabilityDto {
  id: string;
  name: string;
  description: string;
  extensions: string[];
  acceptsDirectory: boolean;
  acceptsFile: boolean;
}

export interface ExporterCapabilityDto {
  id: string;
  name: string;
  description: string;
  defaultExtension: string;
  producesDirectory: boolean;
}

export interface IoCapabilitiesDto {
  importers: ImporterCapabilityDto[];
  exporters: ExporterCapabilityDto[];
}

export interface ImportRunRequest {
  importerId: string;
  sourcePath: string;
  targetFolder?: string;
}

export interface ImportRunResult {
  importerId: string;
  importedPages: number;
  importedAssets: number;
  skipped: number;
  warnings: string[];
  targetFolder: string;
}

export interface ExportRunRequest {
  exporterId: string;
  destinationPath: string;
  pageIds?: string[];
}

export interface ExportRunResult {
  exporterId: string;
  filesWritten: number;
  totalBytes: number;
  outputPath: string;
  warnings: string[];
}

export type PublishScopeKind = 'vault' | 'page' | 'tag';

export interface PublishRequest {
  scope: PublishScopeKind;
  pageId?: string;
  tag?: string;
  siteTitle: string;
  includeAttachments: boolean;
}

export interface PublishPreviewResult {
  pageCount: number;
  assetCount: number;
  totalBytes: number;
  excludedCount: number;
  samplePaths: string[];
}

export interface PublishFolderRequest {
  destinationDir: string;
  scope: PublishScopeKind;
  pageId?: string;
  tag?: string;
  siteTitle: string;
  includeAttachments: boolean;
  password?: string;
  passwordHint?: string;
}

export interface PublishFolderResult {
  filesWritten: number;
  totalBytes: number;
  protected: boolean;
  outputPath: string;
  indexPath: string;
  excludedCount: number;
}

export type AndroidPermissionKind =
  | 'allFiles'
  | 'notifications'
  | 'exactAlarms'
  | 'fullScreenIntent';

export interface AndroidPermissionsState {
  allFiles: boolean;
  notifications: boolean;
  exactAlarms: boolean;
  fullScreenIntent: boolean;
}

export interface AndroidReminderInput {
  id: number;
  title: string;
  body: string;
  at: number;
  alarm: boolean;
  path: string;
  line: number;
  ringMinutes?: number;
}

export interface AndroidScheduleResult {
  scheduled: number;
  exact: boolean;
}

export interface AndroidActivation {
  path?: string;
  line?: number;
}

export type SyncProviderKind = 'local' | 'nextcloud' | 'webdav' | 'folder';

export interface SyncConfigDto {
  provider: SyncProviderKind;
  serverUrl: string;
  remoteFolder: string;
  username: string;
  hasPassword: boolean;
  localFolder: string;
  e2eEnabled: boolean;
  hasE2ePassphrase: boolean;
}

export interface SaveSyncConfigPayload {
  provider: SyncProviderKind;
  serverUrl: string;
  remoteFolder: string;
  username: string;
  password?: string | null;
  clearPassword?: boolean;
  localFolder: string;
  e2eEnabled?: boolean;
  e2ePassphrase?: string | null;
  clearE2ePassphrase?: boolean;
}

export interface SyncTestResult {
  ok: boolean;
  message: string;
  resolvedUrl?: string;
}

export interface SyncRunResult {
  ok: boolean;
  state: 'synced' | 'conflict' | 'offline' | 'local';
  provider: string;
  lastSyncedAt: string;
  uploaded: number;
  downloaded: number;
  deleted: number;
  merged: number;
  conflicts: number;
  message: string;
  encrypted?: boolean;
  recoveryKey?: string;
}

export const DEFAULT_SYNC_CONFIG: SyncConfigDto = {
  provider: 'local',
  serverUrl: '',
  remoteFolder: 'Brulion',
  username: '',
  hasPassword: false,
  localFolder: '',
  e2eEnabled: false,
  hasE2ePassphrase: false,
};

export type AiProviderKind = 'none' | 'anthropic' | 'openai';

export interface AiConfigDto {
  provider: AiProviderKind;
  baseUrl: string;
  model: string;
  hasApiKey: boolean;
  systemPrompt: string;
  effectiveModel: string;
}

export interface SaveAiConfigPayload {
  provider: AiProviderKind;
  baseUrl: string;
  model: string;
  apiKey?: string | null;
  clearApiKey?: boolean;
  systemPrompt: string;
}

export interface AiTestResult {
  ok: boolean;
  message: string;
  model?: string;
}

export interface AiChatMessageInput {
  role: 'user' | 'assistant';
  text: string;
}

export interface AiSendArgs {
  messages: AiChatMessageInput[];
  activePageId?: string;
  mode?: string;
}

export interface AiSendResult {
  ok: boolean;
  text: string;
  model: string;
  inputTokens: number;
  outputTokens: number;
  error?: string;
}

export const DEFAULT_AI_CONFIG: AiConfigDto = {
  provider: 'none',
  baseUrl: '',
  model: '',
  hasApiKey: false,
  systemPrompt: '',
  effectiveModel: '',
};

const DEFAULT_ANDROID_PERMISSIONS: AndroidPermissionsState = {
  allFiles: true,
  notifications: true,
  exactAlarms: true,
  fullScreenIntent: true,
};

export function isDesktopTauri(platform: PlatformKind): boolean {
  return isTauriRuntime() && platform !== 'android' && platform !== 'ios' && platform !== 'web';
}

export function isAndroidTauri(platform: PlatformKind): boolean {
  return isTauriRuntime() && platform === 'android';
}

export function isSafeExternalUrl(url: string): boolean {
  const lower = url.trim().toLowerCase();
  return SAFE_EXTERNAL_URL_PREFIXES.some((prefix) => lower.startsWith(prefix));
}

function hasPassthroughAssetScheme(url: string): boolean {
  const lower = url.trim().toLowerCase();
  return PASSTHROUGH_ASSET_URL_PREFIXES.some((prefix) => lower.startsWith(prefix));
}

function openUrlInBrowser(url: string): void {
  if (typeof window !== 'undefined' && typeof window.open === 'function') {
    window.open(url, '_blank', 'noopener,noreferrer');
  }
}

function safeUnlisten(fn: UnlistenFn | null): void {
  if (!fn || !isTauriRuntime()) {
    return;
  }
  try {
    void Promise.resolve(fn()).catch(() => {});
  } catch {
    // Ignore listener teardown errors outside an active Tauri webview.
  }
}

function safeUnregister(handle: PluginListener | null): void {
  if (!handle || !isTauriRuntime()) {
    return;
  }
  try {
    void Promise.resolve(handle.unregister()).catch(() => {});
  } catch {
    // Ignore plugin listener teardown errors outside an active Tauri webview.
  }
}

/**
 * Opens the native desktop directory picker via `tauri-plugin-dialog` (`plugin:dialog|open`).
 * Returns `null` when cancelled, unavailable, or outside a Tauri runtime.
 */
export async function pickVaultDirectory(
  options?: PickVaultDirectoryOptions,
): Promise<string | null> {
  if (!isTauriRuntime()) {
    return null;
  }

  const dialogOptions: {
    directory: true;
    multiple: false;
    defaultPath?: string;
    title?: string;
  } = {
    directory: true,
    multiple: false,
  };

  if (options?.defaultPath) {
    dialogOptions.defaultPath = options.defaultPath;
  }
  if (options?.title) {
    dialogOptions.title = options.title;
  }

  try {
    const selected = await invoke<string | string[] | null>('plugin:dialog|open', {
      options: dialogOptions,
    });
    if (typeof selected === 'string') {
      const trimmed = selected.trim();
      return trimmed.length > 0 ? trimmed : null;
    }
    if (Array.isArray(selected)) {
      const first = selected.find(
        (entry): entry is string => typeof entry === 'string' && entry.trim().length > 0,
      );
      return first ? first.trim() : null;
    }
    return null;
  } catch {
    return null;
  }
}

function normalizeDialogExtensions(rawExtensions?: string[]): string[] {
  if (!Array.isArray(rawExtensions)) {
    return [];
  }
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of rawExtensions) {
    if (typeof raw !== 'string') continue;
    const trimmed = raw.trim();
    if (!trimmed) continue;
    const dotIdx = trimmed.lastIndexOf('.');
    const ext = (dotIdx >= 0 ? trimmed.slice(dotIdx + 1) : trimmed)
      .replace(/^\*+/, '')
      .toLowerCase();
    if (/^[a-z0-9]{1,12}$/.test(ext) && !seen.has(ext)) {
      seen.add(ext);
      out.push(ext);
    }
  }
  return out;
}

/**
 * Opens the native file picker via `tauri-plugin-dialog` (`plugin:dialog|open`).
 * Returns `null` when cancelled, unavailable, or outside a Tauri runtime.
 */
export async function pickImportFile(options?: PickImportFileOptions): Promise<string | null> {
  if (!isTauriRuntime()) {
    return null;
  }

  const normalizedExts = normalizeDialogExtensions(options?.extensions);
  const dialogOptions: {
    directory: false;
    multiple: false;
    defaultPath?: string;
    title?: string;
    filters?: Array<{ name: string; extensions: string[] }>;
  } = {
    directory: false,
    multiple: false,
  };

  if (options?.defaultPath) {
    dialogOptions.defaultPath = options.defaultPath;
  }
  if (options?.title) {
    dialogOptions.title = options.title;
  }
  if (normalizedExts.length > 0) {
    dialogOptions.filters = [
      {
        name: options?.filterName?.trim() || 'Supported files',
        extensions: normalizedExts,
      },
    ];
  }

  try {
    const selected = await invoke<string | string[] | null>('plugin:dialog|open', {
      options: dialogOptions,
    });
    if (typeof selected === 'string') {
      const trimmed = selected.trim();
      return trimmed.length > 0 ? trimmed : null;
    }
    if (Array.isArray(selected)) {
      const first = selected.find(
        (entry): entry is string => typeof entry === 'string' && entry.trim().length > 0,
      );
      return first ? first.trim() : null;
    }
    return null;
  } catch {
    return null;
  }
}

/**
 * Reveals or opens a local file or directory path in the host OS file manager via
 * `tauri-plugin-opener` (`plugin:opener|reveal_item_in_dir`, falling back to `open_path`).
 * Returns `false` outside a Tauri runtime or when the host rejects the call.
 */
export async function openExternalPath(path: string): Promise<boolean> {
  const trimmed = path.trim();
  if (!trimmed || !isTauriRuntime()) {
    return false;
  }

  try {
    await invoke<void>('plugin:opener|reveal_item_in_dir', { paths: [trimmed] });
    return true;
  } catch {
    try {
      await invoke<void>('plugin:opener|open_path', { path: trimmed });
      return true;
    } catch {
      return false;
    }
  }
}

/**
 * Opens an external URL (`https://`, `http://`, `mailto:`) via `tauri-plugin-opener` on Tauri,
 * falling back to `window.open` on web or if the native opener fails.
 */
export async function openExternalUrl(url: string): Promise<void> {
  const trimmed = url.trim();
  if (!isSafeExternalUrl(trimmed)) {
    return;
  }

  if (isTauriRuntime()) {
    try {
      await invoke<void>('plugin:opener|open_url', { url: trimmed });
      return;
    } catch {
      // Fall back to standard browser opening if opener fails.
    }
  }

  openUrlInBrowser(trimmed);
}

/**
 * Resolves a vault attachment URL for `<img>` / media rendering.
 * Preserves existing `data:`/`blob:`/`http:`/`https:`/`asset:` preview URLs and converts
 * relative vault paths through Tauri's asset protocol (`convertFileSrc`) when in Tauri.
 */
export function resolveVaultAssetUrl(
  vaultPath: string,
  relPath: string,
  previewUrl?: string,
): string | undefined {
  if (typeof previewUrl === 'string' && hasPassthroughAssetScheme(previewUrl)) {
    return previewUrl.trim();
  }

  if (!isTauriRuntime()) {
    return undefined;
  }

  const trimmedVault = vaultPath.trim();
  const cleanRel = relPath
    .trim()
    .replace(/^(?:\.[\\/])+/, '')
    .replace(/^[\\/]+/, '');
  if (!trimmedVault || !cleanRel) {
    return undefined;
  }

  const sep = trimmedVault.includes('\\') && !trimmedVault.includes('/') ? '\\' : '/';
  const normalizedRel =
    sep === '\\' ? cleanRel.replaceAll('/', '\\') : cleanRel.replaceAll('\\', '/');
  const cleanVault = trimmedVault === '/' ? '/' : trimmedVault.replace(/[\\/]+$/, '');
  if (!cleanVault) {
    return undefined;
  }

  const fullPath = cleanVault === '/' ? `/${normalizedRel}` : `${cleanVault}${sep}${normalizedRel}`;
  try {
    return convertFileSrc(fullPath);
  } catch {
    return undefined;
  }
}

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
    await invoke<void>('set_close_to_tray', { enabled });
  } catch {
    // Ignore host errors when tray command is unavailable.
  }
}

/**
 * Subscribes to desktop `brulion://quit-requested`, flushes via `onFlush`, and always invokes
 * `quit_app` in `finally` to finish the graceful quit handshake.
 */
export function subscribeQuitRequested(onFlush: () => Promise<void> | void): () => void {
  if (!isTauriRuntime()) {
    return () => {};
  }

  let disposed = false;
  let unlisten: UnlistenFn | null = null;
  let quitting = false;

  void listen<void>(QUIT_REQUESTED_EVENT, () => {
    if (disposed || quitting) {
      return;
    }
    quitting = true;
    void (async () => {
      try {
        await onFlush();
      } catch {
        // Always complete the quit handshake even if flushing fails.
      } finally {
        try {
          await invoke<void>('quit_app');
        } catch {
          // Ignore errors if the app is already exiting.
        }
      }
    })();
  })
    .then((fn) => {
      if (disposed) {
        safeUnlisten(fn);
        return;
      }
      unlisten = fn;
    })
    .catch(() => {
      // Ignore event plugin setup errors when unavailable.
    });

  return () => {
    disposed = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

async function checkAndroidPermissionCommand(command: string): Promise<boolean> {
  try {
    const res = await invoke<{ granted?: boolean }>(`plugin:${ANDROID_PLUGIN_NAME}|${command}`);
    return Boolean(res?.granted);
  } catch {
    return false;
  }
}

/**
 * Queries all 4 Android native permissions via `brulion-android`.
 */
export async function getAndroidPermissions(): Promise<AndroidPermissionsState> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_ANDROID_PERMISSIONS };
  }

  const [allFiles, notifications, exactAlarms, fullScreenIntent] = await Promise.all([
    checkAndroidPermissionCommand('has_all_files_access'),
    checkAndroidPermissionCommand('notification_permission'),
    checkAndroidPermissionCommand('can_schedule_exact'),
    checkAndroidPermissionCommand('can_use_full_screen_intent'),
  ]);

  return {
    allFiles,
    notifications,
    exactAlarms,
    fullScreenIntent,
  };
}

/**
 * Requests one Android permission via `brulion-android`.
 * Returns `boolean` for `notifications` (when Android returns an immediate result),
 * or `null` for settings-intent permissions (`allFiles`, `exactAlarms`, `fullScreenIntent`)
 * and outside Tauri.
 */
export async function requestAndroidPermission(
  kind: AndroidPermissionKind,
): Promise<boolean | null> {
  if (!isTauriRuntime()) {
    return null;
  }

  try {
    switch (kind) {
      case 'allFiles': {
        await invoke<null>(`plugin:${ANDROID_PLUGIN_NAME}|request_all_files_access`);
        return null;
      }
      case 'notifications': {
        const res = await invoke<{ granted?: boolean }>(
          `plugin:${ANDROID_PLUGIN_NAME}|request_notification_permission`,
        );
        return typeof res?.granted === 'boolean' ? res.granted : null;
      }
      case 'exactAlarms': {
        await invoke<null>(`plugin:${ANDROID_PLUGIN_NAME}|request_exact_alarms`);
        return null;
      }
      case 'fullScreenIntent': {
        await invoke<null>(`plugin:${ANDROID_PLUGIN_NAME}|request_full_screen_intent`);
        return null;
      }
    }
  } catch {
    return null;
  }
}

/**
 * Replaces the natively scheduled Android reminders/alarms via `brulion-android`.
 */
export async function scheduleAndroidReminders(
  items: AndroidReminderInput[],
): Promise<AndroidScheduleResult> {
  if (!isTauriRuntime()) {
    return { scheduled: 0, exact: false };
  }

  try {
    const res = await invoke<{ scheduled?: number; exact?: boolean }>(
      `plugin:${ANDROID_PLUGIN_NAME}|schedule_reminders`,
      { items },
    );
    return {
      scheduled: typeof res?.scheduled === 'number' ? res.scheduled : 0,
      exact: Boolean(res?.exact),
    };
  } catch {
    return { scheduled: 0, exact: false };
  }
}

/**
 * Reads and clears any pending Android notification activation that launched the app.
 */
export async function takeAndroidActivation(): Promise<AndroidActivation | null> {
  if (!isTauriRuntime()) {
    return null;
  }

  try {
    const res = await invoke<{ path?: string; line?: number }>(
      `plugin:${ANDROID_PLUGIN_NAME}|take_activation`,
    );
    const path = typeof res?.path === 'string' ? res.path.trim() : '';
    if (!path) {
      return null;
    }
    return {
      path,
      line: typeof res?.line === 'number' && Number.isFinite(res.line) ? res.line : undefined,
    };
  } catch {
    return null;
  }
}

/**
 * Subscribes to live Android `notification-activated` plugin events with race-safe cleanup.
 */
export function subscribeAndroidActivation(
  onActivate: (activation: AndroidActivation) => void,
): () => void {
  if (!isTauriRuntime()) {
    return () => {};
  }

  let disposed = false;
  let listener: PluginListener | null = null;

  void addPluginListener<{ path?: string; line?: number }>(
    ANDROID_PLUGIN_NAME,
    ANDROID_ACTIVATION_EVENT,
    (payload) => {
      if (disposed) {
        return;
      }
      const path = typeof payload?.path === 'string' ? payload.path.trim() : '';
      if (!path) {
        return;
      }
      onActivate({
        path,
        line:
          typeof payload?.line === 'number' && Number.isFinite(payload.line)
            ? payload.line
            : undefined,
      });
    },
  )
    .then((handle) => {
      if (disposed) {
        safeUnregister(handle);
        return;
      }
      listener = handle;
    })
    .catch(() => {
      // Ignore listener setup errors outside a Tauri runtime.
    });

  return () => {
    disposed = true;
    const current = listener;
    listener = null;
    safeUnregister(current);
  };
}

function hashStringToInt32(value: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < value.length; i += 1) {
    hash ^= value.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return hash | 0;
}

function parseLocalDateTimeMs(date: string, time: string): number | null {
  const dateMatch = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date.trim());
  const timeMatch = /^(\d{1,2}):(\d{2})(?::\d{2})?$/.exec(time.trim());
  if (!dateMatch || !timeMatch) {
    return null;
  }

  const year = Number(dateMatch[1]);
  const month = Number(dateMatch[2]);
  const day = Number(dateMatch[3]);
  const hours = Number(timeMatch[1]);
  const minutes = Number(timeMatch[2]);

  if (month < 1 || month > 12 || day < 1 || day > 31 || hours < 0 || hours > 23 || minutes < 0 || minutes > 59) {
    return null;
  }

  const dt = new Date(year, month - 1, day, hours, minutes, 0, 0);
  if (
    dt.getFullYear() !== year ||
    dt.getMonth() !== month - 1 ||
    dt.getDate() !== day ||
    dt.getHours() !== hours ||
    dt.getMinutes() !== minutes
  ) {
    return null;
  }

  const ms = dt.getTime();
  return Number.isFinite(ms) ? ms : null;
}

/**
 * Pure helper converting upcoming calendar reminders/alarms into `brulion-android`
 * `AndroidReminder` payloads with deterministic signed 32-bit IDs.
 */
export function buildAndroidRemindersFromCalendar(
  items: CalendarItem[],
  nowMs: number = Date.now(),
): AndroidReminderInput[] {
  const result: AndroidReminderInput[] = [];

  for (const item of items) {
    if ((item.kind !== 'reminder' && item.kind !== 'alarm') || item.done || !item.time) {
      continue;
    }
    const at = parseLocalDateTimeMs(item.date, item.time);
    if (at === null || at <= nowMs) {
      continue;
    }
    result.push({
      id: hashStringToInt32(item.id),
      title: item.title,
      body: '',
      at,
      alarm: item.kind === 'alarm',
      path: item.pageId ?? '',
      line: 0,
    });
  }

  return result;
}

function isSyncProviderKind(value: unknown): value is SyncProviderKind {
  return value === 'local' || value === 'nextcloud' || value === 'webdav' || value === 'folder';
}

function normalizeSyncConfig(raw: Partial<SyncConfigDto> | null | undefined): SyncConfigDto {
  return {
    provider: isSyncProviderKind(raw?.provider) ? raw.provider : 'local',
    serverUrl: typeof raw?.serverUrl === 'string' ? raw.serverUrl : '',
    remoteFolder: typeof raw?.remoteFolder === 'string' ? raw.remoteFolder : '',
    username: typeof raw?.username === 'string' ? raw.username : '',
    hasPassword: Boolean(raw?.hasPassword),
    localFolder: typeof raw?.localFolder === 'string' ? raw.localFolder : '',
    e2eEnabled: Boolean(raw?.e2eEnabled),
    hasE2ePassphrase: Boolean(raw?.hasE2ePassphrase),
  };
}

function extractNativeErrorMessage(err: unknown): string {
  if (typeof err === 'string' && err.trim().length > 0) {
    return err.trim();
  }
  if (err && typeof err === 'object' && 'message' in err) {
    const msg = (err as { message?: unknown }).message;
    if (typeof msg === 'string' && msg.trim().length > 0) {
      return msg.trim();
    }
  }
  return 'Unknown sync error';
}

/**
 * Loads the persisted native sync configuration (`sync_get_config`).
 * Never receives or exposes a plaintext password (`hasPassword` boolean only).
 */
export async function getSyncConfig(): Promise<SyncConfigDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_SYNC_CONFIG };
  }

  try {
    const res = await invoke<Partial<SyncConfigDto>>('sync_get_config');
    return normalizeSyncConfig(res);
  } catch {
    return { ...DEFAULT_SYNC_CONFIG };
  }
}

/**
 * Validates and persists native sync configuration (`sync_save_config`).
 * Throws when the Tauri host rejects an invalid URL or folder path.
 */
export async function saveSyncConfig(payload: SaveSyncConfigPayload): Promise<SyncConfigDto> {
  if (!isTauriRuntime()) {
    return {
      provider: payload.provider,
      serverUrl: payload.serverUrl.trim(),
      remoteFolder: payload.remoteFolder.trim(),
      username: payload.username.trim(),
      hasPassword: payload.clearPassword
        ? false
        : typeof payload.password === 'string' && payload.password.length > 0,
      localFolder: payload.localFolder.trim(),
      e2eEnabled: Boolean(payload.e2eEnabled),
      hasE2ePassphrase: payload.clearE2ePassphrase
        ? false
        : typeof payload.e2ePassphrase === 'string' && payload.e2ePassphrase.length > 0,
    };
  }

  const res = await invoke<Partial<SyncConfigDto>>('sync_save_config', { config: payload });
  return normalizeSyncConfig(res);
}

/**
 * Tests Nextcloud/WebDAV or local folder sync connectivity (`sync_test_connection`).
 * Accepts an optional draft payload to test unsaved form edits before saving.
 */
export async function testSyncConnection(
  payload?: SaveSyncConfigPayload,
): Promise<SyncTestResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      message: 'Native sync is available only in the desktop or Android app.',
    };
  }

  try {
    const res = await invoke<Partial<SyncTestResult>>(
      'sync_test_connection',
      payload ? { config: payload } : {},
    );
    return {
      ok: Boolean(res?.ok),
      message: typeof res?.message === 'string' ? res.message : '',
      resolvedUrl: typeof res?.resolvedUrl === 'string' ? res.resolvedUrl : undefined,
    };
  } catch (err) {
    return {
      ok: false,
      message: extractNativeErrorMessage(err),
    };
  }
}

/**
 * Runs a real `brulion-sync` synchronization pass against the active vault (`sync_run_now`).
 */
export async function runNativeSync(): Promise<SyncRunResult> {
  if (!isTauriRuntime()) {
    return {
      ok: true,
      state: 'local',
      provider: 'Local',
      lastSyncedAt: '—',
      uploaded: 0,
      downloaded: 0,
      deleted: 0,
      merged: 0,
      conflicts: 0,
      message: '',
      encrypted: false,
    };
  }

  const res = await invoke<SyncRunResult>('sync_run_now');
  const recoveryKey =
    typeof res.recoveryKey === 'string' && res.recoveryKey.trim().length > 0
      ? res.recoveryKey.trim()
      : undefined;
  return {
    ok: Boolean(res.ok),
    state: res.state ?? 'offline',
    provider: typeof res.provider === 'string' ? res.provider : 'Local',
    lastSyncedAt: typeof res.lastSyncedAt === 'string' ? res.lastSyncedAt : '—',
    uploaded: typeof res.uploaded === 'number' ? res.uploaded : 0,
    downloaded: typeof res.downloaded === 'number' ? res.downloaded : 0,
    deleted: typeof res.deleted === 'number' ? res.deleted : 0,
    merged: typeof res.merged === 'number' ? res.merged : 0,
    conflicts: typeof res.conflicts === 'number' ? res.conflicts : 0,
    message: typeof res.message === 'string' ? res.message : '',
    encrypted: Boolean(res.encrypted),
    ...(recoveryKey ? { recoveryKey } : {}),
  };
}

function isAiProviderKind(value: unknown): value is AiProviderKind {
  return value === 'none' || value === 'anthropic' || value === 'openai';
}

function normalizeAiConfig(raw: Partial<AiConfigDto> | null | undefined): AiConfigDto {
  const provider: AiProviderKind = isAiProviderKind(raw?.provider) ? raw.provider : 'none';
  const model = typeof raw?.model === 'string' ? raw.model : '';
  const effectiveModel =
    typeof raw?.effectiveModel === 'string'
      ? raw.effectiveModel
      : provider === 'none'
        ? ''
        : model;
  return {
    provider,
    baseUrl: typeof raw?.baseUrl === 'string' ? raw.baseUrl : '',
    model,
    hasApiKey: Boolean(raw?.hasApiKey),
    systemPrompt: typeof raw?.systemPrompt === 'string' ? raw.systemPrompt : '',
    effectiveModel,
  };
}

function extractAiErrorMessage(err: unknown): string {
  if (typeof err === 'string' && err.trim().length > 0) {
    return err.trim();
  }
  if (err && typeof err === 'object' && 'message' in err) {
    const msg = (err as { message?: unknown }).message;
    if (typeof msg === 'string' && msg.trim().length > 0) {
      return msg.trim();
    }
  }
  return 'Unknown AI provider error';
}

/**
 * Loads the persisted native AI provider configuration (`ai_get_config`).
 * Never receives or exposes a plaintext API key (`hasApiKey` boolean only).
 */
export async function getAiConfig(): Promise<AiConfigDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_AI_CONFIG };
  }

  try {
    const res = await invoke<Partial<AiConfigDto>>('ai_get_config');
    return normalizeAiConfig(res);
  } catch {
    return { ...DEFAULT_AI_CONFIG };
  }
}

/**
 * Validates and persists native AI provider configuration (`ai_save_config`).
 * Throws when the Tauri host rejects an invalid base URL.
 */
export async function saveAiConfig(payload: SaveAiConfigPayload): Promise<AiConfigDto> {
  if (!isTauriRuntime()) {
    const trimmedModel = payload.model.trim();
    return {
      provider: payload.provider,
      baseUrl: payload.baseUrl.trim().replace(/\/+$/, ''),
      model: trimmedModel,
      hasApiKey: payload.clearApiKey
        ? false
        : typeof payload.apiKey === 'string' && payload.apiKey.trim().length > 0,
      systemPrompt: payload.systemPrompt.trim(),
      effectiveModel: payload.provider === 'none' ? '' : trimmedModel,
    };
  }

  const res = await invoke<Partial<AiConfigDto>>('ai_save_config', { config: payload });
  return normalizeAiConfig(res);
}

/**
 * Tests connectivity against the configured (or draft) Anthropic or OpenAI-compatible AI endpoint
 * (`ai_test_connection`).
 */
export async function testAiConnection(payload?: SaveAiConfigPayload): Promise<AiTestResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      message: 'Native AI providers are available only in the desktop or Android app.',
    };
  }

  try {
    const res = await invoke<Partial<AiTestResult>>(
      'ai_test_connection',
      payload ? { config: payload } : {},
    );
    return {
      ok: Boolean(res?.ok),
      message: typeof res?.message === 'string' ? res.message : '',
      model: typeof res?.model === 'string' && res.model.length > 0 ? res.model : undefined,
    };
  } catch (err) {
    return {
      ok: false,
      message: extractAiErrorMessage(err),
    };
  }
}

/**
 * Sends a conversation turn (with optional active-page context) to the configured native AI
 * provider (`ai_send_message`).
 */
export async function sendNativeAiMessage(args: AiSendArgs): Promise<AiSendResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      text: '',
      model: '',
      inputTokens: 0,
      outputTokens: 0,
      error: 'Native AI providers are available only in the desktop or Android app.',
    };
  }

  try {
    const res = await invoke<Partial<AiSendResult>>('ai_send_message', { args });
    return {
      ok: Boolean(res?.ok),
      text: typeof res?.text === 'string' ? res.text : '',
      model: typeof res?.model === 'string' ? res.model : '',
      inputTokens: typeof res?.inputTokens === 'number' ? res.inputTokens : 0,
      outputTokens: typeof res?.outputTokens === 'number' ? res.outputTokens : 0,
      error: typeof res?.error === 'string' && res.error.length > 0 ? res.error : undefined,
    };
  } catch (err) {
    return {
      ok: false,
      text: '',
      model: '',
      inputTokens: 0,
      outputTokens: 0,
      error: extractAiErrorMessage(err),
    };
  }
}

/**
 * Lists all real `brulion-io` importers (19 formats) and exporters (12 formats) from Tauri
 * (`io_list_capabilities`). Returns empty lists outside a Tauri runtime.
 */
export async function ioListCapabilities(): Promise<IoCapabilitiesDto> {
  if (!isTauriRuntime()) {
    return { importers: [], exporters: [] };
  }

  try {
    const res = await invoke<Partial<IoCapabilitiesDto>>('io_list_capabilities');
    const importers: ImporterCapabilityDto[] = Array.isArray(res?.importers)
      ? res.importers
          .filter((item): item is ImporterCapabilityDto => Boolean(item && typeof item.id === 'string'))
          .map((item) => ({
            id: item.id,
            name: typeof item.name === 'string' ? item.name : item.id,
            description: typeof item.description === 'string' ? item.description : '',
            extensions: Array.isArray(item.extensions)
              ? item.extensions.filter((e): e is string => typeof e === 'string')
              : [],
            acceptsDirectory: Boolean(item.acceptsDirectory),
            acceptsFile: item.acceptsFile !== false,
          }))
      : [];
    const exporters: ExporterCapabilityDto[] = Array.isArray(res?.exporters)
      ? res.exporters
          .filter((item): item is ExporterCapabilityDto => Boolean(item && typeof item.id === 'string'))
          .map((item) => ({
            id: item.id,
            name: typeof item.name === 'string' ? item.name : item.id,
            description: typeof item.description === 'string' ? item.description : '',
            defaultExtension: typeof item.defaultExtension === 'string' ? item.defaultExtension : '',
            producesDirectory: Boolean(item.producesDirectory),
          }))
      : [];
    return { importers, exporters };
  } catch {
    return { importers: [], exporters: [] };
  }
}

/**
 * Runs a real `brulion-io` import into the active vault (`io_run_import`).
 */
export async function ioRunImport(request: ImportRunRequest): Promise<ImportRunResult> {
  if (!isTauriRuntime()) {
    throw new Error('Native import is available only in the desktop or Android app.');
  }

  const res = await invoke<Partial<ImportRunResult>>('io_run_import', { request });
  return {
    importerId: typeof res?.importerId === 'string' ? res.importerId : request.importerId,
    importedPages: typeof res?.importedPages === 'number' ? res.importedPages : 0,
    importedAssets: typeof res?.importedAssets === 'number' ? res.importedAssets : 0,
    skipped: typeof res?.skipped === 'number' ? res.skipped : 0,
    warnings: Array.isArray(res?.warnings)
      ? res.warnings.filter((w): w is string => typeof w === 'string')
      : [],
    targetFolder: typeof res?.targetFolder === 'string' ? res.targetFolder : '',
  };
}

/**
 * Runs a real `brulion-io` export from the active vault to disk (`io_run_export`).
 */
export async function ioRunExport(request: ExportRunRequest): Promise<ExportRunResult> {
  if (!isTauriRuntime()) {
    throw new Error('Native export is available only in the desktop or Android app.');
  }

  const res = await invoke<Partial<ExportRunResult>>('io_run_export', { request });
  return {
    exporterId: typeof res?.exporterId === 'string' ? res.exporterId : request.exporterId,
    filesWritten: typeof res?.filesWritten === 'number' ? res.filesWritten : 0,
    totalBytes: typeof res?.totalBytes === 'number' ? res.totalBytes : 0,
    outputPath: typeof res?.outputPath === 'string' ? res.outputPath : request.destinationPath,
    warnings: Array.isArray(res?.warnings)
      ? res.warnings.filter((w): w is string => typeof w === 'string')
      : [],
  };
}

/**
 * Runs a dry-run static site publish preview via `brulion-publish` (`publish_preview`).
 */
export async function publishPreview(request: PublishRequest): Promise<PublishPreviewResult> {
  if (!isTauriRuntime()) {
    throw new Error('Static site publishing is available only in the desktop or Android app.');
  }

  const res = await invoke<Partial<PublishPreviewResult>>('publish_preview', { request });
  return {
    pageCount: typeof res?.pageCount === 'number' ? res.pageCount : 0,
    assetCount: typeof res?.assetCount === 'number' ? res.assetCount : 0,
    totalBytes: typeof res?.totalBytes === 'number' ? res.totalBytes : 0,
    excludedCount: typeof res?.excludedCount === 'number' ? res.excludedCount : 0,
    samplePaths: Array.isArray(res?.samplePaths)
      ? res.samplePaths.filter((p): p is string => typeof p === 'string')
      : [],
  };
}

/**
 * Publishes a static HTML site (optionally password-protected with PBKDF2 + AES-256-GCM `BRL1`)
 * to a local folder (`publish_to_folder`).
 */
export async function publishToFolder(request: PublishFolderRequest): Promise<PublishFolderResult> {
  if (!isTauriRuntime()) {
    throw new Error('Static site publishing is available only in the desktop or Android app.');
  }

  const res = await invoke<Partial<PublishFolderResult>>('publish_to_folder', { request });
  return {
    filesWritten: typeof res?.filesWritten === 'number' ? res.filesWritten : 0,
    totalBytes: typeof res?.totalBytes === 'number' ? res.totalBytes : 0,
    protected: Boolean(res?.protected),
    outputPath: typeof res?.outputPath === 'string' ? res.outputPath : request.destinationDir,
    indexPath: typeof res?.indexPath === 'string' ? res.indexPath : '',
    excludedCount: typeof res?.excludedCount === 'number' ? res.excludedCount : 0,
  };
}
