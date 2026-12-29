import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  getJsErrorSnapshot,
  installJsErrorLog,
  JS_ERROR_LOG_SIZE,
  JS_ERROR_MESSAGE_MAX,
  resetJsErrorLog,
} from './jsErrorLog';

const SRC = resolve(dirname(fileURLToPath(import.meta.url)), '..');

function walkNonTestSources(folder: string): string[] {
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const full = join(folder, entry.name);
    if (entry.isDirectory()) {
      return entry.name === 'wasm' || entry.name === 'test' || entry.name === '__tests__'
        ? []
        : walkNonTestSources(full);
    }
    return /\.tsx?$/.test(entry.name) && !/\.(test|spec|d)\.tsx?$/.test(entry.name) ? [full] : [];
  });
}

function hasLoneSurrogate(text: string): boolean {
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      const next = i + 1 < text.length ? text.charCodeAt(i + 1) : 0;
      if (next < 0xdc00 || next > 0xdfff) {
        return true;
      }
      i += 1;
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      return true;
    }
  }
  return false;
}

function dispatchRejection(reason: unknown, includeReason = true): void {
  const ev = new Event('unhandledrejection');
  if (includeReason) {
    Object.assign(ev, { reason, promise: Promise.resolve() });
  }
  window.dispatchEvent(ev);
}

