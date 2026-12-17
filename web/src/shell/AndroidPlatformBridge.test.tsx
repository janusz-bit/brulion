import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AndroidPlatformBridge } from './AndroidPlatformBridge';

const eventInternals = window as unknown as {
  __TAURI_EVENT_PLUGIN_INTERNALS__?: { unregisterListener: (event: string, eventId: number) => void };
};

interface MockAndroidNativeOptions {
  pendingShare?: Record<string, unknown> | null;
}

function setupAndroidTauriInternals(options: MockAndroidNativeOptions = {}) {
  let pendingShare = options.pendingShare ?? null;
  const listeners = new Map<string, Array<(payload: unknown) => void>>();
  const callbacks = new Map<number, (event: { payload: unknown }) => void>();
  let nextId = 1;

  window.__TAURI_INTERNALS__ = {
    convertFileSrc: vi.fn((filePath: string) => `asset://localhost/${encodeURIComponent(filePath)}`),
    transformCallback: vi.fn((cb: (event: { payload: unknown }) => void) => {
      const id = nextId++;
      callbacks.set(id, cb);
      return id;
    }),
    invoke: vi.fn(async (command: string, args: Record<string, unknown> = {}) => {
      switch (command) {
        case 'plugin:brulion-android|take_share_payload': {
          const out = pendingShare ? { json: JSON.stringify(pendingShare) } : {};
          pendingShare = null;
          return out;
        }
        case 'plugin:brulion-android|take_automation_uri':
        case 'plugin:brulion-android|take_widget_inbox':
          return { actionsJson: '[]', doneKeys: [], pendingCount: 0 };
        case 'plugin:brulion-android|register_listener': {
          const event = String(args.event ?? '');
          const handlerId = Number(args.handler);
          const list = listeners.get(event) ?? [];
          list.push((payload) => callbacks.get(handlerId)?.({ payload }));
          listeners.set(event, list);
          return undefined;
        }
        case 'plugin:brulion-android|remove_listener':
        case 'plugin:event|listen':
        case 'plugin:event|unlisten':
        case 'plugin:brulion-android|set_secure_window':
        case 'plugin:brulion-android|schedule_background_check':
        case 'plugin:brulion-android|refresh_shortcuts':
        case 'plugin:brulion-android|set_agent_service':
        case 'plugin:brulion-android|publish_widget_snapshot':
          return { updated: true, tasksWidgets: 0, calendarWidgets: 0, notesWidgets: 0 };
        default:
          return undefined;
      }
    }),
  };
  eventInternals.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };

  return {
    emitShare(payload: Record<string, unknown>) {
      const msg = { json: JSON.stringify(payload) };
      for (const fn of listeners.get('share-received') ?? []) {
        fn(msg);
      }
    },
  };
}

function createSpyClient(options?: { failAppend?: boolean }) {
  const inner = createMockTransport();
  const calls: Array<{ method: string; params: unknown }> = [];
  let failAppend = options?.failAppend ?? false;
  const transport: RpcTransport = {
    kind: 'mock',
    call: async (method, params) => {
      calls.push({ method, params });
      if (method === 'page.append' && failAppend) {
        throw new RpcCallError('Disk full', 'io_error');
      }
      return inner.call(method, params);
    },
    subscribe: (listener) => inner.subscribe(listener),
  };
  return {
    client: new BrulionClient(transport),
    calls,
    setFailAppend(next: boolean) {
      failAppend = next;
    },
  };
}

