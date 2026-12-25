import { afterEach, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type HabitEntry,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

/**
 * A habit is shown with its tags only when they tell it apart from another one: a new or renamed
 * habit, or one that is gone, can change how another is called, so the list is read again.
 */

const PRISTINE = useAppStore.getState();

afterEach(() => {
  useAppStore.getState().dispose();
  useAppStore.setState(PRISTINE, true);
});

it('a new, renamed or deleted habit reads the others again', async () => {
  const base = createMockTransport();
  const first = (await base.call('habits.summary', {})).habits[0]!;
  let shown: HabitEntry[] = [{ ...first, id: 'rano', name: 'Medytacja' }];
  const transport: RpcTransport = {
    kind: 'mock',
    call: (async (method: string, params: never) => {
      const summary = await base.call('habits.summary', {});
      if (method === 'habits.summary') return { ...summary, habits: shown };
      if (method === 'habits.create' || method === 'habits.update') {
        const [name, other] =
          method === 'habits.create'
            ? ['Medytacja #wieczór', 'Medytacja #rano']
            : ['Czytanie', 'Medytacja'];
        const habit = { ...first, id: 'nowy', name };
        shown = [{ ...shown[0]!, name: other }, habit];
        return { habit };
      }
      if (method === 'habits.delete') {
        shown = [{ ...shown[0]!, name: 'Joga' }];
        return { deleted: true, habitId: 'nowy' };
      }
      return base.call(method as never, params);
    }) as RpcTransport['call'],
    subscribe: (listener) => base.subscribe(listener),
  };
  const store = useAppStore.getState;
  await store().bootstrap(new BrulionClient(transport));
  await store().loadHabits();
  const names = () => store().habits.map((habit) => habit.name);
  expect(names()).toEqual(['Medytacja']);

  await store().createHabit({ name: 'Medytacja #wieczór', scheduleKind: 'daily', kind: 'boolean' });
  expect(names()).toEqual(['Medytacja #rano', 'Medytacja #wieczór']);
  await store().updateHabit({ habitId: 'nowy', name: 'Czytanie' });
  expect(names()).toEqual(['Medytacja', 'Czytanie']);
  await store().deleteHabit('nowy');
  expect(names()).toEqual(['Joga']);
});

it('a list that was asked for before a tick does not take the tick back', async () => {
  const base = createMockTransport();
  const first = (await base.call('habits.summary', {})).habits[0]!;
  let done = false;
  // The first list asked for from now on waits for its answer.
  let answer: (() => void) | null = null;
  let holds = false;
  const habit = (): HabitEntry => ({ ...first, id: 'rano', completedToday: done });
  const transport: RpcTransport = {
    kind: 'mock',
    call: (async (method: string, params: never) => {
      if (method === 'habits.summary') {
        const summary = { ...(await base.call('habits.summary', {})), habits: [habit()] };
        if (holds) {
          holds = false;
          await new Promise<void>((resolve) => (answer = resolve));
        }
        return summary;
      }
      if (method === 'habits.toggle') {
        done = true;
        return { habit: habit() };
      }
      return base.call(method as never, params);
    }) as RpcTransport['call'],
    subscribe: (listener) => base.subscribe(listener),
  };
  const store = useAppStore.getState;
  await store().bootstrap(new BrulionClient(transport));
  await store().loadHabits();
  holds = true;

  const loading = store().loadHabits();
  await vi.waitFor(() => expect(answer).not.toBeNull());
  await store().toggleHabit('rano');
  answer!();
  await loading;
  expect(store().habits.map((shown) => shown.completedToday)).toEqual([true]);
});
