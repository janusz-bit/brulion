// SPDX-License-Identifier: MIT
//
// DateChipMenu in the real desktop app (desktop 1200×800 and phone width 412×915):
// - Clicking a date chip opens `date-chip-menu`; pressing `Escape` immediately closes it and
//   restores focus to the opener chip (`layoutHealth` has 0 `focus-lost` and 0 `clippedPopups`).
// - At 412×915 with an editor block focused (`MobileKeyboardBar` visible), opening
//   `date-chip-menu` renders full width (`>= 400 px`) above `MobileKeyboardBar`
//   (`obscuredItems: []`, touch targets `>= 44 px`), and clicking `date-chip-done` commits drafts
//   and restores focus cleanly.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const NOTE_NAME = 'Terminy źdźbła';
const NOTE_FILE = `${NOTE_NAME}.md`;
const NOTE_BODY = [
  `# ${NOTE_NAME}`,
  '',
  '- Edytowany wiersz z gęślą jaźnią',
  '- [ ] Zapłacić za żłobek 📅 2026-12-28',
  '',
].join('\n');

async function openTestPage(app) {
  const file = path.join(await app.vault(), NOTE_FILE);
  fs.writeFileSync(file, NOTE_BODY);
  await until(async () => {
    try {
      await app.control.call('open', { ref: NOTE_NAME });
      return true;
    } catch {
      return false;
    }
  }, 'the watcher indexes and opens the test note');
  await app.waitFor({ text: 'Zapłacić za żłobek' }, 20_000);
  await app.idle();
}

async function findDueChip(app) {
  return until(async () => {
    const within = await app.handleOf('page-view');
    const buttons = await app.find({ type: 'button', within });
    return buttons.find((b) => b.objectName.startsWith('date-chip-due-')) ?? null;
  }, 'the due date chip button is rendered');
}

test('desktop 1200×800: Escape immediately closes DateChipMenu and restores focus without focus-lost', async () => {
  const app = await session.app();
  await openTestPage(app);
  await app.state(); // ensure focus tracker is running

  const chip = await findDueChip(app);
  const beforeFocusStats = (await app.state()).layoutHealth.checks.focusReturn;

  await app.click({ objectName: chip.objectName });
  await app.waitFor({ objectName: 'date-chip-menu' });

  const whileOpen = await app.state();
  assert.ok(
    whileOpen.openPopups.some((p) => p.objectName === 'date-chip-menu'),
    `expected date-chip-menu in openPopups: ${JSON.stringify(whileOpen.openPopups)}`,
  );
  assert.deepEqual(
    whileOpen.layoutHealth.clippedPopups,
    [],
    `unexpected clippedPopups on desktop: ${JSON.stringify(whileOpen.layoutHealth.clippedPopups)}`,
  );

  await app.key('Escape');
  await until(
    async () => !(await app.state()).openPopups.some((p) => p.objectName === 'date-chip-menu'),
    'Escape closes date-chip-menu immediately',
    4_000,
  );
  await sleep(600);

  const afterClose = await app.state();
  assert.equal(
    afterClose.focusedItem?.objectName,
    chip.objectName,
    `expected focus back on ${chip.objectName}, got ${JSON.stringify(afterClose.focusedItem)}`,
  );
  const focusLost = afterClose.layoutHealth.findings.filter((f) => f.kind === 'focus-lost');
  assert.deepEqual(
    focusLost,
    [],
    `focus-lost findings after Escape: ${JSON.stringify(focusLost)}`,
  );
  assert.ok(
    afterClose.layoutHealth.checks.focusReturn.closes > beforeFocusStats.closes,
    'focusReturn tracker observed date-chip-menu closing',
  );
});

