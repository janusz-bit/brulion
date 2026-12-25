import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type NavigateTarget,
  type RpcTransport,
  type TabItem,
} from '@/rpc';
import { openSourceSaves } from '@/shell/sourceSaves';
import { useAppStore, type StackedSidebarPage } from './appStore';

/**
 * Regression tests for the store's navigation history (`goBack` / `goForward`), `closeTab`,
 * `deletePage`'s pruning and fallback, and `loadPageRichBlocks` against a stale answer. They run
 * against the mock transport; a few `page.richBlocks` calls can be held back so a test decides in
 * which order answers arrive.
 */

interface HeldCall {
  pageId: string;
  release: () => Promise<void>;
}

function heldTransport() {
  const base = createMockTransport({ language: 'pl' });
  const baseCall = base.call as (method: string, params: unknown) => Promise<unknown>;
  const held: HeldCall[] = [];
  let holdRichBlocks = false;
  const transport: RpcTransport = {
    kind: base.kind,
    call: ((method: string, params: Record<string, unknown>) => {
      if (!holdRichBlocks || method !== 'page.richBlocks') return baseCall(method, params);
      return new Promise<unknown>((resolve, reject) => {
        held.push({
          pageId: params.pageId as string,
          release: async () => {
            try {
              resolve(await baseCall(method, params));
            } catch (err) {
              reject(err);
            }
          },
        });
      });
    }) as RpcTransport['call'],
    subscribe: base.subscribe,
    dispose: base.dispose,
  };
  return {
    transport,
    held,
    setHoldRichBlocks(on: boolean) {
      holdRichBlocks = on;
    },
  };
}

/** Lets every settled promise's continuations run. */
async function flush() {
  for (let i = 0; i < 20; i += 1) await Promise.resolve();
}

const store = () => useAppStore.getState();

async function setup() {
  const harness = heldTransport();
  const client = new BrulionClient(harness.transport);
  await store().bootstrap(client);
  return { ...harness, client };
}

async function createPages(client: BrulionClient, titles: string[]): Promise<string[]> {
  const ids: string[] = [];
  for (const title of titles) {
    ids.push((await client.call('page.create', { title })).id);
  }
  return ids;
}

/** Turns built-in extensions off in the store only, the way a synced config would, without
 * running the store's own reconcile pass (which would prune history before `goBack` sees it). */
function disableExtensionsQuietly(...ids: string[]) {
  useAppStore.setState((state) => ({
    extensions: state.extensions.map((ext) =>
      ids.includes(ext.id) ? { ...ext, enabled: false } : ext,
    ),
  }));
}

/** A compact, comparable label of a history entry. */
function label(target: NavigateTarget): string {
  return target.destination === 'page' ? `page:${target.pageId}` : target.destination;
}

const back = () => store().historyBack.map(label);
const forward = () => store().historyForward.map(label);
const pageTarget = (pageId: string): NavigateTarget => ({ destination: 'page', pageId });

function selectedTab(): TabItem | undefined {
  const { tabs, activeTabId } = store();
  return tabs.find((tab) => tab.id === activeTabId);
}

function stackedCard(id: string, title: string): StackedSidebarPage {
  return { id, title, content: `- ${title}\n`, tags: [], collapsed: false };
}

