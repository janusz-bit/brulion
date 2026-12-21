// SPDX-License-Identifier: MIT
//
// Automated Android mobile QA sweep engine shared between `scripts/mobile-qa-sweep.mjs` and
// `tests/android/brulion.e2e.test.mjs`. Drives the real Tauri v2 Android app through `BrulionApp`
// (adb + WebView CDP), checks every reachable mobile view, all 20 Android Settings sections,
// mobile chrome overlays, and the 2-way pairwise option matrix, while capturing runtime errors,
// render errors, horizontal overflow diagnostics, screenshots, and `window.__BRULION_QA_COVERAGE__`.
//
// Zero external dependencies (Node 22 stdlib only).

import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { sleep } from './adb.mjs';
import { tid } from './app.mjs';
import {
  evaluateCoverage,
  evaluatePopupHealth,
  filterSurfaceEntries,
  generatePairwiseMatrix,
  loadSurfaceManifest,
  renderCoverageReportMarkdown,
} from './mobile-qa.mjs';
import { buildQaVaultSpec, seedQaVaultViaRpc } from './qa-vault.mjs';
import {
  applyLayoutIssues,
  createLayoutTracker,
  loadLayoutAllowList,
  validateLayoutAllowList,
} from './layout-health.mjs';

const PILL_DESTINATIONS = new Set(['journal', 'tasks', 'search', 'agents']);

/**
 * Reads the screen through the app's layout probe (`web/src/shell/layoutProbe.ts`, loaded on demand
 * by `window.__BRULION_QA_COVERAGE__.layoutProbe()`): horizontal overflow with its offenders, the
 * render error, the empty body, the popups, and the DESIGN.md findings (contrast, target size,
 * focus return, hover-only controls, unresolved placeholders). Desktop reads the same function
 * through `app state`. A build without the probe is reported as `probeMissing`: a bug, not a pass.
 */
export function inspectScreenHealth(app) {
  return app.evaluate(async () => {
    const probe = await window.__BRULION_QA_COVERAGE__?.layoutProbe?.();
    if (!probe) {
      return { probeMissing: true, innerWidth: window.innerWidth };
    }
    probe.startFocusTracking();
    return { ...probe.collectLayoutHealth(), innerWidth: window.innerWidth };
  });
}

/** Starts the probe's focus-return watch (idempotent; the page forgets it when it reloads). */
export function startLayoutFocusTracking(app) {
  return app
    .evaluate(async () => {
      const probe = await window.__BRULION_QA_COVERAGE__?.layoutProbe?.();
      probe?.startFocusTracking();
      return Boolean(probe);
    })
    .catch(() => false);
}

/** The focus findings the probe saw after `after` (a `seq`), for the surface just closed. */
function readFocusFindings(app, after) {
  return app.evaluate(async (since) => {
    const probe = await window.__BRULION_QA_COVERAGE__?.layoutProbe?.();
    return probe ? { findings: probe.collectFocusFindings(since) } : { probeMissing: true };
  }, after);
}

/**
 * Inspects an open mobile popup, dropdown, popover, or bottom sheet via WebView CDP: the probe
 * measures the bounding rect against the viewport, the placement attribute, fixed chrome drawn
 * over the popup, clipping ancestors, and `elementFromPoint` on every interactive control inside
 * to catch obscured options; `evaluatePopupHealth` judges it here.
 */
export async function inspectPopupHealth(
  app,
  selector,
  { id = selector, requireActionableItems = true, checkVerticalBounds = true } = {},
) {
  const raw = await app.evaluate(async (sel) => {
    const probe = await window.__BRULION_QA_COVERAGE__?.layoutProbe?.();
    return probe ? { popup: probe.inspectPopup(sel) } : { probeMissing: true };
  }, selector);

  if (raw.probeMissing) {
    return {
      ...evaluatePopupHealth({ objectName: id, rect: null, viewport: { width: 0, height: 0 }, items: [] }),
      issues: [`${id}: the app has no layout probe (window.__BRULION_QA_COVERAGE__.layoutProbe)`],
    };
  }
  const popup = raw.popup;
  if (!popup) {
    return evaluatePopupHealth({ objectName: id, rect: null, viewport: { width: 0, height: 0 }, items: [] });
  }
  return evaluatePopupHealth({
    objectName: popup.objectName || id,
    rect: popup.rect,
    viewport: popup.viewport,
    placement: popup.placement,
    items: popup.items,
    coveredBy: popup.coveredBy,
    clippedByAncestors: popup.clippedByAncestors,
    requireActionableItems,
    checkVerticalBounds,
  });
}

/** Attaches CDP listeners for uncaught JS exceptions and `console.error` calls. */
export function attachRuntimeTelemetry(app) {
  const errors = [];
  const offException = app.cdp.on('Runtime.exceptionThrown', (params) => {
    const detail = params?.exceptionDetails;
    const text = detail?.exception?.description ?? detail?.text ?? 'uncaught exception';
    errors.push({ kind: 'exception', message: String(text).slice(0, 500) });
  });
  const offConsole = app.cdp.on('Runtime.consoleAPICalled', (params) => {
    if (params?.type !== 'error') return;
    const text = (params.args ?? [])
      .map((arg) => arg.value ?? arg.description ?? arg.type)
      .join(' ');
    if (text.trim()) {
      errors.push({ kind: 'console.error', message: text.trim().slice(0, 500) });
    }
  });
  return {
    errors,
    takeSince(startIndex) {
      return errors.slice(startIndex);
    },
    detach() {
      offException();
      offConsole();
    },
  };
}

