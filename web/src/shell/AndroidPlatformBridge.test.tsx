import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  ANDROID_PLUGIN_NAME,
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type AgentThread,
  type CalendarItem,
  type PageDetail,
  type RemoteHostStateDto,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from '@/views/AgentsView';
import { SettingsAndroidSection } from '@/views/SettingsAndroidSection';
import { REMOTE_LOST_GRACE_MS, reportRemoteHosts, resetAgentActivity } from './agentActivity';
import { AndroidPlatformBridge } from './AndroidPlatformBridge';

const eventInternals = window as unknown as {
  __TAURI_EVENT_PLUGIN_INTERNALS__?: { unregisterListener: (event: string, eventId: number) => void };
};

interface MockAndroidNativeOptions {
  pendingShare?: Record<string, unknown> | null;
  /** Answers a command before the harness's own stubs; `undefined` leaves it to them. */
  native?: (command: string, args: Record<string, unknown>) => unknown;
}

function setupAndroidTauriInternals(options: MockAndroidNativeOptions = {}) {
  let pendingShare = options.pendingShare ?? null;
  const listeners = new Map<string, Array<(payload: unknown) => void>>();
  const callbacks = new Map<number, (event: unknown) => void>();
  const scheduledBatches: Array<Array<{ id?: string; title?: string; at?: number }>> = [];
  const widgetSnapshots: Array<Record<string, unknown>> = [];
  let nextId = 1;

  window.__TAURI_INTERNALS__ = {
    convertFileSrc: vi.fn((filePath: string) => `asset://localhost/${encodeURIComponent(filePath)}`),
    transformCallback: vi.fn((cb: (event: unknown) => void) => {
      const id = nextId++;
      callbacks.set(id, cb);
      return id;
    }),
    invoke: vi.fn(async (command: string, args: Record<string, unknown> = {}) => {
      const own = options.native?.(command, args);
      if (own !== undefined) return own;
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
          // A Tauri `Channel`: its messages are numbered from 0.
          const handlerId = (args.handler as { id: number }).id;
          let index = 0;
          const list = listeners.get(event) ?? [];
          list.push((message) => callbacks.get(handlerId)?.({ index: index++, message }));
          listeners.set(event, list);
          return undefined;
        }
        case `plugin:${ANDROID_PLUGIN_NAME}|schedule_reminders`: {
          const items = Array.isArray(args.items)
            ? (args.items as Array<{ id?: string; title?: string; at?: number }>)
            : [];
          scheduledBatches.push(items);
          return { scheduled: items.length, exact: true };
        }
        case `plugin:${ANDROID_PLUGIN_NAME}|publish_widget_snapshot`: {
          const raw = typeof args.json === 'string' ? args.json : '{}';
          widgetSnapshots.push(JSON.parse(raw) as Record<string, unknown>);
          return { updated: true, tasksWidgets: 1, calendarWidgets: 1, notesWidgets: 1 };
        }
        case 'plugin:brulion-android|remove_listener':
        case 'plugin:event|listen':
        case 'plugin:event|unlisten':
        case 'plugin:brulion-android|set_secure_window':
        case 'plugin:brulion-android|schedule_background_check':
        case 'plugin:brulion-android|refresh_shortcuts':
        case 'plugin:brulion-android|set_agent_service':
          return { updated: true, tasksWidgets: 0, calendarWidgets: 0, notesWidgets: 0 };
        default:
          return undefined;
      }
    }),
  };
  eventInternals.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };

  return {
    scheduledBatches,
    widgetSnapshots,
    emitShare(payload: Record<string, unknown>) {
      const msg = { json: JSON.stringify(payload) };
      for (const fn of listeners.get('share-received') ?? []) {
        fn(msg);
      }
    },
    listensFor(event: string) {
      return listeners.has(event);
    },
    emit(event: string) {
      for (const fn of listeners.get(event) ?? []) fn({});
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

const ENCRYPTED_TODAY = 'journals/2026-12-07.mdenc';

/** The mock notebook whose page of today is encrypted, and locked until `open` is set. */
function createEncryptedTodayClient() {
  const inner = createMockTransport({ language: 'en' });
  const calls: Array<{ method: string; params: unknown }> = [];
  const server = { open: false, calls };
  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });
      const isToday = (params as { pageId?: string }).pageId === ENCRYPTED_TODAY;
      if (method === 'encryption.status' && isToday) {
        return { isEncryptedNote: true, isUnlocked: server.open } as unknown as RpcResult<M>;
      }
      if (method === 'page.saveAttachment' && isToday) {
        throw new RpcCallError('Only a Markdown page takes an attachment', 'invalid_params');
      }
      const { forPageId, ...file } = params as RpcParams<'page.saveAttachment'>;
      if (method === 'page.saveAttachment' && forPageId === ENCRYPTED_TODAY) {
        if (!server.open) throw new RpcCallError('locked', 'note_locked');
        return inner.call(method, file as RpcParams<M>);
      }
      if (method === 'page.append' && isToday) {
        if (!server.open) throw new RpcCallError('locked', 'note_locked');
        const undo = { pageId: ENCRYPTED_TODAY } as unknown;
        return { page: { id: ENCRYPTED_TODAY }, undo } as unknown as RpcResult<M>;
      }
      if (method === 'journal.dayPage') {
        return { pageId: ENCRYPTED_TODAY } as unknown as RpcResult<M>;
      }
      if (method === 'widgets.applyInbox') {
        const { actionsJson } = params as RpcParams<'widgets.applyInbox'>;
        const ids = (JSON.parse(actionsJson ?? '[]') as Array<{ id: string }>).map((a) => a.id);
        return {
          applied: server.open ? ids.length : 0,
          appliedIds: server.open ? ids : [],
          doneToggled: 0,
          failed: server.open ? 0 : ids.length,
          failedIds: server.open ? [] : ids,
          message: '',
          modifiedPaths: [],
        } as unknown as RpcResult<M>;
      }
      const answer = await inner.call(method, params);
      if (method !== 'journal.list') return answer;
      const list = answer as RpcResult<'journal.list'>;
      const days = list.days.map((day) =>
        day.isToday ? { ...day, pageId: ENCRYPTED_TODAY, blocks: [], encrypted: true } : day,
      );
      return { ...list, days } as RpcResult<M>;
    },
    subscribe: (listener) => inner.subscribe(listener),
  };
  return Object.assign(server, { client: new BrulionClient(transport) });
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

  it('a picture goes into an encrypted today that is open, and copies nothing for a locked one', async () => {
    const server = createEncryptedTodayClient();
    await useAppStore.getState().bootstrap(server.client);
    await act(async () => {
      await useAppStore.getState().updateSettings({ androidShareImmediate: false });
      useAppStore.setState({ platform: 'android' });
    });
    const bytes = new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10]).buffer;
    vi.stubGlobal('fetch', async () => ({ ok: true, status: 200, arrayBuffer: async () => bytes }));
    const path = '/data/user/0/io.github.januszbit.brulion/files/share-in/1700000000-1/0/żaba.png';
    setupAndroidTauriInternals({
      pendingShare: {
        text: 'Żaba w stawie',
        files: [{ path, name: 'żaba.png', mime: 'image/png', size: 8 }],
      },
    });
    render(<AndroidPlatformBridge />);

    fireEvent.click(await screen.findByTestId('android-share-save'));
    const error = await screen.findByTestId('android-share-error');
    const asked = () => server.calls.map((call) => call.method);
    expect(asked()).not.toContain('page.saveAttachment');
    expect(error).toHaveTextContent(/The page “.+” is encrypted and locked\. Unlock it, then try again\./);

    server.open = true;
    fireEvent.click(screen.getByTestId('android-share-save'));
    await waitFor(() =>
      expect(screen.queryByTestId('android-share-sheet')).not.toBeInTheDocument(),
    );
    expect(server.calls.find((call) => call.method === 'page.saveAttachment')?.params).toMatchObject({
      forPageId: ENCRYPTED_TODAY,
    });
    const append = server.calls.find((call) => call.method === 'page.append');
    expect(append?.params).toMatchObject({ pageId: ENCRYPTED_TODAY });
    expect((append!.params as { text: string }).text).toContain('![[assets/żaba.png]]');
  });

  it.each([
    ['today', ENCRYPTED_TODAY, 'activePage'],
    ['a day before', 'journals/2026-12-06.mdenc', 'activePage'],
    ['a day in the split pane', 'journals/2026-12-06.mdenc', 'splitPage'],
  ])('what the widgets took down on %s is saved once its page is unlocked', async (_, pageId, pane) => {
    const server = createEncryptedTodayClient();
    await useAppStore.getState().bootstrap(server.client);
    act(() => useAppStore.setState({ platform: 'android' }));
    const removed: unknown[] = [];
    let queued = [{ id: 'w-1', text: 'Kupić żółty ser' }];
    setupAndroidTauriInternals({
      native: (command, args) => {
        if (command.endsWith('|take_widget_inbox')) {
          const actionsJson = JSON.stringify(queued);
          return { actionsJson, doneItems: [], pendingCount: queued.length };
        }
        if (command.endsWith('|ack_widget_inbox')) {
          removed.push(...(args.ids as string[]));
          queued = [];
          return { removed: 1 };
        }
        return undefined;
      },
    });
    render(<AndroidPlatformBridge />);
    const passes = () => server.calls.filter((call) => call.method === 'widgets.applyInbox').length;
    await waitFor(() => expect(passes()).toBeGreaterThan(0));
    await act(async () => {});
    expect(removed).toEqual([]);

    const page = (await server.client.call('page.read', { pageId: 'page-nocny2' })) as PageDetail;
    const show = (unlocked: boolean) =>
      act(async () =>
        useAppStore.setState({ [pane]: { ...page, id: pageId, encrypted: true, unlocked } }),
      );
    const before = passes();
    await show(false);
    expect(passes()).toBe(before);
    server.open = true;
    await show(true);
    await waitFor(() => expect(removed).toEqual(['w-1']));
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

function createAndroidMockClient() {
  const base = createMockTransport({ language: 'pl' });
  const future = new Date(Date.now() + 90 * 60_000);
  future.setSeconds(0, 0);
  const pad = (n: number) => String(n).padStart(2, '0');
  const futureDate = `${future.getFullYear()}-${pad(future.getMonth() + 1)}-${pad(future.getDate())}`;
  const futureTime = `${pad(future.getHours())}:${pad(future.getMinutes())}`;

  let backendIsDocs = false;
  const transport: RpcTransport = {
    kind: 'tauri',
    call: async <M extends RpcMethodName>(method: M, params: RpcParams<M>) => {
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return {
          ...(res as RpcResult<'app.bootstrap'>),
          platform: 'android',
        } as RpcResult<M>;
      }
      if (method === 'vault.openDocs') {
        backendIsDocs = (res as RpcResult<'vault.openDocs'>).isDocsVault;
      } else if (method === 'vault.open' || method === 'vault.create') {
        backendIsDocs = false;
      }
      if (method === 'calendar.range') {
        const existing = res as RpcResult<'calendar.range'>;
        if (backendIsDocs) {
          return { ...existing, items: [] } as RpcResult<M>;
        }
        const reminderItem: CalendarItem = {
          id: 'rem-user-zolc',
          title: 'Alarm żółć ąćęłńóśźż',
          date: futureDate,
          time: futureTime,
          kind: 'reminder',
          done: false,
          hasReminder: true,
          isAlarm: true,
          pageId: 'journals/today.md',
          line: 3,
        };
        return {
          ...existing,
          items: [...existing.items, reminderItem],
        } as RpcResult<M>;
      }
      return res;
    },
    subscribe: (listener) => base.subscribe(listener),
    dispose: () => base.dispose?.(),
  };

  return new BrulionClient(transport);
}

async function flushMicrotasks(rounds = 5) {
  for (let i = 0; i < rounds; i++) {
    await Promise.resolve();
  }
}

describe('AndroidPlatformBridge Docs vault isolation and debounced widget refresh', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    vi.useFakeTimers();
    localStorage.clear();
    useAppStore.getState().dispose();
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    Reflect.deleteProperty(document, 'visibilityState');
    delete window.__TAURI_INTERNALS__;
    delete eventInternals.__TAURI_EVENT_PLUGIN_INTERNALS__;
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('never overwrites alarms or widgets with Docs data during openDocsVault and resumes sync on return', async () => {
    const natives = setupAndroidTauriInternals();
    const client = createAndroidMockClient();

    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    render(<AndroidPlatformBridge />);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(600);
      await flushMicrotasks();
    });

    // Startup sync scheduled user's real reminder and published real vault snapshot.
    expect(natives.scheduledBatches.length).toBeGreaterThanOrEqual(1);
    const initialBatch = natives.scheduledBatches[natives.scheduledBatches.length - 1]!;
    expect(initialBatch.some((r) => r.title?.includes('Alarm żółć'))).toBe(true);
    expect(natives.widgetSnapshots.length).toBeGreaterThanOrEqual(1);
    const userVaultRoot = (natives.widgetSnapshots[0]?.vault as { root?: string } | undefined)?.root;
    expect(userVaultRoot).toBeTruthy();
    expect(userVaultRoot).not.toContain('brulion-docs');

    natives.scheduledBatches.length = 0;
    natives.widgetSnapshots.length = 0;

    // Open Docs vault — must emit ZERO schedule_reminders and ZERO publish_widget_snapshot calls.
    await act(async () => {
      await useAppStore.getState().openDocsVault();
      await vi.advanceTimersByTimeAsync(1_500);
      await flushMicrotasks();
    });
    expect(useAppStore.getState().isDocsVault).toBe(true);
    expect(natives.scheduledBatches).toHaveLength(0);
    expect(natives.widgetSnapshots).toHaveLength(0);

    // Refreshing, editing, or toggling reminder settings while viewing Docs must still emit ZERO calls.
    await act(async () => {
      await useAppStore.getState().refreshCoreData();
      await useAppStore.getState().updateSettings({ alarmRingMinutes: 10 });
      Object.defineProperty(document, 'visibilityState', { configurable: true, value: 'hidden' });
      document.dispatchEvent(new Event('visibilitychange'));
      await vi.advanceTimersByTimeAsync(1_500);
      await flushMicrotasks();
    });
    expect(natives.scheduledBatches).toHaveLength(0);
    expect(natives.widgetSnapshots).toHaveLength(0);

    // Switching back from Docs to the user's real vault resumes normal alarm & widget sync.
    await act(async () => {
      await useAppStore.getState().toggleDocsVault();
      await vi.advanceTimersByTimeAsync(1_000);
      await flushMicrotasks();
    });
    expect(useAppStore.getState().isDocsVault).toBe(false);
    expect(natives.scheduledBatches.length).toBeGreaterThanOrEqual(1);
    const resumedBatch = natives.scheduledBatches[natives.scheduledBatches.length - 1]!;
    expect(resumedBatch.some((r) => r.title?.includes('Alarm żółć'))).toBe(true);
    expect(natives.widgetSnapshots.length).toBeGreaterThanOrEqual(1);
    const resumedVaultRoot = (
      natives.widgetSnapshots[natives.widgetSnapshots.length - 1]?.vault as
        | { root?: string }
        | undefined
    )?.root;
    expect(resumedVaultRoot).toBe(userVaultRoot);
  });

  it('sends the in-app language with the launcher labels so native notifications and alarms follow it', async () => {
    const shortcuts: Array<Record<string, unknown>> = [];
    setupAndroidTauriInternals({
      native: (command, args) => {
        if (command !== `plugin:${ANDROID_PLUGIN_NAME}|refresh_shortcuts`) return undefined;
        shortcuts.push(args);
        return { count: 4 };
      },
    });
    const client = createAndroidMockClient();

    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    render(<AndroidPlatformBridge />);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(600);
      await flushMicrotasks();
    });

    // The deferred start sends the notebook's language (Polish here) with Polish labels.
    expect(shortcuts.length).toBeGreaterThanOrEqual(1);
    expect(shortcuts[shortcuts.length - 1]).toMatchObject({ language: 'pl', noteLabel: 'Szybka notatka' });

    // Each change of the in-app language reaches Kotlin (AppLanguage.kt) again.
    for (const language of ['de', 'en', 'pl'] as const) {
      shortcuts.length = 0;
      await act(async () => {
        await useAppStore.getState().updateSettings({ language });
        await vi.advanceTimersByTimeAsync(600);
        await flushMicrotasks();
      });
      expect(shortcuts.length).toBeGreaterThanOrEqual(1);
      expect(shortcuts[shortcuts.length - 1]?.language).toBe(language);
    }
  });

  it('an app that starts locked hides itself and empties the widgets, and takes a share after the unlock', async () => {
    const taken: string[] = [];
    const natives = setupAndroidTauriInternals({
      pendingShare: { text: 'Udostępnione zza blokady: źdźbło', files: [] },
      native: (command) => {
        taken.push(command);
        return undefined;
      },
    });
    const client = createAndroidMockClient();
    await client.call('lock.configure', { currentPassphrase: 'brulion', newPassphrase: '4829' });
    await client.call('lock.lock', {});
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    const locked = render(<AndroidPlatformBridge />);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(600);
      await flushMicrotasks();
    });

    expect(useAppStore.getState().ready).toBe(false);
    expect(taken).toContain('plugin:brulion-android|set_secure_window');
    expect(natives.widgetSnapshots.at(-1)?.locked).toBe(true);
    expect(natives.widgetSnapshots.at(-1)?.tasks).toEqual([]);
    // This component goes with the lock screen: what it took would go with it.
    expect(taken).not.toContain('plugin:brulion-android|take_share_payload');
    locked.unmount();

    await act(async () => {
      await useAppStore.getState().unlockVault('4829');
      await vi.advanceTimersByTimeAsync(600);
      await flushMicrotasks();
    });
    expect(useAppStore.getState().ready).toBe(true);
    render(<AndroidPlatformBridge />);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(600);
      await flushMicrotasks();
    });
    expect(screen.getByTestId('android-share-sheet')).toHaveTextContent('źdźbło');
  });

  it('coalesces rapid in-app task, page, and setting edits into one debounced publish_widget_snapshot with Polish diacritics', async () => {
    const natives = setupAndroidTauriInternals();
    const client = createAndroidMockClient();

    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    render(<AndroidPlatformBridge />);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(600);
      await flushMicrotasks();
    });
    natives.widgetSnapshots.length = 0;

    // Rapid edits across tasks, pages, and widget-relevant settings in quick succession.
    const today = useAppStore.getState().journalDays.find((d) => d.isToday)!;
    const firstPage = useAppStore.getState().tree?.folders.flatMap((f) => f.pages)[0];
    await act(async () => {
      await useAppStore.getState().addTask('Zadanie z listy', 'today');
      await useAppStore.getState().runEditorCommand(today.pageId, {
        type: 'appendBlock',
        text: 'Zadanie żółć',
        indent: 0,
        isTask: true,
      });
      if (firstPage) {
        await useAppStore.getState().renamePage(firstPage.id, 'Notatka gęśla jaźń');
      }
      const created = await useAppStore.getState().createPage('Strona ąćęłńóśźż');
      if (created) {
        await useAppStore
          .getState()
          .savePageContent(created.id, '- [ ] Kolejne zadanie ąćęłńóśźż', 'Strona ąćęłńóśźż');
      }
      await useAppStore.getState().updateSettings({ language: 'en' });
      await vi.advanceTimersByTimeAsync(100);
      await flushMicrotasks();
    });

    // Debounce should not have fired yet within 100ms.
    expect(natives.widgetSnapshots).toHaveLength(0);

    // Advance past debounce window — all rapid edits coalesce into a single snapshot publish.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1_200);
      await flushMicrotasks();
    });

    expect(natives.widgetSnapshots).toHaveLength(1);
    const snap = natives.widgetSnapshots[0]!;
    expect(snap.locale).toBe('en');
    const tasks = snap.tasks as Array<{ text?: string; page?: string }>;
    const recent = (snap.notes as { recent?: Array<{ title?: string }> }).recent ?? [];
    expect(tasks.some((t) => t.text?.includes('Zadanie żółć'))).toBe(true);
    expect(
      tasks.some(
        (t) => t.text?.includes('Kolejne zadanie ąćęłńóśźż') && t.page === 'Strona ąćęłńóśźż',
      ),
    ).toBe(true);
    expect(recent.some((p) => p.title === 'Notatka gęśla jaźń')).toBe(true);

    // Locked vault must not publish unlocked edits when widgetRevision bumps.
    natives.widgetSnapshots.length = 0;
    await act(async () => {
      await useAppStore.getState().configureAppLock({ newPassphrase: 'sekret' });
      await useAppStore.getState().lockVault();
      await vi.advanceTimersByTimeAsync(600);
      await flushMicrotasks();
    });
    expect(natives.widgetSnapshots.length).toBeGreaterThanOrEqual(1);
    expect(natives.widgetSnapshots[natives.widgetSnapshots.length - 1]?.locked).toBe(true);
    natives.widgetSnapshots.length = 0;

    await act(async () => {
      useAppStore.setState((s) => ({ widgetRevision: s.widgetRevision + 1 }));
      Object.defineProperty(document, 'visibilityState', { configurable: true, value: 'hidden' });
      document.dispatchEvent(new Event('visibilitychange'));
      await vi.advanceTimersByTimeAsync(1_000);
      await flushMicrotasks();
    });
    expect(natives.widgetSnapshots).toHaveLength(0);
  });

  it('flushes pending dirty widget snapshot immediately on visibilitychange hidden and pagehide', async () => {
    const natives = setupAndroidTauriInternals();
    const client = createAndroidMockClient();

    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    render(<AndroidPlatformBridge />);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(600);
      await flushMicrotasks();
    });
    natives.widgetSnapshots.length = 0;

    // In-app editor command mutation marks widget snapshot dirty without immediate publish.
    const today = useAppStore.getState().journalDays.find((d) => d.isToday)!;
    await act(async () => {
      await useAppStore.getState().runEditorCommand(today.pageId, {
        type: 'appendBlock',
        text: 'Pilne zadanie zażółć',
        indent: 0,
        isTask: true,
      });
      await flushMicrotasks();
    });
    expect(natives.widgetSnapshots).toHaveLength(0);

    // Backgrounding via visibilitychange hidden flushes immediately.
    await act(async () => {
      Object.defineProperty(document, 'visibilityState', { configurable: true, value: 'hidden' });
      document.dispatchEvent(new Event('visibilitychange'));
      await flushMicrotasks();
    });
    expect(natives.widgetSnapshots).toHaveLength(1);
    const flushedTasks = natives.widgetSnapshots[0]!.tasks as Array<{ text?: string }>;
    expect(flushedTasks.some((t) => t.text?.includes('Pilne zadanie zażółć'))).toBe(true);

    // Advancing past debounce window must NOT emit a duplicate snapshot.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1_200);
      await flushMicrotasks();
    });
    expect(natives.widgetSnapshots).toHaveLength(1);

    // Second edit flushed immediately via pagehide.
    await act(async () => {
      await useAppStore.getState().runEditorCommand(today.pageId, {
        type: 'appendBlock',
        text: 'Zadanie źródło',
        indent: 0,
        isTask: true,
      });
      await flushMicrotasks();
    });
    expect(natives.widgetSnapshots).toHaveLength(1);

    await act(async () => {
      window.dispatchEvent(new Event('pagehide'));
      await flushMicrotasks();
    });
    expect(natives.widgetSnapshots).toHaveLength(2);
    const secondTasks = natives.widgetSnapshots[1]!.tasks as Array<{ text?: string }>;
    expect(secondTasks.some((t) => t.text?.includes('Zadanie źródło'))).toBe(true);
  });
});