describe('store navigation history', () => {
  const { refreshCoreData } = store();

  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    store().dispose();
    // (A mock of one test, which the next line empties, is not for the tests after it.)
    useAppStore.setState({ refreshCoreData });
    vi.restoreAllMocks();
  });

  describe('goBack / goForward', () => {
    it('records the previous view in historyBack and clears historyForward on a new navigation', async () => {
      const { client } = await setup();
      const [a, b, c, d] = await createPages(client, ['Ąćę A', 'Łódź B', 'Źdźbło C', 'Żółw D']);
      expect(store().activeDestination).toBe('journal');

      await store().openPage(a!);
      await store().openPage(b!);
      await store().openPage(c!);
      expect(back()).toEqual(['journal', `page:${a}`, `page:${b}`]);
      expect(forward()).toEqual([]);

      await store().goBack();
      expect(store().activePageId).toBe(b);
      expect(forward()).toEqual([`page:${c}`]);

      await store().openPage(d!);
      expect(store().activePageId).toBe(d);
      expect(back()).toEqual(['journal', `page:${a}`, `page:${b}`]);
      expect(forward()).toEqual([]);
    });

    it('does not record the same view twice when navigating to where the user already is', async () => {
      const { client } = await setup();
      const [a] = await createPages(client, ['Ćma ąćęłńóśźż']);
      await store().openPage(a!);
      await store().openPage(a!);
      expect(back()).toEqual(['journal']);
    });

    it('keeps the agent thread out of history entries of other views', async () => {
      const { client } = await setup();
      const [a, b] = await createPages(client, ['Wątek ąćę', 'Inny łńó']);
      await store().navigate({ destination: 'agents', threadId: 'thread-1' });
      await store().openPage(a!);
      await store().openPage(b!);
      expect(store().historyBack).toEqual([
        expect.objectContaining({ destination: 'journal' }),
        expect.objectContaining({ destination: 'agents', threadId: 'thread-1' }),
        expect.objectContaining({ destination: 'page', pageId: a }),
      ]);
      expect(store().historyBack[0]!.threadId).toBeUndefined();
      expect(store().historyBack[2]!.threadId).toBeUndefined();

      // The user picks another thread meanwhile; going back to a page must not bring the old one
      // back.
      useAppStore.setState({ activeThreadId: 'thread-2' });
      await store().goBack();
      expect(store().activePageId).toBe(a);
      expect(store().activeThreadId).toBe('thread-2');
      await store().goBack();
      expect(store().activeDestination).toBe('agents');
      expect(store().activeThreadId).toBe('thread-1');
    });

    it('round-trips the exact state through goBack and goForward', async () => {
      const { client } = await setup();
      const [a, b, c] = await createPages(client, ['Gęś', 'Jaźń', 'Śnieg']);
      await store().openPage(a!);
      await store().openPage(b!);
      await store().openPage(c!);
      const snapshot = () => ({
        activeDestination: store().activeDestination,
        activePageId: store().activePageId,
        activePageTitle: store().activeDestination === 'page' ? store().activePage?.title : null,
        historyBack: back(),
        historyForward: forward(),
      });
      const atC = snapshot();
      expect(atC).toEqual({
        activeDestination: 'page',
        activePageId: c,
        activePageTitle: 'Śnieg',
        historyBack: ['journal', `page:${a}`, `page:${b}`],
        historyForward: [],
      });

      await store().goBack();
      await store().goBack();
      expect(snapshot()).toEqual({
        activeDestination: 'page',
        activePageId: a,
        activePageTitle: 'Gęś',
        historyBack: ['journal'],
        historyForward: [`page:${b}`, `page:${c}`],
      });

      await store().goBack();
      expect(snapshot()).toEqual({
        activeDestination: 'journal',
        activePageId: null,
        activePageTitle: null,
        historyBack: [],
        historyForward: [`page:${a}`, `page:${b}`, `page:${c}`],
      });
      // Nothing further back: a no-op.
      await store().goBack();
      expect(store().activeDestination).toBe('journal');
      expect(forward()).toEqual([`page:${a}`, `page:${b}`, `page:${c}`]);

      await store().goForward();
      await store().goForward();
      await store().goForward();
      expect(snapshot()).toEqual(atC);
      // Nothing further forward: a no-op.
      await store().goForward();
      expect(snapshot()).toEqual(atC);
    });

    it('caps historyBack at 20 entries, dropping the oldest', async () => {
      const { client } = await setup();
      const titles = Array.from({ length: 25 }, (_, i) => `Strona ${i} ąćęłńóśźż`);
      const ids = await createPages(client, titles);
      for (const id of ids) {
        await store().openPage(id);
      }
      // journal, p0 … p23 were left behind: only the newest 20 (p4 … p23) stay.
      expect(back()).toEqual(ids.slice(4, 24).map((id) => `page:${id}`));
      expect(store().historyBack).toHaveLength(20);

      for (let i = 0; i < 20; i += 1) {
        await store().goBack();
      }
      expect(store().activePageId).toBe(ids[4]);
      expect(back()).toEqual([]);
      expect(forward()).toEqual(ids.slice(5, 25).map((id) => `page:${id}`));

      // The dropped entries (journal, p0 … p3) are gone for good.
      await store().goBack();
      expect(store().activePageId).toBe(ids[4]);
    });

    it('caps historyForward at 20 entries, dropping the furthest forward', async () => {
      const { client } = await setup();
      const ids = await createPages(
        client,
        Array.from({ length: 23 }, (_, i) => `Wpis ${i} żółć`),
      );
      await store().openPage(ids[22]!);
      useAppStore.setState({
        historyBack: ids.slice(0, 22).map(pageTarget),
        historyForward: [],
      });

      for (let i = 0; i < 22; i += 1) {
        await store().goBack();
      }
      expect(store().activePageId).toBe(ids[0]);
      expect(back()).toEqual([]);
      // Forward would be p1 … p22 (22 entries); p21 and p22 fell off the far end.
      expect(forward()).toEqual(ids.slice(1, 21).map((id) => `page:${id}`));
    });

    it('caps historyBack at 20 entries when goForward pushes the current view', async () => {
      const { client } = await setup();
      const ids = await createPages(
        client,
        Array.from({ length: 22 }, (_, i) => `Notatka ${i} ńś`),
      );
      await store().openPage(ids[0]!);
      useAppStore.setState({
        historyBack: ids.slice(2, 22).map(pageTarget),
        historyForward: [pageTarget(ids[1]!)],
      });
      await store().goForward();
      expect(store().activePageId).toBe(ids[1]);
      expect(store().historyBack).toHaveLength(20);
      expect(back()).toEqual([...ids.slice(3, 22), ids[0]!].map((id) => `page:${id}`));
      expect(forward()).toEqual([]);
    });

    it('skips a single disabled-extension entry going back and forward', async () => {
      const { client } = await setup();
      const [a, b] = await createPages(client, ['Źródło', 'Ślimak']);
      await store().openPage(a!);
      await store().navigate({ destination: 'habits' });
      await store().openPage(b!);
      expect(back()).toEqual(['journal', `page:${a}`, 'habits']);

      disableExtensionsQuietly('ext-habits');

      await store().goBack();
      expect(store().activeDestination).toBe('page');
      expect(store().activePageId).toBe(a);
      // The skipped disabled entry is dropped, not kept for later.
      expect(back()).toEqual(['journal']);
      expect(forward()).toEqual([`page:${b}`]);

      await store().goForward();
      expect(store().activePageId).toBe(b);
      expect(back()).toEqual(['journal', `page:${a}`]);
      expect(forward()).toEqual([]);
    });

    it('skips consecutive disabled-extension entries in both directions', async () => {
      const { client } = await setup();
      const [a, b] = await createPages(client, ['Łąka', 'Żaba']);
      await store().openPage(a!);
      await store().navigate({ destination: 'habits' });
      await store().navigate({ destination: 'gym' });
      await store().openPage(b!);
      expect(back()).toEqual(['journal', `page:${a}`, 'habits', 'gym']);

      // Back to A with both extensions still on, so forward holds habits and gym.
      await store().goBack();
      await store().goBack();
      await store().goBack();
      expect(store().activePageId).toBe(a);
      expect(forward()).toEqual(['habits', 'gym', `page:${b}`]);

      disableExtensionsQuietly('ext-habits', 'ext-gym');

      await store().goForward();
      expect(store().activeDestination).toBe('page');
      expect(store().activePageId).toBe(b);
      expect(back()).toEqual(['journal', `page:${a}`]);
      expect(forward()).toEqual([]);

      // Rebuild a back stack with two disabled entries right behind the current page.
      useAppStore.setState({
        historyBack: [
          { destination: 'journal' },
          pageTarget(a!),
          { destination: 'habits' },
          { destination: 'gym' },
        ],
      });
      await store().goBack();
      expect(store().activePageId).toBe(a);
      expect(back()).toEqual(['journal']);
      expect(forward()).toEqual([`page:${b}`]);
    });

    it('does not record a disabled view the user leaves', async () => {
      const { client } = await setup();
      const [a] = await createPages(client, ['Wróbel ąćęłńóśźż']);
      await store().navigate({ destination: 'habits' });
      disableExtensionsQuietly('ext-habits');
      await store().openPage(a!);
      expect(store().activePageId).toBe(a);
      expect(back()).toEqual(['journal']);
    });

    it('empties the stack and stays put when only disabled entries remain', async () => {
      const { client } = await setup();
      const [a] = await createPages(client, ['Pszczoła ąćęłńóśźż']);
      await store().openPage(a!);
      disableExtensionsQuietly('ext-habits', 'ext-gym');

      useAppStore.setState({
        historyBack: [{ destination: 'habits' }, { destination: 'gym' }],
        historyForward: [{ destination: 'gym' }],
      });
      await store().goBack();
      expect(store().activePageId).toBe(a);
      expect(back()).toEqual([]);
      expect(forward()).toEqual(['gym']);

      await store().goForward();
      expect(store().activePageId).toBe(a);
      expect(back()).toEqual([]);
      expect(forward()).toEqual([]);
    });

    it('leaves a disabled current view for an enabled one when only disabled entries remain', async () => {
      await setup();
      await store().navigate({ destination: 'habits' });
      expect(store().activeDestination).toBe('habits');
      disableExtensionsQuietly('ext-habits', 'ext-gym');
      useAppStore.setState({ historyBack: [{ destination: 'gym' }], historyForward: [] });

      await store().goBack();
      expect(back()).toEqual([]);
      // `navigate` replaced the journal tab with Habits; once that tab is closed its left
      // neighbour (the seed page) is the only enabled place to land, and the view follows it.
      expect(store().tabs.some((tab) => tab.target.destination === 'habits')).toBe(false);
      expect(store().activeDestination).not.toBe('habits');
      const active = selectedTab();
      expect(active?.target.destination).toBe(store().activeDestination);
      expect(active?.target.pageId ?? null).toBe(store().activePageId);
      expect(store().activePageId).toBe('page-nocny2');
    });
  });

  describe('closeTab', () => {
    it('closing an inactive tab keeps the active page, its tab and the history', async () => {
      const { client } = await setup();
      const [a, b] = await createPages(client, ['Jeż ąćę', 'Kłódka']);
      await store().openPage(a!);
      await store().navigate(pageTarget(a!), { newTab: true });
      await store().openPage(b!);
      await store().goBack();
      expect(store().activePageId).toBe(a);
      const activeTabId = store().activeTabId;
      const backBefore = back();
      expect(backBefore).toEqual(['journal']);
      expect(forward()).toEqual([`page:${b}`]);

      const nocnyTab = store().tabs.find((tab) => tab.target.pageId === 'page-nocny2')!;
      await store().closeTab(nocnyTab.id);

      expect(store().tabs.some((tab) => tab.id === nocnyTab.id)).toBe(false);
      expect(store().activeTabId).toBe(activeTabId);
      expect(store().activeDestination).toBe('page');
      expect(store().activePageId).toBe(a);
      expect(back()).toEqual(backBefore);
      // Closing a tab in the background is not a navigation: forward history survives.
      expect(forward()).toEqual([`page:${b}`]);
    });

    it('closing the active tab moves to its left neighbour and records the closed view', async () => {
      const { client } = await setup();
      const [a] = await createPages(client, ['Źrebię']);
      await store().navigate(pageTarget(a!), { newTab: true });
      expect(store().tabs.map((tab) => label(tab.target))).toEqual([
        'journal',
        'page:page-nocny2',
        `page:${a}`,
      ]);

      await store().closeTab(store().activeTabId);
      expect(store().tabs.map((tab) => label(tab.target))).toEqual(['journal', 'page:page-nocny2']);
      expect(selectedTab()?.target.pageId).toBe('page-nocny2');
      expect(store().activeDestination).toBe('page');
      expect(store().activePageId).toBe('page-nocny2');
      expect(back().at(-1)).toBe(`page:${a}`);
      expect(forward()).toEqual([]);
    });

    it('closing the last remaining tab lands on a fresh journal tab', async () => {
      const { client } = await setup();
      const [a] = await createPages(client, ['Ostatnia ąćęłńóśźż']);
      await store().navigate(pageTarget(a!), { newTab: true });
      for (const tab of store().tabs) {
        if (tab.id !== store().activeTabId) await store().closeTab(tab.id);
      }
      expect(store().tabs).toHaveLength(1);
      expect(store().activePageId).toBe(a);

      await store().closeTab(store().activeTabId);
      expect(store().tabs).toHaveLength(1);
      expect(store().tabs[0]!.target.destination).toBe('journal');
      expect(store().tabs[0]!.title).toBe('Dziennik');
      expect(store().activeTabId).toBe(store().tabs[0]!.id);
      expect(store().activeDestination).toBe('journal');
      expect(store().activePageId).toBeNull();
    });

    it('never lands on a disabled-extension neighbour after closing the active tab', async () => {
      const { client } = await setup();
      const [a] = await createPages(client, ['Ćwiczenia ąćęłńóśźż']);
      await store().navigate({ destination: 'habits' }, { newTab: true });
      const habitsTabId = store().activeTabId;
      await store().navigate(pageTarget(a!), { newTab: true });
      expect(store().tabs.map((tab) => label(tab.target))).toEqual([
        'journal',
        'page:page-nocny2',
        'habits',
        `page:${a}`,
      ]);
      disableExtensionsQuietly('ext-habits');

      // The shell's neighbour pick is the Habits tab, which now belongs to a disabled extension.
      await store().closeTab(store().activeTabId);

      expect(store().tabs.some((tab) => tab.id === habitsTabId)).toBe(false);
      expect(store().tabs.some((tab) => tab.target.destination === 'habits')).toBe(false);
      expect(store().activeDestination).toBe('journal');
      expect(selectedTab()?.target.destination).toBe('journal');
      expect(store().activeExtensionId).toBeNull();
      const shell = await client.call('tabs.state', {});
      expect(shell.activeTabId).toBe(store().activeTabId);
      expect(shell.tabs.map((tab) => tab.id)).toEqual(store().tabs.map((tab) => tab.id));
    });
  });

  /** The ways a page can be deleted. */
  const DELETIONS = [
    ['alone', (id: string) => store().deletePage(id)],
    [
      'with another',
      (id: string) => store().runPagesBulkAction({ action: 'delete', pageIds: ['Inna.md', id] }),
    ],
  ] as const;

  describe('deletePage', () => {
    it('prunes the open page everywhere and lands on the neighbour tab', async () => {
      const { client } = await setup();
      const [zolw, a, b] = await createPages(client, ['Żółw ąćęłńóśźż', 'Łabędź', 'Ćwierć']);
      await store().openPage(a!);
      await store().openPage(zolw!);
      await store().openPage(b!);
      await store().goBack();
      await store().goBack();
      // On A, with Żółw then B ahead; now go to Żółw again in a tab of its own.
      expect(forward()).toEqual([`page:${zolw}`, `page:${b}`]);
      await store().navigate(pageTarget(zolw!), { newTab: true, recordHistory: false });
      useAppStore.setState({
        historyBack: [{ destination: 'journal' }, pageTarget(zolw!), pageTarget(a!)],
        stackedPages: [stackedCard(zolw!, 'Żółw ąćęłńóśźż'), stackedCard(a!, 'Łabędź')],
        splitPageId: zolw!,
        splitPage: { ...store().activePage! },
      });
      expect(store().activePageId).toBe(zolw);
      const tabsBefore = store().tabs.map((tab) => label(tab.target));
      expect(tabsBefore).toContain(`page:${zolw}`);

      await store().deletePage(zolw!);

      expect(back()).toEqual(['journal', `page:${a}`]);
      expect(forward()).toEqual([`page:${b}`]);
      expect(store().stackedPages.map((card) => card.id)).toEqual([a]);
      expect(store().splitPageId).toBeNull();
      expect(store().splitPage).toBeNull();
      expect(store().tabs.some((tab) => tab.target.pageId === zolw)).toBe(false);
      // The tab left of Żółw's becomes active, and the view follows it.
      const active = selectedTab();
      expect(active).toBeDefined();
      expect(store().activeDestination).toBe(active!.target.destination);
      expect(store().activePageId).toBe(active!.target.pageId ?? null);
      expect(store().activePageId).not.toBe(zolw);
      const shell = await client.call('tabs.state', {});
      expect(shell.activeTabId).toBe(store().activeTabId);
      // The fallback was not recorded as a new step: forward history survives.
      expect(forward()).toEqual([`page:${b}`]);
    });

    it('falls back to the journal when the deleted page held the only tab', async () => {
      const { client } = await setup();
      const [zolw] = await createPages(client, ['Żółw ąćęłńóśźż']);
      await store().navigate(pageTarget(zolw!), { newTab: true });
      for (const tab of store().tabs) {
        if (tab.id !== store().activeTabId) await store().closeTab(tab.id);
      }
      expect(store().tabs.map((tab) => label(tab.target))).toEqual([`page:${zolw}`]);

      await store().deletePage(zolw!);

      expect(store().tabs.map((tab) => label(tab.target))).toEqual(['journal']);
      expect(store().activeTabId).toBe(store().tabs[0]!.id);
      expect(store().activeDestination).toBe('journal');
      expect(store().activePageId).toBeNull();
      expect(back().some((entry) => entry === `page:${zolw}`)).toBe(false);
    });

    it('deleting a page that is not open prunes it without disturbing the active page', async () => {
      const { client } = await setup();
      const [zolw, a, b] = await createPages(client, ['Żółw ąćęłńóśźż', 'Mrówka', 'Bóbr']);
      await store().navigate(pageTarget(zolw!), { newTab: true });
      await store().navigate(pageTarget(a!), { newTab: true });
      await store().openPage(b!);
      await store().goBack();
      expect(store().activePageId).toBe(a);
      useAppStore.setState({
        historyBack: [pageTarget(zolw!), { destination: 'journal' }, pageTarget(zolw!)],
        historyForward: [pageTarget(zolw!), pageTarget(b!)],
        stackedPages: [stackedCard(zolw!, 'Żółw ąćęłńóśźż'), stackedCard(b!, 'Bóbr')],
        splitPageId: zolw!,
        splitPage: { ...store().activePage!, id: zolw!, title: 'Żółw ąćęłńóśźż' },
      });
      const activeTabId = store().activeTabId;
      const activeTitle = store().activePage?.title;

      await store().deletePage(zolw!);

      expect(store().activeDestination).toBe('page');
      expect(store().activePageId).toBe(a);
      expect(store().activePage?.title).toBe(activeTitle);
      expect(store().activeTabId).toBe(activeTabId);
      expect(back()).toEqual(['journal']);
      expect(forward()).toEqual([`page:${b}`]);
      expect(store().stackedPages.map((card) => card.id)).toEqual([b]);
      expect(store().splitPageId).toBeNull();
      expect(store().splitPage).toBeNull();
      expect(store().tabs.some((tab) => tab.target.pageId === zolw)).toBe(false);
    });

    it.each(DELETIONS)('%s: prunes history, stacked cards and the split pane before any refresh', async (_name, remove) => {
      const { client } = await setup();
      const [zolw, a] = await createPages(client, ['Żółw ąćęłńóśźż', 'Kruk']);
      await store().openPage(a!);
      // Without the follow-up refresh, only the deletion's own pruning can clear these.
      const refresh = vi.fn().mockResolvedValue(undefined);
      useAppStore.setState({
        refreshCoreData: refresh,
        historyBack: [pageTarget(zolw!), { destination: 'journal' }],
        historyForward: [pageTarget(zolw!)],
        stackedPages: [stackedCard(zolw!, 'Żółw ąćęłńóśźż'), stackedCard(a!, 'Kruk')],
        splitPageId: zolw!,
        splitPage: { ...store().activePage!, id: zolw!, title: 'Żółw ąćęłńóśźż' },
      });

      await remove(zolw!);

      expect(refresh).toHaveBeenCalled();
      expect(back()).toEqual(['journal']);
      expect(forward()).toEqual([]);
      expect(store().stackedPages.map((card) => card.id)).toEqual([a]);
      expect(store().splitPageId).toBeNull();
      expect(store().splitPage).toBeNull();
      expect(store().activePageId).toBe(a);
    });

    it.each(DELETIONS)('%s: touches nothing of a notebook that was opened meanwhile', async (_name, remove) => {
      const { client } = await setup();
      const [zolw] = await createPages(client, ['Żółw ąćęłńóśźż']);
      const drop = vi.fn();
      const editor = openSourceSaves({
        place: 'split',
        note: () => ({ id: zolw!, title: 'Żółw w drugim notatniku' }),
        save: async () => {},
        isLocked: () => false,
        drop,
        tell: () => {},
      });
      const call = client.call.bind(client);
      vi.spyOn(client, 'call').mockImplementation(async (method, params) => {
        const answer = await call(method, params);
        if (method === 'page.delete' || method === 'pages.bulkAction') {
          useAppStore.setState({
            vaultPath: '/drugi',
            refreshCoreData: async () => {},
            historyBack: [pageTarget(zolw!)],
            stackedPages: [stackedCard(zolw!, 'Żółw w drugim notatniku')],
            splitPageId: zolw!,
          });
        }
        return answer;
      });

      await remove(zolw!);
      editor.close();

      expect(back()).toEqual([`page:${zolw}`]);
      expect(store().stackedPages.map((card) => card.id)).toEqual([zolw]);
      expect(store().splitPageId).toBe(zolw);
      expect(drop).not.toHaveBeenCalled();
    });

    it('keeps an unrelated split page', async () => {
      const { client } = await setup();
      const [zolw, a] = await createPages(client, ['Żółw ąćęłńóśźż', 'Sowa']);
      await store().openPage(a!);
      const splitPage = { ...store().activePage! };
      useAppStore.setState({ splitPageId: a!, splitPage });
      await store().deletePage(zolw!);
      expect(store().splitPageId).toBe(a);
      expect(store().splitPage?.id).toBe(a);
    });
  });

  describe('loadPageRichBlocks', () => {
    it('ignores an answer for a page the user has already left', async () => {
      const { client, held, setHoldRichBlocks } = await setup();
      const [a, b] = await createPages(client, ['Źrenica ąćę', 'Żuraw łńó']);
      await client.call('page.write', { pageId: a!, content: '- **Stara** treść A\n' });
      await client.call('page.write', { pageId: b!, content: '- Nowa treść B śźż\n' });
      await store().openPage(a!);

      setHoldRichBlocks(true);
      const staleLoad = store().loadPageRichBlocks(a!);
      await flush();
      // A refresh triggered by the writes above may ask for A's blocks too: all of them are A's.
      expect(held.length).toBeGreaterThan(0);
      expect(held.every((call) => call.pageId === a)).toBe(true);
      setHoldRichBlocks(false);

      await store().openPage(b!);
      expect(store().activePageId).toBe(b);
      const bBlocks = store().activePageRichBlocks;
      expect(bBlocks).not.toBeNull();
      const expectedB = await client.call('page.richBlocks', { pageId: b! });
      expect(bBlocks).toEqual(expectedB);

      for (const call of held.splice(0)) await call.release();
      await staleLoad;
      await flush();

      expect(store().activePageId).toBe(b);
      expect(store().activePageRichBlocks).toBe(bBlocks);
      expect(store().activePageRichBlocks).toEqual(expectedB);
    });

    it('applies the answer when the page is still the open one', async () => {
      const { client, held, setHoldRichBlocks } = await setup();
      const [a] = await createPages(client, ['Ćwierkanie']);
      await store().openPage(a!);
      useAppStore.setState({ activePageRichBlocks: null });

      setHoldRichBlocks(true);
      const load = store().loadPageRichBlocks(a!);
      await flush();
      setHoldRichBlocks(false);
      for (const call of held.splice(0)) await call.release();
      await load;

      expect(store().activePageRichBlocks).toEqual(
        await client.call('page.richBlocks', { pageId: a! }),
      );
    });
  });
});
