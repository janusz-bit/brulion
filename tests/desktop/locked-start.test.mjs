// SPDX-License-Identifier: MIT
//
// The real desktop app with a PIN (App Lock) is started again: it shows its lock screen, in the
// language chosen before, and gives nothing of the notebook to a script. (Until 0.53.0 it showed
// "Application is locked" with a "Try again" that could not help: nobody got in any more.)
//
// A script cannot enter the PIN, a locked app takes nothing but `state` and `quit`: on Linux the
// keys of the X display do, in the quick capture window and in a note's own. (The unlock is tested in
// the browser edition too, tests/web/wasm-app.e2e.mjs, and in
// web/src/shell/{lockedStart,appLockWindows}.test.tsx.)
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { after, afterEach, test } from 'node:test';
import { promisify } from 'node:util';
import { appBinary, sleep, until, useApp } from './lib/app.mjs';
import { X11Client } from './lib/x11.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const NOTE = 'Zażółć gęślą jaźń';

/** The app shows its lock screen, and `state` neither names the open note nor quotes it. */
async function assertLocked(app) {
  const state = await until(async () => {
    const now = await app.state();
    return now.openPopups?.some((popup) => popup.objectName === 'lock-screen-overlay') ? now : null;
  }, 'the app shows its lock screen');
  assert.equal(state.openPopups.length, 1, JSON.stringify(state.openPopups));
  assert.ok(!JSON.stringify(state).includes(NOTE), JSON.stringify(state));
  assert.equal(state.pageId, '');
  assert.equal(state.pageTitle, '');
  assert.equal(state.locked, true);
  await assert.rejects(app.find({ type: 'button' }), { code: 'locked' });
  return state;
}

test('an app with a PIN starts at its lock screen', async () => {
  let app = await session.app();
  await app.writeNote(`${NOTE}.md`, '- Żółw błotny mieszka w stawie\n');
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
  await app.key('Escape');
  await app.waitFor({ objectName: 'applock-modal', gone: true });

  await until(async () => {
    await app.control.call('open', { ref: NOTE }).catch(() => {});
    return (await app.state()).pageTitle === NOTE;
  }, 'the note is open');
  await app.control.call('command', { id: 'lock-vault' });
  await assertLocked(app);

  app = await session.restart([], { locked: true });
  assert.equal((await assertLocked(app)).language, 'de');
});

test('quick capture of a locked app opens it, and saves what is typed', async (t) => {
  if (process.platform !== 'linux') {
    t.skip('the PIN is typed with the keys of the X display');
    return;
  }
  const app = await session.app();
  assert.equal((await app.state()).locked, true);
  const x11 = await X11Client.connect(process.env.DISPLAY);
  try {
    await x11.watchSubstructure();
    // As the tray's "Quick Capture" does; a link in another program starts the app once more.
    const [capture] = await Promise.all([
      x11.waitForMappedWindow({ minWidth: 380, minHeight: 300 }),
      promisify(execFile)(appBinary(), ['brulion://capture'], {
        env: session.profile().environment(),
      }),
    ]);
    await x11.warpPointer(capture.x + capture.width - 8, capture.y + capture.height - 8);
    // A quick hand does not wait for the lock screen: from the first moment on, before the window
    // knows of the lock, no text takes the digits.
    for (let i = 0; i < 60; i++) {
      await x11.pressKeys(...'4829');
      await sleep(20);
    }
    await until(async () => {
      await x11.pressKeys('Control+a', '4', '8', '2', '9', 'Enter');
      await sleep(1_000);
      return !(await app.state()).locked;
    }, 'the PIN typed in the quick capture window opens the app');
    // The main window opens with it.
    await app.waitFor({ objectName: 'lock-screen-overlay', gone: true });
    await app.idle();
    assert.deepEqual((await app.state()).openPopups, []);

    await x11.pressKeys(...'mleko', 'Control+Enter');
    const journal = await until(async () => {
      const text = await app.read(await app.journalFile());
      return text.includes('mleko') ? text : null;
    }, 'the captured text is in the journal');
    assert.match(journal, /^- mleko$/m, 'the captured text is there alone, without the PIN');
  } finally {
    await x11.warpPointer(x11.width - 1, x11.height - 1);
    x11.close();
  }
});

test("what is typed in a note's own window when another locks the app is saved after the unlock", async (t) => {
  if (process.platform !== 'linux') {
    t.skip('keys go to a window of its own through the X display alone');
    return;
  }
  const app = await session.app();
  assert.equal((await app.state()).locked, false);
  const x11 = await X11Client.connect(process.env.DISPLAY);
  try {
    await x11.watchSubstructure();
    await until(async () => {
      await app.control.call('open', { ref: NOTE }).catch(() => {});
      return (await app.state()).pageTitle === NOTE;
    }, 'the note is open');
    const [page] = await Promise.all([
      x11.waitForMappedWindow({ minWidth: 900, minHeight: 700 }),
      app.control.call('command', { id: 'page-open-window' }),
    ]);
    // The empty paper right under the blocks: a click there opens the "add a block" row.
    await x11.warpPointer(page.x + page.width / 2, page.y + Math.round(page.height * 0.55));
    const note = () => app.read(`${NOTE}.md`);
    await until(async () => {
      await x11.click();
      await sleep(300);
      await x11.pressKeys(...'woda', 'Enter');
      await sleep(700);
      return (await note()).includes('woda');
    }, 'the window takes a block');

    await x11.pressKeys(...'mleko');
    await sleep(300);
    await app.control.call('command', { id: 'lock-vault' });
    await until(async () => (await app.state()).locked, 'the main window locked the app');
    assert.ok(!(await note()).includes('mleko'), 'the text was saved before the lock');
    await until(async () => {
      await x11.pressKeys('Control+a', '4', '8', '2', '9', 'Enter');
      await sleep(1_000);
      return !(await app.state()).locked;
    }, "the PIN typed in the note's window opens the app");
    const saved = await until(async () => {
      const text = await note();
      return text.includes('mleko') ? text : null;
    }, 'the text typed before the lock is in the note');
    assert.match(saved, /^- mleko$/m);
    assert.equal(saved.split('mleko').length, 2, saved);
    assert.ok(!saved.includes('4829'), saved);
  } finally {
    await x11.warpPointer(x11.width - 1, x11.height - 1);
    x11.close();
  }
});
