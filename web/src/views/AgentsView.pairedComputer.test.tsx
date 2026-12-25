// A thread here whose agent runs on a paired computer: its message is on its way for a while
// (`acp_message_delivery`), and what cannot be sent is in its field again with the reason, once,
// and in its thread no more.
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
} from '@/rpc';
import { ChatSidePane } from '@/shell/ChatSidePane';
import { draftSavesOnTheirWay, sendsOnTheirWay } from '@/shell/draftFlush';
import {
  clearAllSessionDrafts,
  getPromptDraft,
  giveBackPrompt,
  unsavedDrafts,
  updatePromptDraft,
} from '@/shell/sessionDrafts';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';

const REASON = 'Nie udało się połączyć z „Laptop”. Wiadomość nie została wysłana.';

interface Delivery {
  givenBack: boolean;
  reason?: string;
  order: number;
}

/** The shell: every message gets a delivery the test decides on; it keeps no thread's message. */
function installShell(threads: AgentThread[]) {
  const sent: Record<string, unknown>[] = [];
  const recorded: unknown[] = [];
  const deliveries: ((delivery: Delivery) => void)[] = [];
  const shell = { sent, recorded, deliveries, threads, status: 'working', queued: false, isKept: false };
  let nextId = 1;
  const answer = (cmd: string, args: Record<string, unknown>): unknown => {
    switch (cmd) {
      case 'plugin:event|listen':
        return nextId++;
      case 'acp_thread_send':
        sent.push(args);
        return {
          routed: true,
          sessionId: 'acp_1',
          threadId: threads[0]?.id,
          agentId: 'probny',
          agentName: 'Próbny',
          status: 'working',
          queued: shell.queued,
          deliveryId: `delivery-${sent.length}`,
        };
      case 'acp_message_delivery':
        return new Promise<Delivery>((resolve) => {
          deliveries[Number(String(args.deliveryId).split('-')[1]) - 1] = resolve;
        });
      case 'acp_message_take_back':
        return !shell.isKept;
      case 'acp_thread_session':
        return { linked: true, sessionId: 'acp_1', status: shell.status, pendingApprovals: [] };
      case 'ai_get_config':
        return { provider: 'none', baseUrl: '', model: '', hasApiKey: false, systemPrompt: '' };
      case 'schedule_list':
        return { rules: [], dueCount: 0 };
      case 'webhook_list':
        return { listenerEnabled: false, listenerRunning: false, hooks: [] };
      case 'secret_drop_list_or_discard':
        return { drops: [], discardedCount: 0 };
      case 'agent_limits_status':
        return { accounts: [] };
      case 'acp_remote_overview':
        return { devices: [] };
      case 'code_projects_list':
        return [];
      case 'code_threads_list':
        return { threads: [] };
      default:
        return {};
    }
  };
  window.__TAURI_INTERNALS__ = {
    invoke: vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => answer(cmd, args)),
    convertFileSrc: vi.fn((path: string) => path),
    transformCallback: vi.fn(() => nextId++),
    unregisterCallback: vi.fn(),
  } as never;
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
  return shell;
}

function transport(shell: ReturnType<typeof installShell>): RpcTransport {
  const base = createMockTransport();
  return {
    kind: 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'agents.recordTurn') shell.recorded.push(params);
      const res = await base.call(method, params);
      if (method === 'agents.list') {
        const threads = shell.threads.map((th) => ({ ...th, messages: [...th.messages] }));
        return { ...(res as object), threads, devices: [] } as RpcResult<M>;
      }
      return res;
    },
    subscribe: (listener) => base.subscribe(listener),
  };
}

const thread: AgentThread = {
  id: 'thread-1',
  title: 'Pierwsza — zażółć',
  project: 'Notes',
  model: 'Próbny',
  mode: 'notes',
  state: 'idle',
  updatedAgo: '10:00',
  updatedAtMs: 1_765_000_000_000,
  unread: false,
  changedFilesCount: 0,
  targetDeviceId: 'dev_laptop',
  messages: [],
};

async function open(shell: ReturnType<typeof installShell>, activeThreadId: string | null) {
  await useAppStore.getState().bootstrap(new BrulionClient(transport(shell)));
  useAppStore.setState({ language: 'en', activeThreadId });
}

