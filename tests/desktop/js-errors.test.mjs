// Unit tests for tests/desktop/lib/js-errors.mjs and appAfterEach (starts no app).
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { App, appAfterEach } from './lib/app.mjs';
import { assertJsErrorsShape, formatJsErrors, freshJsErrors } from './lib/js-errors.mjs';

function makeEntry(overrides = {}) {
  return {
    kind: 'error',
    message: 'TypeError: Zażółć gęślą jaźń',
    source: 'index-B7f2.js',
    line: 12,
    column: 34,
    at: '2026-12-21T00:00:01.000Z',
    ...overrides,
  };
}

function makeSnapshot(overrides = {}) {
  return {
    since: '2026-12-21T00:00:00.000Z',
    count: 0,
    entries: [],
    ignored: 0,
    ...overrides,
  };
}

test('assertJsErrorsShape accepts valid snapshots including Polish text and rejects malformed shapes', () => {
  assertJsErrorsShape(makeSnapshot());
  assertJsErrorsShape(makeSnapshot({ since: null }));
  assertJsErrorsShape(makeSnapshot({ count: 1, entries: [makeEntry()] }));

  assert.throws(() => assertJsErrorsShape(undefined), /must be an object/);
  assert.throws(() => assertJsErrorsShape('bad'), /must be an object/);
  assert.throws(() => assertJsErrorsShape(makeSnapshot({ entries: 'nope' })), /entries must be an array/);
  assert.throws(() => assertJsErrorsShape(makeSnapshot({ count: '1' })), /count must be a non-negative integer/);
  assert.throws(
    () => assertJsErrorsShape(makeSnapshot({ count: 1, entries: [makeEntry({ kind: undefined })] })),
    /entries\[0\]\.kind/,
  );
  assert.throws(
    () => assertJsErrorsShape(makeSnapshot({ since: 'not-a-date' })),
    /since must be null or an ISO timestamp/,
  );
});

test('freshJsErrors tracks seen counts, reloads, and overflow drops', () => {
  const empty = makeSnapshot();
  const first = freshJsErrors(empty, null);
  assert.deepEqual(first.fresh, []);
  assert.equal(first.missed, 0);
  assert.deepEqual(first.seen, { since: empty.since, count: 0 });

  const two = makeSnapshot({
    count: 2,
    entries: [makeEntry({ message: 'błąd 1' }), makeEntry({ message: 'błąd 2', kind: 'unhandledrejection' })],
  });
  const afterTwo = freshJsErrors(two, first.seen);
  assert.equal(afterTwo.fresh.length, 2);
  assert.equal(afterTwo.missed, 0);
  assert.equal(afterTwo.seen.count, 2);

  // Same snapshot again: nothing fresh.
  const same = freshJsErrors(two, afterTwo.seen);
  assert.deepEqual(same.fresh, []);
  assert.equal(same.missed, 0);

  // Page reloaded (different `since`): counts from zero again.
  const reloaded = makeSnapshot({
    since: '2026-12-21T00:05:00.000Z',
    count: 1,
    entries: [makeEntry({ message: 'po przeładowaniu: żółw' })],
  });
  const afterReload = freshJsErrors(reloaded, afterTwo.seen);
  assert.equal(afterReload.fresh.length, 1);
  assert.equal(afterReload.fresh[0].message, 'po przeładowaniu: żółw');
  assert.equal(afterReload.missed, 0);

  // 25 new errors when only 20 are kept: 5 missed.
  const entries20 = Array.from({ length: 20 }, (_, i) => makeEntry({ message: `err-${i + 6}` }));
  const overflow = makeSnapshot({ count: 25, entries: entries20 });
  const afterOverflow = freshJsErrors(overflow, null);
  assert.equal(afterOverflow.fresh.length, 20);
  assert.equal(afterOverflow.missed, 5);
  assert.equal(afterOverflow.fresh[0].message, 'err-6');
});

test('formatJsErrors includes counts, Polish text, position, and missed count', () => {
  const formatted = formatJsErrors([makeEntry({ message: 'RangeError: gęś i żółw' })], 3);
  assert.match(formatted, /Uncaught JS errors in desktop WebView: 4 \(3 dropped before capture\)/);
  assert.match(formatted, /error RangeError: gęś i żółw \(index-B7f2\.js:12:34, 2026-12-21T00:00:01\.000Z\)/);
});

test('appAfterEach rejects a passed test with JS errors, diagnoses an already-failed test, and handles no app', async () => {
  // No app: resolves cleanly.
  const noAppHook = appAfterEach(() => null);
  await noAppHook({ passed: true, name: 'none', filePath: 'none.test.mjs', diagnostic() {} });

  // Passed test with uncaught JS errors: rejects with the error list.
  const stubWithErrors = {
    running: true,
    async assertNoJsErrors() {
      assert.fail(formatJsErrors([makeEntry({ message: 'TypeError: zażółć' })], 0));
    },
    log() {
      return '';
    },
    async state() {
      return {};
    },
    async screenshot() {
      return '';
    },
  };
  const passedHook = appAfterEach(() => stubWithErrors);
  await assert.rejects(
    () => passedHook({ passed: true, name: 'ok-body', filePath: 'demo.test.mjs', diagnostic() {} }),
    /TypeError: zażółć/,
  );

  // Already-failed test with uncaught JS errors: resolves and records diagnostic instead of masking failure.
  const diagnostics = [];
  await passedHook({
    passed: false,
    name: 'failed-body',
    filePath: 'demo.test.mjs',
    diagnostic(msg) {
      diagnostics.push(msg);
    },
  });
  assert.equal(diagnostics.length, 1);
  assert.match(diagnostics[0], /TypeError: zażółć/);
});

test('the check is skipped only while the page does not answer', async () => {
  const error = makeSnapshot({ count: 1, entries: [makeEntry()] });
  const checked = async (state) => {
    const app = Object.assign(Object.create(App.prototype), {
      child: { exitCode: null, signalCode: null },
      control: { call: async () => state },
      seenJsErrors: null,
    });
    await app.assertNoJsErrors();
  };
  // The shell alone: its own fields, and nothing of the page's.
  await checked({ currentRoute: 'journal', vaultPath: '/notatnik' });
  // The page answers, and has no list of errors: that is no pass.
  await assert.rejects(checked({ currentRoute: 'journal', openPopups: [] }));
  await assert.rejects(checked({ currentRoute: 'journal', openPopups: [], jsErrors: error }), /Zażółć/);
});
