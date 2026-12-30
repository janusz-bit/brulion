// SPDX-License-Identifier: MIT
//
// What is typed while the shell carries out a Backspace that joins two blocks, a Tab or an Enter is
// in the note once and in its place. In a note this long the answer takes longer than the next
// letters (30 ms apart, as fast typing is), and they used to go into the block that the join takes
// away. And a task typed with its mark is cut where the caret is, and an empty one keeps its mark.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const LONG = Array.from({ length: 1500 }, (_, i) => `- blok ${i + 1} — żółta gęś i łoś`);

/** Opens a note of `lines` with its first block open, the caret at its end. */
async function openNote(app, name, lines, first) {
  await app.writeNote(`${name}.md`, `${lines.join('\n')}\n`);
  await until(async () => {
    await app.control.call('open', { ref: name }).catch(() => {});
    return (await app.state()).pageTitle === name;
  }, `${name} is open`);
  // Large notes (1,500–3,000 blocks) take longer to mount and settle in macOS WKWebView; wait for
  // the block and page quiet before clicking so `click` does not race the 15 s IPC reply timeout.
  await app.waitFor({ text: first, exact: true }, 30_000);
  await app.idle(30_000);
  await app.openBlock({ text: first, exact: true });
  await app.key('End');
}

/** Waits until the file holds `lines`, and names the first line that differs when it never does. */
async function fileBecomes(app, name, lines, what) {
  const read = async () => (await app.read(`${name}.md`)).trimEnd().split('\n');
  try {
    await until(async () => (await read()).join('\n') === lines.join('\n'), what);
  } catch {
    const found = await read();
    // What the app said about it (a refused save) is in no other log.
    console.log('the messages of the app:', (await app.state()).lastToasts);
    const at = found.findIndex((line, i) => line !== lines[i]);
    assert.deepEqual(found.slice(Math.max(0, at - 1), at + 4), lines.slice(Math.max(0, at - 1), at + 4), what);
    assert.equal(found.length, lines.length, what);
  }
}

const caretIn = (app, text) =>
  until(async () => (await app.state()).focusedItem?.text === text, `the caret is in ${JSON.stringify(text)}`);

test('letters typed right after a Backspace that joins two blocks are between their texts', async () => {
  const app = await session.app();
  await openNote(app, 'Długa', ['- pierwszy', ...LONG], 'pierwszy');
  await app.key('Return');
  await app.type('kot');
  await caretIn(app, 'kot');
  await app.key('Home, Backspace, q, u, ź, w');
  await caretIn(app, 'pierwszyquźwkot');
  // The caret goes on from there.
  await app.key('x');
  await caretIn(app, 'pierwszyquźwxkot');
  await app.key('Escape');
  await fileBecomes(app, 'Długa', ['- pierwszyquźwxkot', ...LONG], 'every letter is in the joined block');
  assert.deepEqual((await app.state()).lastToasts, []);
  await app.assertNoJsErrors();
});

test('keys pressed one after another, without waiting, do what they do slowly', async () => {
  const app = await session.app();
  await openNote(app, 'Szybka', ['- pierwszy', ...LONG], 'pierwszy');
  // A new block one level down, another one, and that one taken back.
  await app.key('Return, Tab, d, r, u, g, i, Return, t, Backspace, Backspace, Space, ż');
  await caretIn(app, 'drugi ż');
  // Typed on during a Tab, and during the join that follows it.
  await app.key('Shift+Tab, ó, Home, Backspace, Comma, Space');
  await caretIn(app, 'pierwszy, drugi żó');
  await app.key('Escape');
  await fileBecomes(app, 'Szybka', ['- pierwszy, drugi żó', ...LONG], 'the keys did their work in order');
  assert.deepEqual((await app.state()).lastToasts, []);
  await app.assertNoJsErrors();
});

test('a task just typed is cut by Enter where the caret is', async () => {
  const app = await session.app();
  await openNote(app, 'Zadania cięte', ['- lista', '- koniec'], 'lista');
  for (const mark of ['TODO', '[ ]']) {
    await app.key('Return');
    await app.type(`${mark} kup żółte mleko`);
    await caretIn(app, `${mark} kup żółte mleko`);
    // Six letters back: before "mleko".
    await app.key('Left', 6);
    await app.key('Return');
    await caretIn(app, 'mleko');
    await app.key('End');
  }
  await app.key('Escape');
  await fileBecomes(
    app,
    'Zadania cięte',
    [
      '- lista',
      '- TODO kup żółte',
      '- TODO mleko',
      '- [ ] kup żółte',
      '- [ ] mleko',
      '- koniec',
    ],
    'each task is cut before "mleko"',
  );
  await app.assertNoJsErrors();
});

