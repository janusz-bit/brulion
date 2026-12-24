// SPDX-License-Identifier: MIT

import assert from 'node:assert/strict';
import { mock, test } from 'node:test';
import { PACKAGE } from '../lib/adb.mjs';
import { BrulionApp } from '../lib/app.mjs';

/**
 * A device whose `am force-stop` ends the app's process. The first `restarts` times Android was
 * just binding the service of a job of the app and starts a new process for it, 50 ms after the
 * old one is gone. That one stays: only another `am force-stop` ends it.
 */
function device({ pid, restarts }) {
  const state = { pid, stops: 0 };
  const adb = {
    async shell(command) {
      assert.equal(command, `am force-stop ${PACKAGE}`);
      state.stops += 1;
      const next = 5700 + state.stops;
      const restarted = state.stops <= restarts;
      setTimeout(() => {
        state.pid = null;
        if (restarted) setTimeout(() => (state.pid = next), 50);
      }, 90);
    },
    async pidOf() {
      return state.pid;
    },
    async removeForward() {},
  };
  return { app: new BrulionApp({ adb, artifactsDir: '' }), state };
}

/** Lets `promise` settle with its waits passing at once. */
async function settled(promise) {
  let done = false;
  promise.finally(() => (done = true)).catch(() => {});
  while (!done) {
    await new Promise((resolve) => setImmediate(resolve));
    mock.timers.tick(10);
  }
  return promise;
}

test('one force-stop is enough when the process stays gone', async (t) => {
  mock.timers.enable({ apis: ['setTimeout', 'Date'] });
  t.after(() => mock.timers.reset());
  const { app, state } = device({ pid: 5619, restarts: 0 });
  await settled(app.forceStop());
  assert.deepEqual(state, { pid: null, stops: 1 });
});

test('a process that Android starts anew for a job is stopped too', async (t) => {
  mock.timers.enable({ apis: ['setTimeout', 'Date'] });
  t.after(() => mock.timers.reset());
  const { app, state } = device({ pid: 5619, restarts: 2 });
  await settled(app.forceStop());
  assert.deepEqual(state, { pid: null, stops: 3 });
});
