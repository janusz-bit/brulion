import type { ShellEvent } from './protocol';
import type { WasmBridge } from './transports/wasm';

export const DEFAULT_SNAPSHOT_DB_NAME = 'brulion-wasm';
export const DEFAULT_SNAPSHOT_STORE_NAME = 'vault-snapshots';
export const DEFAULT_SNAPSHOT_KEY = 'brulion:wasm:snapshot:v1';
export const DEFAULT_PERSISTENCE_DEBOUNCE_MS = 500;

export interface SnapshotStorage {
  load(): Promise<string | null>;
  save(json: string): Promise<void>;
  clear(): Promise<void>;
}

export type SnapshotRestoreStatus = 'restored' | 'empty' | 'corrupt' | 'unsupported';

export type SnapshotErrorPhase = 'load' | 'restore' | 'save';

export interface WasmSnapshotPersistenceOptions {
  /**
   * Debounce delay in milliseconds before exporting and saving after `vault.changed`,
   * `theme.changed`, or `settings.changed`. Default: 500.
   */
  debounceMs?: number;
  /** Optional error callback for storage load, snapshot restore, or background save failures. */
  onError?: (phase: SnapshotErrorPhase, error: unknown) => void;
  /**
   * Flush any pending debounced snapshot when the page unloads or becomes hidden
   * (`beforeunload`, `pagehide`, `visibilitychange: hidden`). Default: `true`.
   */
  flushOnPageHide?: boolean;
}

export interface WasmSnapshotPersistence {
  readonly restoreStatus: SnapshotRestoreStatus;
  readonly restoreError: string | null;
  flush(): Promise<void>;
  clear(): Promise<void>;
  dispose(): void;
}

type SyncKeyValueStore = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;

function formatError(err: unknown): string {
  if (err instanceof Error) {
    return err.message;
  }
  return String(err);
}

function resolveBrowserLocalStorage(): SyncKeyValueStore | null {
  try {
    if (typeof window !== 'undefined' && window.localStorage) {
      return window.localStorage;
    }
    const g = globalThis as typeof globalThis & { localStorage?: Storage };
    if (g.localStorage) {
      return g.localStorage;
    }
  } catch {
    // Storage access can throw SecurityError in restricted iframes or privacy modes.
  }
  return null;
}

function resolveBrowserIndexedDb(): IDBFactory | null {
  try {
    if (typeof indexedDB !== 'undefined' && indexedDB) {
      return indexedDB;
    }
  } catch {
    // IndexedDB access can throw SecurityError in restricted environments.
  }
  return null;
}

/**
 * In-memory snapshot storage for unit tests and SSR environments.
 */
export function createMemoryStorage(initialSnapshot: string | null = null): SnapshotStorage {
  let snapshot: string | null = initialSnapshot;
  return {
    load() {
      return Promise.resolve(snapshot);
    },
    save(json: string) {
      snapshot = json;
      return Promise.resolve();
    },
    clear() {
      snapshot = null;
      return Promise.resolve();
    },
  };
}

/**
 * `localStorage`-backed snapshot storage with automatic fallback to in-memory storage
 * when `localStorage` is unavailable (SSR / Web Workers / blocked storage).
 */
export function createLocalStorage(
  key = DEFAULT_SNAPSHOT_KEY,
  backing?: SyncKeyValueStore,
): SnapshotStorage {
  const memoryFallback = createMemoryStorage();
  const resolveStore = (): SyncKeyValueStore | null => backing ?? resolveBrowserLocalStorage();

  return {
    load() {
      const store = resolveStore();
      if (!store) {
        return memoryFallback.load();
      }
      try {
        return Promise.resolve(store.getItem(key));
      } catch {
        return memoryFallback.load();
      }
    },
    save(json: string) {
      const store = resolveStore();
      if (!store) {
        return memoryFallback.save(json);
      }
      try {
        store.setItem(key, json);
        return Promise.resolve();
      } catch (err) {
        return Promise.reject(err);
      }
    },
    clear() {
      const store = resolveStore();
      if (!store) {
        return memoryFallback.clear();
      }
      try {
        store.removeItem(key);
        return Promise.resolve();
      } catch (err) {
        return Promise.reject(err);
      }
    },
  };
}

function openIndexedDb(idb: IDBFactory, dbName: string, storeName: string): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    let request: IDBOpenDBRequest;
    try {
      request = idb.open(dbName, 1);
    } catch (err) {
      reject(err);
      return;
    }

    request.onupgradeneeded = () => {
      const db = request.result;
      if (!db.objectStoreNames.contains(storeName)) {
        db.createObjectStore(storeName);
      }
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () =>
      reject(request.error ?? new Error(`Failed to open IndexedDB "${dbName}"`));
    request.onblocked = () =>
      reject(new Error(`IndexedDB "${dbName}" open request was blocked`));
  });
}

/**
 * Zero-dependency IndexedDB snapshot storage with automatic fallback to `localStorage`
 * (and in-memory storage when neither browser storage API is available or permitted).
 */
