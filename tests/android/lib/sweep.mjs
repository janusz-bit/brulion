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
  filterSurfaceEntries,
  generatePairwiseMatrix,
  loadSurfaceManifest,
  renderCoverageReportMarkdown,
} from './mobile-qa.mjs';
import { buildQaVaultSpec, seedQaVaultViaRpc } from './qa-vault.mjs';

const PILL_DESTINATIONS = new Set(['journal', 'tasks', 'search', 'agents']);

/**
 * Inspects the active document for horizontal overflow, visible render errors, and empty body.
 * When overflow occurs, lists up to 5 offending DOM elements to make bug triage immediate.
 */
export function inspectScreenHealth(app) {
  return app.evaluate(() => {
    const docEl = document.documentElement;
    const scrollWidth = docEl.scrollWidth;
    const clientWidth = docEl.clientWidth;
    const innerWidth = window.innerWidth;
    const renderErrorEl = document.querySelector('[data-testid="render-error"]');
    const renderErrorText = renderErrorEl ? renderErrorEl.innerText.trim().slice(0, 300) : null;
    const overflowing = [];
    if (scrollWidth > clientWidth + 1) {
      const limit = clientWidth + 1;
      for (const el of document.querySelectorAll('body *')) {
        const rect = el.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0) continue;
        if (rect.right > limit) {
          const testid = el.getAttribute('data-testid');
          const cls = typeof el.className === 'string' ? el.className.trim().split(/\s+/).slice(0, 2).join('.') : '';
          overflowing.push({
            tag: el.tagName.toLowerCase(),
            testid,
            cls,
            right: Math.round(rect.right),
            width: Math.round(rect.width),
          });
          if (overflowing.length >= 5) break;
        }
      }
    }
    return {
      scrollWidth,
      clientWidth,
      innerWidth,
      overflow: scrollWidth > clientWidth + 1,
      overflowing,
      renderError: renderErrorText,
      bodyLength: (document.body?.innerText ?? '').trim().length,
    };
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
          if (!pill) return false;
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
  await app.waitForSelector(`${tid('mobile-pill')} [data-destination="${destination}"]`, {
    timeoutMs: 15_000,
  });
  await app.tap(`${tid('mobile-pill')} [data-destination="${destination}"]`);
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
  } = {},
) {
  const manifest = await loadSurfaceManifest(manifestPath);
  const filtered = filterSurfaceEntries(manifest, { domain, platform: 'android' });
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
    if (autoOverlays.has('vault-switcher')) {
      try {
        await openMobileDrawer(app, adb);
        await app.tap(tid('mobile-vault-btn'));
        await app.waitForSelector(tid('vault-switcher-modal'), { timeoutMs: 15_000 });
        await recordHealth('overlays', 'vault-switcher', 'qa-overlay-vault-switcher');
        await app.press('Escape');
        await app.waitForGone(tid('vault-switcher-modal')).catch(() => {});
      } catch (err) {
        anomalies.push({ where: 'overlays/vault-switcher', message: err.message });
        probeResults.push({ bucket: 'overlays', id: 'vault-switcher', status: 'BUG', note: err.message });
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
  });

  const markdown = renderCoverageReportMarkdown(report);
  if (outDir) {
    await writeFile(path.join(outDir, 'qa-report.json'), `${JSON.stringify(report, null, 2)}\n`);
    await writeFile(path.join(outDir, 'qa-report.md'), markdown);
  }

  return { report, markdown, seeded, runtimeSnapshot };
}
