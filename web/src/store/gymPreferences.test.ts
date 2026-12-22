import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

// The gym's unit and rest time are one value, the extension's `unit` and `rest` settings: the
// view's controls write them, and every summary reads them.

function harness() {
  const base = createMockTransport({ language: 'pl' });
  const listeners = new Set<(event: ShellEvent) => void>();
  base.subscribe?.((event) => {
    for (const listener of listeners) listener(event);
  });
  const transport: RpcTransport = {
    kind: 'mock',
    call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      return base.call(method, params);
    },
    subscribe: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    dispose: () => base.dispose?.(),
  };
  const client = new BrulionClient(transport);
  return {
    client,
    emit: (event: ShellEvent) => {
      for (const listener of listeners) listener(event);
    },
    async stored(): Promise<Record<string, unknown>> {
      const res = await client.call('extensions.getSettings', { extensionId: 'silownia' });
      return Object.fromEntries(res.rows.map((row) => [row.key, row.value]));
    },
    async write(key: string, value: string | number): Promise<void> {
      await client.call('extensions.setSetting', { extensionId: 'silownia', key, value });
    },
  };
}

const store = () => useAppStore.getState();

describe('gym unit and rest time', () => {
  const initialState = useAppStore.getState();

  afterEach(() => {
    store().dispose?.();
    useAppStore.setState(initialState, true);
  });

  it('keeps the view’s unit in the extension settings', async () => {
    const h = harness();
    useAppStore.setState({ client: h.client });

    await store().setGymUnit('lb');

    expect((await h.stored()).unit).toBe('lb');
    expect(store().gymSummary?.unit).toBe('lb');
    expect(store().gymUnit).toBe('lb');
  });

  it('keeps the view’s rest time in the extension settings', async () => {
    const h = harness();
    useAppStore.setState({ client: h.client });

    await store().setGymRest(180);

    expect((await h.stored()).rest).toBe(180);
    expect(store().gymSummary?.restSeconds).toBe(180);
  });

  it('loads the summary in the unit and rest time of “Settings of Gym”', async () => {
    const h = harness();
    useAppStore.setState({ client: h.client });
    await store().loadGymSummary();
    expect(store().gymSummary?.unit).toBe('kg');

    await h.write('unit', 'lb');
    await h.write('rest', 45);
    await store().loadGymSummary();

    expect(store().gymUnit).toBe('lb');
    expect(store().gymSummary?.unit).toBe('lb');
    expect(store().gymSummary?.restSeconds).toBe(45);
  });

  it('sends no unit of the window’s own: the shell’s setting decides and the answer tells', async () => {
    const h = harness();
    // What another notebook left behind.
    useAppStore.setState({ client: h.client, gymUnit: 'kg' });
    await h.write('unit', 'lb');
    const call = vi.spyOn(h.client, 'call');

    await store().logGymSet({ exercise: 'Przysiad', weight: 135, reps: 5 });
    await store().logGymWeight({ weight: 181 });
    await store().startGymPlan({ planPageId: 'Plany/A.md' });

    for (const [method, params] of call.mock.calls) {
      expect(params, method).not.toHaveProperty('unit');
    }
    expect(store().gymUnit).toBe('lb');
  });

  it('forgets the unit with the notebook it was read from', async () => {
    const h = harness();
    await store().bootstrap(h.client);
    useAppStore.setState({ gymUnit: 'lb' });

    await store().openVault('/inny-notatnik');

    expect(store().gymUnit).toBe('kg');
  });

  it('reloads a shown summary when the extension’s settings change', async () => {
    const h = harness();
    await store().bootstrap(h.client);
    await store().loadGymSummary();

    await h.write('unit', 'lb');
    h.emit({ type: 'extensions.changed', revision: 2 });

    await expect.poll(() => store().gymSummary?.unit).toBe('lb');
  });
});
