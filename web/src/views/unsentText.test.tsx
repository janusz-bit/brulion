// A message being written to an agent and a new task being typed are the user's text: they stay
// with their own thread and notebook over a change of the view, are named before the window goes,
// and are shown to nobody behind the lock.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type AgentThread,
  type RpcTransport,
} from '@/rpc';
import { draftSavesOnTheirWay, sendsOnTheirWay } from '@/shell/draftFlush';
import {
  endOutgoingLine,
  forgetNotebookSessionDrafts,
  forgetPromptDraft,
  getNewTaskDraft,
  getPromptDraft,
  movePromptDraft,
  queueOutgoing,
  startOutgoingLine,
  takeOutgoing,
  unsavedDrafts,
  updateNewTaskDraft,
  updatePromptDraft,
  withdrawOutgoing,
  type PromptPlace,
} from '@/shell/sessionDrafts';
import { useUnsavedSources } from '@/shell/sourceSaves';
import { UnsavedSourceQuestion } from '@/shell/UnsavedSourceQuestion';
import { leaveWindow, useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';
import { TasksView } from './TasksView';

const FIRST = 'Zażółć gęślą jaźń: przejrzyj ogród';
const SECOND = 'Źdźbło w oku ćmy — policz';
const state = useAppStore.getState;
/** The store's own, for the tests that put another in its place. */
const { addTask: ownAddTask } = state();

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

/** What a test holds back, answered at its end: one left hanging would hold up every later quit. */
const unanswered: Array<() => void> = [];

const GARDEN = makeThread('thread-ogrod', 'Ogród');
const HOUSE = makeThread('thread-dom', 'Dom');

/** The mock shell with these threads, and a `agents.send` the test may hold back or refuse. */
async function bootstrap(threads: AgentThread[]) {
  const base = createMockTransport({ language: 'en', platform: 'linux' });
  const list = [...threads];
  /** `filedAs`: the project the shell files a new thread under, where not the one asked for. */
  const send: { next: null | (() => Promise<void>); filedAs?: string } = { next: null };
  const calls: string[] = [];
  const listing: { next: null | (() => Promise<void>) } = { next: null };
  const transport: RpcTransport = {
    ...base,
    call: (async (method: string, params: Record<string, unknown>) => {
      const raw = base.call as (m: string, p: unknown) => Promise<unknown>;
      calls.push(method);
      if (method === 'agents.rename') {
        const at = list.findIndex((th) => th.id === params.threadId);
        list[at] = { ...list[at]!, title: params.title as string };
        return { thread: { ...list[at]! } };
      }
      if (method === 'agents.list') {
        const res = (await raw(method, params)) as Record<string, unknown>;
        // As it was when asked, however long the answer takes to arrive.
        const threads = list.map((th) => ({ ...th }));
        await listing.next?.();
        return { ...res, threads };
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
          const project = send.filedAs ?? (params.project as string | undefined) ?? 'Notes';
          thread = { ...makeThread(id, 'Nowy wątek'), project, messages: [] };
          list.unshift(thread);
        }
        return { thread: { ...thread } };
      }
      return raw(method, params);
    }) as RpcTransport['call'],
  };
  await state().bootstrap(new BrulionClient(transport));
  useAppStore.setState({ language: 'en', activeThreadId: threads[0]?.id ?? null });
  const sends = () => calls.filter((method) => method === 'agents.send').length;
  return { send, sends, calls, list, listing };
}

/** Every `agents.send` waits for the test. */
function holdSends(send: { next: null | (() => Promise<void>) }) {
  const held: Array<{ accept: () => void; refuse: () => void }> = [];
  send.next = () =>
    new Promise<void>((resolve, reject) => {
      unanswered.push(resolve);
      held.push({
        accept: resolve,
        refuse: () => reject(new RpcCallError('Żółw odmawia', 'io_error')),
      });
    });
  return held;
}

const pressSend = () => fireEvent.click(screen.getByTestId('chat-send'));
const NOTEBOOK_B = '/home/jan/Drugi żółty';
const openNotebook = (vaultPath: string) => act(() => useAppStore.setState({ vaultPath }));
const filter = (project: string | null) => act(() => state().setActiveProjectFilter(project));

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

