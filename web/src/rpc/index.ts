import { BrulionClient, type RpcTransport } from './client';
import { createMockTransport, type MockTransportOptions } from './transports/mock';
import { createTauriTransport, isTauriRuntime } from './transports/tauri';
import { createWasmTransport, isWasmRuntime } from './transports/wasm';

export * from './protocol';
export * from './client';
export * from './nativeBridge';
export * from './transports/tauri';
export * from './transports/wasm';
export * from './transports/mock';
export * from './wasmPersistence';
export * from './wasmLoader';
export * from './wasmVaultAssets';
export * from './wasmAutoBoot';
export * from './pwaRuntime';
export * from './browserClient';

/**
 * Automatically selects the active backend transport:
 * 1. Tauri v2 (`window.__TAURI_INTERNALS__`)
 * 2. WASM (`window.__BRULION_WASM__`)
 * 3. In-memory mock backend for browser dev/preview and tests
 */
export function createAutoTransport(mockOptions?: MockTransportOptions): RpcTransport {
  if (isTauriRuntime()) {
    return createTauriTransport();
  }
  if (isWasmRuntime()) {
    return createWasmTransport();
  }
  return createMockTransport(mockOptions);
}

export function createAutoClient(mockOptions?: MockTransportOptions): BrulionClient {
  return new BrulionClient(createAutoTransport(mockOptions));
}
