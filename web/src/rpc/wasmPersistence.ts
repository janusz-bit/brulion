import type { ShellEvent } from './protocol';
import type { WasmBridge } from './transports/wasm';

export const DEFAULT_SNAPSHOT_DB_NAME = 'brulion-wasm';
export const DEFAULT_SNAPSHOT_STORE_NAME = 'vault-snapshots';
export const DEFAULT_SNAPSHOT_KEY = 'brulion:wasm:snapshot:v1';
export const DEFAULT_PERSISTENCE_DEBOUNCE_MS = 500;
export const DEFAULT_PERSISTENCE_RETRY_BASE_MS = 2_000;
export const DEFAULT_PERSISTENCE_RETRY_MAX_MS = 30_000;
export const DEFAULT_PERSISTENCE_MAX_AUTO_RETRIES = 5;

/** Keys kept beside a snapshot's own key (`<key><suffix>`), in IndexedDB and in `localStorage`. */
export const SNAPSHOT_SAVED_AT_SUFFIX = ':savedAt';
export const SNAPSHOT_REVISION_SUFFIX = ':revision';
/** `<key>:quarantine:<ISO time>` holds a snapshot set aside by "Start fresh". */
export const SNAPSHOT_QUARANTINE_SUFFIX = ':quarantine:';
/** `localStorage` mark: the slot holds a snapshot nobody could read; the next write keeps it. */
export const SNAPSHOT_UNREAD_SUFFIX = ':unread';

/** What is stored: the snapshot's text (`null` when nothing is) and the revision it was saved as. */
export interface StoredSnapshot {
  json: string | null;
  revision: number;
}

/** Where a quarantined snapshot is kept; `localStorage` stands for memory too where there is none. */
export type QuarantineStore = 'indexedDb' | 'localStorage';

/** A snapshot "Start fresh" set aside: a whole notebook under a key of its own. */
export interface QuarantinedSnapshot {
  /** The key it is kept under: `<key>:quarantine:<ISO time>`. */
  key: string;
  store: QuarantineStore;
  /** When it was set aside (ms since the epoch); `null` when the key names no time. */
  quarantinedAt: number | null;
  /** The size of its text as a file (UTF-8 bytes). */
  sizeBytes: number;
}

/** Names one quarantined snapshot: its key and the store it was listed in. */
export type QuarantinedSnapshotRef = Pick<QuarantinedSnapshot, 'key' | 'store'>;

export interface QuarantineListing {
  /** Newest first; those whose key names no time come last. */
  snapshots: QuarantinedSnapshot[];
  /** Why the list may be incomplete (a store could not be read); `null` when every store answered. */
  error: string | null;
}

/** A write was refused: the stored snapshot is not the one this tab's notebook comes from. */
export class SnapshotStaleError extends Error {
  readonly storedRevision: number;
  readonly baseRevision: number;

  constructor(storedRevision: number, baseRevision: number) {
    super(
      `The stored notebook (revision ${storedRevision}) is newer than this tab's (revision ${baseRevision})`,
    );
    this.name = 'SnapshotStaleError';
    this.storedRevision = storedRevision;
    this.baseRevision = baseRevision;
  }
}

/** A save was asked for while saving is paused (recovery dialog, another tab is the writer). */
export class SnapshotSavingPausedError extends Error {
  constructor() {
    super('Saving the notebook is paused in this tab');
    this.name = 'SnapshotSavingPausedError';
  }
}

export interface SnapshotStorage {
  /**
   * The stored snapshot, `null` when nothing is stored. Rejects when the storage could not be
   * opened or read: "nothing stored" and "could not read" are never the same answer.
   */
  load(): Promise<string | null>;
  /** Writes unconditionally. */
  save(json: string): Promise<void>;
  clear(): Promise<void>;
  /** The stored snapshot with its revision; rejects like `load()`. */
  read?(): Promise<StoredSnapshot>;
  /**
   * Writes `json` only if the stored revision still is `baseRevision` (`null` skips the check) and
   * returns the new revision; rejects with `SnapshotStaleError` otherwise, leaving the stored
   * snapshot as it is. The revision only grows, so no tab can save a notebook older than the
   * stored one.
   */
  write?(json: string, baseRevision: number | null): Promise<number>;
  /** Keeps `json` under a key of its own beside the snapshot's and returns that key. */
  quarantine?(json: string): Promise<string>;
  /**
   * The snapshots kept by `quarantine()`, in every store this storage writes to. Never rejects: a
   * store that could not be read is named in `error`, beside what the others hold.
   */
  listQuarantined?(): Promise<QuarantineListing>;
  /**
   * The text of one quarantined snapshot, `null` when it is no longer there. Rejects when its store
   * could not be read, and for a key that is not a quarantine key of this snapshot.
   */
  readQuarantined?(ref: QuarantinedSnapshotRef): Promise<string | null>;
  /**
   * Removes one quarantined snapshot for good (one that is gone already is not an error). Rejects,
   * removing nothing, when its store refused, and for a key that is not a quarantine key of this
   * snapshot: the snapshot in use is never removed this way.
   */
  removeQuarantined?(ref: QuarantinedSnapshotRef): Promise<void>;
  /**
   * Marks the slot as holding a snapshot that could not be read, so the next write that reaches
   * it moves what it finds there to a quarantine key first.
   */
  markUnread?(): void;
}

export type SnapshotRestoreStatus = 'restored' | 'empty' | 'corrupt' | 'unsupported' | 'load_error';

export type SnapshotErrorPhase = 'load' | 'restore' | 'save';

/**
 * Why this tab does not save:
 * - `load_error` — the browser's storage could not be opened or read;
 * - `unrestorable` — the stored snapshot was read, but the shell rejected it (damaged, or another
 *   snapshot version);
 * - `other_tab` — another tab of this browser is the one that saves;
 * - `stale` — a save was refused because the stored notebook is newer than this tab's.
 */
export type PersistenceBlockKind = 'load_error' | 'unrestorable' | 'other_tab' | 'stale';

export interface PersistenceBlock {
  kind: PersistenceBlockKind;
  /** The storage's or the shell's own short message, when there is one. */
  error: string | null;
  /** Whether the stored snapshot's text is at hand (`storedSnapshot()` will not have to read). */
  storedAvailable: boolean;
}

export interface WasmPersistenceState {
  /** `null` while this tab saves normally. */
  blocked: PersistenceBlock | null;
  /** The last save failure's message, or `null` when saving is healthy. */
  saveError: string | null;
  /** Counts the times the notebook in memory was replaced from storage after the start. */
  generation: number;
}

/** What `attachWasmSnapshotPersistence` tells a tab coordinator to call. */
export interface SnapshotTabHandlers {
  /** Another tab became the writer without waiting for this one. */
  onLost(): void;
  /** The writer's place came to this tab by itself (the tab that had it is gone). */
  onGranted(): void | Promise<void>;
  /** Another tab asks to become the writer: save what is pending, then stop saving. */
  onReleaseRequested(): Promise<void>;
}

