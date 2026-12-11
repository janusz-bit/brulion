// A new user's first minutes with the real app: the setup, the first notes written through the
// window, and what is there again after the app was closed and opened.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ before, after, afterEach });

test('a new profile is greeted with the setup, which ends in today\'s journal', async () => {
  const app = session.app();
  const state = await app.state();
  assert.equal(state.ready, true);
  assert.equal(state.currentRoute.view, 'journal');
  await app.waitFor({ objectName: 'intro-view' }, 30_000);
  assert.deepEqual(
    (await app.state()).openPopups.map((popup) => popup.objectName),
    ['intro-view'],
  );

  await app.finishSetup();

  const after = await app.state();
  assert.equal(after.language, 'pl');
  assert.deepEqual(after.openPopups, []);
  // The notebook is a folder of Markdown files from the first moment.
  const vault = await app.vault();
  assert.equal(vault, session.profile().vault);
  const journal = await app.read(await app.journalFile());
  assert.match(journal, /^- Witaj w Brulionie/m);
  assert.equal(await app.exists({ text: 'Witaj w Brulionie — to Twój dzisiejszy dziennik' }), true);
});

test('what is typed into the journal is in its file, Polish letters and all', async () => {
  const app = session.app();
  await app.click({ objectName: 'outliner-append-trigger' });
  const typed = await app.type('Zażółć gęślą jaźń 🙂');
  assert.equal(typed.focusedItem.objectName, 'outliner-append-input');
  assert.equal(typed.focusedItem.text, 'Zażółć gęślą jaźń 🙂');
  // Enter takes the line and leaves the field ready for the next one.
  const entered = await app.key('Return');
  assert.deepEqual(entered.handled, [true]);
  await app.type('ĄĆĘŁŃÓŚŹŻ ąćęłńóśźż — „cudzysłów”');
  await app.key('Return');
  await app.key('Escape');
  await app.idle();

  const file = await app.journalFile();
  const text = await until(async () => {
    const now = await app.read(file);
    return now.includes('cudzysłów') ? now : null;
  }, 'the typed lines reach the journal file');
  const lines = text.split('\n');
  const first = lines.indexOf('- Zażółć gęślą jaźń 🙂');
  assert.notEqual(first, -1, text);
  assert.equal(lines[first + 1], '- ĄĆĘŁŃÓŚŹŻ ąćęłńóśźż — „cudzysłów”');
  assert.equal(await app.exists({ text: 'Zażółć gęślą jaźń 🙂', exact: true }), true);
});

test('Tab makes the next block a child, and a block is edited where it stands', async () => {
  const app = session.app();
  await app.click({ objectName: 'outliner-append-trigger' });
  await app.type('Zakupy');
  await app.key('Return');
  await app.type('mleko');
  await app.key('Tab');
  await app.key('Return');
  await app.key('Escape');
  await app.idle();
  const file = await app.journalFile();
  await until(async () => (await app.read(file)).includes('- Zakupy\n  - mleko'), 'the child block is indented in the file');

  // A click on a block opens it for editing with its text; what is added lands in the file.
  await app.click({ text: 'Zakupy', exact: true });
  const editing = (await app.state()).focusedItem;
  assert.equal(editing.type, 'textbox');
  assert.equal(editing.text, 'Zakupy');
  await app.key('End');
  await app.type(' na sobotę');
  await app.key('Escape');
  await app.idle();
  await until(
    async () => (await app.read(file)).includes('- Zakupy na sobotę\n  - mleko'),
    'the edited block keeps its child in the file',
  );
});

test('after a restart there is no setup again, and the notes and the look are as they were left', async () => {
  let app = session.app();
  assert.equal((await app.state()).theme.dark, true);
  await app.click({ text: 'Przełącz na jasny motyw', exact: true });
  await until(async () => (await app.state()).theme.dark === false, 'the light theme is on');
  await app.idle();
  const file = await app.journalFile();
  const before = await app.read(file);

  app = await session.restart();

  assert.equal(await app.exists({ objectName: 'intro-view' }), false);
  const state = await app.state();
  assert.equal(state.language, 'pl');
  assert.equal(state.theme.dark, false);
  assert.equal(state.currentRoute.view, 'journal');
  await app.waitFor({ text: 'Zakupy na sobotę', exact: true });
  assert.equal(await app.exists({ text: 'mleko', exact: true }), true);
  // Starting again wrote nothing into the notes.
  assert.equal(await app.read(file), before);
  assert.deepEqual(
    fs.readdirSync(path.join(await app.vault(), 'journals')).filter((name) => name.endsWith('.md')),
    [path.basename(file)],
  );
});
