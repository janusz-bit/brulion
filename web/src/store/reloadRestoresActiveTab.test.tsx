import { cleanup, render, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type NavigateTarget,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

type Answers = { [M in RpcMethodName]?: (params: RpcParams<M>) => RpcResult<M> | undefined };

/**
 * The app's shell as a page meets it: it outlives the page (the WebView is loaded again, the
 * shell's process goes on), so one of these serves a page, and then the page loaded after it.
 * `answers` stand in for what the mock notebook cannot be brought to say by itself; one that
 * returns nothing leaves the call to the mock.
 */
function survivingShell(answers: Answers = {}) {
  const base = createMockTransport({ language: 'pl' });
  const calls: { method: string; params: unknown }[] = [];
  let recording = false;
  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (recording) calls.push({ method, params });
      const answer = answers[method]?.(params);
      return answer === undefined ? base.call(method, params) : answer;
    },
    subscribe: (listener) => base.subscribe(listener),
    // No `dispose`: a page that goes away takes nothing of the shell with it.
  };
  return {
    transport,
    /** What the shell is asked without a page of the app: how a test sets its tabs. */
    direct: new BrulionClient(transport),
    /** A page starts: the store of a page that was just loaded meets the shell. */
    async loadPage() {
      recording = true;
      await useAppStore.getState().bootstrap(new BrulionClient(transport));
    },
    /** The page goes away (its process ended, "Reload"): its store with it, the shell stays. */
    losePage() {
      recording = false;
      calls.length = 0;
      useAppStore.getState().dispose();
    },
    called: (method: RpcMethodName) => calls.filter((call) => call.method === method),
  };
}

const store = () => useAppStore.getState();

/** The tab the strip shows as selected. */
function selectedTab() {
  const { tabs, activeTabId } = store();
  const tab = tabs.find((item) => item.id === activeTabId);
  if (!tab) throw new Error(`no tab ${activeTabId} among ${JSON.stringify(tabs)}`);
  return tab;
}

async function openTab(shell: ReturnType<typeof survivingShell>, target: NavigateTarget, title?: string) {
  await shell.direct.call('tabs.open', { target, title, activate: true });
}

