import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  WASM_BUILD_RELOAD_GUARD_KEY,
  WasmBuildMismatchError,
  __resetWasmBuildHandshakeForTests,
  createMemoryStorage,
  createWasmAutoBootHook,
  getWasmBuildHandshake,
  initWebRuntime,
  installWasmAutoBoot,
  isWasmPackModule,
  resolveWasmBinaryUrl,
  resolveWasmModuleSpecifiers,
  tryAutoBootWasm,
  type BuildReloadGuardStorage,
  type WasmAppShellInstance,
  type WasmBridge,
  type WasmPackModule,
} from './index';

function createFakePackModule(
  onConstruct?: (lang?: string) => void,
  options?: { buildId?: string },
): {
  module: WasmPackModule;
  initSpy: ReturnType<typeof vi.fn>;
  disposeSpy: ReturnType<typeof vi.fn>;
  constructSpy: ReturnType<typeof vi.fn>;
} {
  const initSpy = vi.fn().mockResolvedValue(undefined);
  const disposeSpy = vi.fn();
  const constructSpy = vi.fn();

  class FakeShell implements WasmAppShellInstance {
    constructor(language?: string) {
      constructSpy(language);
      onConstruct?.(language);
    }
    rpc(method: string): string {
      if (method === 'vault.status') {
        return JSON.stringify({
          open: true,
          path: '/brulion-web',
          name: 'WASM AutoBoot Vault',
          pageCount: 1,
          recentVaults: [],
        });
      }
      return JSON.stringify({});
    }
    subscribe(): number {
      return 1;
    }
    unsubscribe(): void {}
    export_snapshot(): string {
      return JSON.stringify({ version: 1, vaultPath: '/brulion-web', files: {} });
    }
    import_snapshot(): void {}
    build_id(): string {
      return options?.buildId ?? '';
    }
    dispose(): void {
      disposeSpy();
    }
  }

  const mod: WasmPackModule = {
    default: initSpy,
    WasmAppShell: FakeShell,
    ...(options?.buildId !== undefined ? { wasm_build_id: () => options.buildId! } : {}),
  };

  return {
    module: mod,
    initSpy,
    disposeSpy,
    constructSpy,
  };
}

function createMemoryReloadGuard(): BuildReloadGuardStorage & { map: Map<string, string> } {
  const map = new Map<string, string>();
  return {
    map,
    getItem: (key) => map.get(key) ?? null,
    setItem: (key, value) => {
      map.set(key, value);
    },
    removeItem: (key) => {
      map.delete(key);
    },
  };
}

afterEach(() => {
  vi.restoreAllMocks();
  __resetWasmBuildHandshakeForTests();
  sessionStorage.clear();
  delete window.__BRULION_WASM__;
  delete window.__BRULION_INIT_WASM__;
  delete window.__TAURI_INTERNALS__;
});

