// A day whose journal page is encrypted (`journals/<today>.mdenc`), in the real desktop app, with
// Polish text. A quick capture into it, while the page is unlocked, goes into that page; while it is
// locked it is refused with an answer that names the lock, and the text stays in the field until the
// page is unlocked. The folder is read from the disk each time: no plain `<today>.md` appears beside
// the page, and no file of the notebook or of the app's profile holds a word of what was captured.
// The journal shows such a day as encrypted, with no field to type into, and leads to its page.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { promisify } from 'node:util';
import { appBinary, sleep, until, useApp } from './lib/app.mjs';
import { X11Client } from './lib/x11.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const PASSWORD = 'Źdźbło trawy';
/** One word of each text is in no file of the app itself, so that it can be looked for. */
const UNLOCKED_TEXT = 'Prezent dla Łucji: świecznik-żółwiówka';
const UNLOCKED_WORD = 'żółwiówka';
const LOCKED_TEXT = 'Schować klucz: skrytkożaba';
const LOCKED_WORD = 'skrytkożaba';

const journals = () => path.join(session.profile().vault, 'journals');

/** The files of the notebook and the profile that hold `word` (UTF-8, or WebKit's UTF-16LE). */
function filesWith(word) {
  const needles = [Buffer.from(word, 'utf8'), Buffer.from(word, 'utf16le')];
  const profile = session.profile();
  const found = [];
  const visit = (entry) => {
    const stat = fs.lstatSync(entry, { throwIfNoEntry: false });
    if (stat?.isDirectory()) {
      for (const name of fs.readdirSync(entry)) visit(path.join(entry, name));
    } else if (stat?.isFile()) {
      let bytes;
      try {
        bytes = fs.readFileSync(entry);
      } catch {
        return; // Gone while we looked, or a file of the WebView's that is held open.
      }
      if (needles.some((needle) => bytes.includes(needle))) found.push(entry);
    }
  };
  for (const folder of new Set([profile.vault, ...profile.folders])) visit(folder);
  return found;
}

async function assertOnlyTheEncryptedPage(app, today, words, what) {
  await app.idle();
  assert.deepEqual(fs.readdirSync(journals()), [`${today}.mdenc`], `${what}: the folder`);
  for (const word of words) {
    assert.deepEqual(filesWith(word), [], `${what}: “${word}” is on the disk`);
  }
}

async function fill(app, objectName, text) {
  await app.click({ objectName });
  await app.key('Ctrl+A');
  await app.key('Backspace');
  await app.type(text);
}

async function openPage(app, file) {
  await until(
    () => app.control.call('open', { ref: file }).then(() => true, () => null),
    `the app opens ${file}`,
  );
  await app.waitFor({ route: { view: 'page', path: file } });
}

async function openCapture(app) {
  await app.control.call('command', { id: 'capture-open' });
  await app.waitFor({ objectName: 'capture-textarea' });
}

const captureText = async (app) => (await app.find({ objectName: 'capture-textarea' }))[0]?.text;

test('a quick capture goes into the encrypted page of the day or nowhere', async () => {
  const app = await session.app();
  const today = await app.today();
  const plain = `journals/${today}.md`;
  const encrypted = `journals/${today}.mdenc`;
  await openPage(app, plain);
  await app.click({ objectName: 'page-desktop-more-btn' });
  await app.click({ objectName: 'page-encrypt-btn' });
  await app.waitFor({ objectName: 'note-encryption-modal' });
  await fill(app, 'enc-modal-password-input', PASSWORD);
  await fill(app, 'enc-modal-confirm-input', PASSWORD);
  await app.click({ objectName: 'enc-modal-submit-btn' });
  await app.waitFor({ route: { view: 'page', path: encrypted } });
  await app.waitFor({ objectName: 'encrypted-note-unlocked-banner' });
  await assertOnlyTheEncryptedPage(app, today, [], 'encrypted');
  const file = path.join(journals(), `${today}.mdenc`);
  const first = fs.readFileSync(file);

  // Unlocked: into the page, which shows it.
  await openCapture(app);
  await app.type(UNLOCKED_TEXT);
  await app.click({ objectName: 'capture-save-btn' });
  await app.waitFor({ objectName: 'quick-capture', gone: true });
  await app.idle();
  assert.deepEqual(fs.readdirSync(journals()), [`${today}.mdenc`], 'no plain page beside it');
  await until(() => !fs.readFileSync(file).equals(first) || null, 'the encrypted page is written');
  await openPage(app, encrypted);
  await app.waitFor({ text: UNLOCKED_TEXT });
  await assertOnlyTheEncryptedPage(app, today, [UNLOCKED_WORD], 'captured while unlocked');

  // Locked: refused by name, the text stays, and nothing is written.
  await app.click({ objectName: 'page-lock-note-btn' });
  await app.waitFor({ objectName: 'encrypted-note-lock-card' });
  const second = fs.readFileSync(file);
  await openCapture(app);
  await app.type(LOCKED_TEXT);
  await app.click({ objectName: 'capture-save-btn' });
  await app.waitFor({
    text: `Strona „${today}” jest zaszyfrowana i zablokowana. Odblokuj ją, a potem spróbuj ponownie.`,
  });
  assert.equal(await captureText(app), LOCKED_TEXT);
  assert.ok(fs.readFileSync(file).equals(second), 'the encrypted page is as it was');
  await assertOnlyTheEncryptedPage(app, today, [LOCKED_WORD], 'refused while locked');

  // So is one of the command line and scripts, by the remote control.
  await assert.rejects(app.control.call('capture', { text: LOCKED_TEXT }), (err) => {
    assert.equal(err.code, 'note_locked');
    assert.match(err.message, /zablokowana/);
    return true;
  });

  // Closed, it is in no file, and a quit asks about it.
  await app.key('Escape');
  await app.waitFor({ objectName: 'quick-capture', gone: true });
  await app.control.call('quit');
  await app.waitFor({ objectName: 'unsaved-source' }, undefined, 'the app asks before it quits');
  const lost = (await app.find({ objectName: 'unsaved-draft' })).map(({ text }) => text);
  assert.deepEqual(lost, ['Twoja szybka notatka nie jest zapisana.']);
  await app.click({ objectName: 'unsaved-source-keep' });
  await app.waitFor({ objectName: 'unsaved-source', gone: true });
  await assertOnlyTheEncryptedPage(app, today, [LOCKED_WORD], 'the draft is in memory');

  // Unlocked, opened again: the text is there, and goes into the page now.
  await fill(app, 'encrypted-note-unlock-input', PASSWORD);
  await app.click({ objectName: 'encrypted-note-unlock-btn' });
  await app.waitFor({ objectName: 'encrypted-note-unlocked-banner' });
  await openCapture(app);
  assert.equal(await captureText(app), LOCKED_TEXT);
  await app.click({ objectName: 'capture-save-btn' });
  await app.waitFor({ objectName: 'quick-capture', gone: true });
  await until(() => !fs.readFileSync(file).equals(second) || null, 'the encrypted page is written');
  await openPage(app, encrypted);
  await app.waitFor({ text: LOCKED_TEXT });
  await app.waitFor({ text: UNLOCKED_TEXT });
  await assertOnlyTheEncryptedPage(app, today, [LOCKED_WORD, UNLOCKED_WORD], 'captured at last');
});

