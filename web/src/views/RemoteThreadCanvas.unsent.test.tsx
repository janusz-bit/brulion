// What is typed for another computer's thread, its start field or its terminal belongs to that
// place: it is there when the place is shown again, and leaves it only once it was sent.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import type { RemoteHostStateDto } from '@/rpc';
import { draftSavesOnTheirWay, sendsOnTheirWay } from '@/shell/draftFlush';
import { forgetDevicePrompts, unsavedDrafts, updatePromptDraft } from '@/shell/sessionDrafts';
import { useUnsavedSources } from '@/shell/sourceSaves';
import { UnsavedSourceQuestion } from '@/shell/UnsavedSourceQuestion';
import { leaveWindow, useAppStore } from '@/store/appStore';
import { AcpDevicesPanel } from './AcpDevicesPanel';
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
  await waitFor(() => expect([...draftSavesOnTheirWay(), ...sendsOnTheirWay()]).toEqual([]));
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
  const line = () => screen.getByTestId<HTMLInputElement>('remote-terminal-input');
  async function openDock(next: ReturnType<typeof installTauri>) {
    fireEvent.click(await screen.findByTestId('remote-toggle-terminal-btn'));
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
  }

  it.each([
    ['is back when nothing was typed since', '', 'git log --grep=żółw', []],
    [
      'is told of when the next one is being typed',
      'git status --short',
      'git status --short',
      [['Could not send “git log --grep=żółw” to the terminal on nixos.', 'danger']],
    ],
  ])('a refused command %s', async (_name, since, expected, told) => {
    const next = installTauri();
    const onNotify = vi.fn();
    render(
      <RemoteThreadCanvas
        host={HOST}
        path={THREAD_A}
        onBack={() => {}}
        onRefreshOverview={() => {}}
        onNotify={onNotify}
      />,
    );
    await openDock(next);
    fireEvent.change(line(), { target: { value: 'git log --grep=żółw' } });
    fireEvent.click(screen.getByTestId('remote-terminal-send-btn'));
    const sent = await next('acp_remote_terminal_input');
    fireEvent.change(line(), { target: { value: since } });
    await act(async () => sent.reject(new Error('Host śpi')));
    expect(line()).toHaveValue(expected);
    expect(onNotify.mock.calls).toEqual(told);
    fireEvent.change(line(), { target: { value: '' } });
  });

  it('keeps what is typed over the dock being closed', async () => {
    const next = installTauri();
    render(canvas(THREAD_A));
    await openDock(next);
    fireEvent.change(line(), { target: { value: 'git log --grep=żółw' } });
    fireEvent.click(screen.getByTestId('remote-terminal-close-btn'));
    await openDock(next);
    expect(line()).toHaveValue('git log --grep=żółw');
    expect(unsavedDrafts().map(({ kind, name }) => [kind, name])).toEqual([
      ['terminalCommand', 'nixos'],
    ]);
  });
});

