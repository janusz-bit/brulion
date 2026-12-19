import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  ACP_EVENT,
  BrulionClient,
  createMockTransport,
  type AgentDrawingPreview,
  type AgentProposedChange,
  type AgentThread,
  type RpcParams,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from './appStore';

const AI_STREAM_EVENT = 'brulion://ai-stream';
const THREAD_ID = 'thread-partial-1';

type StreamEvent = Record<string, unknown>;
interface StreamCall {
  streamId: string;
  emit: (event: StreamEvent) => void;
}

const PROPOSAL: AgentProposedChange = {
  id: 'change-1',
  pageId: 'Notatki/Źródła.md',
  title: 'Źródła',
  action: 'edit',
  summary: 'Dopisane źródła',
  addedLines: 1,
  removedLines: 1,
  before: 'stare',
  after: 'nowe ąćęłńóśźż',
  status: 'pending',
};

const DRAWING: AgentDrawingPreview = {
  id: 'drawing-1',
  title: 'Szkic łąki',
  svg: '<svg xmlns="http://www.w3.org/2000/svg"><rect width="4" height="4"/></svg>',
};

/** A Tauri runtime whose `ai_send_message_stream` is played by the test. */
function installTauri(handler: (cmd: string, args: Record<string, unknown>) => unknown) {
  let nextId = 1;
  const callbacks = new Map<number, (payload: unknown) => void>();
  const listeners = new Map<number, { event: string; callbackId: number }>();
  window.__TAURI_INTERNALS__ = {
    invoke: vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'plugin:event|listen') {
        const eventId = nextId++;
        listeners.set(eventId, { event: String(args.event), callbackId: Number(args.handler) });
        return eventId;
      }
      if (cmd === 'plugin:event|unlisten') {
        listeners.delete(Number(args.eventId));
        return undefined;
      }
      return handler(cmd, args);
    }),
    convertFileSrc: (p: string) => p,
    transformCallback: (cb?: (payload: unknown) => void) => {
      const id = nextId++;
      if (cb) callbacks.set(id, cb);
      return id;
    },
    unregisterCallback: (id: number) => {
      callbacks.delete(id);
    },
  } as unknown as typeof window.__TAURI_INTERNALS__;
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: (_event: string, eventId: number) => {
      listeners.delete(eventId);
    },
  } as unknown as typeof window.__TAURI_EVENT_PLUGIN_INTERNALS__;
  return {
    emit(event: string, payload: unknown) {
      for (const [id, entry] of listeners) {
        if (entry.event === event) callbacks.get(entry.callbackId)?.({ event, id, payload });
      }
    },
  };
}

function streamResult(overrides: Record<string, unknown>) {
  return {
    ok: false,
    text: '',
    thinking: '',
    model: 'claude-sonnet-4-5',
    inputTokens: 0,
    outputTokens: 0,
    workLog: '',
    proposedChanges: [],
    drawings: [],
    ...overrides,
  };
}

/** Boots the app with an AI provider; each send is answered by the next of `turns`. */
async function setup(
  ...turns: Array<(call: StreamCall) => unknown>
) {
  return setupWithOptions(turns);
}