/**
 * Blurs any focused editor/search input and dismisses Android's soft keyboard when open
 * (`:root.mobile-keyboard-open` hides `.mobile-pill-wrap` on mobile while the IME is visible).
 */
async function dismissSoftKeyboard(app, adb) {
  await app
    .evaluate(() => {
      const active = document.activeElement;
      if (active && typeof active.blur === 'function' && active !== document.body) {
        active.blur();
      }
    })
    .catch(() => {});

  const isImeOpen = () =>
    app
      .evaluate(() => {
        if (document.documentElement.classList.contains('mobile-keyboard-open')) return true;
        const pill = document.querySelector('[data-testid="mobile-pill"]');
        if (!pill) return false;
        const r = pill.getBoundingClientRect();
        return r.width === 0 || r.height === 0;
      })
      .catch(() => false);

  if (!(await isImeOpen())) return;
  await sleep(300);
  if (!(await isImeOpen())) return;

  // Ask Android to hide the IME via KEYCODE_BACK only while the keyboard is actively open.
  for (let attempt = 0; attempt < 2; attempt += 1) {
    if (adb) {
      await adb.shell('input keyevent KEYCODE_BACK').catch(() => {});
    } else {
      await app.press('Escape').catch(() => {});
    }
    const cleared = await app
      .waitFor(
        () => {
          if (document.documentElement.classList.contains('mobile-keyboard-open')) return false;
          const pill = document.querySelector('[data-testid="mobile-pill"]');
          if (!pill) return true;
          const r = pill.getBoundingClientRect();
          return r.width > 0 && r.height > 0;
        },
        { timeoutMs: 4_000, message: 'soft keyboard to close' },
      )
      .then(() => true)
      .catch(() => false);
    if (cleared) return;
  }
}

/** Closes any open mobile drawer, inspector, overflow menu, or modal cleanly. */
async function settleToRootPill(app, adb, destination = 'journal') {
  // Close mobile drawer / inspector / modal overlays via Escape (at most 3 times).
  for (let i = 0; i < 3; i += 1) {
    const hasBlocking = await app.evaluate(() =>
      Boolean(
        document.querySelector(
          '[data-testid="mobile-drawer"], [data-testid="mobile-inspector"], [data-testid="mobile-overflow-menu"], [data-testid="vault-switcher-modal"], [data-testid="global-replace-modal"], [data-testid="notification-center-popover"], [data-testid="palette-close-btn"], [data-testid="switcher-close-btn"]',
        ),
      ),
    );
    if (!hasBlocking) break;
    await app.press('Escape');
    await sleep(200);
  }
  await dismissSoftKeyboard(app, adb);
  // The bottom mobile-pill is on every root screen, Agents/Projects included, and hides only while the
  // soft keyboard is up (dismissed above); when it is absent anyway, leave via the navigation drawer.
  const hasPill = await app.evaluate(() =>
    Boolean(document.querySelector('[data-testid="mobile-pill"]')),
  );
  if (hasPill) {
    await app.waitForSelector(`${tid('mobile-pill')} [data-destination="${destination}"]`, {
      timeoutMs: 15_000,
    });
    await app.tap(`${tid('mobile-pill')} [data-destination="${destination}"]`);
  } else {
    await app.waitForSelector(tid('mobile-avatar-btn'), { timeoutMs: 15_000 });
    await app.tap(tid('mobile-avatar-btn'));
    await app.waitForSelector(`${tid('mobile-drawer')} [data-destination="${destination}"]`, {
      timeoutMs: 15_000,
    });
    await app.tap(`${tid('mobile-drawer')} [data-destination="${destination}"]`);
  }
  await sleep(250);
}

/** Opens the mobile navigation drawer from a root pill screen. */
async function openMobileDrawer(app, adb) {
  await settleToRootPill(app, adb, 'journal');
  await app.waitForSelector(tid('mobile-avatar-btn'), { timeoutMs: 15_000 });
  await app.tap(tid('mobile-avatar-btn'));
  await app.waitForSelector(tid('mobile-drawer'), { timeoutMs: 15_000 });
}

