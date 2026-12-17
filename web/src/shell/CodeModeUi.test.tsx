import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type CodeProjectDto,
  type GitCheckpointDto,
  type GitStatusDto,
  type PlatformKind,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

function createSpyPlatformTransport(platform: PlatformKind): RpcTransport {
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

function installMockTauriInvoke(
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
) {
  let cbId = 1;
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') {
      return cbId++;
    }
    return handler(cmd, args);
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => cbId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn(),
  };
  return invoke;
}

async function openCodeModeView() {
  await screen.findByTestId('journal-view');
  // Wave 13B: Code / Projects lives inside the unified Agents destination.
  fireEvent.click(
    within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Agenci' }),
  );
  const agents = await screen.findByTestId('agents-view');
  fireEvent.click(within(agents).getByTestId('agents-open-code-btn'));
  return screen.findByTestId('code-view');
}

beforeEach(() => {
  window.localStorage.clear();
  setViewportWidth(1280);
});

afterEach(() => {
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('Wave 12A: Real Code Mode, Git & Terminal UI', () => {
  it('adds a project, inspects diffs, stages/commits/switches branches, and manages checkpoints', async () => {
    let projects: CodeProjectDto[] = [];
    let status: GitStatusDto = {
      isGitRepo: true,
      branch: 'main',
      detached: false,
      initial: false,
      upstream: 'origin/main',
      ahead: 1,
      behind: 0,
      staged: [],
      unstaged: [
        {
          path: 'src/lib.rs',
          oldPath: '',
          status: 'modified',
          letter: 'M',
          stagedCode: '.',
          unstagedCode: 'M',
        },
      ],
      untracked: [
        {
          path: 'notes.md',
          oldPath: '',
          status: 'untracked',
          letter: 'U',
          stagedCode: '?',
          unstagedCode: '?',
        },
      ],
      branches: [
        {
          name: 'main',
          current: true,
          remote: false,
          upstream: 'origin/main',
          ahead: 1,
          behind: 0,
          oid: 'aaaa1111bbbb2222',
        },
      ],
      worktrees: [
        {
          path: '/home/jan/brulion',
          branch: 'main',
          head: 'aaaa1111bbbb2222',
          bare: false,
          detached: false,
          locked: false,
        },
      ],
      recentCommits: [
        {
          oid: 'aaaa1111bbbb2222',
          shortOid: 'aaaa111',
          authorName: 'Jan',
          authorEmail: 'jan@example.org',
          authorTime: 1_765_100_000,
          subject: 'Initial repo setup',
        },
      ],
    };
    let checkpoints: GitCheckpointDto[] = [];

    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'plugin:dialog|open':
          return '/home/jan/brulion';
        case 'code_projects_list':
          return projects;
        case 'code_projects_add': {
          const added: CodeProjectDto = {
            id: 'proj_1',
            name: 'brulion',
            rootPath: String(args.rootPath ?? '/home/jan/brulion'),
            addedAt: '2026-12-08 11:00',
            isGitRepo: true,
            currentBranch: status.branch,
            dirtyCount: status.staged.length + status.unstaged.length + status.untracked.length,
          };
          projects = [added];
          return added;
        }
        case 'code_projects_remove':
          projects = projects.filter((p) => p.id !== args.projectId);
          return { ok: true };
        case 'code_git_status':
          return status;
        case 'code_git_diff':
          return {
            filePath: String(args.filePath ?? ''),
            staged: Boolean(args.staged),
            isBinary: false,
            hunks: [
              {
                header: '@@ -1,2 +1,3 @@ pub fn run()',
                oldStart: 1,
                oldLines: 2,
                newStart: 1,
                newLines: 3,
                section: 'pub fn run()',
                lines: [
                  { kind: 'context', prefix: ' ', text: 'pub fn run() {', oldLine: 1, newLine: 1 },
                  { kind: 'del', prefix: '-', text: '    old_call();', oldLine: 2 },
                  { kind: 'add', prefix: '+', text: '    new_code_mode();', newLine: 2 },
                  { kind: 'context', prefix: ' ', text: '}', oldLine: 3, newLine: 3 },
                ],
              },
            ],
            rawDiff: '@@ -1,2 +1,3 @@\n-old_call();\n+new_code_mode();\n',
          };
        case 'code_git_stage': {
          const paths = Array.isArray(args.paths) ? (args.paths as string[]) : [];
          const unstage = Boolean(args.unstage);
          if (!unstage) {
            const moved = [
              ...status.unstaged.filter((e) => paths.includes(e.path)),
              ...status.untracked.filter((e) => paths.includes(e.path)),
            ];
            status = {
              ...status,
              staged: [...status.staged, ...moved],
              unstaged: status.unstaged.filter((e) => !paths.includes(e.path)),
              untracked: status.untracked.filter((e) => !paths.includes(e.path)),
            };
          } else {
            const moved = status.staged.filter((e) => paths.includes(e.path));
            status = {
              ...status,
              staged: status.staged.filter((e) => !paths.includes(e.path)),
              unstaged: [...status.unstaged, ...moved],
            };
          }
          return status;
        }
        case 'code_git_commit': {
          status = {
            ...status,
            staged: [],
            recentCommits: [
              {
                oid: 'cccc3333dddd4444',
                shortOid: 'cccc333',
                authorName: 'Jan',
                authorEmail: 'jan@example.org',
                authorTime: 1_765_100_900,
                subject: String(args.message ?? ''),
              },
              ...status.recentCommits,
            ],
          };
          return {
            ok: true,
            commitSha: 'cccc3333dddd4444',
            summary: String(args.message ?? ''),
          };
        }
        case 'code_git_switch_branch': {
          const nextBranch = String(args.branch ?? 'main');
          const exists = status.branches.some((b) => b.name === nextBranch);
          status = {
            ...status,
            branch: nextBranch,
            branches: exists
              ? status.branches.map((b) => ({ ...b, current: b.name === nextBranch }))
              : [
                  ...status.branches.map((b) => ({ ...b, current: false })),
                  {
                    name: nextBranch,
                    current: true,
                    remote: false,
                    upstream: '',
                    ahead: 0,
                    behind: 0,
                    oid: 'cccc3333dddd4444',
                  },
                ],
          };
          return { ok: true, branch: nextBranch };
        }
        case 'code_git_checkpoint': {
          if (args.action === 'create') {
            checkpoints = [
              {
                stashRef: 'stash@{0}',
                index: 0,
                oid: 'eeee5555ffff6666',
                time: 1_765_101_000,
                branch: status.branch,
                message: `On ${status.branch}: ${String(args.label ?? 'brulion-checkpoint')}`,
              },
              ...checkpoints,
            ];
            return { ok: true, checkpoints, message: 'Saved checkpoint' };
          }
          if (args.action === 'apply') {
            return { ok: true, checkpoints, message: `Applied ${String(args.stashRef ?? '')}` };
          }
          return { ok: true, checkpoints, message: `${checkpoints.length} checkpoints` };
        }
        case 'code_files_list':
          return { files: [], totalCount: 0, truncated: false };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const view = await openCodeModeView();

    expect(await within(view).findByTestId('code-projects-empty')).toBeInTheDocument();

    // Add folder via desktop folder picker
    fireEvent.click(screen.getByTestId('code-add-folder-btn'));
    const projectCard = await within(view).findByTestId('code-project-proj_1');
    expect(projectCard).toHaveTextContent('brulion');

    // Open diff for unstaged src/lib.rs
    const diffBtn = await within(view).findByTestId('code-diff-open-unstaged-src/lib.rs');
    fireEvent.click(diffBtn);

    const diffViewer = within(view).getByTestId('code-diff-viewer');
    await within(diffViewer).findByTestId('code-diff-hunk-0');
    expect(diffViewer).toHaveTextContent('new_code_mode();');
    expect(diffViewer).toHaveTextContent('old_call();');

    // Stage src/lib.rs and commit
    fireEvent.click(within(view).getByTestId('code-stage-src/lib.rs'));
    await within(view).findByTestId('code-staged-list');

    fireEvent.change(within(view).getByTestId('code-commit-input'), {
      target: { value: 'Wire Code Mode diff viewer' },
    });
    fireEvent.click(within(view).getByTestId('code-commit-btn'));

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'code_git_commit',
        { projectId: 'proj_1', message: 'Wire Code Mode diff viewer' },
        undefined,
      );
    });

    // Create & switch to a new branch
    fireEvent.change(within(view).getByTestId('code-new-branch-input'), {
      target: { value: 'feat/terminal-ui' },
    });
    fireEvent.click(within(view).getByTestId('code-create-branch-btn'));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'code_git_switch_branch',
        { projectId: 'proj_1', branch: 'feat/terminal-ui', create: true },
        undefined,
      );
    });

    // Switch to History & Checkpoints tab, create and apply a checkpoint
    fireEvent.click(within(view).getByRole('tab', { name: 'Historia i punkty' }));
    const historyPanel = await within(view).findByTestId('code-history-panel');
    expect(within(historyPanel).getByTestId('code-commits-list')).toHaveTextContent(
      'Wire Code Mode diff viewer',
    );

    fireEvent.change(within(historyPanel).getByTestId('code-checkpoint-label-input'), {
      target: { value: 'before-cleanup' },
    });
    fireEvent.click(within(historyPanel).getByTestId('code-checkpoint-create-btn'));
    const cpRow = await within(historyPanel).findByTestId('code-checkpoint-row-0');
    expect(cpRow).toHaveTextContent('before-cleanup');

    fireEvent.click(within(cpRow).getByTestId('code-checkpoint-apply-0'));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'code_git_checkpoint',
        { projectId: 'proj_1', action: 'apply', stashRef: 'stash@{0}' },
        undefined,
      );
    });

    // Remove project from registry
    fireEvent.click(within(view).getByTestId('code-project-remove-proj_1'));
    await within(view).findByTestId('code-projects-empty');
  });

  it('searches workspace files with @file, previews source code, copies mention, and executes terminal commands with history', async () => {
    const project: CodeProjectDto = {
      id: 'proj_term',
      name: 'workspace',
      rootPath: '/home/jan/workspace',
      addedAt: '2026-12-08 12:00',
      isGitRepo: true,
      currentBranch: 'main',
      dirtyCount: 0,
    };

    const allFiles = [
      { path: 'src/main.rs', name: 'main.rs', language: 'rust', score: 1000, sizeBytes: 120 },
      { path: 'src/code_mode.rs', name: 'code_mode.rs', language: 'rust', score: 950, sizeBytes: 840 },
    ];

    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });

    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'code_projects_list':
          return [project];
        case 'code_git_status':
          return {
            isGitRepo: true,
            branch: 'main',
            detached: false,
            initial: false,
            upstream: '',
            ahead: 0,
            behind: 0,
            staged: [],
            unstaged: [],
            untracked: [],
            branches: [],
            worktrees: [],
            recentCommits: [],
          };
        case 'code_git_checkpoint':
          return { ok: true, checkpoints: [], message: '0 checkpoints' };
        case 'code_files_list': {
          const q = String(args.query ?? '')
            .replace(/^@/, '')
            .toLowerCase();
          const filtered = q
            ? allFiles.filter((f) => f.path.toLowerCase().includes(q))
            : allFiles;
          return { files: filtered, totalCount: allFiles.length, truncated: false };
        }
        case 'code_file_read':
          return {
            relativePath: String(args.relativePath ?? ''),
            content: 'pub fn demo() {\n    println!("ok");\n}\n',
            lineCount: 3,
            language: 'rust',
            truncated: false,
          };
        case 'code_terminal_exec':
          return {
            exitCode: 0,
            outputLines: [`ran: ${String(args.command ?? '')}`, 'clean ansi line'],
            cwd: '/home/jan/workspace',
            durationMs: 14,
            truncated: false,
          };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const view = await openCodeModeView();
    await within(view).findByTestId('code-project-proj_term');

    // Open Files & @file tab
    fireEvent.click(within(view).getByRole('tab', { name: 'Pliki i @file' }));
    const filesPanel = await within(view).findByTestId('code-files-panel');

    fireEvent.change(within(filesPanel).getByTestId('code-files-search-input'), {
      target: { value: '@code_mode' },
    });
    const row = await within(filesPanel).findByTestId('code-file-row-src/code_mode.rs');
    fireEvent.click(row);

    const source = await within(filesPanel).findByTestId('code-file-source');
    expect(source).toHaveTextContent('pub fn demo()');

    fireEvent.click(within(filesPanel).getByTestId('code-copy-mention-btn'));
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith('@src/code_mode.rs');
    });

    // Open Terminal tab and execute commands with ArrowUp history recall
    fireEvent.click(within(view).getByRole('tab', { name: 'Terminal' }));
    const termPanel = await within(view).findByTestId('code-terminal-panel');
    const termInput = within(termPanel).getByTestId('code-terminal-input') as HTMLInputElement;

    fireEvent.change(termInput, { target: { value: 'git status -s' } });
    fireEvent.click(within(termPanel).getByTestId('code-terminal-run-btn'));

    const output = within(termPanel).getByTestId('code-terminal-output');
    await waitFor(() => {
      expect(output).toHaveTextContent('ran: git status -s');
      expect(output).toHaveTextContent('clean ansi line');
    });
    expect(within(termPanel).getByTestId('code-terminal-exit-badge')).toHaveTextContent(
      'Kod wyjścia: 0',
    );
    expect(invoke).toHaveBeenCalledWith(
      'code_terminal_exec',
      { projectId: 'proj_term', command: 'git status -s', cols: 120, rows: 40 },
      undefined,
    );

    // ArrowUp recalls previous command
    fireEvent.keyDown(termInput, { key: 'ArrowUp' });
    expect(termInput.value).toBe('git status -s');

    // Clear resets terminal output
    fireEvent.click(within(termPanel).getByTestId('code-terminal-clear-btn'));
    expect(output).not.toHaveTextContent('ran: git status -s');
  });

  it('routes Ctrl+P, Ctrl+Shift+F, Alt+T, Alt+1..4, and Polish input to the focused live PTY terminal while keeping workspace shortcuts active outside it', async () => {
    const project: CodeProjectDto = {
      id: 'proj_pty',
      name: 'brulion',
      rootPath: '/home/jan/brulion',
      addedAt: '2026-12-17 14:00',
      isGitRepo: true,
      currentBranch: 'main',
      dirtyCount: 0,
    };

    const allFiles = [
      { path: 'src/zażółć.rs', name: 'zażółć.rs', language: 'rust', score: 1000, sizeBytes: 128 },
    ];

    const ptyInputs: Array<Record<string, unknown>> = [];

    installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'code_projects_list':
          return [project];
        case 'code_git_status':
          return {
            isGitRepo: true,
            branch: 'main',
            detached: false,
            initial: false,
            upstream: '',
            ahead: 0,
            behind: 0,
            staged: [],
            unstaged: [],
            untracked: [],
            branches: [
              {
                name: 'main',
                current: true,
                remote: false,
                upstream: '',
                ahead: 0,
                behind: 0,
                oid: 'aaaa1111bbbb2222',
              },
            ],
            worktrees: [],
            recentCommits: [],
          };
        case 'code_git_checkpoint':
          return { ok: true, checkpoints: [], message: '0 checkpoints' };
        case 'code_files_list':
          return { files: allFiles, totalCount: allFiles.length, truncated: false };
        case 'code_file_read':
          return {
            relativePath: String(args.relativePath ?? ''),
            content: 'pub fn zażółć() {\n    println!("gęślą jaźń");\n}\n',
            lineCount: 3,
            language: 'rust',
            truncated: false,
          };
        case 'code_threads_list':
          return {
            threads: [
              {
                path: 'AI/2026-12-17 Napraw terminal.md',
                title: 'Napraw terminal',
                project: 'brulion',
                section: 'active',
                neverAutoSettle: false,
                updatedAtMs: 1_765_900_000_000,
              },
            ],
          };
        case 'code_repo_search':
          return {
            query: String(args.query ?? ''),
            totalMatches: 0,
            filesScanned: 1,
            truncated: false,
            matches: [],
          };
        case 'code_pty_spawn':
          return {
            sessionId: 'pty-live-1',
            projectId: 'proj_pty',
            title: 'Terminal 1',
            cwd: '/home/jan/brulion',
            shell: '/bin/zsh',
            cols: 100,
            rows: 28,
            running: true,
            exitCode: null,
            usesPty: true,
            altScreen: false,
          };
        case 'code_pty_snapshot':
        case 'code_pty_resize':
          return {
            sessionId: 'pty-live-1',
            projectId: 'proj_pty',
            title: 'Terminal 1',
            cwd: '/home/jan/brulion',
            cols: 100,
            rows: 28,
            running: true,
            exitCode: null,
            usesPty: true,
            altScreen: false,
            cursorRow: 0,
            cursorCol: 2,
            cursorVisible: true,
            cursorShape: 'block',
            historySize: 0,
            historyRows: [],
            screenRows: [{ index: 0, text: '$ ', spans: [{ text: '$ ' }] }],
          };
        case 'code_pty_search':
          return { hits: [] };
        case 'code_pty_close':
          return { ok: true };
        case 'code_pty_input':
          ptyInputs.push(args);
          return { ok: true };
        default:
          return { ok: true };
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const view = await openCodeModeView();
    await within(view).findByTestId('code-project-proj_pty');

    // Switch to Terminal tab and wait for live PTY screen (.cide-term__screen)
    fireEvent.click(within(view).getByRole('tab', { name: 'Terminal' }));
    const termPanel = await within(view).findByTestId('code-terminal-panel');
    const termScreen = await waitFor(() => {
      const el = within(termPanel).getByTestId('code-terminal-output');
      expect(el).toHaveClass('cide-term__screen');
      return el;
    });

    termScreen.focus();
    expect(document.activeElement).toBe(termScreen);

    // 1. Ctrl+P inside focused terminal goes to PTY and must NOT open File Picker
    fireEvent.keyDown(termScreen, { key: 'p', ctrlKey: true });
    expect(screen.queryByTestId('code-picker-input')).not.toBeInTheDocument();
    expect(within(view).getByTestId('code-terminal-panel')).toBeInTheDocument();
    expect(termScreen).toHaveAttribute('data-keys-owner', 'terminal');

    // 2. Alt+T inside focused terminal goes to PTY and must NOT open Threads Drawer
    fireEvent.keyDown(termScreen, { key: 't', altKey: true });
    expect(screen.queryByTestId('code-threads-drawer')).not.toBeInTheDocument();

    // 3. Alt+1..4 inside focused terminal go to PTY and must NOT switch workspace tabs
    for (const digit of ['1', '2', '3', '4']) {
      fireEvent.keyDown(termScreen, { key: digit, altKey: true });
      expect(within(view).getByTestId('code-terminal-panel')).toBeInTheDocument();
      expect(within(view).queryByTestId('code-changes-panel')).not.toBeInTheDocument();
      expect(within(view).queryByTestId('code-files-panel')).not.toBeInTheDocument();
      expect(within(view).queryByTestId('code-history-panel')).not.toBeInTheDocument();
    }

    // 4. Polish diacritics (plain & AltGr) still stream in order to the PTY
    for (const ch of 'Zażółć gęślą jaźń') {
      fireEvent.keyDown(termScreen, { key: ch });
    }
    fireEvent.keyDown(termScreen, { key: 'ą', ctrlKey: true, altKey: true });

    await waitFor(() => {
      expect(ptyInputs).toEqual([
        {
          sessionId: 'pty-live-1',
          keyName: 'p',
          modifiers: { shift: false, ctrl: true, alt: false, meta: false },
        },
        {
          sessionId: 'pty-live-1',
          keyName: 't',
          modifiers: { shift: false, ctrl: false, alt: true, meta: false },
        },
        {
          sessionId: 'pty-live-1',
          keyName: '1',
          modifiers: { shift: false, ctrl: false, alt: true, meta: false },
        },
        {
          sessionId: 'pty-live-1',
          keyName: '2',
          modifiers: { shift: false, ctrl: false, alt: true, meta: false },
        },
        {
          sessionId: 'pty-live-1',
          keyName: '3',
          modifiers: { shift: false, ctrl: false, alt: true, meta: false },
        },
        {
          sessionId: 'pty-live-1',
          keyName: '4',
          modifiers: { shift: false, ctrl: false, alt: true, meta: false },
        },
        ...Array.from('Zażółć gęślą jaźń', (ch) => ({
          sessionId: 'pty-live-1',
          data: ch,
        })),
        {
          sessionId: 'pty-live-1',
          keyName: 'ą',
          modifiers: { shift: false, ctrl: true, alt: true, meta: false },
        },
      ]);
    });

    // 5. Ctrl+Shift+F inside focused terminal opens terminal scrollback search, NOT workspace Search or global Search
    fireEvent.keyDown(termScreen, { key: 'F', ctrlKey: true, shiftKey: true });
    expect(within(view).getByTestId('code-terminal-panel')).toBeInTheDocument();
    expect(within(view).queryByTestId('code-files-panel')).not.toBeInTheDocument();
    expect(within(view).queryByTestId('code-search-panel')).not.toBeInTheDocument();
    expect(screen.queryByTestId('search-view')).not.toBeInTheDocument();
    const termFindInput = within(termPanel).getByTestId('code-terminal-search-input');
    fireEvent.keyDown(termFindInput, { key: 'Escape' });
    expect(within(termPanel).queryByTestId('code-terminal-search-bar')).not.toBeInTheDocument();

    // 6. When focus moves OUTSIDE .cide-term__screen, workspace shortcuts still work
    const projectSwitcher = within(view).getByTestId('code-project-switcher');
    projectSwitcher.focus();

    // Alt+2 -> Files, Alt+3 -> History, Alt+1 -> Changes, Alt+4 -> Terminal
    fireEvent.keyDown(projectSwitcher, { key: '2', altKey: true });
    const filesPanel = await within(view).findByTestId('code-files-panel');
    const filesSearchInput = within(filesPanel).getByTestId('code-files-search-input');
    filesSearchInput.focus();

    fireEvent.keyDown(filesSearchInput, { key: '3', altKey: true });
    await within(view).findByTestId('code-history-panel');

    fireEvent.keyDown(projectSwitcher, { key: '1', altKey: true });
    await within(view).findByTestId('code-changes-panel');

    fireEvent.keyDown(projectSwitcher, { key: '4', altKey: true });
    await within(view).findByTestId('code-terminal-panel');

    // Ctrl+P outside terminal opens File Picker and opens the selected Polish-named file
    fireEvent.keyDown(projectSwitcher, { key: 'p', ctrlKey: true });
    await screen.findByTestId('code-picker-input');
    fireEvent.click(screen.getByTestId('code-picker-row-0'));
    const fileSource = await within(view).findByTestId('code-file-source');
    expect(fileSource).toHaveTextContent('gęślą jaźń');

    // Ctrl+Shift+F outside terminal opens workspace Search panel
    fireEvent.keyDown(fileSource, { key: 'F', ctrlKey: true, shiftKey: true });
    const repoSearchInput = await within(view).findByTestId('code-search-input');
    repoSearchInput.focus();

    // Alt+T outside terminal toggles Threads Drawer open and closed
    fireEvent.keyDown(repoSearchInput, { key: 't', altKey: true });
    await screen.findByTestId('code-threads-drawer');
    fireEvent.keyDown(repoSearchInput, { key: 't', altKey: true });
    expect(screen.queryByTestId('code-threads-drawer')).not.toBeInTheDocument();
  });

  it('ignores workspace shortcuts when defaultPrevented is already set or target is inside an exited terminal screen', async () => {
    const project: CodeProjectDto = {
      id: 'proj_exited',
      name: 'brulion',
      rootPath: '/home/jan/brulion',
      addedAt: '2026-12-17 14:15',
      isGitRepo: true,
      currentBranch: 'main',
      dirtyCount: 0,
    };

    installMockTauriInvoke((cmd) => {
      switch (cmd) {
        case 'code_projects_list':
          return [project];
        case 'code_git_status':
          return {
            isGitRepo: true,
            branch: 'main',
            detached: false,
            initial: false,
            upstream: '',
            ahead: 0,
            behind: 0,
            staged: [],
            unstaged: [],
            untracked: [],
            branches: [],
            worktrees: [],
            recentCommits: [],
          };
        case 'code_git_checkpoint':
          return { ok: true, checkpoints: [], message: '0 checkpoints' };
        case 'code_files_list':
          return { files: [], totalCount: 0, truncated: false };
        case 'code_pty_spawn':
          return {
            sessionId: 'pty-exited-1',
            projectId: 'proj_exited',
            title: 'Terminal 1',
            cwd: '/home/jan/brulion',
            shell: '/bin/zsh',
            cols: 100,
            rows: 28,
            running: false,
            exitCode: 0,
            usesPty: true,
            altScreen: false,
          };
        case 'code_pty_snapshot':
          return {
            sessionId: 'pty-exited-1',
            projectId: 'proj_exited',
            title: 'Terminal 1',
            cwd: '/home/jan/brulion',
            cols: 100,
            rows: 28,
            running: false,
            exitCode: 0,
            usesPty: true,
            altScreen: false,
            cursorRow: 0,
            cursorCol: 0,
            cursorVisible: false,
            cursorShape: 'block',
            historySize: 0,
            historyRows: [],
            screenRows: [{ index: 0, text: 'zakończono ąę', spans: [{ text: 'zakończono ąę' }] }],
          };
        default:
          return { ok: true };
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const view = await openCodeModeView();
    await within(view).findByTestId('code-project-proj_exited');

    // A key event whose default was already prevented by a child control must not trigger File Picker
    const projectSwitcher = within(view).getByTestId('code-project-switcher');
    const prePrevented = new KeyboardEvent('keydown', {
      key: 'p',
      ctrlKey: true,
      bubbles: true,
      cancelable: true,
    });
    prePrevented.preventDefault();
    fireEvent(projectSwitcher, prePrevented);
    expect(screen.queryByTestId('code-picker-input')).not.toBeInTheDocument();

    // Inside an exited .cide-term__screen (where PTY input forwarding returns early without stopPropagation),
    // CodeView.handleWorkspaceKeyDown must still ignore Ctrl+P, Alt+T, and Alt+1..3 because target is inside terminal.
    fireEvent.click(within(view).getByRole('tab', { name: 'Terminal' }));
    const termPanel = await within(view).findByTestId('code-terminal-panel');
    const termScreen = await waitFor(() => {
      const el = within(termPanel).getByTestId('code-terminal-output');
      expect(el).toHaveClass('cide-term__screen');
      return el;
    });
    termScreen.focus();

    fireEvent.keyDown(termScreen, { key: 'p', ctrlKey: true });
    expect(screen.queryByTestId('code-picker-input')).not.toBeInTheDocument();

    fireEvent.keyDown(termScreen, { key: 't', altKey: true });
    expect(screen.queryByTestId('code-threads-drawer')).not.toBeInTheDocument();

    for (const digit of ['1', '2', '3']) {
      fireEvent.keyDown(termScreen, { key: digit, altKey: true });
      expect(within(view).getByTestId('code-terminal-panel')).toBeInTheDocument();
    }
  });
});
