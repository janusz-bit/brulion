import { afterEach, describe, expect, it } from 'vitest';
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

/**
 * The mock notebook behind a transport that does what the app's shell does when a command
 * leads somewhere: it emits `navigate` (for whoever ran the command — an extension, an
 * automation, the remote control) and returns the same target. `commands.list`, which the
 * store asks for after a command, is answered only when the test lets it be.
 */
function shellLikeTransport({ emitNavigate = true } = {}) {
  const base = createMockTransport({ language: 'pl' });
  const listeners = new Set<(event: ShellEvent) => void>();
  const calls: string[] = [];
  let holdList = false;
  let releaseList: () => void = () => {};
  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push(method);
      if (method === 'commands.list' && holdList) {
        await new Promise<void>((resolve) => {
          releaseList = resolve;
        });
      }
      const result = await base.call(method, params);
      if (method === 'commands.run' && emitNavigate) {
        const target = (result as RpcResult<'commands.run'>).navigate;
        if (target) {
          for (const listener of listeners) {
            listener({ type: 'navigate', target });
          }
        }
      }
      return result;
    },
    subscribe(listener) {
      listeners.add(listener);
      const stop = base.subscribe(listener);
      return () => {
        listeners.delete(listener);
        stop();
      };
    },
  };
  return {
    transport,
    count: (method: string) => calls.filter((name) => name === method).length,
    /** From now on `commands.list` waits for `release()`. */
    hold: () => {
      holdList = true;
    },
    release: () => releaseList(),
  };
}

const destination = () => useAppStore.getState().activeDestination;

async function until(check: () => boolean, what: string) {
  for (let i = 0; i < 200; i += 1) {
    if (check()) return;
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
  throw new Error(`${what}: not within a second`);
}

describe('a command that leads somewhere navigates once', () => {
  afterEach(() => {
    useAppStore.getState().dispose();
  });

  it('does not throw the view back from where the user went while the command was finishing', async () => {
    const shell = shellLikeTransport();
    await useAppStore.getState().bootstrap(new BrulionClient(shell.transport));
    expect(destination()).toBe('journal');
    shell.hold();

    const running = useAppStore.getState().runCommand('go-calendar');
    await until(() => destination() === 'calendar', 'the command shows the calendar');

    // The user is quicker than the rest of the command (its list of recent commands).
    await useAppStore.getState().navigate({ destination: 'tasks' });
    expect(destination()).toBe('tasks');

    shell.release();
    await running;
    expect(destination()).toBe('tasks');
    // The command is among the recent ones all the same.
    expect(useAppStore.getState().recentCommandIds[0]).toBe('go-calendar');
  });

  it('loads what the view needs once, not once for the event and once for the answer', async () => {
    const shell = shellLikeTransport();
    await useAppStore.getState().bootstrap(new BrulionClient(shell.transport));
    const before = shell.count('calendar.range');

    await useAppStore.getState().runCommand('go-calendar');
    await until(() => shell.count('calendar.range') > before, 'the calendar is loaded');
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(destination()).toBe('calendar');
    expect(shell.count('calendar.range') - before).toBe(1);
    // One step back leads to where the user was.
    expect(useAppStore.getState().historyBack.at(-1)?.destination).toBe('journal');
  });

  it('follows the answer where no event comes (a shell that only answers)', async () => {
    const shell = shellLikeTransport({ emitNavigate: false });
    await useAppStore.getState().bootstrap(new BrulionClient(shell.transport));

    await useAppStore.getState().runCommand('go-tasks');

    expect(destination()).toBe('tasks');
    expect(useAppStore.getState().paletteOpen).toBe(false);
  });

  it('closes the palette after a command that leads nowhere', async () => {
    const shell = shellLikeTransport();
    await useAppStore.getState().bootstrap(new BrulionClient(shell.transport));
    useAppStore.getState().setPaletteOpen(true);
    const runs = shell.count('commands.run');

    await useAppStore.getState().runCommand('toggle-theme');

    expect(shell.count('commands.run')).toBe(runs + 1);
    expect(destination()).toBe('journal');
    expect(useAppStore.getState().paletteOpen).toBe(false);
  });
});
