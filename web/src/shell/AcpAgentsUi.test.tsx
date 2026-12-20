import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  ACP_EVENT,
  BrulionClient,
  createMockTransport,
  type AcpPairedDeviceDto,
  type PlatformKind,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type SecretDropInfoDto,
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

function installMockTauriHarness(
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
) {
  let nextCbId = 1;
  let nextEventId = 100;
  const callbacks = new Map<number, (payload: unknown) => void>();
  const eventListeners = new Map<string, Array<{ eventId: number; callbackId: number }>>();

  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') {
      const event = String(args.event ?? '');
      const callbackId = Number(args.handler);
      const eventId = nextEventId++;
      const list = eventListeners.get(event) ?? [];
      list.push({ eventId, callbackId });
      eventListeners.set(event, list);
      return eventId;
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
    emitEvent(eventName: string, payload: unknown) {
      const list = eventListeners.get(eventName) ?? [];
      for (const entry of list) {
        const cb = callbacks.get(entry.callbackId);
        cb?.({ event: eventName, id: entry.eventId, payload });
      }
    },
  };
}

async function openAgentsView() {
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Agenci' }),
  );
  return screen.findByTestId('agents-view', {}, { timeout: 5000 });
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

describe('Wave 12B: ACP Agents, Usage & Limits, Secret Drop & Tailscale Pairing UI', () => {
  it('discovers ACP agents, starts a session, streams deltas, approves tool calls, and stops session', async () => {
    let pollState = {
      sessionId: 'acp_1_live',
      agentId: 'claude',
      agentName: 'Claude Code',
      workingDir: '/home/jan/repo',
      status: 'ready',
      capabilities: {
        agentName: 'Claude Code',
        agentVersion: '2.1.0',
        images: true,
        embeddedContext: true,
        resumes: true,
        protocolVersion: 1,
      },
      messages: [] as Array<{ id: string; role: string; text: string; timestampMs: number }>,
      pendingApprovals: [] as Array<{
        requestId: string;
        title: string;
        kind: string;
        details: string;
        plan: string;
        options: Array<{ id: string; name: string; kind: string }>;
        diffs: Array<{ path: string; oldText: string; newText: string }>;
      }>,
      events: [],
    };

    const harness = installMockTauriHarness((cmd, args) => {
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
        case 'acp_discover_agents':
          return {
            agents: [
              {
                id: 'claude',
                name: 'Claude Code',
                command: 'claude',
                args: [],
                installed: true,
                resolvedPath: '/usr/local/bin/claude',
                protocol: 'acp',
              },
              {
                id: 'codex',
                name: 'Codex',
                command: 'codex',
                args: [],
                installed: false,
                protocol: 'acp',
              },
            ],
            activeSession: pollState.status === 'stopped'
              ? undefined
              : {
                  sessionId: 'acp_1_live',
                  agentId: 'claude',
                  agentName: 'Claude Code',
                  workingDir: '/home/jan/repo',
                  status: pollState.status,
                },
          };
        case 'acp_thread_send':
          pollState = {
            ...pollState,
            status: 'waiting_approval',
            pendingApprovals: [
              {
                requestId: 'perm_git_1',
                title: 'Run git status',
                kind: 'execute',
                details: 'git status --short',
                plan: '',
                options: [
                  { id: 'allow_once', name: 'Allow once', kind: 'allow_once' },
                  { id: 'reject_once', name: 'Reject', kind: 'reject_once' },
                ],
                diffs: [],
              },
            ],
          };
          return {
            routed: true,
            sessionId: 'acp_1_live',
            path: 'AI/acp--acp_1_live.md',
            threadId: String(args.threadId ?? ''),
            agentId: 'claude',
            agentName: 'Claude Code',
            status: 'waiting_approval',
          };
        case 'acp_thread_session':
          return {
            linked: pollState.status !== 'stopped',
            sessionId: 'acp_1_live',
            threadId: String(args.threadId ?? ''),
            agentId: 'claude',
            agentName: 'Claude Code',
            workingDir: '/home/jan/repo',
            status: pollState.status,
            pendingApprovals: pollState.pendingApprovals,
          };
        case 'acp_session_respond_permission':
          pollState = {
            ...pollState,
            status: 'ready',
            pendingApprovals: [],
          };
          return { ok: true };
        case 'acp_session_poll':
          return pollState;
        case 'acp_session_stop':
          pollState = { ...pollState, status: 'stopped', pendingApprovals: [] };
          return { ok: true };
        default:
          return {};
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);

    const agents = await openAgentsView();

    // Open ACP Agents Manager modal from the labelled footer button -> verifies agent discovery & active session
    fireEvent.click(within(agents).getByTestId('agents-footer-agents-btn'));
    const managerModal = await screen.findByTestId('acp-agents-manager-modal');
    expect(await within(managerModal).findByTestId('acp-manager-agent-claude')).toHaveTextContent(
      'Gotowy',
    );
    expect(within(managerModal).getByTestId('acp-manager-agent-codex')).toHaveTextContent('Brak');
    expect(within(managerModal).getByTestId('acp-manager-session-acp_1_live')).toHaveTextContent(
      'Claude Code',
    );
    fireEvent.click(within(managerModal).getByRole('button', { name: 'Zamknij' }));

    // Send prompt directly from unified thread canvas -> streams delta and renders approval card inline
    const composer = await within(agents).findByTestId('chat-composer-input');
    fireEvent.change(composer, { target: { value: 'Check git status' } });
    fireEvent.click(within(agents).getByTestId('chat-send'));

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_thread_send',
        expect.objectContaining({ prompt: 'Check git status' }),
        undefined,
      );
    });

    const approvalCard = await within(agents).findByTestId('acp-approval-card');
    expect(approvalCard).toHaveTextContent('Run git status');
    expect(approvalCard).toHaveTextContent('git status --short');

    // Emit a live streaming delta over acp.event and verify it renders inside the unified thread.
    harness.emitEvent(ACP_EVENT, {
      sessionId: 'acp_1_live',
      kind: 'delta',
      turnId: 'turn_1',
      text: 'Streaming chunk from ACP…',
      delta: 'Streaming chunk from ACP…',
      timestampMs: 1_765_000_001_500,
    });
    await waitFor(() => {
      expect(within(agents).getByText(/Streaming chunk from ACP…/)).toBeInTheDocument();
    });

    fireEvent.click(within(approvalCard).getByTestId('acp-approval-approve-btn'));
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_respond_permission',
        { sessionId: 'acp_1_live', requestId: 'perm_git_1', approved: true },
        undefined,
      );
      expect(within(agents).queryByTestId('acp-approval-card')).not.toBeInTheDocument();
    });

    // Stop active session cleanly from ACP Agents Manager modal
    fireEvent.click(within(agents).getByTestId('agents-footer-agents-btn'));
    const managerModal2 = await screen.findByTestId('acp-agents-manager-modal');
    fireEvent.click(within(managerModal2).getByTestId('acp-manager-stop-acp_1_live'));
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_stop',
        { sessionId: 'acp_1_live' },
        undefined,
      );
    });
  });

  it('displays token usage, API-equivalent USD cost breakdown, and subscription quota windows', async () => {
    const harness = installMockTauriHarness((cmd, args) => {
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
        case 'agent_usage_summary':
          return {
            days: Number(args.days ?? 30),
            pricesAsOf: '2026-11-24',
            inputTokens: 150_000,
            outputTokens: 30_000,
            cachedTokens: 20_000,
            cacheReadTokens: 18_000,
            cacheWriteTokens: 2_000,
            reasoningTokens: 4_000,
            totalTokens: 200_000,
            requests: 19,
            estimatedCostUsd: 1.42,
            costKnown: true,
            providers: [],
            models: [
              {
                model: 'claude-sonnet-4-5',
                normalizedModel: 'claude-sonnet-4-5',
                provider: 'claude',
                inputTokens: 150_000,
                outputTokens: 30_000,
                cacheReadTokens: 18_000,
                cacheWriteTokens: 2_000,
                reasoningTokens: 4_000,
                totalTokens: 200_000,
                requests: 19,
                estimatedCostUsd: 1.42,
                costKnown: true,
              },
            ],
            daily: [],
          };
        case 'agent_limits_status':
          return {
            accounts: [
              {
                provider: 'claude',
                accountLabel: 'Claude Code (max)',
                plan: 'max',
                signedIn: true,
                status: 'ok',
                windows: [
                  {
                    id: 'five_hour',
                    label: '5h Session',
                    kind: 'session',
                    usedPercent: 84,
                    level: 'warning',
                    resetsAt: '2026-12-08T18:00:00Z',
                    resetsAtMs: 1_796_752_800_000,
                  },
                ],
              },
              {
                provider: 'codex',
                accountLabel: 'Codex',
                plan: '',
                signedIn: false,
                status: 'no_credentials',
                windows: [],
              },
            ],
          };
        default:
          return {};
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);

    const agents = await openAgentsView();
    fireEvent.click(within(agents).getByTestId('agents-utility-tab-usage'));

    const panel = await within(agents).findByTestId('acp-usage-limits-panel');
    await waitFor(() => {
      expect(within(panel).getByTestId('acp-usage-total-tokens')).toHaveTextContent('200.0k');
      expect(within(panel).getByTestId('acp-usage-cost-usd')).toHaveTextContent('$1.42');
    });

    const modelsTable = within(panel).getByTestId('acp-usage-models-table');
    expect(modelsTable).toHaveTextContent('claude-sonnet-4-5');

    const claudeAccount = within(panel).getByTestId('acp-limit-account-claude');
    expect(claudeAccount).toHaveTextContent('Claude Code (max)');
    const progress = within(claudeAccount).getByRole('progressbar', { name: '5h Session' });
    expect(progress).toHaveAttribute('aria-valuenow', '84');

    fireEvent.click(within(panel).getByRole('button', { name: '7 dni' }));
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith('agent_usage_summary', { days: 7 }, undefined);
    });
  });

  it('creates and discards ephemeral Secret Drops and pairs/removes Tailscale ACP devices', async () => {
    let activeDrops: SecretDropInfoDto[] = [];
    let pairedDevices: AcpPairedDeviceDto[] = [];

    const tailscaleRunning = {
      available: true,
      running: true,
      backendState: 'Running',
      dnsName: 'laptop.tail1ea20e.ts.net',
      hostName: 'laptop',
      ipv4: '100.98.93.10',
      login: 'jan@github',
      displayName: 'Jan',
      tailnet: 'jan.github',
      peers: [],
    };

    const harness = installMockTauriHarness((cmd, args) => {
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
        case 'secret_drop_list_or_discard': {
          const action = String(args.action ?? 'list');
          if (action === 'discard') {
            const owner = String(args.owner ?? '');
            const before = activeDrops.length;
            activeDrops = activeDrops.filter((d) => d.owner !== owner);
            return { drops: activeDrops, discardedCount: before - activeDrops.length };
          }
          if (action === 'discardAll') {
            const count = activeDrops.length;
            activeDrops = [];
            return { drops: [], discardedCount: count };
          }
          return { drops: activeDrops, discardedCount: 0 };
        }
        case 'secret_drop_create': {
          const created: SecretDropInfoDto = {
            id: 'drop_1',
            owner: String(args.owner ?? 'acp-session'),
            label: String(args.label ?? 'Secret'),
            filePath: '/home/jan/.local/share/brulion/secret-drops/run-abc/secret-999',
            createdAtMs: Date.now(),
            expiresAtMs: Date.now() + Number(args.lifetimeSeconds ?? 300) * 1000,
            maskedPreview: 'gh•••••• (28 chars)',
          };
          activeDrops = [...activeDrops, created];
          return created;
        }
        case 'acp_devices_manage': {
          const action = String(args.action ?? 'status');
          if (action === 'inspectOffer') {
            return {
              ok: true,
              action: 'inspectOffer',
              tailscale: tailscaleRunning,
              devices: pairedDevices,
              notebookOffers: [],
              inspectedOffer: {
                valid: true,
                url: 'https://nixos.tail1ea20e.ts.net:8790',
                host: 'nixos.tail1ea20e.ts.net',
                displayName: 'NixOS Workstation',
                isTailnetHost: true,
                askWhois: true,
                serveHeader: false,
                trusted: true,
                trustReason: 'a device of jan@github in the tailnet',
                hasPairingCode: true,
                hasToken: false,
                agents: ['claude', 'codex'],
              },
            };
          }
          if (action === 'pair') {
            const dev: AcpPairedDeviceDto = {
              id: 'dev_nixos_1',
              name: String(args.name ?? 'NixOS Workstation'),
              host: 'nixos.tail1ea20e.ts.net',
              url: 'https://nixos.tail1ea20e.ts.net:8790',
              hasToken: true,
              tailnetTrusted: true,
              trustReason: 'a device of jan@github in the tailnet',
              deviceKind: 'computer',
              scopes: ['see', 'steer', 'start'],
              agents: ['claude', 'codex'],
              pairedAt: '2026-12-08T10:00:00Z',
            };
            pairedDevices = [dev];
            return {
              ok: true,
              action: 'pair',
              tailscale: tailscaleRunning,
              devices: pairedDevices,
              notebookOffers: [],
              message: "Paired remote ACP host 'NixOS Workstation'",
            };
          }
          if (action === 'remove') {
            pairedDevices = pairedDevices.filter((d) => d.id !== args.deviceId);
            return {
              ok: true,
              action: 'remove',
              tailscale: tailscaleRunning,
              devices: pairedDevices,
              notebookOffers: [],
              message: 'Removed remote device',
            };
          }
          return {
            ok: true,
            action: 'status',
            tailscale: tailscaleRunning,
            devices: pairedDevices,
            notebookOffers: [],
          };
        }
        default:
          return {};
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);

    const agents = await openAgentsView();
    fireEvent.click(within(agents).getByTestId('agents-utility-tab-security'));

    const panel = await within(agents).findByTestId('acp-secret-devices-panel');

    // 1. Secret Drop Card: create ephemeral drop, verify password input cleared, then discard.
    const secretCard = within(panel).getByTestId('acp-secret-drop-card');
    const secretValInput = within(secretCard).getByTestId(
      'acp-secret-value-input',
    ) as HTMLInputElement;
    expect(secretValInput.type).toBe('password');

    fireEvent.change(within(secretCard).getByTestId('acp-secret-label-input'), {
      target: { value: 'Deploy Token' },
    });
    fireEvent.change(secretValInput, {
      target: { value: 'ghp_super_secret_token_987654' },
    });
    fireEvent.click(within(secretCard).getByTestId('acp-secret-create-btn'));

    const dropItem = await within(secretCard).findByTestId('acp-secret-drop-item');
    expect(dropItem).toHaveTextContent('Deploy Token');
    expect(dropItem).toHaveTextContent('secret-999');
    expect(dropItem).toHaveTextContent('gh••••••');
    expect(dropItem).not.toHaveTextContent('ghp_super_secret_token_987654');
    expect(secretValInput.value).toBe('');

    fireEvent.click(within(dropItem).getByTestId('acp-secret-discard-btn'));
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'secret_drop_list_or_discard',
        { action: 'discard', owner: 'acp-session' },
        undefined,
      );
      expect(within(secretCard).queryByTestId('acp-secret-drop-item')).not.toBeInTheDocument();
    });

    // 2. Remote ACP Devices & Tailscale: inspect offer, pair, verify badges, and remove.
    const devicesCard = within(panel).getByTestId('acp-devices-card');
    expect(within(devicesCard).getByTestId('acp-tailscale-badge')).toHaveTextContent(
      'Tailscale aktywny · jan.github',
    );

    fireEvent.change(within(devicesCard).getByTestId('acp-offer-input'), {
      target: { value: 'brulion://pair?url=https://nixos.tail1ea20e.ts.net:8790&code=ABCD-EFGH' },
    });
    fireEvent.change(within(devicesCard).getByTestId('acp-device-name-input'), {
      target: { value: 'NixOS Workstation' },
    });
    fireEvent.click(within(devicesCard).getByTestId('acp-inspect-offer-btn'));

    const preview = await within(devicesCard).findByTestId('acp-offer-preview');
    expect(preview).toHaveTextContent('Zaufany (Tailnet)');

    fireEvent.click(within(devicesCard).getByTestId('acp-pair-device-btn'));
    const pairedItem = await within(devicesCard).findByTestId('acp-paired-device-item');
    expect(pairedItem).toHaveTextContent('NixOS Workstation');
    expect(pairedItem).toHaveTextContent('Zaufany (Tailnet)');
    expect(pairedItem).toHaveTextContent('Token zapisany');

    fireEvent.click(within(pairedItem).getByTestId('acp-remove-device-btn'));
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_devices_manage',
        { action: 'remove', deviceId: 'dev_nixos_1' },
        undefined,
      );
      expect(within(devicesCard).queryByTestId('acp-paired-device-item')).not.toBeInTheDocument();
    });
  });
});
