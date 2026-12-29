import { afterEach, describe, expect, it, vi } from 'vitest';
import { mockAppSettings } from './transports/mock';
import {
  attachWasmSnapshotPersistence,
  bootstrapWasmModule,
  BrulionClient,
  cancelActiveWasmPersistenceSaves,
  createIndexedDbStorage,
  createLocalStorage,
  createMemoryStorage,
  createWasmTransport,
  detectRuntimeTransport,
  initWebRuntime,
  isWasmPersistenceHarnessBypassed,
  listQuarantinedSnapshots,
  persistSnapshotNow,
  readQuarantinedSnapshot,
  removeQuarantinedSnapshot,
  setWasmFixedClock,
  setWasmPersistenceHarnessBypass,
  SnapshotSavingPausedError,
  SnapshotStaleError,
  type QuarantinedSnapshot,
  type ShellEvent,
  type SnapshotStorage,
  type WasmAppShellInstance,
  type WasmBridge,
  type WasmPackModule,
} from './index';
import { createSnapshotTabCoordinator, createTabChannel, type TabChannel, type TabMessage } from './wasmTabs';

interface FakeBridgeController {
  bridge: WasmBridge;
  emit: (event: ShellEvent) => void;
  listenerCount: () => number;
  getSnapshot: () => string;
  setSnapshot: (json: string) => void;
  rpcSpy: ReturnType<typeof vi.fn>;
  exportSpy: ReturnType<typeof vi.fn>;
  importSpy: ReturnType<typeof vi.fn>;
  disposeSpy: ReturnType<typeof vi.fn>;
}

function createFakeWasmBridge(options?: {
  initialSnapshot?: string;
  rejectCorruptSnapshot?: boolean;
  emitOpenedOnImport?: boolean;
}): FakeBridgeController {
  const listeners = new Set<(eventJson: string) => void>();
  let snapshot =
    options?.initialSnapshot ??
    JSON.stringify({
      version: 1,
      vaultPath: '/brulion-web',
      files: {
        'Witaj w Brulionie.md': { encoding: 'utf8', data: '# Demo' },
      },
    });
  let disposed = false;

  const emit = (event: ShellEvent) => {
    const payload = JSON.stringify(event);
    for (const listener of Array.from(listeners)) {
      listener(payload);
    }
  };

  const rpcSpy = vi.fn((method: string, paramsJson: string): string => {
    if (disposed) {
      throw new Error('brulion-wasm bridge has been disposed');
    }
    const params = JSON.parse(paramsJson) as Record<string, unknown>;
    if (method === 'vault.status') {
      return JSON.stringify({
        open: true,
        path: '/brulion-web',
        name: 'brulion-web',
        pageCount: 2,
        recentVaults: [],
      });
    }
    if (method === 'page.create') {
      const title = typeof params.title === 'string' ? params.title : 'Untitled';
      snapshot = JSON.stringify({
        version: 1,
        vaultPath: '/brulion-web',
        files: {
          [`${title}.md`]: { encoding: 'utf8', data: `# ${title}` },
        },
      });
      emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      return JSON.stringify({
        id: `page-${title.toLowerCase()}`,
        title,
        folderId: 'folder-pages',
        folderName: 'Strony',
        mode: 'outline',
        favorite: false,
        updatedAt: '2026-12-07T12:00:00Z',
        properties: [],
        tags: [],
        blocks: [],
        content: `# ${title}`,
      });
    }
    if (method === 'extensions.toggle') {
      const id = typeof params.id === 'string' ? params.id : 'silownia';
      const enabled = Boolean(params.enabled);
      emit({
        type: 'toast',
        id: 'toast-ext-toggle',
        message: `${enabled ? 'Enabled' : 'Disabled'} ${id}`,
        tone: 'neutral',
      });
      return JSON.stringify({
        extension: {
          id,
          name: id,
          description: '',
          enabled,
          builtIn: true,
          trusted: true,
          commands: [],
        },
      });
    }
    throw new Error(`Unsupported fake RPC method: ${method}`);
  });

  const exportSpy = vi.fn(() => snapshot);

  const importSpy = vi.fn((snapshotJson: string) => {
    const parsed = JSON.parse(snapshotJson) as { version?: number };
    if (options?.rejectCorruptSnapshot !== false && parsed.version !== 1) {
      throw new Error(`Unsupported vault snapshot version: ${String(parsed.version)}`);
    }
    snapshot = snapshotJson;
    if (options?.emitOpenedOnImport !== false) {
      emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'opened' });
    }
  });

  const disposeSpy = vi.fn(() => {
    disposed = true;
    listeners.clear();
  });

  const bridge: WasmBridge = {
    rpc: rpcSpy,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    exportSnapshot: exportSpy,
    importSnapshot: importSpy,
    dispose: disposeSpy,
  };

  return {
    bridge,
    emit,
    listenerCount: () => listeners.size,
    getSnapshot: () => snapshot,
    setSnapshot: (json: string) => {
      snapshot = json;
    },
    rpcSpy,
    exportSpy,
    importSpy,
    disposeSpy,
  };
}

interface FakeIndexedDbControl {
  /** `open()` fails. */
  failOpen?: boolean;
  /** Every `get` fails and aborts its transaction. */
  failRead?: boolean;
  /** Every `put` fails and aborts its transaction. */
  failWrite?: boolean;
  /** Every `delete` fails and aborts its transaction. */
  failDelete?: boolean;
}

interface FakeIndexedDb {
  factory: IDBFactory;
  control: FakeIndexedDbControl;
  /** The object store's content, created when missing (to seed and to inspect). */
  store(dbName: string, storeName: string): Map<IDBValidKey, unknown>;
}

/**
 * A small IndexedDB: one version, string keys, transactions that complete once every request of
 * theirs (those issued from a request's own `onsuccess` included) has finished and that roll
 * their writes back when a request fails.
 */
function createFakeIndexedDb(control: FakeIndexedDbControl = {}): FakeIndexedDb {
  const databases = new Map<string, Map<string, Map<IDBValidKey, unknown>>>();
  const storeOf = (dbName: string, storeName: string) => {
    let dbStores = databases.get(dbName);
    if (!dbStores) {
      dbStores = new Map();
      databases.set(dbName, dbStores);
    }
    let store = dbStores.get(storeName);
    if (!store) {
      store = new Map();
      dbStores.set(storeName, store);
    }
    return store;
  };

  const open = (name: string): IDBOpenDBRequest => {
    const req = {
      result: undefined as unknown as IDBDatabase,
      error: null as DOMException | null,
      onupgradeneeded: null as ((this: IDBOpenDBRequest, ev: IDBVersionChangeEvent) => void) | null,
      onsuccess: null as ((this: IDBRequest<IDBDatabase>, ev: Event) => void) | null,
      onerror: null as ((this: IDBRequest<IDBDatabase>, ev: Event) => void) | null,
      onblocked: null as ((this: IDBOpenDBRequest, ev: IDBVersionChangeEvent) => void) | null,
    } as unknown as IDBOpenDBRequest;

    queueMicrotask(() => {
      if (control.failOpen) {
        Object.defineProperty(req, 'error', {
          value: new Error('IndexedDB blocked in private mode'),
          configurable: true,
        });
        req.onerror?.call(req, new Event('error'));
        return;
      }

      let dbStores = databases.get(name);
      const needsUpgrade = !dbStores;
      if (!dbStores) {
        dbStores = new Map();
        databases.set(name, dbStores);
      }

      const stores = dbStores;
      const db = {
        objectStoreNames: {
          contains: (storeName: string) => stores.has(storeName),
        },
        createObjectStore: (storeName: string) => {
          if (!stores.has(storeName)) {
            stores.set(storeName, new Map());
          }
          return {} as IDBObjectStore;
        },
        close: vi.fn(),
        onversionchange: null,
        onclose: null,
        transaction: (storeName: string) => {
          const store = stores.get(storeName);
          if (!store) {
            throw new Error(`Object store "${storeName}" not found`);
          }
          const before = new Map(store);
          let pending = 0;
          let finished = false;
          const tx = {
            error: null as Error | null,
            oncomplete: null as ((this: IDBTransaction, ev: Event) => void) | null,
            onerror: null as ((this: IDBTransaction, ev: Event) => void) | null,
            onabort: null as ((this: IDBTransaction, ev: Event) => void) | null,
            abort: () => abort(new Error('The transaction was aborted')),
            objectStore: () => ({
              get: (key: IDBValidKey) =>
                request(control.failRead ? 'Failed to read' : null, () => store.get(key)),
              put: (val: unknown, key: IDBValidKey) =>
                request(control.failWrite ? 'Failed to write' : null, () => {
                  store.set(key, val);
                  return key;
                }),
              delete: (key: IDBValidKey) =>
                request(control.failDelete ? 'Failed to delete' : null, () => {
                  store.delete(key);
                  return undefined;
                }),
              getAllKeys: () =>
                request(control.failRead ? 'Failed to read' : null, () => [...store.keys()]),
            }),
          };
          const abort = (error: Error) => {
            if (finished) return;
            finished = true;
            store.clear();
            for (const [key, value] of before) store.set(key, value);
            tx.error = error;
            tx.onabort?.call(tx as unknown as IDBTransaction, new Event('abort'));
          };
          const request = (failure: string | null, run: () => unknown): IDBRequest => {
            const r = {
              result: undefined as unknown,
              error: null as Error | null,
              onsuccess: null as ((this: IDBRequest, ev: Event) => void) | null,
              onerror: null as ((this: IDBRequest, ev: Event) => void) | null,
            };
            pending += 1;
            queueMicrotask(() => {
              if (finished) return;
              if (failure) {
                r.error = new Error(failure);
                r.onerror?.call(r as unknown as IDBRequest, new Event('error'));
                abort(r.error);
                return;
              }
              r.result = run();
              r.onsuccess?.call(r as unknown as IDBRequest, new Event('success'));
              pending -= 1;
              queueMicrotask(() => {
                if (pending === 0 && !finished) {
                  finished = true;
                  tx.oncomplete?.call(tx as unknown as IDBTransaction, new Event('complete'));
                }
              });
            });
            return r as unknown as IDBRequest;
          };
          return tx as unknown as IDBTransaction;
        },
      } as unknown as IDBDatabase;

      Object.defineProperty(req, 'result', { value: db, configurable: true });
      if (needsUpgrade) {
        req.onupgradeneeded?.call(req, new Event('upgradeneeded') as IDBVersionChangeEvent);
      }
      req.onsuccess?.call(req, new Event('success'));
    });

    return req;
  };

  return { factory: { open } as unknown as IDBFactory, control, store: storeOf };
}

function createFakeIndexedDbFactory(options?: { failOpen?: boolean }): IDBFactory {
  return createFakeIndexedDb({ failOpen: options?.failOpen }).factory;
}

function useIndexedDb(factory: IDBFactory | undefined): void {
  Object.defineProperty(globalThis, 'indexedDB', {
    value: factory,
    writable: true,
    configurable: true,
  });
}

