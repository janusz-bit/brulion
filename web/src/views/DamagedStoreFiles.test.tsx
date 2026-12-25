import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { RpcCallError, type BrulionClient, type HabitEntry, type UserMacroEntry } from '@/rpc';
import { ShellMacroDialog } from '@/shell/ShellMacroDialog';
import { useAppStore } from '@/store/appStore';
import { HabitsView } from './HabitsView';

/**
 * `.brulion/habits.json` and `.brulion/macros.json` that cannot be read: the shell answers with
 * `fileProblem` and refuses every change (`store_unreadable`). The views must say so instead of
 * showing "No habits tracked yet", which reads as a lost history.
 */

const PRISTINE = useAppStore.getState();
const HABITS_DAMAGED = 'Plik „.brulion/habits.json” jest uszkodzony. Nic w nim nie zmieniono.';
const MACROS_DAMAGED = 'Plik „.brulion/macros.json” jest uszkodzony. Nic w nim nie zmieniono.';
const STILL_UNREAD = 'Nadal nie udało się odczytać pliku';

const HABIT: HabitEntry = {
  id: 'h1',
  name: 'Ćwiczenia żółwia',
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
};

const TODAY_MACRO: UserMacroEntry = {
  id: 'builtin-today',
  name: 'Dzisiejsza data',
  trigger: 'today',
  body: '{{date}}',
  description: '',
  builtIn: true,
  updatedAtMs: 0,
};

const OWN_MACRO: UserMacroEntry = {
  id: 'm1',
  name: 'Podpis',
  trigger: 'podpis',
  body: 'Zażółć gęślą jaźń',
  description: '',
  builtIn: false,
  updatedAtMs: 1,
};

/** The shell, with the files as they are at the moment. */
let damaged = false;
/** What every change is refused with. */
let refusal: { code: string; message: string } | null = null;
/** The user's own macro was deleted on another device. */
let deletedElsewhere = false;
/** Reading waits until the test lets it go. */
let reading: Promise<void> | null = null;
/** Reading fails altogether. */
let broken = false;
const calls: string[] = [];
const refuse = (message: string) =>
  Promise.reject(new RpcCallError(refusal?.message ?? message, refusal?.code ?? 'store_unreadable'));
const read = async <T,>(answer: () => T): Promise<T> => {
  if (reading) await reading;
  if (broken) throw new RpcCallError('Połączenie przerwane', 'internal');
  return answer();
};
const client = {
  call: (method: string) => {
    calls.push(method);
    switch (method) {
      case 'habits.summary':
        return read(() => ({
          today: '2026-12-07',
          habits: damaged ? [] : [HABIT],
          ...(damaged ? { fileProblem: HABITS_DAMAGED } : {}),
        }));
      case 'macros.list':
        return read(() => ({
          macros: damaged || deletedElsewhere ? [TODAY_MACRO] : [OWN_MACRO, TODAY_MACRO],
          ...(damaged ? { fileProblem: MACROS_DAMAGED } : {}),
        }));
      case 'macros.delete':
        return deletedElsewhere
          ? Promise.resolve({ deleted: false, id: 'm1', macros: [TODAY_MACRO] })
          : refuse(MACROS_DAMAGED);
      case 'macros.save':
        return refuse(MACROS_DAMAGED);
      default:
        return refuse(HABITS_DAMAGED);
    }
  },
} as unknown as BrulionClient;

const toasts = () => useAppStore.getState().toasts.map((toast) => toast.message);

/** Holds the next readings; the returned function lets them go. */
function holdReading(): () => Promise<void> {
  let release = () => {};
  reading = new Promise((resolve) => {
    release = resolve;
  });
  return () =>
    act(async () => {
      reading = null;
      release();
    });
}

/** "Try again" while the file is still damaged, while the call fails, and once it is mended. */
async function triesAgain(testId: string, isGone: () => void) {
  const retry = screen.getByTestId(testId);
  retry.focus();
  for (const fails of [false, true]) {
    broken = fails;
    const letGo = holdReading();
    fireEvent.click(retry);
    expect(retry).toHaveAttribute('aria-busy', 'true');
    expect(retry).toHaveFocus();
    // A second press while it reads asks for nothing more.
    const asked = calls.length;
    fireEvent.click(retry);
    expect(calls).toHaveLength(asked);
    await letGo();
    await waitFor(() => expect(toasts()).toContain(STILL_UNREAD));
    expect(retry).toHaveAttribute('aria-busy', 'false');
    expect(retry).toHaveFocus();
    act(() => {
      for (const toast of useAppStore.getState().toasts) {
        useAppStore.getState().dismissToast(toast.id);
      }
    });
  }
  broken = false;
  damaged = false;
  fireEvent.click(retry);
  await waitFor(isGone);
  expect(screen.queryByTestId(testId)).toBeNull();
  await waitFor(() => expect(document.activeElement?.tagName).toMatch(/^H[12]$/));
  expect(toasts()).toEqual([]);
}

