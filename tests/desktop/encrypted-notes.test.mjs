// Encrypted notes and inline encrypted passages in the real desktop app, with Polish text and a
// Polish password. A whole note encrypted from its menu (`Sejf.md` → `Sejf.mdenc`) leaves no
// byte of its text on disk — neither in the notebook nor anywhere in the app's profile (index
// cache, history, settings, the WebView's own storage); a restart opens it locked behind its
// card with the hint; a wrong password is refused and leaves the file byte-identical; the right
// one shows the exact text; Search finds nothing in it while it is locked; permanent decryption
// writes the original text back byte for byte. An inline passage (`%%🔐…🔐%%`) in a plain note
// does the same: hidden on disk, a wrong password refused, revealed, then decrypted in place.
// Neither stays on the screen once it was not used for the time set, with nothing touched, and
// what was typed just before is saved.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const PASSWORD = 'Źdźbło trawy';
// The right password without its Polish letters: what a keyboard without them would give.
const WRONG_PASSWORD = 'Zdzblo trawy';
const HINT = 'łąka za stodołą';
const SECRET_LINE = 'Zażółć gęślą jaźń';
const SECRET_CANARY_LINE = 'drugi blok: chrząszcz źródlany 8471';
// `Zażółć gęślą jaźń` itself is bundled in `web/src/i18n/pl.ts` (`fontPickerPangram`), so on a
// second launch WebView2's V8 bytecode `Code Cache/js/*` legitimately caches the app's own JS
// bundle containing those words. Scan the notebook for both the pangram and the canary, and scan
// every profile folder (including every WebView store and cache, with zero exclusions) for the
// unique Polish canary words and the password.
const VAULT_SECRET_WORDS = ['Zażółć', 'gęślą', 'jaźń', 'chrząszcz', 'źródlany'];
const PROFILE_SECRET_WORDS = ['chrząszcz', 'źródlany', 'Źdźbło'];
const NOTE_TEXT = `- ${SECRET_LINE}\n- ${SECRET_CANARY_LINE}\n`;
const WRONG_PASSWORD_MESSAGE = 'Nieprawidłowe hasło (lub zaszyfrowana treść została zmieniona).';

/**
 * Where a word of `words` lies in a file under `folders` (`file: word` each): as UTF-8 and as
 * UTF-16LE (WebKit's local storage), composed and decomposed. Large files (a WebView's cache)
 * are read too, up to 64 MiB each.
 */
function leaksUnder(folders, words) {
  const needles = words.flatMap((word) =>
    [...new Set([word, word.normalize('NFD')])].flatMap((form) => [
      { word, bytes: Buffer.from(form, 'utf8') },
      { word, bytes: Buffer.from(form, 'utf16le') },
    ]),
  );
  const found = [];
  const visit = (entry) => {
    let stat;
    try {
      stat = fs.lstatSync(entry);
    } catch {
      return; // Gone while we looked (a temporary file).
    }
    if (stat.isDirectory()) {
      for (const name of fs.readdirSync(entry)) {
        visit(path.join(entry, name));
      }
      return;
    }
    if (!stat.isFile() || stat.size > 64 * 1024 * 1024) {
      return;
    }
    let bytes;
    try {
      bytes = fs.readFileSync(entry);
    } catch {
      return;
    }
    for (const { word, bytes: needle } of needles) {
      if (bytes.includes(needle)) {
        found.push(`${entry}: ${word}`);
      }
    }
  };
  folders.filter((folder) => fs.existsSync(folder)).forEach(visit);
  return [...new Set(found)];
}

/** Every folder the app writes to for this profile: the notebook, settings, caches, its state. */
function profileFolders() {
  const profile = session.profile();
  return [...new Set([profile.vault, ...profile.folders])];
}

async function assertNoLeakOnDisk(words, what, folders = profileFolders()) {
  // Saves of caches can come a moment later: wait until nothing more is written, then look.
  const app = await session.app();
  await app.idle();
  await until(async () => leaksUnder(folders, words).length === 0 || null, what).catch(() => {});
  assert.deepEqual(leaksUnder(folders, words), [], what);
}

async function assertNoNoteLeakOnDisk(what) {
  await assertNoLeakOnDisk(VAULT_SECRET_WORDS, `${what} (vault)`, [session.profile().vault]);
  await assertNoLeakOnDisk(PROFILE_SECRET_WORDS, `${what} (profile)`, profileFolders());
}

async function openPage(app, file) {
  await until(
    () => app.control.call('open', { ref: file }).then(() => true, () => null),
    `the app opens ${file}`,
  );
  await app.waitFor({ route: { view: 'page', path: file } });
}

