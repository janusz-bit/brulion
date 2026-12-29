import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { EXTENSION_NOTIFY_EVENT, EXTENSION_TIMERS_EVENT } from '@/rpc/nativeBridge';
import { useAppStore } from '@/store/appStore';
import { parseStylesheet } from '@/test/cssRules';
import { readStylesheet } from '@/test/stylesheets';
import { textOf } from './domItems';
import { ShellTimerBanner } from './ShellTimerBanner';

function declMap(
  sheet: ReturnType<typeof parseStylesheet>,
  selector: string,
): Map<string, string> | null {
  const match = sheet.rules.find((r) => r.selector === selector && r.atRules.length === 0);
  if (!match) return null;
  const out = new Map<string, string>();
  for (const decl of match.declarations) out.set(decl.property, decl.value);
  return out;
}

const eventInternals = window as unknown as {
  __TAURI_EVENT_PLUGIN_INTERNALS__?: {
    unregisterListener: (event: string, eventId: number) => void;
  };
};

interface MockTauriState {
  calls: Array<{ command: string; args: Record<string, unknown> }>;
  emit: (event: string, payload: unknown) => void;
  setListTimersResponse: (payload: unknown) => void;
  setStopTimerHandler: (fn: (id: string) => unknown) => void;
  setListTimersHandler: (fn: () => Promise<unknown>) => void;
}

function installTauriHarness(): MockTauriState {
  const calls: Array<{ command: string; args: Record<string, unknown> }> = [];
  const handlers = new Map<number, (event: { payload: unknown }) => void>();
  const listening = new Map<number, { event: string; handler: number }>();
  let nextId = 1;
  let listTimersResponse: unknown = { timers: [] };
  let listTimersHandler: (() => Promise<unknown>) | null = null;
  let stopTimerHandler: ((id: string) => unknown) | null = null;

  const emit = (event: string, payload: unknown) => {
    for (const listener of listening.values()) {
      if (listener.event === event) {
        handlers.get(listener.handler)?.({ payload });
      }
    }
  };

  window.__TAURI_INTERNALS__ = {
    invoke: vi.fn(async (command: string, args: Record<string, unknown> = {}) => {
      calls.push({ command, args });
      switch (command) {
        case 'plugin:event|listen': {
          const id = nextId++;
          await new Promise<void>((resolve) => queueMicrotask(resolve));
          listening.set(id, { event: String(args.event), handler: Number(args.handler) });
          return id;
        }
        case 'plugin:event|unlisten':
          listening.delete(Number(args.eventId));
          return undefined;
        case 'desktop_get_settings':
          return { checkUpdates: false, onboardingCompleted: true };
        case 'ipc_report_ui_state':
          return undefined;
        case 'desktop_take_pending_deep_links':
        case 'ipc_take_pending_actions':
          return [];
        case 'ext_vm_report_window':
          return 0;
        case 'ext_vm_list_timers':
          if (listTimersHandler) return await listTimersHandler();
          return listTimersResponse;
        case 'ext_vm_stop_timer':
          if (stopTimerHandler) return stopTimerHandler(String(args.id ?? ''));
          return { timers: [] };
        default:
          return undefined;
      }
    }),
    transformCallback: vi.fn((handler: (event: { payload: unknown }) => void) => {
      const id = nextId++;
      handlers.set(id, handler);
      return id;
    }),
  };
  eventInternals.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn(),
  };

  return {
    calls,
    emit,
    setListTimersResponse: (payload) => {
      listTimersResponse = payload;
    },
    setListTimersHandler: (fn) => {
      listTimersHandler = fn;
    },
    setStopTimerHandler: (fn) => {
      stopTimerHandler = fn;
    },
  };
}

function createTestClient() {
  return new BrulionClient(createMockTransport());
}

