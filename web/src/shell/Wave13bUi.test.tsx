import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type CodeProjectDto,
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
  const base = createMockTransport({ language: 'en' });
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

function installMockTauriInvoke(handler: (cmd: string, args: Record<string, unknown>) => unknown) {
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

async function renderEnglishApp() {
  const client = new BrulionClient(createMockTransport({ language: 'en' }));
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
}

async function openUnifiedAgents() {
  fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Agents' }));
  return screen.findByTestId('agents-view', {}, { timeout: 10_000 });
}

beforeEach(() => {
  window.localStorage.clear();
  setViewportWidth(1280);
});

afterEach(() => {
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('Wave 13B: Unified Agents + Code Mode (T3 Code layout)', () => {
  it('shows a single unified Agents entry (sparkles) in the desktop Rail and MobileChrome, with no separate Code item', async () => {
    await renderEnglishApp();

    const rail = screen.getByTestId('desktop-rail');
    const agentsBtn = within(rail).getByRole('button', { name: 'Agents' });
    expect(agentsBtn.querySelector('svg[data-brulion-icon="sparkles"]')).not.toBeNull();
    expect(within(rail).queryByRole('button', { name: 'Projects' })).toBeNull();
    expect(rail.querySelector('svg[data-brulion-icon="code"]')).toBeNull();
    expect(within(rail).getAllByRole('button', { name: 'Agents' })).toHaveLength(1);

    act(() => {
      setViewportWidth(390);
    });
    const pill = await screen.findByTestId('mobile-pill');
    const pillAgents = within(pill).getByRole('button', { name: /Agents/ });
    expect(pillAgents.querySelector('svg[data-brulion-icon="sparkles"]')).not.toBeNull();
    expect(pill.querySelector('svg[data-brulion-icon="code"]')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Open navigation drawer' }));
    const drawer = await screen.findByTestId('mobile-drawer');
    expect(within(drawer).queryByRole('button', { name: /Projects/ })).toBeNull();
    expect(drawer.querySelector('svg[data-brulion-icon="code"]')).toBeNull();

    // The pill stays under Agents / Projects too, with the Agents tab current; the drawer then lists
    // only the places the pill does not hold.
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'projects' });
    });
    const projectsPill = await screen.findByTestId('mobile-pill');
    expect(within(projectsPill).getByRole('button', { name: /Agents/ })).toHaveAttribute(
      'aria-current',
      'page',
    );
    fireEvent.click(screen.getByRole('button', { name: 'Open navigation drawer' }));
    const agentsDrawer = await screen.findByTestId('mobile-drawer');
    expect(agentsDrawer.querySelector('[data-destination="journal"]')).toBeNull();
    expect(agentsDrawer.querySelector('[data-destination="tasks"]')).toBeNull();
  });

  it('keeps the desktop rail visible and interactive inside Agents (open or folded sidebar) and still supports the Agents ▾ switcher popover', async () => {
    await renderEnglishApp();
    const slot = screen.getByTestId('desktop-rail-slot');
    expect(slot).toHaveAttribute('data-folded', 'false');
    expect(slot.className).not.toContain('shell-rail-slot--agents-folded');

    let agents = await openUnifiedAgents();
    const rail = screen.getByTestId('desktop-rail');
    expect(slot).toHaveAttribute('data-folded', 'false');
    expect(slot.className).not.toContain('shell-rail-slot--agents-folded');
    expect(within(rail).getByRole('button', { name: 'Agents' })).toHaveAttribute(
      'aria-current',
      'page',
    );
    expect(within(rail).getByRole('button', { name: 'Journal' })).toBeInTheDocument();
    expect(within(rail).getByRole('button', { name: 'Calendar' })).toBeInTheDocument();

    // Hover expansion still works inside Agents without folding away.
    fireEvent.pointerEnter(rail);
    expect(rail).toHaveAttribute('data-expanded', 'true');
    expect(rail.className).toContain('shell-rail--hovered');
    fireEvent.pointerLeave(rail);
    expect(rail).toHaveAttribute('data-expanded', 'false');

    // Folding the Agents sidebar collapses only the Agents sidebar; the desktop Rail stays put.
    fireEvent.click(within(agents).getByTestId('agents-fold-sidebar-btn'));
    expect(agents).toHaveAttribute('data-sidebar-folded', 'true');
    expect(within(agents).queryByTestId('agents-unified-sidebar')).toBeNull();
    expect(screen.getByTestId('app-shell')).not.toHaveAttribute('data-agents-sidebar-folded');
    expect(slot).toHaveAttribute('data-folded', 'false');
    expect(slot.className).not.toContain('shell-rail-slot--agents-folded');

    // Direct jump from the rail to Calendar while the Agents sidebar is folded.
    fireEvent.click(within(rail).getByRole('button', { name: 'Calendar' }));
    await screen.findByTestId('calendar-view', {}, { timeout: 5000 });
    expect(screen.getByTestId('desktop-rail-slot')).toHaveAttribute('data-folded', 'false');

    // Restore sidebar inside Agents and jump directly to Journal from the rail.
    agents = await openUnifiedAgents();
    fireEvent.click(within(agents).getByTestId('agents-unfold-sidebar-btn'));
    await within(agents).findByTestId('agents-unified-sidebar');
    expect(screen.getByTestId('desktop-rail-slot')).toHaveAttribute('data-folded', 'false');
    expect(screen.getByTestId('desktop-rail-slot').className).not.toContain(
      'shell-rail-slot--agents-folded',
    );
    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Journal' }));
    await screen.findByTestId('journal-view', {}, { timeout: 5000 });
    expect(screen.getByTestId('desktop-rail-slot')).toHaveAttribute('data-folded', 'false');

    // Focus mode still hides the rail inside Agents; exiting restores it.
    agents = await openUnifiedAgents();
    act(() => {
      useAppStore.getState().setFocusMode(true);
    });
    expect(screen.queryByTestId('desktop-rail')).toBeNull();
    act(() => {
      useAppStore.getState().setFocusMode(false);
    });
    expect(screen.getByTestId('desktop-rail')).toBeInTheDocument();
    expect(screen.getByTestId('desktop-rail-slot')).toHaveAttribute('data-folded', 'false');

    // The Agents ▾ switcher popover still works as a secondary navigation menu.
    const switcher = within(agents).getByTestId('agents-destination-switcher');
    expect(switcher).toHaveTextContent('Agents');
    fireEvent.click(switcher);
    const menu = await within(agents).findByTestId('agents-destination-menu');
    for (const id of ['journal', 'calendar', 'tasks', 'habits', 'flashcards', 'canvas', 'allPages', 'tags', 'graph', 'attachments', 'search', 'extensions', 'settings']) {
      expect(within(menu).getByTestId(`agents-destination-${id}`)).toBeInTheDocument();
    }

    // Escape closes the popover
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(within(agents).queryByTestId('agents-destination-menu')).toBeNull();
    });

    fireEvent.click(switcher);
    fireEvent.click(within(await within(agents).findByTestId('agents-destination-menu')).getByTestId('agents-destination-tasks'));
    await screen.findByTestId('tasks-view', {}, { timeout: 5000 });
    expect(screen.getByTestId('desktop-rail-slot')).toHaveAttribute('data-folded', 'false');

    agents = await openUnifiedAgents();
    fireEvent.click(within(agents).getByTestId('agents-destination-switcher'));
    fireEvent.click(within(agents).getByTestId('agents-destination-settings'));
    await screen.findByTestId('settings-view', {}, { timeout: 15_000 });

    agents = await openUnifiedAgents();
    fireEvent.click(within(agents).getByTestId('agents-destination-switcher'));
    fireEvent.click(within(agents).getByTestId('agents-destination-journal'));
    await screen.findByTestId('journal-view', {}, { timeout: 5000 });
    expect(screen.getByTestId('desktop-rail-slot')).toHaveAttribute('data-folded', 'false');
  }, 20_000);

  it('renders Notes, Projects and Devices sections plus a compact usage / limits footer', async () => {
    await renderEnglishApp();
    const agents = await openUnifiedAgents();
    const sidebar = within(agents).getByTestId('agents-unified-sidebar');

    const notes = within(sidebar).getByTestId('agents-section-notes');
    expect(notes).toHaveTextContent('Notes');
    expect(within(notes).getByText('Podsumowanie notatek z tygodnia')).toBeInTheDocument();
    expect(within(notes).getByTestId('agents-new-note-thread-btn')).toHaveTextContent('New note thread');

    const projects = within(sidebar).getByTestId('agents-section-projects');
    expect(projects).toHaveTextContent('Projects');
    expect(within(projects).getByText('Mapowanie tokenów Nocny 2 do zmiennych CSS')).toBeInTheDocument();
    expect(within(projects).getByTestId('agents-unified-project-proj-brulion')).toHaveTextContent('brulion');
    const branchToolbar = within(agents).getByTestId('agents-branch-toolbar');
    expect(within(branchToolbar).getByTestId('agents-project-select')).toBeInTheDocument();
    expect(within(branchToolbar).getByTestId('agents-project-branch')).toHaveTextContent('t3/rust-phase9-web-m2');
    expect(within(projects).getByTestId('agents-new-project-thread-btn')).toHaveTextContent('New project thread');

    const devices = within(sidebar).getByTestId('agents-section-devices');
    expect(devices).toHaveTextContent('Devices');
    expect(within(devices).getByTestId('agents-device-dev-1')).toHaveTextContent('laptop-biuro');
    expect(within(devices).getByTestId('agents-device-dev-1')).toHaveTextContent('online');
    expect(within(devices).getByTestId('agents-device-dev-2')).toHaveTextContent('offline');

    // Quick device switch shows the run target in the composer
    fireEvent.click(within(devices).getByTestId('agents-device-dev-1'));
    expect(within(devices).getByTestId('agents-device-dev-1')).toHaveAttribute('aria-pressed', 'true');
    expect(within(agents).getByText('On: laptop-biuro')).toBeInTheDocument();

    // Sections collapse and expand
    fireEvent.click(within(sidebar).getByTestId('agents-section-toggle-devices'));
    expect(within(sidebar).getByTestId('agents-section-devices')).toHaveAttribute('data-open', 'false');
    expect(within(sidebar).queryByTestId('agents-device-dev-1')).toBeNull();
    fireEvent.click(within(sidebar).getByTestId('agents-section-toggle-devices'));
    expect(within(sidebar).getByTestId('agents-device-dev-1')).toBeInTheDocument();

    const footer = within(sidebar).getByTestId('agents-usage-footer');
    expect(footer).toHaveTextContent('Usage & limits');
    expect(within(footer).getByTestId('agents-usage-5h')).toHaveTextContent('5h');
    expect(within(footer).getByTestId('agents-usage-7d')).toHaveTextContent('7d');
    expect(footer).toHaveTextContent('No provider limit data yet.');

    // Breadcrumb: Scope / Project / Thread title + branch pill in project mode
    const crumbs = within(agents).getByTestId('agents-breadcrumb');
    expect(crumbs).toHaveTextContent('Projects');
    expect(crumbs).toHaveTextContent('brulion');
    expect(crumbs).toHaveTextContent('Mapowanie tokenów Nocny 2 do zmiennych CSS');
    expect(within(crumbs).getByTestId('agents-branch-pill')).toHaveTextContent('t3/rust-phase9-web-foundation');

    // Selecting a notes thread switches the breadcrumb scope to Notes (no branch pill)
    fireEvent.click(within(notes).getByText('Podsumowanie notatek z tygodnia'));
    await waitFor(() => {
      expect(within(agents).getByTestId('agents-breadcrumb')).toHaveTextContent(
        'Notes/Podsumowanie notatek z tygodnia',
      );
    });
    expect(within(agents).queryByTestId('agents-branch-pill')).toBeNull();
  });

  it('keeps destination "projects" backward compatible by rendering the unified Agents screen with the right dock open and zero duplicate sidebar', async () => {
    await renderEnglishApp();
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'projects' });
    });

    const agents = await screen.findByTestId('agents-view', {}, { timeout: 5000 });
    expect(agents).toHaveAttribute('data-scope', 'projects');
    expect(agents).toHaveAttribute('data-main-view', 'thread');
    expect(within(agents).queryByTestId('agents-code-workspace')).toBeNull();
    const diffDock = within(agents).getByTestId('agents-diff-panel');
    expect(within(diffDock).getByTestId('projects-view')).toBeInTheDocument();
    expect(within(diffDock).getByText('t3/rust-phase9-web-m2')).toBeInTheDocument();
    const railSlot = screen.getByTestId('desktop-rail-slot');
    expect(railSlot).toHaveAttribute('data-folded', 'false');
    expect(railSlot.className).not.toContain('shell-rail-slot--agents-folded');
    const rail = screen.getByTestId('desktop-rail');
    expect(within(rail).getByRole('button', { name: 'Journal' })).toBeInTheDocument();
    expect(within(rail).getByRole('button', { name: 'Calendar' })).toBeInTheDocument();
    expect(within(agents).getByTestId('agents-section-projects')).toBeInTheDocument();

    // Clicking a project thread switches cleanly in the unified thread canvas
    fireEvent.click(within(agents).getByText('Przegląd kontraktu RPC dla WASM'));
    await waitFor(() => {
      expect(within(agents).getByTestId('agents-breadcrumb')).toHaveTextContent(
        'Przegląd kontraktu RPC dla WASM',
      );
    });
    expect(within(agents).getByTestId('agents-branch-pill')).toHaveTextContent('main');

    // Clicking a project folder keeps the unified thread canvas (never mounting a second sidebar)
    fireEvent.click(within(agents).getByTestId('agents-unified-project-proj-brulion'));
    expect(agents).toHaveAttribute('data-main-view', 'thread');
    expect(within(agents).queryByTestId('agents-code-workspace')).toBeNull();
  });

  it('filters the ACP-first agent chooser in real time and selects an agent', async () => {
    installMockTauriInvoke((cmd) => {
      switch (cmd) {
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
              {
                id: 'codex',
                name: 'Codex',
                command: 'codex-acp',
                args: [],
                installed: true,
                resolvedPath: '/usr/bin/codex-acp',
                protocol: 'acp',
              },
              {
                id: 'gemini',
                name: 'Gemini CLI',
                command: 'gemini',
                args: ['--acp'],
                installed: true,
                resolvedPath: '/usr/bin/gemini',
                protocol: 'acp',
              },
              {
                id: 'antigravity',
                name: 'Antigravity',
                command: 'agy-acp',
                args: [],
                installed: false,
                resolvedPath: '',
                protocol: 'acp',
              },
            ],
          };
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
        case 'code_projects_list':
          return [];
        case 'secret_drop_list_or_discard':
          return { drops: [], discardedCount: 0 };
        case 'agent_limits_status':
          return { accounts: [] };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');
    const agents = await openUnifiedAgents();

    const trigger = within(agents).getByTestId('agents-model-picker-btn');
    await waitFor(() => {
      expect(trigger).toHaveTextContent('Claude Code');
    });
    fireEvent.click(trigger);

    const picker = await within(agents).findByTestId('agents-model-picker');
    expect(within(picker).getByTestId('agents-model-group-acp')).toBeInTheDocument();
    for (const removedGroup of ['anthropic', 'openai', 'google', 'ollama']) {
      expect(within(picker).queryByTestId(`agents-model-group-${removedGroup}`)).toBeNull();
    }
    expect(within(picker).getByTestId('agents-model-footer-manage-acp')).toBeInTheDocument();

    const options = within(picker).getAllByTestId('agents-model-option');
    const activeOption = options.find((el) => el.getAttribute('data-model') === 'Claude Code');
    expect(activeOption).toHaveAttribute('aria-selected', 'true');
    expect(activeOption).toHaveAttribute('data-installed', 'true');
    expect(activeOption).toHaveTextContent('Ready');
    expect(activeOption?.querySelector('svg[data-brulion-icon="check"]')).not.toBeNull();

    const missingOption = options.find((el) => el.getAttribute('data-model') === 'Antigravity');
    expect(missingOption).toHaveAttribute('data-installed', 'false');
    expect(missingOption).toHaveTextContent('Not installed');

    const search = within(picker).getByTestId('agents-model-search');
    fireEvent.change(search, { target: { value: 'gemini' } });
    const geminiOptions = within(picker).getAllByTestId('agents-model-option');
    expect(geminiOptions.map((el) => el.getAttribute('data-model'))).toEqual(['Gemini CLI']);

    fireEvent.change(search, { target: { value: 'zzz-no-model' } });
    expect(within(picker).getByTestId('agents-model-empty')).toHaveTextContent('No matching models.');
    expect(within(picker).getByTestId('agents-model-use-custom')).toBeInTheDocument();

    fireEvent.change(search, { target: { value: 'codex' } });
    fireEvent.click(within(picker).getByRole('option', { name: /Codex/ }));
    await waitFor(() => {
      expect(within(agents).queryByTestId('agents-model-picker')).toBeNull();
    });
    expect(within(agents).getByTestId('agents-model-picker-btn')).toHaveTextContent('Codex');
  });

  it('renders the live plan checklist with the approval card beneath the waiting step and answers 1 / 2 / 3 shortcuts', async () => {
    await renderEnglishApp();
    const agents = await openUnifiedAgents();

    const checklist = await within(agents).findByTestId('agents-plan-checklist');
    expect(within(checklist).getByRole('progressbar', { name: 'Plan progress' })).toHaveAttribute(
      'aria-valuenow',
      '33',
    );
    const waitingStep = within(checklist).getByTestId('agents-plan-step-s2');
    expect(waitingStep).toHaveAttribute('data-status', 'waiting');

    const card = within(waitingStep).getByTestId('agent-approval-card');
    expect(Array.from(card.querySelectorAll('kbd')).map((k) => k.textContent)).toEqual(['1', '2', '3']);
    expect(within(card).getByTestId('agent-approval-once')).toHaveTextContent('Allow once');
    expect(within(card).getByTestId('agent-approval-reject')).toBeInTheDocument();

    // Typing digits in the composer must NOT answer the approval
    const composer = within(agents).getByLabelText('What should the agent do?');
    fireEvent.keyDown(composer, { key: '1' });
    expect(within(card).getByTestId('agent-approval-once')).toBeInTheDocument();

    // Pressing `1` with focus outside inputs approves once
    fireEvent.keyDown(window, { key: '1' });
    await waitFor(() => {
      expect(within(agents).getByTestId('agent-approval-card')).toHaveAttribute('data-resolved', 'once');
    });
    expect(within(agents).getByTestId('agent-approval-card')).toHaveTextContent('Approved');
    await waitFor(() => {
      expect(within(agents).getByTestId('agents-plan-step-s2')).toHaveAttribute('data-status', 'done');
    });
  });

  it('toggles the right Changes (diff) panel and the bottom Terminal dock without leaving Agents', async () => {
    await renderEnglishApp();
    const agents = await openUnifiedAgents();

    const diffToggle = within(agents).getByTestId('agents-toggle-diff');
    expect(diffToggle).toHaveAttribute('aria-pressed', 'false');
    expect(within(agents).queryByTestId('agents-diff-panel')).toBeNull();

    fireEvent.click(diffToggle);
    const diffPanel = await within(agents).findByTestId('agents-diff-panel');
    expect(diffToggle).toHaveAttribute('aria-pressed', 'true');
    expect(within(diffPanel).getAllByTestId('agents-diff-file').map((el) => el.textContent)).toEqual([
      'web/src/styles/tokens.css',
      'web/src/styles/fonts.css',
      'web/vite.config.ts',
    ]);
    fireEvent.click(diffToggle);
    expect(within(agents).queryByTestId('agents-diff-panel')).toBeNull();

    const terminalToggle = within(agents).getByTestId('agents-toggle-terminal');
    fireEvent.click(terminalToggle);
    const dock = await within(agents).findByTestId('agents-terminal-dock');
    expect(dock).toHaveTextContent('Terminal');
    expect(terminalToggle).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(within(dock).getByTestId('agents-terminal-close'));
    expect(within(agents).queryByTestId('agents-terminal-dock')).toBeNull();
    expect(screen.getByTestId('agents-view')).toBeInTheDocument();
  });

  it('reuses the real Code git diff and terminal panels in the docks on the native desktop runtime', async () => {
    const project: CodeProjectDto = {
      id: 'proj_dock',
      name: 'brulion',
      rootPath: '/home/jan/brulion',
      addedAt: '2026-12-08 10:00',
      isGitRepo: true,
      currentBranch: 'main',
      dirtyCount: 1,
    };
    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'code_projects_list':
          return [project];
        case 'code_git_status':
          return {
            isGitRepo: true,
            branch: 'main',
            initial: false,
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
            untracked: [],
            branches: [],
            worktrees: [],
            recentCommits: [],
          };
        case 'code_git_checkpoint':
          return { ok: true, checkpoints: [], message: '' };
        case 'code_files_list':
          return { files: [], totalCount: 0, truncated: false };
        case 'code_terminal_exec':
          return {
            exitCode: 0,
            outputLines: [`ran: ${String(args.command ?? '')}`],
            cwd: '/home/jan/brulion',
            durationMs: 5,
            truncated: false,
          };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');
    const agents = await openUnifiedAgents();
    await within(agents).findByTestId('agents-unified-project-proj_dock');

    fireEvent.click(within(agents).getByTestId('agents-toggle-diff'));
    const diffPanel = await within(agents).findByTestId('agents-diff-panel');
    expect(await within(diffPanel).findByTestId('code-changes-panel')).toBeInTheDocument();
    expect(await within(diffPanel).findByTestId('code-change-row-unstaged-src/lib.rs')).toBeInTheDocument();

    fireEvent.click(within(agents).getByTestId('agents-toggle-terminal'));
    const dock = await within(agents).findByTestId('agents-terminal-dock');
    const termInput = within(dock).getByTestId('code-terminal-input');
    fireEvent.change(termInput, { target: { value: 'git status -s' } });
    fireEvent.click(within(dock).getByTestId('code-terminal-run-btn'));
    await waitFor(() => {
      expect(within(dock).getByTestId('code-terminal-output')).toHaveTextContent('ran: git status -s');
    });
    expect(invoke).toHaveBeenCalledWith(
      'code_terminal_exec',
      { projectId: 'proj_dock', command: 'git status -s', cols: 120, rows: 40 },
      undefined,
    );
  });
});
