// Scratch: the desktop app's own agents (ACP): what stands in the composer while the agent starts.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import {
  BrulionClient,
  createMockTransport,
  type AgentThread,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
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

function nativeStub(cmd: string): unknown {
  switch (cmd) {
    case 'ai_get_config':
      return { provider: 'none', baseUrl: '', model: '', hasApiKey: false, systemPrompt: '', effectiveModel: '' };
    case 'schedule_list':
      return { rules: [], dueCount: 0 };
    case 'webhook_list':
      return { listenerEnabled: false, listenerRunning: false, listenPort: 39481, baseUrl: 'http://127.0.0.1:39481', hooks: [] };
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

/** The desktop shell with these threads; `emit` is what the shell tells its window. */
async function bootstrap(list: AgentThread[], active: string | null) {
  const base = createMockTransport({ language: 'en', platform: 'linux' });
  const listeners = new Set<(event: ShellEvent) => void>();
  const transport: RpcTransport = {
    kind: 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'agents.list') {
        const res = (await base.call(method, params)) as RpcResult<'agents.list'>;
        return {
          ...res,
          threads: list.map((th) => ({ ...th, messages: [...th.messages] })),
          devices: [],
        } as unknown as RpcResult<M>;
      }
      if (method === 'agents.delete') {
        const id = (params as { threadId: string }).threadId;
        const at = list.findIndex((th) => th.id === id);
        if (at >= 0) list.splice(at, 1);
        return { deleted: at >= 0, threadId: id } as unknown as RpcResult<M>;
      }
      return base.call(method, params);
    },
    subscribe(listener) {
      listeners.add(listener as (event: ShellEvent) => void);
      const off = base.subscribe(listener);
      return () => {
        listeners.delete(listener as (event: ShellEvent) => void);
        off();
      };
    },
  };
  await state().bootstrap(new BrulionClient(transport));
  useAppStore.setState({ language: 'en', activeThreadId: active });
  const emit = (event: unknown) =>
    act(async () => {
      for (const listener of listeners) listener(event as ShellEvent);
      await new Promise((r) => setTimeout(r, 0));
    });
  return { emit };
}

const statusOf = (threadId: string) => ({
  type: 'agent.status',
  threadId,
  state: 'idle',
  waitingCount: 0,
  runningCount: 1,
});

const routed = (threadId: string) => ({
  routed: true,
  sessionId: 's-1',
  threadId,
  agentId: 'claude',
  agentName: 'Claude Code',
  queued: false,
  needsAcpSetup: false,
});

const field = () => screen.getByTestId<HTMLTextAreaElement>('chat-composer-input');
const type = (value: string) => fireEvent.change(field(), { target: { value } });
const beat = () => act(() => new Promise((r) => setTimeout(r, 0)));

