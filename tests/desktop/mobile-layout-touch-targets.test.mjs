// SPDX-License-Identifier: MIT
//
// Phone-width geometry & touch-target regression suite in the real desktop app at 360×800 and
// 412×915 (Polish texts with diacritics, plus dark/light & language checks):
//   1. Calendar Month shows all 7 days inside the grid (`scrollWidth <= clientWidth`), and Week/Day
//      views render strip-days and entries with 0 `target-size` findings.
//   2. `allpages-bulk-bar` wraps with zero overlapping buttons, keeps `×` inside the bar, and sits
//      above `mobile-pill`.
//   3. `DrawingBoardModal` footer shows full format labels (`"Notatka Excalidraw"`, `"SVG…"`)
//      without clipping, `drawing-zoom-value`, `drawing-load-svg-0`, `drawing-insert-checkbox`
//      pass `layoutProbe` (`>= 44 px`), and "Close" and "Save" are in sight in a low window too, over
//      the board that scrolls.
//   4. All remaining mobile subview/modal targets (`TaskStatusMenu` priority buttons, `BasesMapView`
//      SVG pins & chips, `PageView` expanded properties & `page-arrived-from-chip`,
//      `itable-formula-input`, `outliner-append-input`, `search-more-toggle-*`,
//      `web-viewer-bar__input`, `QuickCapture` hint chips, `applock-bg-toggle`, and
//      `TrayCalendarPopup` checkboxes/rows) report 0 `target-size` findings in `layoutHealth`.
//   5. The windows no sweep opens (`SURFACES`: PDF preview, an extension's tabs, task filters,
//      "New folder", start screen, introduction, AI settings and report, the query chips of Bases
//      and Search, the inspector's comments, image viewer, Plugin console) report none either and do
//      not overflow; a tap between two one-line blocks edits the nearer one, and one under a task
//      state's name edits the task. (The inspector's stack comes to a phone's window only with a
//      wide one made narrow: tests/web/wasm-app.e2e.mjs.)
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';
import { drawStroke } from './lib/drawing.mjs';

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
  assert.equal(lh.checks.targets.truncated, false, `${contextLabel}: the target check was cut`);
  const badTargets = lh.findings.filter((f) => f.kind === 'target-size');
  assert.deepEqual(
    badTargets,
    [],
    `${contextLabel}: unexpected < 44 px target-size findings: ${JSON.stringify(badTargets)}`,
  );
  return st;
}

/** The buttons at the drawing board's lower edge, and those of the question that takes their place. */
const BOARD_ACTIONS = ['drawing-close-btn', 'drawing-save-btn', 'drawing-discard-keep', 'drawing-discard-btn'];

/** An item of the drawing board that is whole and in sight, and does not reach under its buttons. */
async function assertInSightOnBoard(app, objectName, label) {
  const [board] = await app.find({ objectName: 'drawing-board-modal' });
  const [item] = await app.find({ objectName });
  assert.ok(
    item?.onScreen && !item.obscured && boxInside(item.geometry, board.geometry, 2),
    `${label} ${objectName} clipped or obscured in DrawingBoardModal: item=${JSON.stringify(item)} board=${JSON.stringify(board.geometry)}`,
  );
  if (!BOARD_ACTIONS.includes(objectName)) {
    // (`obscured` asks for the item's middle alone.)
    const [close] = await app.find({ objectName: 'drawing-close-btn' });
    const [keep] = close ? [] : await app.find({ objectName: 'drawing-discard-keep' });
    const row = (close ?? keep).geometry;
    const lowerEdge = item.geometry.y + item.geometry.height;
    assert.ok(lowerEdge <= row.y, `${label} ${objectName} ends at ${lowerEdge}, the buttons begin at ${row.y}`);
  }
  return item;
}

/** Scrolls the drawing board to its end, or back to its top. */
async function scrollBoard(app, dy) {
  await app.control.call('scroll', { objectName: 'drawing-filename-input', dx: 0, dy });
  await app.idle();
}

