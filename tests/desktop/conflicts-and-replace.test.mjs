// Two things that touch the user's notes as files (docs/UI.md "Replace in the whole notebook",
// docs/SYNTAX.md "Two versions of a note kept in one"), in the real desktop app:
//
// - a conflict copy that Syncthing writes while the app runs is announced — the status bar's
//   button and the notifications — without a sync of the app's own, and goes with the file;
//   "Keep both" gives one note with one frontmatter;
// - a replace in the whole notebook asks first, says what it left alone, and its Undo puts every
//   byte back in the files that still hold what was written, and in no other.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });
const STAMP = 'sync-conflict-20261222-101500-ABCDEFG';

/** Another program (Syncthing) writes the file whole: a name of its own first, then the real one. */
function writeOutside(file, text) {
  const temporary = path.join(path.dirname(file), `.syncthing.${path.basename(file)}.tmp`);
  fs.writeFileSync(temporary, text);
  fs.renameSync(temporary, file);
}

const toasts = async (app) => (await app.state()).lastToasts.map((toast) => toast.text);
const toastSaying = (app, part) =>
  until(async () => (await toasts(app)).some((text) => text.includes(part)), `a toast says “${part}”`);

/** Opens the window of the replace with `find` → `replacement` and waits for the matches. */
async function openReplace(app, find, replacement, summary) {
  await app.control.call('command', { id: 'global-replace' });
  await app.waitFor({ objectName: 'global-replace-modal' });
  await app.click({ type: 'textbox', text: 'Znajdź w całym brulionie…' });
  await app.key('Ctrl+A');
  await app.type(find);
  await app.click({ type: 'textbox', text: 'Zamień na…' });
  await app.key('Ctrl+A');
  await app.type(replacement);
  await app.waitFor({ text: summary }, 20_000);
  await app.idle();
}

/** Presses a button by its name; fails when something else (a toast) lies on it. */
async function press(app, objectName) {
  const { pressGrabbedBy } = await app.click({ objectName });
  // (Empty when the press took the button away, as an answer to a question does.)
  if (pressGrabbedBy.handle) {
    assert.equal(
      pressGrabbedBy.objectName,
      objectName,
      `the press on ${objectName} went to ${JSON.stringify(pressGrabbedBy)}`,
    );
  }
}

/** "Replace all" and yes to its question; what the question said. */
async function replaceAll(app) {
  await press(app, 'replace-apply-btn');
  await app.waitFor({ objectName: 'replace-confirm-btn' });
  const [counts] = await app.find({ objectName: 'replace-confirm-counts' });
  await press(app, 'replace-confirm-btn');
  await app.waitFor({ objectName: 'replace-confirm-btn', gone: true });
  return counts.text;
}

/** The Undo of the replace's toast (a page has an "Undo" of its own in its toolbar). */
async function pressToastUndo(app) {
  const toast = (await app.find({ type: 'status', text: 'Zamieniono' }))[0];
  assert.ok(toast, 'the toast of the replace is on screen');
  const [button] = await app.find({ type: 'button', text: 'Cofnij', exact: true, within: toast.handle });
  await app.click({ handle: button.handle });
}

async function closeReplace(app) {
  await app.key('Escape');
  await app.waitFor({ objectName: 'global-replace-modal', gone: true });
}

test('a conflict copy written while the app runs is announced, and "Keep both" leaves one frontmatter', async () => {
  const app = await session.app();
  const note = await app.writeNote(
    'Remont łazienki.md',
    '---\ntags: [dom]\nstatus: otwarte\n---\n\nWersja z komputera: kupić farbę.\n',
  );
  const copy = path.join(path.dirname(note), `Remont łazienki.${STAMP}.md`);
  await app.idle();
  assert.equal(await app.exists({ objectName: 'statusbar-conflicts-btn' }), false);

  writeOutside(
    copy,
    '---\ntags: [remont]\nstatus: w toku\ntermin: 2027-01-10\n---\n\nWersja z telefonu: zadzwonić do płytkarza.\n',
  );
  await app.waitFor({ objectName: 'statusbar-conflicts-btn' }, 20_000);
  const [banner] = await app.find({ objectName: 'statusbar-conflicts-btn' });
  assert.match(banner.text, /1 konflikt/);
  await app.click({ objectName: 'statusbar-notifications-btn' });
  await app.waitFor({ text: 'Konflikt synchronizacji: Remont łazienki.md' });
  await app.key('Escape');

  // Settled on the other device: the copy goes, and so does the announcement.
  const text = fs.readFileSync(copy, 'utf8');
  fs.rmSync(copy);
  await app.waitFor({ objectName: 'statusbar-conflicts-btn', gone: true }, 20_000);

  writeOutside(copy, text);
  await app.waitFor({ objectName: 'statusbar-conflicts-btn' }, 20_000);
  await app.click({ objectName: 'statusbar-conflicts-btn' });
  await app.waitFor({ objectName: 'conflict-keep-both-btn' });
  await app.click({ objectName: 'conflict-keep-both-btn' });
  await until(() => !fs.existsSync(copy), 'the copy is resolved');
  assert.equal(
    fs.readFileSync(note, 'utf8'),
    '---\ntags: [dom, remont]\nstatus: otwarte\ntermin: 2027-01-10\n---\n\n' +
      'Wersja z komputera: kupić farbę.\n\n---\n\n```yaml\nstatus: w toku\n```\n\n' +
      'Wersja z telefonu: zadzwonić do płytkarza.\n',
  );
  await app.waitFor({ objectName: 'statusbar-conflicts-btn', gone: true });
  await app.key('Escape');
  await app.assertNoJsErrors();
});

