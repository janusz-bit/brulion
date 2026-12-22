import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { BrulionClient, createMockTransport, type RpcTransport } from '@/rpc';
import { AppShell } from '@/shell/AppShell';
import { useAppStore } from '@/store/appStore';

const PIN = '4829';

/** The mock notebook with a PIN, locked, as the shell is when the app has just been started. */
async function lockedShell(): Promise<RpcTransport> {
  const transport = createMockTransport({ language: 'pl' });
  await transport.call('lock.configure', {
    currentPassphrase: 'brulion',
    newPassphrase: PIN,
    hint: 'Cztery cyfry żółwia',
  });
  await transport.call('lock.lock', {});
  return transport;
}

async function startApp(transport: RpcTransport) {
  render(<AppShell />);
  await useAppStore.getState().bootstrap(new BrulionClient(transport));
}

function enterPin(pin: string) {
  const overlay = screen.getByTestId('lock-screen-overlay');
  const field = overlay.querySelector('input')!;
  fireEvent.change(field, { target: { value: pin } });
  fireEvent.submit(field.closest('form')!);
}

describe('the app starts locked', () => {
  beforeEach(() => useAppStore.setState(useAppStore.getInitialState(), true));
  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    useAppStore.setState(useAppStore.getInitialState(), true);
  });

  it('shows the lock screen, not an error, and nothing of the notebook', async () => {
    await startApp(await lockedShell());

    expect(await screen.findByTestId('lock-screen-overlay')).toHaveTextContent(
      'Cztery cyfry żółwia',
    );
    expect(screen.queryByTestId('app-shell-error')).toBeNull();
    expect(screen.queryByTestId('journal-view')).toBeNull();
    const state = useAppStore.getState();
    expect(state.ready).toBe(false);
    expect(state.language).toBe('pl');
    expect(state.tree).toBeNull();
    expect(state.journalDays).toEqual([]);
  });

  it('keeps the lock screen after a wrong PIN and loads the notebook after the right one', async () => {
    await startApp(await lockedShell());
    await screen.findByTestId('lock-screen-overlay');

    enterPin('0000');
    expect(await screen.findByTestId('lock-error')).toBeInTheDocument();
    expect(useAppStore.getState().ready).toBe(false);

    enterPin(PIN);
    expect(await screen.findByTestId('journal-view')).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByTestId('lock-screen-overlay')).toBeNull());
    expect(useAppStore.getState().ready).toBe(true);
    expect(useAppStore.getState().journalDays.length).toBeGreaterThan(0);
    expect(screen.queryByTestId('app-shell-error')).toBeNull();
  });

  it('starts locked in the theme of the system without asking the shell to change it', async () => {
    const transport = await lockedShell();
    const calls: string[] = [];
    const watched: RpcTransport = {
      ...transport,
      call: (method, params) => {
        calls.push(method);
        return transport.call(method, params);
      },
    };
    await startApp(watched);
    await screen.findByTestId('lock-screen-overlay');
    expect(calls).toEqual(['app.bootstrap', 'lock.status', 'settings.get']);
  });
});
