// SPDX-License-Identifier: MIT
//
// Files the app cannot read, in the real app (docs/TAURI.md "Damaged files in `.brulion`"): the
// habits, the macros and the app lock say so instead of looking empty, and nothing is written over
// them. The app lock is damaged before a start of its own: what the shell tells during a start
// reached nobody once, as the page did not listen yet, and no test of either side alone showed it.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const DAMAGED = '{"habits":[{"id":"hab-1","name":"Ćwiczenia żół';
const STILL_UNREAD = 'Nadal nie udało się odczytać pliku';
const APP_LOCK_UNREAD = 'Nie udało się odczytać pliku blokady aplikacji';

const toastTexts = async (app) => (await app.state()).lastToasts.map((toast) => toast.text);

/** Every file called `name` below the profile's folders. */
function filesNamed(name) {
  const found = [];
  for (const folder of session.profile().folders.filter((each) => fs.existsSync(each))) {
    for (const entry of fs.readdirSync(folder, { recursive: true, withFileTypes: true })) {
      if (entry.isFile() && entry.name === name) {
        found.push(path.join(entry.parentPath, name));
      }
    }
  }
  return found;
}

async function setPin(app) {
  for (const field of ['applock-new-input', 'applock-confirm-input']) {
    await app.click({ objectName: field });
    await app.type('4829');
  }
  await app.click({ objectName: 'applock-save-btn' });
  await app.waitFor({ objectName: 'applock-remove-btn' });
}

/**
 * Clicks "Try again" while it is there. The watcher may have the file read again first: then the
 * message goes, and the button with it, before the click or during it.
 */
async function readAgain(app, objectName) {
  const [button] = await app.find({ objectName });
  if (!button) return;
  await app.control.call('click', { handle: button.handle }).catch(async (err) => {
    if (await app.exists({ objectName })) throw err;
  });
}

test('a damaged file of habits is told in the view, and read again on request', async () => {
  const app = await session.app();
  const file = path.join(await app.vault(), '.brulion', 'habits.json');
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, DAMAGED);

  await app.control.call('navigate', { route: 'habits' });
  await app.waitFor({ objectName: 'habits-file-problem' });
  assert.ok(await app.exists({ text: 'habits.json' }), 'the message names the file');
  for (const objectName of ['habits-kpi-strip', 'habits-today-summary', 'habits-empty-state']) {
    assert.equal(await app.exists({ objectName }), false, `${objectName} beside the message`);
  }
  await app.key('n');
  assert.deepEqual((await app.state()).openPopups, []);

  await app.click({ objectName: 'habits-file-retry-btn' });
  await until(async () => (await toastTexts(app)).includes(STILL_UNREAD), 'the retry says it failed');
  assert.equal((await app.state()).focusedItem?.objectName, 'habits-file-retry-btn');
  assert.equal(fs.readFileSync(file, 'utf8'), DAMAGED);

  fs.renameSync(file, `${file}.old`);
  await readAgain(app, 'habits-file-retry-btn');
  await app.waitFor({ objectName: 'habits-file-problem', gone: true });
  await app.waitFor({ objectName: 'habits-kpi-strip' });
  // (The watcher may have read the file before the button's own answer, which moves the focus.)
  await until(async () => (await app.state()).focusedItem?.text === 'Nawyki', 'the focus is on the heading');
});

test('a damaged file of macros is told above both panes of the Macros window', async () => {
  const app = await session.app();
  const file = path.join(await app.vault(), '.brulion', 'macros.json');
  fs.writeFileSync(file, DAMAGED);

  await app.control.call('command', { id: 'manage-macros' });
  await app.waitFor({ objectName: 'macro-file-problem' });
  assert.ok(await app.exists({ text: 'macros.json' }), 'the message names the file');

  fs.renameSync(file, `${file}.old`);
  await readAgain(app, 'macro-file-retry-btn');
  await app.waitFor({ objectName: 'macro-file-problem', gone: true });
  await app.key('Escape');
  await until(async () => (await app.state()).openPopups.length === 0, 'the Macros window closes');
});

test('an app lock that cannot be read is told at the start, until there is a new PIN', async () => {
  let app = await session.app();
  await app.control.call('command', { id: 'open-applock' });
  await app.waitFor({ objectName: 'applock-modal' });
  await setPin(app);
  const [file, ...others] = filesNamed('applock.json');
  assert.deepEqual(others, []);
  const whole = fs.readFileSync(file);
  const half = whole.subarray(0, whole.length / 2);
  fs.writeFileSync(file, half);

  app = await session.restart();
  const toast = { type: 'status', text: APP_LOCK_UNREAD };
  await app.waitFor(toast);
  assert.deepEqual(fs.readFileSync(file), half);

  // The window says it from then on: on a phone the toast lay on its buttons.
  await app.control.call('command', { id: 'open-applock' });
  await app.waitFor({ objectName: 'applock-file-problem' });
  await app.waitFor({ ...toast, gone: true });
  await setPin(app);
  await app.waitFor({ objectName: 'applock-file-problem', gone: true });
  assert.equal(JSON.parse(fs.readFileSync(file, 'utf8')).enabled, true);
});
