import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

/** What the first paint needs: these are awaited before `ready`. */
const CRITICAL = [
  'app.bootstrap',
  'tabs.state',
  'settings.get',
  'lock.status',
  'layout.get',
  'journal.list',
  'tree.list',
] as const;

/** Whole-notebook data of the views that are not the first one: hydrated after `ready`. */
const DEFERRED = [
  'graph.data',
  'calendar.range',
  'backups.list',
  'flashcards.due',
  'attachments.list',
  'tasks.list',
] as const;

/**
 * The mock notebook behind a transport whose calls of chosen methods wait until the test lets
 * them go (or answer with a different value), as a slow shell would.
 */
function gatedTransport(held: readonly string[]) {
  const base = createMockTransport({ language: 'pl' });
  const gates = new Map<string, Array<() => void>>();
  const calls: string[] = [];
  const holding = new Set<string>(held);
  /** Replaces the result of the next call of a method (once). */
  const replace = new Map<string, (real: unknown) => unknown>();
  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push(method);
      const swap = replace.get(method);
      if (swap) replace.delete(method);
      if (holding.has(method)) {
        await new Promise<void>((resolve) => {
          const list = gates.get(method) ?? [];
          list.push(resolve);
          gates.set(method, list);
        });
      }
      const real = await base.call(method, params);
      return (swap ? swap(real) : real) as RpcResult<M>;
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  return {
    transport,
    direct: base,
    calls,
    stopHolding: (method: string) => holding.delete(method),
    release: (method?: string) => {
      if (method) holding.delete(method);
      else holding.clear();
      for (const [name, list] of gates) {
        if (method && name !== method) continue;
        gates.delete(name);
        for (const open of list) open();
      }
    },
    waiting: (method: string) => (gates.get(method) ?? []).length,
    replaceNext: (method: string, swap: (real: unknown) => unknown) => replace.set(method, swap),
  };
}

const store = () => useAppStore.getState();