/** The Web Locks API, as much of it as the tab coordinator uses. */
function createFakeLocks(): LockManager {
  interface Holder {
    stolen: (err: Error) => void;
  }
  const held = new Map<string, Holder>();
  const queues = new Map<string, Array<() => void>>();
  const abortError = (message: string) => new DOMException(message, 'AbortError');

  const grant = (
    name: string,
    callback: (lock: Lock | null) => unknown,
    resolve: (value: unknown) => void,
    reject: (err: unknown) => void,
  ) => {
    let over = false;
    const holder: Holder = {
      stolen: (err) => {
        if (over) return;
        over = true;
        reject(err);
      },
    };
    held.set(name, holder);
    const finish = (settle: () => void) => {
      if (over) return;
      over = true;
      if (held.get(name) === holder) {
        held.delete(name);
        queues.get(name)?.shift()?.();
      }
      settle();
    };
    Promise.resolve()
      .then(() => callback({ name, mode: 'exclusive' } as Lock))
      .then(
        (value) => finish(() => resolve(value)),
        (err) => finish(() => reject(err)),
      );
  };

  const request = (name: string, a: unknown, b?: unknown): Promise<unknown> => {
    const options = (typeof a === 'function' ? {} : a) as LockOptions;
    const callback = (typeof a === 'function' ? a : b) as (lock: Lock | null) => unknown;
    return new Promise((resolve, reject) => {
      if (options.steal) {
        const previous = held.get(name);
        held.delete(name);
        previous?.stolen(abortError('The lock was stolen'));
        grant(name, callback, resolve, reject);
        return;
      }
      if (!held.has(name)) {
        grant(name, callback, resolve, reject);
        return;
      }
      if (options.ifAvailable) {
        Promise.resolve()
          .then(() => callback(null))
          .then(resolve, reject);
        return;
      }
      const queue = queues.get(name) ?? [];
      queues.set(name, queue);
      const waiter = () => grant(name, callback, resolve, reject);
      queue.push(waiter);
      options.signal?.addEventListener('abort', () => {
        const at = queue.indexOf(waiter);
        if (at >= 0) {
          queue.splice(at, 1);
          reject(abortError('The lock request was aborted'));
        }
      });
    });
  };
  return { request } as unknown as LockManager;
}

/** Channels that reach each other like the tabs of one browser do. */
function createChannelHub(): { connect(): TabChannel; sent: TabMessage[] } {
  const members = new Set<Set<(message: TabMessage) => void>>();
  const sent: TabMessage[] = [];
  return {
    sent,
    connect() {
      const listeners = new Set<(message: TabMessage) => void>();
      members.add(listeners);
      return {
        post(message) {
          sent.push(message);
          for (const other of members) {
            if (other === listeners) continue;
            queueMicrotask(() => {
              for (const listener of Array.from(other)) listener(message);
            });
          }
        },
        subscribe(listener) {
          listeners.add(listener);
          return () => {
            listeners.delete(listener);
          };
        },
        close() {
          members.delete(listeners);
          listeners.clear();
        },
      };
    },
  };
}

function snapshotOf(files: Record<string, string>, version = 1): string {
  return JSON.stringify({
    version,
    vaultPath: '/brulion-web',
    files: Object.fromEntries(
      Object.entries(files).map(([name, data]) => [name, { encoding: 'utf8', data }]),
    ),
  });
}

const originalIndexedDb = globalThis.indexedDB;
const originalVisibilityDescriptor = Object.getOwnPropertyDescriptor(document, 'visibilityState');

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  delete window.__BRULION_WASM__;
  delete window.__BRULION_INIT_WASM__;
  delete window.__TAURI_INTERNALS__;
  window.localStorage.clear();
  Object.defineProperty(globalThis, 'indexedDB', {
    value: originalIndexedDb,
    writable: true,
    configurable: true,
  });
  if (originalVisibilityDescriptor) {
    Object.defineProperty(document, 'visibilityState', originalVisibilityDescriptor);
  } else {
    delete (document as unknown as { visibilityState?: DocumentVisibilityState }).visibilityState;
  }
});

describe('createWasmTransport end-to-end', () => {
  it('round-trips JSON RPC calls, fans out subscribe events, and cleans up on dispose', async () => {
    const fake = createFakeWasmBridge();
    const onDispose = vi.fn();
    const transport = createWasmTransport(fake.bridge, { onDispose });
    const client = new BrulionClient(transport);

    expect(client.transportKind).toBe('wasm');

    const status = await client.call('vault.status', {});
    expect(status.open).toBe(true);
    expect(status.path).toBe('/brulion-web');
    expect(fake.rpcSpy).toHaveBeenCalledWith('vault.status', '{}');

    const receivedA: ShellEvent[] = [];
    const receivedB: ShellEvent[] = [];
    const unsubA = client.onAny((ev) => receivedA.push(ev));
    const unsubB = client.on('vault.changed', (ev) => receivedB.push(ev));
    expect(fake.listenerCount()).toBe(2);

    const created = await client.call('page.create', { title: 'WASM Note' });
    expect(created.title).toBe('WASM Note');
    expect(receivedA).toHaveLength(1);
    expect(receivedB).toEqual([
      { type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' },
    ]);

    // Unsubscribing one listener leaves the other active
    unsubA();
    expect(fake.listenerCount()).toBe(1);
    fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'tasks' });
    expect(receivedA).toHaveLength(1);
    expect(receivedB).toHaveLength(2);

    // Dispose cleans up remaining subscriptions, calls onDispose & bridge.dispose, and is idempotent
    client.dispose();
    client.dispose();
    expect(onDispose).toHaveBeenCalledTimes(1);
    expect(fake.disposeSpy).toHaveBeenCalledTimes(1);
    expect(fake.listenerCount()).toBe(0);
    unsubB();

    await expect(client.call('vault.status', {})).rejects.toThrow(/disposed/i);
  });
});

describe('SnapshotStorage implementations', () => {
  it('persists and clears snapshots with memory and localStorage adapters', async () => {
    const mem = createMemoryStorage();
    expect(await mem.load()).toBeNull();
    await mem.save('{"version":1}');
    expect(await mem.load()).toBe('{"version":1}');
    await mem.clear();
    expect(await mem.load()).toBeNull();

    const ls = createLocalStorage('brulion:test:snapshot');
    expect(await ls.load()).toBeNull();
    await ls.save('{"version":1,"vaultPath":"/brulion-web","files":{}}');
    expect(window.localStorage.getItem('brulion:test:snapshot')).toBe(
      '{"version":1,"vaultPath":"/brulion-web","files":{}}',
    );
    expect(await ls.load()).toBe('{"version":1,"vaultPath":"/brulion-web","files":{}}');
    await ls.clear();
    expect(await ls.load()).toBeNull();
  });

  it('uses IndexedDB when available and falls back to localStorage when unavailable or blocked', async () => {
    // 1. Fake working IndexedDB
    Object.defineProperty(globalThis, 'indexedDB', {
      value: createFakeIndexedDbFactory(),
      writable: true,
      configurable: true,
    });
    const idbStorage = createIndexedDbStorage('test-db', 'snapshots', 'k1');
    expect(await idbStorage.load()).toBeNull();
    await idbStorage.save('{"version":1,"from":"idb"}');
    expect(await idbStorage.load()).toBe('{"version":1,"from":"idb"}');
    expect(window.localStorage.getItem('k1')).toBeNull();
    await idbStorage.clear();
    expect(await idbStorage.load()).toBeNull();

    // 2. IndexedDB open failure falls back transparently to localStorage
    Object.defineProperty(globalThis, 'indexedDB', {
      value: createFakeIndexedDbFactory({ failOpen: true }),
      writable: true,
      configurable: true,
    });
    const blockedStorage = createIndexedDbStorage('blocked-db', 'snapshots', 'k-fallback');
    await blockedStorage.save('{"version":1,"from":"fallback"}');
    expect(window.localStorage.getItem('k-fallback')).toBe('{"version":1,"from":"fallback"}');
    expect(await blockedStorage.load()).toBe('{"version":1,"from":"fallback"}');
    await blockedStorage.clear();
    // Nothing in localStorage says what IndexedDB holds: that is "could not read", not "empty".
    await expect(blockedStorage.load()).rejects.toThrow('IndexedDB blocked in private mode');

    // 3. Missing IndexedDB (undefined) falls back transparently to localStorage
    Object.defineProperty(globalThis, 'indexedDB', {
      value: undefined,
      writable: true,
      configurable: true,
    });
    const noIdbStorage = createIndexedDbStorage('missing-db', 'snapshots', 'k-noidb');
    await noIdbStorage.save('{"version":1,"from":"noidb"}');
    expect(await noIdbStorage.load()).toBe('{"version":1,"from":"noidb"}');
  });
});

