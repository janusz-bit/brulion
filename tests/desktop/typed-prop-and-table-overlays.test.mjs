// SPDX-License-Identifier: MIT
//
// TypedPropertyRow type menu & InteractiveTableBlock column sort/filter popover and CSV toolbar
// in the real desktop app at 1200×800 (with PageTree + Inspector open) and 412×915 phone width:
// 1. Opening the bottom property row's `typed-prop-type-menu` at 1200×800 flips/clamps inside the
//    viewport (`clippedPopups: []`), supports Arrow key navigation, closes on `Escape`, and returns
//    focus to its trigger (`0` `focus-lost`).
// 2. At 1200×800 with PageTree + Inspector open, `InteractiveTableBlock`'s toolbar wraps cleanly so
//    `"Eksportuj CSV"` (`itable-export-csv`) is fully inside `itable-toolbar-0` without clipping or
//    horizontal overflow, and `itable-sort-filter-popover` has `clippedPopups: []` and returns
//    focus on `Escape` and sort actions (`0` `focus-lost`).
// 3. At 412×915 phone width, both `typed-prop-type-menu` and `itable-sort-filter-popover` render
//    as full-width bottom sheets (`width >= 400 px`) with scrim covering `mobile-pill`, meet 44 px
//    touch targets, and restore focus cleanly on `Escape` (`0` `focus-lost`).
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const NOTE_NAME = 'Raport właściwości i tabeli';
const NOTE_FILE = `${NOTE_NAME}.md`;
const NOTE_BODY = [
  '---',
  'autor: Jan Kowalski',
  'kategoria: Projekty źdźbła',
  'status: W trakcie',
  'priorytet: 1',
  'miasto: Łódź',
  'dział: Architektura',
  'zespół: Rdzeń Nocny 2',
  'termin: 2026-12-28',
  'budżet: 12500',
  'waluta: PLN',
  'odpowiedzialny: Żaneta Ćwikła',
  'etap: Weryfikacja',
  'środowisko: NixOS',
  'licencja: MIT',
  'recenzent: Łukasz Źródlany',
  'wersja: 0.53.0',
  'uwagi: Pełna weryfikacja układu',
  'zrodlo: Zażółć gęślą jaźń',
  '---',
  '',
  `# ${NOTE_NAME}`,
  '',
  '- | Pozycja | Koszt żółwia | Kwota brutto |',
  '  |---|---:|---:|',
  '  | Serwer Łódź | 100 | =B1*1.23 |',
  '  | Żółw błotny | 250 | =B2*1.23 |',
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
  await app.waitFor({ objectName: 'itable-cell-0-0' }, 20_000);
  await app.idle();
}

async function waitForOverlayClose(app, popupName, prevCloses, expectedFocusName) {
  let diag = null;
  try {
    return await until(
      async () => {
        const state = await app.state();
        diag = {
          openPopups: state.openPopups,
          focusedItem: state.focusedItem,
          focusReturn: state.layoutHealth.checks.focusReturn,
        };
        if (state.openPopups.some((p) => p.objectName === popupName)) return null;
        if (state.layoutHealth.checks.focusReturn.closes <= prevCloses) return null;
        if (expectedFocusName && state.focusedItem?.objectName !== expectedFocusName) return null;
        return state;
      },
      `focusReturn settles after closing ${popupName} onto ${expectedFocusName}`,
      6_000,
    );
  } catch (err) {
    throw new Error(`${err.message}; last=${JSON.stringify(diag)}`);
  }
}