describe('a computer that is removed', () => {
  const PAIRED = {
    id: HOST.deviceId,
    name: HOST.name,
    url: HOST.url,
    agents: [],
    tailnetTrusted: true,
    hasToken: true,
  };
  const answer = (devices: unknown[]) => ({
    ok: true,
    action: 'status',
    tailscale: {
      available: false,
      running: false,
      backendState: 'Disabled',
      dnsName: '',
      hostName: '',
      login: '',
      displayName: '',
      tailnet: '',
      peers: [],
    },
    devices,
    notebookOffers: [],
    message: '',
  });

  it('takes what was written for it along, and nothing of another one', async () => {
    const next = installTauri();
    const write = (deviceId: string) => {
      const text = { text: TYPED, name: deviceId };
      updatePromptDraft({ of: 'remoteThread', deviceId, path: THREAD_A }, () => text);
      updatePromptDraft({ of: 'remoteStart', deviceId, project: 'brulion' }, () => text);
      updatePromptDraft({ of: 'remoteTerminal', deviceId, project: '', worktree: '' }, () => text);
    };
    write(HOST.deviceId);
    write('dev_inny');
    const names = () => unsavedDrafts().map(({ name }) => name);
    render(<AcpDevicesPanel variant="settings" />);
    const status = await next('acp_devices_manage');
    await act(async () => status.resolve(answer([PAIRED])));
    fireEvent.click(await screen.findByTestId('acp-remove-device-btn'));
    const removal = await next('acp_devices_manage');
    expect(names()).toHaveLength(6);
    await act(async () => removal.resolve(answer([])));
    expect(names()).toEqual(['dev_inny', 'dev_inny', 'dev_inny']);
    forgetDevicePrompts('dev_inny');
  });

  it('keeps what was written while the removal is refused', async () => {
    const next = installTauri();
    const place = { of: 'remoteThread', deviceId: HOST.deviceId, path: THREAD_A } as const;
    updatePromptDraft(place, () => ({ text: TYPED, name: 'Żółw' }));
    render(<AcpDevicesPanel variant="settings" />);
    const status = await next('acp_devices_manage');
    await act(async () => status.resolve(answer([PAIRED])));
    fireEvent.click(await screen.findByTestId('acp-remove-device-btn'));
    const removal = await next('acp_devices_manage');
    await act(async () => removal.reject(new Error('odmowa')));
    expect(unsavedDrafts()).toHaveLength(1);
    updatePromptDraft(place, () => ({ text: '' }));
  });
});

describe('the question about a new thread of another computer', () => {
  it.each([
    ['en', 'Your message for a new thread in “brulion” on nixos is not sent.'],
    ['pl', 'Twoja wiadomość do nowego wątku w projekcie „brulion” na urządzeniu nixos nie jest wysłana.'],
    ['de', 'Deine Nachricht für einen neuen Thread im Projekt „brulion“ auf nixos ist nicht gesendet.'],
  ] as const)('names the project and the computer (%s)', async (language, sentence) => {
    await loadLanguage(language);
    act(() => useAppStore.setState({ language }));
    installTauri();
    render(
      <>
        <RemoteNewThreadComposer
          host={HOST}
          initialProject="brulion"
          onCancel={() => {}}
          onStarted={() => {}}
          onNotify={() => {}}
        />
        <UnsavedSourceQuestion />
      </>,
    );
    const field = screen.getByTestId<HTMLTextAreaElement>('remote-new-prompt-input');
    fireEvent.change(field, { target: { value: TYPED } });
    act(() => void leaveWindow());
    expect(await screen.findByTestId('unsaved-draft')).toHaveTextContent(sentence);
    await act(async () => fireEvent.click(screen.getByTestId('unsaved-source-keep')));
    fireEvent.change(field, { target: { value: '' } });
  });
});

const PNG = () => new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])], 'a.png', { type: 'image/png' });
const PNG2 = () => new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1])], 'b.png', { type: 'image/png' });
const attachFile = (file: File) => fireEvent.change(screen.getByTestId('remote-attach-input'), { target: { files: [file] } });
const canvasOf = (host: RemoteHostStateDto, path: string) => (
  <RemoteThreadCanvas host={host} path={path} onBack={() => {}} onRefreshOverview={() => {}} onNotify={() => {}} />
);
async function question() {
  render(<UnsavedSourceQuestion />);
  let left: boolean | undefined;
  act(() => void leaveWindow().then((res) => (left = res)));
  await waitFor(() => expect(left !== undefined || useUnsavedSources.getState().asked !== null).toBe(true));
  const lines = screen.queryAllByTestId('unsaved-draft').map((l) => l.textContent);
  const keep = screen.queryByTestId('unsaved-source-keep');
  if (keep) await act(async () => fireEvent.click(keep));
  return { left, lines };
}

