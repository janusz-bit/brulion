import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import type {
  RemoteFileChangeDto,
  RemoteHostStateDto,
  RemoteThreadDetailDto,
  RemoteThreadMessageDto,
  RemoteThreadSummaryDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { RemoteNewThreadComposer, RemoteThreadCanvas } from './RemoteThreadCanvas';

const THREAD_PATH = 'AI/acp--t3_parity.md';

function makeHost(overrides: Partial<RemoteHostStateDto> = {}): RemoteHostStateDto {
  return {
    deviceId: 'dev_nixos',
    name: 'nixos-workstation',
    host: 'nixos.tail.ts.net',
    url: 'http://nixos.tail.ts.net:8790',
    online: true,
    appAvailable: true,
    features: ['chats', 'code', 'devices', 'terminal'],
    revision: 7,
    chats: [],
    agents: [
      { id: '', name: 'Assistant', running: 0 },
      { id: 'acp:claude', name: 'Claude Code', running: 1 },
    ],
    projects: [{ id: 'brulion', name: 'brulion', path: '/home/jan/brulion' }],
    ...overrides,
  };
}

function makeSummary(overrides: Partial<RemoteThreadSummaryDto> = {}): RemoteThreadSummaryDto {
  return {
    path: THREAD_PATH,
    name: 'Refactor sync engine zażółć',
    partner: 'acp:claude',
    partnerName: 'Claude Code',
    state: 'idle',
    status: '',
    question: '',
    failure: '',
    project: 'brulion',
    worktree: '/home/jan/brulion/wt-sync',
    branch: 'feat/t3-parity',
    messages: 2,
    waiting: 0,
    held: false,
    ended: '',
    changed: 3,
    ...overrides,
  };
}

function makeDetail(overrides: Partial<RemoteThreadDetailDto> = {}): RemoteThreadDetailDto {
  return {
    path: THREAD_PATH,
    state: 'idle',
    status: '',
    partial: '',
    partialCut: false,
    thoughts: '',
    failure: '',
    tools: [],
    plan: [],
    waiting: [],
    held: false,
    options: [],
    messages: 2,
    ...overrides,
  };
}

interface MockHandlers {
  summary?: RemoteThreadSummaryDto;
  detail?: RemoteThreadDetailDto;
  messages?: RemoteThreadMessageDto[];
  changes?: Array<RemoteFileChangeDto & { diff?: string; patch?: string }>;
  branches?: Array<{ name: string; remote: boolean; current: boolean; isDefault: boolean }>;
  cached?: boolean;
  lastSyncedAt?: string;
}

function installTauriMock(handlers: MockHandlers = {}) {
  const calls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    calls.push({ cmd, args });
    switch (cmd) {
      case 'acp_remote_thread_read':
        if (Number(args.waitSecs ?? 0) > 0) {
          return new Promise(() => {});
        }
        return {
          deviceId: String(args.deviceId ?? 'dev_nixos'),
          path: String(args.path ?? THREAD_PATH),
          revision: 7,
          chat: handlers.summary ?? makeSummary(),
          detail: handlers.detail ?? makeDetail(),
          messages: handlers.messages ?? [],
          pageLoaded: true,
          ...(handlers.cached !== undefined ? { cached: handlers.cached } : {}),
          ...(handlers.lastSyncedAt !== undefined ? { lastSyncedAt: handlers.lastSyncedAt } : {}),
        };
      case 'acp_remote_project_changes':
        return {
          ok: true,
          changes: handlers.changes ?? [],
          truncated: false,
        };
      case 'acp_remote_project_branches':
        return {
          ok: true,
          branches: handlers.branches ?? [
            { name: 'main', remote: false, current: true, isDefault: true },
            { name: 'feat/t3-parity', remote: false, current: false, isDefault: false },
          ],
        };
      case 'acp_remote_thread_send':
      case 'acp_remote_thread_stop':
      case 'acp_remote_thread_option':
      case 'acp_remote_thread_answer':
      case 'acp_remote_thread_resume':
        return { ok: true, path: String(args.path ?? THREAD_PATH) };
      case 'acp_remote_thread_start':
        return {
          ok: true,
          path: 'AI/acp--started.md',
          branch: String(args.branch ?? 'main'),
        };
      default:
        return {};
    }
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => 1),
    unregisterCallback: vi.fn(),
  };
  return { calls, invoke };
}