/** Navigates to any mobile destination reachable from pill, drawer, seeded page, or PDF link. */
export async function navigateMobileDestination(
  app,
  dest,
  { adb = null, seededPageTitle = 'Brulion QA Przegląd' } = {},
) {
  if (PILL_DESTINATIONS.has(dest.id)) {
    await settleToRootPill(app, adb, dest.id);
    if (dest.testid) await app.waitForSelector(tid(dest.testid), { timeoutMs: 20_000 });
    return true;
  }

  if (dest.reach === 'drawer' || dest.reach === 'drawer-settings') {
    await openMobileDrawer(app, adb);
    const sel =
      dest.id === 'settings'
        ? tid('mobile-drawer-settings-btn')
        : `${tid('mobile-drawer')} [data-destination="${dest.id}"]`;
    const exists = await app.exists(sel);
    if (!exists) {
      await app.press('Escape');
      return false;
    }
    await app.tap(sel);
    await app.waitForGone(tid('mobile-drawer'), { timeoutMs: 10_000 }).catch(() => {});
    if (dest.testid) await app.waitForSelector(tid(dest.testid), { timeoutMs: 20_000 });
    return true;
  }

  if (dest.id === 'page') {
    await openMobileDrawer(app, adb);
    await app.waitForSelector(tid('mobile-drawer-tree'), { timeoutMs: 15_000 });
    const tapped = await app
      .tap({ text: seededPageTitle, within: tid('mobile-drawer-tree') }, { timeoutMs: 10_000 })
      .then(() => true)
      .catch(() => false);
    if (!tapped) {
      // Fall back to tapping the first visible page row inside the drawer tree.
      const firstRow = `${tid('mobile-drawer-tree')} .mobile-drawer__tree-row--page`;
      if (!(await app.exists(firstRow))) {
        await app.press('Escape');
        return false;
      }
      await app.tap(firstRow);
    }
    await app.waitForSelector(tid('page-mobile-top-row'), { timeoutMs: 20_000 });
    return true;
  }

  if (dest.id === 'pdf') {
    const openedPage = await navigateMobileDestination(
      app,
      { id: 'page', reach: 'drawer-page', testid: 'page-mobile-top-row' },
      { adb, seededPageTitle },
    );
    if (!openedPage) return false;
    await sleep(300);
    const pdfTapped = await app
      .tap({ text: 'qa-sample.pdf', within: 'main.shell-sheet' }, { timeoutMs: 8_000 })
      .then(() => true)
      .catch(() => false);
    if (!pdfTapped) return false;
    await app.waitForSelector(tid('pdf-view'), { timeoutMs: 20_000 });
    return true;
  }

  return false;
}

/** Opens Settings -> section list on mobile cleanly. */
async function ensureSettingsList(app, adb) {
  if (!(await app.exists(tid('settings-view')))) {
    await navigateMobileDestination(
      app,
      {
        id: 'settings',
        reach: 'drawer-settings',
        testid: 'settings-view',
      },
      { adb },
    );
  }
  if (!(await app.exists(tid('settings-nav-appearance')))) {
    if (await app.exists(tid('mobile-back-btn'))) {
      await app.tap(tid('mobile-back-btn'));
    } else if (await app.exists(tid('mobile-settings-back-crumb'))) {
      await app.tap(tid('mobile-settings-back-crumb'));
    }
    await app.waitForSelector(tid('settings-nav-appearance'), { timeoutMs: 15_000 });
  }
}

/** Applies one pairwise configuration row to the live Android app. */
async function applyMatrixProfile(app, adb, profile, current) {
  // 1. Theme & density via typed RPC (`theme.changed` updates CSS vars & store reactively).
  const wantDark = profile.theme === 'dark';
  if (current.theme !== profile.theme || current.density !== profile.density) {
    await app.rpc('theme.setAppearance', {
      themeMode: wantDark ? 'dark' : 'light',
      dark: wantDark,
      density: profile.density,
    });
    current.theme = profile.theme;
    current.density = profile.density;
    // Wait past the 320ms theme-switch veil transition before probing or screenshotting.
    await sleep(400);
  }

  // 2. Editor mode via typed RPC (`settings.changed` updates `state.settings.editorSourceMode`).
  const wantSource = profile.editorMode === 'source';
  if (current.editorMode !== profile.editorMode) {
    await app.rpc('settings.set', { patch: { editorSourceMode: wantSource } });
    current.editorMode = profile.editorMode;
    await sleep(150);
  }

  // 3. Language via real Settings -> Language tap so `useAppStore.language` & `document.lang` sync.
  if (current.language !== profile.language) {
    await ensureSettingsList(app, adb);
    await app.tap(tid('settings-nav-language'));
    await app.waitForSelector(tid(`settings-lang-${profile.language}`), { timeoutMs: 15_000 });
    await app.tap(tid(`settings-lang-${profile.language}`));
    await app.waitFor((lang) => document.documentElement.lang === lang, {
      args: [profile.language],
      timeoutMs: 10_000,
      message: `document language to become ${profile.language}`,
    });
    current.language = profile.language;
    await app.tap(tid('mobile-back-btn'));
    await app.waitForSelector(tid('settings-nav-appearance'), { timeoutMs: 15_000 });
  }

  // 4. Borderless sheet via real Settings -> Appearance switch toggle.
  if (current.borderlessSheet !== profile.borderlessSheet) {
    await ensureSettingsList(app, adb);
    await app.tap(tid('settings-nav-appearance'));
    await app.waitForSelector(tid('settings-borderless-sheet-toggle'), { timeoutMs: 15_000 });
    const checked = await app.evaluate(
      (sel) => document.querySelector(sel)?.getAttribute('aria-checked') === 'true',
      tid('settings-borderless-sheet-toggle'),
    );
    if (checked !== profile.borderlessSheet) {
      await app.tap(tid('settings-borderless-sheet-toggle'));
      await app.waitFor(
        (expected) => document.documentElement.dataset.borderlessSheet === expected,
        {
          args: [profile.borderlessSheet ? 'true' : 'false'],
          timeoutMs: 10_000,
          message: `borderlessSheet to become ${profile.borderlessSheet}`,
        },
      );
    }
    current.borderlessSheet = profile.borderlessSheet;
    await app.tap(tid('mobile-back-btn'));
    await app.waitForSelector(tid('settings-nav-appearance'), { timeoutMs: 15_000 });
  }

  // 5. Viewport orientation / narrow phone width via adb.
  if (current.viewport !== profile.viewport) {
    if (profile.viewport === 'portrait') {
      await adb.shell('wm size reset').catch(() => {});
      await adb.setRotation(0);
      await app.waitFor(() => window.innerWidth < window.innerHeight, {
        timeoutMs: 15_000,
        message: 'portrait viewport',
      });
    } else if (profile.viewport === 'landscape') {
      await adb.shell('wm size reset').catch(() => {});
      await adb.setRotation(1);
      await app.waitFor(() => window.innerWidth > window.innerHeight, {
        timeoutMs: 15_000,
        message: 'landscape viewport',
      });
    } else if (profile.viewport === 'narrow') {
      await adb.setRotation(0);
      await adb.shell('wm size 720x1600');
      await sleep(500);
      await app.waitFor(() => window.innerWidth < window.innerHeight, {
        timeoutMs: 15_000,
        message: 'narrow portrait viewport',
      });
    }
    current.viewport = profile.viewport;
    await sleep(350);
  }
}

