import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  acpRemoteTerminalClose,
  acpRemoteTerminalInput,
  acpRemoteTerminalOpen,
  acpRemoteTerminalResize,
  acpRemoteTerminalSnapshot,
  subscribeRemoteTerminalOutput,
  type RemoteHostStateDto,
  type RemoteThreadSummaryDto,
} from '@/rpc';
import { RemoteThreadCanvas } from './RemoteThreadCanvas';

type EventCallback = (event: { event: string; payload: unknown }) => void;

function createHost(overrides: Partial<RemoteHostStateDto> = {}): RemoteHostStateDto {
  return {
    deviceId: 'dev_nixos',
    name: 'nixos-workstation',
    host: 'nixos.tail.ts.net',
    url: 'http://nixos.tail.ts.net:8790',
    online: true,
    appAvailable: true,
    features: ['chats', 'code', 'devices', 'terminal'],
    revision: 4,
    chats: [],
    agents: [{ id: 'acp:claude', name: 'Claude Code', running: 0 }],
    projects: [{ id: 'brulion', name: 'brulion', path: '/home/jan/brulion' }],
    ...overrides,
  };
}

function createSummary(overrides: Partial<RemoteThreadSummaryDto> = {}): RemoteThreadSummaryDto {
  return {
    path: 'AI/acp--term_1.md',
    name: 'Remote PTY thread',
    partner: 'acp:claude',
    partnerName: 'Claude Code',
    state: 'idle',
    status: 'Ready',
    question: '',
    failure: '',
    project: 'brulion',
    worktree: '/home/jan/brulion',
    branch: 't3/remote-pty-terminal',
    messages: 1,
    waiting: 0,
    held: false,
    ended: '',
    changed: 0,
    ...overrides,
  };
}

function installTauriMock(
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
) {
  let nextCbId = 1;
  let nextEventId = 100;
  const callbacks = new Map<number, EventCallback>();
  const listenersByEvent = new Map<string, number[]>();

  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') {
      const eventName = String(args.event ?? '');
      const cbId = Number(args.handler ?? 0);
      const list = listenersByEvent.get(eventName) ?? [];
      list.push(cbId);
      listenersByEvent.set(eventName, list);
      return nextEventId++;
    }
    if (cmd === 'plugin:event|unlisten') {
      return null;
    }
    return handler(cmd, args);
  });

  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn((cb?: EventCallback) => {
      const id = nextCbId++;
      if (cb) callbacks.set(id, cb);
      return id;
    }),
    unregisterCallback: vi.fn((id: number) => {
      callbacks.delete(id);
    }),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn(),
  };

  const emit = (eventName: string, payload: unknown) => {
    const ids = listenersByEvent.get(eventName) ?? [];
    for (const id of ids) {
      callbacks.get(id)?.({ event: eventName, payload });
    }
  };

  return { invoke, emit };
}

beforeEach(() => {
  window.localStorage.clear();
});

