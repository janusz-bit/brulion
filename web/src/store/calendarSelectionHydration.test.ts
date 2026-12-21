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

/** The mock shell's own today, which `calendar.range` answers (the browser's differs). */
const SHELL_TODAY = '2026-12-07';
const BROWSER_TODAY = '2026-12-21';

const store = () => useAppStore.getState();

/** A promise that is settled from outside. */
function gate() {
  let release!: () => void;
  const opened = new Promise<void>((resolve) => {
    release = resolve;
  });
  return { opened, release };
}

/**
 * The mock shell, where the answer to `held` waits until the test releases it (and `reached`
 * says it has been asked), so that a day picked while the load is on its way is not a matter of
 * timing.
 */
function shellHolding(held: RpcMethodName, options: { journalToday?: string } = {}) {
  const base = createMockTransport({ language: 'pl' });
  const hold = gate();
  const askedGate = gate();
  let holding = false;
  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (holding && method === held) {
        holding = false;
        askedGate.release();
        await hold.opened;
      }
      const answer = await base.call(method, params);
      if (method === 'journal.list' && options.journalToday) {
        const journal = answer as RpcResult<'journal.list'>;
        return {
          ...journal,
          todaySummary: { ...journal.todaySummary, date: options.journalToday },
        } as RpcResult<M>;
      }
      return answer;
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  return {
    client: new BrulionClient(transport),
    /** The next call of `held` waits. */
    startHolding() {
      holding = true;
    },
    reached: askedGate.opened,
    release: hold.release,
  };
}

describe('the day picked in the calendar while a notebook is still loading', () => {
  beforeEach(() => {
    // Only the clock: the browser's today is not the shell's.
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date(`${BROWSER_TODAY}T10:00:00`));
  });

  afterEach(() => {
    vi.useRealTimers();
    store().dispose();
  });

  it('stays selected when the late reads of the opened notebook answer after the pick', async () => {
    const shell = shellHolding('templates.list');
    await store().bootstrap(shell.client);
    expect(store().ready).toBe(true);
    // The settings are known now: opening a notebook reloads its data without a full start.
    shell.startHolding();
    const opening = store().openVault('/tmp/zażółć-gęślą-jaźń');
    await shell.reached;

    // The user picks a day in the calendar while the last of the notebook's reads is pending.
    store().setSelectedCalendarDate('2026-12-24');
    shell.release();
    await opening;

    expect(store().selectedCalendarDate).toBe('2026-12-24');
  });

  it('stays selected when the day picked is the one already on show', async () => {
    const shell = shellHolding('templates.list');
    await store().bootstrap(shell.client);
    store().setSelectedCalendarDate('2026-12-24');
    shell.startHolding();
    const opening = store().openVault('/tmp/zażółć-gęślą-jaźń');
    await shell.reached;

    store().setSelectedCalendarDate('2026-12-24');
    shell.release();
    await opening;

    expect(store().selectedCalendarDate).toBe('2026-12-24');
  });

  it('stays selected when it was picked before the second half of the load began', async () => {
    // Read with the pages and the journal of the opened notebook, before `templates.list` above.
    const shell = shellHolding('calendar.range');
    await store().bootstrap(shell.client);
    shell.startHolding();
    const opening = store().openVault('/tmp/zażółć-gęślą-jaźń');
    await shell.reached;
    expect(store().vaultPath).toBe('/tmp/zażółć-gęślą-jaźń');

    store().setSelectedCalendarDate('2026-12-24');
    shell.release();
    await opening;

    expect(store().selectedCalendarDate).toBe('2026-12-24');
  });

  it('moves an untouched selection to the opened notebook’s today, which is the shell’s', async () => {
    const shell = shellHolding('templates.list');
    await store().bootstrap(shell.client);
    // A day picked in the previous notebook is not carried into the one opened next.
    store().setSelectedCalendarDate('2026-03-03');

    await store().openVault('/tmp/Łódź-notatki');

    expect(store().calendarToday).toBe(SHELL_TODAY);
    expect(store().selectedCalendarDate).toBe(SHELL_TODAY);
  });

  it('follows the shell’s today from the first start when nothing was picked, and keeps a pick made before it answers', async () => {
    const untouched = shellHolding('calendar.range');
    await store().bootstrap(untouched.client);
    await vi.waitFor(() => expect(store().calendarToday).toBe(SHELL_TODAY));
    expect(store().selectedCalendarDate).toBe(SHELL_TODAY);
    store().dispose();

    const picked = shellHolding('calendar.range');
    picked.startHolding();
    const starting = store().bootstrap(picked.client);
    await picked.reached;
    store().setSelectedCalendarDate('2026-12-09');
    picked.release();
    await starting;
    await vi.waitFor(() => expect(store().calendarToday).toBe(SHELL_TODAY));
    expect(store().selectedCalendarDate).toBe('2026-12-09');
  });

  it('keeps the day on show at the first start when the user picks that very day', async () => {
    // The day changed between the two answers: the journal's today is not the calendar's yet.
    const shell = shellHolding('calendar.range', { journalToday: BROWSER_TODAY });
    shell.startHolding();
    const starting = store().bootstrap(shell.client);
    await shell.reached;
    expect(store().selectedCalendarDate).toBe(BROWSER_TODAY);

    store().setSelectedCalendarDate(BROWSER_TODAY);
    shell.release();
    await starting;

    await vi.waitFor(() => expect(store().calendarToday).toBe(SHELL_TODAY));
    expect(store().selectedCalendarDate).toBe(BROWSER_TODAY);
  });
});
