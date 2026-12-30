import { afterEach, beforeEach, expect, it } from 'vitest';
import {
  buildMinimalSnapshot,
  createNodeWasmHarness,
  describeWithNodeWasm,
  type NodeWasmHarness,
} from '@/test/wasmNodeTransport';

// 2026-12-22T12:00:00Z in Europe/Warsaw (UTC+1).
const FIXED_UTC_MS = Date.UTC(2026, 11, 22, 12, 0, 0);
const NEXT_DAY_UTC_MS = Date.UTC(2026, 11, 23, 12, 0, 0);
const FIXED_TZ = 'Europe/Warsaw';

const INITIAL_SNAPSHOT = buildMinimalSnapshot({
  vaultPath: '/brulion-web',
  files: {
    'journals/2026-12-20.md': '- Starszy wpis z niedzieli: żółć i łąka.\n',
    'journals/2026-12-21.md': '- Wczorajszy wpis: Zażółć gęślą jaźń ąćęłńóśźż.\n',
    'journals/2026-12-22.md': [
      '- Dzisiejszy poranek w Łodzi.',
      '- [ ] Sprawdzić notatki dzienne 📅 2026-12-22 ⏰ 2026-12-22 14:30',
      '',
    ].join('\n'),
  },
});

describeWithNodeWasm('Node brulion-wasm integration: Journal & daily notes', () => {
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

  it('lists journal days deterministically under fixed clock, paginates beforeDate, and shifts today on clock advance', async () => {
    const h = requireHarness();

    const list = await h.client.call('journal.list', { limit: 10 });
    expect(list.totalDaysWithNotes).toBeGreaterThanOrEqual(3);

    const todayDay = list.days.find((d) => d.date === '2026-12-22');
    expect(todayDay).toBeDefined();
    expect(todayDay?.isToday).toBe(true);
    expect(todayDay?.blocks.some((b) => b.text.includes('Dzisiejszy poranek w Łodzi.'))).toBe(true);

    const yesterday = list.days.find((d) => d.date === '2026-12-21');
    expect(yesterday?.isToday).toBe(false);
    expect(yesterday?.blocks.some((b) => b.text.includes('Zażółć gęślą jaźń ąćęłńóśźż'))).toBe(
      true,
    );

    // Pagination strictly before 2026-12-22 excludes today and includes older entries.
    const older = await h.client.call('journal.list', { beforeDate: '2026-12-22', limit: 10 });
    expect(older.days.some((d) => d.date === '2026-12-22')).toBe(false);
    expect(older.days.map((d) => d.date)).toEqual(
      expect.arrayContaining(['2026-12-21', '2026-12-20']),
    );

    // Advancing BrowserClock shifts `isToday` to 2026-12-23 cleanly.
    h.setFixedClock(NEXT_DAY_UTC_MS, FIXED_TZ);
    const nextDayList = await h.client.call('journal.list', { limit: 10 });
    const dec22After = nextDayList.days.find((d) => d.date === '2026-12-22');
    expect(dec22After?.isToday).toBe(false);
    const dec23 = nextDayList.days.find((d) => d.date === '2026-12-23');
    expect(dec23?.isToday).toBe(true);
  });

  it('creates unwritten journal days on first edit with Polish diacritics, supports quick capture, and resets cleanly', async () => {
    const h = requireHarness();

    // Existing day vs unwritten future day.
    const existing = await h.client.call('journal.dayPage', { date: '2026-12-22' });
    expect(existing).toMatchObject({ date: '2026-12-22', exists: true });

    const unwritten = await h.client.call('journal.dayPage', { date: '2026-12-25' });
    expect(unwritten.date).toBe('2026-12-25');
    expect(unwritten.exists).toBe(false);
    expect(unwritten.pageId).toContain('2026-12-25');
    expect(h.readVaultText(unwritten.pageId)).toBeNull();

    // Appending text creates the real Markdown file on MemFs without corrupting UTF-8 diacritics.
    const appended = await h.client.call('page.append', {
      pageId: unwritten.pageId,
      text: 'Świąteczne notatki: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ',
    });
    expect(appended.created).toBe(true);
    expect(appended.page.id).toBe(unwritten.pageId);

    const afterCreate = await h.client.call('journal.dayPage', { date: '2026-12-25' });
    expect(afterCreate.exists).toBe(true);
    const rawDec25 = h.readVaultText(unwritten.pageId) ?? '';
    expect(rawDec25).toContain('Świąteczne notatki: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ');

    // Editing a block via editor.command persists directly to the journal file.
    const pageDetail = await h.client.call('page.read', { pageId: unwritten.pageId });
    const targetBlock = pageDetail.blocks.find((b) => b.text.includes('Świąteczne notatki'));
    expect(targetBlock).toBeDefined();
    await h.client.call('editor.command', {
      pageId: unwritten.pageId,
      command: {
        type: 'updateBlock',
        blockId: targetBlock!.id,
        text: 'Zaktualizowany wpis świąteczny: żółć i źdźbło',
      },
    });
    expect(h.readVaultText(unwritten.pageId)).toContain(
      'Zaktualizowany wpis świąteczny: żółć i źdźbło',
    );

    // Quick capture writes into today's journal under fixed clock.
    const captured = await h.client.call('journal.capture', {
      text: 'Szybki zapis: gęślą jaźń',
    });
    expect(captured.date).toBe('2026-12-22');
    expect(h.readVaultText(captured.path)).toContain('Szybki zapis: gęślą jaźń');

    // Day context exposes today's tasks for 2026-12-22.
    const ctx = await h.client.call('journal.dayContext', { date: '2026-12-22' });
    expect(ctx.date).toBe('2026-12-22');
    expect(
      ctx.dayTasks.some((t) => t.text.includes('Sprawdzić notatki dzienne')) ||
        ctx.dayPlan.some((p) => p.title.includes('Sprawdzić notatki dzienne')),
    ).toBe(true);

    // Resetting the snapshot removes newly created days and restores original journal bytes.
    h.resetSnapshot(INITIAL_SNAPSHOT, { utcMs: FIXED_UTC_MS, tzIana: FIXED_TZ });
    expect(h.readVaultText(unwritten.pageId)).toBeNull();
    expect(h.readVaultText('journals/2026-12-22.md')).not.toContain('Szybki zapis: gęślą jaźń');
  });
});
