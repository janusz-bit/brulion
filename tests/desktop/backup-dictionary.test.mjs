// A backup holds the whole notebook: also its personal dictionary (.brulion/dictionary.txt) and
// the comments of a shared notebook (.brulion/comments/*.md), which live in the settings folder
// no list of the notebook's files shows. Restoring the backup brings them back.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const WORDS = ['gęślą', 'zażółć', 'Źdźbło'];
const COMMENT = '.brulion/comments/20261129-101200-ania-k3f9.md';
const COMMENT_TEXT = '---\nnote: Żółw.md\nauthor: Ania\n---\nZażółć gęślą jaźń — ąćęłńóśźż?\n';

/** The backup the first test makes and the second restores (its file's name). */
let backup;

/** The notebook's dictionary as the app wrote it: its words, one a line. */
function dictionary(vault) {
  const file = path.join(vault, '.brulion', 'dictionary.txt');
  return fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '';
}

function words(vault) {
  return dictionary(vault).split('\n').filter(Boolean).sort();
}

/** The backups in the notebook's backup folder (the app's default: inside the notebook). */
function backups(vault) {
  const folder = path.join(vault, '.brulion-backups');
  return fs.existsSync(folder) ? fs.readdirSync(folder).filter((name) => name.endsWith('.zip')).sort() : [];
}

/** The names of a ZIP's entries, from its central directory (names are stored as they are). */
function zipEntries(file) {
  const bytes = fs.readFileSync(file);
  const names = [];
  for (let at = bytes.indexOf('PK\x01\x02', 0, 'latin1'); at !== -1; at = bytes.indexOf('PK\x01\x02', at + 4, 'latin1')) {
    const length = bytes.readUInt16LE(at + 28);
    names.push(bytes.subarray(at + 46, at + 46 + length).toString('utf8'));
  }
  return names;
}

async function openSpelling(app) {
  await app.control.call('navigate', { route: 'settings' });
  await app.waitFor({ route: 'settings' });
  await app.waitFor({ objectName: 'settings-nav-editor' });
  await app.click({ objectName: 'settings-nav-editor' });
  await app.waitFor({ objectName: 'settings-editor-spellCheck' });
  const usable = async () => (await app.find({ objectName: 'settings-spell-dict-input' }))[0]?.enabled === true;
  // The dictionary is edited where spelling is checked: off in a new profile.
  if (!(await usable())) {
    await app.click({ objectName: 'settings-editor-spellCheck' });
  }
  await until(usable, 'the dictionary can be edited');
}

test('words added to the dictionary and a comment are in the backup', async () => {
  const app = await session.app();
  const vault = await app.vault();
  await app.writeNote('Żółw.md', '# Żółw\n\n- zażółć gęślą jaźń\n');

  // The words are added in the app (Settings → Editor → Spelling → the personal dictionary).
  await openSpelling(app);
  for (const word of WORDS) {
    await app.click({ objectName: 'settings-spell-dict-input' });
    await app.type(word);
    await app.key('Return');
    await app.waitFor({ objectName: `settings-spell-dict-word-${word}` });
  }
  await until(() => words(vault).length === WORDS.length, 'the words are in the dictionary file');
  assert.deepEqual(words(vault), [...WORDS].sort());

  // A comment, as another program brings one (a sync tool, `brulion-cli comments`): the app does
  // not watch its settings folder, and the backup holds the comment all the same.
  const comment = path.join(vault, ...COMMENT.split('/'));
  fs.mkdirSync(path.dirname(comment), { recursive: true });
  fs.writeFileSync(comment, COMMENT_TEXT);

  const before = dictionary(vault);
  const had = backups(vault);
  const made = await app.control.call('command', { id: 'backup.now' });
  assert.equal(made.ok, true, JSON.stringify(made));
  // (The newest one that was not there: the schedule may make a backup of its own.)
  backup = await until(() => backups(vault).findLast((name) => !had.includes(name)) ?? null, 'a backup is made');
  const held = zipEntries(path.join(vault, '.brulion-backups', backup));
  assert.ok(held.includes(COMMENT), `the backup holds: ${held.join(', ')}`);
  assert.ok(held.includes('.brulion/dictionary.txt'), `the backup holds: ${held.join(', ')}`);
  assert.ok(held.includes('Żółw.md'), `the backup holds: ${held.join(', ')}`);
  // Nothing else of the settings folder (the app's own state and History are there too), and
  // no backup of the backups.
  assert.deepEqual(
    held.filter((name) => name.startsWith('.brulion')).sort(),
    [COMMENT, '.brulion/config.json', '.brulion/dictionary.txt'],
  );
  assert.equal(dictionary(vault), before);
});

test('restoring the backup brings the dictionary words and the comment back', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const before = dictionary(vault);
  assert.ok(backup, 'the backup of the test before');

  // The notebook moves on: a word is taken out in the app, the comment is deleted.
  await openSpelling(app);
  // (A click lands on what is drawn over its target: the toast of the backup may still be there.)
  await until(async () => {
    const [button] = await app.find({ objectName: 'settings-spell-dict-remove-zażółć' });
    return button && !button.obscured;
  }, 'the word can be taken out');
  await app.click({ objectName: 'settings-spell-dict-remove-zażółć' });
  await app.waitFor({ objectName: 'settings-spell-dict-word-zażółć', gone: true });
  await until(() => !words(vault).includes('zażółć'), 'the word is gone from the dictionary file');
  fs.rmSync(path.join(vault, ...COMMENT.split('/')));

  // Restored in the app: Backups → Restore → confirm.
  await app.click({ objectName: 'statusbar-maintenance-btn' });
  await app.waitFor({ objectName: `backup-restore-${backup}` });
  await app.click({ objectName: `backup-restore-${backup}` });
  await app.waitFor({ objectName: 'backup-restore-confirm-btn' });
  await app.click({ objectName: 'backup-restore-confirm-btn' });
  await app.waitFor({ objectName: 'backup-restore-dialog', gone: true }, 60_000);

  await until(() => dictionary(vault) === before, 'the dictionary is the backup\'s again');
  assert.deepEqual(words(vault), [...WORDS].sort());
  assert.equal(fs.readFileSync(path.join(vault, ...COMMENT.split('/')), 'utf8'), COMMENT_TEXT);
});

test('the running app uses the restored words and keeps them when a word is added', async () => {
  // (No restart: the restore read the dictionary again. Settings are opened anew, so the page
  // asks for the dictionary as it is now.)
  const app = await session.app();
  const vault = await app.vault();
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
  await openSpelling(app);
  for (const word of WORDS) {
    await app.waitFor({ objectName: `settings-spell-dict-word-${word}` });
  }

  // A word added now joins the restored ones: the file is not written from the list the app
  // had before the restore.
  const added = 'ąćęłńóśźż';
  await app.click({ objectName: 'settings-spell-dict-input' });
  await app.type(added);
  await app.key('Return');
  await app.waitFor({ objectName: `settings-spell-dict-word-${added}` });
  const expected = [...WORDS, added].sort();
  await until(() => words(vault).length === expected.length, 'the word is in the dictionary file');
  assert.deepEqual(words(vault), expected);
});