describe('attachWasmSnapshotPersistence', () => {
  it('restores an existing snapshot on boot via importSnapshot without triggering a redundant re-save', async () => {
    vi.useFakeTimers();
    const savedSnapshot = JSON.stringify({
      version: 1,
      vaultPath: '/brulion-web',
      files: {
        'Restored.md': { encoding: 'utf8', data: '# Restored from storage' },
      },
    });
    const fake = createFakeWasmBridge({ emitOpenedOnImport: true });
    const storage = createMemoryStorage(savedSnapshot);
    const saveSpy = vi.spyOn(storage, 'write');

    const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
      debounceMs: 200,
    });

    expect(persistence.restoreStatus).toBe('restored');
    expect(persistence.restoreError).toBeNull();
    expect(fake.importSpy).toHaveBeenCalledTimes(1);
    expect(fake.importSpy).toHaveBeenCalledWith(savedSnapshot);
    expect(fake.getSnapshot()).toBe(savedSnapshot);

    // The vault.changed(opened) fired inside importSnapshot must not schedule a needless save
    await vi.advanceTimersByTimeAsync(1000);
    expect(fake.exportSpy).not.toHaveBeenCalled();
    expect(saveSpy).not.toHaveBeenCalled();

    persistence.dispose();
  });

  it('debounces rapid vault.changed events into a single exportSnapshot -> storage.save write', async () => {
    vi.useFakeTimers();
    const fake = createFakeWasmBridge();
    const storage = createMemoryStorage();
    const saveSpy = vi.spyOn(storage, 'write');

    const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
      debounceMs: 250,
    });
    expect(persistence.restoreStatus).toBe('empty');

    fake.setSnapshot(JSON.stringify({ version: 1, vaultPath: '/brulion-web', files: { a: { encoding: 'utf8', data: '1' } } }));
    fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
    await vi.advanceTimersByTimeAsync(100);

    fake.setSnapshot(JSON.stringify({ version: 1, vaultPath: '/brulion-web', files: { a: { encoding: 'utf8', data: '2' } } }));
    fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'tasks' });
    await vi.advanceTimersByTimeAsync(100);

    fake.setSnapshot(JSON.stringify({ version: 1, vaultPath: '/brulion-web', files: { a: { encoding: 'utf8', data: '3' } } }));
    fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'journal' });

    // Still within debounce window — no export or save yet
    await vi.advanceTimersByTimeAsync(200);
    expect(fake.exportSpy).not.toHaveBeenCalled();
    expect(saveSpy).not.toHaveBeenCalled();

    // Completing debounce window flushes once with the latest state
    await vi.advanceTimersByTimeAsync(50);
    expect(fake.exportSpy).toHaveBeenCalledTimes(1);
    expect(saveSpy).toHaveBeenCalledTimes(1);
    expect(await storage.load()).toContain('"data":"3"');

    persistence.dispose();
  });

  it('ignores non-mutating events (toast, navigate) and vault.changed(closed)', async () => {
    vi.useFakeTimers();
    const fake = createFakeWasmBridge();
    const storage = createMemoryStorage();
    const saveSpy = vi.spyOn(storage, 'write');

    const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
      debounceMs: 100,
    });

    fake.emit({ type: 'toast', id: 't-1', message: 'Saved' });
    fake.emit({ type: 'navigate', target: { destination: 'tasks' } });
    fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'closed' });

    await vi.advanceTimersByTimeAsync(500);
    expect(fake.exportSpy).not.toHaveBeenCalled();
    expect(saveSpy).not.toHaveBeenCalled();

    persistence.dispose();
  });

  it('persists debounced snapshots when theme.changed or settings.changed arrives', async () => {
    vi.useFakeTimers();
    const fake = createFakeWasmBridge();
    const storage = createMemoryStorage();
    const saveSpy = vi.spyOn(storage, 'write');

    const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
      debounceMs: 150,
    });

    // 1. theme.changed schedules debounced snapshot save
    const lightSnapshot = JSON.stringify({
      version: 1,
      vaultPath: '/brulion-web',
      files: {},
      settings: { dark: false, themeMode: 'light', language: 'pl' },
    });
    fake.setSnapshot(lightSnapshot);
    const look = mockAppSettings({ dark: false, themeMode: 'light' });
    fake.emit({
      type: 'theme.changed',
      cssVars: {},
      dark: look.dark,
      themeMode: look.themeMode,
      newLook: look.newLook,
      accent: look.accent,
      outlineStyle: look.outlineStyle,
      reduceMotion: look.reduceMotion,
      customAccent: look.customAccent,
      lightSurface: look.lightSurface,
      darkSurface: look.darkSurface,
      interfaceScale: look.interfaceScale,
      density: look.density,
      uiFont: look.uiFont,
      readingFont: look.readingFont,
      monoFont: look.monoFont,
    });

    await vi.advanceTimersByTimeAsync(100);
    expect(saveSpy).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(50);
    expect(fake.exportSpy).toHaveBeenCalledTimes(1);
    expect(saveSpy).toHaveBeenCalledTimes(1);
    expect(await storage.load()).toBe(lightSnapshot);

    // 2. settings.changed (e.g. language switch) schedules debounced snapshot save
    const englishSnapshot = JSON.stringify({
      version: 1,
      vaultPath: '/brulion-web',
      files: {},
      settings: { dark: false, themeMode: 'light', language: 'en' },
    });
    fake.setSnapshot(englishSnapshot);
    fake.emit({
      type: 'settings.changed',
      settings: mockAppSettings({
        language: 'en',
        dark: false,
        themeMode: 'light',
        alarmRingMinutes: 5,
        backgroundCheckMinutes: 15,
      }),
    });

    await vi.advanceTimersByTimeAsync(150);
    expect(fake.exportSpy).toHaveBeenCalledTimes(2);
    expect(saveSpy).toHaveBeenCalledTimes(2);
    expect(await storage.load()).toBe(englishSnapshot);

    persistence.dispose();
  });

  it('persists snapshots when extensions.toggle RPC completes even without vault.changed events', async () => {
    vi.useFakeTimers();
    const fake = createFakeWasmBridge();
    const storage = createMemoryStorage();
    const saveSpy = vi.spyOn(storage, 'write');

    const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
      debounceMs: 120,
    });

    const disabledSnapshot = JSON.stringify({
      version: 1,
      vaultPath: '/brulion-web',
      files: {},
      extensionEnabled: { silownia: false, fiszki: false },
    });
    fake.setSnapshot(disabledSnapshot);

    // Calling extensions.toggle emits only a toast (not vault.changed/settings.changed),
    // yet must still schedule debounced snapshot persistence.
    await fake.bridge.rpc(
      'extensions.toggle',
      JSON.stringify({ id: 'silownia', enabled: false }),
    );
    await vi.advanceTimersByTimeAsync(80);
    expect(saveSpy).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(40);
    expect(fake.exportSpy).toHaveBeenCalledTimes(1);
    expect(saveSpy).toHaveBeenCalledTimes(1);
    expect(await storage.load()).toBe(disabledSnapshot);

    persistence.dispose();
  });

  describe('a stored snapshot that cannot be used is never written over', () => {
    const POLISH = 'Zażółć gęślą jaźń — ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ';
    const demo = snapshotOf({ 'Demo.md': 'Fresh demo' });
    const edited = snapshotOf({ 'Demo.md': 'Edited while the dialog was up' });

    /** Everything that used to save: an edit past its debounce, a flush, the page going away. */
    async function tryEverySave(
      fake: FakeBridgeController,
      persistence: Awaited<ReturnType<typeof attachWasmSnapshotPersistence>>,
    ) {
      fake.setSnapshot(edited);
      fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      await vi.advanceTimersByTimeAsync(500);
      await persistence.flush();
      window.dispatchEvent(new Event('beforeunload'));
      window.dispatchEvent(new Event('pagehide'));
      Object.defineProperty(document, 'visibilityState', { value: 'hidden', configurable: true });
      document.dispatchEvent(new Event('visibilitychange'));
      await vi.advanceTimersByTimeAsync(500);
      await expect(persistSnapshotNow(edited)).rejects.toBeInstanceOf(SnapshotSavingPausedError);
    }

    it.each([
      ['corrupt JSON', `{"version":1,"files":{"${POLISH}.md":`, 'unrestorable'],
      ['an unsupported snapshot version', snapshotOf({ [`${POLISH}.md`]: POLISH }, 2), 'unrestorable'],
    ] as const)('%s: saving is blocked and the stored value stays', async (_what, stored, kind) => {
      vi.useFakeTimers();
      const fake = createFakeWasmBridge({ initialSnapshot: demo });
      const storage = createLocalStorage('brulion:test:recovery');
      await storage.save(stored);
      const writeSpy = vi.spyOn(storage, 'write');
      const saveSpy = vi.spyOn(storage, 'save');
      const onError = vi.fn();

      const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
        debounceMs: 100,
        onError,
      });

      expect(persistence.restoreStatus).toBe('corrupt');
      expect(persistence.restoreError).toBeTruthy();
      expect(onError).toHaveBeenCalledWith('restore', expect.any(Error));
      expect(persistence.getState().blocked).toEqual({
        kind,
        error: persistence.restoreError,
        storedAvailable: true,
      });
      // The shell keeps the notebook it started with.
      expect(fake.getSnapshot()).toBe(demo);

      await tryEverySave(fake, persistence);

      expect(fake.exportSpy).not.toHaveBeenCalled();
      expect(writeSpy).not.toHaveBeenCalled();
      expect(saveSpy).not.toHaveBeenCalled();
      expect(window.localStorage.getItem('brulion:test:recovery')).toBe(stored);
      // The stored text is what a download hands over, byte for byte.
      expect(await persistence.storedSnapshot()).toBe(stored);

      persistence.dispose();
    });

    it('says which version the shell refused', async () => {
      const fake = createFakeWasmBridge({ initialSnapshot: demo });
      const storage = createMemoryStorage(snapshotOf({ 'Nowa.md': 'x' }, 7));
      const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
        onError: () => {},
      });
      expect(persistence.getState().blocked?.error).toContain('Unsupported vault snapshot version: 7');
      persistence.dispose();
    });

    it('a storage that cannot be read is not an empty one: nothing is saved', async () => {
      vi.useFakeTimers();
      const fake = createFakeWasmBridge({ initialSnapshot: demo });
      const storage: SnapshotStorage = {
        load: vi.fn().mockRejectedValue(new Error('The storage is locked')),
        save: vi.fn().mockResolvedValue(undefined),
        clear: vi.fn().mockResolvedValue(undefined),
      };
      const onError = vi.fn();

      const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
        debounceMs: 100,
        onError,
      });

      expect(persistence.restoreStatus).toBe('load_error');
      expect(persistence.restoreError).toBe('The storage is locked');
      expect(onError).toHaveBeenCalledWith('load', expect.any(Error));
      expect(persistence.getState().blocked).toEqual({
        kind: 'load_error',
        error: 'The storage is locked',
        storedAvailable: false,
      });
      expect(fake.importSpy).not.toHaveBeenCalled();

      await tryEverySave(fake, persistence);
      expect(fake.exportSpy).not.toHaveBeenCalled();
      expect(storage.save).not.toHaveBeenCalled();
      // No download while the storage still does not answer.
      await expect(persistence.storedSnapshot()).rejects.toThrow('The storage is locked');

      persistence.dispose();
    });

    it.each([
      ['open', { failOpen: true }],
      ['read', { failRead: true }],
    ] as const)('IndexedDB that fails to %s blocks saving and keeps the stored notebook', async (_what, failure) => {
      vi.useFakeTimers();
      const idb = createFakeIndexedDb();
      useIndexedDb(idb.factory);
      const stored = snapshotOf({ [`${POLISH}.md`]: POLISH });
      await createIndexedDbStorage('db', 'snapshots', 'k').save(stored);
      const before = new Map(idb.store('db', 'snapshots'));

      Object.assign(idb.control, failure);
      const fake = createFakeWasmBridge({ initialSnapshot: demo });
      const persistence = await attachWasmSnapshotPersistence(
        fake.bridge,
        createIndexedDbStorage('db', 'snapshots', 'k'),
        { debounceMs: 100, onError: () => {} },
      );

      expect(persistence.restoreStatus).toBe('load_error');
      expect(persistence.getState().blocked?.kind).toBe('load_error');
      await tryEverySave(fake, persistence);
      expect(fake.exportSpy).not.toHaveBeenCalled();
      expect(idb.store('db', 'snapshots')).toEqual(before);
      expect(window.localStorage.getItem('k')).toBeNull();

      // Retry once the storage answers: the stored notebook is restored and saving resumes.
      idb.control.failOpen = false;
      idb.control.failRead = false;
      const changes: number[] = [];
      persistence.subscribe(() => changes.push(persistence.getState().generation));
      await persistence.retry();
      expect(persistence.restoreStatus).toBe('restored');
      expect(persistence.restoreError).toBeNull();
      expect(persistence.getState()).toEqual({ blocked: null, saveError: null, generation: 1 });
      expect(changes).toEqual([1]);
      expect(fake.importSpy).toHaveBeenCalledWith(stored);
      expect(fake.getSnapshot()).toBe(stored);
      // Restoring is not an edit: nothing is written back.
      await vi.advanceTimersByTimeAsync(500);
      expect(fake.exportSpy).not.toHaveBeenCalled();

      const later = snapshotOf({ [`${POLISH}.md`]: 'po odzyskaniu' });
      fake.setSnapshot(later);
      fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      await vi.advanceTimersByTimeAsync(100);
      expect(idb.store('db', 'snapshots').get('k')).toBe(later);

      persistence.dispose();
    });

    it('Retry on a snapshot that still cannot be restored stays blocked and writes nothing', async () => {
      const fake = createFakeWasmBridge({ initialSnapshot: demo });
      const storage = createMemoryStorage('{not valid json!!!');
      const writeSpy = vi.spyOn(storage, 'write');
      const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
        onError: () => {},
      });

      await persistence.retry();
      expect(persistence.getState().blocked?.kind).toBe('unrestorable');
      // The shell's notebook was not replaced: the app has nothing to load again.
      expect(persistence.getState().generation).toBe(0);
      expect(persistence.restoreStatus).toBe('corrupt');
      expect(writeSpy).not.toHaveBeenCalled();
      expect(await storage.load()).toBe('{not valid json!!!');
      persistence.dispose();
    });

    it('Start fresh keeps the stored snapshot under a quarantine key, then saves again', async () => {
      vi.useFakeTimers();
      const idb = createFakeIndexedDb();
      useIndexedDb(idb.factory);
      const stored = snapshotOf({ [`${POLISH}.md`]: POLISH }, 2);
      await createIndexedDbStorage('db', 'snapshots', 'k').save(stored);

      const fake = createFakeWasmBridge({ initialSnapshot: demo });
      const persistence = await attachWasmSnapshotPersistence(
        fake.bridge,
        createIndexedDbStorage('db', 'snapshots', 'k'),
        { debounceMs: 100, onError: () => {} },
      );
      expect(persistence.getState().blocked?.kind).toBe('unrestorable');

      await persistence.startFresh();

      const store = idb.store('db', 'snapshots');
      const quarantined = [...store.keys()].filter((key) => String(key).startsWith('k:quarantine:'));
      expect(quarantined).toHaveLength(1);
      expect(store.get(quarantined[0]!)).toBe(stored);
      // The active slot now holds the notebook the tab runs, one revision on.
      expect(store.get('k')).toBe(demo);
      expect(store.get('k:revision')).toBe(2);
      expect(persistence.getState().blocked).toBeNull();
      // The shell's notebook was not replaced, so there is nothing to load again.
      expect(persistence.getState().generation).toBe(0);

      fake.setSnapshot(edited);
      fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      await vi.advanceTimersByTimeAsync(100);
      expect(store.get('k')).toBe(edited);
      expect(store.get(quarantined[0]!)).toBe(stored);

      persistence.dispose();
    });

    it('Start fresh changes nothing when the stored snapshot cannot be set aside', async () => {
      const fake = createFakeWasmBridge({ initialSnapshot: demo });
      const storage = createMemoryStorage('{not valid json!!!');
      storage.quarantine = vi.fn().mockRejectedValue(new Error('The quota is used up'));
      const writeSpy = vi.spyOn(storage, 'write');
      const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
        onError: () => {},
      });

      await expect(persistence.startFresh()).rejects.toThrow('The quota is used up');
      expect(persistence.getState().blocked?.kind).toBe('unrestorable');
      expect(writeSpy).not.toHaveBeenCalled();
      expect(await storage.load()).toBe('{not valid json!!!');
      persistence.dispose();
    });

    it('Start fresh over a storage that still cannot be read keeps what it later finds there', async () => {
      vi.useFakeTimers();
      const idb = createFakeIndexedDb();
      useIndexedDb(idb.factory);
      const stored = snapshotOf({ [`${POLISH}.md`]: POLISH });
      await createIndexedDbStorage('db', 'snapshots', 'k').save(stored);

      idb.control.failOpen = true;
      const fake = createFakeWasmBridge({ initialSnapshot: demo });
      const persistence = await attachWasmSnapshotPersistence(
        fake.bridge,
        createIndexedDbStorage('db', 'snapshots', 'k'),
        { debounceMs: 100, onError: () => {} },
      );
      expect(persistence.getState().blocked?.kind).toBe('load_error');

      await persistence.startFresh();
      expect(persistence.getState().blocked).toBeNull();
      // IndexedDB still refuses: the new notebook went to localStorage, the old one is untouched.
      expect(window.localStorage.getItem('k')).toBe(demo);
      expect(idb.store('db', 'snapshots').get('k')).toBe(stored);

      // IndexedDB answers again: the write that reaches the slot moves the unread snapshot aside.
      idb.control.failOpen = false;
      fake.setSnapshot(edited);
      fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      await vi.advanceTimersByTimeAsync(100);
      const store = idb.store('db', 'snapshots');
      expect(store.get('k')).toBe(edited);
      const quarantined = [...store.keys()].filter((key) => String(key).startsWith('k:quarantine:'));
      expect(quarantined).toHaveLength(1);
      expect(store.get(quarantined[0]!)).toBe(stored);
      expect(window.localStorage.getItem('k')).toBeNull();

      persistence.dispose();
    });
  });

  it('flushes pending changes immediately on flush() and cancels timers/subscriptions on dispose()', async () => {
    vi.useFakeTimers();
    const fake = createFakeWasmBridge();
    const storage = createMemoryStorage();
    const saveSpy = vi.spyOn(storage, 'write');

    const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
      debounceMs: 5000,
    });
    expect(fake.listenerCount()).toBe(1);

    // flush() when clean is a no-op
    await persistence.flush();
    expect(saveSpy).not.toHaveBeenCalled();

    // Pending change is persisted immediately by flush() without waiting for 5s timer
    const edited = JSON.stringify({
      version: 1,
      vaultPath: '/brulion-web',
      files: { 'Immediate.md': { encoding: 'utf8', data: 'Flushed' } },
    });
    fake.setSnapshot(edited);
    fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
    await persistence.flush();

    expect(fake.exportSpy).toHaveBeenCalledTimes(1);
    expect(saveSpy).toHaveBeenCalledTimes(1);
    expect(await storage.load()).toBe(edited);

    // Advancing past debounce window after flush does NOT trigger a duplicate save
    await vi.advanceTimersByTimeAsync(6000);
    expect(saveSpy).toHaveBeenCalledTimes(1);

    // Queue another change, then dispose() before timer fires: cancels timer and unsubscribes
    fake.setSnapshot(
      JSON.stringify({
        version: 1,
        vaultPath: '/brulion-web',
        files: { 'Unsaved.md': { encoding: 'utf8', data: 'Should not save' } },
      }),
    );
    fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
    persistence.dispose();

    expect(fake.listenerCount()).toBe(0);
    await vi.advanceTimersByTimeAsync(6000);
    expect(saveSpy).toHaveBeenCalledTimes(1);

    // Events emitted after dispose are ignored
    fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'tasks' });
    await vi.advanceTimersByTimeAsync(6000);
    expect(saveSpy).toHaveBeenCalledTimes(1);
  });

  it('flushes pending debounced writes on beforeunload, pagehide, and visibilitychange: hidden', async () => {
    vi.useFakeTimers();
    const fake = createFakeWasmBridge();
    const storage = createMemoryStorage();
    const saveSpy = vi.spyOn(storage, 'write');

    const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
      debounceMs: 10_000,
    });

    // 1. beforeunload flushes pending write
    fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
    window.dispatchEvent(new Event('beforeunload'));
    await vi.advanceTimersByTimeAsync(0);
    expect(saveSpy).toHaveBeenCalledTimes(1);

    // 2. pagehide flushes pending write
    fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'tasks' });
    window.dispatchEvent(new Event('pagehide'));
    await vi.advanceTimersByTimeAsync(0);
    expect(saveSpy).toHaveBeenCalledTimes(2);

    // 3. visibilitychange to 'visible' does NOT flush, 'hidden' DOES flush
    fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'journal' });
    Object.defineProperty(document, 'visibilityState', {
      value: 'visible',
      configurable: true,
    });
    document.dispatchEvent(new Event('visibilitychange'));
    await vi.advanceTimersByTimeAsync(0);
    expect(saveSpy).toHaveBeenCalledTimes(2);

    Object.defineProperty(document, 'visibilityState', {
      value: 'hidden',
      configurable: true,
    });
    document.dispatchEvent(new Event('visibilitychange'));
    await vi.advanceTimersByTimeAsync(0);
    expect(saveSpy).toHaveBeenCalledTimes(3);

    // After dispose, lifecycle events no longer trigger writes
    persistence.dispose();
    fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
    window.dispatchEvent(new Event('pagehide'));
    await vi.advanceTimersByTimeAsync(0);
    expect(saveSpy).toHaveBeenCalledTimes(3);
  });

  it('respects debounce for new mutations arriving while a previous async save is still in flight', async () => {
    vi.useFakeTimers();
    const fake = createFakeWasmBridge();
    let resolveFirstSave: (() => void) | null = null;
    let savedSnapshots: string[] = [];
    const storage = {
      load: vi.fn().mockResolvedValue(null),
      save: vi.fn((json: string) => {
        savedSnapshots.push(json);
        if (savedSnapshots.length === 1) {
          return new Promise<void>((resolve) => {
            resolveFirstSave = resolve;
          });
        }
        return Promise.resolve();
      }),
      clear: vi.fn().mockResolvedValue(undefined),
    };

    const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
      debounceMs: 300,
    });

    // First mutation triggers save after 300ms (remains in-flight)
    fake.setSnapshot(JSON.stringify({ version: 1, vaultPath: '/brulion-web', files: { v: { encoding: 'utf8', data: '1' } } }));
    fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
    await vi.advanceTimersByTimeAsync(300);
    expect(storage.save).toHaveBeenCalledTimes(1);

    // Second mutation arrives while first save is still in flight
    fake.setSnapshot(JSON.stringify({ version: 1, vaultPath: '/brulion-web', files: { v: { encoding: 'utf8', data: '2' } } }));
    fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });

    // First save resolves — second mutation must wait for its own debounce window
    resolveFirstSave!();
    await vi.advanceTimersByTimeAsync(150);
    expect(storage.save).toHaveBeenCalledTimes(1);

    // Completing debounce window persists second mutation cleanly
    await vi.advanceTimersByTimeAsync(150);
    expect(storage.save).toHaveBeenCalledTimes(2);
    expect(savedSnapshots[1]).toContain('"data":"2"');

    persistence.dispose();
  });

  describe('a failed save is reported in state and retried without losing edits', () => {
    const POLISH_NOTE = 'Zażółć gęślą jaźń — ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ';

    it('records saveError when storage rejects with QuotaExceededError, retries with backoff, and clears once the write succeeds', async () => {
      vi.useFakeTimers();
      const fake = createFakeWasmBridge();
      const edited = snapshotOf({ 'Notatka.md': POLISH_NOTE });
      let storedJson: string | null = null;
      let attempts = 0;
      const quotaErr = () => new DOMException('The quota has been exceeded.', 'QuotaExceededError');
      const storage: SnapshotStorage = {
        load: vi.fn(async () => storedJson),
        save: vi.fn(async (json: string) => {
          attempts += 1;
          if (attempts <= 2) {
            throw quotaErr();
          }
          storedJson = json;
        }),
        clear: vi.fn(async () => {
          storedJson = null;
        }),
      };
      const onError = vi.fn();

      const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
        debounceMs: 50,
        retryBaseDelayMs: 100,
        maxRetryDelayMs: 500,
        maxAutoRetries: 3,
        onError,
      });

      expect(persistence.getState().saveError).toBeNull();
      const seenErrors: Array<string | null> = [];
      persistence.subscribe(() => seenErrors.push(persistence.getState().saveError));

      fake.setSnapshot(edited);
      fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      await vi.advanceTimersByTimeAsync(50);

      expect(attempts).toBe(1);
      expect(onError).toHaveBeenCalledWith('save', expect.any(DOMException));
      expect(persistence.getState().blocked).toBeNull();
      expect(persistence.getState().saveError).toBe('The quota has been exceeded.');
      expect(seenErrors).toEqual(['The quota has been exceeded.']);
      expect(storedJson).toBeNull();

      // First automatic backoff retry fires after 100ms and fails again.
      await vi.advanceTimersByTimeAsync(100);
      expect(attempts).toBe(2);
      expect(persistence.getState().saveError).toBe('The quota has been exceeded.');

      // Second retry waits 200ms (exponential backoff) — nothing fires at 100ms.
      await vi.advanceTimersByTimeAsync(100);
      expect(attempts).toBe(2);

      // At 200ms the retry succeeds without needing another user edit and clears saveError.
      await vi.advanceTimersByTimeAsync(100);
      expect(attempts).toBe(3);
      expect(storedJson).toBe(edited);
      expect(persistence.getState().saveError).toBeNull();
      expect(seenErrors).toEqual(['The quota has been exceeded.', null]);

      persistence.dispose();
    });

    it('caps automatic retries on persistent errors and retries immediately on retrySave(), flush(), and pagehide', async () => {
      vi.useFakeTimers();
      const fake = createFakeWasmBridge();
      let shouldFail = true;
      let storedJson: string | null = null;
      const writeSpy = vi.fn(async (json: string) => {
        if (shouldFail) {
          throw new DOMException('Storage quota exceeded', 'QuotaExceededError');
        }
        storedJson = json;
        return 1;
      });
      const storage: SnapshotStorage = {
        load: vi.fn(async () => storedJson),
        read: vi.fn(async () => ({ json: storedJson, revision: 0 })),
        save: vi.fn(async (json: string) => {
          await writeSpy(json);
        }),
        write: writeSpy,
        clear: vi.fn(async () => {
          storedJson = null;
        }),
      };

      const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
        debounceMs: 50,
        retryBaseDelayMs: 100,
        maxRetryDelayMs: 400,
        maxAutoRetries: 3,
        onError: () => {},
      });

      const snap1 = snapshotOf({ 'Pierwsza.md': POLISH_NOTE });
      fake.setSnapshot(snap1);
      fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      await vi.advanceTimersByTimeAsync(50);
      expect(writeSpy).toHaveBeenCalledTimes(1);
      expect(persistence.getState().saveError).toBe('Storage quota exceeded');

      // Advancing far past all backoff delays must stop after 1 initial + 3 automatic retries.
      await vi.advanceTimersByTimeAsync(60_000);
      expect(writeSpy).toHaveBeenCalledTimes(4);
      expect(persistence.getState().saveError).toBe('Storage quota exceeded');

      // flush() while storage still fails must resolve cleanly without looping.
      await persistence.flush();
      expect(writeSpy).toHaveBeenCalledTimes(5);
      expect(persistence.getState().saveError).toBe('Storage quota exceeded');

      // Manual retrySave() after unblocking immediately persists the pending snapshot and clears saveError.
      shouldFail = false;
      await persistence.retrySave();
      expect(writeSpy).toHaveBeenCalledTimes(6);
      expect(storedJson).toBe(snap1);
      expect(persistence.getState().saveError).toBeNull();

      // Failing again -> flush() retries immediately once storage recovers.
      shouldFail = true;
      const snap2 = snapshotOf({ 'Druga.md': 'po flush' });
      fake.setSnapshot(snap2);
      fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      await vi.advanceTimersByTimeAsync(50);
      expect(persistence.getState().saveError).toBe('Storage quota exceeded');

      shouldFail = false;
      await persistence.flush();
      expect(storedJson).toBe(snap2);
      expect(persistence.getState().saveError).toBeNull();

      // Failing again -> pagehide retries pending failed save once storage recovers.
      shouldFail = true;
      const snap3 = snapshotOf({ 'Trzecia.md': 'na pagehide' });
      fake.setSnapshot(snap3);
      fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      await vi.advanceTimersByTimeAsync(50);
      expect(persistence.getState().saveError).toBe('Storage quota exceeded');

      shouldFail = false;
      window.dispatchEvent(new Event('pagehide'));
      await vi.advanceTimersByTimeAsync(0);
      expect(storedJson).toBe(snap3);
      expect(persistence.getState().saveError).toBeNull();

      persistence.dispose();
    });

    it('reports QuotaExceededError when both IndexedDB and localStorage reject the write, even with an empty message', async () => {
      vi.useFakeTimers();
      const idb = createFakeIndexedDb({ failWrite: true });
      useIndexedDb(idb.factory);
      const setItemSpy = vi
        .spyOn(Storage.prototype, 'setItem')
        .mockImplementation(() => {
          throw new DOMException('', 'QuotaExceededError');
        });

      const fake = createFakeWasmBridge();
      const edited = snapshotOf({ 'Duza.md': POLISH_NOTE });
      const persistence = await attachWasmSnapshotPersistence(
        fake.bridge,
        createIndexedDbStorage('db', 'snapshots', 'k'),
        {
          debounceMs: 50,
          maxAutoRetries: 0,
          onError: () => {},
        },
      );

      fake.setSnapshot(edited);
      fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      await vi.advanceTimersByTimeAsync(50);

      expect(persistence.getState().saveError).toBe('QuotaExceededError');
      expect(idb.store('db', 'snapshots').get('k')).toBeUndefined();

      // Unblocking IndexedDB and calling retrySave persists the edit and clears the error.
      idb.control.failWrite = false;
      setItemSpy.mockRestore();
      await persistence.retrySave();

      expect(persistence.getState().saveError).toBeNull();
      expect(idb.store('db', 'snapshots').get('k')).toBe(edited);

      persistence.dispose();
    });

    it('clears saveError on clear() and on a subsequent edit that succeeds', async () => {
      vi.useFakeTimers();
      const fake = createFakeWasmBridge();
      let shouldFail = true;
      let storedJson: string | null = null;
      const storage: SnapshotStorage = {
        load: vi.fn(async () => storedJson),
        save: vi.fn(async (json: string) => {
          if (shouldFail) {
            throw new Error('Disk full');
          }
          storedJson = json;
        }),
        clear: vi.fn(async () => {
          storedJson = null;
        }),
      };

      const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
        debounceMs: 50,
        retryBaseDelayMs: 500,
        maxAutoRetries: 3,
        onError: () => {},
      });

      fake.setSnapshot(snapshotOf({ 'A.md': 'v1' }));
      fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      await vi.advanceTimersByTimeAsync(50);
      expect(persistence.getState().saveError).toBe('Disk full');

      // A new edit after freeing space saves and clears the error.
      shouldFail = false;
      const v2 = snapshotOf({ 'A.md': 'v2' });
      fake.setSnapshot(v2);
      fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      await vi.advanceTimersByTimeAsync(50);
      expect(persistence.getState().saveError).toBeNull();
      expect(storedJson).toBe(v2);

      // Failing again then calling clear() cancels retries and clears saveError.
      shouldFail = true;
      fake.setSnapshot(snapshotOf({ 'A.md': 'v3' }));
      fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      await vi.advanceTimersByTimeAsync(50);
      expect(persistence.getState().saveError).toBe('Disk full');

      await persistence.clear();
      expect(persistence.getState().saveError).toBeNull();
      const callsAfterClear = (storage.save as ReturnType<typeof vi.fn>).mock.calls.length;
      await vi.advanceTimersByTimeAsync(10_000);
      expect(storage.save).toHaveBeenCalledTimes(callsAfterClear);

      persistence.dispose();
    });
  });
});

