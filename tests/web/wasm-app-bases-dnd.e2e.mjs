// SPDX-License-Identifier: MIT
// Browser WASM E2E tests for Bases keyboard grid, touch range selection, and Pointer Events
// drag-and-drop across Bases board, Bases calendar, and Calendar Month/Week views.
import { test, expect } from '@playwright/test';
import { join } from 'node:path';
import {
  attachErrorCollectors,
  navigateViaChrome,
  scrollCenter,
  startWasmSiteServer,
  waitForWasmAppBoot,
} from './lib/wasm-app-helpers.mjs';

let siteServer;
let baseUrl;

test.beforeAll(async () => {
  siteServer = await startWasmSiteServer();
  baseUrl = siteServer.baseUrl;
});

test.afterAll(async () => {
  await siteServer?.close();
});

test('Bases table is a keyboard grid: cell cursor, Shift+Arrow range, TSV copy and paste, Delete, and one Undo per step', async ({
  page,
  context,
}, testInfo) => {
  test.skip(testInfo.project.name === 'mobile', 'the keyboard grid is driven with a hardware keyboard');
  const errors = attachErrorCollectors(page);
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // Three notes with two properties each, and a base that lists exactly them.
  await page.evaluate(async () => {
    const rpc = async (method, params) =>
      JSON.parse(await window.__BRULION_WASM__.rpc(method, JSON.stringify(params)));
    const rows = [
      ['Siatka A', 'W trakcie', 'Wysoki'],
      ['Siatka B', 'Gotowe', 'Średni'],
      ['Siatka C', 'Wstrzymane — żółć', 'Niski'],
    ];
    for (const [title, status, priority] of rows) {
      const created = await rpc('page.create', { title });
      await rpc('page.setProperty', {
        pageId: created.id,
        key: 'tags',
        value: 'siatka',
        valueType: 'tags',
      });
      await rpc('bases.save', { rowPageId: created.id, property: 'status', value: status });
      await rpc('bases.save', { rowPageId: created.id, property: 'priorytet', value: priority });
    }
    await rpc('bases.save', {
      path: 'Siatka.base',
      yaml: [
        'filters:',
        '  and:',
        '    - file.hasTag("siatka")',
        'views:',
        '  - type: table',
        '    name: Tabela',
        '    order:',
        '      - file.name',
        '      - note.status',
        '      - note.priorytet',
        '',
      ].join('\n'),
    });
  });

  await page.locator('[data-testid="desktop-rail"] [data-destination="bases"]').click();
  const basesView = page.getByTestId('bases-view');
  await expect(basesView).toBeVisible();
  await basesView.locator('select.bases-select').selectOption('Siatka.base');
  const grid = basesView.getByRole('grid');
  await expect(grid).toBeVisible();
  await basesView.getByTestId('base-sort-select').selectOption('0');
  await expect(grid.locator('tbody tr[data-testid^="base-table-row-"]')).toHaveCount(3);

  const cellAt = (row, col) => grid.locator(`[data-grid-row="${row}"][data-grid-col="${col}"]`);
  const selected = grid.locator('[role="gridcell"][aria-selected="true"]');
  const rowTexts = async () =>
    grid.locator('tbody tr[data-testid^="base-table-row-"]').evaluateAll((trs) =>
      trs.map((tr) => Array.from(tr.querySelectorAll('td')).map((td) => td.textContent.trim())),
    );
  const original = [
    ['Siatka A', 'W trakcie', 'Wysoki'],
    ['Siatka B', 'Gotowe', 'Średni'],
    ['Siatka C', 'Wstrzymane — żółć', 'Niski'],
  ];
  expect(await rowTexts()).toEqual(original);

  // ARIA grid with one tab stop; the arrows move the cursor, and the focus with it.
  await expect(grid.getByRole('columnheader')).toHaveCount(3);
  await expect(grid.locator('[role="gridcell"][tabindex="0"]')).toHaveCount(1);
  await cellAt(0, 0).focus();
  await expect(cellAt(0, 0)).toHaveAttribute('data-cursor', 'true');
  await page.keyboard.press('ArrowRight');
  await expect(cellAt(0, 1)).toBeFocused();
  await expect(cellAt(0, 1)).toHaveAttribute('tabindex', '0');
  await page.keyboard.press('End');
  await expect(cellAt(0, 2)).toBeFocused();
  // Tab wraps to the next row; Shift+Tab comes back.
  await page.keyboard.press('Tab');
  await expect(cellAt(1, 0)).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await expect(cellAt(0, 2)).toBeFocused();
  await page.keyboard.press('Home');
  await page.keyboard.press('ArrowRight');
  await expect(cellAt(0, 1)).toBeFocused();

  // Shift+Arrow selects a rectangle, drawn with the Nocny 2 selection colour.
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Shift+ArrowDown');
  await expect(selected).toHaveCount(4);
  await expect(cellAt(1, 2)).toBeFocused();
  await expect(cellAt(0, 1)).toHaveClass(/bv-grid-cell--selected/);
  const colours = await page.evaluate(() => {
    const probe = document.createElement('div');
    probe.style.background = 'var(--brulion-selection)';
    probe.style.outlineColor = 'var(--brulion-focus)';
    document.body.append(probe);
    const want = getComputedStyle(probe);
    const expected = { fill: want.backgroundColor, ring: want.outlineColor };
    probe.remove();
    const picked = document.querySelector('.base-table td.bv-grid-cell--selected');
    const focused = document.activeElement;
    return {
      expected,
      fill: getComputedStyle(picked).backgroundColor,
      ring: getComputedStyle(focused).outlineColor,
      ringStyle: getComputedStyle(focused).outlineStyle,
      ringWidth: getComputedStyle(focused).outlineWidth,
    };
  });
  expect(colours.fill).toBe(colours.expected.fill);
  expect(colours.ring).toBe(colours.expected.ring);
  expect(colours.ringStyle).toBe('solid');
  expect(colours.ringWidth).toBe('2px');

  // Ctrl+C puts the rectangle on the clipboard as tab-separated text.
  await page.keyboard.press('Control+c');
  await expect
    .poll(() => page.evaluate(() => navigator.clipboard.readText()))
    .toBe('W trakcie\tWysoki\nGotowe\tŚredni');

  // Ctrl+V one row lower writes four cells; the name column is never touched.
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('ArrowUp');
  await expect(cellAt(1, 1)).toBeFocused();
  await expect(selected).toHaveCount(1);
  await page.keyboard.press('Control+v');
  await expect
    .poll(rowTexts)
    .toEqual([
      ['Siatka A', 'W trakcie', 'Wysoki'],
      ['Siatka B', 'W trakcie', 'Wysoki'],
      ['Siatka C', 'Gotowe', 'Średni'],
    ]);
  await expect(selected).toHaveCount(4);
  await expect(page.locator('.b-toast', { hasText: 'Wklejone komórki: 4' })).toBeVisible();
  // The notes themselves hold the pasted values.
  const pastedInVault = await page.evaluate(async () => {
    const raw = await window.__BRULION_WASM__.rpc(
      'bases.evaluate',
      JSON.stringify({ path: 'Siatka.base', viewIndex: 0 }),
    );
    return JSON.parse(raw)
      .result.rows.map((row) => row.cells.map((c) => c.text).join('|'))
      .sort();
  });
  expect(pastedInVault).toEqual([
    'Siatka A|W trakcie|Wysoki',
    'Siatka B|W trakcie|Wysoki',
    'Siatka C|Gotowe|Średni',
  ]);

  // One Ctrl+Z takes the whole paste back; Ctrl+Shift+Z brings it again; Ctrl+Z once more.
  await expect(cellAt(1, 1)).toBeFocused();
  await page.keyboard.press('Control+z');
  await expect.poll(rowTexts).toEqual(original);
  await page.keyboard.press('Control+Shift+z');
  await expect.poll(async () => (await rowTexts())[2]).toEqual(['Siatka C', 'Gotowe', 'Średni']);
  await page.keyboard.press('Control+z');
  await expect.poll(rowTexts).toEqual(original);

  // Delete empties the selected editable cells in one step, and one undo restores them.
  await page.keyboard.press('Control+a');
  await expect(selected).toHaveCount(9);
  await page.keyboard.press('Delete');
  await expect
    .poll(rowTexts)
    .toEqual([
      ['Siatka A', '—', '—'],
      ['Siatka B', '—', '—'],
      ['Siatka C', '—', '—'],
    ]);
  await page.keyboard.press('Control+z');
  await expect.poll(rowTexts).toEqual(original);

  // Enter opens the cell, Escape closes it with nothing saved and the cursor still there.
  await page.keyboard.press('Control+Home');
  await page.keyboard.press('ArrowRight');
  await expect(cellAt(0, 1)).toBeFocused();
  await page.keyboard.press('Enter');
  const editor = grid.getByTestId('base-cell-input');
  await expect(editor).toBeFocused();
  await expect(editor).toHaveValue('W trakcie');
  await page.keyboard.type(' — porzucone');
  await page.keyboard.press('Escape');
  await expect(editor).toHaveCount(0);
  await expect(cellAt(0, 1)).toBeFocused();
  expect(await rowTexts()).toEqual(original);
  // F2 opens it too; typing a character opens it with that character. (The first one is a key
  // press; Playwright inserts letters outside its US keyboard as text, with no key event.)
  await page.keyboard.press('F2');
  await expect(editor).toHaveValue('W trakcie');
  await page.keyboard.press('Escape');
  await page.keyboard.press('N');
  await expect(editor).toHaveValue('N');
  await page.keyboard.type('owe źdźbło');
  await page.keyboard.press('Enter');
  await expect(editor).toHaveCount(0);
  await expect
    .poll(async () => (await rowTexts())[0])
    .toEqual(['Siatka A', 'Nowe źdźbło', 'Wysoki']);
  await expect(cellAt(0, 1)).toBeFocused();
  await page.keyboard.press('Control+z');
  await expect.poll(rowTexts).toEqual(original);

  errors.assertClean();
});

