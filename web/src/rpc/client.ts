import type {
  RpcMethodName,
  RpcParams,
  RpcResult,
  ShellEvent,
  ShellEventType,
} from './protocol';

export type TransportKind = 'tauri' | 'wasm' | 'mock';

export interface RpcTransport {
  readonly kind: TransportKind;
  call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>>;
  subscribe(listener: (event: ShellEvent) => void): () => void;
  dispose?(): void;
}

export type EventHandler<T extends ShellEventType> = (
  event: Extract<ShellEvent, { type: T }>,
) => void;

/**
 * Strongly typed RPC + Event client consumed by the Zustand store and views.
 * Keeps the web UI completely decoupled from Tauri, WASM, or test mocks.
 */
export class BrulionClient {
  private readonly transport: RpcTransport;

  constructor(transport: RpcTransport) {
    this.transport = transport;
  }

  get transportKind(): TransportKind {
    return this.transport.kind;
  }

  call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
    return this.transport.call(method, params);
  }

  onAny(listener: (event: ShellEvent) => void): () => void {
    return this.transport.subscribe(listener);
  }

  on<T extends ShellEventType>(type: T, handler: EventHandler<T>): () => void {
    return this.transport.subscribe((event) => {
      if (event.type === type) {
        handler(event as Extract<ShellEvent, { type: T }>);
      }
    });
  }

  dispose(): void {
    this.transport.dispose?.();
  }
}
