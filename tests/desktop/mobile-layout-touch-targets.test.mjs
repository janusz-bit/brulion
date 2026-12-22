// SPDX-License-Identifier: MIT
//
// Phone-width geometry & touch-target regression suite in the real desktop app at 360×800 and
// 412×915 (Polish texts with diacritics, plus dark/light & language checks):
//   1. Calendar Month shows all 7 days inside the grid (`scrollWidth <= clientWidth`), and Week/Day
//      views render strip-days and entries with 0 `target-size` findings.
//   2. `allpages-bulk-bar` wraps with zero overlapping buttons, keeps `×` inside the bar, and sits
//      above `mobile-pill`.
//   3. `DrawingBoardModal` footer shows full format labels (`"Notatka Excalidraw"`, `"SVG…"`)
//      without clipping, and `drawing-zoom-value`, `drawing-load-svg-0`, `drawing-insert-checkbox`
//      pass `layoutProbe` (`>= 44 px`).
//   4. All remaining mobile subview/modal targets (`TaskStatusMenu` priority buttons, `BasesMapView`
//      SVG pins & chips, `PageView` expanded properties & `page-arrived-from-chip`,
//      `itable-formula-input`, `outliner-append-input`, `search-more-toggle-*`,
//      `web-viewer-bar__input`, `QuickCapture` hint chips, `applock-bg-toggle`, and
//      `TrayCalendarPopup` checkboxes/rows) report 0 `target-size` findings in `layoutHealth`.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

function boxesOverlap(a, b, tol = 1) {
  return (
    a.x < b.x + b.width - tol &&
    a.x + a.width > b.x + tol &&
    a.y < b.y + b.height - tol &&
    a.y + a.height > b.y + tol
  );
}

function boxInside(inner, outer, tol = 1.5) {
  return (
    inner.x >= outer.x - tol &&
    inner.y >= outer.y - tol &&
    inner.x + inner.width <= outer.x + outer.width + tol &&
    inner.y + inner.height <= outer.y + outer.height + tol
  );
}

async function closeAllPopups(app) {
  for (let i = 0; i < 4; i += 1) {
    const st = await app.state();
    if (!Array.isArray(st.openPopups) || st.openPopups.length === 0) return;
    await app.key('Escape');
    await sleep(120);
  }
}

async function assertZeroTargetFindings(app, contextLabel) {
  await app.idle();
  const st = await app.state();
  const lh = st.layoutHealth;
  assert.equal(
    lh.overflow,
    false,
    `${contextLabel}: horizontal overflow (${lh.scrollWidth} > ${lh.clientWidth}): ${JSON.stringify(lh.overflowing)}`,
  );
  const badTargets = lh.findings.filter((f) => f.kind === 'target-size');
  assert.deepEqual(
    badTargets,
    [],
    `${contextLabel}: unexpected < 44 px target-size findings: ${JSON.stringify(badTargets)}`,
  );
  return st;
}

