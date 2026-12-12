import { afterEach, describe, expect, it, vi } from 'vitest';
import { mockAppSettings } from './transports/mock';
import {
  attachWasmSnapshotPersistence,
  bootstrapWasmModule,
  BrulionClient,
  createIndexedDbStorage,
  createLocalStorage,
  createMemoryStorage,
  createWasmTransport,
  detectRuntimeTransport,
  initWebRuntime,
  type ShellEvent,
  type WasmAppShellInstance,
  type WasmBridge,
  type WasmPackModule,
} from './index';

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

function createFakeIndexedDbFactory(options?: { failOpen?: boolean }): IDBFactory {
  const databases = new Map<string, Map<string, Map<IDBValidKey, unknown>>>();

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
      if (options?.failOpen) {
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
          const tx = {
            error: null as DOMException | null,
            oncomplete: null as ((this: IDBTransaction, ev: Event) => void) | null,
            onerror: null as ((this: IDBTransaction, ev: Event) => void) | null,
            onabort: null as ((this: IDBTransaction, ev: Event) => void) | null,
            objectStore: () => ({
              get: (key: IDBValidKey) => {
                const getReq = {
                  result: undefined as unknown,
                  error: null as DOMException | null,
                  onsuccess: null as ((this: IDBRequest, ev: Event) => void) | null,
                  onerror: null as ((this: IDBRequest, ev: Event) => void) | null,
                } as unknown as IDBRequest;
                queueMicrotask(() => {
                  Object.defineProperty(getReq, 'result', {
                    value: store.get(key),
                    configurable: true,
                  });
                  getReq.onsuccess?.call(getReq, new Event('success'));
                  tx.oncomplete?.call(tx as unknown as IDBTransaction, new Event('complete'));
                });
                return getReq;
              },
              put: (val: unknown, key: IDBValidKey) => {
                const putReq = {
                  onsuccess: null as ((this: IDBRequest, ev: Event) => void) | null,
                  onerror: null as ((this: IDBRequest, ev: Event) => void) | null,
                } as unknown as IDBRequest;
                queueMicrotask(() => {
                  store.set(key, val);
                  putReq.onsuccess?.call(putReq, new Event('success'));
                  tx.oncomplete?.call(tx as unknown as IDBTransaction, new Event('complete'));
                });
                return putReq;
              },
              delete: (key: IDBValidKey) => {
                const delReq = {
                  onsuccess: null as ((this: IDBRequest, ev: Event) => void) | null,
                  onerror: null as ((this: IDBRequest, ev: Event) => void) | null,
                } as unknown as IDBRequest;
                queueMicrotask(() => {
                  store.delete(key);
                  delReq.onsuccess?.call(delReq, new Event('success'));
                  tx.oncomplete?.call(tx as unknown as IDBTransaction, new Event('complete'));
                });
                return delReq;
              },
            }),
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

  return { open } as unknown as IDBFactory;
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
    expect(await blockedStorage.load()).toBeNull();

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
    const saveSpy = vi.spyOn(storage, 'save');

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
    const saveSpy = vi.spyOn(storage, 'save');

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
    const saveSpy = vi.spyOn(storage, 'save');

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
    const saveSpy = vi.spyOn(storage, 'save');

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
    const saveSpy = vi.spyOn(storage, 'save');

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

  it('handles corrupt saved snapshots cleanly without crashing boot and still persists later edits', async () => {
    vi.useFakeTimers();
    const freshDemoSnapshot = JSON.stringify({
      version: 1,
      vaultPath: '/brulion-web',
      files: { 'Demo.md': { encoding: 'utf8', data: 'Fresh demo' } },
    });
    const fake = createFakeWasmBridge({ initialSnapshot: freshDemoSnapshot });
    const storage = createMemoryStorage('{not valid json!!!');
    const onError = vi.fn();

    const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
      debounceMs: 100,
      onError,
    });

    expect(persistence.restoreStatus).toBe('corrupt');
    expect(persistence.restoreError).toBeTruthy();
    expect(onError).toHaveBeenCalledWith('restore', expect.any(Error));
    // Bridge remains cleanly on fresh demo vault
    expect(fake.getSnapshot()).toBe(freshDemoSnapshot);

    // Subsequent edits still persist cleanly
    const updatedSnapshot = JSON.stringify({
      version: 1,
      vaultPath: '/brulion-web',
      files: { 'Demo.md': { encoding: 'utf8', data: 'Edited after recovery' } },
    });
    fake.setSnapshot(updatedSnapshot);
    fake.emit({ type: 'vault.changed', vaultPath: '/brulion-web', reason: 'pages' });
    await vi.advanceTimersByTimeAsync(100);
    expect(await storage.load()).toBe(updatedSnapshot);

    persistence.dispose();
  });

  it('flushes pending changes immediately on flush() and cancels timers/subscriptions on dispose()', async () => {
    vi.useFakeTimers();
    const fake = createFakeWasmBridge();
    const storage = createMemoryStorage();
    const saveSpy = vi.spyOn(storage, 'save');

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
    const saveSpy = vi.spyOn(storage, 'save');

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
