// SPDX-License-Identifier: MIT
// Browser WASM E2E regression suite (PR1–PR7, unresolved wikilink creation, board auto-save,
// table cell click stability, and deep audit regressions).
import { test, expect } from '@playwright/test';
import { join } from 'node:path';
import {
  CORE_DESTINATIONS,
  attachErrorCollectors,
  escapeRegExp,
  navigateViaChrome,
  persistedSnapshotFile,
  scrollCenter,
  startWasmSiteServer,
  vaultFileBytes,
  waitForRailWidthStable,
  waitForWasmAppBoot,
  wasmRpc,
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

test('PR1 regressions: Source mode auto-save on mode switch (B1), Import/Export clean load (B2), visible switch tracks in Light theme (M7)', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // B1: Open an existing page via All Pages, edit in Source mode with Polish diacritics,
  //     and switch directly to Outline & Reading without clicking Save.
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  const allPagesView = page.getByTestId('all-pages-view');
  const firstPageBtn = allPagesView.getByRole('listbox').getByRole('button').first();
  await expect(firstPageBtn).toBeVisible();
  await firstPageBtn.click();

  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();

  const switchPageMode = async (label) => {
    if (isMobile) {
      await pageView.getByTestId('page-mobile-actions-btn').click();
      const menu = page.getByTestId('page-mobile-menu');
      await expect(menu).toBeVisible();
      await menu.getByRole('tab', { name: label, exact: true }).click();
      return;
    }
    const tab = pageView.getByRole('tab', { name: label, exact: true }).first();
    await scrollCenter(tab);
    await tab.click();
  };

  await switchPageMode('Źródło');
  const sourceTextarea = pageView.locator('textarea.page-source-editor');
  await expect(sourceTextarea).toBeVisible();

  const markerOutline = 'Zażółć gęślą jaźń — autozapis konspekt';
  const markerReading = 'Druga linia ąćęłńóśźż — czytanie';
  await sourceTextarea.fill(`- ${markerOutline}`);
  // Switch directly to Outline WITHOUT clicking Save
  await switchPageMode('Konspekt');
  await expect(pageView).toContainText(markerOutline);

  // Switch back to Source, append another line, switch directly to Reading WITHOUT clicking Save
  await switchPageMode('Źródło');
  await expect(sourceTextarea).toBeVisible();
  await sourceTextarea.fill(`- ${markerOutline}\n- ${markerReading}`);
  await switchPageMode('Czytanie');
  await expect(page.getByTestId('page-reading-view')).toContainText(markerReading);

  // B2: Open Settings -> Import / export and verify no uncaught pageerror (`Unknown export format`)
  const settingsDest = CORE_DESTINATIONS.find((d) => d.id === 'settings');
  await navigateViaChrome(page, isMobile, settingsDest);
  const settingsView = page.getByTestId('settings-view');

  const ioNavBtn = settingsView.getByTestId('settings-nav-io');
  await scrollCenter(ioNavBtn);
  await ioNavBtn.click();
  await expect(settingsView.getByTestId('settings-content-pane')).toBeVisible();
  await expect(settingsView.getByTestId('settings-io-section')).toBeVisible();
  await expect
    .poll(async () => settingsView.getByTestId('io-importer-select').locator('option').count())
    .toBeGreaterThan(0);

  // M7: Switch to Light theme (Papier 2), open Editor settings, and verify .b-switch__track is visible
  if (isMobile) {
    await page.getByTestId('mobile-back-btn').click();
  }
  const appearanceNavBtn = settingsView.getByTestId('settings-nav-appearance');
  await scrollCenter(appearanceNavBtn);
  await appearanceNavBtn.click();
  const lightThemeRadio = settingsView.getByRole('radio', { name: 'Jasny', exact: true });
  await scrollCenter(lightThemeRadio);
  await lightThemeRadio.click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');

  if (isMobile) {
    await page.getByTestId('mobile-back-btn').click();
  }
  const editorNavBtn = settingsView.getByTestId('settings-nav-editor');
  await scrollCenter(editorNavBtn);
  await editorNavBtn.click();

  const tracks = settingsView.locator('.b-switch .b-switch__track');
  await expect(tracks.first()).toBeVisible();
  const trackMetrics = await tracks.first().evaluate((el) => {
    const rect = el.getBoundingClientRect();
    const cs = getComputedStyle(el);
    return {
      width: Math.round(rect.width),
      height: Math.round(rect.height),
      bg: cs.backgroundColor,
    };
  });
  expect(trackMetrics.width).toBeGreaterThanOrEqual(30);
  expect(trackMetrics.height).toBeGreaterThanOrEqual(16);
  expect(trackMetrics.bg).not.toBe('rgba(0, 0, 0, 0)');
  expect(trackMetrics.bg).not.toBe('rgb(255, 255, 255)');

  errors.assertClean();
});

