// What is typed for another computer's thread, its start field or its terminal belongs to that
// place: it is there when the place is shown again, and leaves it only once it was sent.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import type { RemoteHostStateDto } from '@/rpc';
import { draftSavesOnTheirWay } from '@/shell/draftFlush';
import { unsavedDrafts } from '@/shell/sessionDrafts';
import { useUnsavedSources } from '@/shell/sourceSaves';
import { leaveWindow, useAppStore } from '@/store/appStore';
import { RemoteNewThreadComposer, RemoteThreadCanvas } from './RemoteThreadCanvas';

const THREAD_A = 'AI/Wątek żółw — łąka.md';
const THREAD_B = 'AI/Wątek ćma — źdźbło.md';
const TYPED = 'Zażółć gęślą jaźń — nie wysłane';
const LATER = 'Dopisane w locie: ćma';

const HOST: RemoteHostStateDto = {
  deviceId: 'dev_nixos',
  name: 'nixos',
  host: 'nixos.tail.ts.net',
  url: 'http://nixos.tail.ts.net:8790',
  online: true,
  appAvailable: true,
  features: ['chats', 'code', 'devices', 'terminal'],
  revision: 4,
  chats: [],
  agents: [{ id: 'acp:claude', name: 'Claude Code', running: 0 }],
  projects: [{ id: 'brulion', name: 'brulion', path: '/home/jan/brulion' }],
};

interface Pending {
  cmd: string;
  args: Record<string, unknown>;
  resolve: (value: unknown) => void;
  reject: (err: unknown) => void;
}

/** What a test holds, answered at its end: one left hanging would hold up every later quit. */
const unanswered: Array<() => void> = [];

/** Reads of a thread answer at once; what changes something waits for the test. */
function installTauri() {
  const pending: Pending[] = [];
  const invoke = vi.fn((cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'acp_remote_thread_read') {
      if (Number(args.waitSecs ?? 0) > 0) return new Promise(() => {});
      return Promise.resolve({
        deviceId: HOST.deviceId,
        path: args.path,
        revision: 4,
        chat: {
          path: args.path,
          name: args.path === THREAD_A ? 'Żółw' : 'Ćma',
          state: 'idle',
          project: 'brulion',
          worktree: '/home/jan/brulion',
          messages: 0,
        },
        messages: [],
        pageLoaded: true,
      });
    }
    return new Promise((resolve, reject) => {
      pending.push({ cmd, args, resolve, reject });
      unanswered.push(() => reject(new Error('koniec testu')));
    });
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => p),
    transformCallback: vi.fn(() => 1),
    unregisterCallback: vi.fn(),
  };
  const next = async (cmd: string) => {
    let found: Pending | undefined;
    await waitFor(() => {
      found = pending.find((p) => p.cmd === cmd);
      expect(found).toBeDefined();
    });
    pending.splice(pending.indexOf(found!), 1);
    return found!;
  };
  /** How many more of `cmd` wait for an answer. */
  next.waiting = (cmd: string) => pending.filter((p) => p.cmd === cmd).length;
  return next;
}

function canvas(path: string) {
  return (
    <RemoteThreadCanvas
      host={HOST}
      path={path}
      onBack={() => {}}
      onRefreshOverview={() => {}}
      onNotify={() => {}}
    />
  );
}

/** A quit that was asked for is still waiting for an answer: it has neither left nor asked. */
async function expectStillWaiting(left: () => boolean | undefined) {
  await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
  expect(left()).toBeUndefined();
  expect(useUnsavedSources.getState().asked).toBeNull();
}

const composer = () => screen.getByTestId<HTMLTextAreaElement>('remote-composer-input');
const type = (value: string) => fireEvent.change(composer(), { target: { value } });
const pictures = () => screen.queryByTestId('remote-composer-pictures');

beforeEach(async () => {
  window.localStorage.clear();
  await loadLanguage('en');
  useAppStore.setState({ language: 'en' });
});

afterEach(async () => {
  // (One answered already takes no other answer.)
  await act(async () => unanswered.splice(0).forEach((answer) => answer()));
  cleanup();
  await waitFor(() => expect(draftSavesOnTheirWay()).toEqual([]));
  delete window.__TAURI_INTERNALS__;
  vi.restoreAllMocks();
});