describe('AgentService: the agents at work and the notification\'s Stop', () => {
  interface ServiceCall {
    active: boolean;
    count?: number;
    title?: string;
    body?: string;
    stop?: string;
  }

  let chats: Array<{ path: string; name: string; state: string }>;
  let hostOnline: boolean;
  let stopFails: boolean;
  let serviceRefused: boolean;
  let linkedSession: Record<string, unknown> | undefined;
  let service: ServiceCall[];
  let calls: Array<{ command: string; args: Record<string, unknown> }>;

  function host(over: Partial<RemoteHostStateDto> = {}): RemoteHostStateDto {
    return {
      deviceId: 'dev_pi',
      name: 'Malina żółta',
      host: 'pi.local',
      url: 'http://pi.local:8790',
      online: hostOnline,
      appAvailable: true,
      features: [],
      revision: 1,
      chats: hostOnline
        ? chats.map((chat) => ({
            partner: 'acp:claude',
            partnerName: 'Claude',
            status: '',
            question: '',
            failure: '',
            project: '',
            worktree: '',
            branch: '',
            messages: 1,
            waiting: 0,
            held: false,
            ended: '',
            changed: 0,
            ...chat,
          }))
        : [],
      agents: [],
      projects: [],
      ...over,
    };
  }

  const native = (command: string, args: Record<string, unknown>): unknown => {
    calls.push({ command, args });
    switch (command) {
      case 'acp_remote_overview':
        return { devices: [host()] };
      case 'acp_remote_thread_stop':
        if (stopFails) throw new Error('Connection refused');
        chats = chats.map((chat) => (chat.path === args.path ? { ...chat, state: 'idle' } : chat));
        return { ok: true, path: args.path };
      case 'acp_devices_manage':
        return { ok: true, action: 'status', tailscale: {}, devices: [], notebookOffers: [] };
      case `plugin:${ANDROID_PLUGIN_NAME}|widget_status`:
        return { tasksCount: 0, calendarCount: 0, notesCount: 0, pendingInbox: 0 };
      case 'acp_thread_session':
        return linkedSession;
      case 'acp_session_cancel':
        return { ok: true };
      case `plugin:${ANDROID_PLUGIN_NAME}|set_agent_service`:
        if (serviceRefused) throw new Error('ForegroundServiceStartNotAllowedException');
        service.push(args as unknown as ServiceCall);
        return { running: args.active };
      default:
        return undefined;
    }
  };

  function localThread(over: Partial<AgentThread>): AgentThread {
    return {
      id: 'watek-1',
      title: 'Streść notatki ąę',
      project: '',
      model: 'Anthropic',
      mode: 'notes',
      state: 'idle',
      updatedAgo: '',
      updatedAtMs: 0,
      changedFilesCount: 0,
      messages: [],
      ...over,
    };
  }

  const last = () => service.at(-1);
  const commandsNamed = (name: string) => calls.filter((c) => c.command === name);

  async function start(view?: ReactNode) {
    const harness = setupAndroidTauriInternals({ native });
    const { client } = createSpyClient();
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ platform: 'android', agentThreads: [], activeAiStream: null });
    const rendered = render(
      <>
        <AndroidPlatformBridge />
        {view}
      </>,
    );
    return { harness, rendered };
  }

  async function tapStop(harness: { listensFor(e: string): boolean; emit(e: string): void }) {
    await waitFor(() => expect(harness.listensFor('agent-stop-requested')).toBe(true));
    await act(async () => harness.emit('agent-stop-requested'));
  }

  beforeEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
    useAppStore.getState().dispose();
    resetAgentActivity();
    chats = [{ path: 'AI/Analiza.md', name: 'Analiza żółć', state: 'running' }];
    hostOnline = true;
    stopFails = false;
    serviceRefused = false;
    linkedSession = undefined;
    service = [];
    calls = [];
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    delete window.__TAURI_INTERNALS__;
    delete eventInternals.__TAURI_EVENT_PLUGIN_INTERNALS__;
    useAppStore.getState().dispose();
    resetAgentActivity();
    vi.restoreAllMocks();
  });

  it('runs for a paired device\'s running thread seen by the Agents view, and Stop ends that turn', async () => {
    const { harness } = await start(<AgentsView />);

    await waitFor(() =>
      expect(last()).toEqual({
        active: true,
        count: 1,
        title: 'Agent AI odpowiada…',
        body: 'Analiza żółć · Malina żółta',
        stop: 'Zatrzymaj',
      }),
    );

    await tapStop(harness);

    await waitFor(() =>
      expect(commandsNamed('acp_remote_thread_stop').map((c) => c.args)).toEqual([
        { deviceId: 'dev_pi', path: 'AI/Analiza.md' },
      ]),
    );
    await waitFor(() => expect(last()).toEqual({ active: false, count: 0 }));
  });

  it('counts local and remote turns together and stops all of them', async () => {
    const { harness } = await start();
    act(() => {
      useAppStore.setState({
        // An ACP agent's thread stays idle while its turn streams.
        agentThreads: [localThread({}), localThread({ id: 'watek-2', state: 'waiting' })],
        activeAiStream: {
          streamId: 'acp-stream-1',
          acpSessionId: 'sesja-1',
          threadId: 'watek-1',
          messageId: 'm1',
          status: 'streaming',
          text: '',
          thinking: '',
          toolSteps: [],
          proposedChanges: [],
          drawings: [],
          startedAtMs: 0,
        },
      });
      reportRemoteHosts([host()]);
    });

    await waitFor(() =>
      expect(last()).toEqual({
        active: true,
        count: 2,
        title: 'Agenci AI przy pracy: 2',
        body: 'Streść notatki ąę, Analiza żółć · Malina żółta',
        stop: 'Zatrzymaj wszystkie',
      }),
    );

    await tapStop(harness);

    await waitFor(() => expect(last()).toEqual({ active: false, count: 0 }));
    expect(commandsNamed('acp_session_cancel').map((c) => c.args)).toEqual([
      { sessionId: 'sesja-1' },
    ]);
    expect(commandsNamed('acp_remote_thread_stop')).toHaveLength(1);
    expect(useAppStore.getState().activeAiStream?.status).toBe('stopped');
  });

  it('cancels the linked session of a local thread that works without a stream', async () => {
    const { harness } = await start();
    linkedSession = { linked: true, sessionId: 'sesja-7', status: 'working', pendingApprovals: [] };
    act(() => useAppStore.setState({ agentThreads: [localThread({ state: 'working' })] }));
    await waitFor(() => expect(last()).toMatchObject({ active: true, count: 1 }));

    await tapStop(harness);

    await waitFor(() =>
      expect(commandsNamed('acp_session_cancel').map((c) => c.args)).toEqual([
        { sessionId: 'sesja-7' },
      ]),
    );
    await waitFor(() => expect(last()).toEqual({ active: false, count: 0 }));

    // Its next turn counts again.
    act(() => useAppStore.setState({ agentThreads: [localThread({ state: 'idle' })] }));
    act(() => useAppStore.setState({ agentThreads: [localThread({ state: 'working' })] }));
    await waitFor(() => expect(last()).toMatchObject({ active: true, count: 1 }));
  });

  it('ends the notification and says so when the device cannot be reached to stop', async () => {
    const pushToast = vi.fn();
    useAppStore.setState({ pushToast });
    const { harness } = await start();
    act(() => reportRemoteHosts([host()]));
    await waitFor(() => expect(last()).toMatchObject({ active: true }));

    stopFails = true;
    await tapStop(harness);

    await waitFor(() => expect(last()).toEqual({ active: false, count: 0 }));
    await waitFor(() =>
      expect(pushToast).toHaveBeenCalledWith(
        expect.objectContaining({
          message: 'Nie udało się zatrzymać: Analiza żółć · Malina żółta',
          tone: 'danger',
        }),
      ),
    );
  });

  it('keeps running through one failed look at the device, and ends when it stays away', async () => {
    await start();
    act(() => reportRemoteHosts([host()], 1_000));
    await waitFor(() => expect(last()).toMatchObject({ active: true, count: 1 }));
    const before = service.length;

    act(() => reportRemoteHosts([], 9_000));
    act(() => reportRemoteHosts([host({ online: false, chats: [] })], 17_000));
    expect(service).toHaveLength(before);

    act(() => reportRemoteHosts([], 1_000 + REMOTE_LOST_GRACE_MS));
    await waitFor(() => expect(last()).toEqual({ active: false, count: 0 }));
  });

  it('follows a remote run after the Agents view closed, until it ends', async () => {
    const { rendered } = await start(<AgentsView />);
    await waitFor(() => expect(last()).toMatchObject({ active: true, count: 1 }));

    vi.useFakeTimers();
    rendered.rerender(<AndroidPlatformBridge />);
    const looks = commandsNamed('acp_remote_overview').length;
    chats = chats.map((chat) => ({ ...chat, state: 'idle' }));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(8_000);
    });
    expect(commandsNamed('acp_remote_overview')).toHaveLength(looks + 1);
    expect(last()).toEqual({ active: false, count: 0 });

    await act(async () => {
      await vi.advanceTimersByTimeAsync(60_000);
    });
    expect(commandsNamed('acp_remote_overview')).toHaveLength(looks + 1);
  });

  it('tries again on screen when Android refused to start it from the background', async () => {
    serviceRefused = true;
    await start();
    act(() => reportRemoteHosts([host()]));
    await act(async () => {});
    expect(service).toEqual([]);

    serviceRefused = false;
    await act(async () => {
      document.dispatchEvent(new Event('visibilitychange'));
    });
    await waitFor(() => expect(last()).toMatchObject({ active: true, count: 1 }));
  });

  it('keeps the remote run and its Stop when the service is switched off and on in the settings', async () => {
    const granted = { allFiles: true, notifications: true, exactAlarms: true, fullScreenIntent: true };
    await start(
      <SettingsAndroidSection
        isAndroid
        permissions={granted}
        requestingPermission={null}
        onRequestPermission={vi.fn()}
      />,
    );
    act(() => reportRemoteHosts([host()]));
    await waitFor(() => expect(last()).toMatchObject({ active: true, count: 1 }));

    const toggle = screen.getByTestId('settings-android-agent-switch');
    fireEvent.click(toggle);
    await waitFor(() => expect(service.slice(-2).map((c) => c.active)).toEqual([false, false]));
    fireEvent.click(toggle);
    await waitFor(() => expect(service.slice(-2).map((c) => c.active)).toEqual([true, true]));
    expect(last()).toMatchObject({ body: 'Analiza żółć · Malina żółta', stop: 'Zatrzymaj' });
  });

  it('names no threads while the app is locked, and leaves out those it may only see', async () => {
    await start();
    act(() => reportRemoteHosts([host(), host({ deviceId: 'dev_pi~tel', canSteer: false })]));
    await waitFor(() => expect(last()).toMatchObject({ active: true, count: 1 }));

    act(() =>
      useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, locked: true } })),
    );
    await waitFor(() => expect(last()).toMatchObject({ active: true, body: '', stop: 'Zatrzymaj' }));
  });
});
