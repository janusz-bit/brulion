// SPDX-License-Identifier: MIT
//
// DateChipMenu in the real desktop app (desktop 1200×800 and phone width 412×915):
// - Clicking a date chip opens `date-chip-menu`; pressing `Escape` immediately closes it and
//   restores focus to the opener chip (`layoutHealth` has 0 `focus-lost` and 0 `clippedPopups`).
// - Clicking `date-chip-remove` removes the date via RPC and moves focus onto a block control
//   without `focus-lost`.
// - At 412×915 with an editor block focused (`MobileKeyboardBar` visible), opening
//   `date-chip-menu` renders full width (`>= 400 px`) above `MobileKeyboardBar`
//   (`obscuredItems: []`, touch targets `>= 44 px` incl. recurrence chips), and clicking
//   `date-chip-done` commits Polish recurrence text (`co 2 tygodnie w środę`) and restores focus.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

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

async function waitForFocusReturnSettle(app, prevCloses, expectedObjectName) {
  return until(
    async () => {
      const state = await app.state();
      if (state.openPopups.some((p) => p.objectName === 'date-chip-menu')) return null;
      if (state.layoutHealth.checks.focusReturn.closes <= prevCloses) return null;
      if (expectedObjectName && state.focusedItem?.objectName !== expectedObjectName) return null;
      return state;
    },
    `focusReturn settles after closing date-chip-menu${expectedObjectName ? ` onto ${expectedObjectName}` : ''}`,
    6_000,
  );
}

test('desktop 1200×800: Escape restores focus to opener chip and Remove restores focus into block row without focus-lost', async () => {
  const app = await session.app();
  await openTestPage(app);
  await app.state(); // ensure focus tracker is running

  const chip = await findDueChip(app);
  const beforeEscapeCloses = (await app.state()).layoutHealth.checks.focusReturn.closes;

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
  const afterEscape = await waitForFocusReturnSettle(app, beforeEscapeCloses, chip.objectName);
  assert.equal(
    afterEscape.focusedItem?.objectName,
    chip.objectName,
    `expected focus back on ${chip.objectName}, got ${JSON.stringify(afterEscape.focusedItem)}`,
  );
  assert.deepEqual(
    afterEscape.layoutHealth.findings.filter((f) => f.kind === 'focus-lost'),
    [],
    `focus-lost findings after Escape: ${JSON.stringify(afterEscape.layoutHealth.findings)}`,
  );

  // Reopen and remove the date chip via real RPC: async chip unmount must move focus to a block control.
  const beforeRemoveCloses = afterEscape.layoutHealth.checks.focusReturn.closes;
  await app.click({ objectName: chip.objectName });
  await app.waitFor({ objectName: 'date-chip-menu' });
  await app.click({ objectName: 'date-chip-remove' });

  await until(async () => {
    const text = await app.read(NOTE_FILE);
    return !text.includes('2026-12-28') ? text : null;
  }, 'Remove persists removal of the due date to disk');

  const afterRemove = await until(async () => {
    const state = await app.state();
    if (state.openPopups.some((p) => p.objectName === 'date-chip-menu')) return null;
    if (state.layoutHealth.checks.focusReturn.closes <= beforeRemoveCloses) return null;
    if (await app.exists({ objectName: chip.objectName })) return null;
    if (!state.focusedItem) return null;
    return state;
  }, 'Remove unmounts the chip and focuses a block fallback control', 8_000);

  assert.ok(
    afterRemove.focusedItem && afterRemove.focusedItem.objectName !== chip.objectName,
    `expected fallback focus after Remove, got ${JSON.stringify(afterRemove.focusedItem)}`,
  );
  assert.deepEqual(
    afterRemove.layoutHealth.findings.filter((f) => f.kind === 'focus-lost'),
    [],
    `focus-lost findings after Remove: ${JSON.stringify(afterRemove.layoutHealth.findings)}`,
  );
});

test('phone width 412×915: DateChipMenu spans full width (>= 400 px), meets 44 px targets, commits Polish recurrence on Done, and restores focus', async () => {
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
  const beforeDoneCloses = (await app.state()).layoutHealth.checks.focusReturn.closes;

  await app.click({ objectName: chip.objectName });
  await app.waitFor({ objectName: 'date-chip-menu' });
  await app.idle();

  const [menuItem] = await app.find({ objectName: 'date-chip-menu' });
  assert.ok(menuItem, 'date-chip-menu is found on phone width');
  assert.ok(
    menuItem.geometry.width >= 400,
    `expected full-width sheet (>= 400 px) on 412 px viewport, got ${menuItem.geometry.width} px`,
  );

  for (const name of ['date-chip-remove', 'date-chip-done', 'date-chip-recur-daily']) {
    const [control] = await app.find({ objectName: name });
    assert.ok(control && !control.obscured, `${name} obscured: ${JSON.stringify(control)}`);
    assert.ok(
      control.geometry.height >= 44 && control.geometry.width >= 44,
      `${name} touch target < 44 px: ${JSON.stringify(control.geometry)}`,
    );
  }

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

  // Enter a Polish recurrence rule and close with Done: commits draft (incl. diacritics) and restores focus.
  await app.click({ objectName: 'date-chip-recur-input' });
  await app.type('co 2 tygodnie w środę');
  await app.click({ objectName: 'date-chip-done' });

  const afterDone = await waitForFocusReturnSettle(app, beforeDoneCloses, chip.objectName);
  assert.equal(
    afterDone.focusedItem?.objectName,
    chip.objectName,
    `expected focus back on ${chip.objectName} after Done, got ${JSON.stringify(afterDone.focusedItem)}`,
  );
  assert.deepEqual(
    afterDone.layoutHealth.findings.filter((f) => f.kind === 'focus-lost'),
    [],
    `focus-lost findings after Done on phone width: ${JSON.stringify(afterDone.layoutHealth.findings)}`,
  );

  // Core canonicalizes Polish recurrence input ("co 2 tygodnie w środę") to Obsidian-Tasks English
  // on disk (`written_rule` in brulion-markdown/src/tokenedit.rs) and displays it localized in UI.
  await app.waitFor({ text: 'co 2 tygodnie w środę' }, 10_000);
  const saved = await until(async () => {
    const text = await app.read(NOTE_FILE);
    return text.includes('2026-12-28') && text.includes('every 2 weeks on Wednesday') ? text : null;
  }, 'the canonical recurrence rule for "co 2 tygodnie w środę" is saved to the note on disk');
  assert.match(saved, /🔁\s*every 2 weeks on Wednesday/);
});