describe('a page loaded again shows the view of the tab the shell kept selected', () => {
  afterEach(() => {
    cleanup();
    store().dispose();
  });

  it('starts on the journal, as before, where the shell has the tabs it starts with', async () => {
    const shell = survivingShell();
    await shell.loadPage();

    expect(store().ready).toBe(true);
    expect(store().activeDestination).toBe('journal');
    expect(store().activePageId).toBeNull();
    expect(selectedTab().target).toEqual({ destination: 'journal' });
    expect(store().tabs).toEqual((await shell.direct.call('tabs.state', {})).tabs);
    expect(store().historyBack).toEqual([]);
    // Nothing is opened or selected for it: the start asks the shell what it always asked.
    expect(shell.called('page.read')).toEqual([]);
    expect(shell.called('tabs.open')).toEqual([]);
    expect(shell.called('tabs.select')).toEqual([]);
    expect(shell.called('tasks.savedQueries')).toEqual([]);
  });

  it('stays on the journal when the journal is the selected one of several tabs', async () => {
    const shell = survivingShell();
    await openTab(shell, { destination: 'tasks' }, 'Zadania');
    const state = await shell.direct.call('tabs.state', {});
    const journal = state.tabs.find((tab) => tab.target.destination === 'journal');
    await shell.direct.call('tabs.select', { tabId: journal!.id });

    await shell.loadPage();

    expect(store().activeDestination).toBe('journal');
    expect(selectedTab().target.destination).toBe('journal');
    expect(store().tabs).toEqual(state.tabs);
    expect(shell.called('tabs.open')).toEqual([]);
    expect(shell.called('tasks.savedQueries')).toEqual([]);
  });

  it('shows Tasks under the tab "Zadania" (the case seen in the app)', async () => {
    const shell = survivingShell();
    await shell.loadPage();
    await store().navigate({ destination: 'tasks' });
    expect(selectedTab().target.destination).toBe('tasks');
    const tabsBefore = store().tabs;

    shell.losePage();
    expect(store().activeDestination).toBe('journal');
    await shell.loadPage();

    expect(store().ready).toBe(true);
    expect(store().activeDestination).toBe('tasks');
    expect(selectedTab().target.destination).toBe('tasks');
    // The strip is the shell's, untouched: no tab opened, none replaced.
    expect(store().tabs).toEqual(tabsBefore);
    expect(shell.called('tabs.open')).toEqual([]);
    // What the view needs is loaded as when it is navigated to.
    expect(shell.called('tasks.savedQueries')).toHaveLength(1);
    // The journal was never shown, so there is no step back to it.
    expect(store().historyBack).toEqual([]);
    expect(store().historyForward).toEqual([]);
  });

  it('never draws the journal on the way to the view of the selected tab', async () => {
    const shell = survivingShell();
    await openTab(shell, { destination: 'tasks' }, 'Zadania');
    // What a view of the window would draw, each time it is drawn.
    const drawn: string[] = [];
    function Window() {
      const ready = useAppStore((state) => state.ready);
      const destination = useAppStore((state) => state.activeDestination);
      drawn.push(ready ? destination : 'loading');
      return null;
    }
    render(<Window />);

    // As in the app: no `act` gathers the store's changes into one drawing for the test.
    const env = globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean };
    const actEnvironment = env.IS_REACT_ACT_ENVIRONMENT;
    env.IS_REACT_ACT_ENVIRONMENT = false;
    try {
      await shell.loadPage();
      await waitFor(() => expect(drawn.at(-1)).toBe('tasks'));
    } finally {
      env.IS_REACT_ACT_ENVIRONMENT = actEnvironment;
    }

    expect(drawn).not.toContain('journal');
    expect([...new Set(drawn)]).toEqual(['loading', 'tasks']);
  });

  it('keeps the view of a store that is set up again while it shows one', async () => {
    const shell = survivingShell();
    await shell.loadPage();
    // A view that is not the selected tab's (the tab stays the journal's).
    await store().navigate({ destination: 'settings' }, { openTab: false });
    expect(selectedTab().target.destination).toBe('journal');

    // The browser build does this after a notebook was restored from a file (BackupsView).
    await store().bootstrap();

    expect(store().ready).toBe(true);
    expect(store().activeDestination).toBe('settings');
  });

  it('opens the page of the selected tab — title and path with Polish letters', async () => {
    const pageId = 'Notatki/Zażółć gęślą jaźń.md';
    const shell = survivingShell({
      // A page the mock notebook has, under the path a real notebook would give it.
      'page.read': (params) =>
        params.pageId === pageId
          ? {
              id: pageId,
              title: 'Zażółć gęślą jaźń',
              folderId: 'folder-notes',
              folderName: 'Notatki',
              mode: 'outline',
              favorite: false,
              updatedAt: 'teraz',
              properties: [],
              tags: [],
              blocks: [{ id: 'b1', indent: 0, text: 'Pchnąć w tę łódź jeża' }],
              content: '- Pchnąć w tę łódź jeża\n',
            }
          : undefined,
    });
    await openTab(shell, { destination: 'tasks' });
    await openTab(shell, { destination: 'page', pageId }, 'Zażółć gęślą jaźń');
    const shellTabs = await shell.direct.call('tabs.state', {});

    await shell.loadPage();

    expect(store().activeDestination).toBe('page');
    expect(store().activePageId).toBe(pageId);
    // The page is read, not only named: the view has its text.
    expect(store().activePage?.id).toBe(pageId);
    expect(store().activePage?.title).toBe('Zażółć gęślą jaźń');
    expect(store().activePage?.blocks[0]?.text).toBe('Pchnąć w tę łódź jeża');
    expect(shell.called('page.read').map((call) => call.params)).toEqual([{ pageId }]);
    expect(selectedTab().title).toBe('Zażółć gęślą jaźń');
    expect(selectedTab().target).toEqual({ destination: 'page', pageId });
    expect(store().tabs).toEqual(shellTabs.tabs);
    expect(shell.called('tabs.open')).toEqual([]);
    expect(store().inspectorTab).toBe('outline');
    expect(store().historyBack).toEqual([]);
  });

  it("shows the extension's view of the selected tab", async () => {
    const shell = survivingShell();
    await shell.direct.call('extensions.toggle', { id: 'ext-notebook-scripts', enabled: true });
    const target: NavigateTarget = {
      destination: 'extension',
      extensionId: 'ext-notebook-scripts',
      viewId: 'tablica-zadań',
    };
    await openTab(shell, target, 'Tablica zadań');

    await shell.loadPage();

    expect(store().activeDestination).toBe('extension');
    expect(store().activeExtensionId).toBe('ext-notebook-scripts');
    expect(store().activeExtensionViewId).toBe('tablica-zadań');
    expect(selectedTab().target).toEqual(target);
    expect(shell.called('tabs.open')).toEqual([]);
  });

  it('shows the PDF of the selected tab, which the view reads from the tab', async () => {
    const shell = survivingShell();
    const target: NavigateTarget = { destination: 'pdf', filePath: 'Załączniki/Żółw.pdf#page=3' };
    await openTab(shell, target, 'Żółw.pdf');

    await shell.loadPage();

    expect(store().activeDestination).toBe('pdf');
    expect(selectedTab().target).toEqual(target);
  });

  it('shows the calendar on the day of the selected tab', async () => {
    const shell = survivingShell();
    await openTab(shell, { destination: 'calendar', date: '2026-02-28' }, 'Kalendarz');

    await shell.loadPage();

    expect(store().activeDestination).toBe('calendar');
    expect(store().selectedCalendarDate).toBe('2026-02-28');
  });

  it('shows the journal, and a tab for it, where the tab is of an extension switched off', async () => {
    const shell = survivingShell();
    // 'ext-notebook-scripts' is off in the mock notebook.
    await openTab(
      shell,
      { destination: 'extension', extensionId: 'ext-notebook-scripts', viewId: 'main' },
      'Skrypty',
    );

    await shell.loadPage();

    // The view cannot be shown, so the strip follows the view that is: never the one over the other.
    expect(store().activeDestination).toBe('journal');
    expect(store().activeExtensionId).toBeNull();
    expect(selectedTab().target.destination).toBe('journal');
    const shellTabs = await shell.direct.call('tabs.state', {});
    expect(shellTabs.activeTabId).toBe(store().activeTabId);
    expect(shellTabs.tabs).toEqual(store().tabs);
  });

  it('leaves the app ready when the page of the selected tab cannot be read', async () => {
    const shell = survivingShell({
      'page.read': (params) => {
        if (params.pageId === 'Notatki/Usunięta.md') throw new Error('Nie ma takiej strony');
        return undefined;
      },
    });
    await openTab(shell, { destination: 'page', pageId: 'Notatki/Usunięta.md' }, 'Usunięta');

    await shell.loadPage();

    expect(store().ready).toBe(true);
    expect(store().error).toBeNull();
    // As when such a tab is selected by hand: its (empty) page, and a word why.
    expect(store().activeDestination).toBe('page');
    expect(store().activePage).toBeNull();
    expect(store().toasts.map((toast) => toast.message)).toContain('Nie ma takiej strony');
  });
});
