// The chat beside the page writes to the same threads as Agents: what is typed there and not sent is
// the thread's, over closing the pane, and its messages go the same way.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { loadLanguage } from '@/i18n';
import { leaveWindow, useAppStore } from '@/store/appStore';
import {
  AI_ANSWER,
  makeThread,
  startDesktopAgents,
  stopDesktopAgents,
  type DesktopAgents,
} from '@/test/desktopAgents';
import { AgentsView } from '@/views/AgentsView';
import { ChatSidePane } from './ChatSidePane';
import { clearAllSessionDrafts, unsavedDrafts } from './sessionDrafts';
import { UnsavedSourceQuestion } from './UnsavedSourceQuestion';

const TYPED = 'Zażółć gęślą jaźń: streść stronę';
const OTHER = 'Źdźbło w oku ćmy — policz';
const GARDEN = makeThread('thread-ogrod', 'Ogród');
const HOUSE = makeThread('thread-dom', 'Dom', { project: 'brulion', mode: 'build' });

const state = useAppStore.getState;
let desktop: DesktopAgents | null = null;

async function start(...params: Parameters<typeof startDesktopAgents>): Promise<DesktopAgents> {
  desktop = await startDesktopAgents(...params);
  act(() => state().setChatSidePaneOpen(true));
  showPane();
  await beat();
  return desktop;
}

/** As the shell of the app has it: there only while it is open. */
function Pane() {
  return useAppStore((s) => s.chatSidePaneOpen) ? <ChatSidePane /> : null;
}
const showPane = () =>
  render(
    <>
      <Pane />
      <UnsavedSourceQuestion />
    </>,
  );
const beat = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));
const field = () => screen.getByTestId<HTMLTextAreaElement>('chat-pane-input');
const type = (value: string) => fireEvent.change(field(), { target: { value } });
const select = (id: string) => act(() => state().selectAgentThread(id));
const newChat = () => fireEvent.click(screen.getByTestId('chat-pane-new'));
async function send() {
  fireEvent.click(within(screen.getByTestId('chat-pane')).getByTestId('chat-send'));
  await beat();
}
const said = (id: string, text: string) =>
  makeThread(id, text, { messages: [{ id: `${id}-u`, role: 'user', text, timestamp: '10:00' }] });
const sent = (n: number) => desktop!.held.acp_thread_send![n]!.args;

beforeEach(async () => {
  window.localStorage.clear();
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  await loadLanguage('en');
});

afterEach(async () => {
  cleanup();
  await stopDesktopAgents(desktop);
  desktop = null;
  act(() => useAppStore.setState({ chatSidePaneOpen: false, chatPaneThreadId: null }));
  clearAllSessionDrafts();
});