/**
 * "Close" and "Save" are in sight as the board opens, and both formats are whole above them. (CI's
 * Macs and Windows give a phone's window less of a height: the board scrolls there, to the formats.)
 */
async function assertDrawingBoardFooter(app, label, excalidraw) {
  await assertInSightOnBoard(app, 'drawing-close-btn', label);
  await assertInSightOnBoard(app, 'drawing-save-btn', label);
  if ((await app.state()).window.height < 800) await scrollBoard(app, 2000);
  await assertInSightOnBoard(app, 'drawing-format-svg', label);
  const { text } = await assertInSightOnBoard(app, 'drawing-format-excalidraw', label);
  assert.match(text, excalidraw);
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

/**
 * The Week of the open calendar: every target is 44 px, and nothing of an hour lies over anything
 * else. Answers its entries of today.
 */
async function verifyCalendarWeek(app, label) {
  await app.click({ text: 'Tydzień', exact: true, type: 'tab' });
  await app.waitFor({ objectName: 'calendar-week-grid' });
  await assertZeroTargetFindings(app, `${label} Calendar Week`);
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
      `${label} Calendar Week: the seeded reminders and "+N" are not all drawn: ${JSON.stringify(
        weekButtons.map((i) => [i.objectName, i.text, i.geometry]),
      )}; journals: ${JSON.stringify(files)}`,
    );
  }
  for (let i = 0; i < timed.length; i += 1) {
    for (let j = i + 1; j < timed.length; j += 1) {
      assert.equal(
        boxesOverlap(timed[i].geometry, timed[j].geometry, 1),
        false,
        `${label} Calendar Week: "${timed[i].text}" and "${timed[j].text}" overlap: ${JSON.stringify(timed[i].geometry)} vs ${JSON.stringify(timed[j].geometry)}`,
      );
    }
  }
  return timed;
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
  await verifyCalendarWeek(app, `${expectedWidth}px`);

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

  await assertDrawingBoardFooter(app, `${expectedWidth}px`, /Notatka Excalidraw/);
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
    await assertDrawingBoardFooter(app, `360px (${lang})`, expectedExcal);
    await closeAllPopups(app);
  }

  // Restore PL + switch to Papier 2 light theme and re-verify full suite at 412×915
  await app.control.call('set', { key: 'language', value: 'pl' });
  await app.control.call('set', { key: 'themeMode', value: 'light' });
  await sleep(400);

  app = await session.restart(['--size', '412x915']);
  await verifyPhoneGeometryAndTargets(app, 412);
});

