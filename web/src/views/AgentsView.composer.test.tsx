// The Agents view's composers: Enter that confirms an IME candidate (Polish/German dead keys,
// CJK, Gboard on Android) never sends half-composed text, text typed while an ACP prompt is in
// flight survives the send, and the ACP status/session reads never leak unhandled rejections.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import {
  BrulionClient,
  createMockTransport,
  type AgentThread,
  type DevicePublishStatusDto,
  type RemoteHostStateDto,
  type RemoteThreadSummaryDto,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import type * as Rpc from '@/rpc';
import { leaveWindow, useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';
import { RemoteThreadCanvas } from './RemoteThreadCanvas';

type RpcModule = typeof Rpc;

// Each test may take over one of these bridge calls; otherwise the real one runs.
const overrides = vi.hoisted(() => ({
  acpSessionSend: null as null | ((...args: unknown[]) => Promise<unknown>),
  acpThreadSession: null as null | ((...args: unknown[]) => Promise<unknown>),
  acpDevicePublishStatus: null as null | ((...args: unknown[]) => Promise<unknown>),
}));

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<RpcModule>();
  return {
    ...actual,
    acpSessionSend: ((...args: Parameters<RpcModule['acpSessionSend']>) =>
      overrides.acpSessionSend
        ? overrides.acpSessionSend(...args)
        : actual.acpSessionSend(...args)) as RpcModule['acpSessionSend'],
    acpThreadSession: ((...args: Parameters<RpcModule['acpThreadSession']>) =>
      overrides.acpThreadSession
        ? overrides.acpThreadSession(...args)
        : actual.acpThreadSession(...args)) as RpcModule['acpThreadSession'],
    acpDevicePublishStatus: (() =>
      overrides.acpDevicePublishStatus
        ? overrides.acpDevicePublishStatus()
        : actual.acpDevicePublishStatus()) as RpcModule['acpDevicePublishStatus'],
  };
});

const POLISH = 'Zażółć gęślą jaźń — ąćęłńóśźż';

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function createTransport(threads: AgentThread[]): RpcTransport {
  const base = createMockTransport();
  return {
    kind: 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'agents.list') {
        const res = (await base.call(method, params)) as RpcResult<'agents.list'>;
        return {
          ...res,
          threads: threads.map((th) => ({ ...th, messages: [...th.messages] })),
          devices: [],
        } as RpcResult<M>;
      }
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return { ...(res as RpcResult<'app.bootstrap'>), platform: 'linux' } as RpcResult<M>;
      }
      return res;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

interface Call {
  cmd: string;
  args: Record<string, unknown>;
}

function installTauri(handler: (cmd: string, args: Record<string, unknown>) => unknown): Call[] {
  let nextId = 1;
  const calls: Call[] = [];
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    calls.push({ cmd, args });
    if (cmd === 'plugin:event|listen') return nextId++;
    if (cmd === 'plugin:event|unlisten') return undefined;
    return handler(cmd, args);
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => nextId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
  return calls;
}

function nativeStub(cmd: string): unknown {
  switch (cmd) {
    case 'ai_get_config':
      return {
        provider: 'none',
        baseUrl: '',
        model: '',
        hasApiKey: false,
        systemPrompt: '',
        effectiveModel: '',
      };
    case 'schedule_list':
      return { rules: [], dueCount: 0 };
    case 'webhook_list':
      return {
        listenerEnabled: false,
        listenerRunning: false,
        listenPort: 39481,
        baseUrl: 'http://127.0.0.1:39481',
        hooks: [],
      };
    case 'secret_drop_list_or_discard':
      return { drops: [], discardedCount: 0 };
    case 'agent_limits_status':
      return { accounts: [] };
    case 'acp_remote_overview':
      return { devices: [] };
    case 'acp_thread_session':
      return { linked: false, pendingApprovals: [] };
    case 'code_projects_list':
      return [];
    case 'code_threads_list':
      return { threads: [] };
    default:
      return {};
  }
}

