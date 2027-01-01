import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  EPHEMERAL_PLUGIN_APPROVAL_EVENT,
  type PendingEphemeralApprovalDto,
} from '@/rpc';
import { App } from '@/App';
import { ShellExtensionApproval } from '@/shell/ShellExtensionApproval';
import { useAppStore } from '@/store/appStore';

interface MockTauriState {
  invoke: ReturnType<typeof vi.fn>;
  listeners: Map<string, Array<(event: { event: string; payload: unknown }) => void>>;
  emit: (eventName: string, payload: unknown) => void;
}

function installMockTauri(
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
): MockTauriState {
  const listeners = new Map<
    string,
    Array<(event: { event: string; payload: unknown }) => void>
  >();
  let nextCallbackId = 1;
  const callbacks = new Map<number, (payload: unknown) => void>();

  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') {
      const eventName = String(args.event ?? '');
      const cbId = Number(args.handler ?? 0);
      const cb = callbacks.get(cbId);
      if (cb) {
        const list = listeners.get(eventName) ?? [];
        list.push(cb as (event: { event: string; payload: unknown }) => void);
        listeners.set(eventName, list);
      }
      return cbId;
    }
    if (cmd === 'plugin:event|unlisten') {
      return undefined;
    }
    return handler(cmd, args);
  });

  window.__TAURI_INTERNALS__ = {
    invoke,
    transformCallback: (cb: (payload: unknown) => void) => {
      const id = nextCallbackId++;
      callbacks.set(id, cb);
      return id;
    },
    unregisterCallback: vi.fn(),
  };
  (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn(),
  };

  return {
    invoke,
    listeners,
    emit: (eventName: string, payload: unknown) => {
      for (const fn of listeners.get(eventName) ?? []) {
        fn({ event: eventName, payload });
      }
    },
  };
}

function samplePending(overrides: Partial<PendingEphemeralApprovalDto> = {}): PendingEphemeralApprovalDto {
  return {
    id: 'agent.notes-helper',
    title: 'Żółć gęślą — pomocnik',
    who: 'Claude',
    sha256: 'a1b2c3d4e5f678901234567890abcdef1234567890abcdef1234567890abcdef',
    byteLen: 12_800,
    sourceLang: 'blood',
    abiVersion: 2,
    permissions: ['write', 'app'],
    declaredCaps: ['write', 'app'],
    commands: [{ id: 'summarize', label: 'Podsumuj dziś' }],
    views: [{ id: 'dashboard', title: 'Panel sesji' }],
    contributions: ['statusbar', 'page.footer'],
    decorators: ['page.footer:wrap'],
    toolsetIds: ['reading'],
    seamKeys: ['importer:pocket-json'],
    middleware: ['tools/pre-execute'],
    ...overrides,
  };
}

