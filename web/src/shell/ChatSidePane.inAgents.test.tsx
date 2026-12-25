// A new chat of the pane beside the page and Agents: “Open in Agents” while its first message is on
// its way, the start field that is written in meanwhile, and several chats that were refused.
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { loadLanguage } from '@/i18n';
import { useAppStore } from '@/store/appStore';
import {
  makeThread,
  startDesktopAgents,
  stopDesktopAgents,
  type DesktopAgents,
} from '@/test/desktopAgents';
import { AgentsView } from '@/views/AgentsView';
import { ChatSidePane } from './ChatSidePane';
import { clearAllSessionDrafts } from './sessionDrafts';
import { UnsavedSourceQuestion } from './UnsavedSourceQuestion';

const GARDEN = makeThread('thread-ogrod', 'Ogród');
const HOUSE = makeThread('thread-dom', 'Dom');
const ASK = 'Zażółć gęślą jaźń: streść stronę';
const HALF = 'Nie ruszaj notatek z ogro';
const state = useAppStore.getState;
let desktop: DesktopAgents | null = null;

function Shell() {
  const isPaneOpen = useAppStore((s) => s.chatSidePaneOpen);
  const destination = useAppStore((s) => s.activeDestination);
  return (
    <>
      {destination === 'agents' ? <AgentsView /> : <p data-testid="note">a note</p>}
      {isPaneOpen ? <ChatSidePane /> : null}
      <UnsavedSourceQuestion />
    </>
  );
}

async function start(...params: Parameters<typeof startDesktopAgents>): Promise<DesktopAgents> {
  desktop = await startDesktopAgents(...params);
  render(<Shell />);
  await beat();
  return desktop;
}
const beat = (ms = 0) => act(() => new Promise((resolve) => setTimeout(resolve, ms)));
const openPane = () => act(() => state().setChatSidePaneOpen(true));
const closePane = () => fireEvent.click(screen.getByTestId('chat-pane-close'));
const pane = () => screen.getByTestId<HTMLTextAreaElement>('chat-pane-input');
const typePane = (value: string) => fireEvent.change(pane(), { target: { value } });
const newChat = () => fireEvent.click(screen.getByTestId('chat-pane-new'));
async function sendPane() {
  fireEvent.keyDown(pane(), { key: 'Enter' });
  await beat(5);
}
const agents = () => screen.getByTestId<HTMLTextAreaElement>('chat-composer-input');
const typeAgents = (value: string) => fireEvent.change(agents(), { target: { value } });
const goToAgents = async () => {
  await act(() => state().navigate({ destination: 'agents' }));
  await beat(5);
};
const goToNote = async () => {
  await act(() => state().navigate({ destination: 'journal' }));
  await beat(5);
};
const log = () => JSON.stringify(screen.getByTestId('chat-pane-log').textContent);
const listed = (id: string, text: string) =>
  makeThread(id, text, { messages: [{ id: `${id}-u`, role: 'user', text, timestamp: '10:00' }] });
const answered = () => act(() => useAppStore.setState({ activeAiStream: null }));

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

const openInAgents = async () => {
  fireEvent.click(screen.getByTestId('chat-pane-open-agents'));
  await beat(5);
};
const taken = async (d: DesktopAgents) => {
  d.list.unshift(listed('thread-pane', ASK));
  await d.accept(0, 'thread-pane');
  await beat(5);
};
async function onItsWay(...params: Parameters<typeof start>) {
  const d = await start(...params);
  openPane();
  newChat();
  typePane(ASK);
  await sendPane();
  return d;
}

