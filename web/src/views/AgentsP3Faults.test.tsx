import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import {
  ACP_EVENT,
  BrulionClient,
  type AcpApprovalRequestDto,
  type AcpEventDto,
  type RemoteHostStateDto,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { createMockTransport } from '@/rpc';
import { clearAllSessionDrafts } from '@/shell/sessionDrafts';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { useAppStore } from '@/store/appStore';
import {
  makeThread,
  startDesktopAgents,
  stopDesktopAgents,
  type DesktopAgents,
} from '@/test/desktopAgents';
import { AgentsView } from './AgentsView';

const REMOTE_HOST: RemoteHostStateDto = {
  deviceId: 'dev_nixos',
  name: 'nixos',
  host: 'nixos.tail.ts.net',
  url: 'http://nixos.tail.ts.net:8790',
  online: true,
  appAvailable: true,
  features: ['chats', 'code', 'devices', 'terminal'],
  revision: 5,
  chats: [],
  agents: [{ id: 'acp:claude', name: 'Claude Code', running: 0 }],
  projects: [{ id: 'brulion', name: 'brulion', path: '/home/jan/brulion' }],
};

const APPROVAL_PL: AcpApprovalRequestDto = {
  requestId: 'perm_ext_1',
  title: 'Zatwierdź skrypt: zażółć gęślą jaźń',
  kind: 'command',
  details: 'echo ąćęłńóśźż',
  plan: '',
  diffs: [],
  options: [
    { id: 'allow_once', name: 'Allow once', kind: 'allow_once' },
    { id: 'reject_once', name: 'Reject', kind: 'reject_once' },
  ],
};

function installTauriHarness(handler: (cmd: string, args: Record<string, unknown>) => unknown) {
  let cbId = 1;
  const listeners = new Map<string, Array<(payload: unknown) => void>>();
  const callbacks = new Map<number, (event: { event: string; payload: unknown }) => void>();
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') {
      const eventName = String(args.event ?? '');
      const handlerId = Number(args.handler ?? 0);
      const cb = callbacks.get(handlerId);
      if (cb) {
        const list = listeners.get(eventName) ?? [];
        list.push((payload) => cb({ event: eventName, payload }));
        listeners.set(eventName, list);
      }
      return cbId++;
    }
    if (cmd === 'plugin:event|unlisten') return null;
    return handler(cmd, args);
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn((fn: unknown) => {
      const id = cbId++;
      callbacks.set(id, fn as (event: { event: string; payload: unknown }) => void);
      return id;
    }),
    unregisterCallback: vi.fn((id: number) => {
      callbacks.delete(id);
    }),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
  return {
    invoke,
    emit(eventName: string, payload: unknown) {
      for (const fn of listeners.get(eventName) ?? []) {
        fn(payload);
      }
    },
  };
}

function makeTauriTransport(): RpcTransport {
  const base = createMockTransport({ language: 'en', platform: 'linux' });
  return {
    kind: 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const res = await base.call(method, params);
      if (method === 'agents.list') {
        return { ...(res as RpcResult<'agents.list'>), devices: [] } as RpcResult<M>;
      }
      return res;
    },
    subscribe: base.subscribe.bind(base),
  };
}

let desktop: DesktopAgents | null = null;

beforeEach(async () => {
  window.localStorage.clear();
  delete document.documentElement.dataset.mobileShell;
  resetOverlayStackForTests();
  await loadLanguage('en');
});

afterEach(async () => {
  cleanup();
  await stopDesktopAgents(desktop);
  desktop = null;
  clearAllSessionDrafts();
  resetOverlayStackForTests();
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  delete document.documentElement.dataset.mobileShell;
  vi.restoreAllMocks();
});

