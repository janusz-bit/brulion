import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { PtyScreenSnapshotDto, PtySessionInfoDto } from '@/rpc';
import type { CodeWorkspace } from '@/views/CodeView';
import { EnhancedCodeTerminalPanel } from './CodeTerminalPanel';

type PtyInput = {
  sessionId: string;
  data?: string;
  keyName?: string;
  modifiers?: unknown;
  isPaste?: boolean;
};

const pty = vi.hoisted(() => ({
  /** What reached the "shell", in the order the native side received it. */
  delivered: [] as string[],
  /** Milliseconds each call to `codePtyInput` takes before it lands; by call number. */
  latency: (_call: number): number => 0,
  /** Calls whose promise rejects instead (by call number). */
  failing: new Set<number>(),
  calls: 0,
  inFlight: 0,
  maxInFlight: 0,
  spawned: 0,
  spawnOutcome: 'ok' as 'ok' | 'unavailable' | { reject: unknown },
  initialSnapshot: null as PtyScreenSnapshotDto | null,
  listeners: new Set<(snap: PtyScreenSnapshotDto) => void>(),
}));

function describeInput(input: PtyInput): string {
  if (input.keyName) return `<${input.keyName}>`;
  if (input.isPaste) return `[paste:${input.data ?? ''}]`;
  return input.data ?? '';
}

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc')>();
  return {
    ...actual,
    codePtySpawn: vi.fn(async (): Promise<PtySessionInfoDto> => {
      pty.spawned += 1;
      if (typeof pty.spawnOutcome === 'object') {
        throw pty.spawnOutcome.reject;
      }
      if (pty.spawnOutcome === 'unavailable') {
        return {
          sessionId: '',
          projectId: 'proj',
          title: 'Terminal',
          cwd: '',
          shell: '',
          cols: 100,
          rows: 28,
          running: false,
          exitCode: null,
          usesPty: false,
          altScreen: false,
        } as PtySessionInfoDto;
      }
      return {
        sessionId: `pty-${pty.spawned}`,
        projectId: 'proj',
        title: 'Terminal',
        cwd: '/tmp/proj',
        shell: '/bin/sh',
        cols: 100,
        rows: 28,
        running: true,
        exitCode: null,
        usesPty: true,
        altScreen: false,
      } as PtySessionInfoDto;
    }),
    codePtySnapshot: vi.fn(
      async (sessionId: string) =>
        (pty.initialSnapshot
          ? { ...pty.initialSnapshot, sessionId }
          : null) as unknown as PtyScreenSnapshotDto,
    ),
    codePtyResize: vi.fn(async () => null as unknown as PtyScreenSnapshotDto),
    codePtyClose: vi.fn(async () => ({ ok: true })),
    codePtySearch: vi.fn(async () => ({ hits: [] })),
    subscribeTerminalOutput: vi.fn((cb: (snap: PtyScreenSnapshotDto) => void) => {
      pty.listeners.add(cb);
      return () => {
        pty.listeners.delete(cb);
      };
    }),
    codePtyInput: vi.fn((input: PtyInput) => {
      const call = pty.calls++;
      pty.inFlight += 1;
      pty.maxInFlight = Math.max(pty.maxInFlight, pty.inFlight);
      return new Promise((resolve, reject) => {
        setTimeout(() => {
          pty.inFlight -= 1;
          if (pty.failing.has(call)) {
            reject(new Error('write failed'));
            return;
          }
          pty.delivered.push(`${input.sessionId}:${describeInput(input)}`);
          resolve({ ok: true });
        }, pty.latency(call));
      });
    }),
  };
});

function workspace(overrides: Partial<CodeWorkspace> = {}): CodeWorkspace {
  return {
    activeProject: { id: 'proj', name: 'proj', rootPath: '/tmp/proj', addedAt: '2026-12-15 10:00' },
    termCommand: '',
    setTermCommand: vi.fn(),
    termRunning: false,
    termEntries: [],
    setTermEntries: vi.fn(),
    handleTerminalSubmit: vi.fn(async () => {}),
    handleTerminalKeyDown: vi.fn(),
    ...overrides,
  } as unknown as CodeWorkspace;
}

async function renderRunningTerminal(ws = workspace()) {
  const view = render(<EnhancedCodeTerminalPanel ws={ws} />);
  const screenEl = await screen.findByTestId('code-terminal-output');
  return { view, screenEl };
}

