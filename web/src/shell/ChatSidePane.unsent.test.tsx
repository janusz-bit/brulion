// The chat beside the page writes to the same threads as Agents: what is typed there and not sent is
// the thread's, over closing the pane, and its messages go the same way.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { loadLanguage } from '@/i18n';
import { leaveWindow, useAppStore } from '@/store/appStore';
import {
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
    expect(field()).toHaveValue('');
    expect(state().toasts.map(({ message }) => message)).toContain('Żółw odmawia');
    select(GARDEN.id);
    expect(field()).toHaveValue(TYPED);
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

  it('leaves the pane with the thread that was opened in Agents meanwhile', async () => {
    const { accept } = await start([GARDEN, HOUSE]);
    type(TYPED);
    await send();
    select(HOUSE.id);
    type(OTHER);
    await accept(0, GARDEN.id);
    expect(field()).toHaveValue(OTHER);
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