test('an empty task whose line ends with its mark stays a task', async () => {
  const app = await session.app();
  await openNote(app, 'Puste zadanie', ['- lista', '- [ ]', '- koniec'], 'lista');
  await app.key('Down');
  // (An empty field is named by its placeholder.)
  await until(async () => {
    const { tag, text } = (await app.state()).focusedItem ?? {};
    return tag === 'textarea' && text !== 'lista';
  }, 'the caret is in the empty task');
  await app.type('kup mleko');
  await caretIn(app, 'kup mleko');
  await app.key('Escape');
  await fileBecomes(app, 'Puste zadanie', ['- lista', '- [ ] kup mleko', '- koniec'], 'the task has its text');
  await app.assertNoJsErrors();
});

test('a text whose first save is refused lands in its own block once it can be written', async () => {
  const app = await session.app();
  await openNote(app, 'Bez zapisu', ['- pierwszy', '- drugi', '- trzeci'], 'drugi');
  // (A folder in the place of the file: a read-only file is no obstacle for root.)
  const vault = await app.vault();
  const file = path.join(vault, 'Bez zapisu.md');
  const aside = path.join(path.dirname(vault), 'odłożone.md');
  await app.type(' żółw');
  fs.renameSync(file, aside);
  fs.mkdirSync(file);
  await app.key('Tab, Space, i');
  await until(async () => (await app.state()).lastToasts.length > 0, 'the refusal is said');
  await caretIn(app, 'drugi żółw i');
  // Let delayed macOS FSEvents watcher notifications (~300 ms) arrive before restoring the file.
  await sleep(400);
  fs.rmdirSync(file);
  fs.renameSync(aside, file);
  await app.type(' ryś');
  await app.key('Escape');
  await fileBecomes(
    app,
    'Bez zapisu',
    ['- pierwszy', '- drugi żółw i ryś', '- trzeci'],
    'the whole text is in its block',
  );
  assert.equal(
    (await app.state()).lastToasts.some(({ text }) => text.includes('zmienił się')),
    false,
    'nothing says that the block was changed in the file',
  );
});

test('a note back in the place of a folder is saved before the app is told that it is back', async () => {
  const app = await session.app();
  await openNote(app, 'Był folder', ['- pierwszy', '- drugi', '- trzeci'], 'drugi');
  const vault = await app.vault();
  const file = path.join(vault, 'Był folder.md');
  const aside = path.join(path.dirname(vault), 'odłożone.md');
  await app.type(' żółw');
  // The app is told of what happened on the disk 300 ms later. It hears that the note is gone, then
  // that a folder is there, as on macOS; of the note's return it has not heard when Escape comes.
  fs.renameSync(file, aside);
  await sleep(700);
  fs.mkdirSync(file);
  await sleep(700);
  await app.key('Tab');
  const refused = ({ text }) => text.includes('Był folder.md');
  await until(async () => (await app.state()).lastToasts.some(refused), 'the refusal is said');
  await app.type(' i ryś');
  await caretIn(app, 'drugi żółw i ryś');
  await sleep(400); // What it was to be told until now, it was told.
  fs.rmdirSync(file);
  fs.renameSync(aside, file);
  await app.key('Escape');
  await fileBecomes(app, 'Był folder', ['- pierwszy', '- drugi żółw i ryś', '- trzeci'], 'the text is saved');
  await app.assertNoJsErrors();
});

test('Enter at the start of a text makes an empty block above it, and typing goes on in the text', async () => {
  const app = await session.app();
  await openNote(app, 'Od początku', ['- pierwszy', ...LONG], 'pierwszy');
  await app.key('Home, Return, n, i, e, Space');
  await caretIn(app, 'nie pierwszy');
  await app.key('Escape');
  const lines = ['- ', '- nie pierwszy', ...LONG];
  await fileBecomes(app, 'Od początku', lines, 'the letters are before the text, not above it');
  await app.assertNoJsErrors();
});