test('Bases table on touch: long-press range, corner handles, and the Copy / Paste / Clear bar as undoable steps', async ({
  page,
  context,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'mobile', 'touch range selection is driven with a finger');
  const errors = attachErrorCollectors(page);
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const ids = await page.evaluate(async () => {
    const rpc = async (method, params) =>
      JSON.parse(await window.__BRULION_WASM__.rpc(method, JSON.stringify(params)));
    const rows = [
      ['Dotyk A', 'W trakcie', 'Wysoki'],
      ['Dotyk B', 'Gotowe', 'Średni'],
      ['Dotyk C', 'Wstrzymane — żółć', 'Niski'],
    ];
    const created = [];
    for (const [title, status, priority] of rows) {
      const page = await rpc('page.create', { title });
      created.push(page.id);
      await rpc('page.setProperty', { pageId: page.id, key: 'tags', value: 'dotyk', valueType: 'tags' });
      await rpc('bases.save', { rowPageId: page.id, property: 'status', value: status });
      await rpc('bases.save', { rowPageId: page.id, property: 'priorytet', value: priority });
    }
    await rpc('bases.save', {
      path: 'Dotyk.base',
      yaml: [
        'filters:',
        '  and:',
        '    - file.hasTag("dotyk")',
        'views:',
        '  - type: table',
        '    name: Tabela',
        '    order:',
        '      - file.name',
        '      - note.status',
        '      - note.priorytet',
        '',
      ].join('\n'),
    });
    return created;
  });

  await navigateViaChrome(page, true, {
    id: 'bases',
    label: 'Bazy',
    viewTestId: 'bases-view',
    mobileVia: 'drawer',
  });
  const basesView = page.getByTestId('bases-view');
  await basesView.locator('select.bases-select').selectOption('Dotyk.base');
  const grid = basesView.getByRole('grid');
  await expect(grid).toBeVisible();
  await basesView.getByTestId('base-sort-select').selectOption('0');
  await expect(grid.locator('tbody tr[data-testid^="base-table-row-"]')).toHaveCount(3);

  const cellAt = (row, col) => grid.locator(`[data-grid-row="${row}"][data-grid-col="${col}"]`);
  const selected = grid.locator('[role="gridcell"][aria-selected="true"]');
  const bar = page.getByTestId('base-grid-bar');
  const rowTexts = async () =>
    grid.locator('tbody tr[data-testid^="base-table-row-"]').evaluateAll((trs) =>
      trs.map((tr) => Array.from(tr.querySelectorAll('td')).map((td) => td.textContent.trim())),
    );
  const original = [
    ['Dotyk A', 'W trakcie', 'Wysoki'],
    ['Dotyk B', 'Gotowe', 'Średni'],
    ['Dotyk C', 'Wstrzymane — żółć', 'Niski'],
  ];
  expect(await rowTexts()).toEqual(original);
  const centerOf = async (locator) => {
    const box = await locator.boundingBox();
    expect(box).not.toBeNull();
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  };
  const readNote = (id) =>
    page.evaluate(async (pageId) => {
      const res = JSON.parse(
        await window.__BRULION_WASM__.rpc('page.read', JSON.stringify({ pageId })),
      );
      return res.content;
    }, id);
  const pickRange = async (from, to) => {
    await scrollCenter(grid);
    await pointerDragBetween(page, true, await centerOf(cellAt(...from)), await centerOf(cellAt(...to)));
  };

  // A quick swipe is a scroll: nothing is selected and no bar comes.
  const swipeFrom = await centerOf(cellAt(1, 1));
  const cdp = await page.context().newCDPSession(page);
  try {
    await cdp.send('Input.dispatchTouchEvent', {
      type: 'touchStart',
      touchPoints: [{ x: swipeFrom.x, y: swipeFrom.y, radiusX: 6, radiusY: 6, force: 1, id: 3 }],
    });
    await page.waitForTimeout(40);
    await cdp.send('Input.dispatchTouchEvent', {
      type: 'touchMove',
      touchPoints: [{ x: swipeFrom.x, y: swipeFrom.y - 40, radiusX: 6, radiusY: 6, force: 1, id: 3 }],
    });
    await page.waitForTimeout(420);
    await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  } finally {
    await cdp.detach();
  }
  await expect(bar).toHaveCount(0);
  await expect(grid.getByTestId('base-grid-handle-start')).toHaveCount(0);

  // A long press on Status of A, dragged to Priority of B: a 2 × 2 range with its handles and
  // the bar at the top of the phone's screen; the release opens no editor.
  await pickRange([0, 1], [1, 2]);
  await expect(selected).toHaveCount(4);
  await expect(bar).toBeVisible();
  await expect(page.getByTestId('base-grid-bar-count')).toHaveText('Zaznaczono: 4');
  await expect(cellAt(0, 1).getByTestId('base-grid-handle-start')).toBeVisible();
  await expect(cellAt(1, 2).getByTestId('base-grid-handle-end')).toBeVisible();
  await expect(grid.getByTestId('base-cell-input')).toHaveCount(0);
  const barBox = await bar.boundingBox();
  expect(barBox.y).toBeLessThan(page.viewportSize().height / 2);

  // The end handle answers the finger at once: dragged down a row, the range takes all three.
  const endHandle = await centerOf(cellAt(1, 2).getByTestId('base-grid-handle-end'));
  await pointerDragBetween(page, true, endHandle, await centerOf(cellAt(2, 2)), { holdMs: 60 });
  await expect(selected).toHaveCount(6);
  await expect(page.getByTestId('base-grid-bar-count')).toHaveText('Zaznaczono: 6');

  // Copy puts the range on the clipboard as tab-separated text.
  await page.getByTestId('base-grid-bar-copy').tap();
  await expect
    .poll(() => page.evaluate(() => navigator.clipboard.readText()))
    .toBe('W trakcie\tWysoki\nGotowe\tŚredni\nWstrzymane — żółć\tNiski');

  // Clear empties the six cells in one step, and the toast's Undo brings all of them back.
  await page.getByTestId('base-grid-bar-clear').tap();
  await expect
    .poll(rowTexts)
    .toEqual([
      ['Dotyk A', '—', '—'],
      ['Dotyk B', '—', '—'],
      ['Dotyk C', '—', '—'],
    ]);
  await expect.poll(() => readNote(ids[1])).not.toContain('Gotowe');
  const undo = page.locator('.b-toast-stack button', { hasText: 'Cofnij' }).last();
  await expect(undo).toBeVisible();
  await undo.tap();
  await expect.poll(rowTexts).toEqual(original);
  await expect.poll(() => readNote(ids[1])).toContain('Gotowe');

  // Paste from the bar writes the clipboard's block from the range's top-left cell.
  await page.evaluate(() => navigator.clipboard.writeText('Nowy\tPilny\r\nŚwieży\tŻaden\r\n'));
  await pickRange([0, 1], [1, 2]);
  await expect(bar).toBeVisible();
  await page.getByTestId('base-grid-bar-paste').tap();
  await expect
    .poll(rowTexts)
    .toEqual([
      ['Dotyk A', 'Nowy', 'Pilny'],
      ['Dotyk B', 'Świeży', 'Żaden'],
      ['Dotyk C', 'Wstrzymane — żółć', 'Niski'],
    ]);
  await expect.poll(() => readNote(ids[0])).toContain('Pilny');

  // Done ends the selection: the bar and the handles go.
  await page.getByTestId('base-grid-bar-done').tap();
  await expect(bar).toHaveCount(0);
  await expect(grid.getByTestId('base-grid-handle-start')).toHaveCount(0);

  // A quick tap still edits the cell.
  await cellAt(2, 1).locator('button').tap();
  await expect(grid.getByTestId('base-cell-input')).toHaveValue('Wstrzymane — żółć');

  errors.assertClean();
});