async function seedMobileQaFixture(app) {
  const vault = await app.vault();
  const today = await app.today();

  const write = (rel, content) => {
    const full = path.join(vault, ...rel.split('/'));
    fs.mkdirSync(path.dirname(full), { recursive: true });
    fs.writeFileSync(full, content, 'utf8');
  };

  write(
    `journals/${today}.md`,
    [
      `- [ ] Kupić żółty ser i źdźbło trawy 📅 ${today} ⏰ ${today} 09:00`,
      `- [ ] Przegląd łódzkiego modułu ćmy 📅 ${today}`,
      `- Telefon do Łucji ⏰ ${today} 09:00`,
      `- Odebrać paczkę z Łodzi ⏰ ${today} 09:00`,
      `- Spotkanie zespołu o 11:00 ⏰ ${today} 11:00`,
      `- Podlać źdźbła ⏰ ${today} 14:00`,
      `- Zadzwonić do Żanety ⏰ ${today} 14:30`,
      '',
    ].join('\n'),
  );

  write(
    'Notatka docelowa.md',
    [
      '# Notatka docelowa',
      '',
      '- Żółw błotny wraca do źródła.',
      '- Drugi wiersz o żółwiu i gęślach.',
      '- Trzeci wiersz: żółw nad Wisłą.',
      '- Czwarty wiersz: żółw w Łodzi.',
      '- Piąty wiersz: żółw w Gdańsku.',
      '',
    ].join('\n'),
  );

  write(
    'Projekty/Zażółć gęślą jaźń.md',
    [
      '---',
      'autor: Żaneta Ćwikła',
      'tagi: [nocny2, żółw, źdźbło]',
      'aktywny: true',
      '---',
      '',
      '# Zażółć gęślą jaźń',
      '',
      '- Przejdź do [[Notatka docelowa]] po szczegóły żółwia.',
      '- | Pozycja | Koszt żółwia | Brutto |',
      '  |---|---:|---:|',
      '  | Serwer Łódź | 100 | =B1*1.23 |',
      '  | Żółw błotny | 250 | =B2*1.23 |',
      '',
    ].join('\n'),
  );

  write(
    'assets/szkic-żółwia.svg',
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 120"><rect x="10" y="10" width="80" height="50" stroke="#ff7a66" fill="none"/></svg>\n',
  );
  write(
    'drawings/schemat.excalidraw.md',
    '# Excalidraw\n```json\n{"type":"excalidraw","version":2,"elements":[]}\n```\n',
  );

  write(
    'Miejsca/Warszawa.md',
    '---\ntags: [podróż]\ncoordinates: [52.2297, 21.0122]\nkraj: Polska\n---\n# Warszawa\n\nStolica nad Wisłą.\n',
  );
  write(
    'Miejsca/Łódź.md',
    '---\ntags: [podróż]\ncoordinates: [51.7592, 19.4560]\nkraj: Polska\n---\n# Łódź\n\nPiotrkowska i żółw.\n',
  );
  write(
    'Miejsca/Gdańsk.md',
    '---\ntags: [podróż]\ncoordinates: [54.3520, 18.6466]\nkraj: Polska\n---\n# Gdańsk\n\nŻuraw nad Motławą.\n',
  );
  write(
    'Miejsca/Mapa podróży.base',
    [
      'filters:',
      '  and:',
      '    - file.hasTag("podróż")',
      'views:',
      '  - type: map',
      '    name: Mapa Polski',
      '    coordinates: note.coordinates',
      '',
    ].join('\n'),
  );

  await until(async () => {
    try {
      await app.control.call('open', { ref: 'Projekty/Zażółć gęślą jaźń' });
      return true;
    } catch {
      return false;
    }
  }, 'watcher indexes seeded Polish QA notes');
  await app.idle();
}

