import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { loadBrowserParity } from '../browserClient';
import { isTauriRuntime } from '../transports/tauri';
import { isWasmRuntime } from '../transports/wasm';
import { extractNativeErrorMessage, invoke } from './internal';
import { safeUnlisten } from './runtime';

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
  syncIntervalMinutes: number;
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
  syncIntervalMinutes?: number;
}

export interface SyncTestResult {
  ok: boolean;
  message: string;
  resolvedUrl?: string;
}

export interface SyncDeletionItemDto {
  path: string;
  direction: 'local' | 'remote';
}

export interface SyncProgressDto {
  running: boolean;
  phase: string;
  done: number;
  total: number;
  path: string;
  bytesDone: number;
  changes: number;
  errors: number;
  elapsedMs: number;
}

export interface SyncHistoryChangeDto {
  action: string;
  path: string;
}

export interface SyncHistoryErrorDto {
  path: string;
  message: string;
  code: string;
  status: number;
}

export interface SyncHistoryRunDto {
  runNumber: number;
  startedAt: string;
  finishedAt: string;
  durationMs: number;
  trigger: string;
  outcome: string;
  uploaded: number;
  downloaded: number;
  deletedLocal: number;
  deletedRemote: number;
  merged: number;
  conflicts: number;
  fileErrors: number;
  pendingDeletions: number;
  repeats: number;
  errorMessage: string;
  conflictPaths: string[];
  errors: SyncHistoryErrorDto[];
  changes: SyncHistoryChangeDto[];
}

export interface KeychainStatusDto {
  backend: string;
  available: boolean;
  storedKeys: number;
}

export const SYNC_PROGRESS_EVENT = 'brulion:sync-progress';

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
  error?: string;
  encrypted?: boolean;
  recoveryKey?: string;
  needsConfirmation?: boolean;
  pendingDeletions?: SyncDeletionItemDto[];
  skipped?: number;
  skippedPaths?: string[];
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
  syncIntervalMinutes: 0,
};

export const DEFAULT_KEYCHAIN_STATUS: KeychainStatusDto = {
  backend: 'file-0600',
  available: false,
  storedKeys: 0,
};

export interface SyncthingConfigDto {
  apiUrl: string;
  folderId: string;
  hasApiKey: boolean;
  hasStignore: boolean;
}

export interface SaveSyncthingConfigPayload {
  apiUrl: string;
  apiKey?: string | null;
  clearApiKey?: boolean;
  folderId: string;
}

export interface SyncthingStatusDto {
  ok: boolean;
  state: string;
  folderId: string;
  folderLabel: string;
  completionPercent: number;
  needFiles: number;
  globalFiles: number;
  needBytes: number;
  globalBytes: number;
  connectedDevices: number;
  errors: number;
  message: string;
}

export interface SyncthingStignoreResult {
  written: boolean;
  path: string;
  alreadyExisted: boolean;
}

export const DEFAULT_SYNCTHING_CONFIG: SyncthingConfigDto = {
  apiUrl: 'http://127.0.0.1:8384',
  folderId: '',
  hasApiKey: false,
  hasStignore: false,
};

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
    syncIntervalMinutes:
      typeof raw?.syncIntervalMinutes === 'number' && Number.isFinite(raw.syncIntervalMinutes)
        ? Math.max(0, Math.floor(raw.syncIntervalMinutes))
        : 0,
  };
}

/**
 * Loads the persisted native sync configuration (`sync_get_config`).
 * Never receives or exposes a plaintext password (`hasPassword` boolean only).
 */
export async function getSyncConfig(): Promise<SyncConfigDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).getBrowserSyncConfig();
    }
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
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).saveBrowserSyncConfig(payload);
    }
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
      syncIntervalMinutes:
        typeof payload.syncIntervalMinutes === 'number' && Number.isFinite(payload.syncIntervalMinutes)
          ? Math.max(0, Math.floor(payload.syncIntervalMinutes))
          : 0,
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
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserTestSyncConnection(payload);
    }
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

