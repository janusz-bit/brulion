// SPDX-License-Identifier: MIT
// Core browser WASM E2E flows: boot, touch selection guard, Desktop/Mobile chrome navigation
// with zero mobile overflow, capture/theme/language/IndexedDB persistence, and notebooks/docs.
import { test, expect } from '@playwright/test';
import {
  CORE_DESTINATIONS,
  assertNoMobileHorizontalOverflow,
  assertNoObjectObjectText,
  attachErrorCollectors,
  escapeRegExp,
  navigateViaChrome,
  readPersistedSnapshot,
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

test('boots real brulion_wasm module with seeded Journal content and zero crash regression', async ({ page }, testInfo) => {
  const errors = attachErrorCollectors(page);
  const isMobile = testInfo.project.name === 'mobile';

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  await assertNoObjectObjectText(page);

  await expect(page.locator('html')).toHaveAttribute('lang', 'pl');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');

  // Seeded starter notes from `src-wasm/src/demo.rs` prove the live Rust WASM vault mounted.
  const journal = page.getByTestId('journal-view');
  await expect(journal).toContainText('Witaj w Brulionie');
  await expect(journal).toContainText('Architektura WASM');
  // The stream as in v0.38: "N days with notes" + "Go to day…" above the days, nothing between
  // a day's date and its blocks.
  await expect(page.getByTestId('journal-stream-meta')).toBeVisible();
  await expect(journal.locator('.journal-day--today .day-heading')).toBeVisible();
  await expect(page.getByTestId('today-summary-strip')).toHaveCount(0);
  await expect(journal.locator('form.quick-capture')).toHaveCount(0);

  const shell = page.getByTestId('app-shell');
  if (isMobile) {
    await expect(shell).toHaveAttribute('data-viewport', 'phone');
    await expect(page.getByTestId('mobile-appbar')).toBeVisible();
    await expect(page.getByTestId('mobile-pill')).toBeVisible();
    await expect(page.getByTestId('desktop-rail')).toHaveCount(0);

    const metrics = await page.evaluate(() => ({
      docScrollWidth: document.documentElement.scrollWidth,
      bodyScrollWidth: document.body.scrollWidth,
      innerWidth: window.innerWidth,
    }));
    expect(
      metrics.docScrollWidth,
      `Mobile document horizontal overflow: scrollWidth=${metrics.docScrollWidth} > innerWidth=${metrics.innerWidth}`,
    ).toBeLessThanOrEqual(metrics.innerWidth + 1);
    expect(
      metrics.bodyScrollWidth,
      `Mobile body horizontal overflow: scrollWidth=${metrics.bodyScrollWidth} > innerWidth=${metrics.innerWidth}`,
    ).toBeLessThanOrEqual(metrics.innerWidth + 1);
  } else {
    await expect(shell).toHaveAttribute('data-viewport', 'desktop');
    await expect(page.getByTestId('desktop-rail')).toBeVisible();
    await expect(page.getByTestId('page-tree')).toBeVisible();
    await expect(page.getByTestId('status-bar')).toBeVisible();
    await expect(page.getByTestId('mobile-pill')).toHaveCount(0);
  }

  errors.assertClean();
});

// A finger's click comes once it is up, to what is under it by then. Neither a mouse nor events made by
// script show that.
test('a tap that selects a shape on a phone presses no button of the bar that comes up under it', async ({ page, context }, testInfo) => {
  test.skip(testInfo.project.name !== 'mobile', 'a touch screen');
  await page.setViewportSize({ width: 360, height: 800 });
  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  await page.keyboard.press('Control+k');
  await page.locator('input.palette-input').fill('Rysun');
  await page.locator('.palette-list [role="option"]').filter({ hasText: /rysun/i }).first().click();
  const canvas = page.getByTestId('drawing-svg-canvas');
  await expect(canvas).toBeVisible();
  const shapes = canvas.locator('[data-element-id]');
  // Chromium takes touches that follow one another at once for a double tap, and drops a click.
  const rest = () => page.waitForTimeout(400);
  const choose = async (tool) => {
    await rest();
    await page.getByTestId(`drawing-tool-${tool}`).tap();
    await expect(page.getByTestId(`drawing-tool-${tool}`)).toHaveAttribute('aria-pressed', 'true');
  };
  const cdp = await context.newCDPSession(page);
  const touch = (type, ...touchPoints) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints });

  // One tap at each part of a shape that is nearly as large as what is free of the canvas.
  for (const [across, down] of [[0.15, 0.2], [0.35, 0.2], [0.5, 0.5], [0.65, 0.8], [0.85, 0.2], [0.85, 0.8]]) {
    await choose('rect');
    await rest();
    const from = await canvas.boundingBox();
    const tools = await page.getByTestId('drawing-tool-dock').boundingBox();
    const shape = { x: from.x + 40, y: tools.y + tools.height + 60, width: 220, height: 130 };
    const { x, y, width, height } = shape;
    await touch('touchStart', { x, y });
    await touch('touchMove', { x: x + width / 2, y: y + height / 2 });
    await touch('touchMove', { x: x + width, y: y + height });
    await touch('touchEnd');
    await expect(shapes).toHaveCount(1);
    await choose('select');
    // (The canvas may have moved with the row of the tool.)
    const moved = (await canvas.boundingBox()).y - from.y;
    await page.touchscreen.tap(x + width * across, y + moved + height * down);
    await expect(page.getByTestId('drawing-selection-bar')).toBeVisible();
    await rest();
    await expect(shapes, `a tap at ${across}, ${down}`).toHaveCount(1);
    // Its own buttons work.
    await page.getByTestId('drawing-delete-selection-btn').tap();
    await expect(shapes).toHaveCount(0);
  }
});

