import { afterEach, beforeEach, expect, it } from 'vitest';
import {
  buildMinimalSnapshot,
  createNodeWasmHarness,
  describeWithNodeWasm,
  type NodeWasmHarness,
} from '@/test/wasmNodeTransport';
import { useAppStore } from './appStore';

// 2026-12-22T12:00:00Z in Europe/Warsaw (UTC+1).
const FIXED_UTC_MS = Date.UTC(2026, 11, 22, 12, 0, 0);
const FIXED_TZ = 'Europe/Warsaw';

const INITIAL_SNAPSHOT = buildMinimalSnapshot({
  vaultPath: '/brulion-web',
  files: {
    'journals/2026-12-21.md': '- Dzień treningowy w Łodzi.\n',
    'journals/2026-12-22.md': '- Dzisiejszy wpis: Zażółć gęślą jaźń.\n',
  },
});

const PRISTINE = useAppStore.getState();

describeWithNodeWasm('Node brulion-wasm integration: appStore & journal-backed Habits', () => {
  let harness: NodeWasmHarness | undefined;

  beforeEach(async () => {
    harness = await createNodeWasmHarness({
      language: 'pl',
      fixedClockUtcMs: FIXED_UTC_MS,
      fixedClockTz: FIXED_TZ,
      snapshot: INITIAL_SNAPSHOT,
    });
    await useAppStore.getState().bootstrap(harness.client);
  });

  afterEach(() => {
    useAppStore.getState().dispose();
    useAppStore.setState(PRISTINE, true);
    harness?.dispose();
    harness = undefined;
  });

  const requireHarness = (): NodeWasmHarness => {
    if (!harness) throw new Error('NodeWasmHarness not initialized');
    return harness;
  };

  it('creates, toggles, persists journal-backed habit ticks with Polish diacritics, and stays consistent with habits.summary', async () => {
    const h = requireHarness();
    const store = useAppStore.getState;

    // 1. Create a boolean habit with Polish diacritics backed by journal Markdown.
    const created = await store().createHabit({
      name: 'Ćwiczenia poranne ąćęłńóśźż',
      kind: 'boolean',
      scheduleKind: 'daily',
      writeToMarkdown: true,
    });
    expect(created).not.toBeNull();
    const habitId = created!.id;

    // Definition persisted in `.brulion/habits.json` (in snapshot) and reflected in `habits.summary`.
    const snapshotAfterCreate = JSON.parse(h.exportSnapshot()) as {
      files: Record<string, { data: string }>;
    };
    expect(snapshotAfterCreate.files['.brulion/habits.json']?.data).toContain(
      'Ćwiczenia poranne ąćęłńóśźż',
    );

    const initialSummary = await h.client.call('habits.summary', {});
    expect(initialSummary.today).toBe('2026-12-22');
    expect(initialSummary.fileProblem).toBeUndefined();
    const initialHabit = initialSummary.habits.find((item) => item.id === habitId);
    expect(initialHabit).toBeDefined();
    expect(initialHabit?.completedToday).toBe(false);
    expect(initialHabit?.streak).toBe(0);

    // 2. Toggle yesterday and today via appStore — ticks must persist into real journal notes.
    await store().toggleHabit(habitId, '2026-12-21');
    await store().toggleHabit(habitId, '2026-12-22');

    const dec21 = h.readVaultText('journals/2026-12-21.md') ?? '';
    const dec22 = h.readVaultText('journals/2026-12-22.md') ?? '';
    expect(dec21).toContain('Ćwiczenia poranne ąćęłńóśźż');
    expect(dec22).toContain('Ćwiczenia poranne ąćęłńóśźż');

    const summaryAfterTicks = await h.client.call('habits.summary', {});
    const ticked = summaryAfterTicks.habits.find((item) => item.id === habitId);
    expect(ticked?.completedToday).toBe(true);
    expect(ticked?.completedDates).toEqual(expect.arrayContaining(['2026-12-21', '2026-12-22']));
    expect(ticked?.streak).toBeGreaterThanOrEqual(2);
    expect(store().habits.find((item) => item.id === habitId)?.completedToday).toBe(true);

    // 3. Toggling today off removes completion from both summary and journal note.
    await store().toggleHabit(habitId, '2026-12-22');
    const summaryAfterUntick = await h.client.call('habits.summary', {});
    const unticked = summaryAfterUntick.habits.find((item) => item.id === habitId);
    expect(unticked?.completedToday).toBe(false);
    expect(unticked?.completedDates).toContain('2026-12-21');
    expect(unticked?.completedDates).not.toContain('2026-12-22');

    // 4. Reloading after an external edit to the journal file re-syncs habits.summary cleanly.
    const rawToday = h.readVaultText('journals/2026-12-22.md') ?? '';
    h.writeVaultFile(
      'journals/2026-12-22.md',
      `${rawToday.trimEnd()}\n- [x] Ćwiczenia poranne ąćęłńóśźż #habit\n`,
    );
    h.reloadVault();
    await store().loadHabits();
    const afterExternalEdit = store().habits.find((item) => item.id === habitId);
    expect(afterExternalEdit?.completedToday).toBe(true);
  });

  it('logs numeric habits, updates names, deletes cleanly, and resets via resetSnapshot', async () => {
    const h = requireHarness();
    const store = useAppStore.getState;

    const water = await store().createHabit({
      name: 'Woda źródlana',
      kind: 'numeric',
      scheduleKind: 'daily',
      targetValue: 2000,
      unit: 'ml',
      writeToMarkdown: true,
    });
    expect(water).not.toBeNull();
    const waterId = water!.id;

    const logged = await h.client.call('habits.log', {
      habitId: waterId,
      date: '2026-12-22',
      state: 'done',
      value: 2250,
    });
    expect(logged.habit.completedToday).toBe(true);
    expect(logged.habit.todayValue).toBe(2250);
    expect(logged.habit.valuesByDate['2026-12-22']).toBe(2250);
    expect(h.readVaultText('journals/2026-12-22.md')).toContain('Woda źródlana');

    const renamed = await store().updateHabit({
      habitId: waterId,
      name: 'Nawodnienie — Łódź',
    });
    expect(renamed?.name).toContain('Nawodnienie — Łódź');

    const deleted = await store().deleteHabit(waterId);
    expect(deleted).toBe(true);
    expect((await h.client.call('habits.summary', {})).habits.some((x) => x.id === waterId)).toBe(
      false,
    );

    h.resetSnapshot(INITIAL_SNAPSHOT, { utcMs: FIXED_UTC_MS, tzIana: FIXED_TZ });
    const resetSnap = JSON.parse(h.exportSnapshot()) as { files: Record<string, unknown> };
    expect(resetSnap.files['.brulion/habits.json']).toBeUndefined();
    expect((await h.client.call('habits.summary', {})).habits).toEqual([]);
  });
});