afterEach(() => {
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('Plugin Kernel Stage 5: Ephemeral session plugin approval modal', () => {
  it('renders full ephemeral plugin metadata, permissions, declaredCaps, surface summary, and approves by SHA-256', async () => {
    const pending = samplePending();
    const tauri = installMockTauri((cmd, args) => {
      if (cmd === 'ext_vm_approve_ephemeral') {
        expect(args).toEqual({ id: pending.id, expectedSha256: pending.sha256 });
        return {
          ok: true,
          outcome: 'ok',
          id: pending.id,
          sha256: pending.sha256,
          generation: 1,
        };
      }
      return undefined;
    });

    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en' });
    useAppStore.getState().openEphemeralPluginApproval(pending);

    render(<ShellExtensionApproval />);

    const dialog = await screen.findByTestId('ext-approval');
    expect(dialog).toHaveAttribute('data-approval-kind', 'ephemeral');
    expect(within(dialog).getByText(/Żółć gęślą — pomocnik/)).toBeInTheDocument();
    expect(within(dialog).getByTestId('ext-ephemeral-who')).toHaveTextContent('Live · Claude');
    expect(within(dialog).getByTestId('ext-ephemeral-sha')).toHaveTextContent('a1b2c3d4e5f6');
    expect(within(dialog).getByTestId('ext-ephemeral-size')).toHaveTextContent('12.5 KB');
    expect(within(dialog).getByTestId('ext-ephemeral-lang')).toHaveTextContent('blood');
    expect(within(dialog).getByTestId('ext-ephemeral-abi')).toHaveTextContent('ABI v2');
    expect(within(dialog).getByTestId('ext-ephemeral-session-callout')).toHaveTextContent(
      /Session only/,
    );

    expect(within(dialog).getByTestId('ext-approval-perm-write')).toBeInTheDocument();
    expect(within(dialog).getByTestId('ext-approval-perm-app')).toBeInTheDocument();
    expect(within(dialog).getByTestId('ext-ephemeral-cap-write')).toBeInTheDocument();
    expect(within(dialog).getByTestId('ext-ephemeral-cap-app')).toBeInTheDocument();

    const summary = within(dialog).getByTestId('ext-ephemeral-summary');
    expect(within(summary).getByTestId('ext-ephemeral-cat-commands')).toHaveTextContent(
      'Podsumuj dziś (summarize)',
    );
    expect(within(summary).getByTestId('ext-ephemeral-cat-views')).toHaveTextContent(
      'Panel sesji (dashboard)',
    );
    expect(within(summary).getByTestId('ext-ephemeral-cat-slots')).toHaveTextContent('statusbar');
    expect(within(summary).getByTestId('ext-ephemeral-cat-decorators')).toHaveTextContent(
      'page.footer:wrap',
    );
    expect(within(summary).getByTestId('ext-ephemeral-cat-toolsets')).toHaveTextContent('reading');
    expect(within(summary).getByTestId('ext-ephemeral-cat-seams')).toHaveTextContent(
      'importer:pocket-json',
    );
    expect(within(summary).getByTestId('ext-ephemeral-cat-middleware')).toHaveTextContent(
      'tools/pre-execute',
    );

    fireEvent.click(within(dialog).getByTestId('ext-approval-run'));

    await waitFor(() => {
      expect(useAppStore.getState().extensionApprovalTarget).toBeNull();
    });
    expect(tauri.invoke).toHaveBeenCalledWith(
      'ext_vm_approve_ephemeral',
      { id: pending.id, expectedSha256: pending.sha256 },
      undefined,
    );
  });

  it('shows stale-hash banner on outcome=changed and refreshes pending SHA-256 before re-enabling approval', async () => {
    const initial = samplePending();
    const refreshed = samplePending({
      sha256: 'ffeeddccbbaa00112233445566778899aabbccddeeff00112233445566778899',
    });
    let approveAttempt = 0;

    installMockTauri((cmd, args) => {
      if (cmd === 'ext_vm_approve_ephemeral') {
        approveAttempt += 1;
        if (approveAttempt === 1) {
          return {
            ok: false,
            outcome: 'changed',
            id: initial.id,
            sha256: refreshed.sha256,
          };
        }
        expect(args).toEqual({ id: refreshed.id, expectedSha256: refreshed.sha256 });
        return {
          ok: true,
          outcome: 'ok',
          id: refreshed.id,
          sha256: refreshed.sha256,
          generation: 2,
        };
      }
      if (cmd === 'ext_vm_list') {
        return {
          available: true,
          vmVersion: 'wasmi',
          extensions: [],
          activeVaultPath: '/vault',
          pendingEphemeral: [refreshed],
        };
      }
      return undefined;
    });

    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en' });
    useAppStore.getState().openEphemeralPluginApproval(initial);

    render(<ShellExtensionApproval />);

    const dialog = await screen.findByTestId('ext-approval');
    fireEvent.click(within(dialog).getByTestId('ext-approval-run'));

    expect(await within(dialog).findByTestId('ext-approval-stale')).toBeInTheDocument();
    expect(within(dialog).getByTestId('ext-approval-run')).toBeDisabled();
    expect(useAppStore.getState().extensionApprovalTarget).not.toBeNull();

    fireEvent.click(within(dialog).getByTestId('ext-approval-refresh'));

    await waitFor(() => {
      expect(within(dialog).getByTestId('ext-ephemeral-sha')).toHaveTextContent('ffeeddccbbaa');
      expect(within(dialog).getByTestId('ext-approval-run')).not.toBeDisabled();
    });

    fireEvent.click(within(dialog).getByTestId('ext-approval-run'));
    await waitFor(() => {
      expect(useAppStore.getState().extensionApprovalTarget).toBeNull();
    });
    expect(approveAttempt).toBe(2);
  });

  it('calls ext_vm_reject_ephemeral and closes the dialog when clicking Reject', async () => {
    const pending = samplePending();
    const tauri = installMockTauri((cmd) => {
      if (cmd === 'ext_vm_reject_ephemeral') return true;
      return undefined;
    });

    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'en' });
    useAppStore.getState().openEphemeralPluginApproval(pending);

    render(<ShellExtensionApproval />);

    const dialog = await screen.findByTestId('ext-approval');
    fireEvent.click(within(dialog).getByTestId('ext-approval-cancel'));

    await waitFor(() => {
      expect(useAppStore.getState().extensionApprovalTarget).toBeNull();
    });
    expect(tauri.invoke).toHaveBeenCalledWith(
      'ext_vm_reject_ephemeral',
      { id: pending.id },
      undefined,
    );
  });

  it('preserves backward-compatible openExtensionApproval(id, path) as kind=vault', () => {
    useAppStore.getState().openExtensionApproval('hello-ext', 'Plugins/Hello.md');
    expect(useAppStore.getState().extensionApprovalTarget).toEqual({
      kind: 'vault',
      extensionId: 'hello-ext',
      path: 'Plugins/Hello.md',
    });
  });

  it('opens ephemeral approval modal on brulion://ephemeral-plugin-approval only when unlocked', async () => {
    const tauri = installMockTauri((cmd) => {
      if (cmd === 'ext_vm_list_timers') return { timers: [] };
      if (cmd === 'ext_vm_report_window') return 0;
      return undefined;
    });

    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    await waitFor(() => {
      expect(tauri.listeners.get(EPHEMERAL_PLUGIN_APPROVAL_EVENT)?.length ?? 0).toBeGreaterThan(0);
    });

    const pending = samplePending();

    // While locked: event must NOT open the approval modal.
    act(() => {
      useAppStore.setState({
        lockStatus: { ...useAppStore.getState().lockStatus, enabled: true, locked: true },
      });
    });
    await waitFor(() => {
      expect(useAppStore.getState().lockStatus.locked).toBe(true);
    });
    act(() => {
      tauri.emit(EPHEMERAL_PLUGIN_APPROVAL_EVENT, pending);
    });
    expect(useAppStore.getState().extensionApprovalTarget).toBeNull();

    // Once unlocked: event opens the ephemeral approval modal.
    act(() => {
      useAppStore.setState({
        lockStatus: { ...useAppStore.getState().lockStatus, enabled: false, locked: false },
      });
    });
    await waitFor(() => {
      expect(tauri.listeners.get(EPHEMERAL_PLUGIN_APPROVAL_EVENT)?.length ?? 0).toBeGreaterThan(0);
    });
    act(() => {
      tauri.emit(EPHEMERAL_PLUGIN_APPROVAL_EVENT, pending);
    });

    await waitFor(() => {
      expect(useAppStore.getState().extensionApprovalTarget).toEqual({
        kind: 'ephemeral',
        extensionId: pending.id,
        pending,
      });
    });
  });
});
