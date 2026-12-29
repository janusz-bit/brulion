/**
 * Bounded in-memory log of uncaught JS errors (`error` and `unhandledrejection`) on `window`.
 *
 * Kept in the entry chunk with zero imports so `main.tsx` can install it before anything else
 * runs, and without pulling the RPC layer into unit tests. Nothing is written to disk or sent
 * over the network; read through `app state` (`jsErrors`) on desktop and
 * `window.__BRULION_JS_ERRORS__.snapshot()` in the browser and Android WebView.
 */

export type JsErrorKind = 'error' | 'unhandledrejection';

export interface JsErrorEntry {
  kind: JsErrorKind;
  /** One line, at most 300 UTF-16 units, well-formed: `TypeError: x is undefined`. */
  message: string;
  /** The script's file name without folder, query or fragment (`index-B7f2.js`); '' unknown. */
  source: string;
  /** 1-based; 0 when unknown. */
  line: number;
  column: number;
  /** When it was recorded (ISO 8601, UTC). */
  at: string;
}

export interface JsErrorSnapshot {
  /** When the listeners were installed; null on a page that did not install them. */
  since: string | null;
  /** Every uncaught error since then, also those no longer in `entries`. */
  count: number;
  /** The newest 20, oldest first. */
  entries: JsErrorEntry[];
  /** Events that are no errors of the app: the browser's ResizeObserver loop notifications. */
  ignored: number;
}

export interface JsErrorHandle {
  readonly snapshot: () => JsErrorSnapshot;
  readonly reset: () => void;
}

declare global {
  interface Window {
    __BRULION_JS_ERRORS__?: JsErrorHandle;
  }
}

export const JS_ERROR_LOG_SIZE = 20;
export const JS_ERROR_MESSAGE_MAX = 300;
const JS_ERROR_SOURCE_MAX = 120;
const UNDESCRIBABLE_MESSAGE = 'An error that could not be described';

const IGNORED_RESIZE_OBSERVER_MESSAGES = new Set([
  'ResizeObserver loop completed with undelivered notifications',
  'ResizeObserver loop limit exceeded',
]);

let installedStop: (() => void) | null = null;
let since: string | null = null;
let count = 0;
let ignored = 0;
let entries: JsErrorEntry[] = [];

function toWellFormed(text: string): string {
  let out = '';
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      const next = i + 1 < text.length ? text.charCodeAt(i + 1) : 0;
      if (next >= 0xdc00 && next <= 0xdfff) {
        out += text.slice(i, i + 2);
        i += 1;
      } else {
        out += '\uFFFD';
      }
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      out += '\uFFFD';
    } else {
      out += text[i];
    }
  }
  return out;
}

function truncateWellFormed(wellFormed: string, maxLen: number, ellipsis: boolean): string {
  if (wellFormed.length <= maxLen) {
    return wellFormed;
  }
  let end = ellipsis ? maxLen - 1 : maxLen;
  if (end > 0) {
    const lastCode = wellFormed.charCodeAt(end - 1);
    if (lastCode >= 0xd800 && lastCode <= 0xdbff) {
      end -= 1;
    }
  }
  return ellipsis ? `${wellFormed.slice(0, end)}…` : wellFormed.slice(0, end);
}

function normalizeMessage(raw: string): string {
  const singleLine = raw.replace(/\s+/g, ' ').trim();
  const wellFormed = toWellFormed(singleLine || 'Unknown error');
  return truncateWellFormed(wellFormed, JS_ERROR_MESSAGE_MAX, true);
}

function normalizeSource(raw: unknown): string {
  if (typeof raw !== 'string' || !raw) {
    return '';
  }
  let s = raw;
  const hashIdx = s.indexOf('#');
  if (hashIdx >= 0) {
    s = s.slice(0, hashIdx);
  }
  const queryIdx = s.indexOf('?');
  if (queryIdx >= 0) {
    s = s.slice(0, queryIdx);
  }
  const sepIdx = Math.max(s.lastIndexOf('/'), s.lastIndexOf('\\'));
  if (sepIdx >= 0) {
    s = s.slice(sepIdx + 1);
  }
  const cleaned = toWellFormed(s.replace(/\s+/g, ' ').trim());
  return truncateWellFormed(cleaned, JS_ERROR_SOURCE_MAX, false);
}

function normalizePos(raw: unknown): number {
  if (typeof raw !== 'number' || !Number.isFinite(raw) || raw < 0) {
    return 0;
  }
  return Math.floor(raw);
}

interface StackFramePos {
  source: string;
  line: number;
  column: number;
}

function firstFrameFromStack(stack: unknown): StackFramePos {
  if (typeof stack !== 'string' || !stack) {
    return { source: '', line: 0, column: 0 };
  }
  const lines = stack.split(/\r?\n/);
  for (const rawLine of lines) {
    const v8Match = /^\s*at\s+(?:.*?\((.+):(\d+):(\d+)\)|(.+):(\d+):(\d+))\s*$/.exec(rawLine);
    if (v8Match) {
      const file = v8Match[1] ?? v8Match[4] ?? '';
      const line = Number(v8Match[2] ?? v8Match[5]);
      const col = Number(v8Match[3] ?? v8Match[6]);
      return {
        source: normalizeSource(file),
        line: normalizePos(line),
        column: normalizePos(col),
      };
    }
    const webkitMatch = /^\s*[^@]*@(.+):(\d+):(\d+)\s*$/.exec(rawLine);
    if (webkitMatch) {
      return {
        source: normalizeSource(webkitMatch[1]),
        line: normalizePos(Number(webkitMatch[2])),
        column: normalizePos(Number(webkitMatch[3])),
      };
    }
  }
  return { source: '', line: 0, column: 0 };
}