function makeThread(overrides: Partial<AgentThread> = {}): AgentThread {
  return {
    id: 'thread-notes-1',
    title: 'Notatki dnia',
    project: 'Notes',
    model: 'Claude Sonnet',
    mode: 'notes',
    state: 'idle',
    updatedAgo: '10:00',
    updatedAtMs: 1_765_000_000_000,
    unread: false,
    changedFilesCount: 0,
    messages: [],
    ...overrides,
  };
}

async function bootstrap(threads: AgentThread[], activeThreadId: string | null) {
  await useAppStore.getState().bootstrap(new BrulionClient(createTransport(threads)));
  useAppStore.setState({ language: 'en', activeThreadId });
}

/** Unhandled rejections raised while `body` runs (and a few beats after). */
async function collectUnhandled(body: () => Promise<void>): Promise<unknown[]> {
  const seen: unknown[] = [];
  const onUnhandled = (reason: unknown) => {
    seen.push(reason);
  };
  process.on('unhandledRejection', onUnhandled);
  try {
    await body();
    for (let i = 0; i < 5; i++) {
      await act(async () => {
        await new Promise((r) => setTimeout(r, 0));
      });
    }
  } finally {
    process.off('unhandledRejection', onUnhandled);
  }
  return seen;
}

function imeEnters(): Array<Record<string, unknown>> {
  return [
    { key: 'Enter', isComposing: true },
    { key: 'Enter', keyCode: 229 },
  ];
}