const field = () => screen.getByTestId<HTMLTextAreaElement>('chat-composer-input');
function write(text: string) {
  fireEvent.change(field(), { target: { value: text } });
  fireEvent.keyDown(field(), { key: 'Enter' });
}
const toasts = () => useAppStore.getState().toasts.map((toast) => toast.message);

beforeEach(async () => {
  window.localStorage.clear();
  clearAllSessionDrafts();
  await loadLanguage('en');
});

const { sendAgentMessage } = useAppStore.getState();
afterEach(() => {
  cleanup();
  useAppStore.setState({ sendAgentMessage, chatSidePaneOpen: false });
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__;
});

it('puts a first message that was not sent, and what was written after it, into the field of its thread', async () => {
  const shell = installShell([]);
  await open(shell, null);
  render(<AgentsView />);
  await screen.findByTestId('chat-composer-input');
  // (The shell makes the thread at once, and writes the message into it when the computer has it.)
  shell.threads.push(thread);
  write('Pierwsza — zażółć');
  await waitFor(() => expect(shell.deliveries).toHaveLength(1));
  await waitFor(() => expect(useAppStore.getState().activeThreadId).toBe(thread.id));
  expect(await screen.findByRole('log')).toHaveTextContent('Pierwsza — zażółć');
  await waitFor(() => expect(field()).toHaveValue(''));
  // A quit asks about it: it is nowhere else yet.
  expect(unsavedDrafts()).toMatchObject([{ kind: 'prompt', threadId: thread.id }]);

  write('Druga — gęślą');
  fireEvent.change(field(), { target: { value: 'pisane' } });
  expect(shell.sent).toHaveLength(1);

  shell.status = 'error';
  await act(async () => shell.deliveries[0]!({ givenBack: true, reason: REASON, order: 1 }));
  await waitFor(() =>
    expect(field()).toHaveValue('Pierwsza — zażółć\n\nDruga — gęślą\n\npisane'),
  );
  expect(toasts()).toContain(REASON);
  await waitFor(() => expect(useAppStore.getState().activeAiStream).toBeNull());
  expect(useAppStore.getState().agentThreads[0]?.messages).toEqual([]);
  // The failure is no answer of the agent's.
  expect(shell.recorded).toEqual([]);
  expect(shell.sent).toHaveLength(1);
});

it('sends the next message once the computer has the one before', async () => {
  const shell = installShell([thread]);
  await open(shell, thread.id);
  render(<AgentsView />);
  await screen.findByTestId('chat-composer-input');
  write('Pierwsza');
  await waitFor(() => expect(shell.deliveries).toHaveLength(1));
  write('Druga');
  await act(async () => new Promise((resolve) => setTimeout(resolve, 20)));
  expect(shell.sent).toHaveLength(1);
  shell.queued = true;
  await act(async () => shell.deliveries[0]!({ givenBack: false, order: 0 }));
  await waitFor(() => expect(shell.sent).toHaveLength(2));
  expect(shell.sent[1]).toMatchObject({ prompt: 'Druga', deliveryMode: 'queue' });
  expect(field()).toHaveValue('');
  // It waits there for the agent; the computer is lost before its turn comes.
  await waitFor(() => expect(shell.deliveries).toHaveLength(2));
  expect(unsavedDrafts()).toEqual([]);
  await act(async () => shell.deliveries[1]!({ givenBack: true, reason: REASON, order: 2 }));
  await waitFor(() => expect(field()).toHaveValue('Druga'));
  expect(toasts()).toContain(REASON);
});

it('puts several messages back in the order they were written, before what was typed since', () => {
  const place = { of: 'thread', vaultPath: '/n', threadId: 't' } as const;
  const text = () => unsavedDrafts().flatMap((draft) => draft.work as { text: string }[])[0]?.text;
  giveBackPrompt(place, 'Wątek', { order: 7, text: 'trzecia' });
  giveBackPrompt(place, 'Wątek', { order: 5, text: 'pierwsza' });
  giveBackPrompt(place, 'Wątek', { order: 6, text: 'druga' });
  expect(text()).toBe('pierwsza\n\ndruga\n\ntrzecia');
  clearAllSessionDrafts();
  giveBackPrompt(place, 'Wątek', { order: 9, text: 'nowa' });
  expect(text()).toBe('nowa');
});

