import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  ANDROID_PLUGIN_NAME,
  BrulionClient,
  createMockTransport,
  type AutomationUriExecuteDto,
  type AutomationUriPreviewDto,
  type RpcTransport,
  type WidgetsApplyInboxParams,
  type WidgetsApplyInboxResult,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AndroidPlatformBridge } from './AndroidPlatformBridge';

const eventInternals = window as unknown as {
  __TAURI_EVENT_PLUGIN_INTERNALS__?: {
    unregisterListener: (event: string, eventId: number) => void;
  };
  __BRULION_RUN_AUTOMATION_URI__?: (
    uri: string,
    fromBroadcast?: boolean,
  ) => Promise<Record<string, unknown>>;
};

/** An entry of the device's queue (`WidgetInbox.kt` / `DoneQueue.kt`), as the plugin keeps it. */
interface QueuedEntry {
  id: string;
  vault: string;
  text: string;
  /** Set for a task checked off in the Tasks widget. */
  done?: { path: string; line: number };
}

interface MockAutomationTauriOptions {
  /** The device's widget queue; `ack_widget_inbox` removes entries from this very array. */
  widgetQueue?: QueuedEntry[];
  /** Makes `ack_widget_inbox` fail while it returns true. */
  ackFails?: () => boolean;
  pendingAutomationUri?: string | null;
  uriPolicy?: 'ask' | 'key' | 'off';
  onExecute?: (uri: string, confirmed: boolean) => AutomationUriExecuteDto;
  onPreview?: (uri: string) => AutomationUriPreviewDto;
}

/** What `takeWidgetInbox` answers: the notebook's entries (all of them without one), kept queued. */
function widgetInboxPayload(queue: QueuedEntry[], vault: unknown) {
  const mine = queue.filter((e) => !vault || !e.vault || e.vault === vault);
  return {
    actionsJson: JSON.stringify(
      mine
        .filter((e) => !e.done)
        .map((e) => ({ id: e.id, kind: 'task', text: e.text, vault: e.vault })),
    ),
    doneItems: mine.flatMap((e) => (e.done ? [{ id: e.id, ...e.done, title: e.text }] : [])),
    pendingCount: mine.length,
  };
}