async function pointerDragBetween(page, isMobile, fromPoint, toPoint, { holdMs = 420 } = {}) {
  if (isMobile) {
    const cdp = await page.context().newCDPSession(page);
    try {
      await cdp.send('Input.dispatchTouchEvent', {
        type: 'touchStart',
        touchPoints: [{ x: fromPoint.x, y: fromPoint.y, radiusX: 6, radiusY: 6, force: 1, id: 1 }],
      });
      await page.waitForTimeout(holdMs);
      const steps = 10;
      for (let i = 1; i <= steps; i += 1) {
        const ratio = i / steps;
        const x = fromPoint.x + (toPoint.x - fromPoint.x) * ratio;
        const y = fromPoint.y + (toPoint.y - fromPoint.y) * ratio;
        await cdp.send('Input.dispatchTouchEvent', {
          type: 'touchMove',
          touchPoints: [{ x, y, radiusX: 6, radiusY: 6, force: 1, id: 1 }],
        });
        await page.waitForTimeout(18);
      }
      await cdp.send('Input.dispatchTouchEvent', {
        type: 'touchEnd',
        touchPoints: [],
      });
    } finally {
      await cdp.detach();
    }
    return;
  }

  await page.mouse.move(fromPoint.x, fromPoint.y);
  await page.mouse.down();
  await page.mouse.move(toPoint.x, toPoint.y, { steps: 10 });
  await page.mouse.up();
}

