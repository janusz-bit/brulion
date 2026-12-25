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

  it('a preview of a replace in the whole notebook', async () => {
    await whileAnAgentStarts();
    const at = performance.now();
    await act(async () => void (await state().previewReplace({ find: 'a', replace: 'b' } as never)));
    const ms = Math.round(performance.now() - at);
    console.log('C4 replace preview', JSON.stringify({ ms }));
    expect(ms).toBeLessThan(1000);
  }, 20_000);

  it('another notebook that is opened', async () => {
    await whileAnAgentStarts();
    const other = state().recentVaults.find((v) => v.path !== state().vaultPath)?.path ?? '/home/jan/Drugi';
    const at = performance.now();
    let reset = -1;
    const off = useAppStore.subscribe((s) => {
      if (reset < 0 && s.vaultPath === other) reset = Math.round(performance.now() - at);
    });
    await act(async () => void (await state().openVault(other)));
    off();
    console.log('C4 open notebook', JSON.stringify({ ms: reset }));
    expect(reset).toBeLessThan(1000);
  }, 20_000);
});

describe('C6: a refused command of another computer’s terminal', () => {
  it('does not take the place of the one typed since', async () => {
    const { next } = installTauri();
    render(canvas());
    fireEvent.click(await screen.findByTestId('remote-toggle-terminal-btn'));
    const opened = await next('acp_remote_terminal_open');
    await act(async () =>
      opened.resolve({ sessionId: 'rpty-1', state: 'running', cols: 80, rows: 24, historyRows: [], screenRows: [] }),
    );
    await beat();
    const line = () => screen.getByTestId<HTMLInputElement>('remote-terminal-input');
    fireEvent.change(line(), { target: { value: 'ls' } });
    fireEvent.click(screen.getByTestId('remote-terminal-send-btn'));
    const sent = await next('acp_remote_terminal_input');
    fireEvent.change(line(), { target: { value: 'git status --short' } });
    await act(async () => sent.reject(new Error('Host śpi')));
    await beat();
    console.log('C6', JSON.stringify({ line: line().value }));
    expect(line().value).toContain('git status --short');
  });
});

describe('J3: a thread started on another computer while the next message is written here', () => {
  it('leaves the thread that is being written to on the screen', async () => {
    const tauri = installTauri();
    const real = window.__TAURI_INTERNALS__!.invoke;
    window.__TAURI_INTERNALS__!.invoke = ((cmd: string, args: Record<string, unknown>) =>
      cmd === 'acp_remote_overview' ? Promise.resolve({ devices: [HOST] }) : real(cmd, args)) as never;
    await bootstrap([makeThread()]);
    render(<AgentsView />);
    await beat(20);
    fireEvent.click(await screen.findByTestId(`agents-remote-new-${HOST.deviceId}`));
    fireEvent.change(screen.getByTestId('remote-new-prompt-input'), { target: { value: 'Zbuduj' } });
    fireEvent.click(screen.getByTestId('remote-new-start-btn'));
    const start = await tauri.next('acp_remote_thread_start');
    // Meanwhile a thread of this computer is opened from the sidebar and written to.
    fireEvent.click(screen.getAllByText('Ogród')[0]!);
    await beat();
    fireEvent.change(field(), { target: { value: 'Nie ruszaj notatek z ogro' } });
    await act(async () => start.resolve({ ok: true, path: THREAD_A }));
    await beat(20);
    const here = screen.queryByTestId<HTMLTextAreaElement>('chat-composer-input');
    console.log('J3', JSON.stringify({ localComposer: here?.value ?? null, remote: Boolean(screen.queryByTestId('remote-composer-input')) }));
    expect(here?.value).toBe('Nie ruszaj notatek z ogro');
  });
});