/** Clicks an input (by its `data-testid`) and replaces what it holds with `text`. */
async function fill(app, objectName, text) {
  await app.click({ objectName });
  await app.key('Ctrl+A');
  await app.key('Backspace');
  await app.type(text);
}

async function textOf(app, objectName) {
  await app.waitFor({ objectName });
  const [item] = await app.find({ objectName });
  return item.text;
}

async function shows(app, text) {
  return (await app.find({ text })).length > 0;
}

async function searchFor(app, query) {
  await app.control.call('navigate', { route: 'search' });
  await app.waitFor({ route: 'search' });
  // The route is set at once; the view's code can still be on its way right after a start.
  await app.waitFor({ objectName: 'search-view' });
  await app.click({ type: 'searchbox' });
  await app.key('Ctrl+A');
  await app.key('Backspace');
  await app.type(query);
}

async function openEncryptModal(app) {
  await app.click({ objectName: 'page-desktop-more-btn' });
  await app.click({ objectName: 'page-encrypt-btn' });
  await app.waitFor({ objectName: 'note-encryption-modal' });
}

test('an encrypted note leaves no plaintext on disk, opens locked after a restart, refuses a wrong password and decrypts byte for byte', async () => {
  const app = await session.app();
  const plainFile = await app.writeNote('Sejf.md', NOTE_TEXT);
  const encFile = path.join(path.dirname(plainFile), 'Sejf.mdenc');

  // A control: the scan sees the words while the note is plain, and Search finds them.
  assert.notDeepEqual(leaksUnder([session.profile().vault], VAULT_SECRET_WORDS), []);
  assert.notDeepEqual(leaksUnder(profileFolders(), ['chrząszcz', 'źródlany']), []);
  await searchFor(app, 'źródlany');
  await until(
    async () => (await app.find({ text: 'źródlany', within: await app.handleOf('search-view'), type: 'button' }))[0],
    'Search finds the plain note',
  );

  // Encrypt the whole note from its menu, with a hint.
  await openPage(app, 'Sejf.md');
  await app.waitFor({ text: SECRET_LINE, exact: true });
  await openEncryptModal(app);
  await fill(app, 'enc-modal-password-input', PASSWORD);
  await fill(app, 'enc-modal-confirm-input', PASSWORD);
  await fill(app, 'enc-modal-hint-input', HINT);
  await app.click({ objectName: 'enc-modal-submit-btn' });
  await app.waitFor({ objectName: 'note-encryption-modal', gone: true });
  await app.waitFor({ route: { view: 'page', path: 'Sejf.mdenc' } });
  await app.waitFor({ objectName: 'encrypted-note-unlocked-banner' });
  assert.equal(fs.existsSync(plainFile), false, 'Sejf.md is gone');
  assert.equal(fs.existsSync(encFile), true, 'Sejf.mdenc is written');
  const encrypted = fs.readFileSync(encFile);
  assert.ok(encrypted.includes(Buffer.from(HINT)), 'the hint is kept in the clear');
  await assertNoNoteLeakOnDisk('no plaintext on disk after encrypting');

  // Lock: the text leaves the window, and Search finds nothing in the note.
  await app.click({ objectName: 'page-lock-note-btn' });
  await app.waitFor({ objectName: 'encrypted-note-lock-card' });
  assert.equal(await shows(app, 'Zażółć'), false, 'the text is not shown once locked');
  await searchFor(app, 'źródlany');
  await app.waitFor({ text: 'Brak wyników dla „źródlany”', exact: true });

  // Restart: the note opens locked, behind its card with the hint; still nothing on disk.
  const restarted = await session.restart();
  await assertNoNoteLeakOnDisk('no plaintext on disk after a restart');
  await searchFor(restarted, 'źródlany');
  await restarted.waitFor({ text: 'Brak wyników dla „źródlany”', exact: true });
  await openPage(restarted, 'Sejf.mdenc');
  await restarted.waitFor({ objectName: 'encrypted-note-lock-card' });
  assert.equal(await textOf(restarted, 'encrypted-note-hint'), `Podpowiedź: ${HINT}`);
  assert.equal(await shows(restarted, 'Zażółć'), false, 'the text is not shown after a restart');
  assert.equal(await restarted.exists({ objectName: 'encrypted-note-unlocked-banner' }), false);

  // A wrong password is refused; the file is byte-identical.
  await fill(restarted, 'encrypted-note-unlock-input', WRONG_PASSWORD);
  await restarted.click({ objectName: 'encrypted-note-unlock-btn' });
  assert.equal(await textOf(restarted, 'encrypted-note-unlock-error'), WRONG_PASSWORD_MESSAGE);
  assert.equal(await shows(restarted, 'Zażółć'), false, 'a wrong password shows nothing');
  assert.ok(fs.readFileSync(encFile).equals(encrypted), 'a wrong password changes no byte');

  // The right password shows the exact text and writes nothing.
  await fill(restarted, 'encrypted-note-unlock-input', PASSWORD);
  await restarted.click({ objectName: 'encrypted-note-unlock-btn' });
  await restarted.waitFor({ objectName: 'encrypted-note-unlocked-banner' });
  await restarted.waitFor({ text: SECRET_LINE, exact: true });
  await restarted.waitFor({ text: SECRET_CANARY_LINE, exact: true });
  assert.ok(fs.readFileSync(encFile).equals(encrypted), 'unlocking changes no byte');
  await assertNoNoteLeakOnDisk('no plaintext on disk while the note is unlocked');

  // Permanent decryption: a wrong password changes nothing; the right one writes `Sejf.md`
  // back with the original text, byte for byte.
  await restarted.click({ objectName: 'page-decrypt-note-btn' });
  await restarted.waitFor({ objectName: 'note-encryption-modal' });
  await fill(restarted, 'enc-modal-password-input', WRONG_PASSWORD);
  await restarted.click({ objectName: 'enc-modal-submit-btn' });
  assert.equal(await textOf(restarted, 'enc-modal-error'), WRONG_PASSWORD_MESSAGE);
  assert.ok(fs.readFileSync(encFile).equals(encrypted), 'a wrong password changes no byte');
  await fill(restarted, 'enc-modal-password-input', PASSWORD);
  await restarted.click({ objectName: 'enc-modal-submit-btn' });
  await restarted.waitFor({ objectName: 'note-encryption-modal', gone: true });
  await restarted.waitFor({ route: { view: 'page', path: 'Sejf.md' } });
  await until(() => !fs.existsSync(encFile) || null, 'Sejf.mdenc is gone');
  assert.ok(fs.readFileSync(plainFile).equals(Buffer.from(NOTE_TEXT, 'utf8')), 'the original bytes');
  await searchFor(restarted, 'źródlany');
  await until(
    async () =>
      (await restarted.find({ text: 'źródlany', within: await restarted.handleOf('search-view'), type: 'button' }))[0],
    'Search finds the decrypted note again',
  );
});