describe('what is typed in the chat beside the page', () => {
  it('is there after Escape and another opening, and is the text of the same thread in Agents', async () => {
    await start([GARDEN, HOUSE]);
    type(TYPED);
    fireEvent.keyDown(field(), { key: 'Escape' });
    expect(screen.queryByTestId('chat-pane')).toBeNull();
    act(() => state().setChatSidePaneOpen(true));
    expect(field()).toHaveValue(TYPED);

    cleanup();
    render(<AgentsView />);
    expect(screen.getByTestId('chat-composer-input')).toHaveValue(TYPED);
    fireEvent.change(screen.getByTestId('chat-composer-input'), { target: { value: OTHER } });
    cleanup();
    showPane();
    expect(field()).toHaveValue(OTHER);
  });

  it('is each thread’s own, and a new chat’s', async () => {
    await start([GARDEN, HOUSE]);
    type(TYPED);
    select(HOUSE.id);
    expect(field()).toHaveValue('');
    type(OTHER);
    newChat();
    expect(field()).toHaveValue('');
    type('Nowa rozmowa');
    expect(unsavedDrafts().map(({ kind, threadId }) => [kind, threadId])).toEqual([
      ['prompt', GARDEN.id],
      ['prompt', HOUSE.id],
      ['newPrompt', undefined],
    ]);
  });

  it('is there in a new chat after another opening, and that is one until it has a thread', async () => {
    const { accept } = await start([GARDEN]);
    newChat();
    type(TYPED);
    fireEvent.keyDown(field(), { key: 'Escape' });
    act(() => state().setChatSidePaneOpen(true));
    expect(field()).toHaveValue(TYPED);
    await send();
    expect(sent(0).threadId).toBeUndefined();
    await accept(0, 'thread-pane');
    expect(state().chatPaneThreadId).toBe('thread-pane');
    // Closed, it follows Agents again.
    fireEvent.click(screen.getByTestId('chat-pane-close'));
    act(() => state().setChatSidePaneOpen(true));
    select(GARDEN.id);
    type(OTHER);
    expect(unsavedDrafts()).toMatchObject([{ threadId: GARDEN.id }]);
  });

  it('is named once by a quit, also after the pane was closed', async () => {
    await start([GARDEN]);
    type(TYPED);
    fireEvent.click(screen.getByTestId('chat-pane-close'));
    act(() => void leaveWindow());
    const question = await screen.findByRole('alertdialog', { name: 'Unsaved changes' });
    expect(
      within(question)
        .getAllByTestId('unsaved-draft')
        .map((line) => line.textContent),
    ).toEqual(['Your message in the thread “Ogród” is not sent.']);
    await act(async () =>
      fireEvent.click(within(question).getByRole('button', { name: 'Keep editing' })),
    );
  });

  it('is shown to nobody behind the lock', async () => {
    await start([GARDEN]);
    type(TYPED);
    const { lockStatus } = state();
    act(() => useAppStore.setState({ lockStatus: { ...lockStatus, locked: true } }));
    expect(field()).toHaveValue('');
    act(() => useAppStore.setState({ lockStatus }));
    expect(field()).toHaveValue(TYPED);
  });

  it('leaves the thread that Agents shows beside it', async () => {
    await start([GARDEN], { active: null });
    render(<AgentsView />);
    fireEvent.change(screen.getByTestId('chat-composer-input'), { target: { value: OTHER } });
    newChat();
    type(TYPED);
    expect(screen.getByTestId('chat-composer-input')).toHaveValue(OTHER);
  });

  it('takes a dictated text once while Agents shows the same thread', async () => {
    await start([GARDEN]);
    render(<AgentsView />);
    act(
      () =>
        void window.dispatchEvent(
          new CustomEvent('brulion:dictation-insert', { detail: { text: TYPED, target: 'chat' } }),
        ),
    );
    expect(field()).toHaveValue(TYPED);
  });
});

