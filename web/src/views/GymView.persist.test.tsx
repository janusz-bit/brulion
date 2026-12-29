import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { GymExerciseEntryDto, GymSummaryResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { GymView } from './GymView';

// Set edits in the Today tab rewrite one exercise line of the workout note (read the page, edit
// the line, save the page). These tests check that writes to one page never lose each other's
// edits, keep the note's line endings and untouched bytes, and survive leaving the view.

const PAGE_ID = 'journals/2026-12-15.md';
const BENCH = 'Wyciskanie sztangi na ławce';
const SQUAT = 'Przysiad bułgarski żółwia';

function note(eol: string): string {
  return [
    '# Trening — 15 grudnia',
    '',
    `- [ ] ${BENCH} 60 kg × 8`,
    `- [ ] ${SQUAT} 40 kg × 10`,
    'Notatka: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ',
    '',
  ].join(eol);
}

function exercise(id: string, name: string, line: number, weight: number, reps: number) {
  return {
    id,
    name,
    line,
    pageId: PAGE_ID,
    done: false,
    lastWeight: weight,
    lastReps: reps,
    muscles: [],
    rawSummary: `${weight} kg × ${reps}`,
    sets: [{ weight, reps, bodyweight: false }],
    volume: weight * reps,
  } satisfies GymExerciseEntryDto;
}

function summary(): GymSummaryResult {
  return {
    today: '2026-12-15',
    unit: 'kg',
    restSeconds: 120,
    todayWorkouts: [
      {
        date: '2026-12-15',
        pageId: PAGE_ID,
        title: 'Trening',
        restSeconds: 90,
        totalSets: 2,
        totalVolume: 880,
        exercises: [exercise('bench', BENCH, 2, 60, 8), exercise('squat', SQUAT, 3, 40, 10)],
      },
    ],
    recentWorkouts: [],
    plans: [],
    progress: [],
    volume: [],
    weighIns: [],
    catalog: [],
  } as unknown as GymSummaryResult;
}

interface Harness {
  /** The page's bytes as last saved. */
  content: () => string;
  /** Every `savePageContent` content, in order (not the plugin's toggles). */
  saves: string[];
  /** Hold `page.read` answers until `release()` (reads after the release answer at once). */
  hold: () => void;
  release: () => void;
  /** Make the next `page.read` reject. */
  failNextRead: () => void;
  /** Make the next `savePageContent` reject. */
  failNextSave: () => void;
}

function setup(initial: string): Harness {
  let content = initial;
  const saves: string[] = [];
  let gate: Promise<void> | null = null;
  let open: (() => void) | null = null;
  let readFailures = 0;
  let saveFailures = 0;
  const client = {
    call: vi.fn(async (method: string, params: { pageId: string }) => {
      if (method !== 'page.read') throw new Error(`unexpected call ${method}`);
      expect(params.pageId).toBe(PAGE_ID);
      // The page as it is when the read starts; the answer may come later.
      const snapshot = content;
      if (gate) await gate;
      if (readFailures > 0) {
        readFailures -= 1;
        throw new Error('page.read nie powiódł się');
      }
      return { pageId: PAGE_ID, title: 'Trening', content: snapshot };
    }),
  };
  const savePageContent = vi.fn(async (pageId: string, next: string) => {
    expect(pageId).toBe(PAGE_ID);
    // The write lands a little later, as a real RPC would.
    await new Promise((resolve) => setTimeout(resolve, 5));
    if (saveFailures > 0) {
      saveFailures -= 1;
      throw new Error('zapis nie powiódł się');
    }
    content = next;
    saves.push(next);
  });
  useAppStore.setState({
    client: client as never,
    gymSummary: summary(),
    gymUnit: 'kg',
    extensions: [],
    loadGymSummary: vi.fn(async () => {}) as never,
    setGymRest: vi.fn(async () => {}) as never,
    savePageContent: savePageContent as never,
    // The plugin's toggle (`gym.toggle`): ticks the line in place, as the shell does.
    toggleGymExercise: vi.fn(async (params: { line: number; done: boolean }) => {
      await new Promise((resolve) => setTimeout(resolve, 5));
      const parts = content.split(/(\r?\n)/);
      const at = params.line * 2;
      parts[at] = (parts[at] ?? '').replace(/^- \[[ x]\]/, params.done ? '- [x]' : '- [ ]');
      content = parts.join('');
      return { ok: true };
    }) as never,
  });
  return {
    content: () => content,
    saves,
    hold: () => {
      gate = new Promise<void>((resolve) => {
        open = resolve;
      });
    },
    release: () => {
      gate = null;
      open?.();
    },
    failNextRead: () => {
      readFailures += 1;
    },
    failNextSave: () => {
      saveFailures += 1;
    },
  };
}

const WAIT = { timeout: 2000 };

const sleep = (ms: number) => act(() => new Promise<void>((resolve) => setTimeout(resolve, ms)));

function expand(id: string) {
  const toggle = screen.getByTestId(`gym-exercise-toggle-${id}`);
  if (toggle.getAttribute('aria-expanded') !== 'true') fireEvent.click(toggle);
}

function lines(content: string): string[] {
  return content.split(/\r?\n/);
}

describe('GymView set writes', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    useAppStore.setState(initialState, true);
    vi.restoreAllMocks();
  });

  const LB_PER_KG = 2.2046226218;

  /** The bench press as `line` writes it, parsed into `sets` as the shell would, in `unit`. */
  function summaryIn(
    unit: 'kg' | 'lb',
    sets: Array<{ weight?: number; reps?: number }>,
    weightWritten: 'kg' | 'lb' = 'kg',
  ): GymSummaryResult {
    const factor = unit === weightWritten ? 1 : unit === 'lb' ? LB_PER_KG : 1 / LB_PER_KG;
    const out = summary();
    out.unit = unit;
    const bench = out.todayWorkouts[0]!.exercises[0]!;
    bench.sets = sets.map((s) => ({
      ...s,
      bodyweight: false,
      ...(s.weight !== undefined ? { weight: s.weight * factor } : {}),
    }));
    const last = bench.sets[bench.sets.length - 1]!;
    bench.lastWeight = last.weight;
    bench.lastReps = last.reps;
    return out;
  }

  function show(next: GymSummaryResult) {
    act(() => {
      useAppStore.setState({ gymSummary: next, gymUnit: next.unit });
    });
  }

  const tickSet = (n: number) => fireEvent.click(screen.getByTestId(`gym-set-check-bench-${n}`));

  const THREE_BY_FIVE = [
    { weight: 60, reps: 5 },
    { weight: 60, reps: 5 },
    { weight: 60, reps: 5 },
  ];

  it.each([
    ['kg', 'lb'],
    ['lb', 'kg'],
  ] as const)(
    'the unit changed from %s to %s in the middle of a workout keeps the line’s weight',
    async (from, to) => {
      const h = setup(`- [ ] ${BENCH} 60 kg 3×5\n`);
      const rows = (unit: 'kg' | 'lb') => {
        const out = summaryIn(unit, THREE_BY_FIVE);
        out.todayWorkouts[0]!.exercises[0]!.line = 0;
        return out;
      };
      show(rows(from));
      render(<GymView />);
      expand('bench');

      tickSet(1);
      show(rows(to));
      tickSet(1);
      tickSet(2);
      tickSet(3);

      await waitFor(() => expect(h.content()).toBe(`- [x] ${BENCH} 60 kg 3×5\n`), WAIT);
      expect(h.saves).toEqual([`- [x] ${BENCH} 60 kg 3×5\n`]);
    },
  );

  it('a one-set line ticked in kg and unticked in lb keeps its weight', async () => {
    const h = setup(note('\n'));
    show(summaryIn('kg', [{ weight: 60, reps: 8 }]));
    render(<GymView />);
    expand('bench');

    tickSet(1);
    await waitFor(() => expect(lines(h.content())[2]).toBe(`- [x] ${BENCH} 60 kg × 8`), WAIT);
    const inPounds = summaryIn('lb', [{ weight: 60, reps: 8 }]);
    inPounds.todayWorkouts[0]!.exercises[0]!.done = true;
    show(inPounds);
    tickSet(1);

    await waitFor(() => expect(h.saves.length).toBe(2), WAIT);
    expect(h.content()).toBe(note('\n'));
  });

  it('a weight edit still waiting is saved before the unit changes', async () => {
    const h = setup(note('\n'));
    let contentAtSwitch = '';
    useAppStore.setState({
      setGymUnit: vi.fn(async (unit: 'kg' | 'lb') => {
        contentAtSwitch = h.content();
        show(summaryIn(unit, [{ weight: 62.5, reps: 8 }]));
      }) as never,
    });
    render(<GymView />);
    expand('bench');

    fireEvent.click(screen.getByTestId('gym-set-weight-inc-bench-1'));
    fireEvent.click(screen.getByTestId('gym-unit-lb'));

    await waitFor(() => expect(contentAtSwitch).not.toBe(''), WAIT);
    expect(lines(contentAtSwitch)[2]).toBe(`- [ ] ${BENCH} 62.5 kg × 8`);
    await sleep(420);
    expect(lines(h.content())[2]).toBe(`- [ ] ${BENCH} 62.5 kg × 8`);
  });

  it.each([
    ['MC+10 3×8', [{ weight: 10, reps: 8 }, { weight: 10, reps: 8 }, { weight: 10, reps: 8 }]],
    ['62,5 kg 5, 5, 4 @8', [{ weight: 62.5, reps: 5 }, { weight: 62.5, reps: 5 }, { weight: 62.5, reps: 4 }]],
    ['3×60 s', [{}, {}, {}]],
  ])('ticking the sets of “%s” changes nothing but the box', async (spec, sets) => {
    for (const unit of ['kg', 'lb'] as const) {
      const h = setup(`- [ ] ${BENCH} ${spec} // ławka\n`);
      const shown = summaryIn(unit, sets);
      shown.todayWorkouts[0]!.exercises[0]!.line = 0;
      show(shown);
      const view = render(<GymView />);
      expand('bench');

      tickSet(1);
      tickSet(2);
      tickSet(3);

      await waitFor(
        () => expect(h.content()).toBe(`- [x] ${BENCH} ${spec} // ławka\n`),
        WAIT,
      );
      expect(h.saves).toEqual([`- [x] ${BENCH} ${spec} // ławka\n`]);
      view.unmount();
    }
  });

  it('a weight edit taken back before the view reloads is written back', async () => {
    const h = setup(note('\n'));
    render(<GymView />);
    expand('bench');
    h.hold();

    fireEvent.click(screen.getByTestId('gym-set-weight-inc-bench-1'));
    // The first save is on its way (it reads the page) when the edit is taken back.
    const call = useAppStore.getState().client!.call;
    await waitFor(() => expect(call).toHaveBeenCalledTimes(1), WAIT);
    fireEvent.click(screen.getByTestId('gym-set-weight-dec-bench-1'));
    h.release();

    await waitFor(() => expect(h.saves.length).toBe(2), WAIT);
    expect(lines(h.content())[2]).toBe(`- [ ] ${BENCH} 60 kg × 8`);
  });

  it('logs sets and weigh-ins without a unit of the window’s own', async () => {
    setup(note('\n'));
    const logGymSet = vi.fn(async () => null);
    const logGymWeight = vi.fn(async () => null);
    useAppStore.setState({ logGymSet, logGymWeight });
    render(<GymView />);

    expand('bench');
    fireEvent.click(screen.getByTestId('gym-add-set-bench'));
    await waitFor(() => expect(logGymSet).toHaveBeenCalledTimes(1));
    expect(logGymSet.mock.calls[0]).toEqual([expect.not.objectContaining({ unit: expect.anything() })]);

    fireEvent.click(screen.getByTestId('gym-tab-weight'));
    fireEvent.change(screen.getByTestId('gym-weighin-weight'), { target: { value: '80' } });
    fireEvent.click(screen.getByTestId('gym-weighin-submit'));
    await waitFor(() => expect(logGymWeight).toHaveBeenCalledTimes(1));
    expect(logGymWeight.mock.calls[0]).toEqual([expect.not.objectContaining({ unit: expect.anything() })]);
  });

  it('loads the summary again when the notebook changes', () => {
    setup(note('\n'));
    useAppStore.setState({ vaultPath: '/notatnik-a' });
    render(<GymView />);
    const load = useAppStore.getState().loadGymSummary as unknown as ReturnType<typeof vi.fn>;
    expect(load).toHaveBeenCalledTimes(1);

    act(() => {
      useAppStore.setState({ vaultPath: '/notatnik-b' });
    });

    expect(load).toHaveBeenCalledTimes(2);
  });

  it('a rest preset is the gym’s rest time, and a ticked set rests as long as its workout', () => {
    setup(note('\n'));
    const withRest = summary();
    withRest.restSeconds = 180;
    const startGlobalTimer = vi.fn();
    useAppStore.setState({ gymSummary: withRest, startGlobalTimer: startGlobalTimer as never });
    render(<GymView />);

    expand('bench');
    // The workout's own `rest::` (90 s in this summary) wins over the setting.
    fireEvent.click(screen.getByTestId('gym-set-check-bench-1'));
    expect(startGlobalTimer).toHaveBeenLastCalledWith(
      expect.objectContaining({ durationSeconds: 90 }),
    );
    expect(screen.getByTestId('gym-rest-preset-180').className).toContain('b-chip--active');

    fireEvent.click(screen.getByTestId('gym-rest-preset-60'));
    expect(useAppStore.getState().setGymRest).toHaveBeenCalledWith(60);
    expect(startGlobalTimer).toHaveBeenLastCalledWith(
      expect.objectContaining({ durationSeconds: 60 }),
    );
  });

  it('after a set is added the timer rests as long as the workout it went into', async () => {
    setup(note('\n'));
    const startGlobalTimer = vi.fn();
    // The day's first workout rests 90 s, the one the set goes into 180 s.
    const logGymSet = vi.fn(async () => ({
      ok: true,
      pageId: PAGE_ID,
      summary: summary(),
      restSeconds: 180,
    }));
    useAppStore.setState({ startGlobalTimer: startGlobalTimer as never, logGymSet });
    render(<GymView />);

    expand('bench');
    fireEvent.click(screen.getByTestId('gym-add-set-bench'));
    await waitFor(() => expect(startGlobalTimer).toHaveBeenCalledTimes(1), WAIT);
    fireEvent.keyDown(window, { key: 'n' });
    fireEvent.change(screen.getByTestId('gym-log-exercise'), { target: { value: 'Żuraw' } });
    fireEvent.click(screen.getByTestId('gym-log-submit'));
    await waitFor(() => expect(startGlobalTimer).toHaveBeenCalledTimes(2), WAIT);
    for (const [timer] of startGlobalTimer.mock.calls) expect(timer.durationSeconds).toBe(180);
  });

  it('keeps both exercises’ edits when two writes to one page overlap', async () => {
    const h = setup(note('\n'));
    render(<GymView />);
    h.hold();

    // A debounced weight edit of the bench press…
    expand('bench');
    fireEvent.click(screen.getByTestId('gym-set-weight-inc-bench-1'));
    // …and an immediate set tick of the squat, whose read is still waiting.
    expand('squat');
    fireEvent.click(screen.getByTestId('gym-set-check-squat-1'));
    // The bench press's debounce fires while the squat's write is in flight.
    await sleep(420);
    h.release();

    await waitFor(() => {
      const out = lines(h.content());
      expect(out[2]).toBe(`- [ ] ${BENCH} 62.5 kg × 8`);
      expect(out[3]).toBe(`- [x] ${SQUAT} 40 kg × 10`);
    }, WAIT);
    await sleep(50);
    const out = lines(h.content());
    expect(out[2]).toBe(`- [ ] ${BENCH} 62.5 kg × 8`);
    expect(out[3]).toBe(`- [x] ${SQUAT} 40 kg × 10`);
  });

  it('a plugin toggle of one exercise waits for a set write of another on the same page', async () => {
    const h = setup(note('\n'));
    render(<GymView />);
    h.hold();
    // The bench press's debounced write starts reading the page…
    expand('bench');
    fireEvent.click(screen.getByTestId('gym-set-weight-inc-bench-1'));
    await sleep(420);
    // …while the squat (no set edited) is ticked through the plugin's toggle.
    fireEvent.click(screen.getByTestId('gym-exercise-check-squat'));
    await sleep(30);
    h.release();
    await waitFor(() => {
      const out = lines(h.content());
      expect(out[2]).toBe(`- [ ] ${BENCH} 62.5 kg × 8`);
      expect(out[3]).toBe(`- [x] ${SQUAT} 40 kg × 10`);
    }, WAIT);
    await sleep(50);
    expect(lines(h.content())[3]).toBe(`- [x] ${SQUAT} 40 kg × 10`);
  });

  it('a set tick right after a weight edit of the same exercise wins over the stale debounce', async () => {
    const h = setup(note('\n'));
    render(<GymView />);
    expand('bench');
    fireEvent.click(screen.getByTestId('gym-set-weight-inc-bench-1'));
    fireEvent.click(screen.getByTestId('gym-set-check-bench-1'));
    await sleep(500);
    await waitFor(() => expect(h.saves.length).toBeGreaterThan(0));
    expect(lines(h.content())[2]).toBe(`- [x] ${BENCH} 62.5 kg × 8`);
    // The stale debounced state (weight edited, set not done) never lands after the tick.
    expect(h.saves.at(-1)).toBe(h.content());
    expect(h.saves.some((s) => lines(s)[2] === `- [ ] ${BENCH} 62.5 kg × 8`)).toBe(false);
  });

  it('keeps CRLF line endings and every untouched byte', async () => {
    const original = note('\r\n');
    const h = setup(original);
    render(<GymView />);
    expand('bench');
    fireEvent.click(screen.getByTestId('gym-set-check-bench-1'));
    await waitFor(() => expect(h.saves.length).toBe(1));
    const expected = original.replace(`- [ ] ${BENCH} 60 kg × 8`, `- [x] ${BENCH} 60 kg × 8`);
    expect(h.content()).toBe(expected);
    expect(h.content().endsWith('ĄĆĘŁŃÓŚŹŻ\r\n')).toBe(true);
    expect(h.content().split('\r\n').length).toBe(original.split('\r\n').length);
    expect(/(^|[^\r])\n/.test(h.content())).toBe(false);
  });

  it('keeps mixed line endings as they are', async () => {
    const original = `# Trening\r\n\n- [ ] ${BENCH} 60 kg × 8\r\n- [ ] ${SQUAT} 40 kg × 10\nżółć`;
    const h = setup(original);
    render(<GymView />);
    expand('bench');
    fireEvent.click(screen.getByTestId('gym-set-check-bench-1'));
    await waitFor(() => expect(h.saves.length).toBe(1));
    expect(h.content()).toBe(
      original.replace(`- [ ] ${BENCH} 60 kg × 8`, `- [x] ${BENCH} 60 kg × 8`),
    );
  });

  it('flushes a pending weight edit when the view is left within the debounce', async () => {
    const h = setup(note('\n'));
    const view = render(<GymView />);
    expand('bench');
    fireEvent.click(screen.getByTestId('gym-set-weight-inc-bench-1'));
    view.unmount();
    await waitFor(() => expect(h.saves.length).toBe(1), WAIT);
    expect(lines(h.content())[2]).toBe(`- [ ] ${BENCH} 62.5 kg × 8`);
  });

  it('flushes pending edits of two exercises on one page when the view is left', async () => {
    const h = setup(note('\n'));
    const view = render(<GymView />);
    expand('bench');
    fireEvent.click(screen.getByTestId('gym-set-weight-inc-bench-1'));
    expand('squat');
    fireEvent.click(screen.getByTestId('gym-set-reps-inc-squat-1'));
    view.unmount();
    await waitFor(() => {
      const out = lines(h.content());
      expect(out[2]).toBe(`- [ ] ${BENCH} 62.5 kg × 8`);
      expect(out[3]).toBe(`- [ ] ${SQUAT} 40 kg × 11`);
    }, WAIT);
  });

  it('a failed read does not block the next write to the page', async () => {
    const h = setup(note('\n'));
    render(<GymView />);
    h.failNextRead();
    expand('bench');
    fireEvent.click(screen.getByTestId('gym-set-check-bench-1'));
    await sleep(30);
    expect(h.saves.length).toBe(0);
    expand('squat');
    fireEvent.click(screen.getByTestId('gym-set-check-squat-1'));
    await waitFor(() => expect(h.saves.length).toBe(1));
    expect(lines(h.content())[3]).toBe(`- [x] ${SQUAT} 40 kg × 10`);
  });

  it('a failed save does not block the next write to the page', async () => {
    const h = setup(note('\n'));
    render(<GymView />);
    h.failNextSave();
    expand('bench');
    fireEvent.click(screen.getByTestId('gym-set-check-bench-1'));
    await sleep(30);
    expect(h.saves.length).toBe(0);
    expand('squat');
    fireEvent.click(screen.getByTestId('gym-set-check-squat-1'));
    await waitFor(() => expect(h.saves.length).toBe(1));
    expect(lines(h.content())[3]).toBe(`- [x] ${SQUAT} 40 kg × 10`);
  });

  it('ignores a second press on the same Today stepper while its save is in flight, and releases on success', async () => {
    const h = setup(note('\n'));
    render(<GymView />);
    expand('squat');
    h.hold();

    const inc = screen.getByTestId('gym-set-weight-inc-squat-1');
    const call = useAppStore.getState().client!.call;

    try {
      fireEvent.click(inc);
      expect(screen.getByTestId('gym-set-weight-squat-1').textContent).toBe('42.5 kg');

      // Wait until the debounced save RPC (page.read) is actually in flight.
      await waitFor(() => expect(call).toHaveBeenCalledTimes(1), WAIT);
      expect(inc).toBeDisabled();
      expect(inc).toHaveAttribute('aria-busy', 'true');

      // A second press while the first save is on its way must not advance or queue another write.
      fireEvent.click(inc);
      expect(screen.getByTestId('gym-set-weight-squat-1').textContent).toBe('42.5 kg');
    } finally {
      h.release();
    }

    await waitFor(() => expect(h.saves.length).toBe(1), WAIT);
    await waitFor(() => expect(inc).not.toBeDisabled(), WAIT);
    expect(inc).not.toHaveAttribute('aria-busy');
    expect(call).toHaveBeenCalledTimes(1);
    expect(lines(h.content())[3]).toBe(`- [ ] ${SQUAT} 42.5 kg × 10`);

    // Once settled, pressing the stepper again works normally.
    fireEvent.click(inc);
    expect(screen.getByTestId('gym-set-weight-squat-1').textContent).toBe('45 kg');
    await waitFor(() => expect(h.saves.length).toBe(2), WAIT);
    expect(lines(h.content())[3]).toBe(`- [ ] ${SQUAT} 45 kg × 10`);
  });

  it('releases the Today stepper guard cleanly when a save fails', async () => {
    const h = setup(note('\n'));
    render(<GymView />);
    expand('squat');
    h.failNextSave();
    h.hold();

    const repsInc = screen.getByTestId('gym-set-reps-inc-squat-1');
    const call = useAppStore.getState().client!.call;

    try {
      fireEvent.click(repsInc);
      expect(screen.getByTestId('gym-set-reps-squat-1').textContent).toBe('× 11');

      await waitFor(() => expect(call).toHaveBeenCalledTimes(1), WAIT);
      expect(repsInc).toBeDisabled();
      expect(repsInc).toHaveAttribute('aria-busy', 'true');
    } finally {
      h.release();
    }

    await waitFor(() => expect(repsInc).not.toBeDisabled(), WAIT);
    expect(repsInc).not.toHaveAttribute('aria-busy');

    // Recovery: after the failed save releases the lock, the stepper responds again.
    fireEvent.click(repsInc);
    expect(screen.getByTestId('gym-set-reps-squat-1').textContent).toBe('× 12');
    await waitFor(() => expect(h.saves.length).toBe(1), WAIT);
    expect(lines(h.content())[3]).toBe(`- [ ] ${SQUAT} 40 kg × 12`);
  });
});
