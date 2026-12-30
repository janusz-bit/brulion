// A week and a month whose periodic notes are encrypted (`journals/<YYYY>-W<ww>.mdenc` and
// `journals/<YYYY>-<MM>.mdenc`), opened from the Calendar view in the real desktop app.
// Asserts the app routes to the `.mdenc` page, displays its lock card when locked, and creates
// zero plain `.md` sibling files in `journals/`.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const PASSWORD = 'Źdźbło trawy';
const WEEK_TEXT = 'Plan tygodnia: zażółć gęślą jaźń';
const MONTH_TEXT = 'Plan miesiąca: ąćęłńóśźż';

const journals = () => path.join(session.profile().vault, 'journals');

function isoWeekOf(isoDate) {
  const [y, m, d] = isoDate.split('-').map(Number);
  const dt = new Date(Date.UTC(y, m - 1, d));
  const day = dt.getUTCDay() || 7;
  dt.setUTCDate(dt.getUTCDate() + 4 - day);
  const yearStart = new Date(Date.UTC(dt.getUTCFullYear(), 0, 1));
  const week = Math.ceil(((dt - yearStart) / 86_400_000 + 1) / 7);
  return {
    year: dt.getUTCFullYear(),
    week,
    stem: `${dt.getUTCFullYear()}-W${String(week).padStart(2, '0')}`,
  };
}

function listJournals() {
  return fs.existsSync(journals()) ? fs.readdirSync(journals()).sort() : [];
}

async function fill(app, objectName, text) {
  await app.click({ objectName });
  await app.key('Ctrl+A');
  await app.key('Backspace');
  await app.type(text);
}

async function openCalendar(app, today) {
  await app.control.call('navigate', { route: { view: 'calendar', date: today } });
  await app.waitFor({ objectName: 'calendar-grid' });
}

async function seedAndEncryptViaCalendar(app, today, buttonName, plain, encrypted, text) {
  const plainAbs = path.join(session.profile().vault, ...plain.split('/'));
  fs.mkdirSync(path.dirname(plainAbs), { recursive: true });
  fs.writeFileSync(plainAbs, `- ${text}\n`);

  await openCalendar(app, today);
  await app.click({ objectName: buttonName });
  await app.waitFor({ route: { view: 'page', path: plain } });
  await app.waitFor({ text });

  await app.click({ objectName: 'page-desktop-more-btn' });
  await app.click({ objectName: 'page-encrypt-btn' });
  await app.waitFor({ objectName: 'note-encryption-modal' });
  await fill(app, 'enc-modal-password-input', PASSWORD);
  await fill(app, 'enc-modal-confirm-input', PASSWORD);
  await app.click({ objectName: 'enc-modal-submit-btn' });
  await app.waitFor({ objectName: 'note-encryption-modal', gone: true });
  await app.waitFor({ route: { view: 'page', path: encrypted } });
  await app.waitFor({ objectName: 'encrypted-note-unlocked-banner' });
  assert.equal(fs.existsSync(plainAbs), false, `${plain} is gone after encrypting`);

  // Lock the note so reopening from Calendar exercises the locked path too.
  await app.click({ objectName: 'page-lock-note-btn' });
  await app.waitFor({ objectName: 'encrypted-note-lock-card' });
}

test('opening an encrypted week or month from the calendar opens its .mdenc page with no plain sibling', async () => {
  const app = await session.app();
  const today = await app.today();
  const initialJournals = listJournals();
  const { week, stem: weekStem } = isoWeekOf(today);
  const monthStem = today.slice(0, 7);

  const weekPlain = `journals/${weekStem}.md`;
  const weekEnc = `journals/${weekStem}.mdenc`;
  const monthPlain = `journals/${monthStem}.md`;
  const monthEnc = `journals/${monthStem}.mdenc`;

  await seedAndEncryptViaCalendar(
    app,
    today,
    `calendar-weeknum-${week}`,
    weekPlain,
    weekEnc,
    WEEK_TEXT,
  );
  await seedAndEncryptViaCalendar(
    app,
    today,
    'calendar-month-note-btn',
    monthPlain,
    monthEnc,
    MONTH_TEXT,
  );
  await app.idle();

  const expectedJournals = [...initialJournals, `${weekStem}.mdenc`, `${monthStem}.mdenc`].sort();
  assert.deepEqual(
    listJournals(),
    expectedJournals,
    'only the two encrypted periodic files were added to journals/',
  );

  // Open the encrypted weekly note from Calendar's week number button.
  await openCalendar(app, today);
  await app.click({ objectName: `calendar-weeknum-${week}` });
  await app.waitFor({ route: { view: 'page', path: weekEnc } });
  await app.waitFor({ objectName: 'encrypted-note-lock-card' });
  await app.idle();
  assert.equal(fs.existsSync(path.join(session.profile().vault, ...weekPlain.split('/'))), false);
  assert.deepEqual(listJournals(), expectedJournals);

  // Unlocking and reopening the encrypted weekly note still routes to .mdenc with no plain sibling.
  await fill(app, 'encrypted-note-unlock-input', PASSWORD);
  await app.click({ objectName: 'encrypted-note-unlock-btn' });
  await app.waitFor({ objectName: 'encrypted-note-unlocked-banner' });
  await app.waitFor({ text: WEEK_TEXT });
  await openCalendar(app, today);
  await app.click({ objectName: `calendar-weeknum-${week}` });
  await app.waitFor({ route: { view: 'page', path: weekEnc } });
  await app.waitFor({ objectName: 'encrypted-note-unlocked-banner' });
  await app.idle();
  assert.equal(fs.existsSync(path.join(session.profile().vault, ...weekPlain.split('/'))), false);
  assert.deepEqual(listJournals(), expectedJournals);

  // Open the encrypted monthly note from Calendar's month heading button.
  await openCalendar(app, today);
  await app.click({ objectName: 'calendar-month-note-btn' });
  await app.waitFor({ route: { view: 'page', path: monthEnc } });
  await app.waitFor({ objectName: 'encrypted-note-lock-card' });
  await app.idle();
  assert.equal(fs.existsSync(path.join(session.profile().vault, ...monthPlain.split('/'))), false);
  assert.deepEqual(listJournals(), expectedJournals);
});
