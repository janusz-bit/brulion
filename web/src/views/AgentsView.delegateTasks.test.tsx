// A task handed over from a thread while the one before it is still on its way: each dialog of
// “/delegate” keeps its own.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { loadLanguage } from '@/i18n';
import { clearAllSessionDrafts, unsavedDrafts } from '@/shell/sessionDrafts';
import { useAppStore } from '@/store/appStore';
import {
  makeThread,
  startDesktopAgents,
  stopDesktopAgents,
  type DesktopAgents,
} from '@/test/desktopAgents';
import { AgentsView } from './AgentsView';

const GARDEN = makeThread('thread-ogrod', 'Ogród');
const HOUSE = makeThread('thread-dom', 'Dom');
const CLAUDE = {
  id: 'claude',
  name: 'Claude Code',
  command: 'claude-agent-acp',
  args: [],
  installed: true,
  resolvedPath: '/usr/local/bin/claude-agent-acp',
  protocol: 'acp',
};

const state = useAppStore.getState;
let desktop: DesktopAgents | null = null;
const beat = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));
const field = () => screen.getByTestId<HTMLTextAreaElement>('chat-composer-input');
const task = () => screen.getByTestId<HTMLTextAreaElement>('acp-delegate-prompt-input');
const type = (value: string) => fireEvent.change(field(), { target: { value } });
const OLD = 'Zażółć gęślą jaźń: stare zadanie';
const NEW = 'Nowe zadanie: źdźbło w oku ćmy';
const DRAFT = 'Szkic, który tu już stał';
const typeTask = (value: string) => fireEvent.change(task(), { target: { value } });
const texts = () =>
  unsavedDrafts().map(({ kind, threadId, work }) => [
    kind,
    threadId,
    (work as { text: string }[]).map((w) => w.text).join('|'),
  ]);
async function send() {
  fireEvent.click(screen.getByTestId('chat-send'));
  await beat();
}
async function handOver() {
  fireEvent.click(screen.getByTestId('acp-delegate-submit-btn'));
  await beat();
}
const ok = (threadId: string) => ({
  routed: true,
  sessionId: `s-${threadId}`,
  threadId,
  agentId: 'claude',
  agentName: 'Claude Code',
});

async function start(threads = [GARDEN, HOUSE]) {
  desktop = await startDesktopAgents(threads, { installed: [CLAUDE] });
  desktop.hold('acp_thread_delegate');
  render(<AgentsView />);
  await beat();
  return desktop;
}
const reopenView = async () => {
  cleanup();
  render(<AgentsView />);
  await beat();
};

/** The first task is on its way, the view was left and opened again. */
async function oldOnItsWay() {
  const started = await start();
  type(`/delegate ${OLD}`);
  await send();
  await handOver();
  await waitFor(() => expect(started.held.acp_thread_delegate).toHaveLength(1));
  await reopenView();
  return started;
}

beforeEach(async () => {
  window.localStorage.clear();
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  await loadLanguage('en');
});
afterEach(async () => {
  cleanup();
  await stopDesktopAgents(desktop);
  desktop = null;
  clearAllSessionDrafts();
});

describe('two tasks handed over from one thread', () => {
  it('the first is accepted: the second task still counts for a quit', async () => {
    const { held, list } = await oldOnItsWay();
    fireEvent.click(screen.getByTestId('agents-delegate-btn'));
    typeTask(NEW);
    expect(texts()).toContainEqual(['prompt', GARDEN.id, NEW]);
    list.push(makeThread('dziecko', OLD));
    await act(async () => held.acp_thread_delegate![0]!.resolve(ok('dziecko')));
    await beat();
    expect(task()).toHaveValue(NEW);
    expect(texts()).toContainEqual(['prompt', GARDEN.id, NEW]);
  });

  it('the first is accepted, then the view is left: the second task is in the composer', async () => {
    const { held, list } = await oldOnItsWay();
    fireEvent.click(screen.getByTestId('agents-delegate-btn'));
    typeTask(NEW);
    list.push(makeThread('dziecko', OLD));
    await act(async () => held.acp_thread_delegate![0]!.resolve(ok('dziecko')));
    await beat();
    act(() => state().selectAgentThread(GARDEN.id));
    await reopenView();
    expect(field()).toHaveValue(NEW);
  });

  it('the first is refused: its own task comes back, the second stays in its dialog', async () => {
    const { held } = await oldOnItsWay();
    fireEvent.click(screen.getByTestId('agents-delegate-btn'));
    typeTask(NEW);
    await act(async () => held.acp_thread_delegate![0]!.reject(new Error('Żółw odmawia')));
    await beat();
    expect(task()).toHaveValue(NEW);
    expect(field()).toHaveValue(OLD);
  });

  it('the first is refused after the second dialog was only opened: its task comes back', async () => {
    const { held } = await oldOnItsWay();
    fireEvent.click(screen.getByTestId('agents-delegate-btn'));
    await act(async () => held.acp_thread_delegate![0]!.reject(new Error('Żółw odmawia')));
    await beat();
    expect(state().toasts.map(({ message }) => message)).toContain('Żółw odmawia');
    expect(texts()).toContainEqual(['prompt', GARDEN.id, OLD]);
  });

  it('the same with the second dialog closed again before the refusal', async () => {
    const { held } = await oldOnItsWay();
    fireEvent.click(screen.getByTestId('agents-delegate-btn'));
    fireEvent.click(screen.getByTestId('acp-delegate-cancel'));
    await act(async () => held.acp_thread_delegate![0]!.reject(new Error('Żółw odmawia')));
    await beat();
    expect(field()).toHaveValue(OLD);
  });

  it('a task of blanks leaves the draft as it is', async () => {
    await start();
    type(DRAFT);
    fireEvent.click(screen.getByTestId('agents-delegate-btn'));
    typeTask('  ');
    await reopenView();
    expect(field()).toHaveValue(DRAFT);
  });

  it('a thread deleted here takes the task handed over from it along', async () => {
    const { held } = await oldOnItsWay();
    await act(() => state().deleteAgentThread(GARDEN.id));
    expect(texts()).toEqual([]);
    await act(async () => held.acp_thread_delegate![0]!.reject(new Error('Żółw odmawia')));
    await beat();
    expect(texts()).toEqual([]);
  });
});