async function until(check: () => boolean, what: string) {
  for (let i = 0; i < 400; i += 1) {
    if (check()) return;
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
  throw new Error(`${what}: not within two seconds`);
}

describe('bootstrap in two phases', () => {
  afterEach(() => {
    useAppStore.getState().dispose();
  });

  it('is ready on the first-paint calls while the whole-notebook data is still on its way', async () => {
    const shell = gatedTransport(DEFERRED);
    const client = new BrulionClient(shell.transport);
    const started = store().bootstrap(client);

    await until(() => store().ready, 'ready');

    // The first view is drawn …
    expect(store().journalDays.length).toBeGreaterThan(0);
    expect(store().tree).not.toBeNull();
    expect(store().tabs.length).toBeGreaterThan(0);
    expect(store().settings).not.toBeNull();
    expect(store().error).toBeNull();
    for (const method of CRITICAL) expect(shell.calls).toContain(method);
    // … while the other views' data has been asked for and has not come back yet.
    await until(
      () => DEFERRED.every((method) => shell.waiting(method) > 0),
      'deferred calls issued',
    );
    expect(store().graph.nodes).toEqual([]);
    expect(store().calendarItems).toEqual([]);
    expect(store().taskSections).toEqual([]);
    expect(store().attachments).toEqual([]);
    expect(store().backupsInfo).toBeNull();
    expect(store().flashcards).toEqual([]);

    shell.release();
    await started;

    // Hydration fills the store afterwards, with what the shell answered.
    expect(store().graph).toEqual(await shell.direct.call('graph.data', {}));
    expect(store().taskSections).toEqual(
      (await shell.direct.call('tasks.list', { filter: 'all' })).sections,
    );
    expect(store().attachments).toEqual(
      (await shell.direct.call('attachments.list', { kind: 'all' })).items,
    );
    expect(store().backupsInfo).toEqual(await shell.direct.call('backups.list', {}));
    expect(store().calendarItems.length).toBeGreaterThan(0);
    expect(store().calendarRange).not.toBeNull();
    expect(store().commands.length).toBeGreaterThan(0);
    expect(store().extensions.length).toBeGreaterThan(0);
    expect(store().ready).toBe(true);
  });

  it('asks for the attachment index first in the second phase and says when it has answered', async () => {
    const shell = gatedTransport(['attachments.list']);
    const client = new BrulionClient(shell.transport);
    const started = store().bootstrap(client);
    await until(() => store().ready && shell.waiting('attachments.list') > 0, 'attachments held');

    expect(store().attachmentsHydrated).toBe(false);
    const readyAt = shell.calls.indexOf('attachments.list');
    // Nothing of the second phase is asked before the attachment index.
    const later = ['commands.list', 'tasks.list', 'sync.status', 'agents.list', 'tags.list'];
    for (const method of later) {
      const at = shell.calls.indexOf(method);
      if (at >= 0) expect(at).toBeGreaterThan(readyAt);
    }

    shell.release('attachments.list');
    await until(() => store().attachmentsHydrated, 'attachments hydrated');
    expect(store().attachments).toEqual(
      (await shell.direct.call('attachments.list', { kind: 'all' })).items,
    );
    await started;
  });

  it('counts a failed attachment index as hydrated, so a missing file shows its error', async () => {
    const shell = gatedTransport(['attachments.list']);
    shell.replaceNext('attachments.list', () => {
      throw new Error('Brak dostępu do załączników — ąćęłńóśźż');
    });
    const client = new BrulionClient(shell.transport);
    const started = store().bootstrap(client);
    await until(() => store().ready && shell.waiting('attachments.list') > 0, 'attachments held');
    expect(store().attachmentsHydrated).toBe(false);
    shell.release('attachments.list');
    await started;
    expect(store().attachmentsHydrated).toBe(true);
    expect(store().attachments).toEqual([]);
  });

  it('keeps the views that are not first out of the first-paint calls', async () => {
    const shell = gatedTransport(DEFERRED);
    const client = new BrulionClient(shell.transport);
    let askedWhenReady: string[] | null = null;
    const stop = useAppStore.subscribe((state) => {
      if (state.ready && !askedWhenReady) askedWhenReady = [...shell.calls];
    });
    const started = store().bootstrap(client);
    await until(() => store().ready, 'ready');
    stop();
    // What was asked when the app became ready is the critical list and nothing of the rest.
    expect(askedWhenReady).not.toBeNull();
    for (const method of DEFERRED) expect(askedWhenReady).not.toContain(method);
    expect(askedWhenReady).not.toContain('commands.list');
    expect(askedWhenReady).not.toContain('tags.list');
    shell.release();
    await started;
  });

  it('ignores the hydration of an earlier bootstrap that answers after a later one', async () => {
    const shell = gatedTransport(['tasks.list']);
    const client = new BrulionClient(shell.transport);
    // The first start's task list is slow, and (as an old answer) is not what the shell holds now.
    shell.replaceNext('tasks.list', (real) => ({
      ...(real as RpcResult<'tasks.list'>),
      sections: [],
      counts: { ...(real as RpcResult<'tasks.list'>).counts, all: 999 },
    }));
    const first = store().bootstrap(client);
    await until(() => store().ready && shell.waiting('tasks.list') === 1, 'first start held');

    shell.stopHolding('tasks.list');
    await store().bootstrap(client);
    const fresh = await shell.direct.call('tasks.list', { filter: 'all' });
    expect(store().taskSections).toEqual(fresh.sections);
    expect(fresh.sections.length).toBeGreaterThan(0);

    shell.release('tasks.list');
    await first;
    // The stale answer found a newer start in charge and did nothing.
    expect(store().taskSections).toEqual(fresh.sections);
    expect(store().taskCounts.all).not.toBe(999);
  });

  it('ignores the hydration of a notebook that was left before it answered', async () => {
    const shell = gatedTransport(DEFERRED);
    const client = new BrulionClient(shell.transport);
    const started = store().bootstrap(client);
    await until(
      () => store().ready && DEFERRED.every((method) => shell.waiting(method) > 0),
      'deferred calls held',
    );

    useAppStore.setState({ vaultPath: '/somewhere/else' });
    shell.release();
    await started;

    expect(store().vaultPath).toBe('/somewhere/else');
    // None of the old notebook's answers landed in the other one.
    expect(store().graph.nodes).toEqual([]);
    expect(store().taskSections).toEqual([]);
    expect(store().attachments).toEqual([]);
    expect(store().calendarItems).toEqual([]);
  });
});

describe('scheduleIdlePreload', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.resetModules();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  async function setup(count: number, warm: number[] = []) {
    const mod = await import('@/shell/lazyShell');
    const loads: number[] = [];
    for (let i = 0; i < count; i += 1) {
      mod.lazyWithPreload(
        () => {
          loads.push(i);
          return Promise.resolve({ default: () => null });
        },
        warm.includes(i) ? { warm: true } : undefined,
      );
    }
    return { mod, loads };
  }

  it('loads the chunks one after another instead of all at once', async () => {
    const { mod, loads } = await setup(12);
    const cancel = mod.scheduleIdlePreload(1200);

    await vi.advanceTimersByTimeAsync(1199);
    expect(loads).toHaveLength(0);

    await vi.advanceTimersByTimeAsync(1);
    // The first slice warms at most one chunk — never the whole set.
    expect(loads.length).toBeGreaterThan(0);
    expect(loads.length).toBeLessThan(12);
    const afterFirstSlice = loads.length;

    await vi.advanceTimersByTimeAsync(60);
    expect(loads.length).toBeLessThan(12);
    expect(loads.length).toBeGreaterThanOrEqual(afterFirstSlice);

    await vi.advanceTimersByTimeAsync(20_000);
    expect(loads).toHaveLength(12);
    expect([...loads].sort((a, b) => a - b)).toEqual(Array.from({ length: 12 }, (_, i) => i));
    cancel();
  });

  it('warms only the bottom-bar chunks in the gentle mode of a phone', async () => {
    const { mod, loads } = await setup(10, [2, 5, 7]);
    mod.scheduleIdlePreload(1200, { gentle: true });
    await vi.advanceTimersByTimeAsync(30_000);
    expect([...loads].sort((a, b) => a - b)).toEqual([2, 5, 7]);
  });

  it('stops warming when cancelled', async () => {
    const { mod, loads } = await setup(12);
    const cancel = mod.scheduleIdlePreload(100);
    await vi.advanceTimersByTimeAsync(100);
    const before = loads.length;
    cancel();
    await vi.advanceTimersByTimeAsync(30_000);
    expect(loads.length).toBe(before);
  });
});

describe('deferStartupSync', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('keeps an Android bridge sync out of the first frames and lets effect cleanup cancel it', async () => {
    const { deferStartupSync } = await import('@/shell/AndroidPlatformBridge');
    const ran = vi.fn();
    const cancel = deferStartupSync(ran);
    expect(ran).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(10);
    expect(ran).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(5_000);
    expect(ran).toHaveBeenCalledTimes(1);
    cancel();

    const cancelled = vi.fn();
    deferStartupSync(cancelled)();
    await vi.advanceTimersByTimeAsync(5_000);
    expect(cancelled).not.toHaveBeenCalled();
  });
});