test('what another program writes under the typing is there, and so is what was typed', async () => {
  const app = await session.app();
  await openNote(app, 'Cudze', ['- pierwszy', '- drugi', '- trzeci'], 'drugi');
  await app.type(' żółw');
  // The window may hear of it with the answer of the next command, or before.
  await app.writeNote('Cudze.md', '- pierwszy\n- drugi cudzy\n- trzeci\n');
  await app.key('Tab, Space, i, Space, r, y, ś');
  await app.key('Escape');
  await until(async () => (await app.read('Cudze.md')).includes('żółw i ryś'), 'the typed text is saved');
  const lines = (await app.read('Cudze.md')).split('\n').map((line) => line.trim());
  assert.ok(lines.includes('- drugi cudzy'), lines.join(' | '));
  assert.ok(lines.includes('- drugi żółw i ryś'), lines.join(' | '));
  assert.equal(lines.filter((line) => line.includes('żółw')).length, 1);
  await app.assertNoJsErrors();
});

test('Enter in a block of code is a line break in it, however fast one types', async () => {
  const app = await session.app();
  await openNote(app, 'Kod', ['x', '', 'Dalszy akapit'], 'x');
  await app.key('Backspace');
  await app.type('```js');
  await app.key('Return, l, e, t, Space, a, Return, l, e, t, Space, b');
  await app.key('Escape');
  const lines = ['```js', 'let a', 'let b', '```', '', 'Dalszy akapit'];
  await fileBecomes(app, 'Kod', lines, 'each line of the code is there');
  await app.assertNoJsErrors();
});

test('what is typed after Enter below a heading that repeats the title is in the new block', async () => {
  const app = await session.app();
  await openNote(app, 'Tytuł', ['# Tytuł', '', 'xyz', '', 'Dalszy akapit'], 'xyz');
  await app.key('Return, d, a, l, e, j');
  await app.key('Escape');
  const lines = ['# Tytuł', '', 'xyz', '', 'dalej', '', 'Dalszy akapit'];
  await fileBecomes(app, 'Tytuł', lines, 'the new paragraph has its text');
  await app.assertNoJsErrors();
});

test('the task of the slash menu takes the text without the command, and what is typed at once', async () => {
  const app = await session.app();
  await openNote(app, 'Polecenia', ['- raz', '- kup mleko', '- koniec'], 'raz');
  await app.key('Return');
  await app.type('/todo');
  const menuIsOpen = () => until(() => app.exists({ objectName: 'editor-autocomplete' }), 'the slash menu is open');
  await menuIsOpen();
  await app.key('Return, x');
  await caretIn(app, 'x');
  await app.openBlock({ text: 'kup mleko', exact: true });
  await app.key('End');
  await app.type(' /todo');
  await menuIsOpen();
  await app.key('Return, ż');
  await app.key('Escape');
  await fileBecomes(app, 'Polecenia', ['- raz', '- [ ] x', '- [ ] kup mleko ż', '- koniec'], 'no command is left');
  await app.assertNoJsErrors();
});

test('a paste over a selection made right after Enter leaves the text above alone', async () => {
  const app = await session.app();
  // (So long that the answer to Enter comes after the paste.)
  const rest = [1, 2].flatMap(() => LONG);
  await openNote(app, 'Wklejone', ['- kota', ...rest], 'kota');
  await app.key('Return, Shift+Home');
  await app.control.call('paste', { text: 'SCHOWEK' });
  await caretIn(app, 'SCHOWEK');
  await app.key('Escape');
  await fileBecomes(app, 'Wklejone', ['- kota', '- SCHOWEK', ...rest], 'the paste is in the new block');
  await app.assertNoJsErrors();
});

test('a paragraph left with an opening line of code alone takes nothing of the note into the code', async () => {
  const app = await session.app();
  const rest = ['Drugi akapit z żółcią.', '', '- raz', '- dwa', '', 'Ostatni akapit.'];
  await openNote(app, 'Otwarty kod', ['Pierwszy akapit.', '', ...rest], 'Pierwszy akapit.');
  await app.key('Return, `, `, `, j, s');
  await caretIn(app, '```js');
  await app.openBlock({ text: 'Ostatni akapit.', exact: true });
  const lines = ['Pierwszy akapit.', '', '```js', '```', '', ...rest];
  await fileBecomes(app, 'Otwarty kod', lines, 'the code is closed');
  // Read again, the paragraphs and the items are blocks of their own.
  await app.key('Escape');
  await app.writeNote('Otwarty kod.md', `${lines.join('\n')}\n\nZ zewnątrz.\n`);
  await until(() => app.exists({ text: 'Z zewnątrz.', exact: true }), 'the note is read again');
  for (const text of ['Drugi akapit z żółcią.', 'dwa', 'Ostatni akapit.']) {
    assert.ok(await app.exists({ text, exact: true }), text);
  }
  await app.assertNoJsErrors();
});
