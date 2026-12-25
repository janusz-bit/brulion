// A message on its way to an agent takes a while: the agent starts, the built-in AI answers. What is
// written meanwhile stays in its field, and the view stays with the thread that is written to.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { loadLanguage } from '@/i18n';
import type { RemoteHostStateDto } from '@/rpc';
import { sendsOnTheirWay } from '@/shell/draftFlush';
import { clearAllSessionDrafts, getPromptDraft, unsavedDrafts } from '@/shell/sessionDrafts';
import { leaveWindow, useAppStore } from '@/store/appStore';
import {
  AI_ANSWER,
  aiConfig,
  makeThread,
  startDesktopAgents,
  stopDesktopAgents,
  type DesktopAgents,
} from '@/test/desktopAgents';
import { AgentsView } from './AgentsView';

const FIRST = 'Zażółć gęślą jaźń: przejrzyj ogród';
const HALF = 'Nie ruszaj notatek z ogro';
const WHOLE = `${HALF}du`;
const GARDEN = makeThread('thread-ogrod', 'Ogród');
const HOUSE = makeThread('thread-dom', 'Dom');
const HOST: RemoteHostStateDto = {
  deviceId: 'dev_nixos',
  name: 'nixos',
  host: 'nixos.tail.ts.net',
  url: 'http://nixos.tail.ts.net:8790',
  online: true,
  appAvailable: true,
  features: ['chats', 'code', 'devices', 'terminal'],
  revision: 4,
  chats: [],
  agents: [{ id: 'acp:claude', name: 'Claude Code', running: 0 }],
  projects: [{ id: 'brulion', name: 'brulion', path: '/home/jan/brulion' }],
};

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

async function start(...params: Parameters<typeof startDesktopAgents>): Promise<DesktopAgents> {
  desktop = await startDesktopAgents(...params);
  render(<AgentsView />);
  await beat();
  return desktop;
}

