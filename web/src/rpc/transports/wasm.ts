import type { RpcTransport } from '../client';
import type { RpcMethodName, RpcParams, RpcResult, ShellEvent } from '../protocol';

/**
 * Clean seam implemented by the future `brulion-wasm` module when running in a web browser
 * without Tauri. All vault indexing, persistence (IndexedDB / OPFS), and rendering logic stays
 * inside the Rust WASM binary.
 */
export interface WasmBridge {
  rpc(method: string, paramsJson: string): Promise<string> | string;
  subscribe(listener: (eventJson: string) => void): () => void;
  dispose?(): void;
}

declare global {
  interface Window {
    __BRULION_WASM__?: WasmBridge;
  }
}

export function isWasmRuntime(): boolean {
  return typeof window !== 'undefined' && typeof window.__BRULION_WASM__ !== 'undefined';
}

export function createWasmTransport(bridge?: WasmBridge): RpcTransport {
  const activeBridge = bridge ?? (typeof window !== 'undefined' ? window.__BRULION_WASM__ : undefined);
  if (!activeBridge) {
    throw new Error('brulion-wasm bridge is not initialized');
  }

  return {
    kind: 'wasm',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const raw = await activeBridge.rpc(method, JSON.stringify(params));
      return JSON.parse(raw) as RpcResult<M>;
    },
    subscribe(listener) {
      return activeBridge.subscribe((eventJson) => {
        const parsed = JSON.parse(eventJson) as ShellEvent;
        listener(parsed);
      });
    },
    dispose() {
      activeBridge.dispose?.();
    },
  };
}
