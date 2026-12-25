// Scratch of the checker: what the reported examples leave open.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import {
  BrulionClient,
  createMockTransport,
  type AgentThread,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { ChatSidePane } from '@/shell/ChatSidePane';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';

const state = useAppStore.getState;
const FIRST = 'Zażółć gęślą jaźń: przejrzyj ogród';

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function makeThread(over: Partial<AgentThread> = {}): AgentThread {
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
    ...over,
  };
}

const GARDEN = () =>
  makeThread({
    id: 'thread-ogrod',
    title: 'Ogród',
    messages: [{ id: 'g', role: 'user', text: 'Cześć', timestamp: '10:00' }],
  });
const HOUSE = () =>
  makeThread({
    id: 'thread-dom',
    title: 'Dom',
    messages: [{ id: 'd', role: 'user', text: 'Hej', timestamp: '10:00' }],
  });

let provider = 'none';
/** Held: `agents.send`, the route with neither an agent nor an AI provider. */
let sendGate: Promise<unknown> | null = null;
function nativeStub(cmd: string): unknown {
  switch (cmd) {
    case 'ai_get_config':
      return { provider, baseUrl: '', model: 'm', hasApiKey: true, systemPrompt: '', effectiveModel: 'm' };
    case 'schedule_list':
      return { rules: [], dueCount: 0 };
    case 'webhook_list':
      return { listenerEnabled: false, listenerRunning: false, listenPort: 1, baseUrl: '', hooks: [] };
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

function installTauri(handler: (cmd: string, args: Record<string, unknown>) => unknown) {
  let nextId = 1;
  const calls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
  window.__TAURI_INTERNALS__ = {
    invoke: vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
      calls.push({ cmd, args });
      if (cmd === 'plugin:event|listen') return nextId++;
      if (cmd === 'plugin:event|unlisten') return undefined;
      return handler(cmd, args);
    }),
    convertFileSrc: vi.fn((p: string) => p),
    transformCallback: vi.fn(() => nextId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
  return calls;
}

async function bootstrap(list: AgentThread[], active: string | null) {
  const base = createMockTransport({ language: 'en', platform: 'linux' });
  const listeners = new Set<(event: ShellEvent) => void>();
  const transport = {
    ...base,
    kind: 'tauri',
    call: (async (method: string, params: Record<string, unknown>) => {
      const raw = base.call as (m: string, p: unknown) => Promise<unknown>;
      if (method === 'agents.list') {
        const res = (await raw(method, params)) as Record<string, unknown>;
        return { ...res, threads: list.map((th) => ({ ...th, messages: [...th.messages] })), devices: [] };
      }
      if (method === 'agents.recordTurn') {
        const at = list.findIndex((th) => th.id === params.threadId);
        const now = at >= 0 ? list[at]! : makeThread({ id: String(params.threadId), title: 'Nowy' });
        const next = {
          ...now,
          messages: [
            ...now.messages,
            ...(params.userMessage
              ? [{ id: `u${now.messages.length}`, role: 'user' as const, text: String(params.userMessage), timestamp: '10:01' }]
              : []),
            ...(params.assistantMessage
              ? [{ id: `a${now.messages.length}`, role: 'assistant' as const, text: String(params.assistantMessage), timestamp: '10:02' }]
              : []),
          ],
        };
        if (at >= 0) list[at] = next;
        else list.unshift(next);
        return { thread: next };
      }
      if (method === 'agents.send') {
        const at = list.findIndex((th) => th.id === params.threadId);
        const now = list[at]!;
        list[at] = {
          ...now,
          messages: [...now.messages, { id: 'sent', role: 'user', text: String(params.message), timestamp: '10:01' }],
        };
        await sendGate;
        return { thread: list[at] };
      }
      if (method === 'agents.delete') {
        const at = list.findIndex((th) => th.id === params.threadId);
        if (at >= 0) list.splice(at, 1);
        return { deleted: at >= 0, threadId: params.threadId };
      }
      return raw(method, params);
    }) as RpcTransport['call'],
    subscribe(listener: (event: ShellEvent) => void) {
      listeners.add(listener);
      const off = base.subscribe(listener);
      return () => {
        listeners.delete(listener);
        off();
      };
    },
  } as RpcTransport;
  await state().bootstrap(new BrulionClient(transport));
  useAppStore.setState({ language: 'en', activeThreadId: active, activeProjectFilter: null });
  const emit = (threadId: string) =>
    act(async () => {
      for (const l of listeners)
        l({ type: 'agent.status', threadId, state: 'idle', waitingCount: 0, runningCount: 0 } as unknown as ShellEvent);
      await new Promise((r) => setTimeout(r, 0));
    });
  return { emit };
}

const routed = (threadId: string, sessionId = 's-1') => ({
  routed: true,
  sessionId,
  threadId,
  agentId: 'claude',
  agentName: 'Claude Code',
  queued: false,
  needsAcpSetup: false,
});

const field = () => screen.getByTestId<HTMLTextAreaElement>('chat-composer-input');
const type = (value: string) => fireEvent.change(field(), { target: { value } });
const beat = (ms = 0) => act(() => new Promise((r) => setTimeout(r, ms)));
const press = () => fireEvent.click(screen.getByTestId('chat-send'));

beforeEach(async () => {
  provider = 'none';
  sendGate = null;
  window.localStorage.clear();
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  await loadLanguage('en');
});

afterEach(() => {
  cleanup();
  state().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('M: the view and the thread being written to', () => {
  it('M1: the built-in AI has answered the one thread while the next is written to another', async () => {
    provider = 'anthropic';
    const answer = deferred<unknown>();
    installTauri((cmd) => {
      if (cmd === 'acp_thread_send') return { routed: false };
      if (cmd === 'ai_send_message_stream') return answer.promise;
      return nativeStub(cmd);
    });
    const list = [GARDEN(), HOUSE()];
    await bootstrap(list, 'thread-ogrod');
    render(<AgentsView />);
    await beat();
    type(FIRST);
    press();
    await beat(20);
    act(() => state().selectAgentThread('thread-dom'));
    type('Nie ruszaj notatek z ogro');
    await act(async () =>
      answer.resolve({ ok: true, streamId: 'x', text: 'Gotowe', thinking: '', model: 'm', inputTokens: 1, outputTokens: 1, workLog: '', proposedChanges: [], drawings: [] }),
    );
    await beat(20);
    const seen = field().value;
    type(`${field().value}du`);
    console.log('M1', JSON.stringify({ seen, active: state().activeThreadId, field: field().value }));
    expect(state().activeThreadId).toBe('thread-dom');
    expect(field().value).toBe('Nie ruszaj notatek z ogrodu');
  });

  it('M2: the second of two queued messages is taken while another thread is written to', async () => {
    const list = [GARDEN(), HOUSE()];
    const sending = [deferred<unknown>(), deferred<unknown>()];
    let n = 0;
    installTauri((cmd) => (cmd === 'acp_thread_send' ? sending[n++]!.promise : nativeStub(cmd)));
    await bootstrap(list, 'thread-ogrod');
    render(<AgentsView />);
    await beat();
    type(FIRST);
    press();
    await beat();
    type('Drugie do ogrodu');
    press();
    await beat();
    act(() => state().selectAgentThread('thread-dom'));
    type('Nie ruszaj notatek z ogro');
    await act(async () => sending[0]!.resolve(routed('thread-ogrod')));
    await beat(20);
    const afterFirst = { active: state().activeThreadId, field: field().value };
    if (state().activeThreadId !== 'thread-dom') act(() => state().selectAgentThread('thread-dom'));
    await waitFor(() => expect(n).toBe(2));
    await act(async () => sending[1]!.resolve(routed('thread-ogrod', 's-2')));
    await beat(20);
    console.log('M2', JSON.stringify({ afterFirst, afterSecond: { active: state().activeThreadId, field: field().value } }));
    expect(state().activeThreadId).toBe('thread-dom');
  });

  it('M3: the chat pane goes on in the thread it has started', async () => {
    provider = 'anthropic';
    const list = [GARDEN(), HOUSE()];
    const sending = deferred<unknown>();
    const calls = installTauri((cmd) => (cmd === 'acp_thread_send' ? sending.promise : nativeStub(cmd)));
    await bootstrap(list, null);
    useAppStore.setState({ chatSidePaneOpen: true } as never);
    render(<ChatSidePane />);
    await beat(20);
    const pane = () => screen.getByTestId('chat-pane').querySelector('textarea')!;
    fireEvent.change(pane(), { target: { value: 'Streść tę stronę' } });
    fireEvent.submit(pane().closest('form')!);
    await beat();
    // Another thread is opened while the agent of the pane starts.
    act(() => state().selectAgentThread('thread-dom'));
    list.unshift(makeThread({ id: 'thread-pane', title: 'Streść tę stronę', messages: [{ id: 'p', role: 'user', text: 'Streść tę stronę', timestamp: '10:00' }] }));
    await act(async () => sending.resolve(routed('thread-pane')));
    await beat(20);
    act(() => useAppStore.setState({ activeAiStream: null }));
    fireEvent.change(pane(), { target: { value: 'A teraz krócej' } });
    fireEvent.submit(pane().closest('form')!);
    await beat(20);
    const sent = calls.filter(({ cmd }) => cmd === 'acp_thread_send').map(({ args }) => [args.threadId ?? null, args.prompt]);
    console.log('M3', JSON.stringify({ sent, active: state().activeThreadId }));
    expect(sent[1]).toEqual(['thread-pane', 'A teraz krócej']);
  });

  it('M9: the same over agents.send, with neither an agent nor an AI provider', async () => {
    const gate = deferred<unknown>();
    sendGate = gate.promise;
    installTauri((cmd) => (cmd === 'acp_thread_send' ? { routed: false } : nativeStub(cmd)));
    await bootstrap([GARDEN(), HOUSE()], 'thread-ogrod');
    render(<AgentsView />);
    await beat();
    type(FIRST);
    press();
    await beat(20);
    act(() => state().selectAgentThread('thread-dom'));
    type('Nie ruszaj notatek z ogro');
    await act(async () => gate.resolve(null));
    await beat(20);
    sendGate = null;
    console.log('M9', JSON.stringify({ active: state().activeThreadId, seen: field().value }));
    expect(state().activeThreadId).toBe('thread-dom');
  });

  it('M6: the caret is in the field of the other thread after the jump', async () => {
    const sending = deferred<unknown>();
    installTauri((cmd) => (cmd === 'acp_thread_send' ? sending.promise : nativeStub(cmd)));
    await bootstrap([GARDEN(), HOUSE()], 'thread-ogrod');
    render(<AgentsView />);
    await beat();
    type(FIRST);
    press();
    await beat();
    act(() => state().selectAgentThread('thread-dom'));
    const before = field();
    before.focus();
    type('Nie ruszaj notatek z ogro');
    await act(async () => sending.resolve(routed('thread-ogrod')));
    await beat(20);
    console.log('M6', JSON.stringify({ active: state().activeThreadId, sameElement: field() === before, focused: document.activeElement === field(), disabled: field().disabled }));
    expect(state().activeThreadId).toBe('thread-dom');
  });
});

describe('N: the first message', () => {
  async function startIsRefused() {
    const list: AgentThread[] = [];
    const sending = [deferred<unknown>(), deferred<unknown>()];
    let n = 0;
    const calls = installTauri((cmd) => (cmd === 'acp_thread_send' ? sending[n++]!.promise : nativeStub(cmd)));
    const { emit } = await bootstrap(list, null);
    render(<AgentsView />);
    await beat();
    type(FIRST);
    press();
    await beat();
    list.unshift(makeThread({ id: 'acp-1', title: FIRST, acpAgentId: 'claude' }));
    await emit('acp-1');
    await waitFor(() => expect(state().agentThreads).toHaveLength(1));
    await act(async () => sending[0]!.reject('Timed out waiting for ACP session prompt'));
    await beat(20);
    return { calls, emit, list, sending };
  }

  it('M4: a refused first message is still there after the next letter, and after the next event', async () => {
    const { emit } = await startIsRefused();
    const seen = field().value;
    type(`${field().value}!`);
    await beat(20);
    const afterLetter = field().value;
    await emit('acp-1');
    await beat(20);
    console.log('M4', JSON.stringify({ seen, afterLetter, afterEvent: field().value }));
    expect(seen).toBe(FIRST);
    expect(afterLetter).toBe(`${FIRST}!`);
    expect(field().value).toBe(`${FIRST}!`);
  });

  it('M4b: a refused first message is sent again with one press, once', async () => {
    const { calls } = await startIsRefused();
    await beat(20);
    press();
    await beat(20);
    const sent = calls.filter(({ cmd }) => cmd === 'acp_thread_send').map(({ args }) => [args.threadId ?? null, args.prompt]);
    console.log('M4b', JSON.stringify({ sent, field: field().value }));
    expect(sent.map(([, prompt]) => prompt)).toEqual([FIRST, FIRST]);
  });

  it('M8: the same under a project filter, in a notebook with other threads', async () => {
    const list: AgentThread[] = [GARDEN()];
    const sending = deferred<unknown>();
    installTauri((cmd) => (cmd === 'acp_thread_send' ? sending.promise : nativeStub(cmd)));
    const { emit } = await bootstrap(list, 'thread-ogrod');
    render(<AgentsView />);
    await beat();
    await act(async () => void (await state().navigate({ destination: 'agents', project: 'Alfa' })));
    await beat();
    const filter = state().activeProjectFilter;
    type(FIRST);
    press();
    await beat();
    type('Druga wiadomość: podlej ');
    list.unshift(makeThread({ id: 'acp-1', title: FIRST, project: 'Alfa', acpAgentId: 'claude' }));
    await emit('acp-1');
    await waitFor(() => expect(state().agentThreads).toHaveLength(2));
    const seenMeanwhile = field().value;
    type(`${field().value}ogród`);
    list[0] = { ...list[0]!, messages: [{ id: 'm-1', role: 'user', text: FIRST, timestamp: '10:00' }] };
    await act(async () => sending.resolve(routed('acp-1')));
    await waitFor(() => expect(state().activeThreadId).toBe('acp-1'));
    await beat(20);
    console.log('M8', JSON.stringify({ filter, seenMeanwhile, atTheEnd: field().value }));
    expect(field().value).toBe('Druga wiadomość: podlej ogród');
  });
});

describe('P: the thread shown though it was not chosen', () => {
  it('M5: a project opened from Code, its own thread chosen', async () => {
    installTauri(nativeStub);
    const list = [makeThread({ id: 'alfa-1', title: 'Alfa pierwszy', project: 'Alfa' }), GARDEN()];
    const { emit } = await bootstrap(list, 'thread-ogrod');
    render(<AgentsView />);
    await beat();
    await act(async () => void (await state().navigate({ destination: 'agents', project: 'Alfa' })));
    await beat();
    const active = state().activeThreadId;
    type('Nie ruszaj notatek z ogro');
    list.unshift(makeThread({ id: 'alfa-2', title: 'Z harmonogramu', project: 'Alfa' }));
    await emit('alfa-2');
    await beat(20);
    console.log('M5', JSON.stringify({ active, filter: state().activeProjectFilter, seen: field().value }));
    expect(field().value).toBe('Nie ruszaj notatek z ogro');
  });

  it('M5b: after the chosen thread of a filtered project was deleted', async () => {
    installTauri(nativeStub);
    const list = [
      GARDEN(),
      makeThread({ id: 'alfa-1', title: 'Alfa pierwszy', project: 'Alfa' }),
      makeThread({ id: 'alfa-2', title: 'Alfa drugi', project: 'Alfa' }),
    ];
    const { emit } = await bootstrap(list, 'thread-ogrod');
    render(<AgentsView />);
    await beat();
    await act(async () => void (await state().navigate({ destination: 'agents', project: 'Alfa' })));
    await beat();
    await act(async () => void (await state().deleteAgentThread(state().activeThreadId!)));
    await beat();
    const active = state().activeThreadId;
    type('Nie ruszaj notatek z ogro');
    list.unshift(makeThread({ id: 'alfa-3', title: 'Z harmonogramu', project: 'Alfa' }));
    await emit('alfa-3');
    await beat(20);
    console.log('M5b', JSON.stringify({ active, filter: state().activeProjectFilter, seen: field().value }));
    expect(field().value).toBe('Nie ruszaj notatek z ogro');
  });
});