test('phone width 360×800 beside a scroll bar that takes room, as on a Mac with a mouse: nothing of a week lies over anything else', async () => {
  const seeding = await session.app();
  await seedMobileQaFixture(seeding);
  const daysOn = (iso, days) => new Date(Date.parse(iso) + days * 86_400_000).toISOString().slice(0, 10);
  const today = await seeding.today();
  const nextMonday = daysOn(today, 7 - ((new Date(today).getUTCDay() + 6) % 7));
  const nextSunday = daysOn(nextMonday, 6);
  fs.writeFileSync(
    path.join(await seeding.vault(), 'Niedziela.md'),
    ['Żółw', 'Ćma', 'Łoś'].map((name) => `- ${name} ⏰ ${nextSunday} 09:00\n`).join(''),
  );
  // (GitHub's Macs show such a bar, too: it left each day 90 px, and "+2" was over the reminder
  // beside it.)
  const app = await session.restart(['--size', '360x800'], { env: { GTK_OVERLAY_SCROLLING: '0' } });
  await app.control.call('navigate', { route: 'calendar' });
  await app.waitFor({ objectName: 'calendar-grid' });
  const entries = await verifyCalendarWeek(app, '360px beside a scroll bar');
  const more = entries.find((item) => item.objectName === 'calendar-week-overflow-chip');
  for (const entry of entries.filter((item) => item !== more)) {
    // (Not by a pixel: whether it reads as one or as two hangs on the day of the week.)
    assert.equal(
      boxesOverlap(entry.geometry, more.geometry, 0),
      false,
      `"${entry.text}" and "${more.text}" overlap: ${JSON.stringify(entry.geometry)} vs ${JSON.stringify(more.geometry)}`,
    );
  }
  if (process.platform === 'linux') {
    const alone = entries.find((item) => item.text.includes('11:00'));
    assert.ok(alone.geometry.width < 90, `the bar takes room of the days: ${JSON.stringify(alone.geometry)}`);
  }

  // A wider one ("+13" in large text) stays in its day: it grows towards the free room before it.
  const set = (handle, name, value) => app.control.call('setProperty', { handle, name, value });
  await set(more.handle, 'width', '60px');
  const { root: wider } = await app.control.call('inspect', { handle: more.handle, depth: 0 });
  const end = ({ geometry }) => geometry.x + geometry.width;
  assert.ok(wider.geometry.width >= 59, JSON.stringify(wider.geometry));
  assert.ok(end(wider) <= end(more), `${JSON.stringify(wider.geometry)}, before ${JSON.stringify(more.geometry)}`);

  // In the last day shown "+2" brings no second bar, under the days: it would take their height, and
  // the timeline could be scrolled further than that of days without any entry.
  const show = (date) => app.control.call('navigate', { route: { view: 'calendar', date } });
  const lowest = async () => {
    await app.idle();
    const [week] = await app.find({ objectName: 'calendar-week-grid' });
    const [timeline] = await app.find({ type: 'grid', within: week.handle, visibleOnly: false });
    return (await set(timeline.handle, 'scrollTop', 5000)).after;
  };
  await show(nextMonday);
  await app.waitFor({ objectName: 'calendar-week-overflow-chip', gone: true });
  const withoutEntries = await lowest();
  await show(nextSunday);
  await app.waitFor({ objectName: 'calendar-week-overflow-chip' });
  assert.equal(await lowest(), withoutEntries);
});

test('phone width 360×640: “Save” and “Close” stay at the lower edge of the drawing board while it scrolls, and nothing that is reached is left under them', async () => {
  const vault = await (await session.app()).vault();
  fs.writeFileSync(path.join(vault, 'Łąka.md'), '- Żółw idzie przez łąkę\n');
  const assets = path.join(vault, 'assets');
  fs.mkdirSync(assets, { recursive: true });
  // Each has a row of its own on the board, above the file's name.
  for (const name of ['Żółw na łące o świcie', 'Żółw na łące o zmierzchu', 'Ścieżka przez łąkę do źródła']) {
    fs.writeFileSync(
      path.join(assets, `${name}.svg`),
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 80 48"><path d="M8 8 L72 40" stroke="#1b1b1f" stroke-width="3"/></svg>',
    );
  }
  const app = await session.restart(['--size', '360x640']);
  await app.control.call('open', { ref: 'Łąka' });
  await app.control.call('command', { id: 'open-drawing' });
  await app.waitFor({ objectName: 'drawing-board-modal' });
  await app.waitFor({ objectName: 'drawing-insert-checkbox' });
  await assertZeroTargetFindings(app, '360×640 DrawingBoardModal');

  const buttons = async (label, names = ['drawing-close-btn', 'drawing-save-btn']) => {
    const places = [];
    for (const name of names) places.push((await assertInSightOnBoard(app, name, label)).geometry);
    return places;
  };
  const places = await buttons('as it opens:');
  const name = await app.find({ objectName: 'drawing-filename-input', visibleOnly: false });
  assert.equal(name[0].onScreen, false, 'the board is higher than the window');
  await scrollBoard(app, 2000);
  assert.deepEqual(await buttons('at its end:'), places);
  for (const field of ['drawing-filename-input', 'drawing-format-svg', 'drawing-insert-checkbox']) {
    await assertInSightOnBoard(app, field, 'at its end:');
  }
  await assertZeroTargetFindings(app, '360×640 DrawingBoardModal, at its end');
  await scrollBoard(app, -2000);
  await assertInSightOnBoard(app, 'drawing-tool-freedraw', 'at its top:');
  assert.deepEqual(await buttons('at its top:'), places);

  // With Tab from the canvas down to the file's name, one stop at a time.
  await app.click({ objectName: 'drawing-zoom-in' });
  const stops = [];
  while (stops.at(-1) !== 'drawing-filename-input') {
    assert.ok(stops.length < 12, `Tab does not come to the file's name: ${stops.join(', ')}`);
    stops.push((await app.key('Tab')).focusedItem?.objectName);
    if (stops.at(-1)) await assertInSightOnBoard(app, stops.at(-1), 'reached with Tab:');
  }
  assert.ok(stops.includes('drawing-load-svg-2'), `the saved drawings come before it: ${stops.join(', ')}`);
  await scrollBoard(app, -2000);

  // The question before a drawing is thrown away stands there as well, and does not move the board.
  await drawStroke(app, '360×640');
  const top = async () => (await app.find({ objectName: 'drawing-svg-canvas' }))[0].geometry;
  const before = await top();
  await app.key('Escape');
  await app.waitFor({ objectName: 'drawing-discard-btn' });
  await buttons('the question:', ['drawing-discard-keep', 'drawing-discard-btn']);
  assert.deepEqual(await top(), before, 'the board has not moved');

  // From the question back through the footer: what has the focus is in sight, not under the buttons.
  for (const field of ['drawing-insert-checkbox', 'drawing-filename-input']) {
    let focused = null;
    for (let step = 0; step < 6 && focused !== field; step += 1) {
      focused = (await app.key('Shift+Tab')).focusedItem?.objectName ?? null;
    }
    assert.equal(focused, field);
    await assertInSightOnBoard(app, field, 'with the focus:');
  }
  await app.click({ objectName: 'drawing-discard-btn' });
  await app.waitFor({ objectName: 'drawing-board-modal', gone: true });
});

