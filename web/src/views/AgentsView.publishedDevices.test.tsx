// A phone's own threads on the desktop: the phone publishes them to a computer it is paired with
// (POST devices/publish), and the Agents view lists them under that phone — reached through this
// computer's own agent sharing or through another paired computer — and follows them live.
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type DevicePublishStatusDto,
  type PlatformKind,
  type RemoteHostStateDto,
  type RemoteThreadSnapshotDto,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

const PHONE_ID = 'self~dev_phone';
const THREAD_PATH = 'AI/thread--zakupy.md';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

function createPlatformTransport(platform: PlatformKind): RpcTransport {
  const base = createMockTransport();
  return {
    kind: 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return { ...(res as RpcResult<'app.bootstrap'>), platform } as RpcResult<M>;
      }
      if (method === 'agents.list') {
        return { ...(res as RpcResult<'agents.list'>), devices: [] } as RpcResult<M>;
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
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
  return { invoke };
}

const NO_TAILSCALE = {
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

function nativeStub(cmd: string): unknown {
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
    case 'acp_devices_manage':
      return { ok: true, action: 'status', tailscale: NO_TAILSCALE, devices: [], notebookOffers: [] };
    default:
      return {};
  }
}

/** The phone as this computer's own agent sharing lists it, with one thread in `state`. */
function publishedPhone(
  state: 'running' | 'asking',
  overrides: Partial<RemoteHostStateDto> = {},
): RemoteHostStateDto {
  return {
    deviceId: PHONE_ID,
    name: 'Pixel Żanety',
    host: '127.0.0.1',
    url: '',
    online: true,
    appAvailable: true,
    features: ['chats'],
    revision: state === 'running' ? 12 : 13,
    chats: [
      {
        path: THREAD_PATH,
        name: 'Zakupy na święta — żółć',
        partner: '',
        partnerName: 'Assistant',
        state,
        status: state === 'running' ? 'Pisze listę' : '',
        question: state === 'asking' ? 'Dopisać masło?' : '',
        failure: '',
        project: '',
        worktree: '',
        branch: '',
        messages: 3,
        waiting: 0,
        held: false,
        ended: '',
        changed: 0,
      },
    ],
    agents: [{ id: '', name: 'Assistant', running: state === 'running' ? 1 : 0 }],
    projects: [],
    viaDeviceId: 'self',
    viaName: '',
    kind: 'phone',
    connection: 'online',
    lastSeen: new Date().toISOString(),
    canSteer: true,
    canStart: true,
    ...overrides,
  };
}

async function openAgentsViewDesktop() {
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Agenci' }),
  );
  // (The view is loaded on demand: the first test of the file waits for its chunk.)
  return screen.findByTestId('agents-view', {}, { timeout: 20_000 });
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

describe('AgentsView: threads a phone publishes to this computer', () => {
  it('lists a published phone with its threads although no computer is paired here, and follows them as they change', async () => {
    let phone = publishedPhone('running');
    const harness = installMockTauriHarness((cmd) => {
      if (cmd === 'acp_remote_overview') {
        return { devices: [phone] };
      }
      return nativeStub(cmd);
    });

    render(<App client={new BrulionClient(createPlatformTransport('linux'))} />);
    const agents = await openAgentsViewDesktop();
    const devicesSection = within(agents).getByTestId('agents-section-devices');

    // The phone is a device of its own: its name, that it is online, how it is reached.
    const row = await within(devicesSection).findByTestId(`agents-device-${PHONE_ID}`);
    expect(row).toHaveTextContent('Pixel Żanety');
    expect(row).toHaveTextContent(/online/i);
    expect(row.tagName).toBe('DIV'); // listed, not chosen as a place to run this computer's agents
    expect(within(devicesSection).getByTestId(`agents-published-via-${PHONE_ID}`)).toHaveTextContent(
      'Publikuje swoje wątki przez ten komputer',
    );

    // Its thread, running there.
    const threads = within(devicesSection).getByTestId(`agents-remote-threads-${PHONE_ID}`);
    const threadRow = within(threads).getByTestId(`agents-remote-thread-${PHONE_ID}-0`);
    expect(threadRow).toHaveTextContent('Zakupy na święta — żółć');
    expect(within(threadRow).queryByText('Czeka na Ciebie')).not.toBeInTheDocument();
    expect(
      within(devicesSection).getByTestId(`agents-remote-new-${PHONE_ID}`),
    ).toBeInTheDocument();

    // The phone's agent asks something: the phone publishes that, and the list shows it at the
    // next look at the devices — nothing to reload.
    const looksBefore = harness.invoke.mock.calls.filter(([cmd]) => cmd === 'acp_remote_overview')
      .length;
    phone = publishedPhone('asking');
    fireEvent.click(within(devicesSection).getByTestId('agents-refresh-devices-btn'));
    await waitFor(() => {
      expect(
        within(
          within(devicesSection).getByTestId(`agents-remote-thread-${PHONE_ID}-0`),
        ).getByText('Czeka na Ciebie'),
      ).toBeInTheDocument();
    });
    expect(
      harness.invoke.mock.calls.filter(([cmd]) => cmd === 'acp_remote_overview').length,
    ).toBeGreaterThan(looksBefore);
  });

  it('leaves the phone’s thread for the one of this computer that gets a note’s passage', async () => {
    installMockTauriHarness((cmd) => {
      if (cmd === 'acp_remote_overview') return { devices: [publishedPhone('running')] };
      if (cmd === 'acp_remote_thread_read') return new Promise(() => {});
      return nativeStub(cmd);
    });
    render(<App client={new BrulionClient(createPlatformTransport('linux'))} />);
    const agents = await openAgentsViewDesktop();
    fireEvent.click(
      await within(agents).findByTestId(`agents-remote-thread-${PHONE_ID}-0`),
    );
    expect(within(agents).getByTestId('remote-thread-composer')).toBeInTheDocument();

    // "Ask AI" on a note in the split pane beside this view.
    act(() => useAppStore.getState().setPendingAgentPrompt('Zapytaj o żywopłot'));
    await waitFor(() =>
      expect(within(agents).getByTestId('chat-composer-input')).toHaveValue('Zapytaj o żywopłot'),
    );
    expect(within(agents).queryByTestId('remote-thread-composer')).not.toBeInTheDocument();
  });

  it('keeps looking at the published devices on its own every few seconds', async () => {
    let phone: RemoteHostStateDto | null = null;
    const intervals = vi.spyOn(window, 'setInterval');
    const harness = installMockTauriHarness((cmd) => {
      if (cmd === 'acp_remote_overview') {
        return { devices: phone ? [phone] : [] };
      }
      return nativeStub(cmd);
    });

    render(<App client={new BrulionClient(createPlatformTransport('linux'))} />);
    const agents = await openAgentsViewDesktop();
    const devicesSection = within(agents).getByTestId('agents-section-devices');
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith('acp_remote_overview', {}, undefined);
    });
    expect(devicesSection).toHaveTextContent('Brak połączonych urządzeń.');

    // A phone starts publishing while the view is open: the view's own timer (every 8 s) brings
    // it, with nobody pressing anything.
    phone = publishedPhone('running');
    const tick = intervals.mock.calls.filter(([, ms]) => ms === 8000).at(-1)?.[0] as
      | (() => void)
      | undefined;
    expect(tick).toBeTypeOf('function');
    await act(async () => {
      tick?.();
    });
    await within(devicesSection).findByTestId(`agents-device-${PHONE_ID}`);
    expect(devicesSection).not.toHaveTextContent('Brak połączonych urządzeń.');
  });

  it('opens a published thread, follows it live through its host and steers it from here', async () => {
    const phone = publishedPhone('running');
    let reads = 0;
    let overviewDone = 0;
    let releaseSecondPoll!: () => void;
    const secondPollGate = new Promise<void>((resolve) => {
      releaseSecondPoll = resolve;
    });
    let releaseExtraPolls!: () => void;
    const extraPollsGate = new Promise<void>((resolve) => {
      releaseExtraPolls = resolve;
    });
    let markSecondPollStarted!: () => void;
    const secondPollStarted = new Promise<void>((resolve) => {
      markSecondPollStarted = resolve;
    });
    const snapshot = (partial: string): RemoteThreadSnapshotDto => ({
      deviceId: PHONE_ID,
      path: THREAD_PATH,
      revision: 12 + reads,
      chat: phone.chats[0],
      detail: {
        path: THREAD_PATH,
        state: 'running',
        status: 'Pisze listę',
        partial,
        partialCut: false,
        thoughts: '',
        failure: '',
        tools: [],
        plan: [],
        waiting: [],
        held: false,
        options: [],
        messages: 3,
      },
      messages: [
        { id: 'm1', role: 'user', text: 'Zrób listę zakupów na święta', timestamp: '10:15' },
      ],
      pageLoaded: true,
    });
    const harness = installMockTauriHarness(async (cmd, args) => {
      if (cmd === 'acp_remote_overview') {
        // (As over the real bridge: new objects with every answer.)
        overviewDone += 1;
        return { devices: [structuredClone(phone)] };
      }
      if (cmd === 'acp_remote_thread_read') {
        reads += 1;
        if (reads === 2 && typeof args.waitSecs === 'number' && args.waitSecs > 0) {
          // The host's long poll: answered deterministically when the phone publishes its next words.
          markSecondPollStarted();
          await secondPollGate;
        } else if (reads > 2 && typeof args.waitSecs === 'number' && args.waitSecs > 0) {
          await extraPollsGate;
        }
        return snapshot(reads === 1 ? 'Mąka, jajka' : 'Mąka, jajka, masło i drożdże');
      }
      if (cmd === 'acp_remote_thread_send') {
        return { ok: true, path: THREAD_PATH };
      }
      return nativeStub(cmd);
    });

    try {
      render(<App client={new BrulionClient(createPlatformTransport('linux'))} />);
      const agents = await openAgentsViewDesktop();
      const devicesSection = within(agents).getByTestId('agents-section-devices');
      fireEvent.click(await within(devicesSection).findByTestId(`agents-remote-thread-${PHONE_ID}-0`));

      // What the phone has of the conversation, and what its agent writes right now.
      expect(await within(agents).findByText('Zrób listę zakupów na święta')).toBeInTheDocument();
      await waitFor(() => {
        expect(agents).toHaveTextContent('Mąka, jajka');
      });
      await secondPollStarted;
      await act(async () => {
        releaseSecondPoll();
      });
      await waitFor(() => {
        expect(agents).toHaveTextContent('Mąka, jajka, masło i drożdże');
      });
      // It was asked of the phone through its host, the published device named in the id, and
      // followed with a long poll from the revision last seen.
      const readCalls = harness.invoke.mock.calls.filter(([cmd]) => cmd === 'acp_remote_thread_read');
      expect(readCalls.every(([, args]) => (args as { deviceId: string }).deviceId === PHONE_ID)).toBe(
        true,
      );
      expect(
        readCalls.some(([, args]) => {
          const a = args as { since?: number; waitSecs?: number };
          return typeof a.since === 'number' && a.since >= 12 && (a.waitSecs ?? 0) > 0;
        }),
      ).toBe(true);
      // The overview watches that conversation, so the phone publishes its details.
      await waitFor(() => {
        expect(harness.invoke).toHaveBeenCalledWith(
          'acp_remote_overview',
          { watchDeviceId: PHONE_ID, watchPath: THREAD_PATH },
          undefined,
        );
      });

      // The devices are looked at again (as every 8 s): the open thread goes on as it is — its
      // transcript is not cleared and read anew with each look.
      const pageReads = () =>
        harness.invoke.mock.calls.filter(
          ([cmd, args]) =>
            cmd === 'acp_remote_thread_read' && (args as { includePage?: boolean }).includePage,
        ).length;
      expect(pageReads()).toBe(1);
      const looksBefore = overviewDone;
      fireEvent.click(within(devicesSection).getByTestId('agents-refresh-devices-btn'));
      await waitFor(() => expect(overviewDone).toBeGreaterThan(looksBefore));
      await act(async () => {
        for (let i = 0; i < 6; i += 1) {
          await new Promise<void>((resolve) => queueMicrotask(resolve));
        }
      });
      expect(pageReads()).toBe(1);
      expect(within(agents).getByText('Zrób listę zakupów na święta')).toBeInTheDocument();

      // A message written here goes to the phone (the host hands it to the phone's inbox).
      const composer = within(agents).getByTestId('remote-composer-input');
      expect(composer).toHaveAttribute('placeholder', expect.stringContaining('Pixel Żanety'));
      fireEvent.change(composer, { target: { value: 'Dopisz jeszcze mak' } });
      fireEvent.keyDown(composer, { key: 'Enter' });
      await waitFor(() => {
        const sent = harness.invoke.mock.calls.find(([cmd]) => cmd === 'acp_remote_thread_send');
        expect(sent?.[1]).toMatchObject({
          deviceId: PHONE_ID,
          path: THREAD_PATH,
          text: 'Dopisz jeszcze mak',
        });
      });
    } finally {
      releaseSecondPoll();
      releaseExtraPolls();
    }
  });

  it('says how a phone that is asleep or reached through another computer is connected, and offers no new thread where it may not start one', async () => {
    const lastSeen = new Date();
    lastSeen.setHours(9, 5, 0, 0);
    const asleep = publishedPhone('asking', {
      deviceId: 'dev_nixos~dev_phone',
      viaDeviceId: 'dev_nixos',
      viaName: 'nixos',
      connection: 'asleep',
      lastSeen: lastSeen.toISOString(),
      canStart: false,
    });
    installMockTauriHarness((cmd) => {
      if (cmd === 'acp_remote_overview') {
        return { devices: [asleep] };
      }
      return nativeStub(cmd);
    });

    render(<App client={new BrulionClient(createPlatformTransport('linux'))} />);
    const agents = await openAgentsViewDesktop();
    const devicesSection = within(agents).getByTestId('agents-section-devices');
    const row = await within(devicesSection).findByTestId('agents-device-dev_nixos~dev_phone');
    expect(row).toHaveTextContent('uśpione');
    const note = within(devicesSection).getByTestId('agents-published-via-dev_nixos~dev_phone');
    expect(note).toHaveTextContent('Publikuje swoje wątki przez nixos');
    expect(note).toHaveTextContent(/ostatnio widziane 0?9:05/);
    // Its threads as last published, the question it waits with among them.
    expect(
      within(devicesSection).getByTestId('agents-remote-thread-dev_nixos~dev_phone-0'),
    ).toHaveTextContent('Czeka na Ciebie');
    expect(
      within(devicesSection).queryByTestId('agents-remote-new-dev_nixos~dev_phone'),
    ).not.toBeInTheDocument();
  });
});