function setupAutomationTauriInternals(options: MockAutomationTauriOptions = {}) {
  let pendingAutomationUri = options.pendingAutomationUri ?? null;
  let uriPolicy = options.uriPolicy ?? 'ask';
  const listeners = new Map<string, Array<(payload: unknown) => void>>();
  const callbacks = new Map<number, (event: { payload: unknown }) => void>();
  const executedUris: Array<{ uri: string; confirmed: boolean }> = [];
  const previewedUris: string[] = [];
  let nextId = 1;

  window.__TAURI_INTERNALS__ = {
    convertFileSrc: vi.fn(
      (filePath: string) => `asset://localhost/${encodeURIComponent(filePath)}`,
    ),
    transformCallback: vi.fn((cb: (event: { payload: unknown }) => void) => {
      const id = nextId++;
      callbacks.set(id, cb);
      return id;
    }),
    invoke: vi.fn(async (command: string, args: Record<string, unknown> = {}) => {
      switch (command) {
        case 'plugin:brulion-android|take_share_payload':
          return {};
        case 'plugin:brulion-android|take_automation_uri': {
          const out = pendingAutomationUri ? { uri: pendingAutomationUri } : {};
          pendingAutomationUri = null;
          return out;
        }
        case 'plugin:brulion-android|take_widget_inbox':
          return widgetInboxPayload(options.widgetQueue ?? [], args.vault);
        case 'plugin:brulion-android|ack_widget_inbox': {
          if (options.ackFails?.()) throw new Error('commit failed');
          const queue = options.widgetQueue ?? [];
          const ids = args.ids as string[];
          const kept = queue.filter((e) => !ids.includes(e.id));
          const removed = queue.length - kept.length;
          queue.splice(0, queue.length, ...kept);
          return { removed };
        }
        case 'plugin:brulion-android|register_listener': {
          const event = String(args.event ?? '');
          const channel = args.handler as { id?: number; onmessage?: (msg: unknown) => void } | undefined;
          const handlerId = typeof channel?.id === 'number' ? channel.id : Number(args.handler);
          let seq = 0;
          const list = listeners.get(event) ?? [];
          list.push((payload) => {
            const rawCb = callbacks.get(handlerId) as
              | ((msg: { index: number; message: unknown }) => void)
              | undefined;
            if (rawCb) {
              rawCb({ index: seq++, message: payload });
            } else {
              channel?.onmessage?.(payload);
            }
          });
          listeners.set(event, list);
          return undefined;
        }
        case 'automation_uri_status':
          return {
            policy: uriPolicy,
            hasKey: false,
            key: '',
            vaultPath: '/vault',
          };
        case 'automation_uri_execute': {
          const uri = String(args.uri ?? '');
          const confirmed = Boolean(args.confirmed);
          executedUris.push({ uri, confirmed });
          if (options.onExecute) {
            return options.onExecute(uri, confirmed);
          }
          if (uriPolicy === 'off') {
            return {
              ok: false,
              action: 'task',
              path: '',
              line: null,
              routeJson: '{}',
              message: 'Refused by policy (links_off)',
            } satisfies AutomationUriExecuteDto;
          }
          return {
            ok: true,
            action: 'task',
            path: 'journals/2026-12-17.md',
            line: 2,
            routeJson: JSON.stringify({
              view: 'page',
              path: 'journals/2026-12-17.md',
              line: 2,
            }),
            message: 'Executed task',
          } satisfies AutomationUriExecuteDto;
        }
        case 'automation_uri_preview': {
          const uri = String(args.uri ?? '');
          previewedUris.push(uri);
          if (options.onPreview) {
            return options.onPreview(uri);
          }
          return {
            ok: true,
            action: 'append',
            verdict: 'confirm',
            targetPath: 'Notatki.md',
            previewText: '- Zażółć gęślą jaźń ąćęłńóśźż',
            line: 4,
            error: '',
            redactedUri: uri,
          } satisfies AutomationUriPreviewDto;
        }
        case `plugin:${ANDROID_PLUGIN_NAME}|schedule_reminders`:
          return { scheduled: 0, exact: true };
        case `plugin:${ANDROID_PLUGIN_NAME}|publish_widget_snapshot`:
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
    executedUris,
    previewedUris,
    setUriPolicy(next: 'ask' | 'key' | 'off') {
      uriPolicy = next;
    },
    emitAutomationUri(uri: string) {
      for (const fn of listeners.get('automation-uri') ?? []) {
        fn({ uri });
      }
    },
    listensForWidgetInbox() {
      return listeners.has('widget-inbox-updated');
    },
    emitWidgetInboxUpdated() {
      for (const fn of listeners.get('widget-inbox-updated') ?? []) {
        fn({});
      }
    },
  };
}

function createSpyClient() {
  const inner = createMockTransport();
  const calls: Array<{ method: string; params: unknown }> = [];
  const transport: RpcTransport = {
    kind: 'tauri',
    call: async (method, params) => {
      calls.push({ method, params });
      return inner.call(method, params);
    },
    subscribe: (listener) => inner.subscribe(listener),
  };
  return {
    client: new BrulionClient(transport),
    calls,
  };
}

describe('AndroidPlatformBridge automation URI policy, parameter preservation, and pair offers', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
    useAppStore.getState().dispose();
  });

  afterEach(() => {
    cleanup();
    delete window.__TAURI_INTERNALS__;
    delete eventInternals.__TAURI_EVENT_PLUGIN_INTERNALS__;
    delete eventInternals.__BRULION_RUN_AUTOMATION_URI__;
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('routes brulion://task, note, and append URIs through automationUriExecute preserving all params and Polish diacritics without disturbing open page edits', async () => {
    const { client, calls } = createSpyClient();
    await useAppStore.getState().bootstrap(client);
    const createdPage = await useAppStore.getState().createPage('Szkic ąćęłńóśźż');
    expect(createdPage).toBeTruthy();
    await act(async () => {
      await useAppStore.getState().openPage(createdPage!.id);
      await useAppStore.getState().updateSettings({ androidShareImmediate: true });
      useAppStore.setState({ platform: 'android' });
    });

    const taskUri =
      'brulion://task?text=Żółw&remind=2027-01-02%2009:00&alarm=true&due=2027-01-03&priority=high';
    const natives = setupAutomationTauriInternals({
      pendingAutomationUri: taskUri,
    });

    render(<AndroidPlatformBridge />);

    await waitFor(
      () => {
        expect(natives.executedUris).toHaveLength(1);
      },
      { timeout: 500 },
    );
    expect(natives.executedUris[0]).toEqual({
      uri: taskUri,
      confirmed: false,
    });

    // Must not fall back to share sheet or direct page.append, and must not yank user out of open page.
    expect(screen.queryByTestId('android-share-sheet')).not.toBeInTheDocument();
    expect(calls.filter((c) => c.method === 'page.append')).toHaveLength(0);
    expect(useAppStore.getState().activeDestination).toBe('page');
    expect(useAppStore.getState().activePageId).toBe(createdPage!.id);

    // Live append with heading + Polish diacritics and Android-specific note / time aliases also route through automationUriExecute.
    const appendUri =
      'brulion://append?page=Notatki&heading=Pilne%20ąćęłńóśźż&text=Zażółć%20gęślą%20jaźń';
    await act(async () => {
      natives.emitAutomationUri(appendUri);
    });
    await waitFor(() => {
      expect(natives.executedUris).toHaveLength(2);
    });
    expect(natives.executedUris[1]?.uri).toBe(appendUri);

    const noteUri = 'brulion://note?text=Notatka%20ąćęłńóśźż&heading=Dziś';
    await act(async () => {
      natives.emitAutomationUri(noteUri);
    });
    await waitFor(() => {
      expect(natives.executedUris).toHaveLength(3);
    });
    const normalizedNote = new URL(natives.executedUris[2]!.uri);
    expect(normalizedNote.hostname).toBe('append');
    expect(normalizedNote.searchParams.get('text')).toBe('Notatka ąćęłńóśźż');
    expect(normalizedNote.searchParams.get('heading')).toBe('Dziś');

    const timedTaskUri =
      'brulion://task?text=Budzik%20ąćęłńóśźż&due=2027-01-04&time=07:15&alarm=true&priority=highest';
    await act(async () => {
      natives.emitAutomationUri(timedTaskUri);
    });
    await waitFor(() => {
      expect(natives.executedUris).toHaveLength(4);
    });
    const normalizedTimed = new URL(natives.executedUris[3]!.uri);
    expect(normalizedTimed.hostname).toBe('task');
    expect(normalizedTimed.searchParams.get('text')).toBe('Budzik ąćęłńóśźż');
    expect(normalizedTimed.searchParams.get('due')).toBe('2027-01-04');
    expect(normalizedTimed.searchParams.get('remind')).toBe('2027-01-04 07:15');
    expect(normalizedTimed.searchParams.get('time')).toBeNull();
    expect(normalizedTimed.searchParams.get('alarm')).toBe('true');
    expect(normalizedTimed.searchParams.get('priority')).toBe('highest');
  });

  it('respects uriPolicy: off and key/plan refusals without bypassing via fallback direct writes or share sheet', async () => {
    const { client, calls } = createSpyClient();
    await useAppStore.getState().bootstrap(client);
    await act(async () => {
      await useAppStore.getState().updateSettings({ androidShareImmediate: true });
      useAppStore.setState({ platform: 'android' });
    });

    const blockedUri =
      'brulion://task?text=Tajne%20ąćęłńóśźż&remind=2027-01-02%2009:00&alarm=true&due=2027-01-03&priority=high';
    const natives = setupAutomationTauriInternals({
      pendingAutomationUri: blockedUri,
      uriPolicy: 'off',
    });

    calls.length = 0;
    render(<AndroidPlatformBridge />);

    await waitFor(
      () => {
        expect(natives.executedUris).toHaveLength(1);
      },
      { timeout: 500 },
    );
    expect(screen.queryByTestId('android-share-sheet')).not.toBeInTheDocument();
    expect(
      calls.filter(
        (c) => c.method === 'page.append' || c.method === 'page.create' || c.method === 'page.save',
      ),
    ).toHaveLength(0);
    expect(useAppStore.getState().toasts.some((t) => t.tone === 'success')).toBe(false);

    // Live broadcast hook (used by AutomationReceiver) reports truthful refusal JSON instead of ok: true.
    expect(typeof eventInternals.__BRULION_RUN_AUTOMATION_URI__).toBe('function');
    const broadcastRefusal = await eventInternals.__BRULION_RUN_AUTOMATION_URI__!(blockedUri, true);
    expect(broadcastRefusal).toMatchObject({
      ok: false,
      error: 'links_off',
    });
  });

  it('prompts confirmation under uriPolicy: ask when unkeyed and refuses unkeyed headless broadcasts', async () => {
    const { client } = createSpyClient();
    await useAppStore.getState().bootstrap(client);
    await act(async () => {
      useAppStore.setState({ platform: 'android' });
    });

    const unkeyedUri = 'brulion://append?page=Notatki&heading=Inbox&text=Zażółć%20ąćęłńóśźż';
    const natives = setupAutomationTauriInternals({
      onExecute: (_uri, confirmed) =>
        confirmed
          ? {
              ok: true,
              action: 'append',
              path: 'Notatki.md',
              line: 4,
              routeJson: JSON.stringify({ view: 'page', path: 'Notatki.md', line: 4 }),
              message: 'Executed append',
            }
          : {
              ok: false,
              action: 'append',
              path: '',
              line: null,
              routeJson: '{}',
              message: 'Confirmation required before writing',
            },
    });

    render(<AndroidPlatformBridge />);

    // Headless broadcast cannot show confirmation dialog: returns ok: false, error: key_required.
    const headlessRes = await eventInternals.__BRULION_RUN_AUTOMATION_URI__!(unkeyedUri, true);
    expect(headlessRes).toMatchObject({
      ok: false,
      error: 'key_required',
    });
    expect(screen.queryByTestId('android-uri-confirm-modal')).not.toBeInTheDocument();

    // Interactive deep link opens confirmation dialog and executes with confirmed=true when accepted.
    await act(async () => {
      natives.emitAutomationUri(unkeyedUri);
    });
    const modal = await screen.findByTestId('android-uri-confirm-modal');
    expect(modal).toHaveTextContent('Notatki.md');
    fireEvent.click(screen.getByTestId('android-uri-confirm-accept'));
    await waitFor(() => {
      expect(natives.executedUris.some((c) => c.uri === unkeyedUri && c.confirmed)).toBe(true);
      expect(screen.queryByTestId('android-uri-confirm-modal')).not.toBeInTheDocument();
    });
  });

  it('populates pendingPairOffer (host, code, raw) and navigates to agents on brulion://pair', async () => {
    const { client } = createSpyClient();
    await useAppStore.getState().bootstrap(client);
    await act(async () => {
      useAppStore.setState({ platform: 'android' });
    });

    const pairUri = 'brulion://pair?url=https%3A%2F%2Fexample.ts.net%3A9443&code=ABCD-EFGH';
    const natives = setupAutomationTauriInternals({
      pendingAutomationUri: pairUri,
    });

    render(<AndroidPlatformBridge />);

    await waitFor(
      () => {
        expect(useAppStore.getState().activeDestination).toBe('agents');
      },
      { timeout: 500 },
    );
    expect(useAppStore.getState().pendingPairOffer).toEqual({
      host: 'https://example.ts.net:9443',
      code: 'ABCD-EFGH',
      raw: 'brulion://pair?url=https%3A%2F%2Fexample.ts.net%3A9443&code=ABCD-EFGH',
    });

    // Also supports host= and raw= variants accepted by the pairing panel.
    useAppStore.getState().setPendingPairOffer(null);
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'journal' });
      natives.emitAutomationUri(
        'brulion://pair?host=https%3A%2F%2Fmaszyna-ąćęłńóśźż.ts.net%3A9443&code=WXYZ-1234',
      );
    });
    await waitFor(() => {
      expect(useAppStore.getState().activeDestination).toBe('agents');
      expect(useAppStore.getState().pendingPairOffer).toEqual({
        host: 'https://maszyna-ąćęłńóśźż.ts.net:9443',
        code: 'WXYZ-1234',
        raw: `brulion://pair?url=${encodeURIComponent('https://maszyna-ąćęłńóśźż.ts.net:9443')}&code=WXYZ-1234`,
      });
    });

    useAppStore.getState().setPendingPairOffer(null);
    const rawJsonOffer = '{"brulionHostOffers":[{"host":"dom-żółw","url":"https://dom.ts.net:9443","agents":["claude"]}]}';
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'journal' });
      natives.emitAutomationUri(`brulion://pair?raw=${encodeURIComponent(rawJsonOffer)}`);
    });
    await waitFor(() => {
      expect(useAppStore.getState().activeDestination).toBe('agents');
      expect(useAppStore.getState().pendingPairOffer).toEqual({
        raw: rawJsonOffer,
      });
    });

    // When uriPolicy is off, brulion://pair is refused without populating pendingPairOffer or navigating.
    useAppStore.getState().setPendingPairOffer(null);
    natives.setUriPolicy('off');
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'journal' });
      natives.emitAutomationUri(pairUri);
    });
    await new Promise((r) => setTimeout(r, 30));
    expect(useAppStore.getState().pendingPairOffer).toBeNull();
    expect(useAppStore.getState().activeDestination).toBe('journal');
  });
});