describe('the stored revision: no tab saves a notebook older than the stored one', () => {
  it.each([
    ['IndexedDB', () => createIndexedDbStorage('db', 'snapshots', 'k')],
    ['localStorage', () => createLocalStorage('k')],
  ] as const)('%s refuses a write based on an older revision', async (_name, open) => {
    useIndexedDb(createFakeIndexedDb().factory);
    const tabA = open();
    const tabB = open();
    expect(await tabA.read!()).toEqual({ json: null, revision: 0 });
    expect(await tabB.read!()).toEqual({ json: null, revision: 0 });

    expect(await tabA.write!('{"from":"A"}', 0)).toBe(1);
    const refused = await tabB.write!('{"from":"B"}', 0).catch((err: unknown) => err);
    expect(refused).toBeInstanceOf(SnapshotStaleError);
    expect((refused as SnapshotStaleError).storedRevision).toBe(1);
    expect(await tabB.read!()).toEqual({ json: '{"from":"A"}', revision: 1 });

    // Having read the newer one, B may write.
    expect(await tabB.write!('{"from":"B"}', 1)).toBe(2);
    expect(await tabA.write!('{"from":"A2"}', 1).catch((err: unknown) => err)).toBeInstanceOf(
      SnapshotStaleError,
    );
    expect(await tabA.load()).toBe('{"from":"B"}');

    // Clearing keeps the revision, so a tab that still holds the cleared notebook is refused too.
    await tabB.clear();
    expect(await tabA.read!()).toEqual({ json: null, revision: 2 });
  });

  it('counts on across IndexedDB and the localStorage copy written while IndexedDB failed', async () => {
    const idb = createFakeIndexedDb();
    useIndexedDb(idb.factory);
    const storage = createIndexedDbStorage('db', 'snapshots', 'k');
    expect(await storage.write!('one', 0)).toBe(1);

    idb.control.failWrite = true;
    expect(await storage.write!('two', 1)).toBe(2);
    expect(window.localStorage.getItem('k')).toBe('two');
    expect(idb.store('db', 'snapshots').get('k')).toBe('one');
    // The newer copy is the stored one, for a read and for the check.
    expect(await storage.read!()).toEqual({ json: 'two', revision: 2 });
    await expect(storage.write!('stale', 1)).rejects.toBeInstanceOf(SnapshotStaleError);

    idb.control.failWrite = false;
    expect(await storage.write!('three', 2)).toBe(3);
    expect(idb.store('db', 'snapshots').get('k')).toBe('three');
    expect(window.localStorage.getItem('k')).toBeNull();
    expect(await storage.read!()).toEqual({ json: 'three', revision: 3 });
  });

  it('reads what a version without revisions stored as revision 0', async () => {
    const idb = createFakeIndexedDb();
    useIndexedDb(idb.factory);
    idb.store('db', 'snapshots').set('k', 'legacy');
    idb.store('db', 'snapshots').set('k:savedAt', 1_796_900_400_000);
    const storage = createIndexedDbStorage('db', 'snapshots', 'k');
    expect(await storage.read!()).toEqual({ json: 'legacy', revision: 0 });
    expect(await storage.write!('next', 0)).toBe(1);
  });

  it('a save refused as stale pauses the tab; taking over loads the newer notebook', async () => {
    vi.useFakeTimers();
    const first = snapshotOf({ 'Pierwsza.md': 'karta A: żółw' });
    const second = snapshotOf({ 'Druga.md': 'karta B: łódź' });
    const a = createFakeWasmBridge();
    const b = createFakeWasmBridge();
    const errors = vi.fn();
    const tabA = await attachWasmSnapshotPersistence(a.bridge, createLocalStorage('k'), {
      debounceMs: 50,
    });
    const tabB = await attachWasmSnapshotPersistence(b.bridge, createLocalStorage('k'), {
      debounceMs: 50,
      onError: errors,
    });

    a.setSnapshot(first);
    a.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
    await vi.advanceTimersByTimeAsync(50);
    expect(window.localStorage.getItem('k')).toBe(first);

    b.setSnapshot(second);
    b.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
    await vi.advanceTimersByTimeAsync(50);
    expect(window.localStorage.getItem('k')).toBe(first);
    expect(errors).toHaveBeenCalledWith('save', expect.any(SnapshotStaleError));
    expect(tabB.getState().blocked).toEqual({ kind: 'stale', error: null, storedAvailable: false });
    // B's own copy is still there to download.
    expect(tabB.currentSnapshot()).toBe(second);

    // Nothing B does saves until it has loaded the newer notebook.
    b.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
    await vi.advanceTimersByTimeAsync(200);
    await tabB.flush();
    expect(window.localStorage.getItem('k')).toBe(first);

    await tabB.takeOver();
    expect(b.getSnapshot()).toBe(first);
    expect(tabB.getState()).toEqual({ blocked: null, saveError: null, generation: 1 });
    const both = snapshotOf({ 'Pierwsza.md': 'karta A: żółw', 'Druga.md': 'karta B: łódź' });
    b.setSnapshot(both);
    b.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
    await vi.advanceTimersByTimeAsync(50);
    expect(window.localStorage.getItem('k')).toBe(both);

    tabA.dispose();
    tabB.dispose();
  });
});