it('gives a message back to the chat pane it was written in', async () => {
  const shell = installShell([thread]);
  await open(shell, thread.id);
  useAppStore.setState({
    chatSidePaneOpen: true,
    sendAgentMessage: vi.fn(async () => {
      throw new Error(REASON);
    }) as never,
  });
  render(<ChatSidePane />);
  const input = await screen.findByTestId<HTMLTextAreaElement>('chat-pane-input');
  fireEvent.change(input, { target: { value: 'z panelu — żółć' } });
  fireEvent.keyDown(input, { key: 'Enter', ctrlKey: true });
  await waitFor(() => expect(toasts()).toContain(REASON));
  expect(input).toHaveValue('z panelu — żółć');
});

it('leaves a message its thread keeps there, and says why it was not sent', async () => {
  const shell = installShell([thread]);
  shell.isKept = true;
  await open(shell, thread.id);
  render(<AgentsView />);
  await screen.findByTestId('chat-composer-input');
  write('za późno');
  await waitFor(() => expect(shell.deliveries).toHaveLength(1));
  await act(async () => shell.deliveries[0]!({ givenBack: true, reason: REASON, order: 1 }));
  await waitFor(() => expect(toasts()).toContain(REASON));
  expect(field()).toHaveValue('');
});

it('gives the answer to a question back to the field of its thread', async () => {
  const shell = installShell([thread]);
  await open(shell, thread.id);
  const send = vi.fn(async () => Promise.reject(new Error(REASON)));
  useAppStore.setState({ sendAgentMessage: send as never });
  await useAppStore.getState().answerAiQuestion(thread.id, 'm1', { displayLabel: 'Tak — żółć' });
  expect(toasts()).toContain(REASON);
  render(<AgentsView />);
  expect(await screen.findByTestId('chat-composer-input')).toHaveValue('Tak — żółć');
});

it('gives a message of a closed chat pane back to the thread it was for, not to the open one', async () => {
  const other = { ...thread, id: 'thread-2', title: 'Inny' };
  const shell = installShell([thread, other]);
  await open(shell, thread.id);
  let refuse!: (err: Error) => void;
  const send = vi.fn(({ onThread }: { onThread: (id: string, isTaken: boolean) => void }) => {
    onThread(thread.id, false);
    return new Promise((_resolve, reject) => (refuse = reject));
  });
  useAppStore.setState({ chatSidePaneOpen: true, sendAgentMessage: send as never });
  const pane = render(<ChatSidePane />);
  const input = await screen.findByTestId<HTMLTextAreaElement>('chat-pane-input');
  fireEvent.change(input, { target: { value: 'dla pierwszego' } });
  fireEvent.keyDown(input, { key: 'Enter', ctrlKey: true });
  await waitFor(() => expect(send).toHaveBeenCalled());
  pane.unmount();
  useAppStore.setState({ activeThreadId: other.id });
  await act(async () => refuse(new Error(REASON)));
  await waitFor(() =>
    expect(unsavedDrafts()).toMatchObject([{ kind: 'prompt', threadId: thread.id }]),
  );
});

it.each([
  { name: 'while another notebook is open', state: { vaultPath: '/inny' } },
  { name: 'while the threads are not read yet', state: { agentThreads: [] } },
])('keeps a message that waited in line for its own field $name', async ({ state }) => {
  const shell = installShell([thread]);
  shell.queued = true;
  await open(shell, thread.id);
  const { vaultPath } = useAppStore.getState();
  await useAppStore.getState().sendAgentMessage({ threadId: thread.id, message: 'żółw w kolejce' });
  expect(shell.deliveries).toHaveLength(1);
  // (The list asked for by the send is there by then.)
  await act(async () => {});
  useAppStore.setState(state);
  await act(async () => shell.deliveries[0]!({ givenBack: true, reason: REASON, order: 1 }));
  await waitFor(() => expect(toasts()).toContain(REASON));
  const place = { of: 'thread', vaultPath, threadId: thread.id } as const;
  await waitFor(() => expect(getPromptDraft(place).text).toBe('żółw w kolejce'));
});