test('PR2 regressions: query blocks render (M4), Calendar refreshes on new task (M8), Extensions Live View renders (M11), empty vault resets state (M1)', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // M8: Add a new task due today in Tasks and verify Calendar reflects it immediately.
  const newTaskTitle = 'Raport kwartalny ąćęłńóśźż';
  await navigateViaChrome(page, isMobile, CORE_DESTINATIONS[0]);
  const tasksView = page.getByTestId('tasks-view');
  const taskInput = tasksView.locator('form.task-add-bar input[type="text"]');
  await taskInput.fill(newTaskTitle);
  await taskInput.press('Enter');
  await expect(tasksView).toContainText(newTaskTitle);

  const calendarDest = CORE_DESTINATIONS.find((d) => d.id === 'calendar');
  await navigateViaChrome(page, isMobile, calendarDest);
  const calendarView = page.getByTestId('calendar-view');
  await expect(calendarView).toContainText(newTaskTitle);

  // M4: Embedded ```query block renders results in Outline mode instead of hanging on "Renderowanie…".
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  const allPagesView = page.getByTestId('all-pages-view');
  await allPagesView.getByRole('listbox').getByRole('button').first().click();

  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();
  const switchPageMode = async (label) => {
    if (isMobile) {
      await pageView.getByTestId('page-mobile-actions-btn').click();
      const menu = page.getByTestId('page-mobile-menu');
      await expect(menu).toBeVisible();
      await menu.getByRole('tab', { name: label, exact: true }).click();
      return;
    }
    const tab = pageView.getByRole('tab', { name: label, exact: true }).first();
    await scrollCenter(tab);
    await tab.click();
  };

  await switchPageMode('Źródło');
  const sourceTextarea = pageView.locator('textarea.page-source-editor');
  await sourceTextarea.fill('```query\ntype:tasks status:open\n```');
  await switchPageMode('Konspekt');
  await expect(pageView).toContainText(newTaskTitle);
  await expect(pageView).not.toContainText('Renderowanie…');

  // M11: Extensions -> Live View renders visible UI nodes for built-in WASM plugins (not blank).
  const extensionsDest = CORE_DESTINATIONS.find((d) => d.id === 'extensions');
  if (!isMobile) {
    // Hover rail first so layout stabilizes before clicking lower destination (M2 fixed separately).
    const rail = page.getByTestId('desktop-rail');
    await rail.hover();
    await expect(rail).toHaveAttribute('data-expanded', 'true');
    await waitForRailWidthStable(rail, (w) => w >= 160);
  }
  await navigateViaChrome(page, isMobile, extensionsDest);
  const extView = page.getByTestId('extensions-view');
  const liveTab = extView.getByRole('tab', { name: 'Widok na żywo', exact: true });
  await scrollCenter(liveTab);
  await liveTab.click();
  await expect(extView.locator('.ext-live-surface, .ext-view-renderer').first()).toBeVisible();
  const liveTextLen = await extView
    .locator('.ext-live-surface, .ext-view-renderer')
    .first()
    .evaluate((el) => (el.innerText || '').trim().length);
  expect(liveTextLen).toBeGreaterThan(15);

  // M1: Creating a new empty notebook clears previous notebook's tasks, day plan, and notification count.
  if (isMobile) {
    const appbar = page.getByTestId('mobile-appbar');
    const directMenuBtn = appbar.getByRole('button', { name: 'Otwórz menu nawigacji' });
    if ((await directMenuBtn.count()) > 0) {
      await directMenuBtn.click();
    } else {
      await appbar.getByTestId('mobile-overflow-btn').click();
      await page
        .getByTestId('mobile-overflow-menu')
        .getByRole('menuitem', { name: 'Otwórz menu nawigacji' })
        .click();
    }
    const drawer = page.getByTestId('mobile-drawer');
    await expect(drawer).toBeVisible();
    await drawer.getByTestId('mobile-vault-btn').click();
  } else {
    await page.getByTestId('rail-vault-btn').click();
  }
  const switcher = page.getByTestId('vault-switcher-modal');
  await expect(switcher).toBeVisible();
  const nameInput = switcher.getByLabel('Nazwa brulionu');
  await scrollCenter(nameInput);
  await nameInput.fill('Pusty Brulion ąćęłńóśźż');
  const createBtn = switcher.getByTestId('vault-create-form').locator('button[type="submit"]');
  await scrollCenter(createBtn);
  await createBtn.click();
  await expect(switcher).toHaveCount(0);

  const emptyJournal = page.getByTestId('journal-view');
  await expect(emptyJournal).toBeVisible();
  await expect(emptyJournal).not.toContainText(newTaskTitle);
  await expect(emptyJournal).not.toContainText('18:00');

  errors.assertClean();
});

