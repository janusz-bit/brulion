import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  ACP_EVENT,
  BrulionClient,
  createMockTransport,
  DEFAULT_GIT_STATUS,
  type AcpAgentInfoDto,
  type AcpSessionInfoDto,
  type AgentThread,
  type CodeProjectDto,
  type PlatformKind,
  type RemoteHostStateDto,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';

const BRULION_PROJECT: CodeProjectDto = {
  id: 'brulion',
  name: 'brulion',
  rootPath: '/tmp/brulion',
  addedAt: '2026-12-18 10:00',
  isGitRepo: true,
  currentBranch: 'main',
  dirtyCount: 0,
};

function makeBuiltinAcpAgents(
  installedIds: Iterable<string> = ['claude', 'codex', 'opencode'],
): AcpAgentInfoDto[] {
  const installed = new Set(installedIds);
  return [
    {
      id: 'antigravity',
      name: 'Antigravity',
      command: 'antigravity',
      args: ['acp'],
      installed: installed.has('antigravity'),
      protocol: 'acp',
      ...(installed.has('antigravity')
        ? { resolvedPath: '/usr/local/bin/antigravity' }
        : { note: 'Install Antigravity CLI to enable local ACP turns.' }),
    },
    {
      id: 'claude',
      name: 'Claude Code',
      command: 'claude-agent-acp',
      args: [],
      installed: installed.has('claude'),
      protocol: 'acp',
      ...(installed.has('claude') ? { resolvedPath: '/usr/local/bin/claude-agent-acp' } : {}),
    },
    {
      id: 'codex',
      name: 'Codex',
      command: 'codex-acp',
      args: [],
      installed: installed.has('codex'),
      protocol: 'acp',
      ...(installed.has('codex') ? { resolvedPath: '/usr/local/bin/codex-acp' } : {}),
    },
    {
      id: 'opencode',
      name: 'OpenCode',
      command: 'opencode',
      args: ['acp'],
      installed: installed.has('opencode'),
      protocol: 'acp',
      ...(installed.has('opencode') ? { resolvedPath: '/usr/local/bin/opencode' } : {}),
    },
    {
      id: 'gemini',
      name: 'Gemini CLI',
      command: 'gemini',
      args: ['--experimental-acp'],
      installed: installed.has('gemini'),
      protocol: 'acp',
      ...(installed.has('gemini')
        ? { resolvedPath: '/usr/local/bin/gemini' }
        : { note: 'Run npm i -g @google/gemini-cli to install.' }),
    },
  ];
}

function makeCodeThread(overrides: Partial<AgentThread> = {}): AgentThread {
  return {
    id: 'thread-brulion-1',
    title: 'Implement ACP worktree flow',
    project: 'brulion',
    model: 'Claude Code',
    acpAgentId: 'claude',
    mode: 'build',
    notesAccess: false,
    envMode: 'local',
    state: 'idle',
    updatedAgo: '10:00',
    updatedAtMs: 1_765_000_000_000,
    unread: false,
    changedFilesCount: 0,
    messages: [
      {
        id: 'm-1',
        role: 'user',
        text: 'Inspect src/views/AgentsView.tsx',
        timestamp: '10:00',
      },
      {
        id: 'm-2',
        role: 'assistant',
        text: 'Ready to help with Brulion.',
        timestamp: '10:00',
      },
    ],
    ...overrides,
  };
}

function createSpyPlatformTransport(
  platform: PlatformKind,
  initialThreads: AgentThread[],
): {
  transport: RpcTransport;
  rpcCalls: Array<{ method: RpcMethodName; params: unknown }>;
  setThreads: (threads: AgentThread[]) => void;
  getThreads: () => AgentThread[];
} {
  const base = createMockTransport({ language: 'en' });
  let threads = initialThreads.map((th) => ({ ...th, messages: [...th.messages] }));
  let nextThreadNum = 100;
  const rpcCalls: Array<{ method: RpcMethodName; params: unknown }> = [];

  const transport: RpcTransport = {
    kind: platform === 'web' ? 'mock' : 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      rpcCalls.push({ method, params });
      if (method === 'agents.list') {
        const res = (await base.call(method, params)) as RpcResult<'agents.list'>;
        return {
          ...res,
          devices: [],
          threads: threads.map((th) => ({ ...th, messages: [...th.messages] })),
        } as RpcResult<M>;
      }
      if (method === 'agents.send') {
        const p = params as RpcParams<'agents.send'>;
        if (!p.message?.trim() && !p.approvalDecision) {
          const id = `thread-new-${nextThreadNum++}`;
          const isScratch = (p.project ?? '').trim().toLowerCase() === 'scratch';
          const isNotes = p.mode === 'notes';
          const created: AgentThread = {
            id,
            title: isScratch ? 'Scratch' : isNotes ? 'New note chat' : 'New chat',
            project: p.project ?? 'Notes',
            model: p.model ?? '',
            mode: p.mode ?? 'build',
            notesAccess: isNotes,
            ...(isScratch ? { envMode: 'scratch' as const } : {}),
            state: 'idle',
            updatedAgo: 'now',
            updatedAtMs: Date.now(),
            unread: false,
            changedFilesCount: 0,
            messages: [],
          };
          threads = [created, ...threads];
          return { thread: created } as RpcResult<M>;
        }
      }
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return {
          ...(res as RpcResult<'app.bootstrap'>),
          platform,
        } as RpcResult<M>;
      }
      return res;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };

  return {
    transport,
    rpcCalls,
    setThreads(next) {
      threads = next.map((th) => ({ ...th, messages: [...th.messages] }));
    },
    getThreads() {
      return threads;
    },
  };
}

