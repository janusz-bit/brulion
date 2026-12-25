import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { HabitEntry } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { HabitsView } from './HabitsView';

// The view reads a handful of fields and actions from the app store; a bare zustand store holding
// only those keeps these tests independent of the RPC client and the rest of the application.
vi.mock('@/store/appStore', async () => {
  const { create } = await import('zustand');
  return { useAppStore: create<Record<string, unknown>>(() => ({})) };
});
vi.mock('@/shell/androidBack', () => ({
  BACK_PRIORITY: { POPOVER: 100 },
  useAndroidBackHandler: () => {},
}));

type MockStore = { setState: (state: Record<string, unknown>, replace?: boolean) => void };
const store = useAppStore as unknown as MockStore;

const actions = {
  toggleExtension: vi.fn(async () => true),
  toggleHabit: vi.fn(async () => true),
  createHabit: vi.fn(async () => true),
  updateHabit: vi.fn(async (_params?: unknown) => true),
  deleteHabit: vi.fn(async () => true),
  logHabit: vi.fn(async () => true),
  pushToast: vi.fn(),
};

function habit(overrides: Partial<HabitEntry> = {}): HabitEntry {
  return {
    id: 'h1',
    name: 'Książka',
    kind: 'boolean',
    scheduleKind: 'daily',
    targetPerWeek: 7,
    weekdays: [],
    last14Days: Array.from({ length: 14 }, () => false),
    completedDates: [],
    skippedDates: [],
    completedToday: false,
    streak: 0,
    bestStreak: 0,
    completionRate: 0,
    completionRate30d: 0,
    valuesByDate: {},
    ...overrides,
  };
}

const BREATHING = habit({
  id: 'h2',
  name: 'Ćwiczenia oddechowe żółwia',
  kind: 'numeric',
  targetValue: 12,
  unit: 'łyków',
});

function setStore(overrides: Record<string, unknown> = {}) {
  store.setState(
    {
      language: 'pl',
      habits: [habit()],
      habitsToday: '2026-12-31',
      extensions: [],
      paletteOpen: false,
      switcherOpen: false,
      shortcutsOpen: false,
      ...actions,
      ...overrides,
    },
    true,
  );
}

function renderView(overrides: Record<string, unknown> = {}) {
  setStore(overrides);
  return render(<HabitsView />);
}

function setToday(today: string) {
  act(() => store.setState({ habitsToday: today }));
}

/** The ISO date of each cell, in order, read from its accessible name `{name} — {date}: {status}`. */
function cellDates(container: HTMLElement): string[] {
  return Array.from(container.querySelectorAll('button')).map(
    (b) => /— (.*):/.exec(b.getAttribute('aria-label') ?? '')?.[1] ?? '?',
  );
}

function heatmapDates(id = 'h1') {
  return cellDates(screen.getByTestId(`habit-heatmap-${id}`));
}

function monthCells(id = 'h1') {
  return Array.from(
    screen.getByTestId(`habit-month-card-${id}`).querySelectorAll<HTMLElement>('.habit-month__cell'),
  );
}

function monthDates(id = 'h1') {
  return monthCells(id).map((c) => c.getAttribute('data-testid')?.replace(`habit-month-cell-${id}-`, '') ?? null);
}

function yearCells(id = 'h1') {
  return Array.from(screen.getByTestId(`habit-year-${id}`).querySelectorAll<HTMLButtonElement>('.habit-year__cell[data-testid]'));
}

function cellDate(el: HTMLElement, prefix: string) {
  return el.getAttribute('data-testid')!.replace(prefix, '');
}

function press(key: string, target: EventTarget = document.body, init: KeyboardEventInit = {}) {
  act(() => {
    target.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init }));
  });
}

function currentMode() {
  if (screen.queryByTestId('habits-list')) return '14d';
  if (screen.queryByTestId('habits-month-view')) return 'month';
  if (screen.queryByTestId('habits-year-view')) return 'year';
  return null;
}

function isoRange(from: string, to: string): string[] {
  const out: string[] = [];
  for (let ms = Date.parse(`${from}T00:00:00Z`); ms <= Date.parse(`${to}T00:00:00Z`); ms += 86_400_000) {
    out.push(new Date(ms).toISOString().slice(0, 10));
  }
  return out;
}

beforeEach(() => {
  for (const fn of Object.values(actions)) fn.mockClear();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
  document.body.innerHTML = '';
});

describe('HabitsView — 14-day heatmap dates', () => {
  it('ends on today and walks back across the year boundary', () => {
    renderView({ habitsToday: '2026-12-31' });
    expect(heatmapDates()).toEqual(isoRange('2026-12-18', '2026-12-31'));

    setToday('2027-01-03');
    expect(heatmapDates()).toEqual(isoRange('2026-12-21', '2027-01-03'));
    const dots = screen.getByTestId('habit-heatmap-h1').querySelectorAll('button');
    expect(dots[13]!.className).toContain('habit-heatmap__dot--today-empty');
    expect(dots[13]!.getAttribute('aria-label')).toBe('Książka — 2027-01-03: nieukończono');
  });

  it('includes the leap day', () => {
    renderView({ habitsToday: '2028-03-01' });
    const dates = heatmapDates();
    expect(dates).toEqual(isoRange('2028-02-17', '2028-03-01'));
    expect(dates).toContain('2028-02-29');
    expect(dates).not.toContain('2028-02-30');

    setToday('2028-02-29');
    expect(heatmapDates().at(-1)).toBe('2028-02-29');
    expect(heatmapDates()[0]).toBe('2028-02-16');
  });

  it('follows the length of last14Days and marks done, skipped and partial days', () => {
    renderView({
      habitsToday: '2026-12-31',
      habits: [
        habit({ last14Days: [false, true, false, true], skippedDates: ['2026-12-30'], completedToday: true }),
        { ...BREATHING, last14Days: [false, false], valuesByDate: { '2026-12-30': 3 } },
      ],
    });
    expect(heatmapDates()).toEqual(isoRange('2026-12-28', '2026-12-31'));
    const dots = screen.getByTestId('habit-heatmap-h1').querySelectorAll('button');
    expect(dots[1]!.getAttribute('aria-label')).toBe('Książka — 2026-12-29: ukończono');
    expect(dots[1]!.className).toContain('habit-heatmap__dot--done');
    expect(dots[2]!.getAttribute('aria-label')).toBe('Książka — 2026-12-30: Pominięto');
    expect(dots[3]!.className).toContain('habit-heatmap__dot--today');

    const numeric = screen.getByTestId('habit-heatmap-h2').querySelectorAll('button');
    expect(numeric[0]!.getAttribute('aria-label')).toBe(
      'Ćwiczenia oddechowe żółwia — 2026-12-30: 3 / 12',
    );
    expect(numeric[0]!.className).toContain('habit-heatmap__dot--partial');
  });

  it('toggles a boolean habit on the clicked day', () => {
    renderView({ habitsToday: '2027-01-02' });
    fireEvent.click(screen.getByLabelText('Książka — 2026-12-31: nieukończono'));
    expect(actions.toggleHabit).toHaveBeenCalledWith('h1', '2026-12-31');
  });
});