describe('AndroidPlatformBridge share import & error handling', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
    useAppStore.getState().dispose();
  });

  afterEach(() => {
    cleanup();
    delete window.__TAURI_INTERNALS__;
    delete eventInternals.__TAURI_EVENT_PLUGIN_INTERNALS__;
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('imports shared image (Polish diacritics) and PDF bytes into assets/ instead of dropping them', async () => {
    const { client, calls } = createSpyClient();
    await useAppStore.getState().bootstrap(client);
    await act(async () => {
      await useAppStore.getState().updateSettings({ androidShareImmediate: false });
      useAppStore.setState({ platform: 'android' });
    });

    const pngBytes = new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10]).buffer;
    const pdfBytes = new Uint8Array([37, 80, 68, 70, 45, 49, 46, 52]).buffer;
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce({ ok: true, status: 200, arrayBuffer: async () => pngBytes })
      .mockResolvedValueOnce({ ok: true, status: 200, arrayBuffer: async () => pdfBytes });
    vi.stubGlobal('fetch', fetchMock);

    setupAndroidTauriInternals({
      pendingShare: {
        text: 'Załączniki z telefonu',
        files: [
          {
            path: '/data/user/0/io.github.januszbit.brulion/files/share-in/1700000000-1/0/zdjęcie ż.png',
            name: 'zdjęcie ż.png',
            mime: 'image/png',
            size: 8,
          },
          {
            path: '/data/user/0/io.github.januszbit.brulion/files/share-in/1700000000-1/1/raport.pdf',
            name: 'raport.pdf',
            mime: 'application/pdf',
            size: 8,
          },
        ],
      },
    });

    render(<AndroidPlatformBridge />);

    const saveBtn = await screen.findByTestId('android-share-save');
    fireEvent.click(saveBtn);

    await waitFor(() => {
      expect(screen.queryByTestId('android-share-sheet')).not.toBeInTheDocument();
    });

    expect(fetchMock).toHaveBeenCalledTimes(2);
    const saveAttachmentCalls = calls.filter((c) => c.method === 'page.saveAttachment');
    expect(saveAttachmentCalls).toHaveLength(2);
    expect(saveAttachmentCalls[0]?.params).toMatchObject({ filename: 'zdjęcie-ż.png' });
    expect(saveAttachmentCalls[1]?.params).toMatchObject({ filename: 'raport.pdf' });

    const appendCall = calls.find((c) => c.method === 'page.append');
    expect(appendCall).toBeDefined();
    const appendedText = (appendCall!.params as { text: string }).text;
    expect(appendedText).toContain('![[assets/zdjęcie-ż.png]]');
    expect(appendedText).toContain('![[assets/raport.pdf]]');
    expect(appendedText).not.toContain('- zdjęcie ż.png');
  });

  it('fails share import when fetch returns 403 instead of silently saving "- filename" with a success toast', async () => {
    const { client, calls } = createSpyClient();
    await useAppStore.getState().bootstrap(client);
    await act(async () => {
      await useAppStore.getState().updateSettings({ androidShareImmediate: false });
      useAppStore.setState({ platform: 'android' });
    });

    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue({ ok: false, status: 403, arrayBuffer: async () => new ArrayBuffer(0) }),
    );

    setupAndroidTauriInternals({
      pendingShare: {
        files: [
          {
            path: '/data/user/0/io.github.januszbit.brulion/files/share-in/1700000000-1/0/zdjęcie ż.png',
            name: 'zdjęcie ż.png',
            mime: 'image/png',
            size: 120,
          },
        ],
      },
    });

    render(<AndroidPlatformBridge />);

    const saveBtn = await screen.findByTestId('android-share-save');
    fireEvent.click(saveBtn);

    const errEl = await screen.findByTestId('android-share-error');
    expect(errEl).toHaveTextContent(/403/);
    expect(screen.getByTestId('android-share-sheet')).toBeInTheDocument();
    expect(calls.filter((c) => c.method === 'page.append')).toHaveLength(0);
    expect(calls.filter((c) => c.method === 'page.saveAttachment')).toHaveLength(0);
    expect(useAppStore.getState().toasts.some((t) => t.tone === 'success')).toBe(false);
  });

  it('keeps failed Save-immediately share open with error and skipped filenames when page.append rejects', async () => {
    const spy = createSpyClient({ failAppend: true });
    await useAppStore.getState().bootstrap(spy.client);
    await act(async () => {
      await useAppStore.getState().updateSettings({ androidShareImmediate: true });
      useAppStore.setState({ platform: 'android' });
    });

    setupAndroidTauriInternals({
      pendingShare: {
        text: 'Pilna notatka: zażółć gęślą jaźń',
        files: [
          {
            name: 'za-duży-raport.pdf',
            mime: 'application/pdf',
            size: 25 * 1024 * 1024,
            error: 'tooLarge',
          },
        ],
      },
    });

    render(<AndroidPlatformBridge />);

    const sheet = await screen.findByTestId('android-share-sheet');
    expect(sheet).toBeInTheDocument();
    const errEl = await screen.findByTestId('android-share-error');
    expect(errEl).toHaveTextContent(/Disk full/);
    expect(sheet).toHaveTextContent(/za-duży-raport\.pdf/);
    expect(screen.getByTestId('android-share-text')).toHaveValue(
      'Pilna notatka: zażółć gęślą jaźń',
    );
    expect(useAppStore.getState().toasts.some((t) => t.tone === 'success')).toBe(false);

    // Retry from the open share sheet succeeds and dismisses it.
    spy.setFailAppend(false);
    fireEvent.click(screen.getByTestId('android-share-save'));
    await waitFor(() => {
      expect(screen.queryByTestId('android-share-sheet')).not.toBeInTheDocument();
    });
  });

  it('surfaces skipped-only shares in Save immediately instead of discarding them silently', async () => {
    const { client } = createSpyClient();
    await useAppStore.getState().bootstrap(client);
    await act(async () => {
      await useAppStore.getState().updateSettings({ androidShareImmediate: true });
      useAppStore.setState({ platform: 'android' });
    });

    setupAndroidTauriInternals({
      pendingShare: {
        files: [
          {
            name: 'film-żółw.mp4',
            mime: 'video/mp4',
            size: 30 * 1024 * 1024,
            error: 'tooLarge',
          },
        ],
      },
    });

    render(<AndroidPlatformBridge />);

    const sheet = await screen.findByTestId('android-share-sheet');
    expect(sheet).toBeInTheDocument();
    expect(await screen.findByTestId('android-share-error')).toHaveTextContent(/film-żółw\.mp4/);
    expect(sheet).toHaveTextContent(/film-żółw\.mp4/);
    expect(useAppStore.getState().toasts.some((t) => t.tone === 'success')).toBe(false);
  });

  it('keeps Save-immediately share open with error when fetch returns 403', async () => {
    const { client, calls } = createSpyClient();
    await useAppStore.getState().bootstrap(client);
    await act(async () => {
      await useAppStore.getState().updateSettings({ androidShareImmediate: true });
      useAppStore.setState({ platform: 'android' });
    });

    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue({ ok: false, status: 403, arrayBuffer: async () => new ArrayBuffer(0) }),
    );

    setupAndroidTauriInternals({
      pendingShare: {
        files: [
          {
            path: '/data/user/0/io.github.januszbit.brulion/files/share-in/1700000000-1/0/zdjęcie ż.png',
            name: 'zdjęcie ż.png',
            mime: 'image/png',
            size: 120,
          },
        ],
      },
    });

    render(<AndroidPlatformBridge />);

    const sheet = await screen.findByTestId('android-share-sheet');
    expect(sheet).toBeInTheDocument();
    expect(await screen.findByTestId('android-share-error')).toHaveTextContent(/403/);
    expect(calls.filter((c) => c.method === 'page.append')).toHaveLength(0);
    expect(useAppStore.getState().toasts.some((t) => t.tone === 'success')).toBe(false);
    expect(useAppStore.getState().toasts.some((t) => t.tone === 'danger')).toBe(true);
  });

  it('warns about skipped files when Save-immediately saves valid text alongside an unsupported file', async () => {
    const { client, calls } = createSpyClient();
    await useAppStore.getState().bootstrap(client);
    await act(async () => {
      await useAppStore.getState().updateSettings({ androidShareImmediate: true });
      useAppStore.setState({ platform: 'android' });
    });

    setupAndroidTauriInternals({
      pendingShare: {
        text: 'Notatka obok pliku: gęś',
        files: [
          {
            name: 'archiwum-żółć.zip',
            mime: 'application/zip',
            size: 512,
            error: 'unsupported',
          },
        ],
      },
    });

    render(<AndroidPlatformBridge />);

    await waitFor(() => {
      expect(calls.some((c) => c.method === 'page.append')).toBe(true);
    });
    const warningToast = useAppStore.getState().toasts.find((t) => t.tone === 'warning');
    expect(warningToast?.message).toContain('archiwum-żółć.zip');
  });
});
