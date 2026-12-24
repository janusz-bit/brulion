import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  ACP_EVENT,
  BrulionClient,
  createMockTransport,
  DEFAULT_GIT_STATUS,
  type AgentThread,
  type CodeProjectDto,
  type PlatformKind,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';

function createSpyPlatformTransport(
  platform: PlatformKind,
  initialThreads: AgentThread[],
): {
  transport: RpcTransport;
  rpcCalls: Array<{ method: RpcMethodName; params: unknown }>;
  setThreads: (threads: AgentThread[]) => void;
  getThreads: () => AgentThread[];
} {
  const base = createMockTransport();
  let threads = initialThreads.map((th) => ({ ...th, messages: [...th.messages] }));
  const rpcCalls: Array<{ method: RpcMethodName; params: unknown }> = [];

  const transport: RpcTransport = {
    kind: platform === 'web' ? 'mock' : 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      rpcCalls.push({ method, params });
      if (method === 'agents.list') {
        const res = (await base.call(method, params)) as RpcResult<'agents.list'>;
        return {
          ...res,
          threads: threads.map((th) => ({ ...th, messages: [...th.messages] })),
        } as RpcResult<M>;
      }
      if (method === 'agents.send') {
        const p = params as RpcParams<'agents.send'>;
        const target =
          (p.threadId ? threads.find((th) => th.id === p.threadId) : undefined) ?? threads[0];
        if (target && p.message?.trim()) {
          target.messages = [
            ...target.messages,
            {
              id: `u-${target.messages.length + 1}`,
              role: 'user',
              text: p.message.trim(),
              timestamp: '10:05',
            },
            {
              id: `a-${target.messages.length + 2}`,
              role: 'assistant',
              text: `Recorded message in "${target.project}" (local offline shell, 2 notes indexed; no external AI provider configured).`,
              timestamp: '10:05',
            },
          ];
          return { thread: { ...target, messages: [...target.messages] } } as RpcResult<M>;
        }
        if (target && p.approvalDecision) {
          target.messages = [
            ...target.messages,
            {
              id: `a-${target.messages.length + 1}`,
              role: 'assistant',
              text: 'Decision recorded in local session.',
              timestamp: '10:05',
            },
          ];
          return { thread: { ...target, messages: [...target.messages] } } as RpcResult<M>;
        }
      }
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return {
          ...(res as RpcResult<'app.bootstrap'>),
          platform,
        } as RpcResult<M>;
      }
      return res;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };

  return {
    transport,
    rpcCalls,
    setThreads(next) {
      threads = next.map((th) => ({ ...th, messages: [...th.messages] }));
    },
    getThreads() {
      return threads;
    },
  };
}

function installMockTauriHarness(
  handler: (cmd: string, args: Record<string, unknown>) => unknown | Promise<unknown>,
  /** Holds back a `listen` as a busy machine does: the listener hears nothing until it resolves. */
  beforeListen?: (event: string) => Promise<void> | undefined,
) {
  let nextCbId = 1;
  let nextEventId = 100;
  const callbacks = new Map<number, (payload: unknown) => void>();
  const eventListeners = new Map<string, Array<{ eventId: number; callbackId: number }>>();
  const calls: Array<{ cmd: string; args: Record<string, unknown> }> = [];

  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    calls.push({ cmd, args });
    if (cmd === 'plugin:event|listen') {
      const event = String(args.event ?? '');
      const callbackId = Number(args.handler);
      const eventId = nextEventId++;
      await beforeListen?.(event);
      const list = eventListeners.get(event) ?? [];
      list.push({ eventId, callbackId });
      eventListeners.set(event, list);
      return eventId;
    }
    if (cmd === 'plugin:event|unlisten') {
      const event = String(args.event ?? '');
      const eventId = Number(args.eventId);
      const list = eventListeners.get(event);
      if (list) {
        eventListeners.set(
          event,
          list.filter((entry) => entry.eventId !== eventId),
        );
      }
      return undefined;
    }
    return handler(cmd, args);
  });

  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn((cb?: (payload: unknown) => void) => {
      const id = nextCbId++;
      if (cb) callbacks.set(id, cb);
      return id;
    }),
    unregisterCallback: vi.fn((id: number) => {
      callbacks.delete(id);
    }),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn((event: string, eventId: number) => {
      const list = eventListeners.get(event);
      if (list) {
        eventListeners.set(
          event,
          list.filter((entry) => entry.eventId !== eventId),
        );
      }
    }),
  };

  return {
    invoke,
    calls,
    emitEvent(eventName: string, payload: unknown) {
      const list = eventListeners.get(eventName) ?? [];
      for (const entry of list) {
        const cb = callbacks.get(entry.callbackId);
        cb?.({ event: eventName, id: entry.eventId, payload });
      }
    },
  };
}

