import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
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
import { readStylesheet } from '@/test/stylesheets';
import { composePairOfferInput } from './AcpDevicesPanel';
import { AcpTargetPicker } from './AcpSharePanel';
import { AgentsView } from './AgentsView';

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
  language: 'pl' | 'en' | 'de' = 'pl',
): RpcTransport {
  const base = createMockTransport({ language, platform });
  return {
    kind: platform === 'web' ? 'mock' : 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return {
          ...(res as RpcResult<'app.bootstrap'>),
          platform,
          language,
        } as RpcResult<M>;
      }
      if (method === 'agents.list') {
        return {
          ...(res as RpcResult<'agents.list'>),
          devices: [],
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

const DISABLED_TAILSCALE = {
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
    case 'acp_devices_manage':
      return {
        ok: true,
        action: 'status',
        tailscale: DISABLED_TAILSCALE,
        devices: [],
        notebookOffers: [],
      };
    case 'acp_device_publish_status':
      return { enabled: false, links: [] };
    case 'acp_remote_overview':
      return { devices: [] };
    case 'acp_share_status':
      return {
        running: false,
        state: 'stopped',
        port: 8790,
        lanUrl: 'http://192.168.1.42:8790',
        tailscaleAvailable: false,
        useTailscale: false,
        trustTailnet: true,
        cliAvailable: false,
        pairedClients: [],
      };
    case 'mcp_supervisor_status':
      return {
        enabled: false,
        state: 'off',
        port: 8780,
        endpoint: 'http://127.0.0.1:8780/mcp',
        publicUrl: '',
        hasPassword: false,
        readOnly: false,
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
    default:
      return {};
  }
}

beforeEach(() => {
  window.localStorage.clear();
  delete document.documentElement.dataset.androidNative;
  delete document.documentElement.dataset.mobileShell;
  setViewportWidth(1280);
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  delete document.documentElement.dataset.androidNative;
  delete document.documentElement.dataset.mobileShell;
  vi.restoreAllMocks();
});

describe('composePairOfferInput', () => {
  it('combines a host URL with a 6-digit pairing code into a brulion://pair URI', () => {
    expect(composePairOfferInput('http://192.168.1.42:8790', '123 456')).toBe(
      'brulion://pair?url=http%3A%2F%2F192.168.1.42%3A8790&code=123456',
    );
    expect(composePairOfferInput('  http://biuro-zażółć.local:8790  ', '987-654')).toBe(
      'brulion://pair?url=http%3A%2F%2Fbiuro-za%C5%BC%C3%B3%C5%82%C4%87.local%3A8790&code=987-654',
    );
  });

  it('appends missing code to brulion:// URIs and preserves existing codes or structured offers', () => {
    expect(
      composePairOfferInput('brulion://pair?url=https%3A%2F%2Fpc.example%3A8790', '654321'),
    ).toBe('brulion://pair?url=https%3A%2F%2Fpc.example%3A8790&code=654321');
    expect(
      composePairOfferInput(
        'brulion://pair?url=https%3A%2F%2Fpc.example%3A8790&code=111222',
        '999999',
      ),
    ).toBe('brulion://pair?url=https%3A%2F%2Fpc.example%3A8790&code=111222');
    expect(composePairOfferInput('{"url":"http://192.168.1.42:8790"}', '123456')).toBe(
      '{"url":"http://192.168.1.42:8790"}',
    );
    expect(composePairOfferInput('<!-- brulion:acp-offer -->', '123456')).toBe(
      '<!-- brulion:acp-offer -->',
    );
    expect(composePairOfferInput('   ', '123456')).toBe('');
    expect(composePairOfferInput('http://192.168.1.42:8790', '   ')).toBe(
      'http://192.168.1.42:8790',
    );
  });
});

describe('Android Settings -> AI: model presets, local quick actions, and Connect to computer', () => {
  it('shows Connect to computer panel with pairing code and lets Android users pick AI models in Settings -> AI', async () => {
    const pairedDevices: AcpPairedDeviceDto[] = [];
    const harness = installMockTauriHarness((cmd, args) => {
      if (cmd === 'acp_devices_manage') {
        if (args.action === 'pair') {
          const added: AcpPairedDeviceDto = {
            id: 'dev_pl_1',
            name: String(args.name || 'Komputer'),
            host: '192.168.1.42',
            url: 'http://192.168.1.42:8790',
            hasToken: true,
            tailnetTrusted: false,
            trustReason: '',
            deviceKind: 'computer',
            scopes: ['see', 'steer', 'start'],
            agents: ['claude'],
            pairedAt: '2026-12-18T12:00:00Z',
          };
          pairedDevices.push(added);
          return {
            ok: true,
            action: 'pair',
            tailscale: DISABLED_TAILSCALE,
            devices: [...pairedDevices],
            notebookOffers: [],
            message: 'Sparowano komputer',
          };
        }
        return {
          ok: true,
          action: 'status',
          tailscale: DISABLED_TAILSCALE,
          devices: [...pairedDevices],
          notebookOffers: [],
        };
      }
      return defaultNativeStubs(cmd);
    });

    setViewportWidth(412);
    document.documentElement.dataset.androidNative = 'true';
    const client = new BrulionClient(createPlatformTransport('android', 'pl'));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    act(() => {
      void useAppStore.getState().openSettingsSection('ai');
    });

    const settings = await screen.findByTestId('settings-view');

    // 1. Connect to computer card is directly visible inside Settings -> AI
    const devicesCard = await within(settings).findByTestId('acp-devices-card');
    expect(within(devicesCard).getByTestId('acp-connect-guide')).toBeInTheDocument();

    fireEvent.change(within(devicesCard).getByTestId('acp-offer-input'), {
      target: { value: 'http://192.168.1.42:8790' },
    });
    fireEvent.change(within(devicesCard).getByTestId('acp-pairing-code-input'), {
      target: { value: '654 321' },
    });
    fireEvent.change(within(devicesCard).getByTestId('acp-device-name-input'), {
      target: { value: 'Komputer zażółć gęślą jaźń' },
    });
    fireEvent.click(within(devicesCard).getByTestId('acp-pair-device-btn'));

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_devices_manage',
        {
          action: 'pair',
          offerOrUrl: 'brulion://pair?url=http%3A%2F%2F192.168.1.42%3A8790&code=654321',
          name: 'Komputer zażółć gęślą jaźń',
        },
        undefined,
      );
    });
    expect(await within(devicesCard).findByText('Komputer zażółć gęślą jaźń')).toBeInTheDocument();

    // 2. Local LLM tab on Android offers 1-tap jump to Anthropic / OpenAI / Connect to computer
    fireEvent.click(within(settings).getByTestId('settings-ai-provider-local'));
    expect(within(settings).getByTestId('settings-ai-local-android-unavailable')).toBeInTheDocument();
    expect(within(settings).queryByTestId('settings-ai-local-catalog')).toBeNull();
    fireEvent.click(within(settings).getByTestId('settings-ai-local-use-anthropic'));

    // 3. Anthropic & OpenAI modes offer touch-friendly curated model presets that populate ai-model-input
    const presets = await within(settings).findByTestId('ai-model-presets');
    const opusBtn = within(presets).getByTestId('ai-model-preset-claude-opus-4-6');
    fireEvent.click(opusBtn);
    expect(within(settings).getByTestId('ai-model-input')).toHaveValue('claude-opus-4-6');
    expect(opusBtn).toHaveAttribute('aria-pressed', 'true');

    fireEvent.click(within(settings).getByTestId('settings-ai-provider-openai'));
    const gptMiniBtn = within(settings).getByTestId('ai-model-preset-gpt-5-mini');
    fireEvent.click(gptMiniBtn);
    expect(within(settings).getByTestId('ai-model-input')).toHaveValue('gpt-5-mini');
    expect(gptMiniBtn).toHaveAttribute('aria-pressed', 'true');
  });

  it('indexes Connect to computer in Settings search', async () => {
    installMockTauriHarness((cmd) => defaultNativeStubs(cmd));
    setViewportWidth(1280);
    const client = new BrulionClient(createPlatformTransport('linux', 'pl'));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    act(() => {
      void useAppStore.getState().openSettingsSection('appearance');
    });

    const settings = await screen.findByTestId('settings-view');
    fireEvent.change(within(settings).getByTestId('settings-search-input'), {
      target: { value: 'komputer' },
    });
    expect(within(settings).getByTestId('settings-search-match-ai-acp-devices')).toBeInTheDocument();
  });
});

