// Scratch: single cases, for the head and for main alike.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import {
  BrulionClient,
  createMockTransport,
  type AgentThread,
  type RemoteHostStateDto,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';
import { RemoteThreadCanvas } from './RemoteThreadCanvas';
import { TasksView } from './TasksView';

const state = useAppStore.getState;
const THREAD_A = 'AI/Wątek żółw — łąka.md';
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

interface Pending {
  cmd: string;
  args: Record<string, unknown>;
  resolve: (value: unknown) => void;
  reject: (err: unknown) => void;
}
const unanswered: Array<() => void> = [];

function installTauri() {
  const pending: Pending[] = [];
  const calls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
  let nextId = 1;
  window.__TAURI_INTERNALS__ = {
    invoke: vi.fn((cmd: string, args: Record<string, unknown> = {}) => {
      calls.push({ cmd, args });
      if (cmd === 'plugin:event|listen') return Promise.resolve(nextId++);
      if (cmd === 'plugin:event|unlisten') return Promise.resolve(undefined);
      if (cmd === 'ai_get_config')
        return Promise.resolve({ provider: 'none', baseUrl: '', model: '', hasApiKey: false, systemPrompt: '', effectiveModel: '' });
      if (cmd === 'schedule_list') return Promise.resolve({ rules: [], dueCount: 0 });
      if (cmd === 'webhook_list')
        return Promise.resolve({ listenerEnabled: false, listenerRunning: false, listenPort: 1, baseUrl: '', hooks: [] });
      if (cmd === 'secret_drop_list_or_discard') return Promise.resolve({ drops: [], discardedCount: 0 });
      if (cmd === 'agent_limits_status') return Promise.resolve({ accounts: [] });
      if (cmd === 'acp_remote_overview') return Promise.resolve({ devices: [] });
      if (cmd === 'acp_thread_session') return Promise.resolve({ linked: false, pendingApprovals: [] });
      if (cmd === 'code_projects_list') return Promise.resolve([]);
      if (cmd === 'code_threads_list') return Promise.resolve({ threads: [] });
      if (cmd === 'acp_remote_thread_read') {
        if (Number(args.waitSecs ?? 0) > 0) return new Promise(() => {});
        return Promise.resolve({
          deviceId: HOST.deviceId,
          path: args.path,
          revision: 4,
          chat: { path: args.path, name: 'Żółw', state: 'idle', project: 'brulion', worktree: '/home/jan/brulion', messages: 0 },
          messages: [],
          pageLoaded: true,
        });
      }
      if (/^acp_(thread_send|remote_)/.test(cmd)) {
        return new Promise((resolve, reject) => {
          pending.push({ cmd, args, resolve, reject });
          unanswered.push(() => reject(new Error('koniec testu')));
        });
      }
      return Promise.resolve({});
    }),
    convertFileSrc: vi.fn((p: string) => p),
    transformCallback: vi.fn(() => nextId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
  const next = async (cmd: string) => {
    let found: Pending | undefined;
    await waitFor(() => {
      found = pending.find((p) => p.cmd === cmd);
      expect(found).toBeDefined();
    });
    pending.splice(pending.indexOf(found!), 1);
    return found!;
  };
  return { next, calls };
}

function makeThread(over: Partial<AgentThread> = {}): AgentThread {
  return {
    id: 'thread-ogrod',
    title: 'Ogród',
    project: 'Notes',
    model: 'Claude Sonnet',
    mode: 'notes',
    state: 'idle',
    updatedAgo: '10:00',
    updatedAtMs: 1_765_000_000_000,
    unread: false,
    changedFilesCount: 0,
    messages: [{ id: 'm', role: 'user', text: 'Cześć', timestamp: '10:00' }],
    ...over,
  };
}

async function bootstrap(list: AgentThread[], kind: 'tauri' | 'mock' = 'tauri') {
  const base = createMockTransport({ language: 'en', platform: 'linux' });
  const listeners = new Set<(event: ShellEvent) => void>();
  const transport = {
    ...base,
    kind,
    call: (async (method: string, params: Record<string, unknown>) => {
      const raw = base.call as (m: string, p: unknown) => Promise<unknown>;
      if (method === 'agents.list') {
        const res = (await raw(method, params)) as Record<string, unknown>;
        return { ...res, threads: list.map((th) => ({ ...th })), devices: [] };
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
  useAppStore.setState({ language: 'en', activeThreadId: list[0]?.id ?? null, activeProjectFilter: null });
  const emit = (threadId: string) =>
    act(async () => {
      for (const l of listeners)
        l({ type: 'agent.status', threadId, state: 'idle', waitingCount: 0, runningCount: 0 } as unknown as ShellEvent);
      await new Promise((r) => setTimeout(r, 0));
    });
  return { emit };
}

const beat = (ms = 0) => act(() => new Promise((r) => setTimeout(r, ms)));
const field = () => screen.getByTestId<HTMLTextAreaElement>('chat-composer-input');
const composer = () => screen.getByTestId<HTMLTextAreaElement>('remote-composer-input');
const canvas = () => (
  <RemoteThreadCanvas host={HOST} path={THREAD_A} onBack={() => {}} onRefreshOverview={() => {}} onNotify={() => {}} />
);

beforeEach(async () => {
  window.localStorage.clear();
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  await loadLanguage('en');
  useAppStore.setState({ language: 'en' });
});

afterEach(async () => {
  while (unanswered.length > 0) {
    await act(async () => unanswered.splice(0).forEach((answer) => answer()));
  }
  cleanup();
  await beat();
  state().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('C4: who waits for an agent that starts', () => {
  async function whileAnAgentStarts() {
    const { next } = installTauri();
    await bootstrap([makeThread()]);
    render(<AgentsView />);
    await beat();
    fireEvent.change(field(), { target: { value: 'Przejrzyj ogród' } });
    fireEvent.click(screen.getByTestId('chat-send'));
    await next('acp_thread_send');
  }

  it('the lock of the app', async () => {
    await whileAnAgentStarts();
    const at = performance.now();
    await act(() => state().lockVault());
    const ms = Math.round(performance.now() - at);
    console.log('C4 lock', JSON.stringify({ ms, locked: state().lockStatus.locked }));
    expect(ms).toBeLessThan(500);
  }, 20_000);

  it('a preview of a replace in the whole notebook', async () => {
    await whileAnAgentStarts();
    const at = performance.now();
    await act(async () => void (await state().previewReplace({ query: 'a', replacement: 'b' } as never)));
    const ms = Math.round(performance.now() - at);
    console.log('C4 replace preview', JSON.stringify({ ms }));
    expect(ms).toBeLessThan(500);
  }, 20_000);
});

describe('C23: a new text that begins as the sent one did', () => {
  it('in the quick add field of the tasks', async () => {
    await bootstrap([], 'mock');
    let done!: () => void;
    const addTask = vi.fn(() => new Promise<void>((resolve) => (done = resolve)));
    useAppStore.setState({ addTask: addTask as never });
    render(<TasksView />);
    const input = () => screen.getByRole<HTMLInputElement>('textbox', { name: 'Add a task…' });
    fireEvent.change(input(), { target: { value: 'Kup' } });
    fireEvent.submit(input().closest('form')!);
    fireEvent.change(input(), { target: { value: 'Kupić farbę' } });
    await act(async () => done());
    await beat();
    console.log('C23 task', JSON.stringify({ field: input().value }));
    expect(input().value).toBe('Kupić farbę');
  });

  it('in the composer of a thread on another computer', async () => {
    const { next } = installTauri();
    render(canvas());
    fireEvent.change(composer(), { target: { value: 'Tak' } });
    fireEvent.click(screen.getByTestId('remote-send-btn'));
    const send = await next('acp_remote_thread_send');
    fireEvent.change(composer(), { target: { value: 'Także w domu' } });
    await act(async () => send.resolve({ ok: true, path: THREAD_A }));
    await beat();
    console.log('C23 remote', JSON.stringify({ field: composer().value }));
    expect(composer().value).toBe('Także w domu');
  });
});

describe('C6: a refused command of another computer’s terminal', () => {
  it('does not take the place of the one typed since', async () => {
    const { next } = installTauri();
    render(canvas());
    fireEvent.click(await screen.findByTestId('remote-toggle-terminal-btn'));
    const opened = await next('acp_remote_terminal_open');
    await act(async () =>
      opened.resolve({
        ok: true,
        sessionId: 'pty-1',
        snapshot: { sessionId: 'pty-1', cols: 80, rows: 24, screenRows: [], historyRows: [], cursorRow: 0, cursorCol: 0, revision: 1, state: 'running' },
      }),
    );
    await beat();
    const line = () => screen.getByTestId<HTMLInputElement>('remote-terminal-input');
    fireEvent.change(line(), { target: { value: 'ls' } });
    fireEvent.submit(line().closest('form')!);
    const sent = await next('acp_remote_terminal_input');
    fireEvent.change(line(), { target: { value: 'git status --short' } });
    await act(async () => sent.reject(new Error('Host śpi')));
    await beat();
    console.log('C6', JSON.stringify({ line: line().value }));
    expect(line().value).toContain('git status --short');
  });
});

describe('C5: a picture attached while a message with another one goes', () => {
  it('does not bring the sent one back', async () => {
    const { next } = installTauri();
    render(canvas());
    await beat();
    const png = (name: string) =>
      new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])], name, { type: 'image/png' });
    fireEvent.change(composer(), { target: { value: 'Zobacz' } });
    fireEvent.change(screen.getByTestId('remote-attach-input'), { target: { files: [png('a.png')] } });
    await waitFor(() => expect(screen.queryByTestId('remote-composer-pictures')).not.toBeNull());
    fireEvent.click(screen.getByTestId('remote-send-btn'));
    const send = await next('acp_remote_thread_send');
    // The second one takes a moment to be read (a phone, a photo).
    let read!: () => void;
    const original = window.FileReader.prototype.readAsDataURL;
    vi.spyOn(window.FileReader.prototype, 'readAsDataURL').mockImplementation(function (this: FileReader, blob: Blob) {
      read = () => original.call(this, blob);
    });
    fireEvent.change(screen.getByTestId('remote-attach-input'), { target: { files: [png('b.png')] } });
    await waitFor(() => expect(read).toBeDefined());
    await act(async () => send.resolve({ ok: true, path: THREAD_A }));
    await beat();
    await act(async () => read());
    await beat(30);
    const names = [...(screen.queryByTestId('remote-composer-pictures')?.querySelectorAll('img') ?? [])].map((img) => img.getAttribute('alt'));
    console.log('C5', JSON.stringify({ names, html: screen.queryByTestId('remote-composer-pictures')?.textContent }));
    expect(names.join()).not.toContain('a.png');
  });
});

describe('C2: an input event behind the lock', () => {
  it('does not take the text written before', async () => {
    installTauri();
    await bootstrap([makeThread()]);
    render(<AgentsView />);
    await beat();
    fireEvent.change(field(), { target: { value: 'Zażółć gęślą jaźń' } });
    const { lockStatus } = state();
    act(() => useAppStore.setState({ lockStatus: { ...lockStatus, locked: true } }));
    const behind = field().value;
    fireEvent.change(field(), { target: { value: `${behind}ź` } });
    act(() => useAppStore.setState({ lockStatus }));
    console.log('C2', JSON.stringify({ behind, after: field().value }));
    expect(field().value).toContain('Zażółć gęślą jaźń');
  });
});

describe('C8: the first thread of a project, shown though it was not chosen', () => {
  it('keeps the composer while another thread comes up', async () => {
    installTauri();
    const list = [
      makeThread({ id: 'alfa-1', title: 'Alfa pierwszy', project: 'Alfa' }),
      makeThread(),
    ];
    const { emit } = await bootstrap(list);
    // As "Open in Agents" of a project in Code does: the filter is on, the chosen thread another.
    act(() => useAppStore.setState({ activeThreadId: 'thread-ogrod', activeProjectFilter: 'Alfa' }));
    render(<AgentsView />);
    await beat();
    fireEvent.change(field(), { target: { value: 'Nie ruszaj notatek z ogro' } });
    list.unshift(makeThread({ id: 'alfa-2', title: 'Z harmonogramu', project: 'Alfa' }));
    await emit('alfa-2');
    await beat();
    const seen = field().value;
    fireEvent.change(field(), { target: { value: `${seen}du` } });
    console.log('C8', JSON.stringify({ seen, now: field().value }));
    expect(field().value).toBe('Nie ruszaj notatek z ogrodu');
  });
});
