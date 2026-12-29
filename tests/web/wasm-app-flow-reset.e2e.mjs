// SPDX-License-Identifier: MIT
//
// Warm-tab headless Chromium smoke test for UI flow testing F1 Wave B (`docs/UI-FLOW-SPEC.md`):
// - Verifies default/production browser boot leaves flow harness, Date mirror, and motion
//   suppression completely inert.
// - Loads the compiled Rust+WASM app ONCE in a single tab with `?flowHarness=1`, switches in place
//   across canonical `VaultSnapshot` v1 fixtures from `tests/web/lib/flow-fixtures.mjs` (including
//   Polish diacritics `ąćęłńóśźż`) with zero `page.goto()` reloads, verifies `<50 ms` backend reset
//   time, deterministic fixed clock + Date mirror, motion suppression, zero IndexedDB persistence
//   writes, and zero cross-flow state leakage.

import { expect, test } from '@playwright/test';
import { DEFAULT_FLOW_FIXED_NOW_MS, buildFlowSnapshotJson } from './lib/flow-fixtures.mjs';
import {
  SNAPSHOT_KEY,
  assertNoMobileHorizontalOverflow,
  assertNoObjectObjectText,
  attachErrorCollectors,
  readPersistedSnapshot,
  startWasmSiteServer,
  waitForWasmAppBoot,
  wasmRpc,
} from './lib/wasm-app-helpers.mjs';

const BACKEND_RESET_BUDGET_MS = 50;

let siteServer;
let baseUrl;

test.beforeAll(async () => {
  siteServer = await startWasmSiteServer();
  baseUrl = siteServer.baseUrl;
});

test.afterAll(async () => {
  await siteServer?.close();
});

test('default browser boot keeps flow harness, fixed Date mirror, and motion suppression inert', async ({
  page,
}) => {
  const errors = attachErrorCollectors(page);
  const hostNow = Date.now();

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const probe = await page.evaluate(() => ({
    hasHarness: typeof window.__BRULION_FLOW_HARNESS__ !== 'undefined',
    hasNoMotionAttr: document.documentElement.hasAttribute('data-flow-no-motion'),
    nativeDateSource: Function.prototype.toString.call(Date),
    nowMs: Date.now(),
  }));

  expect(probe.hasHarness).toBe(false);
  expect(probe.hasNoMotionAttr).toBe(false);
  expect(probe.nativeDateSource).toContain('[native code]');
  expect(Math.abs(probe.nowMs - hostNow)).toBeLessThan(120_000);

  errors.assertClean();
});

