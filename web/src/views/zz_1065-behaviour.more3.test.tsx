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


describe('J3: a thread started on another computer while the next message is written here', () => {
  it('leaves the thread that is being written to on the screen', async () => {
    const tauri = installTauri();
    const real = window.__TAURI_INTERNALS__!.invoke;
    window.__TAURI_INTERNALS__!.invoke = ((cmd: string, args: Record<string, unknown>) =>
      cmd === 'acp_remote_overview' ? Promise.resolve({ devices: [HOST] }) : real(cmd, args)) as never;
    await bootstrap([makeThread()]);
    render(<AgentsView />);
    await beat(20);
    fireEvent.click(await screen.findByTestId(`agents-remote-project-${HOST.deviceId}-brulion`));
    fireEvent.change(screen.getByTestId('remote-new-prompt-input'), { target: { value: 'Zbuduj' } });
    fireEvent.click(screen.getByTestId('remote-new-start-btn'));
    const start = await tauri.next('acp_remote_thread_start');
    // Meanwhile a thread of this computer is opened from the sidebar and written to.
    const row = await screen.findAllByText('Ogród');
    fireEvent.click(row[0]!);
    await beat();
    expect(screen.queryByTestId('remote-new-prompt-input')).toBeNull();
    fireEvent.change(field(), { target: { value: 'Nie ruszaj notatek z ogro' } });
    await act(async () => start.resolve({ ok: true, path: THREAD_A }));
    await beat(20);
    const here = screen.queryByTestId<HTMLTextAreaElement>('chat-composer-input');
    console.log('J3', JSON.stringify({ localComposer: here?.value ?? null, remote: Boolean(screen.queryByTestId('remote-composer-input')) }));
    expect(here?.value).toBe('Nie ruszaj notatek z ogro');
  });
});

describe('S1: a suggestion pressed while a message is being written', () => {
  it('does not take the message away', async () => {
    installTauri();
    await bootstrap([makeThread({ messages: [] })]);
    render(<AgentsView />);
    await beat();
    fireEvent.change(field(), { target: { value: 'Długa wiadomość o ogrodzie, pisana od dziesięciu minut' } });
    const starters = await screen.findByTestId('agents-draft-starters');
    fireEvent.click(starters.querySelector('button')!);
    await beat();
    console.log('S1', JSON.stringify({ field: field().value }));
    expect(field().value).toContain('Długa wiadomość o ogrodzie');
  });
});
