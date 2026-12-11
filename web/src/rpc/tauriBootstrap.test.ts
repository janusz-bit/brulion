import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  createTauriTransport,
  NOCNY2_CSS_VARS,
  RpcCallError,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from './index';
import { currentMonthRange, useAppStore } from '@/store/appStore';

function installMockTauriInternals(invoke: (...args: unknown[]) => unknown) {
  window.__TAURI_INTERNALS__ = {
    invoke,
    transformCallback: vi.fn(() => 0),
  };
}

afterEach(() => {
  delete window.__TAURI_INTERNALS__;
  useAppStore.getState().dispose();
});

describe('Tauri transport error normalization & empty-vault bootstrap resilience', () => {
  it('wraps rejected Tauri { code, message } objects into RpcCallError', async () => {
    const invokeMock = vi.fn().mockRejectedValueOnce({
      code: 'vault_not_open',
      message: 'No vault is currently open',
    });
    installMockTauriInternals(invokeMock);

    const transport = createTauriTransport();
    let caught: unknown;
    try {
      await transport.call('tree.list', {});
    } catch (err) {
      caught = err;
    }

    expect(invokeMock).toHaveBeenCalledWith(
      'rpc',
      { method: 'tree.list', params: {} },
      undefined,
    );
    expect(caught).toBeInstanceOf(Error);
    expect(caught).toBeInstanceOf(RpcCallError);
    expect((caught as RpcCallError).code).toBe('vault_not_open');
    expect((caught as RpcCallError).message).toBe('No vault is currently open');
    expect((caught as RpcCallError).message).not.toContain('[object Object]');
  });

  it('recovers cleanly when app.bootstrap returns an empty vaultPath without calling vault RPCs', async () => {
    const calledMethods: string[] = [];
    const emptyVaultTransport: RpcTransport = {
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, _params: RpcParams<M>): Promise<RpcResult<M>> {
        calledMethods.push(method);
        if (method === 'app.bootstrap') {
          return {
            platform: 'android',
            language: 'pl',
            themeCssVars: NOCNY2_CSS_VARS,
            dark: true,
            newLook: true,
            accent: 'coral',
            outlineStyle: 'dots',
            reduceMotion: false,
            vaultPath: '',
            vaultName: '',
            recentVaults: [],
          } as RpcResult<M>;
        }
        throw new RpcCallError('No vault is currently open', 'vault_not_open');
      },
      subscribe() {
        return () => {};
      },
    };

    const client = new BrulionClient(emptyVaultTransport);
    await useAppStore.getState().bootstrap(client);

    const state = useAppStore.getState();
    expect(state.ready).toBe(true);
    expect(state.loading).toBe(false);
    expect(state.error).toBeNull();
    expect(state.vaultPath).toBe('');
    expect(state.vaultSwitcherOpen).toBe(true);
    expect(calledMethods).toEqual(['app.bootstrap']);
  });

  it('recovers in Tauri runtime via default_vault_dir -> vault.open -> vault.create fallback', async () => {
    const invokeMock = vi
      .fn()
      .mockResolvedValueOnce('/data/user/0/io.github.januszbit.brulion/files/vault');
    installMockTauriInternals(invokeMock);

    const baseTransport = createMockTransport();
    let vaultOpened = false;
    const calledMethods: string[] = [];

    const tauriMockTransport: RpcTransport = {
      kind: 'tauri',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        calledMethods.push(method);
        if (method === 'app.bootstrap' && !vaultOpened) {
          const boot = await baseTransport.call('app.bootstrap', {});
          return {
            ...boot,
            platform: 'android',
            vaultPath: '',
            vaultName: '',
            recentVaults: [],
          } as RpcResult<M>;
        }
        if (method === 'vault.open') {
          throw new RpcCallError('Vault folder not found', 'vault_not_found');
        }
        if (method === 'vault.create') {
          vaultOpened = true;
          return baseTransport.call(method, params);
        }
        return baseTransport.call(method, params);
      },
      subscribe(listener) {
        return baseTransport.subscribe(listener);
      },
    };

    const client = new BrulionClient(tauriMockTransport);
    await useAppStore.getState().bootstrap(client);

    const state = useAppStore.getState();
    expect(invokeMock).toHaveBeenCalledWith('default_vault_dir', {}, undefined);
    expect(calledMethods.slice(0, 4)).toEqual([
      'app.bootstrap',
      'vault.open',
      'vault.create',
      'app.bootstrap',
    ]);
    expect(state.ready).toBe(true);
    expect(state.error).toBeNull();
    expect(state.vaultSwitcherOpen).toBe(false);
    expect(state.vaultPath).toBe('/data/user/0/io.github.januszbit.brulion/files/vault');
  });

  it('computes dynamic calendar month ranges accurately including leap years', () => {
    expect(currentMonthRange(new Date(2026, 3, 18))).toEqual({
      start: '2026-04-01',
      end: '2026-04-30',
    });
    expect(currentMonthRange(new Date(2026, 1, 10))).toEqual({
      start: '2026-02-01',
      end: '2026-02-28',
    });
    expect(currentMonthRange(new Date(2024, 1, 10))).toEqual({
      start: '2024-02-01',
      end: '2024-02-29',
    });
    expect(currentMonthRange(new Date(2026, 11, 7))).toEqual({
      start: '2026-12-01',
      end: '2026-12-31',
    });
  });

  it('follows OS light/dark preference on startup and live changes when themeMode is system', async () => {
    const listeners: Array<(event: MediaQueryListEvent) => void> = [];
    let osDark = false;
    const originalMatchMedia = window.matchMedia;
    Object.defineProperty(window, 'matchMedia', {
      configurable: true,
      writable: true,
      value: vi.fn((query: string) => ({
        matches: query === '(prefers-color-scheme: dark)' ? osDark : false,
        media: query,
        onchange: null,
        addEventListener: (_type: string, cb: (event: MediaQueryListEvent) => void) => {
          listeners.push(cb);
        },
        removeEventListener: (_type: string, cb: (event: MediaQueryListEvent) => void) => {
          const idx = listeners.indexOf(cb);
          if (idx >= 0) listeners.splice(idx, 1);
        },
        addListener: () => {},
        removeListener: () => {},
        dispatchEvent: () => true,
      })),
    });

    try {
      const client = new BrulionClient(createMockTransport());
      await useAppStore.getState().bootstrap(client);

      expect(useAppStore.getState().themeMode).toBe('system');
      expect(useAppStore.getState().dark).toBe(false);
      expect(document.documentElement.dataset.theme).toBe('light');

      osDark = true;
      for (const cb of listeners) {
        cb({ matches: true } as MediaQueryListEvent);
      }
      await vi.waitFor(() => {
        expect(useAppStore.getState().dark).toBe(true);
      });
      expect(useAppStore.getState().themeMode).toBe('system');
      expect(document.documentElement.dataset.theme).toBe('dark');
    } finally {
      Object.defineProperty(window, 'matchMedia', {
        configurable: true,
        writable: true,
        value: originalMatchMedia,
      });
    }
  });

  it('auto-opens IntroView in Tauri when onboardingCompleted is false and skips it when true', async () => {
    let onboardingCompleted = false;
    const invokeMock = vi.fn(async (...args: unknown[]) => {
      const cmd = args[0];
      if (cmd === 'default_vault_dir') return '/home/demo/Brulion';
      if (cmd === 'desktop_get_settings') {
        return { onboardingCompleted, closeToTray: true };
      }
      return undefined;
    });
    installMockTauriInternals(invokeMock);

    const client1 = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client1);
    await vi.waitFor(() => {
      expect(useAppStore.getState().introOpen).toBe(true);
    });
    expect(useAppStore.getState().introRerun).toBe(false);
    expect(useAppStore.getState().defaultVaultPath).toBe('/home/demo/Brulion');

    // Once onboardingCompleted is true, startup stays in the main workspace
    useAppStore.getState().dispose();
    onboardingCompleted = true;
    const client2 = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client2);
    await vi.waitFor(() => {
      expect(useAppStore.getState().desktopSettings?.onboardingCompleted).toBe(true);
    });
    expect(useAppStore.getState().introOpen).toBe(false);
  });
});