describe('a message sent from the chat beside the page', () => {
  it('goes to the thread that is shown, which stays in its project', async () => {
    await start([GARDEN, HOUSE], { active: HOUSE.id });
    type(TYPED);
    await send();
    expect(field()).toHaveValue('');
    expect(sent(0)).toMatchObject({
      threadId: HOUSE.id,
      prompt: TYPED,
      project: 'brulion',
      mode: 'build',
    });
  });

  it('is back in its field when it is refused, and a quit waits for it until then', async () => {
    const { held } = await start([GARDEN, HOUSE]);
    type(TYPED);
    await send();
    expect(unsavedDrafts()).toMatchObject([{ kind: 'prompt', threadId: GARDEN.id }]);
    let left: boolean | undefined;
    act(() => void leaveWindow().then((leave) => (left = leave)));
    await beat();
    expect(left).toBeUndefined();
    expect(screen.queryByRole('alertdialog')).toBeNull();
    select(HOUSE.id);
    await act(async () => held.acp_thread_send![0]!.reject(new Error('Żółw odmawia')));
    expect(state().toasts.map(({ message }) => message)).toContain('Żółw odmawia');
    // (The pane stayed with its conversation; that of the thread open in Agents is untouched.)
    expect(field()).toHaveValue(TYPED);
    expect(unsavedDrafts()).toMatchObject([{ kind: 'prompt', threadId: GARDEN.id }]);
    fireEvent.click(await screen.findByTestId('unsaved-source-keep'));
    await waitFor(() => expect(left).toBe(false));
  });

  it('starts one thread, takes along what is typed on, and goes on in it', async () => {
    const { list, accept } = await start([GARDEN, HOUSE]);
    act(() => state().setActiveProjectFilter('brulion'));
    newChat();
    type(TYPED);
    await send();
    expect(sent(0).threadId).toBeUndefined();
    type(OTHER);
    // Another thread is opened in Agents while the agent starts.
    select(HOUSE.id);
    expect(field()).toHaveValue(OTHER);
    list.unshift(
      makeThread('thread-pane', TYPED, {
        messages: [{ id: 'p', role: 'user', text: TYPED, timestamp: '10:00' }],
      }),
    );
    await accept(0, 'thread-pane');
    expect(state().activeThreadId).toBe(HOUSE.id);
    expect(field()).toHaveValue(OTHER);
    act(() => useAppStore.setState({ activeAiStream: null }));
    await send();
    expect(sent(1)).toMatchObject({ threadId: 'thread-pane', prompt: OTHER });
  });

  it('stays with its conversation when another thread is opened in Agents meanwhile', async () => {
    const { accept } = await start([GARDEN, HOUSE]);
    type(TYPED);
    await send();
    select(HOUSE.id);
    type(OTHER);
    await accept(0, GARDEN.id);
    expect(field()).toHaveValue(OTHER);
    act(() => useAppStore.setState({ activeAiStream: null }));
    await send();
    await waitFor(() => expect(desktop!.held.acp_thread_send).toHaveLength(2));
    expect(sent(1).threadId).toBe(GARDEN.id);
  });

  it('gives the conversation it stayed with to Agents when it is closed beside a page', async () => {
    const { accept } = await start([GARDEN, HOUSE]);
    type(TYPED);
    await send();
    await accept(0, GARDEN.id);
    select(HOUSE.id);
    fireEvent.click(screen.getByTestId('chat-pane-close'));
    expect(state().activeThreadId).toBe(GARDEN.id);
    expect(state().chatPaneThreadId).toBeNull();
  });

  it('follows the thread opened in Agents until a message is sent from it', async () => {
    await start([GARDEN, HOUSE]);
    type(TYPED);
    select(HOUSE.id);
    expect(field()).toHaveValue('');
    type(OTHER);
    await send();
    expect(sent(0).threadId).toBe(HOUSE.id);
  });

  it('leaves the pane with a new chat that was begun meanwhile', async () => {
    const { accept } = await start([GARDEN]);
    type(TYPED);
    await send();
    newChat();
    type(OTHER);
    await accept(0, GARDEN.id);
    act(() => useAppStore.setState({ activeAiStream: null }));
    expect(field()).toHaveValue(OTHER);
    await send();
    await waitFor(() => expect(desktop!.held.acp_thread_send).toHaveLength(2));
    expect(sent(1).threadId).toBeUndefined();
  });

  it('waits behind the one before it, sent from Agents', async () => {
    const { accept } = await start([GARDEN]);
    cleanup();
    render(<AgentsView />);
    await beat();
    fireEvent.change(screen.getByTestId('chat-composer-input'), { target: { value: TYPED } });
    fireEvent.click(screen.getByTestId('chat-send'));
    await beat();
    cleanup();
    showPane();
    type(OTHER);
    await send();
    expect(desktop!.held.acp_thread_send).toHaveLength(1);
    await accept(0, GARDEN.id);
    await waitFor(() => expect(desktop!.held.acp_thread_send).toHaveLength(2));
    expect(sent(1)).toMatchObject({ threadId: GARDEN.id, prompt: OTHER, deliveryMode: 'queue' });
  });
});

describe('a new chat of the pane that is refused or not saved', () => {
  it('a second message of a new chat waits in its field while the first has no thread yet', async () => {
    const { list, accept } = await start([HOUSE]);
    newChat();
    type(TYPED);
    await send();
    type(OTHER);
    await send();
    list.unshift(said('thread-pane', TYPED));
    await accept(0, 'thread-pane');
    await beat();
    expect(desktop!.held.acp_thread_send!.map(({ args }) => [args.threadId, args.prompt])).toEqual([
      [undefined, TYPED],
    ]);
    expect(field()).toHaveValue(OTHER);
  });

  /** The built-in AI answers a new chat of the pane; `meanwhile`; the app is locked before the end. */
  async function lockedBeforeSaved(meanwhile: () => void) {
    const { hold, held } = await start([HOUSE], { agents: false, provider: 'anthropic' });
    hold('ai_send_message_stream');
    newChat();
    type(TYPED);
    await send();
    await waitFor(() => expect(held.ai_send_message_stream).toHaveLength(1));
    meanwhile();
    const { lockStatus } = state();
    act(() => useAppStore.setState({ lockStatus: { ...lockStatus, locked: true } }));
    await act(async () => held.ai_send_message_stream![0]!.resolve(AI_ANSWER));
    await beat();
    act(() => useAppStore.setState({ lockStatus }));
  }

  it('what was typed on in a new chat is back with its message', async () => {
    await lockedBeforeSaved(() => type(OTHER));
    expect(field()).toHaveValue(`${TYPED}\n\n${OTHER}`);
    expect(unsavedDrafts()).toMatchObject([{ kind: 'newPrompt' }]);
  });

  it('the pane stays with the chat that is being written by then', async () => {
    await lockedBeforeSaved(() => {
      newChat();
      type(OTHER);
    });
    expect(field()).toHaveValue(OTHER);
  });
});

