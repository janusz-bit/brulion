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

  it('ticking a set of a line written in kg, seen in lb, keeps the line’s weight', async () => {
    const h = setup(note('\n'));
    const inPounds = summary();
    inPounds.unit = 'lb';
    for (const ex of inPounds.todayWorkouts[0]!.exercises) {
      for (const set of ex.sets) set.weight = (set.weight ?? 0) * 2.2046226218;
    }
    useAppStore.setState({ gymSummary: inPounds, gymUnit: 'lb' });
    render(<GymView />);

    expand('bench');
    fireEvent.click(screen.getByTestId('gym-set-check-bench-1'));

    await waitFor(() => expect(lines(h.content())[2]).toBe(`- [x] ${BENCH} 60 kg × 8`), WAIT);
    expect(lines(h.content())[3]).toBe(`- [ ] ${SQUAT} 40 kg × 10`);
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
});
