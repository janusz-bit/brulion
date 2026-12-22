// Text typed or pasted into the outliner reaches the file, and the file reads back as it was shown
// (the real app, Polish letters, files read before and after a restart):
//   * Vim mode in the outliner: `o`, `O`, `yy` + `p` and `dd` are block edits that keep the focus
//     and what is typed at once — they dropped it ("o" and typing left an empty bullet, "O" on
//     the first block opened below it, `dd` only emptied the block);
//   * a plain-text Markdown list pasted (a terminal, an editor, Source mode, Ctrl+Shift+V) lands
//     as nested blocks, not as "- - Element pierwszy" that reads back as another list;
//   * `Ctrl+J` from another screen and "Start writing" at the end of the setup put the caret in a
//     field of today's journal, so that the first letters typed are not lost.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { App, Profile, until, useApp } from './lib/app.mjs';

const LIST = '- Element pierwszy\n  - Element zagnieżdżony żółw\n- Element trzeci';
const LIST_IN_FILE = '- Element pierwszy\n\t- Element zagnieżdżony żółw\n- Element trzeci\n';

async function focusedText(app) {
  return (await app.state()).focusedItem?.text;
}

// First, before the shared profile below starts (on Windows every profile is the real one): a
// profile of its own, with no setup done.
test('"Start writing" at the end of the setup keeps the first letters typed at once', async () => {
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
    // Typed at once: no wait for the journal, the caret has to be in a field there.
    const typed = 'Zażółć gęślą jaźń — pierwszy wpis po intro';
    const answer = await app.type(typed);
    assert.equal(answer.focusedItem.objectName, 'outliner-append-input', JSON.stringify(answer.focusedItem));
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
  await app.writeNote(file, '# Vim bloki\n\n- Wiersz A\n- Wiersz B\n- Wiersz C\n');
  await app.control.call('open', { ref: 'Vim bloki' });
  await app.waitFor({ route: { view: 'page', path: file } });
  await enableVim(app);

  // `o` below B, typed at once; Esc saves it.
  await app.click({ text: 'Wiersz B', exact: true });
  await app.key('Escape');
  await app.key('o');
  const typedBelow = await app.type('Nowy pod B żółw');
  assert.equal(typedBelow.focusedItem?.type, 'textbox', JSON.stringify(typedBelow.focusedItem));
  await until(async () => (await focusedText(app)) === 'Nowy pod B żółw', 'the new block holds what was typed');
  await app.key('Escape');
  await app.idle();
  await fileBecomes(
    app,
    file,
    '# Vim bloki\n\n- Wiersz A\n- Wiersz B\n- Nowy pod B żółw\n- Wiersz C\n',
    '`o` opened a block below B and kept the typing',
  );

  // `O` on the first block: the new one is above it, under the title.
  await app.click({ text: 'Wiersz A', exact: true });
  await app.key('Escape');
  await app.key('Shift+O');
  await app.type('Nad A ąęć');
  await until(async () => (await focusedText(app)) === 'Nad A ąęć', 'the new block holds what was typed');
  await app.key('Escape');
  await app.idle();
  await fileBecomes(
    app,
    file,
    '# Vim bloki\n\n- Nad A ąęć\n- Wiersz A\n- Wiersz B\n- Nowy pod B żółw\n- Wiersz C\n',
    '`O` on the first block opened a block above it',
  );

  // `dd` takes the block out (it does not leave an empty one), and the focus goes to the next.
  await app.key('d');
  await app.key('d');
  await app.idle();
  await fileBecomes(
    app,
    file,
    '# Vim bloki\n\n- Wiersz A\n- Wiersz B\n- Nowy pod B żółw\n- Wiersz C\n',
    '`dd` deleted the block',
  );
  assert.equal(await focusedText(app), 'Wiersz A');

  // A second `dd` deletes the next one: nothing empty stays behind to eat it.
  await app.key('d');
  await app.key('d');
  await app.idle();
  await fileBecomes(
    app,
    file,
    '# Vim bloki\n\n- Wiersz B\n- Nowy pod B żółw\n- Wiersz C\n',
    'the second `dd` deleted the next block',
  );

  // `u` undoes that command (the block comes back as it was, not as a new one) and `dd` again.
  await app.key('u');
  await app.idle();
  await fileBecomes(
    app,
    file,
    '# Vim bloki\n\n- Wiersz A\n- Wiersz B\n- Nowy pod B żółw\n- Wiersz C\n',
    '`u` undid the `dd`',
  );
  await app.key('k');
  assert.equal(await focusedText(app), 'Wiersz A');
  await app.key('d');
  await app.key('d');
  await app.idle();
  await fileBecomes(
    app,
    file,
    '# Vim bloki\n\n- Wiersz B\n- Nowy pod B żółw\n- Wiersz C\n',
    'and `dd` again took it out',
  );

  // `yy` then `p`: a copy below, with the focus on it.
  await app.key('y');
  await app.key('y');
  await app.key('p');
  await app.idle();
  await fileBecomes(
    app,
    file,
    '# Vim bloki\n\n- Wiersz B\n- Wiersz B\n- Nowy pod B żółw\n- Wiersz C\n',
    '`yy` and `p` put a copy of the block below it',
  );
  assert.equal(await focusedText(app), 'Wiersz B');

  // One undo takes the paste back (Vim mode off: its own keys have no undo for blocks).
  await app.key('Escape');
  await app.click({ objectName: 'statusbar-vim-btn' });
  await app.click({ text: 'Wiersz C', exact: true });
  await app.key('Ctrl+Z');
  await app.idle();
  await fileBecomes(
    app,
    file,
    '# Vim bloki\n\n- Wiersz B\n- Nowy pod B żółw\n- Wiersz C\n',
    'one undo took the `p` back',
  );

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

test('Ctrl+J from Tasks puts the caret in today’s add-a-block field: the letters typed at once are kept, and nothing typed writes nothing', async () => {
  const app = await session.app();
  const journal = await app.journalFile();
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ objectName: 'tasks-view' });
  await app.idle();

  // Nothing typed: the field opens and closing it leaves the file as it was.
  const before = await app.read(journal);
  await app.key('Ctrl+J');
  await app.waitFor({ route: 'journal' });
  await until(async () => (await app.state()).focusedItem?.objectName === 'outliner-append-input', 'the add-a-block field has the caret');
  await app.key('Escape');
  await app.idle();
  assert.equal(await app.read(journal), before, 'an opened field and Esc wrote nothing');

  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ objectName: 'tasks-view' });
  await app.idle();
  await app.key('Ctrl+J');
  const typed = 'Wpis od razu po Ctrl+J ąćę';
  const answer = await app.type(typed);
  assert.equal(answer.focusedItem.objectName, 'outliner-append-input', JSON.stringify(answer.focusedItem));
  await until(async () => (await focusedText(app)) === typed, 'the field holds everything typed');
  await app.key('Return');
  await app.key('Escape');
  await app.idle();
  await until(async () => (await app.read(journal)).includes(`\n- ${typed}\n`), 'the whole line is in the journal file');
  await app.assertNoJsErrors();
});

// (The lock screen cannot be driven here: while App Lock is up the remote control refuses every
// command — "unlock the app before invoking IPC commands" — and the harness has no keyboard of
// its own. What is typed after Ctrl+J is held only while nothing else has the keyboard, and that
// is tested with the real lock screen in web/src/views/JournalTypeAhead.test.tsx.)