beforeEach(async () => {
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

describe('C1/C3: the first message of a notebook, over the desktop agents', () => {
  it('C1: what is typed on while the thread is being made stays one text', async () => {
    const list: AgentThread[] = [];
    const sending = deferred<unknown>();
    installTauri((cmd) => (cmd === 'acp_thread_send' ? sending.promise : nativeStub(cmd)));
    const { emit } = await bootstrap(list, null);
    render(<AgentsView />);
    await beat();
    type(FIRST);
    fireEvent.click(screen.getByTestId('chat-send'));
    await beat();
    expect(field()).toHaveValue('');
    type('Druga wiadomość: podlej ');
    // The shell records the thread and tells its window, and then hands the message to the agent.
    list.unshift(makeThread({ id: 'acp-1', title: FIRST, acpAgentId: 'claude' }));
    await emit(statusOf('acp-1'));
    await waitFor(() => expect(state().agentThreads).toHaveLength(1));
    const seenMeanwhile = field().value;
    type(`${field().value}ogród`);
    list[0] = {
      ...list[0]!,
      state: 'working',
      messages: [{ id: 'm-1', role: 'user', text: FIRST, timestamp: '10:00' }],
    };
    await act(async () => sending.resolve(routed('acp-1')));
    await waitFor(() => expect(state().activeThreadId).toBe('acp-1'));
    await beat();
    console.log('C1', JSON.stringify({ seenMeanwhile, atTheEnd: field().value }));
    expect(field().value).toBe('Druga wiadomość: podlej ogród');
  });

  it('C1b: Enter in that moment sends what was written, not a piece of it', async () => {
    const list: AgentThread[] = [];
    const sending = deferred<unknown>();
    const calls = installTauri((cmd) =>
      cmd === 'acp_thread_send' ? sending.promise : nativeStub(cmd),
    );
    const { emit } = await bootstrap(list, null);
    render(<AgentsView />);
    await beat();
    type(FIRST);
    fireEvent.click(screen.getByTestId('chat-send'));
    await beat();
    type('Nie ruszaj notatek z ogro');
    list.unshift(makeThread({ id: 'acp-1', title: FIRST, acpAgentId: 'claude' }));
    await emit(statusOf('acp-1'));
    await waitFor(() => expect(state().agentThreads).toHaveLength(1));
    type(`${field().value}du`);
    fireEvent.click(screen.getByTestId('chat-send'));
    await beat();
    const sent = calls.filter(({ cmd }) => cmd === 'acp_thread_send').map(({ args }) => args.prompt);
    console.log('C1b', JSON.stringify({ sent, field: field().value }));
    await act(async () => sending.resolve(routed('acp-1')));
    await beat();
    await beat();
    const sentAfter = calls
      .filter(({ cmd }) => cmd === 'acp_thread_send')
      .map(({ args }) => args.prompt);
    console.log('C1b after', JSON.stringify({ sentAfter, field: field().value }));
    expect(sentAfter).not.toContain('du');
  });

  it('C1c: the caret stays where the next letter goes', async () => {
    const list: AgentThread[] = [];
    const sending = deferred<unknown>();
    installTauri((cmd) => (cmd === 'acp_thread_send' ? sending.promise : nativeStub(cmd)));
    const { emit } = await bootstrap(list, null);
    render(<AgentsView />);
    await beat();
    type(FIRST);
    fireEvent.click(screen.getByTestId('chat-send'));
    await beat();
    type('Druga wiadomość: podlej ogród');
    field().focus();
    field().setSelectionRange(5, 5); // Correcting its first word.
    const values: string[] = [];
    const watch = new MutationObserver(() => values.push(field().value));
    watch.observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true });
    list.unshift(
      makeThread({
        id: 'acp-1',
        title: FIRST,
        acpAgentId: 'claude',
        messages: [{ id: 'm-1', role: 'user', text: FIRST, timestamp: '10:00' }],
      }),
    );
    await emit(statusOf('acp-1'));
    await waitFor(() => expect(state().agentThreads).toHaveLength(1));
    await act(async () => sending.resolve(routed('acp-1')));
    await waitFor(() => expect(state().activeThreadId).toBe('acp-1'));
    await beat();
    watch.disconnect();
    console.log(
      'C1c',
      JSON.stringify({ caret: field().selectionStart, of: field().value.length, blank: values.includes('') }),
    );
    expect(field().value).toBe('Druga wiadomość: podlej ogród');
    expect(field().selectionStart).toBe(5);
  });

  it('C3: a refused first message is back in the composer that is shown', async () => {
    const list: AgentThread[] = [];
    const sending = deferred<unknown>();
    installTauri((cmd) => (cmd === 'acp_thread_send' ? sending.promise : nativeStub(cmd)));
    const { emit } = await bootstrap(list, null);
    render(<AgentsView />);
    await beat();
    type(FIRST);
    fireEvent.click(screen.getByTestId('chat-send'));
    await beat();
    list.unshift(makeThread({ id: 'acp-1', title: FIRST, acpAgentId: 'claude' }));
    await emit(statusOf('acp-1'));
    await waitFor(() => expect(state().agentThreads).toHaveLength(1));
    await act(async () => sending.reject('Timed out waiting for ACP session prompt'));
    await beat();
    await beat();
    console.log('C3', JSON.stringify({ field: field().value, toasts: state().toasts.map((x) => x.message) }));
    expect(field().value).toBe(FIRST);
  });
});

describe('J: an agent has the message of one thread while the next is written to another', () => {
  async function twoThreads() {
    const garden = makeThread({
      id: 'thread-ogrod',
      title: 'Ogród',
      messages: [{ id: 'g', role: 'user', text: 'Cześć', timestamp: '10:00' }],
    });
    const house = makeThread({
      id: 'thread-dom',
      title: 'Dom',
      messages: [{ id: 'd', role: 'user', text: 'Hej', timestamp: '10:00' }],
    });
    const list = [garden, house];
    const sending = [deferred<unknown>(), deferred<unknown>()];
    let n = 0;
    const calls = installTauri((cmd) =>
      cmd === 'acp_thread_send' ? sending[n++]!.promise : nativeStub(cmd),
    );
    await bootstrap(list, garden.id);
    render(<AgentsView />);
    await beat();
    type(FIRST);
    fireEvent.click(screen.getByTestId('chat-send'));
    await beat();
    act(() => state().selectAgentThread(house.id));
    type('Nie ruszaj notatek z ogro');
    await act(async () => sending[0]!.resolve(routed(garden.id)));
    await beat();
    await beat();
    return { calls, garden, house };
  }

  it('J1: the view stays with the thread being written to', async () => {
    const { house } = await twoThreads();
    const seen = field().value;
    type(`${field().value}du`);
    console.log('J1', JSON.stringify({ seen, active: state().activeThreadId, field: field().value }));
    expect(state().activeThreadId).toBe(house.id);
    expect(field().value).toBe('Nie ruszaj notatek z ogrodu');
  });

  it('J2: what is sent then goes whole to the thread it was written to', async () => {
    const { calls } = await twoThreads();
    type(`${field().value}du`);
    // (The first agent is done.)
    act(() => useAppStore.setState({ activeAiStream: null }));
    await beat();
    fireEvent.click(screen.getByTestId('chat-send'));
    await beat();
    const sent = calls
      .filter(({ cmd }) => cmd === 'acp_thread_send')
      .map(({ args }) => [args.threadId, args.prompt]);
    console.log('J2', JSON.stringify(sent));
    expect(sent[1]).toEqual(['thread-dom', 'Nie ruszaj notatek z ogrodu']);
  });
});