async function verifyPhoneGeometryAndTargets(app, expectedWidth) {
  const { window: win } = await app.state();
  assert.ok(
    Math.abs(win.width - expectedWidth) <= 2,
    `expected ~${expectedWidth} px window width, got ${JSON.stringify(win)}`,
  );
  await app.waitFor({ objectName: 'mobile-pill' });

  // 1. Calendar Month (7 visible day columns inside grid), Week (7 strip-days >= 44 px), and Day
  await app.control.call('navigate', { route: 'calendar' });
  await app.waitFor({ objectName: 'calendar-grid' });
  await assertZeroTargetFindings(app, `${expectedWidth}px Calendar Month`);

  const [calGrid] = await app.find({ objectName: 'calendar-grid' });
  assert.ok(calGrid, 'calendar-grid found');
  const gridCells = await app.find({ type: 'button', within: calGrid.handle, limit: 50 });
  assert.ok(
    gridCells.length >= 28 && gridCells.length % 7 === 0,
    `expected 7 day buttons per week row in mobile month grid, got ${gridCells.length}`,
  );
  const firstRowCells = gridCells.slice(0, 7);
  for (let idx = 0; idx < firstRowCells.length; idx += 1) {
    const cell = firstRowCells[idx];
    assert.ok(
      boxInside(cell.geometry, calGrid.geometry, 2),
      `${expectedWidth}px Calendar day column ${idx} clipped outside grid: cell=${JSON.stringify(cell.geometry)} grid=${JSON.stringify(calGrid.geometry)}`,
    );
    assert.ok(
      cell.geometry.width >= 43.5 && cell.geometry.height >= 43.5,
      `${expectedWidth}px Calendar day column ${idx} < 44 px: ${JSON.stringify(cell.geometry)}`,
    );
  }

  // Calendar Week view
  await app.click({ text: 'Tydzień', exact: true, type: 'tab' });
  await app.waitFor({ objectName: 'calendar-week-grid' });
  await assertZeroTargetFindings(app, `${expectedWidth}px Calendar Week`);
  // Three reminders at 09:00 and one each at 14:00 and 14:30: blocks 44 px high side by side, and
  // "+N" beside them, nothing over anything else.
  const [week] = await app.find({ objectName: 'calendar-week-grid' });
  const weekButtons = await app.find({
    type: 'button',
    within: week.handle,
    limit: 1000,
    visibleOnly: false,
  });
  const timed = weekButtons.filter(
    (item) =>
      item.objectName === 'calendar-week-overflow-chip' ||
      (/^calendar-(day|merged)-entry$/.test(item.objectName) && /\b(09:00|11:00|14:00|14:30)\b/.test(item.text)),
  );
  if (
    !timed.some((item) => item.objectName === 'calendar-week-overflow-chip') ||
    timed.length < 5
  ) {
    // Failed once on Windows with every 09:00 entry missing (2026-12-22): the files and all that
    // is drawn say whether the note, its index or the layout lost them.
    const journals = path.join(await app.vault(), 'journals');
    const files = fs
      .readdirSync(journals)
      .map((name) => [name, fs.readFileSync(path.join(journals, name), 'utf8')]);
    assert.fail(
      `${expectedWidth}px Calendar Week: the seeded reminders and "+N" are not all drawn: ${JSON.stringify(
        weekButtons.map((i) => [i.objectName, i.text, i.geometry]),
      )}; journals: ${JSON.stringify(files)}`,
    );
  }
  for (let i = 0; i < timed.length; i += 1) {
    for (let j = i + 1; j < timed.length; j += 1) {
      assert.equal(
        boxesOverlap(timed[i].geometry, timed[j].geometry, 1),
        false,
        `${expectedWidth}px Calendar Week: "${timed[i].text}" and "${timed[j].text}" overlap: ${JSON.stringify(timed[i].geometry)} vs ${JSON.stringify(timed[j].geometry)}`,
      );
    }
  }

  // Calendar Day view
  await app.click({ text: 'Dzień', exact: true, type: 'tab' });
  await app.waitFor({ objectName: 'calendar-day-view' });
  await assertZeroTargetFindings(app, `${expectedWidth}px Calendar Day`);

  // Switch Calendar back to Month for subsequent runs
  await app.click({ text: 'Miesiąc', exact: true, type: 'tab' });
  await app.waitFor({ objectName: 'calendar-grid' });

  // 2. AllPages bulk bar wrapping, non-overlapping buttons, `×` inside, and clearance above mobile-pill
  await app.control.call('navigate', { route: 'allPages' });
  await app.waitFor({ objectName: 'all-pages-view' });
  await app.click({ objectName: 'allpages-select-toggle' });
  await app.idle();

  const rowChecks = (await app.find({ type: 'checkbox', limit: 10 })).filter((item) =>
    item.objectName?.startsWith('allpages-row-check-'),
  );
  assert.ok(rowChecks.length >= 2, 'at least 2 page row checkboxes visible in select mode');
  await app.click({ handle: rowChecks[0].handle });
  await app.click({ handle: rowChecks[1].handle });
  await app.waitFor({ objectName: 'allpages-bulk-bar' });
  await assertZeroTargetFindings(app, `${expectedWidth}px AllPages bulk bar`);

  const [bulkBar] = await app.find({ objectName: 'allpages-bulk-bar' });
  const [mobilePill] = await app.find({ objectName: 'mobile-pill' });
  assert.ok(bulkBar && mobilePill, 'allpages-bulk-bar and mobile-pill found');
  assert.ok(
    bulkBar.geometry.y + bulkBar.geometry.height <= mobilePill.geometry.y + 1,
    `${expectedWidth}px allpages-bulk-bar (${JSON.stringify(bulkBar.geometry)}) overlaps mobile-pill (${JSON.stringify(mobilePill.geometry)})`,
  );

  const bulkButtons = [];
  for (const name of [
    'allpages-bulk-tag',
    'allpages-bulk-favorite',
    'allpages-bulk-delete',
    'allpages-bulk-clear',
  ]) {
    const [btn] = await app.find({ objectName: name });
    assert.ok(btn, `${name} exists in allpages-bulk-bar`);
    assert.ok(
      boxInside(btn.geometry, bulkBar.geometry, 2),
      `${expectedWidth}px ${name} (${JSON.stringify(btn.geometry)}) protrudes outside allpages-bulk-bar (${JSON.stringify(bulkBar.geometry)})`,
    );
    bulkButtons.push(btn);
  }
  for (let i = 0; i < bulkButtons.length; i += 1) {
    for (let j = i + 1; j < bulkButtons.length; j += 1) {
      assert.equal(
        boxesOverlap(bulkButtons[i].geometry, bulkButtons[j].geometry, 1),
        false,
        `${expectedWidth}px bulk buttons ${bulkButtons[i].objectName} and ${bulkButtons[j].objectName} overlap: ${JSON.stringify(bulkButtons[i].geometry)} vs ${JSON.stringify(bulkButtons[j].geometry)}`,
      );
    }
  }
  await app.click({ objectName: 'allpages-select-toggle' });
  await app.waitFor({ objectName: 'allpages-bulk-bar', gone: true });

  // 3. PageView controls (arrived-from chip, expanded properties, table formula input, outliner append input) & DrawingBoardModal
  await app.control.call('open', { ref: 'Projekty/Zażółć gęślą jaźń' });
  await app.waitFor({ objectName: 'itable-cell-0-0' });
  await app.idle();

  // Follow wiki link to trigger `page-arrived-from-chip`
  await app.click({ text: 'Notatka docelowa', exact: true, type: 'button' });
  await app.waitFor({ objectName: 'page-arrived-from-chip' });
  await assertZeroTargetFindings(app, `${expectedWidth}px PageView arrived-from chip`);
  await app.click({ objectName: 'page-arrived-from-chip' });
  await app.waitFor({ objectName: 'itable-cell-0-0' });

  // Expand mobile properties + open inline add-property form (`.prop-inline-input`)
  await app.click({ objectName: 'page-mobile-props-toggle' });
  await app.waitFor({ objectName: 'typed-prop-type-autor' });
  await assertZeroTargetFindings(app, `${expectedWidth}px PageView expanded properties`);
  await app.click({ text: 'Właściwość', exact: true, type: 'button' });
  await app.waitFor({ objectName: 'property-add-form' });
  await assertZeroTargetFindings(app, `${expectedWidth}px PageView inline add-property form`);

  // Activate InteractiveTableBlock formula input
  await app.click({ objectName: 'page-mobile-props-toggle' });
  await app.waitFor({ objectName: 'page-properties', gone: true });
  await app.click({ objectName: 'itable-cell-0-0' });
  await app.waitFor({ objectName: 'itable-formula-input' });
  await assertZeroTargetFindings(app, `${expectedWidth}px InteractiveTableBlock formula input`);

  // Activate outliner append input
  await app.click({ objectName: 'outliner-append-trigger' });
  await app.waitFor({ objectName: 'outliner-append-input' });
  await assertZeroTargetFindings(app, `${expectedWidth}px BlockOutliner append input`);

  // Open DrawingBoardModal from active page (so `drawing-insert-checkbox` & `drawing-load-svg-0` both render)
  await app.control.call('command', { id: 'open-drawing' });
  await app.waitFor({ objectName: 'drawing-board-modal' });
  await app.waitFor({ objectName: 'drawing-load-svg-0' });
  await app.waitFor({ objectName: 'drawing-insert-checkbox' });
  await assertZeroTargetFindings(app, `${expectedWidth}px DrawingBoardModal`);

  const [drawModal] = await app.find({ objectName: 'drawing-board-modal' });
  const [svgFmt] = await app.find({ objectName: 'drawing-format-svg' });
  const [excalFmt] = await app.find({ objectName: 'drawing-format-excalidraw' });
  assert.ok(drawModal && svgFmt && excalFmt, 'DrawingBoardModal format buttons exist');
  assert.match(excalFmt.text, /Notatka Excalidraw/);
  for (const fmtBtn of [svgFmt, excalFmt]) {
    assert.ok(
      !fmtBtn.obscured && boxInside(fmtBtn.geometry, drawModal.geometry, 2),
      `${expectedWidth}px ${fmtBtn.objectName} clipped or obscured in DrawingBoardModal footer: btn=${JSON.stringify(fmtBtn)} modal=${JSON.stringify(drawModal.geometry)}`,
    );
  }
  await closeAllPopups(app);

  // 4. TaskStatusMenu priority buttons, BasesMapView pins/chips, SearchView more-toggle, WebViewer input, QuickCapture, AppLock, TrayCalendarPopup
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ objectName: 'tasks-view' });
  await app.idle();
  const [tasksView] = await app.find({ objectName: 'tasks-view' });
  const taskChecks = await app.find({ type: 'checkbox', within: tasksView?.handle, limit: 10 });
  assert.ok(taskChecks.length >= 1, 'seeded task checkbox found in TasksView');
  await app.click({ handle: taskChecks[0].handle }, { button: 'right' });
  await app.waitFor({ objectName: 'task-status-menu' });
  await assertZeroTargetFindings(app, `${expectedWidth}px TaskStatusMenu`);
  await closeAllPopups(app);

  await app.control.call('navigate', {
    route: { view: 'bases', baseId: 'Miejsca/Mapa podróży.base' },
  });
  await app.waitFor({ objectName: 'base-map-view' });
  await app.waitFor({ objectName: 'base-map-svg' });
  await app.waitFor({ objectName: 'base-map-chip-Miejsca/Łódź.md' });
  await assertZeroTargetFindings(app, `${expectedWidth}px BasesMapView pins & chips`);
  await app.click({ objectName: 'base-map-chip-Miejsca/Łódź.md' });
  await app.waitFor({ objectName: 'base-map-popup' });
  await assertZeroTargetFindings(app, `${expectedWidth}px BasesMapView popup`);

  await app.control.call('navigate', { route: 'search' });
  await app.waitFor({ objectName: 'search-view' });
  await app.click({ type: 'searchbox' });
  await app.type('żółw');
  await app.waitFor({ objectName: 'search-more-toggle-Notatka docelowa.md' });
  await assertZeroTargetFindings(app, `${expectedWidth}px SearchView more-toggle`);

  await app.control.call('navigate', { route: 'webViewer' });
  await app.waitFor({ objectName: 'web-viewer-view' });
  await assertZeroTargetFindings(app, `${expectedWidth}px WebViewerView`);

  await app.control.call('command', { id: 'capture-open' });
  await app.waitFor({ objectName: 'quick-capture' });
  await assertZeroTargetFindings(app, `${expectedWidth}px QuickCaptureModal`);
  await closeAllPopups(app);

  await app.control.call('command', { id: 'open-applock' });
  await app.waitFor({ objectName: 'applock-modal' });
  await assertZeroTargetFindings(app, `${expectedWidth}px AppLockModal`);
  await closeAllPopups(app);

  await app.control.call('command', { id: 'tray-calendar-preview' });
  await app.waitFor({ objectName: 'tray-popup' });
  await assertZeroTargetFindings(app, `${expectedWidth}px TrayCalendarPreviewModal tasks & agenda`);
  await app.click({ objectName: 'tray-month-toggle' });
  await app.waitFor({ objectName: 'tray-month' });
  await assertZeroTargetFindings(app, `${expectedWidth}px TrayCalendarPreviewModal month grid`);
  await closeAllPopups(app);
}

