// SPDX-License-Identifier: MIT
//
// A note's own window belongs to the notebook it was opened from. One notebook is open at a time and
// a page's id is a path in it: the note of the same name in the notebook the main window opens is
// another note, which gets nothing typed in that window. Both files are read from the disk here, and
// the window is typed into with the keys of the X display: the remote control reaches the main one
// alone.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';
import { X11Client } from './lib/x11.mjs';

const session = useApp({ after, afterEach }, { setup: true });
const skip = process.platform !== 'linux' && 'keys go to a window of its own through the X display alone';

/** Longer than the shell waits for a window that does not answer (`QUIT_GRACE`). */
const PAST_THE_GRACE_MS = 5_000;
const NOTE = 'Wspólna';
const FILE = `${NOTE}.md`;
let app;
let x11;
/** The notebooks, each with a note of the same name. */
let first;
let second;

const textIn = (vault, name = NOTE) => fs.readFileSync(path.join(vault, `${name}.md`), 'utf8');
const otherText = (name) => `Lista z notatnika ${name}: żółw\n`;

async function openSwitcher() {
  if (await app.exists({ objectName: 'vault-switcher-modal' })) return;
  await app.click({ objectName: 'pagetree-vault-btn' });
  await app.waitFor({ objectName: 'vault-switcher-modal' });
}

async function isOpen(vault) {
  await until(async () => (await app.vault()) === vault, `the notebook ${vault} is open`);
  await app.idle();
}

async function switchTo(vault) {
  await openSwitcher();
  await app.click({ objectName: `vault-row-${vault}` });
  await isOpen(vault);
}

/** A new notebook made in the switcher, and opened by that; its folder. */
async function createNotebook(name) {
  const vault = path.join(path.dirname(first), name);
  await openSwitcher();
  const form = await app.handleOf('vault-create-form');
  const [nameField, folder] = await app.find({ type: 'textbox', within: form });
  await app.control.call('click', { handle: nameField.handle });
  await app.type(name);
  await app.control.call('click', { handle: folder.handle });
  await app.key('Ctrl+a');
  await app.type(vault);
  await app.key('Return');
  await isOpen(vault);
  return vault;
}

/** Opens the note in a window of its own and types `typed`, new to the file, until that is in it. */
async function openNoteWindow(vault, typed, name = NOTE) {
  await until(async () => {
    await app.control.call('open', { ref: name }).catch(() => {});
    return (await app.state()).pageTitle === name;
  }, 'the note is open');
  const [page] = await Promise.all([
    x11.waitForMappedWindow({ minWidth: 900, minHeight: 700 }),
    app.control.call('command', { id: 'page-open-window' }),
  ]);
  await x11.warpPointer(page.x + page.width / 2, page.y + Math.round(page.height * 0.6));
  await until(async () => {
    await x11.click();
    await sleep(300);
    await x11.pressKeys(...typed);
    await sleep(1_000);
    return textIn(vault, name).includes(typed);
  }, 'the window takes the typing');
  return page;
}

const isClosed = (page) => x11.getGeometry(page.windowId).then(() => false, () => true);

/** The window is gone with the notebook in the folder `vault`, and the user was told why. */
async function closedWith(vault, page) {
  await until(() => isClosed(page), 'the window closes with its notebook');
  await app.waitFor({ text: `Okna z notatkami z notatnika „${path.basename(vault)}”` });
}

before(async () => {
  if (skip) return;
  app = await session.app();
  await app.control.call('set', { key: 'editorSourceMode', value: false });
  first = await app.vault();
  second = await createNotebook('Drugi');
  await app.writeNote(FILE, otherText('Drugi'));
  await switchTo(first);
  await app.writeNote(FILE, 'woda\n');
  x11 = await X11Client.connect(process.env.DISPLAY);
  await x11.watchSubstructure();
});

after(async () => {
  if (!x11) return;
  await x11.warpPointer(x11.width - 1, x11.height - 1);
  x11.close();
});

test('what is typed is saved in its own notebook, whoever changes the notebook', { skip }, async () => {
  // The switcher opens another one.
  let page = await openNoteWindow(first, 'mleko');
  await x11.pressKeys(...'herbata');
  await switchTo(second);
  await closedWith(first, page);
  assert.match(textIn(first), /^woda\n\n?.*herbata\n?$/s);
  assert.equal(textIn(second), otherText('Drugi'));
  const inFirst = textIn(first);

  // A new one is made.
  page = await openNoteWindow(second, 'chleb');
  await x11.pressKeys(...'kawa');
  const third = await createNotebook('Trzeci');
  await closedWith(second, page);
  assert.ok(textIn(second).startsWith(otherText('Drugi').trim()), textIn(second));
  assert.match(textIn(second), /kawa/);
  const inSecond = textIn(second);

  // The open one is taken off the list.
  await app.writeNote(FILE, otherText('Trzeci'));
  page = await openNoteWindow(third, 'sok');
  await x11.pressKeys(...'miska');
  await openSwitcher();
  await app.click({ objectName: `vault-delete-btn-${third}` });
  await app.click({ objectName: 'vault-remove-from-list-btn' });
  await until(async () => (await app.vault()) !== third, 'another notebook is open');
  await app.idle();
  await closedWith(third, page);
  assert.match(textIn(third), /miska/);
  assert.equal(textIn(first), inFirst);
  assert.equal(textIn(second), inSecond);
});

