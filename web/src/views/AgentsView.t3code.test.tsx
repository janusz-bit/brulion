import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { readStylesheet } from '@/test/stylesheets';
import { AgentsView } from './AgentsView';
import { ChatWorklogSummary } from './ChatRichCards';

function installMockTauri(
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
) {
  let cbId = 1;
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') return cbId++;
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
  return { invoke };
}

function defaultAcpTauriStub(cmd: string, agents: unknown[] = []): unknown {
  switch (cmd) {
    case 'acp_discover_agents':
      return { agents };
    case 'acp_agents_manage':
      return { agents, customAgents: [] };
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
      return [];
    default:
      return {};
  }
}

function createTauriMockTransport(): RpcTransport {
  const base = createMockTransport({ language: 'en', platform: 'linux' });
  return {
    kind: 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const res = await base.call(method, params);
      if (method === 'agents.list') {
        return {
          ...(res as RpcResult<'agents.list'>),
          devices: [],
        } as RpcResult<M>;
      }
      return res;
    },
    subscribe: base.subscribe.bind(base),
  };
}

/** The declarations of every rule in `css` whose selector list holds exactly `selector`. */
function declarationsOf(css: string, selector: string): string {
  const plain = css.replace(/\/\*[\s\S]*?\*\//g, '');
  const found: string[] = [];
  for (const match of plain.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const selectors = match[1]!.split(',').map((part) => part.trim().replace(/\s+/g, ' '));
    if (selectors.includes(selector)) found.push(match[2]!);
  }
  return found.join('\n');
}

function rectOf(top: number, bottom: number): DOMRect {
  return {
    top,
    bottom,
    left: 0,
    right: 400,
    width: 400,
    height: bottom - top,
    x: 0,
    y: top,
    toJSON: () => ({}),
  };
}

describe('T3 Code v0.1.14 AgentsView redesign', () => {
  beforeEach(async () => {
    window.localStorage.clear();
    delete document.documentElement.dataset.mobileShell;
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport({ language: 'en' })));
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    delete window.__TAURI_INTERNALS__;
    delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
      .__TAURI_EVENT_PLUGIN_INTERNALS__;
    vi.restoreAllMocks();
  });

  it('orders Projects before Notes, collapses project folders, and filters threads live via sidebar search', async () => {
    render(<AgentsView />);

    const sidebar = screen.getByTestId('agents-unified-sidebar');
    const projects = within(sidebar).getByTestId('agents-section-projects');
    const notes = within(sidebar).getByTestId('agents-section-notes');

    // Projects section comes before Notes in the sidebar DOM order
    expect(projects.compareDocumentPosition(notes) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

    // No raw <select> dropdowns clutter the sidebar (moved into BranchToolbar below composer)
    expect(sidebar.querySelector('select')).toBeNull();

    // Project folder collapses and expands its child threads
    const folder = within(projects).getByTestId('agents-project-folder-proj-brulion');
    expect(folder).toHaveAttribute('data-collapsed', 'false');
    expect(within(folder).getByText('Mapowanie tokenów Nocny 2 do zmiennych CSS')).toBeInTheDocument();

    fireEvent.click(within(folder).getByTestId('agents-project-folder-toggle-proj-brulion'));
    expect(folder).toHaveAttribute('data-collapsed', 'true');
    expect(within(folder).queryByText('Mapowanie tokenów Nocny 2 do zmiennych CSS')).toBeNull();

    fireEvent.click(within(folder).getByTestId('agents-project-folder-toggle-proj-brulion'));
    expect(folder).toHaveAttribute('data-collapsed', 'false');

    // Live search filters by title / branch and clears cleanly
    const search = within(sidebar).getByTestId('agents-sidebar-search');
    fireEvent.change(search, { target: { value: 'WASM' } });
    expect(within(projects).getByText('Przegląd kontraktu RPC dla WASM')).toBeInTheDocument();
    expect(within(projects).queryByText('Mapowanie tokenów Nocny 2 do zmiennych CSS')).toBeNull();
    expect(within(notes).queryByText('Podsumowanie notatek z tygodnia')).toBeNull();

    // Non-matching search shows the empty notice
    fireEvent.change(search, { target: { value: 'zzz-does-not-exist-999' } });
    expect(within(sidebar).getByTestId('agents-sidebar-search-empty')).toHaveTextContent(
      'No matching threads.',
    );

    // Clearing search restores all threads
    fireEvent.click(within(sidebar).getByTestId('agents-sidebar-search-clear'));
    expect(within(projects).getByText('Mapowanie tokenów Nocny 2 do zmiennych CSS')).toBeInTheDocument();
    expect(within(notes).getByText('Podsumowanie notatek z tygodnia')).toBeInTheDocument();
  });

  it('renders a single 48px desktop header (no top tabs bar), utility footer tabs, and inline double-click header rename', async () => {
    render(<AgentsView />);

    // No stacked tabs bar or empty automations banner above the chat canvas
    expect(screen.queryByTestId('agents-tabs-bar')).toBeNull();
    expect(screen.queryByTestId('agents-automations-strip')).toBeNull();

    // Header houses labelled Changes and Terminal toggles (Variant A: no separate Code mode button) and NOT ModelPicker
    const head = screen.getByTestId('agents-unified-head');
    expect(within(head).queryByTestId('agents-header-code-btn')).toBeNull();
    expect(within(head).getByTestId('agents-toggle-diff')).toBeInTheDocument();
    expect(within(head).getByTestId('agents-toggle-terminal')).toBeInTheDocument();
    expect(within(head).queryByTestId('agents-model-picker-btn')).toBeNull();

    // Labelled utility footer exposes Agents (manager modal), Devices, and Usage — no obsolete manual ACP tab
    const utilityFooter = screen.getByTestId('agents-utility-footer');
    expect(within(utilityFooter).getByTestId('agents-footer-agents-btn')).toHaveTextContent(
      'Agents',
    );
    expect(within(utilityFooter).getByTestId('agents-utility-tab-security')).toHaveTextContent('Devices');
    expect(within(utilityFooter).getByTestId('agents-utility-tab-usage')).toHaveTextContent('Usage');
    expect(within(utilityFooter).queryByRole('tab', { name: 'ACP Agents' })).toBeNull();

    // Double-clicking the thread title in the header opens inline rename and commits on Enter
    const crumbs = within(head).getByTestId('agents-breadcrumb');
    const titleEl = crumbs.querySelector('.agents-unified-crumbs__title')!;
    fireEvent.doubleClick(titleEl);
    const renameInput = within(head).getByTestId('agents-header-rename-input');
    fireEvent.change(renameInput, { target: { value: 'Renamed T3 thread' } });
    fireEvent.keyDown(renameInput, { key: 'Enter' });

    await waitFor(() => {
      expect(within(head).getByTestId('agents-breadcrumb')).toHaveTextContent('Renamed T3 thread');
    });
  });

  it('places ModelPicker, ModePicker, and circular Send/Stop inside the floating composer, with BranchToolbar below it', async () => {
    render(<AgentsView />);

    const composer = screen.getByTestId('agents-floating-composer');
    expect(within(composer).getByTestId('agents-model-picker-btn')).toBeInTheDocument();

    // Mode picker exposes strictly 2 modes (T3Code and Notes) and switches cleanly
    const modeBtn = within(composer).getByTestId('agents-mode-picker-btn');
    fireEvent.click(modeBtn);
    const modePopover = await within(composer).findByTestId('agents-mode-picker');
    const modeOptions = within(modePopover).getAllByRole('menuitemradio');
    expect(modeOptions).toHaveLength(2);
    expect(within(modePopover).getByTestId('agents-mode-opt-t3code')).toHaveTextContent('T3Code');
    expect(within(modePopover).getByTestId('agents-mode-opt-notes')).toHaveTextContent('Notes');
    fireEvent.click(within(modePopover).getByTestId('agents-mode-opt-notes'));
    expect(modeBtn).toHaveTextContent('Notes');
    fireEvent.click(modeBtn);
    fireEvent.click(
      within(await within(composer).findByTestId('agents-mode-picker')).getByTestId(
        'agents-mode-opt-t3code',
      ),
    );
    expect(modeBtn).toHaveTextContent('T3Code');

    // Circular Send button is disabled while draft is empty and enables when text is typed
    const sendBtn = within(composer).getByTestId('chat-send');
    expect(sendBtn.className).toContain('t3-composer-circle-btn--send');
    expect(sendBtn).toBeDisabled();

    const textarea = within(composer).getByTestId('chat-composer-input');
    fireEvent.change(textarea, { target: { value: 'Check build status' } });
    expect(sendBtn).not.toBeDisabled();

    // Quiet BranchToolbar below composer exposes Local/Worktree/Scratch toggle, project selector, and git branch
    const branchToolbar = screen.getByTestId('agents-branch-toolbar');
    const envToggle = within(branchToolbar).getByTestId('agents-env-mode-toggle');
    expect(envToggle).toHaveTextContent('Local folder');
    fireEvent.click(envToggle);
    expect(envToggle).toHaveTextContent('New worktree');
    fireEvent.click(envToggle);
    expect(envToggle).toHaveTextContent('No project (Scratch)');
    fireEvent.click(envToggle);
    expect(envToggle).toHaveTextContent('Local folder');

    expect(within(branchToolbar).getByTestId('agents-project-select')).toBeInTheDocument();
    expect(within(branchToolbar).getByTestId('agents-project-branch')).toHaveTextContent(
      't3/rust-phase9-web-m2',
    );
  });

  it('shows the centered Draft Hero with project picker & starter chips for a fresh 0-message thread', async () => {
    render(<AgentsView />);

    // Click the hover `+` button on a project folder to create a fresh 0-message thread
    const sidebar = screen.getByTestId('agents-unified-sidebar');
    fireEvent.click(within(sidebar).getByTestId('agents-project-new-thread-proj-brulion'));

    const hero = await screen.findByTestId('agents-draft-hero');
    expect(within(hero).getByTestId('agents-hero-project-select')).toBeInTheDocument();
    expect(within(hero).getByTestId('agents-floating-composer')).toBeInTheDocument();

    // Clicking a starter prompt populates the floating composer immediately
    const starters = within(hero).getByTestId('agents-draft-starters');
    const firstChip = starters.querySelector('button')!;
    const expectedText = firstChip.textContent ?? '';
    fireEvent.click(firstChip);

    const textarea = within(hero).getByTestId('chat-composer-input') as HTMLTextAreaElement;
    expect(textarea.value).toBe(expectedText);

    // Submitting sends the prompt and transitions from Draft Hero into the transcript
    fireEvent.click(within(hero).getByTestId('chat-send'));
    await waitFor(() => {
      expect(screen.queryByTestId('agents-draft-hero')).toBeNull();
    });
    expect(screen.getByText(expectedText)).toBeInTheDocument();
  });

  it('renders persisted workLog strings as compact expandable WorkLog rows and renders markdown lists & inline code in user bubbles', async () => {
    // 1. Standalone ChatWorklogSummary parsing & expansion
    const { unmount } = render(
      <ChatWorklogSummary workLog={'Read src/App.tsx (120ms) · Run cargo test (1.4s)'} />,
    );
    const worklog = screen.getByTestId('chat-worklog-summary');
    expect(worklog.className).toContain('t3-worklog');
    expect(worklog).toHaveTextContent('Read src/App.tsx');

    // Expand to see individual quiet rows
    fireEvent.click(worklog.querySelector('summary')!);
    expect(worklog.querySelectorAll('.t3-worklog__row')).toHaveLength(2);
    unmount();

    // 2. Semantic markdown lists and inline code in user prompt inside AgentsView
    const baseState = useAppStore.getState();
    const activeId = baseState.activeThreadId;
    act(() => {
      useAppStore.setState({
        agentThreads: baseState.agentThreads.map((th) =>
          th.id === activeId
            ? {
                ...th,
                messages: [
                  {
                    id: 'u-md-1',
                    role: 'user',
                    text: 'Inspect `src/views/AgentsView.tsx` please',
                    timestamp: '14:20',
                  },
                  {
                    id: 'a-md-1',
                    role: 'assistant',
                    text: 'Checked:\n1. First step\n2. Second step\n\n- Bullet alpha\n- Bullet beta',
                    workLog: 'Search AgentsView.tsx (45ms) · Read styles (18ms)',
                    timestamp: '14:21',
                  },
                ],
              }
            : th,
        ),
      });
    });

    render(<AgentsView />);

    // User bubble renders inline code tag cleanly
    const userCode = document.querySelector('.agent-msg-user code');
    expect(userCode).not.toBeNull();
    expect(userCode?.textContent).toBe('src/views/AgentsView.tsx');

    // Assistant prose renders semantic <ol> and <ul> via AgentMarkdown
    const md = screen.getByTestId('chat-msg-markdown');
    expect(md.querySelectorAll('ol li')).toHaveLength(2);
    expect(md.querySelectorAll('ul li')).toHaveLength(2);

    // Persisted workLog rendered via quiet ChatWorklogSummary
    expect(screen.getByTestId('chat-worklog-summary')).toBeInTheDocument();
  });

  it('renders file:// vault links cleanly in AgentsView without raw URLs and formats code labels', () => {
    const baseState = useAppStore.getState();
    const activeId = baseState.activeThreadId ?? baseState.agentThreads[0]?.id;
    expect(activeId).toBeTruthy();

    act(() => {
      useAppStore.setState({
        vaultPath: '/home/dinosaur/Brulion/notatnik',
        agentThreads: baseState.agentThreads.map((th) =>
          th.id === activeId
            ? {
                ...th,
                messages: [
                  {
                    id: 'a-file-1',
                    role: 'assistant',
                    text: [
                      'Notatnik w [`/home/dinosaur/Brulion/notatnik`](file:///home/dinosaur/Brulion/notatnik).',
                      '',
                      '- [2026-12-19.md](file:///home/dinosaur/Brulion/notatnik/journals/2026-12-19.md)',
                    ].join('\n'),
                    timestamp: '11:37',
                  },
                ],
              }
            : th,
        ),
      });
    });

    render(<AgentsView />);

    const md = screen.getByTestId('chat-msg-markdown');
    expect(md.textContent).not.toContain('file:///');
    expect(md.textContent).not.toContain('[`');
    expect(within(md).getByTestId('inline-file-ref').querySelector('code')?.textContent).toBe(
      '/home/dinosaur/Brulion/notatnik',
    );
    const noteLink = within(md).getByTestId('inline-file-link');
    expect(noteLink).toHaveTextContent('2026-12-19.md');
  });

  it('enforces T3 Code visual CSS contracts (neutral active thread, flush-right scrollbar, 3px coral place bar)', () => {
    const css = readStylesheet('agents-unified.css');
    // Neutral active thread surface with 3px coral inset place bar (DESIGN.md:613-616, 797-809)
    expect(css).toMatch(/\.agents-unified \.agents-thread-row--active\s*\{[\s\S]*?var\(--brulion-bg-selected\)/);
    expect(css).toMatch(/\.agents-unified \.agents-thread-row--active::before\s*\{[\s\S]*?var\(--brulion-accent\)/);
    // Flush-right outer timeline scroller
    expect(css).toMatch(/\.agents-transcript-scroll\s*\{[\s\S]*?overflow-y:\s*auto/);
    expect(css).toMatch(/\.agents-unified \.agents-transcript\s*\{[\s\S]*?max-width:\s*736px/);
    // Proper markdown list indent so markers never clip on mobile
    expect(css).toMatch(/\.t3-prose__list\s*\{[\s\S]*?padding-inline-start:\s*1\.4em/);
  });

  it('shows the ACP setup strip across tabs on native runtime when no local ACP agent or paired device exists (and omits direct-API nags)', async () => {
    // Web build omits direct-API Configure AI nags and native-only ACP setup strip
    const webRender = render(<AgentsView />);
    expect(screen.queryByTestId('agents-configure-ai-btn')).toBeNull();
    expect(screen.queryByTestId('agents-configure-ai-strip')).toBeNull();
    expect(screen.queryByTestId('agents-acp-setup-strip')).toBeNull();
    webRender.unmount();

    // Native runtime with 0 installed ACP agents and 0 paired devices shows the ACP setup strip
    installMockTauri((cmd) => defaultAcpTauriStub(cmd, []));
    await act(async () => {
      await useAppStore.getState().bootstrap(new BrulionClient(createTauriMockTransport()));
    });
    render(<AgentsView />);

    const strip = await screen.findByTestId('agents-acp-setup-strip');
    const manageBtn = within(strip).getByTestId('agents-open-acp-manager-btn');
    expect(manageBtn).toHaveTextContent('Manage ACP agents');
    // One Warm Light (DESIGN.md:710-712): setup strip uses secondary button, not competing coral fill
    expect(manageBtn.className).toContain('b-btn--secondary');
    expect(within(strip).getByTestId('agents-connect-computer-btn')).toHaveTextContent(
      'Connect to computer',
    );
    expect(within(strip).getByTestId('agents-acp-setup-dismiss-btn')).toBeInTheDocument();
    expect(screen.queryByTestId('agents-configure-ai-btn')).toBeNull();

    const footer = screen.getByTestId('agents-utility-footer');
    for (const testId of ['agents-utility-tab-usage', 'agents-utility-tab-security']) {
      fireEvent.click(within(footer).getByTestId(testId));
      expect(screen.getAllByTestId('agents-open-acp-manager-btn')).toHaveLength(1);
      expect(screen.getAllByTestId('agents-connect-computer-btn')).toHaveLength(1);
    }

    // Opening the right Changes/Files/History dock keeps the same single setup strip
    fireEvent.click(screen.getByTestId('agents-toggle-diff'));
    expect(screen.getByTestId('agents-diff-panel')).toBeInTheDocument();
    expect(screen.getAllByTestId('agents-open-acp-manager-btn')).toHaveLength(1);

    // Clicking Manage ACP agents opens the ACP Agents Manager modal
    fireEvent.click(screen.getByTestId('agents-open-acp-manager-btn'));
    expect(await screen.findByTestId('acp-agents-manager-modal')).toBeInTheDocument();
  });

  it('shows the ACP setup strip on the phone and hides it once an installed ACP agent is discovered', async () => {
    installMockTauri((cmd) => defaultAcpTauriStub(cmd, []));
    await act(async () => {
      await useAppStore.getState().bootstrap(new BrulionClient(createTauriMockTransport()));
    });
    const firstRender = render(<AgentsView compact />);

    const strip = await screen.findByTestId('agents-acp-setup-strip');
    expect(within(strip).getByTestId('agents-open-acp-manager-btn')).toHaveTextContent(
      'Manage ACP agents',
    );
    expect(within(strip).getByTestId('agents-connect-computer-btn')).toHaveTextContent(
      'Connect to computer',
    );
    expect(screen.queryByTestId('agents-configure-ai-btn')).toBeNull();
    expect(screen.queryByTestId('agents-configure-ai-strip')).toBeNull();

    fireEvent.click(screen.getByTestId('agents-mobile-threads-btn'));
    fireEvent.click(screen.getByTestId('agents-mobile-tab-usage'));
    expect(screen.getAllByTestId('agents-open-acp-manager-btn')).toHaveLength(1);

    const css = readStylesheet('android-mobile.css');
    expect(declarationsOf(css, ":root[data-mobile-shell='true'] .agents-acp-setup-strip")).toMatch(
      /padding:/,
    );
    expect(
      declarationsOf(css, ":root[data-mobile-shell='true'] .acp-manager-agent__actions .b-btn"),
    ).toMatch(/min-height:\s*var\(--brulion-touch-target\)/);

    firstRender.unmount();

    // Once an installed ACP agent is discovered, the setup strip is hidden cleanly
    installMockTauri((cmd) =>
      defaultAcpTauriStub(cmd, [
        {
          id: 'claude',
          name: 'Claude Code',
          command: 'claude-agent-acp',
          args: [],
          installed: true,
          resolvedPath: '/usr/bin/claude-agent-acp',
          protocol: 'acp',
        },
      ]),
    );
    render(<AgentsView compact />);
    await waitFor(() => {
      expect(screen.getByTestId('agents-model-picker-btn')).toHaveTextContent('Claude Code');
    });
    expect(screen.queryByTestId('agents-acp-setup-strip')).toBeNull();
    expect(screen.queryByTestId('agents-open-acp-manager-btn')).toBeNull();
  });

  it('claims no model while no ACP agent is discovered, omits direct-API models, and supports custom ACP agent selection', async () => {
    const sendAgentMessage = vi.fn(async () => {});
    useAppStore.setState({ sendAgentMessage });
    render(<AgentsView />);

    const picker = screen.getByTestId('agents-model-picker-btn');
    expect(picker).toHaveTextContent('Choose ACP agent');
    expect(picker).not.toHaveTextContent('Claude Sonnet');
    expect(picker).not.toHaveTextContent('GPT-5 mini');
    expect(picker).not.toHaveTextContent('Thinking');

    fireEvent.click(screen.getByTestId('agents-sidebar-new-thread-btn'));
    await waitFor(() => expect(sendAgentMessage).toHaveBeenCalled());
    expect(sendAgentMessage).toHaveBeenLastCalledWith(
      expect.not.objectContaining({ model: expect.anything() }),
    );

    // Picker omits direct-API models and lets the user enter a custom ACP agent id
    fireEvent.click(picker);
    const popover = screen.getByTestId('agents-model-picker');
    expect(within(popover).getByTestId('agents-model-unconfigured-hint')).toBeInTheDocument();
    expect(within(popover).getByTestId('agents-model-manage-acp-btn')).toBeInTheDocument();
    expect(within(popover).queryByTestId('agents-model-configure-ai-btn')).toBeNull();
    expect(within(popover).queryByText('GPT-5 mini')).toBeNull();

    fireEvent.change(within(popover).getByTestId('agents-model-search'), {
      target: { value: 'custom-acp-agent' },
    });
    fireEvent.click(within(popover).getByTestId('agents-model-use-custom'));
    expect(picker).toHaveTextContent('custom-acp-agent');
  });

  it('opens the model popover on the side with room and never taller than that room', async () => {
    render(<AgentsView />);
    const picker = screen.getByTestId('agents-model-picker-btn');
    const controls = picker.closest<HTMLElement>('.t3-composer__controls')!;
    const center = picker.closest<HTMLElement>('.agents-unified-center')!;
    vi.spyOn(center, 'getBoundingClientRect').mockReturnValue(rectOf(84, 770));
    const controlsRect = vi.spyOn(controls, 'getBoundingClientRect');

    // Composer in the middle of a 1200x800 window: upwards, bounded by the header
    controlsRect.mockReturnValue(rectOf(497, 525));
    fireEvent.click(picker);
    expect(controls).toHaveAttribute('data-popover-side', 'up');
    expect(controls.style.getPropertyValue('--agents-popover-space')).toBe('397px');
    fireEvent.click(picker);

    // Composer right under the header: downwards
    controlsRect.mockReturnValue(rectOf(200, 228));
    fireEvent.click(picker);
    expect(controls).toHaveAttribute('data-popover-side', 'down');
    expect(controls.style.getPropertyValue('--agents-popover-space')).toBe('526px');

    const css = readStylesheet('agents-unified.css');
    expect(
      declarationsOf(css, '.agents-unified-model--up .agents-unified-model__popover'),
    ).toMatch(/max-height:[^;]*var\(--agents-popover-space/);
  });

  it('keeps the phone model sheet on screen, the mode menu inside the composer and the docks above the pill', () => {
    const css = [
      readStylesheet('agents-unified.css'),
      readStylesheet('android-mobile.css'),
    ].join('\n');
    const mobile = ":root[data-mobile-shell='true']";

    // The sheet is in flow at the bottom of its scrim: an inherited `bottom` would lift it off screen
    const sheet = declarationsOf(css, `${mobile} .agents-unified-model__popover`);
    expect(sheet).toMatch(/position:\s*relative/);
    expect(sheet).toMatch(/bottom:\s*auto/);

    // The mode menu is anchored to the composer's controls, not to its own button near the edge
    expect(declarationsOf(css, `${mobile} .t3-mode-picker`)).toMatch(/position:\s*static/);
    expect(declarationsOf(css, `${mobile} .t3-mode-picker .t3-composer-popover`)).toMatch(
      /max-width:\s*100%/,
    );

    // Controls may wrap (the device chip) instead of running under the microphone
    const controls = declarationsOf(css, '.agents-unified .t3-composer__controls');
    expect(controls).toMatch(/flex-wrap:\s*wrap/);
    expect(controls).not.toMatch(/nowrap/);

    // The terminal dock clears the floating pill, and the composer above it keeps no dead gap
    expect(declarationsOf(css, `${mobile} .agents-unified .agents-unified-terminal`)).toMatch(
      /padding-bottom:\s*var\(--agents-pill-clearance\)/,
    );
    expect(
      declarationsOf(
        css,
        `${mobile} .agents-unified-main[data-terminal-open='true'] .agents-unified-body .t3-composer-shell`,
      ),
    ).toMatch(/padding-bottom:\s*8px/);
  });

  it('marks the open terminal dock on the main column and styles a one-step work log like the folding one', () => {
    const { unmount } = render(<AgentsView />);
    const main = document.querySelector('.agents-unified-main')!;
    expect(main).not.toHaveAttribute('data-terminal-open');
    fireEvent.click(screen.getByTestId('agents-toggle-terminal'));
    expect(main).toHaveAttribute('data-terminal-open', 'true');
    unmount();

    render(<ChatWorklogSummary workLog="Przeczytano żółć.md (120ms)" />);
    const summary = screen.getByTestId('chat-worklog-summary').firstElementChild!;
    expect(summary.tagName).toBe('DIV');
    expect(summary).toHaveClass('t3-worklog__summary', 't3-worklog__summary--static');

    const css = readStylesheet('agents-unified.css');
    expect(declarationsOf(css, '.agents-unified .t3-worklog__summary')).toMatch(
      /display:\s*inline-flex/,
    );
    expect(declarationsOf(css, '.t3-worklog__lead-icon')).toMatch(/flex-shrink:\s*0/);
  });
});