describe('quarantined snapshots: listing, reading and removing', () => {
  /** What "Start fresh" sets aside: a whole notebook, here one this build cannot open. */
  const OLDER = snapshotOf({ 'Zażółć gęślą jaźń.md': '- ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ 🦔\n' }, 99);
  const NEWER = snapshotOf({ 'Pchnąć w tę łódź jeża.md': '- lub ośm skrzyń fig\n' }, 99);
  const ACTIVE = snapshotOf({ 'Dziennik.md': '- bieżący brulion\n' });
  const OLDER_AT = '2026-12-13T21:05:09.007Z';
  const NEWER_AT = '2026-12-14T08:15:30.250Z';
  const bytesOf = (text: string) => new TextEncoder().encode(text).length;

  /** Sets `json` aside as "Start fresh" does, at the moment `iso`. */
  const quarantineAt = async (storage: SnapshotStorage, iso: string, json: string) => {
    vi.setSystemTime(new Date(iso));
    return await storage.quarantine!(json);
  };

  it.each([
    ['IndexedDB', 'indexedDb', () => createIndexedDbStorage('db', 'snapshots', 'k')],
    ['localStorage', 'localStorage', () => createLocalStorage('k')],
  ] as const)(
    '%s lists the snapshots set aside, newest first, reads one back and removes only that one',
    async (_name, store, open) => {
      vi.useFakeTimers();
      useIndexedDb(createFakeIndexedDb().factory);
      const storage = open();
      await storage.save(ACTIVE);
      expect(await storage.listQuarantined!()).toEqual({ snapshots: [], error: null });

      const olderKey = await quarantineAt(storage, OLDER_AT, OLDER);
      const newerKey = await quarantineAt(storage, NEWER_AT, NEWER);
      expect(olderKey).toBe(`k:quarantine:${OLDER_AT}`);

      // Another tab's storage object sees the same list: nothing is kept in memory.
      const listing = await open().listQuarantined!();
      expect(listing).toEqual({
        snapshots: [
          { key: newerKey, store, quarantinedAt: Date.parse(NEWER_AT), sizeBytes: bytesOf(NEWER) },
          { key: olderKey, store, quarantinedAt: Date.parse(OLDER_AT), sizeBytes: bytesOf(OLDER) },
        ],
        error: null,
      });
      // The size is the file's (UTF-8), not the count of UTF-16 units.
      expect(listing.snapshots[1]!.sizeBytes).toBeGreaterThan(OLDER.length);

      expect(await storage.readQuarantined!({ key: olderKey, store })).toBe(OLDER);
      expect(await storage.readQuarantined!({ key: newerKey, store })).toBe(NEWER);

      await storage.removeQuarantined!({ key: olderKey, store });
      expect((await storage.listQuarantined!()).snapshots.map((s) => s.key)).toEqual([newerKey]);
      expect(await storage.readQuarantined!({ key: olderKey, store })).toBeNull();
      expect(await storage.readQuarantined!({ key: newerKey, store })).toBe(NEWER);
      // The notebook in use and its revision are not touched.
      expect(await storage.read!()).toEqual({ json: ACTIVE, revision: 1 });

      // Removing one that is gone already is not an error.
      await storage.removeQuarantined!({ key: olderKey, store });
    },
  );

  it.each([
    ['IndexedDB', 'indexedDb', () => createIndexedDbStorage('db', 'snapshots', 'k')],
    ['localStorage', 'localStorage', () => createLocalStorage('k')],
  ] as const)(
    '%s reads and removes nothing but quarantine keys of its own snapshot',
    async (_name, store, open) => {
      useIndexedDb(createFakeIndexedDb().factory);
      const storage = open();
      await storage.save(ACTIVE);
      await createIndexedDbStorage('db', 'snapshots', 'other').quarantine!(OLDER);
      await createLocalStorage('other').quarantine!(OLDER);

      for (const key of ['k', 'k:revision', 'k:savedAt', 'other:quarantine:2026-12-14T08:15:30.250Z']) {
        await expect(storage.removeQuarantined!({ key, store })).rejects.toThrow(
          /not a quarantined snapshot/,
        );
        await expect(storage.readQuarantined!({ key, store })).rejects.toThrow(
          /not a quarantined snapshot/,
        );
      }
      expect(await storage.read!()).toEqual({ json: ACTIVE, revision: 1 });
      // Another snapshot's quarantine is not this one's to list.
      expect(await storage.listQuarantined!()).toEqual({ snapshots: [], error: null });
    },
  );

  it('IndexedDB lists the copies of both stores and removes each from its own', async () => {
    vi.useFakeTimers();
    const idb = createFakeIndexedDb();
    useIndexedDb(idb.factory);
    const storage = createIndexedDbStorage('db', 'snapshots', 'k');
    await storage.save(ACTIVE);
    const inIdb = await quarantineAt(storage, OLDER_AT, OLDER);
    // IndexedDB refuses: the copy is kept in localStorage instead.
    idb.control.failOpen = true;
    const inLocal = await quarantineAt(
      createIndexedDbStorage('db', 'snapshots', 'k'),
      NEWER_AT,
      NEWER,
    );
    expect(window.localStorage.getItem(inLocal)).toBe(NEWER);
    idb.control.failOpen = false;

    const fresh = createIndexedDbStorage('db', 'snapshots', 'k');
    expect(await fresh.listQuarantined!()).toEqual({
      snapshots: [
        {
          key: inLocal,
          store: 'localStorage',
          quarantinedAt: Date.parse(NEWER_AT),
          sizeBytes: bytesOf(NEWER),
        },
        {
          key: inIdb,
          store: 'indexedDb',
          quarantinedAt: Date.parse(OLDER_AT),
          sizeBytes: bytesOf(OLDER),
        },
      ],
      error: null,
    });
    expect(await fresh.readQuarantined!({ key: inLocal, store: 'localStorage' })).toBe(NEWER);
    expect(await fresh.readQuarantined!({ key: inIdb, store: 'indexedDb' })).toBe(OLDER);
    // A copy is looked for in the store it was listed in, nowhere else.
    expect(await fresh.readQuarantined!({ key: inIdb, store: 'localStorage' })).toBeNull();

    await fresh.removeQuarantined!({ key: inLocal, store: 'localStorage' });
    expect(window.localStorage.getItem(inLocal)).toBeNull();
    expect(idb.store('db', 'snapshots').get(inIdb)).toBe(OLDER);

    await fresh.removeQuarantined!({ key: inIdb, store: 'indexedDb' });
    expect(idb.store('db', 'snapshots').has(inIdb)).toBe(false);
    expect(idb.store('db', 'snapshots').get('k')).toBe(ACTIVE);
    expect(await fresh.listQuarantined!()).toEqual({ snapshots: [], error: null });
  });

  it('lists the snapshot a write moved aside after a storage that could not be read', async () => {
    const idb = createFakeIndexedDb();
    useIndexedDb(idb.factory);
    const storage = createIndexedDbStorage('db', 'snapshots', 'k');
    await storage.save(OLDER);
    storage.markUnread!();
    await storage.save(ACTIVE);

    const { snapshots } = await storage.listQuarantined!();
    expect(snapshots).toHaveLength(1);
    expect(snapshots[0]!.store).toBe('indexedDb');
    expect(await storage.readQuarantined!(snapshots[0]!)).toBe(OLDER);
  });

  it('says so when IndexedDB cannot be read, and still lists what localStorage holds', async () => {
    vi.useFakeTimers();
    const idb = createFakeIndexedDb();
    useIndexedDb(idb.factory);
    const storage = createIndexedDbStorage('db', 'snapshots', 'k');
    const inIdb = await quarantineAt(storage, OLDER_AT, OLDER);
    idb.control.failOpen = true;
    const blocked = createIndexedDbStorage('db', 'snapshots', 'k');
    const inLocal = await quarantineAt(blocked, NEWER_AT, NEWER);

    const listing = await blocked.listQuarantined!();
    expect(listing.snapshots.map((s) => [s.key, s.store])).toEqual([[inLocal, 'localStorage']]);
    expect(listing.error).toBe('IndexedDB blocked in private mode');
    await expect(blocked.readQuarantined!({ key: inIdb, store: 'indexedDb' })).rejects.toThrow(
      'IndexedDB blocked in private mode',
    );
    await expect(blocked.removeQuarantined!({ key: inIdb, store: 'indexedDb' })).rejects.toThrow(
      'IndexedDB blocked in private mode',
    );

    // A read that fails inside the transaction is reported the same way.
    idb.control.failOpen = false;
    idb.control.failRead = true;
    const unreadable = createIndexedDbStorage('db', 'snapshots', 'k');
    const second = await unreadable.listQuarantined!();
    expect(second.snapshots.map((s) => s.key)).toEqual([inLocal]);
    expect(second.error).toBe('Failed to read');
    await expect(unreadable.readQuarantined!({ key: inIdb, store: 'indexedDb' })).rejects.toThrow(
      'Failed to read',
    );
  });

  it('rejects, keeping the snapshot, when IndexedDB refuses the removal', async () => {
    const idb = createFakeIndexedDb();
    useIndexedDb(idb.factory);
    const storage = createIndexedDbStorage('db', 'snapshots', 'k');
    const key = await storage.quarantine!(OLDER);

    idb.control.failDelete = true;
    await expect(storage.removeQuarantined!({ key, store: 'indexedDb' })).rejects.toThrow(
      'Failed to delete',
    );
    expect(idb.store('db', 'snapshots').get(key)).toBe(OLDER);

    idb.control.failDelete = false;
    await storage.removeQuarantined!({ key, store: 'indexedDb' });
    expect(idb.store('db', 'snapshots').has(key)).toBe(false);
  });

  it('lists a key whose time cannot be read last, and skips what is not text', async () => {
    vi.useFakeTimers();
    const idb = createFakeIndexedDb();
    useIndexedDb(idb.factory);
    const storage = createIndexedDbStorage('db', 'snapshots', 'k');
    const dated = await quarantineAt(storage, OLDER_AT, OLDER);
    const store = idb.store('db', 'snapshots');
    store.set('k:quarantine:kiedyś', NEWER);
    store.set('k:quarantine:2026-12-14T08:15:30.250Z', { not: 'text' });
    window.localStorage.setItem('k:quarantine:', '');

    expect(await storage.listQuarantined!()).toEqual({
      snapshots: [
        {
          key: dated,
          store: 'indexedDb',
          quarantinedAt: Date.parse(OLDER_AT),
          sizeBytes: bytesOf(OLDER),
        },
        { key: 'k:quarantine:', store: 'localStorage', quarantinedAt: null, sizeBytes: 0 },
        {
          key: 'k:quarantine:kiedyś',
          store: 'indexedDb',
          quarantinedAt: null,
          sizeBytes: bytesOf(NEWER),
        },
      ],
      error: null,
    });
  });

  it('counts a size as the bytes of the downloaded file', async () => {
    const storage = createMemoryStorage();
    const texts = ['', 'abc', 'ąćęłńóśźż', '€', '🦔🦔', 'a\ud83d', '\udc00b', 'x߿ࠀ￿'];
    for (const text of texts) {
      const key = await storage.quarantine!(text);
      const { snapshots } = await storage.listQuarantined!();
      expect(snapshots.find((s) => s.key === key)?.sizeBytes, JSON.stringify(text)).toBe(
        bytesOf(text),
      );
      await storage.removeQuarantined!({ key, store: 'localStorage' });
    }
  });

  it('a localStorage that cannot list its keys is an error, not an empty list', async () => {
    const values = new Map<string, string>();
    const storage = createLocalStorage('k', {
      getItem: (key) => values.get(key) ?? null,
      setItem: (key, value) => void values.set(key, value),
      removeItem: (key) => void values.delete(key),
    });
    const key = await storage.quarantine!(OLDER);
    const listing = await storage.listQuarantined!();
    expect(listing.snapshots).toEqual([]);
    expect(listing.error).toMatch(/cannot list its keys/);
    // What is known by its key is still read and removed.
    expect(await storage.readQuarantined!({ key, store: 'localStorage' })).toBe(OLDER);
    await storage.removeQuarantined!({ key, store: 'localStorage' });
    expect(values.has(key)).toBe(false);
  });

  it('the module functions reach the storage of the attached persistence', async () => {
    const fake = createFakeWasmBridge({ initialSnapshot: ACTIVE });
    const storage = createMemoryStorage('{not valid json!!!');
    const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
      onError: () => {},
    });
    expect(await listQuarantinedSnapshots()).toEqual({ snapshots: [], error: null });
    await persistence.startFresh();

    const { snapshots, error } = await listQuarantinedSnapshots();
    expect(error).toBeNull();
    expect(snapshots).toHaveLength(1);
    expect(snapshots[0]!.sizeBytes).toBe('{not valid json!!!'.length);
    expect(await readQuarantinedSnapshot(snapshots[0]!)).toBe('{not valid json!!!');
    // Nothing of it reached the browser's own storage.
    expect(window.localStorage.length).toBe(0);

    await removeQuarantinedSnapshot(snapshots[0]!);
    expect(await storage.listQuarantined!()).toEqual({ snapshots: [], error: null });
    expect(await storage.load()).toBe(ACTIVE);
    persistence.dispose();
  });

  it('the module functions use the default storage with no persistence attached, or the one given', async () => {
    // jsdom has no IndexedDB: the default storage keeps everything in localStorage.
    const key = `brulion:wasm:snapshot:v1:quarantine:${NEWER_AT}`;
    window.localStorage.setItem(key, NEWER);
    const expected: QuarantinedSnapshot = {
      key,
      store: 'localStorage',
      quarantinedAt: Date.parse(NEWER_AT),
      sizeBytes: bytesOf(NEWER),
    };
    expect(await listQuarantinedSnapshots()).toEqual({ snapshots: [expected], error: null });
    expect(await readQuarantinedSnapshot(expected)).toBe(NEWER);
    await removeQuarantinedSnapshot(expected);
    expect(window.localStorage.getItem(key)).toBeNull();

    const memory = createMemoryStorage();
    const kept = await memory.quarantine!(OLDER);
    expect((await listQuarantinedSnapshots(memory)).snapshots.map((s) => s.key)).toEqual([kept]);
    expect(await readQuarantinedSnapshot({ key: kept, store: 'localStorage' }, memory)).toBe(OLDER);
    await removeQuarantinedSnapshot({ key: kept, store: 'localStorage' }, memory);
    expect(await listQuarantinedSnapshots(memory)).toEqual({ snapshots: [], error: null });

    // A storage that keeps nothing aside has nothing to list, and nothing to remove.
    const plain: SnapshotStorage = {
      load: async () => null,
      save: async () => {},
      clear: async () => {},
    };
    expect(await listQuarantinedSnapshots(plain)).toEqual({ snapshots: [], error: null });
    expect(await readQuarantinedSnapshot(expected, plain)).toBeNull();
    await expect(removeQuarantinedSnapshot(expected, plain)).rejects.toThrow(/cannot remove/);
  });
});

