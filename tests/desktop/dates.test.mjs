// Dates and reminders as a user reads them: a block with a reminder (docs/SYNTAX.md §6,
// `⏰ YYYY-MM-DD HH:mm`) is on that day of the calendar and is the side panel's next alarm, at the
// local wall-clock time written — never moved through UTC. The app runs in a time zone 14 hours
// from UTC where the machine lets the environment choose it, so a conversion would show; the day
// is a few days after the app's own today, so neither the machine's zone nor today's date matter.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

// Windows takes its time zone from the system, not from TZ.
const env = process.platform === 'win32' ? {} : { TZ: 'Pacific/Kiritimati' };
const session = useApp({ after, afterEach }, { setup: true, env });

/** `iso` moved by `days` (calendar dates, no clock involved). */
function shift(iso, days) {
  const date = new Date(`${iso}T00:00:00Z`);
  date.setUTCDate(date.getUTCDate() + days);
  return date.toISOString().slice(0, 10);
}

/** The texts the calendar's day panel lists for `date`. */
async function dayPanel(app, date) {
  await app.control.call('navigate', { route: { view: 'calendar', date } });
  await app.waitFor({ route: 'calendar' });
  await app.waitFor({ text: date, exact: true });
  await app.idle();
  const panel = await app.handleOf('calendar-day-panel');
  return (await app.find({ type: 'button', within: panel })).map((item) => item.text);
}

test('a reminder is on its day of the calendar at the time written', async () => {
  const app = await session.app();
  const day = shift(await app.today(), 3);
  await app.writeNote(
    'Terminy.md',
    `- [ ] Wizyta u dentysty ⏰ ${day} 23:45\n- Odbiór paczki ⏰ ${day} 00:15\n`,
  );

  const listed = await until(async () => {
    const texts = await dayPanel(app, day);
    return texts.some((t) => t.includes('Odbiór paczki')) ? texts : null;
  }, 'the day lists its reminders');
  assert.ok(listed.some((t) => /^Wizyta u dentysty\b.*23:45/.test(t)), JSON.stringify(listed));
  assert.ok(listed.some((t) => /^Odbiór paczki\b.*00:15/.test(t)), JSON.stringify(listed));

  // Not a day before or after, as a shift by the zone's 14 hours would put them.
  for (const other of [shift(day, -1), shift(day, 1)]) {
    const texts = await dayPanel(app, other);
    assert.ok(!texts.some((t) => /dentysty|paczki/.test(t)), `${other}: ${JSON.stringify(texts)}`);
  }
});

test('the side panel\'s day tab names that reminder as the next alarm, at its time', async () => {
  const app = await session.app();
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
  const inspector = await app.handleOf('inspector');
  const [tab] = await app.find({ text: 'Dzień', exact: true, type: 'tab', within: inspector });
  await app.click({ handle: tab.handle });
  const alarm = await until(
    async () => (await app.find({ text: 'Następny alarm', within: await app.handleOf('inspector') }))[0],
    'the next alarm is shown',
  );
  // The earlier of the two, 00:15 of that day: not 10:15 (UTC) nor the evening one.
  assert.match(alarm.text, /^Następny alarm · 00:15 \(/);
  assert.ok(
    await app.exists({ text: 'Odbiór paczki', exact: true, within: await app.handleOf('inspector') }),
    'the alarm\'s block is named',
  );
});