// ---- The windows no sweep opens ------------------------------------------------------------------

const LECTURE_PDF = path.join(import.meta.dirname, '..', 'data', 'pdf', 'wyklad.pdf');
const PDF_NAME = 'Wykład żółwia.pdf';
const ONE_LINERS = ['Pierwsza żaba', 'Druga żaba', 'Trzecia żaba'];
// Long enough for a second line at 412 px: the state name's area must not take its taps.
const WRAPPED_TASK = 'Umyć akwarium i wymienić w nim całą wodę, zanim żółwie wrócą na noc';

async function seedSurfaces(app) {
  const vault = await app.vault();
  const write = (rel, content) => {
    const full = path.join(vault, ...rel.split('/'));
    fs.mkdirSync(path.dirname(full), { recursive: true });
    fs.writeFileSync(full, content, 'utf8');
  };
  fs.mkdirSync(path.join(vault, 'zasoby'), { recursive: true });
  fs.copyFileSync(LECTURE_PDF, path.join(vault, 'zasoby', PDF_NAME));
  write(
    'zasoby/żaba.svg',
    '<svg xmlns="http://www.w3.org/2000/svg" width="300" height="200"><rect width="300" height="200" fill="#468"/></svg>\n',
  );
  write(
    'Gady.md',
    `# Gady\n\n- Slajdy: ![[zasoby/${PDF_NAME}]]\n- DOING ${WRAPPED_TASK}\n- ![żaba](zasoby/żaba.svg)\n- Sąsiedzi: [[Żaby]]\n`,
  );
  write('Żaby.md', `---\ntags: [a, staw]\n---\n${ONE_LINERS.map((line) => `- ${line}`).join('\n')}\n`);
  write('Stawy.md', `- Staw z rzęsą ^staw01\n`);
  write(
    '.brulion/comments/20261222-101200-ania-aaaa.md',
    '---\nnote: Stawy.md\nblock: staw01\nauthor: Ania Żółwińska\ncreated: 2026-12-22T10:12:00\n---\nCzy rzęsa zostaje?\n',
  );
  write(
    '.brulion/comments/20261222-111500-jan-aaab.md',
    '---\nnote: Stawy.md\nauthor: Jan\ncreated: 2026-12-22T11:15:00\nreply-to: 20261222-101200-ania-aaaa\n---\nZostaje do wiosny.\n',
  );
  write('AI/2026-12-22 Żurek.md', '- 🧑 Jak ugotować żurek?\n- 🤖 Potrzebujesz zakwasu i białej kiełbasy.\n');
  write(
    'Miejsca/Lista.base',
    'filters:\n  and:\n    - file.hasTag("podróż")\n    - file.name != "Żadne"\nviews:\n  - type: table\n    name: Tabela\n',
  );
  for (const ref of ['Gady', 'Żaby', 'Stawy', 'AI/2026-12-22 Żurek']) {
    await until(async () => {
      await app.control.call('open', { ref });
      return true;
    }, `the watcher indexes ${ref}`);
  }
  await app.control.call('navigate', { route: 'attachments' });
  for (const name of [PDF_NAME, 'żaba.svg']) {
    await app.waitFor({ text: name, exact: true }, 30_000);
  }
  await app.control.call('navigate', { route: { view: 'bases', baseId: 'Miejsca/Lista.base' } });
  await show(app, 'base-query-toggle');
  await app.idle();
}