describe('a new chat of the pane', () => {
  it('Agents shows that chat once the agent has it', async () => {
    const { accept, list } = await start([HOUSE, GARDEN]);
    openPane();
    newChat();
    typePane(ASK);
    await sendPane();
    fireEvent.click(screen.getByTestId('chat-pane-open-agents'));
    await beat(5);
    list.unshift(listed('thread-pane', ASK));
    await accept(0, 'thread-pane');
    await beat(5);
    expect(state().activeThreadId).toBe('thread-pane');
  });
  it('a text in it is shown after a chat of the pane was closed', async () => {
    const { accept, list } = await start([]);
    await goToAgents();
    typeAgents(HALF);
    await goToNote();
    openPane();
    typePane(ASK);
    await sendPane();
    list.unshift(listed('thread-pane', ASK));
    await accept(0, 'thread-pane');
    answered();
    closePane();
    await goToAgents();
    expect(agents()).toHaveValue(HALF);
  });

  it('“+” leads to it', async () => {
    const { held } = await start([HOUSE]);
    openPane();
    newChat();
    typePane(ASK);
    await sendPane();
    newChat();
    typePane(HALF);
    await act(async () => held.acp_thread_send![0]!.reject(new Error('Żółw odmawia')));
    await beat(5);
    const seen = [pane().value];
    for (let i = 0; i < 3; i += 1) {
      newChat();
      seen.push(pane().value);
    }
    closePane();
    openPane();
    seen.push(pane().value);
    expect(seen).toContain(ASK);
  });

  it('shows that chat when it is opened again beside the page', async () => {
    const { accept, list } = await start([HOUSE, GARDEN]);
    openPane();
    newChat();
    typePane(ASK);
    await sendPane();
    closePane();
    await goToAgents();
    list.unshift(listed('thread-pane', ASK));
    await accept(0, 'thread-pane');
    answered();
    await goToNote();
    openPane();
    typePane('A tytuł?');
    await sendPane();
    const last = desktop!.held.acp_thread_send!.at(-1)!.args;
    expect(last.threadId).toBe('thread-pane');
  });

  it('with a project chosen before, and a slow way out of the page', async () => {
    const d = await onItsWay([HOUSE, GARDEN]);
    act(() => state().setActiveProjectFilter('Notes'));
    const real = state().navigate;
    act(() => useAppStore.setState({ navigate: async (...args: Parameters<typeof real>) => {
      await new Promise((resolve) => setTimeout(resolve, 20));
      await real(...args);
    } } as never));
    fireEvent.click(screen.getByTestId('chat-pane-open-agents'));
    await beat(60);
    act(() => useAppStore.setState({ navigate: real } as never));
    await taken(d);
    expect(state().activeThreadId).toBe('thread-pane');
  });

  it('pressed on a chat that is not sent: sent later beside Agents and closed, it opens nothing there', async () => {
    const d = await start([HOUSE, GARDEN]);
    openPane();
    newChat();
    typePane(ASK);
    await openInAgents();
    openPane();
    await sendPane();
    closePane();
    await taken(d);
    expect(state().activeThreadId).toBe(HOUSE.id);
    openPane();
    expect(log()).toContain(ASK);
  });

  it('no thread at all, and the start field of Agents written in meanwhile', async () => {
    const d = await onItsWay([], { active: null as never });
    await openInAgents();
    typeAgents(HALF);
    await taken(d);
    expect(agents()).toHaveValue(HALF);
  });

  it('each is reached with “+”', async () => {
    const { held } = await start([HOUSE]);
    openPane();
    const texts = ['Pierwszy czat ąę', 'Drugi czat źż', 'Trzeci czat ół'];
    for (const [at, text] of texts.entries()) {
      newChat();
      typePane(text);
      if (at < 2) await sendPane();
    }
    for (const at of [0, 1]) await act(async () => held.acp_thread_send![at]!.reject(new Error('Żółw odmawia')));
    await beat(5);
    const seen = [pane().value];
    for (let i = 0; i < 3; i += 1) {
      newChat();
      seen.push(pane().value);
    }
    expect(new Set(seen)).toEqual(new Set(texts));
    expect(seen.at(-1)).toBe(seen[0]);
  });

  it('does not come over the thread that Agents shows for want of a chosen one, once written to', async () => {
    const d = await onItsWay([HOUSE, GARDEN], { active: null as never });
    await openInAgents();
    typeAgents(HALF);
    await taken(d);
    expect(agents()).toHaveValue(HALF);
    expect(state().activeThreadId).toBe(HOUSE.id);
  });

  it.each([
    { what: 'opened', meanwhile: () => act(() => state().selectAgentThread(GARDEN.id)), shown: GARDEN },
    { what: 'written to', meanwhile: () => typeAgents(HALF), shown: HOUSE },
  ])('does not come over a thread $what in Agents meanwhile', async ({ meanwhile, shown }) => {
    const d = await onItsWay([HOUSE, GARDEN]);
    await openInAgents();
    meanwhile();
    await taken(d);
    expect(state().activeThreadId).toBe(shown.id);
  });

  it('sent again after a refusal opens nothing in Agents that was asked for the first time', async () => {
    const d = await onItsWay([HOUSE, GARDEN]);
    await openInAgents();
    await act(async () => d.held.acp_thread_send![0]!.reject(new Error('Żółw odmawia')));
    await beat(5);
    openPane();
    expect(pane()).toHaveValue(ASK);
    await sendPane();
    closePane();
    d.list.unshift(listed('thread-pane', ASK));
    await d.accept(1, 'thread-pane');
    await beat(5);
    expect(state().activeThreadId).toBe(HOUSE.id);
  });
});
