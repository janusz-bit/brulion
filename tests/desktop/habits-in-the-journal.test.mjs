// A habit ticked in the Habits view is a check in the day's note, and the view shows what the notes
// say: a check changed there by hand is changed in the view. A day ticked in an older version,
// which kept its ticks in `.brulion/habits.json` alone, stays done beside the open check a journal
// template puts into every day (docs/SYNTAX.md "Habits").
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

/** The day before `iso`, `days` times. */
function daysBefore(iso, days) {
  const date = new Date(`${iso}T12:00:00Z`);
  date.setUTCDate(date.getUTCDate() - days);
  return date.toISOString().slice(0, 10);
}

/** The dot of `day` in the last 14 days of the habit, which says its state to a screen reader. */
const dot = (day, state) => ({ text: `Ćwiczenia — ${day}: ${state}`, exact: true });

test('a tick is a check in the note of the day, and the view follows the note', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const journal = path.join(vault, await app.journalFile());
  const today = await app.today();
  const [yesterday, before] = [daysBefore(today, 1), daysBefore(today, 2)];
  const old = {
    id: 'hab-stary',
    name: 'Ćwiczenia',
    targetPerWeek: 7,
    scheduleKind: 'daily',
    weekdays: [],
    kind: 'boolean',
    completedDates: [before, yesterday],
    skippedDates: [],
    valuesByDate: {},
  };
  fs.writeFileSync(path.join(vault, '.brulion/habits.json'), JSON.stringify({ habits: [old] }));
  const open = '- dzień\n- [ ] Ćwiczenia #nawyk\n';
  const older = path.join(vault, 'journals', `${yesterday}.md`);
  fs.writeFileSync(older, open);
  fs.writeFileSync(journal, open);
  await app.writeNote('Nawyki.md', '- Ćwiczenia\n  habit:: codziennie\n');

  await app.control.call('navigate', { route: 'habits' });
  await app.waitFor(dot(yesterday, 'ukończono'), 20_000);
  await app.waitFor(dot(today, 'nieukończono'));

  // Today's line of the note is ticked; yesterday's note is not touched.
  await app.click(dot(today, 'nieukończono'));
  await app.waitFor(dot(today, 'ukończono'), 20_000);
  assert.equal(fs.readFileSync(journal, 'utf8'), `- dzień\n- [x] Ćwiczenia #nawyk ✅ ${today}\n`);
  assert.equal(fs.readFileSync(older, 'utf8'), open);
  await app.waitFor(dot(yesterday, 'ukończono'));

  // The check opened again by hand. (A write right after the app's own passes for that one.)
  await sleep(2_000);
  fs.writeFileSync(journal, open);
  await app.waitFor(dot(today, 'nieukończono'), 20_000);

  // It does not come back with the next tick; the day of the older version can be taken back.
  await app.click(dot(yesterday, 'ukończono'));
  await app.waitFor(dot(yesterday, 'nieukończono'), 20_000);
  await app.waitFor(dot(today, 'nieukończono'));
  await app.waitFor(dot(before, 'ukończono'));
  const kept = () => JSON.parse(fs.readFileSync(path.join(vault, '.brulion/habits.json'), 'utf8'));
  await until(
    () => JSON.stringify(kept().habits[0].completedDates) === JSON.stringify([before]),
    'the file of the habits has the one day left',
  );
  assert.equal(fs.readFileSync(journal, 'utf8'), open);
  assert.equal(fs.readFileSync(older, 'utf8'), open);
  await app.assertNoJsErrors();
});