beforeEach(async () => {
  window.localStorage.clear();
  await loadLanguage('en');
  useAppStore.setState({ language: 'en' });
});

afterEach(() => {
  cleanup();
  delete window.__TAURI_INTERNALS__;
  useAppStore.setState({ language: 'en' });
  vi.restoreAllMocks();
});

describe('RemoteThreadCanvas T3 Code header, timeline, WorkLog & composer', () => {
  it('renders T3 Code top bar breadcrumb, live connection dot, panel toggle pressed states, and mobile back navigation', async () => {
    const summary = makeSummary({ state: 'running', changed: 4 });
    installTauriMock({
      summary,
      detail: makeDetail({ state: 'running', status: 'Indexing files…' }),
      messages: [{ id: 'u1', role: 'user', text: 'Check tests', timestamp: '10:00' }],
    });
    const onBack = vi.fn();

    render(
      <RemoteThreadCanvas
        host={makeHost()}
        path={THREAD_PATH}
        initialSummary={summary}
        compact
        onBack={onBack}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    const banner = await screen.findByTestId('remote-thread-banner');
    expect(within(banner).getByTestId('remote-thread-host')).toHaveTextContent('nixos-workstation');
    expect(within(banner).getByTestId('remote-thread-project')).toHaveTextContent('brulion');
    expect(within(banner).getByTestId('remote-thread-title')).toHaveTextContent(
      'Refactor sync engine zażółć',
    );

    const dot = within(banner).getByTestId('remote-connection-dot');
    expect(dot).toHaveAttribute('data-state', 'running');

    const changesBtn = within(banner).getByTestId('remote-toggle-changes-btn');
    expect(changesBtn).toHaveAttribute('aria-pressed', 'false');
    expect(within(changesBtn).getByTestId('remote-changes-count')).toHaveTextContent('4');

    fireEvent.click(changesBtn);
    expect(changesBtn).toHaveAttribute('aria-pressed', 'true');

    const backBtn = within(banner).getByTestId('remote-thread-back-btn');
    fireEvent.click(backBtn);
    expect(onBack).toHaveBeenCalledTimes(1);
  });

  it('shows offline connection dot state when remote host is offline', async () => {
    installTauriMock({
      summary: makeSummary({ state: 'idle' }),
      detail: makeDetail({ state: 'idle' }),
      messages: [],
    });

    render(
      <RemoteThreadCanvas
        host={makeHost({ online: false })}
        path={THREAD_PATH}
        initialSummary={makeSummary({ state: 'idle' })}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    const dot = await screen.findByTestId('remote-connection-dot');
    expect(dot).toHaveAttribute('data-state', 'offline');
    const strip = screen.getByTestId('remote-context-strip');
    expect(strip).toHaveTextContent(/offline/i);
  });

  it('renders clean centered empty hero when remote thread has no messages yet', async () => {
    installTauriMock({
      summary: makeSummary({ state: 'idle', messages: 0 }),
      detail: makeDetail({ state: 'idle', messages: 0 }),
      messages: [],
    });

    render(
      <RemoteThreadCanvas
        host={makeHost()}
        path={THREAD_PATH}
        initialSummary={makeSummary({ state: 'idle', messages: 0 })}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    const hero = await screen.findByTestId('remote-empty-hero');
    expect(hero).toHaveTextContent('Refactor sync engine zażółć');
    expect(hero).toHaveTextContent('No messages yet in this remote thread.');
  });

  it('renders user bubble with clean textContent, assistant prose, hover copy actions, and scroll-to-bottom button', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });

    installTauriMock({
      summary: makeSummary({ state: 'idle' }),
      detail: makeDetail({ state: 'idle' }),
      messages: [
        { id: 'u1', role: 'user', text: 'Sprawdź błąd zażółć', timestamp: '10:05' },
        { id: 'a1', role: 'assistant', text: 'Naprawiono w `sync.rs`.', timestamp: '10:06' },
      ],
    });

    render(
      <RemoteThreadCanvas
        host={makeHost()}
        path={THREAD_PATH}
        initialSummary={makeSummary({ state: 'idle' })}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    const userBubble = await screen.findByTestId('remote-msg-user');
    // Crucial: copy/timestamp metadata must sit outside the bubble so bubble text stays clean.
    expect(userBubble.textContent).toBe('Sprawdź błąd zażółć');

    const copyButtons = screen.getAllByTestId('remote-msg-copy-btn');
    expect(copyButtons).toHaveLength(2);
    fireEvent.click(copyButtons[1]!);
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith('Naprawiono w `sync.rs`.');
    });

    // Simulate scrolling up in the transcript -> floating scroll-to-bottom button appears.
    const transcript = screen.getByTestId('remote-thread-transcript');
    Object.defineProperty(transcript, 'scrollHeight', { configurable: true, value: 1600 });
    Object.defineProperty(transcript, 'clientHeight', { configurable: true, value: 400 });
    Object.defineProperty(transcript, 'scrollTop', {
      configurable: true,
      writable: true,
      value: 300,
    });
    expect(screen.queryByTestId('remote-scroll-bottom-btn')).toBeNull();

    fireEvent.scroll(transcript);
    const scrollBtn = await screen.findByTestId('remote-scroll-bottom-btn');
    fireEvent.click(scrollBtn);
    expect(transcript.scrollTop).toBe(1600);
  });

  it('renders WorkLog collapsible tool rows, plan steps, and quiet active working indicator', async () => {
    installTauriMock({
      summary: makeSummary({ state: 'running' }),
      detail: makeDetail({
        state: 'running',
        status: 'Running cargo check',
        tools: [
          { title: 'Read rust/crates/sync/src/lib.rs', status: 'completed', kind: 'read' },
          { title: 'Run cargo test --workspace', status: 'in_progress', kind: 'terminal' },
        ],
        plan: [
          { content: 'Inspect diff', status: 'completed' },
          { content: 'Run tests', status: 'in_progress' },
        ],
      }),
      messages: [{ id: 'u1', role: 'user', text: 'Fix it', timestamp: '10:00' }],
    });

    render(
      <RemoteThreadCanvas
        host={makeHost()}
        path={THREAD_PATH}
        initialSummary={makeSummary({ state: 'running' })}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    const toolsList = await screen.findByTestId('remote-tools-list');
    const firstToolToggle = within(toolsList).getAllByRole('button')[0]!;
    expect(firstToolToggle).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(firstToolToggle);
    expect(firstToolToggle).toHaveAttribute('aria-expanded', 'true');
    expect(within(toolsList).getByTestId('remote-tool-detail-0')).toHaveTextContent(
      'Read rust/crates/sync/src/lib.rs',
    );

    const working = screen.getByTestId('remote-working-indicator');
    expect(working).toHaveAttribute('role', 'status');
    expect(working).toHaveTextContent('Running cargo check');
  });

  it('renders floating composer with integrated options, circular send/stop actions, and BranchToolbar context strip below', async () => {
    const { calls } = installTauriMock({
      summary: makeSummary({ state: 'idle' }),
      detail: makeDetail({
        state: 'idle',
        options: [
          {
            id: 'model',
            name: 'Model',
            description: '',
            boolean: false,
            current: 'sonnet',
            currentName: 'Claude Sonnet',
            choices: [
              { value: 'sonnet', name: 'Claude Sonnet', group: '' },
              { value: 'opus', name: 'Claude Opus', group: '' },
            ],
          },
        ],
      }),
      messages: [{ id: 'u1', role: 'user', text: 'Hello', timestamp: '10:00' }],
    });

    render(
      <RemoteThreadCanvas
        host={makeHost()}
        path={THREAD_PATH}
        initialSummary={makeSummary({ state: 'idle' })}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    const composerForm = await screen.findByTestId('remote-thread-composer');
    // Options bar is integrated directly inside the composer card footer
    const optionsBar = within(composerForm).getByTestId('remote-options-bar');
    fireEvent.change(within(optionsBar).getByTestId('remote-option-model'), {
      target: { value: 'opus' },
    });
    await waitFor(() => {
      expect(
        calls.some(
          (c) =>
            c.cmd === 'acp_remote_thread_option' &&
            c.args.option === 'model' &&
            c.args.value === 'opus',
        ),
      ).toBe(true);
    });

    // Context strip sits cleanly below the composer with host, worktree path, and git branch
    const contextStrip = screen.getByTestId('remote-context-strip');
    expect(contextStrip).toHaveTextContent('nixos-workstation');
    expect(contextStrip).toHaveTextContent('/home/jan/brulion/wt-sync');
    expect(within(contextStrip).getByTestId('remote-thread-branch')).toHaveTextContent(
      'feat/t3-parity',
    );

    // Circular send button enables when text is entered
    const sendBtn = within(composerForm).getByTestId('remote-send-btn');
    expect(sendBtn).toBeDisabled();
    fireEvent.change(within(composerForm).getByTestId('remote-composer-input'), {
      target: { value: 'Run check' },
    });
    expect(sendBtn).toBeEnabled();
  });

  it('renders T3 Code DiffPanel-style changes list with collapsible file details and close action', async () => {
    installTauriMock({
      summary: makeSummary({ state: 'idle', changed: 2 }),
      detail: makeDetail({ state: 'idle' }),
      changes: [
        {
          path: 'web/src/views/RemoteThreadCanvas.tsx',
          change: 'modified',
          additions: 48,
          deletions: 12,
          binary: false,
        },
        {
          path: 'web/src/styles/views/RemoteThreadCanvas.css',
          change: 'added',
          additions: 220,
          deletions: 0,
          binary: false,
        },
      ],
    });

    render(
      <RemoteThreadCanvas
        host={makeHost()}
        path={THREAD_PATH}
        initialSummary={makeSummary({ state: 'idle', changed: 2 })}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    fireEvent.click(await screen.findByTestId('remote-toggle-changes-btn'));
    const panel = await screen.findByTestId('remote-changes-panel');
    expect(panel).toHaveTextContent('RemoteThreadCanvas.tsx');
    expect(panel).toHaveTextContent('+48');
    expect(panel).toHaveTextContent('-12');

    const rowToggle = within(panel).getByTestId('remote-change-toggle-0');
    expect(rowToggle).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(rowToggle);
    expect(rowToggle).toHaveAttribute('aria-expanded', 'true');
    expect(within(panel).getByTestId('remote-change-detail-0')).toHaveTextContent(
      'web/src/views/RemoteThreadCanvas.tsx',
    );

    fireEvent.click(within(panel).getByTestId('remote-changes-close-btn'));
    expect(screen.queryByTestId('remote-changes-panel')).toBeNull();
  });

  it('names the device in the empty Changes panel', async () => {
    await loadLanguage('pl');
    useAppStore.setState({ language: 'pl' });
    installTauriMock({ changes: [] });

    render(
      <RemoteThreadCanvas
        host={makeHost({ name: 'Biurko Żółć' })}
        path={THREAD_PATH}
        initialSummary={makeSummary({ changed: 0 })}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    fireEvent.click(await screen.findByTestId('remote-toggle-changes-btn'));
    const panel = await screen.findByTestId('remote-changes-panel');
    await waitFor(() => expect(panel).toHaveTextContent('Brak niezatwierdzonych zmian'));
    expect(panel).toHaveTextContent('Brak niezatwierdzonych zmian na Biurko Żółć.');
    expect(panel).not.toHaveTextContent('{device}');
  });

  it('gives the pill clearance to the lowest dock on the phone and leaves no gap above it', async () => {
    installTauriMock();
    render(
      <RemoteThreadCanvas
        host={makeHost({ name: 'Biurko Żółć' })}
        path={THREAD_PATH}
        initialSummary={makeSummary()}
        compact
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );
    const toggle = await screen.findByTestId('remote-toggle-terminal-btn');
    const center = document.querySelector('.rtc-center')!;
    expect(center).not.toHaveAttribute('data-terminal-open');
    fireEvent.click(toggle);
    expect(center).toHaveAttribute('data-terminal-open', 'true');

    const css = readFileSync(
      resolve(process.cwd(), 'src/styles/views/RemoteThreadCanvas.css'),
      'utf8',
    );
    const mobile = String.raw`:root\[data-mobile-shell='true'\] `;
    const rule = (selector: string, declaration: string) =>
      new RegExp(`${mobile}${selector}\\s*\\{[^}]*${declaration}`);
    expect(css).toMatch(
      rule(
        String.raw`\.rtc-canvas \.rtc-terminal-dock:not\(\[data-maximized='true'\]\)`,
        String.raw`padding-bottom:\s*var\(--rtc-pill-clearance\)`,
      ),
    );
    expect(css).toMatch(
      rule(
        String.raw`\.rtc-canvas \.rtc-changes-panel__body`,
        String.raw`padding-bottom:\s*var\(--rtc-pill-clearance\)`,
      ),
    );
    expect(css).toMatch(
      rule(
        String.raw`\.rtc-center\[data-terminal-open='true'\] \.rtc-composer-dock`,
        String.raw`padding-bottom:\s*8px`,
      ),
    );
  });

  it('renders RemoteNewThreadComposer with centered hero heading, floating composer, and BranchToolbar workspace strip', async () => {
    const { calls } = installTauriMock();
    const onStarted = vi.fn();

    render(
      <RemoteNewThreadComposer
        host={makeHost()}
        initialProject="brulion"
        onCancel={vi.fn()}
        onStarted={onStarted}
        onNotify={vi.fn()}
      />,
    );

    const form = screen.getByTestId('remote-new-thread-composer');
    expect(within(form).getByTestId('remote-new-hero-title')).toHaveTextContent(
      'New thread on nixos-workstation',
    );
    fireEvent.click(within(form).getByTestId('remote-new-env-worktree'));
    const branchSelect = await within(form).findByTestId('remote-new-branch-select');
    expect(branchSelect).toHaveValue('main');

    fireEvent.change(within(form).getByTestId('remote-new-prompt-input'), {
      target: { value: 'Ship T3 Code remote canvas' },
    });
    fireEvent.click(within(form).getByTestId('remote-new-start-btn'));

    await waitFor(() => {
      expect(onStarted).toHaveBeenCalledWith('dev_nixos', 'AI/acp--started.md', 'brulion', 'main');
    });
    expect(
      calls.some(
        (c) =>
          c.cmd === 'acp_remote_thread_start' &&
          c.args.project === 'brulion' &&
          c.args.createWorktree === true &&
          c.args.branch === 'main',
      ),
    ).toBe(true);
  });

  it('calls onOpenMobileThreads from the header button on both RemoteThreadCanvas and RemoteNewThreadComposer', async () => {
    installTauriMock();
    const onBack = vi.fn();
    const onOpenMobileThreads = vi.fn();

    const { unmount } = render(
      <RemoteThreadCanvas
        host={makeHost()}
        path={THREAD_PATH}
        initialSummary={makeSummary()}
        compact
        onBack={onBack}
        onOpenMobileThreads={onOpenMobileThreads}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    const backBtn = await screen.findByTestId('remote-thread-back-btn');
    expect(backBtn).toHaveAttribute('aria-label', 'Threads & devices');
    fireEvent.click(backBtn);
    expect(onOpenMobileThreads).toHaveBeenCalledTimes(1);
    expect(onBack).not.toHaveBeenCalled();

    unmount();

    const onCancel = vi.fn();
    const onOpenMobileThreadsNew = vi.fn();
    render(
      <RemoteNewThreadComposer
        host={makeHost()}
        initialProject="brulion"
        onCancel={onCancel}
        onOpenMobileThreads={onOpenMobileThreadsNew}
        onStarted={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    const newBackBtn = screen.getByTestId('remote-new-back-btn');
    expect(newBackBtn).toHaveAttribute('aria-label', 'Threads & devices');
    fireEvent.click(newBackBtn);
    expect(onOpenMobileThreadsNew).toHaveBeenCalledTimes(1);
    expect(onCancel).not.toHaveBeenCalled();
  });

  it('renders GFM tables with Polish diacritics and streaming unclosed code fences via AgentMarkdown', async () => {
    installTauriMock({
      summary: makeSummary({ state: 'running' }),
      detail: makeDetail({
        state: 'running',
        partial: '```rust\nfn żółć() -> usize { 42 }',
      }),
      messages: [
        {
          id: 'a1',
          role: 'assistant',
          text: '| Plik | Liczba |\n| --- | ---: |\n| `src/gęś.rs` | 12 |',
          timestamp: '10:01',
        },
      ],
    });

    render(
      <RemoteThreadCanvas
        host={makeHost()}
        path={THREAD_PATH}
        initialSummary={makeSummary({ state: 'running' })}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    const table = await screen.findByRole('table');
    expect(table).toHaveTextContent('Plik');
    expect(table).toHaveTextContent('src/gęś.rs');
    expect(table).toHaveTextContent('12');

    const liveTurn = await screen.findByTestId('remote-live-turn');
    expect(liveTurn.querySelector('pre, code')).toBeTruthy();
    expect(liveTurn).toHaveTextContent('fn żółć() -> usize { 42 }');
  });

  it('renders Trojan Source invisible-char warning, structured command details, collapsible raw payload, Kbd caps, and 1/2/3 shortcuts in remote approval card', async () => {
    const { calls } = installTauriMock({
      summary: makeSummary({ state: 'asking', question: 'Run shell command' }),
      detail: makeDetail({
        state: 'asking',
        question: {
          text: 'Run shell command',
          details: JSON.stringify({
            command: 'rm -rf ./\u202Ebuild',
            cwd: '/home/jan/brulion',
            reason: 'Clean\u200B cache',
          }),
          options: ['Allow once', 'Always allow', 'Reject'],
          plan: '',
          file: '',
          oldText: '',
          newText: '',
        },
      }),
    });

    render(
      <RemoteThreadCanvas
        host={makeHost()}
        path={THREAD_PATH}
        initialSummary={makeSummary({ state: 'asking', question: 'Run shell command' })}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    const card = await screen.findByTestId('remote-approval-card');
    expect(within(card).getByTestId('remote-approval-invisible-warning')).toBeInTheDocument();
    expect(card.querySelectorAll('.invisible-char-token').length).toBeGreaterThanOrEqual(2);
    expect(within(card).getByTestId('remote-approval-command')).toHaveTextContent('$');
    expect(within(card).getByTestId('remote-approval-command')).toHaveTextContent('rm -rf');

    const rawDetails = within(card).getByTestId('remote-approval-raw-details');
    expect(rawDetails.tagName).toBe('DETAILS');
    expect(rawDetails).not.toHaveAttribute('open');

    const btn1 = within(card).getByTestId('remote-answer-btn-0');
    const btn2 = within(card).getByTestId('remote-answer-btn-1');
    const btn3 = within(card).getByTestId('remote-answer-btn-2');
    expect(btn1.querySelector('kbd')).toHaveTextContent('1');
    expect(btn2.querySelector('kbd')).toHaveTextContent('2');
    expect(btn3.querySelector('kbd')).toHaveTextContent('3');
    expect(btn3).toHaveAttribute('data-destructive', 'true');

    // Pressing "2" while focused inside the composer textarea must NOT trigger approval.
    const textarea = screen.getByTestId('remote-composer-input');
    textarea.focus();
    fireEvent.keyDown(textarea, { key: '2' });
    expect(calls.filter((c) => c.cmd === 'acp_remote_thread_answer')).toHaveLength(0);

    // Blurring the textarea and pressing "2" selects the 2nd option ("Always allow").
    textarea.blur();
    fireEvent.keyDown(window, { key: '2' });

    await waitFor(() => {
      expect(
        calls.some(
          (c) =>
            c.cmd === 'acp_remote_thread_answer' &&
            c.args.path === THREAD_PATH &&
            c.args.option === 'Always allow',
        ),
      ).toBe(true);
    });
  });

  it('uses agentsScrollToBottom aria-label on the scroll-to-bottom button', async () => {
    installTauriMock({
      messages: [
        { id: 'u1', role: 'user', text: 'First', timestamp: '10:00' },
        { id: 'a1', role: 'assistant', text: 'Second', timestamp: '10:01' },
      ],
    });

    render(
      <RemoteThreadCanvas
        host={makeHost()}
        path={THREAD_PATH}
        initialSummary={makeSummary()}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    const timeline = await screen.findByTestId('remote-thread-transcript');
    Object.defineProperty(timeline, 'scrollHeight', { value: 1200, configurable: true });
    Object.defineProperty(timeline, 'clientHeight', { value: 400, configurable: true });
    Object.defineProperty(timeline, 'scrollTop', { value: 100, writable: true, configurable: true });
    fireEvent.scroll(timeline);

    const scrollBtn = await screen.findByTestId('remote-scroll-bottom-btn');
    expect(scrollBtn).toHaveAttribute('aria-label', 'Scroll to latest message');
  });

  it('submits RemoteNewThreadComposer on Enter and preserves newline on Shift+Enter', async () => {
    const { calls } = installTauriMock();
    const onStarted = vi.fn();

    render(
      <RemoteNewThreadComposer
        host={makeHost()}
        initialProject="brulion"
        onCancel={vi.fn()}
        onStarted={onStarted}
        onNotify={vi.fn()}
      />,
    );

    const input = screen.getByTestId('remote-new-prompt-input');
    fireEvent.change(input, { target: { value: 'Check build' } });

    fireEvent.keyDown(input, { key: 'Enter', shiftKey: true });
    expect(calls.filter((c) => c.cmd === 'acp_remote_thread_start')).toHaveLength(0);

    fireEvent.keyDown(input, { key: 'Enter', shiftKey: false });
    await waitFor(() => {
      expect(onStarted).toHaveBeenCalledTimes(1);
    });
    expect(
      calls.some((c) => c.cmd === 'acp_remote_thread_start' && c.args.text === 'Check build'),
    ).toBe(true);
  });

  it('starts a new line on Enter in the phone shell, in a new thread and in an open one', async () => {
    const width = window.innerWidth;
    window.innerWidth = 412;
    try {
      const { calls } = installTauriMock();
      const sent = () =>
        calls.filter((c) => /^acp_remote_thread_(start|send)$/.test(c.cmd)).length;
      const { unmount } = render(
        <RemoteNewThreadComposer
          host={makeHost()}
          initialProject="brulion"
          onCancel={vi.fn()}
          onStarted={vi.fn()}
          onNotify={vi.fn()}
        />,
      );
      const first = screen.getByTestId('remote-new-prompt-input');
      fireEvent.change(first, { target: { value: 'Sprawdź żółwia' } });
      expect(fireEvent.keyDown(first, { key: 'Enter' })).toBe(true);
      unmount();

      render(
        <RemoteThreadCanvas
          host={makeHost()}
          path={THREAD_PATH}
          initialSummary={makeSummary()}
          compact
          onBack={vi.fn()}
          onRefreshOverview={vi.fn()}
          onNotify={vi.fn()}
        />,
      );
      const input = await screen.findByTestId('remote-composer-input');
      fireEvent.change(input, { target: { value: 'Drugi wiersz' } });
      expect(fireEvent.keyDown(input, { key: 'Enter' })).toBe(true);
      expect(sent()).toBe(0);
    } finally {
      window.innerWidth = width;
    }
  });

  it('shows calm offline cache notice with readable transcript and disabled mutations when host is offline', async () => {
    installTauriMock({
      summary: makeSummary({ state: 'running', question: 'Confirm push' }),
      detail: makeDetail({
        state: 'running',
        question: {
          text: 'Confirm push',
          details: '',
          options: ['Allow'],
          plan: '',
          file: '',
          oldText: '',
          newText: '',
        },
      }),
      messages: [
        { id: 'u1', role: 'user', text: 'Cached question', timestamp: '10:00' },
        { id: 'a1', role: 'assistant', text: 'Cached assistant transcript', timestamp: '10:01' },
      ],
      cached: true,
      lastSyncedAt: '2026-12-20T11:30:00Z',
    });

    const offlineHost = makeHost({ online: false }) as RemoteHostStateDto & {
      cached?: boolean;
      lastSyncedAt?: string;
    };
    offlineHost.cached = true;
    offlineHost.lastSyncedAt = '2026-12-20T11:30:00Z';

    render(
      <RemoteThreadCanvas
        host={offlineHost}
        path={THREAD_PATH}
        initialSummary={makeSummary({ state: 'running' })}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    const notice = await screen.findByTestId('remote-offline-notice');
    expect(notice).toHaveTextContent('nixos-workstation');
    expect(notice).toHaveTextContent(/offline/i);
    expect(notice).toHaveTextContent(/last seen/i);

    // Full cached transcript remains readable.
    expect(screen.getByTestId('remote-thread-transcript')).toHaveTextContent(
      'Cached assistant transcript',
    );

    // Sending, stopping, queuing, steering, and answering approvals are cleanly disabled.
    expect(screen.getByTestId('remote-composer-input')).toBeDisabled();
    expect(screen.getByTestId('remote-stop-btn')).toBeDisabled();
    expect(screen.getByTestId('remote-queue-btn')).toBeDisabled();
    expect(screen.getByTestId('remote-steer-btn')).toBeDisabled();
    expect(screen.getByTestId('remote-answer-btn-0')).toBeDisabled();
  });

  it('renders real hunk diff lines when present and rich summary detail when absent in Remote Changes panel', async () => {
    installTauriMock({
      changes: [
        {
          path: 'web/src/views/AgentMarkdown.tsx',
          change: 'modified',
          additions: 2,
          deletions: 1,
          binary: false,
          diff: '@@ -10,3 +10,4 @@\n context line\n-old line\n+new line\n+extra line',
        },
        {
          path: 'rust/crates/brulion-sync/src/lib.rs',
          oldPath: 'rust/crates/brulion-sync/src/old.rs',
          change: 'renamed',
          additions: 5,
          deletions: 3,
          binary: false,
        },
      ],
    });

    render(
      <RemoteThreadCanvas
        host={makeHost()}
        path={THREAD_PATH}
        initialSummary={makeSummary({ changed: 2 })}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    fireEvent.click(await screen.findByTestId('remote-toggle-changes-btn'));

    // Expand file 0 with unified diff payload -> real hunk diff lines
    fireEvent.click(await screen.findByTestId('remote-change-toggle-0'));
    const diffPre = await screen.findByTestId('remote-change-diff-0');
    expect(diffPre.querySelectorAll('[data-diff-kind="hunk"]')).toHaveLength(1);
    expect(diffPre.querySelectorAll('[data-diff-kind="add"]')).toHaveLength(2);
    expect(diffPre.querySelectorAll('[data-diff-kind="del"]')).toHaveLength(1);
    expect(diffPre).toHaveTextContent('new line');

    // Expand file 1 without hunk diff -> rich metadata, branch/worktree context, honest summary note
    fireEvent.click(screen.getByTestId('remote-change-toggle-1'));
    const detail1 = screen.getByTestId('remote-change-detail-1');
    expect(detail1).toHaveTextContent('rust/crates/brulion-sync/src/old.rs → rust/crates/brulion-sync/src/lib.rs');
    expect(detail1).toHaveTextContent('renamed');
    expect(detail1).toHaveTextContent('feat/t3-parity');
    expect(within(detail1).getByTestId('remote-change-summary-only-1')).toBeInTheDocument();
  });

  it('uses rtc-terminal-dock without the conflicting legacy remote-terminal-dock class', async () => {
    installTauriMock();
    render(
      <RemoteThreadCanvas
        host={makeHost()}
        path={THREAD_PATH}
        initialSummary={makeSummary()}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    fireEvent.click(await screen.findByTestId('remote-toggle-terminal-btn'));
    const dock = await screen.findByTestId('remote-terminal-dock');
    expect(dock).toHaveClass('rtc-terminal-dock');
    expect(dock).not.toHaveClass('remote-terminal-dock');
  });
});
