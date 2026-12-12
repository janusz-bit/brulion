// Days of the journal as a user moves between them: going to another day ("Przejdź do dnia") and
// writing there makes that day's file and no other; a day only looked at leaves no file
// (docs/UI.md: "a day without a note shows its empty day (never created by opening it)").
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

/** `iso` moved by `days` (calendar dates, no clock involved). */
function shift(iso, days) {
  const date = new Date(`${iso}T00:00:00Z`);
  date.setUTCDate(date.getUTCDate() + days);
  return date.toISOString().slice(0, 10);
}

async function journalFiles(app) {
  return fs.readdirSync(path.join(await app.vault(), 'journals')).sort();
}

/** The journal's "go to a day" dialog, one of its shortcuts and Go. */
async function goToDay(app, shortcut) {
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
  await app.click({ objectName: 'journal-jump-btn' });
  await app.click({ objectName: `journal-jump-shortcut-${shortcut}` });
  await app.click({ objectName: 'journal-jump-go' });
  await app.waitFor({ objectName: 'journal-jump-dialog', gone: true });
}

test('a day gone to and written in gets its own file, and no other day one', async () => {
  const app = await session.app();
  const today = await app.today();
  const yesterday = shift(today, -1);
  const before = await journalFiles(app);
  assert.deepEqual(before, [`${today}.md`]);

  await goToDay(app, 'yesterday');
  await app.waitFor({ route: { view: 'page', path: `journals/${yesterday}.md` } });
  await app.click({ objectName: 'outliner-append-trigger' });
  await app.type('Wpis z wczoraj: żółw');
  await app.key('Escape');
  await app.idle();

  const file = path.join(await app.vault(), 'journals', `${yesterday}.md`);
  await until(() => fs.existsSync(file) && fs.readFileSync(file, 'utf8').includes('żółw'), 'the day\'s file holds the block');
  assert.equal(fs.readFileSync(file, 'utf8'), '- Wpis z wczoraj: żółw\n');
  assert.deepEqual(await journalFiles(app), [`${yesterday}.md`, `${today}.md`]);
  assert.ok(!(await app.read(path.join('journals', `${today}.md`))).includes('Wpis z wczoraj'));
});

test('a day only looked at leaves no file', {
  todo: 'JournalView handleConfirmJump calls createPage() for a day without a note: an empty journals/<date>.md is written by looking',
}, async () => {
  const app = await session.app();
  const before = await journalFiles(app);
  await goToDay(app, 'last-week');
  await app.idle();
  assert.deepEqual(await journalFiles(app), before);
});
