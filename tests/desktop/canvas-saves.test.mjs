// SPDX-License-Identifier: MIT
//
// A board (a JSON Canvas file) saves itself: a card added a moment before another view was opened,
// or before the app quit, used to be gone without a word, and saving a board took away what another
// program had written into its file meanwhile. Here the real app adds and types into cards while
// Obsidian (this test) writes the same file.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

/** As Obsidian writes a board: tabs, a card on each line, its order of keys; a key of a plugin. */
const TURTLE =
  '{"id":"zolw","type":"text","text":"Żółw","styleAttributes":{"shape":"pill"},"x":40,"y":40,"width":250,"height":100}';
const SALAD = '{"id":"salata","type":"text","text":"Sałata","x":400,"y":40,"width":250,"height":100,"color":"4"}';
const board = (...cards) =>
  `{\n\t"nodes":[\n\t\t${cards.join(',\n\t\t')}\n\t],\n\t"edges":[\n\t\t{"id":"e","fromNode":"zolw","fromSide":"right","toNode":"salata","toSide":"left","label":"zjada"}\n\t]\n}`;
const fromPhone = '{"id":"telefon","type":"text","text":"Z telefonu: ćma","x":40,"y":260,"width":250,"height":100}';

const cards = (file) => JSON.parse(fs.readFileSync(file, 'utf8')).nodes.map((n) => n.text);

async function openBoard(app, name) {
  await until(
    () => app.control.call('open', { ref: `${name}.canvas` }).then(() => true, () => false),
    `${name} is open`,
  );
  // (The board before it has a card of the same id.)
  await app.waitFor({ text: name, exact: true, type: 'heading' }, 20_000);
  await app.waitFor({ objectName: 'canvas-node-zolw' });
}

/** The board `name` on the screen, its file as Obsidian wrote it. */
async function start(app, name) {
  const file = path.join(await app.vault(), `${name}.canvas`);
  fs.writeFileSync(file, board(TURTLE, SALAD));
  await openBoard(app, name);
  return file;
}

async function openSwitcher(app) {
  await app.click({ objectName: 'pagetree-vault-btn' });
  await app.waitFor({ objectName: 'vault-switcher-modal' });
}

async function isOpen(app, vault) {
  await until(async () => (await app.vault()) === vault, `the notebook ${vault} is open`);
  await app.idle();
}

async function addCard(app) {
  await app.click({ text: 'Dodaj kartę', type: 'button' });
  await app.waitFor({ text: 'Nowa karta', exact: true });
}

test('a card is there again after the journal, and in the file', async () => {
  const app = await session.app();
  const file = await start(app, 'Ogród');
  await addCard(app);
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ objectName: 'canvas-board', gone: true });
  // (From the rail, which names no board: it is the one that was open.)
  await app.control.call('navigate', { route: 'canvas' });
  await app.waitFor({ text: 'Nowa karta', exact: true });
  await app.idle();
  assert.equal(await app.exists({ text: 'Nowa karta', exact: true }), true);
  assert.deepEqual(cards(file), ['Żółw', 'Sałata', 'Nowa karta']);
  // What the app did not touch is as Obsidian wrote it.
  const text = fs.readFileSync(file, 'utf8');
  assert.ok(text.startsWith(`{\n\t"nodes":[\n\t\t${TURTLE},\n\t\t${SALAD},\n\t\t{`), text);
  assert.ok(text.endsWith(board(TURTLE).slice(board(TURTLE).indexOf('\n\t],'))), text);
});

test('a card added right before the app quits is there at the next start', async () => {
  const file = await start(await session.app(), 'Grządki');
  await addCard(await session.app());
  const app = await session.restart();
  assert.deepEqual(cards(file), ['Żółw', 'Sałata', 'Nowa karta']);
  await openBoard(app, 'Grządki');
  await app.waitFor({ text: 'Nowa karta', exact: true });
});

test('a card another program adds while one is typed into: both are there', async () => {
  const app = await session.app();
  const file = await start(app, 'Łąka');
  // (Chosen first: what the toolbar has for a chosen card makes it taller, and the board moves down.)
  await app.click({ objectName: 'canvas-node-zolw' });
  await app.waitFor({ text: 'Usuń kartę', type: 'button' });
  await app.control.call('doubleClick', { objectName: 'canvas-node-zolw' });
  await until(async () => (await app.state()).focusedItem?.text === 'Żółw', 'the card is typed into');
  await app.key('End');
  await app.type(' je');
  // (Made from the file as it is: another program writes over whatever the app saved by then.)
  await until(() => cards(file)[0] === 'Żółw je', 'the typing is in the file by itself');
  fs.writeFileSync(file, board(TURTLE.replace('Żółw', 'Żółw je'), SALAD, fromPhone));
  await app.type(' sałatę');
  await app.waitFor({ text: 'Z telefonu: ćma', exact: true }, 20_000);
  assert.equal((await app.state()).focusedItem?.text, 'Żółw je sałatę', 'the field is still open');
  await until(() => cards(file)[0] === 'Żółw je sałatę', 'all of the typing is in the file');
  assert.deepEqual(cards(file), ['Żółw je sałatę', 'Sałata', 'Z telefonu: ćma']);

  // One step back takes the typing back, and nobody else's card.
  await app.key('Escape');
  await app.click({ objectName: 'canvas-undo-btn' });
  await until(() => cards(file)[0] === 'Żółw', 'the undo is in the file');
  assert.deepEqual(cards(file), ['Żółw', 'Sałata', 'Z telefonu: ćma']);
  assert.equal(await app.exists({ text: 'Z telefonu: ćma', exact: true }), true);
});