function defaultNativeStubs(cmd: string): unknown {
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
    case 'acp_devices_manage':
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
        devices: [],
        notebookOffers: [],
      };
    case 'acp_remote_overview':
      return { devices: [] };
    case 'code_projects_list':
      return [PANTRY_PROJECT];
    case 'code_git_status':
      return { ...DEFAULT_GIT_STATUS, isGitRepo: true, branch: 'main' };
    case 'code_git_checkpoint':
      return { ok: true, message: '', checkpoints: [] };
    case 'code_files_list':
      return { files: [], totalCount: 0, truncated: false };
    case 'code_scripts_load':
      return { scripts: [] };
    case 'code_threads_list':
      return { threads: [] };
    case 'code_git_diff_base':
      return { hunks: [] };
    default:
      return {};
  }
}

const PANTRY_PROJECT: CodeProjectDto = {
  id: 'pantry',
  name: 'pantry',
  rootPath: '/tmp/pantry',
  addedAt: '2026-12-15 03:00',
  isGitRepo: true,
  currentBranch: 'main',
  dirtyCount: 0,
};

function makeProjectThread(overrides: Partial<AgentThread> = {}): AgentThread {
  return {
    id: 'thread-pantry-acp-1',
    title: 'Explain the converter',
    project: 'pantry',
    model: 'Bench Agent',
    mode: 'build',
    state: 'idle',
    updatedAgo: '10:00',
    updatedAtMs: 1_765_000_000_000,
    unread: false,
    changedFilesCount: 0,
    messages: [
      {
        id: 'm-1',
        role: 'user',
        text: 'Explain the converter',
        timestamp: '10:00',
      },
      {
        id: 'm-2',
        role: 'assistant',
        text: 'The converter keeps every unit as its size in millilitres.',
        timestamp: '10:00',
      },
    ],
    ...overrides,
  };
}

