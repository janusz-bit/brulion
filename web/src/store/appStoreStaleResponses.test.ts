import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type AgentsListResult,
  type RpcTransport,
  type SearchQueryResult,
  type ShellEvent,
  type TaskFilter,
  type TasksListResult,
} from '@/rpc';
import { useAppStore } from './appStore';

/**
 * Answers of `search.query`, `tasks.list` and `tasks.toggle` held back until a test settles them,
 * so a test chooses the order in which concurrent requests come back.
 */
interface Pending {
  method: string;
  params: Record<string, unknown>;
  resolve: (value: unknown) => void;
  reject: (error: unknown) => void;
}

const GATED = new Set(['search.query', 'tasks.list', 'tasks.toggle']);

function gatedTransport(gatedMethods: ReadonlySet<string> = GATED) {
  const base = createMockTransport();
  const pending: Pending[] = [];
  let gate = false;
  const listeners = new Set<(event: ShellEvent) => void>();
  const transport: RpcTransport = {
    kind: base.kind,
    call: ((method: string, params: Record<string, unknown>) => {
      if (!gate || !gatedMethods.has(method)) {
        return (base.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
      }
      return new Promise<unknown>((resolve, reject) => {
        pending.push({ method, params, resolve, reject });
      });
    }) as RpcTransport['call'],
    subscribe(listener) {
      listeners.add(listener);
      const off = base.subscribe(listener);
      return () => {
        listeners.delete(listener);
        off();
      };
    },
    dispose: base.dispose,
  };
  return {
    transport,
    pending,
    enable: () => {
      gate = true;
    },
    emit(event: ShellEvent) {
      for (const listener of listeners) listener(event);
    },
    take(method: string, match: (params: Record<string, unknown>) => boolean): Pending {
      const index = pending.findIndex((p) => p.method === method && match(p.params));
      if (index < 0) throw new Error(`no pending ${method} call matches`);
      return pending.splice(index, 1)[0]!;
    },
  };
}

function searchAnswer(query: string): SearchQueryResult {
  return {
    query,
    total: 1,
    explain: `explain:${query}`,
    results: [
      {
        id: `hit-${query}`,
        kind: 'page',
        pageId: `page-${query}`,
        pageTitle: `Wynik ${query}`,
        folderName: 'Notatki',
        snippet: query,
        matchedTerms: [query],
        tags: [],
        extraMatches: 0,
      },
    ],
  };
}

function tasksAnswer(filter: TaskFilter, title = `Zadanie ${filter}`): TasksListResult {
  return {
    availablePages: [],
    availableTags: [`tag-${filter}`],
    counts: { all: 1, done: 0, open: 1, overdue: 0, reminder: 0, today: 1 },
    queryText: `filter:${filter}`,
    sections: [
      {
        key: 'today',
        label: filter,
        items: [
          {
            id: `task-${filter}`,
            done: false,
            pageId: 'page-1',
            pageTitle: 'Strona',
            section: 'today',
            status: 'todo',
            tags: [],
            text: title,
          },
        ],
      },
    ],
  };
}

const byQuery = (query: string) => (params: Record<string, unknown>) => params.query === query;
const byFilter = (filter: TaskFilter) => (params: Record<string, unknown>) =>
  params.filter === filter;

/** Lets every settled promise's continuations run. */
async function flush() {
  for (let i = 0; i < 10; i += 1) await Promise.resolve();
}

const realRefreshCoreData = useAppStore.getState().refreshCoreData;

async function setup() {
  const gated = gatedTransport();
  const client = new BrulionClient(gated.transport);
  await useAppStore.getState().bootstrap(client);
  // Keep the core refresh after a toggle out of the picture.
  useAppStore.setState({ refreshCoreData: vi.fn().mockResolvedValue(undefined) });
  gated.enable();
  return gated;
}

function assertTasksDescribe(filter: TaskFilter) {
  const state = useAppStore.getState();
  expect(state.taskFilter).toBe(filter);
  expect(state.taskListParams.filter).toBe(filter);
  expect(state.taskQueryText).toBe(`filter:${filter}`);
  expect(state.taskSections[0]?.label).toBe(filter);
  expect(state.taskAvailableTags).toEqual([`tag-${filter}`]);
}

describe('stale search.query and tasks.list answers', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  describe('runSearch', () => {
    it('keeps the newer query results when the older query answers last', async () => {
      const gated = await setup();
      const ab = useAppStore.getState().runSearch('ab');
      const abc = useAppStore.getState().runSearch('abc');
      gated.take('search.query', byQuery('abc')).resolve(searchAnswer('abc'));
      await abc;
      gated.take('search.query', byQuery('ab')).resolve(searchAnswer('ab'));
      await ab;

      const state = useAppStore.getState();
      expect(state.searchQuery).toBe('abc');
      expect(state.searchResults.map((r) => r.id)).toEqual(['hit-abc']);
      expect(state.searchExplain).toBe('explain:abc');
    });

    it('keeps a cleared query cleared when an earlier query answers afterwards', async () => {
      const gated = await setup();
      const first = useAppStore.getState().runSearch('zażółć');
      await useAppStore.getState().runSearch('');
      expect(useAppStore.getState().searchResults).toEqual([]);

      gated.take('search.query', byQuery('zażółć')).resolve(searchAnswer('zażółć'));
      await first;

      const state = useAppStore.getState();
      expect(state.searchQuery).toBe('');
      expect(state.searchResults).toEqual([]);
      expect(state.searchExplain).toBeNull();
      expect(state.searchAttachmentsPending).toBe(0);
    });

    it('treats a whitespace-only query as a clear that invalidates earlier queries', async () => {
      const gated = await setup();
      const first = useAppStore.getState().runSearch('ąćęłńóśźż');
      await useAppStore.getState().runSearch('   ');
      // No request goes out for whitespace.
      expect(gated.pending.filter((p) => p.method === 'search.query')).toHaveLength(1);

      gated.take('search.query', byQuery('ąćęłńóśźż')).resolve(searchAnswer('ąćęłńóśźż'));
      await first;

      const state = useAppStore.getState();
      expect(state.searchQuery).toBe('   ');
      expect(state.searchResults).toEqual([]);
    });

    it('ignores an older query that fails after a newer one succeeded', async () => {
      const gated = await setup();
      const ab = useAppStore.getState().runSearch('zażółć gęślą');
      const abc = useAppStore.getState().runSearch('zażółć gęślą jaźń');
      gated
        .take('search.query', byQuery('zażółć gęślą jaźń'))
        .resolve(searchAnswer('zażółć gęślą jaźń'));
      await abc;
      gated.take('search.query', byQuery('zażółć gęślą')).reject(new Error('index busy'));

      // A superseded request neither throws at its caller nor changes the results.
      await expect(ab).resolves.toBeUndefined();
      const state = useAppStore.getState();
      expect(state.searchQuery).toBe('zażółć gęślą jaźń');
      expect(state.searchResults.map((r) => r.id)).toEqual(['hit-zażółć gęślą jaźń']);
    });

    it('still reports the failure of the latest query to its caller', async () => {
      const gated = await setup();
      const run = useAppStore.getState().runSearch('jaźń');
      gated.take('search.query', byQuery('jaźń')).reject(new Error('index busy'));
      await expect(run).rejects.toThrow('index busy');
    });

    it('leaves the state alone while the latest query is still on its way', async () => {
      const gated = await setup();
      useAppStore.setState({ searchResults: [] });
      const ab = useAppStore.getState().runSearch('ab');
      const abc = useAppStore.getState().runSearch('abc');
      gated.take('search.query', byQuery('ab')).resolve(searchAnswer('ab'));
      await ab;

      // The first answer came back but the second is pending: nothing of 'ab' shows up.
      let state = useAppStore.getState();
      expect(state.searchQuery).toBe('abc');
      expect(state.searchResults).toEqual([]);

      gated.take('search.query', byQuery('abc')).resolve(searchAnswer('abc'));
      await abc;
      state = useAppStore.getState();
      expect(state.searchResults.map((r) => r.id)).toEqual(['hit-abc']);
    });

    it('applies only the last of three queries answering out of order', async () => {
      const gated = await setup();
      const runs = ['a', 'ab', 'abc'].map((q) => useAppStore.getState().runSearch(q));
      for (const q of ['abc', 'a', 'ab']) {
        gated.take('search.query', byQuery(q)).resolve(searchAnswer(q));
        await flush();
        // 'abc' answers first; the older answers after it change nothing.
        expect(useAppStore.getState().searchResults.map((r) => r.id)).toEqual(['hit-abc']);
      }
      await Promise.all(runs);
      expect(useAppStore.getState().searchQuery).toBe('abc');
      expect(useAppStore.getState().searchResults.map((r) => r.id)).toEqual(['hit-abc']);
    });
  });

  describe('loadTasks', () => {
    it('keeps the newer filter, params and sections when the older filter answers last', async () => {
      const gated = await setup();
      const today = useAppStore.getState().loadTasks('today');
      const all = useAppStore.getState().loadTasks('all');
      gated.take('tasks.list', byFilter('all')).resolve(tasksAnswer('all'));
      await all;
      gated.take('tasks.list', byFilter('today')).resolve(tasksAnswer('today'));
      await today;

      assertTasksDescribe('all');
    });

    it('shows the requested filter at once, before the list answers', async () => {
      const gated = await setup();
      const run = useAppStore.getState().loadTasks('overdue', 'zażółć');
      expect(useAppStore.getState().taskFilter).toBe('overdue');
      expect(useAppStore.getState().taskListParams).toMatchObject({
        filter: 'overdue',
        query: 'zażółć',
      });
      gated.take('tasks.list', byFilter('overdue')).resolve(tasksAnswer('overdue', 'ąćęłńóśźż'));
      await run;
      assertTasksDescribe('overdue');
      expect(useAppStore.getState().taskSections[0]?.items[0]?.text).toBe('ąćęłńóśźż');
    });

    it('builds the next params on the newest requested ones, not on stale ones', async () => {
      const gated = await setup();
      const first = useAppStore.getState().loadTasks('today', 'gęślą');
      const second = useAppStore.getState().loadTasks('all');
      // The second request kept the query of the first one, which was requested before it.
      expect(gated.take('tasks.list', byFilter('all')).params).toMatchObject({
        filter: 'all',
        query: 'gęślą',
      });
      gated.take('tasks.list', byFilter('today')).resolve(tasksAnswer('today'));
      await first;
      expect(useAppStore.getState().taskFilter).toBe('all');
      void second;
    });

    it('ignores an older filter that fails after a newer one succeeded', async () => {
      const gated = await setup();
      const today = useAppStore.getState().loadTasks('today');
      const all = useAppStore.getState().loadTasks('all');
      gated.take('tasks.list', byFilter('all')).resolve(tasksAnswer('all'));
      await all;
      gated.take('tasks.list', byFilter('today')).reject(new Error('vault locked'));
      await expect(today).resolves.toBeUndefined();
      assertTasksDescribe('all');
    });

    it('still reports the failure of the latest load to its caller', async () => {
      const gated = await setup();
      const run = useAppStore.getState().loadTasks('done');
      gated.take('tasks.list', byFilter('done')).reject(new Error('vault locked'));
      await expect(run).rejects.toThrow('vault locked');
    });

    it('keeps the latest of three filters answering in reverse order', async () => {
      const gated = await setup();
      const runs = (['today', 'overdue', 'all'] as TaskFilter[]).map((f) =>
        useAppStore.getState().loadTasks(f),
      );
      for (const f of ['all', 'overdue', 'today'] as TaskFilter[]) {
        gated.take('tasks.list', byFilter(f)).resolve(tasksAnswer(f));
        await flush();
        assertTasksDescribe('all');
      }
      await Promise.all(runs);
      assertTasksDescribe('all');
    });
  });

  describe('toggleTask', () => {
    it('lists with the filter chosen while the toggle was on its way', async () => {
      const gated = await setup();
      const firstLoad = useAppStore.getState().loadTasks('today');
      gated.take('tasks.list', byFilter('today')).resolve(tasksAnswer('today'));
      await firstLoad;

      const toggle = useAppStore.getState().toggleTask('task-today', true);
      const switchLoad = useAppStore.getState().loadTasks('all');
      gated.take('tasks.list', byFilter('all')).resolve(tasksAnswer('all'));
      await switchLoad;

      gated.take('tasks.toggle', () => true).resolve({});
      await flush();
      const relist = gated.pending.filter((p) => p.method === 'tasks.list');
      expect(relist.map((p) => p.params.filter)).toEqual(['all']);
      gated.take('tasks.list', byFilter('all')).resolve(tasksAnswer('all', 'zażółć'));
      await toggle;

      assertTasksDescribe('all');
      expect(useAppStore.getState().taskSections[0]?.items[0]?.text).toBe('zażółć');
    });

    it('lets a filter chosen after the toggle win over the toggle’s own list', async () => {
      const gated = await setup();
      const firstLoad = useAppStore.getState().loadTasks('today');
      gated.take('tasks.list', byFilter('today')).resolve(tasksAnswer('today'));
      await firstLoad;

      const toggle = useAppStore.getState().toggleTask('task-today');
      gated.take('tasks.toggle', () => true).resolve({});
      await flush();
      // The toggle's own list is on its way; the user switches to another filter.
      const switchLoad = useAppStore.getState().loadTasks('done');
      gated.take('tasks.list', byFilter('done')).resolve(tasksAnswer('done'));
      await switchLoad;
      gated.take('tasks.list', byFilter('today')).resolve(tasksAnswer('today'));
      await toggle;

      assertTasksDescribe('done');
    });
  });

  describe('agents.list', () => {
    const agentsAnswer = (...texts: string[]): AgentsListResult => ({
      threads: [
        {
          id: 'watek-1',
          title: 'Przelicznik',
          project: 'pantry',
          model: 'Bench Agent',
          mode: 'build',
          state: 'idle',
          updatedAgo: '10:00',
          updatedAtMs: 1_765_000_000_000,
          unread: false,
          changedFilesCount: 0,
          messages: texts.map((text, index) => ({
            id: `m-${index}`,
            role: index % 2 === 0 ? ('user' as const) : ('assistant' as const),
            text,
            timestamp: '10:00',
          })),
        },
      ],
      devices: [],
      waitingCount: 0,
      runningCount: 0,
    });
    const shownTexts = () =>
      useAppStore.getState().agentThreads[0]?.messages.map((msg) => msg.text);
    const statusEvent: ShellEvent = {
      type: 'agent.status',
      threadId: 'watek-1',
      state: 'idle',
      waitingCount: 0,
      runningCount: 0,
    };

    async function setupAgents() {
      useAppStore.setState({ refreshCoreData: realRefreshCoreData });
      const gated = gatedTransport(new Set(['agents.list']));
      await useAppStore.getState().bootstrap(new BrulionClient(gated.transport));
      gated.enable();
      return gated;
    }

    it('keeps an answer recorded while the whole notebook was being read again', async () => {
      const gated = await setupAgents();
      const refresh = useAppStore.getState().refreshCoreData();
      await flush();
      const early = gated.take('agents.list', () => true);
      gated.emit(statusEvent);
      gated.take('agents.list', () => true).resolve(agentsAnswer('Zażółć?', 'Gęślą jaźń.'));
      await flush();
      expect(shownTexts()).toEqual(['Zażółć?', 'Gęślą jaźń.']);

      early.resolve(agentsAnswer('Zażółć?'));
      await refresh;

      expect(shownTexts()).toEqual(['Zażółć?', 'Gęślą jaźń.']);
    });

    it('keeps the later of two lists when the earlier one answers last', async () => {
      const gated = await setupAgents();
      gated.emit(statusEvent);
      const early = gated.take('agents.list', () => true);
      gated.emit(statusEvent);
      gated.take('agents.list', () => true).resolve(agentsAnswer('Zażółć?', 'Gęślą jaźń.'));
      await flush();
      early.resolve(agentsAnswer('Zażółć?'));
      await flush();

      expect(shownTexts()).toEqual(['Zażółć?', 'Gęślą jaźń.']);
    });

    it('shows an earlier list while a later one is on its way, and after that one failed', async () => {
      const gated = await setupAgents();
      gated.emit(statusEvent);
      const early = gated.take('agents.list', () => true);
      gated.emit(statusEvent);
      const later = gated.take('agents.list', () => true);
      later.reject(new Error('zajęte'));
      await flush();
      early.resolve(agentsAnswer('Zażółć?'));
      await flush();

      expect(shownTexts()).toEqual(['Zażółć?']);
    });
  });
});