describe('AgentsView: a phone says where it publishes its own threads', () => {
  it('shows per paired computer how publishing this device\'s threads goes', async () => {
    const status: DevicePublishStatusDto = {
      enabled: true,
      kind: 'phone',
      links: [
        { deviceId: 'dev_nixos', name: 'nixos', state: 'publishing', watched: 1 },
        {
          deviceId: 'dev_old',
          name: 'stary',
          state: 'unpaired',
          watched: 0,
          error: 'This device is not paired (any more)',
        },
      ],
    };
    const paired = (id: string, name: string) => ({
      id,
      name,
      host: `${name}.local`,
      url: `http://${name}.local:8790`,
      hasToken: true,
      tailnetTrusted: false,
      trustReason: '',
      deviceKind: 'computer',
      scopes: ['see', 'steer', 'start'],
      agents: [],
      pairedAt: '2026-12-15T10:00:00Z',
    });
    installMockTauriHarness((cmd) => {
      if (cmd === 'acp_devices_manage') {
        return {
          ok: true,
          action: 'status',
          tailscale: NO_TAILSCALE,
          devices: [paired('dev_nixos', 'nixos'), paired('dev_old', 'stary')],
          notebookOffers: [],
        };
      }
      if (cmd === 'acp_device_publish_status') {
        return status;
      }
      if (cmd === 'acp_remote_overview') {
        return { devices: [] };
      }
      return nativeStub(cmd);
    });

    render(<App client={new BrulionClient(createPlatformTransport('android'))} />);
    const agents = await openAgentsViewDesktop();
    fireEvent.click(within(agents).getByTestId('agents-manage-devices-btn'));
    const devicesCard = await within(agents).findByTestId('acp-devices-card');

    const publishing = await within(devicesCard).findByTestId('acp-device-publish-dev_nixos');
    expect(publishing).toHaveAttribute('data-publish-state', 'publishing');
    expect(publishing).toHaveTextContent('Wątki tego urządzenia są tam publikowane');
    const refused = within(devicesCard).getByTestId('acp-device-publish-dev_old');
    expect(refused).toHaveAttribute('data-publish-state', 'unpaired');
    expect(refused).toHaveTextContent('Ten komputer nie przyjmuje już tego urządzenia');
  });
});
