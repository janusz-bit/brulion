// Text typed or pasted into the outliner reaches the file, and the file reads back as it was shown
// (the real app, Polish letters, files read before and after a restart):
//   * Vim mode in the outliner: `o`, `O`, `yy` + `p` and `dd` are block edits that keep the focus
//     and what is typed at once — they dropped it ("o" and typing left an empty bullet, "O" on
//     the first block opened below it, `dd` only emptied the block);
//   * a plain-text Markdown list pasted (a terminal, an editor, Source mode, Ctrl+Shift+V) lands
//     as nested blocks, not as "- - Element pierwszy" that reads back as another list;
//   * `Ctrl+J` from another screen and "Start writing" at the end of the setup put the caret in a
//     field of today's journal (they gave the focus to a button, which takes no letters).
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { App, Profile, until, useApp } from './lib/app.mjs';

const LIST = '- Element pierwszy\n  - Element zagnieżdżony żółw\n- Element trzeci';
const LIST_IN_FILE = '- Element pierwszy\n\t- Element zagnieżdżony żółw\n- Element trzeci\n';

async function focusedText(app) {
  return (await app.state()).focusedItem?.text;
}

/** The caret comes by itself: nothing but the state is asked for. */
function caretInTodaysField(app) {
  return until(
    async () => (await app.state()).focusedItem?.objectName === 'outliner-append-input',
    'today’s add-a-block field has the caret',
  );
}

// First, before the shared profile below starts (on Windows every profile is the real one): a
// profile of its own, with no setup done.
test('"Start writing" at the end of the setup puts the caret in today’s field, and the first words reach the file', async () => {
  const profile = new Profile();
  let app;
  try {
    app = await App.start(profile);
    await app.waitFor({ objectName: 'intro-view' }, 30_000);
    await app.click({ objectName: 'intro-lang-pl' });
    await app.waitFor({ text: 'Witaj w Brulionie', exact: true });
    for (let step = 0; step < 4; step += 1) {
      await app.click({ objectName: 'intro-next-btn' });
    }
    await caretInTodaysField(app);
    const typed = 'Zażółć gęślą jaźń — pierwszy wpis po intro';
    await app.type(typed);
    // (On a slow runner the field may hold the text a moment after `type` answers.)
    await until(async () => (await focusedText(app)) === typed, 'the field holds everything typed');
    await app.key('Return');
    await app.key('Escape');
    await app.idle();
    const file = await app.journalFile();
    await until(async () => (await app.read(file)).includes(`\n- ${typed}\n`), 'the first words reach the journal file');
    await app.assertNoJsErrors();
  } catch (error) {
    if (app) {
      console.error(app.log());
    }
    throw error;
  } finally {
    await app?.stop();
    profile.remove();
  }
});

const session = useApp({ after, afterEach }, { setup: true });

async function fileBecomes(app, file, expected, what) {
  try {
    await until(async () => (await app.read(file)) === expected, what);
  } finally {
    assert.equal(await app.read(file), expected, what);
  }
}

async function enableVim(app) {
  await app.click({ objectName: 'statusbar-vim-btn' });
  await until(
    async () =>
      (await app.find({ objectName: 'statusbar-vim-btn' }))[0]?.pressed === true ||
      (await app.exists({ text: 'VIM · NORMAL', exact: false })),
    'Vim mode is on',
  );
}

test('Vim `o`, `O`, `yy` + `p` and `dd` edit the blocks, keep the focus and the typing, and the file survives a restart', async () => {
  let app = await session.app();
  const file = 'Vim bloki.md';
  const note = (...blocks) => `# Vim bloki\n\n${blocks.map((text) => `- ${text}\n`).join('')}`;
  /** Presses `keys` and waits for the file to hold `blocks` and the caret to be in `focused`. */
  const press = async (keys, blocks, focused) => {
    for (const key of keys) await app.key(key);
    await app.idle();
    await fileBecomes(app, file, note(...blocks), keys.join(' '));
    if (focused) assert.equal(await focusedText(app), focused, keys.join(' '));
  };
  /** Presses `key`, which opens a block, types `text` into it at once and saves it with Esc. */
  const open = async (key, text, blocks) => {
    await app.key('Escape');
    await app.key(key);
    await app.type(text);
    await until(async () => (await focusedText(app)) === text, `${key}: the new block holds what was typed`);
    await press(['Escape'], blocks, text);
  };
  await app.writeNote(file, note('Wiersz A', 'Wiersz B', 'Wiersz C'));
  await app.control.call('open', { ref: 'Vim bloki' });
  await app.waitFor({ route: { view: 'page', path: file } });
  await enableVim(app);

  await app.openBlock({ text: 'Wiersz B', exact: true });
  await open('o', 'Nowy pod B żółw', ['Wiersz A', 'Wiersz B', 'Nowy pod B żółw', 'Wiersz C']);
  await app.openBlock({ text: 'Wiersz A', exact: true });
  await open('Shift+O', 'Nad A ąęć', ['Nad A ąęć', 'Wiersz A', 'Wiersz B', 'Nowy pod B żółw', 'Wiersz C']);
  await press(['d', 'd'], ['Wiersz A', 'Wiersz B', 'Nowy pod B żółw', 'Wiersz C'], 'Wiersz A');
  await press(['d', 'd'], ['Wiersz B', 'Nowy pod B żółw', 'Wiersz C'], 'Wiersz B');
  // `u` brings the block back as it was, not as a new one.
  await press(['u'], ['Wiersz A', 'Wiersz B', 'Nowy pod B żółw', 'Wiersz C']);
  await press(['k', 'd', 'd'], ['Wiersz B', 'Nowy pod B żółw', 'Wiersz C'], 'Wiersz B');
  await press(['y', 'y', 'p'], ['Wiersz B', 'Wiersz B', 'Nowy pod B żółw', 'Wiersz C'], 'Wiersz B');

  // One undo takes the paste back (Vim mode off: its own keys have no undo for blocks).
  await app.key('Escape');
  await app.click({ objectName: 'statusbar-vim-btn' });
  await app.openBlock({ text: 'Wiersz C', exact: true });
  await press(['Ctrl+Z'], ['Wiersz B', 'Nowy pod B żółw', 'Wiersz C']);

  const before = await app.read(file);
  app = await session.restart();
  assert.equal(await app.read(file), before, 'the note is as it was after a restart');
  await app.control.call('open', { ref: 'Vim bloki' });
  await app.waitFor({ route: { view: 'page', path: file } });
  assert.equal(await app.exists({ text: 'Nowy pod B żółw', exact: true }), true);
  await app.assertNoJsErrors();
});