/** Decides which tab of a browser saves the notebook (`wasmTabs.ts`). */
export interface SnapshotTabCoordinator {
  /** Resolves with whether this tab is the writer. */
  start(handlers: SnapshotTabHandlers): Promise<boolean>;
  /** Makes this tab the writer; the tab that was saves its pending changes first. */
  takeOver(): Promise<void>;
  dispose(): void;
}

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
  /**
   * Initial backoff delay in milliseconds before automatically retrying a failed save
   * (doubles on each consecutive failure up to `maxRetryDelayMs`). Default: 2000.
   */
  retryBaseDelayMs?: number;
  /** Maximum backoff delay in milliseconds between automatic save retries. Default: 30000. */
  maxRetryDelayMs?: number;
  /**
   * Maximum number of automatic retry attempts after a save failure before waiting for
   * `retrySave()`, `flush()`, page hide, or a new edit. Set to `0` to disable automatic
   * retries. Default: 5.
   */
  maxAutoRetries?: number;
  /** Cross-tab coordination; without it this tab always is the writer. */
  tabs?: SnapshotTabCoordinator | null;
  /**
   * Opt-in test-harness flag: bypasses IndexedDB/storage reads and writes completely and never
   * schedules debounce/retry timers or lifecycle flushes. Inactive in normal production sessions.
   */
  harnessBypass?: boolean;
}

export interface WasmSnapshotPersistence {
  readonly restoreStatus: SnapshotRestoreStatus;
  readonly restoreError: string | null;
  /** The current state; the same object until it changes (fit for `useSyncExternalStore`). */
  getState(): WasmPersistenceState;
  subscribe(listener: () => void): () => void;
  /**
   * The stored snapshot's text for a download (`null` when nothing is stored); rejects when the
   * storage still cannot be read.
   */
  storedSnapshot(): Promise<string | null>;
  /** This tab's notebook as a snapshot, for a download before it is replaced. */
  currentSnapshot(): string | null;
  /** Reads and restores the stored snapshot again; saving resumes when that works. */
  retry(): Promise<void>;
  /** Immediately retries saving a pending or previously failed snapshot. */
  retrySave(): Promise<void>;
  /**
   * Continues with the notebook in memory: the stored snapshot is first kept under a quarantine
   * key, then the slot is written anew and saving resumes. Rejects, changing nothing, when the
   * stored snapshot could not be set aside.
   */
  startFresh(): Promise<void>;
  /** Makes this tab the one that saves and loads the stored notebook into it. */
  takeOver(): Promise<void>;
  /**
   * Opt-in harness control: cancels any pending debounce/retry timers, drops queued dirty state,
   * and waits for any already in-flight save to settle.
   */
  cancelPendingSaves?(): Promise<void>;
  /**
   * Opt-in harness control: enables or disables IndexedDB persistence bypass so in-place flow
   * resets never race with debounced saves or touch browser storage.
   */
  setHarnessBypass?(bypass: boolean): void;
  /** Returns whether flow-harness persistence bypass is currently active. */
  isHarnessBypassed?(): boolean;
  flush(): Promise<void>;
  clear(): Promise<void>;
  dispose(): void;
}

type SyncKeyValueStore = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'> &
  Partial<Pick<Storage, 'length' | 'key'>>;

function formatError(err: unknown): string {
  if (err instanceof Error || (typeof DOMException !== 'undefined' && err instanceof DOMException)) {
    const msg = err.message.trim();
    if (msg) return msg;
    if (err.name && err.name !== 'Error') return err.name;
    return 'Unknown error';
  }
  if (err === null || err === undefined) {
    return 'Unknown error';
  }
  const text = String(err).trim();
  return text || 'Unknown error';
}

function asError(err: unknown, fallbackMessage: string): Error {
  if (err instanceof Error) return err;
  if (err === null || err === undefined) return new Error(fallbackMessage);
  return new Error(String(err));
}

