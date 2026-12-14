/**
 * What is said about an error thrown while React renders (docs/TAURI.md "When a view fails to
 * render"): one line in the event log (`diag_log_event`), and the text of "Copy details".
 *
 * Two places hear of the same error — the boundary that caught it (`ErrorBoundary`) and the
 * root's own hooks (`renderErrorRootOptions`, `createRoot`'s `onCaughtError` /
 * `onUncaughtError`) — and a view that fails may fail again with every "Try again". So an error
 * is written once, a repeat of the same failure within a few seconds is not written again, and
 * the log takes a bounded number of them per run. Nothing here throws: a log that cannot be
 * written must not turn a contained failure into a second one.
 */

import type { RootOptions } from 'react-dom/client';
import { diagLogEvent } from '@/rpc';

export type RenderErrorKind = 'caught' | 'uncaught';

export interface RenderErrorDescription {
  name: string;
  message: string;
  stack: string;
}

/** The same failure (where, what) is logged once in this many milliseconds. */
const REPEAT_WINDOW_MS = 5_000;
/** Render errors logged in one run of the page; one more line says that the rest is left out. */
const MAX_LOGGED = 50;
const MAX_LINE = 4_000;

const reported = new WeakSet<object>();
const lastLoggedAt = new Map<string, number>();
let logged = 0;

/** Name, message and stack of whatever was thrown (anything can be). */
export function describeError(error: unknown): RenderErrorDescription {
  if (error instanceof Error) {
    return {
      name: error.name || 'Error',
      message: error.message || '',
      stack: typeof error.stack === 'string' ? error.stack : '',
    };
  }
  if (typeof error === 'object' && error !== null) {
    const record = error as { name?: unknown; message?: unknown; stack?: unknown };
    let message = '';
    if (typeof record.message === 'string') {
      message = record.message;
    } else {
      try {
        message = JSON.stringify(error) ?? '';
      } catch {
        message = Object.prototype.toString.call(error);
      }
    }
    return {
      name: typeof record.name === 'string' && record.name ? record.name : 'Error',
      message,
      stack: typeof record.stack === 'string' ? record.stack : '',
    };
  }
  return { name: 'Error', message: String(error), stack: '' };
}

/** `TypeError: x is undefined` — what the screens show under their one line. */
export function errorSummary(error: unknown): string {
  const { name, message } = describeError(error);
  return message ? `${name}: ${message}` : name;
}

function oneLine(text: string): string {
  return text
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean)
    .join(' | ');
}

function clip(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, max - 1)}…` : text;
}

/**
 * Writes the error into the event log, unless it was written already (the same error object, or
 * the same failure of the same place a moment ago). Returns whether a line was written.
 */
export function recordRenderError(
  scope: string,
  error: unknown,
  componentStack?: string | null,
  kind: RenderErrorKind = 'caught',
): boolean {
  try {
    if (typeof error === 'object' && error !== null) {
      if (reported.has(error)) return false;
      reported.add(error);
    }
    const { name, message, stack } = describeError(error);
    const signature = `${kind}|${scope}|${name}|${message}`;
    const now = Date.now();
    const last = lastLoggedAt.get(signature);
    if (last !== undefined && now - last < REPEAT_WINDOW_MS) return false;
    if (logged >= MAX_LOGGED) return false;
    lastLoggedAt.set(signature, now);
    if (lastLoggedAt.size > 200) {
      for (const [key, at] of lastLoggedAt) {
        if (now - at >= REPEAT_WINDOW_MS) lastLoggedAt.delete(key);
      }
    }
    logged += 1;
    const parts = [`render error (${kind}) in ${scope}: ${message ? `${name}: ${message}` : name}`];
    // The stack's first line repeats the message.
    const frames = oneLine(stack.split('\n').slice(1).join('\n'));
    if (frames) parts.push(`stack: ${frames}`);
    const components = oneLine(componentStack ?? '');
    if (components) parts.push(`components: ${components}`);
    let line = clip(parts.join(' || '), MAX_LINE);
    if (logged === MAX_LOGGED) {
      line += ' || further render errors of this run are not logged';
    }
    void diagLogEvent('app', 'error', line).catch(() => {});
    return true;
  } catch {
    return false;
  }
}

export interface RenderErrorDetailsInput {
  scope: string;
  error: unknown;
  componentStack?: string | null;
  /** The app's version and the like, one per line (`Version: 0.48.0`). */
  context?: string[];
}

/** The text "Copy details" puts on the clipboard: enough for a bug report, nothing of the notes. */
export function formatRenderErrorDetails({
  scope,
  error,
  componentStack,
  context = [],
}: RenderErrorDetailsInput): string {
  const { name, message, stack } = describeError(error);
  const lines = [
    'Brulion — render error',
    `Where: ${scope}`,
    `Time: ${new Date().toISOString()}`,
    ...context,
    `Error: ${message ? `${name}: ${message}` : name}`,
  ];
  if (stack.trim()) {
    lines.push('', 'Stack:', stack.trim());
  }
  if (componentStack && componentStack.trim()) {
    lines.push('', 'Components:', componentStack.trim());
  }
  return `${lines.join('\n')}\n`;
}

/** The name of the boundary that caught the error, when it is one of ours. */
function scopeOfBoundary(boundary: unknown): string | null {
  const label = (boundary as { logScope?: unknown } | null | undefined)?.logScope;
  return typeof label === 'string' && label ? label : null;
}

export interface RenderErrorRootHooks {
  /** Runs after an error that no boundary caught was logged: React has emptied the root. */
  onFatal?: (error: unknown) => void;
}

/**
 * `createRoot`'s options that write render errors into the event log: `onCaughtError` (a
 * boundary took it; the boundary itself reports the same error and only one line is written)
 * and `onUncaughtError` (nothing took it and React removed the whole tree). Both keep the
 * console's line React would have printed without them.
 */
export function renderErrorRootOptions(
  hooks: RenderErrorRootHooks = {},
): Pick<RootOptions, 'onCaughtError' | 'onUncaughtError'> {
  return {
    onCaughtError(error, errorInfo) {
      try {
        const scope = scopeOfBoundary(errorInfo.errorBoundary) ?? 'boundary';
        if (recordRenderError(scope, error, errorInfo.componentStack, 'caught')) {
          console.error(error, errorInfo.componentStack ?? '');
        }
      } catch {
        // Logging must not fail the render that shows the error.
      }
    },
    onUncaughtError(error, errorInfo) {
      try {
        recordRenderError('root', error, errorInfo.componentStack, 'uncaught');
        console.error(error, errorInfo.componentStack ?? '');
      } catch {
        // As above.
      }
      try {
        hooks.onFatal?.(error);
      } catch {
        // The last resort failed too: there is nothing left to show it with.
      }
    },
  };
}

/** Tests start from an empty memory of what was logged. */
export function resetRenderErrorLogForTests(): void {
  lastLoggedAt.clear();
  logged = 0;
}