describe('a message for another computer’s thread', () => {
  it('stays with its thread, pictures and all, over a switch and a view left', async () => {
    installTauri();
    const view = render(canvas(THREAD_A));
    await screen.findByText('Żółw', { selector: '[data-testid="remote-thread-title"]' });
    type(TYPED);
    const png = new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])], 'a.png', {
      type: 'image/png',
    });
    fireEvent.change(screen.getByTestId('remote-attach-input'), { target: { files: [png] } });
    await waitFor(() => expect(pictures()).not.toBeNull());

    view.rerender(canvas(THREAD_B));
    expect(composer()).toHaveValue('');
    expect(pictures()).toBeNull();

    view.unmount();
    render(canvas(THREAD_A));
    expect(composer()).toHaveValue(TYPED);
    expect(pictures()).not.toBeNull();
    expect(unsavedDrafts().map(({ kind, name, vaultPath }) => [kind, name, vaultPath])).toEqual([
      ['prompt', 'Żółw', ''],
    ]);
  });

  it('cannot be sent twice from a view opened again, and leaves once it is accepted', async () => {
    const next = installTauri();
    render(canvas(THREAD_A));
    type(TYPED);
    fireEvent.click(screen.getByTestId('remote-send-btn'));
    const send = await next('acp_remote_thread_send');

    cleanup();
    render(canvas(THREAD_A));
    expect(composer()).toHaveValue(TYPED);
    expect(screen.getByTestId('remote-send-btn')).toBeDisabled();

    cleanup();
    await act(async () => send.resolve({ ok: true, path: THREAD_A }));
    render(canvas(THREAD_A));
    expect(composer()).toHaveValue('');
  });

  it('is kept whole when the send is refused after the view was left', async () => {
    const next = installTauri();
    render(canvas(THREAD_A));
    type(TYPED);
    fireEvent.click(screen.getByTestId('remote-send-btn'));
    const send = await next('acp_remote_thread_send');
    cleanup();
    await act(async () => send.reject(new Error('Host śpi')));
    render(canvas(THREAD_A));
    expect(composer()).toHaveValue(TYPED);
    expect(screen.getByTestId('remote-send-btn')).toBeEnabled();
  });
});

/** The Tauri side with a computer that takes a message's id once, and whose answers may be lost. */
function installComputer() {
  const taken = new Map<string, string>();
  const thread: string[] = [];
  const asked: Array<Record<string, unknown>> = [];
  const computer = { thread, asked, isAnswerLost: false };
  const take = (args: Record<string, unknown>) => {
    asked.push(args);
    const id = (args.id as string | undefined) ?? `none-${asked.length}`;
    if (!taken.has(id)) {
      taken.set(id, args.text as string);
      thread.push(args.text as string);
    }
    if (computer.isAnswerLost) throw new Error('Utracono połączenie z „nixos”.');
    return { ok: true, path: THREAD_A };
  };
  window.__TAURI_INTERNALS__ = {
    invoke: vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'acp_remote_thread_send' || cmd === 'acp_remote_thread_start') return take(args);
      if (cmd !== 'acp_remote_thread_read' || Number(args.waitSecs ?? 0) > 0) {
        return new Promise(() => {});
      }
      return {
        deviceId: HOST.deviceId,
        path: args.path,
        revision: 4,
        messages: thread.map((text, i) => ({ id: `m${i}`, role: 'user', text, timestamp: '' })),
        pageLoaded: true,
      };
    }),
    convertFileSrc: vi.fn((p: string) => p),
    transformCallback: vi.fn(() => 1),
    unregisterCallback: vi.fn(),
  };
  return computer;
}

const attach = async (name: string) => {
  const png = new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])], name, {
    type: 'image/png',
  });
  fireEvent.change(screen.getByTestId('remote-attach-input'), { target: { files: [png] } });
  await waitFor(() => expect(pictures()?.innerHTML).toContain(name));
};