it('gives nothing back to a thread that was deleted meanwhile', async () => {
  const shell = installShell([thread]);
  shell.queued = true;
  await open(shell, thread.id);
  const { vaultPath } = useAppStore.getState();
  await useAppStore.getState().sendAgentMessage({ threadId: thread.id, message: 'żółw w kolejce' });
  // (The list asked for by the send still names it.)
  await act(async () => {});
  shell.threads.length = 0;
  useAppStore.setState({ agentThreads: [] });
  await act(async () => shell.deliveries[0]!({ givenBack: true, reason: REASON, order: 1 }));
  await waitFor(() => expect(toasts()).toContain(REASON));
  const place = { of: 'thread', vaultPath, threadId: thread.id } as const;
  await waitFor(() => expect(getPromptDraft(place).text).toBe(''));
});

it('puts a message into no field before it is known whether its thread is there', async () => {
  const shell = installShell([thread]);
  shell.queued = true;
  await open(shell, thread.id);
  const { vaultPath } = useAppStore.getState();
  await useAppStore.getState().sendAgentMessage({ threadId: thread.id, message: 'żółw w kolejce' });
  await act(async () => {});
  shell.threads.length = 0;
  useAppStore.setState({ agentThreads: [] });
  const client = useAppStore.getState().client!;
  const call = client.call.bind(client);
  let release!: () => void;
  const isReleased = new Promise<void>((resolve) => (release = resolve));
  const lists = vi.spyOn(client, 'call').mockImplementation((async (method: never, params: never) => {
    if (method === 'agents.list') await isReleased;
    return call(method, params);
  }) as never);
  await act(async () => shell.deliveries[0]!({ givenBack: true, reason: REASON, order: 1 }));
  await waitFor(() => expect(lists).toHaveBeenCalledWith('agents.list', {}));
  // (A look at the deleted threads in this moment would move it to the start field.)
  const place = { of: 'thread', vaultPath, threadId: thread.id } as const;
  expect(getPromptDraft(place).text).toBe('');
  expect(sendsOnTheirWay()).toHaveLength(1);
  await act(async () => release());
  await waitFor(() => expect(sendsOnTheirWay()).toHaveLength(0));
  expect(unsavedDrafts()).toEqual([]);
});

it.each([
  { name: 'refused', error: new Error(REASON), text: 'dla laptopa — żółć' },
  { name: 'taken', error: null, text: '' },
])('leaves a new chat of the pane alone when the message before it is $name', async ({ error, text }) => {
  const shell = installShell([thread]);
  await open(shell, thread.id);
  let settle!: () => void;
  const send = vi.fn(({ onThread }: { onThread: (id: string, isTaken: boolean) => void }) => {
    onThread(thread.id, false);
    return new Promise<void>((resolve, reject) => {
      settle = () => (error ? reject(error) : resolve());
    });
  });
  useAppStore.setState({ chatSidePaneOpen: true, sendAgentMessage: send as never });
  render(<ChatSidePane />);
  const input = await screen.findByTestId<HTMLTextAreaElement>('chat-pane-input');
  fireEvent.change(input, { target: { value: 'dla laptopa — żółć' } });
  fireEvent.keyDown(input, { key: 'Enter', ctrlKey: true });
  await waitFor(() => expect(send).toHaveBeenCalledOnce());
  fireEvent.click(screen.getByTestId('chat-pane-new'));
  fireEvent.change(input, { target: { value: 'prywatne' } });
  await act(async () => settle());
  expect(input).toHaveValue('prywatne');
  const { vaultPath } = useAppStore.getState();
  const place = { of: 'thread', vaultPath, threadId: thread.id } as const;
  expect(getPromptDraft(place)).toMatchObject({ text, ...(text ? { name: thread.title } : {}) });
  // What is written now goes to the new chat, not to the agent of the one before.
  fireEvent.keyDown(input, { key: 'Enter', ctrlKey: true });
  await waitFor(() => expect(send).toHaveBeenCalledTimes(2));
  expect(send.mock.calls[1]![0]).not.toMatchObject({ threadId: thread.id });
  await act(async () => settle());
});

