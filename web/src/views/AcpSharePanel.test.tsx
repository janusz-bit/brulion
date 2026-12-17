import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useAppStore } from '@/store/appStore';
import { AcpSharePanel } from './AcpSharePanel';

interface ShareMockState {
  running: boolean;
  state: 'stopped' | 'running' | 'error';
  port: number;
  lanUrl: string;
  tailscaleUrl?: string;
  tailscaleAvailable: boolean;
  useTailscale: boolean;
  trustTailnet: boolean;
  cliAvailable: boolean;
  pairingCode?: string;
  pairingUri?: string;
  pairingExpiresAtMs?: number;
  pairingQrSvg?: string;
  pairedClients: Array<{ id: string; name: string; lastUsed: string; scopes: string[] }>;
  error?: string;
}

function installTauriShareHarness(
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
) {
  let nextCbId = 1;
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    return handler(cmd, args);
  });

  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => nextCbId++),
    unregisterCallback: vi.fn(),
  };

  return { invoke };
}

function makeShareState(overrides: Partial<ShareMockState> = {}): ShareMockState {
  const port = overrides.port ?? 8790;
  const tailscaleAvailable = overrides.tailscaleAvailable ?? true;
  return {
    running: false,
    state: 'stopped',
    port,
    lanUrl: `http://192.168.1.42:${port}`,
    tailscaleUrl: tailscaleAvailable ? `http://nixos.tail1ea20e.ts.net:${port}` : undefined,
    tailscaleAvailable,
    useTailscale: false,
    trustTailnet: true,
    cliAvailable: true,
    pairedClients: [],
    ...overrides,
  };
}

beforeEach(() => {
  window.localStorage.clear();
  useAppStore.setState({ platform: 'linux', language: 'en' });
});

afterEach(() => {
  delete window.__TAURI_INTERNALS__;
  vi.restoreAllMocks();
});