/**
 * Runs the partially-automated Android mobile QA sweep and writes `qa-report.json` and
 * `qa-report.md` into `outDir`.
 */
export async function runAndroidQaSweep(
  app,
  adb,
  {
    domain = null,
    outDir,
    seed = true,
    includeMatrix = true,
    screenshots = true,
    maxMatrixProfiles = null,
    manifestPath,
    layoutAllowList = null,
  } = {},
) {
  const manifest = await loadSurfaceManifest(manifestPath);
  const filtered = filterSurfaceEntries(manifest, { domain, platform: 'android' });
  // The reviewed allow-list of layout findings (tests/android/layout-health-allow.json): only a
  // run of everything can say that an entry went stale.
  const allowList = validateLayoutAllowList(layoutAllowList ?? (await loadLayoutAllowList()), manifest);
  const layout = createLayoutTracker({
    list: allowList,
    platform: 'android',
    fullRun: domain === null && includeMatrix && !maxMatrixProfiles,
  });
  const probeResults = [];
  const anomalies = [];
  const observedMatrixRows = [];

  if (outDir) await mkdir(outDir, { recursive: true });

  // Capture initial appearance/language so we restore the app cleanly in `finally`.
  const initialSettings = await app.rpc('settings.get').catch(() => null);
  const initialBorderless = await app
    .evaluate(() => document.documentElement.dataset.borderlessSheet !== 'false')
    .catch(() => true);

  const telemetry = attachRuntimeTelemetry(app);

  // Reset in-app coverage tracker for a clean measurement of this sweep.
  await app.evaluate(() => window.__BRULION_QA_COVERAGE__?.reset()).catch(() => {});
  await startLayoutFocusTracking(app);
  layout.baseline(await readFocusFindings(app, 0).catch(() => null));

  /**
   * After an overlay was closed: did the focus come back? The probe judges it once the page has
   * settled; what it finds is an issue of the surface that was just closed.
   */
  const checkFocusAfterClose = async (bucket, id) => {
    await sleep(350);
    const read = await readFocusFindings(app, layout.lastSeq).catch(() => null);
    return layout.read(`${bucket}/${id}`, read, { kinds: ['focus-lost'] });
  };
  const applyFocusAfterClose = async (bucket, id) => {
    applyLayoutIssues(probeResults, anomalies, bucket, id, await checkFocusAfterClose(bucket, id));
  };

  let seeded = null;
  if (seed) {
    seeded = await seedQaVaultViaRpc(app, { spec: buildQaVaultSpec(), adb });
    // Brief settle so vault tree/index reflect seeded notes before tapping drawer tree.
    await sleep(600);
  }

  const recordHealth = async (bucket, id, shotName) => {
    const errStart = telemetry.errors.length;
    await sleep(250);
    const health = await inspectScreenHealth(app);
    const newErrors = telemetry.takeSince(errStart);
    const shotPath = screenshots ? await app.screenshot(shotName).catch(() => null) : null;
    const shotFile = shotPath ? path.basename(shotPath) : null;

    const issues = [];
    if (health.renderError) issues.push(`render-error: ${health.renderError}`);
    if (health.overflow) {
      issues.push(
        `horizontal overflow ${health.scrollWidth} > ${health.clientWidth} (${JSON.stringify(health.overflowing)})`,
      );
    }
    if (health.bodyLength === 0) issues.push('empty rendered document body');
    issues.push(...layout.read(`${bucket}/${id}`, health));
    for (const err of newErrors) {
      issues.push(`${err.kind}: ${err.message}`);
    }

    if (issues.length > 0) {
      for (const msg of issues) anomalies.push({ where: `${bucket}/${id}`, message: msg });
      probeResults.push({
        bucket,
        id,
        status: 'BUG',
        screenshot: shotFile,
        note: issues.join(' | '),
      });
    } else {
      probeResults.push({
        bucket,
        id,
        status: 'PASS',
        screenshot: shotFile,
        note: `OK (${health.clientWidth}px, 0 overflow, 0 errors)`,
      });
    }
    return { health, issues, shotFile };
  };

  try {
    // 1. Sweep every automated destination in scope.
    for (const dest of filtered.destinations) {
      if (dest.automated !== 'auto') continue;
      const errStart = telemetry.errors.length;
      try {
        const reached = await navigateMobileDestination(app, dest, { adb });
        if (!reached) {
          probeResults.push({
            bucket: 'destinations',
            id: dest.id,
            status: 'BLOCKED',
            note: `Destination entry point (${dest.reach}) not present in current state`,
          });
          continue;
        }
        await recordHealth('destinations', dest.id, `qa-dest-${dest.id}`);
      } catch (err) {
        const errs = telemetry.takeSince(errStart);
        const msg = [err.message, ...errs.map((e) => e.message)].join(' | ');
        anomalies.push({ where: `destinations/${dest.id}`, message: msg });
        const shotPath = screenshots
          ? await app.screenshot(`qa-dest-${dest.id}-ERR`).catch(() => null)
          : null;
        probeResults.push({
          bucket: 'destinations',
          id: dest.id,
          status: 'BUG',
          screenshot: shotPath ? path.basename(shotPath) : null,
          note: msg,
        });
        await settleToRootPill(app, adb, 'journal').catch(() => {});
      }
    }

    // 2. Sweep all Settings sections in scope (all 20 on Android).
    if (filtered.settingsSections.length > 0) {
      await ensureSettingsList(app, adb);
      for (const sec of filtered.settingsSections) {
        if (sec.automated !== 'auto') continue;
        try {
          await ensureSettingsList(app, adb);
          const navSel = tid(`settings-nav-${sec.id}`);
          if (!(await app.exists(navSel))) {
            probeResults.push({
              bucket: 'settingsSections',
              id: sec.id,
              status: 'BUG',
              note: `Missing navigation button ${navSel} in SettingsView`,
            });
            anomalies.push({ where: `settingsSections/${sec.id}`, message: `Missing ${navSel}` });
            continue;
          }
          await app.tap(navSel);
          await app.waitForSelector(tid('settings-content-pane'), { timeoutMs: 15_000 });
          await recordHealth('settingsSections', sec.id, `qa-settings-${sec.id}`);
          await app.tap(tid('mobile-back-btn'));
          await app.waitForSelector(tid('settings-nav-appearance'), { timeoutMs: 15_000 });
        } catch (err) {
          anomalies.push({ where: `settingsSections/${sec.id}`, message: err.message });
          probeResults.push({
            bucket: 'settingsSections',
            id: sec.id,
            status: 'BUG',
            note: err.message,
          });
          await settleToRootPill(app, adb, 'journal').catch(() => {});
        }
      }
    }

    // 3. Sweep automated mobile chrome surfaces & shell overlays in scope.
    const surfaceIds = new Set(filtered.surfaces.filter((s) => s.automated === 'auto').map((s) => s.id));
    if (surfaceIds.has('mobile-drawer')) {
      try {
        await openMobileDrawer(app, adb);
        await recordHealth('surfaces', 'mobile-drawer', 'qa-surface-mobile-drawer');
        await app.press('Escape');
        await app.waitForGone(tid('mobile-drawer')).catch(() => {});
        await applyFocusAfterClose('surfaces', 'mobile-drawer');
      } catch (err) {
        anomalies.push({ where: 'surfaces/mobile-drawer', message: err.message });
        probeResults.push({ bucket: 'surfaces', id: 'mobile-drawer', status: 'BUG', note: err.message });
      }
    }

    if (surfaceIds.has('mobile-inspector')) {
      try {
        await settleToRootPill(app, adb, 'journal');
        await app.tap(tid('mobile-inspector-btn'));
        await app.waitForSelector(tid('mobile-inspector'), { timeoutMs: 15_000 });
        await recordHealth('surfaces', 'mobile-inspector', 'qa-surface-mobile-inspector');
        await app.tap(tid('mobile-inspector-close'));
        await app.waitForGone(tid('mobile-inspector')).catch(() => {});
        await applyFocusAfterClose('surfaces', 'mobile-inspector');
      } catch (err) {
        anomalies.push({ where: 'surfaces/mobile-inspector', message: err.message });
        probeResults.push({ bucket: 'surfaces', id: 'mobile-inspector', status: 'BUG', note: err.message });
      }
    }

    if (surfaceIds.has('mobile-overflow-menu')) {
      try {
        await settleToRootPill(app, adb, 'journal');
        await app.tap(tid('mobile-overflow-btn'));
        await app.waitForSelector(tid('mobile-overflow-menu'), { timeoutMs: 15_000 });
        await recordHealth('surfaces', 'mobile-overflow-menu', 'qa-surface-mobile-overflow');
        await app.press('Escape');
        await app.waitForGone(tid('mobile-overflow-menu')).catch(() => {});
        await applyFocusAfterClose('surfaces', 'mobile-overflow-menu');
      } catch (err) {
        anomalies.push({ where: 'surfaces/mobile-overflow-menu', message: err.message });
        probeResults.push({ bucket: 'surfaces', id: 'mobile-overflow-menu', status: 'BUG', note: err.message });
      }
    }

    const autoOverlays = new Set(filtered.overlays.filter((o) => o.automated === 'auto').map((o) => o.id));
    const openOverflowItem = async (itemTestId, waitSel, overlayId, closeSel) => {
      try {
        await settleToRootPill(app, adb, overlayId === 'global-replace' ? 'search' : 'journal');
        await app.tap(tid('mobile-overflow-btn'));
        await app.waitForSelector(tid(itemTestId), { timeoutMs: 10_000 });
        await app.tap(tid(itemTestId));
        await app.waitForSelector(tid(waitSel), { timeoutMs: 15_000 });
        await recordHealth('overlays', overlayId, `qa-overlay-${overlayId}`);
        if (closeSel && (await app.exists(tid(closeSel)))) {
          await app.tap(tid(closeSel));
        } else {
          await app.press('Escape');
        }
        await sleep(200);
        await applyFocusAfterClose('overlays', overlayId);
      } catch (err) {
        anomalies.push({ where: `overlays/${overlayId}`, message: err.message });
        probeResults.push({ bucket: 'overlays', id: overlayId, status: 'BUG', note: err.message });
        await settleToRootPill(app, adb, 'journal').catch(() => {});
      }
    };

    if (autoOverlays.has('palette')) {
      await openOverflowItem('mobile-overflow-palette-btn', 'palette-close-btn', 'palette', 'palette-close-btn');
    }
    if (autoOverlays.has('switcher')) {
      await openOverflowItem('mobile-overflow-switcher-btn', 'switcher-close-btn', 'switcher', 'switcher-close-btn');
    }
    if (autoOverlays.has('notifications')) {
      await openOverflowItem('mobile-overflow-notifications-btn', 'notification-center-popover', 'notifications', null);
    }
    if (autoOverlays.has('global-replace')) {
      await openOverflowItem('mobile-overflow-replace-btn', 'global-replace-modal', 'global-replace', null);
    }
    if (autoOverlays.has('component-gallery')) {
      // Reached as a user reaches it: overflow menu -> Command Palette -> "Component gallery".
      try {
        await settleToRootPill(app, adb, 'journal');
        await app.tap(tid('mobile-overflow-btn'));
        await app.waitForSelector(tid('mobile-overflow-palette-btn'), { timeoutMs: 10_000 });
        await app.tap(tid('mobile-overflow-palette-btn'));
        await app.waitForSelector(tid('palette-close-btn'), { timeoutMs: 15_000 });
        await app.insertText('gallery');
        await app.tap(tid('cmd-component-gallery'));
        await app.waitForSelector(tid('component-gallery'), { timeoutMs: 15_000 });
        await recordHealth('overlays', 'component-gallery', 'qa-overlay-component-gallery');
        await app.tap(tid('component-gallery-close'));
        await app.waitForGone(tid('component-gallery')).catch(() => {});
      } catch (err) {
        anomalies.push({ where: 'overlays/component-gallery', message: err.message });
        probeResults.push({ bucket: 'overlays', id: 'component-gallery', status: 'BUG', note: err.message });
        await settleToRootPill(app, adb, 'journal').catch(() => {});
      }
    }
    if (autoOverlays.has('vault-switcher')) {
      try {
        await openMobileDrawer(app, adb);
        await app.tap(tid('mobile-vault-btn'));
        await app.waitForSelector(tid('vault-switcher-modal'), { timeoutMs: 15_000 });
        await recordHealth('overlays', 'vault-switcher', 'qa-overlay-vault-switcher');
        await app.press('Escape');
        await app.waitForGone(tid('vault-switcher-modal')).catch(() => {});
        await applyFocusAfterClose('overlays', 'vault-switcher');
      } catch (err) {
        anomalies.push({ where: 'overlays/vault-switcher', message: err.message });
        probeResults.push({ bucket: 'overlays', id: 'vault-switcher', status: 'BUG', note: err.message });
      }
    }

    // 3b. Sweep automated mobile menus, action sheets, and popovers.
    const autoMenus = new Set(
      (filtered.menus ?? []).filter((m) => m.automated === 'auto').map((m) => m.id),
    );
    const probeMobileMenu = async (
      id,
      { openFn, popupSelector, dismissFn = null, checkVerticalBounds = true, shotName },
    ) => {
      const errStart = telemetry.errors.length;
      try {
        await openFn();
        await app.waitForSelector(popupSelector, { timeoutMs: 15_000 });
        await sleep(250);
        const screenHealth = await inspectScreenHealth(app);
        const popupHealth = await inspectPopupHealth(app, popupSelector, {
          id,
          checkVerticalBounds,
        });
        const newErrors = telemetry.takeSince(errStart);
        const shotPath = screenshots ? await app.screenshot(shotName).catch(() => null) : null;
        const shotFile = shotPath ? path.basename(shotPath) : null;

        const issues = [...popupHealth.issues];
        if (screenHealth.renderError) issues.push(`render-error: ${screenHealth.renderError}`);
        if (screenHealth.overflow) {
          issues.push(
            `horizontal overflow ${screenHealth.scrollWidth} > ${screenHealth.clientWidth}`,
          );
        }
        issues.push(...layout.read(`menus/${id}`, screenHealth));
        for (const err of newErrors) issues.push(`${err.kind}: ${err.message}`);

        try {
          if (dismissFn) {
            await dismissFn();
          } else {
            await app.press('Escape');
          }
          await app.waitForGone(popupSelector, { timeoutMs: 10_000 });
          issues.push(...(await checkFocusAfterClose('menus', id)));
        } catch (err) {
          issues.push(`${id}: failed to dismiss (${err.message})`);
        }

        if (issues.length > 0) {
          for (const msg of issues) anomalies.push({ where: `menus/${id}`, message: msg });
          probeResults.push({
            bucket: 'menus',
            id,
            status: 'BUG',
            screenshot: shotFile,
            note: issues.join(' | '),
          });
        } else {
          probeResults.push({
            bucket: 'menus',
            id,
            status: 'PASS',
            screenshot: shotFile,
            note: `OK (${popupHealth.placement ? `placement=${popupHealth.placement}, ` : ''}actions=${popupHealth.actionableCount}, 0 clipped, 0 obscured)`,
          });
        }
      } catch (err) {
        const errs = telemetry.takeSince(errStart);
        const msg = [err.message, ...errs.map((e) => e.message)].join(' | ');
        anomalies.push({ where: `menus/${id}`, message: msg });
        const shotPath = screenshots ? await app.screenshot(`${shotName}-ERR`).catch(() => null) : null;
        probeResults.push({
          bucket: 'menus',
          id,
          status: 'BUG',
          screenshot: shotPath ? path.basename(shotPath) : null,
          note: msg,
        });
        await settleToRootPill(app, adb, 'journal').catch(() => {});
      }
    };

    const openMobileSeededPage = async () => {
      await navigateMobileDestination(
        app,
        { id: 'page', reach: 'drawer-page', testid: 'page-mobile-top-row' },
        { adb },
      );
      await sleep(250);
    };

    if (autoMenus.has('page-mobile-actions-sheet')) {
      await probeMobileMenu('page-mobile-actions-sheet', {
        openFn: async () => {
          await openMobileSeededPage();
          await app.tap(tid('page-mobile-actions-btn'));
        },
        popupSelector: tid('page-mobile-menu'),
        dismissFn: async () => {
          if (await app.exists(tid('page-mobile-menu-close'))) {
            await app.tap(tid('page-mobile-menu-close'));
          } else {
            await app.press('Escape');
          }
        },
        shotName: 'qa-menu-page-mobile-actions',
      });
    }

    if (autoMenus.has('block-context-menu')) {
      await probeMobileMenu('block-context-menu', {
        openFn: async () => {
          await openMobileSeededPage();
          await app.tap(
            { text: 'Zwykły blok QA do menu kontekstowego i slash (ąćęłńóśźż)', within: 'main.shell-sheet' },
            { timeoutMs: 10_000 },
          );
          const focusedActionSel = '.block-row[data-focused="true"] [data-testid^="block-actions-"]';
          await app.waitForSelector(focusedActionSel, { timeoutMs: 10_000 });
          await app.tap(focusedActionSel);
        },
        popupSelector: tid('block-menu'),
        shotName: 'qa-menu-block-context',
      });
      await dismissSoftKeyboard(app, adb).catch(() => {});
    }

    if (autoMenus.has('slash-command-menu')) {
      await probeMobileMenu('slash-command-menu', {
        openFn: async () => {
          await openMobileSeededPage();
          await app.tap(
            { text: 'Zwykły blok QA do menu kontekstowego i slash (ąćęłńóśźż)', within: 'main.shell-sheet' },
            { timeoutMs: 10_000 },
          );
          await app.waitForSelector(tid('mkb-slash'), { timeoutMs: 10_000 });
          await app.tap(tid('mkb-slash'));
        },
        popupSelector: tid('editor-autocomplete'),
        shotName: 'qa-menu-slash-command',
      });
      await app.press('Backspace').catch(() => {});
      await dismissSoftKeyboard(app, adb).catch(() => {});
    }

    if (autoMenus.has('journal-jump-popover')) {
      await probeMobileMenu('journal-jump-popover', {
        openFn: async () => {
          await settleToRootPill(app, adb, 'journal');
          await app.tap(tid('journal-jump-btn'));
        },
        popupSelector: tid('journal-jump-dialog'),
        shotName: 'qa-menu-journal-jump',
      });
    }

    if (autoMenus.has('tasks-filter-sort-panel')) {
      await probeMobileMenu('tasks-filter-sort-panel', {
        openFn: async () => {
          await settleToRootPill(app, adb, 'tasks');
          await app.tap(tid('tasks-filter-toggle'));
        },
        popupSelector: tid('tasks-filter-panel'),
        dismissFn: async () => {
          await app.tap(tid('tasks-filter-toggle'));
        },
        checkVerticalBounds: false,
        shotName: 'qa-menu-tasks-filter',
      });
    }

    if (autoMenus.has('calendar-add-event-popover')) {
      await probeMobileMenu('calendar-add-event-popover', {
        openFn: async () => {
          await navigateMobileDestination(
            app,
            { id: 'calendar', reach: 'drawer', testid: 'calendar-view' },
            { adb },
          );
          await app.tap(tid('calendar-add-btn'));
        },
        popupSelector: tid('calendar-add-dialog'),
        shotName: 'qa-menu-calendar-add',
      });
    }

    if (autoMenus.has('bases-columns-popover')) {
      await probeMobileMenu('bases-columns-popover', {
        openFn: async () => {
          await navigateMobileDestination(
            app,
            { id: 'bases', reach: 'drawer', testid: 'bases-view' },
            { adb },
          );
          await app.waitForSelector(tid('base-columns-btn'), { timeoutMs: 15_000 });
          await app.tap(tid('base-columns-btn'));
        },
        popupSelector: tid('base-columns-popover'),
        shotName: 'qa-menu-bases-columns',
      });
    }

    if (autoMenus.has('allpages-sort-filter-controls')) {
      await probeMobileMenu('allpages-sort-filter-controls', {
        openFn: async () => {
          await navigateMobileDestination(
            app,
            { id: 'allPages', reach: 'drawer', testid: 'all-pages-view' },
            { adb },
          );
          await app.waitForSelector(tid('allpages-sort-select'), { timeoutMs: 15_000 });
          // Phone uses the touch-first Select toggle so row checkboxes become visible 44 px targets.
          await app.waitForSelector(tid('allpages-select-toggle'), { timeoutMs: 10_000 });
          await app.tap(tid('allpages-select-toggle'));
          const selectingRowCheckSel = '.ap-list[data-selecting="true"] [data-testid^="allpages-row-check-"]';
          await app.waitForSelector(selectingRowCheckSel, { timeoutMs: 10_000 });
          await app.tap(selectingRowCheckSel);
          await app.waitForSelector(tid('allpages-bulk-bar'), { timeoutMs: 10_000 });
          await app.tap(tid('allpages-bulk-tag'));
        },
        popupSelector: tid('allpages-bulk-tag-popover'),
        shotName: 'qa-menu-allpages-bulk-tag',
      });
      if (await app.exists(tid('allpages-bulk-clear'))) {
        await app.tap(tid('allpages-bulk-clear')).catch(() => {});
      }
      if (await app.exists('[data-testid="allpages-select-toggle"][aria-pressed="true"]')) {
        await app.tap(tid('allpages-select-toggle')).catch(() => {});
      }
    }

    // 4. Pairwise option matrix sweep across probe destinations.
    if (includeMatrix) {
      const allProfiles = generatePairwiseMatrix(manifest.optionMatrix.dimensions);
      const profiles = maxMatrixProfiles ? allProfiles.slice(0, maxMatrixProfiles) : allProfiles;
      const probeDests = (manifest.optionMatrix.probeDestinations ?? ['journal', 'tasks', 'settings']).map(
        (id) => manifest.destinations.find((d) => d.id === id),
      ).filter(Boolean);

      const current = {
        theme: null,
        language: initialSettings?.language ?? 'pl',
        density: initialSettings?.density ?? 'comfortable',
        borderlessSheet: initialBorderless,
        editorMode: initialSettings?.editorSourceMode ? 'source' : 'outliner',
        viewport: 'portrait',
      };

      for (let i = 0; i < profiles.length; i += 1) {
        const profile = profiles[i];
        const tag = `p${i + 1}-${profile.theme}-${profile.language}-${profile.density}-${profile.viewport}`;
        await applyMatrixProfile(app, adb, profile, current);

        let profileOk = true;
        for (const dest of probeDests) {
          await navigateMobileDestination(app, dest, { adb });
          await sleep(250);
          const health = await inspectScreenHealth(app);
          if (health.renderError || health.overflow) {
            profileOk = false;
            anomalies.push({
              where: `matrix[${tag}]/${dest.id}`,
              message: health.renderError
                ? `render-error: ${health.renderError}`
                : `overflow ${health.scrollWidth} > ${health.clientWidth} (${JSON.stringify(health.overflowing)})`,
            });
            if (screenshots) await app.screenshot(`qa-matrix-${tag}-${dest.id}-ERR`).catch(() => {});
          }
          // Findings do not cost the profile its pairwise coverage: the report's layout gate
          // fails on any that no allow-list entry excuses.
          for (const message of layout.read(`matrix/${dest.id}`, health)) {
            anomalies.push({ where: `matrix[${tag}]/${dest.id}`, message });
          }
        }
        if (screenshots) {
          await navigateMobileDestination(app, probeDests[0], { adb });
          await app.screenshot(`qa-matrix-${tag}`).catch(() => {});
        }
        if (profileOk) {
          observedMatrixRows.push(profile);
        }
      }
    }
  } finally {
    // Always restore rotation, window size, appearance, language, and editor mode cleanly.
    await adb.shell('wm size reset').catch(() => {});
    await adb.setRotation(0).catch(() => {});
    if (initialSettings) {
      await app
        .rpc('theme.setAppearance', {
          themeMode: initialSettings.themeMode ?? (initialSettings.dark ? 'dark' : 'light'),
          dark: initialSettings.dark ?? true,
          density: initialSettings.density ?? 'comfortable',
        })
        .catch(() => {});
      await app
        .rpc('settings.set', {
          patch: {
            editorSourceMode: Boolean(initialSettings.editorSourceMode),
            language: initialSettings.language ?? 'pl',
          },
        })
        .catch(() => {});
    }
    await app
      .evaluate((borderless) => {
        window.localStorage.setItem('brulion.borderlessSheet', borderless ? 'true' : 'false');
        document.documentElement.dataset.borderlessSheet = borderless ? 'true' : 'false';
      }, initialBorderless)
      .catch(() => {});
    telemetry.detach();
  }

  const runtimeSnapshot = await app
    .evaluate(() => window.__BRULION_QA_COVERAGE__?.snapshot() ?? null)
    .catch(() => null);

  const report = evaluateCoverage(manifest, runtimeSnapshot, {
    domain,
    platform: 'android',
    probeResults,
    observedMatrixRows,
    anomalies,
    layout: layout.report(),
  });

  const markdown = renderCoverageReportMarkdown(report);
  if (outDir) {
    await writeFile(path.join(outDir, 'qa-report.json'), `${JSON.stringify(report, null, 2)}\n`);
    await writeFile(path.join(outDir, 'qa-report.md'), markdown);
  }

  return { report, markdown, seeded, runtimeSnapshot };
}