export function createIndexedDbStorage(
  dbName = DEFAULT_SNAPSHOT_DB_NAME,
  storeName = DEFAULT_SNAPSHOT_STORE_NAME,
  key = DEFAULT_SNAPSHOT_KEY,
): SnapshotStorage {
  const fallback = createLocalStorage(key);
  let dbPromise: Promise<IDBDatabase> | null = null;
  let useFallback = false;

  const getDatabase = async (): Promise<IDBDatabase | null> => {
    if (useFallback) {
      return null;
    }
    const idb = resolveBrowserIndexedDb();
    if (!idb) {
      useFallback = true;
      return null;
    }
    if (!dbPromise) {
      dbPromise = openIndexedDb(idb, dbName, storeName).then((db) => {
        db.onversionchange = () => {
          db.close();
          dbPromise = null;
        };
        db.onclose = () => {
          dbPromise = null;
        };
        return db;
      });
    }
    try {
      return await dbPromise;
    } catch {
      dbPromise = null;
      useFallback = true;
      return null;
    }
  };

  return {
    async load() {
      const db = await getDatabase();
      if (!db) {
        return fallback.load();
      }
      try {
        return await new Promise<string | null>((resolve, reject) => {
          const tx = db.transaction(storeName, 'readonly');
          const req = tx.objectStore(storeName).get(key);
          req.onsuccess = () => {
            resolve(typeof req.result === 'string' ? req.result : null);
          };
          req.onerror = () =>
            reject(req.error ?? new Error(`Failed to load snapshot from IndexedDB "${dbName}"`));
        });
      } catch {
        dbPromise = null;
        useFallback = true;
        return fallback.load();
      }
    },

    async save(json: string) {
      const db = await getDatabase();
      if (!db) {
        return fallback.save(json);
      }
      try {
        await new Promise<void>((resolve, reject) => {
          const tx = db.transaction(storeName, 'readwrite');
          tx.oncomplete = () => resolve();
          tx.onerror = () =>
            reject(tx.error ?? new Error(`Failed to save snapshot to IndexedDB "${dbName}"`));
          tx.onabort = () =>
            reject(tx.error ?? new Error(`Aborted saving snapshot to IndexedDB "${dbName}"`));
          tx.objectStore(storeName).put(json, key);
        });
      } catch {
        dbPromise = null;
        useFallback = true;
        await fallback.save(json);
      }
    },

    async clear() {
      const db = await getDatabase();
      if (!db) {
        return fallback.clear();
      }
      try {
        await new Promise<void>((resolve, reject) => {
          const tx = db.transaction(storeName, 'readwrite');
          tx.oncomplete = () => resolve();
          tx.onerror = () =>
            reject(tx.error ?? new Error(`Failed to clear snapshot from IndexedDB "${dbName}"`));
          tx.onabort = () =>
            reject(tx.error ?? new Error(`Aborted clearing snapshot from IndexedDB "${dbName}"`));
          tx.objectStore(storeName).delete(key);
        });
      } catch {
        dbPromise = null;
        useFallback = true;
        await fallback.clear();
      }
    },
  };
}

/**
 * The storage `initWebRuntime()` restores from by default: IndexedDB, falling back to
 * `localStorage`, then memory.
 */
export function createDefaultSnapshotStorage(): SnapshotStorage {
  return createIndexedDbStorage();
}

/**
 * Writes a snapshot to browser storage right away (no debounce), so a snapshot the user just
 * imported survives a reload even if the tab closes before the next debounced save.
 */
export async function persistSnapshotNow(
  snapshotJson: string,
  storage: SnapshotStorage = createDefaultSnapshotStorage(),
): Promise<void> {
  await storage.save(snapshotJson);
}

function shouldPersistEvent(eventJson: string): boolean {
  try {
    const parsed = JSON.parse(eventJson) as Partial<ShellEvent>;
    if (parsed.type === 'vault.changed') {
      return parsed.reason !== 'closed';
    }
    return parsed.type === 'theme.changed' || parsed.type === 'settings.changed';
  } catch {
    return false;
  }
}

/**
 * Wires automatic JSON vault snapshot persistence onto a `WasmBridge`:
 *
 * 1. Loads any existing snapshot from `storage` and restores it via `bridge.importSnapshot`
 *    before subscribing to vault events (falling back cleanly to the fresh demo vault if
 *    the stored snapshot is missing or corrupt).
 * 2. Subscribes to `bridge.subscribe` and debounces `bridge.exportSnapshot()` -> `storage.save()`
 *    whenever a `vault.changed` (other than `reason: 'closed'`), `theme.changed`, or
 *    `settings.changed` event arrives.
 * 3. Flushes pending debounced writes on `beforeunload`, `pagehide`, and `visibilitychange`
 *    (`hidden`) in browser environments, and exposes manual `flush()`, `clear()`, and `dispose()`.
 */