describe('the chat beside the page and Agents, side by side', () => {
  const agents = () => screen.getByTestId<HTMLTextAreaElement>('chat-composer-input');
  const typeInAgents = (value: string) => fireEvent.change(agents(), { target: { value } });
  const sendFromAgents = () => {
    fireEvent.keyDown(agents(), { key: 'Enter' });
    return beat();
  };
  const log = () => screen.getByTestId('chat-pane-log');
  const answered = () => act(() => useAppStore.setState({ activeAiStream: null }));
  const HALF = 'Nie ruszaj notatek z ogro';

  async function sideBySide(...params: Parameters<typeof start>) {
    const started = await start(...params);
    render(<AgentsView />);
    await beat();
    return started;
  }

  it('a chat of the pane’s own opens nothing in Agents, at its start and later', async () => {
    const { list, accept } = await sideBySide([HOUSE, GARDEN]);
    newChat();
    type(TYPED);
    await send();
    list.unshift(said('thread-pane', TYPED));
    await accept(0, 'thread-pane');
    expect(state().activeThreadId).toBe(HOUSE.id);
    expect(log()).toHaveTextContent(TYPED);
    answered();
    type('A tytuł?');
    await send();
    await accept(1, 'thread-pane');
    expect(state().activeThreadId).toBe(HOUSE.id);
  });

  it('an answer to a question in the pane opens nothing in Agents', async () => {
    const { accept } = await sideBySide([HOUSE, GARDEN]);
    act(() => void state().answerAiQuestion(GARDEN.id, 'pytanie', { displayLabel: 'Żółty' }));
    await waitFor(() => expect(desktop!.held.acp_thread_send).toHaveLength(1));
    await accept(0, GARDEN.id);
    expect(state().activeThreadId).toBe(HOUSE.id);
  });

  it('the pane that follows Agents stays with the thread it is being written to', async () => {
    const { list, accept } = await sideBySide([GARDEN, HOUSE]);
    act(() => state().setActiveProjectFilter('Alfa'));
    typeInAgents(TYPED);
    await sendFromAgents();
    expect(log()).toHaveTextContent('Cześć');
    type(HALF);
    list.unshift(makeThread('nowy', TYPED, { project: 'Alfa' }));
    await accept(0, 'nowy');
    expect(field()).toHaveValue(HALF);
    expect(state().activeThreadId).toBe(GARDEN.id);
  });

  it('each new chat is one of its own, while the one before is on its way', async () => {
    const { list, accept } = await sideBySide([HOUSE]);
    newChat();
    type(TYPED);
    await send();
    type('i jeszcze to');
    newChat();
    expect(field()).toHaveValue('');
    type(OTHER);
    await send();
    expect(desktop!.held.acp_thread_send).toHaveLength(2);
    expect(sent(1)).toMatchObject({ prompt: OTHER });
    expect(sent(1).threadId).toBeUndefined();
    type(HALF);
    list.unshift(said('pierwszy', TYPED));
    await accept(0, 'pierwszy');
    expect(field()).toHaveValue(HALF);
    list.unshift(said('drugi', OTHER));
    await accept(1, 'drugi');
    expect(state().chatPaneThreadId).toBe('drugi');
    expect(field()).toHaveValue(HALF);
    act(() => state().setChatPaneThreadId('pierwszy'));
    expect(field()).toHaveValue('i jeszcze to');
  });

  it('a new chat that is written stays the new chat, also after a look at another thread', async () => {
    await start([HOUSE, GARDEN]);
    newChat();
    type(TYPED);
    newChat();
    expect(field()).toHaveValue(TYPED);
    act(() => state().setChatPaneThreadId(GARDEN.id));
    expect(field()).toHaveValue('');
    newChat();
    expect(field()).toHaveValue(TYPED);
  });

  it('a new chat written where there was no thread stays, also once Agents has one', async () => {
    const { list, tell } = await start([]);
    type(TYPED);
    list.unshift(GARDEN);
    await tell(GARDEN.id);
    select(GARDEN.id);
    expect(field()).toHaveValue(TYPED);
    expect(unsavedDrafts()).toMatchObject([{ kind: 'newPrompt' }]);
  });

  it('a new chat of another notebook is not this one’s', async () => {
    await start([HOUSE]);
    const { vaultPath } = state();
    newChat();
    type(TYPED);
    const here = state().chatPaneThreadId;
    act(() => useAppStore.setState({ vaultPath: '/home/jan/Drugi', chatPaneThreadId: null }));
    newChat();
    expect(field()).toHaveValue('');
    expect(state().chatPaneThreadId).not.toBe(here);
    act(() => useAppStore.setState({ vaultPath, chatPaneThreadId: null }));
    newChat();
    expect(field()).toHaveValue(TYPED);
  });

  it('a thread made in Agents takes nothing of the pane', async () => {
    await sideBySide([HOUSE]);
    newChat();
    type(TYPED);
    fireEvent.click(screen.getByTestId('agents-new-note-thread-btn'));
    // (The mock's shell has made it, and opens it.)
    await waitFor(() => expect(state().activeThreadId).not.toBe(HOUSE.id));
    expect(agents()).toHaveValue('');
    expect(field()).toHaveValue(TYPED);
  });

  it('a chat the built-in AI answers stays there when a thread is made in Agents', async () => {
    const { hold, held } = await sideBySide([HOUSE], { agents: false, provider: 'anthropic' });
    hold('ai_send_message_stream');
    newChat();
    type(TYPED);
    await send();
    await waitFor(() => expect(held.ai_send_message_stream).toHaveLength(1));
    type(HALF);
    fireEvent.click(screen.getByTestId('agents-new-note-thread-btn'));
    await waitFor(() => expect(state().activeThreadId).not.toBe(HOUSE.id));
    expect(log()).toHaveTextContent(TYPED);
    expect(field()).toHaveValue(HALF);
  });

  it('a new chat beside a page named like a project takes nothing that waits for that project', async () => {
    const { list, accept } = await sideBySide([HOUSE]);
    act(() => state().setActiveProjectFilter('Żółw'));
    typeInAgents(HALF);
    act(() => useAppStore.setState({ activePage: { title: 'Żółw' } as never }));
    newChat();
    type(TYPED);
    await send();
    expect(sent(0)).toMatchObject({ prompt: TYPED });
    list.unshift(said('thread-pane', TYPED));
    await accept(0, 'thread-pane');
    expect(field()).toHaveValue('');
    expect(agents()).toHaveValue(HALF);
  });

  it('follows Agents again after a new chat nothing was written in', async () => {
    await start([HOUSE, GARDEN]);
    newChat();
    type(TYPED);
    type('');
    fireEvent.click(screen.getByTestId('chat-pane-close'));
    select(GARDEN.id);
    act(() => state().setChatSidePaneOpen(true));
    type(OTHER);
    expect(unsavedDrafts()).toMatchObject([{ threadId: GARDEN.id }]);
  });

  it.each(['before', 'after'])(
    'shows its chat again beside a page, closed %s it became a thread, until another one is opened',
    async (when) => {
      const { list, accept } = await start([HOUSE, GARDEN]);
      const close = () => fireEvent.click(screen.getByTestId('chat-pane-close'));
      newChat();
      type(TYPED);
      await send();
      if (when === 'before') close();
      list.unshift(said('thread-pane', TYPED));
      await accept(0, 'thread-pane');
      if (when === 'after') close();
      act(() => state().setChatSidePaneOpen(true));
      expect(log()).toHaveTextContent(TYPED);
      expect(state().activeThreadId).toBe('thread-pane');
      select(GARDEN.id);
      type(OTHER);
      expect(unsavedDrafts()).toMatchObject([{ threadId: GARDEN.id }]);
    },
  );

  it('shows its chat again and leaves a thread open in Agents that is written to', async () => {
    const { list, accept } = await start([HOUSE]);
    type(HALF);
    newChat();
    type(TYPED);
    await send();
    list.unshift(said('thread-pane', TYPED));
    await accept(0, 'thread-pane');
    fireEvent.click(screen.getByTestId('chat-pane-close'));
    expect(state().activeThreadId).toBe(HOUSE.id);
    act(() => state().setChatSidePaneOpen(true));
    expect(log()).toHaveTextContent(TYPED);
  });

  it('follows Agents again when the thread it had chosen was deleted', async () => {
    await start([HOUSE, GARDEN]);
    act(() => state().setChatPaneThreadId(GARDEN.id));
    await act(() => state().deleteAgentThread(GARDEN.id));
    fireEvent.click(screen.getByTestId('chat-pane-close'));
    expect(state().activeThreadId).toBe(HOUSE.id);
    act(() => state().setChatSidePaneOpen(true));
    expect(log()).toHaveTextContent('Cześć');
  });

  it('closed in Agents it changes nothing there', async () => {
    const { list, accept } = await sideBySide([HOUSE]);
    act(() => useAppStore.setState({ activeDestination: 'agents' }));
    newChat();
    type(TYPED);
    await send();
    list.unshift(said('thread-pane', TYPED));
    await accept(0, 'thread-pane');
    fireEvent.click(screen.getByTestId('chat-pane-close'));
    expect(state().activeThreadId).toBe(HOUSE.id);
    expect(state().chatPaneThreadId).toBeNull();
  });

  it('a new chat being written stays when an agent takes a message sent before it', async () => {
    const { accept } = await start([HOUSE]);
    newChat();
    type(TYPED);
    act(() => state().setChatPaneThreadId(null));
    type(OTHER);
    await send();
    newChat();
    expect(field()).toHaveValue(TYPED);
    await accept(0, HOUSE.id);
    expect(field()).toHaveValue(TYPED);
  });

  it.each([
    { what: 'deleted', change: () => state().deleteAgentThread(HOUSE.id) },
    { what: 'copied', change: () => state().forkAgentThread(HOUSE.id) },
    { what: 'read again', change: () => state().refreshCoreData() },
  ])('a new chat stays while the built-in AI answers it and threads are $what', async ({ change }) => {
    const { hold, held } = await start([GARDEN, HOUSE], { agents: false, provider: 'anthropic' });
    hold('ai_send_message_stream');
    newChat();
    type(TYPED);
    await send();
    await waitFor(() => expect(held.ai_send_message_stream).toHaveLength(1));
    type(OTHER);
    const id = state().chatPaneThreadId;
    // (Another one is answered since: the stream on the screen is that one's.)
    act(() => useAppStore.setState({ activeAiStream: null }));
    await act(async () => expect(await change()).not.toBeNull());
    expect(state().agentThreads.map((th) => th.id)).toContain(id);
    expect(state().chatPaneThreadId).toBe(id);
    expect(field()).toHaveValue(OTHER);
  });

  it('a thread deleted here is gone also while the built-in AI answers it', async () => {
    const { hold, held } = await start([GARDEN, HOUSE], { agents: false, provider: 'anthropic' });
    hold('ai_send_message_stream');
    type(TYPED);
    await send();
    await waitFor(() => expect(held.ai_send_message_stream).toHaveLength(1));
    await act(async () => void (await state().deleteAgentThread(GARDEN.id)));
    expect(state().agentThreads.map((th) => th.id)).toEqual([HOUSE.id]);
  });

  it('a thread deleted here is gone also when a newer list came before that of the deletion', async () => {
    const { hold, held, tell } = await start([GARDEN, HOUSE], { agents: false, provider: 'anthropic' });
    hold('ai_send_message_stream');
    type(TYPED);
    await send();
    await waitFor(() => expect(held.ai_send_message_stream).toHaveLength(1));
    const client = state().client!;
    const call = client.call.bind(client);
    let answer: (() => void) | null = null;
    client.call = (async (method: string, params: never) => {
      const res = await call(method as never, params);
      if (method === 'agents.list' && !answer) {
        await new Promise<void>((resolve) => (answer = resolve));
      }
      return res;
    }) as typeof client.call;
    let done!: Promise<boolean>;
    act(() => void (done = state().deleteAgentThread(GARDEN.id)));
    await waitFor(() => expect(answer).not.toBeNull());
    await tell(HOUSE.id);
    await act(async () => {
      answer!();
      await done;
    });
    expect(state().agentThreads.map((th) => th.id)).toEqual([HOUSE.id]);
  });

  it('a new chat that is written is in the pane again after another notebook', async () => {
    await start([GARDEN]);
    const { vaultPath } = state();
    newChat();
    type(TYPED);
    await act(async () => void (await state().openVault('/home/jan/Drugi')));
    await beat();
    expect(field()).toHaveValue('');
    await act(async () => void (await state().openVault(vaultPath)));
    await beat();
    expect(state().activeThreadId).toBe(GARDEN.id);
    expect(field()).toHaveValue(TYPED);
  });

  it('a new chat found again after another notebook is shown once it is a thread', async () => {
    const { list, accept } = await start([]);
    const { vaultPath } = state();
    type(TYPED);
    act(() => useAppStore.setState({ vaultPath: '/home/jan/Drugi', chatPaneThreadId: null }));
    act(() => useAppStore.setState({ vaultPath, chatPaneThreadId: null }));
    expect(field()).toHaveValue(TYPED);
    await send();
    list.unshift(said('nowy', TYPED));
    await accept(0, 'nowy');
    expect(log()).toHaveTextContent(TYPED);
  });

  it('the message of a new chat is back in the field that is shown after a lock', async () => {
    const { hold, held } = await start([HOUSE], { agents: false, provider: 'anthropic' });
    hold('ai_send_message_stream');
    newChat();
    type(TYPED);
    await send();
    await waitFor(() => expect(held.ai_send_message_stream).toHaveLength(1));
    const { lockStatus } = state();
    act(() => useAppStore.setState({ lockStatus: { ...lockStatus, locked: true } }));
    await act(async () => held.ai_send_message_stream![0]!.resolve(AI_ANSWER));
    await beat();
    act(() => useAppStore.setState({ lockStatus }));
    expect(field()).toHaveValue(TYPED);
  });

  it('a second chat for the built-in AI leaves the first one in Agents', async () => {
    const { hold, held, tell } = await sideBySide([HOUSE], {
      agents: false,
      provider: 'anthropic',
    });
    hold('ai_send_message_stream');
    act(() => state().setActiveProjectFilter('Alfa'));
    typeInAgents(TYPED);
    await sendFromAgents();
    await waitFor(() => expect(held.ai_send_message_stream).toHaveLength(1));
    typeInAgents(HALF);
    newChat();
    type(OTHER);
    await send();
    await waitFor(() => expect(held.ai_send_message_stream).toHaveLength(2));
    await tell(HOUSE.id);
    expect(state().agentThreads).toHaveLength(3);
    expect(agents()).toHaveValue(HALF);
  });

  it('says where the message goes', async () => {
    await start([HOUSE]);
    act(() => useAppStore.setState({ activePage: { title: 'Żółw' } as never }));
    expect(screen.getByTestId('chat-pane-context')).toHaveTextContent('Thread: Dom');
    expect(field()).toHaveAttribute('placeholder', 'Write to this thread…');
    newChat();
    expect(screen.getByTestId('chat-pane-context')).not.toHaveTextContent('Dom');
    expect(field()).toHaveAttribute('placeholder', 'Ask about this note…');
  });

  it.each(['working', 'waiting'] as const)(
    'a message to an agent that is %s waits for its turn',
    async (busy) => {
      await start([{ ...GARDEN, state: busy }]);
      type(TYPED);
      await send();
      expect(sent(0)).toMatchObject({ threadId: GARDEN.id, deliveryMode: 'queue' });
    },
  );

  it('“Open in Agents” opens the thread the pane shows', async () => {
    const { list, accept } = await start([HOUSE]);
    newChat();
    type(TYPED);
    await send();
    list.unshift(said('thread-pane', TYPED));
    await accept(0, 'thread-pane');
    fireEvent.click(screen.getByTestId('chat-pane-open-agents'));
    await waitFor(() => expect(state().activeThreadId).toBe('thread-pane'));
  });

  it('Escape in a new chat closes the pane, and an agent elsewhere goes on', async () => {
    const { accept } = await sideBySide([HOUSE]);
    typeInAgents(TYPED);
    await sendFromAgents();
    await accept(0, HOUSE.id);
    newChat();
    fireEvent.keyDown(field(), { key: 'Escape' });
    expect(screen.queryByTestId('chat-pane')).toBeNull();
    expect(state().activeAiStream).toMatchObject({ threadId: HOUSE.id });
    expect(state().activeAiStream?.status).not.toBe('stopped');
  });
});