function makeNotesThread(overrides: Partial<AgentThread> = {}): AgentThread {
  return {
    id: 'thread-notes-1',
    title: 'Daily notes',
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

beforeEach(() => {
  window.localStorage.clear();
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('Project thread composer routing to linked live ACP agent session', () => {
  it('routes sendAgentMessage to acp_thread_send instead of agents.send or built-in AI, preserving Polish diacritics', async () => {
    const projectThread = makeProjectThread();
    const spy = createSpyPlatformTransport('linux', [projectThread]);
    let aiProvider: 'none' | 'anthropic' = 'none';
    let sessionStatus = 'ready';

    const harness = installMockTauriHarness((cmd, args) => {
      if (cmd === 'ai_get_config') {
        return {
          provider: aiProvider,
          baseUrl: '',
          model: aiProvider === 'anthropic' ? 'claude-sonnet-4-5' : '',
          hasApiKey: aiProvider === 'anthropic',
          systemPrompt: '',
          effectiveModel: aiProvider === 'anthropic' ? 'claude-sonnet-4-5' : '',
        };
      }
      if (cmd === 'acp_thread_send') {
        sessionStatus = 'working';
        const prompt = String(args.prompt ?? '');
        const current = spy.getThreads();
        current[0]!.messages = [
          ...current[0]!.messages,
          { id: `u-acp-${current[0]!.messages.length + 1}`, role: 'user', text: prompt, timestamp: '10:06' },
        ];
        spy.setThreads(current);
        return {
          routed: true,
          sessionId: 'acp_bench_42',
          path: 'AI/acp--acp_bench_42.md',
          threadId: projectThread.id,
          agentId: 'bench',
          agentName: 'Bench Agent',
          status: 'working',
        };
      }
      if (cmd === 'acp_thread_session') {
        return {
          linked: true,
          sessionId: 'acp_bench_42',
          path: 'AI/acp--acp_bench_42.md',
          threadId: projectThread.id,
          agentId: 'bench',
          agentName: 'Bench Agent',
          status: sessionStatus,
          pendingApprovals: [],
        };
      }
      return defaultNativeStubs(cmd);
    });

    const client = new BrulionClient(spy.transport);
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en', activeThreadId: projectThread.id });
    spy.rpcCalls.length = 0;

    // 1. With no built-in AI provider configured, must route to ACP and NEVER hit agents.send fallback.
    const polishPrompt = 'Zażółć gęślą jaźń — explain the converter again';
    await useAppStore.getState().sendAgentMessage({
      threadId: projectThread.id,
      message: polishPrompt,
      project: 'pantry',
      model: 'Bench Agent',
      mode: 'build',
    });

    expect(spy.rpcCalls.map((c) => c.method)).not.toContain('agents.send');
    expect(harness.invoke).toHaveBeenCalledWith(
      'acp_thread_send',
      expect.objectContaining({
        threadId: projectThread.id,
        prompt: polishPrompt,
        project: 'pantry',
        mode: 'build',
      }),
      undefined,
    );
    expect(useAppStore.getState().activeAiStream?.acpSessionId).toBe('acp_bench_42');

    // Stream delta then final done event (simulating Rust mirror persisting the assistant reply).
    act(() => {
      harness.emitEvent(ACP_EVENT, {
        sessionId: 'acp_bench_42',
        kind: 'delta',
        turnId: 'turn_1',
        text: 'Konwerter przelicza jednostki przez mililitry…',
        thoughts: 'Sprawdzam jednostki z polskimi znakami: ąćęłńóśźż.',
        status: 'working',
        timestampMs: Date.now(),
      });
    });
    expect(useAppStore.getState().activeAiStream?.text).toBe(
      'Konwerter przelicza jednostki przez mililitry…',
    );
    expect(useAppStore.getState().activeAiStream?.thinking).toContain('ąćęłńóśźż');

    sessionStatus = 'ready';
    const current = spy.getThreads();
    current[0]!.messages = [
      ...current[0]!.messages,
      {
        id: 'a-acp-final',
        role: 'assistant',
        text: 'Konwerter przelicza jednostki przez mililitry (zażółć gęślą jaźń).',
        timestamp: '10:06',
      },
    ];
    spy.setThreads(current);

    act(() => {
      harness.emitEvent(ACP_EVENT, {
        sessionId: 'acp_bench_42',
        kind: 'done',
        turnId: 'turn_1',
        text: 'Konwerter przelicza jednostki przez mililitry (zażółć gęślą jaźń).',
        status: 'ready',
        stopReason: 'end_turn',
        timestampMs: Date.now(),
      });
    });

    await waitFor(() => {
      expect(useAppStore.getState().activeAiStream).toBeNull();
    });
    const updated = useAppStore
      .getState()
      .agentThreads.find((th) => th.id === projectThread.id)!;
    expect(updated.messages.at(-1)?.text).toBe(
      'Konwerter przelicza jednostki przez mililitry (zażółć gęślą jaźń).',
    );
    expect(updated.messages.some((m) => m.text.includes('no external AI provider configured'))).toBe(
      false,
    );

    // 2. Even when a built-in AI provider IS configured, a linked ACP thread must STILL route to ACP,
    //    not to ai_send_message_stream / ai_send_message.
    aiProvider = 'anthropic';
    spy.rpcCalls.length = 0;
    const acpSendCallsBefore = harness.calls.filter((c) => c.cmd === 'acp_thread_send').length;

    await useAppStore.getState().sendAgentMessage({
      threadId: projectThread.id,
      message: 'Follow-up with built-in AI enabled',
      project: 'pantry',
      model: 'Bench Agent',
      mode: 'build',
    });

    expect(harness.calls.filter((c) => c.cmd === 'acp_thread_send').length).toBe(
      acpSendCallsBefore + 1,
    );
    expect(harness.calls.some((c) => c.cmd === 'ai_send_message_stream')).toBe(false);
    expect(harness.calls.some((c) => c.cmd === 'ai_send_message')).toBe(false);
    expect(spy.rpcCalls.map((c) => c.method)).not.toContain('agents.send');
  });

  it('AgentsView composer sends to linked ACP session, renders streaming & tool approval card, approves, and shows final reply', async () => {
    const projectThread = makeProjectThread();
    const spy = createSpyPlatformTransport('linux', [projectThread]);
    let sessionStatus = 'ready';
    let pendingApprovals: Array<Record<string, unknown>> = [];

    const harness = installMockTauriHarness((cmd, args) => {
      if (cmd === 'acp_thread_session') {
        return {
          linked: true,
          sessionId: 'acp_bench_99',
          path: 'AI/acp--acp_bench_99.md',
          threadId: projectThread.id,
          agentId: 'bench',
          agentName: 'Bench Agent',
          status: sessionStatus,
          pendingApprovals,
        };
      }
      if (cmd === 'acp_thread_send') {
        sessionStatus = 'working';
        const prompt = String(args.prompt ?? '');
        const current = spy.getThreads();
        current[0]!.messages = [
          ...current[0]!.messages,
          { id: 'u-tbsp', role: 'user', text: prompt, timestamp: '10:07' },
        ];
        spy.setThreads(current);
        return {
          routed: true,
          sessionId: 'acp_bench_99',
          path: 'AI/acp--acp_bench_99.md',
          threadId: projectThread.id,
          agentId: 'bench',
          agentName: 'Bench Agent',
          status: 'working',
        };
      }
      if (cmd === 'acp_session_respond_permission') {
        pendingApprovals = [];
        sessionStatus = 'working';
        return { ok: true };
      }
      return defaultNativeStubs(cmd);
    });

    const client = new BrulionClient(spy.transport);
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en', activeThreadId: projectThread.id });
    spy.rpcCalls.length = 0;

    render(<AgentsView />);

    const composer = await screen.findByPlaceholderText(/What should the agent do/i);
    fireEvent.change(composer, {
      target: { value: 'Dodaj łyżkę stołową — add tablespoons' },
    });
    fireEvent.click(screen.getByTestId('chat-send'));

    await waitFor(() => {
      expect(harness.calls.some((c) => c.cmd === 'acp_thread_send')).toBe(true);
    });
    expect(spy.rpcCalls.map((c) => c.method)).not.toContain('agents.send');

    // Live streaming text appears in the Chat tab.
    act(() => {
      harness.emitEvent(ACP_EVENT, {
        sessionId: 'acp_bench_99',
        kind: 'delta',
        turnId: 'turn_tbsp',
        text: 'Adding tablespoons to pantry/units.py…',
        status: 'working',
        timestampMs: Date.now(),
      });
    });
    expect(await screen.findByText(/Adding tablespoons to pantry\/units\.py/)).toBeInTheDocument();

    // Agent asks for tool approval -> approval card renders in the Chat tab and approves cleanly.
    const approval = {
      requestId: 'perm_unittest_1',
      title: 'python3 -m unittest -q',
      kind: 'execute',
      details: JSON.stringify({ command: 'python3 -m unittest -q', description: 'Run the unit tests' }),
      plan: '',
      options: [
        { id: 'allow-once', name: 'Allow once', kind: 'allow_once' },
        { id: 'allow-always', name: 'Always allow', kind: 'allow_always' },
        { id: 'reject', name: 'Reject', kind: 'reject_once' },
      ],
      diffs: [],
    };
    sessionStatus = 'waiting_approval';
    pendingApprovals = [approval];
    act(() => {
      harness.emitEvent(ACP_EVENT, {
        sessionId: 'acp_bench_99',
        kind: 'toolApproval',
        turnId: 'turn_tbsp',
        status: 'waiting_approval',
        approval,
        timestampMs: Date.now(),
      });
    });

    const approvalCard = await screen.findByTestId('acp-approval-card');
    expect(approvalCard).toHaveTextContent('python3 -m unittest -q');
    fireEvent.click(within(approvalCard).getByTestId('acp-approval-approve-btn'));

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_respond_permission',
        {
          sessionId: 'acp_bench_99',
          requestId: 'perm_unittest_1',
          approved: true,
        },
        undefined,
      );
    });

    // Agent finishes turn and final answer appears in the thread.
    sessionStatus = 'ready';
    const current = spy.getThreads();
    current[0]!.messages = [
      ...current[0]!.messages,
      {
        id: 'a-tbsp-final',
        role: 'assistant',
        text: 'Tablespoons added (tbsp = 14.79 ml). All tests pass.',
        timestamp: '10:08',
      },
    ];
    spy.setThreads(current);

    act(() => {
      harness.emitEvent(ACP_EVENT, {
        sessionId: 'acp_bench_99',
        kind: 'done',
        turnId: 'turn_tbsp',
        text: 'Tablespoons added (tbsp = 14.79 ml). All tests pass.',
        status: 'ready',
        stopReason: 'end_turn',
        timestampMs: Date.now(),
      });
    });

    expect(await screen.findByText(/Tablespoons added \(tbsp = 14\.79 ml\)/)).toBeInTheDocument();
    expect(screen.queryByTestId('acp-approval-card')).toBeNull();
    expect(screen.queryByText(/no external AI provider configured/i)).toBeNull();
  });

  it('cancels a streaming ACP turn via acp_session_cancel and restores draft on ACP busy error without falling back to agents.send', async () => {
    const projectThread = makeProjectThread();
    const spy = createSpyPlatformTransport('linux', [projectThread]);
    let failBusy = false;

    const harness = installMockTauriHarness((cmd) => {
      if (cmd === 'acp_thread_session') {
        return {
          linked: true,
          sessionId: 'acp_cancel_1',
          path: 'AI/acp--acp_cancel_1.md',
          threadId: projectThread.id,
          agentId: 'bench',
          agentName: 'Bench Agent',
          status: 'ready',
          pendingApprovals: [],
        };
      }
      if (cmd === 'acp_thread_send') {
        if (failBusy) {
          return Promise.reject(new Error('A turn is already running in this ACP session'));
        }
        return {
          routed: true,
          sessionId: 'acp_cancel_1',
          path: 'AI/acp--acp_cancel_1.md',
          threadId: projectThread.id,
          agentId: 'bench',
          agentName: 'Bench Agent',
          status: 'working',
        };
      }
      if (cmd === 'acp_session_cancel') {
        return { ok: true };
      }
      return defaultNativeStubs(cmd);
    });

    const client = new BrulionClient(spy.transport);
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en', activeThreadId: projectThread.id });
    spy.rpcCalls.length = 0;

    render(<AgentsView />);

    const composer = await screen.findByPlaceholderText(/What should the agent do/i);
    fireEvent.change(composer, { target: { value: 'Long running task' } });
    fireEvent.click(screen.getByTestId('chat-send'));

    const stopBtn = await screen.findByTestId('chat-stop');
    fireEvent.click(stopBtn);

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_cancel',
        { sessionId: 'acp_cancel_1' },
        undefined,
      );
    });
    expect(harness.calls.some((c) => c.cmd === 'ai_cancel_stream')).toBe(false);

    act(() => {
      harness.emitEvent(ACP_EVENT, {
        sessionId: 'acp_cancel_1',
        kind: 'status',
        status: 'ready',
        message: 'ACP turn cancelled',
        timestampMs: Date.now(),
      });
    });
    await waitFor(() => {
      expect(useAppStore.getState().activeAiStream).toBeNull();
    });

    // Busy rejection must restore draft, show danger toast, and NEVER fall back to agents.send.
    failBusy = true;
    spy.rpcCalls.length = 0;
    fireEvent.change(composer, { target: { value: 'Queued follow-up text' } });
    fireEvent.click(screen.getByTestId('chat-send'));

    await waitFor(() => {
      expect((composer as HTMLTextAreaElement).value).toBe('Queued follow-up text');
    });
    expect(useAppStore.getState().toasts.at(-1)?.tone).toBe('danger');
    expect(spy.rpcCalls.map((c) => c.method)).not.toContain('agents.send');
  });

  it('keeps non-ACP notes threads and thread approvalDecision behavior unchanged', async () => {
    const notesThread = makeNotesThread();
    const spy = createSpyPlatformTransport('linux', [notesThread]);

    const harness = installMockTauriHarness((cmd) => {
      if (cmd === 'acp_thread_send') {
        return { routed: false };
      }
      if (cmd === 'acp_thread_session') {
        return { linked: false, pendingApprovals: [] };
      }
      return defaultNativeStubs(cmd);
    });

    const client = new BrulionClient(spy.transport);
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en', activeThreadId: notesThread.id });
    spy.rpcCalls.length = 0;

    // Non-ACP notes thread with no built-in AI provider falls back to agents.send as before.
    await useAppStore.getState().sendAgentMessage({
      threadId: notesThread.id,
      message: 'Summarize my note',
      project: 'Notes',
      mode: 'notes',
    });
    expect(spy.rpcCalls.map((c) => c.method)).toContain('agents.send');

    // approvalDecision skips acp_thread_send and goes straight to agents.send.
    const acpSendCountBefore = harness.calls.filter((c) => c.cmd === 'acp_thread_send').length;
    spy.rpcCalls.length = 0;
    await useAppStore.getState().sendAgentMessage({
      threadId: notesThread.id,
      approvalDecision: { approvalId: 'appr-1', decision: 'once' },
    });
    expect(spy.rpcCalls.map((c) => c.method)).toContain('agents.send');
    expect(harness.calls.filter((c) => c.cmd === 'acp_thread_send').length).toBe(
      acpSendCountBefore,
    );
  });
});