beforeEach(() => {
  damaged = false;
  refusal = null;
  deletedElsewhere = false;
  reading = null;
  broken = false;
  calls.length = 0;
  useAppStore.setState({ client, language: 'pl', habits: [HABIT], habitsToday: '2026-12-07' });
});

afterEach(() => {
  cleanup();
  useAppStore.setState(PRISTINE, true);
});

describe('a damaged file of habits', () => {
  it('is told in the view in place of an empty list, and read again on request', async () => {
    damaged = true;
    await act(() => useAppStore.getState().loadHabits());
    render(<HabitsView />);
    expect(screen.getByTestId('habits-file-problem')).toHaveTextContent(HABITS_DAMAGED);
    expect(screen.queryByTestId('habits-empty-state')).toBeNull();
    // Nothing that could only be refused, and no figures of habits nobody could read.
    expect(screen.queryByTestId('habits-add-btn')).toBeNull();
    expect(screen.queryByTestId('habits-today-summary')).toBeNull();
    expect(screen.queryByTestId('habits-kpi-strip')).toBeNull();

    await triesAgain('habits-file-retry-btn', () =>
      expect(screen.queryByTestId('habits-file-problem')).toBeNull(),
    );
    expect(screen.getByRole('heading', { name: 'Nawyki' })).toHaveFocus();
    expect(screen.getByTestId('habits-list')).toHaveTextContent('Ćwiczenia żółwia');
    expect(screen.getByTestId('habits-add-btn')).toBeInTheDocument();
    expect(screen.getByTestId('habits-today-summary')).toBeInTheDocument();
    expect(screen.getByTestId('habits-kpi-strip')).toBeInTheDocument();
  });

  it('hands the focus on also when the file is read without a click', async () => {
    damaged = true;
    await act(() => useAppStore.getState().loadHabits());
    render(<HabitsView />);
    const retry = screen.getByTestId('habits-file-retry-btn');
    retry.focus();
    damaged = false;
    await act(() => useAppStore.getState().loadHabits());
    expect(retry).not.toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Nawyki' })).toHaveFocus();
  });

  it('leaves the focus with whoever went elsewhere while the file was read', async () => {
    damaged = true;
    await act(() => useAppStore.getState().loadHabits());
    render(
      <>
        <button type="button">gdzie indziej</button>
        <HabitsView />
      </>,
    );
    damaged = false;
    const letGo = holdReading();
    fireEvent.click(screen.getByTestId('habits-file-retry-btn'));
    screen.getByText('gdzie indziej').focus();
    await letGo();
    await waitFor(() => expect(screen.queryByTestId('habits-file-problem')).toBeNull());
    expect(screen.getByText('gdzie indziej')).toHaveFocus();
  });

  it('opens no form of a new habit by the N key, until the file can be read', async () => {
    damaged = true;
    await act(() => useAppStore.getState().loadHabits());
    render(<HabitsView />);
    fireEvent.keyDown(window, { key: 'n' });
    expect(screen.queryByRole('dialog')).toBeNull();

    damaged = false;
    await act(() => useAppStore.getState().loadHabits());
    fireEvent.keyDown(window, { key: 'n' });
    expect(screen.getByRole('dialog')).toBeInTheDocument();
  });

  it('says why a tick was refused, and shows it from then on', async () => {
    render(<HabitsView />);
    damaged = true;
    const tick = document.querySelector('[data-habit-id="h1"] button[aria-pressed]');
    expect(tick).not.toBeNull();
    fireEvent.click(tick!);
    await waitFor(() => expect(toasts()).toContain(HABITS_DAMAGED));
    expect(calls).toContain('habits.toggle');
    expect(await screen.findByTestId('habits-file-problem')).toHaveTextContent(HABITS_DAMAGED);
  });

  it.each([
    ['store_too_large', 'Plik „.brulion/habits.json” byłby za duży, aby go potem odczytać.'],
    ['store_changed', 'Inny program wciąż zmienia plik „.brulion/habits.json”.'],
  ])('says in the words of the shell why a tick was refused (%s)', async (code, message) => {
    refusal = { code, message };
    render(<HabitsView />);
    fireEvent.click(document.querySelector('[data-habit-id="h1"] button[aria-pressed]')!);
    await waitFor(() => expect(toasts()).toEqual([message]));
    expect(screen.getByTestId('habits-list')).toBeInTheDocument();
  });
});