describe('Extension timers & brulion.notify frontend wiring (Wave B)', () => {
  beforeEach(() => {
    vi.useRealTimers();
    useAppStore.getState().dispose();
  });

  afterEach(() => {
    vi.useRealTimers();
    cleanup();
    delete window.__TAURI_INTERNALS__;
    delete eventInternals.__TAURI_EVENT_PLUGIN_INTERNALS__;
    useAppStore.getState().dispose();
  });

  it('hydrates persisted extension timers via ext_vm_list_timers and updates live across views', async () => {
    const tauri = installTauriHarness();
    tauri.setListTimersHandler(async () => {
      const now = Date.now();
      return {
        timers: [
          {
            id: 'ext:herbata',
            extensionId: 'herbata',
            timerId: 'default',
            extensionTitle: 'Herbata ąćęłńóśźż',
            label: 'Zielona herbata żółć',
            message: 'Gotowa ąćęłńóśźż',
            totalSeconds: 180,
            remainingSeconds: 125,
            startedAtMs: now - 55_000,
            endAtMs: now + 125_000,
            nativeArmed: false,
          },
        ],
      };
    });

    const client = createTestClient();
    render(<App client={client} />);
    await screen.findByTestId('app-shell');

    const banner = await screen.findByTestId('shell-timer-banner');
    expect(banner).toHaveAttribute('data-state', 'running');
    expect(banner).toHaveAttribute('data-source', 'extension');
    expect(screen.getByTestId('shell-timer-label').textContent).toContain(
      'Zielona herbata żółć',
    );
    expect(screen.getByTestId('shell-timer-time').textContent).toMatch(/02:0[345]/);

    // Must remain visible across non-Extensions views (tasks, journal, settings).
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    expect(screen.getByTestId('shell-timer-banner')).toBeInTheDocument();

    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'settings' });
    });
    expect(screen.getByTestId('shell-timer-banner')).toBeInTheDocument();

    // Live update replaces label/deadline with Polish UTF-8 diacritics.
    await waitFor(() => {
      expect(tauri.calls.some((c) => c.command === 'plugin:event|listen' && c.args.event === EXTENSION_TIMERS_EVENT)).toBe(true);
    });
    const updatedNow = Date.now();
    act(() => {
      tauri.emit(EXTENSION_TIMERS_EVENT, {
        timers: [
          {
            id: 'ext:herbata',
            extensionId: 'herbata',
            timerId: 'default',
            extensionTitle: 'Herbata ąćęłńóśźż',
            label: 'Napój źrebięcia ąćęłńóśźż',
            message: 'Pora na przerwę',
            totalSeconds: 300,
            remainingSeconds: 65,
            startedAtMs: updatedNow - 235_000,
            endAtMs: updatedNow + 65_000,
            nativeArmed: false,
          },
        ],
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId('shell-timer-label').textContent).toContain(
        'Napój źrebięcia ąćęłńóśźż',
      );
      expect(screen.getByTestId('shell-timer-time').textContent).toMatch(/01:0[45]/);
    });
  });

  it('ticks down visibly, omits fake pause/+30s/restart buttons, and stops via ext_vm_stop_timer', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const tauri = installTauriHarness();
    const startMs = Date.now();
    tauri.setStopTimerHandler((id) => {
      expect(id).toBe('ext:skupienie');
      return { timers: [] };
    });

    useAppStore.setState({
      ready: true,
      vaultPath: '/tmp/vault-a',
      lockStatus: { ...useAppStore.getState().lockStatus, locked: false },
    });

    useAppStore.getState().applyExtensionTimersEvent({
      timers: [
        {
          id: 'ext:skupienie',
          extensionId: 'skupienie',
          timerId: 'default',
          extensionTitle: 'Skupienie',
          label: 'Sesja żółwia',
          message: 'Koniec sesji',
          totalSeconds: 10,
          remainingSeconds: 5,
          startedAtMs: startMs - 5_000,
          endAtMs: startMs + 5_000,
          nativeArmed: false,
        },
      ],
    });

    render(<ShellTimerBanner />);
    expect(screen.getByTestId('shell-timer-time').textContent).toContain('00:05');
    expect(textOf(screen.getByTestId('shell-timer-time'))).toBe('');
    expect(textOf(screen.getByTestId('shell-timer-countdown'))).toBe('00:05');
    expect(screen.queryByTestId('shell-timer-pause-btn')).not.toBeInTheDocument();
    expect(screen.queryByTestId('shell-timer-add30-btn')).not.toBeInTheDocument();

    act(() => {
      vi.advanceTimersByTime(2_100);
    });
    expect(screen.getByTestId('shell-timer-time').textContent).toMatch(/00:0[23]/);
    expect(textOf(screen.getByTestId('shell-timer-countdown'))).toMatch(/00:0[23]/);

    // Stop directly from banner invokes ext_vm_stop_timer.
    fireEvent.click(screen.getByTestId('shell-timer-stop-btn'));
    await waitFor(() => {
      expect(
        tauri.calls.some(
          (c) => c.command === 'ext_vm_stop_timer' && c.args.id === 'ext:skupienie',
        ),
      ).toBe(true);
      expect(screen.queryByTestId('shell-timer-banner')).not.toBeInTheDocument();
    });

    // When an extension timer reaches 0 locally, it shows Dismiss (no fake Restart).
    const endNow = Date.now();
    act(() => {
      useAppStore.getState().applyExtensionTimersEvent({
        timers: [
          {
            id: 'ext:skupienie',
            extensionId: 'skupienie',
            timerId: 'default',
            extensionTitle: 'Skupienie',
            label: 'Sesja żółwia',
            message: 'Koniec sesji',
            totalSeconds: 2,
            remainingSeconds: 1,
            startedAtMs: endNow - 1_000,
            endAtMs: endNow + 1_000,
            nativeArmed: false,
          },
        ],
      });
    });
    act(() => {
      vi.advanceTimersByTime(1_300);
    });
    expect(screen.getByTestId('shell-timer-banner')).toHaveAttribute('data-state', 'done');
    expect(screen.getByTestId('shell-timer-dismiss-btn')).toBeInTheDocument();
    expect(screen.queryByTestId('shell-timer-restart-btn')).not.toBeInTheDocument();
  });

  it('clears extension timers and ext-notify toasts on App Lock and vault switch without stale leak', async () => {
    const tauri = installTauriHarness();
    let resolveStaleList!: (value: unknown) => void;
    tauri.setListTimersHandler(
      () =>
        new Promise((resolve) => {
          resolveStaleList = resolve;
        }),
    );

    const client = createTestClient();
    render(<App client={client} />);
    await screen.findByTestId('app-shell');

    const now = Date.now();
    act(() => {
      useAppStore.getState().applyExtensionTimersEvent({
        timers: [
          {
            id: 'ext:tajne',
            extensionId: 'tajne',
            timerId: 'default',
            extensionTitle: 'Tajne',
            label: 'Poufny minutnik ąćęłńóśźż',
            message: 'Sekret',
            totalSeconds: 60,
            remainingSeconds: 60,
            startedAtMs: now,
            endAtMs: now + 60_000,
            nativeArmed: false,
          },
        ],
      });
      useAppStore.getState().handleExtensionNotifyEvent({
        id: 'n-lock-1',
        extensionId: 'tajne',
        extensionTitle: 'Tajne',
        title: 'Alarm',
        text: 'Poufna treść ąćęłńóśźż',
        timestampMs: now,
        deliveredOs: false,
      });
    });

    expect(screen.getByTestId('shell-timer-banner')).toBeInTheDocument();
    expect(useAppStore.getState().toasts.some((tm) => tm.id === 'ext-notify-n-lock-1')).toBe(true);

    // Start a slow hydration before locking; its response must be dropped after lock.
    const inflight = useAppStore.getState().hydrateExtensionTimers();
    await act(async () => {
      await useAppStore.getState().lockVault();
    });
    expect(useAppStore.getState().activeTimers.filter((tm) => tm.source === 'extension')).toEqual([]);
    expect(useAppStore.getState().toasts.some((tm) => tm.id.startsWith('ext-notify-'))).toBe(false);
    expect(screen.queryByTestId('shell-timer-banner')).not.toBeInTheDocument();

    resolveStaleList({
      timers: [
        {
          id: 'ext:stale',
          extensionId: 'stale',
          timerId: 'default',
          extensionTitle: 'Stale',
          label: 'Stary minutnik',
          message: '',
          totalSeconds: 60,
          remainingSeconds: 60,
          startedAtMs: now,
          endAtMs: now + 60_000,
          nativeArmed: false,
        },
      ],
    });
    await inflight;
    expect(useAppStore.getState().activeTimers.filter((tm) => tm.source === 'extension')).toEqual([]);

    // Unlock, seed an extension timer again, then switch vaults — must clear cleanly.
    tauri.setListTimersHandler(async () => ({ timers: [] }));
    await act(async () => {
      const res = await useAppStore.getState().unlockVault('brulion');
      expect(res.unlocked).toBe(true);
    });
    act(() => {
      useAppStore.getState().applyExtensionTimersEvent({
        timers: [
          {
            id: 'ext:vault-a',
            extensionId: 'vault-a',
            timerId: 'default',
            extensionTitle: 'Vault A',
            label: 'Tylko w starym zeszycie',
            message: '',
            totalSeconds: 120,
            remainingSeconds: 120,
            startedAtMs: now,
            endAtMs: now + 120_000,
            nativeArmed: false,
          },
        ],
      });
    });
    expect(useAppStore.getState().activeTimers.some((tm) => tm.id === 'ext:vault-a')).toBe(true);

    // Switch vaults — must clear cleanly.
    await act(async () => {
      await useAppStore.getState().openVault('/tmp/other-vault-b');
    });
    await waitFor(() => {
      expect(useAppStore.getState().activeTimers.filter((tm) => tm.source === 'extension')).toEqual([]);
    });
  });

  it('shows toast for !deliveredOs notify, skips duplicate when deliveredOs=true, navigates on click, suppresses while locked', async () => {
    const tauri = installTauriHarness();
    const client = createTestClient();
    render(<App client={client} />);
    await screen.findByTestId('app-shell');

    await waitFor(() => {
      expect(
        tauri.calls.some(
          (c) => c.command === 'plugin:event|listen' && c.args.event === EXTENSION_NOTIFY_EVENT,
        ),
      ).toBe(true);
    });

    const openPageSpy = vi.spyOn(useAppStore.getState(), 'openPage').mockResolvedValue(undefined);
    const now = Date.now();

    // deliveredOs = true must NOT push a duplicate foreground toast.
    act(() => {
      tauri.emit(EXTENSION_NOTIFY_EVENT, {
        id: 'os-only',
        extensionId: 'page:Powiadamiacz.md',
        extensionTitle: 'Powiadamiacz',
        title: 'Z systemem',
        text: 'Już dostarczone',
        page: 'Łódź',
        pagePath: 'Żółć/Łódź.md',
        timestampMs: now,
        deliveredOs: true,
      });
    });
    expect(useAppStore.getState().toasts.some((tm) => tm.id === 'ext-notify-os-only')).toBe(false);

    // deliveredOs = false MUST push a foreground toast with Polish diacritics and clickable page.
    act(() => {
      tauri.emit(EXTENSION_NOTIFY_EVENT, {
        id: 'fg-1',
        extensionId: 'page:Powiadamiacz.md',
        extensionTitle: 'Powiadamiacz',
        title: 'Temat żółć',
        text: 'Treść ąćęłńóśźż',
        page: 'Łódź',
        pagePath: 'Żółć/Łódź.md',
        timestampMs: now,
        deliveredOs: false,
      });
    });

    const toast = useAppStore.getState().toasts.find((tm) => tm.id === 'ext-notify-fg-1');
    expect(toast).toBeDefined();
    expect(toast?.message).toContain('Powiadamiacz — Temat żółć');
    expect(toast?.message).toContain('Treść ąćęłńóśźż');
    expect(toast?.actionLabel).toBe('Łódź');

    // Clicking the toast action navigates to the vault-jailed pagePath.
    await act(async () => {
      toast?.onAction?.();
    });
    expect(openPageSpy).toHaveBeenCalledWith('Żółć/Łódź.md');

    // Suppressed while locked — never shows toast or opens page.
    openPageSpy.mockClear();
    act(() => {
      useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, locked: true } }));
      tauri.emit(EXTENSION_NOTIFY_EVENT, {
        id: 'locked-1',
        extensionId: 'page:Powiadamiacz.md',
        extensionTitle: 'Powiadamiacz',
        title: 'Tajne',
        text: 'Nie powinno się pojawić',
        page: 'Sekret',
        pagePath: 'Sekret.md',
        timestampMs: now,
        deliveredOs: false,
      });
    });
    expect(useAppStore.getState().toasts.some((tm) => tm.id === 'ext-notify-locked-1')).toBe(false);

    // Even a previously captured onAction must refuse to navigate while locked.
    await act(async () => {
      toast?.onAction?.();
    });
    expect(openPageSpy).not.toHaveBeenCalled();
  });

  it('uses --brulion-z-popover for switcher popover and >= 44 px mobile touch targets', () => {
    const now = Date.now();
    useAppStore.setState({
      activeTimers: [
        {
          id: 'ext:one',
          kind: 'quick',
          source: 'extension',
          subject: 'Pierwszy ąćęłńóśźż',
          durationSeconds: 60,
          remainingSeconds: 60,
          endAtMs: now + 60_000,
          state: 'running',
        },
        {
          id: 'ext:two',
          kind: 'quick',
          source: 'extension',
          subject: 'Drugi',
          durationSeconds: 120,
          remainingSeconds: 120,
          endAtMs: now + 120_000,
          state: 'running',
        },
      ],
      primaryTimerId: 'ext:one',
    });

    render(<ShellTimerBanner compact />);
    fireEvent.click(screen.getByTestId('shell-timer-more-btn'));
    const popover = document.querySelector('.b-popover') as HTMLElement | null;
    expect(popover).not.toBeNull();
    expect(popover?.style.zIndex).toBe('var(--brulion-z-popover)');

    const css = parseStylesheet(readStylesheet('desktop-platform.css'));
    const mobileBtn = declMap(
      css,
      ':root[data-mobile-shell=\'true\'] .shell-banner--timer .shell-banner__actions .b-btn',
    );
    expect(mobileBtn?.get('min-height')).toBe('var(--brulion-touch-target)');
    expect(mobileBtn?.get('min-width')).toBe('var(--brulion-touch-target)');
  });
});
