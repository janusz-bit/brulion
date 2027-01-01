import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import {
  BrulionClient,
  createMockTransport,
  type AgentThread,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { clearAllSessionDrafts } from '@/shell/sessionDrafts';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';

function makeThread(over: Partial<AgentThread> = {}): AgentThread {
  return {
    id: 'th-existing',
    title: 'Poprzedni wątek',
    project: 'Notes',
    model: 'Claude Code',
    mode: 'notes',
    state: 'idle',
    updatedAgo: '10:00',
    updatedAtMs: 1_765_000_000_000,
    unread: false,
    changedFilesCount: 0,
    messages: [{ id: 'm-1', role: 'user', text: 'Cześć', timestamp: '10:00' }],
    ...over,
  };
}

interface Deferred {
  resolve: () => void;
}

function installMockTauri() {
  let cbId = 1;
  window.__TAURI_INTERNALS__ = {
    invoke: vi.fn(async (cmd: string) => {
      if (cmd === 'plugin:event|listen') return cbId++;
      switch (cmd) {
        case 'acp_discover_agents':
          return { agents: [] };
        case 'acp_agents_manage':
          return { agents: [], customAgents: [] };
        case 'acp_devices_manage':
          return {
            ok: true,
            action: 'status',
            devices: [],
            notebookOffers: [],
            tailscale: {
              available: false,
              running: false,
              backendState: '',
              dnsName: '',
              hostName: '',
              login: '',
              displayName: '',
              tailnet: '',
              peers: [],
            },
          };
        case 'acp_remote_overview':
          return { devices: [] };
        case 'secret_drop_list_or_discard':
          return { drops: [], discardedCount: 0 };
        case 'agent_limits_status':
          return { accounts: [] };
        case 'code_projects_list':
          return [
            {
              id: 'proj-brulion',
              name: 'brulion',
              rootPath: '/home/jan/brulion',
              addedAt: '2026-12-18 09:00',
              isGitRepo: true,
              currentBranch: 'main',
              dirtyCount: 0,
            },
          ];
        default:
          return {};
      }
    }),
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => cbId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn(),
  };
}

async function setupAgents(
  initialThreads: AgentThread[],
  options: { holdSends?: boolean; tauri?: boolean } = {},
) {
  const base = createMockTransport({ language: 'en', platform: 'linux' });
  const list: AgentThread[] = initialThreads.map((th) => ({ ...th, messages: [...th.messages] }));
  const held: Deferred[] = [];
  let seq = 1;
  let sendCalls = 0;

  if (options.tauri) {
    installMockTauri();
  }

  const transport: RpcTransport = {
    kind: options.tauri ? 'tauri' : 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'agents.list') {
        return {
          threads: list.map((th) => ({ ...th, messages: [...th.messages] })),
          waitingCount: 0,
          runningCount: 0,
          devices: [],
        } as RpcResult<M>;
      }
      if (method === 'agents.send') {
        sendCalls += 1;
        const p = params as RpcParams<'agents.send'>;
        if (options.holdSends) {
          await new Promise<void>((resolve) => {
            held.push({ resolve });
          });
        }
        const existingIdx = p.threadId ? list.findIndex((th) => th.id === p.threadId) : -1;
        if (existingIdx >= 0) {
          const existing = list[existingIdx]!;
          const trimmed = p.message?.trim() ?? '';
          const updated: AgentThread = {
            ...existing,
            messages: trimmed
              ? [
                  ...existing.messages,
                  { id: `msg-${seq++}`, role: 'user', text: trimmed, timestamp: '10:01' },
                ]
              : existing.messages,
          };
          list[existingIdx] = updated;
          return { thread: updated } as RpcResult<M>;
        }
        const created: AgentThread = {
          id: `th-new-${seq++}`,
          title: p.message?.trim() || 'New thread',
          project: p.project ?? 'Notes',
          model: p.model ?? 'local-shell',
          mode: p.mode ?? 'notes',
          state: 'idle',
          updatedAgo: '10:01',
          updatedAtMs: Date.now() + seq,
          unread: false,
          changedFilesCount: 0,
          messages: p.message?.trim()
            ? [{ id: `msg-${seq++}`, role: 'user', text: p.message.trim(), timestamp: '10:01' }]
            : [],
          ...(typeof p.notesAccess === 'boolean' ? { notesAccess: p.notesAccess } : {}),
          ...(p.envMode ? { envMode: p.envMode } : {}),
        };
        list.unshift(created);
        return { thread: created } as RpcResult<M>;
      }
      return base.call(method, params);
    },
    subscribe: base.subscribe.bind(base),
  };

  await act(async () => {
    await useAppStore.getState().bootstrap(new BrulionClient(transport));
    useAppStore.setState({
      language: 'en',
      activeProjectFilter: null,
      activeThreadId: list[0]?.id ?? null,
    });
  });

  return {
    held,
    getSendCalls: () => sendCalls,
    list,
  };
}

