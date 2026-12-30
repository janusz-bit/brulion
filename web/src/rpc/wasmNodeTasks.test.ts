import { afterEach, beforeEach, expect, it } from 'vitest';
import {
  buildMinimalSnapshot,
  createNodeWasmHarness,
  describeWithNodeWasm,
  type NodeWasmHarness,
} from '@/test/wasmNodeTransport';

// 2026-12-22T12:00:00Z in Europe/Warsaw (UTC+1).
const FIXED_UTC_MS = Date.UTC(2026, 11, 22, 12, 0, 0);
const FIXED_TZ = 'Europe/Warsaw';

const INITIAL_SNAPSHOT = buildMinimalSnapshot({
  vaultPath: '/brulion-web',
  files: {
    'Praca/Plan.md': [
      '# Plan tygodnia',
      '- [ ] Zaległy raport ąćęłńóśźż 📅 2026-12-20 #praca',
      '- [ ] Spotkanie w Łodzi 📅 2026-12-22 ⏫ #praca',
      '- [ ] Kupić książki ⏳ 2026-12-25 📅 2026-12-28 #dom',
      '- [x] Zakończone zadanie żółć ✅ 2026-12-21 #dom',
      '',
    ].join('\n'),
    'journals/2026-12-22.md': '- Notatka dzienna bez zadań.\n',
  },
});

describeWithNodeWasm('Node brulion-wasm integration: Tasks extraction, toggling & filtering', () => {
  let harness: NodeWasmHarness | undefined;

  beforeEach(async () => {
    harness = await createNodeWasmHarness({
      language: 'pl',
      fixedClockUtcMs: FIXED_UTC_MS,
      fixedClockTz: FIXED_TZ,
      snapshot: INITIAL_SNAPSHOT,
    });
  });

  afterEach(() => {
    harness?.dispose();
    harness = undefined;
  });

  const requireHarness = (): NodeWasmHarness => {
    if (!harness) throw new Error('NodeWasmHarness not initialized');
    return harness;
  };

  const flattenTasks = (res: {
    sections: Array<{
      items: Array<{
        id: string;
        text: string;
        done: boolean;
        dueDate?: string;
        scheduledDate?: string;
        priority?: string;
      }>;
    }>;
  }) => res.sections.flatMap((s) => s.items);

  it('extracts tasks from real Markdown and filters by overdue, today, done, tags, priority, and Polish query', async () => {
    const h = requireHarness();

    const all = await h.client.call('tasks.list', { filter: 'all' });
    const allTasks = flattenTasks(all);
    expect(allTasks.length).toBeGreaterThanOrEqual(3);
    expect(all.counts.overdue).toBe(1);
    expect(all.counts.today).toBe(1);
    expect(all.counts.done).toBe(1);

    const overdue = await h.client.call('tasks.list', { filter: 'overdue' });
    expect(flattenTasks(overdue).map((t) => t.text)).toEqual([
      expect.stringContaining('Zaległy raport ąćęłńóśźż'),
    ]);

    const today = await h.client.call('tasks.list', { filter: 'today' });
    const todayTasks = flattenTasks(today);
    expect(todayTasks).toHaveLength(1);
    expect(todayTasks[0]?.text).toContain('Spotkanie w Łodzi');
    expect(todayTasks[0]?.priority).toBe('high');

    const done = await h.client.call('tasks.list', { filter: 'done' });
    expect(flattenTasks(done).map((t) => t.text)).toEqual([
      expect.stringContaining('Zakończone zadanie żółć'),
    ]);

    // Filter by tag and Polish UTF-8 query.
    const byTag = await h.client.call('tasks.list', { filter: 'all', tags: ['praca'] });
    expect(flattenTasks(byTag)).toHaveLength(2);

    const byQuery = await h.client.call('tasks.list', { filter: 'all', query: 'książki' });
    const scheduledTasks = flattenTasks(byQuery);
    expect(scheduledTasks).toHaveLength(1);
    expect(scheduledTasks[0]?.dueDate).toBe('2026-12-28');
    expect(scheduledTasks[0]?.scheduledDate).toBe('2026-12-25');
  });

  it('adds, toggles DONE/TODO, updates scheduled/due/priority in MemFs, and persists saved queries', async () => {
    const h = requireHarness();

    // 1. Add a new task to today's journal with due date and high priority.
    const added = await h.client.call('tasks.add', {
      text: 'Wysłać paczkę do Gdańska ąćęłńóśźż',
      journalDate: '2026-12-22',
      due: '2026-12-22',
      priority: 'high',
    });
    expect(added.task.done).toBe(false);
    expect(added.counts.today).toBe(2);
    expect(h.readVaultText('journals/2026-12-22.md')).toContain(
      'Wysłać paczkę do Gdańska ąćęłńóśźż',
    );

    // 2. Update scheduled date and deadline directly on the Markdown line.
    const updated = await h.client.call('tasks.update', {
      taskId: added.task.id,
      scheduled: '2026-12-24',
      due: '2026-12-26',
      priority: 'medium',
    });
    expect(updated.task.scheduledDate).toBe('2026-12-24');
    expect(updated.task.dueDate).toBe('2026-12-26');
    const afterUpdateMd = h.readVaultText('journals/2026-12-22.md') ?? '';
    expect(afterUpdateMd).toContain('2026-12-24');
    expect(afterUpdateMd).toContain('2026-12-26');

    // 3. Toggle task DONE -> writes `[x]` to MemFs and updates counts; toggling back restores `[ ]`.
    const toggledDone = await h.client.call('tasks.toggle', {
      taskId: updated.task.id,
      done: true,
    });
    expect(toggledDone.task.done).toBe(true);
    expect(toggledDone.counts.done).toBe(2);
    expect(h.readVaultText('journals/2026-12-22.md')).toMatch(
      /-\s*\[x\]\s+.*Wysłać paczkę do Gdańska ąćęłńóśźż/,
    );

    const toggledBack = await h.client.call('tasks.toggle', {
      taskId: toggledDone.task.id,
      done: false,
    });
    expect(toggledBack.task.done).toBe(false);
    expect(toggledBack.counts.done).toBe(1);
    expect(h.readVaultText('journals/2026-12-22.md')).toMatch(
      /-\s*\[ \]\s+.*Wysłać paczkę do Gdańska ąćęłńóśźż/,
    );

    // 4. Saved task queries round-trip cleanly.
    const saved = await h.client.call('tasks.saveQuery', {
      name: 'Pilne w Łodzi',
      queryText: 'status:open priority:high',
    });
    const createdQuery = saved.queries.find((q) => q.name === 'Pilne w Łodzi');
    expect(createdQuery).toBeDefined();

    const listedQueries = await h.client.call('tasks.savedQueries', {});
    expect(listedQueries.queries.some((q) => q.id === createdQuery!.id)).toBe(true);

    await h.client.call('tasks.deleteQuery', { id: createdQuery!.id });
    const afterDelete = await h.client.call('tasks.savedQueries', {});
    expect(afterDelete.queries.some((q) => q.id === createdQuery!.id)).toBe(false);
  });
});