test('PR3 regressions: Reading mode rich blocks (M3), core keyboard shortcuts (M9), and folders + PageTree move (M10)', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // M3: Open a page, fill rich Markdown (callout, table, fenced code, query, doing task),
  //     and verify Reading mode renders every construct cleanly (no raw fences/pipes/[!note]).
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  await page.getByTestId('all-pages-view').getByRole('listbox').getByRole('button').first().click();

  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();
  const switchPageMode = async (label) => {
    if (isMobile) {
      await pageView.getByTestId('page-mobile-actions-btn').click();
      const menu = page.getByTestId('page-mobile-menu');
      await expect(menu).toBeVisible();
      await menu.getByRole('tab', { name: label, exact: true }).click();
      return;
    }
    const tab = pageView.getByRole('tab', { name: label, exact: true }).first();
    await scrollCenter(tab);
    await tab.click();
  };

  await switchPageMode('Źródło');
  const richMd = [
    '> [!note] Ważna uwaga',
    '> Treść calloutu ąćęłńóśźż',
    '',
    '| Produkt | Cena |',
    '|---|---:|',
    '| **Chleb** | 12 |',
    '',
    '```typescript',
    'const wynik = 42;',
    '```',
    '',
    '```query',
    'type:tasks status:open',
    '```',
    '',
    '- [/] Zadanie w trakcie ąćęłńóśźż',
  ].join('\n');
  await pageView.locator('textarea.page-source-editor').fill(richMd);
  await switchPageMode('Czytanie');

  const readingView = page.getByTestId('page-reading-view');
  await expect(readingView).toBeVisible();
  await expect(readingView.locator('.ofm-callout')).toContainText('Ważna uwaga');
  await expect(readingView.locator('.ofm-callout')).toContainText('Treść calloutu ąćęłńóśźż');
  await expect(readingView).not.toContainText('[!note]');
  await expect(readingView.locator('table')).toContainText('Chleb');
  await expect(readingView).not.toContainText('|---|---:|');
  await expect(readingView.locator('pre, code').filter({ hasText: 'const wynik = 42;' }).first()).toBeVisible();
  await expect(readingView).not.toContainText('```typescript');
  await expect(readingView).not.toContainText('```query');
  await expect(readingView).toContainText('Zadanie w trakcie ąćęłńóśźż');

  if (!isMobile) {
    // M9: Verify Ctrl+E, Ctrl+/, Ctrl+,, and Ctrl+N with immediate title focus & selection.
    await page.keyboard.press('Control+e');
    await expect(pageView.locator('textarea.page-source-editor')).toBeVisible();
    await page.keyboard.press('Control+e');
    await expect(pageView.locator('textarea.page-source-editor')).toHaveCount(0);

    await page.keyboard.press('Control+/');
    await expect(page.getByTestId('shortcuts-modal')).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('shortcuts-modal')).toHaveCount(0);

    await page.keyboard.press('Control+,');
    await expect(page.getByTestId('settings-view')).toBeVisible();

    await page.keyboard.press('Control+n');
    await expect(page.getByTestId('page-view')).toBeVisible();
    await expect
      .poll(async () => page.evaluate(() => document.activeElement?.tagName))
      .toBe('INPUT');
    await page.keyboard.type('Notatka ze skrótu ąćęłńóśźż');
    await page.keyboard.press('Enter');
    await expect(page.getByTestId('page-tree')).toContainText('Notatka ze skrótu ąćęłńóśźż');

    // M10: Create a folder via PageTree button and move the newly created page into it via right-click context menu.
    const pageTree = page.getByTestId('page-tree');
    await pageTree.getByTestId('pagetree-new-folder-btn').click();
    const createModal = page.getByTestId('folder-create-modal');
    await expect(createModal).toBeVisible();
    await createModal.getByTestId('folder-name-input').fill('Projekty ąćęłńóśźż');
    await createModal.getByTestId('folder-modal-submit').click();
    await expect(createModal).toHaveCount(0);
    await expect(pageTree).toContainText('Projekty ąćęłńóśźż');

    const pageRowBtn = pageTree.getByRole('button', { name: /Notatka ze skrótu ąćęłńóśźż/ }).first();
    await scrollCenter(pageRowBtn);
    await pageRowBtn.click({ button: 'right' });
    const ctxMenu = page.getByTestId('pagetree-context-menu');
    await expect(ctxMenu).toBeVisible();
    await ctxMenu.getByTestId('pagetree-ctx-move').click();

    const moveModal = page.getByTestId('page-move-modal');
    await expect(moveModal).toBeVisible();
    await moveModal
      .getByTestId('page-move-folder-list')
      .getByRole('option', { name: /Projekty ąćęłńóśźż/ })
      .click();
    await moveModal.getByTestId('folder-modal-submit').click();
    await expect(moveModal).toHaveCount(0);
    await expect(pageTree).toContainText('Notatka ze skrótu ąćęłńóśźż');
  }

  errors.assertClean();
});

test('PR4 regressions: Rail hover 0px shift (M2), Sketch toolbar non-overlapping (M5), Phone block edit wraps (M12), TabStrip scrolls active tab (M13), Phone drawer has Bases (M14)', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  if (!isMobile) {
    // M2: Hovering Desktop Rail causes 0px vertical shift on lower destinations.
    const rail = page.getByTestId('desktop-rail');
    await page.mouse.move(640, 400);
    await expect(rail).toHaveAttribute('data-expanded', 'false');
    await waitForRailWidthStable(rail, (w) => w <= 80);
    const searchBtn = rail.getByRole('button', { name: 'Szukaj', exact: true });
    const extBtn = rail.getByRole('button', { name: 'Rozszerzenia', exact: true });
    const beforeSearchY = (await searchBtn.boundingBox()).y;
    const beforeExtY = (await extBtn.boundingBox()).y;

    await rail.hover();
    await expect(rail).toHaveAttribute('data-expanded', 'true');
    await waitForRailWidthStable(rail, (w) => w >= 160);
    const afterSearchY = (await searchBtn.boundingBox()).y;
    const afterExtY = (await extBtn.boundingBox()).y;
    expect(Math.abs(afterSearchY - beforeSearchY)).toBeLessThanOrEqual(1);
    expect(Math.abs(afterExtY - beforeExtY)).toBeLessThanOrEqual(1);

    // M13: Open 6 destinations to overflow TabStrip; active tab stays visible inside scroller and never overlaps tools.
    for (const label of ['Kalendarz', 'Zadania', 'Nawyki', 'Fiszki', 'Siłownia', 'Tablica']) {
      await rail.getByRole('button', { name: label, exact: true }).click();
    }
    await expect(page.getByTestId('canvas-view')).toBeVisible();
    await expect(async () => {
      const tabMetrics = await page.evaluate(() => {
        const strip = document.querySelector('[data-testid="tab-strip"]');
        const active = strip?.querySelector('.shell-tab--active');
        const tools = strip?.querySelector('.shell-tabs__tools');
        if (!strip || !active || !tools) return null;
        const a = active.getBoundingClientRect();
        const t = tools.getBoundingClientRect();
        return {
          activeRight: a.right,
          activeLeft: a.left,
          toolsLeft: t.left,
          stripLeft: strip.getBoundingClientRect().left,
        };
      });
      expect(tabMetrics).not.toBeNull();
      expect(tabMetrics.activeRight).toBeLessThanOrEqual(tabMetrics.toolsLeft + 1);
      expect(tabMetrics.activeLeft).toBeGreaterThanOrEqual(tabMetrics.stripLeft - 1);
    }).toPass({ timeout: 5_000 });
  } else {
    // M14: Phone navigation drawer includes Bases (`Bazy`) and opens bases-view.
    await page.getByTestId('mobile-avatar-btn').click();
    const drawer = page.getByTestId('mobile-drawer');
    await expect(drawer).toBeVisible();
    const basesBtn = drawer.locator('button.mobile-drawer__place').filter({ hasText: /^Bazy$/ }).first();
    await expect(basesBtn).toBeVisible();
    await basesBtn.click();
    await expect(page.getByTestId('bases-view')).toBeVisible();

    // M12: Tapping a wrapped multi-line block on Phone expands textarea height (> 1 line) instead of clipping to 1 line.
    const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
    await navigateViaChrome(page, isMobile, allPagesDest);
    await page.getByTestId('all-pages-view').getByRole('button', { name: /Witaj w Brulionie/ }).first().click();
    const pageView = page.getByTestId('page-view');
    await expect(pageView).toBeVisible();
    const longBlock = pageView.locator('.block-row').filter({ hasText: /przeglądarce|offline/i }).first();
    await scrollCenter(longBlock);
    await longBlock.click();
    const textarea = pageView.locator('textarea.block-input').first();
    await expect(textarea).toBeVisible();
    const box = await textarea.boundingBox();
    expect(box.height).toBeGreaterThan(42);
  }

  // M5: Canvas -> Sketch / drawing toolbar sits below header with zero vertical overlap, and zoom pill is within viewport.
  const canvasDest = CORE_DESTINATIONS.find((d) => d.id === 'canvas');
  await navigateViaChrome(page, isMobile, canvasDest);
  const canvasView = page.getByTestId('canvas-view');
  const sketchTab = canvasView.getByRole('tab', { name: /Szkic|Sketch/i }).first();
  await scrollCenter(sketchTab);
  await sketchTab.click();
  await expect(sketchTab).toHaveAttribute('aria-selected', 'true');

  await expect(async () => {
    const sketchMetrics = await page.evaluate(() => {
      const view = document.querySelector('[data-testid="canvas-view"]');
      const title = view?.querySelector('.view-title');
      const toolbar = view?.querySelector('.drawing-board__toolbar, .ink-dock');
      const zoom = view?.querySelector('.ink-zoom');
      if (!title || !toolbar) return null;
      const tr = title.getBoundingClientRect();
      const tb = toolbar.getBoundingClientRect();
      const zr = zoom?.getBoundingClientRect();
      return {
        titleBottom: Math.round(tr.bottom),
        toolbarTop: Math.round(tb.top),
        zoomBottom: zr ? Math.round(zr.bottom) : null,
        vh: window.innerHeight,
        scrollWidth: document.documentElement.scrollWidth,
        vw: window.innerWidth,
      };
    });
    expect(sketchMetrics).not.toBeNull();
    expect(sketchMetrics.toolbarTop).toBeGreaterThanOrEqual(sketchMetrics.titleBottom - 2);
    if (sketchMetrics.zoomBottom !== null) {
      expect(sketchMetrics.zoomBottom).toBeLessThanOrEqual(sketchMetrics.vh);
    }
    if (isMobile) {
      expect(sketchMetrics.scrollWidth).toBeLessThanOrEqual(sketchMetrics.vw + 1);
    }
  }).toPass({ timeout: 5_000 });

  errors.assertClean();
});

