import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushActiveEdits } from '@/shell/draftFlush';
import { useAppStore } from '@/store/appStore';
import { clearScanDraft, saveScanDraft } from './scanDraft';
import {
  DEFAULT_QUAD,
  FULL_FRAME_QUAD,
  outlinesPage,
  withCornerMoved,
  type ScanQuad,
} from './scanPages';
import { ScanView } from './ScanView';

const shell = vi.hoisted(() => ({
  tauri: true,
  detect: vi.fn(),
  process: vi.fn(),
  save: vi.fn(),
  pdf: vi.fn(),
  diagLog: vi.fn(),
}));

vi.mock('@/rpc', async (original) => ({
  ...(await original<typeof import('@/rpc')>()),
  isTauriRuntime: () => shell.tauri,
  docscanDetectCorners: shell.detect,
  docscanProcessPage: shell.process,
  docscanSavePagesPdf: shell.save,
  docscanPagesPdf: shell.pdf,
  diagLogEvent: shell.diagLog,
}));

interface FakeIdbControl {
  /** Data keyed by dbName -> storeName -> key -> value. */
  dbs: Map<string, Map<string, Map<string, unknown>>>;
  failOpen: Error | null;
  failGet: Error | null;
  failPut: Error | null;
  failDelete: Error | null;
  /** Optional gate to pause `get` requests for race-condition testing. */
  getGate: { promise: Promise<void>; release: () => void } | null;
  putCount: number;
  deleteCount: number;
}

function makeGate() {
  let release!: () => void;
  const promise = new Promise<void>((resolve) => {
    release = resolve;
  });
  return { promise, release };
}

function createFakeIndexedDb(): { factory: IDBFactory; control: FakeIdbControl } {
  const control: FakeIdbControl = {
    dbs: new Map(),
    failOpen: null,
    failGet: null,
    failPut: null,
    failDelete: null,
    getGate: null,
    putCount: 0,
    deleteCount: 0,
  };

  const getStoreMap = (dbName: string, storeName: string) => {
    let db = control.dbs.get(dbName);
    if (!db) {
      db = new Map();
      control.dbs.set(dbName, db);
    }
    let store = db.get(storeName);
    if (!store) {
      store = new Map();
      db.set(storeName, store);
    }
    return store;
  };

  const makeRequest = <T,>() =>
    ({
      result: undefined as unknown as T,
      error: null as DOMException | null,
      onsuccess: null as ((this: IDBRequest<T>, ev: Event) => unknown) | null,
      onerror: null as ((this: IDBRequest<T>, ev: Event) => unknown) | null,
    }) as unknown as IDBRequest<T>;

  const fireSuccess = <T,>(req: IDBRequest<T>, result: T) => {
    (req as { result: T }).result = result;
    queueMicrotask(() => {
      req.onsuccess?.call(req, new Event('success'));
    });
  };

  const fireError = <T,>(req: IDBRequest<T>, err: Error) => {
    (req as { error: Error }).error = err;
    queueMicrotask(() => {
      req.onerror?.call(req, new Event('error'));
    });
  };

  const open = (dbName: string) => {
    const req = makeRequest<IDBDatabase>() as IDBOpenDBRequest;
    const dbStores = control.dbs.get(dbName) ?? new Map<string, Map<string, unknown>>();
    const hadDb = control.dbs.has(dbName);
    if (!hadDb) control.dbs.set(dbName, dbStores);

    const db = {
      name: dbName,
      objectStoreNames: {
        contains: (name: string) => dbStores.has(name),
      },
      createObjectStore: (name: string) => {
        if (!dbStores.has(name)) dbStores.set(name, new Map());
        return {} as IDBObjectStore;
      },
      onversionchange: null as (() => void) | null,
      onclose: null as (() => void) | null,
      close: () => {},
      transaction: (storeName: string) => {
        const tx = {
          error: null as Error | null,
          oncomplete: null as (() => void) | null,
          onerror: null as (() => void) | null,
          onabort: null as (() => void) | null,
          abort: () => {
            queueMicrotask(() => tx.onabort?.());
          },
          objectStore: () => ({
            get: (key: string) => {
              const gReq = makeRequest<unknown>();
              const run = () => {
                if (control.failGet) {
                  tx.error = control.failGet;
                  fireError(gReq, control.failGet);
                  queueMicrotask(() => tx.onerror?.());
                  return;
                }
                const store = getStoreMap(dbName, storeName);
                fireSuccess(gReq, store.get(key));
                queueMicrotask(() => tx.oncomplete?.());
              };
              if (control.getGate) {
                void control.getGate.promise.then(run);
              } else {
                run();
              }
              return gReq;
            },
            put: (value: unknown, key: string) => {
              const pReq = makeRequest<IDBValidKey>();
              if (control.failPut) {
                tx.error = control.failPut;
                fireError(pReq, control.failPut);
                queueMicrotask(() => tx.onerror?.());
                return pReq;
              }
              control.putCount += 1;
              const store = getStoreMap(dbName, storeName);
              store.set(key, structuredClone(value));
              fireSuccess(pReq, key);
              queueMicrotask(() => tx.oncomplete?.());
              return pReq;
            },
            delete: (key: string) => {
              const dReq = makeRequest<undefined>();
              if (control.failDelete) {
                tx.error = control.failDelete;
                fireError(dReq, control.failDelete);
                queueMicrotask(() => tx.onerror?.());
                return dReq;
              }
              control.deleteCount += 1;
              const store = getStoreMap(dbName, storeName);
              store.delete(key);
              fireSuccess(dReq, undefined);
              queueMicrotask(() => tx.oncomplete?.());
              return dReq;
            },
          }),
        };
        return tx as unknown as IDBTransaction;
      },
    } as unknown as IDBDatabase;

    queueMicrotask(() => {
      if (control.failOpen) {
        (req as { error: Error }).error = control.failOpen;
        req.onerror?.call(req, new Event('error'));
        return;
      }
      (req as { result: IDBDatabase }).result = db;
      if (!hadDb) {
        (req as { onupgradeneeded: ((ev: Event) => void) | null }).onupgradeneeded?.(new Event('upgradeneeded'));
      }
      req.onsuccess?.call(req, new Event('success'));
    });

    return req;
  };

  return { factory: { open } as unknown as IDBFactory, control };
}