function installMockTauriHarness(
  handler: (cmd: string, args: Record<string, unknown>) => unknown | Promise<unknown>,
) {
  let nextCbId = 1;
  let nextEventId = 100;
  const callbacks = new Map<number, (payload: unknown) => void>();
  const eventListeners = new Map<string, Array<{ eventId: number; callbackId: number }>>();
  const calls: Array<{ cmd: string; args: Record<string, unknown> }> = [];

  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    calls.push({ cmd, args });
    if (cmd === 'plugin:event|listen') {
      const event = String(args.event ?? '');
      const callbackId = Number(args.handler);
      const eventId = nextEventId++;
      const list = eventListeners.get(event) ?? [];
      list.push({ eventId, callbackId });
      eventListeners.set(event, list);
      return eventId;
    }
    if (cmd === 'plugin:event|unlisten') {
      const event = String(args.event ?? '');
      const eventId = Number(args.eventId);
      const list = eventListeners.get(event);
      if (list) {
        eventListeners.set(
          event,
          list.filter((entry) => entry.eventId !== eventId),
        );
      }
      return undefined;
    }
    return handler(cmd, args);
  });

  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn((cb?: (payload: unknown) => void) => {
      const id = nextCbId++;
      if (cb) callbacks.set(id, cb);
      return id;
    }),
    unregisterCallback: vi.fn((id: number) => {
      callbacks.delete(id);
    }),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn((event: string, eventId: number) => {
      const list = eventListeners.get(event);
      if (list) {
        eventListeners.set(
          event,
          list.filter((entry) => entry.eventId !== eventId),
        );
      }
    }),
  };

  return {
    invoke,
    calls,
    emitEvent(eventName: string, payload: unknown) {
      const list = eventListeners.get(eventName) ?? [];
      for (const entry of list) {
        const cb = callbacks.get(entry.callbackId);
        cb?.({ event: eventName, id: entry.eventId, payload });
      }
    },
  };
}

function defaultNativeStubs(cmd: string): unknown {
  switch (cmd) {
    case 'ai_get_config':
      return {
        provider: 'none',
        baseUrl: '',
        model: '',
        hasApiKey: false,
        systemPrompt: '',
        effectiveModel: '',
      };
    case 'acp_discover_agents':
      return { agents: makeBuiltinAcpAgents() };
    case 'acp_thread_session':
      return { linked: false, pendingApprovals: [] };
    case 'schedule_list':
      return { rules: [], dueCount: 0 };
    case 'webhook_list':
      return {
        listenerEnabled: false,
        listenerRunning: false,
        listenPort: 39481,
        baseUrl: 'http://127.0.0.1:39481',
        hooks: [],
      };
    case 'secret_drop_list_or_discard':
      return { drops: [], discardedCount: 0 };
    case 'agent_limits_status':
      return { accounts: [] };
    case 'agent_usage_summary':
      return {
        days: 30,
        pricesAsOf: '2026-12-01',
        inputTokens: 0,
        outputTokens: 0,
        cachedTokens: 0,
        cacheReadTokens: 0,
        cacheWriteTokens: 0,
        reasoningTokens: 0,
        totalTokens: 0,
        requests: 0,
        estimatedCostUsd: 0,
        costKnown: true,
        providers: [],
        models: [],
        daily: [],
      };
    case 'acp_devices_manage':
      return {
        ok: true,
        action: 'status',
        tailscale: {
          available: false,
          running: false,
          backendState: 'Disabled',
          dnsName: '',
          hostName: '',
          login: '',
          displayName: '',
          tailnet: '',
          peers: [],
        },
        devices: [],
        notebookOffers: [],
      };
    case 'acp_remote_overview':
      return { devices: [] };
    case 'acp_device_publish_status':
      return { enabled: false, kind: 'computer', links: [] };
    case 'code_projects_list':
      return [BRULION_PROJECT];
    case 'code_git_status':
      return {
        ...DEFAULT_GIT_STATUS,
        isGitRepo: true,
        branch: 'main',
        branches: [
          { name: 'main', current: true, remote: false, upstream: '', ahead: 0, behind: 0, oid: 'aaa' },
          { name: 'develop', current: false, remote: false, upstream: '', ahead: 0, behind: 0, oid: 'bbb' },
          { name: 'feat/żółć', current: false, remote: false, upstream: '', ahead: 0, behind: 0, oid: 'ccc' },
        ],
      };
    case 'code_git_checkpoint':
      return { ok: true, message: '', checkpoints: [] };
    case 'code_files_list':
      return { files: [], totalCount: 0, truncated: false };
    case 'code_scripts_load':
      return { scripts: [] };
    case 'code_threads_list':
      return { threads: [] };
    case 'code_git_diff_base':
      return { hunks: [] };
    default:
      return {};
  }
}

