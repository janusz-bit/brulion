import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  DEFAULT_DESKTOP_SETTINGS,
  type BloodToolchainStatusDto,
  type PendingEphemeralApprovalDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { consoleSnippets, ExtensionsView } from './ExtensionsView';
import { SettingsView } from './SettingsView';

function installMockTauriInvoke(
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
) {
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') return 1;
    if (cmd === 'plugin:event|unlisten') return undefined;
    return handler(cmd, args);
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    transformCallback: vi.fn(() => 1),
    unregisterCallback: vi.fn(),
  };
  (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn(),
  };
  return invoke;
}

function samplePending(): PendingEphemeralApprovalDto {
  return {
    id: 'agent.scratch-writer',
    title: 'Sesyjny notatnik — ąćęłńóśźż',
    who: 'Codex',
    sha256: '1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef',
    byteLen: 4096,
    sourceLang: 'blood',
    abiVersion: 2,
    permissions: ['write'],
    declaredCaps: ['write'],
    commands: [{ id: 'log', label: 'Zapisz wpis' }],
    views: [],
    contributions: [],
    decorators: [],
    toolsetIds: [],
    seamKeys: [],
    middleware: [],
  };
}

afterEach(() => {
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('Plugin Kernel Stage 5: ExtensionsView ephemeral controls, Blood Scratch REPL & Settings', () => {
  it('provides Blood snippets instead of legacy Luau return #brulion.pages()', () => {
    const snippets = consoleSnippets('en');
    expect(snippets).toHaveLength(4);
    expect(snippets.map((s) => s.label)).toEqual([
      'brulion.today()',
      'brulion.pages()',
      'brulion.read("…")',
      'brulion.search("workout")',
    ]);
    for (const s of snippets) {
      expect(s.code).not.toContain('return #');
    }
  });

  it('renders pending ephemeral cards and active ephemeral badges with Export and Unload actions', async () => {
    const pending = samplePending();
    let pendingList = [pending];
    let activeLive = [
      {
        id: 'agent.live-counter',
        name: 'Licznik sesyjny',
        description: 'Ephemeral session counter',
        builtin: false,
        enabled: true,
        permissions: ['write'],
        commands: [{ id: 'bump', label: 'Podbij' }],
        views: [],
        errors: [],
        live: 'Claude',
        ephemeral: true,
        generation: 3,
        abiVersion: 2,
        sourceLang: 'blood',
      },
    ];

    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'ext_vm_list':
          return {
            available: true,
            vmVersion: 'wasmi ABI v2',
            extensions: activeLive,
            activeVaultPath: '/vault',
            pendingEphemeral: pendingList,
          };
        case 'ext_vm_reject_ephemeral':
          pendingList = pendingList.filter((item) => item.id !== args.id);
          return true;
        case 'ext_vm_export_ephemeral':
          return {
            ok: true,
            path: 'Plugins/Licznik sesyjny.md',
            sha256: 'deadbeef',
            requiresApproval: true,
          };
        case 'ext_vm_unload_live':
          activeLive = activeLive.filter((item) => item.id !== args.id);
          return true;
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en', platform: 'linux' });

    render(<ExtensionsView />);

    // Pending ephemeral card
    const pendingCard = await screen.findByTestId(`ext-ephemeral-pending-${pending.id}`);
    expect(within(pendingCard).getByText(pending.title)).toBeInTheDocument();
    expect(within(pendingCard).getByText('Live · Codex')).toBeInTheDocument();
    expect(within(pendingCard).getByText('Session only')).toBeInTheDocument();
    expect(within(pendingCard).getByText('ABI v2')).toBeInTheDocument();
    expect(within(pendingCard).getByText('1234567890ab')).toBeInTheDocument();

    // Clicking Review & approve opens the ephemeral approval modal in the store
    fireEvent.click(within(pendingCard).getByTestId(`ext-ephemeral-approve-${pending.id}`));
    expect(useAppStore.getState().extensionApprovalTarget).toEqual({
      kind: 'ephemeral',
      extensionId: pending.id,
      pending,
    });
    useAppStore.getState().closeExtensionApproval();

    // Clicking Discard rejects pending ephemeral plugin
    fireEvent.click(within(pendingCard).getByTestId(`ext-ephemeral-reject-${pending.id}`));
    await waitFor(() => {
      expect(screen.queryByTestId(`ext-ephemeral-pending-${pending.id}`)).toBeNull();
    });
    expect(invoke).toHaveBeenCalledWith(
      'ext_vm_reject_ephemeral',
      { id: pending.id },
      undefined,
    );

    // Active ephemeral plugin row shows Session only, gen #3, ABI v2, Export & Unload
    expect(screen.getByTestId('ext-ephemeral-badge-agent.live-counter')).toHaveTextContent(
      'Session only',
    );
    expect(screen.getByTestId('ext-gen-badge-agent.live-counter')).toHaveTextContent('gen #3');
    expect(screen.getByTestId('ext-abi-badge-agent.live-counter')).toHaveTextContent('ABI v2');

    fireEvent.click(screen.getByTestId('ext-live-export-agent.live-counter'));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'ext_vm_export_ephemeral',
        { id: 'agent.live-counter' },
        undefined,
      );
    });
    expect(
      useAppStore
        .getState()
        .toasts.some((toast) => toast.message.includes('Plugins/Licznik sesyjny.md')),
    ).toBe(true);

    fireEvent.click(screen.getByTestId('ext-live-remove-agent.live-counter'));
    await waitFor(() => {
      expect(screen.queryByTestId('ext-live-remove-agent.live-counter')).toBeNull();
    });
    expect(invoke).toHaveBeenCalledWith(
      'ext_vm_unload_live',
      { id: 'agent.live-counter' },
      undefined,
    );
  });

  it('shows Blood Scratch REPL status pill, honest unavailable notice, Read-only/Allow writes toggle, and Reset session', async () => {
    const bloodStatus: BloodToolchainStatusDto = {
      available: false,
      platform: 'linux',
      errorCode: 'blood_toolchain_unavailable',
      error: 'blood binary not found on PATH',
    };

    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'ext_vm_list':
          return {
            available: true,
            vmVersion: 'wasmi ABI v2',
            extensions: [],
            activeVaultPath: '/vault',
          };
        case 'ext_vm_blood_status':
          return bloodStatus;
        case 'ext_vm_eval_console':
          return {
            ok: false,
            status: 'blood_toolchain_unavailable',
            output: '',
            value: null,
            logs: [],
            elapsedMs: 1,
            mutatedPaths: [],
            error: `blood_toolchain_unavailable (allowWrite=${String(args.allowWrite)})`,
          };
        case 'ext_vm_blood_scratch_reset':
          return true;
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en', platform: 'linux' });

    render(<ExtensionsView />);

    fireEvent.click(screen.getByRole('tab', { name: 'Plugin console' }));
    const panel = await screen.findByTestId('luau-console-panel');

    await waitFor(() => {
      expect(within(panel).getByTestId('blood-toolchain-status')).toHaveTextContent(
        'Toolchain unavailable',
      );
      expect(within(panel).getByTestId('blood-toolchain-unavailable-notice')).toHaveTextContent(
        /blood_toolchain_unavailable/,
      );
    });

    // Read-only by default (aria-pressed="false")
    const writeToggle = within(panel).getByTestId('blood-scratch-write-toggle');
    expect(writeToggle).toHaveAttribute('aria-pressed', 'false');
    expect(writeToggle).toHaveTextContent('Read-only');

    // Run snippet with allowWrite=false
    fireEvent.click(within(panel).getByRole('button', { name: 'Run (Ctrl+Enter)' }));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'ext_vm_eval_console',
        { code: 'brulion.today()', allowWrite: false },
        undefined,
      );
    });
    expect(await within(panel).findByTestId('luau-console-history')).toBeInTheDocument();

    // Toggle Allow writes on (aria-pressed="true") and run again
    fireEvent.click(writeToggle);
    expect(writeToggle).toHaveAttribute('aria-pressed', 'true');
    expect(writeToggle).toHaveTextContent('Allow writes');

    fireEvent.click(within(panel).getByRole('button', { name: 'Run (Ctrl+Enter)' }));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'ext_vm_eval_console',
        { code: 'brulion.today()', allowWrite: true },
        undefined,
      );
    });

    // Reset session invokes ext_vm_blood_scratch_reset and clears history
    fireEvent.click(within(panel).getByTestId('blood-scratch-reset-btn'));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith('ext_vm_blood_scratch_reset', {}, undefined);
      expect(within(panel).queryByTestId('luau-console-history')).toBeNull();
    });
  });

  it('shows ready Blood version status pill when desktop Blood toolchain is detected', async () => {
    installMockTauriInvoke((cmd) => {
      if (cmd === 'ext_vm_list') {
        return { available: true, vmVersion: 'wasmi ABI v2', extensions: [], activeVaultPath: '/vault' };
      }
      if (cmd === 'ext_vm_blood_status') {
        return {
          available: true,
          platform: 'linux',
          bloodPath: '/usr/local/bin/blood',
          bloodVersion: '0.0.28',
          wasmLdPath: '/usr/bin/wasm-ld',
        };
      }
      return undefined;
    });

    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en', platform: 'linux' });

    render(<ExtensionsView />);
    fireEvent.click(screen.getByRole('tab', { name: 'Plugin console' }));
    const panel = await screen.findByTestId('luau-console-panel');

    await waitFor(() => {
      expect(within(panel).getByTestId('blood-toolchain-status')).toHaveTextContent('Blood 0.0.28');
      expect(within(panel).queryByTestId('blood-toolchain-unavailable-notice')).toBeNull();
    });
  });

  it('renders Blood toolchain path input in Settings → Extensions only on desktop and persists via desktop_save_settings', async () => {
    const savedPatches: Array<Record<string, unknown>> = [];
    installMockTauriInvoke((cmd, args) => {
      if (cmd === 'desktop_get_settings') {
        return { ...DEFAULT_DESKTOP_SETTINGS, bloodToolchainPath: '/opt/blood/bin/blood' };
      }
      if (cmd === 'desktop_save_settings') {
        const patch = (args.patch ?? {}) as Record<string, unknown>;
        savedPatches.push(patch);
        return {
          ...DEFAULT_DESKTOP_SETTINGS,
          bloodToolchainPath: String(patch.bloodToolchainPath ?? ''),
        };
      }
      return undefined;
    });

    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({
      language: 'en',
      platform: 'linux',
      preferredSettingsSection: 'extensions',
      desktopSettings: { ...DEFAULT_DESKTOP_SETTINGS, bloodToolchainPath: '/opt/blood/bin/blood' },
    });

    const { unmount } = render(<SettingsView />);

    const input = (await screen.findByTestId(
      'settings-blood-toolchain-input',
    )) as HTMLInputElement;
    expect(input.value).toBe('/opt/blood/bin/blood');

    fireEvent.change(input, { target: { value: '  /home/user/.local/blood/blood  ' } });
    fireEvent.click(screen.getByTestId('settings-blood-toolchain-save'));

    await waitFor(() => {
      expect(savedPatches).toContainEqual({
        bloodToolchainPath: '/home/user/.local/blood/blood',
      });
    });

    unmount();

    // On web platform: desktop-only Blood toolchain path input must NOT be rendered.
    await act(async () => {
      useAppStore.setState({ platform: 'web', preferredSettingsSection: 'extensions' });
    });
    render(<SettingsView />);
    await screen.findByTestId('settings-extensions-section');
    expect(screen.queryByTestId('settings-blood-toolchain-row')).toBeNull();
  });
});