test('the documentation is another notebook, also when the command line opens it', { skip }, async () => {
  // One of its pages has the note's name.
  const name = 'Skróty klawiszowe';
  await switchTo(first);
  await app.writeNote(`${name}.md`, 'moje\n');
  const page = await openNoteWindow(first, 'cukier', name);
  await x11.pressKeys(...'miotla');
  // (Keys that are still on their way when the window saves are a text for it to keep.)
  await sleep(300);
  const answer = await app.control.call('command', { id: 'open-docs' });
  assert.equal(answer.commandId, 'open-docs');
  const docs = await app.vault();
  assert.notEqual(docs, first, 'it is open when the command is answered');
  await closedWith(first, page);
  assert.match(textIn(first, name), /^moje\n.*miotla\n?$/s);
  assert.doesNotMatch(textIn(docs, name), /cukier|miotla/);

  // The same command leads back.
  await app.control.call('command', { id: 'open-docs' });
  assert.equal(await app.vault(), first);
  await app.idle();
});

test('a text that cannot be saved stays in its window, and is saved in its own notebook', { skip }, async () => {
  await switchTo(first);
  const page = await openNoteWindow(first, 'ryby');
  const inSecond = textIn(second);
  // A folder in the place of the file. (A read-only file is no obstacle for root.)
  const file = path.join(first, FILE);
  const aside = path.join(path.dirname(first), 'odłożone.md');
  fs.renameSync(file, aside);
  fs.mkdirSync(file);
  await x11.pressKeys(...'grzyby');
  await switchTo(second);
  fs.rmdirSync(file);
  fs.renameSync(aside, file);

  // It takes no more keys, those of a hand that goes on typing no more than those after a click, and
  // leaving the field gives the text to nobody.
  await sleep(1_000);
  assert.equal(await isClosed(page), false, 'the window stays');
  await x11.pressKeys(...'dynia');
  await sleep(500);
  await x11.click();
  await x11.pressKeys(...'dynia', 'Enter');
  await sleep(2_000);
  assert.equal(textIn(second), inSecond);
  // (A field that has lost its caret but not the keys takes them back to front.)
  const late = /dynia|ainyd/;
  assert.doesNotMatch(textIn(first), /grzyby/);
  assert.doesNotMatch(textIn(first), late);

  // The app is asked to quit, and the main window has a text it cannot save as well. The user lets go
  // of the one here, and stays for the other: no quit takes the first one without a question then.
  const OTHER = 'Bez zapisu';
  const otherFile = await app.writeNote(`${OTHER}.md`, 'woda\n');
  await until(async () => {
    await app.control.call('open', { ref: OTHER }).catch(() => {});
    return (await app.state()).pageTitle === OTHER;
  }, 'the note is open');
  await app.click({ text: 'Źródło', exact: true, type: 'tab' });
  await app.click({ objectName: 'source-editor' });
  await app.key('Ctrl+End');
  fs.renameSync(otherFile, aside);
  fs.mkdirSync(otherFile);
  await app.type('kapusta');
  await app.waitFor({ text: `Nie udało się zapisać „${OTHER}”` });
  await app.control.call('quit');
  await app.waitFor({ objectName: 'unsaved-source' }, undefined, 'the main window asks');
  await sleep(2_000);
  await x11.focusWindow(page.windowId);
  // "Edytuj dalej" has the focus; the key takes it to "Odrzuć". The app is asked to quit once more
  // then, and shows its main window again when that one still asks.
  await Promise.all([
    x11.waitForMappedWindow({ minWidth: 900, minHeight: 700 }),
    x11.pressKeys('Tab', 'Enter'),
  ]);
  await app.waitFor({ objectName: 'unsaved-source' });
  await app.click({ objectName: 'unsaved-source-keep' });
  await app.waitFor({ objectName: 'unsaved-source', gone: true });
  fs.rmdirSync(otherFile);
  fs.renameSync(aside, otherFile);
  await app.click({ text: 'Spróbuj ponownie', exact: true });
  await until(() => textIn(second, OTHER).includes('kapusta'), 'the main window has saved its text');

  // The app is asked to quit, and then the window to close: it asks about the text first, and nobody
  // answers here.
  await app.control.call('quit');
  await sleep(PAST_THE_GRACE_MS);
  assert.equal(app.running, true, 'the app stays while the window has the text');
  await x11.askToClose(page.windowId);
  await sleep(PAST_THE_GRACE_MS);
  assert.equal(await isClosed(page), false, 'the window stays with the text');

  await switchTo(first);
  await until(() => textIn(first).includes('grzyby'), 'the text goes into its own note');
  await sleep(1_000);
  assert.doesNotMatch(textIn(first), late);
  assert.equal(await isClosed(page), false, 'the window goes on');
  // From here on it is a window like before.
  await switchTo(second);
  await closedWith(first, page);
  assert.equal(textIn(second), inSecond);
});