describe('AcpSharePanel', () => {
  it('persists Tailscale and Trust toggles via acp_share_configure when stopped and keeps them across remount', async () => {
    let persisted = makeShareState({
      running: false,
      tailscaleAvailable: true,
      useTailscale: false,
      trustTailnet: true,
    });

    const harness = installTauriShareHarness((cmd, args) => {
      if (cmd === 'acp_share_status') {
        return { ...persisted };
      }
      if (cmd === 'acp_share_configure') {
        const nextPort = typeof args.port === 'number' ? args.port : persisted.port;
        persisted = makeShareState({
          running: persisted.running,
          state: persisted.state,
          tailscaleAvailable: persisted.tailscaleAvailable,
          port: nextPort,
          useTailscale:
            typeof args.useTailscale === 'boolean' ? args.useTailscale : persisted.useTailscale,
          trustTailnet:
            typeof args.trustTailnet === 'boolean' ? args.trustTailnet : persisted.trustTailnet,
        });
        return { ...persisted };
      }
      return {};
    });

    const first = render(<AcpSharePanel />);

    const tsSwitch = await screen.findByTestId('acp-share-tailscale');
    await waitFor(() => {
      expect(tsSwitch).not.toBeDisabled();
    });
    expect(tsSwitch).toHaveAttribute('aria-checked', 'false');

    // Enable Tailscale while stopped -> persists immediately via acp_share_configure.
    fireEvent.click(tsSwitch);
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_share_configure',
        expect.objectContaining({ port: 8790, useTailscale: true, trustTailnet: true }),
        undefined,
      );
    });
    expect(tsSwitch).toHaveAttribute('aria-checked', 'true');
    const trustSwitch = screen.getByTestId('acp-share-trust-tailnet');
    expect(trustSwitch).not.toBeDisabled();
    expect(trustSwitch).toHaveAttribute('aria-checked', 'true');
    expect(screen.getByTestId('acp-share-address')).toHaveTextContent(
      'http://nixos.tail1ea20e.ts.net:8790',
    );

    // Disable Trust tailnet while stopped -> persists immediately via acp_share_configure.
    fireEvent.click(trustSwitch);
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_share_configure',
        expect.objectContaining({ port: 8790, useTailscale: true, trustTailnet: false }),
        undefined,
      );
    });
    expect(trustSwitch).toHaveAttribute('aria-checked', 'false');

    // Unmount and remount (closing and reopening Settings) -> toggles must NOT revert!
    first.unmount();
    render(<AcpSharePanel />);

    await waitFor(() => {
      expect(screen.getByTestId('acp-share-tailscale')).toHaveAttribute('aria-checked', 'true');
    });
    expect(screen.getByTestId('acp-share-trust-tailnet')).toHaveAttribute('aria-checked', 'false');
    expect(screen.getByTestId('acp-share-address')).toHaveTextContent(
      'http://nixos.tail1ea20e.ts.net:8790',
    );
  });

  it('restarts sharing live via acp_share_start when toggling Tailscale or Trust while running', async () => {
    let current = makeShareState({
      running: true,
      state: 'running',
      port: 8790,
      tailscaleAvailable: true,
      useTailscale: false,
      trustTailnet: true,
      pairingCode: 'ABCD-EFGH',
      pairingUri: 'brulion://pair?url=http%3A%2F%2F192.168.1.42%3A8790&code=ABCD-EFGH',
      pairingExpiresAtMs: Date.now() + 300_000,
    });

    const harness = installTauriShareHarness((cmd, args) => {
      if (cmd === 'acp_share_status') {
        return { ...current };
      }
      if (cmd === 'acp_share_start') {
        const nextPort = typeof args.port === 'number' ? args.port : current.port;
        const nextTs =
          typeof args.useTailscale === 'boolean' ? args.useTailscale : current.useTailscale;
        const nextTrust =
          typeof args.trustTailnet === 'boolean' ? args.trustTailnet : current.trustTailnet;
        const effectiveUrl = nextTs
          ? `http://nixos.tail1ea20e.ts.net:${nextPort}`
          : `http://192.168.1.42:${nextPort}`;
        current = makeShareState({
          ...current,
          running: true,
          state: 'running',
          port: nextPort,
          useTailscale: nextTs,
          trustTailnet: nextTrust,
          pairingUri: `brulion://pair?url=${encodeURIComponent(effectiveUrl)}&code=ABCD-EFGH`,
        });
        return { ...current };
      }
      return {};
    });

    render(<AcpSharePanel />);

    await waitFor(() => {
      expect(screen.getByTestId('acp-share-status')).toHaveAttribute('data-state', 'sharing');
    });
    expect(screen.getByTestId('acp-share-address')).toHaveTextContent('http://192.168.1.42:8790');

    // Toggle Tailscale ON while running -> live restart via acp_share_start!
    fireEvent.click(screen.getByTestId('acp-share-tailscale'));
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_share_start',
        expect.objectContaining({ port: 8790, useTailscale: true, trustTailnet: true }),
        undefined,
      );
    });
    await waitFor(() => {
      expect(screen.getByTestId('acp-share-status')).toHaveAttribute('data-state', 'tailscale');
    });
    expect(screen.getByTestId('acp-share-address')).toHaveTextContent(
      'http://nixos.tail1ea20e.ts.net:8790',
    );
    expect(screen.getByTestId('acp-share-pair-uri')).toHaveTextContent(
      'brulion://pair?url=http%3A%2F%2Fnixos.tail1ea20e.ts.net%3A8790&code=ABCD-EFGH',
    );

    // Toggle Trust OFF while running -> live restart with trustTailnet: false!
    fireEvent.click(screen.getByTestId('acp-share-trust-tailnet'));
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_share_start',
        expect.objectContaining({ port: 8790, useTailscale: true, trustTailnet: false }),
        undefined,
      );
    });
    expect(screen.getByTestId('acp-share-trust-tailnet')).toHaveAttribute('aria-checked', 'false');
  });

  it('shows a one-click Restart button when editing port while running', async () => {
    let current = makeShareState({
      running: true,
      state: 'running',
      port: 8790,
      tailscaleAvailable: true,
      useTailscale: true,
      trustTailnet: true,
    });

    const harness = installTauriShareHarness((cmd, args) => {
      if (cmd === 'acp_share_status') {
        return { ...current };
      }
      if (cmd === 'acp_share_start') {
        const nextPort = typeof args.port === 'number' ? args.port : current.port;
        current = makeShareState({
          running: true,
          state: 'running',
          tailscaleAvailable: current.tailscaleAvailable,
          port: nextPort,
          useTailscale:
            typeof args.useTailscale === 'boolean' ? args.useTailscale : current.useTailscale,
          trustTailnet:
            typeof args.trustTailnet === 'boolean' ? args.trustTailnet : current.trustTailnet,
        });
        return { ...current };
      }
      return {};
    });

    render(<AcpSharePanel />);
    await waitFor(() => {
      expect(screen.getByTestId('acp-share-status')).toHaveAttribute('data-state', 'tailscale');
    });
    expect(screen.queryByTestId('acp-share-restart')).not.toBeInTheDocument();

    fireEvent.change(screen.getByTestId('acp-share-port'), { target: { value: '8899' } });
    const restartBtn = await screen.findByTestId('acp-share-restart');
    expect(restartBtn).not.toBeDisabled();

    fireEvent.click(restartBtn);
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_share_start',
        expect.objectContaining({ port: 8899, useTailscale: true, trustTailnet: true }),
        undefined,
      );
    });
    await waitFor(() => {
      expect(screen.queryByTestId('acp-share-restart')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('acp-share-address')).toHaveTextContent(
      'http://nixos.tail1ea20e.ts.net:8899',
    );
  });

  it('offers Check Tailscale on fresh profiles and unlocks the Tailscale toggle via probeTailscale: true', async () => {
    let probed = false;
    const harness = installTauriShareHarness((cmd, args) => {
      if (cmd === 'acp_share_status') {
        if (args.probeTailscale === true) {
          probed = true;
        }
        return makeShareState({
          running: false,
          tailscaleAvailable: probed,
          useTailscale: false,
          trustTailnet: true,
        });
      }
      return {};
    });

    render(<AcpSharePanel />);

    // Initial mount stays privacy-preserving (no probeTailscale argument).
    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith('acp_share_status', {}, undefined);
    });
    expect(screen.getByTestId('acp-share-tailscale')).toBeDisabled();

    // Clicking Check Tailscale sends probeTailscale: true and unlocks the switch.
    const checkBtn = screen.getByTestId('acp-share-check-tailscale');
    fireEvent.click(checkBtn);

    await waitFor(() => {
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_share_status',
        { probeTailscale: true },
        undefined,
      );
    });
    await waitFor(() => {
      expect(screen.getByTestId('acp-share-tailscale')).not.toBeDisabled();
    });
    expect(screen.queryByTestId('acp-share-check-tailscale')).not.toBeInTheDocument();
  });

  it('reverts toggle state and surfaces error if live restart fails', async () => {
    const current = makeShareState({
      running: true,
      state: 'running',
      port: 8790,
      tailscaleAvailable: true,
      useTailscale: false,
      trustTailnet: true,
    });

    installTauriShareHarness((cmd) => {
      if (cmd === 'acp_share_status') {
        return { ...current };
      }
      if (cmd === 'acp_share_start') {
        throw new Error('tailscaled restart failed');
      }
      return {};
    });

    render(<AcpSharePanel />);
    await waitFor(() => {
      expect(screen.getByTestId('acp-share-tailscale')).not.toBeDisabled();
    });

    fireEvent.click(screen.getByTestId('acp-share-tailscale'));
    await waitFor(() => {
      expect(screen.getByTestId('acp-share-error')).toHaveTextContent('tailscaled restart failed');
    });
    expect(screen.getByTestId('acp-share-tailscale')).toHaveAttribute('aria-checked', 'false');
    expect(screen.getByTestId('acp-share-tailscale')).not.toBeDisabled();
  });

  it('Retry after a failed revoke refreshes the status and leaves running sharing alone', async () => {
    const phone = {
      id: 'dev-ł',
      name: 'Telefon Świętosława — ąćęłńóśźż',
      lastUsed: '2026-12-17 10:00',
      scopes: ['see'],
    };
    const current = makeShareState({
      running: true,
      state: 'running',
      pairedClients: [phone],
    });
    const harness = installTauriShareHarness((cmd) => {
      if (cmd === 'acp_share_status') return { ...current };
      if (cmd === 'acp_share_revoke_device') {
        throw new Error('Nie udało się odłączyć urządzenia: błąd źródła');
      }
      if (cmd === 'acp_share_stop') return makeShareState({ running: false, state: 'stopped' });
      return {};
    });

    render(<AcpSharePanel />);
    fireEvent.click(await screen.findByTestId('acp-share-device-dev-ł-revoke'));
    fireEvent.click(
      within(screen.getByTestId('acp-share-device-dev-ł')).getByRole('button', { name: 'Revoke' }),
    );
    const alert = await screen.findByTestId('acp-share-error');
    expect(alert).toHaveTextContent('Nie udało się odłączyć urządzenia: błąd źródła');
    // A port the user is in the middle of changing is theirs: Retry does not take it back.
    fireEvent.change(screen.getByTestId('acp-share-port'), { target: { value: '8899' } });

    harness.invoke.mockClear();
    fireEvent.click(within(alert).getByRole('button', { name: 'Try again' }));

    await waitFor(() => {
      expect(screen.queryByTestId('acp-share-error')).not.toBeInTheDocument();
    });
    expect(harness.invoke.mock.calls.map(([cmd]) => cmd)).toEqual(['acp_share_status']);
    expect(screen.getByTestId('acp-share-toggle')).toHaveAttribute('aria-checked', 'true');
    expect(screen.getByTestId('acp-share-status')).toHaveAttribute('data-state', 'sharing');
    expect(screen.getByTestId('acp-share-port')).toHaveValue('8899');
    expect(screen.getByText(phone.name)).toBeInTheDocument();
  });

  it('Retry while stopped never starts LAN sharing and clears the old start error', async () => {
    const failed = 'brulion-cli acp serve: port 8790 jest zajęty (źródło: gniazdo)';
    const harness = installTauriShareHarness((cmd) => {
      // The backend keeps the last failed start's error until the next start.
      if (cmd === 'acp_share_status') return makeShareState({ state: 'error', error: failed });
      if (cmd === 'acp_share_start') return makeShareState({ running: true, state: 'running' });
      return {};
    });

    render(<AcpSharePanel />);
    const alert = await screen.findByTestId('acp-share-error');
    expect(alert).toHaveTextContent(failed);

    harness.invoke.mockClear();
    fireEvent.click(within(alert).getByRole('button', { name: 'Try again' }));

    await waitFor(() => {
      expect(screen.queryByTestId('acp-share-error')).not.toBeInTheDocument();
    });
    expect(harness.invoke.mock.calls.map(([cmd]) => cmd)).toEqual(['acp_share_status']);
    expect(screen.getByTestId('acp-share-toggle')).toHaveAttribute('aria-checked', 'false');
    expect(screen.getByTestId('acp-share-status')).toHaveAttribute('data-state', 'stopped');
  });

  it('Retry shows a new error of the backend and the port it has now', async () => {
    let current = makeShareState({ state: 'error', error: 'Port 8790 jest zajęty' });
    const harness = installTauriShareHarness((cmd) =>
      cmd === 'acp_share_status' ? { ...current } : {},
    );

    render(<AcpSharePanel />);
    const alert = await screen.findByTestId('acp-share-error');
    expect(alert).toHaveTextContent('Port 8790 jest zajęty');

    current = makeShareState({ port: 8801, state: 'error', error: 'Gospodarz zakończył się: źle' });
    fireEvent.click(within(alert).getByRole('button', { name: 'Try again' }));
    await waitFor(() => {
      expect(screen.getByTestId('acp-share-error')).toHaveTextContent('Gospodarz zakończył się: źle');
    });
    expect(screen.getByTestId('acp-share-port')).toHaveValue('8801');
    expect(screen.getByTestId('acp-share-retry')).not.toBeDisabled();
    expect(harness.invoke.mock.calls.every(([cmd]) => cmd === 'acp_share_status')).toBe(true);
  });

  it('lets the address row wrap, so a long Tailscale name never leaves a phone-wide card', async () => {
    installTauriShareHarness((cmd) =>
      cmd === 'acp_share_status' ? makeShareState({ running: true, useTailscale: true }) : {},
    );
    render(<AcpSharePanel />);
    const address = await screen.findByTestId('acp-share-address');
    expect(address.closest('.sp-row')).toHaveClass('sp-row--wrap');

    const css = readFileSync(resolve(process.cwd(), 'src/styles/settings-parity.css'), 'utf8');
    const rule = (selector: string) =>
      css.split(`\n${selector} {`)[1]?.split('}')[0]?.replace(/\s+/g, ' ') ?? '';
    expect(rule('.sp-row--wrap')).toContain('flex-wrap: wrap;');
    const control = rule('.sp-row--wrap > .sp-row__control');
    expect(control).toContain('flex-shrink: 1;');
    expect(control).toContain('min-width: 0;');
    expect(control).toContain('max-width: 100%;');
    expect(rule('.sp-card .acp-pair__main')).toContain('max-width: 100%;');
    // The card's layer is the field's and the secondary button's own: their borders show them.
    expect(rule('.sp-card .b-field')).toContain('border: 1px solid var(--brulion-border-control);');
    expect(rule('.sp-card .b-btn--secondary')).toContain(
      'border: 1px solid var(--brulion-border-strong);',
    );
  });
});