describe('a message whose answer was lost on the way', () => {
  const send = async () => {
    await act(async () => fireEvent.click(screen.getByTestId('remote-send-btn')));
  };

  it('stays in its field with the reason, and sent again arrives and is shown once', async () => {
    const computer = installComputer();
    computer.isAnswerLost = true;
    render(canvas(THREAD_A));
    type(TYPED);
    await attach('żółw.png');
    await send();
    expect(composer()).toHaveValue(TYPED);
    expect(pictures()).not.toBeNull();
    expect(screen.getByText('Utracono połączenie z „nixos”.')).toBeInTheDocument();

    cleanup();
    computer.isAnswerLost = false;
    render(canvas(THREAD_A));
    await send();
    expect(computer.asked).toHaveLength(2);
    expect(computer.asked[0]!.id).toMatch(/^[0-9a-f]{32}$/);
    expect(computer.asked[1]!.id).toBe(computer.asked[0]!.id);
    expect(composer()).toHaveValue('');
    expect(pictures()).toBeNull();
    await waitFor(() => expect(screen.getAllByText(TYPED)).toHaveLength(1));
  });

  it('is another message once its text or its pictures change', async () => {
    const computer = installComputer();
    computer.isAnswerLost = true;
    render(canvas(THREAD_A));
    type(TYPED);
    await send();
    type(`${TYPED} ${LATER}`);
    await send();
    await attach('a.png');
    await send();
    expect(new Set(computer.asked.map(({ id }) => id)).size).toBe(3);
  });

  it('once taken may be followed by another one in the same words', async () => {
    const computer = installComputer();
    render(canvas(THREAD_A));
    for (const count of [1, 2]) {
      type('Dalej');
      await send();
      expect(computer.thread).toHaveLength(count);
    }
  });

  it('ends its id when it is taken, also where more was typed meanwhile', async () => {
    const next = installTauri();
    render(canvas(THREAD_A));
    type('Dalej');
    fireEvent.click(screen.getByTestId('remote-send-btn'));
    const first = await next('acp_remote_thread_send');
    type('Dalej Dalej');
    await act(async () => first.resolve({ ok: true, path: THREAD_A }));
    expect(composer()).toHaveValue('Dalej');
    fireEvent.click(screen.getByTestId('remote-send-btn'));
    const second = await next('acp_remote_thread_send');
    expect(second.args.text).toBe('Dalej');
    expect(second.args.id).not.toBe(first.args.id);
  });

  it('starts one thread there, also from a view opened again', async () => {
    const computer = installComputer();
    computer.isAnswerLost = true;
    const onStarted = vi.fn();
    const start = async () => {
      render(
        <RemoteNewThreadComposer
          host={HOST}
          onCancel={() => {}}
          onStarted={onStarted}
          onNotify={() => {}}
        />,
      );
      if (computer.asked.length === 0) {
        fireEvent.change(screen.getByTestId('remote-new-prompt-input'), {
          target: { value: TYPED },
        });
      }
      expect(screen.getByTestId('remote-new-prompt-input')).toHaveValue(TYPED);
      await act(async () => fireEvent.click(screen.getByTestId('remote-new-start-btn')));
    };
    await start();
    expect(screen.getByTestId('remote-new-prompt-input')).toHaveValue(TYPED);
    expect(screen.getByText('Utracono połączenie z „nixos”.')).toBeInTheDocument();
    expect(onStarted).not.toHaveBeenCalled();
    cleanup();
    computer.isAnswerLost = false;
    await start();
    expect(computer.asked).toHaveLength(2);
    expect(computer.thread).toEqual([TYPED]);
    expect(onStarted).toHaveBeenCalledTimes(1);
  });
});

describe('a press that comes before the field is drawn anew', () => {
  const enterTwice = (testId: string) =>
    act(() => {
      fireEvent.keyDown(screen.getByTestId(testId), { key: 'Enter' });
      fireEvent.keyDown(screen.getByTestId(testId), { key: 'Enter' });
    });

  it('sends a message once', async () => {
    const next = installTauri();
    render(canvas(THREAD_A));
    type(TYPED);
    enterTwice('remote-composer-input');
    await next('acp_remote_thread_send');
    expect(next.waiting('acp_remote_thread_send')).toBe(0);
  });

  it('starts a thread once', async () => {
    const next = installTauri();
    render(
      <RemoteNewThreadComposer
        host={HOST}
        onCancel={() => {}}
        onStarted={() => {}}
        onNotify={() => {}}
      />,
    );
    fireEvent.change(screen.getByTestId('remote-new-prompt-input'), { target: { value: TYPED } });
    enterTwice('remote-new-prompt-input');
    await next('acp_remote_thread_start');
    expect(next.waiting('acp_remote_thread_start')).toBe(0);
  });
});

describe('a quit while another computer is taking a message', () => {
  it('waits for the answer and does not ask about what it takes', async () => {
    const next = installTauri();
    render(canvas(THREAD_A));
    type(TYPED);
    fireEvent.click(screen.getByTestId('remote-send-btn'));
    const send = await next('acp_remote_thread_send');
    let left: boolean | undefined;
    act(() => void leaveWindow().then((leave) => (left = leave)));
    await expectStillWaiting(() => left);
    await act(async () => send.resolve({ ok: true, path: THREAD_A }));
    await waitFor(() => expect(left).toBe(true));
  });

  it('waits for a thread being started there as well', async () => {
    const next = installTauri();
    render(
      <RemoteNewThreadComposer
        host={HOST}
        onCancel={() => {}}
        onStarted={() => {}}
        onNotify={() => {}}
      />,
    );
    fireEvent.change(screen.getByTestId('remote-new-prompt-input'), { target: { value: TYPED } });
    fireEvent.click(screen.getByTestId('remote-new-start-btn'));
    const start = await next('acp_remote_thread_start');
    let left: boolean | undefined;
    act(() => void leaveWindow().then((leave) => (left = leave)));
    await expectStillWaiting(() => left);
    await act(async () => start.resolve({ ok: true, path: THREAD_A }));
    await waitFor(() => expect(left).toBe(true));
  });
});

