// SPDX-License-Identifier: MIT
// Browser WASM E2E tests for extensions toggling, structural habit persistence, and Gym
// exercise catalog search.
import { test, expect } from '@playwright/test';
import {
  CORE_DESTINATIONS,
  assertNoObjectObjectText,
  attachErrorCollectors,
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

test('disabling extensions removes them from every navigation menu, blocks RPCs, and persists across page reload', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const extensionsDest = {
    id: 'extensions',
    label: 'Rozszerzenia',
    viewTestId: 'extensions-view',
    mobileVia: 'drawer',
  };
  const habitsDest = CORE_DESTINATIONS.find((d) => d.id === 'habits');

  const openMobileDrawer = async () => {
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
    return drawer;
  };

  if (!isMobile) {
    // Native desktop rail entries start visible before disabling, while the built-in
    // silownia sidebar contribution is intentionally deduplicated because [data-destination="gym"]
    // already renders the Gym entry on the desktop rail.
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="gym"]')).toBeVisible();
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="habits"]')).toBeVisible();
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="flashcards"]')).toBeVisible();
    await expect(page.getByTestId('ext-contrib-sidebar-quick-log-set')).toHaveCount(0);
  }

  // Built-in extension contributions are active in the WASM runtime before disabling.
  const contribsBefore = await page.evaluate(async () => {
    const raw = await window.__BRULION_WASM__.rpc('extensions.contributions', '{}');
    return JSON.parse(raw).items.map((item) => `${item.extension}:${item.id}`);
  });
  expect(contribsBefore).toEqual(['silownia:quick-log-set', 'nawyki:quick-checkin']);

  // Navigate to Extensions and disable Siłownia, Nawyki, and Fiszki.
  await navigateViaChrome(page, isMobile, extensionsDest);
  const extView = page.getByTestId('extensions-view');
  for (const name of ['Siłownia', 'Nawyki', 'Fiszki']) {
    const sw = extView.getByRole('switch', { name: `Przełącz rozszerzenie ${name}` });
    await scrollCenter(sw);
    await expect(sw).toHaveAttribute('aria-checked', 'true');
    await sw.click();
    await expect(sw).toHaveAttribute('aria-checked', 'false');
  }

  if (!isMobile) {
    // Navigation rail entries disappear immediately without reload and no duplicate contribution renders!
    await expect(page.getByTestId('ext-contrib-sidebar-quick-log-set')).toHaveCount(0);
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="gym"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="habits"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="flashcards"]')).toHaveCount(0);
  } else {
    const drawer = await openMobileDrawer();
    await expect(drawer.locator('[data-destination="gym"]')).toHaveCount(0);
    await expect(drawer.locator('[data-destination="habits"]')).toHaveCount(0);
    await expect(drawer.locator('[data-destination="flashcards"]')).toHaveCount(0);
    await page.keyboard.press('Escape');
    await expect(drawer).toHaveCount(0);
  }

  // Disabled extensions' contributions are immediately removed from the WASM runtime.
  const contribsAfter = await page.evaluate(async () => {
    const raw = await window.__BRULION_WASM__.rpc('extensions.contributions', '{}');
    return JSON.parse(raw).items.map((item) => `${item.extension}:${item.id}`);
  });
  expect(contribsAfter).toEqual([]);

  // Live View omits disabled extensions and shows only enabled Asystent AI.
  const liveTab = extView.getByRole('tab', { name: 'Widok na żywo', exact: true });
  await scrollCenter(liveTab);
  await liveTab.click();
  const livePanel = extView.getByTestId('extensions-live-panel');
  await expect(livePanel).toBeVisible();
  await expect(livePanel.getByRole('button', { name: 'Siłownia', exact: true })).toHaveCount(0);
  await expect(livePanel.getByRole('button', { name: 'Nawyki', exact: true })).toHaveCount(0);
  await expect(livePanel.getByRole('button', { name: 'Fiszki', exact: true })).toHaveCount(0);
  await expect(livePanel.getByRole('button', { name: /Asystent/ })).toBeVisible();

  // Plugin console omits disabled plugins from target selector.
  const consoleTab = extView.getByRole('tab', { name: 'Konsola wtyczek', exact: true });
  await scrollCenter(consoleTab);
  await consoleTab.click();
  const consoleSelectValues = await extView
    .getByTestId('luau-console-panel')
    .locator('select option')
    .evaluateAll((opts) => opts.map((o) => o.value));
  expect(consoleSelectValues).not.toContain('silownia');
  expect(consoleSelectValues).not.toContain('nawyki');
  expect(consoleSelectValues).not.toContain('fiszki');
  expect(consoleSelectValues).toContain('asystent');

  // Rust RPC layer refuses disabled domain RPCs structurally.
  const gatedError = await page.evaluate(() => {
    try {
      window.__BRULION_WASM__.rpc('habits.summary', '{}');
      return null;
    } catch (err) {
      return String(err);
    }
  });
  expect(gatedError).toMatch(/extension_disabled|disabled|wyłącz/i);

  // Wait for debounced IndexedDB snapshot save to capture extensionEnabled overrides.
  await expect
    .poll(async () => {
      const raw = await readPersistedSnapshot(page);
      if (!raw) return null;
      const parsed = JSON.parse(raw);
      return parsed.extensionEnabled ?? null;
    })
    .toMatchObject({
      silownia: false,
      nawyki: false,
      fiszki: false,
    });

  // Reload the entire browser page and confirm disabled extensions STAY hidden from frame 1!
  await page.reload({ waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  if (!isMobile) {
    await expect(page.getByTestId('ext-contrib-sidebar-quick-log-set')).toHaveCount(0);
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="gym"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="habits"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="flashcards"]')).toHaveCount(0);
  } else {
    const drawer = await openMobileDrawer();
    await expect(drawer.locator('[data-destination="gym"]')).toHaveCount(0);
    await expect(drawer.locator('[data-destination="habits"]')).toHaveCount(0);
    await expect(drawer.locator('[data-destination="flashcards"]')).toHaveCount(0);
    await page.keyboard.press('Escape');
    await expect(drawer).toHaveCount(0);
  }

  await navigateViaChrome(page, isMobile, extensionsDest);
  const reloadedExtView = page.getByTestId('extensions-view');
  for (const name of ['Siłownia', 'Nawyki', 'Fiszki']) {
    const sw = reloadedExtView.getByRole('switch', { name: `Przełącz rozszerzenie ${name}` });
    await scrollCenter(sw);
    await expect(sw).toHaveAttribute('aria-checked', 'false');
  }
  const asystentSwitch = reloadedExtView.getByRole('switch', { name: /Przełącz rozszerzenie Asystent/ });
  await expect(asystentSwitch).toHaveAttribute('aria-checked', 'true');

  // Re-enabling Nawyki immediately brings it back into menus and restores the Habits view cleanly.
  const nawykiSwitch = reloadedExtView.getByRole('switch', { name: 'Przełącz rozszerzenie Nawyki' });
  await scrollCenter(nawykiSwitch);
  await nawykiSwitch.click();
  await expect(nawykiSwitch).toHaveAttribute('aria-checked', 'true');

  await navigateViaChrome(page, isMobile, habitsDest);
  await expect(page.getByTestId('habits-plugin-disabled')).toHaveCount(0);
  await expect(page.getByTestId('habits-kpi-strip')).toBeVisible();

  errors.assertClean();
});