test('desktop 1200×800 with Inspector open: bottom TypedPropertyRow menu flips inside viewport, CSV toolbar does not clip "Eksportuj CSV", and table column popover returns focus', async () => {
  const app = await session.app();
  await openTestPage(app);

  // Confirm 1200×800 desktop layout has both PageTree and Inspector open.
  const initState = await app.state();
  assert.ok(await app.exists({ objectName: 'page-tree' }), 'page-tree is visible on desktop');
  assert.ok(await app.exists({ objectName: 'inspector' }), 'inspector is visible on desktop');
  assert.equal(initState.layoutHealth.overflow, false, 'no horizontal overflow initially');

  // 1. Activate InteractiveTableBlock and verify "Eksportuj CSV" is completely unclipped inside toolbar.
  await app.click({ objectName: 'itable-cell-0-0' });
  await app.waitFor({ objectName: 'itable-export-csv' });
  await app.idle();

  const [toolbar] = await app.find({ objectName: 'itable-toolbar-0' });
  const [csvBtn] = await app.find({ objectName: 'itable-export-csv' });
  assert.ok(toolbar && csvBtn, 'table toolbar and CSV export button exist');
  assert.match(csvBtn.text, /Eksportuj CSV/);
  assert.ok(!csvBtn.obscured, `itable-export-csv must not be obscured: ${JSON.stringify(csvBtn)}`);
  assert.ok(
    csvBtn.geometry.x >= toolbar.geometry.x - 1 &&
      csvBtn.geometry.x + csvBtn.geometry.width <= toolbar.geometry.x + toolbar.geometry.width + 1,
    `expected "Eksportuj CSV" (${JSON.stringify(csvBtn.geometry)}) inside toolbar (${JSON.stringify(toolbar.geometry)}) without right-edge clipping`,
  );

  // 2. Open InteractiveTableBlock column popover, check clippedPopups: [], and verify focus return on Escape & sort click.
  const beforeColEscape = (await app.state()).layoutHealth.checks.focusReturn.closes;
  await app.click({ objectName: 'itable-col-menu-0' });
  await app.waitFor({ objectName: 'itable-sort-filter-popover' });

  const whileColOpen = await app.state();
  assert.deepEqual(
    whileColOpen.layoutHealth.clippedPopups,
    [],
    `unexpected clippedPopups for itable-sort-filter-popover: ${JSON.stringify(whileColOpen.layoutHealth.clippedPopups)}`,
  );

  await app.key('Escape');
  const afterColEscape = await waitForOverlayClose(
    app,
    'itable-sort-filter-popover',
    beforeColEscape,
    'itable-col-menu-0',
  );
  assert.deepEqual(
    afterColEscape.layoutHealth.findings.filter((f) => f.kind === 'focus-lost'),
    [],
    `focus-lost after Escape on itable-sort-filter-popover: ${JSON.stringify(afterColEscape.layoutHealth.findings)}`,
  );

  const beforeColSort = afterColEscape.layoutHealth.checks.focusReturn.closes;
  await app.click({ objectName: 'itable-col-menu-0' });
  await app.waitFor({ objectName: 'itable-sort-filter-popover' });
  await app.click({ objectName: 'itable-sort-asc' });
  const afterColSort = await waitForOverlayClose(
    app,
    'itable-sort-filter-popover',
    beforeColSort,
    'itable-col-menu-0',
  );
  assert.deepEqual(
    afterColSort.layoutHealth.findings.filter((f) => f.kind === 'focus-lost'),
    [],
    `focus-lost after sort action on itable-sort-filter-popover: ${JSON.stringify(afterColSort.layoutHealth.findings)}`,
  );

  // 3. Expand page properties so the 15th property (`zrodlo`) sits near the bottom of the 800 px viewport.
  if (!(await app.exists({ objectName: 'page-properties' }))) {
    await app.click({ objectName: 'page-properties-toggle' });
    await app.waitFor({ objectName: 'page-properties' });
  }
  await app.waitFor({ objectName: 'typed-prop-type-zrodlo' });
  await app.idle();

  const beforePropCloses = (await app.state()).layoutHealth.checks.focusReturn.closes;
  await app.click({ objectName: 'typed-prop-type-zrodlo' });
  await app.waitFor({ objectName: 'typed-prop-type-menu' });
  await app.idle();

  const whilePropOpen = await app.state();
  assert.deepEqual(
    whilePropOpen.layoutHealth.clippedPopups,
    [],
    `unexpected clippedPopups for bottom typed-prop-type-menu: ${JSON.stringify(whilePropOpen.layoutHealth.clippedPopups)}`,
  );
  assert.equal(
    whilePropOpen.focusedItem?.objectName,
    'typed-prop-type-option-text',
    `expected checked radio item focused initially, got ${JSON.stringify(whilePropOpen.focusedItem)}`,
  );

  await app.key('ArrowDown');
  await until(
    async () => (await app.state()).focusedItem?.objectName === 'typed-prop-type-option-number',
    'ArrowDown moves roving focus to typed-prop-type-option-number',
  );

  await app.key('Escape');
  const afterPropEscape = await waitForOverlayClose(
    app,
    'typed-prop-type-menu',
    beforePropCloses,
    'typed-prop-type-zrodlo',
  );
  assert.deepEqual(
    afterPropEscape.layoutHealth.findings.filter((f) => f.kind === 'focus-lost'),
    [],
    `focus-lost after Escape on typed-prop-type-menu: ${JSON.stringify(afterPropEscape.layoutHealth.findings)}`,
  );
  assert.equal(afterPropEscape.layoutHealth.overflow, false);
});