// The capture's own window is hidden when it is closed, and goes on behind the others. (That it knows
// so rests on the `blur` of a window that the system hides.)
test("the capture's hidden window leaves the draft of the dialog alone", async (t) => {
  if (process.platform !== 'linux') {
    t.skip("the capture's window is closed through the X display");
    return;
  }
  const app = await session.app();
  const today = fs.readdirSync(journals())[0].replace('.mdenc', '');
  await openPage(app, `journals/${today}.mdenc`);
  if (await app.exists({ objectName: 'encrypted-note-lock-card' })) {
    await fill(app, 'encrypted-note-unlock-input', PASSWORD);
    await app.click({ objectName: 'encrypted-note-unlock-btn' });
  }
  await app.waitFor({ objectName: 'encrypted-note-unlocked-banner' });
  const x11 = await X11Client.connect(process.env.DISPLAY);
  try {
    await x11.watchSubstructure();
    const [own] = await Promise.all([
      x11.waitForMappedWindow({ minWidth: 380, minHeight: 300 }),
      // (As the tray's "Quick Capture" does.)
      promisify(execFile)(appBinary(), ['brulion://capture'], {
        env: session.profile().environment(),
      }),
    ]);
    await x11.focusWindow(own.windowId);
    // Loaded, it has asked whether today's page is open.
    await sleep(5_000);
    await x11.askToClose(own.windowId);
    await until(async () => !(await x11.isShown(own.windowId)), 'the window is hidden');

    // A text for a page of its own is stored, and stays the dialog's when today's page is locked.
    await openCapture(app);
    await app.click({ objectName: 'capture-target-page' });
    await fill(app, 'capture-textarea', 'Lista lektur');
    await app.key('Escape');
    await app.waitFor({ objectName: 'quick-capture', gone: true });
    await app.click({ objectName: 'page-lock-note-btn' });
    await app.waitFor({ objectName: 'encrypted-note-lock-card' });
    await sleep(1_000);
    await openCapture(app);
    assert.equal(await captureText(app), 'Lista lektur');
    await app.key('Ctrl+A');
    await app.key('Backspace');
    await app.click({ objectName: 'capture-target-journal' });
    await app.key('Escape');
    await app.waitFor({ objectName: 'quick-capture', gone: true });
  } finally {
    x11.close();
  }
});

test('the journal shows the day as encrypted and leads to its page', async () => {
  const app = await session.app();
  const today = fs.readdirSync(journals())[0].replace('.mdenc', '');
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
  await app.waitFor({ text: 'Notatka jest zaszyfrowana', exact: true });
  assert.equal(await app.exists({ text: UNLOCKED_WORD }), false, 'the journal shows no text of it');
  assert.equal(await app.exists({ objectName: 'outliner-append-input' }), false);
  await app.click({ text: 'Otwórz jako stronę' });
  await app.waitFor({ route: { view: 'page', path: `journals/${today}.mdenc` } });
  assert.deepEqual(fs.readdirSync(journals()), [`${today}.mdenc`]);
});
