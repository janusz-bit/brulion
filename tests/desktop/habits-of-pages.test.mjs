// A page with `habit:` in its frontmatter is a habit of the Habits view: it is ticked as a link,
// and deleted and added again it has only that value changed. A habit given another schedule in the
// form and then its note's own again follows later edits of the note (docs/SYNTAX.md "Habits").
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const read = (file) => fs.readFileSync(file, 'utf8');

/** Saves the habit form. It closes after its answer: until then a click behind it would meet it. */
async function save(app) {
  await app.click({ objectName: 'habit-form-save' });
  await app.waitFor({ objectName: 'habit-form-modal', gone: true }, 20_000);
}

test('a habit of a page is shown, ticked, added again and followed', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const page = path.join(vault, 'Bieg żółwia.md');
  const frontmatter = (value) => `---\ntags: [zdrowie]\nhabit: ${value}\n---\nZażółć gęślą jaźń\n`;
  await app.writeNote('Bieg żółwia.md', frontmatter('codziennie'));

  await app.control.call('navigate', { route: 'habits' });
  await app.waitFor({ text: 'Bieg żółwia', exact: true }, 20_000);
  await app.waitFor({ text: 'Codziennie', exact: true }, 20_000);

  const today = await app.today();
  await app.click({ text: `Bieg żółwia — ${today}: nieukończono`, exact: true });
  await app.waitFor({ text: `Bieg żółwia — ${today}: ukończono`, exact: true }, 20_000);
  const journal = path.join(vault, await app.journalFile());
  await until(
    () => read(journal).includes(`- [x] [[Bieg żółwia]] #nawyk ✅ ${today}`),
    'the tick is a link to the page in the note of the day',
  );
  assert.equal(read(page), frontmatter('codziennie'));

  await app.click({ text: 'Edytuj: Bieg żółwia', exact: true });
  await app.click({ objectName: 'habit-form-delete' });
  await app.click({ objectName: 'habit-form-delete-confirm' });
  await app.waitFor({ objectName: 'habits-empty-state' }, 20_000);

  // Added again on Monday, Wednesday and Friday: the value of the page changes, nothing else.
  await app.click({ objectName: 'habits-empty-add-btn' });
  await app.click({ objectName: 'habit-form-name' });
  await app.type('Bieg żółwia');
  await app.click({ objectName: 'habit-form-schedule-days' });
  await save(app);
  await app.waitFor({ text: 'Bieg żółwia', exact: true }, 20_000);
  await until(() => read(page) === frontmatter('pn, śr, pt'), 'the value alone changed');
  assert.ok(!fs.existsSync(path.join(vault, 'Nawyki.md')), 'no second definition');

  // (A write right after the app's own passes for that one.)
  await sleep(2_000);
  fs.writeFileSync(page, frontmatter('co 2 dni'));
  await app.waitFor({ text: 'co 2 dni', exact: true }, 20_000);
  await app.assertNoJsErrors();
});

test('the schedule of the note chosen again in the form leaves the note in charge', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const note = path.join(vault, 'Nawyki.md');
  const definition = (value) => `- Czytanie\n  habit:: ${value}\n`;
  await app.writeNote('Nawyki.md', definition('codziennie'));

  await app.control.call('navigate', { route: 'habits' });
  await app.waitFor({ text: 'Czytanie', exact: true }, 20_000);

  const choose = async (schedule) => {
    await app.click({ text: 'Edytuj: Czytanie', exact: true });
    await app.click({ objectName: `habit-form-schedule-${schedule}` });
    await save(app);
  };
  const inFile = () => {
    const kept = JSON.parse(read(path.join(vault, '.brulion/habits.json')));
    return kept.habits.find((habit) => habit.name === 'Czytanie')?.scheduleKind;
  };
  await choose('days');
  await until(() => inFile() === 'weekdays', 'the file of the habits has the weekdays');
  await choose('daily');
  await until(() => inFile() === 'daily', 'the file of the habits has every day again');

  await sleep(2_000);
  fs.writeFileSync(note, definition('co 3 dni'));
  await app.waitFor({ text: 'co 3 dni', exact: true }, 20_000);
  await app.assertNoJsErrors();
});

test('a tagged habit is added again under its shown name, and a second one brings the tags', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const note = path.join(vault, 'Nawyki.md');
  await app.writeNote('Nawyki.md', '- Medytacja #rano\n  habit:: codziennie\n');

  await app.control.call('navigate', { route: 'habits' });
  await app.waitFor({ text: 'Medytacja', exact: true }, 20_000);
  const today = await app.today();
  await app.click({ text: `Medytacja — ${today}: nieukończono`, exact: true });
  await app.waitFor({ text: `Medytacja — ${today}: ukończono`, exact: true }, 20_000);

  await app.click({ text: 'Edytuj: Medytacja', exact: true });
  await app.click({ objectName: 'habit-form-delete' });
  await app.click({ objectName: 'habit-form-delete-confirm' });
  // (The habits of the tests above are still there: the view is not empty.)
  await app.waitFor({ text: 'Edytuj: Medytacja', exact: true, gone: true }, 20_000);
  await app.click({ objectName: 'habits-add-btn' });
  await app.click({ objectName: 'habit-form-name' });
  await app.type('Medytacja');
  await save(app);
  await app.waitFor({ text: `Medytacja — ${today}: ukończono`, exact: true }, 20_000);
  assert.equal(read(note).match(/habit::/g).length, 1, read(note));

  await app.click({ objectName: 'habits-add-btn' });
  await app.click({ objectName: 'habit-form-name' });
  await app.type('Medytacja #wieczór');
  await save(app);
  await app.waitFor({ text: 'Medytacja #wieczór', exact: true }, 20_000);
  await app.waitFor({ text: 'Medytacja #rano', exact: true }, 20_000);
  await app.assertNoJsErrors();
});