async function show(app, objectName, ms = 30_000) {
  await app.waitFor({ objectName }, ms);
}

/** A screen as a finger meets it: each window the sweeps do not open, and what must be on it. */
const SURFACES = [
  {
    name: 'PDF preview in Attachments',
    async open(app) {
      await app.control.call('navigate', { route: 'attachments' });
      await show(app, 'attachments-view');
      const [card] = await until(
        async () => {
          const found = await app.find({ text: PDF_NAME, exact: true, type: 'button' });
          return found.length > 0 ? found : null;
        },
        'the PDF card is listed',
        30_000,
      );
      await app.click({ handle: card.handle });
      await show(app, 'pdf-zoom-100');
    },
    targets: ['pdf-zoom-75', 'pdf-zoom-100', 'pdf-zoom-150'],
  },
  {
    name: 'tabs of an extension view',
    async open(app) {
      await app.control.call('navigate', {
        route: { view: 'extension', extensionId: 'fiszki', viewId: 'decks' },
      });
      await show(app, 'extension-host-view');
      await app.waitFor({ type: 'tab' }, 30_000);
    },
    targets: [],
    types: ['tab'],
  },
  {
    name: 'active task filters',
    async open(app) {
      await app.control.call('navigate', { route: 'tasks' });
      await show(app, 'tasks-view');
      // (The filter outlives a restart at the next size.)
      if (!(await app.exists({ objectName: 'tasks-active-filters' }))) {
        if (!(await app.exists({ objectName: 'tasks-filter-search' }))) {
          await app.click({ objectName: 'tasks-filter-toggle' });
          await show(app, 'tasks-filter-search');
        }
        await app.click({ objectName: 'tasks-filter-search' });
        await app.type('akwarium');
        await show(app, 'tasks-active-filters');
      }
    },
    targets: ['tasks-active-filter-remove-search'],
  },
  {
    name: 'New folder',
    async open(app) {
      await app.control.call('navigate', { route: 'allPages' });
      await show(app, 'all-pages-view');
      await app.click({ objectName: 'allpages-new-folder-btn' });
      await show(app, 'folder-name-input');
    },
    targets: ['folder-name-input', 'folder-parent-select', 'folder-modal-submit'],
  },
  {
    name: 'start screen',
    async open(app) {
      await app.control.call('command', { id: 'start-screen-open' });
      await show(app, 'start-recent-remove-0');
    },
    targets: ['start-recent-remove-0'],
    async close(app) {
      await app.click({ objectName: 'start-close-btn' });
      await app.waitFor({ objectName: 'start-view', gone: true });
    },
  },
  {
    name: 'accent colours of the introduction',
    async open(app) {
      await app.control.call('command', { id: 'intro-open' });
      await show(app, 'intro-view');
      await app.click({ objectName: 'intro-next-btn' });
      await show(app, 'intro-accent-coral');
    },
    targets: ['intro-accent-coral', 'intro-accent-teal', 'intro-accent-graphite'],
    async close(app) {
      await app.click({ objectName: 'intro-close-btn' });
      await app.waitFor({ objectName: 'intro-view', gone: true });
    },
  },
  {
    name: 'AI model presets',
    async open(app) {
      await app.control.call('command', { id: 'ai-settings' });
      await show(app, 'settings-ai-provider-openai');
      await app.click({ objectName: 'settings-ai-provider-openai' });
      await show(app, 'ai-model-preset-o3');
    },
    targets: ['ai-model-preset-o3'],
  },
  {
    name: 'AI report',
    async open(app) {
      await app.control.call('open', { ref: 'AI/2026-12-22 Żurek' });
      await app.control.call('command', { id: 'toggle-chat-pane' });
      await show(app, 'chat-msg-report');
      await app.click({ objectName: 'chat-msg-report' });
      await show(app, 'ai-report-dialog');
    },
    targets: ['ai-report-reason-offensive', 'ai-report-reason-other', 'ai-report-github'],
    // (What opens the preview: the `details` around it is no control.)
    types: ['summary'],
  },
  {
    name: 'query chips of Bases',
    async open(app) {
      await app.control.call('navigate', { route: { view: 'bases', baseId: 'Miejsca/Lista.base' } });
      await show(app, 'base-query-toggle');
      await app.click({ objectName: 'base-query-toggle' });
      await show(app, 'base-query-chip-0');
    },
    targets: ['base-query-chip-0', 'base-query-add-filter', 'base-query-run'],
  },
  {
    name: 'query chips of Search',
    async open(app) {
      await app.control.call('navigate', { route: 'search' });
      await show(app, 'search-view');
      // (The query outlives a restart at the next size.)
      if (!(await app.exists({ objectName: 'search-filter-chip-1' }))) {
        await app.click({ type: 'searchbox' });
        await app.type('tag:staw tag:a');
        await show(app, 'search-filter-chip-1');
      }
    },
    targets: ['search-filter-chip-remove-0', 'search-filter-chip-remove-1', 'search-add-filter-btn'],
    // The first chip's "×" must not take the taps on the second chip's edge.
    async check(app) {
      const [second] = await app.find({ objectName: 'search-filter-chip-1' });
      const { x, y, height } = second.geometry;
      await app.control.call('click', { x: Math.ceil(x), y: Math.round(y + height / 2) });
      await app.idle();
      assert.ok(
        await app.exists({ objectName: 'search-filter-chip-1' }),
        'a tap on the edge of the second chip removed a filter',
      );
    },
  },
  {
    name: 'task state badge',
    async open(app) {
      await app.control.call('open', { ref: 'Gady' });
      await app.waitFor({ text: WRAPPED_TASK }, 30_000);
    },
    targets: [/^task-state-badge-/],
    // A tap on the second line, under the name, writes in the task.
    async check(app) {
      const [badge] = (await app.find({ type: 'button', limit: 200 })).filter((item) =>
        item.objectName.startsWith('task-state-badge-'),
      );
      const { x, y, width, height } = badge.geometry;
      const edited = await editedByTapAt(app, Math.round(x + width / 2), Math.ceil(y + height + 4));
      assert.equal(edited, WRAPPED_TASK, 'a tap under the state name does not edit the task');
    },
  },
  {
    name: 'image viewer',
    async open(app) {
      await app.control.call('open', { ref: 'Gady' });
      await app.waitFor({ text: WRAPPED_TASK }, 30_000);
      const [image] = await until(
        async () => {
          const found = await app.find({ type: 'img', text: 'żaba' });
          return found.length > 0 ? found : null;
        },
        'the picture of the note is drawn',
        30_000,
      );
      await app.click({ handle: image.handle });
      await show(app, 'ofm-image-lightbox');
    },
    targets: ['ofm-lightbox-zoom-value'],
  },
  {
    name: "Plugin console's select",
    async open(app) {
      await app.control.call('navigate', { route: 'extensions' });
      await show(app, 'extensions-view');
      await app.click({ text: 'Konsola', type: 'tab' });
      await show(app, 'luau-console-panel');
    },
    targets: [],
    types: ['combobox'],
  },
  {
    name: 'comment target',
    async open(app) {
      await app.control.call('open', { ref: 'Stawy' });
      const [badge] = await until(
        async () => {
          const found = await app.find({ type: 'button', text: 'Komentarze do tego bloku' });
          return found.length > 0 ? found : null;
        },
        "the block's comment badge",
        30_000,
      );
      await app.click({ handle: badge.handle });
      await show(app, 'comment-target-clear');
    },
    targets: ['comment-target-clear'],
  },
  {
    name: "the page's comments",
    async open(app) {
      await app.control.call('open', { ref: 'Stawy' });
      const [badge] = await until(
        async () => {
          const found = await app.find({ type: 'button', text: 'Komentarze do tego bloku' });
          return found.length > 0 ? found : null;
        },
        "the block's comment badge",
        30_000,
      );
      await app.click({ handle: badge.handle });
      await show(app, 'comments-filter-clear');
      await app.click({ objectName: 'comments-filter-clear' });
      await app.waitFor({ objectName: 'comments-block-filter', gone: true });
    },
    targets: [
      'comment-block-20261222-101200-ania-aaaa',
      'comment-reply-toggle-20261222-101200-ania-aaaa',
      'comment-delete-20261222-111500-jan-aaab',
    ],
  },
];