test('an encrypted inline passage stays off disk, refuses a wrong password, reveals and decrypts in place', async () => {
  const app = await session.app();
  const SECRET = 'Kod do furtki: źrebię żółwia 4711';
  const SECRET_WORDS_INLINE = ['źrebię', 'żółwia'];
  const NOTE = '- Notatka jawna: łąka\n';
  const file = await app.writeNote('Furtka.md', NOTE);

  await openPage(app, 'Furtka.md');
  await app.waitFor({ text: 'Notatka jawna: łąka', exact: true });
  await openEncryptModal(app);
  await app.click({ text: 'Fragment tekstu (%%🔐...🔐%%)', exact: true });
  await app.waitFor({ objectName: 'enc-inline-text-input' });
  await fill(app, 'enc-inline-text-input', SECRET);
  await fill(app, 'enc-modal-password-input', PASSWORD);
  await fill(app, 'enc-modal-confirm-input', PASSWORD);
  await fill(app, 'enc-modal-hint-input', HINT);
  await app.click({ objectName: 'enc-modal-submit-btn' });
  await app.waitFor({ objectName: 'note-encryption-modal', gone: true });
  await app.waitFor({ objectName: 'inline-span-card-0' });

  // The note keeps its plain text and gains a fragment; the passage is nowhere on disk.
  const stored = await until(() => {
    const text = fs.readFileSync(file, 'utf8');
    return text.includes('%%🔐') ? text : null;
  }, 'the fragment is written');
  assert.ok(stored.startsWith(NOTE), stored);
  await assertNoLeakOnDisk(SECRET_WORDS_INLINE, 'no inline plaintext on disk after encrypting');

  // A restart locks the passage again, and Search does not find it.
  const restarted = await session.restart();
  await searchFor(restarted, 'źrebię');
  await restarted.waitFor({ text: 'Brak wyników dla „źrebię”', exact: true });
  await openPage(restarted, 'Furtka.md');
  await restarted.waitFor({ objectName: 'inline-span-card-0' });
  assert.equal(await shows(restarted, 'źrebię'), false, 'the passage is not shown');

  // A wrong password: an error, the note byte-identical (also asking to decrypt in place).
  const before = fs.readFileSync(file);
  await fill(restarted, 'inline-span-password-0', WRONG_PASSWORD);
  await restarted.click({ objectName: 'inline-span-reveal-0' });
  assert.equal(await textOf(restarted, 'inline-span-error-0'), WRONG_PASSWORD_MESSAGE);
  await fill(restarted, 'inline-span-password-0', WRONG_PASSWORD);
  await restarted.click({ objectName: 'inline-span-permanent-0' });
  assert.equal(await textOf(restarted, 'inline-span-error-0'), WRONG_PASSWORD_MESSAGE);
  await restarted.idle();
  assert.ok(fs.readFileSync(file).equals(before), 'a wrong password changes no byte');
  assert.equal(await shows(restarted, 'źrebię'), false);

  // The right password reveals the exact text without writing it.
  await fill(restarted, 'inline-span-password-0', PASSWORD);
  await restarted.click({ objectName: 'inline-span-reveal-0' });
  assert.equal(await textOf(restarted, 'inline-span-revealed-0'), SECRET);
  assert.ok(fs.readFileSync(file).equals(before), 'revealing changes no byte');
  await assertNoLeakOnDisk(SECRET_WORDS_INLINE, 'no inline plaintext on disk while revealed');

  // Decrypt in place: the passage is plain text in the note again.
  await restarted.click({ objectName: 'inline-span-permanent-0' });
  await restarted.waitFor({ objectName: 'inline-encrypted-spans-panel', gone: true });
  const after = await until(() => {
    const text = fs.readFileSync(file, 'utf8');
    return text.includes(SECRET) ? text : null;
  }, 'the passage is written in the clear');
  assert.ok(after.startsWith(NOTE), after);
  assert.equal(after.includes('🔐'), false, after);
});