describe('jsErrorLog', () => {
  // Vitest's jsdom environment turns uncaught window `error` events into test failures only when
  // the page has no `error` listener of its own, so each test installs in beforeEach and removes
  // the listeners in afterEach.
  let stop: (() => void) | null = null;

  beforeEach(() => {
    stop = installJsErrorLog();
  });

  afterEach(() => {
    stop?.();
    stop = null;
  });

  it('records real ErrorEvent payloads with Polish text, filename cleanup, and position', () => {
    const ev = new ErrorEvent('error', {
      error: new TypeError('Zażółć gęślą jaźń'),
      filename: 'http://tauri.localhost/assets/index-B7f2.js?v=3#x',
      lineno: 12,
      colno: 345,
    });
    window.dispatchEvent(ev);

    const snap = getJsErrorSnapshot();
    expect(snap.since).not.toBeNull();
    expect(Number.isNaN(Date.parse(snap.since!))).toBe(false);
    expect(snap.count).toBe(1);
    expect(snap.ignored).toBe(0);
    expect(snap.entries).toHaveLength(1);
    expect(snap.entries[0]).toMatchObject({
      kind: 'error',
      message: 'TypeError: Zażółć gęślą jaźń',
      source: 'index-B7f2.js',
      line: 12,
      column: 345,
    });
    expect(Number.isNaN(Date.parse(snap.entries[0]!.at))).toBe(false);
    expect(window.__BRULION_JS_ERRORS__?.snapshot()).toEqual(snap);
  });

  it('records ErrorEvents without an error object and falls back to Unknown error on empty message', () => {
    window.dispatchEvent(new ErrorEvent('error', { message: 'Script error.' }));
    window.dispatchEvent(new ErrorEvent('error', { message: '' }));

    const snap = getJsErrorSnapshot();
    expect(snap.count).toBe(2);
    expect(snap.entries[0]!.message).toBe('Script error.');
    expect(snap.entries[1]!.message).toBe('Unknown error');
  });

  it('falls back to error.stack when ErrorEvent filename is empty', () => {
    const err = new ReferenceError('żółw nie istnieje');
    err.stack = 'ReferenceError: żółw nie istnieje\n    at foo (http://tauri.localhost/assets/app-123.js:77:8)';
    window.dispatchEvent(new ErrorEvent('error', { error: err }));

    const snap = getJsErrorSnapshot();
    expect(snap.entries[0]).toMatchObject({
      kind: 'error',
      message: 'ReferenceError: żółw nie istnieje',
      source: 'app-123.js',
      line: 77,
      column: 8,
    });
  });

  it('parses all four stack frame shapes for unhandledrejection Error reasons', () => {
    const stacks: Array<[string, { source: string; line: number; column: number }]> = [
      [
        'TypeError: a\n    at f (http://tauri.localhost/assets/index-B7f2.js:12:345)\n    at g (other.js:1:1)',
        { source: 'index-B7f2.js', line: 12, column: 345 },
      ],
      [
        'f@tauri://localhost/assets/index-B7f2.js:12:345\ng@other.js:2:2',
        { source: 'index-B7f2.js', line: 12, column: 345 },
      ],
      [
        'Error: b\n    at http://localhost:1420/src/main.tsx?t=1:44:6',
        { source: 'main.tsx', line: 44, column: 6 },
      ],
      [
        'RangeError: c\n    at f (C:\\Users\\Żółw\\app\\x.js:3:9)',
        { source: 'x.js', line: 3, column: 9 },
      ],
    ];

    for (const [stack] of stacks) {
      const err = new Error('błąd stosu');
      err.stack = stack;
      dispatchRejection(err);
    }

    const snap = getJsErrorSnapshot();
    expect(snap.count).toBe(4);
    stacks.forEach(([, expected], idx) => {
      expect(snap.entries[idx]).toMatchObject({
        kind: 'unhandledrejection',
        message: 'Error: błąd stosu',
        ...expected,
      });
    });
  });

  it('describes all unhandledrejection reason kinds without throwing', () => {
    const cyclic: Record<string, unknown> = {};
    cyclic.self = cyclic;

    const throwingGetter = Object.defineProperty({}, 'message', {
      get() {
        throw new Error('getter exploded');
      },
    });

    dispatchRejection('błąd: ąćęłńóśźż');
    dispatchRejection(undefined);
    dispatchRejection(null);
    dispatchRejection(7);
    dispatchRejection({ code: 7 });
    dispatchRejection(cyclic);
    dispatchRejection(throwingGetter);
    dispatchRejection({ name: 'CustomErr', message: 'szczegół' });

    const snap = getJsErrorSnapshot();
    expect(snap.entries.map((e) => e.message)).toEqual([
      'błąd: ąćęłńóśźż',
      'undefined',
      'null',
      '7',
      '{"code":7}',
      '[object Object]',
      'An error that could not be described',
      'CustomErr: szczegół',
    ]);
  });

  it('collapses multiline messages, truncates to 300 UTF-16 units, and replaces lone surrogates', () => {
    window.dispatchEvent(new ErrorEvent('error', { message: 'linia 1\n  linia 2\r\n\tlinia 3' }));
    window.dispatchEvent(new ErrorEvent('error', { message: 'ż'.repeat(1000) }));
    // Surrogate pair '🙂' (2 UTF-16 units) straddling the 299-unit cut boundary (index 298..299).
    const boundary = `${'a'.repeat(298)}🙂xyz`;
    window.dispatchEvent(new ErrorEvent('error', { message: boundary }));
    // Lone high and low surrogates.
    window.dispatchEvent(new ErrorEvent('error', { message: `przed \ud83d i \udc00 po` }));

    const snap = getJsErrorSnapshot();
    expect(snap.entries[0]!.message).toBe('linia 1 linia 2 linia 3');
    expect(snap.entries[1]!.message.length).toBe(JS_ERROR_MESSAGE_MAX);
    expect(snap.entries[1]!.message.endsWith('…')).toBe(true);

    for (const entry of snap.entries) {
      expect(hasLoneSurrogate(entry.message)).toBe(false);
      expect(JSON.parse(JSON.stringify(entry.message))).toBe(entry.message);
      expect(entry.message.length).toBeLessThanOrEqual(JS_ERROR_MESSAGE_MAX);
    }
    expect(snap.entries[2]!.message).toBe(`${'a'.repeat(298)}…`);
    expect(snap.entries[3]!.message).toBe('przed \uFFFD i \uFFFD po');
  });

  it('normalizes all source shapes and caps length at 120 units', () => {
    const longFile = `${'a'.repeat(500)}.js`;
    const sources: Array<[string, string]> = [
      ['http://localhost:1420/assets/main.js', 'main.js'],
      ['tauri://localhost/assets/chunk-1.js', 'chunk-1.js'],
      ['file:///home/żółw/app/index.js', 'index.js'],
      ['C:\\Users\\Żółw\\AppData\\app.js', 'app.js'],
      ['blob:http://localhost:1420/550e8400-e29b-41d4-a716-446655440000', '550e8400-e29b-41d4-a716-446655440000'],
      ['https://example.com/app/mod.js?v=123#frag', 'mod.js'],
      ['', ''],
      [`https://example.com/${longFile}`, longFile.slice(0, 120)],
    ];

    for (const [filename] of sources) {
      window.dispatchEvent(new ErrorEvent('error', { message: 'm', filename, lineno: 1, colno: 2 }));
    }

    const snap = getJsErrorSnapshot();
    sources.forEach(([, expected], idx) => {
      const entry = snap.entries[idx]!;
      expect(entry.source).toBe(expected);
      expect(entry.source).not.toMatch(/[/\\?#]/);
      expect(entry.source.length).toBeLessThanOrEqual(120);
    });
  });

  it('keeps only the newest 20 entries while counting all errors', () => {
    for (let i = 1; i <= 25; i += 1) {
      window.dispatchEvent(new ErrorEvent('error', { message: `err-${i}` }));
    }
    const snap = getJsErrorSnapshot();
    expect(snap.count).toBe(25);
    expect(snap.entries).toHaveLength(JS_ERROR_LOG_SIZE);
    expect(snap.entries[0]!.message).toBe('err-6');
    expect(snap.entries[19]!.message).toBe('err-25');
  });

  it('ignores ResizeObserver loop notifications without an error object', () => {
    window.dispatchEvent(
      new ErrorEvent('error', { message: 'ResizeObserver loop completed with undelivered notifications.' }),
    );
    window.dispatchEvent(new ErrorEvent('error', { message: 'ResizeObserver loop limit exceeded' }));

    const snap = getJsErrorSnapshot();
    expect(snap.ignored).toBe(2);
    expect(snap.count).toBe(0);
    expect(snap.entries).toEqual([]);

    // Same text WITH an error object is NOT ignored.
    window.dispatchEvent(
      new ErrorEvent('error', {
        message: 'ResizeObserver loop limit exceeded',
        error: new Error('ResizeObserver loop limit exceeded'),
      }),
    );
    expect(getJsErrorSnapshot().count).toBe(1);
    expect(getJsErrorSnapshot().ignored).toBe(2);
  });

  it('handles malformed events safely and returns defensive copies', () => {
    window.dispatchEvent(new Event('error'));
    dispatchRejection(undefined, false);
    const badPos = new ErrorEvent('error', { message: 'nan pos' });
    Object.defineProperty(badPos, 'lineno', { value: Number.NaN });
    Object.defineProperty(badPos, 'colno', { value: -5 });
    window.dispatchEvent(badPos);

    const snap = getJsErrorSnapshot();
    expect(snap.count).toBe(3);
    expect(snap.entries[0]!.message).toBe('Unknown error');
    expect(snap.entries[1]!.message).toBe('undefined');
    expect(snap.entries[2]).toMatchObject({ message: 'nan pos', line: 0, column: 0 });

    snap.entries.push({
      kind: 'error',
      message: 'tampered',
      source: '',
      line: 0,
      column: 0,
      at: '',
    });
    snap.entries[0]!.message = 'mutated';
    const again = getJsErrorSnapshot();
    expect(again.entries).toHaveLength(3);
    expect(again.entries[0]!.message).toBe('Unknown error');
  });

  it('is idempotent when installed twice and cleans up completely when stopped', () => {
    const secondStop = installJsErrorLog();
    expect(secondStop).toBe(stop);

    window.dispatchEvent(new ErrorEvent('error', { message: 'once' }));
    expect(getJsErrorSnapshot().count).toBe(1);

    stop?.();
    stop = null;
    expect(window.__BRULION_JS_ERRORS__).toBeUndefined();
    expect(getJsErrorSnapshot().since).toBeNull();
  });

  it('never registers listeners or globals on module import alone', async () => {
    stop?.();
    stop = null;

    vi.resetModules();
    const addSpy = vi.spyOn(window, 'addEventListener');
    try {
      const mod = await import('./jsErrorLog');
      expect(addSpy).not.toHaveBeenCalled();
      expect(window.__BRULION_JS_ERRORS__).toBeUndefined();
      expect(mod.getJsErrorSnapshot()).toEqual({
        since: null,
        count: 0,
        entries: [],
        ignored: 0,
      });
    } finally {
      addSpy.mockRestore();
    }
  });

  it('is installed only by main.tsx, before installNativeAppFeel()', () => {
    const callers = walkNonTestSources(SRC)
      .filter((file) => /\binstallJsErrorLog\s*\(/.test(readFileSync(file, 'utf8')))
      .map((file) => relative(SRC, file))
      .sort();
    expect(callers).toEqual(['main.tsx', 'shell/jsErrorLog.ts']);

    const mainText = readFileSync(join(SRC, 'main.tsx'), 'utf8');
    const installIdx = mainText.indexOf('installJsErrorLog(');
    const nativeFeelIdx = mainText.indexOf('installNativeAppFeel(');
    expect(installIdx).toBeGreaterThan(-1);
    expect(nativeFeelIdx).toBeGreaterThan(-1);
    expect(installIdx).toBeLessThan(nativeFeelIdx);
  });

  it('resetJsErrorLog clears entries, counts, ignored counter, and refreshes since without removing listeners', () => {
    vi.useFakeTimers();
    try {
      stop?.();
      vi.setSystemTime(new Date('2026-12-22T10:00:00.000Z'));
      stop = installJsErrorLog();

      window.dispatchEvent(new ErrorEvent('error', { message: 'błąd przed resetem (ąćęłńóśźż)' }));
      window.dispatchEvent(
        new ErrorEvent('error', { message: 'ResizeObserver loop limit exceeded' }),
      );
      expect(getJsErrorSnapshot()).toMatchObject({
        since: '2026-12-22T10:00:00.000Z',
        count: 1,
        ignored: 1,
      });
      expect(getJsErrorSnapshot().entries).toHaveLength(1);

      vi.setSystemTime(new Date('2026-12-22T12:00:00.000Z'));
      resetJsErrorLog();
      expect(getJsErrorSnapshot()).toEqual({
        since: '2026-12-22T12:00:00.000Z',
        count: 0,
        entries: [],
        ignored: 0,
      });

      // Listeners remain active after reset and window handle also exposes reset().
      window.dispatchEvent(new ErrorEvent('error', { message: 'nowy błąd po resecie' }));
      expect(getJsErrorSnapshot().count).toBe(1);
      expect(getJsErrorSnapshot().entries[0]?.message).toBe('nowy błąd po resecie');

      vi.setSystemTime(new Date('2026-12-22T12:05:00.000Z'));
      window.__BRULION_JS_ERRORS__?.reset();
      expect(getJsErrorSnapshot()).toEqual({
        since: '2026-12-22T12:05:00.000Z',
        count: 0,
        entries: [],
        ignored: 0,
      });

      // Resetting while not installed keeps `since` as null.
      stop?.();
      stop = null;
      resetJsErrorLog();
      expect(getJsErrorSnapshot()).toEqual({
        since: null,
        count: 0,
        entries: [],
        ignored: 0,
      });
    } finally {
      vi.useRealTimers();
    }
  });
});