describe('P3 Agents fault 1 (#1058): externally answered ACP approval clears immediately', () => {
  it('removes the approval card on toolApprovalResolved before the turn ends', async () => {
    const thread = makeThread('thread-perm-ext', 'Wątek żółw');
    const harness = installTauriHarness((cmd) => {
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
            ],
          };
        case 'acp_agents_manage':
          return { agents: [], customAgents: [] };
        case 'acp_remote_overview':
          return { devices: [] };
        case 'secret_drop_list_or_discard':
          return { drops: [], discardedCount: 0 };
        case 'agent_limits_status':
          return { accounts: [] };
        case 'code_projects_list':
          return [];
        case 'acp_thread_session':
          return {
            linked: true,
            sessionId: 'acp_ext_1',
            path: 'AI/thread--thread-perm-ext.md',
            threadId: thread.id,
            agentId: 'claude',
            agentName: 'Claude Code',
            status: 'waiting_approval',
            pendingApprovals: [APPROVAL_PL],
          };
        default:
          return {};
      }
    });

    await useAppStore.getState().bootstrap(new BrulionClient(makeTauriTransport()));
    useAppStore.setState({
      language: 'en',
      agentThreads: [thread],
      activeThreadId: thread.id,
    });

    render(<AgentsView />);

    const card = await screen.findByTestId('acp-approval-card');
    expect(card).toHaveTextContent(APPROVAL_PL.title);

    // Phone or CLI answers the approval while the turn is still running (no `done` event yet).
    const resolvedEvent: AcpEventDto = {
      sessionId: 'acp_ext_1',
      kind: 'toolApprovalResolved',
      status: 'working',
      message: `Approved: ${APPROVAL_PL.title}`,
      approval: APPROVAL_PL,
      timestampMs: Date.now(),
    };
    act(() => {
      harness.emit(ACP_EVENT, resolvedEvent);
    });

    await waitFor(() => {
      expect(screen.queryByTestId('acp-approval-card')).toBeNull();
    });
    // Turn is still active until `done` arrives.
    expect(screen.getByTestId('chat-stop')).toBeInTheDocument();
  });

  it('replays toolApprovalResolved over an in-flight acp_thread_session snapshot', async () => {
    const thread = makeThread('thread-perm-race', 'Wyścig ąćęłńóśźż');
    let resolveSessionRead!: (value: unknown) => void;
    const sessionReadPromise = new Promise((resolve) => {
      resolveSessionRead = resolve;
    });

    const harness = installTauriHarness((cmd) => {
      switch (cmd) {
        case 'acp_discover_agents':
          return { agents: [] };
        case 'acp_agents_manage':
          return { agents: [], customAgents: [] };
        case 'acp_remote_overview':
          return { devices: [] };
        case 'secret_drop_list_or_discard':
          return { drops: [], discardedCount: 0 };
        case 'agent_limits_status':
          return { accounts: [] };
        case 'code_projects_list':
          return [];
        case 'acp_thread_session':
          return sessionReadPromise;
        default:
          return {};
      }
    });

    await useAppStore.getState().bootstrap(new BrulionClient(makeTauriTransport()));
    useAppStore.setState({
      language: 'en',
      agentThreads: [thread],
      activeThreadId: thread.id,
    });

    render(<AgentsView />);

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_thread_session',
        expect.objectContaining({ threadId: thread.id }),
        undefined,
      );
    });

    // External answer arrives while acp_thread_session is still in flight.
    act(() => {
      harness.emit(ACP_EVENT, {
        sessionId: 'acp_race_1',
        kind: 'toolApprovalResolved',
        status: 'working',
        approval: APPROVAL_PL,
        timestampMs: Date.now(),
      } satisfies AcpEventDto);
    });

    // Stale snapshot (taken just before the external answer) resolves afterwards.
    await act(async () => {
      resolveSessionRead({
        linked: true,
        sessionId: 'acp_race_1',
        path: 'AI/thread--thread-perm-race.md',
        threadId: thread.id,
        agentId: 'claude',
        agentName: 'Claude Code',
        status: 'waiting_approval',
        pendingApprovals: [APPROVAL_PL],
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId('chat-stop')).toBeInTheDocument();
    });
    expect(screen.queryByTestId('acp-approval-card')).toBeNull();
  });
});