describe('HabitsView — habit names and units with Polish diacritics', () => {
  it('shows names, schedules and units unchanged', () => {
    renderView({
      habits: [
        habit({ scheduleKind: 'weekdays', targetPerWeek: 3, weekdays: [5, 1, 3] }),
        BREATHING,
        habit({ id: 'h3', name: 'Łyżka miodu', kind: 'numeric', scheduleKind: 'timesPerWeek', targetPerWeek: 4, targetValue: 2.5, unit: 'łyżki' }),
      ],
    });
    expect(screen.getByRole('checkbox', { name: 'Książka' })).toBeTruthy();
    expect(screen.getByText('Ćwiczenia oddechowe żółwia')).toBeTruthy();
    expect(screen.getByTestId('habit-schedule-h1').textContent).toBe('pon. · śr. · pt.');
    expect(screen.getByTestId('habit-schedule-h2').textContent).toBe('12 łyków dziennie');
    expect(screen.getByTestId('habit-schedule-h3').textContent).toBe('4×/tydz. · 2.5 łyżki');
    expect(screen.getByTestId('habit-numeric-value-h2').textContent).toBe('0 / 12 łyków');
    expect(screen.getByLabelText('Zwiększ: Ćwiczenia oddechowe żółwia')).toBeTruthy();
    expect(screen.getByLabelText('Zmniejsz: Łyżka miodu')).toBeTruthy();
  });
});