it('keeps the pane on its conversation when another thread is opened in Agents meanwhile', async () => {
  const other = { ...thread, id: 'thread-2', title: 'Inny' };
  const shell = installShell([thread, other]);
  await open(shell, thread.id);
  let arrive!: () => void;
  const send = vi.fn(({ onThread }: { onThread: (id: string, isTaken: boolean) => void }) => {
    onThread(thread.id, false);
    return new Promise<void>((resolve) => (arrive = resolve));
  });
  useAppStore.setState({ chatSidePaneOpen: true, sendAgentMessage: send as never });
  render(<ChatSidePane />);
  const input = await screen.findByTestId<HTMLTextAreaElement>('chat-pane-input');
  const write = (value: string) => {
    fireEvent.change(input, { target: { value } });
    fireEvent.keyDown(input, { key: 'Enter', ctrlKey: true });
  };
  write('pierwsza');
  await waitFor(() => expect(send).toHaveBeenCalledOnce());
  useAppStore.setState({ activeThreadId: other.id });
  await act(async () => arrive());
  write('druga');
  await waitFor(() => expect(send).toHaveBeenCalledTimes(2));
  expect(send.mock.calls[1]![0]).toMatchObject({ threadId: thread.id });
  await act(async () => arrive());
});

describe('a message on its way to a paired computer while another thread is written to', () => {
  const garden = { ...thread, title: 'Ogród' };
  const house = { ...thread, id: 'thread-2', title: 'Dom' };
  const HALF = 'Nie ruszaj notatek z ogro';
  const select = (id: string) => act(() => useAppStore.getState().selectAgentThread(id));
  const refuse = (shell: ReturnType<typeof installShell>, order = 1) =>
    act(async () => shell.deliveries[order - 1]!({ givenBack: true, reason: REASON, order }));

  it('leaves that thread open and its field alone, and comes back into its own', async () => {
    const shell = installShell([garden, house]);
    await open(shell, garden.id);
    render(<AgentsView />);
    await screen.findByTestId('chat-composer-input');
    write('Przytnij żywopłot');
    select(house.id);
    fireEvent.change(field(), { target: { value: HALF } });
    await waitFor(() => expect(shell.deliveries).toHaveLength(1));
    await act(async () => {});
    expect(useAppStore.getState().activeThreadId).toBe(house.id);
    await refuse(shell);
    await waitFor(() => expect(toasts()).toContain(REASON));
    expect(useAppStore.getState().activeThreadId).toBe(house.id);
    expect(field()).toHaveValue(HALF);
    select(garden.id);
    expect(field()).toHaveValue('Przytnij żywopłot');
  });

  it('comes back in the chat pane to the thread it was written in', async () => {
    const shell = installShell([garden, house]);
    await open(shell, garden.id);
    act(() => useAppStore.setState({ chatSidePaneOpen: true }));
    render(<ChatSidePane />);
    const input = await screen.findByTestId<HTMLTextAreaElement>('chat-pane-input');
    fireEvent.change(input, { target: { value: 'Przytnij żywopłot' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(shell.deliveries).toHaveLength(1));
    // (The pane stays with its conversation, whatever Agents shows.)
    select(house.id);
    expect(screen.getByTestId('chat-pane')).toHaveTextContent('Ogród');
    fireEvent.change(input, { target: { value: HALF } });
    await refuse(shell);
    await waitFor(() => expect(toasts()).toContain(REASON));
    expect(input).toHaveValue(`Przytnij żywopłot\n\n${HALF}`);
    expect(unsavedDrafts()).toMatchObject([{ kind: 'prompt', threadId: garden.id }]);
  });

  it('as the first one of a new chat in the pane, comes back with what was typed on', async () => {
    const shell = installShell([]);
    await open(shell, null);
    act(() => useAppStore.setState({ chatSidePaneOpen: true }));
    render(<ChatSidePane />);
    const input = await screen.findByTestId<HTMLTextAreaElement>('chat-pane-input');
    fireEvent.click(screen.getByTestId('chat-pane-new'));
    fireEvent.change(input, { target: { value: 'Pierwsza — zażółć' } });
    shell.threads.push(garden);
    fireEvent.keyDown(input, { key: 'Enter' });
    fireEvent.change(input, { target: { value: HALF } });
    await waitFor(() => expect(shell.deliveries).toHaveLength(1));
    await waitFor(() => expect(useAppStore.getState().chatPaneThreadId).toBe(garden.id));
    expect(input).toHaveValue(HALF);
    await refuse(shell);
    await waitFor(() => expect(input).toHaveValue(`Pierwsza — zażółć\n\n${HALF}`));
    expect(unsavedDrafts()).toMatchObject([{ kind: 'prompt', threadId: garden.id }]);
  });

  it('takes along only what stood in the start field when its thread was made', async () => {
    const shell = installShell([]);
    await open(shell, null);
    render(<AgentsView />);
    await screen.findByTestId('chat-composer-input');
    shell.threads.push(garden);
    write('Pierwsza');
    await waitFor(() => expect(useAppStore.getState().activeThreadId).toBe(garden.id));
    write('Druga');
    const { vaultPath } = useAppStore.getState();
    const start = { of: 'start', vaultPath, project: '' } as const;
    updatePromptDraft(start, () => ({ text: HALF }));
    await waitFor(() => expect(shell.deliveries).toHaveLength(1));
    await act(async () => shell.deliveries[0]!({ givenBack: false, order: 0 }));
    await waitFor(() => expect(shell.deliveries).toHaveLength(2));
    await act(async () => shell.deliveries[1]!({ givenBack: false, order: 1 }));
    expect(getPromptDraft(start).text).toBe(HALF);
    expect(field()).toHaveValue('');
  });

  it('as the first one of a thread that is deleted by then, comes back nowhere', async () => {
    const shell = installShell([]);
    await open(shell, null);
    render(<AgentsView />);
    await screen.findByTestId('chat-composer-input');
    shell.threads.push(garden);
    write('Pierwsza — zażółć');
    await waitFor(() => expect(shell.deliveries).toHaveLength(1));
    await waitFor(() =>
      expect(unsavedDrafts()).toMatchObject([{ kind: 'prompt', threadId: garden.id }]),
    );
    await act(async () => {});
    shell.threads.length = 0;
    act(() => useAppStore.setState({ agentThreads: [], activeThreadId: null }));
    await refuse(shell);
    await waitFor(() => expect(toasts()).toContain(REASON));
    expect(unsavedDrafts()).toEqual([]);
    expect(field()).toHaveValue('');
  });

  it('comes back in its order with those that waited there, into its own field', async () => {
    const shell = installShell([garden, house]);
    await open(shell, garden.id);
    render(<AgentsView />);
    await screen.findByTestId('chat-composer-input');
    shell.queued = true;
    for (const [i, text] of ['jeden', 'dwa', 'trzy'].entries()) {
      write(text);
      await waitFor(() => expect(shell.deliveries).toHaveLength(i + 1));
    }
    select(house.id);
    fireEvent.change(field(), { target: { value: HALF } });
    for (const order of [3, 1, 2]) await refuse(shell, order);
    expect(field()).toHaveValue(HALF);
    select(garden.id);
    await waitFor(() => expect(field()).toHaveValue('jeden\n\ndwa\n\ntrzy'));
  });

  it('is waited for by a quit alone', async () => {
    const shell = installShell([garden]);
    await open(shell, garden.id);
    render(<AgentsView />);
    await screen.findByTestId('chat-composer-input');
    write('Przytnij żywopłot');
    await waitFor(() => expect(shell.deliveries).toHaveLength(1));
    await waitFor(() => expect(sendsOnTheirWay()).toHaveLength(1));
    expect(draftSavesOnTheirWay()).toEqual([]);
    expect(unsavedDrafts()).toMatchObject([{ kind: 'prompt', name: 'Ogród' }]);
    await act(async () => shell.deliveries[0]!({ givenBack: false, order: 1 }));
    await waitFor(() => expect(sendsOnTheirWay()).toEqual([]));
    expect(unsavedDrafts()).toEqual([]);
  });
});
