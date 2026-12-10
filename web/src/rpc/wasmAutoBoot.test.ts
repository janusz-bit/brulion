import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  createMemoryStorage,
  createWasmAutoBootHook,
  initWebRuntime,
  installWasmAutoBoot,
  isWasmPackModule,
  resolveWasmModuleSpecifiers,
  tryAutoBootWasm,
  type WasmAppShellInstance,
  type WasmBridge,
  type WasmPackModule,
} from './index';

function createFakePackModule(onConstruct?: (lang?: string) => void): {
  module: WasmPackModule;
  initSpy: ReturnType<typeof vi.fn>;
  disposeSpy: ReturnType<typeof vi.fn>;
} {
  const initSpy = vi.fn().mockResolvedValue(undefined);
  const disposeSpy = vi.fn();

  class FakeShell implements WasmAppShellInstance {
    constructor(language?: string) {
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
    dispose(): void {
      disposeSpy();
    }
  }

  return {
    module: {
      default: initSpy,
      WasmAppShell: FakeShell,
    },
    initSpy,
    disposeSpy,
  };
}

afterEach(() => {
  vi.restoreAllMocks();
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
});
