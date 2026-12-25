// The desktop shell with threads of agents, as far as the store and the agents' views ask it: a send
// waits until the test answers it, and the shell's `agent.status` comes when the test says so.
import { act } from '@testing-library/react';
import { vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type AcpAgentInfoDto,
  type AgentThread,
  type RemoteHostStateDto,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

export function makeThread(id: string, title: string, over: Partial<AgentThread> = {}): AgentThread {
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
    ...over,
  };
}

/** A command the shell has not answered yet. */
export interface HeldCall {
  args: Record<string, unknown>;
  resolve: (value: unknown) => void;
  reject: (err: unknown) => void;
}

const QUIET: Record<string, unknown> = {
  schedule_list: { rules: [], dueCount: 0 },
  webhook_list: {
    listenerEnabled: false,
    listenerRunning: false,
    listenPort: 39481,
    baseUrl: '',
    hooks: [],
  },
  secret_drop_list_or_discard: { drops: [], discardedCount: 0 },
  agent_limits_status: { accounts: [] },
  acp_thread_session: { linked: false, pendingApprovals: [] },
  code_projects_list: [],
  code_threads_list: { threads: [] },
};

export interface DesktopAgents {
  /** What the shell has on its disk; a test changes it as the shell would. */
  list: AgentThread[];
  /** From now on each call of this command waits for the test (`acp_thread_send` does already). */
  hold: (cmd: string) => void;
  /** Those that wait, in the order they came. */
  held: Record<string, HeldCall[]>;
  /** The threads the built-in AI's answers were written to. */
  recorded: unknown[];
  /** The shell tells its window that something about a thread is another now. */
  tell: (threadId: string) => Promise<void>;
  /** The agent has taken the held send `n` for this thread. */
  accept: (n: number, threadId: string) => Promise<void>;
}

/**
 * Starts the store over that shell. `provider`: of the built-in AI ('none': there is none), which
 * answers where no agent does (`agents: false`). `installed`: the agents this computer has.
 */
export async function startDesktopAgents(
  threads: AgentThread[],
  {
    active = threads[0]?.id ?? null,
    agents = true,
    provider = 'none',
    devices = [] as RemoteHostStateDto[],
    installed = [] as AcpAgentInfoDto[],
  } = {},
): Promise<DesktopAgents> {
  const list = [...threads];
  const held: Record<string, HeldCall[]> = {};
  const hold = (cmd: string) => void (held[cmd] ??= []);
  if (agents) hold('acp_thread_send');
  const recorded: unknown[] = [];
  let nextId = 1;
  const answer = (cmd: string, args: Record<string, unknown> = {}): unknown => {
    const waiting = held[cmd];
    if (waiting) return new Promise((resolve, reject) => waiting.push({ args, resolve, reject }));
    switch (cmd) {
      case 'plugin:event|listen':
        return nextId++;
      case 'acp_thread_send':
        return { routed: false };
      case 'acp_discover_agents':
        return { agents: installed };
      case 'acp_remote_overview':
        return { devices };
      case 'ai_get_config':
        return aiConfig(provider);
      default:
        return QUIET[cmd] ?? {};
    }
  };
  window.__TAURI_INTERNALS__ = {
    invoke: vi.fn(async (cmd: string, args?: Record<string, unknown>) => answer(cmd, args)),
    convertFileSrc: vi.fn((path: string) => path),
    transformCallback: vi.fn(() => nextId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };

  const base = createMockTransport({ language: 'en', platform: 'linux' });
  const listeners = new Set<(event: ShellEvent) => void>();
  const transport: RpcTransport = {
    kind: 'tauri',
    call: (async (method: string, params: Record<string, unknown>) => {
      const raw = base.call as (m: string, p: unknown) => Promise<unknown>;
      const at = list.findIndex((th) => th.id === params.threadId);
      switch (method) {
        case 'agents.list':
          return {
            ...((await raw(method, params)) as object),
            threads: list.map((th) => ({ ...th, messages: [...th.messages] })),
            devices: [],
          };
        case 'agents.delete':
          if (at >= 0) list.splice(at, 1);
          return { deleted: at >= 0, threadId: params.threadId };
        case 'agents.fork': {
          const copy = { ...list[at]!, id: `${params.threadId}-copy` };
          list.unshift(copy);
          return { thread: copy };
        }
        case 'agents.recordTurn': {
          if (useAppStore.getState().lockStatus.locked) throw new Error('Application is locked.');
          recorded.push(params.threadId);
          const said = { id: `r${Date.now()}`, role: 'assistant' as const, timestamp: '10:02' };
          const thread = at >= 0 ? list[at]! : makeThread(String(params.threadId), 'Nowy wątek');
          const next = {
            ...thread,
            project: (params.project as string | undefined) ?? thread.project,
            messages: [...thread.messages, { ...said, text: String(params.assistantMessage) }],
          };
          if (at >= 0) list[at] = next;
          else list.unshift(next);
          return { thread: next };
        }
        default:
          return raw(method, params);
      }
    }) as RpcTransport['call'],
    subscribe(listener) {
      listeners.add(listener as (event: ShellEvent) => void);
      const off = base.subscribe(listener);
      return () => {
        listeners.delete(listener as (event: ShellEvent) => void);
        off();
      };
    },
  };
  await useAppStore.getState().bootstrap(new BrulionClient(transport));
  useAppStore.setState({ language: 'en', activeThreadId: active, activeProjectFilter: null });

  return {
    list,
    hold,
    held,
    recorded,
    tell: (threadId) =>
      act(async () => {
        const event = { type: 'agent.status', threadId, state: 'idle', waitingCount: 0, runningCount: 0 };
        for (const listener of listeners) listener(event as unknown as ShellEvent);
        await new Promise((resolve) => setTimeout(resolve, 0));
      }),
    accept: (n, threadId) =>
      act(async () => {
        held.acp_thread_send![n]!.resolve({
          routed: true,
          sessionId: `s-${n}`,
          threadId,
          agentId: 'claude',
          agentName: 'Claude Code',
          queued: false,
          needsAcpSetup: false,
        });
        await new Promise((resolve) => setTimeout(resolve, 0));
      }),
  };
}

export function aiConfig(provider: string) {
  return {
    provider,
    baseUrl: '',
    model: 'm',
    hasApiKey: true,
    systemPrompt: '',
    effectiveModel: 'm',
  };
}

/** What the built-in AI answers once it is done. */
export const AI_ANSWER = {
  ok: true,
  streamId: 'x',
  text: 'Gotowe',
  thinking: '',
  model: 'm',
  inputTokens: 1,
  outputTokens: 1,
  workLog: '',
  proposedChanges: [],
  drawings: [],
};

/** Ends the store and answers what is still held: a send left hanging holds up every later quit. */
export async function stopDesktopAgents(desktop: DesktopAgents | null): Promise<void> {
  for (let left = 1; desktop && left > 0; ) {
    const calls = Object.values(desktop.held).flatMap((waiting) => waiting.splice(0));
    left = calls.length;
    await act(async () => {
      for (const { reject } of calls) reject(new Error('koniec testu'));
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
  }
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
}
