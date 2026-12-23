import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { ShellExtensionSettings } from '@/shell/ShellExtensionSettings';
import { useAppStore } from '@/store/appStore';
import { ExtensionsView } from '@/views/ExtensionsView';

/** Keys the old dialog offered that no plugin reads (`brulion.setting`). */
const KEYS_NO_PLUGIN_READS = [
  'weightUnit',
  'restSeconds',
  'trackRpe',
  'workoutFolder',
  'showStreaks',
  'weeklyTarget',
  'dailyNewLimit',
  'targetRetention',
  'showTimer',
  'contextNotes',
  'confirmEdits',
];

type Calls = Array<{ method: string; params: unknown }>;

/** The mock backend, recording calls; `refuse` makes `extensions.setSetting` fail as the
 * backend refuses a value. */
function recordingTransport(calls: Calls, refuse?: string): RpcTransport {
  const base = createMockTransport();
  return {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });
      if (refuse && method === 'extensions.setSetting') {
        throw new RpcCallError(refuse, 'invalid_params');
      }
      return base.call(method, params);
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

async function bootstrapWith(transport: RpcTransport) {
  await useAppStore.getState().bootstrap(new BrulionClient(transport));
  useAppStore.setState({ extensionSettingsTarget: null, extensionApprovalTarget: null });
}

afterEach(() => {
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('ShellExtensionSettings: the rows its plugin reads', () => {
  let calls: Calls;

  beforeEach(async () => {
    calls = [];
    await bootstrapWith(recordingTransport(calls));
  });

  it('shows the gym’s declared rest and unit, none of the keys no plugin reads, and saves to them', async () => {
    useAppStore.getState().openExtensionSettings('silownia', 'Siłownia');
    render(<ShellExtensionSettings />);

    const dialog = await screen.findByTestId('ext-settings-dialog');
    await waitFor(() => expect(within(dialog).getByTestId('ext-setting-rest')).toBeInTheDocument());
    expect(within(dialog).getByTestId('ext-setting-unit-kg')).toBeInTheDocument();
    for (const key of KEYS_NO_PLUGIN_READS) {
      expect(within(dialog).queryByTestId(`ext-setting-${key}`)).toBeNull();
    }

    fireEvent.click(within(dialog).getByTestId('ext-setting-unit-lb'));
    await waitFor(() =>
      expect(calls).toContainEqual({
        method: 'extensions.setSetting',
        params: { extensionId: 'silownia', key: 'unit', value: 'lb' },
      }),
    );
    expect(screen.queryByTestId('ext-settings-error')).toBeNull();

    // Opened again, the dialog reads the value back from the backend.
    useAppStore.getState().closeExtensionSettings();
    useAppStore.getState().openExtensionSettings('silownia', 'Siłownia');
    await waitFor(() =>
      expect(screen.getByTestId('ext-setting-unit-lb')).toHaveAttribute('aria-selected', 'true'),
    );
  });

  it('says why an extension’s settings cannot be served instead of claiming it has none', async () => {
    useAppStore.getState().openExtensionSettings('qa-live', 'qa-live');
    render(<ShellExtensionSettings />);

    const error = await screen.findByTestId('ext-settings-error');
    expect(error).toHaveAttribute('role', 'alert');
    expect(error).toHaveTextContent('not those of “qa-live”');
    expect(screen.queryByTestId('ext-settings-empty')).toBeNull();
    expect(screen.queryByTestId('ext-settings-defaults')).toBeNull();
  });

  it('shows the empty state for a built-in that declares no settings', async () => {
    useAppStore.getState().openExtensionSettings('nawyki', 'Nawyki');
    render(<ShellExtensionSettings />);
    expect(await screen.findByTestId('ext-settings-empty')).toBeInTheDocument();
    expect(screen.queryByTestId('ext-settings-error')).toBeNull();
  });
});

describe('ShellExtensionSettings: a refused value', () => {
  it('shows the backend’s reason and puts the stored value back', async () => {
    const calls: Calls = [];
    await bootstrapWith(
      recordingTransport(calls, 'Rest between sets: enter a number from 1 to 600.'),
    );
    useAppStore.getState().openExtensionSettings('silownia', 'Siłownia');
    render(<ShellExtensionSettings />);

    const input = (await screen.findByTestId('ext-setting-rest')) as HTMLInputElement;
    expect(input.value).toBe('120');
    fireEvent.change(input, { target: { value: '9000' } });

    const error = await screen.findByTestId('ext-settings-error');
    expect(error).toHaveTextContent('Rest between sets: enter a number from 1 to 600.');
    await waitFor(() =>
      expect((screen.getByTestId('ext-setting-rest') as HTMLInputElement).value).toBe('120'),
    );
  });
});

function installMockTauriInvoke(handler: (cmd: string) => unknown) {
  let cbId = 1;
  window.__TAURI_INTERNALS__ = {
    invoke: vi.fn(async (cmd: string) => (cmd === 'plugin:event|listen' ? cbId++ : handler(cmd))),
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => cbId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
}

describe('ExtensionsView: extensions without approval or settings to offer', () => {
  it('gives a live-loaded extension no Approve and no settings button, a notebook one Approve', async () => {
    installMockTauriInvoke((cmd) =>
      cmd === 'ext_vm_list'
        ? {
            available: true,
            vmVersion: 'Luau 0.748',
            activeVaultPath: '/vault',
            extensions: [
              {
                // `brulion-cli app load qa-live …`: no notebook page behind it.
                id: 'qa-live',
                name: 'qa-live',
                description: 'Live extension (IPC)',
                builtin: false,
                enabled: true,
                state: 'running',
                permissions: [],
                commands: [],
                views: [],
                errors: [],
                live: 'Claude',
              },
              {
                id: 'page:Rozszerzenia/Notatnik.md',
                name: 'Notatnik',
                description: 'Rozszerzenie ze strony notesu (Luau)',
                builtin: false,
                enabled: false,
                state: 'approval',
                path: 'Rozszerzenia/Notatnik.md',
                permissions: [],
                commands: [],
                views: [],
                errors: [],
              },
            ],
          }
        : undefined,
    );
    await bootstrapWith(recordingTransport([]));
    render(<ExtensionsView />);

    await waitFor(() => expect(screen.getByText('qa-live')).toBeInTheDocument());
    expect(screen.queryByTestId('ext-approve-btn-qa-live')).toBeNull();
    expect(screen.queryByTestId('ext-settings-btn-qa-live')).toBeNull();

    expect(
      screen.getByTestId('ext-approve-btn-page:Rozszerzenia/Notatnik.md'),
    ).toBeInTheDocument();
    expect(screen.queryByTestId('ext-settings-btn-page:Rozszerzenia/Notatnik.md')).toBeNull();

    // A built-in keeps the button to its declared settings.
    expect(screen.getByTestId('ext-settings-btn-ext-gym')).toBeInTheDocument();
  });
});