test('phone width 360×800 and 412×915 (PL/EN/DE, dark & light): Calendar 7-day grid, AllPages bulk bar, DrawingBoardModal footer, and subview/modal targets pass >= 44 px geometry', async () => {
  let app = await session.app();
  await seedMobileQaFixture(app);

  app = await session.restart(['--size', '360x800']);
  await verifyPhoneGeometryAndTargets(app, 360);

  // Verify EN and DE labels on the tightest 360×800 viewport (Calendar, AllPages bulk bar, DrawingBoardModal footer)
  for (const [lang, expectedExcal] of [
    ['en', /Excalidraw note/],
    ['de', /Excalidraw-Notiz/],
  ]) {
    await app.control.call('set', { key: 'language', value: lang });
    await sleep(250);

    await app.control.call('navigate', { route: 'calendar' });
    await app.waitFor({ objectName: 'calendar-grid' });
    await assertZeroTargetFindings(app, `360px (${lang}) Calendar Month`);

    await app.control.call('navigate', { route: 'allPages' });
    await app.waitFor({ objectName: 'all-pages-view' });
    await app.click({ objectName: 'allpages-select-toggle' });
    await app.idle();
    const checks = (await app.find({ type: 'checkbox', limit: 10 })).filter((item) =>
      item.objectName?.startsWith('allpages-row-check-'),
    );
    await app.click({ handle: checks[0].handle });
    await app.click({ handle: checks[1].handle });
    await app.waitFor({ objectName: 'allpages-bulk-bar' });
    await assertZeroTargetFindings(app, `360px (${lang}) AllPages bulk bar`);
    const [bar] = await app.find({ objectName: 'allpages-bulk-bar' });
    const [clearBtn] = await app.find({ objectName: 'allpages-bulk-clear' });
    assert.ok(boxInside(clearBtn.geometry, bar.geometry, 2), `360px (${lang}) clear inside bulk bar`);
    await app.click({ objectName: 'allpages-select-toggle' });

    await app.control.call('open', { ref: 'Projekty/Zażółć gęślą jaźń' });
    await app.waitFor({ objectName: 'itable-cell-0-0' });
    await app.control.call('command', { id: 'open-drawing' });
    await app.waitFor({ objectName: 'drawing-board-modal' });
    await assertZeroTargetFindings(app, `360px (${lang}) DrawingBoardModal`);
    const [modal] = await app.find({ objectName: 'drawing-board-modal' });
    const [excal] = await app.find({ objectName: 'drawing-format-excalidraw' });
    assert.match(excal.text, expectedExcal);
    assert.ok(!excal.obscured && boxInside(excal.geometry, modal.geometry, 2));
    await closeAllPopups(app);
  }

  // Restore PL + switch to Papier 2 light theme and re-verify full suite at 412×915
  await app.control.call('set', { key: 'language', value: 'pl' });
  await app.control.call('set', { key: 'themeMode', value: 'light' });
  await sleep(400);

  app = await session.restart(['--size', '412x915']);
  await verifyPhoneGeometryAndTargets(app, 412);
});