test('phone width 412×915: typed-prop-type-menu and itable-sort-filter-popover render as full-width sheets with scrim above mobile-pill and restore focus', async () => {
  let app = await session.app();
  app = await session.restart(['--size', '412x915']);
  const { window: win } = await app.state();
  assert.ok(Math.abs(win.width - 412) <= 2, `expected ~412 px width, got ${JSON.stringify(win)}`);

  await openTestPage(app);
  await app.waitFor({ objectName: 'mobile-pill' });

  // 1. Expand mobile properties and open `typed-prop-type-autor`.
  await app.click({ objectName: 'page-mobile-props-toggle' });
  await app.waitFor({ objectName: 'typed-prop-type-autor' });
  await app.idle();

  const beforePropCloses = (await app.state()).layoutHealth.checks.focusReturn.closes;
  await app.click({ objectName: 'typed-prop-type-autor' });
  await app.waitFor({ objectName: 'typed-prop-type-menu' });
  await app.idle();

  const [typeSheet] = await app.find({ objectName: 'typed-prop-type-menu' });
  assert.ok(typeSheet, 'typed-prop-type-menu found on phone width');
  assert.ok(
    typeSheet.geometry.width >= 400,
    `expected full-width sheet (>= 400 px) for typed-prop-type-menu, got ${typeSheet.geometry.width} px`,
  );

  const [textOpt] = await app.find({ objectName: 'typed-prop-type-option-text' });
  assert.ok(
    textOpt && !textOpt.obscured && textOpt.geometry.height >= 44,
    `expected >= 44 px unobstructed option in typed-prop-type-menu: ${JSON.stringify(textOpt)}`,
  );

  // Every mobile-pill button (including the rightmost 4th destination) must be covered by the sheet/scrim.
  const pillHandle = await app.handleOf('mobile-pill');
  const pillButtonsDuringProp = await app.find({ type: 'button', within: pillHandle });
  assert.ok(pillButtonsDuringProp.length >= 4, 'mobile-pill has destination buttons');
  for (const btn of pillButtonsDuringProp) {
    assert.equal(
      btn.obscured,
      true,
      `mobile-pill button exposed alongside typed-prop-type-menu sheet: ${JSON.stringify(btn)}`,
    );
  }

  assert.deepEqual((await app.state()).layoutHealth.clippedPopups, []);

  await app.key('Escape');
  const afterPropEscape = await waitForOverlayClose(
    app,
    'typed-prop-type-menu',
    beforePropCloses,
    'typed-prop-type-autor',
  );
  assert.deepEqual(
    afterPropEscape.layoutHealth.findings.filter((f) => f.kind === 'focus-lost'),
    [],
    `focus-lost on phone typed-prop-type-menu: ${JSON.stringify(afterPropEscape.layoutHealth.findings)}`,
  );

  // Fold properties so the table is at the top of the phone viewport.
  await app.click({ objectName: 'page-mobile-props-toggle' });
  await app.waitFor({ objectName: 'page-properties', gone: true });

  // 2. Open `itable-sort-filter-popover` on phone width.
  await app.click({ objectName: 'itable-cell-0-0' });
  await app.waitFor({ objectName: 'itable-col-menu-0' });
  const beforeColCloses = (await app.state()).layoutHealth.checks.focusReturn.closes;
  await app.click({ objectName: 'itable-col-menu-0' });
  await app.waitFor({ objectName: 'itable-sort-filter-popover' });
  await app.idle();

  const [colSheet] = await app.find({ objectName: 'itable-sort-filter-popover' });
  assert.ok(colSheet, 'itable-sort-filter-popover found on phone width');
  assert.ok(
    colSheet.geometry.width >= 400,
    `expected full-width sheet (>= 400 px) for itable-sort-filter-popover, got ${colSheet.geometry.width} px`,
  );

  for (const name of ['itable-sort-asc', 'itable-filter-input']) {
    const [ctrl] = await app.find({ objectName: name });
    assert.ok(
      ctrl && !ctrl.obscured && ctrl.geometry.height >= 44,
      `expected >= 44 px unobstructed control ${name}: ${JSON.stringify(ctrl)}`,
    );
  }

  const pillButtonsDuringCol = await app.find({ type: 'button', within: await app.handleOf('mobile-pill') });
  for (const btn of pillButtonsDuringCol) {
    assert.equal(
      btn.obscured,
      true,
      `mobile-pill button exposed alongside itable-sort-filter-popover sheet: ${JSON.stringify(btn)}`,
    );
  }

  const colHealth = (await app.state()).layoutHealth;
  assert.deepEqual(colHealth.clippedPopups, []);
  assert.equal(colHealth.overflow, false);

  // Filter table rows using Polish diacritics inside the mobile sheet before dismissing with Escape.
  await app.click({ objectName: 'itable-filter-input' });
  await app.type('Żółw');
  await until(
    async () =>
      !(await app.exists({ objectName: 'itable-cell-0-0' })) &&
      (await app.exists({ objectName: 'itable-cell-1-0' })),
    'Polish filter narrows rows inside mobile column sheet',
  );

  await app.key('Escape');
  const afterColEscape = await waitForOverlayClose(
    app,
    'itable-sort-filter-popover',
    beforeColCloses,
    'itable-col-menu-0',
  );
  assert.deepEqual(
    afterColEscape.layoutHealth.findings.filter((f) => f.kind === 'focus-lost'),
    [],
    `focus-lost on phone itable-sort-filter-popover: ${JSON.stringify(afterColEscape.layoutHealth.findings)}`,
  );
});