test('a replace asks, names what it left alone, and its Undo puts the files back', async () => {
  // The window CI's Windows has: the list of matches makes the replace's window as tall as it gets.
  const app = await session.restart(['--size', '1028x749']);
  await app.idle();
  const before = {
    'Plan żółwia.md': '---\r\ntytuł: borsuk\r\n---\r\n- borsuk ąćęłńóśźż\r\n',
    'Zakupy borsuka.md': '- karma: borsuk, 2 kg\n- mleko',
    'Zoo.md': 'Borsuk w zoo.\n',
  };
  const files = {};
  for (const [name, text] of Object.entries(before)) files[name] = await app.writeNote(name, text);
  await app.idle();

  await openReplace(app, 'borsuk', 'wydra', '4 trafienia na 3 stronach');

  // The question: nothing is written before the answer, nor after a no.
  await press(app, 'replace-apply-btn');
  await app.waitFor({ objectName: 'replace-confirm-cancel' });
  await press(app, 'replace-confirm-cancel');
  await app.waitFor({ objectName: 'replace-confirm-cancel', gone: true });
  await sleep(500);
  for (const [name, text] of Object.entries(before)) {
    assert.equal(fs.readFileSync(files[name], 'utf8'), text, name);
  }

  // One page changes after the preview: it is left alone and named.
  const changed = 'Borsuk w zoo, dopisane na telefonie: źdźbło.\n';
  writeOutside(files['Zoo.md'], changed);
  const asked = await replaceAll(app);
  assert.equal(asked, 'Zamiana obejmie 4 wystąpienia na 3 stronach.');
  await toastSaying(app, 'Zamieniono 3 wystąpienia na 2 stronach');
  await toastSaying(app, 'Pominięto, zmienione od czasu podglądu: Zoo');
  assert.equal(
    fs.readFileSync(files['Plan żółwia.md'], 'utf8'),
    '---\r\ntytuł: wydra\r\n---\r\n- wydra ąćęłńóśźż\r\n',
  );
  assert.equal(fs.readFileSync(files['Zakupy borsuka.md'], 'utf8'), '- karma: wydra, 2 kg\n- mleko');
  assert.equal(fs.readFileSync(files['Zoo.md'], 'utf8'), changed);

  // Both toasts stay for a while, and none of them lies on the buttons of the open window, however
  // many matches it lists.
  const many = await app.writeNote('Nora.md', '- borsuk\n'.repeat(12));
  await openReplace(app, 'borsuk', 'kuna', '13 trafień na 2 stronach');
  assert.equal((await app.find({ type: 'status', text: 'Zamieniono' })).length, 1);
  await press(app, 'replace-apply-btn');
  await app.waitFor({ objectName: 'replace-confirm-cancel' });
  await press(app, 'replace-confirm-cancel');
  await app.waitFor({ objectName: 'replace-confirm-cancel', gone: true });
  assert.equal(fs.readFileSync(many, 'utf8'), '- borsuk\n'.repeat(12));

  // The Undo works from the toast after the window was closed.
  await closeReplace(app);
  await pressToastUndo(app);
  await toastSaying(app, 'Cofnięto na 2 stronach');
  assert.equal(fs.readFileSync(files['Plan żółwia.md'], 'utf8'), before['Plan żółwia.md']);
  assert.equal(fs.readFileSync(files['Zakupy borsuka.md'], 'utf8'), before['Zakupy borsuka.md']);
  assert.equal(fs.readFileSync(files['Zoo.md'], 'utf8'), changed);
  await app.assertNoJsErrors();
});

test('the Undo leaves a page typed into since, saved or not yet', async () => {
  const app = await session.app();
  const open = await app.writeNote('Otwarta.md', '- jaskółka pierwsza\n');
  const other = await app.writeNote('Druga.md', '- jaskółka druga\n');
  await app.idle();
  await openReplace(app, 'jaskółka', 'sikorka', '2 trafienia na 2 stronach');
  await replaceAll(app);
  await toastSaying(app, 'Zamieniono 2 wystąpienia na 2 stronach');
  await closeReplace(app);

  await app.control.call('open', { ref: 'Otwarta' });
  await app.waitFor({ route: { view: 'page', path: 'Otwarta.md' } });
  await app.openBlock({ text: 'sikorka pierwsza', exact: true });
  await app.key('End');
  await app.type(' — dopisane: źdźbło');
  // The caret is still in the block: the text is in no file yet.
  assert.equal(fs.readFileSync(open, 'utf8'), '- sikorka pierwsza\n');

  await pressToastUndo(app);
  await toastSaying(app, 'Cofnięto na 1 stronie');
  await toastSaying(app, 'Nie cofnięto, zmienione po zamianie: Otwarta');
  await app.idle();
  assert.equal(fs.readFileSync(open, 'utf8'), '- sikorka pierwsza — dopisane: źdźbło\n');
  assert.equal(fs.readFileSync(other, 'utf8'), '- jaskółka druga\n');
  await app.assertNoJsErrors();
});
