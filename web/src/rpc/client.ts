import type {
  RpcMethodName,
  RpcParams,
  RpcResult,
  ShellEvent,
  ShellEventType,
} from './protocol';

export type TransportKind = 'tauri' | 'wasm' | 'mock';

/**
 * What an error with code `conflict` carries (Rust's `PageConflict`): the note as it is now, after
 * a `page.write` whose `baseContent` no longer matched or a `page.unappend` whose text was changed.
 */
export interface RpcConflict {
  pageId: string;
  currentContent: string;
}

/**
 * Normalized RPC error carrying an optional backend error code (e.g. `vault_not_open`) and, for
 * code `conflict`, the note's current text.
 */
export class RpcCallError extends Error {
  readonly code?: string;
  readonly conflict?: RpcConflict;

  constructor(message: string, code?: string, conflict?: RpcConflict) {
    super(message);
    this.name = 'RpcCallError';
    this.code = code;
    this.conflict = conflict;
    Object.setPrototypeOf(this, new.target.prototype);
  }
}

/** The conflict an RPC error carries, if it is one (`code: 'conflict'`). */
export function rpcConflictOf(err: unknown): RpcConflict | null {
  const normalized = normalizeRpcError(err);
  return normalized.code === 'conflict' && normalized.conflict ? normalized.conflict : null;
}

function conflictFromObject(value: unknown): RpcConflict | undefined {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
  try {
    const obj = value as Record<string, unknown>;
    if (typeof obj.currentContent !== 'string') return undefined;
    return {
      pageId: typeof obj.pageId === 'string' ? obj.pageId : '',
      currentContent: obj.currentContent,
    };
  } catch {
    return undefined;
  }
}

function readErrorCode(value: object): string | undefined {
  try {
    const maybeCode = (value as { code?: unknown }).code;
    return typeof maybeCode === 'string' && maybeCode.trim().length > 0 ? maybeCode : undefined;
  } catch {
    return undefined;
  }
}

function extractMessageFromObject(obj: Record<string, unknown>): RpcCallError | null {
  try {
    const code = readErrorCode(obj);
    if (typeof obj.message === 'string' && obj.message.trim().length > 0) {
      return new RpcCallError(obj.message, code, conflictFromObject(obj.conflict));
    }
    if (typeof obj.error === 'string' && obj.error.trim().length > 0) {
      return new RpcCallError(obj.error, code);
    }
    if (obj.error && typeof obj.error === 'object' && !Array.isArray(obj.error)) {
      const nested = extractMessageFromObject(obj.error as Record<string, unknown>);
      if (nested) {
        return code && !nested.code ? new RpcCallError(nested.message, code) : nested;
      }
    }
    return null;
  } catch {
    // Throwing getters or revoked proxies fall back to safeSerializeUnknown.
    return null;
  }
}

function tryParseJsonError(raw: string): RpcCallError | null {
  const trimmed = raw.trim();
  if (!trimmed.startsWith('{') || !trimmed.endsWith('}')) {
    return null;
  }
  try {
    const parsed: unknown = JSON.parse(trimmed);
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
      return extractMessageFromObject(parsed as Record<string, unknown>);
    }
  } catch {
    // Not a valid JSON object; caller will fall back to the raw string.
  }
  return null;
}

function safeSerializeUnknown(value: unknown): string {
  if (value === null || value === undefined) {
    return 'Unknown RPC error';
  }
  if (typeof value === 'object') {
    try {
      const serialized = JSON.stringify(value);
      if (serialized && serialized !== '{}') {
        return serialized;
      }
      if (serialized === '{}') {
        return 'Unknown RPC error';
      }
    } catch {
      try {
        const keys = Object.keys(value as Record<string, unknown>);
        if (keys.length > 0) {
          return `RPC error (${keys.join(', ')})`;
        }
      } catch {
        // Ignore proxy/getter failures.
      }
      return 'Unknown RPC error';
    }
  }
  const text = String(value).trim();
  return text.length > 0 && text !== '[object Object]' ? text : 'Unknown RPC error';
}

/**
 * Normalizes any thrown/rejected RPC payload (Tauri `{ code, message }` objects, JSON strings,
 * `Error` instances, or unknown objects) into an `RpcCallError` with a human-readable message,
 * never producing `"[object Object]"`.
 */
export function normalizeRpcError(err: unknown): RpcCallError {
  if (err instanceof RpcCallError) {
    return err;
  }
  if (err instanceof Error) {
    const code = readErrorCode(err);
    const fromJson = tryParseJsonError(err.message);
    if (fromJson) {
      return code && !fromJson.code ? new RpcCallError(fromJson.message, code) : fromJson;
    }
    return new RpcCallError(err.message || 'Unknown RPC error', code);
  }
  if (typeof err === 'string') {
    const fromJson = tryParseJsonError(err);
    if (fromJson) {
      return fromJson;
    }
    return new RpcCallError(err.trim() || 'Unknown RPC error');
  }
  if (err && typeof err === 'object') {
    const fromObj = extractMessageFromObject(err as Record<string, unknown>);
    if (fromObj) {
      return fromObj;
    }
    return new RpcCallError(safeSerializeUnknown(err), readErrorCode(err));
  }
  return new RpcCallError(safeSerializeUnknown(err));
}

export interface RpcTransport {
  readonly kind: TransportKind;
  call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>>;
  subscribe(listener: (event: ShellEvent) => void): () => void;
  dispose?(): void;
}

export type EventHandler<T extends ShellEventType> = (
  event: Extract<ShellEvent, { type: T }>,
) => void;

let pendingCalls = 0;

/**
 * How many RPC calls of this page wait for the backend's answer. The remote control's
 * `waitFor idle` (`shell/ipcDomBridge.ts`) takes the page for busy while there are any.
 */
export function pendingRpcCalls(): number {
  return pendingCalls;
}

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
    pendingCalls += 1;
    const settle = () => {
      pendingCalls -= 1;
    };
    const answer = this.transport.call(method, params);
    answer.then(settle, settle);
    return answer;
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