beforeEach(async () => {
  window.localStorage.clear();
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  await loadLanguage('en');
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  overrides.acpSessionSend = null;
  overrides.acpThreadSession = null;
  overrides.acpDevicePublishStatus = null;
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('AgentsView thread composer and IME composition', () => {
  it('does not send on an IME-confirming Enter, sends on a plain Enter', async () => {
    installTauri(nativeStub);
    const thread = makeThread();
    await bootstrap([thread], thread.id);
    const send = vi.fn(async () => {});
    useAppStore.setState({ sendAgentMessage: send } as never);

    render(<AgentsView />);
    const input = await screen.findByTestId('chat-composer-input');
    fireEvent.change(input, { target: { value: POLISH } });

    for (const init of imeEnters()) {
      fireEvent.keyDown(input, init);
    }
    await act(async () => {
      await Promise.resolve();
    });
    expect(send).not.toHaveBeenCalled();
    expect(input).toHaveValue(POLISH);

    // Shift+Enter is a new line, never a send.
    fireEvent.keyDown(input, { key: 'Enter', shiftKey: true });
    expect(send).not.toHaveBeenCalled();

    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(send).toHaveBeenCalledTimes(1));
    expect(send).toHaveBeenCalledWith(expect.objectContaining({ message: POLISH }));
  });
});

describe('AgentsView composer in the phone shell', () => {
  it('starts a new line on Enter and sends with the button or Ctrl+Enter', async () => {
    window.innerWidth = 412;
    installTauri(nativeStub);
    const thread = makeThread();
    await bootstrap([thread], thread.id);
    const send = vi.fn(async () => {});
    useAppStore.setState({ sendAgentMessage: send } as never);
    render(<AgentsView compact />);
    const input = await screen.findByTestId('chat-composer-input');
    fireEvent.change(input, { target: { value: POLISH } });

    // `fireEvent` answers false when the key was taken from the field (no line break).
    expect(fireEvent.keyDown(input, { key: 'Enter' })).toBe(true);
    expect(send).not.toHaveBeenCalled();

    fireEvent.click(screen.getByTestId('chat-send'));
    await waitFor(() => expect(send).toHaveBeenCalledTimes(1));
    expect(send).toHaveBeenCalledWith(expect.objectContaining({ message: POLISH }));

    fireEvent.change(input, { target: { value: 'Klawiatura' } });
    fireEvent.keyDown(input, { key: 'Enter', ctrlKey: true });
    await waitFor(() => expect(send).toHaveBeenCalledTimes(2));
  });
});

describe('AgentsView composer: "@" and the files of the project', () => {
  const FILES = [
    { path: 'docs', name: 'docs', language: '', score: 90, sizeBytes: 0, isFolder: true },
    {
      path: 'docs/Zażółć gęślą.md',
      name: 'Zażółć gęślą.md',
      language: 'markdown',
      score: 80,
      sizeBytes: 12,
      isFolder: false,
    },
    {
      path: 'src/main.rs',
      name: 'main.rs',
      language: 'rust',
      score: 70,
      sizeBytes: 12,
      isFolder: false,
    },
  ];
  const PROJECT = {
    id: 'spizarnia',
    name: 'Spiżarnia',
    rootPath: '/tmp/spizarnia',
    addedAt: '2026-12-22 10:00',
    isGitRepo: true,
    currentBranch: 'main',
    dirtyCount: 0,
  };

  async function openProjectComposer(
    threadOverrides: Partial<AgentThread> = {},
    listFiles: (query: unknown) => unknown = () => ({
      files: FILES,
      totalCount: 2,
      truncated: false,
    }),
  ) {
    const calls = installTauri((cmd, args) => {
      if (cmd === 'code_projects_list') return [PROJECT];
      if (cmd === 'code_files_list') return listFiles(args.query);
      return nativeStub(cmd);
    });
    const thread = makeThread({ project: PROJECT.name, mode: 'build', ...threadOverrides });
    await bootstrap([thread], thread.id);
    const send = vi.fn(async () => {});
    useAppStore.setState({ sendAgentMessage: send } as never);
    render(<AgentsView initialScope="projects" />);
    const input = await screen.findByTestId<HTMLTextAreaElement>('chat-composer-input');
    await waitFor(() => expect(calls.some((c) => c.cmd === 'code_projects_list')).toBe(true));
    input.focus();
    const type = (value: string) => fireEvent.change(input, { target: { value } });
    const mentionCalls = () =>
      calls.filter((c) => c.cmd === 'code_files_list' && c.args.folders === true);
    return { input, send, type, mentionCalls };
  }

  it('offers files and folders, and Enter in the list writes the path instead of sending', async () => {
    const { input, send, type, mentionCalls } = await openProjectComposer();
    type('Popraw @zaz');
    const list = await screen.findByRole('listbox', { name: 'Files and folders' });
    expect(mentionCalls().at(-1)?.args).toEqual({
      projectId: PROJECT.id,
      query: 'zaz',
      limit: 8,
      folders: true,
    });
    const options = within(list).getAllByRole('option');
    expect(options.map((o) => o.textContent)).toEqual([
      'docs/',
      'Zażółć gęślą.mddocs',
      'main.rssrc',
    ]);
    expect(input).toHaveAttribute('aria-activedescendant', options[0]!.id);
    expect(input).toHaveFocus();

    fireEvent.keyDown(input, { key: 'ArrowDown' });
    expect(options[1]).toHaveAttribute('aria-selected', 'true');
    // An Enter that confirms an IME candidate picks nothing.
    fireEvent.keyDown(input, { key: 'Enter', keyCode: 229 });
    expect(input).toHaveValue('Popraw @zaz');

    fireEvent.keyDown(input, { key: 'Enter' });
    expect(input).toHaveValue('Popraw @"docs/Zażółć gęślą.md" ');
    expect(input.selectionStart).toBe(input.value.length);
    expect(screen.queryByRole('listbox', { name: 'Files and folders' })).toBeNull();
    expect(send).not.toHaveBeenCalled();

    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(send).toHaveBeenCalledTimes(1));
    expect(send).toHaveBeenCalledWith(
      expect.objectContaining({ message: 'Popraw @"docs/Zażółć gęślą.md" ' }),
    );
  });

  it('writes a path with Tab and with a click, and Escape closes the list for this "@"', async () => {
    const { input, type } = await openProjectComposer();
    type('@d');
    await screen.findByTestId('agents-file-mentions');
    fireEvent.keyDown(input, { key: 'Tab' });
    expect(input).toHaveValue('@docs/ ');

    type('@docs/ @m');
    fireEvent.click(await screen.findByTestId('agents-file-mention-2'));
    expect(input).toHaveValue('@docs/ @src/main.rs ');

    type('@s');
    await screen.findByTestId('agents-file-mentions');
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(screen.queryByTestId('agents-file-mentions')).toBeNull();
    type('@sr');
    await act(async () => {
      await new Promise((r) => setTimeout(r, 120));
    });
    expect(screen.queryByTestId('agents-file-mentions')).toBeNull();
    expect(input).toHaveValue('@sr');
  });

  it('sends on Enter when nothing matches, and says why the files cannot be read', async () => {
    let fail = false;
    const { input, send, type, mentionCalls } = await openProjectComposer({}, () => {
      if (fail) throw new Error('Folder projektu zniknął');
      return { files: [], totalCount: 0, truncated: false };
    });
    type('Napisz do @ala');
    await waitFor(() => expect(mentionCalls()).toHaveLength(1));
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(send).toHaveBeenCalledTimes(1));

    fail = true;
    type('@src');
    await waitFor(() =>
      expect(useAppStore.getState().toasts.map((toast) => toast.message)).toContain(
        'Folder projektu zniknął',
      ),
    );
  });

  it('never writes a row that an earlier query found', async () => {
    const late = deferred<unknown>();
    const { input, send, type } = await openProjectComposer({}, (query) =>
      query === 'nie-ma' ? late.promise : { files: FILES, totalCount: 2, truncated: false },
    );
    type('@d');
    await screen.findByTestId('agents-file-mentions');
    type('@nie-ma');
    expect(screen.queryByTestId('agents-file-mentions')).toBeNull();
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(send).toHaveBeenCalledTimes(1));
    expect(send).toHaveBeenCalledWith(expect.objectContaining({ message: '@nie-ma' }));

    // The next message's "@" stands where this one's did, and gets its list.
    type('@');
    expect(await screen.findByTestId('agents-file-mentions')).toBeInTheDocument();
  });

  it('closes with Escape a list still on its way, and leaves the running turn alone', async () => {
    const answers: Array<ReturnType<typeof deferred<unknown>>> = [];
    const { input, type } = await openProjectComposer({ state: 'working' }, (query) => {
      if (!query) return { files: [], totalCount: 0, truncated: false };
      const answer = deferred<unknown>();
      answers.push(answer);
      return answer.promise;
    });
    const stop = vi.fn(async () => {});
    act(() =>
      useAppStore.setState({
        cancelActiveAiStream: stop,
        activeAiStream: {
          streamId: 's1',
          threadId: 'thread-notes-1',
          messageId: 'm2',
          status: 'streaming',
          text: 'Piszę…',
          thinking: '',
          toolSteps: [],
          proposedChanges: [],
          drawings: [],
          startedAtMs: 0,
        },
      }),
    );
    type('@src');
    fireEvent.keyDown(input, { key: 'Escape' });
    await act(async () => {
      for (const answer of answers) answer.resolve({ files: FILES, totalCount: 2, truncated: false });
    });
    expect(answers).toHaveLength(1);
    expect(screen.queryByTestId('agents-file-mentions')).toBeNull();
    expect(stop).not.toHaveBeenCalled();
    // With no list to close Escape is the composer's again.
    fireEvent.keyDown(input, { key: 'Escape' });
    await waitFor(() => expect(stop).toHaveBeenCalledTimes(1));
  });

  it('opens no list once the focus has left the field', async () => {
    const answer = deferred<unknown>();
    const { input, type, mentionCalls } = await openProjectComposer({}, (query) =>
      query ? answer.promise : { files: [], totalCount: 0, truncated: false },
    );
    type('@src');
    expect(mentionCalls()).toHaveLength(1);
    // Tab is the browser's while there is no list: the focus goes on.
    expect(fireEvent.keyDown(input, { key: 'Tab' })).toBe(true);
    act(() => screen.getByTestId('chat-send').focus());
    await act(async () => {
      answer.resolve({ files: FILES, totalCount: 2, truncated: false });
    });
    expect(screen.queryByTestId('agents-file-mentions')).toBeNull();
    expect(input).toHaveValue('@src');
  });

  it.each([
    ['a note thread', { project: 'Notes', mode: 'notes' as const }],
    ['a scratch thread', { project: 'scratch', worktreePath: '/tmp/scratch/a' }],
    ['a thread of another device', { targetDeviceId: 'laptop' }],
  ])('offers nothing in %s', async (_label, threadOverrides) => {
    const message = {
      id: 'm1',
      role: 'user' as const,
      text: 'Cześć',
      timestamp: '10:00',
    };
    const { type, mentionCalls } = await openProjectComposer({
      messages: [message],
      ...threadOverrides,
    });
    type('@src');
    await act(async () => {
      await new Promise((r) => setTimeout(r, 150));
    });
    expect(mentionCalls()).toHaveLength(0);
    expect(screen.queryByTestId('agents-file-mentions')).toBeNull();
  });
});

