// Variant A (Unified T3 Code + Normative Nocny 2) and Mobile UI regression suite.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { loadLanguage } from '@/i18n';
import {
  BrulionClient,
  createMockTransport,
  type AgentThread,
  type CodeProjectDto,
  type GitStatusDto,
  type RemoteHostStateDto,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';
import { CodeView, computeHasRemote } from './CodeView';

function setViewport(width: number, height = 820) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  Object.defineProperty(window, 'innerHeight', { writable: true, configurable: true, value: height });
  window.dispatchEvent(new Event('resize'));
}

const DEFAULT_PROJECT: CodeProjectDto = {
  id: 'proj_brulion',
  name: 'brulion',
  rootPath: '/home/jan/brulion',
  addedAt: '2026-12-18 09:00',
  isGitRepo: true,
  currentBranch: 'feat/unified-agents',
  dirtyCount: 1,
};

const DEFAULT_GIT_STATUS: GitStatusDto = {
  isGitRepo: true,
  branch: 'feat/unified-agents',
  detached: false,
  initial: false,
  upstream: 'origin/feat/unified-agents',
  ahead: 1,
  behind: 0,
  staged: [],
  unstaged: [
    {
      path: 'web/src/views/AgentsView.tsx',
      oldPath: '',
      status: 'modified',
      letter: 'M',
      stagedCode: '.',
      unstagedCode: 'M',
    },
  ],
  untracked: [],
  branches: [
    {
      name: 'main',
      current: false,
      remote: false,
      upstream: 'origin/main',
      ahead: 0,
      behind: 0,
      oid: 'abc1234',
    },
    {
      name: 'feat/unified-agents',
      current: true,
      remote: false,
      upstream: 'origin/feat/unified-agents',
      ahead: 1,
      behind: 0,
      oid: 'def5678',
    },
  ],
  worktrees: [],
  recentCommits: [
    {
      oid: 'def5678901234567',
      shortOid: 'def5678',
      authorName: 'Jan',
      authorEmail: 'jan@example.org',
      authorTime: 1_765_200_000,
      subject: 'Unify Agents right dock',
    },
  ],
};

function makeThread(overrides: Partial<AgentThread> = {}): AgentThread {
  return {
    id: 'th-brulion-1',
    title: 'Implement Variant A right dock',
    project: 'brulion',
    branch: 'feat/unified-agents',
    model: 'Claude Code',
    acpAgentId: 'claude',
    mode: 'build',
    state: 'idle',
    updatedAgo: '10:00',
    updatedAtMs: 1_765_200_000_000,
    unread: false,
    changedFilesCount: 1,
    messages: [
      {
        id: 'u-1',
        role: 'user',
        text: 'Inspect web/src/views/AgentsView.tsx',
        timestamp: '10:00',
      },
      {
        id: 'a-1',
        role: 'assistant',
        text: 'Updated `web/src/views/AgentsView.tsx:42` with the right dock.',
        timestamp: '10:01',
      },
    ],
    ...overrides,
  };
}

function createTauriTransport(threads: AgentThread[]): RpcTransport {
  const base = createMockTransport();
  return {
    kind: 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'agents.list') {
        const res = (await base.call(method, params)) as RpcResult<'agents.list'>;
        return {
          ...res,
          threads: threads.map((th) => ({ ...th, messages: [...th.messages] })),
          devices: [],
        } as RpcResult<M>;
      }
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return { ...(res as RpcResult<'app.bootstrap'>), platform: 'linux' } as RpcResult<M>;
      }
      return res;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

function installTauriStub(handler: (cmd: string, args: Record<string, unknown>) => unknown) {
  let nextId = 1;
  const calls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    calls.push({ cmd, args });
    if (cmd === 'plugin:event|listen') return nextId++;
    if (cmd === 'plugin:event|unlisten') return undefined;
    return handler(cmd, args);
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => nextId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
  return { invoke, calls };
}