describe('two tabs of one browser', () => {
  const settle = (): Promise<void> => new Promise<void>((resolve) => setTimeout(resolve, 0));
  const until = (check: () => boolean): Promise<void> =>
    vi.waitFor(() => expect(check()).toBe(true), { timeout: 2000 });

  function openTab(hub: ReturnType<typeof createChannelHub>, locks: LockManager | null, id: string) {
    const fake = createFakeWasmBridge();
    const storage = createLocalStorage('k');
    const tabs = createSnapshotTabCoordinator({
      name: 'k',
      locks,
      channel: hub.connect(),
      graceMs: 10,
      handoffMs: 200,
      tabId: id,
    });
    return attachWasmSnapshotPersistence(fake.bridge, storage, {
      debounceMs: 20,
      tabs,
      onError: () => {},
    }).then((persistence) => ({ fake, persistence }));
  }
  const edit = (tab: { fake: FakeBridgeController }, snapshot: string) => {
    tab.fake.setSnapshot(snapshot);
    tab.fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
  };

  it.each([
    ['with Web Locks', (): LockManager | null => createFakeLocks()],
    ['without Web Locks', (): LockManager | null => null],
  ] as const)('%s: the second tab is paused, takes over, and both edits are kept', async (_name, makeLocks) => {
    const hub = createChannelHub();
    const locks = makeLocks();
    const first = await openTab(hub, locks, 'tab-a');
    expect(first.persistence.getState().blocked).toBeNull();

    const fromA = snapshotOf({ 'Notatka A.md': 'zażółć gęślą jaźń' });
    edit(first, fromA);
    await first.persistence.flush();
    expect(window.localStorage.getItem('k')).toBe(fromA);

    const second = await openTab(hub, locks, 'tab-b');
    await until(() => second.persistence.getState().blocked?.kind === 'other_tab');
    // It shows the stored notebook, read-only.
    expect(second.fake.getSnapshot()).toBe(fromA);
    edit(second, snapshotOf({ 'Zgubiona.md': 'nie do zapisu' }));
    await new Promise((resolve) => setTimeout(resolve, 60));
    await second.persistence.flush();
    expect(window.localStorage.getItem('k')).toBe(fromA);

    // The first tab has an edit still waiting for its debounce when the second takes over.
    const fromA2 = snapshotOf({ 'Notatka A.md': 'zażółć gęślą jaźń', 'Druga A.md': 'ąćęłńóśźż' });
    edit(first, fromA2);
    await second.persistence.takeOver();

    expect(window.localStorage.getItem('k')).toBe(fromA2);
    expect(second.fake.getSnapshot()).toBe(fromA2);
    expect(second.persistence.getState()).toEqual({ blocked: null, saveError: null, generation: 1 });
    await until(() => first.persistence.getState().blocked?.kind === 'other_tab');

    // The second tab edits another note; the first one no longer saves.
    const fromBoth = snapshotOf({
      'Notatka A.md': 'zażółć gęślą jaźń',
      'Druga A.md': 'ąćęłńóśźż',
      'Notatka B.md': 'pchnąć w tę łódź jeża',
    });
    edit(second, fromBoth);
    await second.persistence.flush();
    edit(first, snapshotOf({ 'Stara.md': 'karta A po przejęciu' }));
    await new Promise((resolve) => setTimeout(resolve, 60));
    await first.persistence.flush();
    expect(window.localStorage.getItem('k')).toBe(fromBoth);

    // "A reload": new tabs read both edits.
    first.persistence.dispose();
    second.persistence.dispose();
    const reloaded = await openTab(hub, locks, 'tab-c');
    expect(reloaded.fake.getSnapshot()).toBe(fromBoth);
    expect(reloaded.persistence.getState().blocked).toBeNull();
    reloaded.persistence.dispose();
  });

  it('the paused tab becomes the writer by itself when the other tab is closed', async () => {
    const hub = createChannelHub();
    const locks = createFakeLocks();
    const first = await openTab(hub, locks, 'tab-a');
    const second = await openTab(hub, locks, 'tab-b');
    expect(second.persistence.getState().blocked?.kind).toBe('other_tab');

    const last = snapshotOf({ 'Ostatnia.md': 'zapisane tuż przed zamknięciem' });
    edit(first, last);
    await first.persistence.flush();
    first.persistence.dispose();

    await until(() => second.persistence.getState().blocked === null);
    expect(second.fake.getSnapshot()).toBe(last);
    expect(second.persistence.getState().generation).toBe(1);
    const next = snapshotOf({ 'Ostatnia.md': 'dalej w drugiej karcie' });
    edit(second, next);
    await second.persistence.flush();
    expect(window.localStorage.getItem('k')).toBe(next);
    second.persistence.dispose();
  });

  it('the tab that gave way becomes the writer again when the tab that took over is closed', async () => {
    const hub = createChannelHub();
    const locks = createFakeLocks();
    const first = await openTab(hub, locks, 'tab-a');
    const second = await openTab(hub, locks, 'tab-b');
    await second.persistence.takeOver();
    await until(() => first.persistence.getState().blocked?.kind === 'other_tab');

    const fromB = snapshotOf({ 'Z drugiej karty.md': 'źdźbło' });
    edit(second, fromB);
    await second.persistence.flush();
    second.persistence.dispose();

    await until(() => first.persistence.getState().blocked === null);
    expect(first.fake.getSnapshot()).toBe(fromB);
    expect(first.persistence.getState().generation).toBe(1);
    const next = snapshotOf({ 'Z drugiej karty.md': 'źdźbło', 'Z pierwszej.md': 'znów pierwsza karta' });
    edit(first, next);
    await first.persistence.flush();
    expect(window.localStorage.getItem('k')).toBe(next);
    first.persistence.dispose();
  });

  it('a reload gets the lock its own closing page still held', async () => {
    const hub = createChannelHub();
    const locks = createFakeLocks();
    const closing = await openTab(hub, locks, 'tab-a');
    const opening = createSnapshotTabCoordinator({
      name: 'k',
      locks,
      channel: hub.connect(),
      graceMs: 200,
      tabId: 'tab-a2',
    });
    const handlers = { onLost: vi.fn(), onGranted: vi.fn(), onReleaseRequested: vi.fn() };
    const started = opening.start(handlers);
    await settle();
    closing.persistence.dispose();
    expect(await started).toBe(true);
    expect(handlers.onGranted).not.toHaveBeenCalled();
    opening.dispose();
  });

  it('a writer that does not answer loses the lock after the wait, and its late save is refused', async () => {
    const hub = createChannelHub();
    const locks = createFakeLocks();
    const first = await openTab(hub, locks, 'tab-a');
    edit(first, snapshotOf({ 'A.md': 'pierwsza wersja' }));
    await first.persistence.flush();

    // The second tab talks on a channel the first one never hears (a frozen tab).
    const deaf = createChannelHub();
    const second = await openTab(deaf, locks, 'tab-b');
    expect(second.persistence.getState().blocked?.kind).toBe('other_tab');
    await second.persistence.takeOver();
    expect(second.persistence.getState().blocked).toBeNull();
    await until(() => first.persistence.getState().blocked?.kind === 'other_tab');

    const fromB = snapshotOf({ 'A.md': 'pierwsza wersja', 'B.md': 'druga karta' });
    edit(second, fromB);
    await second.persistence.flush();
    edit(first, snapshotOf({ 'A.md': 'spóźniony zapis' }));
    await new Promise((resolve) => setTimeout(resolve, 60));
    expect(window.localStorage.getItem('k')).toBe(fromB);

    first.persistence.dispose();
    second.persistence.dispose();
  });

  it('a browser that refuses Web Locks falls back to the messages instead of pausing every tab', async () => {
    const hub = createChannelHub();
    const refusing = {
      request: () => Promise.reject(new DOMException('The operation is insecure.', 'SecurityError')),
    } as unknown as LockManager;
    const first = await openTab(hub, refusing, 'tab-a');
    expect(first.persistence.getState().blocked).toBeNull();
    const fromA = snapshotOf({ 'A.md': 'bez blokad: żółć' });
    edit(first, fromA);
    await first.persistence.flush();
    expect(window.localStorage.getItem('k')).toBe(fromA);

    const second = await openTab(hub, refusing, 'tab-b');
    await until(() => second.persistence.getState().blocked?.kind === 'other_tab');
    await second.persistence.takeOver();
    expect(second.persistence.getState().blocked).toBeNull();
    await until(() => first.persistence.getState().blocked?.kind === 'other_tab');

    first.persistence.dispose();
    second.persistence.dispose();
  });

  it('messages travel over storage events where there is no BroadcastChannel', () => {
    const original = globalThis.BroadcastChannel;
    Object.defineProperty(globalThis, 'BroadcastChannel', { value: undefined, configurable: true });
    try {
      const channel = createTabChannel('k:tabs');
      const heard: TabMessage[] = [];
      channel.subscribe((message) => heard.push(message));

      channel.post({ type: 'takeover', from: 'tab-a' });
      const written = window.localStorage.getItem('k:tabs');
      expect(JSON.parse(written!)).toMatchObject({ message: { type: 'takeover', from: 'tab-a' } });

      // What another tab writes arrives as a storage event.
      window.dispatchEvent(
        new StorageEvent('storage', {
          key: 'k:tabs',
          newValue: JSON.stringify({ message: { type: 'released', from: 'tab-b', to: 'tab-a' }, n: '1' }),
        }),
      );
      window.dispatchEvent(new StorageEvent('storage', { key: 'k:tabs', newValue: '{not json' }));
      window.dispatchEvent(new StorageEvent('storage', { key: 'other', newValue: written }));
      expect(heard).toEqual([{ type: 'released', from: 'tab-b', to: 'tab-a' }]);

      channel.close();
      window.dispatchEvent(new StorageEvent('storage', { key: 'k:tabs', newValue: written }));
      expect(heard).toHaveLength(1);
    } finally {
      Object.defineProperty(globalThis, 'BroadcastChannel', { value: original, configurable: true });
    }
  });
});