describe('AgentsView unified composer draft preservation', () => {
  async function openUnifiedComposer(sendImpl: ReturnType<typeof vi.fn>) {
    installTauri(nativeStub);
    const thread = makeThread();
    await bootstrap([thread], thread.id);
    useAppStore.setState({ sendAgentMessage: sendImpl } as never);
    render(<AgentsView />);
    return screen.findByTestId('chat-composer-input');
  }

  it('keeps text typed while the prompt is in flight once the send resolves', async () => {
    const pending = deferred<void>();
    const send = vi.fn(() => pending.promise);
    const input = await openUnifiedComposer(send);

    fireEvent.change(input, { target: { value: 'Pierwsza wiadomość — żółć' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(send).toHaveBeenCalledWith(
        expect.objectContaining({ message: 'Pierwsza wiadomość — żółć' }),
      ),
    );

    fireEvent.change(input, { target: { value: 'Drugi szkic — łąka' } });
    await act(async () => {
      pending.resolve();
      await pending.promise;
    });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0));
    });
    expect(screen.getByTestId('chat-composer-input')).toHaveValue('Drugi szkic — łąka');
  });

  it.each([
    ['a new thread', 'agents-draft-hero', makeThread()],
    ['the first thread of all', 'agents-empty-canvas', null],
  ])(
    'goes on with the focus and the typing when the start of %s gives way to its conversation',
    async (_name, start, emptyThread) => {
      installTauri(nativeStub);
      const threads = emptyThread ? [emptyThread] : [];
      await bootstrap(threads, emptyThread?.id ?? null);
      const pending = deferred<void>();
      const send = vi.fn((_params: { onThread?: (threadId: string) => void }) => pending.promise);
      useAppStore.setState({ sendAgentMessage: send } as never);
      render(<AgentsView />);
      await screen.findByTestId(start);
      const input = screen.getByTestId<HTMLTextAreaElement>('chat-composer-input');
      input.focus();
      fireEvent.change(input, { target: { value: 'Pierwsza — zażółć' } });
      fireEvent.keyDown(input, { key: 'Enter' });
      await waitFor(() => expect(send).toHaveBeenCalledTimes(1));
      fireEvent.change(input, { target: { value: 'Druga — gęśl' } });
      input.setSelectionRange(5, 5);

      // The shell has written the first message into the thread; its agent only starts.
      const thread = makeThread({
        messages: [{ id: 'm1', role: 'user', text: 'Pierwsza — zażółć', timestamp: '10:00' }],
      });
      threads.splice(0, threads.length, thread);
      act(() => {
        useAppStore.setState({ agentThreads: [thread], activeThreadId: thread.id });
        send.mock.calls[0]![0].onThread?.(thread.id);
      });
      expect(await screen.findByRole('log')).toHaveTextContent('Pierwsza — zażółć');
      expect(screen.queryByTestId(start)).toBeNull();

      expect(screen.getByTestId('chat-composer-input')).toBe(input);
      expect(input).toHaveFocus();
      expect(input).toHaveValue('Druga — gęśl');
      expect(input.selectionStart).toBe(5);
      await act(async () => pending.resolve());
    },
  );

  it('never overwrites text typed meanwhile when the send fails, and gives back an empty draft', async () => {
    let pending = deferred<void>();
    const send = vi.fn(() => pending.promise);
    const input = await openUnifiedComposer(send);

    // Typed meanwhile: kept, after the message that did not go (it is not lost either).
    const both = 'Pierwsza wiadomość — żółć\n\nDrugi szkic — łąka';
    fireEvent.change(input, { target: { value: 'Pierwsza wiadomość — żółć' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(send).toHaveBeenCalledTimes(1));
    fireEvent.change(input, { target: { value: 'Drugi szkic — łąka' } });
    await act(async () => {
      pending.reject(new Error('Agent przestał odpowiadać'));
      await pending.promise.catch(() => {});
    });
    await waitFor(() => expect(screen.getByTestId('chat-composer-input')).toHaveValue(both));

    // Nothing typed meanwhile: the failed prompt comes back to be sent again.
    pending = deferred<void>();
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(send).toHaveBeenCalledTimes(2));
    expect(input).toHaveValue('');
    await act(async () => {
      pending.reject(new Error('Agent przestał odpowiadać'));
      await pending.promise.catch(() => {});
    });
    await waitFor(() => expect(screen.getByTestId('chat-composer-input')).toHaveValue(both));
  });
});