function baseNativeStub(cmd: string): unknown {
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
      return {
        agents: [
          {
            id: 'claude',
            name: 'Claude Code',
            command: 'claude-agent-acp',
            args: [],
            installed: true,
            resolvedPath: '/usr/bin/claude-agent-acp',
            protocol: 'acp',
          },
        ],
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
    case 'code_projects_list':
      return [DEFAULT_PROJECT];
    case 'code_git_status':
      return DEFAULT_GIT_STATUS;
    case 'code_git_checkpoint':
      return { ok: true, message: '', checkpoints: [] };
    case 'code_files_list':
      return {
        files: [
          {
            path: 'web/src/views/AgentsView.tsx',
            name: 'AgentsView.tsx',
            language: 'typescript',
            score: 100,
            sizeBytes: 1200,
          },
        ],
        totalCount: 1,
        truncated: false,
      };
    case 'code_file_read':
      return {
        path: 'web/src/views/AgentsView.tsx',
        language: 'typescript',
        isBinary: false,
        truncated: false,
        sizeBytes: 42,
        lines: ['export function AgentsView() {}'],
      };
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

beforeEach(async () => {
  window.localStorage.clear();
  setViewport(1280, 820);
  await loadLanguage('en');
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('Variant A: Unified Right Dock, Live ACP Tools/Approvals, Shortcuts, Offline Cache & Mobile UX', () => {
  it('mounts segmented Changes | Files | History right dock with zero duplicate sidebar and handles Ctrl+D, branch popover, F2 rename, and German Notizen', async () => {
    const stub = installTauriStub((cmd, args) => {
      if (cmd === 'code_git_switch_branch') {
        return {
          ...DEFAULT_GIT_STATUS,
          branch: String(args.branch ?? 'main'),
          branches: DEFAULT_GIT_STATUS.branches.map((b) => ({
            ...b,
            current: b.name === String(args.branch),
          })),
        };
      }
      return baseNativeStub(cmd);
    });

    const projectThread = makeThread();
    const germanNotesThread = makeThread({
      id: 'th-notizen-1',
      title: 'Wochenrückblick',
      project: 'Notizen',
      branch: undefined,
      mode: 'notes',
      changedFilesCount: 0,
    });
    const client = new BrulionClient(createTauriTransport([projectThread, germanNotesThread]));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    useAppStore.setState({ language: 'en', activeThreadId: projectThread.id });

    render(<AgentsView />);

    // German 'Notizen' thread belongs in the Notes section (not Projects)
    const notesSection = screen.getByTestId('agents-section-notes');
    expect(within(notesSection).getByText('Wochenrückblick')).toBeInTheDocument();

    // Ctrl+D opens the Variant A unified right dock with Changes | Files | History tabs and ZERO second sidebar
    fireEvent.keyDown(window, { key: 'd', ctrlKey: true });
    const rightDock = await screen.findByTestId('agents-diff-panel');
    expect(within(rightDock).getByTestId('agents-code-right-panel')).toBeInTheDocument();
    expect(document.querySelector('.code-rail')).toBeNull();
    expect(screen.queryByTestId('agents-code-workspace')).toBeNull();

    // Switch across Changes -> Files -> History tabs inside the right dock
    fireEvent.click(within(rightDock).getByRole('tab', { name: /Files/i }));
    expect(await within(rightDock).findByTestId('code-files-panel')).toBeInTheDocument();
    fireEvent.click(within(rightDock).getByRole('tab', { name: /History/i }));
    expect(await within(rightDock).findByTestId('code-history-panel')).toBeInTheDocument();

    // Clicking a project folder keeps unified thread canvas (never swaps to double-sidebar Code screen)
    fireEvent.click(screen.getByTestId('agents-unified-project-proj_brulion'));
    expect(screen.getByTestId('agents-view')).toHaveAttribute('data-main-view', 'thread');
    expect(document.querySelector('.code-rail')).toBeNull();

    // Interactive branch switcher popover in BranchToolbar switches branch via code_git_switch_branch
    const branchBtn = screen.getByTestId('agents-project-branch');
    fireEvent.click(branchBtn);
    const branchPopover = await screen.findByTestId('agents-branch-popover');
    fireEvent.click(within(branchPopover).getByTestId('agents-branch-option-main'));
    await waitFor(() => {
      expect(stub.invoke).toHaveBeenCalledWith(
        'code_git_switch_branch',
        { projectId: 'proj_brulion', branch: 'main', create: false },
        undefined,
      );
    });

    // F2 opens inline header rename on the active thread
    fireEvent.keyDown(window, { key: 'F2' });
    expect(await screen.findByTestId('agents-header-rename-input')).toBeInTheDocument();
    fireEvent.keyDown(screen.getByTestId('agents-header-rename-input'), { key: 'Escape' });

    // Ctrl+Shift+] navigates to next thread
    fireEvent.keyDown(window, { key: ']', ctrlKey: true, shiftKey: true });
    await waitFor(() => {
      expect(useAppStore.getState().activeThreadId).toBe('th-notizen-1');
    });
  });

  it('renders live ACP tool calls (collapsed done + open running), plan-anchored BiDi-checked approval card with sequential 1/2 key caps, and Esc stop', async () => {
    const stub = installTauriStub((cmd) => {
      if (cmd === 'acp_thread_session') {
        return {
          linked: true,
          sessionId: 'acp_live_tools',
          threadId: 'th-brulion-1',
          agentId: 'claude',
          agentName: 'Claude Code',
          workingDir: '/home/jan/brulion',
          status: 'waiting_approval',
          activity: {
            plan: [
              { content: 'Read configuration', status: 'completed' },
              { content: 'Apply patch and run tests', status: 'in_progress' },
            ],
            tools: [
              {
                id: 'tool_1',
                title: 'read_file',
                kind: 'read',
                status: 'completed',
                paths: ['web/src/views/AgentsView.tsx'],
                output: 'line 1',
              },
              {
                id: 'tool_2',
                title: 'cargo test',
                kind: 'execute',
                status: 'in_progress',
                paths: ['rust/Cargo.toml'],
                output: 'running 12 tests…',
              },
            ],
          },
          pendingApprovals: [
            {
              requestId: 'perm_bidi_1',
              title: 'Run shell command',
              kind: 'execute',
              details: 'echo "safe \u202E live"',
              plan: '',
              options: [
                { id: 'allow-once', name: 'Allow once', kind: 'allow_once' },
                { id: 'reject-once', name: 'Reject', kind: 'reject_once' },
              ],
              diffs: [],
            },
          ],
        };
      }
      if (cmd === 'acp_session_respond_permission') return { ok: true };
      if (cmd === 'acp_session_cancel') return { ok: true };
      return baseNativeStub(cmd);
    });

    const thread = makeThread({ state: 'working' });
    const client = new BrulionClient(createTauriTransport([thread]));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    useAppStore.setState({ language: 'en', activeThreadId: thread.id });

    render(<AgentsView />);

    // Live ACP tool calls: 1 completed call collapsed under expandable summary, 1 active call open
    const toolsWrap = await screen.findByTestId('agents-live-acp-tools');
    const doneSummary = within(toolsWrap).getByTestId('agents-live-acp-tools-done-summary');
    expect(doneSummary).toHaveAttribute('aria-expanded', 'false');
    expect(within(toolsWrap).queryByTestId('acp-tool-call-0')).toBeNull();
    const runningTool = within(toolsWrap).getByTestId('acp-tool-call-1');
    expect(runningTool).toHaveAttribute('open');
    expect(runningTool).toHaveTextContent('cargo test');

    // Expanding completed tools reveals the completed row
    fireEvent.click(doneSummary);
    expect(within(toolsWrap).getByTestId('acp-tool-call-0')).toHaveTextContent('read_file');

    // Approval card is anchored directly under the waiting plan step inside agents-acp-approval-anchor
    const anchor = screen.getByTestId('agents-acp-approval-anchor');
    const card = within(anchor).getByTestId('acp-approval-card');

    // Trojan Source BiDi warning is shown on the approval card
    expect(within(card).getByTestId('acp-approval-invisible-warning')).toBeInTheDocument();

    // Only 2 options (no allow_always): Reject gets key-cap "2" (not "3") and uses outlined ghost+danger class
    expect(within(card).queryByTestId('acp-approval-always-btn')).toBeNull();
    const rejectBtn = within(card).getByTestId('acp-approval-reject-btn');
    expect(rejectBtn).toHaveTextContent('2');
    expect(rejectBtn.className).toContain('b-btn--ghost');
    expect(rejectBtn.className).toContain('t3-approval-btn--danger');

    // Working thread exposes Stop button (not disabled spinner) with Esc tooltip
    const stopBtn = screen.getByTestId('chat-stop');
    expect(stopBtn).toBeInTheDocument();

    // Pressing "2" rejects the approval cleanly
    fireEvent.keyDown(window, { key: '2' });
    await waitFor(() => {
      expect(stub.invoke).toHaveBeenCalledWith(
        'acp_session_respond_permission',
        { sessionId: 'acp_live_tools', requestId: 'perm_bidi_1', approved: false },
        undefined,
      );
    });

    // Pressing Escape stops the active working turn
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(stub.invoke).toHaveBeenCalledWith(
        'acp_session_cancel',
        { sessionId: 'acp_live_tools' },
        undefined,
      );
    });
  });

  it('keeps offline-cached remote host threads visible in sidebar, suppresses 3rd top bar on phone remote thread, and respects active project on phone + button', async () => {
    const offlineHost: RemoteHostStateDto = {
      deviceId: 'dev_desktop',
      name: 'Biuro-PC',
      host: 'biuro.tail.ts.net',
      url: 'http://biuro.tail.ts.net:8790',
      online: false,
      appAvailable: false,
      features: ['chats'],
      revision: 3,
      chats: [
        {
          path: 'AI/thread--cached.md',
          name: 'Cached Tailscale review',
          partner: 'claude',
          partnerName: 'Claude Code',
          state: 'idle',
          status: '',
          question: '',
          failure: '',
          project: 'brulion',
          worktree: '',
          branch: 'main',
          messages: 4,
          waiting: 0,
          held: false,
          ended: '10m ago',
          changed: 0,
        },
      ],
      agents: [],
      projects: [],
    };

    installTauriStub((cmd) => {
      if (cmd === 'acp_devices_manage') {
        return {
          ok: true,
          action: 'status',
          tailscale: {
            available: true,
            running: true,
            backendState: 'Running',
            dnsName: 'phone.tail.ts.net',
            hostName: 'phone',
            login: 'jan',
            displayName: 'Jan',
            tailnet: 'jan.ts.net',
            peers: [],
          },
          devices: [
            {
              id: 'dev_desktop',
              name: 'Biuro-PC',
              host: 'biuro.tail.ts.net',
              url: 'http://biuro.tail.ts.net:8790',
              hasToken: true,
              tailnetTrusted: true,
              trustReason: '',
              deviceKind: 'computer',
              scopes: ['see', 'steer'],
              agents: [],
              pairedAt: '2026-12-15T10:00:00Z',
            },
          ],
          notebookOffers: [],
        };
      }
      if (cmd === 'acp_remote_overview') {
        return { devices: [offlineHost] };
      }
      if (cmd === 'acp_remote_thread_read') {
        return {
          deviceId: 'dev_desktop',
          path: 'AI/thread--cached.md',
          revision: 3,
          chat: offlineHost.chats[0],
          messages: [
            { id: 'm1', role: 'assistant', text: 'Cached message while sleeping.', timestamp: '10:00' },
          ],
          pageLoaded: true,
        };
      }
      return baseNativeStub(cmd);
    });

    const projectThread = makeThread();
    const client = new BrulionClient(createTauriTransport([projectThread]));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    useAppStore.setState({ language: 'en', activeThreadId: projectThread.id });

    // 1. Desktop sidebar keeps offline-cached threads visible and clickable
    const desktop = render(<AgentsView />);
    const offlineBadge = await screen.findByTestId('agents-remote-offline-badge-dev_desktop');
    expect(offlineBadge).toBeInTheDocument();
    const cachedRow = screen.getByTestId('agents-remote-thread-dev_desktop-0');
    expect(cachedRow).toHaveTextContent('Cached Tailscale review');
    desktop.unmount();

    // 2. Phone (412x915): + button respects active project, and opening a remote thread suppresses agents-mobile-bar
    setViewport(412, 915);
    const sendSpy = vi.fn(async () => {});
    useAppStore.setState({ sendAgentMessage: sendSpy, activeThreadId: projectThread.id } as never);
    render(<AgentsView compact />);

    // Phone + button starts a new thread in the active project ('brulion'), not hardcoded 'Notes'
    fireEvent.click(screen.getByTestId('agents-mobile-new-thread-btn'));
    await waitFor(() => {
      expect(sendSpy).toHaveBeenCalledWith(expect.objectContaining({ project: 'brulion' }));
    });

    // Opening the offline cached remote thread hides agents-mobile-bar (no 3rd stacked top bar!)
    fireEvent.click(screen.getByTestId('agents-mobile-threads-btn'));
    const sheet = await screen.findByTestId('agents-mobile-threads-sheet');
    fireEvent.click(within(sheet).getByTestId('agents-remote-thread-dev_desktop-0'));
    await waitFor(() => {
      expect(screen.queryByTestId('agents-mobile-bar')).toBeNull();
    });
    expect(await screen.findByText('Cached message while sleeping.')).toBeInTheDocument();
  });

  it('hides the note-only Inspector button but keeps the bottom mobile-pill on phone Agents view inside AppShell', async () => {
    setViewport(412, 915);
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // On Journal, both mobile-inspector-btn and mobile-pill are present
    expect(screen.getByTestId('mobile-inspector-btn')).toBeInTheDocument();
    const pill = screen.getByTestId('mobile-pill');

    // Navigate to Agents -> hides the note-only Inspector, keeps the floating pill (Agents current)
    fireEvent.click(within(pill).getByRole('button', { name: /Agents/ }));
    await screen.findByTestId('agents-view', {}, { timeout: 5000 });
    expect(screen.queryByTestId('mobile-inspector-btn')).toBeNull();
    const agentsPill = screen.getByTestId('mobile-pill');
    expect(within(agentsPill).getByRole('button', { name: /Agents/ })).toHaveAttribute(
      'aria-current',
      'page',
    );
    expect(within(agentsPill).getByRole('button', { name: /Journal/ })).toBeInTheDocument();
    expect(within(agentsPill).getByRole('button', { name: /Tasks/ })).toBeInTheDocument();
    expect(within(agentsPill).getByRole('button', { name: /Search/ })).toBeInTheDocument();

    // Journal / Tasks / Search stay one tap away on the pill, so the drawer does not repeat them
    fireEvent.click(screen.getByTestId('mobile-avatar-btn'));
    const drawer = await screen.findByTestId('mobile-drawer');
    for (const destination of ['journal', 'tasks', 'search']) {
      expect(drawer.querySelector(`[data-destination="${destination}"]`)).toBeNull();
    }
  });

  it('computes hasRemote honestly (false on local-only branches) and requires inline confirmation before removing a CodeView project', async () => {
    expect(
      computeHasRemote({
        ...DEFAULT_GIT_STATUS,
        upstream: '',
        ahead: 0,
        behind: 0,
        branches: [
          {
            name: 'main',
            current: true,
            remote: false,
            upstream: '',
            ahead: 0,
            behind: 0,
            oid: 'abc',
          },
        ],
      }),
    ).toBe(false);
    expect(
      computeHasRemote({
        ...DEFAULT_GIT_STATUS,
        upstream: 'origin/main',
        ahead: 0,
        behind: 0,
      }),
    ).toBe(true);

    let removed = false;
    const stub = installTauriStub((cmd) => {
      if (cmd === 'code_projects_remove') {
        removed = true;
        return { ok: true };
      }
      if (cmd === 'code_projects_list') {
        return removed ? [] : [DEFAULT_PROJECT];
      }
      return baseNativeStub(cmd);
    });
    const client = new BrulionClient(createTauriTransport([]));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    render(<CodeView />);

    const removeBtn = await screen.findByTestId(`code-project-remove-${DEFAULT_PROJECT.id}`);
    fireEvent.click(removeBtn);

    // Must NOT remove immediately — inline confirmation appears first
    expect(stub.calls.some((c) => c.cmd === 'code_projects_remove')).toBe(false);
    const confirmBar = await screen.findByTestId(`code-project-remove-confirm-${DEFAULT_PROJECT.id}`);
    fireEvent.click(within(confirmBar).getByRole('button', { name: /cancel|anuluj/i }));
    expect(screen.queryByTestId(`code-project-remove-confirm-${DEFAULT_PROJECT.id}`)).toBeNull();
    expect(stub.calls.some((c) => c.cmd === 'code_projects_remove')).toBe(false);

    // Confirming removes the project
    fireEvent.click(await screen.findByTestId(`code-project-remove-${DEFAULT_PROJECT.id}`));
    const confirmBar2 = await screen.findByTestId(
      `code-project-remove-confirm-${DEFAULT_PROJECT.id}`,
    );
    fireEvent.click(within(confirmBar2).getByRole('button', { name: /delete|usuń/i }));
    await waitFor(() => {
      expect(stub.invoke).toHaveBeenCalledWith(
        'code_projects_remove',
        { projectId: DEFAULT_PROJECT.id },
        undefined,
      );
    });
  });
});