test('a board that cannot be saved stays with its notebook when another one is opened', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const file = await start(app, 'Malwy');
  fs.writeFileSync(file, board(TURTLE, SALAD).slice(0, 150));
  await addCard(app);
  await app.waitFor({ text: 'Tablica „Malwy” nie jest zapisana' }, 20_000);

  // The one opened next has a board of the same name.
  // (The app tells every path with slashes, on Windows too. Put it under `profile.base` so
  // `profile.remove()` cleans it up on Windows instead of colliding in `os.homedir()`.)
  const second = path.posix.join(
    fs.realpathSync.native(session.profile().base).replaceAll('\\', '/'),
    'Drugi',
  );
  const there = path.join(second, 'Malwy.canvas');
  fs.mkdirSync(second);
  fs.writeFileSync(there, board(TURTLE, SALAD));
  await openSwitcher(app);
  const form = await app.handleOf('vault-create-form');
  const [name, folder] = await app.find({ type: 'textbox', within: form });
  await app.control.call('click', { handle: name.handle });
  await app.type('Drugi');
  await app.control.call('click', { handle: folder.handle });
  await app.key('Ctrl+a');
  await app.type(second);
  await app.key('Return');
  await isOpen(app, second);
  await sleep(1_500);
  assert.equal(fs.readFileSync(there, 'utf8'), board(TURTLE, SALAD));

  fs.writeFileSync(file, board(TURTLE, SALAD));
  await openSwitcher(app);
  await app.click({ objectName: `vault-row-${vault}` });
  await isOpen(app, vault);
  await until(() => cards(file).includes('Nowa karta'), 'the board is saved in its own notebook', 20_000);
  assert.deepEqual(cards(file), ['Żółw', 'Sałata', 'Nowa karta']);
  await app.waitFor({ text: 'Tablica „Malwy” nie jest zapisana', gone: true });
  assert.equal(fs.readFileSync(there, 'utf8'), board(TURTLE, SALAD));
});

test('a file cut in half is not written over: it is said, asked about, and saved once it is whole', async () => {
  const app = await session.app();
  const file = await start(app, 'Żywopłot');
  const half = board(TURTLE, SALAD).slice(0, 150);
  fs.writeFileSync(file, half);
  await addCard(app);
  await app.waitFor({ text: 'Tablica „Żywopłot” nie jest zapisana' }, 20_000);
  assert.equal(fs.readFileSync(file, 'utf8'), half);

  // It is there again after another board, though its file still cannot be read.
  await start(app, 'Grab');
  assert.equal(await app.exists({ text: 'Nowa karta', exact: true }), false);
  await openBoard(app, 'Żywopłot');
  await app.waitFor({ text: 'Nowa karta', exact: true });
  assert.equal(fs.readFileSync(file, 'utf8'), half);

  await app.control.call('quit');
  await app.waitFor({ objectName: 'unsaved-source' }, undefined, 'the app asks before it quits');
  const [line] = await app.find({ objectName: 'unsaved-draft' });
  assert.equal(line.text, 'Twoje ostatnie zmiany na tablicy „Żywopłot” nie są zapisane.');
  await app.click({ objectName: 'unsaved-source-keep' });
  await app.waitFor({ objectName: 'unsaved-source', gone: true });
  assert.equal(await app.exists({ text: 'Nowa karta', exact: true }), true, 'the card is still there');

  fs.writeFileSync(file, board(TURTLE, SALAD, fromPhone));
  await until(() => {
    try {
      return cards(file).includes('Nowa karta');
    } catch {
      return false;
    }
  }, 'the board is saved into the whole file', 20_000);
  assert.deepEqual(cards(file), ['Żółw', 'Sałata', 'Z telefonu: ćma', 'Nowa karta']);
  await app.waitFor({ text: 'Tablica „Żywopłot” nie jest zapisana', gone: true });
  await sleep(1_000);
  assert.deepEqual(cards(file), ['Żółw', 'Sałata', 'Z telefonu: ćma', 'Nowa karta']);
});