test('PR5 regressions: spellcheck (m1), live language switch (m2), tags counts/highlight (m4), security lock (m5), toast dedup/dismiss (m6), MemFs date (m7), inspector links (m8), WASM backup download & snapshot (m14)', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // m7: All Pages seeded timestamps use current browser clock, never hardcoded 2026-10-14 / Oct 14.
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  const allPagesView = page.getByTestId('all-pages-view');
  await expect(allPagesView).toBeVisible();
  await expect(allPagesView).not.toContainText('2026-10-14');
  await expect(allPagesView).not.toContainText('14 paź');
  await expect(allPagesView).not.toContainText('Oct 14');

  // m1: Starter page has zero false-positive spellcheck underlines.
  await allPagesView.getByRole('button', { name: /Witaj w Brulionie/ }).first().click();
  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();
  await expect(pageView.locator('.block-row').first()).toBeVisible();
  await expect
    .poll(async () =>
      page.evaluate(() => {
        const cfg = JSON.parse(window.__BRULION_WASM__.rpc('spell.getConfig', '{}'));
        const blocks = Array.from(document.querySelectorAll('[data-testid="page-view"] .block-row'))
          .map((el) => (el.textContent || '').trim())
          .filter(Boolean);
        const totalMarks = blocks.reduce((sum, text) => {
          const res = JSON.parse(
            window.__BRULION_WASM__.rpc(
              'spell.check',
              JSON.stringify({ text, languages: cfg.languages || ['pl'] }),
            ),
          );
          return sum + (Array.isArray(res.marks) ? res.marks.length : 0);
        }, 0);
        return {
          hasBlocks: blocks.length > 0,
          totalMarks,
          badgeCount: document.querySelectorAll(
            '[data-testid="page-view"] [data-testid="page-spellcheck-count"]',
          ).length,
        };
      }),
    )
    .toEqual({ hasBlocks: true, totalMarks: 0, badgeCount: 0 });
  await expect(pageView.locator('[data-testid="page-spellcheck-count"]')).toHaveCount(0);

  // m8 (Desktop): Inspector clears page-specific Links when navigating away to Tasks.
  if (!isMobile) {
    const inspector = page.getByTestId('inspector');
    if (await inspector.isVisible()) {
      await inspector.getByRole('tab', { name: /Linki|Links/i }).click();
    }
    await navigateViaChrome(page, isMobile, CORE_DESTINATIONS[0]);
    if (await inspector.isVisible()) {
      await expect(inspector).not.toContainText('Witaj w Brulionie');
    }
  }

  // m4: Tags view parent count >= child count and highlighted <mark> matches selected tag cleanly.
  const tagsDest = CORE_DESTINATIONS.find((d) => d.id === 'tags');
  await navigateViaChrome(page, isMobile, tagsDest);
  const tagsView = page.getByTestId('tags-view');
  await expect(tagsView).toBeVisible();
  const parentCountText = await tagsView.getByTestId('tags-node-count-brulion').innerText();
  const childCountText = await tagsView.getByTestId('tags-node-count-brulion__wasm').innerText();
  expect(Number(parentCountText.trim())).toBeGreaterThanOrEqual(Number(childCountText.trim()));
  await tagsView.getByTestId('tags-node-brulion__wasm').click();
  const firstMark = tagsView.locator('.tg-snippet mark.tg-snippet__tag').first();
  await expect(firstMark).toBeVisible();
  await expect(firstMark).toContainText('#brulion/wasm');

  // m5: Settings -> Security shows PIN inactive and disables Lock now when no PIN is set.
  const settingsDest = CORE_DESTINATIONS.find((d) => d.id === 'settings');
  await navigateViaChrome(page, isMobile, settingsDest);
  const settingsView = page.getByTestId('settings-view');
  const secNav = settingsView.getByTestId('settings-nav-security');
  await scrollCenter(secNav);
  await secNav.click();
  const lockNowBtn = settingsView.getByTestId('settings-security-lock-now-btn');
  await expect(lockNowBtn).toBeVisible();
  await expect(lockNowBtn).toBeDisabled();

  // m6 + m14: Settings -> Backups creates a backup with 1 deduplicated toast that auto-dismisses,
  //           exposes Download ZIP backed by real ZIP bytes, and shows Browser Snapshot Export/Import.
  if (isMobile) {
    await page.getByTestId('mobile-back-btn').click();
  }
  const backupsNav = settingsView.getByTestId('settings-nav-backups');
  await scrollCenter(backupsNav);
  await backupsNav.click();
  await expect(settingsView.getByTestId('settings-browser-snapshot-card')).toBeVisible();
  await expect(settingsView.getByTestId('settings-snapshot-export-btn')).toBeVisible();
  await expect(settingsView.getByTestId('settings-snapshot-import-btn')).toBeVisible();

  const createBackupBtn = settingsView
    .locator('[data-testid="settings-content-pane"] button')
    .filter({ hasText: /Utwórz kopię|Create backup/i })
    .first();
  await scrollCenter(createBackupBtn);
  await createBackupBtn.click();

  const downloadBtn = settingsView.locator('[data-testid^="backup-download-"]').first();
  await expect(downloadBtn).toBeVisible();
  const backupTestId = await downloadBtn.getAttribute('data-testid');
  const backupName = backupTestId.replace(/^backup-download-/, '');
  const zipHeader = await page.evaluate((name) => {
    const bytes = window.__BRULION_WASM__?.readBackupBytes?.(name);
    return bytes ? Array.from(bytes.slice(0, 4)) : null;
  }, backupName);
  expect(zipHeader).toEqual([0x50, 0x4b, 0x03, 0x04]);

  // m6: Only 1 toast for backup creation (no duplicate), and it auto-dismisses within 6s.
  await expect(page.locator('.b-toast-stack .b-toast')).toHaveCount(1);
  await expect(page.locator('.b-toast-stack .b-toast')).toHaveCount(0, { timeout: 6500 });

  // m2: Live language switch PL -> DE updates the Journal stream ("Tage mit Notizen", "Heute") & PageTree ("Seiten") without reload.
  if (isMobile) {
    await page.getByTestId('mobile-back-btn').click();
  }
  const langNav = settingsView.getByTestId('settings-nav-language');
  await scrollCenter(langNav);
  await langNav.click();
  const deBtn = settingsView.getByRole('button', { name: /Deutsch/i });
  await scrollCenter(deBtn);
  await deBtn.click();
  await expect(page.locator('html')).toHaveAttribute('lang', 'de');

  if (!isMobile) {
    await page.getByTestId('desktop-rail').getByRole('button', { name: 'Tagebuch', exact: true }).click();
    await expect(page.getByTestId('page-tree')).toContainText('Seiten');
  } else {
    await page.getByTestId('mobile-back-btn').click();
    await page.getByTestId('mobile-pill').getByRole('button', { name: 'Tagebuch', exact: true }).click();
  }
  const journalView = page.getByTestId('journal-view');
  await expect(journalView).toBeVisible();
  // The stream's own words and the days' dates follow the language at once.
  await expect(journalView.getByTestId('journal-stream-meta')).toContainText('Tage mit Notizen');
  await expect(journalView.getByTestId('journal-stream-meta')).toContainText('Zu Tag springen…');
  await expect(journalView.locator('.journal-day--today')).toContainText('Heute');
  await expect(journalView).not.toContainText('days with notes');
  await expect(journalView).not.toContainText('Today');

  errors.assertClean();
});

