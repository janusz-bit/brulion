import { act, cleanup, render, screen, waitFor } from '@testing-library/react';
import { StrictMode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport, type RpcTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { forgetHandledDeepLinks, forgetHandledIpcActions } from './useNativeAppEvents';

/** The window with what Tauri's event API keeps on it (not optional in its own types). */
const eventInternals = window as unknown as {
  __TAURI_EVENT_PLUGIN_INTERNALS__?: { unregisterListener: (event: string, eventId: number) => void };
};

const EVENTS = [
  'brulion://ipc-ui-request',
  'brulion://ipc-action',
  'brulion://deep-link',
  'brulion://tray-action',
] as const;

/**
 * Stands in for the desktop app's native side and keeps what the page asks of it. As in the
 * app, a listener hears events only once its `listen` was answered, and no more after its
 * `unlisten` was asked for — which takes a moment, as a call across to the native side does.
 */
function nativeSide() {
  const calls: Array<{ command: string; args: Record<string, unknown> }> = [];
  const handlers = new Map<number, (event: { payload: unknown }) => void>();
  const listening = new Map<number, { event: string; handler: number }>();
  const keptLinks: unknown[] = [];
  let linkSeq = 0;
  const keptActions: unknown[] = [];
  let actionSeq = 0;
  let nextId = 1;
  const emit = (event: string, payload: unknown) => {
    for (const listener of listening.values()) {
      if (listener.event === event) {
        handlers.get(listener.handler)?.({ payload });
      }
    }
  };
  window.__TAURI_INTERNALS__ = {
    invoke: vi.fn(async (command: string, args: Record<string, unknown> = {}) => {
      calls.push({ command, args });
      switch (command) {
        case 'plugin:event|listen': {
          const id = nextId;
          nextId += 1;
          // Still settles asynchronously across turns (as a native IPC call does) without wall-clock sleeps.
          await new Promise<void>((resolve) => queueMicrotask(resolve));
          listening.set(id, { event: String(args.event), handler: Number(args.handler) });
          return id;
        }
        case 'plugin:event|unlisten':
          listening.delete(Number(args.eventId));
          return undefined;
        case 'desktop_get_settings':
          return { checkUpdates: true, onboardingCompleted: true };
        case 'app_check_update':
          return {
            currentVersion: '0.45.1',
            latestVersion: '0.45.1',
            updateAvailable: false,
            releaseUrl: 'https://example.invalid/releases',
            dismissedVersion: '',
            checkedAt: '2026-12-11T12:00:00Z',
          };
        case 'desktop_take_pending_deep_links':
          return keptLinks.splice(0);
        case 'ipc_take_pending_actions':
          return keptActions.splice(0);
        default:
          return undefined;
      }
    }),
    transformCallback: vi.fn((handler: (event: { payload: unknown }) => void) => {
      const id = nextId;
      nextId += 1;
      handlers.set(id, handler);
      return id;
    }),
  };
  eventInternals.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
  return {
    /** How many times the page asked for `command` (about `event`, for the event commands). */
    count: (command: string, event?: string) =>
      calls.filter((c) => c.command === command && (event === undefined || c.args.event === event))
        .length,
    /** How many listeners hear `event` now. */
    listeners: (event: string) => [...listening.values()].filter((l) => l.event === event).length,
    /** The app emits `event`: every listener that hears it now gets `payload`. */
    emit,
    /**
     * A `brulion://` link reaches the app, which numbers it, keeps it for a page that is not
     * listening yet, and emits it (`handle_incoming_urls` in src-tauri).
     */
    link: (action: Record<string, unknown>) => {
      linkSeq += 1;
      const numbered = { rawUrl: 'brulion://test', ...action, seq: linkSeq };
      keptLinks.push(numbered);
      emit('brulion://deep-link', numbered);
    },
    /** How many links the app still keeps. */
    keptLinks: () => keptLinks.length,
    /**
     * The control socket's `open` or `navigate` reaches the app, which numbers it, keeps it for a
     * page that is not listening yet, and emits it (`emit_kept_action` in src-tauri).
     */
    action: (payload: Record<string, unknown>) => {
      actionSeq += 1;
      const numbered = { ...payload, seq: actionSeq };
      keptActions.push(numbered);
      emit('brulion://ipc-action', numbered);
    },
    /** How many `open` and `navigate` the app still keeps. */
    keptActions: () => keptActions.length,
    /** The page's answers to the app's requests for the window (`ipc_ui_reply`). */
    replies: () =>
      calls
        .filter((c) => c.command === 'ipc_ui_reply')
        .map((c) => c.args.reply as { reqId: number; ok: boolean }),
  };
}

/** The notebook's pages are read anew, as after every change in the notebook. */
function notebookChanged() {
  const tree = useAppStore.getState().tree;
  expect(tree).toBeTruthy();
  act(() => useAppStore.setState({ tree: tree ? { ...tree } : tree }));
}

/** Drains pending React effects and native invoke microtasks deterministically without wall-clock sleeps. */
async function flushMicrotasks(turns = 8) {
  await act(async () => {
    for (let i = 0; i < turns; i += 1) {
      await new Promise<void>((resolve) => queueMicrotask(resolve));
    }
  });
}

describe('the desktop app\'s events while the notebook changes', () => {
  beforeEach(() => {
    localStorage.clear();
    useAppStore.getState().dispose();
    forgetHandledDeepLinks();
    forgetHandledIpcActions();
  });

  afterEach(() => {
    cleanup();
    delete window.__TAURI_INTERNALS__;
    delete eventInternals.__TAURI_EVENT_PLUGIN_INTERNALS__;
    useAppStore.getState().dispose();
    localStorage.clear();
  });

  async function desktopShell(before?: (native: ReturnType<typeof nativeSide>) => void) {
    // The native side is there before the page, as in the app.
    const native = nativeSide();
    before?.(native);
    render(<App client={new BrulionClient(createMockTransport())} />);
    await screen.findByTestId('app-shell');
    act(() => useAppStore.setState({ platform: 'linux' }));
    await waitFor(() => {
      for (const event of EVENTS) {
        expect(native.listeners(event)).toBe(1);
      }
    });
    await waitFor(() => expect(native.count('app_check_update')).toBe(1));
    return native;
  }

  it('keeps listening: a request that arrives as the pages change is answered', async () => {
    const native = await desktopShell();

    notebookChanged();
    // The app asks the window at that very moment.
    native.emit('brulion://ipc-ui-request', { reqId: 7, method: 'uiState', params: {} });

    await waitFor(() => expect(native.replies().map((r) => r.reqId)).toContain(7));
    expect(native.replies().find((r) => r.reqId === 7)?.ok).toBe(true);
  });

  it('subscribes once: a change of the pages neither listens anew nor asks for updates again', async () => {
    const native = await desktopShell();
    const before = {
      listens: EVENTS.map((event) => native.count('plugin:event|listen', event)),
      updates: native.count('app_check_update'),
      settings: native.count('desktop_get_settings'),
      deepLinks: native.count('desktop_take_pending_deep_links'),
    };
    expect(before.listens).toEqual([1, 1, 1, 1]);

    for (let i = 0; i < 3; i += 1) {
      notebookChanged();
    }
    // Enough turns for any duplicate subscription or update check to have been scheduled and resolved.
    await flushMicrotasks();

    expect(EVENTS.map((event) => native.count('plugin:event|listen', event))).toEqual(before.listens);
    expect(native.count('plugin:event|unlisten')).toBe(0);
    expect(EVENTS.map((event) => native.listeners(event))).toEqual([1, 1, 1, 1]);
    expect(native.count('app_check_update')).toBe(before.updates);
    expect(native.count('desktop_get_settings')).toBe(before.settings);
    expect(native.count('desktop_take_pending_deep_links')).toBe(before.deepLinks);
  });

  it('acts on the app\'s events with the notebook as it is now', async () => {
    const native = await desktopShell();
    await act(async () => {
      await useAppStore.getState().createPage('Żółw po zmianie');
    });
    const created = useAppStore
      .getState()
      .tree?.folders.flatMap((folder) => folder.pages)
      .find((page) => page.title === 'Żółw po zmianie');
    expect(created).toBeTruthy();

    // A link to the page by its name, any letter case: found among the pages there are now.
    act(() => native.emit('brulion://deep-link', { kind: 'open', page: 'żółw PO zmianie' }));
    await waitFor(() => expect(useAppStore.getState().activePage?.id).toBe(created?.id));

    // The tray's "capture" still opens the quick note.
    act(() => native.emit('brulion://tray-action', { action: 'capture' }));
    await waitFor(() => expect(useAppStore.getState().quickCaptureOpen).toBe(true));
  });
  const pagesTitled = (title: string) =>
    useAppStore
      .getState()
      .tree?.folders.flatMap((folder) => folder.pages)
      .filter((page) => page.title === title).length ?? 0;

  it('acts once on a link the app both emits and keeps', async () => {
    const native = await desktopShell();

    act(() => native.link({ kind: 'new', title: 'Zakupy na sobotę' }));
    await waitFor(() => expect(pagesTitled('Zakupy na sobotę')).toBe(1));
    // Having acted, the page takes what the app kept: nothing is left for a page loaded later.
    await waitFor(() => expect(native.keptLinks()).toBe(0));

    // The notebook changes (as it just did, and does with every edit): the link is not met again.
    for (let i = 0; i < 3; i += 1) {
      notebookChanged();
    }
    await flushMicrotasks();
    expect(pagesTitled('Zakupy na sobotę')).toBe(1);

    // The same link once more is another link.
    act(() => native.link({ kind: 'navigate', destination: 'tasks' }));
    await waitFor(() => expect(useAppStore.getState().activeDestination).toBe('tasks'));
    act(() => void useAppStore.getState().navigate({ destination: 'journal' }));
    await waitFor(() => expect(useAppStore.getState().activeDestination).toBe('journal'));
    act(() => native.link({ kind: 'navigate', destination: 'tasks' }));
    await waitFor(() => expect(useAppStore.getState().activeDestination).toBe('tasks'));
  });

  it('acts on a link that came before the page listened, once the notebook is open', async () => {
    // Kept by the app, and emitted to nobody.
    const native = await desktopShell((early) => early.link({ kind: 'navigate', destination: 'calendar' }));
    await waitFor(() => expect(useAppStore.getState().activeDestination).toBe('calendar'));
    expect(native.keptLinks()).toBe(0);
  });
});

describe('the shell\'s `open` and `navigate` that come before the notebook is open', () => {
  /** The mock backend, whose `app.bootstrap` is answered only once `open()` is called. */
  function heldBackend() {
    const mock = createMockTransport();
    let open!: () => void;
    const opened = new Promise<void>((resolve) => {
      open = resolve;
    });
    const transport: RpcTransport = {
      kind: mock.kind,
      call: async (method, params) => {
        if (method === 'app.bootstrap') await opened;
        return mock.call(method, params);
      },
      subscribe: (listener) => mock.subscribe(listener),
      dispose: () => mock.dispose?.(),
    };
    return { mock, client: new BrulionClient(transport), open };
  }

  let originalOpenPage: ReturnType<typeof useAppStore.getState>['openPage'];
  let openedPages: string[];

  beforeEach(() => {
    localStorage.clear();
    useAppStore.getState().dispose();
    forgetHandledDeepLinks();
    forgetHandledIpcActions();
    originalOpenPage = useAppStore.getState().openPage;
    openedPages = [];
    // Counts the pages the shell's `open` opens.
    useAppStore.setState({
      openPage: (id, options) => {
        openedPages.push(id);
        return originalOpenPage(id, options);
      },
    });
  });

  afterEach(() => {
    cleanup();
    useAppStore.setState({ openPage: originalOpenPage });
    delete window.__TAURI_INTERNALS__;
    delete eventInternals.__TAURI_EVENT_PLUGIN_INTERNALS__;
    useAppStore.getState().dispose();
    localStorage.clear();
  });

  /** The page is up and listening while its notebook is not open yet. */
  async function startingShell({
    strict = false,
    before,
  }: { strict?: boolean; before?: (native: ReturnType<typeof nativeSide>) => void } = {}) {
    const native = nativeSide();
    before?.(native);
    const backend = heldBackend();
    const app = <App client={backend.client} />;
    const view = render(strict ? <StrictMode>{app}</StrictMode> : app);
    await waitFor(() => expect(native.listeners('brulion://ipc-action')).toBe(1));
    expect(useAppStore.getState().ready).toBe(false);
    return { native, backend, view };
  }

  /** What `brulion-cli app navigate <destination>` makes the app emit. */
  const navigateAction = (destination: string) => ({
    action: 'navigate',
    destination,
    side: false,
    target: { destination },
    params: { route: destination },
  });
  /** What `brulion-cli app open <ref>` makes the app emit for a page. */
  const openAction = (pageId: string) => ({
    action: 'open',
    id: pageId,
    path: pageId,
    side: false,
    target: { destination: 'page', pageId },
    params: { ref: pageId },
  });

  async function settle() {
    await flushMicrotasks();
  }

  it('acts on a `navigate` that came before the notebook was open, once it is', async () => {
    const { native, backend } = await startingShell();

    act(() => native.emit('brulion://ipc-action', navigateAction('tasks')));
    await settle();
    expect(useAppStore.getState().ready).toBe(false);

    await act(async () => backend.open());
    await waitFor(() => expect(useAppStore.getState().ready).toBe(true));
    await waitFor(() => expect(useAppStore.getState().activeDestination).toBe('tasks'));

    // Acted on once: neither going elsewhere nor the notebook's changes bring it back.
    act(() => void useAppStore.getState().navigate({ destination: 'journal' }));
    await waitFor(() => expect(useAppStore.getState().activeDestination).toBe('journal'));
    for (let i = 0; i < 3; i += 1) notebookChanged();
    await settle();
    expect(useAppStore.getState().activeDestination).toBe('journal');
  });

  it('acts on several early actions in the order they came, a Polish page among them', async () => {
    const { native, backend } = await startingShell();
    const created = await backend.mock.call('page.create', { title: 'Żółć i gęśla jaźń' });
    expect(created.title).toBe('Żółć i gęśla jaźń');

    act(() => {
      native.emit('brulion://ipc-action', navigateAction('calendar'));
      native.emit('brulion://ipc-action', navigateAction('tasks'));
      native.emit('brulion://ipc-action', openAction(created.id));
    });
    await settle();
    expect(openedPages).toEqual([]);

    await act(async () => backend.open());
    await waitFor(() => expect(useAppStore.getState().activePage?.id).toBe(created.id));
    expect(useAppStore.getState().activePage?.title).toBe('Żółć i gęśla jaźń');
    expect(useAppStore.getState().activeDestination).toBe('page');
    await settle();
    expect(openedPages).toEqual([created.id]);

    // An action that comes now, with the notebook open, is acted on at once — and alone.
    act(() => native.emit('brulion://ipc-action', navigateAction('calendar')));
    await waitFor(() => expect(useAppStore.getState().activeDestination).toBe('calendar'));
    await settle();
    expect(openedPages).toEqual([created.id]);
  });

  it('acts once on an early action under StrictMode', async () => {
    const { native, backend } = await startingShell({ strict: true });
    const created = await backend.mock.call('page.create', { title: 'Łąka pod lasem' });

    act(() => native.emit('brulion://ipc-action', openAction(created.id)));
    await settle();

    await act(async () => backend.open());
    await waitFor(() => expect(useAppStore.getState().activePage?.id).toBe(created.id));
    await settle();
    expect(openedPages).toEqual([created.id]);
  });

  it('forgets the early actions of a page that went away before the notebook was open', async () => {
    const { native, backend, view } = await startingShell();
    const created = await backend.mock.call('page.create', { title: 'Źdźbło trawy' });

    act(() => {
      native.emit('brulion://ipc-action', navigateAction('tasks'));
      native.emit('brulion://ipc-action', openAction(created.id));
    });
    await settle();
    view.unmount();

    await act(async () => backend.open());
    await waitFor(() => expect(useAppStore.getState().ready).toBe(true));
    await settle();

    // A page shown again does not act on what was asked of the one that went away.
    render(<App client={backend.client} />);
    await waitFor(() => expect(native.listeners('brulion://ipc-action')).toBe(1));
    await settle();
    expect(openedPages).toEqual([]);
    expect(useAppStore.getState().activeDestination).toBe('journal');
  });

  it('acts on what the app kept before the page listened, once the notebook is open', async () => {
    // Emitted to nobody: the page was not listening yet. The app kept them, numbered.
    const { native, backend } = await startingShell({
      before: (early) => {
        early.action(navigateAction('calendar'));
        early.action(navigateAction('tasks'));
      },
    });
    expect(native.keptActions()).toBe(2);

    await act(async () => backend.open());
    await waitFor(() => expect(useAppStore.getState().activeDestination).toBe('tasks'));
    expect(native.keptActions()).toBe(0);
  });

  it('acts in order and once on what the app both kept and emitted while the page started', async () => {
    const native = nativeSide();
    const backend = heldBackend();
    const created = await backend.mock.call('page.create', { title: 'Żółta łąka nad rzeką' });
    // Kept before the page listened…
    native.action(navigateAction('calendar'));
    render(<App client={backend.client} />);
    await waitFor(() => expect(native.listeners('brulion://ipc-action')).toBe(1));
    // …then heard, and kept too, before the notebook was open.
    act(() => native.action(openAction(created.id)));
    await settle();
    expect(openedPages).toEqual([]);

    await act(async () => backend.open());
    await waitFor(() => expect(useAppStore.getState().activePage?.id).toBe(created.id));
    await settle();
    expect(useAppStore.getState().activeDestination).toBe('page');
    expect(openedPages).toEqual([created.id]);
    expect(native.keptActions()).toBe(0);
  });

  it('acts once on an action the app both emits and keeps, with the notebook open', async () => {
    const { native, backend } = await startingShell();
    await act(async () => backend.open());
    await waitFor(() => expect(useAppStore.getState().ready).toBe(true));
    await settle();

    act(() => native.action(navigateAction('tasks')));
    await waitFor(() => expect(useAppStore.getState().activeDestination).toBe('tasks'));
    // Having acted, the page takes what the app kept: a page loaded later does not meet it again.
    await waitFor(() => expect(native.keptActions()).toBe(0));

    act(() => void useAppStore.getState().navigate({ destination: 'journal' }));
    await waitFor(() => expect(useAppStore.getState().activeDestination).toBe('journal'));
    for (let i = 0; i < 3; i += 1) notebookChanged();
    await settle();
    expect(useAppStore.getState().activeDestination).toBe('journal');
  });

  it('acts once on a kept early action under StrictMode', async () => {
    const native = nativeSide();
    const backend = heldBackend();
    const created = await backend.mock.call('page.create', { title: 'Gęśla jaźń' });
    native.action(openAction(created.id));
    render(
      <StrictMode>
        <App client={backend.client} />
      </StrictMode>,
    );
    await waitFor(() => expect(native.listeners('brulion://ipc-action')).toBe(1));
    act(() => native.action(navigateAction('tasks')));

    await act(async () => backend.open());
    await waitFor(() => expect(useAppStore.getState().activeDestination).toBe('tasks'));
    await settle();
    expect(openedPages).toEqual([created.id]);
    expect(useAppStore.getState().activeDestination).toBe('tasks');
  });
});
