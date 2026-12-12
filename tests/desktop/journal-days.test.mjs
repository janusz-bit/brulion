// Days of the journal as a user moves between them. Going to another day ("Przejdź do dnia") and
// writing there makes that day's file and no other. A day only looked at — gone to, reached from
// the command palette or by a link, opened as a page before anything is written in it — is shown
// and leaves no file (docs/guide "Journal": "A day's page is created with your first change. Just
// looking at it doesn't create anything"), and a day without a note starts from the journal
// template ("an empty day shows it as starting text"). A week's note is the same ("Like a day's
// page, the note is created with your first change — from its own template").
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

/**
 * Today as the app counts it. Read once, while the new notebook still has its one journal file
 * (`App.today`), and kept for the tests that come after other days were written.
 */
let todayIso;
async function todayOf(app) {
  todayIso ??= await app.today();
  return todayIso;
}

async function journalFiles(app) {
  return fs.readdirSync(path.join(await app.vault(), 'journals')).sort();
}

async function showJournal(app) {
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
}

/** The journal's "go to a day" dialog, one of its shortcuts and Go. */
async function goToDay(app, shortcut) {
  await showJournal(app);
  await app.click({ objectName: 'journal-jump-btn' });
  await app.click({ objectName: `journal-jump-shortcut-${shortcut}` });
  await app.click({ objectName: 'journal-jump-go' });
  await app.waitFor({ objectName: 'journal-jump-dialog', gone: true });
}

/** The day whose page is shown (`journals/<date>.md`), and that it is a page of the journal. */
async function shownDay(app) {
  const route = (await app.state()).currentRoute;
  assert.equal(route.view, 'page', JSON.stringify(route));
  const day = /^journals\/(\d{4}-\d{2}-\d{2})\.md$/.exec(route.path)?.[1];
  assert.ok(day, `a day's page is shown: ${JSON.stringify(route)}`);
  return day;
}

/** The page of `day` is on screen: its date for a title — not an empty window. */
async function seesDayPage(app, day) {
  await app.waitFor({ route: { view: 'page', path: `journals/${day}.md` } });
  await until(
    async () => (await app.find({ type: 'textbox', text: day, exact: true })).length === 1,
    `the page of ${day} is shown with its date for a title`,
  );
}