test('PR6 regressions: Search chips & mobile replace (m11), Settings Android hidden on web & Layout i18n (m3/m14), AllPages tasks:ignore (m13#6), Math/Calc/Table (m9), Outliner task metadata & StatusBar count (m10)', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // m11: Search view renders distinct spaced operator chips and exposes Search & Replace on Mobile too.
  const searchDest = CORE_DESTINATIONS.find((d) => d.id === 'search');
  await navigateViaChrome(page, isMobile, searchDest);
  const searchView = page.getByTestId('search-view');
  await expect(searchView).toBeVisible();
  const opChips = searchView.locator('.search-operator-chip, .search-ops button, .search-operators button');
  if ((await opChips.count()) >= 2) {
    const gapOk = await opChips.evaluateAll((els) => {
      const a = els[0].getBoundingClientRect();
      const b = els[1].getBoundingClientRect();
      return b.left - a.right >= 3 || b.top >= a.bottom;
    });
    expect(gapOk).toBe(true);
  }
  await expect(
    searchView.getByRole('button', { name: /Szukaj i zamień|Search & replace|Suchen & Ersetzen/i }).first(),
  ).toBeVisible();

  // m13#6: All Pages does not count `Daily Template` (`tasks: ignore`) as having open tasks.
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  const allPagesView = page.getByTestId('all-pages-view');
  const templateRow = allPagesView.getByRole('button', { name: /Szablon|Daily Template/i }).first();
  await expect(templateRow).toBeVisible();
  await expect(templateRow.locator('.all-pages-task-badge, [data-testid*="open-tasks"]')).toHaveCount(0);

  // m9 & m10: Open a page, write math \sum, inline `= 52 * 7`, bold table cell `**Suma**`, and a task with due/alarm metadata.
  await allPagesView.getByRole('button', { name: /Witaj w Brulionie/i }).first().click();
  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();

  const switchPageMode = async (label) => {
    if (isMobile) {
      await pageView.getByTestId('page-mobile-actions-btn').click();
      const menu = page.getByTestId('page-mobile-menu');
      await expect(menu).toBeVisible();
      await menu.getByRole('tab', { name: label, exact: true }).click();
      return;
    }
    const tab = pageView.getByRole('tab', { name: label, exact: true }).first();
    await scrollCenter(tab);
    await tab.click();
  };

  await switchPageMode('Źródło');
  const md = [
    '$$\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}$$',
    '',
    'Wynik działania `= 52 * 7` dni.',
    '',
    '| Pole | Wartość |',
    '|---|---:|',
    '| **Suma** | 364 |',
    '',
    '- [ ] Zadanie z metadanymi ąćęłńóśźż 📅 2026-12-10 ⏰! 2026-12-10 18:00 ⏫',
  ].join('\n');
  await pageView.locator('textarea.page-source-editor').fill(md);
  await switchPageMode('Konspekt');

  // m9: stacked math limits, inline calc 364, and bold table cell without raw **
  await expect(pageView.locator('.brulion-math__op-stack')).toBeVisible();
  await expect(pageView).toContainText('364');
  await expect(pageView.locator('table strong').filter({ hasText: 'Suma' }).first()).toBeVisible();

  // m10: task row does not duplicate raw emoji date/alarm text alongside rendered chips
  const taskBlock = pageView.locator('.block-row').filter({ hasText: 'Zadanie z metadanymi' }).first();
  await expect(taskBlock).toBeVisible();
  await expect(taskBlock).not.toContainText('📅 2026-12-10');
  await expect(taskBlock).not.toContainText('⏰! 2026-12-10');

  // m10 (Desktop): Page stat pill and StatusBar word count agree (and StatusBar is localized).
  if (!isMobile) {
    const statPillText = await pageView.getByTestId('page-stats-pill').first().innerText();
    const statusWordCount = await page.getByTestId('statusbar-word-count').innerText();
    const pillWords = statPillText.match(/(\d+)\s*(?:słów|words|Wörter|słowa|słowo)/i)?.[1];
    const statusWords = statusWordCount.match(/(\d+)\s*(?:słów|words|Wörter|słowa|słowo)/i)?.[1];
    expect(pillWords).toBeTruthy();
    expect(statusWords).toBe(pillWords);
  }

  // m14 & m3: Settings hides Android section in browser WASM (even at 390px) and translates Layout More menu.
  const settingsDest = CORE_DESTINATIONS.find((d) => d.id === 'settings');
  await navigateViaChrome(page, isMobile, settingsDest);
  const settingsView = page.getByTestId('settings-view');
  await expect(settingsView.getByTestId('settings-nav-android')).toHaveCount(0);

  const layoutNav = settingsView.getByTestId('settings-nav-layout');
  await scrollCenter(layoutNav);
  await layoutNav.click();
  await expect(settingsView).not.toContainText('newTab');
  await expect(settingsView).not.toContainText('qrCode');

  // m13#7 (Mobile): Tags Expand/Collapse controls stack above the tree (never beside it).
  if (isMobile) {
    await page.getByTestId('mobile-back-btn').click();
    const tagsDest = CORE_DESTINATIONS.find((d) => d.id === 'tags');
    await navigateViaChrome(page, isMobile, tagsDest);
    const tagsView = page.getByTestId('tags-view');
    const toolsBox = await tagsView.locator('.tg-tree-tools').boundingBox();
    const treeBox = await tagsView.getByTestId('tags-tree').boundingBox();
    expect(toolsBox).not.toBeNull();
    expect(treeBox).not.toBeNull();
    expect(treeBox.y).toBeGreaterThanOrEqual(toolsBox.y + toolsBox.height - 2);
  }

  errors.assertClean();
});