describe('AndroidPlatformBridge widget inbox', () => {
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

  /**
   * The shell with `widgets.applyInbox` answered as Rust does: `failing` entries come back in
   * `failedIds`, the others are written into `notebook`.
   */
  async function bootWithInbox() {
    const inner = createMockTransport({ language: 'en' });
    const notebook: string[] = [];
    const params: WidgetsApplyInboxParams[] = [];
    const rust = { failing: new Set<string>(), rejects: false };
    const transport: RpcTransport = {
      kind: 'tauri',
      call: async (method, callParams) => {
        if (method !== 'widgets.applyInbox') return inner.call(method, callParams);
        const p = callParams as WidgetsApplyInboxParams;
        params.push(p);
        if (rust.rejects) throw new Error('IPC down');
        const actions = JSON.parse(p.actionsJson ?? '[]') as Array<{ id: string; text: string }>;
        const done = (p.doneItems ?? []).map((d) => ({ id: d.id, text: `[x] ${d.title}` }));
        const entries = [...actions, ...done];
        const ok = entries.filter((e) => !rust.failing.has(e.id));
        notebook.push(...ok.map((e) => e.text));
        const result: WidgetsApplyInboxResult = {
          applied: ok.filter((e) => actions.includes(e)).length,
          doneToggled: ok.filter((e) => !actions.includes(e)).length,
          failed: entries.length - ok.length,
          message: '',
          modifiedPaths: [],
          appliedIds: ok.map((e) => e.id),
          failedIds: entries.filter((e) => rust.failing.has(e.id)).map((e) => e.id),
        };
        return result as never;
      },
      subscribe: (listener) => inner.subscribe(listener),
    };
    await useAppStore.getState().bootstrap(new BrulionClient(transport));
    act(() => useAppStore.setState({ platform: 'android' }));
    return { notebook, params, rust, vault: useAppStore.getState().vaultPath };
  }

  it('keeps a failed entry on the device after the sheet is closed and saves it after a restart', async () => {
    const { notebook, rust, vault } = await bootWithInbox();
    const widgetQueue: QueuedEntry[] = [
      { id: 'a1', vault, text: 'Kupić żółty ser ąę' },
      { id: 'a2', vault, text: 'Zadzwonić do Łucji' },
    ];
    rust.failing.add('a2');
    const natives = setupAutomationTauriInternals({ widgetQueue });

    const first = render(<AndroidPlatformBridge />);
    const failedRow = await screen.findByText('Failed: Zadzwonić do Łucji');
    expect(failedRow).toBeInTheDocument();
    await waitFor(() => expect(widgetQueue.map((e) => e.id)).toEqual(['a2']));

    fireEvent.click(screen.getByTestId('android-share-close'));
    expect(screen.queryByTestId('android-share-sheet')).not.toBeInTheDocument();
    expect(widgetQueue.map((e) => e.id)).toEqual(['a2']);

    // Another entry arrives while the first still fails: no second sheet about a known failure.
    widgetQueue.push({ id: 'a3', vault, text: 'Śledzie' });
    await act(async () => natives.emitWidgetInboxUpdated());
    await waitFor(() => expect(widgetQueue.map((e) => e.id)).toEqual(['a2']));
    expect(screen.queryByTestId('android-share-sheet')).not.toBeInTheDocument();

    first.unmount();
    rust.failing.clear();
    render(<AndroidPlatformBridge />);
    await waitFor(() => expect(widgetQueue).toEqual([]));
    expect(notebook).toEqual(['Kupić żółty ser ąę', 'Śledzie', 'Zadzwonić do Łucji']);
  });

  it('keeps every entry when widgets.applyInbox rejects, then saves each once', async () => {
    const { notebook, params, rust, vault } = await bootWithInbox();
    const widgetQueue: QueuedEntry[] = [
      { id: 'a1', vault, text: 'Kupić żółty ser ąę' },
      { id: 'd1', vault, text: 'Oddać książki', done: { path: 'Dom.md', line: 4 } },
    ];
    rust.rejects = true;
    setupAutomationTauriInternals({ widgetQueue });

    const first = render(<AndroidPlatformBridge />);
    await waitFor(() => expect(params).toHaveLength(1));
    await act(async () => {});
    expect(widgetQueue.map((e) => e.id)).toEqual(['a1', 'd1']);
    first.unmount();

    rust.rejects = false;
    render(<AndroidPlatformBridge />);
    await waitFor(() => expect(widgetQueue).toEqual([]));
    expect(notebook).toEqual(['Kupić żółty ser ąę', '[x] Oddać książki']);
    expect(params.at(-1)?.doneItems).toEqual([
      { id: 'd1', path: 'Dom.md', line: 4, title: 'Oddać książki' },
    ]);
  });

  it('retries from the sheet what is still queued on the device', async () => {
    const { notebook, rust, vault } = await bootWithInbox();
    const widgetQueue: QueuedEntry[] = [
      { id: 'a1', vault, text: 'Śledzie' },
      { id: 'a2', vault, text: 'Zadzwonić do Łucji' },
    ];
    rust.failing.add('a2');
    setupAutomationTauriInternals({ widgetQueue });

    render(<AndroidPlatformBridge />);
    const retry = await screen.findByTestId('android-share-inbox-retry');

    rust.rejects = true;
    await act(async () => fireEvent.click(retry));
    expect(screen.getByTestId('android-share-sheet')).toBeInTheDocument();
    expect(widgetQueue.map((e) => e.id)).toEqual(['a2']);

    rust.rejects = false;
    rust.failing.clear();
    await act(async () => fireEvent.click(retry));
    await waitFor(() =>
      expect(screen.queryByTestId('android-share-sheet')).not.toBeInTheDocument(),
    );
    expect(widgetQueue).toEqual([]);
    expect(notebook).toEqual(['Śledzie', 'Zadzwonić do Łucji']);
  });

  it('does not save an entry twice when updates overlap or the acknowledgement fails', async () => {
    const { notebook, vault } = await bootWithInbox();
    const widgetQueue: QueuedEntry[] = [];
    let ackFails = true;
    const natives = setupAutomationTauriInternals({ widgetQueue, ackFails: () => ackFails });
    render(<AndroidPlatformBridge />);
    await waitFor(() => expect(natives.listensForWidgetInbox()).toBe(true));

    // Both updates arrive while the entry is still queued.
    widgetQueue.push({ id: 'a1', vault, text: 'Kupić żółty ser ąę' });
    await act(async () => {
      natives.emitWidgetInboxUpdated();
      natives.emitWidgetInboxUpdated();
    });
    await waitFor(() => expect(notebook).toHaveLength(1));
    await act(async () => natives.emitWidgetInboxUpdated());
    expect(widgetQueue).toHaveLength(1);

    ackFails = false;
    await act(async () => natives.emitWidgetInboxUpdated());
    await waitFor(() => expect(widgetQueue).toEqual([]));
    expect(notebook).toEqual(['Kupić żółty ser ąę']);
  });

  it("leaves another notebook's entries queued until that notebook is open", async () => {
    const { notebook, params, vault } = await bootWithInbox();
    const other = '/storage/emulated/0/Praca ąę';
    const widgetQueue: QueuedEntry[] = [
      { id: 'b1', vault: other, text: 'Raport dla szefa' },
      { id: 'a1', vault, text: 'Kupić żółty ser ąę' },
    ];
    setupAutomationTauriInternals({ widgetQueue });

    render(<AndroidPlatformBridge />);
    await waitFor(() => expect(notebook).toEqual(['Kupić żółty ser ąę']));
    await waitFor(() => expect(widgetQueue.map((e) => e.id)).toEqual(['b1']));
    expect(params.map((p) => p.vault)).toEqual([vault]);

    act(() => useAppStore.setState({ vaultPath: other }));
    await waitFor(() => expect(widgetQueue).toEqual([]));
    expect(params.at(-1)?.vault).toBe(other);
    expect(notebook).toEqual(['Kupić żółty ser ąę', 'Raport dla szefa']);
  });
});
