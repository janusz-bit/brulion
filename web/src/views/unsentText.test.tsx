// A message being written to an agent and a new task being typed are the user's text: they stay
// with their own thread and notebook over a change of the view, are named before the window goes,
// and are shown to nobody behind the lock.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { loadLanguage } from '@/i18n';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type AgentThread,
  type RpcTransport,
} from '@/rpc';
import { unsavedDrafts } from '@/shell/sessionDrafts';
import { UnsavedSourceQuestion } from '@/shell/UnsavedSourceQuestion';
import { leaveWindow, useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';
import { TasksView } from './TasksView';

const FIRST = 'Zażółć gęślą jaźń: przejrzyj ogród';
const SECOND = 'Źdźbło w oku ćmy — policz';
const state = useAppStore.getState;

function makeThread(id: string, title: string): AgentThread {
  return {
    id,
    title,
    project: 'Notes',
    model: 'Claude Sonnet',
    mode: 'notes',
    state: 'idle',
    updatedAgo: '10:00',
    updatedAtMs: 1_765_000_000_000,
    unread: false,
    changedFilesCount: 0,
    messages: [{ id: `${id}-m`, role: 'user', text: 'Cześć', timestamp: '10:00' }],
  };
}

const GARDEN = makeThread('thread-ogrod', 'Ogród');
const HOUSE = makeThread('thread-dom', 'Dom');

/** The mock shell with these threads, and a `agents.send` the test may hold back or refuse. */
async function bootstrap(threads: AgentThread[]) {
  const base = createMockTransport({ language: 'en', platform: 'linux' });
  const list = [...threads];
  const send: { next: null | (() => Promise<void>) } = { next: null };
  const transport: RpcTransport = {
    ...base,
    call: (async (method: string, params: Record<string, unknown>) => {
      const raw = base.call as (m: string, p: unknown) => Promise<unknown>;
      if (method === 'agents.list') {
        const res = (await raw(method, params)) as Record<string, unknown>;
        return { ...res, threads: list.map((th) => ({ ...th })) };
      }
      if (method === 'agents.delete') {
        const at = list.findIndex((th) => th.id === params.threadId);
        if (at >= 0) list.splice(at, 1);
        return { deleted: at >= 0, threadId: params.threadId };
      }
      if (method === 'agents.send') {
        await send.next?.();
        const id = (params.threadId as string | undefined) ?? `thread-nowy-${list.length + 1}`;
        let thread = list.find((th) => th.id === id);
        if (!thread) {
          thread = { ...makeThread(id, 'Nowy wątek'), messages: [] };
          list.unshift(thread);
        }
        return { thread: { ...thread } };
      }
      return raw(method, params);
    }) as RpcTransport['call'],
  };
  await state().bootstrap(new BrulionClient(transport));
  useAppStore.setState({ language: 'en', activeThreadId: threads[0]?.id ?? null });
  return { send };
}

const field = () => screen.getByTestId<HTMLTextAreaElement>('chat-composer-input');
const type = (value: string) => fireEvent.change(field(), { target: { value } });
const select = (id: string) => act(() => state().selectAgentThread(id));

function openView() {
  const view = render(
    <>
      <AgentsView />
      <UnsavedSourceQuestion />
    </>,
  );
  return view;
}

function refusal() {
  let refuse!: () => void;
  const promise = new Promise<void>((_, reject) => {
    refuse = () => reject(new RpcCallError('Żółw odmawia', 'io_error'));
  });
  return { wait: () => promise, refuse };
}

async function askToLeave() {
  let leave!: Promise<boolean>;
  act(() => {
    leave = leaveWindow();
  });
  const question = await screen.findByRole('alertdialog', { name: 'Unsaved changes' });
  const lines = within(question)
    .getAllByTestId('unsaved-draft')
    .map((line) => line.textContent);
  return { leave, question, lines };
}

beforeEach(async () => {
  window.localStorage.clear();
  await loadLanguage('en');
});

afterEach(() => {
  cleanup();
  state().dispose();
});

describe('a message being written to an agent', () => {
  it('stays with its own thread over a change of the thread and of the view', async () => {
    await bootstrap([GARDEN, HOUSE]);
    openView();
    type(FIRST);
    await select(HOUSE.id);
    expect(field()).toHaveValue('');
    type(SECOND);
    await select(GARDEN.id);
    expect(field()).toHaveValue(FIRST);

    cleanup();
    openView();
    expect(field()).toHaveValue(FIRST);
    await select(HOUSE.id);
    expect(field()).toHaveValue(SECOND);
  });

  it('stays with its notebook, also where another one has a thread of the same id', async () => {
    await bootstrap([GARDEN]);
    openView();
    type(FIRST);
    const vaultPath = state().vaultPath;
    act(() => useAppStore.setState({ vaultPath: '/home/jan/Drugi żółty' }));
    expect(field()).toHaveValue('');
    act(() => useAppStore.setState({ vaultPath }));
    expect(field()).toHaveValue(FIRST);
  });

  it('is shown to nobody while the app is locked, and is there after the unlock', async () => {
    await bootstrap([GARDEN]);
    openView();
    type(FIRST);
    const { lockStatus } = state();
    act(() => useAppStore.setState({ lockStatus: { ...lockStatus, locked: true } }));
    expect(field()).toHaveValue('');
    act(() => useAppStore.setState({ lockStatus }));
    expect(field()).toHaveValue(FIRST);
  });

  it('goes back into its own thread when the send is refused after the view was left', async () => {
    const { send } = await bootstrap([GARDEN, HOUSE]);
    const { wait, refuse } = refusal();
    send.next = wait;
    openView();
    type(FIRST);
    fireEvent.click(screen.getByTestId('chat-send'));
    expect(field()).toHaveValue('');

    cleanup();
    openView();
    await select(HOUSE.id);
    type(SECOND);
    await act(async () => refuse());
    expect(field()).toHaveValue(SECOND);
    await select(GARDEN.id);
    expect(field()).toHaveValue(FIRST);
  });

  it('starts a thread from the start field once, and leaves that field empty', async () => {
    await bootstrap([]);
    openView();
    type(FIRST);
    fireEvent.click(screen.getByTestId('chat-send'));
    await waitFor(() => expect(state().agentThreads).toHaveLength(1));
    expect(field()).toHaveValue('');
    await act(() => state().deleteAgentThread(state().agentThreads[0]!.id));
    expect(field()).toHaveValue('');
  });

  it('takes what was typed while the thread was being made into that thread', async () => {
    const { send } = await bootstrap([]);
    let made!: () => void;
    send.next = () => new Promise<void>((resolve) => (made = resolve));
    openView();
    type(FIRST);
    fireEvent.click(screen.getByTestId('chat-send'));
    type(SECOND);
    await waitFor(() => expect(made).toBeDefined());
    await act(async () => made());
    await waitFor(() => expect(state().agentThreads).toHaveLength(1));
    expect(field()).toHaveValue(SECOND);
  });

  it('is back in the start field when a start fails', async () => {
    const { send } = await bootstrap([]);
    const { wait, refuse } = refusal();
    send.next = wait;
    openView();
    type(FIRST);
    fireEvent.click(screen.getByTestId('chat-send'));
    cleanup();
    openView();
    await act(async () => refuse());
    expect(field()).toHaveValue(FIRST);
  });

  it('follows from the start field into a thread started with its button', async () => {
    await bootstrap([]);
    openView();
    type(FIRST);
    fireEvent.click(screen.getByTestId('agents-empty-new-thread-btn'));
    await waitFor(() => expect(state().agentThreads).toHaveLength(1));
    expect(field()).toHaveValue(FIRST);
    await act(() => state().deleteAgentThread(state().agentThreads[0]!.id));
    expect(field()).toHaveValue('');
  });

  it('is named by the thread it followed into, by the title that thread has by then', async () => {
    await bootstrap([]);
    openView();
    type(FIRST);
    fireEvent.click(screen.getByTestId('agents-empty-new-thread-btn'));
    await waitFor(() => expect(state().agentThreads).toHaveLength(1));
    cleanup();
    openView();
    const first = await askToLeave();
    expect(first.lines).toEqual(['Your message in the thread “Nowy wątek” is not sent.']);
    fireEvent.click(within(first.question).getByRole('button', { name: 'Keep editing' }));
    await first.leave;

    // Renamed while another view is open.
    cleanup();
    render(<UnsavedSourceQuestion />);
    act(() =>
      useAppStore.setState({
        agentThreads: state().agentThreads.map((th) => ({ ...th, title: 'Żywopłot' })),
      }),
    );
    const { lines } = await askToLeave();
    expect(lines).toEqual(['Your message in the thread “Żywopłot” is not sent.']);
  });

  it('does not follow into a new thread from another thread', async () => {
    await bootstrap([GARDEN]);
    openView();
    type(FIRST);
    fireEvent.click(screen.getByTestId('agents-new-note-thread-btn'));
    await waitFor(() => expect(state().agentThreads).toHaveLength(2));
    expect(field()).toHaveValue('');
    await select(GARDEN.id);
    expect(field()).toHaveValue(FIRST);
  });

  it('keeps what is typed when a note hands a question over', async () => {
    await bootstrap([GARDEN]);
    openView();
    type(FIRST);
    cleanup();
    state().setPendingAgentPrompt(SECOND);
    openView();
    await waitFor(() => expect(field()).toHaveValue(`${FIRST}\n\n${SECOND}`));
  });

  it('goes with its thread when that is deleted', async () => {
    await bootstrap([GARDEN, HOUSE]);
    openView();
    type(FIRST);
    await act(() => state().deleteAgentThread(GARDEN.id));
    expect(unsavedDrafts()).toEqual([]);
  });

  it('is named by its thread before the window goes, and stays on "Keep editing"', async () => {
    await bootstrap([GARDEN, HOUSE]);
    openView();
    type(FIRST);
    await select(HOUSE.id);
    type(SECOND);
    cleanup();
    openView();
    const { leave, question, lines } = await askToLeave();
    expect(lines).toEqual([
      'Your message in the thread “Ogród” is not sent.',
      'Your message in the thread “Dom” is not sent.',
    ]);
    fireEvent.click(within(question).getByRole('button', { name: 'Keep editing' }));
    await expect(leave).resolves.toBe(false);
    expect(field()).toHaveValue(SECOND);
  });

  it('is not asked about once cleared', async () => {
    await bootstrap([GARDEN]);
    openView();
    type(FIRST);
    type('');
    expect(unsavedDrafts()).toEqual([]);
    expect(await leaveWindow()).toBe(true);
  });
});

describe('a new task being typed', () => {
  const input = () => screen.getByRole<HTMLInputElement>('textbox', { name: 'Add a task…' });
  const day = (name: 'Today' | 'Tomorrow') =>
    within(input().closest('form')!).getByRole('button', { name });
  const openTasks = () =>
    render(
      <>
        <TasksView />
        <UnsavedSourceQuestion />
      </>,
    );

  it('stays, with its day, over a change of the view, is named, and goes once added', async () => {
    await bootstrap([]);
    openTasks();
    fireEvent.change(input(), { target: { value: FIRST } });
    fireEvent.click(day('Today'));
    cleanup();
    openTasks();
    expect(input()).toHaveValue(FIRST);
    expect(day('Tomorrow')).toBeInTheDocument();

    const { leave, question, lines } = await askToLeave();
    expect(lines).toEqual(['Your new task is not added.']);
    fireEvent.click(within(question).getByRole('button', { name: 'Keep editing' }));
    await expect(leave).resolves.toBe(false);

    fireEvent.submit(input().closest('form')!);
    await waitFor(() => expect(input()).toHaveValue(''));
    expect(await leaveWindow()).toBe(true);
  });

  it('starts with today again when nothing was typed', async () => {
    await bootstrap([]);
    openTasks();
    fireEvent.click(day('Today'));
    cleanup();
    openTasks();
    expect(day('Today')).toBeInTheDocument();
  });

  it('is shown to nobody while the app is locked', async () => {
    await bootstrap([]);
    openTasks();
    fireEvent.change(input(), { target: { value: FIRST } });
    const { lockStatus } = state();
    act(() => useAppStore.setState({ lockStatus: { ...lockStatus, locked: true } }));
    expect(input()).toHaveValue('');
    act(() => useAppStore.setState({ lockStatus }));
    expect(input()).toHaveValue(FIRST);
  });
});