function setIndexedDb(factory: IDBFactory | undefined) {
  Object.defineProperty(globalThis, 'indexedDB', {
    value: factory,
    writable: true,
    configurable: true,
  });
}

function jpegFile(name: string, payload: string): File {
  return new File([payload], name, { type: 'image/jpeg' });
}

function importFiles(...files: File[]) {
  fireEvent.change(screen.getByTestId('scan-file-input'), { target: { files } });
}

async function flush() {
  await act(async () => {
    for (let i = 0; i < 20; i += 1) await Promise.resolve();
  });
}

const pageCountText = () => screen.getByTestId('scan-page-count').textContent;
const toastMessages = () => useAppStore.getState().toasts.map((t) => t.message);
const onStagePayload = () => atob(screen.getByTestId('scan-photo').getAttribute('src')!.split(',')[1]!);

function readAllDraftValues(control: FakeIdbControl): unknown[] {
  const values: unknown[] = [];
  for (const db of control.dbs.values()) {
    for (const store of db.values()) {
      for (const value of store.values()) values.push(value);
    }
  }
  return values;
}

const initialStoreState = useAppStore.getState();
const originalIndexedDb = globalThis.indexedDB;
const originalImage = globalThis.Image;
const originalGetContext = HTMLCanvasElement.prototype.getContext;
const originalToDataURL = HTMLCanvasElement.prototype.toDataURL;

