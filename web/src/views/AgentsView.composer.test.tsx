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
import { useAppStore } from '@/store/appStore';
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

describe('AgentsView ACP prompt composer', () => {
  function acpHarness() {
    return installTauri((cmd) => {
      if (cmd === 'acp_discover_agents') {
        return {
          agents: [
            {
              id: 'claude',
              name: 'Claude Code',
              command: 'claude',
              args: [],
              installed: true,
              protocol: 'acp',
            },
          ],
          activeSession: {
            sessionId: 'acp_live',
            agentId: 'claude',
            agentName: 'Claude Code',
            workingDir: '/home/jan/łąka',
            status: 'ready',
          },
        };
      }
      if (cmd === 'acp_session_poll') {
        return {
          sessionId: 'acp_live',
          agentId: 'claude',
          agentName: 'Claude Code',
          workingDir: '/home/jan/łąka',
          status: 'ready',
          messages: [],
          pendingApprovals: [],
          events: [],
        };
      }
      return nativeStub(cmd);
    });
  }

  async function openAcpComposer() {
    await bootstrap([], null);
    render(<AgentsView />);
    fireEvent.click(await screen.findByRole('tab', { name: 'ACP Agents' }));
    return screen.findByTestId('acp-prompt-input');
  }

  it('does not send on an IME-confirming Enter, sends on a plain Enter', async () => {
    acpHarness();
    const send = vi.fn(async () => ({ ok: true }));
    overrides.acpSessionSend = send;
    const input = await openAcpComposer();
    fireEvent.change(input, { target: { value: POLISH } });

    for (const init of imeEnters()) {
      fireEvent.keyDown(input, init);
    }
    fireEvent.keyDown(input, { key: 'Enter', shiftKey: true });
    await act(async () => {
      await Promise.resolve();
    });
    expect(send).not.toHaveBeenCalled();
    expect(input).toHaveValue(POLISH);

    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(send).toHaveBeenCalledWith('acp_live', POLISH));
  });

  it('keeps text typed while the prompt is in flight once the send resolves', async () => {
    acpHarness();
    const pending = deferred<{ ok: boolean }>();
    const send = vi.fn(() => pending.promise);
    overrides.acpSessionSend = send;
    const input = await openAcpComposer();

    fireEvent.change(input, { target: { value: 'Pierwsza wiadomość — żółć' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(send).toHaveBeenCalledWith('acp_live', 'Pierwsza wiadomość — żółć'));

    fireEvent.change(input, { target: { value: 'Drugi szkic — łąka' } });
    await act(async () => {
      pending.resolve({ ok: true });
      await pending.promise;
    });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0));
    });
    expect(screen.getByTestId('acp-prompt-input')).toHaveValue('Drugi szkic — łąka');
  });

  it('never overwrites text typed meanwhile when the send fails, and gives back an empty draft', async () => {
    acpHarness();
    let pending = deferred<{ ok: boolean }>();
    overrides.acpSessionSend = vi.fn(() => pending.promise);
    const input = await openAcpComposer();

    // Typed meanwhile: kept.
    fireEvent.change(input, { target: { value: 'Pierwsza wiadomość — żółć' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(overrides.acpSessionSend).toHaveBeenCalledTimes(1));
    fireEvent.change(input, { target: { value: 'Drugi szkic — łąka' } });
    await act(async () => {
      pending.reject(new Error('Agent przestał odpowiadać'));
      await pending.promise.catch(() => {});
    });
    await waitFor(() =>
      expect(screen.getByTestId('acp-prompt-input')).toHaveValue('Drugi szkic — łąka'),
    );

    // Nothing typed meanwhile: the failed prompt comes back to be sent again.
    pending = deferred<{ ok: boolean }>();
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(overrides.acpSessionSend).toHaveBeenCalledTimes(2));
    expect(input).toHaveValue('');
    await act(async () => {
      pending.reject(new Error('Agent przestał odpowiadać'));
      await pending.promise.catch(() => {});
    });
    await waitFor(() =>
      expect(screen.getByTestId('acp-prompt-input')).toHaveValue('Drugi szkic — łąka'),
    );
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
    fireEvent.click(await screen.findByRole('tab', { name: 'Secret Drop & Devices' }));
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
