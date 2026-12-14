import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  acpRemoteOverview,
  acpRemoteProjectBranches,
  acpRemoteProjectChanges,
  acpRemoteThreadAnswer,
  acpRemoteThreadOption,
  acpRemoteThreadRead,
  acpRemoteThreadResume,
  acpRemoteThreadSend,
  acpRemoteThreadStart,
  acpRemoteThreadStop,
  aiSendMessageStream,
  BrulionClient,
  createMockTransport,
  type PlatformKind,
  type RemoteHostStateDto,
  type RemoteThreadSnapshotDto,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

function setViewportWidth(width: number, height = 840) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  Object.defineProperty(window, 'innerHeight', {
    writable: true,
    configurable: true,
    value: height,
  });
  window.dispatchEvent(new Event('resize'));
}

function createSpyPlatformTransport(platform: PlatformKind): RpcTransport {
  const base = createMockTransport();
  return {
    kind: 'tauri',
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
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
) {
  let nextCbId = 1;
  let nextEventId = 100;
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') {
      return nextEventId++;
    }
    return handler(cmd, args);
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => nextCbId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn(),
  };
  return { invoke };
}

beforeEach(() => {
  window.localStorage.clear();
  setViewportWidth(1280, 800);
});

afterEach(() => {
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('Cross-device remote threads & projects (T3 Code parity)', () => {
  it('forwards threadId on aiSendMessageStream and invokes all acp_remote_* bridge commands', async () => {
    const calls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
    installMockTauriHarness((cmd, args) => {
      calls.push({ cmd, args });
      switch (cmd) {
        case 'ai_send_message_stream':
          return {
            ok: true,
            streamId: 'stream-1',
            text: 'Odpowiedź',
            thinking: '',
            model: 'claude',
            inputTokens: 10,
            outputTokens: 5,
            workLog: '',
            proposedChanges: [],
            drawings: [],
          };
        case 'acp_remote_overview':
          return { devices: [] };
        case 'acp_remote_thread_read':
          return {
            deviceId: 'dev_nixos',
            path: 'AI/acp--acp_1.md',
            revision: 3,
            messages: [{ id: 'm1', role: 'user', text: 'Cześć zażółć', timestamp: '12:00' }],
            pageLoaded: true,
          };
        case 'acp_remote_thread_send':
        case 'acp_remote_thread_stop':
        case 'acp_remote_thread_answer':
        case 'acp_remote_thread_option':
        case 'acp_remote_thread_resume':
          return { ok: true, path: 'AI/acp--acp_1.md', flag: true };
        case 'acp_remote_thread_start':
          return { ok: true, path: 'AI/acp--acp_2.md', branch: 'brulion/new-feat' };
        case 'acp_remote_project_branches':
          return { ok: true, branches: [{ name: 'main', remote: false, current: true, isDefault: true }] };
        case 'acp_remote_project_changes':
          return { ok: true, changes: [], truncated: false };
        default:
          return {};
      }
    });

    await aiSendMessageStream({
      streamId: 'stream-1',
      threadId: 'thread_42',
      messages: [{ role: 'user', text: 'Test' }],
    });
    expect(calls[0]).toMatchObject({
      cmd: 'ai_send_message_stream',
      args: { args: { threadId: 'thread_42' } },
    });

    await acpRemoteOverview({ watchDeviceId: 'dev_nixos', watchPath: 'AI/acp--acp_1.md' });
    const snap = await acpRemoteThreadRead({ deviceId: 'dev_nixos', path: 'AI/acp--acp_1.md' });
    expect(snap.messages[0]?.text).toBe('Cześć zażółć');
    await acpRemoteThreadSend({
      deviceId: 'dev_nixos',
      path: 'AI/acp--acp_1.md',
      text: 'Kontynuuj',
      mode: 'steer',
    });
    await acpRemoteThreadStart({
      deviceId: 'dev_nixos',
      text: 'Dodaj testy',
      project: 'brulion',
      createWorktree: true,
      branch: 'main',
    });
    await acpRemoteThreadStop('dev_nixos', 'AI/acp--acp_1.md');
    await acpRemoteThreadAnswer('dev_nixos', 'AI/acp--acp_1.md', 'Allow once');
    await acpRemoteThreadOption('dev_nixos', 'AI/acp--acp_1.md', 'model', 'claude-sonnet');
    await acpRemoteThreadResume('dev_nixos', 'AI/acp--acp_1.md');
    await acpRemoteProjectBranches('dev_nixos', 'brulion');
    await acpRemoteProjectChanges('dev_nixos', 'brulion');

    const invokedNames = calls.map((c) => c.cmd);
    expect(invokedNames).toEqual(
      expect.arrayContaining([
        'acp_remote_overview',
        'acp_remote_thread_read',
        'acp_remote_thread_send',
        'acp_remote_thread_start',
        'acp_remote_thread_stop',
        'acp_remote_thread_answer',
        'acp_remote_thread_option',
        'acp_remote_thread_resume',
        'acp_remote_project_branches',
        'acp_remote_project_changes',
      ]),
    );
  });

  it('lists remote computer threads and projects, streams, approves, steers, queues, stops, and starts new remote threads', async () => {
    const remoteHosts: RemoteHostStateDto[] = [
      {
        deviceId: 'dev_nixos',
        name: 'nixos-workstation',
        host: 'nixos.tail.ts.net',
        url: 'http://nixos.tail.ts.net:8790',
        online: true,
        appAvailable: true,
        features: ['chats', 'code', 'devices'],
        revision: 12,
        chats: [
          {
            path: 'AI/acp--acp_1.md',
            name: 'Napraw synchronizację zażółć',
            partner: 'acp:claude',
            partnerName: 'Claude Code',
            state: 'asking',
            status: 'Waiting for cargo test permission',
            question: 'Run cargo test?',
            failure: '',
            project: 'brulion',
            worktree: '/home/user/brulion',
            branch: 'feat/sync',
            messages: 2,
            waiting: 1,
            held: true,
            ended: '',
            changed: 2,
          },
        ],
        agents: [
          { id: '', name: 'Assistant', running: 0 },
          { id: 'acp:claude', name: 'Claude Code', running: 1 },
        ],
        projects: [{ id: 'brulion', name: 'brulion', path: '/home/user/brulion' }],
      },
    ];

    let threadSnap: RemoteThreadSnapshotDto = {
      deviceId: 'dev_nixos',
      path: 'AI/acp--acp_1.md',
      revision: 12,
      chat: remoteHosts[0]!.chats[0],
      detail: {
        path: 'AI/acp--acp_1.md',
        state: 'asking',
        status: 'Waiting for cargo test permission',
        partial: 'Analizuję wyniki testów…',
        partialCut: false,
        thoughts: 'Sprawdzam syncengine.rs',
        failure: '',
        tools: [{ title: 'Read syncengine.rs', status: 'completed', kind: 'read' }],
        plan: [{ content: 'Fix sync filter', status: 'in_progress' }],
        question: {
          text: 'Run cargo test?',
          details: 'cargo test --workspace',
          options: ['Allow once', 'Reject'],
          plan: '',
          file: '',
          oldText: '',
          newText: '',
        },
        waiting: ['Potem zaktualizuj README'],
        held: true,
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
        messages: 2,
      },
      messages: [
        { id: 'm1', role: 'user', text: 'Napraw synchronizację zażółć', timestamp: '10:00' },
        { id: 'm2', role: 'assistant', text: 'Sprawdzam plik `syncengine.rs`.', timestamp: '10:01' },
      ],
      pageLoaded: true,
    };

    const recordedCalls: Array<{ cmd: string; args: Record<string, unknown> }> = [];

    installMockTauriHarness((cmd, args) => {
      recordedCalls.push({ cmd, args });
      switch (cmd) {
        case 'acp_devices_manage':
          return {
            ok: true,
            action: 'status',
            tailscale: { installed: true, running: true, tailnet: 'example.ts.net', peers: [] },
            devices: [
              {
                id: 'dev_nixos',
                name: 'nixos-workstation',
                host: 'nixos.tail.ts.net',
                url: 'http://nixos.tail.ts.net:8790',
                tailnetTrusted: true,
                trustReason: 'tailnet',
                deviceKind: 'computer',
                agents: ['claude'],
                pairedAt: '2026-12-13T10:00:00Z',
                hasToken: true,
              },
            ],
            notebookOffers: [],
          };
        case 'acp_remote_overview':
          return { devices: remoteHosts };
        case 'acp_remote_thread_read':
          if (args.waitSecs && Number(args.waitSecs) > 0) {
            return new Promise(() => {});
          }
          return threadSnap;
        case 'acp_remote_thread_answer':
          threadSnap = {
            ...threadSnap,
            detail: { ...threadSnap.detail!, state: 'running', question: undefined },
          };
          return { ok: true, path: String(args.path), flag: true };
        case 'acp_remote_thread_send':
        case 'acp_remote_thread_stop':
        case 'acp_remote_thread_resume':
        case 'acp_remote_thread_option':
          return { ok: true, path: String(args.path), flag: true };
        case 'acp_remote_project_changes':
          return {
            ok: true,
            changes: [
              {
                path: 'rust/crates/brulion-sync/src/syncengine.rs',
                change: 'modified',
                additions: 12,
                deletions: 2,
                binary: false,
              },
            ],
            truncated: false,
          };
        case 'acp_remote_project_branches':
          return {
            ok: true,
            branches: [
              { name: 'main', remote: false, current: true, isDefault: true },
              { name: 'dev', remote: false, current: false, isDefault: false },
            ],
          };
        case 'acp_remote_thread_start':
          remoteHosts[0]!.chats.push({
            path: 'AI/acp--acp_99.md',
            name: 'Nowy wątek z telefonu',
            partner: 'acp:claude',
            partnerName: 'Claude Code',
            state: 'running',
            status: 'Working…',
            question: '',
            failure: '',
            project: 'brulion',
            worktree: '/home/user/.brulion/worktrees/brulion/nowy',
            branch: 'brulion/nowy',
            messages: 1,
            waiting: 0,
            held: false,
            ended: '',
            changed: 0,
          });
          return {
            ok: true,
            path: 'AI/acp--acp_99.md',
            worktree: '/home/user/.brulion/worktrees/brulion/nowy',
            branch: 'brulion/nowy',
          };
        case 'code_projects_list':
          return { projects: [] };
        case 'agent_limits_status':
          return { accounts: [] };
        case 'ai_get_config':
          return { provider: 'none', model: '', effectiveModel: '', baseUrl: '', hasApiKey: false };
        case 'schedule_list':
          return { rules: [], dueCount: 0 };
        case 'webhook_list':
          return { hooks: [], listenerRunning: false, listenPort: 0 };
        default:
          return {};
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);

    await screen.findByTestId('journal-view');
    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Agenci' }),
    );
    const agents = await screen.findByTestId('agents-view', undefined, { timeout: 5000 });

    // Remote thread and remote project appear in the sidebar
    const remoteThreadBtn = await within(agents).findByTestId(
      'agents-remote-thread-dev_nixos-0',
    );
    expect(remoteThreadBtn).toHaveTextContent('Napraw synchronizację zażółć');
    expect(
      within(agents).getByTestId('agents-remote-project-dev_nixos-brulion'),
    ).toHaveTextContent('brulion');

    // Open the remote thread -> live canvas shows transcript, streaming partial, approval, queue & options
    fireEvent.click(remoteThreadBtn);
    const canvas = await within(agents).findByTestId('remote-thread-canvas');
    expect(within(canvas).getByTestId('remote-thread-banner')).toHaveTextContent(
      'nixos-workstation',
    );
    expect(within(canvas).getByTestId('remote-live-turn')).toHaveTextContent(
      'Analizuję wyniki testów…',
    );
    expect(within(canvas).getByTestId('remote-approval-card')).toHaveTextContent(
      'Run cargo test?',
    );
    expect(within(canvas).getByTestId('remote-queued-strip')).toHaveTextContent(
      'Potem zaktualizuj README',
    );

    // Toggle remote changes panel
    fireEvent.click(within(canvas).getByTestId('remote-toggle-changes-btn'));
    const changesPanel = await within(canvas).findByTestId('remote-changes-panel');
    expect(changesPanel).toHaveTextContent('syncengine.rs');

    // Answer approval
    fireEvent.click(within(canvas).getByTestId('remote-answer-btn-0'));
    await waitFor(() => {
      expect(
        recordedCalls.some(
          (c) =>
            c.cmd === 'acp_remote_thread_answer' &&
            c.args.deviceId === 'dev_nixos' &&
            c.args.option === 'Allow once',
        ),
      ).toBe(true);
    });

    // Resume held queue
    fireEvent.click(within(canvas).getByTestId('remote-resume-queue-btn'));
    await waitFor(() => {
      expect(recordedCalls.some((c) => c.cmd === 'acp_remote_thread_resume')).toBe(true);
    });

    // Change live option
    fireEvent.change(within(canvas).getByTestId('remote-option-model'), {
      target: { value: 'opus' },
    });
    await waitFor(() => {
      expect(
        recordedCalls.some(
          (c) =>
            c.cmd === 'acp_remote_thread_option' &&
            c.args.option === 'model' &&
            c.args.value === 'opus',
        ),
      ).toBe(true);
    });

    // Queue & steer & stop while active
    const composer = within(canvas).getByTestId('remote-composer-input');
    fireEvent.change(composer, { target: { value: 'Sprawdź jeszcze Windows' } });
    fireEvent.click(within(canvas).getByTestId('remote-steer-btn'));
    await waitFor(() => {
      expect(
        recordedCalls.some(
          (c) =>
            c.cmd === 'acp_remote_thread_send' &&
            c.args.mode === 'steer' &&
            c.args.text === 'Sprawdź jeszcze Windows',
        ),
      ).toBe(true);
    });

    fireEvent.click(within(canvas).getByTestId('remote-stop-btn'));
    await waitFor(() => {
      expect(recordedCalls.some((c) => c.cmd === 'acp_remote_thread_stop')).toBe(true);
    });

    // Start a new thread in a remote project with a new git worktree
    fireEvent.click(within(agents).getByTestId('agents-remote-project-dev_nixos-brulion'));
    const starter = await within(agents).findByTestId('remote-new-thread-composer');
    fireEvent.click(within(starter).getByTestId('remote-new-env-worktree'));
    await within(starter).findByTestId('remote-new-branch-select');
    fireEvent.change(within(starter).getByTestId('remote-new-prompt-input'), {
      target: { value: 'Dodaj obsługę mobilną' },
    });
    fireEvent.click(within(starter).getByTestId('remote-new-start-btn'));
    await waitFor(() => {
      expect(
        recordedCalls.some(
          (c) =>
            c.cmd === 'acp_remote_thread_start' &&
            c.args.project === 'brulion' &&
            c.args.createWorktree === true &&
            c.args.branch === 'main',
        ),
      ).toBe(true);
    });
  }, 20_000);

  it('shows desktop threads inside the mobile threads sheet (412x915) and opens them on tap', async () => {
    setViewportWidth(412, 915);
    installMockTauriHarness((cmd, args) => {
      switch (cmd) {
        case 'acp_devices_manage':
          return {
            ok: true,
            action: 'status',
            tailscale: { installed: false, running: false, peers: [] },
            devices: [
              {
                id: 'dev_desk',
                name: 'biurko',
                host: '192.168.1.50',
                url: 'http://192.168.1.50:8790',
                tailnetTrusted: false,
                trustReason: '',
                deviceKind: 'computer',
                agents: ['claude'],
                pairedAt: '2026-12-13T10:00:00Z',
                hasToken: true,
              },
            ],
            notebookOffers: [],
          };
        case 'acp_remote_overview':
          return {
            devices: [
              {
                deviceId: 'dev_desk',
                name: 'biurko',
                host: '192.168.1.50',
                url: 'http://192.168.1.50:8790',
                online: true,
                appAvailable: true,
                features: ['chats', 'code'],
                revision: 5,
                chats: [
                  {
                    path: 'AI/acp--acp_desk_1.md',
                    name: 'Refaktor API na komputerze',
                    partner: 'acp:claude',
                    partnerName: 'Claude Code',
                    state: 'running',
                    status: 'Editing lib.rs',
                    question: '',
                    failure: '',
                    project: 'brulion',
                    worktree: '',
                    branch: 'main',
                    messages: 1,
                    waiting: 0,
                    held: false,
                    ended: '',
                    changed: 1,
                  },
                ],
                agents: [{ id: 'acp:claude', name: 'Claude Code', running: 1 }],
                projects: [{ id: 'brulion', name: 'brulion', path: '/home/jan/brulion' }],
              },
            ],
          };
        case 'acp_remote_thread_read':
          if (args.waitSecs && Number(args.waitSecs) > 0) {
            return new Promise(() => {});
          }
          return {
            deviceId: 'dev_desk',
            path: 'AI/acp--acp_desk_1.md',
            revision: 5,
            detail: {
              path: 'AI/acp--acp_desk_1.md',
              state: 'running',
              status: 'Editing lib.rs',
              partial: 'Wprowadzam zmiany na komputerze…',
              partialCut: false,
              thoughts: '',
              failure: '',
              tools: [],
              plan: [],
              waiting: [],
              held: false,
              options: [],
              messages: 1,
            },
            messages: [
              { id: 'u1', role: 'user', text: 'Refaktor API na komputerze', timestamp: '11:00' },
            ],
            pageLoaded: true,
          };
        case 'code_projects_list':
          return { projects: [] };
        case 'agent_limits_status':
          return { accounts: [] };
        case 'ai_get_config':
          return { provider: 'none', model: '', effectiveModel: '', baseUrl: '', hasApiKey: false };
        case 'schedule_list':
          return { rules: [], dueCount: 0 };
        case 'webhook_list':
          return { hooks: [], listenerRunning: false, listenPort: 0 };
        default:
          return {};
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('android'));
    render(<App client={client} />);

    await screen.findByTestId('journal-view');
    await useAppStore.getState().navigate({ destination: 'agents' });
    const agents = await screen.findByTestId('agents-view', undefined, { timeout: 5000 });

    const threadsBtn = await within(agents).findByTestId('agents-mobile-threads-btn');
    await waitFor(() => {
      expect(threadsBtn).toHaveTextContent('1');
    });
    fireEvent.click(threadsBtn);

    const sheet = await screen.findByTestId('agents-mobile-threads-sheet');
    const mobileRemoteThread = await within(sheet).findByTestId(
      'agents-remote-thread-dev_desk-0',
    );
    expect(mobileRemoteThread).toHaveTextContent('Refaktor API na komputerze');
    expect(
      within(sheet).getByTestId('agents-mobile-remote-project-dev_desk-brulion'),
    ).toHaveTextContent('brulion');

    fireEvent.click(mobileRemoteThread);
    const canvas = await within(agents).findByTestId('remote-thread-canvas');
    expect(within(canvas).getByTestId('remote-live-turn')).toHaveTextContent(
      'Wprowadzam zmiany na komputerze…',
    );
  }, 20_000);
});
