import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type RpcTransport } from '@/rpc';
import { useAppStore } from './appStore';

/**
 * A mock transport whose calls about chosen pages are held back until a test releases them, so a
 * test decides in which order a save's or an open's answers come back against a newer navigation.
 */
interface Held {
  method: string;
  params: Record<string, unknown>;
  release: (override?: (answer: unknown) => unknown) => Promise<void>;
}

function heldTransport() {
  const base = createMockTransport();
  const baseCall = base.call as (m: string, p: unknown) => Promise<unknown>;
  const held: Held[] = [];
  /** Page ids a fake rename gave out, answered as the page they stand for. */
  const aliases = new Map<string, string>();
  let holdIf: (method: string, params: Record<string, unknown>) => boolean = () => false;
  const transport: RpcTransport = {
    kind: base.kind,
    call: ((method: string, rawParams: Record<string, unknown>) => {
      const alias = aliases.get(rawParams.pageId as string);
      const params = alias ? { ...rawParams, pageId: alias } : rawParams;
      if (!holdIf(method, params)) return baseCall(method, params);
      return new Promise<unknown>((resolve, reject) => {
        held.push({
          method,
          params,
          release: async (override) => {
            try {
              const answer = await baseCall(method, params);
              resolve(override ? override(answer) : answer);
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
    aliases,
    hold(predicate: (method: string, params: Record<string, unknown>) => boolean) {
      holdIf = predicate;
    },
    /** Releases every held call matching `match`, oldest first. */
    async releaseAll(match: (h: Held) => boolean = () => true) {
      const picked = held.filter(match);
      for (const h of picked) held.splice(held.indexOf(h), 1);
      for (const h of picked) await h.release();
      await flush();
    },
    take(method: string): Held {
      const index = held.findIndex((h) => h.method === method);
      if (index < 0) throw new Error(`no held ${method} call`);
      return held.splice(index, 1)[0]!;
    },
  };
}

/** Lets every settled promise's continuations run. */
async function flush() {
  for (let i = 0; i < 20; i += 1) await Promise.resolve();
}

async function setup() {
  const t = heldTransport();
  const client = new BrulionClient(t.transport);
  await useAppStore.getState().bootstrap(client);
  useAppStore.setState({ refreshCoreData: vi.fn().mockResolvedValue(undefined) });
  const pageA = await client.call('page.create', { title: 'Zażółć gęślą jaźń' });
  const pageB = await client.call('page.create', { title: 'Strona B' });
  return { ...t, client, pageA, pageB };
}

const forPage = (pageId: string) => (_method: string, params: Record<string, unknown>) =>
  params.pageId === pageId;

describe('savePageContent and openPage({ line }) against a newer navigation', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('does not put page A back when its save follow-ups resolve after the user opened B', async () => {
    const { hold, releaseAll, held, pageA, pageB } = await setup();
    await useAppStore.getState().openPage(pageA.id);
    useAppStore.setState({
      splitPage: { ...useAppStore.getState().activePage! },
      splitPageId: pageA.id,
    });

    // Let page.write through but hold every follow-up about A.
    hold((method, params) => method !== 'page.write' && params.pageId === pageA.id);
    const save = useAppStore.getState().savePageContent(pageA.id, '- Nowa treść ąćęłńóśźż\n');
    await flush();
    expect(held.some((h) => h.method === 'page.backlinks')).toBe(true);

    hold(() => false);
    await useAppStore.getState().openPage(pageB.id);
    expect(useAppStore.getState().activePage?.id).toBe(pageB.id);

    await releaseAll();
    await save;

    const state = useAppStore.getState();
    expect(state.activePageId).toBe(pageB.id);
    expect(state.activePage?.id).toBe(pageB.id);
    // The split pane that holds A still gets A's saved content.
    expect(state.splitPage?.id).toBe(pageA.id);
    expect(state.splitPage?.content).toContain('Nowa treść ąćęłńóśźż');
  });

  it('does not put page A back when page.write itself resolves after the user opened B', async () => {
    const { hold, releaseAll, pageA, pageB } = await setup();
    await useAppStore.getState().openPage(pageA.id);

    hold((method, params) => method === 'page.write' && params.pageId === pageA.id);
    const save = useAppStore.getState().savePageContent(pageA.id, '- Zmiana w A\n');
    await flush();

    hold(() => false);
    await useAppStore.getState().openPage(pageB.id);
    await releaseAll();
    await save;

    const state = useAppStore.getState();
    expect(state.activePageId).toBe(pageB.id);
    expect(state.activePage?.id).toBe(pageB.id);
  });

  it('updates the active page as before when no newer navigation happened, renamed id included', async () => {
    const { hold, releaseAll, take, aliases, pageA } = await setup();
    await useAppStore.getState().openPage(pageA.id);

    const renamedId = `${pageA.id}-zażółć`;
    aliases.set(renamedId, pageA.id);
    hold((method, params) => method === 'page.write' && params.pageId === pageA.id);
    const save = useAppStore
      .getState()
      .savePageContent(pageA.id, '- Treść ąćęłńóśźż\n', 'Gęślą jaźń ąćęłńóśźż');
    await flush();
    await releaseAll();
    await save;
    let state = useAppStore.getState();
    expect(state.activePageId).toBe(pageA.id);
    expect(state.activePage?.title).toBe('Gęślą jaźń ąćęłńóśźż');
    expect(state.activePage?.content).toContain('Treść ąćęłńóśźż');

    // A title rename that changes the id of the page being shown follows the new id.
    hold((method, params) => method === 'page.write' && params.pageId === pageA.id);
    const renameSave = useAppStore.getState().savePageContent(pageA.id, '- Po zmianie\n');
    await flush();
    hold(() => false);
    await take('page.write').release((answer) => ({
      ...(answer as Record<string, unknown>),
      id: renamedId,
    }));
    await flush();
    await renameSave;
    state = useAppStore.getState();
    expect(state.activePageId).toBe(renamedId);
    expect(state.activePage?.id).toBe(renamedId);
  });

  it('does not set a jump line on page B when A (line 120) resolves after B', async () => {
    const { hold, releaseAll, pageA, pageB } = await setup();
    hold(forPage(pageA.id));
    const openA = useAppStore.getState().openPage(pageA.id, { line: 120 });
    await flush();
    hold(() => false);
    await useAppStore.getState().openPage(pageB.id);
    await releaseAll();
    await openA;

    const state = useAppStore.getState();
    expect(state.activePageId).toBe(pageB.id);
    expect(state.pendingJumpLine).toBeNull();
  });

  it('does not set a jump line on page B when B resolves after A (line 120)', async () => {
    const { hold, releaseAll, pageA, pageB } = await setup();
    hold((_m, params) => params.pageId === pageA.id || params.pageId === pageB.id);
    const openA = useAppStore.getState().openPage(pageA.id, { line: 120 });
    await flush();
    const openB = useAppStore.getState().openPage(pageB.id);
    await flush();
    hold(() => false);
    await releaseAll((h) => h.params.pageId === pageA.id);
    await openA;
    await releaseAll();
    await openB;

    const state = useAppStore.getState();
    expect(state.activePageId).toBe(pageB.id);
    expect(state.pendingJumpLine).toBeNull();
  });

  it('sets the jump line when its own open was not superseded', async () => {
    const { hold, releaseAll, pageA } = await setup();
    hold(forPage(pageA.id));
    const openA = useAppStore.getState().openPage(pageA.id, { line: 120 });
    await flush();
    hold(() => false);
    await releaseAll();
    await openA;

    const state = useAppStore.getState();
    expect(state.activePage?.title).toBe('Zażółć gęślą jaźń');
    expect(state.pendingJumpLine).toEqual({ pageId: pageA.id, line: 120 });
  });

  it('keeps B line 42 when A line 120 resolves last', async () => {
    const { hold, releaseAll, pageA, pageB } = await setup();
    hold((_m, params) => params.pageId === pageA.id || params.pageId === pageB.id);
    const openA = useAppStore.getState().openPage(pageA.id, { line: 120 });
    await flush();
    const openB = useAppStore.getState().openPage(pageB.id, { line: 42 });
    await flush();
    hold(() => false);
    await releaseAll((h) => h.params.pageId === pageB.id);
    await openB;
    await releaseAll();
    await openA;

    expect(useAppStore.getState().pendingJumpLine).toEqual({ pageId: pageB.id, line: 42 });
  });

  it('does not set a jump line after the user moved on to a view without a page', async () => {
    const { hold, releaseAll, pageA } = await setup();
    hold(forPage(pageA.id));
    const openA = useAppStore.getState().openPage(pageA.id, { line: 120 });
    await flush();
    hold(() => false);
    await useAppStore.getState().navigate({ destination: 'tasks' });
    await releaseAll();
    await openA;

    const state = useAppStore.getState();
    expect(state.activeDestination).toBe('tasks');
    expect(state.pendingJumpLine).toBeNull();
  });
});