test('an open note, and a passage beside it, leave the screen when their time is over, and what was typed is saved', async () => {
  const app = await session.app();
  await app.control.call('set', { key: 'encryptionKeyTimeoutMinutes', value: 1 });
  const TYPED = 'dopisane przed blokadą: żaba 5209';
  const PASSAGE = 'Szyfr do kłódki: 3306 ćma';
  await app.writeNote('Skrytka.md', `- ${SECRET_LINE}\n`);
  await app.writeNote('Kłódka.md', '- Obok: łąka\n');
  const encFile = path.join(session.profile().vault, 'Skrytka.mdenc');

  await openPage(app, 'Kłódka.md');
  await openEncryptModal(app);
  await app.click({ text: 'Fragment tekstu (%%🔐...🔐%%)', exact: true });
  await app.waitFor({ objectName: 'enc-inline-text-input' });
  await fill(app, 'enc-inline-text-input', PASSAGE);
  await fill(app, 'enc-modal-password-input', PASSWORD);
  await fill(app, 'enc-modal-confirm-input', PASSWORD);
  await app.click({ objectName: 'enc-modal-submit-btn' });
  await app.waitFor({ objectName: 'note-encryption-modal', gone: true });
  assert.equal(await textOf(app, 'inline-span-revealed-0'), PASSAGE);

  await openPage(app, 'Skrytka.md');
  await app.waitFor({ text: SECRET_LINE, exact: true });
  await openEncryptModal(app);
  await fill(app, 'enc-modal-password-input', PASSWORD);
  await fill(app, 'enc-modal-confirm-input', PASSWORD);
  await app.click({ objectName: 'enc-modal-submit-btn' });
  await app.waitFor({ route: { view: 'page', path: 'Skrytka.mdenc' } });
  await app.waitFor({ objectName: 'encrypted-note-unlocked-banner' });

  // Typed and left in the open field: nothing but the lock saves it.
  await app.click({ text: SECRET_LINE, exact: true });
  await app.key('End');
  await app.type(`, ${TYPED}`);
  const typedAt = Date.now();
  const before = fs.readFileSync(encFile);
  await new Promise((resolve) => setTimeout(resolve, 45_000));
  assert.ok(await app.exists({ objectName: 'encrypted-note-unlocked-banner' }), 'still open');
  assert.ok(fs.readFileSync(encFile).equals(before), 'the text is in the field alone');

  await until(
    () => app.exists({ objectName: 'encrypted-note-lock-card' }),
    'the note locks by itself',
    40_000,
  );
  assert.ok(Date.now() - typedAt >= 55_000, 'not before its time');
  assert.equal(await shows(app, 'Zażółć'), false, 'the text left the screen');
  assert.equal(await shows(app, 'żaba 5209'), false, 'so did what was typed');
  assert.ok(!fs.readFileSync(encFile).equals(before), 'which was saved');

  await openPage(app, 'Kłódka.md');
  await app.waitFor({ objectName: 'inline-span-password-0' });
  assert.equal(await shows(app, 'ćma'), false, 'the passage is locked with it');

  await openPage(app, 'Skrytka.mdenc');
  await fill(app, 'encrypted-note-unlock-input', PASSWORD);
  await app.click({ objectName: 'encrypted-note-unlock-btn' });
  await app.waitFor({ text: `${SECRET_LINE}, ${TYPED}`, exact: true });
});