test('phone width 412×915: DateChipMenu spans full width (>= 400 px) above MobileKeyboardBar and Done restores focus', async () => {
  let app = await session.app();
  app = await session.restart(['--size', '412x915']);
  const { window: win } = await app.state();
  assert.ok(Math.abs(win.width - 412) <= 2, `expected ~412 px width, got ${JSON.stringify(win)}`);
  assert.ok(win.height >= 480 && win.height <= 917, JSON.stringify(win));

  await openTestPage(app);

  // Focus the first block so the mobile editing toolbar (MobileKeyboardBar) is visible.
  await app.click({ text: 'Edytowany wiersz z gęślą jaźnią' });
  await app.waitFor({ objectName: 'mobile-keyboard-bar' });

  const chip = await findDueChip(app);
  const beforeFocusStats = (await app.state()).layoutHealth.checks.focusReturn;

  await app.click({ objectName: chip.objectName });
  await app.waitFor({ objectName: 'date-chip-menu' });
  await app.idle();

  const [menuItem] = await app.find({ objectName: 'date-chip-menu' });
  assert.ok(menuItem, 'date-chip-menu is found on phone width');
  assert.ok(
    menuItem.geometry.width >= 400,
    `expected full-width sheet (>= 400 px) on 412 px viewport, got ${menuItem.geometry.width} px`,
  );

  const [removeBtn] = await app.find({ objectName: 'date-chip-remove' });
  const [doneBtn] = await app.find({ objectName: 'date-chip-done' });
  assert.ok(removeBtn && !removeBtn.obscured, `date-chip-remove obscured: ${JSON.stringify(removeBtn)}`);
  assert.ok(doneBtn && !doneBtn.obscured, `date-chip-done obscured: ${JSON.stringify(doneBtn)}`);
  assert.ok(
    removeBtn.geometry.height >= 44 && removeBtn.geometry.width >= 44,
    `date-chip-remove touch target < 44 px: ${JSON.stringify(removeBtn.geometry)}`,
  );
  assert.ok(
    doneBtn.geometry.height >= 44 && doneBtn.geometry.width >= 44,
    `date-chip-done touch target < 44 px: ${JSON.stringify(doneBtn.geometry)}`,
  );

  const whileOpen = (await app.state()).layoutHealth;
  const popupHealth = whileOpen.popups.find((p) => p.objectName === 'date-chip-menu');
  assert.ok(popupHealth, `date-chip-menu present in layoutHealth.popups: ${JSON.stringify(whileOpen.popups)}`);
  assert.deepEqual(
    popupHealth.obscuredItems,
    [],
    `date-chip-menu has obscuredItems: ${JSON.stringify(popupHealth)}`,
  );
  assert.deepEqual(
    whileOpen.clippedPopups,
    [],
    `unexpected clippedPopups on phone width: ${JSON.stringify(whileOpen.clippedPopups)}`,
  );

  // Enter a Polish recurrence rule and close with Done: commits draft and restores focus cleanly.
  await app.click({ objectName: 'date-chip-recur-input' });
  await app.type('co 2 tygodnie w środę');
  await app.click({ objectName: 'date-chip-done' });
  await until(
    async () => !(await app.state()).openPopups.some((p) => p.objectName === 'date-chip-menu'),
    'Done closes date-chip-menu',
    4_000,
  );
  await sleep(600);

  const afterDone = await app.state();
  assert.equal(
    afterDone.focusedItem?.objectName,
    chip.objectName,
    `expected focus back on ${chip.objectName} after Done, got ${JSON.stringify(afterDone.focusedItem)}`,
  );
  const focusLost = afterDone.layoutHealth.findings.filter((f) => f.kind === 'focus-lost');
  assert.deepEqual(
    focusLost,
    [],
    `focus-lost findings after Done on phone width: ${JSON.stringify(focusLost)}`,
  );
  assert.ok(
    afterDone.layoutHealth.checks.focusReturn.closes > beforeFocusStats.closes,
    'focusReturn tracker observed date-chip-menu closing on phone width',
  );

  const saved = await until(async () => {
    const text = await app.read(NOTE_FILE);
    return text.includes('2026-12-28') && /🔁/.test(text) ? text : null;
  }, 'the recurrence rule is saved to the note on disk');
  assert.match(saved, /🔁/);
});
