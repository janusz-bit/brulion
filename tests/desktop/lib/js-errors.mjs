// Pure helpers for validating and formatting `state.jsErrors` in desktop E2E tests.
import assert from 'node:assert/strict';

const VALID_KINDS = new Set(['error', 'unhandledrejection']);

/**
 * Throws an AssertionError naming what is off unless `jsErrors` is a snapshot as the page makes it.
 */
export function assertJsErrorsShape(jsErrors) {
  assert.ok(
    jsErrors !== null && typeof jsErrors === 'object' && !Array.isArray(jsErrors),
    `state.jsErrors must be an object, got ${jsErrors === null ? 'null' : typeof jsErrors}`,
  );
  assert.ok(
    jsErrors.since === null || (typeof jsErrors.since === 'string' && !Number.isNaN(Date.parse(jsErrors.since))),
    `state.jsErrors.since must be null or an ISO timestamp string, got ${JSON.stringify(jsErrors.since)}`,
  );
  assert.ok(
    typeof jsErrors.count === 'number' && Number.isInteger(jsErrors.count) && jsErrors.count >= 0,
    `state.jsErrors.count must be a non-negative integer, got ${JSON.stringify(jsErrors.count)}`,
  );
  assert.ok(
    typeof jsErrors.ignored === 'number' && Number.isInteger(jsErrors.ignored) && jsErrors.ignored >= 0,
    `state.jsErrors.ignored must be a non-negative integer, got ${JSON.stringify(jsErrors.ignored)}`,
  );
  assert.ok(
    Array.isArray(jsErrors.entries),
    `state.jsErrors.entries must be an array, got ${typeof jsErrors.entries}`,
  );
  for (let i = 0; i < jsErrors.entries.length; i += 1) {
    const entry = jsErrors.entries[i];
    assert.ok(
      entry !== null && typeof entry === 'object' && !Array.isArray(entry),
      `state.jsErrors.entries[${i}] must be an object`,
    );
    assert.ok(
      typeof entry.kind === 'string' && VALID_KINDS.has(entry.kind),
      `state.jsErrors.entries[${i}].kind must be 'error' or 'unhandledrejection', got ${JSON.stringify(entry.kind)}`,
    );
    assert.ok(
      typeof entry.message === 'string',
      `state.jsErrors.entries[${i}].message must be a string, got ${typeof entry.message}`,
    );
    assert.ok(
      typeof entry.source === 'string',
      `state.jsErrors.entries[${i}].source must be a string, got ${typeof entry.source}`,
    );
    assert.ok(
      typeof entry.line === 'number' && Number.isInteger(entry.line) && entry.line >= 0,
      `state.jsErrors.entries[${i}].line must be a non-negative integer, got ${JSON.stringify(entry.line)}`,
    );
    assert.ok(
      typeof entry.column === 'number' && Number.isInteger(entry.column) && entry.column >= 0,
      `state.jsErrors.entries[${i}].column must be a non-negative integer, got ${JSON.stringify(entry.column)}`,
    );
    assert.ok(
      typeof entry.at === 'string' && !Number.isNaN(Date.parse(entry.at)),
      `state.jsErrors.entries[${i}].at must be an ISO timestamp string, got ${JSON.stringify(entry.at)}`,
    );
  }
}

/**
 * What a page reported since the last look: `{ fresh, missed, seen }`.
 * `seen` is `{ since, count }` of the last look (`null`: never); a different `since` is a page
 * loaded anew, counted from zero; `missed` is how many new ones are no longer among the 20 kept.
 */
export function freshJsErrors(jsErrors, seen) {
  const prevCount =
    seen && seen.since === jsErrors.since && jsErrors.count >= seen.count ? seen.count : 0;
  const delta = jsErrors.count - prevCount;
  const nextSeen = { since: jsErrors.since, count: jsErrors.count };
  if (delta <= 0) {
    return { fresh: [], missed: 0, seen: nextSeen };
  }
  const kept = jsErrors.entries.length;
  const take = Math.min(delta, kept);
  const fresh = jsErrors.entries.slice(kept - take);
  const missed = delta - take;
  return { fresh, missed, seen: nextSeen };
}

/**
 * The failure's text: the number, then one line per entry (`kind message (source:line:column, at)`).
 */
export function formatJsErrors(fresh, missed = 0) {
  const total = fresh.length + missed;
  const header =
    missed > 0
      ? `Uncaught JS errors in desktop WebView: ${total} (${missed} dropped before capture)`
      : `Uncaught JS errors in desktop WebView: ${total}`;
  const lines = fresh.map(
    (e) => `  ${e.kind} ${e.message} (${e.source || '<unknown>'}:${e.line}:${e.column}, ${e.at})`,
  );
  return [header, ...lines].join('\n');
}