/** Lets every queued `codePtyInput` (and its fake latency) finish. */
async function drain() {
  for (let i = 0; i < 50; ++i) {
    await act(async () => {
      await vi.advanceTimersByTimeAsync(100);
    });
    if (pty.inFlight === 0) return;
  }
}

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  pty.delivered = [];
  pty.latency = () => 0;
  pty.failing = new Set();
  pty.calls = 0;
  pty.inFlight = 0;
  pty.maxInFlight = 0;
  pty.spawned = 0;
  pty.spawnOutcome = 'ok';
  pty.initialSnapshot = null;
  pty.listeners.clear();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe('EnhancedCodeTerminalPanel keystroke order', () => {
  it('delivers a burst of keys in press order although earlier invokes answer slower', async () => {
    const { screenEl } = await renderRunningTerminal();
    // The first key takes longest, each next one less: un-queued invokes land reversed.
    pty.latency = (call) => Math.max(0, 40 - call * 4);

    for (const ch of 'git status') fireEvent.keyDown(screenEl, { key: ch });
    fireEvent.keyDown(screenEl, { key: 'Enter' });
    await drain();

    expect(pty.delivered.map((d) => d.replace(/^pty-1:/, '')).join('')).toBe('git status<Enter>');
    expect(pty.maxInFlight).toBe(1);
  });

  it('keeps Polish letters, punctuation, special keys and a paste in order', async () => {
    const readText = vi.fn(
      () => new Promise<string>((resolve) => setTimeout(() => resolve('wklejone ąę'), 50)),
    );
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { readText },
    });
    const { screenEl } = await renderRunningTerminal();
    pty.latency = (call) => (call % 2 === 0 ? 30 : 1);

    for (const ch of 'zażółć') fireEvent.keyDown(screenEl, { key: ch });
    // (The clipboard answers later than the keys after it are pressed: the paste keeps its place.)
    fireEvent.keyDown(screenEl, { key: 'v', ctrlKey: true, shiftKey: true });
    fireEvent.keyDown(screenEl, { key: 'ArrowLeft' });
    for (const ch of ', jaźń!') fireEvent.keyDown(screenEl, { key: ch });
    await drain();

    expect(pty.delivered.map((d) => d.replace(/^pty-1:/, '')).join('')).toBe(
      'zażółć[paste:wklejone ąę]<ArrowLeft>, jaźń!',
    );
  });

  it('goes on with later keys after one write fails', async () => {
    const { screenEl } = await renderRunningTerminal();
    pty.latency = (call) => (call === 0 ? 30 : 0);
    pty.failing.add(1);

    for (const ch of 'abcd') fireEvent.keyDown(screenEl, { key: ch });
    await drain();

    expect(pty.delivered).toEqual(['pty-1:a', 'pty-1:c', 'pty-1:d']);
  });

  it('sends a command-bar line after the keys typed before it', async () => {
    const ws = workspace();
    const { screenEl, view } = await renderRunningTerminal(ws);
    pty.latency = (call) => (call === 0 ? 40 : 0);

    fireEvent.keyDown(screenEl, { key: 'x' });
    (ws as { termCommand: string }).termCommand = 'ls -la';
    view.rerender(<EnhancedCodeTerminalPanel ws={ws} />);
    fireEvent.submit(screen.getByTestId('code-terminal-input').closest('form')!);
    await drain();

    expect(pty.delivered).toEqual(['pty-1:x', 'pty-1:ls -la\r']);
  });

  it('drops keys still queued for a session that was closed', async () => {
    const { screenEl } = await renderRunningTerminal();
    pty.latency = () => 30;

    for (const ch of 'abc') fireEvent.keyDown(screenEl, { key: ch });
    // Ctrl+Shift+W asks to close the running tab; confirming it closes the session.
    fireEvent.keyDown(screenEl, { key: 'W', ctrlKey: true, shiftKey: true });
    const confirm = await screen.findByRole('alert');
    const buttons = confirm.querySelectorAll('button');
    // (Cancel first, then "close anyway".)
    fireEvent.click(buttons[buttons.length - 1]!);
    await drain();

    // The key in flight when the tab closed may land; nothing queued behind it is sent.
    expect(pty.delivered).toEqual(['pty-1:a']);
    await waitFor(() => expect(pty.inFlight).toBe(0));
  });

  it('marks .cide-term__screen with data-keys-owner="terminal" and stops propagation for consumed PTY and terminal shortcuts', async () => {
    const parentKeyDown = vi.fn();
    render(
      <div role="presentation" onKeyDown={parentKeyDown}>
        <EnhancedCodeTerminalPanel ws={workspace()} />
      </div>,
    );
    const screenEl = await screen.findByTestId('code-terminal-output');

    fireEvent.keyDown(screenEl, { key: 'p', ctrlKey: true });
    fireEvent.keyDown(screenEl, { key: 't', altKey: true });
    for (const digit of ['1', '2', '3', '4']) {
      fireEvent.keyDown(screenEl, { key: digit, altKey: true });
    }
    for (const ch of 'ąćęłńóśźż') {
      fireEvent.keyDown(screenEl, { key: ch });
    }
    fireEvent.keyDown(screenEl, { key: 'F', ctrlKey: true, shiftKey: true });
    await drain();

    expect(parentKeyDown).not.toHaveBeenCalled();
    expect(screenEl).toHaveAttribute('data-keys-owner', 'terminal');
    expect(pty.delivered.map((d) => d.replace(/^pty-1:/, ''))).toEqual([
      '<p>',
      '<t>',
      '<1>',
      '<2>',
      '<3>',
      '<4>',
      ...'ąćęłńóśźż',
    ]);
  });
});