describe('the start field of another computer', () => {
  it('is its own for each project it was opened for', () => {
    installTauri();
    const composerFor = (project: string) => (
      <RemoteNewThreadComposer
        host={HOST}
        initialProject={project}
        onCancel={() => {}}
        onStarted={() => {}}
        onNotify={() => {}}
      />
    );
    const view = render(composerFor('brulion'));
    fireEvent.change(screen.getByTestId('remote-new-prompt-input'), { target: { value: TYPED } });
    view.unmount();
    const other = render(composerFor('spiżarnia'));
    expect(screen.getByTestId('remote-new-prompt-input')).toHaveValue('');
    other.unmount();
    render(composerFor('brulion'));
    expect(screen.getByTestId('remote-new-prompt-input')).toHaveValue(TYPED);
  });

  const field = () => screen.getByTestId<HTMLTextAreaElement>('remote-new-prompt-input');
  const open = (onStarted = vi.fn()) => {
    render(
      <RemoteNewThreadComposer
        host={HOST}
        onCancel={() => {}}
        onStarted={onStarted}
        onNotify={() => {}}
      />,
    );
    return onStarted;
  };

  it('keeps its text over a view left and a start that fails', async () => {
    const next = installTauri();
    open();
    fireEvent.change(field(), { target: { value: TYPED } });
    cleanup();
    open();
    expect(field()).toHaveValue(TYPED);
    fireEvent.click(screen.getByTestId('remote-new-start-btn'));
    const start = await next('acp_remote_thread_start');
    cleanup();
    open();
    expect(screen.getByTestId('remote-new-start-btn')).toBeDisabled();
    await act(async () => start.reject(new Error('Host śpi')));
    expect(field()).toHaveValue(TYPED);
    expect(screen.getByTestId('remote-new-start-btn')).toBeEnabled();
  });

  it('is another thread for another project, also in the same words', async () => {
    const next = installTauri();
    open();
    fireEvent.change(field(), { target: { value: TYPED } });
    const starts = [];
    for (const project of ['', '', 'brulion']) {
      fireEvent.change(screen.getByTestId('remote-new-project-select'), {
        target: { value: project },
      });
      fireEvent.click(screen.getByTestId('remote-new-start-btn'));
      const start = await next('acp_remote_thread_start');
      starts.push(start.args.id);
      await act(async () => start.reject(new Error('Host śpi')));
    }
    expect(starts[1]).toBe(starts[0]);
    expect(starts[2]).not.toBe(starts[0]);
  });

  it('gives its text to the thread once; what was typed meanwhile goes with it', async () => {
    const next = installTauri();
    open();
    fireEvent.change(field(), { target: { value: TYPED } });
    fireEvent.click(screen.getByTestId('remote-new-start-btn'));
    const start = await next('acp_remote_thread_start');
    fireEvent.change(field(), { target: { value: `${TYPED} ${LATER}` } });
    await act(async () => start.resolve({ ok: true, path: THREAD_A }));
    expect(field()).toHaveValue('');
    // Named as its thread also before that thread was ever shown.
    expect(unsavedDrafts().map(({ kind, name }) => [kind, name])).toEqual([
      ['prompt', 'Wątek żółw — łąka'],
    ]);
    cleanup();
    render(canvas(THREAD_A));
    expect(composer()).toHaveValue(LATER);
  });
});

describe('the command line of another computer’s terminal', () => {
  it('keeps what is typed over the dock being closed', async () => {
    const next = installTauri();
    render(canvas(THREAD_A));
    const toggle = await screen.findByTestId('remote-toggle-terminal-btn');
    const openDock = async () => {
      fireEvent.click(toggle);
      const opened = await next('acp_remote_terminal_open');
      await act(async () =>
        opened.resolve({
          sessionId: 'rpty-1',
          state: 'running',
          cols: 80,
          rows: 24,
          historyRows: [],
          screenRows: [],
        }),
      );
      return screen.getByTestId<HTMLInputElement>('remote-terminal-input');
    };
    fireEvent.change(await openDock(), { target: { value: 'git log --grep=żółw' } });
    fireEvent.click(screen.getByTestId('remote-terminal-close-btn'));
    expect(await openDock()).toHaveValue('git log --grep=żółw');
    expect(unsavedDrafts().map(({ kind, name }) => [kind, name])).toEqual([
      ['terminalCommand', 'nixos'],
    ]);
  });
});