describe('HabitsView — month grid', () => {
  it('lays out December 2026 from Monday with today marked and nothing in the future', () => {
    renderView({ habitsToday: '2026-12-31' });
    fireEvent.click(screen.getByTestId('habits-mode-month'));
    expect(screen.getByTestId('habits-month-title').textContent).toBe('grudzień 2026');
    // 1 December 2026 is a Tuesday: one pad cell for Monday.
    expect(monthDates()).toEqual([null, ...isoRange('2026-12-01', '2026-12-31')]);
    expect(monthCells()[0]!.className).toContain('habit-month__cell--pad');
    const last = screen.getByTestId('habit-month-cell-h1-2026-12-31') as HTMLButtonElement;
    expect(last.textContent).toBe('31');
    expect(last.className).toContain('habit-month__cell--today');
    expect(last.disabled).toBe(false);
    expect(monthCells().filter((c) => (c as HTMLButtonElement).disabled)).toHaveLength(0);
    expect((screen.getByTestId('habits-month-next') as HTMLButtonElement).disabled).toBe(true);
    expect(screen.queryByTestId('habits-month-today')).toBeNull();
  });

  it('moves between months across the year boundary and never past today', () => {
    renderView({ habitsToday: '2027-01-15' });
    fireEvent.click(screen.getByTestId('habits-mode-month'));
    expect(screen.getByTestId('habits-month-title').textContent).toBe('styczeń 2027');
    // 1 January 2027 is a Friday: four pad cells.
    expect(monthDates()).toEqual([null, null, null, null, ...isoRange('2027-01-01', '2027-01-31')]);
    const future = monthCells().filter((c) => (c as HTMLButtonElement).disabled).map((c) => cellDate(c, 'habit-month-cell-h1-'));
    expect(future).toEqual(isoRange('2027-01-16', '2027-01-31'));

    fireEvent.click(screen.getByTestId('habits-month-prev'));
    expect(screen.getByTestId('habits-month-title').textContent).toBe('grudzień 2026');
    expect(monthDates().filter(Boolean)).toEqual(isoRange('2026-12-01', '2026-12-31'));
    expect((screen.getByTestId('habits-month-next') as HTMLButtonElement).disabled).toBe(false);

    fireEvent.click(screen.getByTestId('habits-month-prev'));
    expect(screen.getByTestId('habits-month-title').textContent).toBe('listopad 2026');
    // 1 November 2026 is a Sunday: six pad cells.
    expect(monthDates()).toEqual([null, null, null, null, null, null, ...isoRange('2026-11-01', '2026-11-30')]);

    fireEvent.click(screen.getByTestId('habits-month-next'));
    fireEvent.click(screen.getByTestId('habits-month-next'));
    expect(screen.getByTestId('habits-month-title').textContent).toBe('styczeń 2027');
    fireEvent.click(screen.getByTestId('habits-month-next'));
    expect(screen.getByTestId('habits-month-title').textContent).toBe('styczeń 2027');

    fireEvent.click(screen.getByTestId('habits-month-prev'));
    fireEvent.click(screen.getByTestId('habits-month-today'));
    expect(screen.getByTestId('habits-month-title').textContent).toBe('styczeń 2027');
  });

  it('gives February 29 days in a leap year and 28 otherwise', () => {
    renderView({ habitsToday: '2028-02-29' });
    fireEvent.click(screen.getByTestId('habits-mode-month'));
    expect(screen.getByTestId('habits-month-title').textContent).toBe('luty 2028');
    expect(monthDates()).toEqual([null, ...isoRange('2028-02-01', '2028-02-29')]);
    expect(screen.getByTestId('habit-month-cell-h1-2028-02-29').className).toContain(
      'habit-month__cell--today',
    );

    setToday('2029-03-10');
    expect(screen.getByTestId('habits-month-title').textContent).toBe('marzec 2029');
    fireEvent.click(screen.getByTestId('habits-month-prev'));
    expect(screen.getByTestId('habits-month-title').textContent).toBe('luty 2029');
    // 1 February 2029 is a Thursday: three pad cells, and no 29th.
    expect(monthDates()).toEqual([null, null, null, ...isoRange('2029-02-01', '2029-02-28')]);
  });

  it('returns to the month of a new today after browsing back', () => {
    renderView({ habitsToday: '2026-12-31' });
    fireEvent.click(screen.getByTestId('habits-mode-month'));
    fireEvent.click(screen.getByTestId('habits-month-prev'));
    fireEvent.click(screen.getByTestId('habits-month-prev'));
    expect(screen.getByTestId('habits-month-title').textContent).toBe('październik 2026');

    setToday('2027-01-01');
    expect(screen.getByTestId('habits-month-title').textContent).toBe('styczeń 2027');
    expect((screen.getByTestId('habits-month-next') as HTMLButtonElement).disabled).toBe(true);
    const enabled = monthCells().filter((c) => c.tagName === 'BUTTON' && !(c as HTMLButtonElement).disabled);
    expect(enabled.map((c) => cellDate(c, 'habit-month-cell-h1-'))).toEqual(['2027-01-01']);
  });

  it('scores done days against planned weekdays and cycles a boolean cell', () => {
    renderView({
      habitsToday: '2026-12-31',
      habits: [
        habit({
          scheduleKind: 'weekdays',
          weekdays: [1],
          completedDates: ['2026-12-07', '2026-12-08'],
          skippedDates: ['2026-12-14'],
        }),
      ],
    });
    fireEvent.click(screen.getByTestId('habits-mode-month'));
    const card = screen.getByTestId('habit-month-card-h1');
    // Mondays in December 2026: 7, 14, 21, 28 — four planned days, two done.
    expect(within(card).getByText('2/4')).toBeTruthy();
    expect(screen.getByTestId('habit-month-cell-h1-2026-12-14').textContent).toBe('–');
    expect(screen.getByTestId('habit-month-cell-h1-2026-12-15').className).toContain(
      'habit-month__cell--offday',
    );

    fireEvent.click(screen.getByTestId('habit-month-cell-h1-2026-12-07'));
    fireEvent.click(screen.getByTestId('habit-month-cell-h1-2026-12-14'));
    fireEvent.click(screen.getByTestId('habit-month-cell-h1-2026-12-21'));
    expect(actions.logHabit.mock.calls).toEqual([
      [{ habitId: 'h1', date: '2026-12-07', state: 'skipped' }],
      [{ habitId: 'h1', date: '2026-12-14', state: 'clear' }],
      [{ habitId: 'h1', date: '2026-12-21', state: 'done' }],
    ]);
  });
});

describe('HabitsView — year grid', () => {
  it('ends on the Sunday of the week of 2026-12-31 and disables the days after today', () => {
    renderView({ habitsToday: '2026-12-31' });
    fireEvent.click(screen.getByTestId('habits-mode-year'));
    const cells = yearCells();
    expect(cells).toHaveLength(53 * 7);
    expect(cells.map((c) => cellDate(c, 'habit-year-cell-h1-'))).toEqual(isoRange('2025-12-29', '2027-01-03'));
    expect(cells.filter((c) => c.disabled).map((c) => cellDate(c, 'habit-year-cell-h1-'))).toEqual(
      isoRange('2027-01-01', '2027-01-03'),
    );

    setToday('2027-01-03');
    expect(yearCells().map((c) => cellDate(c, 'habit-year-cell-h1-')).at(-1)).toBe('2027-01-03');
    expect(yearCells().filter((c) => c.disabled)).toHaveLength(0);
  });

  it('contains the leap day and keeps every column a Monday-to-Sunday week', () => {
    renderView({
      habitsToday: '2028-02-29',
      habits: [{ ...BREATHING, valuesByDate: { '2028-02-29': 6, '2028-02-28': 9, '2028-02-27': 12, '2028-02-26': 1 } }],
    });
    fireEvent.click(screen.getByTestId('habits-mode-year'));
    const dates = yearCells('h2').map((c) => cellDate(c, 'habit-year-cell-h2-'));
    expect(dates).toEqual(isoRange('2027-03-01', '2028-03-05'));
    for (let i = 0; i < dates.length; i += 7) {
      expect(new Date(`${dates[i]}T00:00:00Z`).getUTCDay()).toBe(1);
    }
    const cell = (iso: string) => screen.getByTestId(`habit-year-cell-h2-${iso}`) as HTMLButtonElement;
    expect(cell('2028-02-29').disabled).toBe(false);
    expect(cell('2028-03-01').disabled).toBe(true);
    expect(cell('2028-02-29').className).toContain('habit-year__cell--l2');
    expect(cell('2028-02-28').className).toContain('habit-year__cell--l3');
    expect(cell('2028-02-27').className).toContain('habit-year__cell--l4');
    expect(cell('2028-02-26').className).toContain('habit-year__cell--l1');
    expect(cell('2028-02-29').getAttribute('aria-label')).toBe(
      'Ćwiczenia oddechowe żółwia — 2028-02-29: 6 / 12',
    );
  });
});