test('a day gone to and written in gets its own file, and no other day one', async () => {
  const app = await session.app();
  const today = await todayOf(app);
  const yesterday = shift(today, -1);
  const before = await journalFiles(app);
  assert.deepEqual(before, [`${today}.md`]);

  await goToDay(app, 'yesterday');
  await seesDayPage(app, yesterday);
  // Going there made nothing: the file comes with what is written.
  assert.deepEqual(await journalFiles(app), before);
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

test('a day only looked at is shown and leaves no file', async () => {
  const app = await session.app();
  const lastWeek = shift(await todayOf(app), -7);
  const before = await journalFiles(app);

  await goToDay(app, 'last-week');
  await seesDayPage(app, lastWeek);
  await app.idle();
  assert.deepEqual(await journalFiles(app), before);
  // An empty day to start writing in; with no file yet there is nothing to keep among the
  // favourites.
  assert.equal(await app.exists({ objectName: 'outliner-append-trigger' }), true);
  assert.equal(await app.exists({ text: 'Dodaj do ulubionych', exact: true, type: 'button' }), false);

  // Looked at from the side panel's tabs too, and left: still nothing.
  for (const tab of ['Konspekt', 'Linki']) {
    const [item] = await app.find({ text: tab, exact: true, type: 'tab', within: await app.handleOf('inspector') });
    await app.click({ handle: item.handle });
  }
  await showJournal(app);
  await app.idle();
  assert.deepEqual(await journalFiles(app), before);
});

test('tomorrow from the command palette is that day, and makes no file', async () => {
  const app = await session.app();
  await todayOf(app);
  await showJournal(app);
  const before = await journalFiles(app);

  await app.key('Ctrl+K');
  await app.type('Jutrzejszy dziennik');
  // The command names its day: that is the page it must show.
  const [command] = await until(
    async () => {
      const found = await app.find({ text: 'Jutrzejszy dziennik', type: 'option' });
      return found.length > 0 ? found : null;
    },
    'the palette offers tomorrow\'s journal',
  );
  const tomorrow = /\d{4}-\d{2}-\d{2}/.exec(command.text)?.[0];
  assert.ok(tomorrow, command.text);
  await app.click({ handle: command.handle });

  await seesDayPage(app, tomorrow);
  await app.idle();
  assert.deepEqual(await journalFiles(app), before);
});

test('today opens as a page before anything is written in it', async () => {
  const app = await session.app();
  const today = await todayOf(app);
  const file = path.join(await app.vault(), 'journals', `${today}.md`);
  await showJournal(app);

  // A new day: no note of today yet. The journal still has today at its top.
  fs.rmSync(file);
  await app.waitFor({ text: 'dzisiejszy dziennik', gone: true }, 20_000);
  const day = await app.handleOf('journal-day-today');
  const [open] = await app.find({ text: 'Otwórz jako stronę', within: day });
  assert.ok(open, 'today has "Otwórz jako stronę"');
  await app.click({ handle: open.handle });

  // The day's page — it used to be an empty, black window.
  await seesDayPage(app, today);
  assert.equal(await app.exists({ objectName: 'outliner-append-trigger' }), true);
  await app.idle();
  assert.equal(fs.existsSync(file), false);

  // What is written there is today's note.
  await app.click({ objectName: 'outliner-append-trigger' });
  await app.type('Dzisiejszy wpis: gęś');
  await app.key('Escape');
  await app.idle();
  await until(() => fs.existsSync(file) && fs.readFileSync(file, 'utf8').includes('gęś'), 'today\'s file holds the block');
  assert.equal(fs.readFileSync(file, 'utf8'), '- Dzisiejszy wpis: gęś\n');
  // Written, the day is a page like any other.
  await until(
    () => app.exists({ text: 'Dodaj do ulubionych', exact: true, type: 'button' }),
    'the written day can be kept among the favourites',
  );
});

test('a day without a note starts from the journal template, and its first change writes both', async () => {
  const app = await session.app();
  await todayOf(app);
  await app.writeNote('templates/journal.md', '- ## Plan {{date}}\n  - \n');
  const before = await journalFiles(app);

  await goToDay(app, 'year-ago');
  const day = await shownDay(app);
  await seesDayPage(app, day);
  // The template filled in for that day, shown as the day's starting text; no file for it.
  await app.waitFor({ text: `Plan ${day}` });
  await app.idle();
  assert.deepEqual(await journalFiles(app), before);

  // Typing into the template's empty block writes the day: the template and what was typed.
  const [empty] = await app.find({ text: 'Pisz lub wpisz' });
  assert.ok(empty, 'the template\'s empty block is there to type into');
  await app.click({ handle: empty.handle });
  await app.type('Kupić żółty ser');
  await app.key('Escape');
  await app.idle();
  const file = path.join(await app.vault(), 'journals', `${day}.md`);
  await until(() => fs.existsSync(file) && fs.readFileSync(file, 'utf8').includes('ser'), 'the day\'s file holds the block');
  assert.equal(fs.readFileSync(file, 'utf8'), `- ## Plan ${day}\n  - Kupić żółty ser\n`);
});

test('a link to a day opens that day and makes no file', async () => {
  const app = await session.app();
  const day = shift(await todayOf(app), 9);
  await app.writeNote('Plan tygodnia.md', `- Zajrzeć do [[${day}]]\n`);
  await app.control.call('open', { ref: 'Plan tygodnia' });
  await app.waitFor({ route: { view: 'page', path: 'Plan tygodnia.md' } });
  const before = await journalFiles(app);

  const [link] = await until(
    async () => {
      const found = await app.find({ text: day, exact: true, type: 'button' });
      return found.length > 0 ? found : null;
    },
    'the link to the day is shown',
  );
  await app.click({ handle: link.handle });
  await seesDayPage(app, day);
  await app.idle();
  assert.deepEqual(await journalFiles(app), before);

  // The remote control's `open` leads to the day as well (a date, and a phrase for one).
  await showJournal(app);
  const opened = await app.control.call('open', { ref: day });
  assert.equal(opened.route.view, 'page', JSON.stringify(opened.route));
  await seesDayPage(app, day);
  assert.deepEqual(await journalFiles(app), before);
});

/** The Monday of the week `iso` is in (weeks start on Monday unless the notebook says otherwise). */
function mondayOf(iso) {
  const date = new Date(`${iso}T00:00:00Z`);
  date.setUTCDate(date.getUTCDate() - ((date.getUTCDay() + 6) % 7));
  return date.toISOString().slice(0, 10);
}

test('this week\'s note opens from the palette without being made, and starts from its template', async () => {
  const app = await session.app();
  const monday = mondayOf(await todayOf(app));
  await app.writeNote('templates/weekly.md', '- ## Tydzień od {{date}}\n  - \n');
  await showJournal(app);
  const before = await journalFiles(app);

  await app.key('Ctrl+K');
  await app.type('Ten tydzień');
  const [command] = await until(
    async () => {
      const found = await app.find({ text: 'Ten tydzień', type: 'option' });
      return found.length > 0 ? found : null;
    },
    'the palette offers this week\'s note',
  );
  await app.click({ handle: command.handle });

  // The week's page, shown as what the week starts with: its template, filled in for the week.
  const route = await until(async () => {
    const shown = (await app.state()).currentRoute;
    return shown.view === 'page' ? shown : null;
  }, 'the week\'s page is shown');
  const week = /^journals\/(\d{4}-W\d{2})\.md$/.exec(route.path)?.[1];
  assert.ok(week, JSON.stringify(route));
  await app.waitFor({ text: `Tydzień od ${monday}` });
  await app.idle();
  assert.deepEqual(await journalFiles(app), before);

  // Written in, it is a file: the template and what was typed.
  const [empty] = await app.find({ text: 'Pisz lub wpisz' });
  assert.ok(empty, 'the template\'s empty block is there to type into');
  await app.click({ handle: empty.handle });
  await app.type('Przegląd: żółw');
  await app.key('Escape');
  await app.idle();
  const file = path.join(await app.vault(), 'journals', `${week}.md`);
  await until(() => fs.existsSync(file) && fs.readFileSync(file, 'utf8').includes('żółw'), 'the week\'s file holds the block');
  assert.equal(fs.readFileSync(file, 'utf8'), `- ## Tydzień od ${monday}\n  - Przegląd: żółw\n`);
});