describe('Android Agents view: Connect to computer discoverability and real API model IDs', () => {
  it('surfaces Devices section at 0 devices, prioritizes AcpDevicesPanel on Android, and sends real modelIds', async () => {
    installMockTauriHarness((cmd) => defaultNativeStubs(cmd));
    setViewportWidth(412);
    document.documentElement.dataset.androidNative = 'true';
    document.documentElement.dataset.mobileShell = 'true';

    const sendAgentMessage = vi.fn(async () => {});
    const client = new BrulionClient(createPlatformTransport('android', 'pl'));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
      useAppStore.setState({
        platform: 'android',
        language: 'pl',
        aiConfig: {
          provider: 'none',
          baseUrl: '',
          model: '',
          hasApiKey: false,
          systemPrompt: '',
          effectiveModel: '',
        },
        sendAgentMessage,
      });
    });

    render(<AgentsView compact />);

    // 1. Mobile unconfigured strip exposes secondary Connect to computer button alongside single primary Configure AI
    await screen.findByTestId('agents-configure-ai-btn');
    expect(screen.getAllByTestId('agents-configure-ai-btn')).toHaveLength(1);
    const connectBtn = screen.getByTestId('agents-connect-computer-btn');
    expect(connectBtn).toBeInTheDocument();

    // 2. Mobile Threads & devices sheet shows Devices section even with 0 paired devices
    fireEvent.click(screen.getByTestId('agents-mobile-threads-btn'));
    const devicesSection = await screen.findByTestId('agents-mobile-devices-section');
    expect(within(devicesSection).getByTestId('agents-mobile-manage-devices-btn')).toBeInTheDocument();
    fireEvent.click(within(devicesSection).getByTestId('agents-mobile-connect-computer-btn'));

    // 3. On Android, AcpDevicesPanel appears BEFORE Secret Drop inside the devices panel
    const panel = await screen.findByTestId('acp-secret-devices-panel');
    const devicesCard = within(panel).getByTestId('acp-devices-card');
    const secretCard = within(panel).getByTestId('acp-secret-drop-card');
    expect(
      devicesCard.compareDocumentPosition(secretCard) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();

    // Return to chat tab
    fireEvent.click(screen.getByTestId('agents-mobile-threads-btn'));
    fireEvent.click(screen.getByTestId('agents-mobile-tab-chat'));

    // 4. Opening model picker blurs active textarea, shows unconfigured hint, and sends real API modelId
    const composerInput = await screen.findByTestId('chat-composer-input');
    composerInput.focus();
    expect(document.activeElement).toBe(composerInput);

    const pickerBtn = screen.getByTestId('agents-model-picker-btn');
    fireEvent.click(pickerBtn);
    expect(document.activeElement).not.toBe(composerInput);

    const picker = await screen.findByTestId('agents-model-picker');
    expect(within(picker).getByTestId('agents-model-unconfigured-hint')).toBeInTheDocument();
    expect(within(picker).getByTestId('agents-model-configure-ai-btn')).toBeInTheDocument();
    expect(within(picker).getByTestId('agents-model-connect-computer-btn')).toBeInTheDocument();

    fireEvent.click(within(picker).getByText('GPT-5 mini'));
    expect(pickerBtn).toHaveTextContent('GPT-5 mini');

    fireEvent.change(composerInput, { target: { value: 'Podsumuj notatki zażółć' } });
    fireEvent.click(screen.getByTestId('chat-send'));
    await waitFor(() => expect(sendAgentMessage).toHaveBeenCalled());
    expect(sendAgentMessage).toHaveBeenLastCalledWith(
      expect.objectContaining({
        model: 'gpt-5-mini',
        message: 'Podsumuj notatki zażółć',
      }),
    );

    // 5. Typing an unlisted model ID in search offers 1-tap custom model selection
    fireEvent.click(pickerBtn);
    const reopened = await screen.findByTestId('agents-model-picker');
    fireEvent.change(within(reopened).getByTestId('agents-model-search'), {
      target: { value: 'deepseek-r1:14b-zażółć' },
    });
    const customBtn = within(reopened).getByTestId('agents-model-use-custom');
    fireEvent.click(customBtn);
    expect(pickerBtn).toHaveTextContent('deepseek-r1:14b-zażółć');

    fireEvent.change(composerInput, { target: { value: 'Test custom' } });
    fireEvent.click(screen.getByTestId('chat-send'));
    await waitFor(() =>
      expect(sendAgentMessage).toHaveBeenLastCalledWith(
        expect.objectContaining({ model: 'deepseek-r1:14b-zażółć' }),
      ),
    );
  });

  it('uses "To urządzenie" instead of "Ten komputer" in AcpTargetPicker on Android', () => {
    useAppStore.setState({ platform: 'android', language: 'pl' });
    render(
      <AcpTargetPicker
        devices={[
          {
            id: 'dev_pc',
            name: 'Stacja robocza',
            host: 'pc.local',
            url: 'http://192.168.1.42:8790',
            hasToken: true,
            tailnetTrusted: false,
            trustReason: '',
            deviceKind: 'computer',
            scopes: ['see', 'steer', 'start'],
            agents: ['claude'],
            pairedAt: '2026-12-18T10:00:00Z',
          },
        ]}
        selectedDeviceId={null}
        onSelectDevice={vi.fn()}
      />,
    );

    expect(screen.getByTestId('acp-target')).toHaveTextContent('To urządzenie');
    expect(screen.getByTestId('acp-target')).not.toHaveTextContent('Ten komputer');
  });

  it('clamps mobile model sheet max-height by Android IME inset and applies bottom-sheet styles on Android tablets', () => {
    const agentsCss = readStylesheet('views/AgentsView.css');
    expect(agentsCss).toContain(":root[data-android-native='true'] .agents-unified-model__popover");
    expect(agentsCss).toMatch(/max-height:[^;]*var\(--brulion-ime-bottom/);

    const settingsCss = readStylesheet('views/SettingsView.css');
    expect(settingsCss).toMatch(/\.ai-provider-seg \.b-segmented__item\s*\{[^}]*min-height:\s*44px/);
    expect(settingsCss).toMatch(/\.ai-model-preset\s*\{[^}]*min-height:\s*44px/);
  });
});