const composer = () => screen.getByTestId('chat-composer-input') as HTMLTextAreaElement;

describe('AgentsView: repeated "New thread" clicks do not create duplicate threads', () => {
  beforeEach(async () => {
    await loadLanguage('en');
    clearAllSessionDrafts();
  });

  afterEach(() => {
    cleanup();
    clearAllSessionDrafts();
    delete window.__TAURI_INTERNALS__;
    delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
      .__TAURI_EVENT_PLUGIN_INTERNALS__;
    vi.restoreAllMocks();
  });

  it('coalesces rapid multi-clicks while thread creation is in flight', async () => {
    const { held, getSendCalls } = await setupAgents([makeThread()], { holdSends: true });
    render(<AgentsView />);

    const btn = screen.getByTestId('agents-new-note-thread-btn');
    fireEvent.click(btn);
    fireEvent.click(btn);
    fireEvent.click(btn);

    await waitFor(() => expect(held).toHaveLength(1));
    expect(getSendCalls()).toBe(1);

    await act(async () => {
      held[0]!.resolve();
    });

    await waitFor(() => expect(useAppStore.getState().agentThreads).toHaveLength(2));
    expect(getSendCalls()).toBe(1);
    await waitFor(() => expect(document.activeElement).toBe(composer()));
  });

  it('reuses the active empty thread on consecutive clicks and keeps composer focused', async () => {
    const { getSendCalls } = await setupAgents([makeThread()]);
    render(<AgentsView />);

    const sidebarNew = screen.getByTestId('agents-sidebar-new-thread-btn');
    const notesNew = screen.getByTestId('agents-new-note-thread-btn');

    fireEvent.click(notesNew);
    await waitFor(() => expect(useAppStore.getState().agentThreads).toHaveLength(2));
    const createdId = useAppStore.getState().activeThreadId;
    expect(getSendCalls()).toBe(1);

    // Clicking again (same button, top sidebar button, or Ctrl+Shift+O) does not create another thread.
    notesNew.focus();
    fireEvent.click(notesNew);
    fireEvent.click(sidebarNew);
    fireEvent.keyDown(window, { key: 'O', ctrlKey: true, shiftKey: true });

    await waitFor(() => expect(document.activeElement).toBe(composer()));
    expect(useAppStore.getState().agentThreads).toHaveLength(2);
    expect(useAppStore.getState().activeThreadId).toBe(createdId);
    expect(getSendCalls()).toBe(1);
  });

  it('reuses an existing untouched empty thread after viewing an older thread', async () => {
    const oldThread = makeThread({ id: 'th-old' });
    const { getSendCalls } = await setupAgents([oldThread]);
    render(<AgentsView />);

    const notesNew = screen.getByTestId('agents-new-note-thread-btn');
    fireEvent.click(notesNew);
    await waitFor(() => expect(useAppStore.getState().agentThreads).toHaveLength(2));
    const emptyId = useAppStore.getState().activeThreadId!;
    expect(emptyId).not.toBe(oldThread.id);

    // Switch back to the older conversation, then click "New note thread" again.
    act(() => {
      useAppStore.getState().selectAgentThread(oldThread.id);
    });
    expect(useAppStore.getState().activeThreadId).toBe(oldThread.id);

    fireEvent.click(notesNew);
    await waitFor(() => expect(useAppStore.getState().activeThreadId).toBe(emptyId));
    expect(useAppStore.getState().agentThreads).toHaveLength(2);
    expect(getSendCalls()).toBe(1);
  });

  it('preserves unsent draft on active empty thread and avoids clobbering a background draft', async () => {
    const oldThread = makeThread({ id: 'th-old' });
    const { getSendCalls } = await setupAgents([oldThread]);
    render(<AgentsView />);

    const notesNew = screen.getByTestId('agents-new-note-thread-btn');
    fireEvent.click(notesNew);
    await waitFor(() => expect(useAppStore.getState().agentThreads).toHaveLength(2));
    const firstEmptyId = useAppStore.getState().activeThreadId!;

    // Type an unsent draft into the active empty thread and click "New thread" again: stays on it.
    fireEvent.change(composer(), { target: { value: 'Zażółć gęślą jaźń' } });
    fireEvent.click(notesNew);
    expect(useAppStore.getState().agentThreads).toHaveLength(2);
    expect(useAppStore.getState().activeThreadId).toBe(firstEmptyId);
    expect(composer()).toHaveValue('Zażółć gęślą jaźń');
    expect(getSendCalls()).toBe(1);

    // Switch away to an older thread: clicking "New thread" now creates a clean blank thread
    // instead of dragging the user back into their half-written draft.
    act(() => {
      useAppStore.getState().selectAgentThread(oldThread.id);
    });
    fireEvent.click(notesNew);
    await waitFor(() => expect(useAppStore.getState().agentThreads).toHaveLength(3));
    expect(useAppStore.getState().activeThreadId).not.toBe(firstEmptyId);
    expect(composer()).toHaveValue('');
    expect(getSendCalls()).toBe(2);
  });

  it('deduplicates repeated project and scratch new-thread clicks independently', async () => {
    const { getSendCalls } = await setupAgents([makeThread()], { tauri: true });
    render(<AgentsView />);

    const projectAdd = await screen.findByTestId('agents-project-new-thread-proj-brulion');
    fireEvent.click(projectAdd);
    await waitFor(() => expect(useAppStore.getState().agentThreads).toHaveLength(2));
    const projectThreadId = useAppStore.getState().activeThreadId;

    // Clicking the project "+" or generic project/sidebar buttons again does not duplicate it.
    fireEvent.click(projectAdd);
    fireEvent.click(screen.getByTestId('agents-new-project-thread-btn'));
    fireEvent.click(screen.getByTestId('agents-sidebar-new-thread-btn'));
    await waitFor(() => expect(document.activeElement).toBe(composer()));
    expect(useAppStore.getState().agentThreads).toHaveLength(2);
    expect(useAppStore.getState().activeThreadId).toBe(projectThreadId);
    expect(getSendCalls()).toBe(1);

    // Scratch thread is a separate target: creates 1 scratch thread, then repeated clicks reuse it.
    const scratchBtn = screen.getByTestId('agents-new-scratch-thread-btn');
    fireEvent.click(scratchBtn);
    await waitFor(() => expect(useAppStore.getState().agentThreads).toHaveLength(3));
    const scratchThreadId = useAppStore.getState().activeThreadId;
    expect(scratchThreadId).not.toBe(projectThreadId);

    fireEvent.click(scratchBtn);
    fireEvent.click(screen.getByTestId('agents-sidebar-new-thread-btn'));
    await waitFor(() => expect(document.activeElement).toBe(composer()));
    expect(useAppStore.getState().agentThreads).toHaveLength(3);
    expect(useAppStore.getState().activeThreadId).toBe(scratchThreadId);
    expect(getSendCalls()).toBe(2);
  });

  it('deduplicates repeated clicks on the mobile top-bar "New thread" button', async () => {
    const { getSendCalls } = await setupAgents([makeThread()]);
    render(<AgentsView compact />);

    const mobileNew = screen.getByTestId('agents-mobile-new-thread-btn');
    fireEvent.click(mobileNew);
    await waitFor(() => expect(useAppStore.getState().agentThreads).toHaveLength(2));
    const createdId = useAppStore.getState().activeThreadId;

    fireEvent.click(mobileNew);
    fireEvent.click(mobileNew);
    await waitFor(() => expect(document.activeElement).toBe(composer()));
    expect(useAppStore.getState().agentThreads).toHaveLength(2);
    expect(useAppStore.getState().activeThreadId).toBe(createdId);
    expect(getSendCalls()).toBe(1);
  });

  it('creates a new thread normally once the current thread has a message', async () => {
    const { getSendCalls } = await setupAgents([]);
    render(<AgentsView />);

    const notesNew = screen.getByTestId('agents-new-note-thread-btn');
    fireEvent.click(notesNew);
    await waitFor(() => expect(useAppStore.getState().agentThreads).toHaveLength(1));
    const firstId = useAppStore.getState().activeThreadId!;

    // Send a message into the first thread.
    await act(async () => {
      await useAppStore.getState().sendAgentMessage({
        threadId: firstId,
        message: 'Pierwsza wiadomość',
        project: 'Notes',
        mode: 'notes',
      });
    });

    // Now clicking "New thread" creates a second thread.
    fireEvent.click(notesNew);
    await waitFor(() => expect(useAppStore.getState().agentThreads).toHaveLength(2));
    expect(useAppStore.getState().activeThreadId).not.toBe(firstId);
    expect(getSendCalls()).toBe(3); // create 1st + send message + create 2nd
  });
});