describe('P3 Agents fault 2 (#1057): remote start-to-thread transition keeps keyboard focus and caret', () => {
  it('preserves keyboard focus, typed follow-up text, and caret across RemoteNewThreadComposer -> RemoteThreadCanvas', async () => {
    let resolveStart!: (value: unknown) => void;
    const startPromise = new Promise((resolve) => {
      resolveStart = resolve;
    });

    installTauriHarness((cmd, args) => {
      switch (cmd) {
        case 'acp_discover_agents':
          return { agents: [] };
        case 'acp_agents_manage':
          return { agents: [], customAgents: [] };
        case 'acp_remote_overview':
          return { devices: [REMOTE_HOST] };
        case 'acp_remote_thread_start':
          return startPromise;
        case 'acp_remote_thread_read':
          if (Number(args.waitSecs ?? 0) > 0) return new Promise(() => {});
          return {
            deviceId: REMOTE_HOST.deviceId,
            path: args.path,
            revision: 6,
            chat: {
              path: args.path,
              name: 'Nowy wątek — żółć',
              state: 'running',
              project: 'brulion',
              messages: 1,
            },
            detail: {
              state: 'running',
              waiting: [],
              held: false,
              options: [],
              plan: [],
              tools: [],
              messages: 1,
            },
            messages: [
              {
                role: 'user',
                text: 'Pierwsza wiadomość — zażółć gęślą jaźń',
              },
            ],
            pageLoaded: true,
          };
        case 'secret_drop_list_or_discard':
          return { drops: [], discardedCount: 0 };
        case 'agent_limits_status':
          return { accounts: [] };
        case 'code_projects_list':
          return [];
        default:
          return {};
      }
    });

    await useAppStore.getState().bootstrap(new BrulionClient(makeTauriTransport()));
    useAppStore.setState({ language: 'en' });

    render(<AgentsView />);

    const newRemoteBtn = await screen.findByTestId('agents-remote-project-dev_nixos-brulion');
    fireEvent.click(newRemoteBtn);

    const startInput = (await screen.findByTestId(
      'remote-new-prompt-input',
    )) as HTMLTextAreaElement;
    startInput.focus();
    const firstMsg = 'Pierwsza wiadomość — zażółć gęślą jaźń';
    fireEvent.change(startInput, { target: { value: firstMsg } });
    fireEvent.keyDown(startInput, { key: 'Enter' });

    // User keeps typing a follow-up while the remote host starts the thread, and places caret mid-text.
    const followUp = 'Dalszy ciąg ćma';
    const combined = `${firstMsg} ${followUp}`;
    fireEvent.change(startInput, { target: { value: combined } });
    const caretInFollowUp = 'Dalszy '.length;
    startInput.setSelectionRange(
      firstMsg.length + 1 + caretInFollowUp,
      firstMsg.length + 1 + caretInFollowUp,
    );
    expect(document.activeElement).toBe(startInput);

    await act(async () => {
      resolveStart({
        ok: true,
        path: 'AI/thread--remote-1.md',
        branch: 'main',
      });
    });

    const threadInput = (await screen.findByTestId(
      'remote-composer-input',
    )) as HTMLTextAreaElement;
    expect(document.activeElement).toBe(threadInput);
    expect(threadInput).toHaveValue(followUp);
    expect(threadInput.selectionStart).toBe(caretInFollowUp);
    expect(threadInput.selectionEnd).toBe(caretInFollowUp);
  });

  it('respects fieldFocusWanted on touch/mobile when user tapped the submit button and never steals focus from a blocking overlay', async () => {
    document.documentElement.dataset.mobileShell = 'true';
    let resolveStart!: (value: unknown) => void;
    const startPromise = new Promise((resolve) => {
      resolveStart = resolve;
    });

    installTauriHarness((cmd, args) => {
      switch (cmd) {
        case 'acp_discover_agents':
          return { agents: [] };
        case 'acp_agents_manage':
          return { agents: [], customAgents: [] };
        case 'acp_remote_overview':
          return { devices: [REMOTE_HOST] };
        case 'acp_remote_thread_start':
          return startPromise;
        case 'acp_remote_thread_read':
          if (Number(args.waitSecs ?? 0) > 0) return new Promise(() => {});
          return {
            deviceId: REMOTE_HOST.deviceId,
            path: args.path,
            revision: 6,
            chat: { path: args.path, name: 'Wątek', state: 'running', messages: 1 },
            detail: {
              state: 'running',
              waiting: [],
              held: false,
              options: [],
              plan: [],
              tools: [],
              messages: 1,
            },
            messages: [],
            pageLoaded: true,
          };
        case 'secret_drop_list_or_discard':
          return { drops: [], discardedCount: 0 };
        case 'agent_limits_status':
          return { accounts: [] };
        case 'code_projects_list':
          return [];
        default:
          return {};
      }
    });

    await useAppStore.getState().bootstrap(new BrulionClient(makeTauriTransport()));
    useAppStore.setState({ language: 'en' });

    render(<AgentsView />);
    fireEvent.click(await screen.findByTestId('agents-remote-project-dev_nixos-brulion'));

    const startInput = (await screen.findByTestId(
      'remote-new-prompt-input',
    )) as HTMLTextAreaElement;
    fireEvent.change(startInput, { target: { value: 'Wiadomość z telefonu — łąka' } });
    const startBtn = screen.getByTestId('remote-new-start-btn');
    startBtn.focus();
    fireEvent.click(startBtn);

    // Also mount a blocking modal dialog to confirm focus is never stolen.
    const modalEl = document.createElement('div');
    modalEl.setAttribute('aria-modal', 'true');
    document.body.appendChild(modalEl);
    try {
      await act(async () => {
        resolveStart({ ok: true, path: 'AI/thread--remote-touch.md' });
      });
      const threadInput = await screen.findByTestId('remote-composer-input');
      expect(document.activeElement).not.toBe(threadInput);
    } finally {
      modalEl.remove();
    }
  });
});