/**
 * Scrolls an item to the middle of the window, or as near to it as its scrolling areas go, and
 * describes it there: its whole finger area is in view then, clear of the bars at the window's edges.
 * (By a finger: a wheel would zoom a picture. What is not on the screen fails the surface.)
 */
async function bringToMiddle(app, selector) {
  const { window: win } = await app.state();
  // (The first pixel only brings what is off the screen into view.)
  let { item } = await app.control.call('scroll', { ...selector, dy: 1, device: 'touch' });
  for (const [by, at, size] of [
    ['dx', 'x', 'width'],
    ['dy', 'y', 'height'],
  ]) {
    const px = Math.round(item.geometry[at] + (item.geometry[size] - win[size]) / 2);
    if (px !== 0) {
      ({ item } = await app.control.call('scroll', { ...selector, [by]: px, device: 'touch' }));
    }
  }
  assert.ok(
    item.onScreen && boxInside(item.geometry, { x: 0, y: 0, width: win.width, height: win.height }),
    `${JSON.stringify(selector)} leaves the window: ${JSON.stringify(item.geometry)}`,
  );
  return item;
}

/** Whether an item is drawn as large as a target must be; of a box to tick its label is. */
async function isDrawnLarge(app, item, px) {
  const large = ({ width, height }) => width >= px && height >= px;
  if (large(item.geometry)) return true;
  if (item.type !== 'radio' && item.type !== 'checkbox') return false;
  return (await app.find({ type: 'label', limit: 200 })).some(
    (label) => large(label.geometry) && boxInside(item.geometry, label.geometry),
  );
}