test('PR7 regressions: c1 Option A compact Desktop Page header + grouped More menu + calm Reading mode, and c2 empty title revert, unresolved wiki-link, pluralization & Calendar journal badge', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // c2: Journal Plan for the day uses proper singular form (never "1 items" / "1 Einträge")
  const journalView = page.getByTestId('journal-view');
  await expect(journalView).not.toContainText('1 items');
  await expect(journalView).not.toContainText('1 Einträge');

  // Open Welcome page
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  await page.getByTestId('all-pages-view').getByRole('button', { name: /Witaj w Brulionie/i }).first().click();
  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();

  if (!isMobile) {
    // c1 Option A: Compact Desktop header (~95-145px vs old ~320px), grouped More menu, collapsible Properties
    const moreBtn = pageView.getByTestId('page-desktop-more-btn');
    await expect(moreBtn).toBeVisible();
    await expect(pageView.getByTestId('page-properties-toggle')).toBeVisible();

    const headerHeight = await pageView.evaluate((root) => {
      const title = root.querySelector('.page-title-input, input[aria-label]');
      const firstBlock = root.querySelector('.block-outliner, .block-row');
      if (!title || !firstBlock) return null;
      return Math.round(firstBlock.getBoundingClientRect().top - title.getBoundingClientRect().top);
    });
    expect(headerHeight).not.toBeNull();
    expect(headerHeight).toBeLessThan(200);

    await moreBtn.click();
    const moreMenu = pageView.getByTestId('page-desktop-more-menu');
    await expect(moreMenu).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(moreMenu).toHaveCount(0);

    // c2: Empty page title reverts to previous title on Enter
    const titleInput = pageView.locator('input.page-title-input').first();
    const originalTitle = await titleInput.inputValue();
    await titleInput.fill('');
    await titleInput.press('Enter');
    await expect(titleInput).toHaveValue(originalTitle);
  }

  // c2: Unresolved [[wiki-link]] gets data-unresolved="true" while resolved link does not
  const switchPageMode = async (label) => {
    if (isMobile) {
      await pageView.getByTestId('page-mobile-actions-btn').click();
      const menu = page.getByTestId('page-mobile-menu');
      await expect(menu).toBeVisible();
      await menu.getByRole('tab', { name: label, exact: true }).click();
      return;
    }
    const tab = pageView.getByRole('tab', { name: label, exact: true }).first();
    await scrollCenter(tab);
    await tab.click();
  };

  await switchPageMode('Źródło');
  await pageView
    .locator('textarea.page-source-editor')
    .fill('- Zobacz [[Architektura WASM]] oraz [[Nowa Strona Z Linku ąćęłńóśźż]]');
  await switchPageMode('Czytanie');

  const readingView = page.getByTestId('page-reading-view');
  await expect(readingView).toBeVisible();
  const unresolvedLink = readingView.locator('[data-unresolved="true"]').filter({
    hasText: 'Nowa Strona Z Linku ąćęłńóśźż',
  });
  await expect(unresolvedLink).toBeVisible();
  const resolvedLink = readingView.getByRole('button', { name: 'Architektura WASM' }).first();
  await expect(resolvedLink).toBeVisible();
  await expect(resolvedLink).not.toHaveAttribute('data-unresolved', 'true');

  if (!isMobile) {
    // c1 Reading mode: hides editing undo/redo/find/spellcheck buttons
    await expect(pageView.getByTestId('page-spellcheck-btn')).toHaveCount(0);
  }

  errors.assertClean();
});