test('structural WASM persistence saves habit mutations across reload and opening Docs never wipes the user vault', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // Create a habit via RPC (not in any hardcoded persistence allowlist — relies on TrackingFs revision!).
  const createdName = 'Swarm Structural Persistence Habit';
  await page.evaluate((name) => {
    window.__BRULION_WASM__.rpc('habits.create', JSON.stringify({ name }));
  }, createdName);

  // Confirm the debounced IndexedDB snapshot captures `.brulion/habits.json`.
  await expect
    .poll(async () => {
      const raw = await readPersistedSnapshot(page);
      return raw && raw.includes(createdName);
    })
    .toBe(true);

  // Open the built-in Docs vault, then return to user vault — snapshot MUST preserve user notebook!
  await page.evaluate(() => {
    window.__BRULION_WASM__.rpc('vault.openDocs', '{}');
  });
  await page.evaluate(() => {
    window.__BRULION_WASM__.rpc('vault.close', '{}');
  });

  // Reload entire page and verify the habit persisted in the user notebook!
  await page.reload({ waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const habitsDest = CORE_DESTINATIONS.find((d) => d.id === 'habits');
  await navigateViaChrome(page, isMobile, habitsDest);
  await expect(page.getByTestId('habits-view')).toContainText(createdName);

  errors.assertClean();
});



test('Gym catalog searches the full bundled exercise catalog (879 exercises, instructions, photos) in the browser build', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);
  // free-exercise-db frames: answered locally, so the test never reaches the network.
  const onePixelPng = Buffer.from(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=',
    'base64',
  );
  await page.route('https://raw.githubusercontent.com/**', (route) =>
    route.fulfill({ status: 200, contentType: 'image/png', body: onePixelPng }),
  );

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // The shell inside brulion_wasm answers `gym.exercises` over the whole catalog.
  const direct = await page.evaluate(async () => {
    const raw = await window.__BRULION_WASM__.rpc(
      'gym.exercises',
      JSON.stringify({ query: 'wyciskanie lezac', locale: 'pl', limit: 5 }),
    );
    const all = JSON.parse(
      await window.__BRULION_WASM__.rpc('gym.exercises', JSON.stringify({ limit: 1 })),
    );
    return { found: JSON.parse(raw), total: all.total };
  });
  expect(direct.total).toBe(879);
  expect(direct.found.items[0].id).toBe('bench-press');
  expect(direct.found.items[0].name).toBe('Wyciskanie sztangi leżąc');

  await navigateViaChrome(page, isMobile, {
    id: 'gym',
    label: 'Siłownia',
    viewTestId: 'gym-view',
    mobileVia: 'drawer',
  });
  await page.getByTestId('gym-tab-catalog').click();
  const catalog = page.getByTestId('gym-catalog');
  await expect(catalog).toBeVisible();

  // More than the 16 built-in exercises: the first page of 50, and more to load.
  await expect(catalog.locator('.gym-catalog__row')).toHaveCount(50);
  await expect(page.getByTestId('gym-catalog-more')).toBeVisible();

  // A query without Polish diacritics finds the Polish name.
  const search = page.getByTestId('gym-catalog-search');
  await search.fill('wyciskanie lezac');
  await expect(catalog.locator('.gym-catalog__row').first()).toHaveAttribute(
    'data-testid',
    'gym-catalog-row-bench-press',
  );
  await expect(page.getByTestId('gym-catalog-row-bench-press')).toContainText(
    'Wyciskanie sztangi leżąc',
  );

  // An alias finds its exercise.
  await search.fill('Squats');
  await expect(catalog.locator('.gym-catalog__row').first()).toHaveAttribute(
    'data-testid',
    'gym-catalog-row-back-squat',
  );

  // An exercise of the full catalog only: its Polish instructions and its photos.
  await search.fill('Barbell Rear Delt Row');
  const rowBtn = page.getByTestId('gym-catalog-row-btn-barbell-rear-delt-row');
  await expect(rowBtn).toBeVisible();
  await rowBtn.click();
  const detail = page.getByTestId('gym-catalog-detail-barbell-rear-delt-row');
  await expect(detail).toBeVisible();
  await expect(detail.locator('.gym-catalog__steps li')).toHaveCount(5);
  await expect(page.getByTestId('gym-catalog-media-barbell-rear-delt-row')).toBeVisible();

  // Filters run in the shell: the calves chip (Polish label) narrows the whole catalog to 28.
  await search.fill('');
  const calves = page.getByTestId('gym-catalog-muscle-calves');
  await expect(calves).toHaveText('łydki');
  await scrollCenter(calves);
  await calves.click();
  await expect(calves).toHaveAttribute('aria-pressed', 'true');
  await expect(catalog.locator('.gym-catalog__row')).toHaveCount(28);
  await expect(page.getByTestId('gym-catalog-more')).toHaveCount(0);
  // Calf exercises on a machine: 6 of them.
  const machine = page.getByTestId('gym-catalog-equipment-machine');
  await scrollCenter(machine);
  await machine.click();
  await expect(catalog.locator('.gym-catalog__row')).toHaveCount(6);

  await assertNoObjectObjectText(page);
  errors.assertClean();
});