const beat = (ms = 0) => act(() => new Promise((resolve) => setTimeout(resolve, ms)));
const field = () => screen.getByTestId<HTMLTextAreaElement>('chat-composer-input');
const type = (value: string) => fireEvent.change(field(), { target: { value } });
const typeOn = (more: string) => type(`${field().value}${more}`);
const select = (id: string) => act(() => state().selectAgentThread(id));
async function send() {
  fireEvent.click(screen.getByTestId('chat-send'));
  await beat();
}
async function held(cmd: string, count = 1) {
  await waitFor(() => expect(desktop!.held[cmd]).toHaveLength(count));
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

describe('the thread that is written to stays open', () => {
  const expectHouse = () => {
    expect(state().activeThreadId).toBe(HOUSE.id);
    expect(field()).toHaveValue(HALF);
  };

  it('while the agent of another one starts, and gets the whole of its text', async () => {
    const { held: calls, accept } = await start([GARDEN, HOUSE]);
    type(FIRST);
    await send();
    select(HOUSE.id);
    type(HALF);
    await accept(0, GARDEN.id);
    expectHouse();
    typeOn('du');
    act(() => useAppStore.setState({ activeAiStream: null }));
    await send();
    await held('acp_thread_send', 2);
    expect(calls.acp_thread_send![1]!.args).toMatchObject({ threadId: HOUSE.id, prompt: WHOLE });
  });

  it('while two messages to another one go one after the other', async () => {
    const { accept, held: calls } = await start([GARDEN, HOUSE]);
    type(FIRST);
    await send();
    type('Drugie do ogrodu');
    await send();
    select(HOUSE.id);
    type(HALF);
    await accept(0, GARDEN.id);
    expectHouse();
    await held('acp_thread_send', 2);
    expect(calls.acp_thread_send![1]!.args).toMatchObject({ deliveryMode: 'queue' });
    await accept(1, GARDEN.id);
    expectHouse();
  });

  it('while the built-in AI starts on another one, and when it is done', async () => {
    const { hold, held: calls } = await start([GARDEN, HOUSE], {
      agents: false,
      provider: 'anthropic',
    });
    hold('ai_get_config');
    hold('ai_send_message_stream');
    type(FIRST);
    await send();
    select(HOUSE.id);
    type(HALF);
    await held('ai_get_config');
    await act(async () => calls.ai_get_config![0]!.resolve(aiConfig('anthropic')));
    await held('ai_send_message_stream');
    expectHouse();
    await act(async () => calls.ai_send_message_stream![0]!.resolve(AI_ANSWER));
    await waitFor(() =>
      expect(state().agentThreads.find(({ id }) => id === GARDEN.id)?.messages.at(-1)?.text).toBe(
        'Gotowe',
      ),
    );
    await beat(20);
    expectHouse();
  });

  it('when it was open already behind the start field of a project', async () => {
    const { list, accept } = await start([GARDEN]);
    act(() => state().setActiveProjectFilter('Alfa'));
    type(FIRST);
    await send();
    act(() => state().setActiveProjectFilter(null));
    select(GARDEN.id);
    type(HALF);
    list.unshift(makeThread('acp-1', FIRST, { project: 'Alfa' }));
    await accept(0, 'acp-1');
    expect(state().agentThreads).toHaveLength(2);
    expect(state().activeThreadId).toBe(GARDEN.id);
    expect(field()).toHaveValue(HALF);
  });

  it('while a thread is started on another computer', async () => {
    const { hold, held: calls } = await start([GARDEN], { devices: [HOST] });
    hold('acp_remote_thread_start');
    fireEvent.click(await screen.findByTestId(`agents-remote-project-${HOST.deviceId}-brulion`));
    fireEvent.change(screen.getByTestId('remote-new-prompt-input'), { target: { value: FIRST } });
    fireEvent.click(screen.getByTestId('remote-new-start-btn'));
    await held('acp_remote_thread_start');
    fireEvent.click((await screen.findAllByText(GARDEN.title))[0]!);
    type(HALF);
    await act(async () =>
      calls.acp_remote_thread_start![0]!.resolve({ ok: true, path: 'AI/Żółw.md' }),
    );
    await beat(20);
    expect(field()).toHaveValue(HALF);
  });

  it('where it was shown without being chosen, while others come up', async () => {
    const first = makeThread('alfa-1', 'Alfa pierwszy', { project: 'Alfa' });
    const { list, tell } = await start([first, GARDEN], { active: GARDEN.id });
    act(() => state().setActiveProjectFilter('Alfa'));
    type(HALF);
    list.unshift(makeThread('alfa-2', 'Z harmonogramu', { project: 'Alfa' }));
    await tell('alfa-2');
    expect(state().agentThreads).toHaveLength(3);
    expect(field()).toHaveValue(HALF);
    expect(unsavedDrafts()).toMatchObject([{ threadId: first.id }]);
  });
});

describe('the first message of a notebook or a project', () => {
  const NEW = 'acp-1';
  /** The shell lists the thread before it hands the message to the agent. */
  async function sendFirst(filter: string | null = null) {
    const started = await start(filter ? [GARDEN] : []);
    act(() => state().setActiveProjectFilter(filter));
    type(FIRST);
    await send();
    expect(field()).toHaveValue('');
    const list = async () => {
      const project = filter ?? 'Notes';
      started.list.unshift(makeThread(NEW, FIRST, { project, messages: [] }));
      await started.tell(NEW);
      expect(state().agentThreads.map(({ id }) => id)).toContain(NEW);
    };
    return { ...started, list };
  }

  it.each([null, 'Alfa'])('takes what is typed on into its thread in one piece (%s)', async (filter) => {
    const { list, accept } = await sendFirst(filter);
    type(HALF);
    await list();
    expect(field()).toHaveValue(HALF);
    typeOn('du');
    field().focus();
    field().setSelectionRange(5, 5);
    const blanks: string[] = [];
    const watch = new MutationObserver(() => {
      if (field().value === '') blanks.push('');
    });
    watch.observe(document.body, { subtree: true, childList: true, characterData: true });
    await accept(0, NEW);
    watch.disconnect();
    expect(state().activeThreadId).toBe(NEW);
    expect(field()).toHaveValue(WHOLE);
    expect(field().selectionStart).toBe(5);
    expect(blanks).toEqual([]);
    expect(unsavedDrafts()).toMatchObject([{ kind: 'prompt', threadId: NEW }]);
  });

  it('opens nothing over another project that was chosen meanwhile', async () => {
    const { list, accept } = await sendFirst();
    act(() => state().setActiveProjectFilter('Alfa'));
    await list();
    await accept(0, NEW);
    expect(state().activeThreadId).toBeNull();
  });

  it('is back in the field that is shown when it is refused, and goes again with one press', async () => {
    const { list, tell, held: calls } = await sendFirst();
    await list();
    await act(async () => calls.acp_thread_send![0]!.reject('Agent nie wstał'));
    await beat();
    expect(field()).toHaveValue(FIRST);
    await tell(NEW);
    expect(field()).toHaveValue(FIRST);
    await send();
    await held('acp_thread_send', 2);
    expect(calls.acp_thread_send![1]!.args).toMatchObject({ prompt: FIRST });
  });

  it('stands before what was typed once its thread was listed, when it is refused', async () => {
    const { list, held: calls } = await sendFirst();
    await list();
    type(HALF);
    await act(async () => calls.acp_thread_send![0]!.reject('Agent nie wstał'));
    await beat();
    expect(field()).toHaveValue(`${FIRST}\n\n${HALF}`);
  });

  it('gives nothing to an empty thread of the project that is opened meanwhile', async () => {
    const { list, tell, accept } = await sendFirst();
    type(HALF);
    // It was there before, and is read only now.
    desktop!.list.push(makeThread('stary-pusty', 'Pusty', { messages: [] }));
    await tell('stary-pusty');
    select('stary-pusty');
    expect(field()).toHaveValue('');
    await list();
    await accept(0, NEW);
    expect(state().activeThreadId).toBe('stary-pusty');
    expect(field()).toHaveValue('');
    select(NEW);
    expect(field()).toHaveValue(HALF);
  });
});

describe('a message the built-in AI is answering', () => {
  it('is sent as far as a quit is concerned', async () => {
    const { hold } = await start([GARDEN], { agents: false, provider: 'anthropic' });
    hold('ai_send_message_stream');
    type(FIRST);
    await send();
    await held('ai_send_message_stream');
    expect(unsavedDrafts()).toEqual([]);
    expect(sendsOnTheirWay()).toEqual([]);
    expect(await leaveWindow()).toBe(true);
  });
});

describe('a message to the built-in AI whose notebook is left', () => {
  it.each(['ai_get_config', 'ai_send_message_stream'])(
    'writes nothing into the other one, and is back in its field (%s)',
    async (cmd) => {
      const { hold, recorded } = await start([GARDEN], { agents: false, provider: 'anthropic' });
      const { vaultPath } = state();
      hold(cmd);
      type(FIRST);
      await send();
      await held(cmd);
      act(() =>
        useAppStore.setState({ vaultPath: '/home/jan/Drugi', agentThreads: [], activeThreadId: null }),
      );
      await act(async () =>
        desktop!.held[cmd]![0]!.resolve(
          cmd === 'ai_get_config' ? aiConfig('anthropic') : AI_ANSWER,
        ),
      );
      await beat(20);
      expect(recorded).toEqual([]);
      expect(state().agentThreads).toEqual([]);
      expect(unsavedDrafts()).toMatchObject([
        { kind: 'prompt', vaultPath, threadId: GARDEN.id, name: GARDEN.title },
      ]);
    },
  );
});

describe('a task being written in the dialog of “/delegate”', () => {
  const task = () => screen.getByTestId<HTMLTextAreaElement>('acp-delegate-prompt-input');
  const handOver = () => {
    fireEvent.click(screen.getByTestId('acp-delegate-submit-btn'));
    return beat();
  };

  it('stays, with the thread it is handed over from, when another one opens behind it', async () => {
    const { hold, held: calls } = await start([GARDEN, HOUSE], { installed: [CLAUDE] });
    hold('acp_thread_delegate');
    type(`/delegate ${HALF}`);
    await send();
    fireEvent.change(task(), { target: { value: WHOLE } });
    select(HOUSE.id);
    expect(task()).toHaveValue(WHOLE);
    await handOver();
    await held('acp_thread_delegate');
    expect(calls.acp_thread_delegate![0]!.args).toMatchObject({
      parentThreadId: GARDEN.id,
      prompt: WHOLE,
    });
  });

  async function openDialog() {
    const started = await start([GARDEN, HOUSE], { installed: [CLAUDE] });
    started.hold('acp_thread_delegate');
    type(`/delegate ${HALF}`);
    await send();
    fireEvent.change(task(), { target: { value: WHOLE } });
    return started;
  }

  it('is asked about by a quit, and no more once it is let go', async () => {
    await openDialog();
    expect(unsavedDrafts()).toMatchObject([{ kind: 'prompt', threadId: GARDEN.id, name: 'Ogród' }]);
    fireEvent.keyDown(task(), { key: 'Escape' });
    fireEvent.click(screen.getByTestId('acp-delegate-discard-confirm'));
    expect(unsavedDrafts()).toEqual([]);
  });

  it('written into the dialog of the button is asked about by the name of its thread', async () => {
    await start([GARDEN], { installed: [CLAUDE] });
    fireEvent.click(screen.getByTestId('agents-delegate-btn'));
    fireEvent.change(task(), { target: { value: WHOLE } });
    expect(unsavedDrafts()).toMatchObject([{ name: 'Ogród' }]);
  });

  it('goes into the composer of its thread when the view is left', async () => {
    await openDialog();
    cleanup();
    render(<AgentsView />);
    expect(screen.queryByTestId('acp-delegate-modal')).toBeNull();
    expect(field()).toHaveValue(WHOLE);
    expect(unsavedDrafts()).toHaveLength(1);
  });

  it('stays in the dialog, which says why, when it is refused in the view', async () => {
    const { held: calls } = await openDialog();
    await handOver();
    await act(async () => calls.acp_thread_delegate![0]!.reject(new Error('Żółw odmawia')));
    expect(await screen.findByTestId('acp-delegate-error')).toHaveTextContent('Żółw odmawia');
    expect(task()).toHaveValue(WHOLE);
    expect(field()).toHaveValue('');
    expect(unsavedDrafts()).toHaveLength(1);
  });

  it('goes there also when it is refused after the view was left', async () => {
    const { held: calls } = await openDialog();
    await handOver();
    cleanup();
    expect(unsavedDrafts()).toHaveLength(1);
    await act(async () => calls.acp_thread_delegate![0]!.reject(new Error('Żółw odmawia')));
    expect(state().toasts.map(({ message }) => message)).toContain('Żółw odmawia');
    render(<AgentsView />);
    expect(field()).toHaveValue(WHOLE);
  });

  it('is nowhere once it is handed over, and leaves a thread open that is written to by then', async () => {
    const { held: calls, list } = await openDialog();
    await handOver();
    cleanup();
    render(<AgentsView />);
    select(HOUSE.id);
    type(HALF);
    list.push(makeThread('dziecko', WHOLE));
    await act(async () =>
      calls.acp_thread_delegate![0]!.resolve({
        routed: true,
        sessionId: 's-d',
        threadId: 'dziecko',
        agentId: 'claude',
        agentName: 'Claude Code',
      }),
    );
    await beat();
    expect(state().activeThreadId).toBe(HOUSE.id);
    expect(unsavedDrafts()).toMatchObject([{ threadId: HOUSE.id }]);
  });

  it('is not handed over in another notebook', async () => {
    const { hold, held: calls } = await start([GARDEN], { installed: [CLAUDE] });
    hold('acp_thread_delegate');
    type(`/delegate ${HALF}`);
    await send();
    act(() => useAppStore.setState({ vaultPath: '/home/jan/Drugi', agentThreads: [] }));
    await handOver();
    expect(calls.acp_thread_delegate).toEqual([]);
    expect(await screen.findByTestId('acp-delegate-error')).toBeInTheDocument();
    expect(task()).toHaveValue(HALF);
  });
});

describe('the built-in AI in a notebook that is left while it answers', () => {
  const leave = () =>
    act(() =>
      useAppStore.setState({ vaultPath: '/home/jan/Drugi', agentThreads: [], activeThreadId: null }),
    );
  const finish = async () => {
    await act(async () => desktop!.held.ai_send_message_stream![0]!.resolve(AI_ANSWER));
    await beat(20);
  };

  it('gives back the first message with what was typed on', async () => {
    const { hold } = await start([], { agents: false, provider: 'anthropic' });
    const { vaultPath } = state();
    hold('ai_send_message_stream');
    type(FIRST);
    await send();
    await held('ai_send_message_stream');
    type(HALF);
    leave();
    await finish();
    act(() => useAppStore.setState({ vaultPath }));
    expect(field()).toHaveValue(`${FIRST}\n\n${HALF}`);
    expect(unsavedDrafts()).toMatchObject([{ kind: 'newPrompt', vaultPath }]);
  });

  it('is back in its field, and said, when the app was locked before the answer', async () => {
    const { hold, recorded } = await start([GARDEN], { agents: false, provider: 'anthropic' });
    hold('ai_send_message_stream');
    type(FIRST);
    await send();
    await held('ai_send_message_stream');
    const { lockStatus } = state();
    act(() => useAppStore.setState({ lockStatus: { ...lockStatus, locked: true } }));
    await finish();
    expect(recorded).toEqual([]);
    act(() => useAppStore.setState({ lockStatus }));
    expect(field()).toHaveValue(FIRST);
    expect(state().agentThreads[0]?.messages).toHaveLength(1);
    expect(state().toasts.map(({ message }) => message)).toContain(
      'The app was locked before the answer was saved. Your message is back in its field.',
    );
  });

  it('keeps its new thread, with what is typed on there, when another one changes', async () => {
    const { hold, list, tell } = await start([], { agents: false, provider: 'anthropic' });
    hold('ai_send_message_stream');
    type(FIRST);
    await send();
    await held('ai_send_message_stream');
    type(HALF);
    list.unshift(GARDEN);
    await tell(GARDEN.id);
    expect(state().agentThreads).toHaveLength(2);
    expect(field()).toHaveValue(HALF);
  });

  it('says that the answer to its question did not go', async () => {
    const { hold } = await start([GARDEN], { agents: false, provider: 'anthropic' });
    const { vaultPath } = state();
    hold('ai_send_message_stream');
    let done!: Promise<void>;
    act(() => {
      done = state().answerAiQuestion(GARDEN.id, 'pytanie', { displayLabel: 'Żółty' });
    });
    await held('ai_send_message_stream');
    leave();
    await finish();
    await expect(done).resolves.toBeUndefined();
    expect(state().toasts.map(({ message }) => message)).toContain(
      'The notebook it belongs to is not open now',
    );
    // The question takes one answer: it waits in the composer.
    expect(unsavedDrafts()).toMatchObject([
      { threadId: GARDEN.id, name: 'Ogród', work: [{ text: 'Żółty' }] },
    ]);
    const place = { of: 'thread', vaultPath, threadId: GARDEN.id } as const;
    expect(getPromptDraft(place).text).toBe('Żółty');
  });

  it('of a notebook that was left holds no thread that is deleted later', async () => {
    const { hold, list, tell } = await start([GARDEN], { agents: false, provider: 'anthropic' });
    const { vaultPath } = state();
    hold('ai_send_message_stream');
    type(FIRST);
    await send();
    await held('ai_send_message_stream');
    leave();
    await finish();
    act(() => useAppStore.setState({ vaultPath, agentThreads: [GARDEN] }));
    list.splice(0, 1);
    await tell(GARDEN.id);
    expect(state().agentThreads).toEqual([]);
  });
});

describe('a thread that is written to and deleted', () => {
  const START = { of: 'start', vaultPath: '', project: '' } as const;
  const startText = () => getPromptDraft({ ...START, vaultPath: state().vaultPath }).text;

  it('by another window gives its text to the start field', async () => {
    const { list, tell } = await start([GARDEN, HOUSE]);
    type(HALF);
    select(HOUSE.id);
    type(FIRST);
    list.splice(0, 1);
    await tell(GARDEN.id);
    await waitFor(() => expect(startText()).toBe(HALF));
    expect(field()).toHaveValue(FIRST);
    // (Not once more with the next change.)
    await tell(HOUSE.id);
    await beat();
    expect(startText()).toBe(HALF);
  });

  it('while it is open shows its text in the start field', async () => {
    const { list, tell } = await start([GARDEN]);
    type(HALF);
    list.splice(0, 1);
    await tell(GARDEN.id);
    await waitFor(() => expect(startText()).toBe(HALF));
    expect(field()).toHaveValue(HALF);
  });

  it('here takes its text with it, also when the shell tells of it first', async () => {
    const { list } = await start([GARDEN, HOUSE]);
    type(HALF);
    const client = state().client!;
    const call = client.call.bind(client);
    let answer!: () => void;
    client.call = (async (method: string, params: never) => {
      const res = await call(method as never, params);
      if (method === 'agents.delete') await new Promise<void>((resolve) => (answer = resolve));
      return res;
    }) as typeof client.call;
    let done!: Promise<boolean>;
    act(() => void (done = state().deleteAgentThread(GARDEN.id)));
    await waitFor(() => expect(list).toHaveLength(1));
    await desktop!.tell(GARDEN.id);
    await beat();
    await act(async () => {
      answer();
      await done;
    });
    expect(startText()).toBe('');
    expect(unsavedDrafts()).toEqual([]);
  });

  it('while its notebook was not open gives its text to the start field of that one', async () => {
    const { list } = await start([GARDEN]);
    const { vaultPath } = state();
    type(HALF);
    await act(async () => void (await state().openVault('/home/jan/Drugi')));
    list.splice(0, 1);
    await beat();
    expect(state().vaultPath).toBe('/home/jan/Drugi');
    expect(startText()).toBe('');
    expect(unsavedDrafts()).toMatchObject([{ threadId: GARDEN.id }]);
    await act(async () => void (await state().openVault(vaultPath)));
    await waitFor(() => expect(startText()).toBe(HALF));
  });

  it('while the app starts anew gives its text to the start field', async () => {
    const { list } = await start([GARDEN]);
    type(HALF);
    list.splice(0, 1);
    await act(async () => state().bootstrap(state().client!));
    await waitFor(() => expect(startText()).toBe(HALF));
  });

  it('is not taken for one that the built-in AI still answers, after another notebook', async () => {
    const { hold } = await start([], { agents: false, provider: 'anthropic' });
    const { vaultPath } = state();
    hold('ai_send_message_stream');
    type(FIRST);
    await send();
    await held('ai_send_message_stream');
    const threadId = state().agentThreads[0]!.id;
    type(HALF);
    await act(async () => void (await state().openVault('/home/jan/Drugi')));
    await act(async () => void (await state().openVault(vaultPath)));
    await beat();
    expect(startText()).toBe('');
    expect(getPromptDraft({ of: 'thread', vaultPath, threadId }).text).toBe(HALF);
  });

  it('keeps its text when a list was only read too early', async () => {
    const { tell } = await start([GARDEN]);
    type(HALF);
    const client = state().client!;
    const call = client.call.bind(client);
    let reads = 0;
    client.call = (async (method: string, params: never) => {
      const res = await call(method as never, params);
      if (method === 'agents.list' && ++reads === 1) return { ...(res as object), threads: [] };
      return res;
    }) as typeof client.call;
    await tell(GARDEN.id);
    await waitFor(() => expect(reads).toBe(2));
    await beat();
    expect(startText()).toBe('');
    expect(unsavedDrafts()).toMatchObject([{ threadId: GARDEN.id }]);
  });

  it('keeps its text while the app is locked', async () => {
    const { list, tell } = await start([GARDEN]);
    type(HALF);
    act(() => useAppStore.setState({ lockStatus: { ...state().lockStatus, locked: true } }));
    list.splice(0, 1);
    await tell(GARDEN.id);
    await beat();
    expect(startText()).toBe('');
    act(() => useAppStore.setState({ lockStatus: { ...state().lockStatus, locked: false } }));
    await tell(GARDEN.id);
    await waitFor(() => expect(startText()).toBe(HALF));
  });

  it('leaves no answer to a question of a thread that is deleted by then', async () => {
    const { list, tell } = await start([GARDEN, HOUSE]);
    let done!: Promise<void>;
    act(() => {
      done = state().answerAiQuestion(GARDEN.id, 'pytanie', { displayLabel: 'Żółty' });
    });
    await held('acp_thread_send');
    list.splice(0, 1);
    await tell(GARDEN.id);
    await act(async () => {
      desktop!.held.acp_thread_send![0]!.reject(new Error('Żółw odmawia'));
      await done;
    });
    expect(state().toasts.map(({ message }) => message)).toContain('Żółw odmawia');
    expect(unsavedDrafts()).toEqual([]);
  });
});

describe('threads the built-in AI answers, and questions', () => {
  async function answering() {
    const started = await start([GARDEN, HOUSE], { agents: false, provider: 'anthropic' });
    started.hold('ai_send_message_stream');
    type(FIRST);
    await send();
    await held('ai_send_message_stream');
    return started;
  }
  const finish = async () => {
    await act(async () => desktop!.held.ai_send_message_stream![0]!.resolve(AI_ANSWER));
    await beat(20);
  };

  it('a thread the built-in AI answers stands once in the list that is read again', async () => {
    const { tell } = await answering();
    await tell(HOUSE.id);
    expect(state().agentThreads.map(({ id }) => id)).toEqual([GARDEN.id, HOUSE.id]);
  });

  it('so does one the built-in AI has answered', async () => {
    const { list, tell } = await answering();
    await finish();
    list.splice(0, 1);
    await tell(HOUSE.id);
    expect(state().agentThreads.map(({ id }) => id)).toEqual([HOUSE.id]);
  });

  it('an answer to a question that did not go stands below what is written', async () => {
    await start([GARDEN, HOUSE]);
    type(HALF);
    act(() => void state().answerAiQuestion(GARDEN.id, 'pytanie', { displayLabel: 'Żółty' }));
    await held('acp_thread_send');
    await act(async () => desktop!.held.acp_thread_send![0]!.reject(new Error('Żółw odmawia')));
    await beat();
    expect(field()).toHaveValue(`${HALF}\n\nŻółty`);
  });
});

describe('a task of “/delegate” kept in the composer', () => {
  it('a task that came with “/delegate”, with no key typed in the dialog, is asked about and kept', async () => {
    await start([GARDEN, HOUSE], { installed: [CLAUDE] });
    type(`/delegate ${HALF}`);
    await send();
    expect(screen.getByTestId('acp-delegate-prompt-input')).toHaveValue(HALF);
    expect(unsavedDrafts()).toMatchObject([{ kind: 'prompt', threadId: GARDEN.id, name: 'Ogród' }]);
    cleanup();
    render(<AgentsView />);
    expect(field()).toHaveValue(HALF);
  });

  it('a task refused in the view goes into the composer when the view is left after that', async () => {
    const { hold, held: calls } = await start([GARDEN, HOUSE], { installed: [CLAUDE] });
    hold('acp_thread_delegate');
    type(`/delegate ${HALF}`);
    await send();
    fireEvent.click(screen.getByTestId('acp-delegate-submit-btn'));
    await held('acp_thread_delegate');
    await act(async () => calls.acp_thread_delegate![0]!.reject(new Error('Żółw odmawia')));
    expect(await screen.findByTestId('acp-delegate-error')).toHaveTextContent('Żółw odmawia');
    cleanup();
    render(<AgentsView />);
    expect(field()).toHaveValue(HALF);
  });
});

describe('what goes into the field besides the keys', () => {
  it('a suggestion goes below what is written', async () => {
    await start([makeThread('pusty', 'Pusty', { messages: [] })]);
    type(HALF);
    const starter = (await screen.findByTestId('agents-draft-starters')).querySelector('button')!;
    fireEvent.click(starter);
    expect(field()).toHaveValue(`${HALF}\n\n${starter.textContent}`);
  });
});
