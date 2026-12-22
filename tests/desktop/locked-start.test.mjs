// SPDX-License-Identifier: MIT
//
// The real desktop app with a PIN (App Lock) is started again: it shows its lock screen, in the
// language chosen before, and gives nothing of the notebook to a script. (Until 0.53.0 it showed
// "Application is locked" with a "Try again" that could not help: nobody got in any more.)
//
// A script cannot enter the PIN, a locked app takes nothing but `state` and `quit`: the unlock and
// the notebook after it are tested in the browser edition (tests/web/wasm-app.e2e.mjs) and in
// web/src/shell/lockedStart.test.tsx.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

test('an app with a PIN starts at its lock screen', async () => {
  let app = await session.app();
  // German: neither what a new profile has nor what the machine is likely to have.
  await app.control.call('navigate', { route: 'settings' });
  await app.click({ objectName: 'settings-nav-language' });
  await app.click({ objectName: 'settings-lang-de' });
  await until(async () => (await app.state()).language === 'de', 'the app is in German');
  await app.control.call('command', { id: 'open-applock' });
  await app.waitFor({ objectName: 'applock-modal' });
  for (const field of ['applock-new-input', 'applock-confirm-input']) {
    await app.click({ objectName: field });
    await app.type('4829');
  }
  await app.click({ objectName: 'applock-save-btn' });
  await app.waitFor({ objectName: 'applock-remove-btn' });

  app = await session.restart([], { locked: true });
  const state = await until(async () => {
    const now = await app.state();
    return now.openPopups?.length > 0 ? now : null;
  }, 'the locked app shows a dialog');
  assert.deepEqual(
    state.openPopups.map((popup) => popup.objectName),
    ['lock-screen-overlay'],
  );
  assert.equal(state.language, 'de');
  await assert.rejects(app.find({ type: 'button' }), { code: 'locked' });
});