describe('RemoteThreadCanvas composer and IME composition', () => {
  const THREAD = 'AI/thread--zakupy.md';
  function summary(): RemoteThreadSummaryDto {
    return {
      path: THREAD,
      name: 'Zakupy',
      partner: '',
      partnerName: '',
      state: 'idle',
      status: '',
      question: '',
      failure: '',
      project: '',
      worktree: '',
      branch: '',
      messages: 0,
      waiting: 0,
      held: false,
      ended: '',
      changed: 0,
    };
  }
  const host: RemoteHostStateDto = {
    deviceId: 'dev_nixos',
    name: 'nixos',
    host: 'nixos.tail.ts.net',
    url: 'http://nixos.tail.ts.net:8790',
    online: true,
    appAvailable: true,
    features: ['chats', 'devices'],
    revision: 4,
    chats: [],
    agents: [],
    projects: [],
  };

  it('does not send on an IME-confirming Enter, sends on a plain Enter', async () => {
    useAppStore.setState({ language: 'en' });
    const calls = installTauri((cmd, args) => {
      if (cmd === 'acp_remote_thread_read') {
        if (Number(args.waitSecs ?? 0) > 0) return new Promise(() => {});
        return {
          deviceId: 'dev_nixos',
          path: THREAD,
          revision: 4,
          chat: summary(),
          messages: [],
          pageLoaded: true,
        };
      }
      if (cmd === 'acp_remote_thread_send') return { ok: true };
      return undefined;
    });
    render(
      <RemoteThreadCanvas
        host={host}
        path={THREAD}
        initialSummary={summary()}
        onBack={() => {}}
        onRefreshOverview={() => {}}
        onNotify={() => {}}
      />,
    );
    const input = await screen.findByTestId('remote-composer-input');
    fireEvent.change(input, { target: { value: POLISH } });
    const sends = () => calls.filter((c) => c.cmd === 'acp_remote_thread_send');

    for (const init of imeEnters()) {
      fireEvent.keyDown(input, init);
    }
    fireEvent.keyDown(input, { key: 'Enter', shiftKey: true });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0));
    });
    expect(sends()).toHaveLength(0);
    expect(input).toHaveValue(POLISH);

    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(sends()).toHaveLength(1));
    expect(sends()[0]!.args).toMatchObject({ deviceId: 'dev_nixos', path: THREAD, text: POLISH });
  });
});