function normalizeSyncRunResult(res: Partial<SyncRunResult> | null | undefined): SyncRunResult {
  const recoveryKey =
    typeof res?.recoveryKey === 'string' && res.recoveryKey.trim().length > 0
      ? res.recoveryKey.trim()
      : undefined;
  const pendingDeletions: SyncDeletionItemDto[] = Array.isArray(res?.pendingDeletions)
    ? res.pendingDeletions
        .filter((item): item is SyncDeletionItemDto => Boolean(item && typeof item.path === 'string'))
        .map((item) => ({
          path: item.path,
          direction: item.direction === 'remote' ? 'remote' : 'local',
        }))
    : [];
  const skippedPaths = Array.isArray(res?.skippedPaths)
    ? res.skippedPaths.filter((p): p is string => typeof p === 'string')
    : undefined;
  const skipped =
    typeof res?.skipped === 'number' ? res.skipped : skippedPaths ? skippedPaths.length : undefined;
  return {
    ok: Boolean(res?.ok),
    state: res?.state ?? 'offline',
    provider: typeof res?.provider === 'string' ? res.provider : 'Local',
    lastSyncedAt: typeof res?.lastSyncedAt === 'string' ? res.lastSyncedAt : '—',
    uploaded: typeof res?.uploaded === 'number' ? res.uploaded : 0,
    downloaded: typeof res?.downloaded === 'number' ? res.downloaded : 0,
    deleted: typeof res?.deleted === 'number' ? res.deleted : 0,
    merged: typeof res?.merged === 'number' ? res.merged : 0,
    conflicts: typeof res?.conflicts === 'number' ? res.conflicts : 0,
    message: typeof res?.message === 'string' ? res.message : '',
    ...(typeof res?.error === 'string' ? { error: res.error } : {}),
    encrypted: Boolean(res?.encrypted),
    ...(recoveryKey ? { recoveryKey } : {}),
    needsConfirmation: Boolean(res?.needsConfirmation),
    pendingDeletions,
    ...(typeof skipped === 'number' ? { skipped } : {}),
    ...(skippedPaths ? { skippedPaths } : {}),
  };
}

/**
 * Runs a real `brulion-sync` synchronization pass against the active vault (`sync_run_now`).
 */
export async function runNativeSync(): Promise<SyncRunResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return normalizeSyncRunResult(await (await loadBrowserParity()).browserRunWebdavSync());
    }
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
      needsConfirmation: false,
      pendingDeletions: [],
    };
  }

  const res = await invoke<Partial<SyncRunResult>>('sync_run_now');
  return normalizeSyncRunResult(res);
}

/**
 * Requests cooperative cancellation of an active native sync pass (`sync_cancel`).
 */
export async function syncCancel(): Promise<boolean> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserCancelWebdavSync();
    }
    return false;
  }
  try {
    return Boolean(await invoke<boolean>('sync_cancel'));
  } catch {
    return false;
  }
}

/**
 * Returns pending deletions held back by the mass-deletion safety guard (`sync_get_pending_deletions`).
 */
export async function syncGetPendingDeletions(): Promise<SyncDeletionItemDto[]> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserGetPendingSyncDeletions();
    }
    return [];
  }
  try {
    const raw = await invoke<SyncDeletionItemDto[]>('sync_get_pending_deletions');
    if (!Array.isArray(raw)) return [];
    return raw
      .filter((item): item is SyncDeletionItemDto => Boolean(item && typeof item.path === 'string'))
      .map((item) => ({
        path: item.path,
        direction: item.direction === 'remote' ? 'remote' : 'local',
      }));
  } catch {
    return [];
  }
}

/**
 * Resolves a paused mass-deletion guard (`'allow' | 'keep' | 'cancel'`). `expected` is the list
 * the user approved: `'allow'` deletes nothing unless a fresh pass would delete exactly it
 * (omitted: the list held back by the last run).
 */
