import { waitFor } from '@testing-library/react';
import { afterEach, expect, it } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type HabitEntry,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

/**
 * A habit's check is a line in the day's note: one changed there by hand, in another program or by
 * the sync shows in the Habits view while it is open, not only when it is opened again.
 */

const PRISTINE = useAppStore.getState();

afterEach(() => {
  useAppStore.getState().dispose();
  useAppStore.setState(PRISTINE, true);
});

it('the open Habits view follows the checks changed in the notes', async () => {
  const base = createMockTransport();
  const listeners = new Set<(event: ShellEvent) => void>();
  let done = ['2026-12-08', '2026-12-09'];
  let asked = 0;
  const transport: RpcTransport = {
    kind: 'mock',
    call: (async (method: string, params: never) => {
      if (method !== 'habits.summary') return base.call(method as never, params);
      asked += 1;
      const summary = await base.call('habits.summary', {});
      const habit: HabitEntry = { ...summary.habits[0]!, name: 'Ćwiczenia', completedDates: done };
      return { ...summary, habits: [habit] };
    }) as RpcTransport['call'],
    subscribe: (listener) => {
      listeners.add(listener);
      const off = base.subscribe(listener);
      return () => {
        listeners.delete(listener);
        off();
      };
    },
  };
  const store = useAppStore.getState;
  await store().bootstrap(new BrulionClient(transport));
  const noteChanged = () => {
    const vaultPath = store().vaultPath ?? '';
    for (const tell of listeners) tell({ type: 'vault.changed', vaultPath, reason: 'journal' });
  };
  const shown = () => store().habits[0]?.completedDates;

  await store().navigate({ destination: 'habits' });
  await waitFor(() => expect(shown()).toEqual(['2026-12-08', '2026-12-09']));
  done = ['2026-12-08'];
  noteChanged();
  await waitFor(() => expect(shown()).toEqual(['2026-12-08']));

  // Elsewhere a changed note asks nothing of the habits: ten years of notes are read for them.
  await store().navigate({ destination: 'tasks' });
  const before = asked;
  noteChanged();
  await store().refreshCoreData();
  expect(asked).toBe(before);
});