async function setupWithOptions(
  turns: Array<(call: StreamCall) => unknown>,
  options: { failRecordTurn?: boolean } = {},
) {
  const tauri = installTauri(async (cmd, raw) => {
    if (cmd === 'ai_get_config') {
      return {
        provider: 'anthropic',
        baseUrl: '',
        model: 'claude-sonnet-4-5',
        hasApiKey: true,
        systemPrompt: '',
        effectiveModel: 'claude-sonnet-4-5',
      };
    }
    if (cmd === 'ai_send_message_stream') {
      const { streamId } = (raw as { args: { streamId: string } }).args;
      return turns.shift()!({
        streamId,
        emit: (event) => tauri.emit(AI_STREAM_EVENT, { streamId, ...event }),
      });
    }
    return {};
  });
  const recorded: Array<RpcParams<'agents.recordTurn'>> = [];
  const base = createMockTransport();
  const transport: RpcTransport = {
    ...base,
    call: ((method: string, params: unknown) => {
      if (method === 'agents.recordTurn') {
        recorded.push(params as RpcParams<'agents.recordTurn'>);
        if (options.failRecordTurn) {
          return Promise.reject(new Error('Vault is read-only'));
        }
      }
      return (base.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
    }) as RpcTransport['call'],
  };
  const client = new BrulionClient(transport);
  await useAppStore.getState().bootstrap(client);
  useAppStore.setState({ language: 'pl' });
  return { recorded, tauri, client };
}

function send(message = 'Pytanie') {
  return useAppStore.getState().sendAgentMessage({ threadId: THREAD_ID, message });
}

function thread(): AgentThread {
  const found = useAppStore.getState().agentThreads.find((th) => th.id === THREAD_ID);
  if (!found) throw new Error('the thread is gone');
  return found;
}

function lastReply() {
  const last = thread().messages.at(-1)!;
  expect(last.role).toBe('assistant');
  return last;
}

describe('a failed AI stream keeps what had already been written', () => {
  beforeEach(() => {
    window.localStorage.clear();
    vi.spyOn(console, 'error').mockImplementation(() => {});
  });

  afterEach(() => {
    useAppStore.getState().dispose();
    delete window.__TAURI_INTERNALS__;
    delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
      .__TAURI_EVENT_PLUGIN_INTERNALS__;
    vi.restoreAllMocks();
  });

  it('shows the partial text of the result together with the error', async () => {
    await setup(() => streamResult({ text: 'Zażółć gęślą', error: 'Connection lost' }));
    await send();

    expect(lastReply().text).toBe('Zażółć gęślą\n\nBłąd dostawcy AI: Connection lost');
    expect(thread().state).toBe('failed');
    expect(useAppStore.getState().activeAiStream).toBeNull();
    expect(
      useAppStore.getState().toasts.some((t) => t.message.includes('Connection lost')),
    ).toBe(true);
  });

  it('falls back to the streamed text and thinking when the result carries none', async () => {
    await setup(({ emit }) => {
      emit({ kind: 'thinking', thinking: 'Analizuję źródła ' });
      emit({ kind: 'thinking', thinking: 'ąćęłńóśźż' });
      emit({ kind: 'delta', text: 'Zażółć ' });
      emit({ kind: 'delta', text: 'gęślą jaźń' });
      emit({ kind: 'error', error: 'idle timeout' });
      return streamResult({ error: 'idle timeout' });
    });
    await send();

    expect(lastReply().thinking).toBe('Analizuję źródła ąćęłńóśźż');
    expect(lastReply().text).toBe('Zażółć gęślą jaźń\n\nBłąd dostawcy AI: idle timeout');
    expect(thread().state).toBe('failed');
  });

  it('keeps thinking alone, with only the error as the text', async () => {
    await setup(() =>
      streamResult({ thinking: 'Analizuję źródła ąćęłńóśźż', error: 'Connection lost' }),
    );
    await send();

    expect(lastReply().thinking).toBe('Analizuję źródła ąćęłńóśźż');
    expect(lastReply().text).toBe('Błąd dostawcy AI: Connection lost');
  });

  it('shows and persists the plain error when nothing had been written', async () => {
    const { recorded } = await setup(() =>
      streamResult({ text: '', error: 'Auth failed' }),
    );
    await send();

    const reply = lastReply();
    expect(reply.text).toBe('Błąd dostawcy AI: Auth failed');
    expect(reply).not.toHaveProperty('thinking');
    expect(reply).not.toHaveProperty('proposedChanges');
    expect(reply).not.toHaveProperty('drawings');
    expect(thread().state).toBe('failed');
    expect(recorded).toHaveLength(1);
    expect(recorded[0]).toMatchObject({
      threadId: THREAD_ID,
      userMessage: 'Pytanie',
      assistantMessage: 'Błąd dostawcy AI: Auth failed',
    });
  });

  it('persists an empty failure so the next successful answer keeps both turns in order', async () => {
    const { recorded } = await setup(
      () => streamResult({ text: '', error: 'Auth failed' }),
      () => streamResult({ ok: true, text: 'Odpowiedź OK' }),
    );

    await send('Pierwsze pytanie żółć');
    expect(recorded).toHaveLength(1);
    expect(recorded[0]).toMatchObject({
      threadId: THREAD_ID,
      userMessage: 'Pierwsze pytanie żółć',
      assistantMessage: 'Błąd dostawcy AI: Auth failed',
    });
    expect(thread().state).toBe('failed');
    expect(
      useAppStore.getState().toasts.some((t) => t.message.includes('Auth failed')),
    ).toBe(true);

    await send('Drugie pytanie ąę');
    expect(thread().messages.map((m) => ({ role: m.role, text: m.text }))).toEqual([
      { role: 'user', text: 'Pierwsze pytanie żółć' },
      { role: 'assistant', text: 'Błąd dostawcy AI: Auth failed' },
      { role: 'user', text: 'Drugie pytanie ąę' },
      { role: 'assistant', text: 'Odpowiedź OK' },
    ]);
    expect(thread().state).toBe('idle');
  });

  it('keeps a brand-new thread whose first turn failed with no content across agents.list reload', async () => {
    const { client, recorded } = await setup(() =>
      streamResult({ text: '', error: 'Auth failed' }),
    );

    await useAppStore.getState().sendAgentMessage({ message: 'Pierwsze pytanie żółć' });
    const createdThreadId = useAppStore.getState().activeThreadId;
    expect(createdThreadId).toBeTruthy();
    expect(recorded).toHaveLength(1);
    expect(
      useAppStore.getState().agentThreads.find((th) => th.id === createdThreadId)?.state,
    ).toBe('failed');

    const reloaded = await client.call('agents.list', {});
    const persisted = reloaded.threads.find((th) => th.id === createdThreadId);
    expect(persisted).toBeDefined();
    expect(persisted?.messages.map((m) => ({ role: m.role, text: m.text }))).toEqual([
      { role: 'user', text: 'Pierwsze pytanie żółć' },
      { role: 'assistant', text: 'Błąd dostawcy AI: Auth failed' },
    ]);
  });

  it('falls back to in-memory error state on empty failure when the vault is not writable', async () => {
    const { recorded } = await setupWithOptions(
      [() => streamResult({ text: '', error: 'Auth failed' })],
      { failRecordTurn: true },
    );

    await send('Pierwsze pytanie żółć');
    expect(recorded).toHaveLength(1);
    expect(thread().messages.map((m) => ({ role: m.role, text: m.text }))).toEqual([
      { role: 'user', text: 'Pierwsze pytanie żółć' },
      { role: 'assistant', text: 'Błąd dostawcy AI: Auth failed' },
    ]);
    expect(thread().state).toBe('failed');
    expect(
      useAppStore.getState().toasts.some((t) => t.message.includes('Auth failed')),
    ).toBe(true);
  });

  it('treats a blank partial text as nothing written', async () => {
    await setup(() => streamResult({ text: ' \n', thinking: '\n', error: 'Auth failed' }));
    await send();

    expect(lastReply().text).toBe('Błąd dostawcy AI: Auth failed');
    expect(lastReply()).not.toHaveProperty('thinking');
  });

  it.each([
    ['the result', true],
    ['the streamed events', false],
  ])('keeps proposed changes and drawings from %s', async (_source, inResult) => {
    await setup(({ emit }) => {
      emit({ kind: 'proposal', proposal: PROPOSAL });
      emit({ kind: 'drawing', drawing: DRAWING });
      return streamResult({
        error: 'Connection lost',
        ...(inResult ? { proposedChanges: [PROPOSAL], drawings: [DRAWING] } : {}),
      });
    });
    await send();

    const reply = lastReply();
    expect(reply.text).toBe('Błąd dostawcy AI: Connection lost');
    expect(reply.proposedChanges).toEqual([expect.objectContaining(PROPOSAL)]);
    expect(reply.drawings).toEqual([DRAWING]);
    expect(reply.changedFiles).toEqual([PROPOSAL.pageId]);
  });

  it('keeps the streamed text when the stream call itself throws', async () => {
    await setup(({ emit }) => {
      emit({ kind: 'thinking', thinking: 'Myślę ąćę' });
      emit({ kind: 'delta', text: 'Początek odpowiedzi łóżko' });
      throw new Error('IPC closed');
    });
    await send();

    expect(lastReply().thinking).toBe('Myślę ąćę');
    expect(lastReply().text).toBe(
      'Początek odpowiedzi łóżko\n\nBłąd dostawcy AI: IPC closed',
    );
    expect(thread().state).toBe('failed');
  });

  it('records the partial turn, so the next answer does not wipe it', async () => {
    const { recorded } = await setup(
      () => streamResult({ text: 'Zażółć gęślą', error: 'Connection lost' }),
      () => streamResult({ ok: true, text: 'Pełna odpowiedź' }),
    );
    await send('Pierwsze pytanie');
    expect(recorded).toHaveLength(1);
    expect(recorded[0]).toMatchObject({
      threadId: THREAD_ID,
      userMessage: 'Pierwsze pytanie',
      assistantMessage: 'Zażółć gęślą\n\nBłąd dostawcy AI: Connection lost',
    });

    await send('Drugie pytanie');
    expect(thread().messages.map((m) => m.text)).toEqual([
      'Pierwsze pytanie',
      'Zażółć gęślą\n\nBłąd dostawcy AI: Connection lost',
      'Drugie pytanie',
      'Pełna odpowiedź',
    ]);
    expect(thread().state).toBe('idle');
  });

  it('adds no error to a reply the user stopped', async () => {
    await setup(({ emit }) => {
      emit({ kind: 'delta', text: 'Zażółć gęślą' });
      void useAppStore.getState().cancelActiveAiStream();
      return streamResult({ error: 'cancelled' });
    });
    await send();

    expect(lastReply().text).toBe('Zażółć gęślą');
    expect(thread().state).toBe('idle');
    expect(useAppStore.getState().toasts.some((t) => t.message.includes('cancelled'))).toBe(false);
  });

  it('never takes the partial text of another stream', async () => {
    await setup(() => {
      const active = useAppStore.getState().activeAiStream!;
      useAppStore.setState({
        activeAiStream: { ...active, streamId: 'stream-other', text: 'Cudza odpowiedź' },
      });
      return streamResult({ error: 'Auth failed' });
    });
    await send();

    expect(lastReply().text).toBe('Błąd dostawcy AI: Auth failed');
    expect(useAppStore.getState().activeAiStream?.streamId).toBe('stream-other');
  });
});

describe('a failed ACP agent turn keeps what had already been written', () => {
  afterEach(() => {
    useAppStore.getState().dispose();
    delete window.__TAURI_INTERNALS__;
    delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
      .__TAURI_EVENT_PLUGIN_INTERNALS__;
    vi.restoreAllMocks();
  });

  it('shows the streamed text and thinking together with the error', async () => {
    window.localStorage.clear();
    const session = {
      sessionId: 'acp_1',
      path: 'AI/acp--acp_1.md',
      threadId: THREAD_ID,
      agentId: 'bench',
      agentName: 'Bench Agent',
      status: 'working',
    };
    const tauri = installTauri((cmd) => {
      if (cmd === 'acp_thread_send') return { routed: true, ...session };
      if (cmd === 'acp_thread_session') return { linked: true, pendingApprovals: [], ...session };
      return {};
    });
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
    useAppStore.setState({ language: 'pl' });
    await useAppStore.getState().sendAgentMessage({
      threadId: THREAD_ID,
      message: 'Pytanie',
      project: 'pantry',
      mode: 'build',
    });
    tauri.emit(ACP_EVENT, {
      sessionId: 'acp_1',
      kind: 'delta',
      text: 'Zażółć gęślą',
      thoughts: 'Analizuję źródła',
    });
    tauri.emit(ACP_EVENT, { sessionId: 'acp_1', kind: 'error', error: 'Agent exited' });

    await vi.waitFor(() => expect(useAppStore.getState().activeAiStream).toBeNull());
    expect(lastReply().text).toBe('Zażółć gęślą\n\nBłąd dostawcy AI: Agent exited');
    expect(lastReply().thinking).toBe('Analizuję źródła');
    expect(thread().state).toBe('failed');
  });

  it('persists an empty ACP failure so reload and the next turn keep the failed question', async () => {
    window.localStorage.clear();
    const session = {
      sessionId: 'acp_empty_1',
      path: 'AI/acp--acp_empty_1.md',
      threadId: THREAD_ID,
      agentId: 'bench',
      agentName: 'Bench Agent',
      status: 'working',
    };
    const recorded: Array<RpcParams<'agents.recordTurn'>> = [];
    const base = createMockTransport();
    const transport: RpcTransport = {
      ...base,
      call: ((method: string, params: unknown) => {
        if (method === 'agents.recordTurn') {
          recorded.push(params as RpcParams<'agents.recordTurn'>);
        }
        return (base.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
      }) as RpcTransport['call'],
    };
    const client = new BrulionClient(transport);
    const tauri = installTauri((cmd) => {
      if (cmd === 'acp_thread_send') return { routed: true, ...session };
      if (cmd === 'acp_thread_session') return { linked: true, pendingApprovals: [], ...session };
      return {};
    });

    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'pl' });
    await useAppStore.getState().sendAgentMessage({
      threadId: THREAD_ID,
      message: 'Pierwsze pytanie żółć',
      project: 'pantry',
      mode: 'build',
    });
    tauri.emit(ACP_EVENT, { sessionId: 'acp_empty_1', kind: 'error', error: 'Agent exited' });

    await vi.waitFor(() => expect(useAppStore.getState().activeAiStream).toBeNull());
    expect(recorded).toHaveLength(1);
    expect(recorded[0]).toMatchObject({
      threadId: THREAD_ID,
      userMessage: 'Pierwsze pytanie żółć',
      assistantMessage: 'Błąd dostawcy AI: Agent exited',
    });
    expect(thread().state).toBe('failed');

    const reloaded = await client.call('agents.list', {});
    const persisted = reloaded.threads.find((th) => th.id === THREAD_ID);
    expect(persisted?.messages.map((m) => ({ role: m.role, text: m.text }))).toEqual([
      { role: 'user', text: 'Pierwsze pytanie żółć' },
      { role: 'assistant', text: 'Błąd dostawcy AI: Agent exited' },
    ]);

    // Simulate a follow-up ACP turn where the backend mirrors both the user message and reply.
    await useAppStore.getState().sendAgentMessage({
      threadId: THREAD_ID,
      message: 'Drugie pytanie ąę',
      project: 'pantry',
      mode: 'build',
    });
    await client.call('agents.recordTurn', {
      threadId: THREAD_ID,
      userMessage: 'Drugie pytanie ąę',
      assistantMessage: 'Odpowiedź OK',
    });
    tauri.emit(ACP_EVENT, { sessionId: 'acp_empty_1', kind: 'done', text: 'Odpowiedź OK' });

    await vi.waitFor(() => expect(useAppStore.getState().activeAiStream).toBeNull());
    expect(thread().messages.map((m) => ({ role: m.role, text: m.text }))).toEqual([
      { role: 'user', text: 'Pierwsze pytanie żółć' },
      { role: 'assistant', text: 'Błąd dostawcy AI: Agent exited' },
      { role: 'user', text: 'Drugie pytanie ąę' },
      { role: 'assistant', text: 'Odpowiedź OK' },
    ]);
  });

  it('does not duplicate the user prompt when ACP backend already mirrored it before failing', async () => {
    window.localStorage.clear();
    const session = {
      sessionId: 'acp_mirrored_1',
      path: 'AI/acp--acp_mirrored_1.md',
      threadId: THREAD_ID,
      agentId: 'bench',
      agentName: 'Bench Agent',
      status: 'working',
    };
    const recorded: Array<RpcParams<'agents.recordTurn'>> = [];
    const base = createMockTransport();
    const transport: RpcTransport = {
      ...base,
      call: ((method: string, params: unknown) => {
        if (method === 'agents.recordTurn') {
          recorded.push(params as RpcParams<'agents.recordTurn'>);
        }
        return (base.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
      }) as RpcTransport['call'],
    };
    const client = new BrulionClient(transport);
    const tauri = installTauri(async (cmd) => {
      if (cmd === 'acp_thread_send') {
        // Mirror the user prompt on the backend side as acp_thread_send does in Rust.
        await (base.call as (m: string, p: unknown) => Promise<unknown>)('agents.recordTurn', {
          threadId: THREAD_ID,
          project: 'pantry',
          mode: 'build',
          model: 'Bench Agent',
          userMessage: 'Pierwsze pytanie żółć',
        });
        return { routed: true, ...session };
      }
      if (cmd === 'acp_thread_session') return { linked: true, pendingApprovals: [], ...session };
      return {};
    });

    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'pl' });
    await useAppStore.getState().sendAgentMessage({
      threadId: THREAD_ID,
      message: 'Pierwsze pytanie żółć',
      project: 'pantry',
      mode: 'build',
    });
    tauri.emit(ACP_EVENT, { sessionId: 'acp_mirrored_1', kind: 'error', error: 'Agent exited' });

    await vi.waitFor(() => expect(useAppStore.getState().activeAiStream).toBeNull());
    expect(recorded).toHaveLength(1);
    expect(recorded[0]).not.toHaveProperty('userMessage');
    expect(recorded[0]).toMatchObject({
      threadId: THREAD_ID,
      assistantMessage: 'Błąd dostawcy AI: Agent exited',
    });
    expect(thread().messages.map((m) => ({ role: m.role, text: m.text }))).toEqual([
      { role: 'user', text: 'Pierwsze pytanie żółć' },
      { role: 'assistant', text: 'Błąd dostawcy AI: Agent exited' },
    ]);
    expect(thread().state).toBe('failed');
  });
});