describe('WASM runtime detection & initWebRuntime bootstrap', () => {
  it('detectRuntimeTransport resolves tauri > wasm > mock cleanly', () => {
    expect(detectRuntimeTransport()).toBe('mock');

    window.__BRULION_INIT_WASM__ = () => undefined;
    expect(detectRuntimeTransport()).toBe('wasm');
    delete window.__BRULION_INIT_WASM__;

    window.__BRULION_WASM__ = createFakeWasmBridge().bridge;
    expect(detectRuntimeTransport()).toBe('wasm');

    window.__TAURI_INTERNALS__ = {};
    expect(detectRuntimeTransport()).toBe('tauri');
  });

  it('initWebRuntime attaches persistence to pre-attached window.__BRULION_WASM__ and disposes both cleanly', async () => {
    vi.useFakeTimers();
    const initialPersisted = JSON.stringify({
      version: 1,
      vaultPath: '/brulion-web',
      files: { 'Saved.md': { encoding: 'utf8', data: '# Persisted' } },
    });
    const storage = createMemoryStorage(initialPersisted);
    const fake = createFakeWasmBridge();
    window.__BRULION_WASM__ = fake.bridge;

    const runtime = await initWebRuntime({
      storage,
      persistence: { debounceMs: 150 },
    });

    expect(runtime.kind).toBe('wasm');
    expect(runtime.client.transportKind).toBe('wasm');
    expect(runtime.persistence?.restoreStatus).toBe('restored');
    expect(fake.getSnapshot()).toBe(initialPersisted);

    // Mutating through BrulionClient triggers debounced snapshot persistence
    await runtime.client.call('page.create', { title: 'NewNote' });
    await vi.advanceTimersByTimeAsync(150);
    expect(await storage.load()).toContain('NewNote.md');

    runtime.dispose();
    expect(fake.disposeSpy).toHaveBeenCalledTimes(1);
    expect(fake.listenerCount()).toBe(0);
  });

  it('initWebRuntime supports window.__BRULION_INIT_WASM__ hook via bootstrapWasmModule and falls back to mock on error', async () => {
    const fake = createFakeWasmBridge();
    const initDefault = vi.fn().mockResolvedValue(undefined);
    const constructedLanguages: Array<string | undefined> = [];

    class FakeWasmAppShell implements WasmAppShellInstance {
      private nextId = 1;
      private readonly unsubs = new Map<number, () => void>();
      constructor(language?: string) {
        constructedLanguages.push(language);
      }
      rpc(method: string, paramsJson: string): string {
        return fake.bridge.rpc(method, paramsJson) as string;
      }
      subscribe(listener: (eventJson: string) => void): number {
        const id = this.nextId++;
        this.unsubs.set(id, fake.bridge.subscribe(listener));
        return id;
      }
      unsubscribe(id: number): void {
        this.unsubs.get(id)?.();
        this.unsubs.delete(id);
      }
      export_snapshot(): string {
        return fake.bridge.exportSnapshot!();
      }
      import_snapshot(snapshotJson: string): void {
        fake.bridge.importSnapshot!(snapshotJson);
      }
      dispose(): void {
        fake.bridge.dispose!();
      }
    }

    const fakeModule: WasmPackModule = {
      default: initDefault,
      WasmAppShell: FakeWasmAppShell,
    };

    window.__BRULION_INIT_WASM__ = async () => {
      await bootstrapWasmModule(fakeModule, 'pl');
    };

    const storage = createMemoryStorage();
    const runtime = await initWebRuntime({ storage });
    expect(initDefault).toHaveBeenCalledTimes(1);
    expect(constructedLanguages).toEqual(['pl']);
    expect(runtime.kind).toBe('wasm');
    const status = await runtime.client.call('vault.status', {});
    expect(status.path).toBe('/brulion-web');
    runtime.dispose();

    // Failing init hook degrades gracefully to mock transport
    delete window.__BRULION_WASM__;
    const onWasmInitError = vi.fn();
    window.__BRULION_INIT_WASM__ = () => Promise.reject(new Error('Failed to fetch .wasm'));

    const fallbackRuntime = await initWebRuntime({ onWasmInitError });
    expect(onWasmInitError).toHaveBeenCalledTimes(1);
    expect(fallbackRuntime.kind).toBe('mock');
    expect(fallbackRuntime.persistence).toBeNull();
    fallbackRuntime.dispose();
  });

  it('initWebRuntime selects tauri when window.__TAURI_INTERNALS__ is present and mock in standalone browser', async () => {
    const standalone = await initWebRuntime();
    expect(standalone.kind).toBe('mock');
    expect(standalone.persistence).toBeNull();
    standalone.dispose();

    window.__TAURI_INTERNALS__ = {};
    const tauri = await initWebRuntime();
    expect(tauri.kind).toBe('tauri');
    expect(tauri.persistence).toBeNull();
    tauri.dispose();
  });
});