function makeSnapshot(overrides: Partial<PtyScreenSnapshotDto> = {}): PtyScreenSnapshotDto {
  return {
    sessionId: 'pty-1',
    projectId: 'proj',
    title: 'Terminal',
    cwd: '/tmp/proj',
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
    screenRows: [{ index: 0, text: '$ hello', spans: [{ text: '$ hello' }], links: [] }],
    ...overrides,
  };
}

describe('EnhancedCodeTerminalPanel cursor, focus, auto-scroll, and strip labels', () => {
  it('renders the PTY cursor at cursorRow/cursorCol when visible and hides it when cursorVisible is false', async () => {
    pty.initialSnapshot = makeSnapshot({
      cursorRow: 1,
      cursorCol: 4,
      cursorVisible: true,
      historyRows: [{ index: -1, text: 'old line', spans: [{ text: 'old line' }], links: [] }],
      screenRows: [
        { index: 0, text: '$ ls', spans: [{ text: '$ ls' }], links: [] },
        { index: 1, text: '$ zażółć', spans: [{ text: '$ zażółć' }], links: [] },
      ],
    });

    const { screenEl } = await renderRunningTerminal();
    const cursor = screenEl.querySelector('.cide-term__cursor');
    expect(cursor).not.toBeNull();
    // Character at column 4 of "$ zażółć" is 'ż'
    expect(cursor?.textContent).toBe('ż');

    // Emitting a snapshot with cursorVisible: false hides the cursor cleanly
    act(() => {
      for (const listener of pty.listeners) {
        listener(
          makeSnapshot({
            cursorRow: 1,
            cursorCol: 4,
            cursorVisible: false,
            screenRows: [
              { index: 0, text: '$ ls', spans: [{ text: '$ ls' }], links: [] },
              { index: 1, text: '$ zażółć', spans: [{ text: '$ zażółć' }], links: [] },
            ],
          }),
        );
      }
    });
    expect(screenEl.querySelector('.cide-term__cursor')).toBeNull();
  });

  it('auto-focuses the terminal screen on open and tab switch without stealing focus from Find', async () => {
    const { screenEl } = await renderRunningTerminal();
    await waitFor(() => {
      expect(document.activeElement).toBe(screenEl);
    });

    // Open a second terminal tab -> new active tab's screen gets focus
    fireEvent.click(screen.getByTestId('code-terminal-new-btn'));
    await waitFor(() => {
      expect(screen.getAllByRole('tab')).toHaveLength(2);
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(screen.getByTestId('code-terminal-output'));
    });

    // Open Find bar and focus its search input -> focus stays on the Find input
    fireEvent.click(screen.getByTestId('code-terminal-find-btn'));
    const findInput = await screen.findByTestId('code-terminal-search-input');
    findInput.focus();
    expect(document.activeElement).toBe(findInput);

    // Switching tabs while Find input is focused must NOT steal focus from Find
    fireEvent.click(screen.getAllByRole('tab')[0]!);
    expect(document.activeElement).toBe(findInput);

    // Closing Find and switching tabs focuses the terminal screen again
    fireEvent.click(screen.getByTestId('code-terminal-find-btn'));
    fireEvent.click(screen.getAllByRole('tab')[1]!);
    await waitFor(() => {
      expect(document.activeElement).toBe(screen.getByTestId('code-terminal-output'));
    });
  });

  it('auto-scrolls output to bottom when pinned and stops auto-scrolling when the user scrolls up', async () => {
    pty.initialSnapshot = makeSnapshot({
      screenRows: [{ index: 0, text: 'line 1', spans: [{ text: 'line 1' }], links: [] }],
    });
    const { screenEl } = await renderRunningTerminal();

    let scrollHeightVal = 800;
    let scrollTopVal = 400;
    Object.defineProperty(screenEl, 'scrollHeight', {
      configurable: true,
      get: () => scrollHeightVal,
    });
    Object.defineProperty(screenEl, 'clientHeight', {
      configurable: true,
      value: 400,
    });
    Object.defineProperty(screenEl, 'scrollTop', {
      configurable: true,
      get: () => scrollTopVal,
      set: (v: number) => {
        scrollTopVal = v;
      },
    });

    // New output arrives while pinned at bottom -> auto-scrolls to new scrollHeight
    scrollHeightVal = 1200;
    act(() => {
      for (const listener of pty.listeners) {
        listener(
          makeSnapshot({
            screenRows: [
              { index: 0, text: 'line 1', spans: [{ text: 'line 1' }], links: [] },
              { index: 1, text: 'line 2', spans: [{ text: 'line 2' }], links: [] },
            ],
          }),
        );
      }
    });
    expect(scrollTopVal).toBe(1200);

    // User scrolls up away from bottom -> unpinned, new output must not jump scrollTop
    scrollTopVal = 100;
    fireEvent.scroll(screenEl);
    scrollHeightVal = 1600;
    act(() => {
      for (const listener of pty.listeners) {
        listener(
          makeSnapshot({
            screenRows: [
              { index: 0, text: 'line 1', spans: [{ text: 'line 1' }], links: [] },
              { index: 1, text: 'line 2', spans: [{ text: 'line 2' }], links: [] },
              { index: 2, text: 'line 3', spans: [{ text: 'line 3' }], links: [] },
            ],
          }),
        );
      }
    });
    expect(scrollTopVal).toBe(100);
  });

  it('shows icon + label on wide panels (>= 720px) and toggles active aria-pressed state', async () => {
    Object.defineProperty(window, 'innerWidth', { configurable: true, value: 800 });
    await renderRunningTerminal();

    expect(screen.getByTestId('code-terminal-new-btn').querySelector('.cide-term__tool-label')).not.toBeNull();
    expect(
      screen.getByTestId('code-terminal-split-right-btn').querySelector('.cide-term__tool-label'),
    ).not.toBeNull();
    expect(
      screen.getByTestId('code-terminal-split-down-btn').querySelector('.cide-term__tool-label'),
    ).not.toBeNull();
    expect(screen.getByTestId('code-terminal-find-btn').querySelector('.cide-term__tool-label')).not.toBeNull();
    expect(
      screen.getByTestId('code-terminal-maximize-btn').querySelector('.cide-term__tool-label'),
    ).not.toBeNull();

    const maxBtn = screen.getByTestId('code-terminal-maximize-btn');
    expect(maxBtn).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(maxBtn);
    expect(maxBtn).toHaveAttribute('aria-pressed', 'true');
  });

  it('shows the real Tauri string rejection error without the misleading desktop-app banner', async () => {
    pty.spawnOutcome = {
      reject: 'ENOENT: project folder does not exist (C:/Users/Janusz/Desktop/nixos)',
    };
    render(<EnhancedCodeTerminalPanel ws={workspace()} />);

    const alert = await screen.findByTestId('code-terminal-error');
    expect(alert.textContent).toContain(
      'ENOENT: project folder does not exist (C:/Users/Janusz/Desktop/nixos)',
    );
    expect(screen.queryByTestId('code-terminal-pty-banner')).toBeNull();
  });

  it('shows only the info banner when interactive PTY is unavailable in the browser', async () => {
    pty.spawnOutcome = 'unavailable';
    render(<EnhancedCodeTerminalPanel ws={workspace()} />);

    const banner = await screen.findByTestId('code-terminal-pty-banner');
    expect(banner.textContent).not.toContain('PTY unavailable');
    expect(screen.queryByTestId('code-terminal-error')).toBeNull();
  });
});
