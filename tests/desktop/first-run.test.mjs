// A new user's first minutes with the real app: the setup, the first notes written through the
// window, and what is there again after the app was closed and opened.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { App, Profile, canScreenshot, until, useApp } from './lib/app.mjs';
import { readPng } from './lib/png.mjs';

const session = useApp({ after, afterEach });

// First, before the shared profile below starts (on Windows every profile is the real one): a
// profile of its own, set up in English on an English system.
test('the setup in English leaves today\'s journal in English', async () => {
  const profile = new Profile({ env: { LANG: 'en_US.UTF-8', LC_ALL: '', LC_MESSAGES: '' } });
  let app;
  try {
    app = await App.start(profile);
    await app.waitFor({ objectName: 'intro-view' }, 30_000);
    await app.click({ objectName: 'intro-lang-en' });
    await app.waitFor({ text: 'Welcome to Brulion', exact: true });
    for (let step = 0; step < 4; step += 1) {
      await app.click({ objectName: 'intro-next-btn' });
    }
    await app.waitFor({ objectName: 'intro-view', gone: true });
    await app.idle();

    assert.equal((await app.state()).language, 'en');
    const file = await app.journalFile();
    const journal = await until(async () => {
      const text = await app.read(file);
      return /^- Welcome to Brulion/m.test(text) ? text : null;
    }, 'the journal file is in English');
    assert.doesNotMatch(journal, /Witaj|Brulionie/);
    assert.match(journal, /^- \[ \] Write your first note or task #start$/m);
    await app.waitFor({ text: 'Welcome to Brulion — this is today' });
    assert.equal(await app.exists({ text: 'Witaj w Brulionie — to Twój dzisiejszy dziennik' }), false);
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

test('a new profile is greeted with the setup, which ends in today\'s journal', async () => {
  const app = await session.app();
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
  // (Compared as paths: the app writes Windows' with forward slashes.)
  const vault = await app.vault();
  assert.equal(path.resolve(vault), path.resolve(session.profile().vault));
  const journal = await app.read(await app.journalFile());
  assert.match(journal, /^- Witaj w Brulionie/m);
  assert.equal(await app.exists({ text: 'Witaj w Brulionie — to Twój dzisiejszy dziennik' }), true);
});

test('what is typed into the journal is in its file, Polish letters and all', async () => {
  const app = await session.app();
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
  const app = await session.app();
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
  let app = await session.app();
  // The first look follows the system, dark or light: the other one is chosen here.
  const dark = (await app.state()).theme.dark;
  const other = dark ? 'Przełącz na jasny motyw' : 'Przełącz na ciemny motyw';
  await app.click({ text: other, exact: true });
  await until(async () => (await app.state()).theme.dark === !dark, 'the other theme is on');
  await app.idle();
  const file = await app.journalFile();
  const before = await app.read(file);

  app = await session.restart();

  assert.equal(await app.exists({ objectName: 'intro-view' }), false);
  const state = await app.state();
  assert.equal(state.language, 'pl');
  assert.equal(state.theme.dark, !dark);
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

test('--size gives the window a phone\'s size, and the app its phone layout', async () => {
  let app = await session.app();
  // The desktop layout has the rail down its side and no bottom bar.
  assert.equal(await app.exists({ objectName: 'rail-vault-btn' }), true);
  assert.equal(await app.exists({ objectName: 'mobile-pill' }), false);

  app = await session.restart(['--size', '412x915']);
  const { window } = await app.state();
  // The width asked for, which is what makes the layout a phone's; and the height, or as much
  // of it as the screen has (a CI Mac's screen is lower than a phone is tall).
  assert.ok(Math.abs(window.width - 412) <= 2, JSON.stringify(window));
  assert.ok(window.height >= 480 && window.height <= 917, JSON.stringify(window));
  await app.waitFor({ objectName: 'mobile-pill' });
  assert.equal(await app.exists({ objectName: 'rail-vault-btn' }), false);
  // The notes are the same ones, whatever the window's size.
  await app.waitFor({ text: 'Zakupy na sobotę', exact: true });
});

test('--size allows a landscape phone height down to 360 px (844x390)', async () => {
  const app = await session.restart(['--size', '844x390']);
  const { window } = await app.state();
  if (process.platform === 'linux') {
    assert.equal(window.width, 844, JSON.stringify(window));
    assert.equal(window.height, 390, JSON.stringify(window));
  } else if (process.platform === 'darwin') {
    // Tauri's macOS TitleBarStyle::Visible uses FullSizeContentView, so WKWebView's innerHeight
    // excludes the native ~28 pt title bar (390 -> ~362 px, still well below the old 480-28=452 px clamp).
    assert.ok(Math.abs(window.width - 844) <= 2, JSON.stringify(window));
    assert.ok(window.height >= 340 && window.height <= 392, JSON.stringify(window));
  } else {
    assert.ok(Math.abs(window.width - 844) <= 2, JSON.stringify(window));
    assert.ok(Math.abs(window.height - 390) <= 2, JSON.stringify(window));
  }
  await app.waitFor({ objectName: 'mobile-pill' });
  assert.equal(await app.exists({ objectName: 'rail-vault-btn' }), false);
  await app.waitFor({ text: 'Zakupy na sobotę', exact: true });
  if (canScreenshot) {
    const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-size-'));
    try {
      const shot = await app.screenshot(path.join(folder, 'landscape.png'));
      const picture = readPng(fs.readFileSync(shot));
      assert.deepEqual([picture.width, picture.height], [844, 390]);
    } finally {
      fs.rmSync(folder, { recursive: true, force: true });
    }
  }
});
