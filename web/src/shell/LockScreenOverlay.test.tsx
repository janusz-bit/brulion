import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type RpcTransport, type TransportKind } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { IntroView } from '@/views/IntroView';
import { SettingsView } from '@/views/SettingsView';
import { LockScreenOverlay } from './LockScreenOverlay';

function transportOfKind(kind: TransportKind): RpcTransport {
  const mock = createMockTransport();
  return {
    kind,
    call: (method, params) => mock.call(method, params),
    subscribe: (listener) => mock.subscribe(listener),
    dispose: () => mock.dispose?.(),
  };
}

async function bootLocked(kind: TransportKind, hint?: string) {
  await useAppStore.getState().bootstrap(new BrulionClient(transportOfKind(kind)));
  const lockStatus = { ...useAppStore.getState().lockStatus, locked: true, hint };
  useAppStore.setState({ lockStatus });
}

describe('LockScreenOverlay demo passphrase hint', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    useAppStore.getState().dispose();
  });

  it('shows the demo passphrase on the mock transport', async () => {
    await bootLocked('mock');
    render(<LockScreenOverlay />);
    expect(screen.getByTestId('lock-demo-hint')).toHaveTextContent('brulion');
  });

  it.each(['wasm', 'tauri'] as const)('never shows it on the %s transport', async (kind) => {
    await bootLocked(kind);
    render(<LockScreenOverlay />);
    expect(screen.getByTestId('lock-screen-overlay')).toBeInTheDocument();
    expect(screen.queryByTestId('lock-demo-hint')).not.toBeInTheDocument();
    expect(screen.queryByTestId('lock-custom-hint')).not.toBeInTheDocument();
    expect(screen.getByTestId('lock-screen-overlay').textContent).not.toMatch(/[“"]brulion[”"]/);
  });

  it('still shows the hint the user configured on wasm', async () => {
    await bootLocked('wasm', 'imię żółwia');
    render(<LockScreenOverlay />);
    expect(screen.getByTestId('lock-custom-hint')).toHaveTextContent('imię żółwia');
    expect(screen.queryByTestId('lock-demo-hint')).not.toBeInTheDocument();
  });
});

// Many a field saves what is typed when it is left, and a locked shell refuses every save.
describe('the field that was typed into when the lock came', () => {
  const setLocked = (locked: boolean) =>
    act(() => useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, locked } })));

  async function typedField() {
    await useAppStore.getState().bootstrap(new BrulionClient(transportOfKind('wasm')));
    const left = vi.fn();
    render(
      <>
        <input aria-label="Łączna długość" onBlur={left} />
        <LockScreenOverlay />
      </>,
    );
    const field = screen.getByLabelText('Łączna długość');
    field.focus();
    return { field, left };
  }

  afterEach(() => useAppStore.getState().dispose());

  it('hears that it was left once the app is open again', async () => {
    const { field, left } = await typedField();
    setLocked(true);
    expect(field).not.toHaveFocus();
    // A late answer of the shell puts the caret there: the lock takes it back.
    act(() => field.focus());
    expect(field).not.toHaveFocus();
    await act(async () => {});
    expect(left).not.toHaveBeenCalled();

    setLocked(false);
    await waitFor(() => expect(left).toHaveBeenCalledTimes(1));
  });

  it('gives the keyboard to the PIN, also when that is told of after the lock', async () => {
    await typedField();
    const setStatus = (status: { locked?: boolean; pinConfigured: boolean }) =>
      act(() => useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, ...status } })));
    setStatus({ locked: true, pinConfigured: false });
    await act(() => new Promise((r) => setTimeout(r, 50)));
    expect(screen.getByTestId('lock-screen-overlay')).toHaveFocus();
    setStatus({ pinConfigured: true });
    const pin = screen.getByTestId('lock-screen-overlay').querySelector('input');
    await waitFor(() => expect(pin).toHaveFocus());
  });

  it('is not told so when it has the focus again', async () => {
    const { field, left } = await typedField();
    setLocked(true);
    setLocked(false);
    field.focus();
    await act(async () => {});
    expect(left).not.toHaveBeenCalled();
  });
});

describe('a view behind the lock that hears each key before the lock does', () => {
  afterEach(() => useAppStore.getState().dispose());

  it('the introduction takes no step and does nothing with the notebook', async () => {
    await useAppStore.getState().bootstrap(new BrulionClient(transportOfKind('mock')));
    act(() => useAppStore.getState().setIntroOpen(true, true));
    render(
      <>
        <IntroView />
        <LockScreenOverlay />
      </>,
    );
    const step = () => screen.getByTestId('intro-view').dataset.step;
    fireEvent.keyDown(screen.getByTestId('intro-view'), { key: 'Enter', ctrlKey: true });
    expect(step()).toBe('look');

    const lockStatus = { ...useAppStore.getState().lockStatus, locked: true, pinConfigured: true };
    act(() => useAppStore.setState({ lockStatus }));
    const lock = screen.getByTestId('lock-screen-overlay');
    fireEvent.keyDown(lock, { key: 'Enter', ctrlKey: true });
    expect(step()).toBe('look');
    fireEvent.keyDown(lock, { key: 'ArrowLeft', altKey: true });
    expect(step()).toBe('look');
  });
});

describe('Settings → Security without a PIN', () => {
  beforeEach(async () => {
    window.localStorage.clear();
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
  });

  afterEach(() => {
    useAppStore.getState().dispose();
  });

  const setLock = (patch: Record<string, unknown>) =>
    useAppStore.setState({
      lockStatus: { ...useAppStore.getState().lockStatus, locked: false, ...patch },
    } as never);

  const openSecurity = async () => {
    render(<SettingsView />);
    const view = await screen.findByTestId('settings-view');
    fireEvent.click(within(view).getByTestId('settings-nav-security'));
    return within(view).findByTestId('settings-security-section');
  };

  it('reports the PIN lock as off and disables Lock now when no PIN is set', async () => {
    setLock({ enabled: true, pinConfigured: false, configured: false, encryptedVault: false });
    const section = await openSecurity();
    const pinRow = within(section).getByTestId('settings-security-pin-row');

    expect(pinRow).not.toHaveTextContent('Blokada PIN aktywna');
    const lockNow = within(pinRow).getByTestId('settings-security-lock-now-btn');
    expect(lockNow).toBeDisabled();
    expect(lockNow).toHaveAttribute('title', 'Najpierw ustaw PIN, aby zablokować aplikację.');
    expect(screen.getByTestId('settings-nav-security')).not.toHaveTextContent('PIN');
  });

  it('keeps Lock now enabled with a PIN, and for an encrypted notebook without one', async () => {
    setLock({ enabled: true, pinConfigured: true, configured: true, encryptedVault: false });
    const section = await openSecurity();
    const lockNow = within(section).getByTestId('settings-security-lock-now-btn');
    expect(lockNow).toBeEnabled();
    expect(lockNow).not.toHaveAttribute('title');

    setLock({ enabled: false, pinConfigured: false, configured: false, encryptedVault: true });
    expect(await within(section).findByTestId('settings-security-lock-now-btn')).toBeEnabled();
  });
});
