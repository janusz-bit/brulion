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
async function setup(...turns: Array<(call: StreamCall) => unknown>) {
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
      }
      return (base.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
    }) as RpcTransport['call'],
  };
  await useAppStore.getState().bootstrap(new BrulionClient(transport));
  useAppStore.setState({ language: 'pl' });
  return { recorded, tauri };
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

  it('shows the plain error when nothing had been written', async () => {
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
    expect(recorded).toHaveLength(0);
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
});
