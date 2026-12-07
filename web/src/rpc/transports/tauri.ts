import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { normalizeRpcError, type RpcTransport } from '../client';
import type { RpcMethodName, RpcParams, RpcResult, ShellEvent } from '../protocol';

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export const TAURI_RPC_COMMAND = 'rpc';
export const TAURI_EVENT_CHANNEL = 'brulion:event';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && typeof window.__TAURI_INTERNALS__ !== 'undefined';
}

/**
 * Tauri v2 RPC transport.
 * Sends typed calls to the Rust `rpc` command and forwards `brulion:event` notifications.
 */
export function createTauriTransport(): RpcTransport {
  const listeners = new Set<(event: ShellEvent) => void>();
  let unlisten: UnlistenFn | null = null;
  let subscribing = false;
  let disposed = false;

  const ensureSubscribed = () => {
    if (unlisten || subscribing || disposed) {
      return;
    }
    subscribing = true;
    void listen<ShellEvent>(TAURI_EVENT_CHANNEL, (msg) => {
      for (const listener of listeners) {
        listener(msg.payload);
      }
    })
      .then((fn) => {
        subscribing = false;
        if (disposed) {
          fn();
          return;
        }
        unlisten = fn;
      })
      .catch(() => {
        subscribing = false;
      });
  };

  return {
    kind: 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      try {
        return await invoke<RpcResult<M>>(TAURI_RPC_COMMAND, { method, params });
      } catch (err) {
        throw normalizeRpcError(err);
      }
    },
    subscribe(listener) {
      listeners.add(listener);
      ensureSubscribed();
      return () => {
        listeners.delete(listener);
      };
    },
    dispose() {
      disposed = true;
      listeners.clear();
      unlisten?.();
      unlisten = null;
    },
  };
}