function toCount(value: unknown): number {
  const parsed = typeof value === 'number' ? value : value ? Number(value) : 0;
  return Number.isFinite(parsed) && parsed > 0 ? parsed : 0;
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

/** A synchronous string store: `localStorage` or a map in memory. Its calls may throw. */
interface KeyValueSlot {
  get(key: string): string | null;
  set(key: string, value: string): void;
  remove(key: string): void;
  /** Every key of the store. */
  keys(): string[];
}

function createMemorySlot(): KeyValueSlot {
  const values = new Map<string, string>();
  return {
    get: (key) => values.get(key) ?? null,
    set: (key, value) => {
      values.set(key, value);
    },
    remove: (key) => {
      values.delete(key);
    },
    keys: () => [...values.keys()],
  };
}

/**
 * `localStorage` (looked up at each call), or memory where the browser has none (SSR, Web
 * Workers, blocked storage). A `localStorage` that is there but throws is an error, not "empty".
 */
function createBrowserSlot(backing?: SyncKeyValueStore): KeyValueSlot {
  const memory = createMemorySlot();
  const resolveStore = (): SyncKeyValueStore | null => backing ?? resolveBrowserLocalStorage();
  return {
    get(key) {
      const store = resolveStore();
      return store ? store.getItem(key) : memory.get(key);
    },
    set(key, value) {
      const store = resolveStore();
      if (store) store.setItem(key, value);
      else memory.set(key, value);
    },
    remove(key) {
      const store = resolveStore();
      if (store) store.removeItem(key);
      else memory.remove(key);
    },
    keys() {
      const store = resolveStore();
      if (!store) return memory.keys();
      if (typeof store.key !== 'function' || typeof store.length !== 'number') {
        throw new Error('This storage cannot list its keys');
      }
      const keys: string[] = [];
      for (let i = 0; i < store.length; i += 1) {
        const key = store.key(i);
        if (key !== null) keys.push(key);
      }
      return keys;
    },
  };
}

/** One stored copy of the snapshot: its text, when it was saved and as which revision. */
interface SnapshotCopy {
  value: string | null;
  savedAt: number;
  revision: number;
}

function readSlotCopy(slot: KeyValueSlot, key: string): SnapshotCopy {
  return {
    value: slot.get(key),
    savedAt: toCount(slot.get(`${key}${SNAPSHOT_SAVED_AT_SUFFIX}`)),
    revision: toCount(slot.get(`${key}${SNAPSHOT_REVISION_SUFFIX}`)),
  };
}

function quarantineKeyFor(key: string): string {
  return `${key}${SNAPSHOT_QUARANTINE_SUFFIX}${new Date().toISOString()}`;
}

/** The size of `text` written out as UTF-8, counted without making that copy of a whole notebook. */
function utf8ByteLength(text: string): number {
  let bytes = 0;
  for (let i = 0; i < text.length; i += 1) {
    const unit = text.charCodeAt(i);
    if (unit < 0x80) {
      bytes += 1;
    } else if (unit < 0x800) {
      bytes += 2;
    } else if (unit >= 0xd800 && unit <= 0xdbff) {
      const next = i + 1 < text.length ? text.charCodeAt(i + 1) : 0;
      if (next >= 0xdc00 && next <= 0xdfff) {
        bytes += 4;
        i += 1;
      } else {
        // A lone surrogate is written as U+FFFD.
        bytes += 3;
      }
    } else {
      bytes += 3;
    }
  }
  return bytes;
}

function describeQuarantined(
  snapshotKey: string,
  quarantineKey: string,
  store: QuarantineStore,
  text: string,
): QuarantinedSnapshot {
  const at = Date.parse(quarantineKey.slice(snapshotKey.length + SNAPSHOT_QUARANTINE_SUFFIX.length));
  return {
    key: quarantineKey,
    store,
    quarantinedAt: Number.isFinite(at) ? at : null,
    sizeBytes: utf8ByteLength(text),
  };
}

function sortQuarantined(snapshots: QuarantinedSnapshot[]): QuarantinedSnapshot[] {
  return snapshots.sort((a, b) => {
    if (a.quarantinedAt !== b.quarantinedAt) {
      if (a.quarantinedAt === null) return 1;
      if (b.quarantinedAt === null) return -1;
      return b.quarantinedAt - a.quarantinedAt;
    }
    return a.key < b.key ? -1 : a.key > b.key ? 1 : 0;
  });
}

/** Refuses every key but `<snapshotKey>:quarantine:…`: the snapshot in use is not read or removed here. */
function assertQuarantineKey(snapshotKey: string, candidate: string): void {
  if (!candidate.startsWith(`${snapshotKey}${SNAPSHOT_QUARANTINE_SUFFIX}`)) {
    throw new Error(`"${candidate}" is not a quarantined snapshot of "${snapshotKey}"`);
  }
}

/** The quarantined snapshots a key-value slot holds; throws when the slot cannot be read. */
function listSlotQuarantined(slot: KeyValueSlot, key: string): QuarantinedSnapshot[] {
  const prefix = `${key}${SNAPSHOT_QUARANTINE_SUFFIX}`;
  const found: QuarantinedSnapshot[] = [];
  for (const candidate of slot.keys()) {
    if (!candidate.startsWith(prefix)) continue;
    const text = slot.get(candidate);
    if (text !== null) {
      found.push(describeQuarantined(key, candidate, 'localStorage', text));
    }
  }
  return found;
}

function createSlotStorage(slot: KeyValueSlot, key: string): SnapshotStorage {
  const revisionKey = `${key}${SNAPSHOT_REVISION_SUFFIX}`;
  const write = async (json: string, baseRevision: number | null): Promise<number> => {
    const stored = toCount(slot.get(revisionKey));
    if (baseRevision !== null && baseRevision !== stored) {
      throw new SnapshotStaleError(stored, baseRevision);
    }
    slot.set(key, json);
    slot.set(revisionKey, String(stored + 1));
    return stored + 1;
  };
  return {
    async load() {
      return slot.get(key);
    },
    async read() {
      const copy = readSlotCopy(slot, key);
      return { json: copy.value, revision: copy.revision };
    },
    write,
    async save(json: string) {
      await write(json, null);
    },
    // The revision stays: a tab that still holds the cleared notebook is refused its next save.
    async clear() {
      slot.remove(key);
    },
    async quarantine(json: string) {
      const quarantineKey = quarantineKeyFor(key);
      slot.set(quarantineKey, json);
      return quarantineKey;
    },
    async listQuarantined() {
      try {
        return { snapshots: sortQuarantined(listSlotQuarantined(slot, key)), error: null };
      } catch (err) {
        return { snapshots: [], error: formatError(err) };
      }
    },
    async readQuarantined(ref) {
      assertQuarantineKey(key, ref.key);
      return ref.store === 'localStorage' ? slot.get(ref.key) : null;
    },
    async removeQuarantined(ref) {
      assertQuarantineKey(key, ref.key);
      if (ref.store === 'localStorage') slot.remove(ref.key);
    },
  };
}

/**
 * In-memory snapshot storage for unit tests and SSR environments.
 */
export function createMemoryStorage(initialSnapshot: string | null = null): SnapshotStorage {
  const slot = createMemorySlot();
  if (initialSnapshot !== null) {
    slot.set(DEFAULT_SNAPSHOT_KEY, initialSnapshot);
  }
  return createSlotStorage(slot, DEFAULT_SNAPSHOT_KEY);
}

/**
 * `localStorage`-backed snapshot storage with automatic fallback to in-memory storage
 * when `localStorage` is unavailable (SSR / Web Workers / blocked storage).
 */
export function createLocalStorage(
  key = DEFAULT_SNAPSHOT_KEY,
  backing?: SyncKeyValueStore,
): SnapshotStorage {
  return createSlotStorage(createBrowserSlot(backing), key);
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

/** Of the IndexedDB copy and the `localStorage` one, the copy a start restores. */
function pickCopy(idbCopy: SnapshotCopy | null, fallbackCopy: SnapshotCopy): SnapshotCopy {
  if (idbCopy && idbCopy.value !== null && fallbackCopy.value !== null) {
    return fallbackCopy.savedAt > idbCopy.savedAt ? fallbackCopy : idbCopy;
  }
  if (idbCopy && idbCopy.value !== null) return idbCopy;
  if (fallbackCopy.value !== null) return fallbackCopy;
  return {
    value: null,
    savedAt: 0,
    revision: Math.max(idbCopy?.revision ?? 0, fallbackCopy.revision),
  };
}

/**
 * Zero-dependency IndexedDB snapshot storage. A browser without IndexedDB keeps the snapshot in
 * `localStorage` (in memory when that is missing too), and so does a write IndexedDB refuses.
 *
 * Reading never mistakes a failure for an empty storage: when IndexedDB cannot be opened or read
 * and `localStorage` holds no newer copy, `load()` / `read()` reject. Each write is a
 * compare-and-swap on the revision kept beside the snapshot (`<key>:revision`), done inside one
 * IndexedDB transaction, so of two tabs the one whose notebook is older is refused.
 */
export function createIndexedDbStorage(
  dbName = DEFAULT_SNAPSHOT_DB_NAME,
  storeName = DEFAULT_SNAPSHOT_STORE_NAME,
  key = DEFAULT_SNAPSHOT_KEY,
): SnapshotStorage {
  const fallback = createBrowserSlot();
  const tsKey = `${key}${SNAPSHOT_SAVED_AT_SUFFIX}`;
  const revisionKey = `${key}${SNAPSHOT_REVISION_SUFFIX}`;
  const unreadKey = `${key}${SNAPSHOT_UNREAD_SUFFIX}`;
  let dbPromise: Promise<IDBDatabase> | null = null;
  let lastSavedAt = 0;

  const nextSavedAt = (): number => {
    const now = Date.now();
    lastSavedAt = now > lastSavedAt ? now : lastSavedAt + 1;
    return lastSavedAt;
  };

  /** The database; `null` in a browser without IndexedDB. Rejects when it cannot be opened. */
  const openDatabase = async (): Promise<IDBDatabase | null> => {
    const idb = resolveBrowserIndexedDb();
    if (!idb) {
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
    } catch (err) {
      dbPromise = null;
      throw asError(err, `Failed to open IndexedDB "${dbName}"`);
    }
  };

  /** Reads the snapshot, its time and its revision through `store`, inside its transaction. */
  const readCopyIn = (
    store: IDBObjectStore,
    done: (copy: SnapshotCopy) => void,
    fail: (err: unknown) => void,
  ): void => {
    const valueReq = store.get(key);
    const tsReq = store.get(tsKey);
    const revisionReq = store.get(revisionKey);
    let remaining = 3;
    let failed = false;
    const failOnce = (err: unknown) => {
      if (failed) return;
      failed = true;
      fail(err);
    };
    const doneOne = () => {
      remaining -= 1;
      if (remaining > 0 || failed) return;
      const raw: unknown = valueReq.result;
      if (raw !== undefined && raw !== null && typeof raw !== 'string') {
        failOnce(new Error(`The snapshot stored in IndexedDB "${dbName}" is not text`));
        return;
      }
      done({
        value: typeof raw === 'string' ? raw : null,
        savedAt: toCount(tsReq.result),
        revision: toCount(revisionReq.result),
      });
    };
    for (const req of [valueReq, tsReq, revisionReq]) {
      req.onsuccess = doneOne;
      req.onerror = () =>
        failOnce(req.error ?? new Error(`Failed to load snapshot from IndexedDB "${dbName}"`));
    }
  };

  const read = async (): Promise<StoredSnapshot> => {
    let idbCopy: SnapshotCopy | null = null;
    let idbError: Error | null = null;
    try {
      const db = await openDatabase();
      if (db) {
        idbCopy = await new Promise<SnapshotCopy>((resolve, reject) => {
          const tx = db.transaction(storeName, 'readonly');
          tx.onabort = () =>
            reject(tx.error ?? new Error(`Aborted loading snapshot from IndexedDB "${dbName}"`));
          readCopyIn(tx.objectStore(storeName), resolve, reject);
        });
      }
    } catch (err) {
      dbPromise = null;
      idbError = asError(err, `Failed to load snapshot from IndexedDB "${dbName}"`);
    }

    const fallbackCopy = readSlotCopy(fallback, key);
    // A copy in localStorage was written after IndexedDB last failed (a successful IndexedDB
    // write removes it), so it is the newest one. Without it nothing says what IndexedDB holds.
    if (idbError !== null && fallbackCopy.value === null) {
      throw idbError;
    }
    const picked = pickCopy(idbCopy, fallbackCopy);
    return { json: picked.value, revision: picked.revision };
  };

  const write = async (json: string, baseRevision: number | null): Promise<number> => {
    const savedAt = nextSavedAt();
    const fallbackCopy = readSlotCopy(fallback, key);
    let db: IDBDatabase | null = null;
    try {
      db = await openDatabase();
    } catch {
      db = null;
    }

    if (db) {
      const database = db;
      try {
        const outcome = await new Promise<{ revision: number; stale: boolean }>(
          (resolve, reject) => {
            const tx = database.transaction(storeName, 'readwrite');
            let result: { revision: number; stale: boolean } | null = null;
            tx.oncomplete = () => {
              if (result) resolve(result);
              else reject(new Error(`Saving snapshot to IndexedDB "${dbName}" wrote nothing`));
            };
            tx.onerror = () =>
              reject(tx.error ?? new Error(`Failed to save snapshot to IndexedDB "${dbName}"`));
            tx.onabort = () =>
              reject(tx.error ?? new Error(`Aborted saving snapshot to IndexedDB "${dbName}"`));
            const store = tx.objectStore(storeName);
            readCopyIn(
              store,
              (idbCopy) => {
                try {
                  const current = pickCopy(idbCopy, fallbackCopy);
                  if (baseRevision !== null && current.revision !== baseRevision) {
                    result = { revision: current.revision, stale: true };
                    return;
                  }
                  const revision = Math.max(idbCopy.revision, fallbackCopy.revision) + 1;
                  if (idbCopy.value !== null && fallback.get(unreadKey) !== null) {
                    // Nobody could read this snapshot when the user chose to start fresh.
                    store.put(idbCopy.value, quarantineKeyFor(key));
                  }
                  store.put(json, key);
                  store.put(savedAt, tsKey);
                  store.put(revision, revisionKey);
                  result = { revision, stale: false };
                } catch (err) {
                  reject(err);
                  try {
                    tx.abort();
                  } catch {
                    // The transaction is over already.
                  }
                }
              },
              (err) => {
                reject(err);
                try {
                  tx.abort();
                } catch {
                  // The transaction is over already.
                }
              },
            );
          },
        );
        if (outcome.stale) {
          throw new SnapshotStaleError(outcome.revision, baseRevision ?? 0);
        }
        // The newest copy is in IndexedDB now; a reload must not pick an older one.
        try {
          fallback.remove(key);
          fallback.remove(tsKey);
          fallback.remove(revisionKey);
          fallback.remove(unreadKey);
        } catch {
          // Ignore secondary cleanup error.
        }
        return outcome.revision;
      } catch (err) {
        if (err instanceof SnapshotStaleError) {
          throw err;
        }
        dbPromise = null;
      }
    }

    // No IndexedDB, or it refused the write: localStorage keeps the snapshot, and its newer
    // `savedAt` makes it the copy the next start restores.
    if (
      baseRevision !== null &&
      fallbackCopy.value !== null &&
      fallbackCopy.revision !== baseRevision
    ) {
      throw new SnapshotStaleError(fallbackCopy.revision, baseRevision);
    }
    const revision = Math.max(fallbackCopy.revision, baseRevision ?? 0) + 1;
    fallback.set(key, json);
    fallback.set(tsKey, String(savedAt));
    fallback.set(revisionKey, String(revision));
    return revision;
  };

  return {
    read,
    write,

    async load() {
      return (await read()).json;
    },

    async save(json: string) {
      await write(json, null);
    },

    // The revision stays (see `createSlotStorage`).
    async clear() {
      try {
        const db = await openDatabase();
        if (db) {
          await new Promise<void>((resolve, reject) => {
            const tx = db.transaction(storeName, 'readwrite');
            tx.oncomplete = () => resolve();
            tx.onerror = () =>
              reject(tx.error ?? new Error(`Failed to clear snapshot from IndexedDB "${dbName}"`));
            tx.onabort = () =>
              reject(tx.error ?? new Error(`Aborted clearing snapshot from IndexedDB "${dbName}"`));
            const store = tx.objectStore(storeName);
            store.delete(key);
            store.delete(tsKey);
          });
        }
      } catch {
        dbPromise = null;
      }
      try {
        fallback.remove(key);
        fallback.remove(tsKey);
      } catch {
        // Ignore secondary cleanup error.
      }
    },

    async quarantine(json: string) {
      const quarantineKey = quarantineKeyFor(key);
      try {
        const db = await openDatabase();
        if (db) {
          await new Promise<void>((resolve, reject) => {
            const tx = db.transaction(storeName, 'readwrite');
            tx.oncomplete = () => resolve();
            tx.onerror = () =>
              reject(tx.error ?? new Error(`Failed to keep snapshot in IndexedDB "${dbName}"`));
            tx.onabort = () =>
              reject(tx.error ?? new Error(`Aborted keeping snapshot in IndexedDB "${dbName}"`));
            tx.objectStore(storeName).put(json, quarantineKey);
          });
          return quarantineKey;
        }
      } catch {
        dbPromise = null;
      }
      fallback.set(quarantineKey, json);
      return quarantineKey;
    },

    async listQuarantined() {
      const prefix = `${key}${SNAPSHOT_QUARANTINE_SUFFIX}`;
      const snapshots: QuarantinedSnapshot[] = [];
      let error: string | null = null;
      try {
        const db = await openDatabase();
        if (db) {
          const inIdb = await new Promise<QuarantinedSnapshot[]>((resolve, reject) => {
            const tx = db.transaction(storeName, 'readonly');
            const found: QuarantinedSnapshot[] = [];
            const fail = () =>
              reject(
                tx.error ??
                  new Error(`Failed to list quarantined snapshots in IndexedDB "${dbName}"`),
              );
            tx.oncomplete = () => resolve(found);
            tx.onerror = fail;
            tx.onabort = fail;
            const store = tx.objectStore(storeName);
            // The store holds a handful of keys: the snapshot's own and one per quarantined copy.
            const keysReq = store.getAllKeys();
            keysReq.onsuccess = () => {
              for (const candidate of keysReq.result) {
                if (typeof candidate !== 'string' || !candidate.startsWith(prefix)) continue;
                const valueReq = store.get(candidate);
                valueReq.onsuccess = () => {
                  const text: unknown = valueReq.result;
                  if (typeof text === 'string') {
                    found.push(describeQuarantined(key, candidate, 'indexedDb', text));
                  }
                };
              }
            };
          });
          snapshots.push(...inIdb);
        }
      } catch (err) {
        dbPromise = null;
        error = formatError(err);
      }
      try {
        snapshots.push(...listSlotQuarantined(fallback, key));
      } catch (err) {
        error ??= formatError(err);
      }
      return { snapshots: sortQuarantined(snapshots), error };
    },

    async readQuarantined(ref) {
      assertQuarantineKey(key, ref.key);
      if (ref.store === 'localStorage') {
        return fallback.get(ref.key);
      }
      try {
        const db = await openDatabase();
        if (!db) return null;
        return await new Promise<string | null>((resolve, reject) => {
          const tx = db.transaction(storeName, 'readonly');
          let text: string | null = null;
          const fail = () =>
            reject(
              tx.error ??
                new Error(`Failed to read a quarantined snapshot from IndexedDB "${dbName}"`),
            );
          tx.oncomplete = () => resolve(text);
          tx.onerror = fail;
          tx.onabort = fail;
          const req = tx.objectStore(storeName).get(ref.key);
          req.onsuccess = () => {
            const raw: unknown = req.result;
            text = typeof raw === 'string' ? raw : null;
          };
        });
      } catch (err) {
        dbPromise = null;
        throw asError(err, `Failed to read a quarantined snapshot from IndexedDB "${dbName}"`);
      }
    },

    async removeQuarantined(ref) {
      assertQuarantineKey(key, ref.key);
      if (ref.store === 'localStorage') {
        fallback.remove(ref.key);
        return;
      }
      try {
        const db = await openDatabase();
        if (!db) return;
        await new Promise<void>((resolve, reject) => {
          const tx = db.transaction(storeName, 'readwrite');
          const fail = () =>
            reject(
              tx.error ??
                new Error(`Failed to remove a quarantined snapshot from IndexedDB "${dbName}"`),
            );
          tx.oncomplete = () => resolve();
          tx.onerror = fail;
          tx.onabort = fail;
          tx.objectStore(storeName).delete(ref.key);
        });
      } catch (err) {
        dbPromise = null;
        throw asError(err, `Failed to remove a quarantined snapshot from IndexedDB "${dbName}"`);
      }
    },

    markUnread() {
      try {
        fallback.set(unreadKey, '1');
      } catch {
        // Without the mark the snapshot is still kept by IndexedDB refusing the write.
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

/** The persistence attached to the running shell, if any (`persistSnapshotNow`). */
let activePersistence: {
  persistNow(snapshotJson: string): Promise<void>;
  cancelPendingSaves(): Promise<void>;
  setHarnessBypass(bypass: boolean): void;
  isHarnessBypassed(): boolean;
  storage: SnapshotStorage;
} | null = null;

/** Opt-in flow-harness bypass flag (always `false` in normal production sessions). */
let globalHarnessBypass = false;

/** Returns whether flow-harness IndexedDB persistence bypass is currently enabled. */
export function isWasmPersistenceHarnessBypassed(): boolean {
  return globalHarnessBypass || Boolean(activePersistence?.isHarnessBypassed());
}

/**
 * Opt-in flow-harness control: toggles IndexedDB persistence bypass globally and on any currently
 * attached `WasmSnapshotPersistence` instance. Inactive in normal production sessions.
 */
export function setWasmPersistenceHarnessBypass(bypass: boolean): void {
  globalHarnessBypass = Boolean(bypass);
  activePersistence?.setHarnessBypass(globalHarnessBypass);
}

/**
 * Opt-in flow-harness control: cancels all pending debounce/retry timers on the active
 * `WasmSnapshotPersistence` instance and awaits any already in-flight save.
 */
export async function cancelActiveWasmPersistenceSaves(): Promise<void> {
  await activePersistence?.cancelPendingSaves();
}

/** The storage the running shell saves to; the default one when no persistence is attached. */
function currentSnapshotStorage(storage?: SnapshotStorage): SnapshotStorage {
  return storage ?? activePersistence?.storage ?? createDefaultSnapshotStorage();
}

/**
 * The snapshots "Start fresh" set aside (Backups lists them), from `storage` or, without one,
 * from the storage of the attached persistence. A storage that keeps nothing aside lists nothing.
 */
export async function listQuarantinedSnapshots(
  storage?: SnapshotStorage,
): Promise<QuarantineListing> {
  const target = currentSnapshotStorage(storage);
  return target.listQuarantined
    ? await target.listQuarantined()
    : { snapshots: [], error: null };
}

/** The text of one quarantined snapshot (`null` when it is gone); see `SnapshotStorage`. */
export async function readQuarantinedSnapshot(
  ref: QuarantinedSnapshotRef,
  storage?: SnapshotStorage,
): Promise<string | null> {
  const target = currentSnapshotStorage(storage);
  return target.readQuarantined ? await target.readQuarantined(ref) : null;
}

/** Removes one quarantined snapshot for good; see `SnapshotStorage`. */
export async function removeQuarantinedSnapshot(
  ref: QuarantinedSnapshotRef,
  storage?: SnapshotStorage,
): Promise<void> {
  const target = currentSnapshotStorage(storage);
  if (!target.removeQuarantined) {
    throw new Error('This storage cannot remove a quarantined snapshot');
  }
  await target.removeQuarantined(ref);
}

/**
 * Writes a snapshot to browser storage right away (no debounce), so a snapshot the user just
 * imported survives a reload even if the tab closes before the next debounced save.
 *
 * Without an explicit `storage` the write goes through the attached persistence: it is refused
 * (`SnapshotSavingPausedError`) while saving is paused, and it is a compare-and-swap like every
 * other save.
 */
export async function persistSnapshotNow(
  snapshotJson: string,
  storage?: SnapshotStorage,
): Promise<void> {
  if (storage) {
    await storage.save(snapshotJson);
    return;
  }
  if (activePersistence) {
    await activePersistence.persistNow(snapshotJson);
    return;
  }
  if (globalHarnessBypass) {
    return;
  }
  await createDefaultSnapshotStorage().save(snapshotJson);
}

const PERSIST_TRIGGER_RPC_METHODS = new Set<string>([
  'spell.setConfig',
  'spell.addWord',
  'spell.ignoreWord',
  'settings.set',
  'theme.setAppearance',
  'theme.resetLook',
  'extensions.toggle',
  'extensions.saveSource',
  'extensions.restoreBuiltIn',
  'extensions.approveVersion',
  'extensions.setSetting',
  'extensions.resetSettings',
  'reminders.dismissMissed',
]);

function shouldPersistEvent(eventJson: string): boolean {
  try {
    const parsed = JSON.parse(eventJson) as Partial<ShellEvent>;
    if (parsed.type === 'vault.changed') {
      return parsed.reason !== 'closed';
    }
    return (
      parsed.type === 'theme.changed' ||
      parsed.type === 'settings.changed' ||
      parsed.type === 'extensions.changed'
    );
  } catch {
    return false;
  }
}

/**
 * Wires automatic JSON vault snapshot persistence onto a `WasmBridge`:
 *
 * 1. Becomes the tab that saves, or learns that another tab is (`options.tabs`), then loads the
 *    stored snapshot from `storage` and restores it via `bridge.importSnapshot`.
 * 2. Subscribes to `bridge.subscribe` and debounces `bridge.exportSnapshot()` -> `storage.write()`
 *    whenever a `vault.changed` (other than `reason: 'closed'`), `theme.changed`, or
 *    `settings.changed` event arrives, as well as when settings-mutating RPCs (`spell.setConfig`,
 *    etc.) complete without emitting a `ShellEvent`. Each write names the revision this tab's
 *    notebook comes from and is refused when the stored one is newer.
 * 3. Flushes pending debounced writes on `beforeunload`, `pagehide`, and `visibilitychange`
 *    (`hidden`) in browser environments, and exposes manual `flush()`, `clear()`, and `dispose()`.
 *
 * Nothing is saved while `getState().blocked` is set: when the storage could not be read
 * (`load_error`) or the shell rejected the stored snapshot (`unrestorable`), until the user picks
 * `retry()` or `startFresh()`; and while another tab is the writer (`other_tab`, `stale`), until
 * `takeOver()`. The stored snapshot stays as it is all that time.
 */
export async function attachWasmSnapshotPersistence(
  bridge: WasmBridge,
  storage: SnapshotStorage,
  options?: WasmSnapshotPersistenceOptions,
): Promise<WasmSnapshotPersistence> {
  const debounceMs = Math.max(0, options?.debounceMs ?? DEFAULT_PERSISTENCE_DEBOUNCE_MS);
  const flushOnPageHide = options?.flushOnPageHide ?? true;
  const retryBaseDelayMs = Math.max(
    0,
    options?.retryBaseDelayMs ?? DEFAULT_PERSISTENCE_RETRY_BASE_MS,
  );
  const maxRetryDelayMs = Math.max(
    retryBaseDelayMs,
    options?.maxRetryDelayMs ?? DEFAULT_PERSISTENCE_RETRY_MAX_MS,
  );
  const maxAutoRetries = Math.max(
    0,
    Math.floor(options?.maxAutoRetries ?? DEFAULT_PERSISTENCE_MAX_AUTO_RETRIES),
  );
  const tabs = options?.tabs ?? null;

  const reportError = (phase: SnapshotErrorPhase, error: unknown): void => {
    if (options?.onError) {
      options.onError(phase, error);
      return;
    }
    console.warn(`[brulion-wasm] snapshot ${phase} failed:`, error);
  };

  const readStored = async (): Promise<StoredSnapshot> =>
    storage.read ? await storage.read() : { json: await storage.load(), revision: 0 };
  const writeStored = async (json: string, base: number | null): Promise<number> => {
    if (storage.write) {
      return await storage.write(json, base);
    }
    await storage.save(json);
    return (base ?? 0) + 1;
  };

  let restoreStatus: SnapshotRestoreStatus = 'empty';
  let restoreError: string | null = null;
  /** Set until the user chooses what to do with a storage or a snapshot that cannot be used. */
  let recovery: {
    kind: 'load_error' | 'unrestorable';
    error: string;
    raw: string | null;
  } | null = null;
  /** Set while another tab saves the notebook. */
  let tabBlock: 'other_tab' | 'stale' | null = null;
  /** The stored revision this tab's notebook comes from; `null` writes without the check. */
  let baseRevision: number | null = null;
  let generation = 0;
  /** `importSnapshot` is running: its `vault.changed` is not an edit to save. */
  let restoring = false;

  let disposed = false;
  let harnessBypassed = options?.harnessBypass ?? globalHarnessBypass;
  let dirty = false;
  let saveError: string | null = null;
  let autoRetryCount = 0;
  let debounceTimer: ReturnType<typeof setTimeout> | null = null;
  let retryTimer: ReturnType<typeof setTimeout> | null = null;
  let inFlightSave: Promise<boolean> | null = null;
  const readRevision = (): number | null => {
    if (typeof bridge.persistenceRevision !== 'function') return null;
    try {
      const value = bridge.persistenceRevision();
      return typeof value === 'number' && Number.isFinite(value) ? value : null;
    } catch {
      return null;
    }
  };
  let lastSavedRevision: number | null = null;

  const computeState = (): WasmPersistenceState => ({
    blocked: recovery
      ? { kind: recovery.kind, error: recovery.error, storedAvailable: recovery.raw !== null }
      : tabBlock
        ? { kind: tabBlock, error: null, storedAvailable: false }
        : null,
    saveError,
    generation,
  });
  let state = computeState();
  const stateListeners = new Set<() => void>();
  const publish = (): void => {
    const next = computeState();
    const a = state.blocked;
    const b = next.blocked;
    const sameBlock =
      a === b ||
      (a !== null &&
        b !== null &&
        a.kind === b.kind &&
        a.error === b.error &&
        a.storedAvailable === b.storedAvailable);
    if (sameBlock && state.saveError === next.saveError && state.generation === next.generation) {
      return;
    }
    state = next;
    for (const listener of Array.from(stateListeners)) {
      listener();
    }
  };

  const canSave = (): boolean =>
    !disposed && !harnessBypassed && recovery === null && tabBlock === null;

  const cancelDebounceTimer = () => {
    if (debounceTimer !== null) {
      clearTimeout(debounceTimer);
      debounceTimer = null;
    }
  };

  const cancelRetryTimer = () => {
    if (retryTimer !== null) {
      clearTimeout(retryTimer);
      retryTimer = null;
    }
  };

  /**
   * Reads the stored snapshot and puts it into the shell. A storage that cannot be read and a
   * snapshot the shell rejects both end as `recovery`, with the stored snapshot left alone.
   * Resolves with whether the shell's notebook was replaced.
   */
  const restoreFromStorage = async (): Promise<boolean> => {
    if (typeof bridge.importSnapshot !== 'function') {
      restoreStatus = 'unsupported';
      return false;
    }
    let stored: StoredSnapshot;
    try {
      stored = await readStored();
    } catch (err) {
      restoreStatus = 'load_error';
      restoreError = formatError(err);
      recovery = { kind: 'load_error', error: restoreError, raw: null };
      reportError('load', err);
      return false;
    }
    baseRevision = stored.revision;
    if (stored.json !== null && stored.json.length > 0) {
      restoring = true;
      try {
        bridge.importSnapshot(stored.json);
      } catch (err) {
        restoreStatus = 'corrupt';
        restoreError = formatError(err);
        recovery = { kind: 'unrestorable', error: restoreError, raw: stored.json };
        reportError('restore', err);
        return false;
      } finally {
        restoring = false;
      }
      restoreStatus = 'restored';
      restoreError = null;
      recovery = null;
      return true;
    }
    restoreStatus = 'empty';
    restoreError = null;
    recovery = null;
    return false;
  };

  /**
   * Replaces the notebook in memory with the stored one, dropping what was pending here. With
   * nothing stored (or nothing restorable) the notebook in memory stays.
   */
  const reloadFromStorage = async (): Promise<void> => {
    cancelDebounceTimer();
    cancelRetryTimer();
    if (inFlightSave) {
      await inFlightSave;
    }
    const replaced = await restoreFromStorage();
    cancelDebounceTimer();
    cancelRetryTimer();
    saveError = null;
    autoRetryCount = 0;
    lastSavedRevision = readRevision();
    if (replaced) {
      dirty = false;
      generation += 1;
    }
  };

  /** Recovery actions and tab changes run one after another. */
  let queue: Promise<unknown> = Promise.resolve();
  const enqueue = <T>(task: () => Promise<T>): Promise<T> => {
    const run = queue.then(task, task);
    queue = run.catch(() => {});
    return run;
  };

  const scheduleAutoRetry = () => {
    if (!canSave() || retryTimer !== null || autoRetryCount >= maxAutoRetries) {
      return;
    }
    const delay = Math.min(maxRetryDelayMs, retryBaseDelayMs * 2 ** autoRetryCount);
    autoRetryCount += 1;
    retryTimer = setTimeout(() => {
      retryTimer = null;
      if (dirty && canSave() && debounceTimer === null) {
        void triggerSave();
      }
    }, delay);
  };

  const runSaveLoop = async (): Promise<boolean> => {
    while (dirty && canSave() && debounceTimer === null) {
      dirty = false;
      if (typeof bridge.exportSnapshot !== 'function') {
        return true;
      }
      try {
        const revAtSnapshot = readRevision();
        const snapshotJson = bridge.exportSnapshot();
        baseRevision = await writeStored(snapshotJson, baseRevision);
        if (revAtSnapshot !== null) {
          lastSavedRevision = revAtSnapshot;
        }
        autoRetryCount = 0;
        cancelRetryTimer();
        if (saveError !== null) {
          saveError = null;
          publish();
        }
      } catch (err) {
        if (disposed) {
          return false;
        }
        if (err instanceof SnapshotStaleError) {
          // Another tab saved a newer notebook: this one must not be written over it.
          dirty = true;
          tabBlock = 'stale';
          saveError = null;
          autoRetryCount = 0;
          cancelDebounceTimer();
          cancelRetryTimer();
          publish();
        } else {
          dirty = true;
          saveError = formatError(err);
          if (debounceTimer === null) {
            scheduleAutoRetry();
          }
          publish();
        }
        reportError('save', err);
        return false;
      }
    }
    return true;
  };

  const triggerSave = (): Promise<boolean> => {
    if (inFlightSave) {
      return inFlightSave;
    }
    let succeeded = false;
    const promise = runSaveLoop()
      .then((ok) => {
        succeeded = ok;
        return ok;
      })
      .finally(() => {
        if (inFlightSave === promise) {
          inFlightSave = null;
        }
        if (succeeded && dirty && canSave() && debounceTimer === null && retryTimer === null) {
          void triggerSave();
        }
      });
    inFlightSave = promise;
    return promise;
  };

  const scheduleSave = () => {
    if (disposed || harnessBypassed || typeof bridge.exportSnapshot !== 'function') {
      return;
    }
    dirty = true;
    if (!canSave()) {
      return;
    }
    autoRetryCount = 0;
    cancelDebounceTimer();
    cancelRetryTimer();
    debounceTimer = setTimeout(() => {
      debounceTimer = null;
      if (dirty && canSave()) {
        void triggerSave();
      }
    }, debounceMs);
  };

  const cancelPendingSaves = async (): Promise<void> => {
    dirty = false;
    autoRetryCount = 0;
    cancelDebounceTimer();
    cancelRetryTimer();
    if (inFlightSave) {
      await inFlightSave;
      dirty = false;
      autoRetryCount = 0;
      cancelDebounceTimer();
      cancelRetryTimer();
    }
  };

  const setHarnessBypass = (bypass: boolean): void => {
    const next = Boolean(bypass);
    harnessBypassed = next;
    if (next) {
      dirty = false;
      autoRetryCount = 0;
      cancelDebounceTimer();
      cancelRetryTimer();
    } else {
      lastSavedRevision = readRevision();
    }
  };

  const isHarnessBypassed = (): boolean => harnessBypassed;

  const flush = async (): Promise<void> => {
    if (!canSave()) {
      return;
    }
    cancelDebounceTimer();
    cancelRetryTimer();
    while (canSave()) {
      if (inFlightSave) {
        const ok = await inFlightSave;
        if (!ok) {
          return;
        }
        continue;
      }
      if (!dirty || debounceTimer !== null || retryTimer !== null) {
        return;
      }
      const ok = await triggerSave();
      if (!ok) {
        return;
      }
    }
  };

  const retrySave = async (): Promise<void> => {
    if (!canSave()) {
      return;
    }
    if (inFlightSave) {
      await inFlightSave;
    }
    if (!canSave()) {
      return;
    }
    if (saveError !== null) {
      dirty = true;
    }
    autoRetryCount = 0;
    cancelDebounceTimer();
    cancelRetryTimer();
    await flush();
  };

  const clear = async (): Promise<void> => {
    cancelDebounceTimer();
    cancelRetryTimer();
    dirty = false;
    if (inFlightSave) {
      await inFlightSave;
    }
    cancelDebounceTimer();
    cancelRetryTimer();
    dirty = false;
    autoRetryCount = 0;
    await storage.clear();
    if (saveError !== null) {
      saveError = null;
      publish();
    }
  };

  const persistNow = async (snapshotJson: string): Promise<void> => {
    if (harnessBypassed) {
      return;
    }
    if (!canSave()) {
      throw new SnapshotSavingPausedError();
    }
    if (inFlightSave) {
      await inFlightSave;
    }
    if (!canSave()) {
      throw new SnapshotSavingPausedError();
    }
    try {
      baseRevision = await writeStored(snapshotJson, baseRevision);
      autoRetryCount = 0;
      cancelRetryTimer();
      if (saveError !== null) {
        saveError = null;
        publish();
      }
    } catch (err) {
      if (err instanceof SnapshotStaleError) {
        tabBlock = 'stale';
        saveError = null;
        autoRetryCount = 0;
        cancelDebounceTimer();
        cancelRetryTimer();
        publish();
      } else if (!disposed) {
        dirty = true;
        saveError = formatError(err);
        if (debounceTimer === null) {
          scheduleAutoRetry();
        }
        publish();
        reportError('save', err);
      }
      throw err;
    }
  };

  const storedSnapshot = async (): Promise<string | null> => {
    if (recovery && recovery.raw !== null) {
      return recovery.raw;
    }
    return (await readStored()).json;
  };

  const currentSnapshot = (): string | null => {
    if (typeof bridge.exportSnapshot !== 'function') return null;
    try {
      return bridge.exportSnapshot();
    } catch {
      return null;
    }
  };

  const retry = (): Promise<void> =>
    enqueue(async () => {
      if (disposed || recovery === null) return;
      await reloadFromStorage();
      publish();
    });

  const startFresh = (): Promise<void> =>
    enqueue(async () => {
      if (disposed || recovery === null) return;
      const keepAside = async (raw: string): Promise<void> => {
        if (!storage.quarantine) {
          throw new Error('This storage cannot keep the stored notebook aside');
        }
        await storage.quarantine(raw);
      };
      if (recovery.raw !== null) {
        await keepAside(recovery.raw);
      } else {
        // The storage could not be read at the start; it may answer now.
        let stored: StoredSnapshot | null = null;
        try {
          stored = await readStored();
        } catch {
          stored = null;
        }
        if (stored) {
          if (stored.json !== null && stored.json.length > 0) {
            await keepAside(stored.json);
          }
          baseRevision = stored.revision;
        } else {
          // Still unread: the write that first reaches the slot keeps what it finds there.
          storage.markUnread?.();
          baseRevision = null;
        }
      }
      recovery = null;
      dirty = true;
      saveError = null;
      autoRetryCount = 0;
      cancelRetryTimer();
      publish();
      await flush();
    });

  const takeOver = (): Promise<void> =>
    enqueue(async () => {
      if (disposed) return;
      if (tabs) {
        await tabs.takeOver();
      }
      await reloadFromStorage();
      tabBlock = null;
      publish();
    });

  let isWriter = true;
  if (tabs && !harnessBypassed) {
    try {
      isWriter = await tabs.start({
        onLost: () => {
          if (disposed) return;
          tabBlock = 'other_tab';
          saveError = null;
          autoRetryCount = 0;
          cancelDebounceTimer();
          cancelRetryTimer();
          publish();
        },
        onGranted: () =>
          enqueue(async () => {
            if (disposed) return;
            await reloadFromStorage();
            tabBlock = null;
            publish();
          }),
        onReleaseRequested: () =>
          enqueue(async () => {
            if (disposed) return;
            await flush();
            tabBlock = 'other_tab';
            saveError = null;
            autoRetryCount = 0;
            cancelDebounceTimer();
            cancelRetryTimer();
            publish();
          }),
      });
    } catch (err) {
      // Without coordination every save still is a compare-and-swap on the stored revision.
      console.warn('[brulion-wasm] tab coordination is unavailable:', err);
      isWriter = true;
    }
  }

  if (!isWriter) {
    tabBlock = 'other_tab';
  }
  if (!harnessBypassed) {
    await enqueue(restoreFromStorage);
  }
  lastSavedRevision = readRevision();
  publish();

  const unsubscribeBridge = bridge.subscribe((eventJson) => {
    if (disposed || restoring) {
      return;
    }
    if (shouldPersistEvent(eventJson)) {
      scheduleSave();
    }
  });

  const originalRpc = bridge.rpc;
  let rpcWrapped = false;
  const checkAndScheduleAfterRpc = (method: string) => {
    if (disposed || method === 'vault.close') return;
    const rev = readRevision();
    if (rev !== null && lastSavedRevision !== null) {
      if (rev !== lastSavedRevision) {
        scheduleSave();
      }
      return;
    }
    if (PERSIST_TRIGGER_RPC_METHODS.has(method)) {
      scheduleSave();
    }
  };
  const wrappedRpc: WasmBridge['rpc'] = (method, paramsJson) => {
    const result = originalRpc.call(bridge, method, paramsJson);
    if (!disposed) {
      if (result && typeof (result as Promise<string>).then === 'function') {
        return (result as Promise<string>).then((value) => {
          checkAndScheduleAfterRpc(method);
          return value;
        });
      }
      checkAndScheduleAfterRpc(method);
    }
    return result;
  };
  try {
    bridge.rpc = wrappedRpc;
    rpcWrapped = true;
  } catch {
    // Bridge object may be non-writable or frozen in tests.
  }

  const cleanupLifecycleListeners: Array<() => void> = [];
  if (flushOnPageHide) {
    const handleFlushEvent = () => {
      if (dirty && canSave()) {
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

  const handle = {
    persistNow,
    cancelPendingSaves,
    setHarnessBypass,
    isHarnessBypassed,
    storage,
  };
  activePersistence = handle;

  const dispose = (): void => {
    if (disposed) {
      return;
    }
    disposed = true;
    dirty = false;
    cancelDebounceTimer();
    cancelRetryTimer();
    unsubscribeBridge();
    if (activePersistence === handle) {
      activePersistence = null;
    }
    tabs?.dispose();
    stateListeners.clear();
    if (rpcWrapped && bridge.rpc === wrappedRpc) {
      try {
        bridge.rpc = originalRpc;
      } catch {
        // Ignore non-writable restore errors.
      }
    }
    for (const cleanup of cleanupLifecycleListeners) {
      cleanup();
    }
    cleanupLifecycleListeners.length = 0;
  };

  return {
    get restoreStatus() {
      return restoreStatus;
    },
    get restoreError() {
      return restoreError;
    },
    getState: () => state,
    subscribe(listener) {
      stateListeners.add(listener);
      return () => {
        stateListeners.delete(listener);
      };
    },
    storedSnapshot,
    currentSnapshot,
    retry,
    retrySave,
    startFresh,
    takeOver,
    cancelPendingSaves,
    setHarnessBypass,
    isHarnessBypassed,
    flush,
    clear,
    dispose,
  };
}
