import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  ANDROID_PLUGIN_NAME,
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type CalendarItem,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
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
  const scheduledBatches: Array<Array<{ id?: string; title?: string; at?: number }>> = [];
  const widgetSnapshots: Array<Record<string, unknown>> = [];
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