afterEach(async () => {
  // (Answering one may send the next, which is held as well.)
  while (unanswered.length > 0) {
    await act(async () => unanswered.splice(0).forEach((answer) => answer()));
  }
  cleanup();
  await waitFor(() => expect([...draftSavesOnTheirWay(), ...sendsOnTheirWay()]).toEqual([]));
  state().dispose();
  useAppStore.setState({ addTask: ownAddTask });
});

/** A quit that was asked for is still waiting for an answer: it has neither left nor asked. */
async function expectStillWaiting(left: () => boolean | undefined) {
  await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
  expect(left()).toBeUndefined();
  expect(useUnsavedSources.getState().asked).toBeNull();
}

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

  it('leaves what was typed on in its notebook when that was left before the thread was made', async () => {
    const { send } = await bootstrap([]);
    const held = holdSends(send);
    openView();
    const { vaultPath } = state();
    type(FIRST);
    pressSend();
    type(SECOND);
    await waitFor(() => expect(held).toHaveLength(1));
    openNotebook(NOTEBOOK_B);
    await act(async () => held[0]!.accept());
    await act(async () => {});
    expect(field()).toHaveValue('');
    expect(unsavedDrafts()).toMatchObject([{ kind: 'newPrompt', vaultPath }]);
    openNotebook(vaultPath);
    act(() => useAppStore.setState({ agentThreads: [], activeThreadId: null }));
    expect(field()).toHaveValue(SECOND);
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

describe('the places a text can stand in', () => {
  const PLACES: PromptPlace[] = [
    { of: 'thread', vaultPath: '/a', threadId: 'x' },
    { of: 'thread', vaultPath: '/b', threadId: 'x' },
    { of: 'thread', vaultPath: '/a', threadId: 'y' },
    { of: 'start', vaultPath: '/a', project: 'x' },
    { of: 'start', vaultPath: '/b', project: 'x' },
    { of: 'start', vaultPath: '/a', project: '' },
    { of: 'remoteThread', deviceId: 'd', path: 'x' },
    { of: 'remoteThread', deviceId: 'e', path: 'x' },
    { of: 'remoteThread', deviceId: 'd', path: 'y' },
    { of: 'remoteStart', deviceId: 'd', project: 'x' },
    { of: 'remoteStart', deviceId: 'e', project: 'x' },
    { of: 'remoteStart', deviceId: 'd', project: '' },
    { of: 'remoteTerminal', deviceId: 'd', project: 'x', worktree: '' },
    { of: 'remoteTerminal', deviceId: 'e', project: 'x', worktree: '' },
    { of: 'remoteTerminal', deviceId: 'd', project: 'y', worktree: '' },
    { of: 'remoteTerminal', deviceId: 'd', project: 'x', worktree: '/w' },
  ];
  afterEach(() => PLACES.forEach(forgetPromptDraft));

  it('each have their own', () => {
    PLACES.forEach((place, i) => updatePromptDraft(place, () => ({ text: `${FIRST} ${i}` })));
    expect(PLACES.map((place) => getPromptDraft(place).text)).toEqual(
      PLACES.map((_, i) => `${FIRST} ${i}`),
    );
  });

  it('take what comes from another one below their own, with its pictures', () => {
    const [to, , from] = PLACES as [PromptPlace, PromptPlace, PromptPlace];
    const picture = (id: string) => ({ id, name: id, size: 1, data: '', mime: 'image/png', url: '' });
    updatePromptDraft(to, () => ({ text: FIRST, pictures: [picture('ż')] as never }));
    updatePromptDraft(from, () => ({ text: SECOND, pictures: [picture('ć')] as never }));
    movePromptDraft(from, to, 'Ogród');
    expect(getPromptDraft(from).text).toBe('');
    expect(getPromptDraft(to)).toMatchObject({
      text: `${FIRST}\n\n${SECOND}`,
      pictures: [{ id: 'ż' }, { id: 'ć' }],
      name: 'Ogród',
    });
  });

  it('are asked about for what was sent behind one that went and came back', () => {
    const message = (text: string) => ({ text, deliver: async () => {} });
    const line = startOutgoingLine(PLACES[0]!, 'Ogród', message(FIRST));
    takeOutgoing(line);
    expect(unsavedDrafts()).toEqual([]);
    queueOutgoing(line, message(SECOND));
    withdrawOutgoing(line, 1);
    expect(unsavedDrafts()).toMatchObject([{ kind: 'prompt', name: 'Ogród' }]);
    endOutgoingLine(line);
  });
});

describe('a message on its way to the agent', () => {
  it('has a line of its own in each notebook, also for threads of the same id', async () => {
    const { send, sends } = await bootstrap([GARDEN]);
    const held = holdSends(send);
    openView();
    const notebook = state().vaultPath;
    type(FIRST);
    pressSend();
    await waitFor(() => expect(sends()).toBe(1));
    openNotebook(NOTEBOOK_B);
    type(SECOND);
    pressSend();
    await waitFor(() => expect(sends()).toBe(2));
    expect(field()).toHaveValue('');
    await act(async () => held.forEach(({ accept }) => accept()));
    openNotebook(notebook);
    expect(field()).toHaveValue('');
  });

  it('leaves the thread open that is written to by then', async () => {
    const { send } = await bootstrap([GARDEN, HOUSE]);
    const held = holdSends(send);
    openView();
    type(FIRST);
    pressSend();
    await waitFor(() => expect(held).toHaveLength(1));
    await select(HOUSE.id);
    type(SECOND);
    await act(async () => held[0]!.accept());
    await act(async () => {});
    expect(state().activeThreadId).toBe(HOUSE.id);
    expect(field()).toHaveValue(SECOND);
  });

  it('opens nothing in another notebook that was opened meanwhile', async () => {
    const { send } = await bootstrap([]);
    const held = holdSends(send);
    openView();
    type(FIRST);
    pressSend();
    await waitFor(() => expect(held).toHaveLength(1));
    openNotebook(NOTEBOOK_B);
    await act(async () => held[0]!.accept());
    await act(async () => {});
    expect(state().activeThreadId).toBeNull();
  });

  it('is waited for by a quit, and asked about when it takes longer', async () => {
    const { send } = await bootstrap([GARDEN]);
    const held = holdSends(send);
    openView();
    type(FIRST);
    pressSend();
    await waitFor(() => expect(held).toHaveLength(1));
    const { leave, question, lines } = await askToLeave();
    expect(lines).toEqual(['Your message in the thread “Ogród” is not sent.']);
    await act(async () => held[0]!.refuse());
    expect(field()).toHaveValue(FIRST);
    fireEvent.click(within(question).getByRole('button', { name: 'Keep editing' }));
    await expect(leave).resolves.toBe(false);
  });

  it('holds a quit up no longer than its answer takes', async () => {
    const { send } = await bootstrap([GARDEN]);
    const held = holdSends(send);
    openView();
    type(FIRST);
    pressSend();
    await waitFor(() => expect(held).toHaveLength(1));
    let left: boolean | undefined;
    act(() => void leaveWindow().then((leave) => (left = leave)));
    await expectStillWaiting(() => left);
    await act(async () => held[0]!.accept());
    await waitFor(() => expect(left).toBe(true));
  });

  it.each([
    ['a lock', 'lock.lock', () => state().lockVault()],
    ['another notebook', 'vault.open', () => state().openVault(NOTEBOOK_B)],
    [
      'a replace',
      'replace.preview',
      () =>
        state().previewReplace({ find: 'żółw', replace: 'ćma', caseSensitive: false, regex: false }),
    ],
  ])('does not hold up %s', async (_name, method, run) => {
    const { send, calls } = await bootstrap([GARDEN]);
    const held = holdSends(send);
    openView();
    type(FIRST);
    pressSend();
    await waitFor(() => expect(held).toHaveLength(1));
    act(() => void run());
    await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
    expect(calls).toContain(method);
  });

  it('is known to a view opened again: no second thread is started', async () => {
    const { send, sends } = await bootstrap([]);
    holdSends(send);
    openView();
    type(FIRST);
    pressSend();
    cleanup();
    openView();
    type(SECOND);
    pressSend();
    await act(async () => {});
    expect(sends()).toBe(1);
    expect(field()).toHaveValue(SECOND);
  });

  it('is not put back for a thread deleted meanwhile', async () => {
    const { send } = await bootstrap([GARDEN, HOUSE]);
    const held = holdSends(send);
    openView();
    type(FIRST);
    pressSend();
    await waitFor(() => expect(held).toHaveLength(1));
    await act(() => state().deleteAgentThread(GARDEN.id));
    await act(async () => held[0]!.refuse());
    expect(unsavedDrafts()).toEqual([]);
  });

  it('is not put back for a thread deleted before its notebook was left', async () => {
    const { send } = await bootstrap([GARDEN]);
    const held = holdSends(send);
    openView();
    type(FIRST);
    pressSend();
    await waitFor(() => expect(held).toHaveLength(1));
    await act(() => state().deleteAgentThread(GARDEN.id));
    openNotebook(NOTEBOOK_B);
    await act(async () => held[0]!.refuse());
    expect(unsavedDrafts()).toEqual([]);
  });

  it('is not put back for a thread that was deleted elsewhere', async () => {
    const { send, list } = await bootstrap([GARDEN, HOUSE]);
    const held = holdSends(send);
    openView();
    type(FIRST);
    pressSend();
    await waitFor(() => expect(held).toHaveLength(1));
    list.splice(0, 1);
    act(() => useAppStore.setState({ agentThreads: [HOUSE] }));
    await act(async () => held[0]!.refuse());
    await act(async () => {});
    expect(unsavedDrafts()).toEqual([]);
  });
});

describe('messages queued behind one on its way', () => {
  async function queueTwo() {
    const bootstrapped = await bootstrap([GARDEN, HOUSE]);
    const held = holdSends(bootstrapped.send);
    openView();
    type(FIRST);
    pressSend();
    await waitFor(() => expect(held).toHaveLength(1));
    type(SECOND);
    pressSend();
    return { ...bootstrapped, held };
  }

  it('are not sent to a thread deleted meanwhile', async () => {
    const { held, sends } = await queueTwo();
    await act(() => state().deleteAgentThread(GARDEN.id));
    await act(async () => held[0]!.accept());
    expect(sends()).toBe(1);
    expect(unsavedDrafts()).toEqual([]);
  });

  it('are not sent into another notebook that was opened meanwhile', async () => {
    const { held, sends } = await queueTwo();
    const notebook = state().vaultPath;
    openNotebook(NOTEBOOK_B);
    await act(async () => held[0]!.accept());
    expect(sends()).toBe(1);
    openNotebook(notebook);
    await select(GARDEN.id);
    expect(field()).toHaveValue(SECOND);
  });

  it('are not sent while the built-in AI writes to the thread, and are back in its field', async () => {
    const { held, sends } = await queueTwo();
    act(() =>
      useAppStore.setState({
        activeAiStream: {
          streamId: 's',
          threadId: GARDEN.id,
          messageId: 'a',
          status: 'streaming',
          text: '',
          thinking: '',
          toolSteps: [],
          proposedChanges: [],
          drawings: [],
          startedAtMs: 0,
        },
      }),
    );
    await act(async () => held[0]!.accept());
    expect(sends()).toBe(1);
    expect(field()).toHaveValue(SECOND);
  });

  it('are waited for by a quit after the first has gone', async () => {
    const { held } = await queueTwo();
    await act(async () => held[0]!.accept());
    await waitFor(() => expect(held).toHaveLength(2));
    let left: boolean | undefined;
    act(() => void leaveWindow().then((leave) => (left = leave)));
    await expectStillWaiting(() => left);
    await act(async () => held[1]!.accept());
    await waitFor(() => expect(left).toBe(true));
  });

  it('are not sent once their notebook was removed', async () => {
    const { held, sends } = await queueTwo();
    act(() => forgetNotebookSessionDrafts(state().vaultPath));
    await act(async () => held[0]!.accept());
    expect(sends()).toBe(1);
  });
});

describe('a message sent while the one before it fails', () => {
  /**
   * A send is refused while the list of threads is being read anew, as after a change of the
   * notebook and back: whether its thread is still there is asked first, which takes a moment.
   */
  async function refuseWhileTheListIsRead() {
    const bootstrapped = await bootstrap([GARDEN, HOUSE]);
    const { send, listing } = bootstrapped;
    const held = holdSends(send);
    openView();
    type(FIRST);
    pressSend();
    await waitFor(() => expect(held).toHaveLength(1));
    const threads = state().agentThreads;
    act(() => useAppStore.setState({ agentThreads: [] }));
    let answer!: () => void;
    listing.next = () =>
      new Promise<void>((resolve) => {
        answer = resolve;
        unanswered.push(resolve);
      });
    await act(async () => held[0]!.refuse());
    await waitFor(() => expect(answer).toBeDefined());
    listing.next = null;
    act(() => useAppStore.setState({ agentThreads: threads, activeThreadId: GARDEN.id }));
    return { ...bootstrapped, held, answer: () => act(async () => answer()) };
  }

  it('is sent, and only the failed one comes back', async () => {
    const { held, sends, answer } = await refuseWhileTheListIsRead();
    type(SECOND);
    pressSend();
    await answer();
    await waitFor(() => expect(sends()).toBe(2));
    expect(field()).toHaveValue(FIRST);
    await act(async () => held[1]!.accept());
    expect(field()).toHaveValue(FIRST);
  });

  it('leaves the failed one to a quit’s question until it is back', async () => {
    const { answer } = await refuseWhileTheListIsRead();
    expect(unsavedDrafts()).toMatchObject([{ kind: 'prompt', name: 'Ogród' }]);
    await answer();
    expect(field()).toHaveValue(FIRST);
    expect(unsavedDrafts()).toHaveLength(1);
  });

  it('is not sent into another notebook that was opened meanwhile', async () => {
    const { sends, answer } = await refuseWhileTheListIsRead();
    const notebook = state().vaultPath;
    type(SECOND);
    pressSend();
    openNotebook(NOTEBOOK_B);
    await answer();
    expect(sends()).toBe(1);
    openNotebook(notebook);
    act(() => useAppStore.setState({ activeThreadId: GARDEN.id }));
    expect(field()).toHaveValue(`${FIRST}\n\n${SECOND}`);
  });

  it('brings nothing back when the thread is deleted while the list is read', async () => {
    const { answer } = await refuseWhileTheListIsRead();
    await act(() => state().deleteAgentThread(GARDEN.id));
    await answer();
    expect(unsavedDrafts()).toEqual([]);
  });
});

describe('threads being started at once', () => {
  const newThread = () => fireEvent.click(screen.getByTestId('agents-new-note-thread-btn'));
  const threadOf = (project: string) => state().agentThreads.find((th) => th.project === project)!;

  it('each take the text of their own project', async () => {
    const { send } = await bootstrap([]);
    const held = holdSends(send);
    openView();
    filter('Alfa');
    type(FIRST);
    newThread();
    filter('Beta');
    type(SECOND);
    newThread();
    await waitFor(() => expect(held).toHaveLength(2));
    await act(async () => held[0]!.accept());
    expect(field()).toHaveValue(SECOND);
    filter('Alfa');
    expect(field()).toHaveValue(FIRST);
    await act(async () => held[1]!.accept());
    filter('Beta');
    await waitFor(() => expect(threadOf('Beta')).toBeDefined());
    expect(field()).toHaveValue(SECOND);
  });

  it('take their text also where the shell files a thread under another name', async () => {
    const { send } = await bootstrap([]);
    send.filedAs = 'notatki-zapisane';
    openView();
    type(FIRST);
    newThread();
    await waitFor(() => expect(state().agentThreads).toHaveLength(1));
    await waitFor(() => expect(field()).toHaveValue(FIRST));
    await act(() => state().deleteAgentThread(state().agentThreads[0]!.id));
    expect(field()).toHaveValue('');
  });

  it('leave their text out of a thread that comes from elsewhere meanwhile', async () => {
    const { send, list } = await bootstrap([]);
    const held = holdSends(send);
    openView();
    type(FIRST);
    newThread();
    await waitFor(() => expect(held).toHaveLength(1));
    // Written on the command line, and the first of the notebook: the list has it, nobody opened it.
    const foreign = { ...makeThread('thread-obcy', 'Z wiersza poleceń'), project: 'Notes' };
    list.push(foreign);
    act(() => useAppStore.setState({ agentThreads: [foreign] }));
    expect(field()).toHaveValue(FIRST);
    await act(async () => held[0]!.accept());
    await waitFor(() => expect(state().agentThreads).toHaveLength(2));
    expect(state().activeThreadId).not.toBe(foreign.id);
    expect(field()).toHaveValue(FIRST);
  });

  it('leave a thread open that was opened meanwhile', async () => {
    const { send } = await bootstrap([GARDEN, HOUSE]);
    const held = holdSends(send);
    openView();
    newThread();
    await waitFor(() => expect(held).toHaveLength(1));
    await select(HOUSE.id);
    type(SECOND);
    await act(async () => held[0]!.accept());
    await waitFor(() => expect(state().agentThreads).toHaveLength(3));
    expect(state().activeThreadId).toBe(HOUSE.id);
    expect(field()).toHaveValue(SECOND);
  });

  it('leave the text of all projects to the start it was written for', async () => {
    const { send } = await bootstrap([]);
    const held = holdSends(send);
    openView();
    type(FIRST);
    newThread();
    filter('Beta');
    newThread();
    await waitFor(() => expect(held).toHaveLength(2));
    await act(async () => held[1]!.accept());
    await waitFor(() => expect(threadOf('Beta')).toBeDefined());
    expect(field()).toHaveValue('');
    await act(async () => held[0]!.accept());
    filter(null);
    await select(threadOf('Notes').id);
    expect(field()).toHaveValue(FIRST);
  });
});

describe('the start field of each project', () => {
  it('is that project’s own, and is named with it', async () => {
    await bootstrap([]);
    openView();
    filter('Alfa');
    type(FIRST);
    filter('Beta');
    expect(field()).toHaveValue('');
    type(SECOND);
    filter('Alfa');
    expect(field()).toHaveValue(FIRST);
    const { lines, question, leave } = await askToLeave();
    expect(lines).toEqual([
      'Your message for a new thread in “Alfa” is not sent.',
      'Your message for a new thread in “Beta” is not sent.',
    ]);
    fireEvent.click(within(question).getByRole('button', { name: 'Keep editing' }));
    await leave;
  });

  it('gives nothing to a new thread of another project', async () => {
    await bootstrap([GARDEN]);
    openView();
    filter('Alfa');
    type(FIRST);
    filter(null);
    fireEvent.click(screen.getByTestId('agents-new-note-thread-btn'));
    await waitFor(() => expect(state().agentThreads).toHaveLength(2));
    expect(field()).toHaveValue('');
    filter('Alfa');
    expect(field()).toHaveValue(FIRST);
  });

  it('gives its text to a new thread of the same project', async () => {
    await bootstrap([GARDEN]);
    openView();
    filter('Alfa');
    type(FIRST);
    fireEvent.click(screen.getByTestId('agents-new-note-thread-btn'));
    await waitFor(() => expect(state().agentThreads).toHaveLength(2));
    expect(field()).toHaveValue(FIRST);
    await act(() => state().deleteAgentThread(state().activeThreadId!));
    expect(field()).toHaveValue('');
  });
});

describe('a thread renamed after its message was written', () => {
  it('is named by its new title also from another notebook', async () => {
    await bootstrap([GARDEN]);
    openView();
    type(FIRST);
    await act(() => state().renameAgentThread(GARDEN.id, 'Żywopłot'));
    cleanup();
    openNotebook(NOTEBOOK_B);
    render(<UnsavedSourceQuestion />);
    const { lines } = await askToLeave();
    expect(lines[0]).toContain('“Żywopłot”');
  });
});

describe('a refused message of a renamed thread', () => {
  it('goes back under the title the thread has now', async () => {
    const { send } = await bootstrap([GARDEN]);
    const held = holdSends(send);
    openView();
    type(FIRST);
    pressSend();
    await waitFor(() => expect(held).toHaveLength(1));
    await act(() => state().renameAgentThread(GARDEN.id, 'Żywopłot'));
    openNotebook(NOTEBOOK_B);
    await act(async () => held[0]!.refuse());
    expect(unsavedDrafts().map(({ name }) => name)).toEqual(['Żywopłot']);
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

  /** The mock's `tasks.add` waits for the test. */
  async function holdAdds() {
    const { calls } = await bootstrap([]);
    const { client } = state();
    const held: Array<() => void> = [];
    const addTask = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          held.push(resolve);
          unanswered.push(resolve);
        }),
    ) as unknown as ReturnType<typeof state>['addTask'];
    useAppStore.setState({ client, addTask });
    const submit = () => fireEvent.submit(input().closest('form')!);
    return { held, addTask, submit, calls };
  }

  it('is added once, however often Enter is pressed, also from a view opened again', async () => {
    const { addTask, submit } = await holdAdds();
    openTasks();
    fireEvent.change(input(), { target: { value: FIRST } });
    submit();
    submit();
    cleanup();
    openTasks();
    submit();
    expect(addTask).toHaveBeenCalledTimes(1);
  });

  it('is not asked about when it is added while the quit waits', async () => {
    const { held, submit } = await holdAdds();
    openTasks();
    fireEvent.change(input(), { target: { value: FIRST } });
    submit();
    let left: boolean | undefined;
    act(() => void leaveWindow().then((leave) => (left = leave)));
    await expectStillWaiting(() => left);
    await act(async () => held[0]!());
    await waitFor(() => expect(left).toBe(true));
  });

  it('is written before the app locks', async () => {
    const { held, submit, calls } = await holdAdds();
    openTasks();
    fireEvent.change(input(), { target: { value: FIRST } });
    submit();
    act(() => void state().lockVault());
    await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
    expect(calls).not.toContain('lock.lock');
    await act(async () => held[0]!());
    await waitFor(() => expect(calls).toContain('lock.lock'));
  });

  it('leaves today chosen when the view was left while it was added', async () => {
    const { held, submit } = await holdAdds();
    openTasks();
    fireEvent.click(day('Today'));
    fireEvent.change(input(), { target: { value: FIRST } });
    submit();
    cleanup();
    await act(async () => held[0]!());
    openTasks();
    expect(input()).toHaveValue('');
    expect(day('Today')).toBeInTheDocument();
  });

  it('leaves today chosen in a notebook that was left while it was added', async () => {
    const { held, submit } = await holdAdds();
    const notebook = state().vaultPath;
    openTasks();
    fireEvent.click(day('Today'));
    fireEvent.change(input(), { target: { value: FIRST } });
    submit();
    openNotebook(NOTEBOOK_B);
    await act(async () => held[0]!());
    openNotebook(notebook);
    expect(input()).toHaveValue('');
    expect(day('Today')).toBeInTheDocument();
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

describe('what is written and not sent', () => {
  it.each([
    ['scratch', 'agents-new-scratch-thread-btn'],
    ['project', 'agents-empty-new-project-thread-btn'],
  ])('the text of the start field goes into a thread started with the %s button', async (_name, button) => {
    await bootstrap([]);
    openView();
    type(FIRST);
    fireEvent.click(await screen.findByTestId(button));
    await waitFor(() => expect(state().agentThreads).toHaveLength(1));
    await waitFor(() => expect(field()).toHaveValue(FIRST));
    expect(unsavedDrafts()).toHaveLength(1);
    expect(unsavedDrafts()[0]).toMatchObject({ kind: 'prompt' });
  });

  it('the second of two messages is asked about while it is on its way', async () => {
    const { send, sends } = await bootstrap([GARDEN]);
    const held = holdSends(send);
    openView();
    type(FIRST);
    pressSend();
    await waitFor(() => expect(held).toHaveLength(1));
    type(SECOND);
    pressSend();
    await act(async () => held[0]!.accept());
    await waitFor(() => expect(sends()).toBe(2));
    expect(unsavedDrafts()).toHaveLength(1);
    const { lines, question } = await askToLeave();
    expect(lines).toEqual(['Your message in the thread “Ogród” is not sent.']);
    fireEvent.click(within(question).getByRole('button', { name: 'Keep editing' }));
  });

  it('what was written in a notebook goes when that is deleted', async () => {
    await bootstrap([GARDEN]);
    openView();
    type(FIRST);
    const { vaultPath } = state();
    updateNewTaskDraft(vaultPath, () => ({ text: SECOND, due: 'tomorrow', reminder: '09:00' }));
    expect(unsavedDrafts()).toHaveLength(2);
    act(() => forgetNotebookSessionDrafts(vaultPath));
    expect(unsavedDrafts()).toEqual([]);
    expect(field()).toHaveValue('');
    expect(getNewTaskDraft(vaultPath)).toEqual({ text: '', due: 'today', reminder: null });
  });

  it('a reminder is not kept for the next task', async () => {
    await bootstrap([]);
    const addTask = vi.fn(async () => {}) as unknown as ReturnType<typeof state>['addTask'];
    useAppStore.setState({ addTask });
    render(<TasksView />);
    const { vaultPath } = state();
    act(() => updateNewTaskDraft(vaultPath, () => ({ text: FIRST, reminder: '09:00' })));
    const input = () => screen.getByRole<HTMLInputElement>('textbox', { name: 'Add a task…' });
    expect(input()).toHaveValue(FIRST);
    fireEvent.submit(input().closest('form')!);
    await waitFor(() => expect(input()).toHaveValue(''));
    expect(getNewTaskDraft(vaultPath).reminder).toBeNull();
  });

  it('a refused text is kept when the list of threads cannot be read', async () => {
    const { send, listing } = await bootstrap([GARDEN, HOUSE]);
    const held = holdSends(send);
    openView();
    type(FIRST);
    pressSend();
    await waitFor(() => expect(held).toHaveLength(1));
    const threads = state().agentThreads;
    act(() => useAppStore.setState({ agentThreads: [] }));
    listing.next = () => Promise.reject(new RpcCallError('Dysk śpi', 'io_error'));
    await act(async () => held[0]!.refuse());
    listing.next = null;
    act(() => useAppStore.setState({ agentThreads: threads, activeThreadId: GARDEN.id }));
    await waitFor(() => expect(field()).toHaveValue(FIRST));
  });

  it('a refused text is kept when the list that is read is another notebook’s', async () => {
    const { send, listing, list } = await bootstrap([GARDEN, HOUSE]);
    const held = holdSends(send);
    openView();
    type(FIRST);
    pressSend();
    await waitFor(() => expect(held).toHaveLength(1));
    const notebook = state().vaultPath;
    const threads = state().agentThreads;
    act(() => useAppStore.setState({ agentThreads: [] }));
    // The shell answers for the notebook that is open when the call arrives: one without threads.
    const all = list.splice(0);
    let answer!: () => void;
    listing.next = () => new Promise<void>((resolve) => { answer = resolve; unanswered.push(resolve); });
    await act(async () => held[0]!.refuse());
    await waitFor(() => expect(answer).toBeDefined());
    openNotebook(NOTEBOOK_B);
    await act(async () => answer());
    listing.next = null;
    list.push(...all);
    openNotebook(notebook);
    act(() => useAppStore.setState({ agentThreads: threads, activeThreadId: GARDEN.id }));
    await waitFor(() => expect(field()).toHaveValue(FIRST));
  });
});