describe('pictures and computers', () => {
  it('two computers with a thread at the same path have a field each', async () => {
    installTauri();
    const other = { ...HOST, deviceId: 'dev_laptop', name: 'laptop' };
    const view = render(canvasOf(HOST, THREAD_A));
    await screen.findByText('Żółw', { selector: '[data-testid="remote-thread-title"]' });
    type(TYPED);
    view.rerender(canvasOf(other, THREAD_A));
    expect(composer()).toHaveValue('');
    view.rerender(canvasOf(HOST, THREAD_A));
    expect(composer()).toHaveValue(TYPED);
    type('');
  });

  it('a picture alone is asked about, and hidden behind the lock', async () => {
    installTauri();
    render(canvasOf(HOST, THREAD_A));
    await screen.findByText('Żółw', { selector: '[data-testid="remote-thread-title"]' });
    attachFile(PNG());
    await waitFor(() => expect(pictures()).not.toBeNull());
    const { lockStatus } = useAppStore.getState();
    act(() => useAppStore.setState({ lockStatus: { ...lockStatus, locked: true } }));
    const behindLock = pictures() !== null;
    act(() => useAppStore.setState({ lockStatus }));
    const back = pictures() !== null;
    const { lines } = await question();
    expect(behindLock).toBe(false);
    expect(back).toBe(true);
    expect(lines).toHaveLength(1);
  });

  /** `b.png` is attached, and read once the test says so. */
  async function attachSlowly() {
    let read!: () => void;
    const original = window.FileReader.prototype.readAsDataURL;
    const spy = vi
      .spyOn(window.FileReader.prototype, 'readAsDataURL')
      .mockImplementation(function (this: FileReader, blob: Blob) {
        read = () => original.call(this, blob);
      });
    attachFile(PNG2());
    await waitFor(() => expect(read).toBeDefined());
    spy.mockRestore();
    return () => act(async () => read());
  }
  const attached = () =>
    (unsavedDrafts()[0]?.work[0] as { pictures: { name: string }[] } | undefined)?.pictures.map(
      ({ name }) => name,
    );

  it.each(['sent', 'taken away'])('one %s while the next is read does not come back', async (how) => {
    const next = installTauri();
    render(canvasOf(HOST, THREAD_A));
    await screen.findByText('Żółw', { selector: '[data-testid="remote-thread-title"]' });
    attachFile(PNG());
    await waitFor(() => expect(attached()).toEqual(['a.png']));
    if (how === 'sent') {
      type(TYPED);
      fireEvent.click(screen.getByTestId('remote-send-btn'));
      const send = await next('acp_remote_thread_send');
      const finishReading = await attachSlowly();
      await act(async () => send.resolve({ ok: true, path: THREAD_A }));
      await finishReading();
    } else {
      const finishReading = await attachSlowly();
      const buttons = pictures()!.querySelectorAll('button');
      fireEvent.click(buttons[buttons.length - 1]!);
      expect(attached()).toBeUndefined();
      await finishReading();
    }
    await waitFor(() => expect(attached()).toEqual(['b.png']));
  });

  it('two pictures attached one right after the other are both there; one attached while sending stays', async () => {
    const next = installTauri();
    render(canvasOf(HOST, THREAD_A));
    await screen.findByText('Żółw', { selector: '[data-testid="remote-thread-title"]' });
    attachFile(PNG());
    attachFile(PNG2());
    await waitFor(() => expect(unsavedDrafts()[0]?.work[0]).toMatchObject({ pictures: [{}, {}] }));
    type(TYPED);
    await waitFor(() => expect(screen.getByTestId('remote-send-btn')).toBeEnabled());
    fireEvent.click(screen.getByTestId('remote-send-btn'));
    const send = await next('acp_remote_thread_send');
    expect((send.args.pictures as unknown[]).length).toBe(2);
    const third = new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2])], 'c.png', { type: 'image/png' });
    attachFile(third);
    await waitFor(() => expect(unsavedDrafts()[0]?.work[0]).toMatchObject({ pictures: [{}, {}, {}] }));
    await act(async () => send.resolve({ ok: true, path: THREAD_A }));
    const kept = (unsavedDrafts()[0]?.work[0] as { text: string; pictures: { name: string }[] }) ?? null;
    expect(kept.pictures.map((p) => p.name)).toEqual(['c.png']);
  });
});