describe('Optional WASM auto-boot helper (wasmAutoBoot)', () => {
  it('resolves default and custom runtime WASM specifiers without static bundler assumptions', () => {
    expect(resolveWasmModuleSpecifiers({ baseUrl: '/' })).toEqual([
      '/wasm/brulion_wasm.js',
      '/src/wasm/brulion_wasm.js',
    ]);
    expect(resolveWasmModuleSpecifiers({ baseUrl: '/brulion' })).toEqual([
      '/brulion/wasm/brulion_wasm.js',
      '/brulion/src/wasm/brulion_wasm.js',
    ]);
    expect(resolveWasmModuleSpecifiers({ moduleUrl: 'https://cdn.example/brulion_wasm.js' })).toEqual([
      'https://cdn.example/brulion_wasm.js',
    ]);
    expect(
      resolveWasmModuleSpecifiers({ baseUrl: './', pageBaseUri: 'http://127.0.0.1:8000/' }),
    ).toEqual([
      'http://127.0.0.1:8000/wasm/brulion_wasm.js',
      'http://127.0.0.1:8000/src/wasm/brulion_wasm.js',
    ]);
    expect(
      resolveWasmModuleSpecifiers({ baseUrl: './', pageBaseUri: 'http://127.0.0.1:8000/x/y/' }),
    ).toEqual([
      'http://127.0.0.1:8000/x/y/wasm/brulion_wasm.js',
      'http://127.0.0.1:8000/x/y/src/wasm/brulion_wasm.js',
    ]);
    expect(
      resolveWasmModuleSpecifiers({
        baseUrl: './',
        pageBaseUri: 'https://janusz-bit.github.io/brulion/',
      }),
    ).toEqual([
      'https://janusz-bit.github.io/brulion/wasm/brulion_wasm.js',
      'https://janusz-bit.github.io/brulion/src/wasm/brulion_wasm.js',
    ]);
  });

  it('validates WasmPackModule shape with isWasmPackModule', () => {
    const { module } = createFakePackModule();
    expect(isWasmPackModule(module)).toBe(true);
    expect(isWasmPackModule(null)).toBe(false);
    expect(isWasmPackModule({})).toBe(false);
    expect(isWasmPackModule({ default: () => Promise.resolve() })).toBe(false);
  });

  it('tries candidate specifiers in order, boots brulion_wasm on hit, and stays idempotent once installed', async () => {
    const languages: Array<string | undefined> = [];
    const { module, initSpy } = createFakePackModule((lang) => languages.push(lang));

    const attempted: string[] = [];
    const importer = vi.fn(async (specifier: string) => {
      attempted.push(specifier);
      if (specifier === '/wasm/brulion_wasm.js') {
        throw new Error('404 Not Found');
      }
      return module;
    });

    const bridge = await tryAutoBootWasm({
      baseUrl: '/',
      language: 'en',
      importer,
    });

    expect(bridge).toBeDefined();
    expect(attempted).toEqual(['/wasm/brulion_wasm.js', '/src/wasm/brulion_wasm.js']);
    expect(initSpy).toHaveBeenCalledTimes(1);
    expect(languages).toEqual(['en']);
    expect(window.__BRULION_WASM__).toBe(bridge);

    // Subsequent calls return the existing global bridge without re-importing
    const second = await tryAutoBootWasm({ importer });
    expect(second).toBe(bridge);
    expect(importer).toHaveBeenCalledTimes(2);
  });

  it('returns undefined cleanly and falls back to mock transport in initWebRuntime when WASM bundle is absent or malformed', async () => {
    const unavailableErrors: unknown[][] = [];
    const importer = vi.fn(async (specifier: string) => {
      if (specifier.endsWith('/wasm/brulion_wasm.js')) {
        throw new Error('Missing bundle');
      }
      // Malformed module missing WasmAppShell
      return { default: () => Promise.resolve() };
    });

    const hook = createWasmAutoBootHook({
      baseUrl: '/',
      importer,
      onUnavailable: (errs) => unavailableErrors.push(errs),
    });

    const runtime = await initWebRuntime({ initWasm: hook });
    expect(runtime.kind).toBe('mock');
    expect(runtime.persistence).toBeNull();
    expect(unavailableErrors).toHaveLength(1);
    expect(unavailableErrors[0]).toHaveLength(2);
    runtime.dispose();
  });

  it('wires installWasmAutoBoot with initWebRuntime end-to-end and preserves custom host hooks unless force=true', async () => {
    const customHook = vi.fn(() => undefined);
    window.__BRULION_INIT_WASM__ = customHook;

    // Without force, existing hook is preserved
    expect(installWasmAutoBoot()).toBe(customHook);
    expect(window.__BRULION_INIT_WASM__).toBe(customHook);

    // With force=true, auto-boot hook replaces it and boots WASM runtime + persistence
    const { module, disposeSpy } = createFakePackModule();
    const installed = installWasmAutoBoot({
      force: true,
      moduleUrl: '/custom/brulion_wasm.js',
      language: 'de',
      importer: async () => module,
    });
    expect(window.__BRULION_INIT_WASM__).toBe(installed);

    const runtime = await initWebRuntime({ storage: createMemoryStorage() });
    expect(runtime.kind).toBe('wasm');
    expect(runtime.persistence).not.toBeNull();

    const status = await runtime.client.call('vault.status', {});
    expect(status.name).toBe('WASM AutoBoot Vault');

    runtime.dispose();
    expect(disposeSpy).toHaveBeenCalledTimes(1);

    // Pre-attached bridge short-circuits immediately
    const preattached: WasmBridge = {
      rpc: () => '{}',
      subscribe: () => () => {},
    };
    window.__BRULION_WASM__ = preattached;
    expect(await tryAutoBootWasm()).toBe(preattached);
  });

  it('stamps ?v=<buildId> onto WASM JS and sibling .wasm binary URLs when buildId is provided', () => {
    expect(resolveWasmModuleSpecifiers({ baseUrl: '/', buildId: '0.48.0-abc12345' })).toEqual([
      '/wasm/brulion_wasm.js?v=0.48.0-abc12345',
      '/src/wasm/brulion_wasm.js?v=0.48.0-abc12345',
    ]);
    expect(
      resolveWasmModuleSpecifiers({
        baseUrl: './',
        pageBaseUri: 'https://janusz-bit.github.io/brulion/app/',
        buildId: '0.48.0-abc12345',
      }),
    ).toEqual([
      'https://janusz-bit.github.io/brulion/app/wasm/brulion_wasm.js?v=0.48.0-abc12345',
      'https://janusz-bit.github.io/brulion/app/src/wasm/brulion_wasm.js?v=0.48.0-abc12345',
    ]);
    expect(
      resolveWasmModuleSpecifiers({
        moduleUrl: 'https://cdn.example/brulion_wasm.js?foo=1',
        buildId: '0.48.0-abc12345',
      }),
    ).toEqual(['https://cdn.example/brulion_wasm.js?foo=1&v=0.48.0-abc12345']);
    // Explicit v= on custom moduleUrl is preserved without duplicating the parameter.
    expect(
      resolveWasmModuleSpecifiers({
        moduleUrl: '/custom/brulion_wasm.js?v=pinned',
        buildId: '0.48.0-abc12345',
      }),
    ).toEqual(['/custom/brulion_wasm.js?v=pinned']);

    expect(resolveWasmBinaryUrl('/wasm/brulion_wasm.js')).toBeUndefined();
    expect(resolveWasmBinaryUrl('/wasm/brulion_wasm.js?v=0.48.0-abc12345')).toBe(
      '/wasm/brulion_wasm_bg.wasm?v=0.48.0-abc12345',
    );
    expect(
      resolveWasmBinaryUrl(
        'https://janusz-bit.github.io/brulion/app/wasm/brulion_wasm.js?v=0.48.0-abc12345&fresh=99',
      ),
    ).toBe(
      'https://janusz-bit.github.io/brulion/app/wasm/brulion_wasm_bg.wasm?v=0.48.0-abc12345&fresh=99',
    );
  });

  it('passes versioned wasm binary URL to mod.default and records matching build handshake (online & offline)', async () => {
    const buildId = '0.48.0-buildB01';
    const { module, initSpy } = createFakePackModule(undefined, { buildId });
    const guard = createMemoryReloadGuard();
    guard.setItem(WASM_BUILD_RELOAD_GUARD_KEY, '0.48.0-older');
    const activateSpy = vi.fn().mockResolvedValue(true);
    const reloadSpy = vi.fn();

    const imported: string[] = [];
    const bridge = await tryAutoBootWasm({
      baseUrl: './',
      pageBaseUri: 'https://notes.example/app/',
      buildId,
      isOffline: () => true,
      activateWaitingWorker: activateSpy,
      reloadPage: reloadSpy,
      reloadGuardStorage: guard,
      importer: async (specifier) => {
        imported.push(specifier);
        return module;
      },
    });

    expect(bridge).toBeDefined();
    expect(imported).toEqual([`https://notes.example/app/wasm/brulion_wasm.js?v=${buildId}`]);
    expect(initSpy).toHaveBeenCalledWith({
      module_or_path: `https://notes.example/app/wasm/brulion_wasm_bg.wasm?v=${buildId}`,
    });
    expect(activateSpy).not.toHaveBeenCalled();
    expect(reloadSpy).not.toHaveBeenCalled();
    expect(guard.getItem(WASM_BUILD_RELOAD_GUARD_KEY)).toBeNull();
    expect(getWasmBuildHandshake()).toEqual({
      frontendBuildId: buildId,
      wasmBuildId: buildId,
      matched: true,
      status: 'matched',
    });
    expect(document.documentElement.dataset.brulionFrontendBuildId).toBe(buildId);
    expect(document.documentElement.dataset.brulionWasmBuildId).toBe(buildId);
    expect(document.documentElement.dataset.brulionBuildMatched).toBe('true');
  });

  it('recovers from a stale WASM build-id mismatch by fetching fresh with cache-busting query', async () => {
    const stale = createFakePackModule(undefined, { buildId: '0.48.0-buildA01' });
    const fresh = createFakePackModule(undefined, { buildId: '0.48.0-buildB02' });
    const activateSpy = vi.fn().mockResolvedValue(true);
    const reloadSpy = vi.fn();
    const imported: string[] = [];

    const bridge = await tryAutoBootWasm({
      baseUrl: '/',
      buildId: '0.48.0-buildB02',
      isOffline: () => false,
      freshNonce: () => 'nonce42',
      activateWaitingWorker: activateSpy,
      reloadPage: reloadSpy,
      importer: async (specifier) => {
        imported.push(specifier);
        if (specifier.includes('fresh=nonce42')) {
          return fresh.module;
        }
        return stale.module;
      },
    });

    expect(bridge).toBeDefined();
    expect(imported).toEqual([
      '/wasm/brulion_wasm.js?v=0.48.0-buildB02',
      '/wasm/brulion_wasm.js?v=0.48.0-buildB02&fresh=nonce42',
    ]);
    // Stale shell must never be instantiated when build-id verification fails.
    expect(stale.constructSpy).not.toHaveBeenCalled();
    expect(fresh.constructSpy).toHaveBeenCalledTimes(1);
    expect(fresh.initSpy).toHaveBeenCalledWith({
      module_or_path: '/wasm/brulion_wasm_bg.wasm?v=0.48.0-buildB02&fresh=nonce42',
    });
    expect(activateSpy).not.toHaveBeenCalled();
    expect(reloadSpy).not.toHaveBeenCalled();
    expect(getWasmBuildHandshake()).toEqual({
      frontendBuildId: '0.48.0-buildB02',
      wasmBuildId: '0.48.0-buildB02',
      matched: true,
      status: 'recovered_fresh',
    });
  });

  it('activates waiting worker and reloads at most once (no loop) when fresh fetch still returns mismatched WASM', async () => {
    const stale = createFakePackModule(undefined, { buildId: '0.48.0-buildA01' });
    const guard = createMemoryReloadGuard();
    const activateSpy = vi.fn().mockResolvedValue(true);
    const reloadSpy = vi.fn();

    // First boot: stale on initial AND fresh -> activates waiting SW and reloads once.
    const first = await tryAutoBootWasm({
      baseUrl: '/',
      buildId: '0.48.0-buildB02',
      isOffline: () => false,
      freshNonce: () => 'n1',
      activateWaitingWorker: activateSpy,
      reloadPage: reloadSpy,
      reloadGuardStorage: guard,
      importer: async () => stale.module,
    });

    expect(first).toBeUndefined();
    expect(window.__BRULION_WASM__).toBeUndefined();
    expect(stale.constructSpy).not.toHaveBeenCalled();
    expect(activateSpy).toHaveBeenCalledTimes(1);
    expect(reloadSpy).toHaveBeenCalledTimes(1);
    expect(guard.getItem(WASM_BUILD_RELOAD_GUARD_KEY)).toBe('0.48.0-buildB02');
    expect(getWasmBuildHandshake()).toEqual({
      frontendBuildId: '0.48.0-buildB02',
      wasmBuildId: '0.48.0-buildA01',
      matched: false,
      status: 'reloading',
    });

    // Second boot after the one-shot reload with the same target buildId: MUST NOT reload again.
    await expect(
      tryAutoBootWasm({
        baseUrl: '/',
        buildId: '0.48.0-buildB02',
        isOffline: () => false,
        freshNonce: () => 'n2',
        activateWaitingWorker: activateSpy,
        reloadPage: reloadSpy,
        reloadGuardStorage: guard,
        importer: async () => stale.module,
      }),
    ).rejects.toBeInstanceOf(WasmBuildMismatchError);

    expect(activateSpy).toHaveBeenCalledTimes(1);
    expect(reloadSpy).toHaveBeenCalledTimes(1);
    expect(getWasmBuildHandshake()).toEqual({
      frontendBuildId: '0.48.0-buildB02',
      wasmBuildId: '0.48.0-buildA01',
      matched: false,
      status: 'mismatch',
    });
  });

  it('does not reload or fetch fresh when build mismatch occurs while offline', async () => {
    const stale = createFakePackModule(undefined, { buildId: '0.48.0-buildA01' });
    const guard = createMemoryReloadGuard();
    const activateSpy = vi.fn().mockResolvedValue(true);
    const reloadSpy = vi.fn();
    const imported: string[] = [];

    await expect(
      tryAutoBootWasm({
        baseUrl: '/',
        buildId: '0.48.0-buildB02',
        isOffline: () => true,
        activateWaitingWorker: activateSpy,
        reloadPage: reloadSpy,
        reloadGuardStorage: guard,
        importer: async (specifier) => {
          imported.push(specifier);
          return stale.module;
        },
      }),
    ).rejects.toBeInstanceOf(WasmBuildMismatchError);

    expect(imported).toEqual(['/wasm/brulion_wasm.js?v=0.48.0-buildB02']);
    expect(activateSpy).not.toHaveBeenCalled();
    expect(reloadSpy).not.toHaveBeenCalled();
    expect(guard.getItem(WASM_BUILD_RELOAD_GUARD_KEY)).toBeNull();
    expect(getWasmBuildHandshake()).toEqual({
      frontendBuildId: '0.48.0-buildB02',
      wasmBuildId: '0.48.0-buildA01',
      matched: false,
      status: 'mismatch_offline',
    });
  });

  it('treats legacy pre-handshake WASM (missing wasm_build_id) as mismatch when frontend expects a buildId', async () => {
    const legacy = createFakePackModule(); // no wasm_build_id export
    const fresh = createFakePackModule(undefined, { buildId: '0.49.0-new001' });

    const bridge = await tryAutoBootWasm({
      baseUrl: '/',
      buildId: '0.49.0-new001',
      isOffline: () => false,
      freshNonce: () => 'retry1',
      importer: async (specifier) =>
        specifier.includes('fresh=retry1') ? fresh.module : legacy.module,
    });

    expect(bridge).toBeDefined();
    expect(legacy.constructSpy).not.toHaveBeenCalled();
    expect(getWasmBuildHandshake()?.status).toBe('recovered_fresh');
  });

  it('refuses to auto-reload when reload-guard storage is unavailable so it can never loop', async () => {
    const stale = createFakePackModule(undefined, { buildId: '0.48.0-buildA01' });
    const brokenGuard: BuildReloadGuardStorage = {
      getItem: () => {
        throw new Error('SecurityError');
      },
      setItem: () => {
        throw new Error('SecurityError');
      },
      removeItem: () => {
        throw new Error('SecurityError');
      },
    };
    const activateSpy = vi.fn().mockResolvedValue(true);
    const reloadSpy = vi.fn();

    await expect(
      tryAutoBootWasm({
        baseUrl: '/',
        buildId: '0.48.0-buildB02',
        isOffline: () => false,
        freshNonce: () => 'n3',
        activateWaitingWorker: activateSpy,
        reloadPage: reloadSpy,
        reloadGuardStorage: brokenGuard,
        importer: async () => stale.module,
      }),
    ).rejects.toBeInstanceOf(WasmBuildMismatchError);

    expect(activateSpy).not.toHaveBeenCalled();
    expect(reloadSpy).not.toHaveBeenCalled();
    expect(getWasmBuildHandshake()?.status).toBe('mismatch');
  });
});