afterEach(() => {
  cleanup();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('RemoteThreadCanvas live remote PTY terminal', () => {
  it('opens a remote PTY terminal, streams Polish ANSI output, keeps keystroke order, resizes, stops, reconnects, and closes on leave', async () => {
    const calls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
    const deliveredInputs: string[] = [];
    let openSeq = 0;
    let inputCall = 0;

    const { emit } = installTauriMock((cmd, args) => {
      calls.push({ cmd, args });
      switch (cmd) {
        case 'acp_remote_thread_read':
          if (args.waitSecs && Number(args.waitSecs) > 0) {
            return new Promise(() => {});
          }
          return {
            deviceId: 'dev_nixos',
            path: String(args.path),
            revision: 4,
            chat: createSummary({ path: String(args.path) }),
            messages: [{ id: 'm1', role: 'user', text: 'Run checks', timestamp: '12:00' }],
            pageLoaded: true,
          };
        case 'acp_remote_terminal_open': {
          openSeq += 1;
          return {
            sessionId: `rpty-${openSeq}`,
            remoteTerminalId: `t_${openSeq}`,
            deviceId: String(args.deviceId),
            project: String(args.project),
            worktree: args.worktree ? String(args.worktree) : undefined,
            title: 'nixos-workstation · brulion',
            cwd: '/home/jan/brulion',
            cols: Number(args.cols ?? 100),
            rows: Number(args.rows ?? 28),
            state: 'running',
            running: true,
            exitCode: null,
            reconnectAttempt: 0,
            altScreen: false,
            cursorRow: 0,
            cursorCol: 2,
            cursorVisible: true,
            cursorShape: 'block',
            historySize: 0,
            historyRows: [],
            screenRows: [
              {
                index: 0,
                text: '$ ',
                spans: [{ text: '$ ', fg: 'ansi-2' }],
                links: [],
              },
            ],
          };
        }
        case 'acp_remote_terminal_input': {
          const idx = inputCall++;
          // Earlier invoke takes longer than later invoke to verify FIFO input queue ordering!
          const delay = Math.max(0, 35 - idx * 8);
          return new Promise((resolve) => {
            setTimeout(() => {
              const label = args.keyName
                ? `<${String(args.keyName)}>`
                : String(args.data ?? '');
              deliveredInputs.push(`${String(args.sessionId)}:${label}`);
              resolve({ ok: true });
            }, delay);
          });
        }
        case 'acp_remote_terminal_resize':
          return {
            sessionId: String(args.sessionId),
            remoteTerminalId: 't_1',
            deviceId: 'dev_nixos',
            project: 'brulion',
            title: 'nixos-workstation · brulion',
            cwd: '/home/jan/brulion',
            cols: Number(args.cols),
            rows: Number(args.rows),
            state: 'running',
            running: true,
            exitCode: null,
            reconnectAttempt: 0,
            altScreen: false,
            cursorRow: 0,
            cursorCol: 2,
            cursorVisible: true,
            cursorShape: 'block',
            historySize: 0,
            historyRows: [],
            screenRows: [{ index: 0, text: '$ ', spans: [{ text: '$ ' }], links: [] }],
          };
        case 'acp_remote_terminal_close':
          return { ok: true };
        default:
          return {};
      }
    });

    const onBack = vi.fn();
    const view = render(
      <RemoteThreadCanvas
        host={createHost()}
        path="AI/acp--term_1.md"
        initialSummary={createSummary()}
        onBack={onBack}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    // Open remote terminal dock from banner button
    const toggleBtn = await screen.findByTestId('remote-toggle-terminal-btn');
    fireEvent.click(toggleBtn);

    const dock = await screen.findByTestId('remote-terminal-dock');
    await waitFor(() => {
      expect(
        calls.some(
          (c) =>
            c.cmd === 'acp_remote_terminal_open' &&
            c.args.deviceId === 'dev_nixos' &&
            c.args.project === 'brulion' &&
            c.args.worktree === '/home/jan/brulion',
        ),
      ).toBe(true);
    });

    // Stream ANSI-colored Polish output via Tauri event
    act(() => {
      emit('brulion://remote-terminal-output', {
        sessionId: 'rpty-1',
        remoteTerminalId: 't_1',
        deviceId: 'dev_nixos',
        project: 'brulion',
        title: 'nixos-workstation · brulion',
        cwd: '/home/jan/brulion',
        cols: 100,
        rows: 28,
        state: 'running',
        running: true,
        exitCode: null,
        reconnectAttempt: 0,
        altScreen: false,
        cursorRow: 0,
        cursorCol: 11,
        cursorVisible: true,
        cursorShape: 'block',
        historySize: 0,
        historyRows: [],
        screenRows: [
          {
            index: 0,
            text: 'zażółć ok!',
            spans: [{ text: 'zażółć ok!', fg: 'ansi-2', bold: true }],
            links: [],
          },
        ],
      });
    });
    const outputEl = within(dock).getByTestId('remote-terminal-output');
    expect(outputEl).toHaveTextContent('zażółć ok!');

    // Rapid burst of Polish + ASCII keys arrives in strict press order despite reversed latency
    for (const ch of 'żółć') {
      fireEvent.keyDown(outputEl, { key: ch });
    }
    fireEvent.keyDown(outputEl, { key: 'Enter' });
    await waitFor(() => {
      expect(deliveredInputs).toEqual([
        'rpty-1:ż',
        'rpty-1:ó',
        'rpty-1:ł',
        'rpty-1:ć',
        'rpty-1:<Enter>',
      ]);
    });

    // Mobile/desktop command bar sends line + CR in order
    const cmdInput = within(dock).getByTestId('remote-terminal-input');
    fireEvent.change(cmdInput, { target: { value: 'cargo test' } });
    fireEvent.submit(cmdInput.closest('form')!);
    await waitFor(() => {
      expect(deliveredInputs).toContain('rpty-1:cargo test\r');
    });

    // Quick-key Ctrl+C pill sends Ctrl+C key event
    fireEvent.click(within(dock).getByTestId('remote-terminal-key-ctrlc'));
    await waitFor(() => {
      expect(
        calls.some(
          (c) =>
            c.cmd === 'acp_remote_terminal_input' &&
            c.args.keyName === 'c' &&
            (c.args.modifiers as { ctrl?: boolean } | undefined)?.ctrl === true,
        ),
      ).toBe(true);
    });

    // Reconnecting banner appears when host temporarily drops
    act(() => {
      emit('brulion://remote-terminal-output', {
        sessionId: 'rpty-1',
        remoteTerminalId: 't_1',
        deviceId: 'dev_nixos',
        project: 'brulion',
        title: 'nixos-workstation · brulion',
        cwd: '/home/jan/brulion',
        cols: 100,
        rows: 28,
        state: 'reconnecting',
        running: true,
        exitCode: null,
        reconnectAttempt: 2,
        error: 'connection reset',
        altScreen: false,
        cursorRow: 0,
        cursorCol: 11,
        cursorVisible: true,
        cursorShape: 'block',
        historySize: 0,
        historyRows: [],
        screenRows: [
          { index: 0, text: 'zażółć ok!', spans: [{ text: 'zażółć ok!' }], links: [] },
        ],
      });
    });
    expect(within(dock).getByTestId('remote-terminal-status')).toHaveTextContent('2');

    // Stop button closes host terminal and offers Reconnect
    fireEvent.click(within(dock).getByTestId('remote-terminal-stop-btn'));
    await waitFor(() => {
      expect(
        calls.some(
          (c) => c.cmd === 'acp_remote_terminal_close' && c.args.sessionId === 'rpty-1',
        ),
      ).toBe(true);
    });
    const reconnectBtn = await within(dock).findByTestId('remote-terminal-reconnect-btn');
    fireEvent.click(reconnectBtn);
    await waitFor(() => {
      expect(openSeq).toBe(2);
    });

    // Switching thread or leaving unmounts/closes the active host terminal (`rpty-2`)!
    view.unmount();
    await waitFor(() => {
      expect(
        calls.some(
          (c) => c.cmd === 'acp_remote_terminal_close' && c.args.sessionId === 'rpty-2',
        ),
      ).toBe(true);
    });
  });

  it('closes the host terminal when viewer unmounts while open is still in flight and surfaces unsupported host errors', async () => {
    let resolveOpen: ((val: unknown) => void) | null = null;
    const closedIds: string[] = [];

    installTauriMock((cmd, args) => {
      switch (cmd) {
        case 'acp_remote_thread_read':
          if (args.waitSecs && Number(args.waitSecs) > 0) return new Promise(() => {});
          return {
            deviceId: 'dev_nixos',
            path: String(args.path),
            revision: 1,
            chat: createSummary(),
            messages: [],
            pageLoaded: true,
          };
        case 'acp_remote_terminal_open':
          return new Promise((resolve) => {
            resolveOpen = resolve;
          });
        case 'acp_remote_terminal_close':
          closedIds.push(String(args.sessionId));
          return { ok: true };
        default:
          return {};
      }
    });

    const view = render(
      <RemoteThreadCanvas
        host={createHost()}
        path="AI/acp--term_1.md"
        initialSummary={createSummary()}
        compact
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    fireEvent.click(await screen.findByTestId('remote-toggle-terminal-btn'));
    await waitFor(() => expect(resolveOpen).not.toBeNull());

    // User leaves before the open HTTP round-trip completes
    view.unmount();
    act(() => {
      resolveOpen?.({
        sessionId: 'rpty-late',
        remoteTerminalId: 't_late',
        deviceId: 'dev_nixos',
        project: 'brulion',
        title: 'nixos-workstation · brulion',
        cwd: '/home/jan/brulion',
        cols: 80,
        rows: 24,
        state: 'running',
        running: true,
        exitCode: null,
        reconnectAttempt: 0,
        altScreen: false,
        cursorRow: 0,
        cursorCol: 0,
        cursorVisible: true,
        cursorShape: 'block',
        historySize: 0,
        historyRows: [],
        screenRows: [],
      });
    });

    await waitFor(() => {
      expect(closedIds).toContain('rpty-late');
    });

    // Unsupported host error (`no_terminals`) renders clear localized guidance with Reconnect
    installTauriMock((cmd, args) => {
      if (cmd === 'acp_remote_thread_read') {
        if (args.waitSecs && Number(args.waitSecs) > 0) return new Promise(() => {});
        return {
          deviceId: 'dev_old',
          path: String(args.path),
          revision: 1,
          chat: createSummary(),
          messages: [],
          pageLoaded: true,
        };
      }
      if (cmd === 'acp_remote_terminal_open') {
        return Promise.reject(new Error('no_terminals: This computer runs no terminals'));
      }
      return {};
    });

    render(
      <RemoteThreadCanvas
        host={createHost({ deviceId: 'dev_old', name: 'old-host', features: ['chats', 'code'] })}
        path="AI/acp--term_1.md"
        initialSummary={createSummary()}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    fireEvent.click(await screen.findByTestId('remote-toggle-terminal-btn'));
    const exitRow = await screen.findByTestId('remote-terminal-exit-row');
    expect(exitRow).toHaveTextContent('old-host');
    expect(within(exitRow).getByTestId('remote-terminal-reconnect-btn')).toBeInTheDocument();
  });

  it('invokes all acp_remote_terminal_* RPC wrappers, subscribes cleanly, resizes via ResizeObserver, and closes on thread switch', async () => {
    const calls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
    const { emit } = installTauriMock((cmd, args) => {
      calls.push({ cmd, args });
      switch (cmd) {
        case 'acp_remote_thread_read':
          if (args.waitSecs && Number(args.waitSecs) > 0) return new Promise(() => {});
          return {
            deviceId: 'dev_nixos',
            path: String(args.path),
            revision: 1,
            chat: createSummary({ path: String(args.path) }),
            messages: [],
            pageLoaded: true,
          };
        case 'acp_remote_terminal_open':
          return {
            sessionId: 'rpty-rpc',
            remoteTerminalId: 't_rpc',
            deviceId: String(args.deviceId),
            project: String(args.project),
            title: 'nixos · brulion',
            cwd: '/repo',
            cols: Number(args.cols ?? 80),
            rows: Number(args.rows ?? 24),
            state: 'running',
            running: true,
            exitCode: null,
            reconnectAttempt: 0,
            altScreen: false,
            cursorRow: 0,
            cursorCol: 0,
            cursorVisible: true,
            cursorShape: 'block',
            historySize: 0,
            historyRows: [],
            screenRows: [],
          };
        case 'acp_remote_terminal_resize':
        case 'acp_remote_terminal_snapshot':
          return {
            sessionId: String(args.sessionId),
            remoteTerminalId: 't_rpc',
            deviceId: 'dev_nixos',
            project: 'brulion',
            title: 'nixos · brulion',
            cwd: '/repo',
            cols: Number(args.cols ?? 120),
            rows: Number(args.rows ?? 36),
            state: 'running',
            running: true,
            exitCode: null,
            reconnectAttempt: 0,
            altScreen: false,
            cursorRow: 0,
            cursorCol: 0,
            cursorVisible: true,
            cursorShape: 'block',
            historySize: 0,
            historyRows: [],
            screenRows: [],
          };
        case 'acp_remote_terminal_input':
        case 'acp_remote_terminal_close':
          return { ok: true };
        default:
          return {};
      }
    });

    // Direct RPC wrapper checks
    const received: string[] = [];
    const unsub = subscribeRemoteTerminalOutput((s) => received.push(s.sessionId));
    await acpRemoteTerminalOpen({ deviceId: 'dev_nixos', project: 'brulion', cols: 88, rows: 22 });
    await acpRemoteTerminalInput({ sessionId: 'rpty-rpc', data: 'zażółć\r' });
    await acpRemoteTerminalResize('rpty-rpc', 120, 36);
    await acpRemoteTerminalSnapshot('rpty-rpc');
    emit('brulion://remote-terminal-output', { sessionId: 'rpty-rpc' });
    expect(received).toEqual(['rpty-rpc']);
    unsub();
    await acpRemoteTerminalClose('rpty-rpc');

    expect(calls.map((c) => c.cmd)).toEqual(
      expect.arrayContaining([
        'acp_remote_terminal_open',
        'acp_remote_terminal_input',
        'acp_remote_terminal_resize',
        'acp_remote_terminal_snapshot',
        'acp_remote_terminal_close',
      ]),
    );

    // ResizeObserver + thread switch closes active terminal cleanly
    calls.length = 0;
    let observerCb: (() => void) | null = null;
    class MockResizeObserver {
      constructor(cb: ResizeObserverCallback) {
        observerCb = () => cb([], this as unknown as ResizeObserver);
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    }
    vi.stubGlobal('ResizeObserver', MockResizeObserver);

    const view = render(
      <RemoteThreadCanvas
        host={createHost()}
        path="AI/acp--term_1.md"
        initialSummary={createSummary({ path: 'AI/acp--term_1.md' })}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    fireEvent.click(await screen.findByTestId('remote-toggle-terminal-btn'));
    const screenEl = await screen.findByTestId('remote-terminal-output');
    vi.spyOn(screenEl, 'getBoundingClientRect').mockReturnValue({
      width: 960,
      height: 480,
      top: 0,
      left: 0,
      right: 960,
      bottom: 480,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    });
    act(() => {
      observerCb?.();
    });
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'acp_remote_terminal_resize')).toBe(true);
    });

    // Switching to another thread closes the open remote terminal on the host
    view.rerender(
      <RemoteThreadCanvas
        host={createHost()}
        path="AI/acp--term_2.md"
        initialSummary={createSummary({ path: 'AI/acp--term_2.md', name: 'Other thread' })}
        onBack={vi.fn()}
        onRefreshOverview={vi.fn()}
        onNotify={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(
        calls.some((c) => c.cmd === 'acp_remote_terminal_close' && c.args.sessionId === 'rpty-rpc'),
      ).toBe(true);
    });
    vi.unstubAllGlobals();
  });
});
