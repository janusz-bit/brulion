// Deleting a habit and adding it again in the Habits view updates its single definition in the
// note (instead of leaving a tombstone that ignores later edits and appending a duplicate), so a
// later edit of `habit::` in the file is shown in the view (docs/SYNTAX.md "Habits").
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

test('a habit deleted and added again keeps one definition and follows edits of its note', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const habitsNote = path.join(vault, 'Nawyki.md');
  await app.writeNote(
    'Nawyki.md',
    '- Bieg żółwia\n  habit:: codziennie\n  start:: 2026-10-01\n',
  );

  await app.control.call('navigate', { route: 'habits' });
  await app.waitFor({ text: 'Bieg żółwia', exact: true }, 20_000);
  await app.waitFor({ text: 'Codziennie', exact: true }, 20_000);

  // Delete the habit in the Habits view.
  await app.click({ text: 'Edytuj: Bieg żółwia', exact: true });
  await app.click({ objectName: 'habit-form-delete' });
  await app.click({ objectName: 'habit-form-delete-confirm' });
  await app.waitFor({ objectName: 'habits-empty-state' }, 20_000);

  // Add the same habit again with chosen weekdays (default Mon/Wed/Fri).
  await app.click({ objectName: 'habits-empty-add-btn' });
  await app.click({ objectName: 'habit-form-name' });
  await app.type('Bieg żółwia');
  await app.click({ objectName: 'habit-form-schedule-days' });
  await app.click({ objectName: 'habit-form-save' });
  await app.waitFor({ text: 'Bieg żółwia', exact: true }, 20_000);

  // One definition remains in Nawyki.md with the chosen weekdays and no stale `start::`.
  await until(() => {
    const text = fs.readFileSync(habitsNote, 'utf8');
    return text.includes('habit:: pn, śr, pt');
  }, 'Nawyki.md updated with the chosen weekdays');
  const afterReadd = fs.readFileSync(habitsNote, 'utf8');
  assert.equal(
    (afterReadd.match(/habit::/g) ?? []).length,
    1,
    `expected one habit:: definition in Nawyki.md, got:\n${afterReadd}`,
  );
  assert.ok(
    !afterReadd.includes('start:: 2026-10-01'),
    `expected stale start:: to be removed from Nawyki.md, got:\n${afterReadd}`,
  );

  // Edit the habit's line in Nawyki.md on disk (wait past the app's own write window).
  await sleep(2_000);
  fs.writeFileSync(habitsNote, afterReadd.replace('habit:: pn, śr, pt', 'habit:: co 2 dni'));

  // The Habits view follows the edited `habit::` line in the note.
  await app.waitFor({ text: 'co 2 dni', exact: true }, 20_000);
  await app.assertNoJsErrors();
});
