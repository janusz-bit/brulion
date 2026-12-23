// SPDX-License-Identifier: MIT
//
// The driver itself (lib/app.mjs): each profile has the page's own storage (`localStorage`) for
// itself. The page keeps the look of a view there — here, whether the filters of Tasks are open —
// and on macOS WebKit put it into the account's home folder, so a file of tests got what the files
// before it had left.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { App, Profile } from './lib/app.mjs';

/** Starts the app with `profile`, runs `steps` with it and stops it. */
async function withApp(profile, steps) {
  const app = await App.start(profile);
  try {
    await steps(app);
  } catch (error) {
    console.error(app.log());
    throw error;
  } finally {
    await app.stop();
  }
}

async function filtersShown(app) {
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ objectName: 'tasks-filter-toggle' });
  await app.idle();
  return app.exists({ objectName: 'tasks-filter-search' });
}

test("what the page stores outlives a restart and does not reach another profile's app", async () => {
  const first = new Profile();
  try {
    await withApp(first, async (app) => {
      await app.finishSetup();
      assert.equal(await filtersShown(app), false, 'a new profile starts with the filters closed');
      await app.click({ objectName: 'tasks-filter-toggle' });
      await app.waitFor({ objectName: 'tasks-filter-search' });
    });
    await withApp(first, async (app) => {
      assert.equal(await filtersShown(app), true, 'the open filters were stored');
    });
  } finally {
    first.remove();
  }

  // (Not made earlier: on Windows a new profile empties the one before it.)
  const second = new Profile();
  try {
    await withApp(second, async (app) => {
      await app.finishSetup();
      assert.equal(await filtersShown(app), false, 'the storage is of another profile');
    });
  } finally {
    second.remove();
  }
});