function stubImages() {
  class FakeImage {
    naturalWidth = 800;
    naturalHeight = 1000;
    onload: (() => void) | null = null;
    onerror: (() => void) | null = null;
    set src(_value: string) {
      queueMicrotask(() => this.onload?.());
    }
  }
  globalThis.Image = FakeImage as unknown as typeof Image;
  HTMLCanvasElement.prototype.getContext = vi.fn(
    () =>
      ({
        fillStyle: '',
        imageSmoothingQuality: 'high',
        fillRect: () => {},
        drawImage: () => {},
      }) as unknown as CanvasRenderingContext2D,
  ) as unknown as typeof HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.toDataURL = vi.fn(() => 'data:image/jpeg;base64,Y2FudmFz');
}

function openAndroidScanner(vaultPath = '/vault-a', insertIntoPageId?: string) {
  useAppStore.setState({
    language: 'pl',
    platform: 'android',
    vaultPath,
    lockStatus: { ...useAppStore.getState().lockStatus, locked: false },
  });
  useAppStore.getState().openScanView(insertIntoPageId ? { insertIntoPageId } : undefined);
  return render(<ScanView />);
}

describe('ScanView unsaved draft persistence', () => {
  let idbControl: FakeIdbControl;

  beforeEach(() => {
    const fake = createFakeIndexedDb();
    idbControl = fake.control;
    setIndexedDb(fake.factory);
    localStorage.clear();
    useAppStore.setState(initialStoreState, true);
    shell.tauri = true;
    shell.detect.mockReset().mockResolvedValue({ detected: false, corners: [] });
    shell.process.mockReset().mockImplementation(async (_url: string, opts: { look: string; rotationSteps: number }) => ({
      jpegDataUrl: `data:image/jpeg;base64,${btoa(`page:${opts.look}:${opts.rotationSteps}`)}`,
    }));
    shell.save.mockReset().mockResolvedValue({ savedPath: 'assets/skan.pdf', markdownEmbed: '![[skan.pdf]]' });
    shell.pdf.mockReset();
    shell.diagLog.mockReset().mockResolvedValue(undefined);
    stubImages();
  });

  afterEach(() => {
    setIndexedDb(originalIndexedDb);
    globalThis.Image = originalImage;
    HTMLCanvasElement.prototype.getContext = originalGetContext;
    HTMLCanvasElement.prototype.toDataURL = originalToDataURL;
    vi.restoreAllMocks();
  });

  it('persists multi-page scan with Polish title and edits across unmount and remount', async () => {
    const first = openAndroidScanner('/vault-a');
    fireEvent.change(screen.getByTestId('scan-title-input'), { target: { value: 'Umowa żółć ąę' } });
    importFiles(jpegFile('pierwsza.jpg', 'first-photo-bytes'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 1'));
    fireEvent.click(screen.getByTestId('scan-look-bw'));
    fireEvent.click(screen.getByTestId('scan-rotate-right-btn'));
    fireEvent.click(screen.getByTestId('scan-keep-page-btn'));
    importFiles(jpegFile('druga.jpg', 'second-photo-bytes'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 2'));
    fireEvent.click(screen.getByTestId('scan-keep-page-btn'));
    await flush();

    // Verify photos are stored as binary bytes in IndexedDB, never in localStorage.
    expect(localStorage.length).toBe(0);
    await waitFor(() => {
      const stored = readAllDraftValues(idbControl) as Array<{
        pages: Array<{ source: { kind: string; mime: string; bytes: Uint8Array } }>;
      }>;
      expect(stored).toHaveLength(1);
      expect(stored[0]!.pages).toHaveLength(2);
    });
    const stored = readAllDraftValues(idbControl) as Array<{
      pages: Array<{ source: { kind: string; mime: string; bytes: Uint8Array } }>;
    }>;
    expect(stored[0]!.pages.map((p) => p.source.kind)).toEqual(['bytes', 'bytes']);
    expect(stored[0]!.pages.map((p) => Object.prototype.toString.call(p.source.bytes))).toEqual([
      '[object Uint8Array]',
      '[object Uint8Array]',
    ]);
    expect(stored[0]!.pages.map((p) => new TextDecoder().decode(p.source.bytes))).toEqual([
      'first-photo-bytes',
      'second-photo-bytes',
    ]);

    // Simulate Android terminating the app while camera app is in front (no Discard, no Save).
    first.unmount();

    // Simulate app restart and reopening the scanner.
    useAppStore.setState({ toasts: [], scanViewOpen: false });
    openAndroidScanner('/vault-a');

    await waitFor(() => expect(pageCountText()).toBe('Strony: 2'));
    expect(screen.getByTestId('scan-title-input')).toHaveValue('Umowa żółć ąę');
    expect(toastMessages()).toContain('Przywrócono niezapisany skan');

    // Both pages keep their exact source bytes and edits.
    fireEvent.click(screen.getByTestId('scan-thumb-btn-0'));
    expect(onStagePayload()).toBe('first-photo-bytes');
    fireEvent.click(screen.getByTestId('scan-thumb-btn-1'));
    expect(onStagePayload()).toBe('second-photo-bytes');

    fireEvent.click(screen.getByTestId('scan-save-btn'));
    await waitFor(() => expect(shell.save).toHaveBeenCalled());
    const call = shell.save.mock.calls[0]![0] as { outputName?: string; jpegDataUrls: string[] };
    expect(call.outputName).toBe('Umowa żółć ąę');
    expect(call.jpegDataUrls.map((u) => atob(u.split(',')[1]!))).toEqual(['page:bw:1', 'page:color:0']);
  });

  it('restores active edit draft in edit mode and avoids page ID collisions for new imports', async () => {
    const first = openAndroidScanner('/vault-a');
    importFiles(jpegFile('1.jpg', 'one'), jpegFile('2.jpg', 'two'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 2'));
    fireEvent.click(screen.getByTestId('scan-look-gray'));
    await waitFor(() => expect(idbControl.putCount).toBeGreaterThan(0));
    await flush();

    first.unmount();
    useAppStore.setState({ toasts: [], scanViewOpen: false });
    openAndroidScanner('/vault-a');

    await waitFor(() => expect(pageCountText()).toBe('Strony: 2'));
    expect(screen.getByTestId('scan-photo')).toBeInTheDocument();
    expect(onStagePayload()).toBe('two');

    importFiles(jpegFile('3.jpg', 'three'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 3'));
    expect(screen.getAllByTestId(/^scan-thumb-\d+$/)).toHaveLength(2);
    expect(onStagePayload()).toBe('three');
  });

  it('clears the persisted draft after a successful save', async () => {
    const first = openAndroidScanner('/vault-a');
    importFiles(jpegFile('1.jpg', 'saved-photo'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 1'));
    await waitFor(() => expect(idbControl.putCount).toBeGreaterThan(0));

    fireEvent.click(screen.getByTestId('scan-save-btn'));
    await waitFor(() => expect(useAppStore.getState().scanViewOpen).toBe(false));
    await waitFor(() => expect(readAllDraftValues(idbControl)).toHaveLength(0));
    first.unmount();

    useAppStore.setState({ toasts: [] });
    openAndroidScanner('/vault-a');
    await flush();
    expect(pageCountText()).toBe('Strony: 0');
  });

  it('clears the persisted draft when explicitly discarded', async () => {
    const first = openAndroidScanner('/vault-a');
    importFiles(jpegFile('1.jpg', 'discard-me'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 1'));
    await waitFor(() => expect(idbControl.putCount).toBeGreaterThan(0));

    fireEvent.click(screen.getByTestId('scan-close-btn'));
    fireEvent.click(screen.getByText('Odrzuć'));
    await waitFor(() => expect(useAppStore.getState().scanViewOpen).toBe(false));
    await waitFor(() => expect(readAllDraftValues(idbControl)).toHaveLength(0));
    first.unmount();

    useAppStore.setState({ toasts: [] });
    openAndroidScanner('/vault-a');
    await flush();
    expect(pageCountText()).toBe('Strony: 0');
  });

  it('clears the persisted draft when the last page is deleted', async () => {
    const first = openAndroidScanner('/vault-a');
    importFiles(jpegFile('1.jpg', 'only-page'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 1'));
    fireEvent.click(screen.getByTestId('scan-keep-page-btn'));
    await waitFor(() => expect(idbControl.putCount).toBeGreaterThan(0));

    fireEvent.click(screen.getByTestId('scan-thumb-delete-0'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 0'));
    await waitFor(() => expect(readAllDraftValues(idbControl)).toHaveLength(0));
    first.unmount();
  });

  it('does not let a late async restore overwrite a scan started before load finishes', async () => {
    const first = openAndroidScanner('/vault-a');
    importFiles(jpegFile('old.jpg', 'old-bytes'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 1'));
    await waitFor(() => expect(idbControl.putCount).toBeGreaterThan(0));
    first.unmount();

    idbControl.getGate = makeGate();
    useAppStore.setState({ toasts: [], scanViewOpen: false });
    openAndroidScanner('/vault-a');

    // User immediately starts a fresh scan before IndexedDB read completes.
    importFiles(jpegFile('new.jpg', 'new-bytes'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 1'));
    expect(onStagePayload()).toBe('new-bytes');

    // Now the old draft read finally resolves.
    const gate = idbControl.getGate;
    idbControl.getGate = null;
    gate.release();
    await flush();

    expect(pageCountText()).toBe('Strony: 1');
    expect(onStagePayload()).toBe('new-bytes');
    expect(toastMessages()).not.toContain('Przywrócono niezapisany skan');
  });

  it('isolates drafts per vault and does not leak behind app lock or for encrypted target notes', async () => {
    const first = openAndroidScanner('/vault-a');
    importFiles(jpegFile('a.jpg', 'vault-a-secret'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 1'));
    await waitFor(() => expect(idbControl.putCount).toBeGreaterThan(0));
    first.unmount();

    // Another vault does not see vault A's draft.
    useAppStore.setState({ toasts: [], scanViewOpen: false });
    const other = openAndroidScanner('/vault-b');
    await flush();
    expect(pageCountText()).toBe('Strony: 0');
    other.unmount();

    // Locked app does not restore vault A's draft.
    useAppStore.setState({
      toasts: [],
      scanViewOpen: false,
      vaultPath: '/vault-a',
      lockStatus: { ...useAppStore.getState().lockStatus, locked: true },
    });
    useAppStore.getState().openScanView();
    const locked = render(<ScanView />);
    await flush();
    expect(pageCountText()).toBe('Strony: 0');
    locked.unmount();

    // Encrypted target note never writes draft bytes to IndexedDB.
    idbControl.putCount = 0;
    const encrypted = openAndroidScanner('/vault-c', 'Tajne/Sekret.mdenc');
    importFiles(jpegFile('secret.jpg', 'classified'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 1'));
    fireEvent.click(screen.getByTestId('scan-insert-checkbox'));
    await flush();
    expect(idbControl.putCount).toBe(0);
    encrypted.unmount();
  });

  it('surfaces an honest error when saving the draft fails', async () => {
    idbControl.failPut = new DOMException('Quota exceeded', 'QuotaExceededError');
    openAndroidScanner('/vault-a');
    importFiles(jpegFile('1.jpg', 'big-photo'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 1'));
    await waitFor(() =>
      expect(toastMessages().some((m) => m.startsWith('Nie udało się zachować szkicu skanu:'))).toBe(true),
    );
  });

  it('surfaces an honest error when loading the draft fails and leaves stored data untouched', async () => {
    const first = openAndroidScanner('/vault-a');
    importFiles(jpegFile('1.jpg', 'precious-photo'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 1'));
    await waitFor(() => expect(idbControl.putCount).toBeGreaterThan(0));
    first.unmount();

    idbControl.failGet = new Error('IndexedDB unavailable');
    useAppStore.setState({ toasts: [], scanViewOpen: false });
    openAndroidScanner('/vault-a');
    await waitFor(() =>
      expect(toastMessages().some((m) => m.startsWith('Nie udało się wczytać zapisanego szkicu skanu:'))).toBe(true),
    );
    expect(readAllDraftValues(idbControl)).toHaveLength(1);
  });

  it('reports corrupt stored bytes honestly and clears the damaged draft', async () => {
    // Seed a corrupt draft directly in the database used by scanDraft.ts.
    const dbMap = new Map<string, Map<string, unknown>>();
    const storeMap = new Map<string, unknown>();
    storeMap.set('draft:/vault-a', { version: 1, title: 'bad', mode: 'edit', pages: 'not-an-array' });
    dbMap.set('drafts', storeMap);
    idbControl.dbs.set('brulion-scan-drafts', dbMap);

    openAndroidScanner('/vault-a');
    await waitFor(() =>
      expect(toastMessages()).toContain('Zapisany szkic skanu jest uszkodzony i nie udało się go przywrócić'),
    );
    expect(pageCountText()).toBe('Strony: 0');
    await waitFor(() => expect(storeMap.size).toBe(0));
  });

  it('lets a restored edit-mode draft switch back to import or discard without racing on reopen', async () => {
    const first = openAndroidScanner('/vault-a');
    importFiles(jpegFile('edit-stage.jpg', 'stage-bytes'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 1'));
    await waitFor(() => expect(idbControl.putCount).toBeGreaterThan(0));
    first.unmount();

    useAppStore.setState({ toasts: [], scanViewOpen: false });
    const restored = openAndroidScanner('/vault-a');
    await waitFor(() => expect(screen.getByTestId('scan-photo')).toBeInTheDocument());

    // From restored edit mode, Add page switches cleanly to capture mode with the import button.
    fireEvent.click(screen.getByTestId('scan-add-page-btn'));
    expect(screen.getByTestId('scan-import-btn')).toBeInTheDocument();

    // Discarding waits for IndexedDB deletion to commit before closing, so reopening is immediately empty.
    fireEvent.click(screen.getByTestId('scan-close-btn'));
    fireEvent.click(screen.getByText('Odrzuć'));
    await waitFor(() => expect(useAppStore.getState().scanViewOpen).toBe(false));
    expect(readAllDraftValues(idbControl)).toHaveLength(0);
    restored.unmount();

    useAppStore.setState({ toasts: [] });
    openAndroidScanner('/vault-a');
    await flush();
    expect(pageCountText()).toBe('Strony: 0');
    expect(screen.getByTestId('scan-import-btn')).toBeInTheDocument();
  });

  it('logs diagnostic warnings instead of swallowing errors on invalid base64 or failing tx.abort', async () => {
    const res = await saveScanDraft('/vault-diag', {
      title: 'Test',
      mode: 'edit',
      work: {
        pages: [],
        draft: {
          id: 'scan-page-1',
          sourceUrl: 'data:image/jpeg;base64,!!!not-valid-base64!!!',
          previewUrl: 'data:image/jpeg;base64,!!!not-valid-base64!!!',
          quad: FULL_FRAME_QUAD,
          look: 'color',
          rotation: 0,
          brightness: 0,
          contrast: 0,
          search: null,
        },
        currentId: null,
      },
    });
    expect(res).toEqual({ ok: true });
    expect(shell.diagLog).toHaveBeenCalledWith(
      'app',
      'warning',
      expect.stringContaining('scan draft base64 decode failed'),
    );

    shell.diagLog.mockClear();
    const throwingDb = {
      name: 'brulion-scan-drafts',
      objectStoreNames: { contains: () => true },
      createObjectStore: () => ({}) as IDBObjectStore,
      onversionchange: null,
      onclose: null,
      close: () => {},
      transaction: () =>
        ({
          error: null,
          oncomplete: null,
          onerror: null,
          onabort: null,
          abort: () => {
            throw new Error('transaction already finished');
          },
          objectStore: () => ({
            put: () => {
              throw new Error('put threw synchronously');
            },
            delete: () => {
              throw new Error('delete threw synchronously');
            },
          }),
        }) as unknown as IDBTransaction,
    } as unknown as IDBDatabase;
    setIndexedDb({
      open: () => {
        const req = {
          result: throwingDb,
          error: null,
          onsuccess: null as (() => void) | null,
          onerror: null,
          onupgradeneeded: null,
          onblocked: null,
        };
        queueMicrotask(() => req.onsuccess?.());
        return req as unknown as IDBOpenDBRequest;
      },
    } as unknown as IDBFactory);

    const saveErr = await saveScanDraft('/vault-diag', {
      title: 'Test',
      mode: 'capture',
      work: { pages: [], draft: null, currentId: null },
    });
    expect(saveErr).toEqual({ ok: false, reason: 'error', error: 'put threw synchronously' });
    expect(shell.diagLog).toHaveBeenCalledWith(
      'app',
      'warning',
      expect.stringContaining('scan draft save transaction abort failed'),
    );

    const clearErr = await clearScanDraft('/vault-diag');
    expect(clearErr).toEqual({ ok: false, reason: 'error', error: 'delete threw synchronously' });
    expect(shell.diagLog).toHaveBeenCalledWith(
      'app',
      'warning',
      expect.stringContaining('scan draft clear transaction abort failed'),
    );
  });

  it('registers pending IndexedDB draft writes with flushActiveEdits on quit/background', async () => {
    const view = openAndroidScanner('/vault-flush');
    importFiles(jpegFile('quit-test.jpg', 'flush-bytes'));
    await waitFor(() => expect(pageCountText()).toBe('Strony: 1'));
    // Trigger an edit and immediately invoke flushActiveEdits() (as desktop quit does).
    fireEvent.click(screen.getByTestId('scan-look-bw'));
    const promises = flushActiveEdits();
    expect(promises.length).toBeGreaterThan(0);
    await Promise.all(promises);
    const stored = readAllDraftValues(idbControl) as Array<{ draft: { look: string } | null }>;
    expect(stored).toHaveLength(1);
    expect(stored[0]!.draft?.look).toBe('bw');
    view.unmount();
  });
});

describe('the corners of a page', () => {
  const quad = (tl: number[], tr: number[], br: number[], bl: number[]): ScanQuad => {
    const at = ([x, y]: number[]) => ({ x: x!, y: y! });
    return { tl: at(tl), tr: at(tr), br: at(br), bl: at(bl) };
  };

  it.each([
    ['the photo', FULL_FRAME_QUAD, true],
    ['a sheet askew', quad([0.2, 0.1], [0.9, 0.2], [0.8, 0.9], [0.1, 0.8]), true],
    ['a receipt', quad([0.45, 0.02], [0.5, 0.02], [0.5, 0.98], [0.45, 0.98]), true],
    ['the left and the right ones changed over', quad([0.9, 0.1], [0.1, 0.1], [0.1, 0.9], [0.9, 0.9]), false],
    ['two crossed', quad([0.1, 0.1], [0.9, 0.1], [0.1, 0.9], [0.9, 0.9]), false],
    ['one inside the others', quad([0.8, 0.7], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]), false],
    ['three on a line', quad([0.5, 0.5], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]), false],
    ['all in one place', quad([0.5, 0.5], [0.5, 0.5], [0.5, 0.5], [0.5, 0.5]), false],
    ['one without a number', quad([Number.NaN, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]), false],
  ])('%s: %s', (_name, corners, expected) => {
    expect(outlinesPage(corners)).toBe(expected);
  });

  it('moves a corner where it is put, and no further than a page allows', () => {
    expect(withCornerMoved(DEFAULT_QUAD, 'tl', { x: 0.3, y: 0.2 }).tl).toEqual({ x: 0.3, y: 0.2 });
    for (const [corner, to] of [
      ['tl', { x: 1, y: 0.06 }],
      ['tr', { x: 0, y: 1 }],
      ['br', { x: 0, y: 0 }],
      ['bl', { x: 1, y: 0.94 }],
    ] as const) {
      const moved = withCornerMoved(DEFAULT_QUAD, corner, to);
      expect(outlinesPage(moved), corner).toBe(true);
      expect(moved[corner], corner).not.toEqual(DEFAULT_QUAD[corner]);
      const again = withCornerMoved(moved, corner, to)[corner];
      expect(again.x).toBeCloseTo(moved[corner].x, 2);
      expect(again.y).toBeCloseTo(moved[corner].y, 2);
    }
  });
});