/**
 * The `target-size` findings of the screen as it opens and with each of the surface's targets
 * brought to the middle of the window. There the probe must have judged it: one it had left for
 * another scroll position (`checks.targets.cut`), or never looked at, is no pass.
 */
async function targetFindings(app, surface) {
  const found = new Map();
  const collect = async () => {
    await app.idle();
    const { layoutHealth } = await app.state();
    assert.equal(layoutHealth.overflow, false, JSON.stringify(layoutHealth.overflowing));
    assert.equal(layoutHealth.checks.targets.truncated, false, 'the target check was cut');
    const findings = layoutHealth.findings.filter((f) => f.kind === 'target-size');
    for (const finding of findings) {
      const { width, height } = finding.detail;
      found.set(`${finding.objectName} "${finding.text}"`, `${width}×${height}`);
    }
    return { findings, px: layoutHealth.thresholds.touchTargetPx, ...layoutHealth.checks.targets };
  };
  const judge = async (selector) => {
    const item = await bringToMiddle(app, selector);
    const { findings, byArea, cut, px } = await collect();
    // (One with no name of its own goes by its text, of which the probe tells the beginning.)
    const isIt = ({ objectName, text }) =>
      item.objectName === ''
        ? text !== '' && item.text.startsWith(text.replace(/…$/, ''))
        : item.objectName === objectName;
    const what = `${item.objectName || item.type} "${item.text}"`;
    assert.ok(!cut.some(isIt), `${what}: a part of its area is out of view in the middle of the window`);
    assert.ok(
      findings.some(isIt) || byArea.some(isIt) || (await isDrawnLarge(app, item, px)),
      `${what} was not judged: ${JSON.stringify({ item, byArea })}`,
    );
  };
  await collect();
  for (const wanted of surface.targets) {
    let objectName = wanted;
    if (wanted instanceof RegExp) {
      const named = (await app.find({ type: 'button', limit: 200 })).find((item) =>
        wanted.test(item.objectName),
      );
      assert.ok(named, `${wanted} is on the screen`);
      objectName = named.objectName;
    }
    await judge({ objectName });
  }
  for (const type of surface.types ?? []) {
    const items = await app.find({ type, limit: 200 });
    assert.ok(items.length > 0, `a ${type} is on the screen`);
    for (const { handle } of items) {
      await judge({ handle });
    }
  }
  return [...found].map(([what, size]) => `${what} ${size}`);
}