test('Pointer Events drag-and-drop works on Bases board, Bases calendar, and Calendar Month/Week views (mouse + mobile touch long-press + Undo)', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // Seed Polish notes, a .base with Board + Calendar views, and Calendar tasks in the current month/week.
  const seeded = await page.evaluate(async () => {
    const rpc = async (method, params) =>
      JSON.parse(await window.__BRULION_WASM__.rpc(method, JSON.stringify(params)));
    const pad2 = (n) => String(n).padStart(2, '0');
    const calCheck = await rpc('calendar.range', {
      start: '2020-01-01',
      end: '2020-01-02',
    });
    const todayIso = calCheck.today;
    const [year, month, day] = todayIso.split('-').map(Number);
    const monthPrefix = `${year}-${pad2(month)}`;
    const baseDayA = `${monthPrefix}-10`;
    const baseDayB = `${monthPrefix}-12`;
    const baseTargetDay = `${monthPrefix}-14`;
    const monthTaskFrom = `${monthPrefix}-${pad2(day <= 15 ? 10 : 12)}`;
    const monthTaskTo = `${monthPrefix}-${pad2(day <= 15 ? 12 : 14)}`;

    const noteA = await rpc('page.create', { title: 'Zażółć gęślą jaźń' });
    await rpc('page.setProperty', { pageId: noteA.id, key: 'tags', value: 'dndbaza', valueType: 'tags' });
    await rpc('bases.save', { rowPageId: noteA.id, property: 'status', value: 'Do zrobienia' });
    await rpc('bases.save', {
      rowPageId: noteA.id,
      property: 'termin',
      value: `${baseDayA} 14:30`,
      valueType: 'datetime',
    });

    const noteB = await rpc('page.create', { title: 'Łódź podwodna' });
    await rpc('page.setProperty', { pageId: noteB.id, key: 'tags', value: 'dndbaza', valueType: 'tags' });
    await rpc('bases.save', { rowPageId: noteB.id, property: 'status', value: 'W trakcie' });
    await rpc('bases.save', {
      rowPageId: noteB.id,
      property: 'termin',
      value: baseDayB,
      valueType: 'date',
    });

    await rpc('bases.save', {
      path: 'TablicaDnd.base',
      yaml: [
        'filters:',
        '  and:',
        '    - file.hasTag("dndbaza")',
        'views:',
        '  - type: kanban',
        '    name: Tablica',
        '    groupBy: status',
        '    groupOrder:',
        '      - Do zrobienia',
        '      - W trakcie',
        '    order:',
        '      - file.name',
        '      - note.status',
        '      - note.termin',
        '  - type: calendar',
        '    name: Kalendarz',
        '    groupBy: termin',
        '    order:',
        '      - file.name',
        '      - note.termin',
        '      - note.status',
        '',
      ].join('\n'),
    });

    await rpc('tasks.add', {
      text: 'Raport żółć i ćma',
      due: monthTaskFrom,
      journalDate: monthTaskFrom,
    });
    await rpc('tasks.add', {
      text: 'Tygodniowy przegląd łąki',
      due: todayIso,
      reminder: `${todayIso} 10:00`,
      journalDate: todayIso,
    });

    return {
      noteAId: noteA.id,
      todayIso,
      baseDayA,
      baseTargetDay,
      monthTaskFrom,
      monthTaskTo,
    };
  });

  // 1. Navigate to Bases and select TablicaDnd.base
  await navigateViaChrome(page, isMobile, {
    id: 'bases',
    label: 'Bazy',
    viewTestId: 'bases-view',
    mobileVia: 'drawer',
  });
  const basesView = page.getByTestId('bases-view');
  await basesView.locator('select.bases-select').selectOption('TablicaDnd.base');
  await expect(basesView.getByTestId('base-board-view')).toBeVisible();

  const colTodo = basesView.getByTestId('base-board-col-Do zrobienia');
  const colDoing = basesView.getByTestId('base-board-col-W trakcie');
  const cardA = basesView.getByTestId(`base-board-card-${seeded.noteAId}`);
  await expect(cardA).toBeVisible();
  await expect(cardA).not.toHaveAttribute('draggable', 'true');

  // Mobile: verify quick touch scroll (> 15px before 350ms) cancels long-press without lifting card.
  if (isMobile) {
    const boxA = await cardA.boundingBox();
    expect(boxA).not.toBeNull();
    const cdp = await page.context().newCDPSession(page);
    try {
      await cdp.send('Input.dispatchTouchEvent', {
        type: 'touchStart',
        touchPoints: [{ x: boxA.x + 30, y: boxA.y + 20, radiusX: 6, radiusY: 6, force: 1, id: 2 }],
      });
      await page.waitForTimeout(40);
      await cdp.send('Input.dispatchTouchEvent', {
        type: 'touchMove',
        touchPoints: [{ x: boxA.x + 30, y: boxA.y + 52, radiusX: 6, radiusY: 6, force: 1, id: 2 }],
      });
      await page.waitForTimeout(380);
      await expect(page.getByTestId('pointer-drag-ghost')).toHaveCount(0);
      await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    } finally {
      await cdp.detach();
    }
    await expect(colTodo.getByTestId(`base-board-card-${seeded.noteAId}`)).toBeVisible();
  }

  // Drag card A from "Do zrobienia" to "W trakcie"
  await scrollCenter(cardA);
  const boardBox = await basesView.getByTestId('base-board-view').boundingBox();
  const cardABox = await cardA.boundingBox();
  const colDoingBox = await colDoing.boundingBox();
  const vp = page.viewportSize();
  expect(boardBox && cardABox && colDoingBox && vp).toBeTruthy();

  const maxVisibleBoardX = Math.min(boardBox.x + boardBox.width - 12, vp.width - 12);
  const fromBoard = { x: cardABox.x + cardABox.width / 2, y: cardABox.y + Math.min(28, cardABox.height / 2) };
  const toBoard = {
    x: Math.max(colDoingBox.x + 12, Math.min(colDoingBox.x + colDoingBox.width / 2, maxVisibleBoardX)),
    y: Math.max(boardBox.y + 16, Math.min(colDoingBox.y + 80, vp.height - 80)),
  };
  await pointerDragBetween(page, isMobile, fromBoard, toBoard);

  await expect(colDoing.getByTestId(`base-board-card-${seeded.noteAId}`)).toBeVisible();

  // Undo restores card A back to "Do zrobienia"
  const undoBtn1 = page.locator('.b-toast-stack button', { hasText: 'Cofnij' }).last();
  await expect(undoBtn1).toBeVisible();
  await undoBtn1.click();
  await expect(colTodo.getByTestId(`base-board-card-${seeded.noteAId}`)).toBeVisible();

  // 2. Switch to Bases Calendar view and drag item from day 10 to day 14 (preserving 14:30 time)
  await basesView.getByTestId('base-view-tab-calendar').click();
  await expect(basesView.getByTestId('base-calendar-view')).toBeVisible();

  const calItemA = basesView.getByTestId(`base-cal-item-${seeded.noteAId}`);
  const targetCalDay = basesView.getByTestId(`base-cal-day-${seeded.baseTargetDay}`);
  await scrollCenter(calItemA);
  const calItemBox = await calItemA.boundingBox();
  const targetCalDayBox = await targetCalDay.boundingBox();
  expect(calItemBox && targetCalDayBox).toBeTruthy();

  await pointerDragBetween(
    page,
    isMobile,
    { x: calItemBox.x + calItemBox.width / 2, y: calItemBox.y + calItemBox.height / 2 },
    { x: targetCalDayBox.x + targetCalDayBox.width / 2, y: targetCalDayBox.y + targetCalDayBox.height / 2 },
  );

  await expect(targetCalDay.getByTestId(`base-cal-item-${seeded.noteAId}`)).toBeVisible();
  const savedAfterCalDrag = await page.evaluate(async (id) => {
    const res = JSON.parse(await window.__BRULION_WASM__.rpc('page.read', JSON.stringify({ pageId: id })));
    return res.content;
  }, seeded.noteAId);
  expect(savedAfterCalDrag).toContain(`${seeded.baseTargetDay}`);
  expect(savedAfterCalDrag).toContain('14:30');

  // Undo Bases calendar reschedule
  const undoBtn2 = page.locator('.b-toast-stack button', { hasText: 'Cofnij' }).last();
  await expect(undoBtn2).toBeVisible();
  await undoBtn2.click();
  await expect(
    basesView.getByTestId(`base-cal-day-${seeded.baseDayA}`).getByTestId(`base-cal-item-${seeded.noteAId}`),
  ).toBeVisible();

  // 3. Navigate to Calendar view: Month grid drag-to-reschedule + Undo
  await navigateViaChrome(page, isMobile, {
    id: 'calendar',
    label: 'Kalendarz',
    viewTestId: 'calendar-view',
    mobileVia: 'drawer',
  });
  const calView = page.getByTestId('calendar-view');
  const monthGrid = calView.getByTestId('calendar-grid');
  await expect(monthGrid).toBeVisible();

  const fromCell = monthGrid.locator(`.calendar-cell[data-date="${seeded.monthTaskFrom}"]`);
  const toCell = monthGrid.locator(`.calendar-cell[data-date="${seeded.monthTaskTo}"]`);
  await fromCell.click();

  const sourceMonthLocator = isMobile
    ? calView.getByTestId('calendar-day-panel').locator('button.sheet-row', { hasText: 'Raport żółć i ćma' })
    : fromCell.locator('.calendar-pill', { hasText: 'Raport żółć i ćma' });
  await expect(sourceMonthLocator).toBeVisible();

  await monthGrid.evaluate((el) => el.scrollIntoView({ block: 'start' }));
  const srcMonthBox = await sourceMonthLocator.boundingBox();
  const dstMonthBox = await toCell.boundingBox();
  expect(srcMonthBox && dstMonthBox).toBeTruthy();

  await pointerDragBetween(
    page,
    isMobile,
    { x: srcMonthBox.x + srcMonthBox.width / 2, y: srcMonthBox.y + srcMonthBox.height / 2 },
    { x: dstMonthBox.x + dstMonthBox.width / 2, y: dstMonthBox.y + dstMonthBox.height / 2 },
  );

  // Verify the task moved to the destination day in real WASM calendar.range
  await expect
    .poll(async () =>
      page.evaluate(
        async ({ date }) => {
          const res = JSON.parse(
            await window.__BRULION_WASM__.rpc('calendar.range', JSON.stringify({ start: date, end: date })),
          );
          return res.items.some((it) => it.title.includes('Raport żółć i ćma'));
        },
        { date: seeded.monthTaskTo },
      ),
    )
    .toBe(true);

  // Undo restores the task back to monthTaskFrom
  const undoBtn3 = page.locator('.b-toast-stack button', { hasText: 'Cofnij' }).last();
  await expect(undoBtn3).toBeVisible();
  await undoBtn3.click();
  await expect
    .poll(async () =>
      page.evaluate(
        async ({ date }) => {
          const res = JSON.parse(
            await window.__BRULION_WASM__.rpc('calendar.range', JSON.stringify({ start: date, end: date })),
          );
          return res.items.some((it) => it.title.includes('Raport żółć i ćma'));
        },
        { date: seeded.monthTaskFrom },
      ),
    )
    .toBe(true);

  // 4. Calendar Week grid drag-to-reschedule across day columns + Undo
  await calView.getByTestId('calendar-today-btn').click();
  await calView.getByRole('tab', { name: 'Tydzień' }).click();
  const weekGrid = calView.getByTestId('calendar-week-grid');
  await expect(weekGrid).toBeVisible();

  const weekEntry = weekGrid.locator('[data-dnd-draggable="true"]', { hasText: 'Tygodniowy przegląd łąki' }).first();
  await expect(weekEntry).toBeVisible();

  // Pick a visible neighbor column different from todayIso.
  const targetWeekDay = await weekGrid.evaluate((root, today) => {
    const cols = Array.from(root.querySelectorAll('.calendar-timeline__col[data-dnd-week-day]'));
    const other = cols.find((c) => c.getAttribute('data-dnd-week-day') !== today);
    return other?.getAttribute('data-dnd-week-day') ?? null;
  }, seeded.todayIso);
  expect(targetWeekDay).toBeTruthy();

  const targetWeekCol = weekGrid.locator(`.calendar-timeline__col[data-dnd-week-day="${targetWeekDay}"]`);
  await scrollCenter(weekEntry);
  const weekEntryBox = await weekEntry.boundingBox();
  const targetWeekColBox = await targetWeekCol.boundingBox();
  expect(weekEntryBox && targetWeekColBox).toBeTruthy();

  await pointerDragBetween(
    page,
    isMobile,
    { x: weekEntryBox.x + weekEntryBox.width / 2, y: weekEntryBox.y + weekEntryBox.height / 2 },
    { x: targetWeekColBox.x + targetWeekColBox.width / 2, y: weekEntryBox.y + weekEntryBox.height / 2 },
  );

  await expect
    .poll(async () =>
      page.evaluate(
        async ({ date }) => {
          const res = JSON.parse(
            await window.__BRULION_WASM__.rpc('calendar.range', JSON.stringify({ start: date, end: date })),
          );
          return res.items.some((it) => it.title.includes('Tygodniowy przegląd łąki'));
        },
        { date: targetWeekDay },
      ),
    )
    .toBe(true);

  const undoBtn4 = page.locator('.b-toast-stack button', { hasText: 'Cofnij' }).last();
  await expect(undoBtn4).toBeVisible();
  await undoBtn4.click();
  await expect
    .poll(async () =>
      page.evaluate(
        async ({ date }) => {
          const res = JSON.parse(
            await window.__BRULION_WASM__.rpc('calendar.range', JSON.stringify({ start: date, end: date })),
          );
          return res.items.some((it) => it.title.includes('Tygodniowy przegląd łąki'));
        },
        { date: seeded.todayIso },
      ),
    )
    .toBe(true);

  if (isMobile) {
    const metrics = await page.evaluate(() => ({
      docScrollWidth: document.documentElement.scrollWidth,
      innerWidth: window.innerWidth,
    }));
    expect(metrics.docScrollWidth).toBeLessThanOrEqual(metrics.innerWidth + 1);
  }

  errors.assertClean();
});