test('a click on a [[wiki-link]] to a page that does not exist opens a new empty page', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  await page.getByTestId('all-pages-view').getByRole('button', { name: /Witaj w Brulionie/i }).first().click();
  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();

  const switchPageMode = async (label) => {
    if (isMobile) {
      await pageView.getByTestId('page-mobile-actions-btn').click();
      const menu = page.getByTestId('page-mobile-menu');
      await expect(menu).toBeVisible();
      await menu.getByRole('tab', { name: label, exact: true }).click();
      return;
    }
    const tab = pageView.getByRole('tab', { name: label, exact: true }).first();
    await scrollCenter(tab);
    await tab.click();
  };

  const missing = 'Pusta Strona Z Linku żółw';
  await switchPageMode('Źródło');
  await pageView
    .locator('textarea.page-source-editor')
    .fill(`- Do zrobienia: [[${missing}#Plan|nowa strona]]`);
  await switchPageMode('Czytanie');

  const readingView = page.getByTestId('page-reading-view');
  const link = readingView.locator('[data-unresolved="true"]').filter({ hasText: 'nowa strona' });
  await expect(link).toBeVisible();
  await link.click();

  // The new page opens, named as the link names it, with nothing in it.
  await expect(pageView).not.toContainText('Do zrobienia');
  const titleInput = pageView.locator('input.page-title-input');
  if ((await titleInput.count()) > 0) {
    await expect(titleInput.first()).toHaveValue(missing);
  } else {
    await expect(pageView.locator('h1.page-reading-title').first()).toHaveText(missing);
  }

  // It is a page of the notebook now: listed in All pages.
  await navigateViaChrome(page, isMobile, allPagesDest);
  await expect(
    page.getByTestId('all-pages-view').getByRole('button', { name: new RegExp(escapeRegExp(missing)) }).first(),
  ).toBeVisible();

  errors.assertClean();
});

test('a board saves itself: a card is there again after the journal, a card written into the file is merged in, and both survive a reload', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);
  const canvasDest = CORE_DESTINATIONS.find((d) => d.id === 'canvas');
  const journalDest = CORE_DESTINATIONS.find((d) => d.id === 'journal');
  const card = (id, text, x) => ({ id, kind: 'text', x, y: 20, width: 220, height: 100, text });

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  const canvas = { id: 'Ogród.canvas', title: 'Ogród', nodes: [card('zolw', 'Żółw', 20)], edges: [] };
  await wasmRpc(page, 'canvas.save', { canvas });
  await navigateViaChrome(page, isMobile, canvasDest);
  const board = page.getByTestId('canvas-board');
  await expect(board).toContainText('Żółw');

  await page.getByRole('button', { name: 'Dodaj kartę' }).click();
  await expect(board).toContainText('Nowa karta');
  await navigateViaChrome(page, isMobile, journalDest);
  await navigateViaChrome(page, isMobile, canvasDest);
  await expect(board).toContainText('Nowa karta');

  // Somebody else writes the file (made from the board without the new card) while it is open.
  const other = { ...canvas, nodes: [...canvas.nodes, card('telefon', 'Z telefonu: ćma', 300)] };
  await wasmRpc(page, 'canvas.save', { canvas: other, base: canvas });
  await page.getByRole('button', { name: 'Dodaj kartę' }).click();
  await expect(board).toContainText('Z telefonu: ćma');
  const saved = async () => {
    const { nodes } = await wasmRpc(page, 'canvas.read', { canvasId: canvas.id });
    return nodes.map((n) => n.text).sort();
  };
  const expected = ['Nowa karta', 'Nowa karta', 'Z telefonu: ćma', 'Żółw'];
  await expect.poll(saved).toEqual(expected);
  const isStored = async () => {
    const file = Buffer.from(await vaultFileBytes(page, canvas.id)).toString('utf8');
    const stored = await persistedSnapshotFile(page, canvas.id);
    return stored !== null && stored.includes(JSON.stringify(file).slice(1, -1));
  };
  await expect.poll(isStored).toBe(true);

  await page.reload({ waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  expect(await saved()).toEqual(expected);
  errors.assertClean();
});