/** A tap between two one-line blocks, at `y`, and the block that then is written in. */
async function editedByTapAt(app, x, y) {
  await app.control.call('click', { x, y });
  await app.idle();
  const { focusedItem } = await app.state();
  const text = focusedItem?.type === 'textbox' ? focusedItem.text : null;
  if (text !== null) {
    await app.key('Escape');
    await app.idle();
  }
  return text;
}

async function outlineTapFailures(app) {
  await app.control.call('open', { ref: 'Żaby' });
  await app.waitFor({ text: ONE_LINERS[2], exact: true }, 30_000);
  await app.idle();
  const boxes = [];
  for (const line of ONE_LINERS) {
    const [item] = await app.find({ text: line, exact: true });
    boxes.push(item.geometry);
  }
  const failures = [];
  for (let i = 0; i + 1 < boxes.length; i += 1) {
    const above = boxes[i];
    const below = boxes[i + 1];
    const middle = (above.y + above.height + below.y) / 2;
    const x = Math.round(above.x + 20);
    for (const [y, nearer] of [
      [Math.floor(middle - 2), ONE_LINERS[i]],
      [Math.ceil(middle + 2), ONE_LINERS[i + 1]],
    ]) {
      const edited = await editedByTapAt(app, x, y);
      if (edited !== nearer) {
        failures.push(`a tap at y=${y} edits ${JSON.stringify(edited)}, not the nearer "${nearer}"`);
      }
    }
  }
  return failures;
}

test('phone width 412×915 and 360×800: the windows no sweep opens have no target under 44 px, and a tap between two blocks edits the nearer one', async () => {
  let app = await session.app();
  await seedSurfaces(app);
  const failures = [];
  for (const size of ['412x915', '360x800']) {
    app = await session.restart(['--size', size]);
    await app.waitFor({ objectName: 'mobile-pill' });
    for (const surface of SURFACES) {
      try {
        await surface.open(app);
        for (const finding of await targetFindings(app, surface)) {
          failures.push(`${size} ${surface.name}: ${finding}`);
        }
        if (surface.check) await surface.check(app);
      } catch (err) {
        failures.push(`${size} ${surface.name}: could not be checked: ${err.message}`);
      }
      // The next surface starts from a clean window: what stayed open is closed, the rest by
      // starting again.
      try {
        if (surface.close) await surface.close(app);
        await closeAllPopups(app);
      } catch {
        app = await session.restart(['--size', size]);
      }
    }
    for (const failure of await outlineTapFailures(app)) {
      failures.push(`${size} outline: ${failure}`);
    }
  }
  assert.deepEqual(failures, [], failures.join('\n'));
});
