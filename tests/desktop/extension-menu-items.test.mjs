// The menu items of the built-in extensions in the real desktop app (docs/EXTENSIONS.md "Items of
// the UI"): "Odznacz nawyk" in a page's menu asks about the notebook's own habits, runs the Habits
// plugin's command in the app's VM and ticks the one chosen in today's journal; "Zapisz serię" in the
// sidebar asks which of the notebook's exercises and the set, and writes it into today's workout.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const HABITS = '- Żółw i jaźń\n  habit:: codziennie\n- Picie wody\n  habit:: codziennie\n';

test('the built-in extensions have the items that do something, and no other', async () => {
  const app = await session.app();
  const { items } = await app.control.call('contributions');
  assert.deepEqual(
    items.map((item) => [item.extension, item.id, item.actionKind, item.target]),
    [
      ['silownia', 'quick-log-set', 'app', 'quick-log-set'],
      ['nawyki', 'quick-checkin', 'command', 'tick'],
    ],
  );
});

test('a habit ticked from the page menu stands in the journal', async () => {
  const app = await session.app();
  await app.writeNote('Zdrowie.md', HABITS);
  await app.control.call('open', { ref: 'Zdrowie' });
  await app.waitFor({ route: 'page' }, 15_000);
  const journal = await app.journalFile();
  const before = await app.read(journal);

  await app.click({ objectName: 'page-desktop-more-btn' });
  await app.waitFor({ objectName: 'ext-contrib-pageMenu-quick-checkin' });
  await app.click({ objectName: 'ext-contrib-pageMenu-quick-checkin' });
  await app.waitFor({ objectName: 'ext-question' }, 20_000);
  const question = await app.handleOf('ext-question');
  const options = (await app.find({ type: 'option', within: question })).map((item) => item.text);
  assert.equal(options.length, 2, JSON.stringify(options));
  assert.ok(options[0].includes('Żółw i jaźń'), JSON.stringify(options));
  assert.ok(options[1].includes('Picie wody'), JSON.stringify(options));
  assert.equal(await app.read(journal), before, 'nothing before the answer');

  await app.click({ objectName: 'ext-question-option-0' });
  await app.waitFor({ objectName: 'ext-question', gone: true }, 20_000);
  const today = await app.today();
  const line = `- [x] Żółw i jaźń #nawyk ✅ ${today}\n`;
  const ticked = await until(
    async () => {
      const text = await app.read(journal);
      return text.includes('Żółw i jaźń') ? text : null;
    },
    'the habit is ticked in the journal',
    20_000,
  );
  assert.ok(ticked.startsWith(before), JSON.stringify([before, ticked]));
  assert.equal(ticked.slice(before.length).trimStart(), line);
  assert.equal(await app.read('Zdrowie.md'), HABITS, 'the note that defines it stays as it was');
  await app.assertNoJsErrors();
});

test('a set logged from the sidebar stands in the journal as it was typed', async () => {
  const app = await session.app();
  await app.writeNote(
    'Trening A.md',
    '---\ntags: [plan-treningowy]\n---\n- [[Wyciskanie żołnierskie]] 3x8 42,5kg\n',
  );
  // The sidebar has the item while it does not show the Gym itself.
  await app.control.call('navigate', { route: 'settings' });
  await app.click({ objectName: 'settings-nav-layout' });
  await app.waitFor({ objectName: 'settings-layout-rail-item-gym-toggle' });
  assert.equal(await app.exists({ objectName: 'ext-contrib-sidebar-quick-log-set' }), false);
  await app.click({ objectName: 'settings-layout-rail-item-gym-toggle' });
  await app.waitFor({ objectName: 'ext-contrib-sidebar-quick-log-set' });
  const journal = await app.journalFile();
  const before = await app.read(journal);

  await app.click({ objectName: 'ext-contrib-sidebar-quick-log-set' });
  await app.waitFor({ text: 'Wyciskanie żołnierskie' }, 20_000);
  await app.click({ objectName: 'ext-question-option-0' });
  await app.waitFor({ objectName: 'ext-question-field-weight' }, 20_000);
  await until(
    async () => (await app.state()).focusedItem?.objectName === 'ext-question-field-weight',
    'the first field gets focus after choosing an exercise',
    10_000,
  );
  const retype = async (field, text) => {
    await app.click({ objectName: `ext-question-field-${field}` });
    await app.key('Ctrl+A');
    await app.type(text);
  };
  // The number offered is selected: what is typed takes its place.
  await app.type('51,25');
  await retype('reps', '5,5');
  await app.click({ objectName: 'ext-question-ok' });
  await app.waitFor({ objectName: 'ext-question-problem-reps' });
  assert.equal(await app.read(journal), before, 'nothing while reps is fractional');
  await retype('reps', '0');
  await app.click({ objectName: 'ext-question-ok' });
  await app.waitFor({ objectName: 'ext-question-problem-reps' });
  assert.equal(await app.read(journal), before, 'nothing while a number cannot be sent');
  await retype('reps', '6');
  await app.click({ objectName: 'ext-question-ok' });
  await app.waitFor({ objectName: 'ext-question', gone: true }, 20_000);
  const added = (await app.read(journal)).slice(before.length).trimStart();
  assert.equal(added, '- Trening #trening\n  - [x] [[Wyciskanie żołnierskie]] 51,25 kg × 6\n');
  await app.assertNoJsErrors();
});

test('a planned plank is offered with time and logged apart from a single-line run', async () => {
  const app = await session.app();
  // The page tree, where a new note shows up, is not there in the settings, and the test before
  // ends in them.
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
  await app.writeNote('Plan deska.md', '---\ntags: [plan-treningowy]\n---\n- [[Deska]] 3×60 s\n');
  const journal = await app.journalFile();
  const run = '- [[Bieg]] 5 km 27:30 #trening\n';
  await app.writeNote(journal, run);
  await app.control.call('navigate', { route: 'settings' });
  await app.click({ objectName: 'settings-nav-layout' });
  await app.waitFor({ objectName: 'settings-layout-rail-item-gym-toggle' });
  if (!(await app.exists({ objectName: 'ext-contrib-sidebar-quick-log-set' }))) {
    await app.click({ objectName: 'settings-layout-rail-item-gym-toggle' });
    await app.waitFor({ objectName: 'ext-contrib-sidebar-quick-log-set' });
  }

  await app.click({ objectName: 'ext-contrib-sidebar-quick-log-set' });
  await app.waitFor({ text: 'Deska' }, 20_000);
  const question = await app.handleOf('ext-question');
  const options = await app.find({ type: 'option', within: question });
  const plankIdx = options.findIndex((item) => item.text.includes('Deska'));
  assert.notEqual(plankIdx, -1, JSON.stringify(options));
  await app.click({ objectName: `ext-question-option-${plankIdx}` });
  await app.waitFor({ objectName: 'ext-question-field-hold' }, 20_000);
  assert.equal(await app.exists({ objectName: 'ext-question-field-reps' }), false);
  await until(
    async () => (await app.state()).focusedItem?.objectName === 'ext-question-field-hold',
    'the hold field gets focus',
    10_000,
  );
  await app.click({ objectName: 'ext-question-ok' });
  await app.waitFor({ objectName: 'ext-question', gone: true }, 20_000);
  assert.equal(
    await app.read(journal),
    '- [[Bieg]] 5 km 27:30 #trening\n- Trening #trening\n  - [x] [[Deska]] 60 s\n',
  );
  await app.assertNoJsErrors();
});