describe('HabitsView — numeric value popover', () => {
  function openPopover(iso = '2026-12-31') {
    fireEvent.click(screen.getByTestId('habits-mode-month'));
    fireEvent.click(screen.getByTestId(`habit-month-cell-h2-${iso}`));
    return screen.getByTestId('habit-value-popover');
  }

  it('opens on the target value, takes a comma decimal and logs it on Save', () => {
    renderView({ habits: [BREATHING] });
    const popover = openPopover('2026-12-30');
    expect(popover.getAttribute('aria-label')).toBe('Ćwiczenia oddechowe żółwia · 2026-12-30');
    expect(within(popover).getByText('łyków')).toBeTruthy();
    const input = screen.getByTestId('habit-value-input') as HTMLInputElement;
    expect(input.value).toBe('12');
    fireEvent.change(input, { target: { value: '2,5' } });
    fireEvent.click(screen.getByTestId('habit-value-save'));
    expect(screen.queryByTestId('habit-value-popover')).toBeNull();
    expect(actions.logHabit).toHaveBeenCalledWith({ habitId: 'h2', date: '2026-12-30', state: 'done', value: 2.5 });
  });

  it('opens on the logged value and commits with Enter', () => {
    renderView({ habits: [{ ...BREATHING, valuesByDate: { '2026-12-31': 7.5 } }] });
    openPopover();
    const input = screen.getByTestId('habit-value-input') as HTMLInputElement;
    expect(input.value).toBe('7.5');
    fireEvent.change(input, { target: { value: '8' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(actions.logHabit).toHaveBeenCalledWith({ habitId: 'h2', date: '2026-12-31', state: 'done', value: 8 });
    expect(screen.queryByTestId('habit-value-popover')).toBeNull();
  });

  it('refuses zero, negative and non-numeric values and stays open', () => {
    renderView({ habits: [BREATHING] });
    openPopover();
    const input = screen.getByTestId('habit-value-input') as HTMLInputElement;
    for (const value of ['0', '-3', 'dużo', '']) {
      fireEvent.change(input, { target: { value } });
      fireEvent.click(screen.getByTestId('habit-value-save'));
      expect(screen.getByTestId('habit-value-error').textContent).toBe('Podaj liczbę większą od zera');
      expect(input.getAttribute('aria-invalid')).toBe('true');
    }
    fireEvent.change(input, { target: { value: '1' } });
    expect(screen.queryByTestId('habit-value-error')).toBeNull();
    expect(actions.logHabit).not.toHaveBeenCalled();
  });

  it('skips and clears the day without a value', () => {
    renderView({ habits: [BREATHING] });
    openPopover();
    fireEvent.click(screen.getByTestId('habit-value-skip'));
    openPopover('2026-12-29');
    fireEvent.click(screen.getByTestId('habit-value-clear'));
    expect(actions.logHabit.mock.calls).toEqual([
      [{ habitId: 'h2', date: '2026-12-31', state: 'skipped', value: undefined }],
      [{ habitId: 'h2', date: '2026-12-29', state: 'clear', value: undefined }],
    ]);
  });

  it('closes on Escape without logging', () => {
    renderView({ habits: [BREATHING] });
    openPopover();
    press('Escape', window);
    expect(screen.queryByTestId('habit-value-popover')).toBeNull();

    openPopover();
    fireEvent.keyDown(screen.getByTestId('habit-value-input'), { key: 'Escape' });
    expect(screen.queryByTestId('habit-value-popover')).toBeNull();
    expect(actions.logHabit).not.toHaveBeenCalled();
  });

  it('closes on a press outside, stays open on a press inside, and closes with Close', () => {
    renderView({ habits: [BREATHING] });
    const popover = openPopover();
    fireEvent.mouseDown(screen.getByTestId('habit-value-input'));
    fireEvent.mouseDown(popover);
    expect(screen.getByTestId('habit-value-popover')).toBe(popover);

    fireEvent.mouseDown(screen.getByTestId('habits-month-title'));
    expect(screen.queryByTestId('habit-value-popover')).toBeNull();

    openPopover();
    fireEvent.mouseDown(document.body);
    expect(screen.queryByTestId('habit-value-popover')).toBeNull();

    openPopover();
    fireEvent.click(screen.getByRole('button', { name: 'Zamknij' }));
    expect(screen.queryByTestId('habit-value-popover')).toBeNull();
    expect(actions.logHabit).not.toHaveBeenCalled();
  });

  it('opens from the habit title in the 14-day table for today', () => {
    renderView({ habitsToday: '2027-01-01', habits: [BREATHING] });
    fireEvent.click(screen.getByText('Ćwiczenia oddechowe żółwia'));
    expect(screen.getByTestId('habit-value-popover').getAttribute('aria-label')).toBe(
      'Ćwiczenia oddechowe żółwia · 2027-01-01',
    );
  });
});

describe('HabitsView — numeric stepper', () => {
  // [targetValue, expected step]: niceNumericStep picks about a quarter of the target, rounded.
  const STEPS: Array<[number | undefined, number]> = [
    [undefined, 0.25],
    [0, 1],
    [-4, 1],
    [1, 0.25],
    [1.9, 0.25],
    [2, 0.5],
    [2.5, 0.5],
    [3.9, 0.5],
    [4, 1],
    [7.9, 1],
    [8, 2],
    [10, 3],
    [12, 3],
    [18, 5],
    [19.9, 5],
    [20, 5],
    [30, 10],
    [40, 10],
    [44, 10],
    [60, 15],
    [100, 25],
    [1000, 250],
  ];

  it.each(STEPS)('steps by the nice step for target %s', (targetValue, step) => {
    renderView({ habitsToday: '2026-12-31', habits: [{ ...BREATHING, targetValue, todayValue: 1000 }] });
    fireEvent.click(screen.getByTestId('habit-numeric-inc-h2'));
    fireEvent.click(screen.getByTestId('habit-numeric-dec-h2'));
    expect(actions.logHabit.mock.calls).toEqual([
      [{ habitId: 'h2', date: '2026-12-31', state: 'done', value: 1000 + step }],
      [{ habitId: 'h2', date: '2026-12-31', state: 'done', value: 1000 - step }],
    ]);
  });

  it('never goes below zero and clears the day at zero', () => {
    renderView({ habits: [{ ...BREATHING, targetValue: 1, todayValue: 0.1 }] });
    fireEvent.click(screen.getByTestId('habit-numeric-dec-h2'));
    expect(actions.logHabit).toHaveBeenLastCalledWith({ habitId: 'h2', date: '2026-12-31', state: 'clear', value: 0 });
  });

  it('falls back to the logged value of today when todayValue is missing', () => {
    renderView({ habits: [{ ...BREATHING, valuesByDate: { '2026-12-31': 6 } }] });
    expect(screen.getByTestId('habit-numeric-value-h2').textContent).toBe('6 / 12 łyków');
    fireEvent.click(screen.getByTestId('habit-numeric-inc-h2'));
    expect(actions.logHabit).toHaveBeenLastCalledWith({ habitId: 'h2', date: '2026-12-31', state: 'done', value: 9 });
  });

  it('edits the value inline with a comma decimal and ignores a negative one', () => {
    renderView({ habits: [{ ...BREATHING, todayValue: 12 }] });
    expect(screen.getByTestId('habit-numeric-h2').className).toContain('habit-numeric--met');
    fireEvent.click(screen.getByTestId('habit-numeric-value-h2'));
    const input = screen.getByTestId('habit-numeric-input-h2') as HTMLInputElement;
    expect(input.value).toBe('12');
    fireEvent.change(input, { target: { value: '3,5' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(actions.logHabit).toHaveBeenLastCalledWith({ habitId: 'h2', date: '2026-12-31', state: 'done', value: 3.5 });

    fireEvent.click(screen.getByTestId('habit-numeric-value-h2'));
    fireEvent.change(screen.getByTestId('habit-numeric-input-h2'), { target: { value: '-1' } });
    fireEvent.blur(screen.getByTestId('habit-numeric-input-h2'));
    expect(actions.logHabit).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByTestId('habit-numeric-value-h2'));
    fireEvent.keyDown(screen.getByTestId('habit-numeric-input-h2'), { key: 'Escape' });
    expect(screen.queryByTestId('habit-numeric-input-h2')).toBeNull();
  });
});

describe('HabitsView — keyboard shortcuts', () => {
  it('switches modes, pages months and opens the new-habit form from the page', () => {
    renderView({ habitsToday: '2027-01-15' });
    expect(currentMode()).toBe('14d');
    press('2');
    expect(currentMode()).toBe('month');
    press('[');
    expect(screen.getByTestId('habits-month-title').textContent).toBe('grudzień 2026');
    press(']');
    press(']');
    expect(screen.getByTestId('habits-month-title').textContent).toBe('styczeń 2027');
    press('3');
    expect(currentMode()).toBe('year');
    press('[');
    press('1');
    expect(currentMode()).toBe('14d');
    expect(screen.queryByTestId('habit-form-modal')).toBeNull();
    press('n');
    expect(screen.getByTestId('habit-form-modal')).toBeTruthy();
  });

  it('pages months only in the month view', () => {
    renderView({ habitsToday: '2027-01-15' });
    press('[');
    press('2');
    expect(screen.getByTestId('habits-month-title').textContent).toBe('styczeń 2027');
  });

  it('ignores modified keys', () => {
    renderView();
    press('2', document.body, { ctrlKey: true });
    press('2', document.body, { metaKey: true });
    press('2', document.body, { altKey: true });
    expect(currentMode()).toBe('14d');
  });

  function field(tag: 'input' | 'textarea' | 'select' | 'div') {
    const el = document.createElement(tag);
    if (tag === 'div') {
      el.setAttribute('contenteditable', 'true');
      // jsdom does not compute isContentEditable from the attribute.
      Object.defineProperty(el, 'isContentEditable', { value: true });
    }
    document.body.appendChild(el);
    return el;
  }

  it.each(['input', 'textarea', 'select', 'div'] as const)('ignores keys typed into a %s', (tag) => {
    renderView({ habitsToday: '2027-01-15' });
    const el = field(tag);
    for (const key of ['2', '3', 'n', 'N']) press(key, el);
    expect(currentMode()).toBe('14d');
    expect(screen.queryByTestId('habit-form-modal')).toBeNull();

    press('2');
    expect(currentMode()).toBe('month');
    press('[', el);
    expect(screen.getByTestId('habits-month-title').textContent).toBe('styczeń 2027');
  });

  it('ignores keys while its own value popover or form is open', () => {
    renderView({ habits: [BREATHING] });
    fireEvent.click(screen.getByText('Ćwiczenia oddechowe żółwia'));
    press('2');
    press('n');
    expect(currentMode()).toBe('14d');
    expect(screen.queryByTestId('habit-form-modal')).toBeNull();
    press('Escape', window);

    press('n');
    expect(screen.getByTestId('habit-form-modal')).toBeTruthy();
    press('3');
    expect(currentMode()).toBe('14d');
  });

  it.each(['paletteOpen', 'switcherOpen', 'shortcutsOpen'])('ignores keys while %s', (flag) => {
    renderView({ [flag]: true });
    press('2');
    press('n');
    expect(currentMode()).toBe('14d');
    expect(screen.queryByTestId('habit-form-modal')).toBeNull();
  });

  it.each(['dialog', 'alertdialog'])('ignores keys pressed on a control inside another open %s', (role) => {
    renderView();
    const dialog = document.createElement('div');
    dialog.setAttribute('role', role);
    const button = document.createElement('button');
    dialog.appendChild(button);
    document.body.appendChild(dialog);
    press('2', button);
    press('n', button);
    expect(currentMode()).toBe('14d');
    expect(screen.queryByTestId('habit-form-modal')).toBeNull();
  });

  it('ignores keys while the habits plugin is disabled', () => {
    renderView({ extensions: [{ id: 'nawyki', name: 'Nawyki', enabled: false }] });
    expect(screen.getByTestId('habits-plugin-disabled')).toBeTruthy();
    press('n');
    expect(screen.queryByTestId('habit-form-modal')).toBeNull();
  });
});

describe('HabitsView — malformed today', () => {
  // A fixed local noon, so the local calendar date is 2026-12-16 in every time zone.
  const LOCAL_NOW = new Date(2026, 11, 16, 12, 0, 0);

  it.each(['', 'not-a-date', '2026-02-30', '2026-13-01', '2026-1-5', ' 2026-12-16'])(
    'renders %j on the local date without NaN, invalid or duplicate dates',
    (bad) => {
      vi.useFakeTimers({ toFake: ['Date'] });
      vi.setSystemTime(LOCAL_NOW);
      const consoleError = vi.spyOn(console, 'error');
      const { container } = renderView({
        habitsToday: bad,
        habits: [habit(), { ...BREATHING, last14Days: Array.from({ length: 14 }, () => false) }],
      });

      const check = () => {
        const labels = Array.from(container.querySelectorAll('[aria-label]'), (el) => el.getAttribute('aria-label'));
        expect(container.textContent).not.toMatch(/NaN|Invalid/);
        expect(labels.join('\n')).not.toMatch(/NaN|Invalid/);
      };

      check();
      expect(heatmapDates()).toEqual(isoRange('2026-12-03', '2026-12-16'));
      expect(heatmapDates('h2')).toEqual(isoRange('2026-12-03', '2026-12-16'));

      fireEvent.click(screen.getByText('Ćwiczenia oddechowe żółwia'));
      expect(screen.getByTestId('habit-value-popover').getAttribute('aria-label')).toBe(
        'Ćwiczenia oddechowe żółwia · 2026-12-16',
      );
      press('Escape', window);
      fireEvent.click(screen.getByTestId('habit-numeric-inc-h2'));
      expect(actions.logHabit).toHaveBeenLastCalledWith({ habitId: 'h2', date: '2026-12-16', state: 'done', value: 3 });

      fireEvent.click(screen.getByTestId('habits-mode-month'));
      check();
      expect(screen.getByTestId('habits-month-title').textContent).toBe('grudzień 2026');
      const enabled = monthCells().filter((c) => c.tagName === 'BUTTON' && !(c as HTMLButtonElement).disabled);
      expect(enabled.map((c) => cellDate(c, 'habit-month-cell-h1-'))).toEqual(isoRange('2026-12-01', '2026-12-16'));
      expect(screen.getByTestId('habit-month-cell-h1-2026-12-16').className).toContain('habit-month__cell--today');

      fireEvent.click(screen.getByTestId('habits-mode-year'));
      check();
      const year = yearCells();
      expect(year.map((c) => cellDate(c, 'habit-year-cell-h1-')).at(-1)).toBe('2026-12-20');
      expect(year.filter((c) => c.disabled).map((c) => cellDate(c, 'habit-year-cell-h1-'))).toEqual(
        isoRange('2026-12-17', '2026-12-20'),
      );

      const keyWarnings = consoleError.mock.calls.filter((args) => String(args[0]).includes('same key'));
      expect(keyWarnings).toEqual([]);
    },
  );

  it('keeps a valid today exactly as given, whatever the clock says', () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(LOCAL_NOW);
    renderView({ habitsToday: '2028-02-29' });
    expect(screen.getByText('2028-02-29')).toBeTruthy();
    expect(heatmapDates().at(-1)).toBe('2028-02-29');
  });
});

describe('HabitsView — invalid and monthly schedules', () => {
  it.each([
    ['en', 'Schedule not understood: “every other Tuesday”'],
    ['pl', 'Niezrozumiały harmonogram: „every other Tuesday”'],
    ['de', 'Zeitplan nicht verstanden: „every other Tuesday“'],
  ] as const)(
    'shows an invalid schedule as a problem in %s without statistics across all views',
    async (lang, expectedMessage) => {
      const actualStore = (
        await vi.importActual<typeof import('@/store/appStore')>('@/store/appStore')
      ).useAppStore;
      const prevLang = actualStore.getState().language;
      actualStore.setState({ language: lang });
      try {
        const invalidHabit = habit({
          id: 'h-bad',
          name: 'Wtorek co dwa tygodnie',
          scheduleKind: 'invalid',
          scheduleRaw: 'every other Tuesday',
          targetPerWeek: 0,
          last14Days: [],
          completedToday: false,
          streak: 0,
          bestStreak: 0,
          completionRate30d: 0,
        });
        const validDone = habit({
          id: 'h-ok',
          name: 'Medytacja',
          completedToday: true,
          streak: 4,
          bestStreak: 4,
          last14Days: [...Array.from({ length: 13 }, () => false), true],
        });

        renderView({
          language: lang,
          habitsToday: '2026-12-31',
          habits: [validDone, invalidHabit],
        });

        // Header summary and KPI strip count only the valid habit (1/1, never 1/2).
        expect(screen.getByTestId('habits-today-summary').textContent).toContain('1');
        expect(screen.getByTestId('habits-today-summary').textContent).not.toContain('2');
        expect(screen.getByTestId('habits-kpi-strip').textContent).toContain('1/1');

        // 14-day view: problem shown with no checkbox, heatmap, or streak (and no static role="alert").
        expect(screen.getByTestId('habit-problem-h-bad')).toBeTruthy();
        expect(screen.getByTestId('habit-schedule-h-bad').textContent).toBe(expectedMessage);
        expect(screen.getByTestId('habit-schedule-h-bad').getAttribute('role')).toBeNull();
        expect(screen.queryByRole('checkbox', { name: 'Wtorek co dwa tygodnie' })).toBeNull();
        expect(screen.queryByTestId('habit-heatmap-h-bad')).toBeNull();
        expect(screen.queryByTestId('habit-streak-h-bad')).toBeNull();

        // Month view: problem card has no calendar grid.
        fireEvent.click(screen.getByTestId('habits-mode-month'));
        expect(screen.getByTestId('habit-problem-h-bad')).toBeTruthy();
        expect(screen.getByTestId('habit-schedule-h-bad').textContent).toBe(expectedMessage);
        expect(screen.getByTestId('habit-schedule-h-bad').getAttribute('role')).toBeNull();
        expect(screen.queryByTestId('habit-month-cell-h-bad-2026-12-31')).toBeNull();

        // Year view: problem row has no year grid or streak/rate stats.
        fireEvent.click(screen.getByTestId('habits-mode-year'));
        expect(screen.getByTestId('habit-problem-h-bad')).toBeTruthy();
        expect(screen.getByTestId('habit-schedule-h-bad').textContent).toBe(expectedMessage);
        expect(screen.getByTestId('habit-schedule-h-bad').getAttribute('role')).toBeNull();
        expect(screen.queryByTestId('habit-year-best-streak-h-bad')).toBeNull();
        expect(screen.queryByTestId('habit-year-rate30-h-bad')).toBeNull();
        expect(screen.queryByTestId('habit-year-cell-h-bad-2026-12-31')).toBeNull();
      } finally {
        cleanup();
        actualStore.setState({ language: prevLang });
      }
    },
  );

  it('displays server-formatted monthly schedule labels and marks non-target days as offdays', () => {
    const monthly = habit({
      id: 'h-month',
      name: 'Opłaty',
      scheduleKind: 'monthDay',
      monthDay: 15,
      targetPerWeek: 0,
      scheduleLabel: 'co miesiąc 15.',
      completionRate30d: 100,
      completedDates: ['2026-12-15'],
    });
    renderView({
      language: 'pl',
      habitsToday: '2026-12-31',
      habits: [monthly],
    });
    expect(screen.getByTestId('habit-schedule-h-month').textContent).toBe('co miesiąc 15.');
    fireEvent.click(screen.getByTestId('habits-mode-month'));
    const card = screen.getByTestId('habit-month-card-h-month');
    expect(within(card).getByText('1/1')).toBeTruthy();
    expect(screen.getByTestId('habit-month-cell-h-month-2026-12-15').className).not.toContain(
      'habit-month__cell--offday',
    );
    expect(screen.getByTestId('habit-month-cell-h-month-2026-12-14').className).toContain(
      'habit-month__cell--offday',
    );
  });

  it.each([
    [
      'monthDay',
      habit({
        id: 'h-md',
        name: 'Rachunki',
        scheduleKind: 'monthDay',
        monthDay: 15,
        targetPerWeek: 0,
        scheduleLabel: 'co miesiąc 15.',
      }),
    ],
    [
      'everyNDays',
      habit({
        id: 'h-2d',
        name: 'Bieganie',
        scheduleKind: 'everyNDays',
        scheduleInterval: 2,
        targetPerWeek: 0,
        scheduleLabel: 'co 2 dni',
      }),
    ],
    [
      'timesPerPeriod',
      habit({
        id: 'h-tp',
        name: 'Przegląd',
        scheduleKind: 'timesPerPeriod',
        schedulePeriod: 'month',
        scheduleTimes: 1,
        targetPerWeek: 0,
        scheduleLabel: 'raz w miesiącu',
      }),
    ],
    [
      'biweekly weekdays',
      habit({
        id: 'h-2w',
        name: 'Poniedziałki',
        scheduleKind: 'weekdays',
        weekdays: [1],
        scheduleInterval: 2,
        targetPerWeek: 0,
        scheduleLabel: 'co 2 tygodnie w pn.',
      }),
    ],
    [
      'invalid',
      habit({
        id: 'h-inv',
        name: 'Zepsuty',
        scheduleKind: 'invalid',
        scheduleRaw: 'every other Tuesday',
        targetPerWeek: 0,
        last14Days: [],
      }),
    ],
  ])(
    'renaming a %s habit in the form does not send scheduleKind/weekdays/targetPerWeek',
    async (_label, entry) => {
      renderView({ language: 'pl', habitsToday: '2026-12-31', habits: [entry] });
      fireEvent.click(screen.getByTestId(`habit-edit-${entry.id}`));
      expect(screen.getByTestId('habit-form-schedule-note')).toBeTruthy();
      fireEvent.change(screen.getByTestId('habit-form-name'), {
        target: { value: `${entry.name} 2` },
      });
      await act(async () => {
        fireEvent.click(screen.getByTestId('habit-form-save'));
      });
      expect(actions.updateHabit).toHaveBeenCalledTimes(1);
      const sent = actions.updateHabit.mock.calls[0]?.[0] as Record<string, unknown>;
      expect(sent.name).toBe(`${entry.name} 2`);
      expect(sent.scheduleKind).toBeUndefined();
      expect(sent.targetPerWeek).toBeUndefined();
      expect(sent.weekdays).toBeUndefined();
    },
  );

  it('a form that changes the schedule alone sends no name', async () => {
    // Meanwhile a second habit may have given this one its tags back: the name in the form is then
    // neither the one stored nor the one shown, and would rename the habit.
    renderView({ language: 'pl', habits: [habit({ id: 'h-m', name: 'Medytacja' })] });
    fireEvent.click(screen.getByTestId('habit-edit-h-m'));
    fireEvent.click(screen.getByTestId('habit-form-schedule-days'));
    await act(async () => {
      fireEvent.click(screen.getByTestId('habit-form-save'));
    });
    expect(actions.updateHabit).toHaveBeenCalledTimes(1);
    const sent = actions.updateHabit.mock.calls[0]?.[0] as Record<string, unknown>;
    expect(sent.scheduleKind).toBe('weekdays');
    expect(sent).not.toHaveProperty('name');
  });

  it.each([
    ['en', '3 months', 'Completion: 100%'],
    ['pl', '3 miesiące', 'Realizacja: 100%'],
    ['de', '3 Monate', 'Erfüllung: 100%'],
  ] as const)(
    'renders timesPerPeriod streak unit and completion rate label in %s without fake month ratios',
    async (lang, expectedStreak, expectedRate) => {
      const actualStore = (
        await vi.importActual<typeof import('@/store/appStore')>('@/store/appStore')
      ).useAppStore;
      const prevLang = actualStore.getState().language;
      actualStore.setState({ language: lang });
      try {
        const monthlyTimes = habit({
          id: 'h-tpp',
          name: 'Budżet',
          scheduleKind: 'timesPerPeriod',
          schedulePeriod: 'month',
          scheduleTimes: 1,
          targetPerWeek: 0,
          scheduleLabel: 'raz w miesiącu',
          streak: 3,
          bestStreak: 3,
          streakUnit: 'months',
          completionRate: 100,
          completionRate30d: 100,
          completedDates: ['2026-10-10', '2026-11-10', '2026-12-10'],
        });
        renderView({ language: lang, habitsToday: '2026-12-22', habits: [monthlyTimes] });

        expect(screen.getByTestId('habit-streak-h-tpp').textContent).toBe(expectedStreak);

        fireEvent.click(screen.getByTestId('habits-mode-month'));
        // Shows monthly period score (1/1), never 1/22.
        expect(screen.getByTestId('habit-month-score-h-tpp').textContent).toBe('1/1');

        fireEvent.click(screen.getByTestId('habits-mode-year'));
        expect(screen.getByTestId('habit-year-best-streak-h-tpp').textContent).toContain(
          expectedStreak,
        );
        expect(screen.getByTestId('habit-year-rate30-h-tpp').textContent).toBe(expectedRate);
      } finally {
        cleanup();
        actualStore.setState({ language: prevLang });
      }
    },
  );

  it('uses server scheduledDates for everyNDays and shows a dash when a month or window has no due date', () => {
    const everyTwoDays = habit({
      id: 'h-2d',
      name: 'Bieganie',
      scheduleKind: 'everyNDays',
      scheduleInterval: 2,
      targetPerWeek: 0,
      scheduleLabel: 'co 2 dni',
      streak: 3,
      bestStreak: 3,
      streakUnit: 'times',
      completionRate: 100,
      completionRate30d: 100,
      scheduledDates: ['2026-12-18', '2026-12-20', '2026-12-22', '2026-12-24'],
      completedDates: ['2026-12-18', '2026-12-20', '2026-12-22'],
    });
    const biMonthly = habit({
      id: 'h-2m',
      name: 'Przegląd',
      scheduleKind: 'monthDay',
      monthDay: 1,
      scheduleInterval: 2,
      targetPerWeek: 0,
      scheduleLabel: 'co 2 miesiące 1.',
      streak: 0,
      bestStreak: 0,
      streakUnit: 'times',
      completionRate: null,
      completionRate30d: 0,
      scheduledDates: [],
      completedDates: [],
    });

    renderView({
      language: 'pl',
      habitsToday: '2026-12-22',
      habits: [everyTwoDays, biMonthly],
    });

    // 14d view: streak unit is "3 razy", and biMonthly with no due date shows "—" (not 0%).
    expect(screen.getByTestId('habit-streak-h-2d').textContent).toBe('3 razy');
    const biMonthlyRow = document.querySelector('[data-habit-id="h-2m"]') as HTMLElement;
    expect(within(biMonthlyRow).getByText('—')).toBeTruthy();

    // Month view: everyTwoDays scores 3/3 (not 3/22) and marks 2026-12-19 as offday;
    // biMonthly has no due date in Dec 2026 and shows "—" (not 0/1).
    fireEvent.click(screen.getByTestId('habits-mode-month'));
    expect(screen.getByTestId('habit-month-score-h-2d').textContent).toBe('3/3');
    expect(screen.getByTestId('habit-month-cell-h-2d-2026-12-18').className).not.toContain(
      'habit-month__cell--offday',
    );
    expect(screen.getByTestId('habit-month-cell-h-2d-2026-12-19').className).toContain(
      'habit-month__cell--offday',
    );
    expect(screen.getByTestId('habit-month-score-h-2m').textContent).toBe('—');

    // Year view: biMonthly shows "Realizacja: —", not "0%".
    fireEvent.click(screen.getByTestId('habits-mode-year'));
    expect(screen.getByTestId('habit-year-rate30-h-2m').textContent).toBe('Realizacja: —');
  });

  it('shows a warning toast when toggling a habit fails to write to the journal', async () => {
    const failingToggle = vi.fn(async () => {
      throw new Error('journal write failed');
    });
    const pushToast = vi.fn();
    const loadHabits = vi.fn(async () => {});
    renderView({ toggleHabit: failingToggle, pushToast, loadHabits });

    fireEvent.click(screen.getByRole('checkbox', { name: 'Książka' }));
    await act(async () => {
      await Promise.resolve();
    });

    expect(failingToggle).toHaveBeenCalledTimes(1);
    expect(pushToast).toHaveBeenCalledWith(expect.objectContaining({ tone: 'warning' }));

    // The habit's name and a day of its heatmap say so, too.
    const name = screen.getByRole('button', { name: 'Książka' });
    const heatmap = screen.getAllByTestId(/^habit-heatmap-/).find((h) => name.closest('.habit-row')?.contains(h))!;
    for (const [calls, button] of [
      [2, name],
      [3, heatmap.querySelectorAll('button')[3]!],
    ] as const) {
      fireEvent.click(button);
      await act(async () => {
        await Promise.resolve();
      });
      expect(failingToggle).toHaveBeenCalledTimes(calls);
      expect(pushToast).toHaveBeenCalledTimes(calls);
      expect(loadHabits, 'the view shows what is saved').toHaveBeenCalledTimes(calls);
    }
  });
});
