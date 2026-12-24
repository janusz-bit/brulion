import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

/**
 * What the shell says of a file it cannot read (`fileProblem` of `lock.status` and
 * `habits.summary`), from the real start of the store and over a change of the notebook.
 */

const LOCK_UNREAD =
  'Nie udało się odczytać pliku blokady aplikacji na tym urządzeniu, więc notes otworzył się bez PIN-u.';
const HABITS_UNREAD = 'Plik „.brulion/habits.json” jest uszkodzony. Nic w nim nie zmieniono.';

/** The mock notebooks with the answers of some calls changed, as they are at the moment. */
let change: Partial<Record<RpcMethodName, (real: never) => unknown>> = {};

function changedTransport(): RpcTransport {
  const base = createMockTransport({ language: 'pl' });
  return {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const swap = change[method];
      const real = await base.call(method, params);
      return (swap ? await swap(real as never) : real) as RpcResult<M>;
    },
    subscribe: (listener) => base.subscribe(listener),
  };
}

const store = () => useAppStore.getState();
const lockToasts = () => store().toasts.filter((toast) => toast.message === LOCK_UNREAD);
const lockIsUnread = (real: RpcResult<'lock.status'>) => ({
  ...real,
  enabled: false,
  pinConfigured: false,
  fileProblem: LOCK_UNREAD,
});

beforeEach(() => {
  change = {};
});

afterEach(() => {
  store().dispose();
});

describe('an app lock that cannot be read', () => {
  it('is told once at the start of the app, and stays until it is closed', async () => {
    change = { 'lock.status': lockIsUnread };
    await store().bootstrap(new BrulionClient(changedTransport()));
    expect(lockToasts()).toHaveLength(1);
    expect(lockToasts()[0]).toMatchObject({ tone: 'warning', durationMs: 0 });

    // The same notebook is still open: the next answers say nothing new.
    store().dismissToast(lockToasts()[0]!.id);
    await store().loadLockStatus();
    await store().refreshCoreData();
    expect(store().lockStatus.fileProblem).toBe(LOCK_UNREAD);
    expect(lockToasts()).toEqual([]);
  });

  it('is told each time a notebook opens that has such a file, and of no other notebook', async () => {
    await store().bootstrap(new BrulionClient(changedTransport()));
    expect(lockToasts()).toEqual([]);

    change = { 'lock.status': lockIsUnread };
    await store().openVault('/zażółć');
    expect(lockToasts()).toHaveLength(1);

    change = {};
    await store().openVault('/gęślą');
    expect(store().lockStatus.fileProblem).toBeUndefined();
    expect(lockToasts()).toEqual([]);

    change = { 'lock.status': lockIsUnread };
    await store().openVault('/zażółć');
    expect(lockToasts()).toHaveLength(1);

    // From one such notebook straight to another: the toast is closed, and there again.
    store().dismissToast(lockToasts()[0]!.id);
    await store().openVault('/jaźń');
    expect(lockToasts()).toHaveLength(1);
  });

  it('is told by the App Lock window once that is open, and not again when it closes', async () => {
    change = { 'lock.status': lockIsUnread };
    await store().bootstrap(new BrulionClient(changedTransport()));
    expect(lockToasts()).toHaveLength(1);
    store().setAppLockModalOpen(true);
    expect(lockToasts()).toEqual([]);
    store().setAppLockModalOpen(false);
    await store().loadLockStatus();
    expect(lockToasts()).toEqual([]);
  });

  it('is told no more once there is a new PIN', async () => {
    change = { 'lock.status': lockIsUnread };
    await store().bootstrap(new BrulionClient(changedTransport()));
    expect(lockToasts()).toHaveLength(1);
    // The mock notebook has a PIN of its own, which the changed answers hide.
    await store().configureAppLock({ currentPassphrase: 'brulion', newPassphrase: '4829' });
    expect(store().lockStatus.pinConfigured).toBe(true);
    expect(lockToasts()).toEqual([]);
  });
});

describe('a file of habits that cannot be read', () => {
  const habitsUnread = (real: RpcResult<'habits.summary'>) => ({
    ...real,
    habits: [],
    fileProblem: HABITS_UNREAD,
  });

  it('is not told of the next notebook, also when its habits cannot be asked for', async () => {
    change = { 'habits.summary': habitsUnread };
    await store().bootstrap(new BrulionClient(changedTransport()));
    expect(store().habitsFileProblem).toBe(HABITS_UNREAD);

    // The extension is off there: the shell refuses the question.
    const seen: Array<string | null> = [];
    const stop = useAppStore.subscribe((state) => {
      if (state.vaultPath === '/gęślą') seen.push(state.habitsFileProblem);
    });
    change = {
      'habits.summary': () => {
        throw new Error('extension_disabled');
      },
    };
    await store().openVault('/gęślą');
    stop();
    expect(new Set(seen)).toEqual(new Set([null]));
    expect(store().habitsFileProblem).toBeNull();
  });

  it('is not told of the next notebook by an answer that comes late', async () => {
    await store().bootstrap(new BrulionClient(changedTransport()));
    let answer = () => {};
    const late = new Promise<void>((resolve) => {
      answer = resolve;
    });
    change = {
      'habits.summary': async (real: RpcResult<'habits.summary'>) => {
        await late;
        return habitsUnread(real);
      },
    };
    const reading = store().loadHabits();
    change = {};
    await store().openVault('/gęślą');
    answer();
    await reading;
    expect(store().habitsFileProblem).toBeNull();
    expect(store().habits.length).toBeGreaterThan(0);
  });
});

describe('the window of the macros', () => {
  it('closes with its notebook: what it holds would be saved into the next one', async () => {
    await store().bootstrap(new BrulionClient(changedTransport()));
    store().openMacroManager({ initialMacroId: 'm1' });
    expect(store().macroDialog).not.toBeNull();
    await store().openVault('/gęślą');
    expect(store().macroDialog).toBeNull();
  });
});
