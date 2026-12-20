import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type AcpPairedDeviceDto,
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

function createPlatformTransport(
  platform: PlatformKind,
  linkedDevices: RpcResult<'agents.list'>['devices'] = [],
): RpcTransport {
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
      if (method === 'agents.list') {
        return {
          ...(res as RpcResult<'agents.list'>),
          devices: linkedDevices,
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

  return { invoke };
}

function defaultNativeStubs(cmd: string): unknown {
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
    case 'secret_drop_list_or_discard':
      return { drops: [], discardedCount: 0 };
    case 'agent_limits_status':
      return { accounts: [] };
    case 'code_projects_list':
      return [];
    case 'acp_remote_overview':
      return { devices: [] };
    case 'acp_share_status':
      return {
        running: false,
        state: 'stopped',
        port: 8790,
        lanUrl: 'http://127.0.0.1:8790',
        tailscaleAvailable: false,
        useTailscale: false,
        trustTailnet: true,
        cliAvailable: true,
        pairedClients: [],
      };
    default:
      return {};
  }
}

async function openAgentsViewDesktop() {
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Agenci' }),
  );
  return screen.findByTestId('agents-view', {}, { timeout: 5000 });
}

async function openAgentsViewMobile() {
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('mobile-pill')).getByRole('button', { name: 'Agenci' }),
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

describe('AgentsView Devices panel: Tailscale identity isolation', () => {
  it('hides host Tailscale tailnet badge in Agents -> Devices sidebar when no remote devices are paired', async () => {
    const harness = installMockTauriHarness((cmd) => {
      if (cmd === 'acp_devices_manage') {
        return {
          ok: true,
          action: 'status',
          tailscale: {
            available: true,
            running: true,
            backendState: 'Running',
            dnsName: 'host.tail0000.ts.net',
            hostName: 'host',
            ipv4: '100.64.0.42',
            login: 'host@example',
            displayName: 'Host',
            tailnet: 'example-host.tailnet',
            peers: [],
          },
          devices: [],
          notebookOffers: [],
        };
      }
      return defaultNativeStubs(cmd);
    });

    const client = new BrulionClient(createPlatformTransport('linux', []));
    render(<App client={client} />);

    const agents = await openAgentsViewDesktop();
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_devices_manage',
        { action: 'status' },
        undefined,
      );
    });

    const devicesSection = within(agents).getByTestId('agents-section-devices');
    expect(within(devicesSection).queryByTestId('agents-devices-tailscale')).not.toBeInTheDocument();
    expect(devicesSection).not.toHaveTextContent('example-host.tailnet');
    expect(devicesSection).toHaveTextContent('Brak połączonych urządzeń.');
  });

  it('does not expose any host tailnet identity on desktop or mobile (412px) in isolated/unenabled profiles', async () => {
    const disabledTailscale = {
      available: false,
      running: false,
      backendState: 'Disabled',
      dnsName: '',
      hostName: '',
      login: '',
      displayName: '',
      tailnet: '',
      peers: [],
    };

    const harness = installMockTauriHarness((cmd) => {
      if (cmd === 'acp_devices_manage') {
        return {
          ok: true,
          action: 'status',
          tailscale: disabledTailscale,
          devices: [],
          notebookOffers: [],
        };
      }
      return defaultNativeStubs(cmd);
    });

    setViewportWidth(412);
    const client = new BrulionClient(createPlatformTransport('linux', []));
    render(<App client={client} />);

    const agents = await openAgentsViewMobile();
    fireEvent.click(within(agents).getByTestId('agents-mobile-threads-btn'));
    fireEvent.click(within(agents).getByRole('tab', { name: 'Sekrety i urządzenia' }));

    const devicesCard = await within(agents).findByTestId('acp-devices-card');
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_devices_manage',
        { action: 'status' },
        undefined,
      );
    });

    expect(within(devicesCard).getByTestId('acp-tailscale-badge')).toHaveTextContent(
      'Tailscale offline',
    );
    expect(devicesCard).not.toHaveTextContent('.ts.net');
    expect(devicesCard).not.toHaveTextContent('Tailscale aktywny');
    expect(devicesCard).toHaveTextContent('Brak sparowanych zdalnych urządzeń ACP.');
  });

  it('shows Tailscale tailnet status and online peer discovery when a remote device is paired, and hides it after removal', async () => {
    let pairedDevices: AcpPairedDeviceDto[] = [
      {
        id: 'dev_workstation_pl',
        name: 'Stacja robocza zażółć',
        host: 'nixos.tail1ea20e.ts.net',
        url: 'https://nixos.tail1ea20e.ts.net:8790',
        hasToken: true,
        tailnetTrusted: true,
        trustReason: 'a device of jan@github in the tailnet',
        deviceKind: 'computer',
        scopes: ['see', 'steer', 'start'],
        agents: ['claude'],
        pairedAt: '2026-12-14T10:00:00Z',
      },
    ];

    const tailscaleRunning = {
      available: true,
      running: true,
      backendState: 'Running',
      dnsName: 'laptop.tail1ea20e.ts.net',
      hostName: 'laptop',
      ipv4: '100.98.93.10',
      login: 'jan@github',
      displayName: 'Jan',
      tailnet: 'example-paired.tailnet',
      peers: [
        {
          dnsName: 'nixos.tail1ea20e.ts.net.',
          hostName: 'nixos',
          os: 'linux',
          online: true,
          isOwnDevice: true,
        },
      ],
    };

    installMockTauriHarness((cmd, args) => {
      if (cmd === 'acp_devices_manage') {
        if (args.action === 'remove') {
          pairedDevices = pairedDevices.filter((d) => d.id !== args.deviceId);
          return {
            ok: true,
            action: 'remove',
            tailscale:
              pairedDevices.length > 0
                ? tailscaleRunning
                : {
                    available: false,
                    running: false,
                    backendState: 'Disabled',
                    dnsName: '',
                    hostName: '',
                    login: '',
                    displayName: '',
                    tailnet: '',
                    peers: [],
                  },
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
      return defaultNativeStubs(cmd);
    });

    const client = new BrulionClient(createPlatformTransport('linux', []));
    render(<App client={client} />);

    const agents = await openAgentsViewDesktop();
    const devicesSection = within(agents).getByTestId('agents-section-devices');

    await waitFor(() => {
      expect(within(devicesSection).getByTestId('agents-devices-tailscale')).toHaveTextContent(
        'Tailscale aktywny · example-paired.tailnet',
      );
    });
    const deviceRow = within(devicesSection).getByTestId('agents-device-dev_workstation_pl');
    expect(deviceRow).toHaveTextContent('Stacja robocza zażółć');
    expect(deviceRow).toHaveTextContent(/online/i);

    // Remove the last paired device in Secret Drop & Devices -> sidebar hides tailnet badge.
    fireEvent.click(within(devicesSection).getByTestId('agents-manage-devices-btn'));
    const devicesCard = await within(agents).findByTestId('acp-devices-card');
    const pairedItem = await within(devicesCard).findByTestId('acp-paired-device-item');
    fireEvent.click(within(pairedItem).getByTestId('acp-remove-device-btn'));

    await waitFor(() => {
      expect(within(devicesSection).queryByTestId('agents-devices-tailscale')).not.toBeInTheDocument();
      expect(devicesSection).not.toHaveTextContent('example-paired.tailnet');
    });
  });
});