test('a plain-text Markdown list pasted into an empty block and into the add-a-block row keeps its nesting, before and after a restart', async () => {
  let app = await session.app();
  const file = 'Wklejona lista.md';
  await app.writeNote(file, '# Wklejona lista\n\n- Pierwszy punkt\n');
  await app.control.call('open', { ref: 'Wklejona lista' });
  await app.waitFor({ route: { view: 'page', path: file } });

  // Into the add-a-block row, as from a terminal: `text/plain` only.
  await app.click({ objectName: 'outliner-append-trigger' });
  const pasted = await app.control.call('paste', { text: LIST });
  assert.equal(pasted.prevented, true, JSON.stringify(pasted));
  await app.idle();
  await fileBecomes(
    app,
    file,
    `# Wklejona lista\n\n- Pierwszy punkt\n${LIST_IN_FILE}`,
    'the list is three blocks, the second nested under the first',
  );
  assert.ok(!(await app.read(file)).includes('- - '));
  assert.deepEqual((await app.state()).lastToasts, []);

  // Ordinary one-line text is the browser's paste, as before: it stays in the row.
  await app.click({ objectName: 'outliner-append-trigger' });
  const line = await app.control.call('paste', { text: 'Zwykła linia żółwia' });
  assert.equal(line.prevented, false, JSON.stringify(line));
  assert.equal(line.inserted, true, JSON.stringify(line));
  assert.equal(await focusedText(app), 'Zwykła linia żółwia');
  await app.key('Return');

  // Ctrl+Shift+V (the HTML is left alone) with a list of CRLF lines, into the row again.
  const plain = await app.control.call('paste', {
    html: '<ul><li><b>Zażółć</b></li><li>gęślą</li></ul>',
    text: '- Zażółć\r\n- gęślą\r\n',
    plain: true,
  });
  assert.equal(plain.prevented, true, JSON.stringify(plain));
  await app.idle();
  await app.key('Escape');
  await app.idle();
  const text = await app.read(file);
  assert.ok(text.endsWith(`${LIST_IN_FILE}- Zwykła linia żółwia\n- Zażółć\n- gęślą\n`), text);
  assert.ok(!text.includes('- - ') && !text.includes('**'), text);

  const before = await app.read(file);
  app = await session.restart();
  assert.equal(await app.read(file), before);
  await app.control.call('open', { ref: 'Wklejona lista' });
  await app.waitFor({ route: { view: 'page', path: file } });
  for (const shown of ['Element pierwszy', 'Element zagnieżdżony żółw', 'Element trzeci']) {
    assert.equal(await app.exists({ text: shown, exact: true }), true, shown);
  }
  assert.equal(await app.exists({ text: '- Element pierwszy', exact: false }), false);
  await app.assertNoJsErrors();
});

test('Ctrl+J from Tasks puts the caret in today’s add-a-block field: what is typed is in the file, and nothing typed writes nothing', async () => {
  const app = await session.app();
  const journal = await app.journalFile();
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ objectName: 'tasks-view' });
  await app.idle();

  // Nothing typed: the field opens and closing it leaves the file as it was.
  const before = await app.read(journal);
  await app.key('Ctrl+J');
  await app.waitFor({ route: 'journal' });
  await caretInTodaysField(app);
  await app.key('Escape');
  await app.idle();
  assert.equal(await app.read(journal), before, 'an opened field and Esc wrote nothing');

  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ objectName: 'tasks-view' });
  await app.idle();
  await app.key('Ctrl+J');
  await caretInTodaysField(app);
  const typed = 'Wpis po Ctrl+J ąćę';
  await app.type(typed);
  await until(async () => (await focusedText(app)) === typed, 'the field holds everything typed');
  await app.key('Return');
  await app.key('Escape');
  await app.idle();
  await until(async () => (await app.read(journal)).includes(`\n- ${typed}\n`), 'the whole line is in the journal file');
  await app.assertNoJsErrors();
});
