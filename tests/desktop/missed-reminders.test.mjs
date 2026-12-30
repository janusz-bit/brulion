// Missed reminders in the Journal banner:
// - Excludes completed parent tasks with bare child reminders and stale reminders older than 7 days
// - "Zrobione" marks the real task done on disk without error toasts and removes it from the banner
// - "Odłóż" updates the exact reminder line on disk (not line 0) and preserves ⏰! alarm flag
// - Non-task reminders omit "Zrobione" and can be dismissed persistently across navigation
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

function shiftIsoDate(iso, daysDelta) {
  const d = new Date(`${iso}T12:00:00Z`);
  d.setUTCDate(d.getUTCDate() + daysDelta);
  const y = d.getUTCFullYear();
  const m = String(d.getUTCMonth() + 1).padStart(2, '0');
  const day = String(d.getUTCDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

test('journal missed-reminders banner completes, snoozes, filters, and persistently dismisses', async () => {
  const app = await session.app();
  const today = await app.today();
  const yesterday = shiftIsoDate(today, -1);
  const staleDate = shiftIsoDate(today, -60);

  const noteContent = [
    `# ${today}`,
    '',
    `- [ ] Zadzwonić do przychodni ⏰ ${yesterday} 09:00`,
    `- [ ] Wyłączyć piekarnik ⏰! ${yesterday} 11:30`,
    `- Spotkanie bez zadania ⏰ ${yesterday} 14:00`,
    '- [x] Przygotować raport kwartalny',
    `  - ⏰ ${yesterday} 10:00`,
    `- [ ] Stare przypomnienie ⏰ ${staleDate} 09:00`,
    '',
  ].join('\n');

  const file = await app.writeNote(`journals/${today}.md`, noteContent);

  // Navigate to tasks and back so the journal reloads with the seeded file.
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ route: 'tasks' });
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });

  // Banner must show exactly 3 missed reminders (excluding completed parent child + 60-day-old stale).
  await app.waitFor({ objectName: 'journal-missed-banner' }, 20_000);
  const [banner] = await app.find({ objectName: 'journal-missed-banner' });
  assert.ok(
    banner.text.includes('3'),
    `expected 3 missed reminders in banner, got: ${banner.text}`,
  );

  // Expand the list.
  await app.click({ objectName: 'journal-missed-review' });
  await app.waitFor({ objectName: 'journal-missed-list' });

  const doneId = `missed:journals/${today}.md:L2:${yesterday}T09:00`;
  const snoozeId = `missed:journals/${today}.md:L3:${yesterday}T11:30`;
  const nonTaskId = `missed:journals/${today}.md:L4:${yesterday}T14:00`;

  // Non-task reminder must NOT render a Done button.
  assert.equal((await app.find({ objectName: `journal-missed-done-${nonTaskId}` })).length, 0);

  // 1. Click "Zrobione" on the task reminder -> writes [x] on disk, zero danger toasts.
  await app.click({ objectName: `journal-missed-done-${doneId}` });
  await until(
    () => fs.readFileSync(file, 'utf8').includes('- [x] Zadzwonić do przychodni'),
    'Done marks the task completed on disk',
  );
  const stateAfterDone = await app.state();
  assert.equal(
    (stateAfterDone.lastToasts ?? []).filter((toast) => toast.kind === 'danger').length,
    0,
    `expected no danger toasts after Done, got: ${JSON.stringify(stateAfterDone.lastToasts)}`,
  );

  // 2. Click "Odłóż" on the alarm reminder -> rewrites exact line into today/future keeping ⏰!.
  await app.click({ objectName: `journal-missed-snooze-${snoozeId}` });
  await until(() => {
    const content = fs.readFileSync(file, 'utf8');
    return content.includes('- [ ] Wyłączyć piekarnik ⏰!') && !content.includes(`${yesterday} 11:30`);
  }, 'Snooze rewrites the exact alarm line and preserves ⏰!');

  // 3. Dismiss the remaining non-task reminder and verify it stays dismissed across navigation.
  await app.click({ objectName: `journal-missed-dismiss-${nonTaskId}` });
  await app.waitFor({ objectName: 'journal-missed-banner', gone: true });

  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ route: 'tasks' });
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
  await app.waitFor({ idle: true });
  assert.equal(
    (await app.find({ objectName: 'journal-missed-banner' })).length,
    0,
    'dismissed missed reminders must remain hidden after navigating away and back',
  );
});
