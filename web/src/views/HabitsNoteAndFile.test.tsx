import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, it } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type HabitEntry,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { HabitsView } from './HabitsView';

/**
 * A day of a habit stands in two places: as a check in the day's note, and in
 * `.brulion/habits.json`. The open view follows a note that another program changes, says once what
 * is wrong with the file, and asks a locked app nothing.
 */

const DAMAGED = 'Plik „.brulion/habits.json” jest uszkodzony. Nic w nim nie zmieniono.';
const NOT_SAVED = 'Nie udało się zapisać zmiany';
const TODAY = '2026-12-09';

const store = () => useAppStore.getState();
const toasts = () => store().toasts.map((toast) => toast.message);
const ofTheFile = () => screen.queryAllByTestId('habits-file-problem').map((el) => el.textContent);
const settled = () => act(async () => void (await store().refreshCoreData()));

/** The shell the window asks, with the notes and the file as they are at the moment. */
let shell: RpcTransport;
let done: string[];
let damaged: boolean;
/** What a tick is refused with. */
let refusal: RpcCallError;
/** How often the habits were asked for. */
let asked: number;
let listeners: Set<(event: ShellEvent) => void>;

const noteChanged = () =>
  act(async () => {
    const vaultPath = store().vaultPath ?? '';
    for (const tell of listeners) tell({ type: 'vault.changed', vaultPath, reason: 'journal' });
  });

const tick = () => screen.getByRole('checkbox', { name: 'Ćwiczenia' });

beforeEach(async () => {
  useAppStore.setState(useAppStore.getInitialState(), true);
  done = [];
  damaged = false;
  refusal = new RpcCallError(DAMAGED, 'store_unreadable');
  asked = 0;
  listeners = new Set();
  shell = createMockTransport({ language: 'pl', platform: 'linux' });
  await shell.call('lock.configure', { currentPassphrase: 'brulion', newPassphrase: '4829' });
  const { habits } = await shell.call('habits.summary', {});
  const transport: RpcTransport = {
    kind: 'mock',
    call: (async (method: string, params: never) => {
      if (method === 'habits.toggle') throw refusal;
      const answer = await shell.call(method as never, params);
      if (method !== 'habits.summary') return answer;
      asked += 1;
      const habit: HabitEntry = {
        ...habits[0]!,
        name: 'Ćwiczenia',
        kind: 'boolean',
        completedDates: done,
        completedToday: done.includes(TODAY),
      };
      return damaged
        ? { today: TODAY, habits: [], fileProblem: DAMAGED }
        : { today: TODAY, habits: [habit] };
    }) as RpcTransport['call'],
    subscribe: (listener) => {
      listeners.add(listener);
      const off = shell.subscribe(listener);
      return () => {
        listeners.delete(listener);
        off();
      };
    },
  };
  await store().bootstrap(new BrulionClient(transport));
  await store().navigate({ destination: 'habits' });
  render(<HabitsView />);
  await waitFor(() => expect(tick()).toBeInTheDocument());
});

afterEach(() => {
  cleanup();
  store().dispose();
  useAppStore.setState(useAppStore.getInitialState(), true);
});

it('tells once of a tick the file refused and once of the file, also when the notes change', async () => {
  damaged = true;
  fireEvent.click(tick());
  await waitFor(() => expect(ofTheFile()).toHaveLength(1));
  expect(ofTheFile()[0]).toContain(DAMAGED);
  expect(toasts()).toEqual([DAMAGED]);

  // Another program changes the day's note: the file is as damaged as before, and nothing new.
  await noteChanged();
  await settled();
  expect(ofTheFile()).toHaveLength(1);
  expect(toasts()).toEqual([DAMAGED]);

  // The sync brings a good file and the note with the check: the view shows both without a click.
  damaged = false;
  done = [TODAY];
  await noteChanged();
  await waitFor(() => expect(tick()).toBeChecked());
  expect(ofTheFile()).toEqual([]);
  expect(toasts()).toEqual([DAMAGED]);
});

it('tells once of a tick the note refused, and nothing of the file', async () => {
  refusal = new RpcCallError('journals/2026-12-09.md was not written: dysk pełny', 'io_error');
  const before = asked;
  fireEvent.click(tick());
  await waitFor(() => expect(asked).toBe(before + 1));
  expect(toasts()).toEqual([NOT_SAVED]);
  expect(ofTheFile()).toEqual([]);
  expect(tick()).not.toBeChecked();
});

it('asks a locked app nothing, and shows after the unlock what the notes say by then', async () => {
  await act(async () => void (await shell.call('lock.lock', {})));
  await waitFor(() => expect(store().lockStatus.locked).toBe(true));
  const before = asked;
  const read = store().loadHabits;
  let reads = 0;
  const counted = () => {
    reads += 1;
    return read();
  };
  act(() => useAppStore.setState({ loadHabits: counted }));
  done = [TODAY];
  await noteChanged();
  expect([reads, asked]).toEqual([0, before]);
  expect(tick()).not.toBeChecked();

  // Unlocked in another window: this one hears of it from the shell alone.
  await act(async () => void (await shell.call('lock.unlock', { passphrase: '4829' })));
  await waitFor(() => expect(tick()).toBeChecked());
  expect(reads).toBe(1);
});
