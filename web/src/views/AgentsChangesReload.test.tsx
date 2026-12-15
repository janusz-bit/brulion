import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  ACP_EVENT,
  BrulionClient,
  createMockTransport,
  DEFAULT_GIT_STATUS,
  type AgentThread,
  type CodeProjectDto,
  type GitDiffDto,
  type GitStatusDto,
  type PlatformKind,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';
import { CodeView } from './CodeView';

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (err: unknown) => void;
}

function createDeferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (err: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function makeGitStatus(overrides: Partial<GitStatusDto> = {}): GitStatusDto {
  return {
    ...DEFAULT_GIT_STATUS,
    isGitRepo: true,
    branch: 'main',
    branches: [{ name: 'main', current: true, remote: false, upstream: '', ahead: 0, behind: 0, oid: 'abc1234' }],
    worktrees: [{ path: '/tmp/pantry', branch: 'main', head: 'abc1234', detached: false, bare: false, locked: false }],
    ...overrides,
  };
}

function makeDiff(filePath: string, addedLine: string, staged = false): GitDiffDto {
  return {
    filePath,
    staged,
    isBinary: false,
    truncated: false,
    hunks: [
      {
        header: '@@ -1,2 +1,3 @@',
        oldStart: 1,
        oldLines: 2,
        newStart: 1,
        newLines: 3,
        section: '',
        lines: [
          { kind: 'context', prefix: ' ', text: '    "tsp": 4.93,', oldLine: 1, newLine: 1 },
          { kind: 'add', prefix: '+', text: addedLine, newLine: 2 },
          { kind: 'context', prefix: ' ', text: '    "cup": 240.0,', oldLine: 2, newLine: 3 },
        ],
      },
    ],
    rawDiff: `@@ -1,2 +1,3 @@\n+${addedLine}\n`,
  };
}

function createPlatformTransport(platform: PlatformKind): RpcTransport {
  const base = createMockTransport();
  return {
    kind: platform === 'web' ? 'mock' : 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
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
    count(cmd: string) {
      return calls.filter((c) => c.cmd === cmd).length;
    },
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

const PANTRY_PROJECT: CodeProjectDto = {
  id: 'pantry',
  name: 'pantry',
  rootPath: '/tmp/pantry',
  addedAt: '2026-12-15 03:00',
  isGitRepo: true,
  currentBranch: 'main',
  dirtyCount: 0,
};

beforeEach(async () => {
  window.localStorage.clear();
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
  const client = new BrulionClient(createPlatformTransport('linux'));
  useAppStore.setState({ client });
  await useAppStore.getState().bootstrap();
  useAppStore.setState({ language: 'en' });
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('AgentsView & CodeView Changes panel git status reloads', () => {
  it('reloads git status, badge count, and open diff when opening the Changes panel without switching projects', async () => {
    let currentStatus = makeGitStatus();
    let currentDiff = makeDiff('pantry/units.py', '    "tbsp": 14.79,');

    const harness = installMockTauriHarness((cmd, args) => {
      if (cmd === 'code_projects_list') return [PANTRY_PROJECT];
      if (cmd === 'code_git_status') return currentStatus;
      if (cmd === 'code_git_diff') {
        return { ...currentDiff, filePath: String(args.filePath ?? currentDiff.filePath) };
      }
      return defaultNativeStubs(cmd);
    });

    render(<AgentsView />);

    // Initial mount loads projects and clean git status once.
    await waitFor(() => {
      expect(harness.count('code_git_status')).toBe(1);
    });
    const diffToggle = screen.getByTestId('agents-toggle-diff');
    expect(diffToggle).not.toHaveTextContent('2');

    // Files change on disk while the project is already active (including Polish diacritics).
    currentStatus = makeGitStatus({
      unstaged: [
        {
          path: 'pantry/units.py',
          oldPath: '',
          status: 'modified',
          letter: 'M',
          stagedCode: '.',
          unstagedCode: 'M',
        },
      ],
      untracked: [
        {
          path: 'notatki_zażółć.md',
          oldPath: '',
          status: 'untracked',
          letter: '?',
          stagedCode: '?',
          unstagedCode: '?',
        },
      ],
    });

    // Opening the Changes panel must reload git status instead of showing "Working tree is clean".
    fireEvent.click(diffToggle);
    const diffPanel = await screen.findByTestId('agents-diff-panel');
    await waitFor(() => {
      expect(harness.count('code_git_status')).toBe(2);
    });
    expect(
      await within(diffPanel).findByTestId('code-change-row-unstaged-pantry/units.py'),
    ).toBeInTheDocument();
    expect(
      within(diffPanel).getByTestId('code-change-row-untracked-notatki_zażółć.md'),
    ).toBeInTheDocument();
    expect(within(diffPanel).queryByTestId('code-clean-msg')).toBeNull();
    expect(diffToggle).toHaveTextContent('2');

    // Select units.py to view its diff.
    fireEvent.click(within(diffPanel).getByTestId('code-diff-open-unstaged-pantry/units.py'));
    await waitFor(() => {
      expect(within(diffPanel).getByTestId('code-diff-viewer')).toHaveTextContent('"tbsp": 14.79,');
    });

    // Closing the Changes panel must not fire an extra git status request.
    fireEvent.click(diffToggle);
    expect(screen.queryByTestId('agents-diff-panel')).toBeNull();
    expect(harness.count('code_git_status')).toBe(2);

    // Update the diff on disk and reopen the Changes panel -> both git status and open diff refresh.
    currentDiff = makeDiff('pantry/units.py', '    "fl_oz": 29.57,');
    fireEvent.click(diffToggle);
    const reopenedPanel = await screen.findByTestId('agents-diff-panel');
    await waitFor(() => {
      expect(harness.count('code_git_status')).toBe(3);
    });
    await waitFor(() => {
      expect(within(reopenedPanel).getByTestId('code-diff-viewer')).toHaveTextContent(
        '"fl_oz": 29.57,',
      );
    });
  });

  it('reloads git status and updates header badge & open Changes panel immediately when an ACP turn ends', async () => {
    let currentStatus = makeGitStatus();
    const harness = installMockTauriHarness((cmd, args) => {
      if (cmd === 'code_projects_list') return [PANTRY_PROJECT];
      if (cmd === 'code_git_status') return currentStatus;
      if (cmd === 'code_git_diff') {
        return makeDiff(String(args.filePath ?? 'pantry/units.py'), '    "tbsp": 14.79,');
      }
      return defaultNativeStubs(cmd);
    });

    render(<AgentsView />);

    await waitFor(() => {
      expect(harness.count('code_git_status')).toBe(1);
    });
    // Wait until the ACP event listener is registered.
    await waitFor(() => {
      expect(
        harness.calls.some(
          (c) => c.cmd === 'plugin:event|listen' && c.args.event === ACP_EVENT,
        ),
      ).toBe(true);
    });

    // Open Changes panel while clean -> shows "Working tree is clean".
    const diffToggle = screen.getByTestId('agents-toggle-diff');
    fireEvent.click(diffToggle);
    const diffPanel = await screen.findByTestId('agents-diff-panel');
    await waitFor(() => {
      expect(harness.count('code_git_status')).toBe(2);
    });
    expect(await within(diffPanel).findByTestId('code-clean-msg')).toBeInTheDocument();

    // Agent modifies pantry/units.py and finishes its ACP turn (even when started outside the ACP tab).
    currentStatus = makeGitStatus({
      unstaged: [
        {
          path: 'pantry/units.py',
          oldPath: '',
          status: 'modified',
          letter: 'M',
          stagedCode: '.',
          unstagedCode: 'M',
        },
      ],
    });

    act(() => {
      harness.emitEvent(ACP_EVENT, {
        sessionId: 'acp_bench_1',
        kind: 'done',
        status: 'ready',
        stopReason: 'end_turn',
        timestampMs: Date.now(),
      });
    });

    // Changes panel and header badge update immediately without toggling or switching projects.
    await waitFor(() => {
      expect(harness.count('code_git_status')).toBe(3);
    });
    expect(
      await within(diffPanel).findByTestId('code-change-row-unstaged-pantry/units.py'),
    ).toBeInTheDocument();
    expect(within(diffPanel).queryByTestId('code-clean-msg')).toBeNull();
    expect(diffToggle).toHaveTextContent('1');

    // If a subsequent ACP turn reverts/commits the file so the tree is clean again, clear stale diff and badge.
    fireEvent.click(within(diffPanel).getByTestId('code-diff-open-unstaged-pantry/units.py'));
    await waitFor(() => {
      expect(within(diffPanel).getByTestId('code-diff-viewer')).toHaveTextContent('pantry/units.py');
    });
    currentStatus = makeGitStatus();
    act(() => {
      harness.emitEvent(ACP_EVENT, {
        sessionId: 'acp_bench_1',
        kind: 'done',
        status: 'ready',
        stopReason: 'end_turn',
        timestampMs: Date.now(),
      });
    });
    await waitFor(() => {
      expect(harness.count('code_git_status')).toBe(4);
    });
    expect(await within(diffPanel).findByTestId('code-clean-msg')).toBeInTheDocument();
    expect(within(diffPanel).getByTestId('code-diff-viewer')).not.toHaveTextContent('pantry/units.py');
    expect(diffToggle).not.toHaveTextContent('1');

    // Now test poll-only ACP session completion (e.g., permission approved -> status 'waiting_approval' -> 'ready').
    let pollStatus = 'ready';
    const pollHarness = installMockTauriHarness((cmd) => {
      if (cmd === 'code_projects_list') return [PANTRY_PROJECT];
      if (cmd === 'code_git_status') return currentStatus;
      if (cmd === 'acp_discover_agents') {
        return {
          agents: [
            {
              id: 'bench',
              name: 'Bench Agent',
              command: 'node fake-agent.mjs',
              args: [],
              installed: true,
              protocol: 'acp',
            },
          ],
          activeSession: {
            sessionId: 'acp_poll_1',
            agentId: 'bench',
            agentName: 'Bench Agent',
            workingDir: '/tmp/pantry',
            status: 'waiting_approval',
          },
        };
      }
      if (cmd === 'acp_session_poll') {
        return {
          sessionId: 'acp_poll_1',
          agentId: 'bench',
          agentName: 'Bench Agent',
          workingDir: '/tmp/pantry',
          status: pollStatus,
          capabilities: {
            agentName: 'Bench Agent',
            agentVersion: '1.0.0',
            images: false,
            embeddedContext: true,
            resumes: false,
            protocolVersion: 1,
          },
          messages: [],
          pendingApprovals:
            pollStatus === 'waiting_approval'
              ? [
                  {
                    requestId: 'req_1',
                    title: 'Run tests',
                    kind: 'execute',
                    details: 'python3 -m unittest',
                    plan: '',
                    options: [{ id: 'allow-once', name: 'Allow once', kind: 'allow_once' }],
                    diffs: [],
                  },
                ]
              : [],
          events: [],
        };
      }
      if (cmd === 'acp_session_respond_permission') {
        pollStatus = 'ready';
        currentStatus = makeGitStatus({
          unstaged: [
            {
              path: 'pantry/units.py',
              oldPath: '',
              status: 'modified',
              letter: 'M',
              stagedCode: '.',
              unstagedCode: 'M',
            },
            {
              path: 'pantry/extra.py',
              oldPath: '',
              status: 'modified',
              letter: 'M',
              stagedCode: '.',
              unstagedCode: 'M',
            },
          ],
        });
        return { ok: true };
      }
      return defaultNativeStubs(cmd);
    });

    cleanup();
    pollStatus = 'waiting_approval';
    currentStatus = makeGitStatus();
    render(<AgentsView />);

    await waitFor(() => {
      expect(pollHarness.count('code_git_status')).toBe(1);
    });

    // Switch to ACP Agents tab -> discovers waiting_approval session, approve permission -> poll returns 'ready'.
    fireEvent.click(screen.getByRole('tab', { name: 'ACP Agents' }));
    const approveBtn = await screen.findByTestId('acp-approval-approve-btn');
    fireEvent.click(approveBtn);

    await waitFor(() => {
      expect(pollHarness.count('code_git_status')).toBeGreaterThanOrEqual(2);
    });
    expect(screen.getByTestId('agents-toggle-diff')).toHaveTextContent('2');
  });

  it('reloads git status when a store agent thread transitions from working to idle', async () => {
    let currentStatus = makeGitStatus();
    const harness = installMockTauriHarness((cmd, args) => {
      if (cmd === 'code_projects_list') return [PANTRY_PROJECT];
      if (cmd === 'code_git_status') return currentStatus;
      if (cmd === 'code_git_diff') {
        return makeDiff(String(args.filePath ?? 'pantry/units.py'), '    "tbsp": 14.79,');
      }
      return defaultNativeStubs(cmd);
    });

    const workingThread: AgentThread = {
      id: 'thread-pantry-1',
      title: 'Add tablespoons',
      project: 'pantry',
      model: 'Bench Agent',
      mode: 'build',
      state: 'working',
      updatedAgo: 'now',
      updatedAtMs: Date.now(),
      unread: false,
      changedFilesCount: 0,
      messages: [{ id: 'u1', role: 'user', text: 'Add tablespoons', timestamp: '10:00' }],
    };
    useAppStore.setState({
      agentThreads: [workingThread],
      activeThreadId: workingThread.id,
      activeAiStream: {
        streamId: 'stream-1',
        threadId: workingThread.id,
        messageId: 'a1',
        status: 'streaming',
        text: 'Editing…',
        thinking: '',
        toolSteps: [],
        proposedChanges: [],
        drawings: [],
        startedAtMs: Date.now(),
      },
    });

    render(<AgentsView />);

    await waitFor(() => {
      expect(harness.count('code_git_status')).toBe(1);
    });
    expect(screen.getByTestId('agents-toggle-diff')).not.toHaveTextContent('1');

    // Agent finishes writing a file and the store thread transitions to idle.
    currentStatus = makeGitStatus({
      unstaged: [
        {
          path: 'pantry/units.py',
          oldPath: '',
          status: 'modified',
          letter: 'M',
          stagedCode: '.',
          unstagedCode: 'M',
        },
      ],
    });
    act(() => {
      useAppStore.setState({
        activeAiStream: null,
        agentThreads: [
          {
            ...workingThread,
            state: 'idle',
            messages: [
              ...workingThread.messages,
              { id: 'a1', role: 'assistant', text: 'Done.', timestamp: '10:01' },
            ],
          },
        ],
      });
    });

    await waitFor(() => {
      expect(harness.count('code_git_status')).toBe(2);
    });
    expect(screen.getByTestId('agents-toggle-diff')).toHaveTextContent('1');
  });

  it('guards against rapid Changes toggles and out-of-order stale git status responses', async () => {
    const pendingStatuses: Array<Deferred<GitStatusDto>> = [];
    const harness = installMockTauriHarness((cmd) => {
      if (cmd === 'code_projects_list') return [PANTRY_PROJECT];
      if (cmd === 'code_git_status') {
        const deferred = createDeferred<GitStatusDto>();
        pendingStatuses.push(deferred);
        return deferred.promise;
      }
      return defaultNativeStubs(cmd);
    });

    render(<AgentsView />);

    // Wait for initial mount git status request (#0) and resolve it as clean.
    await waitFor(() => {
      expect(pendingStatuses).toHaveLength(1);
    });
    await act(async () => {
      pendingStatuses[0]!.resolve(makeGitStatus());
      await pendingStatuses[0]!.promise;
    });

    const diffToggle = screen.getByTestId('agents-toggle-diff');

    // Rapid toggle: Open (#1) -> Close -> Open (#2).
    fireEvent.click(diffToggle);
    await waitFor(() => {
      expect(pendingStatuses).toHaveLength(2);
    });
    fireEvent.click(diffToggle);
    fireEvent.click(diffToggle);
    await waitFor(() => {
      expect(pendingStatuses).toHaveLength(3);
    });
    expect(harness.count('code_git_status')).toBe(3);

    // Resolve the NEWER request (#2) FIRST with `newer.py`.
    await act(async () => {
      pendingStatuses[2]!.resolve(
        makeGitStatus({
          unstaged: [
            {
              path: 'pantry/newer.py',
              oldPath: '',
              status: 'modified',
              letter: 'M',
              stagedCode: '.',
              unstagedCode: 'M',
            },
          ],
        }),
      );
      await pendingStatuses[2]!.promise;
    });

    const diffPanel = await screen.findByTestId('agents-diff-panel');
    expect(
      await within(diffPanel).findByTestId('code-change-row-unstaged-pantry/newer.py'),
    ).toBeInTheDocument();
    expect(diffToggle).toHaveTextContent('1');

    // Now resolve the STALE request (#1) LATE with a clean tree (or stale file).
    await act(async () => {
      pendingStatuses[1]!.resolve(
        makeGitStatus({
          unstaged: [
            {
              path: 'pantry/stale.py',
              oldPath: '',
              status: 'modified',
              letter: 'M',
              stagedCode: '.',
              unstagedCode: 'M',
            },
          ],
        }),
      );
      await pendingStatuses[1]!.promise;
    });

    // Stale response must NEVER overwrite the newer status.
    expect(
      within(diffPanel).getByTestId('code-change-row-unstaged-pantry/newer.py'),
    ).toBeInTheDocument();
    expect(within(diffPanel).queryByTestId('code-change-row-unstaged-pantry/stale.py')).toBeNull();
    expect(diffToggle).toHaveTextContent('1');
  });

  it('guards project switching and refreshes git status when returning to the Changes tab in CodeView', async () => {
    const projA: CodeProjectDto = { ...PANTRY_PROJECT, id: 'proj-a', name: 'Alpha' };
    const projB: CodeProjectDto = {
      ...PANTRY_PROJECT,
      id: 'proj-b',
      name: 'Beta',
      rootPath: '/tmp/beta',
    };
    const pendingByProject = new Map<string, Array<Deferred<GitStatusDto>>>();

    installMockTauriHarness((cmd, args) => {
      if (cmd === 'code_projects_list') return [projA, projB];
      if (cmd === 'code_git_status') {
        const pid = String(args.projectId ?? '');
        const deferred = createDeferred<GitStatusDto>();
        const list = pendingByProject.get(pid) ?? [];
        list.push(deferred);
        pendingByProject.set(pid, list);
        return deferred.promise;
      }
      return defaultNativeStubs(cmd);
    });

    render(<CodeView />);

    await waitFor(() => {
      expect(pendingByProject.get('proj-a')?.length).toBe(1);
    });

    // Switch to project B while project A's git status is still in flight.
    fireEvent.click(within(screen.getByTestId('code-project-proj-b')).getByRole('button', { name: /Beta/i }));
    await waitFor(() => {
      expect(pendingByProject.get('proj-b')?.length).toBe(1);
    });

    // Resolve B first (clean), then resolve stale A late (dirty).
    await act(async () => {
      pendingByProject.get('proj-b')![0]!.resolve(makeGitStatus({ branch: 'beta-main' }));
      await pendingByProject.get('proj-b')![0]!.promise;
    });
    expect(await screen.findByTestId('code-clean-msg')).toBeInTheDocument();

    await act(async () => {
      pendingByProject.get('proj-a')![0]!.resolve(
        makeGitStatus({
          branch: 'alpha-main',
          unstaged: [
            {
              path: 'alpha_leak.py',
              oldPath: '',
              status: 'modified',
              letter: 'M',
              stagedCode: '.',
              unstagedCode: 'M',
            },
          ],
        }),
      );
      await pendingByProject.get('proj-a')![0]!.promise;
    });

    // Stale A response must NOT leak into project B.
    expect(screen.getByTestId('code-clean-msg')).toBeInTheDocument();
    expect(screen.queryByTestId('code-change-row-unstaged-alpha_leak.py')).toBeNull();

    // Switch to Files tab and back to Changes tab -> triggers a fresh git status call for project B.
    fireEvent.click(screen.getByRole('tab', { name: 'Files & @file' }));
    fireEvent.click(screen.getByRole('tab', { name: 'Changes & Diff' }));
    await waitFor(() => {
      expect(pendingByProject.get('proj-b')?.length).toBe(2);
    });
    await act(async () => {
      pendingByProject.get('proj-b')![1]!.resolve(
        makeGitStatus({
          branch: 'beta-main',
          unstaged: [
            {
              path: 'beta_edited.py',
              oldPath: '',
              status: 'modified',
              letter: 'M',
              stagedCode: '.',
              unstagedCode: 'M',
            },
          ],
        }),
      );
      await pendingByProject.get('proj-b')![1]!.promise;
    });

    expect(
      await screen.findByTestId('code-change-row-unstaged-beta_edited.py'),
    ).toBeInTheDocument();
  });
});
