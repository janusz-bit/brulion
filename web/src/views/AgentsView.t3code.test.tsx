import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { readStylesheet } from '@/test/stylesheets';
import { AgentsView } from './AgentsView';
import { ChatWorklogSummary } from './ChatRichCards';

describe('T3 Code v0.1.14 AgentsView redesign', () => {
  beforeEach(async () => {
    window.localStorage.clear();
    delete document.documentElement.dataset.mobileShell;
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport({ language: 'en' })));
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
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

    // Header houses PanelLayoutControls (Code, Changes, Terminal) and NOT the ModelPicker
    const head = screen.getByTestId('agents-unified-head');
    expect(within(head).getByTestId('agents-header-code-btn')).toBeInTheDocument();
    expect(within(head).getByTestId('agents-toggle-diff')).toBeInTheDocument();
    expect(within(head).getByTestId('agents-toggle-terminal')).toBeInTheDocument();
    expect(within(head).queryByTestId('agents-model-picker-btn')).toBeNull();

    // Utility tabs live in the slim sidebar footer with accessible role="tab" semantics
    const utilityFooter = screen.getByTestId('agents-utility-footer');
    expect(within(utilityFooter).getByRole('tab', { name: 'AI Chat' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(within(utilityFooter).getByRole('tab', { name: 'ACP Agents' })).toBeInTheDocument();
    expect(within(utilityFooter).getByRole('tab', { name: 'Usage & Limits' })).toBeInTheDocument();
    expect(
      within(utilityFooter).getByRole('tab', { name: 'Secret Drop & Devices' }),
    ).toBeInTheDocument();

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

    // Mode picker opens and switches modes
    const modeBtn = within(composer).getByTestId('agents-mode-picker-btn');
    fireEvent.click(modeBtn);
    const modePopover = await within(composer).findByTestId('agents-mode-picker');
    fireEvent.click(within(modePopover).getByRole('menuitemradio', { name: 'Auto' }));
    expect(modeBtn).toHaveTextContent('Auto');

    // Circular Send button is disabled while draft is empty and enables when text is typed
    const sendBtn = within(composer).getByTestId('chat-send');
    expect(sendBtn.className).toContain('t3-composer-circle-btn--send');
    expect(sendBtn).toBeDisabled();

    const textarea = within(composer).getByTestId('chat-composer-input');
    fireEvent.change(textarea, { target: { value: 'Check build status' } });
    expect(sendBtn).not.toBeDisabled();

    // Quiet BranchToolbar below composer exposes Local/Worktree toggle, project selector, and git branch
    const branchToolbar = screen.getByTestId('agents-branch-toolbar');
    const envToggle = within(branchToolbar).getByTestId('agents-env-mode-toggle');
    expect(envToggle).toHaveTextContent('Local');
    fireEvent.click(envToggle);
    expect(envToggle).toHaveTextContent('Worktree');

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

    // Assistant prose renders semantic <ol> and <ul> with .t3-prose__list
    const md = screen.getByTestId('chat-msg-markdown');
    expect(md.querySelectorAll('ol.t3-prose__list--ol li')).toHaveLength(2);
    expect(md.querySelectorAll('ul.t3-prose__list--ul li')).toHaveLength(2);

    // Persisted workLog rendered via quiet ChatWorklogSummary
    expect(screen.getByTestId('chat-worklog-summary')).toBeInTheDocument();
  });

  it('enforces T3 Code visual CSS contracts (neutral active thread, flush-right scrollbar, zero coral stripe)', () => {
    const css = readStylesheet('agents-unified.css');
    // Neutral active thread surface (no coral accent background on active thread row)
    expect(css).toMatch(/\.agents-unified \.agents-thread-row--active\s*\{[\s\S]*?var\(--brulion-bg-selected\)/);
    // Flush-right outer timeline scroller
    expect(css).toMatch(/\.agents-transcript-scroll\s*\{[\s\S]*?overflow-y:\s*auto/);
    expect(css).toMatch(/\.agents-unified \.agents-transcript\s*\{[\s\S]*?max-width:\s*736px/);
    // Proper markdown list indent so markers never clip on mobile
    expect(css).toMatch(/\.t3-prose__list\s*\{[\s\S]*?padding-inline-start:\s*1\.4em/);
  });
});