test('navigates cleanly across all core views via Desktop and Mobile chrome with zero mobile horizontal overflow', async ({ page }, testInfo) => {
  const errors = attachErrorCollectors(page);
  const isMobile = testInfo.project.name === 'mobile';

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  for (const dest of CORE_DESTINATIONS) {
    await navigateViaChrome(page, isMobile, dest);
    await assertNoObjectObjectText(page);
    if (isMobile) {
      await assertNoMobileHorizontalOverflow(page, dest.id);
    }
  }

  // Also cover opening an actual note page (`page-view`) in the mobile overflow sweep.
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  await page.getByTestId('all-pages-view').getByRole('button', { name: /Witaj w Brulionie/i }).first().click();
  await expect(page.getByTestId('page-view')).toBeVisible();
  await assertNoObjectObjectText(page);
  if (isMobile) {
    await assertNoMobileHorizontalOverflow(page, 'page');
  }

  errors.assertClean();
});

test('captures notes/tasks, toggles completion, switches theme & language, and persists via IndexedDB across reload', async ({ page }, testInfo) => {
  const errors = attachErrorCollectors(page);
  const isMobile = testInfo.project.name === 'mobile';

  const CAPTURED_NOTE = 'E2E Persist Smoke 98765';
  const CAPTURED_TASK = 'E2E Persist Task 98765';

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // 1. Quick-capture a unique note into today's Journal (the palette's "Szybka notatka") and
  //    verify immediate rendering.
  const journal = page.getByTestId('journal-view');
  await page.keyboard.press('Control+k');
  const palette = page.getByLabel('Wpisz polecenie lub nazwę strony…');
  await palette.fill('Szybka notatka');
  await palette.press('Enter');
  const captureTextarea = page.getByTestId('capture-textarea');
  await captureTextarea.fill(CAPTURED_NOTE);
  await page.getByTestId('capture-save-btn').click();
  await expect(page.getByTestId('quick-capture')).toHaveCount(0);
  await expect(journal).toContainText(CAPTURED_NOTE);

  // 2. Navigate to Tasks, add a unique task, toggle it complete, and verify it moves to Done.
  await navigateViaChrome(page, isMobile, CORE_DESTINATIONS[0]);
  const tasksView = page.getByTestId('tasks-view');
  const taskInput = tasksView.locator('form.task-add-bar input[type="text"]');
  await taskInput.fill(CAPTURED_TASK);
  await taskInput.press('Enter');
  await expect(taskInput).toHaveValue('');
  await expect(tasksView).toContainText(CAPTURED_TASK);

  const openTaskCheckbox = tasksView.getByRole('checkbox', { name: CAPTURED_TASK });
  await expect(openTaskCheckbox).toBeVisible();
  await expect(openTaskCheckbox).toHaveAttribute('aria-checked', 'false');
  await scrollCenter(openTaskCheckbox);
  await openTaskCheckbox.click();
  await expect(openTaskCheckbox).toHaveCount(0);

  const doneFilterChip = tasksView.locator('.filter-row button', { hasText: 'Ukończone' });
  await scrollCenter(doneFilterChip, 'center');
  await doneFilterChip.click();
  const doneTaskCheckbox = tasksView.getByRole('checkbox', { name: CAPTURED_TASK });
  await expect(doneTaskCheckbox).toBeVisible();
  await expect(doneTaskCheckbox).toHaveAttribute('aria-checked', 'true');

  // 3. Navigate to Settings, verify mobile Settings rows never clip horizontally,
  //    then switch Dark (Nocny 2) -> Light (Papier 2), and Polish -> English.
  const settingsDest = CORE_DESTINATIONS.find((d) => d.id === 'settings');
  await navigateViaChrome(page, isMobile, settingsDest);
  const settingsView = page.getByTestId('settings-view');

  if (isMobile) {
    for (const secId of ['security', 'vault', 'sync', 'backups']) {
      const navBtn = settingsView.getByTestId(`settings-nav-${secId}`);
      await scrollCenter(navBtn);
      await navBtn.click();
      const clipped = await page.evaluate(() => {
        const pane = document.querySelector('[data-testid="settings-content-pane"]');
        if (!pane) return [];
        const vw = window.innerWidth;
        const paneRight = pane.getBoundingClientRect().right;
        const items = pane.querySelectorAll(
          '.sheet-row, .sheet-row button, .sheet-row .b-chip, .settings-code-meta, .settings-conflicts-actions, .settings-vault-actions',
        );
        const bad = [];
        for (const el of items) {
          const rect = el.getBoundingClientRect();
          if (rect.width === 0 || rect.height === 0) continue;
          if (rect.right > vw + 1 || rect.right > paneRight + 2) {
            bad.push({
              cls: String(el.className || ''),
              text: (el.textContent || '').trim().slice(0, 50),
              right: Math.round(rect.right),
              vw,
              paneRight: Math.round(paneRight),
            });
          }
        }
        return bad;
      });
      expect(
        clipped,
        `Mobile Settings section "${secId}" clipped elements past viewport/pane edge`,
      ).toEqual([]);
      await page.getByTestId('mobile-back-btn').click();
    }
    const appearanceNavBtn = settingsView.getByTestId('settings-nav-appearance');
    await scrollCenter(appearanceNavBtn);
    await appearanceNavBtn.click();
  }

  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  const darkBg = await page.evaluate(() =>
    getComputedStyle(document.documentElement).getPropertyValue('--brulion-bg').trim(),
  );
  expect(darkBg.length).toBeGreaterThan(0);

  const lightThemeRadio = settingsView.getByRole('radio', { name: 'Jasny', exact: true });
  await scrollCenter(lightThemeRadio);
  await lightThemeRadio.click();

  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await expect(lightThemeRadio).toHaveAttribute('aria-checked', 'true');
  const lightBg = await page.evaluate(() =>
    getComputedStyle(document.documentElement).getPropertyValue('--brulion-bg').trim(),
  );
  expect(lightBg.length).toBeGreaterThan(0);
  expect(lightBg).not.toBe(darkBg);

  await expect(page.locator('html')).toHaveAttribute('lang', 'pl');
  if (isMobile) {
    await page.getByTestId('mobile-back-btn').click();
  }
  const languageNavBtn = settingsView.locator('.settings-nav').getByRole('button', {
    name: 'Język',
    exact: true,
  });
  await scrollCenter(languageNavBtn);
  await languageNavBtn.click();

  const englishBtn = settingsView.getByRole('button', { name: /English/ });
  await scrollCenter(englishBtn);
  await englishBtn.click();

  await expect(page.locator('html')).toHaveAttribute('lang', 'en');
  await expect(settingsView).toContainText('Interface language');

  // 4. Wait past `wasmPersistence.ts`'s 500ms debounce and confirm the IndexedDB snapshot saved
  //    both vault mutations and updated settings (Light theme + English UI language).
  await expect
    .poll(
      async () => {
        const raw = await readPersistedSnapshot(page);
        if (!raw) return null;
        const parsed = JSON.parse(raw);
        return {
          version: parsed.version,
          vaultPath: parsed.vaultPath,
          hasCapturedNote: raw.includes(CAPTURED_NOTE),
          hasCompletedTask: new RegExp(`\\[x\\]\\s+${escapeRegExp(CAPTURED_TASK)}`, 'i').test(raw),
          settingsDark: parsed.settings?.dark ?? null,
          settingsLanguage: parsed.settings?.language ?? null,
        };
      },
      { timeout: 10_000, intervals: [200, 300, 500] },
    )
    .toEqual({
      version: 1,
      vaultPath: '/brulion-web',
      hasCapturedNote: true,
      hasCompletedTask: true,
      settingsDark: false,
      settingsLanguage: 'en',
    });

  // 5. Full page reload: verify real WASM boots again and restores persisted notes, task state,
  //    Light theme (Papier 2), and English UI language.
  await page.reload({ waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  await assertNoObjectObjectText(page);

  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await expect(page.locator('html')).toHaveAttribute('lang', 'en');
  const reloadedBg = await page.evaluate(() =>
    getComputedStyle(document.documentElement).getPropertyValue('--brulion-bg').trim(),
  );
  expect(reloadedBg).toBe(lightBg);

  const reloadedJournal = page.getByTestId('journal-view');
  await expect(reloadedJournal).toContainText(CAPTURED_NOTE);
  await expect(reloadedJournal).toContainText(CAPTURED_TASK);

  await navigateViaChrome(page, isMobile, {
    id: 'tasks',
    label: 'Tasks',
    viewTestId: 'tasks-view',
    mobileVia: 'pill',
  });
  const reloadedTasksView = page.getByTestId('tasks-view');
  const reloadedDoneChip = reloadedTasksView.locator('.filter-row button', { hasText: 'Done' });
  await scrollCenter(reloadedDoneChip, 'center');
  await reloadedDoneChip.click();

  const reloadedDoneCheckbox = reloadedTasksView.getByRole('checkbox', { name: CAPTURED_TASK });
  await expect(reloadedDoneCheckbox).toBeVisible();
  await expect(reloadedDoneCheckbox).toHaveAttribute('aria-checked', 'true');

  errors.assertClean();
});

test('creates & deletes notebooks and opens offline Brulion Documentation in real WASM', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  const assertNoMobileOverflow = async () => {
    if (!isMobile) return;
    const metrics = await page.evaluate(() => ({
      docScrollWidth: document.documentElement.scrollWidth,
      bodyScrollWidth: document.body.scrollWidth,
      innerWidth: window.innerWidth,
    }));
    expect(
      metrics.docScrollWidth,
      `Mobile document horizontal overflow: scrollWidth=${metrics.docScrollWidth} > innerWidth=${metrics.innerWidth}`,
    ).toBeLessThanOrEqual(metrics.innerWidth + 1);
    expect(
      metrics.bodyScrollWidth,
      `Mobile body horizontal overflow: scrollWidth=${metrics.bodyScrollWidth} > innerWidth=${metrics.innerWidth}`,
    ).toBeLessThanOrEqual(metrics.innerWidth + 1);
  };

  await page.goto(baseUrl, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const openVaultSwitcher = async () => {
    if (isMobile) {
      await page.getByTestId('mobile-avatar-btn').click();
      const drawer = page.getByTestId('mobile-drawer');
      await expect(drawer).toBeVisible();
      await drawer.getByTestId('mobile-vault-btn').click();
    } else {
      await page.getByTestId('rail-vault-btn').click();
    }
    const modal = page.getByTestId('vault-switcher-modal');
    await expect(modal).toBeVisible();
    return modal;
  };

  // 1. Create a second notebook in browser WASM and verify it activates.
  const switcher = await openVaultSwitcher();
  const nameInput = switcher.getByLabel('Nazwa brulionu');
  await scrollCenter(nameInput);
  await nameInput.fill('Notatki E2E');
  const createBtn = switcher.getByTestId('vault-create-form').locator('button[type="submit"]');
  await scrollCenter(createBtn);
  await createBtn.click();
  await expect(switcher).toHaveCount(0);
  await expect(page.getByTestId('journal-view')).toBeVisible();

  // 2. Open built-in offline Documentation from Vault Switcher, verify guide renders, and return.
  const switcherWithTwo = await openVaultSwitcher();
  await expect(switcherWithTwo.getByTestId('vault-docs-section')).toBeVisible();
  const openDocsBtn = switcherWithTwo.getByTestId('vault-open-docs-btn');
  await scrollCenter(openDocsBtn);
  await openDocsBtn.click();

  const docsBanner = page.getByTestId('docs-vault-banner');
  await expect(docsBanner).toBeVisible();
  await expect(docsBanner).toContainText('Dokumentacja Brulionu');
  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();
  await expect(pageView).toContainText('Pierwsze kroki');
  await assertNoObjectObjectText(page);
  await assertNoMobileOverflow();

  // Return to user's notebook via banner button.
  await docsBanner.getByTestId('docs-back-to-vault-btn').click();
  await expect(docsBanner).toHaveCount(0);
  await expect(page.getByTestId('journal-view')).toBeVisible();

  // 3. Delete the newly created notebook -> switches back cleanly to the starter notebook.
  const switcherForDelete = await openVaultSwitcher();
  const deleteBtn = switcherForDelete.getByTestId('vault-delete-btn-/brulion-notebooks/notatki-e2e');
  await expect(deleteBtn).toBeVisible();
  await scrollCenter(deleteBtn);
  await deleteBtn.click();

  const confirmBox = switcherForDelete.getByTestId('vault-delete-confirm');
  await expect(confirmBox).toBeVisible();
  const confirmDeleteBtn = confirmBox.getByTestId('vault-delete-files-btn');
  await scrollCenter(confirmDeleteBtn);
  await confirmDeleteBtn.click();

  await expect(
    switcherForDelete.getByTestId('vault-row-/brulion-notebooks/notatki-e2e'),
  ).toHaveCount(0);
  await expect(switcherForDelete.getByTestId('vault-row-/brulion-web')).toBeVisible();

  // Close modal and verify zero runtime/layout errors.
  await page.keyboard.press('Escape');
  await expect(switcherForDelete).toHaveCount(0);
  await assertNoMobileOverflow();

  errors.assertClean();
});