test('warm tab switches canonical fixtures in place via resetForFlow (<50 ms backend) with zero cross-flow leakage', async ({
  page,
}, testInfo) => {
  const errors = attachErrorCollectors(page);
  const isMobile = testInfo.project.name === 'mobile';
  let mainFrameNavigations = 0;

  page.on('framenavigated', (frame) => {
    if (frame === page.mainFrame()) {
      mainFrameNavigations += 1;
    }
  });

  // Boot the compiled WASM app ONCE in a single tab with opt-in harness mode.
  await page.goto(`${baseUrl}/?flowHarness=1`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  expect(mainFrameNavigations).toBe(1);

  const bootHarness = await page.evaluate(() => {
    window.__BRULION_WARM_TAB_SENTINEL__ = 'single-load-ok';
    const rootStyle = getComputedStyle(document.documentElement);
    return {
      version: window.__BRULION_FLOW_HARNESS__?.version ?? null,
      active: window.__BRULION_FLOW_HARNESS__?.isActive() ?? false,
      noMotionAttr: document.documentElement.getAttribute('data-flow-no-motion'),
      durationSlow: rootStyle.getPropertyValue('--brulion-duration-slow').trim(),
    };
  });
  expect(bootHarness).toEqual({
    version: 1,
    active: true,
    noMotionAttr: 'true',
    durationSlow: '0ms',
  });

  // ---- Flow 1: qa-vault-pl at deterministic UTC noon (Europe/Warsaw) ----------------------------
  const qaPlJson = buildFlowSnapshotJson('qa-vault-pl', {
    fixedNow: DEFAULT_FLOW_FIXED_NOW_MS,
  });
  const res1 = await page.evaluate(
    ({ json, utcMs }) =>
      window.__BRULION_FLOW_HARNESS__.resetForFlow(json, {
        clockUtcMs: utcMs,
        timeZone: 'Europe/Warsaw',
        suppressMotion: true,
      }),
    { json: qaPlJson, utcMs: DEFAULT_FLOW_FIXED_NOW_MS },
  );

  expect(res1.ok).toBe(true);
  expect(res1.vaultPath).toBe('/brulion-web');
  expect(res1.language).toBe('pl');
  expect(res1.backendResetMs).toBeLessThan(BACKEND_RESET_BUDGET_MS);

  await expect(page.locator('html')).toHaveAttribute('lang', 'pl');
  const journal = page.getByTestId('journal-view');
  await expect(journal).toBeVisible();
  await expect(journal).toContainText('zażółć gęślą jaźń');
  const qaPolishPage = await wasmRpc(page, 'page.read', {
    pageId: 'Notatki/Długa strona z polskimi znakami.md',
  });
  expect(qaPolishPage.content).toContain('ąćęłńóśźż');

  const clock1 = await page.evaluate(() => ({
    now: Date.now(),
    iso: new Date().toISOString(),
  }));
  expect(clock1).toEqual({
    now: DEFAULT_FLOW_FIXED_NOW_MS,
    iso: '2026-12-22T12:00:00.000Z',
  });

  // Pollute Flow 1 UI state: open Command Palette modal, inject QA coverage, JS error log entry,
  // and a stored quick-capture draft.
  await page.keyboard.press('Control+k');
  await expect(page.locator('.b-modal--palette')).toBeVisible();

  const polluted = await page.evaluate(() => {
    window.__BRULION_QA_COVERAGE__?.recordOverlay('flow1-leak-overlay');
    window.__BRULION_QA_COVERAGE__?.recordDestination('flow1-leak-destination');
    window.dispatchEvent(new ErrorEvent('error', { message: 'flow1-synthetic-error' }));
    window.localStorage.setItem(
      'brulion.quickCapture.draft.v2:/brulion-web',
      'Niezapisany szkic z przepływu 1 (żółw)',
    );
    return {
      jsErrorsCount: window.__BRULION_JS_ERRORS__?.snapshot().count ?? 0,
      hasLeakOverlay:
        window.__BRULION_QA_COVERAGE__?.snapshot().overlays.includes('flow1-leak-overlay') ?? false,
    };
  });
  expect(polluted.jsErrorsCount).toBeGreaterThanOrEqual(1);
  expect(polluted.hasLeakOverlay).toBe(true);

  // ---- Flow 2: sync-conflicts (+1 day, UTC) in the SAME warm tab with ZERO page.goto() ----------
  const nextDayMs = DEFAULT_FLOW_FIXED_NOW_MS + 86_400_000;
  const syncConflictsJson = buildFlowSnapshotJson('sync-conflicts', {
    fixedNow: nextDayMs,
  });
  const res2 = await page.evaluate(
    ({ json, utcMs }) =>
      window.__BRULION_FLOW_HARNESS__.resetForFlow(json, {
        clockUtcMs: utcMs,
        timeZone: 'UTC',
        suppressMotion: true,
      }),
    { json: syncConflictsJson, utcMs: nextDayMs },
  );

  expect(res2.ok).toBe(true);
  expect(res2.vaultPath).toBe('/brulion-web');
  expect(res2.language).toBe('pl');
  expect(res2.backendResetMs).toBeLessThan(BACKEND_RESET_BUDGET_MS);

  // Prove zero page reloads occurred.
  expect(mainFrameNavigations).toBe(1);
  await expect(page.locator('.b-modal--palette')).toHaveCount(0);
  await expect(journal).toBeVisible();
  await expect(journal).toContainText('Plan wdrożenia');
  await expect(journal).toContainText('Żółć i Łódź');
  const conflictPlanPage = await wasmRpc(page, 'page.read', {
    pageId: 'Projekty/Plan wdrożenia.md',
  });
  expect(conflictPlanPage.content).toContain('ąćęłńóśźż');

  const flow2Check = await page.evaluate(() => ({
    sentinel: window.__BRULION_WARM_TAB_SENTINEL__,
    now: Date.now(),
    iso: new Date().toISOString(),
    jsErrors: window.__BRULION_JS_ERRORS__?.snapshot() ?? null,
    qaCoverage: window.__BRULION_QA_COVERAGE__?.snapshot() ?? null,
    storedCaptureDraft: window.localStorage.getItem('brulion.quickCapture.draft.v2:/brulion-web'),
  }));
  expect(flow2Check.sentinel).toBe('single-load-ok');
  expect(flow2Check.now).toBe(nextDayMs);
  expect(flow2Check.iso).toBe('2026-12-23T12:00:00.000Z');
  expect(flow2Check.jsErrors?.count).toBe(0);
  expect(flow2Check.jsErrors?.entries).toEqual([]);
  expect(flow2Check.qaCoverage?.overlays).not.toContain('flow1-leak-overlay');
  expect(flow2Check.qaCoverage?.destinations).not.toContain('flow1-leak-destination');
  expect(flow2Check.storedCaptureDraft).toBeNull();

  const conflictsRes = await wasmRpc(page, 'conflicts.list', {});
  expect(conflictsRes.conflicts.length).toBeGreaterThanOrEqual(2);

  // ---- Flow 3: cross-language switch (qa-vault-en) & Flow 4: empty ------------------------------
  const qaEnJson = buildFlowSnapshotJson('qa-vault-en', {
    fixedNow: DEFAULT_FLOW_FIXED_NOW_MS,
  });
  const res3 = await page.evaluate(
    ({ json, utcMs }) =>
      window.__BRULION_FLOW_HARNESS__.resetForFlow(json, {
        clockUtcMs: utcMs,
        timeZone: 'UTC',
      }),
    { json: qaEnJson, utcMs: DEFAULT_FLOW_FIXED_NOW_MS },
  );
  expect(res3.ok).toBe(true);
  expect(res3.language).toBe('en');
  expect(res3.backendResetMs).toBeLessThan(BACKEND_RESET_BUDGET_MS);
  await expect(page.locator('html')).toHaveAttribute('lang', 'en');
  await expect(journal).toContainText('zażółć gęślą jaźń');

  const emptyJson = buildFlowSnapshotJson('empty', {
    fixedNow: DEFAULT_FLOW_FIXED_NOW_MS,
  });
  const res4 = await page.evaluate(
    ({ json }) => window.__BRULION_FLOW_HARNESS__.resetForFlow(json),
    { json: emptyJson },
  );
  expect(res4.ok).toBe(true);
  expect(res4.language).toBe('pl');
  expect(res4.backendResetMs).toBeLessThan(BACKEND_RESET_BUDGET_MS);
  await expect(page.locator('html')).toHaveAttribute('lang', 'pl');
  const emptyTree = await wasmRpc(page, 'tree.list', {});
  expect(emptyTree.totalPages).toBe(0);

  // Harness mode must never write snapshots to localStorage or IndexedDB.
  const storedLocal = await page.evaluate((key) => window.localStorage.getItem(key), SNAPSHOT_KEY);
  expect(storedLocal).toBeNull();
  expect(await readPersistedSnapshot(page)).toBeNull();

  // Malformed snapshots fail closed without breaking the live tab.
  const malformedErr = await page.evaluate(async () => {
    try {
      await window.__BRULION_FLOW_HARNESS__.resetForFlow('{malformed');
      return null;
    } catch (err) {
      return err instanceof Error ? err.message : String(err);
    }
  });
  expect(malformedErr).toMatch(/Invalid VaultSnapshot JSON/i);

  // Clearing the fixed clock restores native live Date cleanly.
  const restoredDate = await page.evaluate(() => {
    window.__BRULION_FLOW_HARNESS__.setFixedClock(null, null);
    return {
      mirror: window.__BRULION_FLOW_HARNESS__.getFixedClock(),
      nativeDateSource: Function.prototype.toString.call(Date),
    };
  });
  expect(restoredDate.mirror).toBeNull();
  expect(restoredDate.nativeDateSource).toContain('[native code]');

  expect(mainFrameNavigations).toBe(1);
  await assertNoObjectObjectText(page);
  if (isMobile) {
    await assertNoMobileHorizontalOverflow(page, 'flow-reset-empty');
  }
  errors.assertClean();
});
