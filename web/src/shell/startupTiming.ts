import { diagLogEvent } from '@/rpc';

/*
 * The WebView's side of the cold-start timeline (the Rust side logs `.setup()`'s phases and the
 * first `app.bootstrap`): marks on the Performance timeline, read by the Android E2E lane over
 * DevTools, and one line in the diagnostics log (Settings → Logs) once the app is interactive.
 */

const PREFIX = 'brulion:';
let reported = false;

function perf(): Performance | undefined {
  return typeof performance !== 'undefined' && typeof performance.mark === 'function'
    ? performance
    : undefined;
}

/** Marks a startup moment (`brulion:<name>`) once; later marks of the same name are ignored. */
export function markStartup(name: 'boot' | 'runtime' | 'interactive'): void {
  const p = perf();
  if (!p || p.getEntriesByName(PREFIX + name, 'mark').length > 0) return;
  p.mark(PREFIX + name);
}

function at(name: string): number | null {
  const entry = perf()?.getEntriesByName(PREFIX + name, 'mark')[0];
  return entry ? Math.round(entry.startTime) : null;
}

/**
 * Marks the app interactive (its first frame with the notebook's dictionary) and logs the
 * startup line once per page load. Returns the line, or `null` when already reported.
 */
export function reportInteractive(): string | null {
  if (reported) return null;
  reported = true;
  markStartup('interactive');
  const fmt = (ms: number | null) => (ms === null ? '?' : `${ms} ms`);
  const line =
    `startup: webview interactive ${fmt(at('interactive'))} after navigation start ` +
    `(script ${fmt(at('boot'))}, runtime ${fmt(at('runtime'))})`;
  void diagLogEvent('app', 'info', line).catch(() => {});
  return line;
}

/** Test hook: forget that the line was reported. */
export function resetStartupTimingForTests(): void {
  reported = false;
  const p = perf();
  if (p && typeof p.clearMarks === 'function') {
    for (const name of ['boot', 'runtime', 'interactive']) p.clearMarks(PREFIX + name);
  }
}
