// SPDX-License-Identifier: MIT
//
// The Canvas view beside what happens elsewhere. A notebook with a PIN opened from it stayed an
// empty board after the unlock, with the list of the notebook before, and its other lists
// (templates, attachments …) stayed empty until the next open. The side panel kept the bookmarks of
// the notebook before, and a new one was saved with those over its own. A board whose file another
// program renamed or deleted turned empty without a word.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';
import { encodePng } from './lib/png.mjs';
import { X11Client } from './lib/x11.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const board = (text) =>
  `{\n\t"nodes":[\n\t\t{"id":"a","type":"text","text":"${text}","x":40,"y":40,"width":250,"height":100}\n\t],\n\t"edges":[]\n}`;

async function openSwitcher(app) {
  await app.click({ objectName: 'pagetree-vault-btn' });
  await app.waitFor({ objectName: 'vault-switcher-modal' });
}

async function openNotebook(app, vault) {
  await openSwitcher(app);
  await app.click({ objectName: `vault-row-${vault}` });
  await until(async () => (await app.vault()) === vault, `the notebook ${vault} is open`);
}

const bookmarksFile = (vault) => path.join(vault, '.brulion', 'bookmarks.json');

function writeBookmark(vault, title) {
  fs.mkdirSync(path.dirname(bookmarksFile(vault)), { recursive: true });
  const items = [{ id: 'bm-1', type: 'file', title, path: 'Galeria.md' }];
  fs.writeFileSync(bookmarksFile(vault), JSON.stringify({ items }));
}

/** The board the list at the top of the view names. */
const chosen = async (app) => (await app.find({ type: 'combobox' })).map((list) => list.text);

test('a board whose file another program renames gives way to one that is there', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const file = (name) => path.join(vault, `${name}.canvas`);
  fs.writeFileSync(file('Aster'), board('Ćma'));
  fs.writeFileSync(file('Żonkil'), board('Żółw'));
  await until(
    () => app.control.call('open', { ref: 'Żonkil.canvas' }).then(() => true, () => false),
    'the board is open',
  );
  await app.waitFor({ text: 'Żółw', exact: true });

  // Away for a moment, as a sync that replaces it takes it: the board stays.
  fs.rmSync(file('Żonkil'));
  await sleep(500);
  fs.writeFileSync(file('Żonkil'), board('Żółw'));
  await sleep(3_500);
  assert.equal(await app.exists({ text: 'Żółw', exact: true }), true, 'the board is still there');
  assert.equal(await app.exists({ text: 'Ćma', exact: true }), false, 'and not another one');

  fs.renameSync(file('Żonkil'), file('Żonkil stary'));
  await app.waitFor({ text: 'Ćma', exact: true });
  await until(async () => (await chosen(app)).includes('Aster'), 'the list names the board that is shown');
  assert.equal(fs.readFileSync(file('Żonkil stary'), 'utf8'), board('Żółw'));
  assert.equal(fs.existsSync(file('Żonkil')), false, 'nothing is written in its place');
});

test('a notebook with a PIN shows its board and its pictures after the unlock', async (t) => {
  if (process.platform !== 'linux') {
    t.skip('the PIN is typed with the keys of the X display');
    return;
  }
  const app = await session.app();
  const first = await app.vault();
  const second = path.posix.join(path.posix.dirname(first), 'Sejf');
  fs.mkdirSync(path.join(second, 'assets'), { recursive: true });
  fs.writeFileSync(path.join(second, 'Sejf.canvas'), board('Z sejfu: gęś'));
  fs.writeFileSync(
    path.join(second, 'assets', 'gęś.png'),
    encodePng({ width: 24, height: 16, channels: 4, data: Buffer.alloc(24 * 16 * 4, 200) }),
  );
  fs.writeFileSync(path.join(second, 'Galeria.md'), '# Galeria\n\n![[gęś.png]]\n');
  writeBookmark(first, 'Zakładka pierwszego');
  writeBookmark(second, 'Zakładka sejfu');

  await openSwitcher(app);
  const form = await app.handleOf('vault-create-form');
  const [name, folder] = await app.find({ type: 'textbox', within: form });
  await app.control.call('click', { handle: name.handle });
  await app.type('Sejf');
  await app.control.call('click', { handle: folder.handle });
  await app.key('Ctrl+a');
  await app.type(second);
  await app.key('Return');
  await until(async () => (await app.vault()) === second, 'the second notebook is open');
  await app.idle();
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

  await openNotebook(app, first);
  await app.click({ objectName: 'pagetree-tab-bookmarks' });
  await app.waitFor({ text: 'Zakładka pierwszego' });
  await app.control.call('navigate', { route: 'canvas' });
  await app.waitFor({ objectName: 'canvas-board' });
  await app.idle();
  await openSwitcher(app);
  // (The app may be locked before it has answered the click that locked it.)
  await app.click({ objectName: `vault-row-${second}` }).catch((err) => {
    if (err.code !== 'locked') throw err;
  });
  await until(async () => (await app.state()).locked, 'it opens locked');

  const x11 = await X11Client.connect(process.env.DISPLAY);
  try {
    // (Without a click: the PIN has the keyboard. The keys go to the window under the pointer.)
    await until(async () => {
      await x11.warpPointer(Math.round(x11.width / 2), 20);
      await x11.pressKeys('Control+a', '4', '8', '2', '9', 'Enter');
      // (The check of a PIN is slow in a debug build.)
      return until(async () => !(await app.state()).locked, 'the lock screen goes', 12_000);
    }, 'the PIN opens the app', 60_000);
  } finally {
    await x11.warpPointer(x11.width - 1, x11.height - 1);
    x11.close();
  }
  await app.waitFor({ objectName: 'lock-screen-overlay', gone: true });
  await app.waitFor({ text: 'Z sejfu: gęś', exact: true });
  await until(async () => (await chosen(app)).includes('Sejf'), 'the list is of this notebook');

  // The side panel stayed on the screen as well: it asks for the bookmarks itself, and what it
  // saves is the whole list.
  await app.click({ objectName: 'pagetree-tab-bookmarks' });
  await app.waitFor({ text: 'Zakładka sejfu' });
  assert.equal(await app.exists({ text: 'Zakładka pierwszego' }), false, 'none of the other notebook');
  await app.click({ objectName: 'bookmarks-add-group-btn' });
  const kept = () => JSON.parse(fs.readFileSync(bookmarksFile(second), 'utf8')).items;
  await until(() => kept().length === 2, 'the panel has saved the new group');
  assert.equal(kept()[0].title, 'Zakładka sejfu');

  await app.control.call('open', { ref: 'Galeria' });
  await app.waitFor({ type: 'img', text: 'gęś.png' });
});