describe('UI flow harness primitives (setFixedClock & persistence bypass/cancel)', () => {
  afterEach(() => {
    setWasmPersistenceHarnessBypass(false);
    vi.useRealTimers();
  });

  it('setWasmFixedClock forwards valid timestamps/timezones and rejects unsupported or invalid inputs explicitly', async () => {
    const calls: Array<[number | undefined, string | undefined]> = [];

    class ClockShell implements WasmAppShellInstance {
      rpc(): string {
        return '{}';
      }
      subscribe(): number {
        return 1;
      }
      unsubscribe(): void {}
      export_snapshot(): string {
        return '{}';
      }
      import_snapshot(): void {}
      set_fixed_clock_utc_ms(utcMs?: number, tzIana?: string): void {
        calls.push([utcMs, tzIana]);
      }
      dispose(): void {}
    }

    const bridge = await bootstrapWasmModule({
      default: async () => undefined,
      WasmAppShell: ClockShell,
    });

    setWasmFixedClock(1_797_940_800_000, 'Europe/Warsaw', bridge);
    setWasmFixedClock(1_797_940_800_000, null, bridge);
    setWasmFixedClock(null, null, bridge);
    expect(calls).toEqual([
      [1_797_940_800_000, 'Europe/Warsaw'],
      [1_797_940_800_000, undefined],
      [undefined, undefined],
    ]);

    // Invalid timestamps / timezone combinations throw explicit errors without calling WASM.
    expect(() => setWasmFixedClock(Number.NaN, 'UTC', bridge)).toThrow(/Invalid fixed clock/);
    expect(() => setWasmFixedClock(Number.POSITIVE_INFINITY, 'UTC', bridge)).toThrow(
      /Invalid fixed clock/,
    );
    expect(() => setWasmFixedClock(1234.5, 'UTC', bridge)).toThrow(/Invalid fixed clock/);
    expect(() => setWasmFixedClock(null, 'Europe/Warsaw', bridge)).toThrow(
      /without a fixed UTC timestamp/,
    );

    // A bridge without setFixedClock support throws explicitly rather than silently succeeding.
    const legacyBridge: WasmBridge = { rpc: () => '{}', subscribe: () => () => {} };
    expect(() => setWasmFixedClock(1_797_940_800_000, 'UTC', legacyBridge)).toThrow(
      /does not support setFixedClock/,
    );
  });

  it('wasmPersistence cancels pending debounce timers and bypasses IndexedDB writes in flow harness mode', async () => {
    vi.useFakeTimers();
    const saveSpy = vi.fn().mockResolvedValue(undefined);
    const writeSpy = vi.fn().mockResolvedValue(1);
    const loadSpy = vi.fn().mockResolvedValue(null);
    const readSpy = vi.fn().mockResolvedValue({ json: null, revision: 0 });
    const storage: SnapshotStorage = {
      load: loadSpy,
      read: readSpy,
      save: saveSpy,
      write: writeSpy,
      clear: vi.fn().mockResolvedValue(undefined),
    };

    const fake = createFakeWasmBridge();
    const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
      debounceMs: 250,
    });

    try {
      // Queue a debounced save, then cancel it before the timer fires.
      fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      await cancelActiveWasmPersistenceSaves();
      await vi.advanceTimersByTimeAsync(1000);
      expect(writeSpy).not.toHaveBeenCalled();
      expect(saveSpy).not.toHaveBeenCalled();

      // Enable opt-in harness bypass: mutations, flush(), pagehide, and persistSnapshotNow() touch nothing.
      setWasmPersistenceHarnessBypass(true);
      expect(isWasmPersistenceHarnessBypassed()).toBe(true);
      fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      await persistence.flush();
      await persistSnapshotNow('{"version":1,"vaultPath":"/brulion-web","files":{}}');
      window.dispatchEvent(new Event('pagehide'));
      await vi.advanceTimersByTimeAsync(1000);
      expect(writeSpy).not.toHaveBeenCalled();
      expect(saveSpy).not.toHaveBeenCalled();
    } finally {
      persistence.dispose();
    }

    // Booting with `harnessBypass: true` skips even initial storage read.
    readSpy.mockClear();
    loadSpy.mockClear();
    const bypassed = await attachWasmSnapshotPersistence(fake.bridge, storage, {
      debounceMs: 100,
      harnessBypass: true,
    });
    try {
      expect(bypassed.restoreStatus).toBe('empty');
      expect(readSpy).not.toHaveBeenCalled();
      expect(loadSpy).not.toHaveBeenCalled();
      fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
      await vi.advanceTimersByTimeAsync(500);
      expect(writeSpy).not.toHaveBeenCalled();
    } finally {
      bypassed.dispose();
    }
  });
});