test('the first press on a cell of a table opens it: what comes up above the table does not move it away before the click', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  const title = 'Żółta tabela';
  const pageId = await page.evaluate(async (name) => {
    const rpc = async (method, params) =>
      JSON.parse(await window.__BRULION_WASM__.rpc(method, JSON.stringify(params)));
    const created = await rpc('page.create', { title: name });
    await rpc('page.write', {
      pageId: created.id,
      content: '- | Rzecz | Ile |\n  | --- | --- |\n  | Kawa | 12 |\n',
    });
    return created.id;
  }, title);
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  await page.getByTestId('all-pages-view').getByRole('button', { name: new RegExp(title) }).first().click();

  const cell = page.getByTestId('itable-cell-0-1');
  await expect(cell).toBeVisible();
  if (isMobile) await cell.tap();
  else await cell.click();
  const field = page.getByTestId('itable-cell-input');
  await expect(field).toBeFocused();
  await field.fill('15 łyżek');
  await field.press('Enter');
  await expect
    .poll(() =>
      page.evaluate(
        async (id) =>
          JSON.parse(await window.__BRULION_WASM__.rpc('page.read', JSON.stringify({ pageId: id }))).content,
        pageId,
      ),
    )
    .toContain('15 łyżek');

  errors.assertClean();
});

test('deep audit regressions: editor skipBlurCommit + normalized Ctrl+Z, Focus Mode Escape, Settings scroll, Inspector Overdue, Bases mobile tabs', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  if (!isMobile) {
    // 1. Inspector Day tab places overdue tasks under Overdue (never under Tomorrow).
    const dayTab = page.locator('.shell-inspector button, [data-testid="inspector"] button').filter({ hasText: 'Dzień' }).first();
    await dayTab.click();
    await expect(page.getByTestId('inspector-day-overdue')).toContainText('Dopisać przykładową notatkę roboczą');
    await expect(page.getByTestId('inspector-day-tomorrow')).not.toContainText('Dopisać przykładową notatkę roboczą');

    // 2. Editor: ArrowUp boundary at block 0 keeps typed leading-space text on blur,
    //    and subsequent edit + Ctrl+Z reverts cleanly without false conflict toast.
    await page.keyboard.press('Control+n');
    await expect(page.getByTestId('page-view')).toBeVisible();
    await page.getByTestId('outliner-append-trigger').first().click();
    const appendInput = page.getByTestId('outliner-append-input').first();
    await appendInput.fill('Blok pierwszy');
    await appendInput.press('Enter');
    await page.locator('main.shell-sheet').getByText('Blok pierwszy').first().click();
    const ta = page.locator('main.shell-sheet textarea.block-input').first();
    await expect(ta).toBeVisible();
    await ta.press('Home');
    await ta.press('ArrowUp');
    await ta.type(' — DOPISANO');
    await page.getByTestId('desktop-rail').click({ position: { x: 10, y: 10 } });
    await expect(page.locator('main.shell-sheet')).toContainText('DOPISANO');

    // Now edit again and press Ctrl+Z: must revert cleanly and NEVER show conflict toast.
    await page.locator('main.shell-sheet').getByText('Blok pierwszy').first().click();
    const ta2 = page.locator('main.shell-sheet textarea.block-input').first();
    await expect(ta2).toBeVisible();
    await ta2.type(' ZMIANA_DO_COFNIECIA');
    await ta2.press('Control+z');
    await expect(ta2).not.toHaveValue(/ZMIANA_DO_COFNIECIA/);
    await expect(page.locator('.b-toast', { hasText: 'Ten blok zmienił się w pliku' })).toHaveCount(0);

    // 3. Focus Mode: Escape blurs editor without exiting Focus Mode.
    await page.keyboard.press('Escape');
    await page.keyboard.press('F8');
    await expect(page.getByTestId('app-shell')).toHaveAttribute('data-focus-mode', 'true');
    await page.getByTestId('outliner-append-trigger').first().click();
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('app-shell')).toHaveAttribute('data-focus-mode', 'true');
    await page.keyboard.press('F8');
    await expect(page.getByTestId('app-shell')).toHaveAttribute('data-focus-mode', 'false');

    // 4. Settings independent scroll: clicking Publish at bottom of nav keeps right detail visible in viewport.
    await page.keyboard.press('Control+,');
    const settingsView = page.getByTestId('settings-view');
    await expect(settingsView).toBeVisible();
    const pubNav = settingsView.getByTestId('settings-nav-publish');
    await pubNav.scrollIntoViewIfNeeded();
    await pubNav.click();
    const detailHeading = settingsView.getByTestId('settings-content-pane').locator('h1.settings-section-title').first();
    await expect(detailHeading).toBeVisible();
    const box = await detailHeading.boundingBox();
    expect(box).toBeTruthy();
    expect(box.y).toBeGreaterThanOrEqual(0);
    expect(box.y).toBeLessThan(300);
  } else {
    // Mobile: Bases view renders localized Polish controls with zero horizontal overflow at phone width.
    await page.getByTestId('mobile-avatar-btn').click();
    const drawer = page.getByTestId('mobile-drawer');
    await expect(drawer).toBeVisible();
    await drawer.locator('button.mobile-drawer__place').filter({ hasText: /^Bazy$/ }).first().click();
    const basesView = page.getByTestId('bases-view');
    await expect(basesView).toBeVisible();
    await expect(basesView).toContainText('Wszystkie notatki');
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow).toBeLessThanOrEqual(2);
  }

  errors.assertClean();
});