beforeEach(() => {
  window.localStorage.clear();
  delete document.documentElement.dataset.mobileShell;
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('AgentsView ACP-first T3Code & Notes integration', () => {
  it('discovers ACP agents, auto-selects preferred installed agent, lists remote paired agents, and shows zero direct API-key models or Configure AI nags', async () => {
    const freshThread = makeCodeThread({
      id: 'thread-auto-select-1',
      model: '',
      acpAgentId: undefined,
      messages: [],
    });
    const spy = createSpyPlatformTransport('linux', [freshThread]);
    const remoteHost: RemoteHostStateDto = {
      deviceId: 'dev-biuro-mac',
      name: 'Biuro-Mac Żółć',
      host: 'biuro-mac.tail.ts.net',
      url: 'https://biuro-mac.tail.ts.net',
      online: true,
      appAvailable: true,
      features: ['acp'],
      revision: 1,
      chats: [],
      agents: [{ id: 'codex', name: 'Codex Remote', running: 0 }],
      projects: [],
    };

    installMockTauriHarness((cmd) => {
      if (cmd === 'acp_discover_agents') {
        // Antigravity & Gemini not installed; Claude Code, Codex, OpenCode installed.
        // Preferred order puts Claude Code ahead of Codex & OpenCode.
        return { agents: makeBuiltinAcpAgents(['claude', 'codex', 'opencode']) };
      }
      if (cmd === 'acp_remote_overview') {
        return { devices: [remoteHost] };
      }
      return defaultNativeStubs(cmd);
    });

    const client = new BrulionClient(spy.transport);
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en', activeThreadId: freshThread.id });

    render(<AgentsView />);

    // Auto-selects preferred installed ACP agent (Claude Code)
    const pickerBtn = await screen.findByTestId('agents-model-picker-btn');
    await waitFor(() => {
      expect(pickerBtn).toHaveTextContent('Claude Code');
    });

    // Zero direct API-key "Configure AI" nags anywhere in the UI
    expect(screen.queryByTestId('agents-configure-ai-btn')).toBeNull();
    expect(screen.queryByTestId('agents-configure-ai-strip')).toBeNull();
    expect(screen.queryByTestId('agents-ai-provider-badge')).toBeNull();
    expect(screen.queryByTestId('agents-acp-setup-strip')).toBeNull();

    // Open ACP agent picker and verify discovered built-ins + notes + badges + remote paired agent
    fireEvent.click(pickerBtn);
    const picker = await screen.findByTestId('agents-model-picker');

    expect(within(picker).queryByTestId('agents-model-configure-ai-btn')).toBeNull();
    expect(within(picker).queryByText('GPT-5 mini')).toBeNull();
    expect(within(picker).queryByText('Claude Sonnet 4.5')).toBeNull();
    expect(within(picker).queryByTestId('agents-model-group-openai')).toBeNull();
    expect(within(picker).queryByTestId('agents-model-group-anthropic')).toBeNull();
    expect(within(picker).queryByTestId('agents-model-group-google')).toBeNull();

    const options = within(picker).getAllByTestId('agents-model-option');
    const byLabel = new Map(options.map((el) => [el.getAttribute('data-model'), el]));

    expect(byLabel.has('Antigravity')).toBe(true);
    expect(byLabel.has('Claude Code')).toBe(true);
    expect(byLabel.has('Codex')).toBe(true);
    expect(byLabel.has('OpenCode')).toBe(true);
    expect(byLabel.has('Gemini CLI')).toBe(true);
    expect(byLabel.has('Codex Remote')).toBe(true);

    // Installed vs Not installed badges and discovery note from AcpAgentInfoDto.note
    expect(byLabel.get('Claude Code')).toHaveAttribute('data-installed', 'true');
    expect(byLabel.get('Claude Code')).toHaveTextContent('Ready');
    expect(byLabel.get('Codex')).toHaveAttribute('data-installed', 'true');
    expect(byLabel.get('OpenCode')).toHaveAttribute('data-installed', 'true');
    expect(byLabel.get('Antigravity')).toHaveAttribute('data-installed', 'false');
    expect(byLabel.get('Antigravity')).toHaveTextContent('Not installed');
    expect(byLabel.get('Antigravity')).toHaveTextContent(
      'Install Antigravity CLI to enable local ACP turns.',
    );
    expect(byLabel.get('Gemini CLI')).toHaveAttribute('data-installed', 'false');
    expect(byLabel.get('Gemini CLI')).toHaveTextContent('Not installed');

    // Paired remote agent shows remote computer badge and selects cleanly
    const remoteOption = byLabel.get('Codex Remote')!;
    expect(remoteOption).toHaveTextContent('Biuro-Mac Żółć');
    fireEvent.click(remoteOption);

    await waitFor(() => {
      expect(pickerBtn).toHaveTextContent('Codex Remote');
    });
  });

  it('exposes strictly 2 modes (T3Code & Notes) and toggles Notes access inside a Code project thread without moving it out of its project folder', async () => {
    const codeThread = makeCodeThread({
      id: 'thread-code-notes-1',
      title: 'Kod projektu z notatkami',
      project: 'brulion',
      mode: 'build',
      notesAccess: false,
      acpAgentId: 'claude',
      model: 'Claude Code',
    });
    const spy = createSpyPlatformTransport('linux', [codeThread]);
    let threadNotesAccess = false;

    const harness = installMockTauriHarness((cmd, args) => {
      if (cmd === 'acp_thread_set_notes_access') {
        threadNotesAccess = Boolean(args.notesAccess);
        const current = spy.getThreads().map((th) =>
          th.id === args.threadId ? { ...th, notesAccess: threadNotesAccess } : th,
        );
        spy.setThreads(current);
        return {
          ok: true,
          threadId: String(args.threadId),
          notesAccess: threadNotesAccess,
          sessionId: 'acp_sess_notes_1',
          restarted: true,
        };
      }
      if (cmd === 'acp_thread_session') {
        return {
          linked: true,
          sessionId: 'acp_sess_notes_1',
          threadId: codeThread.id,
          agentId: 'claude',
          agentName: 'Claude Code',
          status: 'ready',
          notesAccess: threadNotesAccess,
          pendingApprovals: [],
        };
      }
      if (cmd === 'acp_thread_send') {
        return {
          routed: true,
          sessionId: 'acp_sess_notes_1',
          threadId: codeThread.id,
          agentId: String(args.agentId ?? 'claude'),
          agentName: 'Claude Code',
          status: 'working',
          notesAccess: Boolean(args.notesAccess),
          envMode: String(args.envMode ?? 'local'),
        };
      }
      return defaultNativeStubs(cmd);
    });

    const client = new BrulionClient(spy.transport);
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en', activeThreadId: codeThread.id });

    render(<AgentsView />);

    const composer = await screen.findByTestId('agents-floating-composer');

    // Verify AgentsModePicker has strictly 2 modes: T3Code and Notes
    fireEvent.click(within(composer).getByTestId('agents-mode-picker-btn'));
    const modePopover = await within(composer).findByTestId('agents-mode-picker');
    const modeItems = within(modePopover).getAllByRole('menuitemradio');
    expect(modeItems).toHaveLength(2);
    expect(within(modePopover).getByTestId('agents-mode-opt-t3code')).toHaveTextContent('T3Code');
    expect(within(modePopover).getByTestId('agents-mode-opt-notes')).toHaveTextContent('Notes');
    expect(within(modePopover).queryByRole('menuitemradio', { name: /Auto/i })).toBeNull();
    expect(within(modePopover).queryByRole('menuitemradio', { name: /Ask/i })).toBeNull();
    // Close mode popover
    fireEvent.keyDown(window, { key: 'Escape' });

    // Thread starts inside its Code project folder with NO Notes badge
    const projectsSection = screen.getByTestId('agents-section-projects');
    const notesSection = screen.getByTestId('agents-section-notes');
    const projectFolder = within(projectsSection).getByTestId('agents-project-folder-brulion');
    expect(within(projectFolder).getByTestId(`agents-thread-row-${codeThread.id}`)).toBeInTheDocument();
    expect(within(notesSection).queryByTestId(`agents-thread-row-${codeThread.id}`)).toBeNull();
    expect(screen.queryByTestId(`thread-notes-badge-${codeThread.id}`)).toBeNull();

    // Toggle Notes access ON via composer pill
    const notesToggle = within(composer).getByTestId('agents-notes-access-toggle');
    expect(notesToggle).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(notesToggle);

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_thread_set_notes_access',
        { threadId: codeThread.id, notesAccess: true },
        undefined,
      );
    });

    // Sidebar displays Notes badge while keeping thread INSIDE its Code project folder
    await waitFor(() => {
      expect(
        within(projectFolder).getByTestId(`thread-notes-badge-${codeThread.id}`),
      ).toBeInTheDocument();
    });
    expect(within(notesSection).queryByTestId(`agents-thread-row-${codeThread.id}`)).toBeNull();
    expect(notesToggle).toHaveAttribute('aria-pressed', 'true');

    // Sending a prompt forwards notesAccess: true, agentId, and envMode to acp_thread_send
    const polishPrompt = 'Zsynchronizuj kod z notatkami ąćęłńóśźż';
    fireEvent.change(within(composer).getByTestId('chat-composer-input'), {
      target: { value: polishPrompt },
    });
    fireEvent.click(within(composer).getByTestId('chat-send'));

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_thread_send',
        expect.objectContaining({
          threadId: codeThread.id,
          prompt: polishPrompt,
          notesAccess: true,
          agentId: 'claude',
          envMode: 'local',
          mode: 'build',
          project: 'brulion',
        }),
        undefined,
      );
    });
  });

  it('auto-starts an ACP thread with worktree + base branch (with Polish diacritics) without touching the ACP tab, and supports Scratch mode', async () => {
    const emptyCodeThread = makeCodeThread({
      id: 'thread-auto-worktree-1',
      title: 'New worktree thread',
      project: 'brulion',
      mode: 'build',
      notesAccess: false,
      envMode: 'local',
      acpAgentId: undefined,
      model: '',
      messages: [],
    });
    const spy = createSpyPlatformTransport('linux', [emptyCodeThread]);

    const harness = installMockTauriHarness((cmd, args) => {
      if (cmd === 'acp_thread_send') {
        const prompt = String(args.prompt ?? '');
        const tid = String(args.threadId ?? emptyCodeThread.id);
        return {
          routed: true,
          sessionId: `acp_auto_${args.envMode ?? 'local'}`,
          threadId: tid,
          agentId: String(args.agentId ?? 'claude'),
          agentName: 'Claude Code',
          status: 'working',
          notesAccess: Boolean(args.notesAccess),
          envMode: String(args.envMode ?? 'local'),
          ...(args.envMode === 'worktree'
            ? {
                worktreePath: '/tmp/brulion-wt-1',
                branch: 'acp/worktree-zolc',
              }
            : {}),
          ...(prompt ? {} : {}),
        };
      }
      return defaultNativeStubs(cmd);
    });

    const client = new BrulionClient(spy.transport);
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en', activeThreadId: emptyCodeThread.id });
    spy.rpcCalls.length = 0;

    render(<AgentsView />);

    // Wait for ACP agent auto-selection and git branches to load
    await waitFor(() => {
      expect(screen.getByTestId('agents-model-picker-btn')).toHaveTextContent('Claude Code');
    });

    // Switch env mode from Local -> Worktree
    const envToggle = screen.getByTestId('agents-env-mode-toggle');
    expect(envToggle).toHaveAttribute('data-env-mode', 'local');
    fireEvent.click(envToggle);
    expect(envToggle).toHaveAttribute('data-env-mode', 'worktree');

    // Choose base branch in agents-base-branch-select
    const baseBranchSelect = await screen.findByTestId('agents-base-branch-select');
    fireEvent.change(baseBranchSelect, { target: { value: 'develop' } });
    expect((baseBranchSelect as HTMLSelectElement).value).toBe('develop');

    // Submit prompt with Polish diacritics directly (never opening the manual ACP tab)
    const polishPrompt = 'Dodaj moduł żółć ąćęłńóśźż';
    const composer = screen.getByTestId('agents-floating-composer');
    fireEvent.change(within(composer).getByTestId('chat-composer-input'), {
      target: { value: polishPrompt },
    });
    fireEvent.click(within(composer).getByTestId('chat-send'));

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_thread_send',
        expect.objectContaining({
          prompt: polishPrompt,
          agentId: 'claude',
          envMode: 'worktree',
          baseBranch: 'develop',
          notesAccess: false,
          mode: 'build',
        }),
        undefined,
      );
    });
    expect(spy.rpcCalls.some((c) => c.method === 'agents.send')).toBe(false);

    // Finish the worktree turn cleanly so we can start a Scratch thread
    act(() => {
      harness.emitEvent(ACP_EVENT, {
        sessionId: 'acp_auto_worktree',
        kind: 'done',
        turnId: 'turn_wt_1',
        text: 'Gotowe w worktree.',
        status: 'ready',
        stopReason: 'end_turn',
        timestampMs: Date.now(),
      });
    });
    await waitFor(() => {
      expect(useAppStore.getState().activeAiStream).toBeNull();
    });

    // Start a Scratch thread (envMode: 'scratch') from sidebar
    fireEvent.click(screen.getByTestId('agents-new-scratch-thread-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('agents-env-mode-toggle')).toHaveAttribute(
        'data-env-mode',
        'scratch',
      );
    });
    expect(screen.getByTestId('agents-env-mode-toggle')).toHaveTextContent('No project (scratch)');
    expect(screen.queryByTestId('agents-scratch-label')).toBeNull();

    const scratchPrompt = 'Szybki skrypt bez repozytorium ąćęłńóśźż';
    const scratchComposer = screen.getByTestId('agents-floating-composer');
    fireEvent.change(within(scratchComposer).getByTestId('chat-composer-input'), {
      target: { value: scratchPrompt },
    });
    fireEvent.click(within(scratchComposer).getByTestId('chat-send'));

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_thread_send',
        expect.objectContaining({
          prompt: scratchPrompt,
          agentId: 'claude',
          envMode: 'scratch',
          notesAccess: false,
          mode: 'build',
          project: 'scratch',
        }),
        undefined,
      );
    });
  });

  it('manages custom ACP agents in AcpAgentsManagerModal (open via strip & picker footer, add, select, remove, protect built-ins)', async () => {
    const codeThread = makeCodeThread({
      id: 'thread-mgr-1',
      model: '',
      acpAgentId: undefined,
    });
    const spy = createSpyPlatformTransport('linux', [codeThread]);
    let agentsList: AcpAgentInfoDto[] = makeBuiltinAcpAgents([]);

    const harness = installMockTauriHarness((cmd, args) => {
      if (cmd === 'acp_discover_agents') {
        return { agents: agentsList };
      }
      if (cmd === 'acp_agents_manage') {
        if (args.action === 'add') {
          const id = String(args.id ?? '');
          const name = String(args.name ?? id);
          const commandStr = String(args.command ?? '');
          const parts = commandStr.split(/\s+/).filter(Boolean);
          const customAgent: AcpAgentInfoDto = {
            id,
            name,
            command: parts[0] ?? commandStr,
            args: parts.slice(1),
            installed: true,
            resolvedPath: `/usr/local/bin/${parts[0] ?? id}`,
            protocol: 'acp',
          };
          agentsList = [...agentsList, customAgent];
          return {
            agents: agentsList,
            customAgents: [
              { id, name, command: customAgent.command, args: customAgent.args },
            ],
          };
        }
        if (args.action === 'remove') {
          const id = String(args.id ?? '');
          agentsList = agentsList.filter((a) => a.id !== id);
          return {
            agents: agentsList,
            customAgents: [],
          };
        }
        return { agents: agentsList, customAgents: [] };
      }
      return defaultNativeStubs(cmd);
    });

    const client = new BrulionClient(spy.transport);
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en', activeThreadId: codeThread.id });

    render(<AgentsView />);

    // With zero installed ACP agents, setup strip appears with Manage ACP agents button
    const setupStrip = await screen.findByTestId('agents-acp-setup-strip');
    const openFromStripBtn = within(setupStrip).getByTestId('agents-open-acp-manager-btn');
    fireEvent.click(openFromStripBtn);

    let modal = await screen.findByTestId('acp-agents-manager-modal');
    expect(within(modal).getByTestId('acp-manager-no-installed')).toBeInTheDocument();
    fireEvent.click(within(modal).getByTestId('acp-manager-close-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('acp-agents-manager-modal')).toBeNull();
    });

    // Also open modal via the model picker footer button
    fireEvent.click(screen.getByTestId('agents-model-picker-btn'));
    const picker = await screen.findByTestId('agents-model-picker');
    fireEvent.click(within(picker).getByTestId('agents-model-footer-manage-acp'));

    modal = await screen.findByTestId('acp-agents-manager-modal');

    // Built-in agents have NO remove button
    for (const builtinId of ['antigravity', 'claude', 'codex', 'opencode', 'gemini']) {
      expect(within(modal).getByTestId(`acp-manager-agent-${builtinId}`)).toBeInTheDocument();
      expect(within(modal).queryByTestId(`acp-manager-remove-${builtinId}`)).toBeNull();
    }

    // Add a custom ACP agent with Polish diacritics
    fireEvent.change(within(modal).getByTestId('acp-custom-id-input'), {
      target: { value: 'grok-build' },
    });
    fireEvent.change(within(modal).getByTestId('acp-custom-name-input'), {
      target: { value: 'Grok Żółć' },
    });
    fireEvent.change(within(modal).getByTestId('acp-custom-command-input'), {
      target: { value: 'grok-build acp' },
    });
    fireEvent.click(within(modal).getByTestId('acp-custom-add-btn'));

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_agents_manage',
        {
          action: 'add',
          id: 'grok-build',
          name: 'Grok Żółć',
          command: 'grok-build acp',
        },
        undefined,
      );
    });

    // Custom agent appears with its remove button and can be selected
    const customRow = await within(modal).findByTestId('acp-manager-agent-grok-build');
    expect(customRow).toHaveTextContent('Grok Żółć');
    expect(within(customRow).getByTestId('acp-manager-remove-grok-build')).toBeInTheDocument();

    fireEvent.click(within(customRow).getByTestId('acp-manager-select-grok-build'));
    await waitFor(() => {
      expect(screen.getByTestId('agents-model-picker-btn')).toHaveTextContent('Grok Żółć');
    });
    // Setup strip hides once an installed agent exists
    expect(screen.queryByTestId('agents-acp-setup-strip')).toBeNull();

    // Remove the custom agent
    fireEvent.click(within(customRow).getByTestId('acp-manager-remove-grok-build'));
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_agents_manage',
        {
          action: 'remove',
          id: 'grok-build',
        },
        undefined,
      );
    });
    await waitFor(() => {
      expect(within(modal).queryByTestId('acp-manager-agent-grok-build')).toBeNull();
    });
  });

  it('controls live ACP session options via AgentsAcpOptionsBar and keeps composer unlocked for Queue, Steer, and Resume Queue while working', async () => {
    const liveThread = makeCodeThread({
      id: 'thread-live-opts-1',
      title: 'Live session controls',
      acpAgentId: 'claude',
      model: 'Claude Code',
    });
    const spy = createSpyPlatformTransport('linux', [liveThread]);

    let sessionStatus = 'ready';
    let queuedPrompts: string[] = [];
    let queueHeld = false;
    let sessionInfo: AcpSessionInfoDto = {
      title: 'Live session controls',
      options: [
        {
          id: 'model',
          name: 'Model',
          boolean: false,
          currentValue: 'sonnet-4-5',
          choices: [
            { value: 'sonnet-4-5', name: 'Claude Sonnet 4.5' },
            { value: 'opus-4-1', name: 'Claude Opus 4.1' },
          ],
          via: 'config',
        },
        {
          id: 'thinking',
          name: 'Deep Thinking',
          boolean: true,
          currentValue: false,
          choices: [],
          via: 'config',
        },
      ],
      commands: [],
    };

    const harness = installMockTauriHarness((cmd, args) => {
      if (cmd === 'acp_thread_session') {
        return {
          linked: true,
          sessionId: 'acp_live_opt_1',
          threadId: liveThread.id,
          agentId: 'claude',
          agentName: 'Claude Code',
          status: sessionStatus,
          notesAccess: false,
          pendingApprovals: [],
          sessionInfo,
          queuedPrompts,
          queueHeld,
        };
      }
      if (cmd === 'acp_session_set_option') {
        const optId = String(args.optionId ?? '');
        const val = String(args.value ?? '');
        sessionInfo = {
          ...sessionInfo,
          options: sessionInfo.options.map((opt) =>
            opt.id === optId
              ? { ...opt, currentValue: opt.boolean ? val === 'true' : val }
              : opt,
          ),
        };
        return { ok: true, sessionInfo };
      }
      if (cmd === 'acp_thread_send') {
        const prompt = String(args.prompt ?? '');
        const deliveryMode = String(args.deliveryMode ?? 'send');
        if (deliveryMode === 'queue') {
          queuedPrompts = [...queuedPrompts, prompt];
          queueHeld = true;
          return {
            routed: true,
            sessionId: 'acp_live_opt_1',
            threadId: liveThread.id,
            agentId: 'claude',
            agentName: 'Claude Code',
            status: 'working',
            queued: true,
            queuedPrompts,
          };
        }
        return {
          routed: true,
          sessionId: 'acp_live_opt_1',
          threadId: liveThread.id,
          agentId: 'claude',
          agentName: 'Claude Code',
          status: 'working',
          queued: false,
          queuedPrompts,
        };
      }
      if (cmd === 'acp_session_resume_queue') {
        queuedPrompts = [];
        queueHeld = false;
        return {
          ok: true,
          queuedPrompts: [],
          queueHeld: false,
          status: 'working',
        };
      }
      return defaultNativeStubs(cmd);
    });

    const client = new BrulionClient(spy.transport);
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en', activeThreadId: liveThread.id });

    render(<AgentsView />);

    // 1. Live ACP session options bar renders choice & boolean controls
    const optionsBar = await screen.findByTestId('agents-acp-options-bar');
    const modelOptBtn = within(optionsBar).getByTestId('agents-acp-opt-model');
    expect(modelOptBtn).toHaveTextContent('Claude Sonnet 4.5');

    fireEvent.click(modelOptBtn);
    const modelMenu = await within(optionsBar).findByTestId('agents-acp-opt-menu-model');
    fireEvent.click(within(modelMenu).getByTestId('agents-acp-opt-model-choice-opus-4-1'));

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_set_option',
        {
          sessionId: 'acp_live_opt_1',
          optionId: 'model',
          value: 'opus-4-1',
        },
        undefined,
      );
    });
    await waitFor(() => {
      expect(modelOptBtn).toHaveTextContent('Claude Opus 4.1');
    });

    // Toggle boolean option
    const thinkingBtn = within(optionsBar).getByTestId('agents-acp-opt-thinking');
    expect(thinkingBtn).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(thinkingBtn);

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_set_option',
        {
          sessionId: 'acp_live_opt_1',
          optionId: 'thinking',
          value: 'true',
        },
        undefined,
      );
    });
    await waitFor(() => {
      expect(thinkingBtn).toHaveAttribute('aria-pressed', 'true');
    });

    // 2. When linked ACP session is working, composer stays unlocked for Queue & Steer
    sessionStatus = 'working';
    act(() => {
      harness.emitEvent(ACP_EVENT, {
        sessionId: 'acp_live_opt_1',
        kind: 'delta',
        turnId: 'turn_live_1',
        text: 'Analizuję pliki…',
        status: 'working',
        timestampMs: Date.now(),
      });
    });

    const queueBtn = await screen.findByTestId('chat-queue-btn');
    const steerBtn = screen.getByTestId('chat-steer-btn');
    const composerInput = screen.getByTestId('chat-composer-input') as HTMLTextAreaElement;
    expect(composerInput).not.toBeDisabled();

    // Queue a prompt with Polish diacritics
    const queuedText = 'Zakolejkuj test żółć ąćęłńóśźż';
    fireEvent.change(composerInput, { target: { value: queuedText } });
    fireEvent.click(queueBtn);

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_thread_send',
        expect.objectContaining({
          threadId: liveThread.id,
          prompt: queuedText,
          deliveryMode: 'queue',
        }),
        undefined,
      );
    });

    // AgentsQueueBar displays queued prompt and Resume queue button
    const queueBar = await screen.findByTestId('agents-queue-bar');
    expect(queueBar).toHaveTextContent(queuedText);
    expect(within(queueBar).getByTestId('agents-queue-held-badge')).toBeInTheDocument();
    const resumeBtn = within(queueBar).getByTestId('agents-queue-resume-btn');

    // Steer immediately while still working
    const steerText = 'Zmień podejście na testy ąćęłńóśźż';
    fireEvent.change(composerInput, { target: { value: steerText } });
    fireEvent.click(steerBtn);

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_thread_send',
        expect.objectContaining({
          threadId: liveThread.id,
          prompt: steerText,
          deliveryMode: 'steer',
        }),
        undefined,
      );
    });

    // Resume held queue
    fireEvent.click(resumeBtn);
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_resume_queue',
        { sessionId: 'acp_live_opt_1' },
        undefined,
      );
    });
    await waitFor(() => {
      expect(screen.queryByTestId('agents-queue-bar')).toBeNull();
    });
  });

  it('delegates to another ACP agent via agents-delegate-btn and /delegate, renders indented child in sidebar, and navigates back via agents-parent-thread-link', async () => {
    const parentThread = makeCodeThread({
      id: 'thread-parent-1',
      title: 'Główny wątek żółć',
      project: 'brulion',
      mode: 'build',
      acpAgentId: 'claude',
      model: 'Claude Code',
      notesAccess: false,
      envMode: 'local',
    });
    const spy = createSpyPlatformTransport('linux', [parentThread]);
    const childThreadId = 'thread-child-codex-1';

    const harness = installMockTauriHarness((cmd, args) => {
      if (cmd === 'acp_thread_delegate') {
        const prompt = String(args.prompt ?? '');
        const childThread: AgentThread = {
          id: childThreadId,
          parentThreadId: String(args.parentThreadId),
          title: prompt,
          project: 'brulion',
          model: 'Codex',
          acpAgentId: String(args.targetAgentId),
          mode: 'build',
          notesAccess: Boolean(args.notesAccess),
          envMode: args.envMode === 'worktree' ? 'worktree' : 'local',
          branch: 'acp/codex-zolc',
          worktreePath: '/tmp/brulion-wt-child',
          state: 'working',
          updatedAgo: 'now',
          updatedAtMs: Date.now(),
          unread: false,
          changedFilesCount: 0,
          messages: [
            {
              id: 'm-child-u1',
              role: 'user',
              text: prompt,
              timestamp: '10:15',
            },
          ],
        };
        spy.setThreads([...spy.getThreads(), childThread]);
        return {
          routed: true,
          sessionId: 'acp_child_sess_1',
          threadId: childThreadId,
          agentId: String(args.targetAgentId),
          agentName: 'Codex',
          status: 'working',
          notesAccess: Boolean(args.notesAccess),
          envMode: String(args.envMode ?? 'worktree'),
          branch: 'acp/codex-zolc',
          worktreePath: '/tmp/brulion-wt-child',
        };
      }
      if (cmd === 'acp_thread_session') {
        if (args.threadId === childThreadId) {
          return {
            linked: true,
            sessionId: 'acp_child_sess_1',
            threadId: childThreadId,
            agentId: 'codex',
            agentName: 'Codex',
            status: 'working',
            notesAccess: true,
            branch: 'acp/codex-zolc',
            worktreePath: '/tmp/brulion-wt-child',
            pendingApprovals: [],
          };
        }
        return { linked: false, pendingApprovals: [] };
      }
      return defaultNativeStubs(cmd);
    });

    const client = new BrulionClient(spy.transport);
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en', activeThreadId: parentThread.id });

    render(<AgentsView />);

    // Wait for ACP agents to load so delegate modal has Claude Code + Codex
    await waitFor(() => {
      expect(screen.getByTestId('agents-model-picker-btn')).toHaveTextContent('Claude Code');
    });

    // 1. Opening via header agents-delegate-btn
    fireEvent.click(screen.getByTestId('agents-delegate-btn'));
    let modal = await screen.findByTestId('acp-delegate-modal');
    expect(within(modal).getByTestId('acp-delegate-prompt-input')).toHaveValue('');
    fireEvent.click(within(modal).getByTestId('acp-delegate-close-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('acp-delegate-modal')).toBeNull();
    });

    // 2. Typing `/delegate Sprawdź żółć` opens the prefilled modal WITHOUT sending a chat turn
    const composer = screen.getByTestId('agents-floating-composer');
    fireEvent.change(within(composer).getByTestId('chat-composer-input'), {
      target: { value: '/delegate Sprawdź żółć' },
    });
    fireEvent.click(within(composer).getByTestId('chat-send'));

    modal = await screen.findByTestId('acp-delegate-modal');
    expect(within(modal).getByTestId('acp-delegate-prompt-input')).toHaveValue('Sprawdź żółć');
    expect(harness.calls.some((c) => c.cmd === 'acp_thread_send')).toBe(false);
    // The composer is empty by now: Escape asks before the only copy of the task goes.
    fireEvent.keyDown(within(modal).getByTestId('acp-delegate-prompt-input'), { key: 'Escape' });
    fireEvent.click(within(modal).getByTestId('acp-delegate-discard-keep'));
    expect(within(modal).getByTestId('acp-delegate-prompt-input')).toHaveValue('Sprawdź żółć');

    // 3. Pick Codex, choose worktree, toggle Notes access ON, and submit
    // Verify composer, header, and delegate modal each expose a unique notes-access testid
    expect(screen.getAllByTestId('agents-notes-access-toggle')).toHaveLength(1);
    expect(screen.getAllByTestId('agents-header-notes-access-toggle')).toHaveLength(1);
    expect(screen.getAllByTestId('acp-delegate-notes-access-toggle')).toHaveLength(1);
    fireEvent.click(within(modal).getByTestId('acp-delegate-agent-codex'));
    fireEvent.click(within(modal).getByTestId('acp-delegate-env-worktree'));
    const modalNotesToggle = within(modal).getByTestId('acp-delegate-notes-access-toggle');
    expect(modalNotesToggle).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(modalNotesToggle);
    expect(modalNotesToggle).toHaveAttribute('aria-pressed', 'true');

    fireEvent.click(within(modal).getByTestId('acp-delegate-submit-btn'));

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_thread_delegate',
        {
          parentThreadId: parentThread.id,
          targetAgentId: 'codex',
          prompt: 'Sprawdź żółć',
          notesAccess: true,
          envMode: 'worktree',
        },
        undefined,
      );
    });

    // 4. Child thread renders indented under parent in sidebar and header links back to parent
    const projectFolder = screen.getByTestId('agents-project-folder-brulion');
    const childRow = await within(projectFolder).findByTestId(
      `agents-thread-row-${childThreadId}`,
    );
    const parentRow = within(projectFolder).getByTestId(`agents-thread-row-${parentThread.id}`);

    expect(childRow.className).toContain('t3-thread-row--child');
    expect(parentRow.compareDocumentPosition(childRow) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(
      within(childRow).getByTestId(`thread-notes-badge-${childThreadId}`),
    ).toBeInTheDocument();

    const parentLink = await screen.findByTestId('agents-parent-thread-link');
    expect(parentLink).toHaveTextContent('Główny wątek żółć');

    // Clicking agents-parent-thread-link navigates back to the parent thread
    fireEvent.click(parentLink);
    await waitFor(() => {
      expect(useAppStore.getState().activeThreadId).toBe(parentThread.id);
    });
    expect(screen.queryByTestId('agents-parent-thread-link')).toBeNull();
    expect(parentRow).toHaveAttribute('aria-current', 'true');
  });
});