describe('a damaged file of macros', () => {
  const open = (options?: { initialMacroId?: string }) => {
    useAppStore.setState({ userMacros: [OWN_MACRO, TODAY_MACRO] });
    useAppStore.getState().openMacroManager(options);
    render(<ShellMacroDialog />);
  };
  const reopen = () => {
    act(() => useAppStore.getState().closeMacroDialog());
    act(() => useAppStore.getState().openMacroManager());
  };

  // The list still has the user's own macro from before the damage, as it has in the app; a tap on
  // the macro's chip in a note opens the editor's pane, which is all that a phone shows then.
  it.each([
    ['from the palette', undefined],
    ['from a chip in a note', { initialMacroId: 'm1' }],
  ])('is told in the window, and the file read each time it opens (%s)', async (_, options) => {
    damaged = true;
    open(options);
    const problem = await screen.findByTestId('macro-file-problem');
    expect(problem).toHaveTextContent(MACROS_DAMAGED);
    // In neither of the panes, as a phone hides one of them.
    expect(problem.closest('.m9b-macros__side, .m9b-macros__editor')).toBeNull();
    expect(screen.getByTestId('macro-item-builtin-today')).toBeInTheDocument();
    expect(screen.queryByTestId('macro-item-m1')).toBeNull();
    expect(screen.queryByText('Nie masz jeszcze własnych makr')).toBeNull();

    // Opened again, with nothing read before.
    act(() => useAppStore.setState({ userMacros: [] }));
    reopen();
    await screen.findByTestId('macro-file-problem');
    expect(screen.queryByText('Nie masz jeszcze własnych makr')).toBeNull();

    // And after the file was mended.
    damaged = false;
    reopen();
    await waitFor(() => expect(screen.queryByTestId('macro-file-problem')).toBeNull());
  });

  it('is read again on request', async () => {
    damaged = true;
    open();
    await screen.findByTestId('macro-file-problem');
    await triesAgain('macro-file-retry-btn', () =>
      expect(screen.queryByTestId('macro-file-problem')).toBeNull(),
    );
    expect(screen.getByRole('heading', { name: 'Makra' })).toHaveFocus();
    expect(screen.getByTestId('macro-item-m1')).toBeInTheDocument();
  });

  it('says why a new macro was not saved, shows it, and keeps what was typed', async () => {
    open();
    await act(async () => {});
    fireEvent.click(screen.getByTestId('macro-new-btn'));
    fireEvent.change(screen.getByTestId('macro-name'), { target: { value: 'Stopka' } });
    fireEvent.change(screen.getByTestId('macro-template'), { target: { value: 'Zażółć' } });
    damaged = true;
    fireEvent.keyDown(screen.getByTestId('macro-template'), { key: 's', ctrlKey: true });
    await waitFor(() => expect(toasts()).toContain(MACROS_DAMAGED));
    expect(await screen.findByTestId('macro-file-problem')).toHaveTextContent(MACROS_DAMAGED);
    expect(screen.queryByTestId('macro-item-m1')).toBeNull();
    expect(screen.getByTestId('macro-template')).toHaveValue('Zażółć');
  });

  it('keeps what was typed into a macro that the list no longer has', async () => {
    open({ initialMacroId: 'm1' });
    await act(async () => {});
    fireEvent.change(screen.getByTestId('macro-template'), { target: { value: 'Z poważaniem' } });
    damaged = true;
    fireEvent.click(screen.getByTestId('macro-save'));
    expect(await screen.findByTestId('macro-file-problem')).toHaveTextContent(MACROS_DAMAGED);
    expect(screen.getByTestId('macro-template')).toHaveValue('Z poważaniem');
    // Closing the window still asks before it throws that away.
    fireEvent.keyDown(screen.getByTestId('macro-template'), { key: 'Escape' });
    expect(await screen.findByTestId('macro-discard-confirm')).toBeInTheDocument();
  });

  it('says why a macro was not deleted, and shows it', async () => {
    open({ initialMacroId: 'm1' });
    await act(async () => {});
    fireEvent.click(screen.getByTestId('macro-delete'));
    damaged = true;
    fireEvent.click(await screen.findByRole('button', { name: 'Usuń' }));
    await waitFor(() => expect(toasts()).toContain(MACROS_DAMAGED));
    expect(await screen.findByTestId('macro-file-problem')).toHaveTextContent(MACROS_DAMAGED);
  });

  it('lets go of a macro that was deleted on another device', async () => {
    deletedElsewhere = true;
    open({ initialMacroId: 'm1' });
    await act(async () => {});
    expect(screen.getByTestId('macro-template')).toHaveValue(OWN_MACRO.body);
    fireEvent.click(screen.getByTestId('macro-delete'));
    fireEvent.click(await screen.findByRole('button', { name: 'Usuń' }));
    await waitFor(() => expect(screen.getByText('Nie masz jeszcze własnych makr')).toBeVisible());
    expect(toasts()).toEqual([]);
  });
});