export async function attachWasmSnapshotPersistence(
  bridge: WasmBridge,
  storage: SnapshotStorage,
  options?: WasmSnapshotPersistenceOptions,
): Promise<WasmSnapshotPersistence> {
  const debounceMs = Math.max(0, options?.debounceMs ?? DEFAULT_PERSISTENCE_DEBOUNCE_MS);
  const flushOnPageHide = options?.flushOnPageHide ?? true;

  const reportError = (phase: SnapshotErrorPhase, error: unknown): void => {
    if (options?.onError) {
      options.onError(phase, error);
      return;
    }
    console.warn(`[brulion-wasm] snapshot ${phase} failed:`, error);
  };

  let restoreStatus: SnapshotRestoreStatus = 'empty';
  let restoreError: string | null = null;

  if (typeof bridge.importSnapshot !== 'function') {
    restoreStatus = 'unsupported';
  } else {
    let saved: string | null = null;
    let loadFailed = false;
    try {
      saved = await storage.load();
    } catch (err) {
      loadFailed = true;
      restoreError = formatError(err);
      reportError('load', err);
    }

    if (!loadFailed && saved !== null && saved.length > 0) {
      try {
        bridge.importSnapshot(saved);
        restoreStatus = 'restored';
      } catch (err) {
        restoreStatus = 'corrupt';
        restoreError = formatError(err);
        reportError('restore', err);
      }
    }
  }

  let disposed = false;
  let dirty = false;
  let debounceTimer: ReturnType<typeof setTimeout> | null = null;
  let inFlightSave: Promise<void> | null = null;

  const cancelDebounceTimer = () => {
    if (debounceTimer !== null) {
      clearTimeout(debounceTimer);
      debounceTimer = null;
    }
  };

  const runSaveLoop = async (): Promise<void> => {
    while (dirty && !disposed && debounceTimer === null) {
      dirty = false;
      if (typeof bridge.exportSnapshot !== 'function') {
        return;
      }
      try {
        const snapshotJson = bridge.exportSnapshot();
        await storage.save(snapshotJson);
      } catch (err) {
        reportError('save', err);
        return;
      }
    }
  };

  const triggerSave = (): Promise<void> => {
    if (inFlightSave) {
      return inFlightSave;
    }
    const promise = runSaveLoop().finally(() => {
      if (inFlightSave === promise) {
        inFlightSave = null;
      }
      if (dirty && !disposed && debounceTimer === null) {
        void triggerSave();
      }
    });
    inFlightSave = promise;
    return promise;
  };

  const scheduleSave = () => {
    if (disposed || typeof bridge.exportSnapshot !== 'function') {
      return;
    }
    dirty = true;
    cancelDebounceTimer();
    debounceTimer = setTimeout(() => {
      debounceTimer = null;
      if (dirty && !disposed) {
        void triggerSave();
      }
    }, debounceMs);
  };

  const flush = async (): Promise<void> => {
    if (disposed) {
      return;
    }
    cancelDebounceTimer();
    while (!disposed && ((dirty && debounceTimer === null) || inFlightSave !== null)) {
      if (inFlightSave) {
        await inFlightSave;
      } else {
        await triggerSave();
      }
    }
  };

  const clear = async (): Promise<void> => {
    cancelDebounceTimer();
    dirty = false;
    if (inFlightSave) {
      await inFlightSave;
    }
    await storage.clear();
  };

  const unsubscribeBridge = bridge.subscribe((eventJson) => {
    if (disposed) {
      return;
    }
    if (shouldPersistEvent(eventJson)) {
      scheduleSave();
    }
  });

  const cleanupLifecycleListeners: Array<() => void> = [];
  if (flushOnPageHide) {
    const handleFlushEvent = () => {
      if (dirty && !disposed) {
        void flush();
      }
    };
    const handleVisibilityChange = () => {
      if (typeof document !== 'undefined' && document.visibilityState === 'hidden') {
        handleFlushEvent();
      }
    };

    if (typeof window !== 'undefined' && typeof window.addEventListener === 'function') {
      window.addEventListener('beforeunload', handleFlushEvent);
      window.addEventListener('pagehide', handleFlushEvent);
      cleanupLifecycleListeners.push(() => {
        window.removeEventListener('beforeunload', handleFlushEvent);
        window.removeEventListener('pagehide', handleFlushEvent);
      });
    }

    if (typeof document !== 'undefined' && typeof document.addEventListener === 'function') {
      document.addEventListener('visibilitychange', handleVisibilityChange);
      cleanupLifecycleListeners.push(() => {
        document.removeEventListener('visibilitychange', handleVisibilityChange);
      });
    }
  }

  const dispose = (): void => {
    if (disposed) {
      return;
    }
    disposed = true;
    dirty = false;
    cancelDebounceTimer();
    unsubscribeBridge();
    for (const cleanup of cleanupLifecycleListeners) {
      cleanup();
    }
    cleanupLifecycleListeners.length = 0;
  };

  return {
    restoreStatus,
    restoreError,
    flush,
    clear,
    dispose,
  };
}
