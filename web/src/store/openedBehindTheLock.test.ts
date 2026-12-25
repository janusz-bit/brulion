import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type RpcMethodName,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { useAppStore } from './appStore';

// A notebook with a PIN opens locked: the shell tells of it and of the lock before it answers the
// call that opened it, and refuses everything else. What the core data does not have (templates,
// attachments, flashcards, extensions …) stayed empty after the PIN until the next open.

const SEJF = '/sejf żółwia';
const LISTS = [
  'templates.list',
  'attachments.list',
  'flashcards.due',
  'extensions.list',
  'periodic.list',
  'backups.list',
  'extensions.contributions',
] as const;

function shell() {
  const base = createMockTransport();
  const listeners = new Set<(event: ShellEvent) => void>();
  const send = (event: ShellEvent) => {
    for (const listener of listeners) listener(event);
  };
  const answered: string[] = [];
  let isLocked = false;
  /** Lets the answers go that wait. */
  let held: Array<() => void> | null = null;
  const refuse = () => {
    if (isLocked) throw new RpcCallError('Aplikacja jest zablokowana.', 'locked');
  };
  const transport: RpcTransport = {
    call: async (method: RpcMethodName, params: never) => {
      if (method === 'lock.status') {
        return { ...(await base.call('lock.status', {})), locked: isLocked } as never;
      }
      if (method === 'vault.open') {
        const status = await base.call(method, params);
        const { path } = params as { path: string };
        isLocked = path === SEJF;
        send({ type: 'vault.changed', vaultPath: path, reason: 'opened' });
        if (isLocked) send({ type: 'lock.changed', locked: true });
        await new Promise((r) => setTimeout(r, 5));
        return { ...(status as object), path } as never;
      }
      refuse();
      const answer = await base.call(method, params);
      if (held && method === 'templates.list') await new Promise<void>((r) => held!.push(r));
      answered.push(method);
      return answer;
    },
    subscribe: (listener: (event: ShellEvent) => void) => {
      const stop = base.subscribe(listener);
      listeners.add(listener);
      return () => {
        stop();
        listeners.delete(listener);
      };
    },
  } as RpcTransport;
  return {
    client: new BrulionClient(transport),
    answered,
    lock: async (locked: boolean) => {
      isLocked = locked;
      send({ type: 'lock.changed', locked });
      await new Promise((r) => setTimeout(r, 0));
    },
    hold: () => {
      held = [];
    },
    waiting: () => held?.length ?? 0,
    letGo: async () => {
      const waiting = held ?? [];
      held = null;
      waiting.forEach((go) => go());
      await new Promise((r) => setTimeout(r, 20));
    },
  };
}

const store = () => useAppStore.getState();
const initial = useAppStore.getState();
const unhandled = vi.fn();
let app: ReturnType<typeof shell>;

beforeEach(async () => {
  unhandled.mockClear();
  process.on('unhandledRejection', unhandled);
  app = shell();
  await store().bootstrap(app.client);
  await vi.waitFor(() => expect(app.answered).toContain('graph.data'));
});

afterEach(() => {
  process.off('unhandledRejection', unhandled);
  store().dispose();
  useAppStore.setState(initial, true);
});

describe('a notebook that opens locked', () => {
  it('has all of its lists once its PIN is given', async () => {
    const isOpen = await store().openVault(SEJF);
    expect(isOpen).toBe(true);
    expect(store().vaultPath).toBe(SEJF);
    expect(store().lockStatus.locked).toBe(true);
    expect(store().templates).toEqual([]);
    app.answered.length = 0;

    await app.lock(false);
    await vi.waitFor(() => expect(store().templates.length).toBeGreaterThan(0));
    expect(app.answered).toEqual(expect.arrayContaining([...LISTS]));
    expect(store().attachmentsHydrated).toBe(true);
    expect(store().backupsInfo).not.toBeNull();
    expect(unhandled).not.toHaveBeenCalled();
  });

  it('reads them once, not after every lock', async () => {
    await store().openVault(SEJF);
    await app.lock(false);
    await vi.waitFor(() => expect(store().templates.length).toBeGreaterThan(0));
    await app.lock(true);
    app.answered.length = 0;
    await app.lock(false);
    await new Promise((r) => setTimeout(r, 50));
    expect(app.answered).toContain('tree.list');
    expect(app.answered).not.toContain('templates.list');
  });

  it('shows nothing that comes after the app locked again, and reads it after the next PIN', async () => {
    await store().openVault(SEJF);
    app.hold();
    await app.lock(false);
    await vi.waitFor(() => expect(app.waiting()).toBe(1));
    await app.lock(true);
    await app.letGo();
    expect(store().templates).toEqual([]);
    expect(store().lockStatus.locked).toBe(true);
    await app.lock(false);
    await vi.waitFor(() => expect(store().templates.length).toBeGreaterThan(0));
  });

  it('gives nothing to another notebook that was opened meanwhile', async () => {
    await store().openVault(SEJF);
    app.hold();
    await app.lock(false);
    await vi.waitFor(() => expect(app.waiting()).toBe(1));
    useAppStore.setState({ vaultPath: '/inny', templates: [] });
    await app.letGo();
    expect(store().templates).toEqual([]);
  });
});