describe('ACP-first thread orchestration, setup notice, queue, notesAccess, and delegation', () => {
  afterEach(() => {
    useAppStore.getState().dispose();
    delete window.__TAURI_INTERNALS__;
    delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
      .__TAURI_EVENT_PLUGIN_INTERNALS__;
    vi.restoreAllMocks();
  });

  it('passes agentId, notesAccess, envMode, baseBranch, and sessionOptions to acp_thread_send on auto-start', async () => {
    window.localStorage.clear();
    const invokeCalls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
    const tauri = installTauri((cmd, args) => {
      invokeCalls.push({ cmd, args });
      if (cmd === 'acp_thread_send') {
        return {
          routed: true,
          sessionId: 'acp_auto_1',
          threadId: 'thread-auto-1',
          agentId: 'codex',
          agentName: 'Codex ACP',
          status: 'working',
          notesAccess: true,
          envMode: 'worktree',
          worktreePath: '/tmp/wt/pantry-feat',
          branch: 'feat/notes-bridge',
          acpSessionId: 'proto_auto_1',
        };
      }
      if (cmd === 'acp_thread_session') {
        return {
          linked: true,
          sessionId: 'acp_auto_1',
          threadId: 'thread-auto-1',
          agentId: 'codex',
          agentName: 'Codex ACP',
          status: 'ready',
          notesAccess: true,
          pendingApprovals: [],
        };
      }
      return {};
    });

    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
    useAppStore.setState({ language: 'pl' });

    await useAppStore.getState().sendAgentMessage({
      message: 'Przeanalizuj notatki i kod ąćęłńóśźż',
      project: 'pantry',
      mode: 'build',
      agentId: 'codex',
      notesAccess: true,
      envMode: 'worktree',
      baseBranch: 'main',
      sessionOptions: { effort: 'high' },
    });

    const sendCall = invokeCalls.find((c) => c.cmd === 'acp_thread_send');
    expect(sendCall?.args).toEqual({
      prompt: 'Przeanalizuj notatki i kod ąćęłńóśźż',
      project: 'pantry',
      mode: 'build',
      agentId: 'codex',
      notesAccess: true,
      envMode: 'worktree',
      baseBranch: 'main',
      sessionOptions: { effort: 'high' },
    });

    const created = useAppStore.getState().agentThreads.find((th) => th.id === 'thread-auto-1');
    expect(created).toMatchObject({
      acpAgentId: 'codex',
      acpSessionId: 'proto_auto_1',
      notesAccess: true,
      envMode: 'worktree',
      worktreePath: '/tmp/wt/pantry-feat',
      branch: 'feat/notes-bridge',
    });

    tauri.emit(ACP_EVENT, {
      sessionId: 'acp_auto_1',
      kind: 'done',
      text: 'Gotowe ąćęłńóśźż',
    });
    await vi.waitFor(() => expect(useAppStore.getState().activeAiStream).toBeNull());
  });

  it('sets acpSetupNotice and never falls back to direct AI or agents.send when needsAcpSetup is true', async () => {
    window.localStorage.clear();
    const rpcMethods: string[] = [];
    const invokeCalls: string[] = [];
    installTauri((cmd) => {
      invokeCalls.push(cmd);
      if (cmd === 'acp_thread_send') {
        return {
          routed: false,
          needsAcpSetup: true,
          setupReason: 'Zainstaluj agenta ACP (np. claude lub codex).',
        };
      }
      if (cmd === 'ai_get_config') {
        return {
          provider: 'anthropic',
          baseUrl: '',
          model: 'claude-sonnet-4-5',
          hasApiKey: true,
          systemPrompt: '',
          effectiveModel: 'claude-sonnet-4-5',
        };
      }
      return {};
    });

    const base = createMockTransport();
    const transport: RpcTransport = {
      ...base,
      call: ((method: string, params: unknown) => {
        rpcMethods.push(method);
        return (base.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
      }) as RpcTransport['call'],
    };

    await useAppStore.getState().bootstrap(new BrulionClient(transport));
    useAppStore.setState({ language: 'pl' });
    rpcMethods.length = 0;

    await expect(
      useAppStore.getState().sendAgentMessage({
        threadId: THREAD_ID,
        message: 'Pytanie bez agenta ACP',
        project: 'pantry',
        mode: 'build',
      }),
    ).rejects.toThrow('Zainstaluj agenta ACP');

    expect(useAppStore.getState().acpSetupNotice).toBe('Zainstaluj agenta ACP (np. claude lub codex).');
    expect(useAppStore.getState().toasts.some((t) => t.tone === 'warning')).toBe(true);
    expect(rpcMethods).not.toContain('agents.send');
    expect(invokeCalls).not.toContain('ai_send_message_stream');
    expect(invokeCalls).not.toContain('ai_get_config');

    useAppStore.getState().clearAcpSetupNotice();
    expect(useAppStore.getState().acpSetupNotice).toBeNull();
  });

  it('keeps the live ACP stream untouched when deliveryMode queue returns queued: true', async () => {
    window.localStorage.clear();
    let callIndex = 0;
    const tauri = installTauri((cmd, args) => {
      if (cmd === 'acp_thread_send') {
        callIndex += 1;
        if (callIndex === 1) {
          return {
            routed: true,
            sessionId: 'acp_q_1',
            threadId: THREAD_ID,
            agentId: 'claude',
            agentName: 'Claude Code',
            status: 'working',
          };
        }
        expect(args.deliveryMode).toBe('queue');
        return {
          routed: true,
          sessionId: 'acp_q_1',
          threadId: THREAD_ID,
          queued: true,
          queuedPrompts: ['Kolejne pytanie żółć'],
          status: 'working',
        };
      }
      if (cmd === 'acp_thread_session') {
        return { linked: true, sessionId: 'acp_q_1', status: 'working', pendingApprovals: [] };
      }
      return {};
    });

    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
    useAppStore.setState({ language: 'pl' });

    await useAppStore.getState().sendAgentMessage({
      threadId: THREAD_ID,
      message: 'Pierwszy prompt',
      project: 'pantry',
      mode: 'build',
    });
    tauri.emit(ACP_EVENT, { sessionId: 'acp_q_1', kind: 'delta', text: 'Strumień trwa…' });
    const streamBefore = useAppStore.getState().activeAiStream;
    expect(streamBefore?.text).toBe('Strumień trwa…');

    await useAppStore.getState().sendAgentMessage({
      threadId: THREAD_ID,
      message: 'Kolejne pytanie żółć',
      deliveryMode: 'queue',
    });

    const streamAfter = useAppStore.getState().activeAiStream;
    expect(streamAfter?.streamId).toBe(streamBefore?.streamId);
    expect(streamAfter?.text).toBe('Strumień trwa…');
    expect(useAppStore.getState().toasts.some((t) => t.tone === 'neutral')).toBe(true);

    tauri.emit(ACP_EVENT, { sessionId: 'acp_q_1', kind: 'done', text: 'Koniec.' });
    await vi.waitFor(() => expect(useAppStore.getState().activeAiStream).toBeNull());
  });

  it('toggles notesAccess on a code project thread via setThreadNotesAccess', async () => {
    window.localStorage.clear();
    const calls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
    installTauri((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'acp_thread_set_notes_access') {
        return {
          ok: true,
          threadId: String(args.threadId),
          notesAccess: Boolean(args.notesAccess),
          sessionId: 'acp_restarted_1',
          restarted: true,
        };
      }
      return {};
    });

    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
    useAppStore.setState({
      agentThreads: [
        {
          id: 'code-thread-1',
          title: 'Refactor parser',
          project: 'pantry',
          model: 'Claude Code',
          mode: 'build',
          state: 'idle',
          updatedAgo: '10:00',
          updatedAtMs: 1_765_000_000_000,
          changedFilesCount: 0,
          notesAccess: false,
          messages: [],
        },
      ],
    });

    const res = await useAppStore.getState().setThreadNotesAccess('code-thread-1', true);
    expect(res).toEqual({
      ok: true,
      threadId: 'code-thread-1',
      notesAccess: true,
      sessionId: 'acp_restarted_1',
      restarted: true,
    });
    expect(calls.find((c) => c.cmd === 'acp_thread_set_notes_access')).toEqual({
      cmd: 'acp_thread_set_notes_access',
      args: { threadId: 'code-thread-1', notesAccess: true },
    });
    expect(
      useAppStore.getState().agentThreads.find((th) => th.id === 'code-thread-1')?.notesAccess,
    ).toBe(true);
  });

  it('delegates a thread to another ACP agent, switches active thread, and streams with Polish diacritics', async () => {
    window.localStorage.clear();
    const tauri = installTauri((cmd, args) => {
      if (cmd === 'acp_thread_delegate') {
        expect(args).toEqual({
          parentThreadId: 'parent-1',
          fromMessageId: 'm-42',
          targetAgentId: 'codex',
          prompt: 'Sprawdź testy ąćęłńóśźż',
          notesAccess: true,
          envMode: 'worktree',
          baseBranch: 'main',
        });
        return {
          routed: true,
          sessionId: 'acp_child_99',
          threadId: 'child-thread-99',
          agentId: 'codex',
          agentName: 'Codex ACP',
          status: 'working',
          notesAccess: true,
          envMode: 'worktree',
          worktreePath: '/tmp/wt/child-99',
          branch: 'agent/child-99',
          acpSessionId: 'proto_child_99',
        };
      }
      if (cmd === 'acp_thread_session') {
        return {
          linked: true,
          sessionId: 'acp_child_99',
          threadId: 'child-thread-99',
          status: 'ready',
          pendingApprovals: [],
        };
      }
      return {};
    });

    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
    useAppStore.setState({
      language: 'pl',
      activeThreadId: 'parent-1',
      agentThreads: [
        {
          id: 'parent-1',
          title: 'Main task',
          project: 'pantry',
          model: 'Claude Code',
          mode: 'build',
          state: 'idle',
          updatedAgo: '10:00',
          updatedAtMs: 1_765_000_000_000,
          changedFilesCount: 0,
          messages: [],
        },
      ],
    });

    const delegated = await useAppStore.getState().delegateAgentThread({
      parentThreadId: 'parent-1',
      fromMessageId: 'm-42',
      targetAgentId: 'codex',
      prompt: 'Sprawdź testy ąćęłńóśźż',
      notesAccess: true,
      envMode: 'worktree',
      baseBranch: 'main',
    });

    expect(delegated?.threadId).toBe('child-thread-99');
    expect(useAppStore.getState().activeThreadId).toBe('child-thread-99');
    expect(useAppStore.getState().activeAiStream?.acpSessionId).toBe('acp_child_99');

    tauri.emit(ACP_EVENT, {
      sessionId: 'acp_child_99',
      kind: 'delta',
      text: 'Zażółć gęślą jaźń — testy OK',
      thoughts: 'Analizuję wyniki ąćęłńóśźż',
    });
    expect(useAppStore.getState().activeAiStream?.text).toBe('Zażółć gęślą jaźń — testy OK');

    tauri.emit(ACP_EVENT, {
      sessionId: 'acp_child_99',
      kind: 'done',
      text: 'Zażółć gęślą jaźń — testy OK',
    });
    await vi.waitFor(() => expect(useAppStore.getState().activeAiStream).toBeNull());
    const child = useAppStore.getState().agentThreads.find((th) => th.id === 'child-thread-99');
    expect(child?.messages.at(-1)?.text).toBe('Zażółć gęślą jaźń — testy OK');
    expect(child?.notesAccess).toBe(true);
    expect(child?.worktreePath).toBe('/tmp/wt/child-99');
  });
});