describe('AgentsView ACP status and session reads', () => {
  it('catches a failing thread-session read and keeps the last linked session', async () => {
    installTauri(nativeStub);
    const threadA = makeThread({ id: 'thread-a', title: 'Wątek żółw' });
    const threadB = makeThread({ id: 'thread-b', title: 'Wątek ćma' });
    await bootstrap([threadA, threadB], threadA.id);

    overrides.acpThreadSession = async (...args: unknown[]) => {
      const { threadId } = args[0] as { threadId: string };
      if (threadId === 'thread-a') {
        return {
          linked: true,
          sessionId: 'acp_a',
          threadId,
          agentName: 'Bench Agent',
          status: 'working',
          streamingText: 'Konwerter liczy — łąka',
          pendingApprovals: [],
        };
      }
      throw new Error('acp_thread_session: backend niedostępny');
    };

    render(<AgentsView />);
    expect(await screen.findByText('Konwerter liczy — łąka')).toBeInTheDocument();

    const unhandled = await collectUnhandled(async () => {
      overrides.acpThreadSession = async () => {
        throw new Error('acp_thread_session: backend niedostępny');
      };
      // Away to another thread and back: both reads fail.
      act(() => useAppStore.setState({ activeThreadId: threadB.id }));
      await act(async () => {
        await new Promise((r) => setTimeout(r, 0));
      });
      act(() => useAppStore.setState({ activeThreadId: threadA.id }));
    });

    expect(unhandled).toEqual([]);
    expect(await screen.findByText('Konwerter liczy — łąka')).toBeInTheDocument();
  });

  it('catches a failing publish-status poll and keeps the last good status', async () => {
    const good: DevicePublishStatusDto = {
      enabled: true,
      kind: 'phone',
      links: [{ deviceId: 'dev_nixos', name: 'nixos', state: 'publishing', watched: 1 }],
    };
    installTauri((cmd) => {
      if (cmd === 'acp_devices_manage') {
        return {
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
          devices: [
            {
              id: 'dev_nixos',
              name: 'nixos',
              host: 'nixos.local',
              url: 'http://nixos.local:8790',
              hasToken: true,
              tailnetTrusted: false,
              trustReason: '',
              deviceKind: 'computer',
              scopes: ['see', 'steer', 'start'],
              agents: [],
              pairedAt: '2026-12-15T10:00:00Z',
            },
          ],
          notebookOffers: [],
        };
      }
      return nativeStub(cmd);
    });
    overrides.acpDevicePublishStatus = async () => good;

    const ticks: Array<() => void> = [];
    const realSetInterval = window.setInterval.bind(window);
    vi.spyOn(window, 'setInterval').mockImplementation(((
      fn: TimerHandler,
      ms?: number,
      ...rest: unknown[]
    ) => {
      if (ms === 5000 && typeof fn === 'function') {
        ticks.push(fn as () => void);
      }
      return realSetInterval(fn, ms === 5000 ? 3_600_000 : ms, ...rest);
    }) as typeof window.setInterval);

    await bootstrap([], null);
    render(<AgentsView />);
    fireEvent.click(await screen.findByTestId('agents-utility-tab-security'));
    const card = await screen.findByTestId('acp-devices-card');
    await waitFor(() =>
      expect(within(card).getByTestId('acp-device-publish-dev_nixos')).toHaveAttribute(
        'data-publish-state',
        'publishing',
      ),
    );
    await waitFor(() => expect(ticks.length).toBeGreaterThan(0));

    const unhandled = await collectUnhandled(async () => {
      overrides.acpDevicePublishStatus = async () => {
        throw new Error('acp_device_publish_status: zerwane połączenie');
      };
      act(() => {
        for (const tick of ticks) tick();
      });
    });

    expect(unhandled).toEqual([]);
    expect(within(card).getByTestId('acp-device-publish-dev_nixos')).toHaveAttribute(
      'data-publish-state',
      'publishing',
    );
  });
});

describe('AgentsView composer: a quit while the built-in AI answers', () => {
  // (Other tests of this file put their own in its place, which `dispose` leaves.)
  const realSend = useAppStore.getState().sendAgentMessage;

  it('asks nothing: the message is with it', async () => {
    installTauri((cmd) => {
      if (cmd === 'ai_get_config') {
        return { ...(nativeStub(cmd) as object), provider: 'anthropic', hasApiKey: true };
      }
      if (cmd === 'acp_thread_send') return { routed: false, needsAcpSetup: false };
      if (cmd.startsWith('ai_send_message')) return new Promise(() => {});
      return nativeStub(cmd);
    });
    const thread = makeThread();
    await bootstrap([thread], thread.id);
    useAppStore.setState({ sendAgentMessage: realSend });
    render(<AgentsView />);
    fireEvent.change(await screen.findByTestId('chat-composer-input'), {
      target: { value: POLISH },
    });
    fireEvent.click(screen.getByTestId('chat-send'));
    await waitFor(() => expect(useAppStore.getState().activeAiStream).not.toBeNull());
    let left: boolean | undefined;
    act(() => void leaveWindow().then((leave) => (left = leave)));
    await waitFor(() => expect(left).toBe(true), { timeout: 3000 });
  });
});