export async function syncResolveDeletionGuard(
  decision: 'allow' | 'keep' | 'cancel',
  expected?: SyncDeletionItemDto[],
): Promise<SyncRunResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return normalizeSyncRunResult(
        await (
          await loadBrowserParity()
        ).browserResolveSyncDeletionGuard(decision, undefined, expected),
      );
    }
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
      needsConfirmation: false,
      pendingDeletions: [],
    };
  }
  const res = await invoke<Partial<SyncRunResult>>('sync_resolve_deletion_guard', {
    decision,
    expected,
  });
  return normalizeSyncRunResult(res);
}

/**
 * Loads recent recorded native sync runs (`sync_get_history`).
 */
export async function syncGetHistory(limit = 50): Promise<SyncHistoryRunDto[]> {
  if (!isTauriRuntime()) return [];
  try {
    const raw = await invoke<SyncHistoryRunDto[]>('sync_get_history', { limit });
    return Array.isArray(raw) ? raw : [];
  } catch {
    return [];
  }
}

/**
 * Clears recorded sync history for the active vault (`sync_clear_history`).
 */
export async function syncClearHistory(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  try {
    return Boolean(await invoke<boolean>('sync_clear_history'));
  } catch {
    return false;
  }
}

/**
 * Queries the active OS credential storage backend (`sync_keychain_status`).
 */
export async function syncKeychainStatus(): Promise<KeychainStatusDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_KEYCHAIN_STATUS };
  }
  try {
    const raw = await invoke<Partial<KeychainStatusDto>>('sync_keychain_status');
    return {
      backend: typeof raw?.backend === 'string' ? raw.backend : 'file-0600',
      available: Boolean(raw?.available),
      storedKeys: typeof raw?.storedKeys === 'number' ? raw.storedKeys : 0,
    };
  } catch {
    return { ...DEFAULT_KEYCHAIN_STATUS };
  }
}

/**
 * Subscribes to live native sync progress events (`brulion:sync-progress`).
 */
export function subscribeSyncProgress(
  onProgress: (progress: SyncProgressDto) => void,
): () => void {
  if (!isTauriRuntime()) {
    return () => {};
  }
  let disposed = false;
  let unlisten: UnlistenFn | null = null;
  void listen<Partial<SyncProgressDto>>(SYNC_PROGRESS_EVENT, (event) => {
    if (disposed || !event.payload) return;
    const p = event.payload;
    onProgress({
      running: Boolean(p.running),
      phase: typeof p.phase === 'string' ? p.phase : '',
      done: typeof p.done === 'number' ? p.done : 0,
      total: typeof p.total === 'number' ? p.total : 0,
      path: typeof p.path === 'string' ? p.path : '',
      bytesDone: typeof p.bytesDone === 'number' ? p.bytesDone : 0,
      changes: typeof p.changes === 'number' ? p.changes : 0,
      errors: typeof p.errors === 'number' ? p.errors : 0,
      elapsedMs: typeof p.elapsedMs === 'number' ? p.elapsedMs : 0,
    });
  })
    .then((fn) => {
      if (disposed) {
        safeUnlisten(fn);
      } else {
        unlisten = fn;
      }
    })
    .catch(() => {
      // Ignore listener setup errors when Tauri event bridge is torn down in tests
    });
  return () => {
    disposed = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

/**
 * Reveals a backup `.zip` file or the backups folder in the host OS file manager / share sheet (`backup_reveal_file`).
 */
export async function backupRevealFile(backupName?: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  try {
    return Boolean(
      await invoke<boolean>('backup_reveal_file', backupName ? { backupName } : {}),
    );
  } catch {
    return false;
  }
}

function normalizeSyncthingConfig(
  raw: Partial<SyncthingConfigDto> | null | undefined,
): SyncthingConfigDto {
  const apiUrl =
    typeof raw?.apiUrl === 'string' && raw.apiUrl.trim().length > 0
      ? raw.apiUrl
      : DEFAULT_SYNCTHING_CONFIG.apiUrl;
  return {
    apiUrl,
    folderId: typeof raw?.folderId === 'string' ? raw.folderId : '',
    hasApiKey: Boolean(raw?.hasApiKey),
    hasStignore: Boolean(raw?.hasStignore),
  };
}

export async function syncthingGetConfig(): Promise<SyncthingConfigDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_SYNCTHING_CONFIG };
  }
  try {
    const res = await invoke<Partial<SyncthingConfigDto>>('syncthing_get_config');
    return normalizeSyncthingConfig(res);
  } catch {
    return { ...DEFAULT_SYNCTHING_CONFIG };
  }
}

