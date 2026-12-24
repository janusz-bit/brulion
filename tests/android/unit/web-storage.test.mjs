// SPDX-License-Identifier: MIT

import assert from 'node:assert/strict';
import { mock, test } from 'node:test';
import { BrulionApp } from '../lib/app.mjs';

const KEY = 'brulion.fontScale';

/**
 * An app whose `localStorage` reaches the disk as Chromium's does (StorageAreaImpl): 5 s after a
 * change, but the second write of a process a minute after its start at the earliest, the third
 * after two. What has not been written when the process ends is lost. A page that has only begun to
 * load refuses its storage.
 */
function appWithStorage(disk) {
  const app = new BrulionApp({ adb: null, artifactsDir: '' });
  const state = { disk: { ...disk }, page: null, starts: 0 };
  let started = 0;
  let loading = false;
  let writes = 0;
  let pending = null;
  const change = (apply) => {
    apply(state.page);
    pending ??= setTimeout(
      () => {
        state.disk = { ...state.page };
        writes += 1;
        pending = null;
      },
      Math.max(5_000, started + writes * 60_000 - Date.now()),
    );
  };
  const localStorage = {
    getItem: (key) => state.page[key] ?? null,
    setItem: (key, value) => change((page) => (page[key] = value)),
    removeItem: (key) => key in state.page && change((page) => delete page[key]),
  };
  app.forceStop = async () => {
    clearTimeout(pending);
    pending = null;
    state.page = null;
  };
  app.launch = async () => {
    if (state.page) return; // It only comes to the front.
    state.page = { ...state.disk };
    state.starts += 1;
    started = Date.now();
    loading = true;
    writes = 0;
  };
  app.evaluate = async (fn, ...args) => {
    if (loading) {
      loading = false;
      throw new Error('page evaluation failed: SecurityError');
    }
    globalThis.window = { localStorage };
    try {
      return fn(...args);
    } finally {
      delete globalThis.window;
    }
  };
  return { app, state };
}

/** Lets `promise` settle with its waits passing at once. */
async function settled(promise) {
  let done = false;
  promise.finally(() => (done = true)).catch(() => {});
  while (!done) {
    await new Promise((resolve) => setImmediate(resolve));
    mock.timers.tick(250);
  }
  return promise;
}

test('an entry the running process has just written is not there at the next start', async (t) => {
  mock.timers.enable({ apis: ['setTimeout', 'Date'] });
  t.after(() => mock.timers.reset());
  const { app, state } = appWithStorage({ 'brulion.język': 'pl' });
  await app.launch();
  await settled(app.waitFor((key) => window.localStorage.setItem(key, '1.1') ?? true, { args: [KEY] }));
  mock.timers.tick(9_000);
  assert.equal(state.disk[KEY], '1.1');

  await settled(app.removeStored(KEY));
  assert.deepEqual(state.page, { 'brulion.język': 'pl' }, 'the app runs without the entry');
  await app.forceStop();
  await app.launch();
  assert.deepEqual(state.page, { 'brulion.język': 'pl' }, 'and starts without it');
});

test('with nothing stored one start is enough', async (t) => {
  mock.timers.enable({ apis: ['setTimeout', 'Date'] });
  t.after(() => mock.timers.reset());
  const { app, state } = appWithStorage({});
  await settled(app.removeStored(KEY));
  assert.equal(state.starts, 1);
});
