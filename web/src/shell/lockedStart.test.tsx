import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type RpcMethodName,
  type RpcTransport,
  type UiLanguage,
  type WasmSnapshotPersistence,
} from '@/rpc';
import { AppShell } from '@/shell/AppShell';
import { useAppStore } from '@/store/appStore';
import { TrayCalendarBody } from './TrayCalendarPopup';
import { WasmPersistenceGate } from './WasmPersistenceGate';

const PIN = '4829';

/** The mock notebook with a PIN, locked, as the shell is when the app has just been started. */
async function lockedShell(language: UiLanguage = 'pl'): Promise<RpcTransport> {
  const transport = createMockTransport({ language });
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

beforeEach(() => useAppStore.setState(useAppStore.getInitialState(), true));
afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  useAppStore.setState(useAppStore.getInitialState(), true);
  vi.unstubAllGlobals();
});

describe('the app starts locked', () => {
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

  it('asks a locked shell only what it answers, also when the system has the other theme', async () => {
    const transport = await lockedShell();
    const { dark } = await transport.call('app.bootstrap', {});
    vi.stubGlobal('matchMedia', (query: string) => ({
      matches: query.includes('dark') ? !dark : false,
      media: query,
      addEventListener: () => {},
      removeEventListener: () => {},
    }));
    const calls: string[] = [];
    await startApp({
      ...transport,
      call: async (method, params) => {
        calls.push(method);
        const answer = await transport.call(method, params);
        return method === 'app.bootstrap' ? { ...answer, themeMode: 'system' } : answer;
      },
    });
    await screen.findByTestId('lock-screen-overlay');
    expect(calls).toEqual(['app.bootstrap', 'lock.status', 'settings.get']);
  });

  it('is locked while it loads the notebook: the lock screen again, not an error', async () => {
    const transport = await lockedShell();
    await transport.call('lock.unlock', { passphrase: PIN });
    // The phone is put away right after the unlock.
    let locksAt: RpcMethodName | null = 'journal.list';
    await startApp({
      ...transport,
      call: async (method, params) => {
        if (method === locksAt) {
          locksAt = null;
          await transport.call('lock.lock', {});
        }
        return transport.call(method, params);
      },
    });
    expect(await screen.findByTestId('lock-screen-overlay')).toBeInTheDocument();
    expect(screen.queryByTestId('app-shell-error')).toBeNull();

    enterPin(PIN);
    expect(await screen.findByTestId('journal-view')).toBeInTheDocument();
  });

  it('keeps the error of any other failed start', async () => {
    const transport = await lockedShell();
    await transport.call('lock.unlock', { passphrase: PIN });
    await startApp({
      ...transport,
      call: async (method, params) => {
        if (method === 'tree.list') throw new RpcCallError('Dysk nie odpowiada', 'io');
        return transport.call(method, params);
      },
    });
    expect(await screen.findByTestId('app-shell-error')).toHaveTextContent('Dysk nie odpowiada');
  });

  it('is in the language of the notebook, not in the one of the last run', async () => {
    window.localStorage.setItem('brulion.uiLanguage', 'en');
    render(<App client={new BrulionClient(await lockedShell('de'))} />);
    expect(await screen.findByTestId('lock-screen-overlay')).toHaveTextContent('Entsperren');
    await waitFor(() => expect(window.localStorage.getItem('brulion.uiLanguage')).toBe('de'));
  });

  it('forgets the notebook shown before when the one restored over it is locked', async () => {
    const open = createMockTransport({ language: 'pl' });
    await startApp(open);
    await screen.findByTestId('journal-view');
    expect(useAppStore.getState().tree).not.toBeNull();

    await useAppStore.getState().bootstrap(new BrulionClient(await lockedShell()));
    expect(await screen.findByTestId('lock-screen-overlay')).toBeInTheDocument();
    const state = useAppStore.getState();
    expect(state.tree).toBeNull();
    expect(state.journalDays).toEqual([]);
    expect(state.activePage).toBeNull();
  });
});

describe('what stands beside the lock screen', () => {
  const otherTab = {
    getState: () => state,
    subscribe: () => () => {},
  } as unknown as WasmSnapshotPersistence;
  const state = {
    blocked: { kind: 'other_tab', error: null, storedAvailable: false },
    saveError: null,
    generation: 0,
  };

  it("does not open the other tab's dialog under it, which would take the keys of the PIN", async () => {
    await startApp(await lockedShell());
    await screen.findByTestId('lock-screen-overlay');
    render(<WasmPersistenceGate persistence={otherTab} />);
    expect(screen.queryByTestId('persistence-scrim')).toBeNull();

    enterPin(PIN);
    await screen.findByTestId('journal-view');
    expect(await screen.findByTestId('persistence-dialog')).toBeInTheDocument();
  });

  it("says in the tray's calendar that the app is locked and asks for no entries", async () => {
    const transport = await lockedShell();
    const calls: string[] = [];
    await useAppStore.getState().bootstrap(
      new BrulionClient({
        ...transport,
        call: (method, params) => {
          calls.push(method);
          return transport.call(method, params);
        },
      }),
    );
    render(<TrayCalendarBody host="modal" onClose={vi.fn()} />);
    expect(screen.getByTestId('tray-unlock-btn')).toBeInTheDocument();
    expect(calls).not.toContain('calendar.range');
  });
});