export async function syncthingSaveConfig(
  payload: SaveSyncthingConfigPayload,
): Promise<SyncthingConfigDto> {
  if (!isTauriRuntime()) {
    const trimmedUrl = payload.apiUrl.trim().replace(/\/+$/, '');
    return {
      apiUrl: trimmedUrl.length > 0 ? trimmedUrl : DEFAULT_SYNCTHING_CONFIG.apiUrl,
      folderId: payload.folderId.trim(),
      hasApiKey: payload.clearApiKey
        ? false
        : typeof payload.apiKey === 'string' && payload.apiKey.trim().length > 0,
      hasStignore: false,
    };
  }
  const res = await invoke<Partial<SyncthingConfigDto>>('syncthing_save_config', {
    config: payload,
  });
  return normalizeSyncthingConfig(res);
}

export async function syncthingStatus(
  payload?: SaveSyncthingConfigPayload,
): Promise<SyncthingStatusDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      state: 'offline',
      folderId: '',
      folderLabel: '',
      completionPercent: 0,
      needFiles: 0,
      globalFiles: 0,
      needBytes: 0,
      globalBytes: 0,
      connectedDevices: 0,
      errors: 0,
      message: 'Syncthing status helper is available only in the desktop or Android app.',
    };
  }
  try {
    const res = await invoke<Partial<SyncthingStatusDto>>(
      'syncthing_status',
      payload ? { config: payload } : {},
    );
    return {
      ok: Boolean(res?.ok),
      state: typeof res?.state === 'string' ? res.state : 'offline',
      folderId: typeof res?.folderId === 'string' ? res.folderId : '',
      folderLabel: typeof res?.folderLabel === 'string' ? res.folderLabel : '',
      completionPercent: typeof res?.completionPercent === 'number' ? res.completionPercent : 0,
      needFiles: typeof res?.needFiles === 'number' ? res.needFiles : 0,
      globalFiles: typeof res?.globalFiles === 'number' ? res.globalFiles : 0,
      needBytes: typeof res?.needBytes === 'number' ? res.needBytes : 0,
      globalBytes: typeof res?.globalBytes === 'number' ? res.globalBytes : 0,
      connectedDevices: typeof res?.connectedDevices === 'number' ? res.connectedDevices : 0,
      errors: typeof res?.errors === 'number' ? res.errors : 0,
      message: typeof res?.message === 'string' ? res.message : '',
    };
  } catch (err) {
    return {
      ok: false,
      state: 'offline',
      folderId: '',
      folderLabel: '',
      completionPercent: 0,
      needFiles: 0,
      globalFiles: 0,
      needBytes: 0,
      globalBytes: 0,
      connectedDevices: 0,
      errors: 0,
      message: extractNativeErrorMessage(err),
    };
  }
}

export async function syncthingWriteStignore(
  overwrite = false,
): Promise<SyncthingStignoreResult> {
  if (!isTauriRuntime()) {
    throw new Error('Generating .stignore is available only in the desktop or Android app.');
  }
  const res = await invoke<Partial<SyncthingStignoreResult>>('syncthing_write_stignore', {
    overwrite,
  });
  return {
    written: Boolean(res?.written),
    path: typeof res?.path === 'string' ? res.path : '',
    alreadyExisted: Boolean(res?.alreadyExisted),
  };
}