function safeReadStack(value: unknown): StackFramePos {
  try {
    if (value !== null && typeof value === 'object') {
      const stack = (value as { stack?: unknown }).stack;
      return firstFrameFromStack(stack);
    }
    return { source: '', line: 0, column: 0 };
  } catch {
    return { source: '', line: 0, column: 0 };
  }
}

function describeValue(value: unknown): string {
  try {
    if (typeof value === 'string') {
      return value;
    }
    if (value === null || value === undefined || typeof value !== 'object') {
      return String(value);
    }
    const record = value as { name?: unknown; message?: unknown };
    if (value instanceof Error || typeof record.message === 'string') {
      const name = typeof record.name === 'string' && record.name.trim() ? record.name.trim() : 'Error';
      const msg = typeof record.message === 'string' ? record.message.trim() : '';
      return msg ? `${name}: ${msg}` : name;
    }
    try {
      const serialized = JSON.stringify(value);
      return typeof serialized === 'string' ? serialized : '[object Object]';
    } catch {
      return '[object Object]';
    }
  } catch {
    return UNDESCRIBABLE_MESSAGE;
  }
}

function isIgnoredResizeObserverError(event: Event): boolean {
  try {
    const errEvent = event as ErrorEvent;
    if (errEvent.error != null) {
      return false;
    }
    if (typeof errEvent.message !== 'string') {
      return false;
    }
    const normalized = errEvent.message.trim().replace(/\.$/, '');
    return IGNORED_RESIZE_OBSERVER_MESSAGES.has(normalized);
  } catch {
    return false;
  }
}

function pushEntry(entry: JsErrorEntry): void {
  count += 1;
  if (entries.length >= JS_ERROR_LOG_SIZE) {
    entries.shift();
  }
  entries.push(entry);
}

function handleWindowError(event: Event): void {
  try {
    if (isIgnoredResizeObserverError(event)) {
      ignored += 1;
      return;
    }
    const errEvent = event as ErrorEvent;
    const errObj = errEvent.error;
    let rawMessage: string;
    if (errObj !== null && errObj !== undefined) {
      rawMessage = describeValue(errObj);
    } else if (typeof errEvent.message === 'string' && errEvent.message.trim()) {
      rawMessage = errEvent.message;
    } else {
      rawMessage = 'Unknown error';
    }

    let source = normalizeSource(errEvent.filename);
    let line = normalizePos(errEvent.lineno);
    let column = normalizePos(errEvent.colno);
    if (!source) {
      const fromStack = safeReadStack(errObj);
      if (fromStack.source) {
        source = fromStack.source;
        if (!line) line = fromStack.line;
        if (!column) column = fromStack.column;
      }
    }

    pushEntry({
      kind: 'error',
      message: normalizeMessage(rawMessage),
      source,
      line,
      column,
      at: new Date().toISOString(),
    });
  } catch {
    pushEntry({
      kind: 'error',
      message: UNDESCRIBABLE_MESSAGE,
      source: '',
      line: 0,
      column: 0,
      at: new Date().toISOString(),
    });
  }
}

function handleUnhandledRejection(event: Event): void {
  try {
    const rejEvent = event as { reason?: unknown };
    const reason = rejEvent.reason;
    const rawMessage = describeValue(reason);
    const pos = safeReadStack(reason);
    pushEntry({
      kind: 'unhandledrejection',
      message: normalizeMessage(rawMessage),
      source: pos.source,
      line: pos.line,
      column: pos.column,
      at: new Date().toISOString(),
    });
  } catch {
    pushEntry({
      kind: 'unhandledrejection',
      message: UNDESCRIBABLE_MESSAGE,
      source: '',
      line: 0,
      column: 0,
      at: new Date().toISOString(),
    });
  }
}

/** A copy: changing it changes nothing here. */
export function getJsErrorSnapshot(): JsErrorSnapshot {
  return {
    since,
    count,
    entries: entries.map((entry) => ({ ...entry })),
    ignored,
  };
}

/**
 * Clears collected error entries and counters for a fresh test flow without removing installed
 * `window` listeners. Refreshes `since` when listeners are active; keeps `since` as `null` when
 * not installed.
 */
export function resetJsErrorLog(): void {
  count = 0;
  ignored = 0;
  entries = [];
  if (installedStop) {
    since = new Date().toISOString();
  }
}

/**
 * Starts an empty log and listens on `window`; answers how to stop.
 * A second call while installed adds nothing and answers the same stop.
 */
export function installJsErrorLog(): () => void {
  if (installedStop) {
    return installedStop;
  }
  since = new Date().toISOString();
  count = 0;
  ignored = 0;
  entries = [];

  if (typeof window !== 'undefined') {
    window.addEventListener('error', handleWindowError);
    window.addEventListener('unhandledrejection', handleUnhandledRejection);
    window.__BRULION_JS_ERRORS__ = Object.freeze({
      snapshot: getJsErrorSnapshot,
      reset: resetJsErrorLog,
    });
  }

  let stopped = false;
  const stop = (): void => {
    if (stopped) {
      return;
    }
    stopped = true;
    if (installedStop === stop) {
      installedStop = null;
    }
    since = null;
    if (typeof window !== 'undefined') {
      window.removeEventListener('error', handleWindowError);
      window.removeEventListener('unhandledrejection', handleUnhandledRejection);
      delete window.__BRULION_JS_ERRORS__;
    }
  };
  installedStop = stop;
  return stop;
}