/** The bench agent's session as the shell knows it: what `acp_thread_session` answers is read from
 *  here at the moment of the call, the events are told by the test. */
function benchSession(threadId: string) {
  const sessionId = 'acp_bench_race';
  return {
    sessionId,
    status: 'ready',
    streamingText: '',
    pendingApprovals: [] as unknown[],
    read() {
      return {
        linked: true,
        sessionId,
        threadId,
        agentId: 'bench',
        agentName: 'Bench Agent',
        status: this.status,
        streamingText: this.streamingText,
        pendingApprovals: [...this.pendingApprovals],
      };
    },
    sent() {
      return {
        routed: true,
        sessionId,
        threadId,
        agentId: 'bench',
        agentName: 'Bench Agent',
        status: 'working',
      };
    },
  };
}

const UNITTEST_APPROVAL = {
  requestId: 'perm_race_1',
  title: 'python3 -m unittest -q',
  kind: 'execute',
  details: '',
  plan: '',
  options: [
    { id: 'allow-once', name: 'Allow once', kind: 'allow_once' },
    { id: 'reject', name: 'Reject', kind: 'reject_once' },
  ],
  diffs: [],
};

describe('A linked ACP thread on a slow machine: answers and events cross on the way', () => {
  const FOLLOW_UP = 'Dodaj łyżkę stołową — add tablespoons';

  function addMessage(
    spy: ReturnType<typeof createSpyPlatformTransport>,
    role: 'user' | 'assistant',
    text: string,
  ) {
    const threads = spy.getThreads();
    const thread = threads[0]!;
    thread.messages = [
      ...thread.messages,
      { id: `msg-${thread.messages.length + 1}`, role, text, timestamp: '10:07' },
    ];
    spy.setThreads(threads);
  }

  async function sendFollowUp() {
    const composer = await screen.findByPlaceholderText(/What should the agent do/i);
    fireEvent.change(composer, { target: { value: FOLLOW_UP } });
    await waitFor(() => expect(screen.getByTestId('chat-send')).toBeEnabled());
    fireEvent.click(screen.getByTestId('chat-send'));
    await waitFor(() => {
      expect(useAppStore.getState().activeAiStream?.acpSessionId).toBe('acp_bench_race');
    });
  }

  it('keeps the approval card when a reading of the session begun before the question answers after it', async () => {
    const thread = makeProjectThread();
    const spy = createSpyPlatformTransport('linux', [thread]);
    const session = benchSession(thread.id);
    const held: Array<() => void> = [];
    let hold = false;
    const harness = installMockTauriHarness((cmd, args) => {
      if (cmd === 'acp_thread_session') {
        const snapshot = session.read();
        return hold
          ? new Promise((resolve) => held.push(() => resolve(snapshot)))
          : snapshot;
      }
      if (cmd === 'acp_thread_send') {
        session.status = 'working';
        hold = true;
        addMessage(spy, 'user', String(args.prompt));
        return session.sent();
      }
      return defaultNativeStubs(cmd);
    });
    await useAppStore.getState().bootstrap(new BrulionClient(spy.transport));
    useAppStore.setState({ language: 'en', activeThreadId: thread.id });
    render(<AgentsView />);
    await sendFollowUp();
    await waitFor(() => expect(held.length).toBeGreaterThan(0));

    session.status = 'waiting_approval';
    session.pendingApprovals = [UNITTEST_APPROVAL];
    act(() => {
      harness.emitEvent(ACP_EVENT, {
        sessionId: session.sessionId,
        kind: 'toolApproval',
        turnId: 'turn_race',
        status: 'waiting_approval',
        approval: UNITTEST_APPROVAL,
        timestampMs: Date.now(),
      });
    });
    await act(async () => {
      for (const answer of held.splice(0)) answer();
    });

    expect(await screen.findByTestId('acp-approval-card')).toHaveTextContent(
      'python3 -m unittest -q',
    );
  });

  it('is not left with half an answer when a reading begun while it was written answers after its end', async () => {
    const thread = makeProjectThread();
    const spy = createSpyPlatformTransport('linux', [thread]);
    const session = benchSession(thread.id);
    // A turn begun elsewhere (`brulion-cli app chat start`): the thread is opened while it goes on.
    session.status = 'working';
    session.streamingText = 'I can add';
    const held: Array<() => void> = [];
    let hold = true;
    const harness = installMockTauriHarness((cmd) => {
      if (cmd === 'acp_thread_session') {
        const snapshot = session.read();
        return hold
          ? new Promise((resolve) => held.push(() => resolve(snapshot)))
          : snapshot;
      }
      return defaultNativeStubs(cmd);
    });
    await useAppStore.getState().bootstrap(new BrulionClient(spy.transport));
    useAppStore.setState({ language: 'en', activeThreadId: thread.id });
    render(<AgentsView />);
    await waitFor(() => expect(held.length).toBeGreaterThan(0));

    hold = false;
    session.status = 'ready';
    session.streamingText = '';
    act(() => {
      harness.emitEvent(ACP_EVENT, {
        sessionId: session.sessionId,
        kind: 'delta',
        turnId: 'turn_race',
        text: 'I can add a unit',
        timestampMs: Date.now(),
      });
      harness.emitEvent(ACP_EVENT, {
        sessionId: session.sessionId,
        kind: 'done',
        turnId: 'turn_race',
        text: 'I can add a unit or explain the converter.',
        status: 'ready',
        stopReason: 'end_turn',
        timestampMs: Date.now(),
      });
    });
    await act(async () => {
      for (const reading of held.splice(0)) reading();
    });

    // The whole answer is in the thread; the one being written is gone and the next message can go.
    expect(screen.queryByText(/I can add/)).toBeNull();
    fireEvent.change(await screen.findByTestId('chat-composer-input'), {
      target: { value: 'Jeszcze jedno — zażółć' },
    });
    expect(screen.getByTestId('chat-send')).toBeEnabled();
  });

  it('shows the approval card when the question comes while the view (re)joins the events', async () => {
    const thread = makeProjectThread();
    const spy = createSpyPlatformTransport('linux', [thread]);
    const session = benchSession(thread.id);
    let slow = false;
    const joining: Array<() => void> = [];
    const harness = installMockTauriHarness(
      (cmd, args) => {
        if (cmd === 'acp_thread_session') return session.read();
        if (cmd === 'acp_thread_send') {
          session.status = 'working';
          slow = true;
          addMessage(spy, 'user', String(args.prompt));
          return session.sent();
        }
        return defaultNativeStubs(cmd);
      },
      (event) =>
        slow && event === ACP_EVENT
          ? new Promise<void>((resolve) => joining.push(resolve))
          : undefined,
    );
    await useAppStore.getState().bootstrap(new BrulionClient(spy.transport));
    useAppStore.setState({ language: 'en', activeThreadId: thread.id });
    render(<AgentsView />);
    await sendFollowUp();
    // (Whatever the view reads at the turn's start is read: the agent asks only now.)
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });

    session.status = 'waiting_approval';
    session.pendingApprovals = [UNITTEST_APPROVAL];
    act(() => {
      harness.emitEvent(ACP_EVENT, {
        sessionId: session.sessionId,
        kind: 'toolApproval',
        turnId: 'turn_race',
        status: 'waiting_approval',
        approval: UNITTEST_APPROVAL,
        timestampMs: Date.now(),
      });
    });
    await act(async () => {
      for (const join of joining.splice(0)) join();
    });

    expect(await screen.findByTestId('acp-approval-card')).toHaveTextContent(
      'python3 -m unittest -q',
    );
  });

  it('shows a turn that ended before the list of threads was read once, not twice', async () => {
    const thread = makeProjectThread();
    const spy = createSpyPlatformTransport('linux', [thread]);
    const session = benchSession(thread.id);
    const answer = 'I can add a unit or explain the converter.';
    const harness = installMockTauriHarness((cmd, args) => {
      if (cmd === 'acp_thread_session') return session.read();
      if (cmd === 'acp_thread_send') {
        // The whole turn passes before the window asks for the list of threads.
        addMessage(spy, 'user', String(args.prompt));
        harness.emitEvent(ACP_EVENT, {
          sessionId: session.sessionId,
          kind: 'delta',
          turnId: 'turn_race',
          text: 'I can add a unit',
          timestampMs: Date.now(),
        });
        addMessage(spy, 'assistant', answer);
        harness.emitEvent(ACP_EVENT, {
          sessionId: session.sessionId,
          kind: 'done',
          turnId: 'turn_race',
          text: answer,
          status: 'ready',
          stopReason: 'end_turn',
          timestampMs: Date.now(),
        });
        return session.sent();
      }
      return defaultNativeStubs(cmd);
    });
    await useAppStore.getState().bootstrap(new BrulionClient(spy.transport));
    useAppStore.setState({ language: 'en', activeThreadId: thread.id });

    await useAppStore.getState().sendAgentMessage({
      threadId: thread.id,
      message: FOLLOW_UP,
      project: 'pantry',
      mode: 'build',
    });
    await waitFor(() => expect(useAppStore.getState().activeAiStream).toBeNull());

    const shown = useAppStore.getState().agentThreads.find((th) => th.id === thread.id)!;
    expect(shown.messages.map((m) => `${m.role}: ${m.text}`).slice(2)).toEqual([
      `user: ${FOLLOW_UP}`,
      `assistant: ${answer}`,
    ]);
  });

  /** A live thread whose `acp_thread_send`s wait until the test lets each go. */
  async function renderWithSlowSends() {
    const thread = makeProjectThread();
    const spy = createSpyPlatformTransport('linux', [thread]);
    const session = benchSession(thread.id);
    const onTheWay: Array<{ accept: () => void; refuse: (reason: string) => void }> = [];
    const harness = installMockTauriHarness((cmd, args) => {
      if (cmd === 'acp_thread_session') return session.read();
      if (cmd === 'acp_thread_send') {
        return new Promise((resolve, reject) => {
          onTheWay.push({
            accept: () => {
              session.status = 'working';
              addMessage(spy, 'user', String(args.prompt));
              resolve({ ...session.sent(), queued: Boolean(args.deliveryMode) });
            },
            refuse: (reason) => reject(new Error(reason)),
          });
        });
      }
      return defaultNativeStubs(cmd);
    });
    await useAppStore.getState().bootstrap(new BrulionClient(spy.transport));
    useAppStore.setState({ language: 'en', activeThreadId: thread.id });
    render(<AgentsView />);
    const composer = await screen.findByTestId('chat-composer-input');
    const write = (text: string) => fireEvent.change(composer, { target: { value: text } });
    const send = async (text: string) => {
      write(text);
      await waitFor(() => expect(screen.getByTestId('chat-send')).toBeEnabled());
      fireEvent.click(screen.getByTestId('chat-send'));
      await waitFor(() => expect(composer).toHaveValue(''));
    };
    const told = () =>
      harness.calls
        .filter((call) => call.cmd === 'acp_thread_send')
        .map((call) => [call.args.prompt, call.args.deliveryMode ?? 'send']);
    return { composer, write, send, told, onTheWay };
  }

  it('sends the messages written while the first one is on its way after it, one by one', async () => {
    const { composer, send, told, onTheWay } = await renderWithSlowSends();
    await send('Pierwsza — zażółć');
    await waitFor(() => expect(onTheWay).toHaveLength(1));
    await send('Druga — gęślą');
    await send('Trzecia — jaźń');
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(told()).toEqual([['Pierwsza — zażółć', 'send']]);

    for (const sent of [1, 2, 3]) {
      await waitFor(() => expect(onTheWay).toHaveLength(sent));
      await act(async () => onTheWay[sent - 1]!.accept());
    }

    expect(told()).toEqual([
      ['Pierwsza — zażółć', 'send'],
      ['Druga — gęślą', 'queue'],
      ['Trzecia — jaźń', 'queue'],
    ]);
    expect(composer).toHaveValue('');
  });

  it('puts every message that did not go back into the composer, before what was written since', async () => {
    const { composer, write, send, told, onTheWay } = await renderWithSlowSends();
    await send('Pierwsza — zażółć');
    await waitFor(() => expect(onTheWay).toHaveLength(1));
    await send('Druga — gęślą');
    write('Trzecia, jeszcze pisana');

    await act(async () => onTheWay[0]!.refuse('agent się nie uruchomił'));

    await waitFor(() =>
      expect(composer).toHaveValue('Pierwsza — zażółć\n\nDruga — gęślą\n\nTrzecia, jeszcze pisana'),
    );
    expect(told()).toEqual([['Pierwsza — zażółć', 'send']]);
  });

  /** A live thread, a message to send in it, and lists of threads that can be held back. */
  async function prepareTurn() {
    const thread = makeProjectThread();
    const spy = createSpyPlatformTransport('linux', [thread]);
    const session = benchSession(thread.id);
    const harness = installMockTauriHarness((cmd, args) => {
      if (cmd === 'acp_thread_session') return session.read();
      if (cmd === 'acp_thread_send') {
        session.status = 'working';
        addMessage(spy, 'user', String(args.prompt));
        return session.sent();
      }
      return defaultNativeStubs(cmd);
    });
    const lists: Array<() => void> = [];
    const holding = { lists: false };
    const call = spy.transport.call.bind(spy.transport);
    spy.transport.call = (async (method: RpcMethodName, params: never) => {
      const answer = await call(method, params);
      if (method === 'agents.list' && holding.lists) {
        await new Promise<void>((resolve) => lists.push(resolve));
      }
      return answer;
    }) as typeof spy.transport.call;
    await useAppStore.getState().bootstrap(new BrulionClient(spy.transport));
    useAppStore.setState({ language: 'en', activeThreadId: thread.id });
    const send = () =>
      useAppStore.getState().sendAgentMessage({
        threadId: thread.id,
        message: FOLLOW_UP,
        project: 'pantry',
        mode: 'build',
      });
    const emit = (event: Record<string, unknown>) =>
      harness.emitEvent(ACP_EVENT, {
        sessionId: session.sessionId,
        turnId: 'turn_race',
        timestampMs: Date.now(),
        ...event,
      });
    return { spy, session, send, emit, lists, holding };
  }

  async function beginTurn() {
    const turn = await prepareTurn();
    await turn.send();
    expect(useAppStore.getState().activeAiStream).not.toBeNull();
    expect(useAppStore.getState().runningAgentsCount).toBe(1);
    return turn;
  }

  it('counts no agent at work once the turn ended, also when a later list of threads came first', async () => {
    const { spy, session, emit, lists, holding } = await beginTurn();
    addMessage(spy, 'assistant', 'Gotowe — łyżka stołowa.');
    session.status = 'ready';
    holding.lists = true;
    emit({ kind: 'done', text: 'Gotowe — łyżka stołowa.', status: 'ready' });
    await waitFor(() => expect(lists).toHaveLength(1));
    holding.lists = false;
    await useAppStore.getState().refreshCoreData();
    lists[0]!();

    await waitFor(() => expect(useAppStore.getState().activeAiStream).toBeNull());
    expect(useAppStore.getState().runningAgentsCount).toBe(0);
  });

  it('writes nothing of a failed turn into the notebook opened since', async () => {
    const { spy, emit } = await beginTurn();
    useAppStore.setState({ vaultPath: '/notatniki/inny', agentThreads: [] });
    emit({ kind: 'error', error: 'ACP agent closed its standard output', status: 'error' });

    await waitFor(() => expect(useAppStore.getState().activeAiStream).toBeNull());
    expect(spy.rpcCalls.filter((call) => call.method === 'agents.recordTurn')).toEqual([]);
    expect(useAppStore.getState().agentThreads).toEqual([]);
  });

  it('shows no turn in the notebook opened while its message was on the way', async () => {
    const { send, lists, holding } = await prepareTurn();
    holding.lists = true;
    const sent = send();
    await waitFor(() => expect(lists).toHaveLength(1));
    useAppStore.setState({ vaultPath: '/notatniki/inny', agentThreads: [], activeThreadId: null });
    lists[0]!();
    await sent;

    const { activeAiStream, agentThreads, activeThreadId } = useAppStore.getState();
    expect({ activeAiStream, agentThreads, activeThreadId }).toEqual({
      activeAiStream: null,
      agentThreads: [],
      activeThreadId: null,
    });
  });
});