describe('P3 Agents fault 5: slow agent startup shows pending indicator and restores text on failure', () => {
  it('shows a starting indicator with the outgoing prompt while starting, and restores text if start fails', async () => {
    desktop = await startDesktopAgents([]);
    render(<AgentsView />);
    await act(() => new Promise((r) => setTimeout(r, 0)));

    const promptText = 'Sprawdź notatki: zażółć gęślą jaźń';
    const composer = screen.getByTestId<HTMLTextAreaElement>('chat-composer-input');
    fireEvent.change(composer, { target: { value: promptText } });
    fireEvent.click(screen.getByTestId('chat-send'));

    // While acp_thread_send is still pending, the field is cleared, start screen remains,
    // and the starting indicator clearly tells the user their prompt is on its way.
    const startingBanner = await screen.findByTestId('agents-composer-starting');
    expect(startingBanner).toHaveAttribute('role', 'status');
    expect(startingBanner).toHaveTextContent(/Starting/i);
    expect(startingBanner).toHaveTextContent(promptText);
    expect(composer).toHaveValue('');

    await waitFor(() => expect(desktop!.held.acp_thread_send).toHaveLength(1));

    // When starting fails, the indicator clears and the prompt returns to the composer.
    await act(async () => {
      desktop!.held.acp_thread_send![0]!.reject(new Error('Agent startup timed out'));
    });

    await waitFor(() => {
      expect(screen.queryByTestId('agents-composer-starting')).toBeNull();
    });
    expect(composer).toHaveValue(promptText);
  });
});
