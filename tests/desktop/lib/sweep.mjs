// SPDX-License-Identifier: MIT
//
// Automated desktop QA sweep engine shared between `scripts/desktop-qa-sweep.mjs` and
// `tests/desktop/desktop-qa-sweep.test.mjs`. Drives the real Tauri v2 desktop app through its
// remote control protocol (`tests/desktop/lib/app.mjs` / `control.mjs` — socket on Linux/macOS,
// loopback TCP port on Windows), seeds the kitchen-sink QA vault, sweeps every automated desktop
// destination, all 19 desktop Settings sections, desktop chrome surfaces, automated overlays,
// Focus Mode, and the 8-profile 2-way pairwise option matrix, checking `layoutHealth` (zero
// `render-error`, zero horizontal overflow, the DESIGN.md findings against the reviewed allow-list
// of `tests/android/layout-health-allow.json`) and `qaCoverage`, and writing `qa-report.{md,json}`.
//
// Zero external dependencies (Node 22 stdlib only).

import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import {
  evaluateCoverage,
  evaluatePopupHealth,
  filterSurfaceEntries,
  generatePairwiseMatrix,
  loadSurfaceManifest,
  optionMatrixForPlatform,
  renderCoverageReportMarkdown,
} from '../../android/lib/mobile-qa.mjs';
import {
  applyLayoutIssues,
  createLayoutTracker,
  loadLayoutAllowList,
  validateLayoutAllowList,
} from '../../android/lib/layout-health.mjs';
import { buildQaVaultSpec, writeQaVaultToDir } from '../../android/lib/qa-vault.mjs';
import { canScreenshot, clickWhenShown, sleep, until } from './app.mjs';

/**
 * Wraps a raw `Control` socket (e.g. from `scripts/app-control.sh up`) with the subset of `App`
 * methods that `runDesktopQaSweep` uses.
 */
export function wrapControlAsApp(control) {
  return {
    control,
    state: () => control.call('state'),
    find: async (selector) => (await control.call('find', selector)).items,
    exists: async (selector) => (await control.call('find', selector)).items.length > 0,
    click: (target, options = {}) => clickWhenShown(control, target, options),
    type: (text) => control.call('type', { text }, 60_000),
    key: (sequence, count = 1) => control.call('key', { sequence, count }),
    waitFor: (condition, ms = 15_000) => control.call('waitFor', { ...condition, ms }, ms + 10_000),
    idle: (ms = 15_000) => control.call('waitFor', { idle: true, ms }, ms + 10_000),
    vault: async () => (await control.call('state')).vault.path,
    screenshot: async (file) => {
      if (!canScreenshot) return '';
      return (await control.call('screenshot', { path: file })).path;
    },
  };
}

/** Closes any open desktop popups/modals cleanly via Escape. */
async function closeAllPopups(app) {
  for (let i = 0; i < 4; i += 1) {
    const st = await app.state();
    if (!Array.isArray(st.openPopups) || st.openPopups.length === 0) return;
    await app.key('Escape');
    await sleep(150);
  }
}

/**
 * Opens a desktop hover toolbar, dropdown, popover, tooltip, or context menu and verifies:
 *   1. It renders inside the viewport without clipping (including bottom/right edge flip).
 *   2. Its interactive options are reachable (`obscured !== true`).
 *   3. `layoutHealth` has zero render errors, zero horizontal overflow, and zero clipped popups.
 *   4. It dismisses cleanly via `Escape`, outside click, or toggle button as configured.
 */
export async function verifyDesktopPopup(
  app,
  {
    id,
    openFn,
    popupSelector,
    anchorSelector = null,
    itemTypes = ['menuitem', 'option', 'button', 'checkbox', 'combobox', 'textbox'],
    dismissMode = 'escape',
    dismissFn = null,
    outsideClickFn = null,
    requireActionableItems = true,
    checkVerticalBounds = true,
    takeShot = null,
    shotName = null,
  },
) {
  const issues = [];
  let shotFile = null;
  let healthSummary = null;

  let anchorRect = null;
  if (anchorSelector) {
    const [anchor] = await app.find(anchorSelector).catch(() => []);
    if (anchor?.geometry) anchorRect = anchor.geometry;
  }

  await openFn();
  await app.waitFor(popupSelector, 15_000);
  await app.idle().catch(() => {});

  const [popup] = await app.find(popupSelector);
  if (!popup) {
    return {
      ok: false,
      issues: [`${id}: popup did not appear after open`],
      shotFile,
      health: null,
    };
  }

  let placement = null;
  if (popup.handle && typeof app.control?.call === 'function') {
    const inspected = await app.control
      .call('inspect', { handle: popup.handle, depth: 0, properties: true })
      .catch(() => null);
    placement = inspected?.root?.properties?.attributes?.['data-placement'] ?? null;
  }

  const itemByHandle = new Map();
  if (popup.handle && itemTypes.length > 0) {
    for (const type of itemTypes) {
      const found = await app.find({ within: popup.handle, type, limit: 80 }).catch(() => []);
      for (const item of found) {
        if (item?.handle && item.handle !== popup.handle) {
          itemByHandle.set(item.handle, item);
        }
      }
    }
  }
  const items = Array.from(itemByHandle.values());

  const st = await app.state();
  const viewport = st.window ?? { width: 1200, height: 800 };
  const layout = st.layoutHealth ?? { overflow: false, renderError: null, clippedPopups: [] };

  healthSummary = evaluatePopupHealth({
    objectName: popup.objectName || id,
    rect: popup.geometry,
    viewport,
    anchorRect,
    placement,
    items,
    requireActionableItems,
    checkVerticalBounds,
  });
  issues.push(...healthSummary.issues);

  if (layout.renderError) issues.push(`render-error: ${layout.renderError}`);
  if (layout.overflow) {
    issues.push(`horizontal overflow ${layout.scrollWidth} > ${layout.clientWidth}`);
  }
  if (Array.isArray(layout.clippedPopups) && layout.clippedPopups.length > 0) {
    const matching = layout.clippedPopups.filter(
      (p) => !popup.objectName || p.objectName === popup.objectName,
    );
    for (const bad of matching) {
      if (
        Array.isArray(bad.clippedEdges) &&
        bad.clippedEdges.length > 0 &&
        healthSummary.clippedEdges.length === 0
      ) {
        issues.push(
          `${bad.objectName || id}: layoutHealth reported clipped ${bad.clippedEdges.join('/')}`,
        );
      }
      if (
        Array.isArray(bad.obscuredItems) &&
        bad.obscuredItems.length > 0 &&
        healthSummary.obscuredItems.length === 0
      ) {
        issues.push(
          `${bad.objectName || id}: layoutHealth reported obscured ${bad.obscuredItems.join(', ')}`,
        );
      }
      if (Array.isArray(bad.coveredBy) && bad.coveredBy.length > 0) {
        issues.push(`${bad.objectName || id}: covered by fixed chrome (${bad.coveredBy.join(', ')})`);
      }
      if (Array.isArray(bad.clippedByAncestors) && bad.clippedByAncestors.length > 0) {
        issues.push(
          `${bad.objectName || id}: clipped by an ancestor (${bad.clippedByAncestors.join(', ')})`,
        );
      }
    }
  }

  if (takeShot && shotName) {
    shotFile = await takeShot(shotName);
  }

  try {
    if (dismissFn) {
      await dismissFn();
    } else if (dismissMode === 'outside-click' && outsideClickFn) {
      await outsideClickFn(popup.geometry);
    } else {
      await app.key('Escape');
    }
    await app.waitFor({ ...popupSelector, gone: true }, 10_000);
  } catch (err) {
    issues.push(`${id}: failed to dismiss via ${dismissMode} (${err.message})`);
  }

  if (dismissMode === 'escape+outside' && outsideClickFn && issues.length === 0) {
    try {
      await openFn();
      await app.waitFor(popupSelector, 15_000);
      const [reopened] = await app.find(popupSelector).catch(() => []);
      await outsideClickFn(reopened?.geometry ?? popup.geometry);
      await app.waitFor({ ...popupSelector, gone: true }, 10_000);
    } catch (err) {
      issues.push(`${id}: failed to dismiss via outside-click (${err.message})`);
    }
  }

  return {
    ok: issues.length === 0,
    issues,
    shotFile,
    health: healthSummary,
    // The page's whole reading while the popup was open: the sweep judges its DESIGN.md findings.
    layoutHealth: st.layoutHealth ?? null,
  };
}

/** Navigates the desktop app to any manifest destination using its native remote control. */
export async function navigateDesktopDestination(
  app,
  dest,
  {
    seededPageRef = 'Projekty/Brulion QA Przegląd',
    seededBase = 'QA-Tablica.base',
    seededCanvas = 'QA-Mapa.canvas',
    seededPdf = 'assets/qa-sample.pdf',
  } = {},
) {
  await closeAllPopups(app);

  if (dest.id === 'page') {
    await app.control.call('open', { ref: seededPageRef });
    await app.waitFor({ route: { view: 'page' } }, 20_000);
    await app.idle();
    return true;
  }

  if (dest.id === 'pdf') {
    await app.control.call('navigate', { route: { view: 'pdf', filePath: seededPdf } });
    await app.waitFor({ objectName: 'pdf-view' }, 20_000);
    await app.idle();
    return true;
  }

  if (dest.id === 'bases') {
    await app.control.call('navigate', { route: { view: 'bases', baseId: seededBase } });
    await app.waitFor({ objectName: 'bases-view' }, 20_000);
    await app.idle();
    return true;
  }

  if (dest.id === 'canvas') {
    await app.control.call('navigate', { route: { view: 'canvas', canvasId: seededCanvas } });
    await app.waitFor({ objectName: 'canvas-view' }, 20_000);
    await app.idle();
    return true;
  }

  await app.control.call('navigate', { route: dest.id });
  await app.waitFor({ route: dest.id }, 20_000);
  if (dest.testid && dest.id !== 'page') {
    await app.waitFor({ objectName: dest.testid }, 20_000).catch(() => {});
  }
  await app.idle();
  return true;
}

/** Switches desktop UI language through Settings -> Language so `useAppStore.language` syncs live. */
async function setDesktopLanguage(app, lang) {
  await closeAllPopups(app);
  await app.control.call('navigate', { route: 'settings' });
  await app.waitFor({ objectName: 'settings-view' }, 20_000);
  await app.click({ objectName: 'settings-nav-language' });
  await app.waitFor({ objectName: `settings-lang-${lang}` }, 15_000);
  await app.click({ objectName: `settings-lang-${lang}` });
  await until(
    async () => (await app.state()).language === lang,
    `desktop language to become ${lang}`,
    10_000,
  );
  await app.idle();
}

/** Toggles `borderlessSheet` through Settings -> Appearance when its switch differs from `enabled`. */
async function setDesktopBorderlessSheet(app, enabled) {
  await closeAllPopups(app);
  await app.control.call('navigate', { route: 'settings' });
  await app.waitFor({ objectName: 'settings-view' }, 20_000);
  await app.click({ objectName: 'settings-nav-appearance' });
  await app.waitFor({ objectName: 'settings-borderless-sheet-toggle' }, 15_000);
  const [toggle] = await app.find({ objectName: 'settings-borderless-sheet-toggle' });
  if (toggle && toggle.checked !== enabled) {
    await app.click({ handle: toggle.handle });
    await until(async () => {
      const [after] = await app.find({ objectName: 'settings-borderless-sheet-toggle' });
      return after?.checked === enabled;
    }, `borderlessSheet toggle to become ${enabled}`, 10_000);
  }
  await app.idle();
}

/** Applies one desktop pairwise option profile to the running desktop app. */
async function applyDesktopMatrixProfile(app, profile, current) {
  let themeChanged = false;
  if (current.theme !== profile.theme) {
    await app.control.call('set', { key: 'themeMode', value: profile.theme });
    current.theme = profile.theme;
    themeChanged = true;
  }
  if (current.density !== profile.density) {
    await app.control.call('set', { key: 'density', value: profile.density });
    current.density = profile.density;
  }
  if (current.editorMode !== profile.editorMode) {
    await app.control.call('set', {
      key: 'editorSourceMode',
      value: profile.editorMode === 'source',
    });
    current.editorMode = profile.editorMode;
  }
  if (current.vimMode !== profile.vimMode) {
    await app.control.call('set', { key: 'vimMode', value: profile.vimMode });
    current.vimMode = profile.vimMode;
  }
  if (current.language !== profile.language) {
    await setDesktopLanguage(app, profile.language);
    current.language = profile.language;
  }
  if (current.borderlessSheet !== profile.borderlessSheet) {
    await setDesktopBorderlessSheet(app, profile.borderlessSheet);
    current.borderlessSheet = profile.borderlessSheet;
  }
  if (themeChanged) {
    // Wait past the 320ms theme-switch veil animation before probing or screenshotting.
    await sleep(400);
  }
  await app.idle();
}

/**
 * Runs the partially-automated desktop QA sweep and writes `qa-report.json` and `qa-report.md`
 * into `outDir` (when provided).
 */
export async function runDesktopQaSweep(
  app,
  {
    domain = null,
    outDir = null,
    seed = true,
    includeMatrix = true,
    screenshots = true,
    maxMatrixProfiles = null,
    manifestPath,
    layoutAllowList = null,
  } = {},
) {
  const manifest = await loadSurfaceManifest(manifestPath);
  const filtered = filterSurfaceEntries(manifest, { domain, platform: 'desktop' });
  // The reviewed allow-list of layout findings (tests/android/layout-health-allow.json): only a
  // run of everything can say that an entry went stale.
  const allowList = validateLayoutAllowList(layoutAllowList ?? (await loadLayoutAllowList()), manifest);
  const layout = createLayoutTracker({
    list: allowList,
    platform: 'desktop',
    fullRun: domain === null && includeMatrix && !maxMatrixProfiles,
  });
  const probeResults = [];
  const anomalies = [];
  const observedMatrixRows = [];
  let shotIndex = 0;

  if (outDir) await mkdir(outDir, { recursive: true });

  const takeShot = async (name) => {
    if (!screenshots || !outDir || !canScreenshot) return null;
    const filename = `${String(++shotIndex).padStart(2, '0')}-${name.replace(/[^\w.-]+/g, '-')}.png`;
    const abs = path.resolve(outDir, filename);
    const saved = await app.screenshot(abs).catch(() => '');
    return saved ? filename : null;
  };

  // Capture initial settings so we restore the app cleanly in `finally`.
  const initialState = await app.state();
  const initialSettingsRes = await app.control.call('settings').catch(() => null);
  const settingMap = new Map(
    (initialSettingsRes?.settings ?? []).map((entry) => [entry.key, entry.value]),
  );
  const initialTheme = settingMap.get('themeMode') ?? (settingMap.get('dark') === false ? 'light' : 'dark');
  const initialDensity = settingMap.get('density') ?? 'comfortable';
  const initialEditorMode = settingMap.get('editorSourceMode') ? 'source' : 'outliner';
  const initialVimMode = Boolean(settingMap.get('vimMode'));
  const initialLanguage = initialState.language ?? settingMap.get('language') ?? 'pl';
  const initialBorderlessSheet =
    initialState.qaCoverage?.appearances?.at(-1)?.borderlessSheet ?? true;

  let seeded = null;
  if (seed) {
    const vaultDir = await app.vault();
    seeded = await writeQaVaultToDir(vaultDir, buildQaVaultSpec());
    // Wait for the filesystem watcher to index our seeded Polish note.
    await until(
      async () =>
        app.control
          .call('open', { ref: 'Projekty/Brulion QA Przegląd' })
          .then(() => true)
          .catch(() => false),
      'seeded QA page to be indexed',
      20_000,
    ).catch(() => {});
    await app.control.call('navigate', { route: 'journal' }).catch(() => {});
    await app.idle();
  }

  // An app that ran before this sweep may hold focus findings of its own: they are not the sweep's.
  layout.baseline(initialState.layoutHealth);

  /**
   * After an overlay was closed: did the focus come back? The probe judges it once the page has
   * settled; what it finds is an issue of the surface that was just closed.
   */
  const checkFocusAfterClose = async (bucket, id) => {
    await sleep(350);
    const st = await app.state().catch(() => null);
    return layout.read(`${bucket}/${id}`, st?.layoutHealth, { kinds: ['focus-lost'] });
  };
  const applyFocusAfterClose = async (bucket, id) => {
    applyLayoutIssues(probeResults, anomalies, bucket, id, await checkFocusAfterClose(bucket, id));
  };

  const recordHealth = async (bucket, id, shotName) => {
    await app.idle().catch(() => {});
    const st = await app.state();
    const health = st.layoutHealth ?? {
      scrollWidth: st.window?.width ?? 0,
      clientWidth: st.window?.width ?? 0,
      overflow: false,
      renderError: null,
      bodyLength: 1,
    };
    const shotFile = await takeShot(shotName);
    const issues = [];
    if (health.renderError) issues.push(`render-error: ${health.renderError}`);
    if (health.overflow) {
      issues.push(`horizontal overflow ${health.scrollWidth} > ${health.clientWidth}`);
    }
    if (health.bodyLength === 0) issues.push('empty rendered document body');
    issues.push(...layout.read(`${bucket}/${id}`, st.layoutHealth));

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
    return { health, issues, shotFile, state: st };
  };

  try {
    // 1. Sweep every automated desktop destination in scope (all 20 when domain === null).
    for (const dest of filtered.destinations) {
      if (dest.automated !== 'auto') continue;
      try {
        const reached = await navigateDesktopDestination(app, dest);
        if (!reached) {
          probeResults.push({
            bucket: 'destinations',
            id: dest.id,
            status: 'BLOCKED',
            note: `Destination entry point (${dest.reach}) unavailable`,
          });
          continue;
        }
        await recordHealth('destinations', dest.id, `qa-desktop-dest-${dest.id}`);
      } catch (err) {
        anomalies.push({ where: `destinations/${dest.id}`, message: err.message });
        const shotFile = await takeShot(`qa-desktop-dest-${dest.id}-ERR`);
        probeResults.push({
          bucket: 'destinations',
          id: dest.id,
          status: 'BUG',
          screenshot: shotFile,
          note: err.message,
        });
        await closeAllPopups(app).catch(() => {});
      }
    }

    // 2. Sweep all 19 desktop Settings sections in scope.
    if (filtered.settingsSections.length > 0) {
      await closeAllPopups(app);
      await app.control.call('navigate', { route: 'settings' });
      await app.waitFor({ objectName: 'settings-view' }, 20_000);
      await app.idle();

      for (const sec of filtered.settingsSections) {
        if (sec.automated !== 'auto') continue;
        try {
          const navName = `settings-nav-${sec.id}`;
          if (!(await app.exists({ objectName: navName }))) {
            anomalies.push({ where: `settingsSections/${sec.id}`, message: `Missing ${navName}` });
            probeResults.push({
              bucket: 'settingsSections',
              id: sec.id,
              status: 'BUG',
              note: `Missing navigation item ${navName} in SettingsView`,
            });
            continue;
          }
          await app.click({ objectName: navName });
          await app.waitFor({ objectName: 'settings-content-pane' }, 15_000);
          await recordHealth('settingsSections', sec.id, `qa-desktop-settings-${sec.id}`);
        } catch (err) {
          anomalies.push({ where: `settingsSections/${sec.id}`, message: err.message });
          probeResults.push({
            bucket: 'settingsSections',
            id: sec.id,
            status: 'BUG',
            note: err.message,
          });
        }
      }
    }

    // 3. Verify desktop chrome surfaces on Journal.
    if (filtered.surfaces.length > 0) {
      await closeAllPopups(app);
      await app.control.call('navigate', { route: 'journal' });
      await app.waitFor({ route: 'journal' }, 20_000);
      await app.idle();
      for (const surf of filtered.surfaces) {
        if (surf.automated !== 'auto') continue;
        const ok = surf.testid ? await app.exists({ objectName: surf.testid }) : true;
        if (ok) {
          probeResults.push({
            bucket: 'surfaces',
            id: surf.id,
            status: 'PASS',
            note: `Visible (${surf.testid})`,
          });
        } else {
          anomalies.push({ where: `surfaces/${surf.id}`, message: `Missing ${surf.testid}` });
          probeResults.push({
            bucket: 'surfaces',
            id: surf.id,
            status: 'BUG',
            note: `Expected ${surf.testid} on desktop viewport`,
          });
        }
      }
    }

    // 4. Sweep automated desktop shell overlays.
    const autoOverlays = new Set(
      filtered.overlays.filter((o) => o.automated === 'auto').map((o) => o.id),
    );
    const probeOverlay = async (overlayId, openFn, waitObjName = null) => {
      try {
        await closeAllPopups(app);
        await openFn();
        if (waitObjName) {
          await app.waitFor({ objectName: waitObjName }, 15_000);
        } else {
          await until(
            async () => {
              const st = await app.state();
              return Array.isArray(st.openPopups) && st.openPopups.length > 0;
            },
            `overlay ${overlayId} to open`,
            15_000,
          );
        }
        await recordHealth('overlays', overlayId, `qa-desktop-overlay-${overlayId}`);
        await closeAllPopups(app);
        await applyFocusAfterClose('overlays', overlayId);
      } catch (err) {
        anomalies.push({ where: `overlays/${overlayId}`, message: err.message });
        probeResults.push({
          bucket: 'overlays',
          id: overlayId,
          status: 'BUG',
          note: err.message,
        });
        await closeAllPopups(app).catch(() => {});
      }
    };

    const onJournal = async () => {
      await app.control.call('navigate', { route: 'journal' });
      await app.waitFor({ route: 'journal' }, 15_000);
      await app.idle();
    };

    if (autoOverlays.has('palette')) {
      await probeOverlay('palette', async () => {
        await onJournal();
        await app.key('Ctrl+K');
      });
    }
    if (autoOverlays.has('switcher')) {
      await probeOverlay('switcher', async () => {
        await onJournal();
        await app.key('Ctrl+O');
      });
    }
    if (autoOverlays.has('global-replace')) {
      await probeOverlay('global-replace', async () => {
        await app.control.call('navigate', { route: 'search' });
        await app.waitFor({ objectName: 'search-open-replace-btn' }, 15_000);
        await app.click({ objectName: 'search-open-replace-btn' });
      }, 'global-replace-modal');
    }

    if (autoOverlays.has('component-gallery')) {
      // A UI-only command (ipcUiCommands.json), the way `brulion-cli app command` runs it.
      await probeOverlay('component-gallery', async () => {
        await onJournal();
        await app.control.call('command', { id: 'component-gallery-open' });
      }, 'component-gallery');
    }

    const clickOverlayTriggers = [
      ['vault-switcher', 'pagetree-vault-btn', 'vault-switcher-modal'],
      ['template-picker', 'pagetree-new-from-template-btn', null],
      ['folder-action', 'pagetree-new-folder-btn', null],
      ['shortcuts', 'statusbar-shortcuts-btn', null],
      ['notifications', 'statusbar-notifications-btn', 'notification-center-popover'],
      ['maintenance', 'statusbar-maintenance-btn', null],
      ['theme-pages', 'statusbar-themes-btn', null],
      ['app-lock', 'statusbar-applock-settings-btn', null],
    ];
    for (const [overlayId, btnObjName, waitObjName] of clickOverlayTriggers) {
      if (!autoOverlays.has(overlayId)) continue;
      await probeOverlay(overlayId, async () => {
        await onJournal();
        await app.click({ objectName: btnObjName });
      }, waitObjName);
    }

    if (autoOverlays.has('conflicts')) {
      await onJournal();
      const hasConflictBtn = await app
        .waitFor({ objectName: 'statusbar-conflicts-btn' }, 3_000)
        .then(() => true)
        .catch(() => false);
      if (hasConflictBtn) {
        await probeOverlay('conflicts', async () => {
          await app.click({ objectName: 'statusbar-conflicts-btn' });
        });
      } else {
        await probeOverlay('conflicts', async () => {
          await app.control.call('navigate', { route: 'settings' });
          await app.waitFor({ objectName: 'settings-view' }, 20_000);
          await app.click({ objectName: 'settings-nav-sync' });
          await app.waitFor({ objectName: 'settings-open-conflicts-btn' }, 15_000);
          await app.click({ objectName: 'settings-open-conflicts-btn' });
        });
      }
    }

    // 4b. Sweep automated desktop hover toolbars, dropdowns, popovers, and context menus.
    const autoMenus = new Set(
      (filtered.menus ?? []).filter((m) => m.automated === 'auto').map((m) => m.id),
    );
    const recordMenuResult = (id, res) => {
      // What the page showed with the menu open is judged by DESIGN.md's rules too.
      const layoutIssues = layout.read(`menus/${id}`, res.layoutHealth);
      if (layoutIssues.length > 0) {
        res = { ...res, ok: false, issues: [...res.issues, ...layoutIssues] };
      }
      if (res.ok) {
        const meta = [
          res.health?.placement ? `placement=${res.health.placement}` : null,
          res.health?.flippedVertical ? 'flipped-vertical' : null,
          `actions=${res.health?.actionableCount ?? 0}`,
          '0 clipped, 0 obscured',
        ]
          .filter(Boolean)
          .join(', ');
        probeResults.push({
          bucket: 'menus',
          id,
          status: 'PASS',
          screenshot: res.shotFile ?? null,
          note: `OK (${meta})`,
        });
      } else {
        for (const msg of res.issues) anomalies.push({ where: `menus/${id}`, message: msg });
        probeResults.push({
          bucket: 'menus',
          id,
          status: 'BUG',
          screenshot: res.shotFile ?? null,
          note: res.issues.join(' | '),
        });
      }
    };

    const runMenuProbe = async (id, fn) => {
      try {
        await closeAllPopups(app);
        const res = await fn();
        await app.idle().catch(() => {});
        const focusIssues = await checkFocusAfterClose('menus', id);
        recordMenuResult(
          id,
          focusIssues.length > 0
            ? { ...res, ok: false, issues: [...res.issues, ...focusIssues] }
            : res,
        );
      } catch (err) {
        const shotFile = await takeShot(`qa-desktop-menu-${id}-ERR`);
        anomalies.push({ where: `menus/${id}`, message: err.message });
        probeResults.push({
          bucket: 'menus',
          id,
          status: 'BUG',
          screenshot: shotFile,
          note: err.message,
        });
        await closeAllPopups(app).catch(() => {});
      }
    };

    const openSeededOverviewPage = async () => {
      await navigateDesktopDestination(app, { id: 'page' });
      await app.waitFor({ objectName: 'page-view' }, 20_000);
      await app.idle();
    };

    // Bring an in-page element comfortably into the upper viewport before opening an in-flow
    // toolbar or popover so short CI runner displays (e.g. 1024x656 macOS, 1028x749 Windows) do
    // not leave the trigger perched right above the bottom status bar before the probe opens it.
    const scrollIntoUpperViewport = async (objectName, minClearanceBelow = 280) => {
      for (let attempt = 0; attempt < 4; attempt += 1) {
        const [el] = await app.find({ objectName }).catch(() => []);
        const st = await app.state().catch(() => null);
        const vh = st?.window?.height ?? 800;
        if (!el?.geometry || vh - el.geometry.y >= minClearanceBelow) return;
        const delta = Math.max(120, Math.round(minClearanceBelow - (vh - el.geometry.y) + 60));
        await app.control.call('scroll', { objectName: 'page-view', dy: delta }).catch(() => {});
        await app.idle().catch(() => {});
      }
    };

    const pointInsideRect = (x, y, rect, pad = 12) =>
      Boolean(
        rect &&
          x >= rect.x - pad &&
          x <= rect.x + rect.width + pad &&
          y >= rect.y - pad &&
          y <= rect.y + rect.height + pad,
      );

    const clickSafePageOutside = async (popupRect = null) => {
      const [pv] = await app.find({ objectName: 'page-view' });
      if (pv?.geometry) {
        const px = Math.round(pv.geometry.x + 12);
        const py = Math.round(pv.geometry.y + 12);
        if (!pointInsideRect(px, py, popupRect)) {
          await app.click({ x: px, y: py });
          return;
        }
      }
      if (popupRect && popupRect.x >= 40) {
        await app.click({
          x: Math.round(popupRect.x - 24),
          y: Math.max(24, Math.round(popupRect.y + 12)),
        });
        return;
      }
      const st = await app.state();
      const vw = st.window?.width ?? 1200;
      await app.click({ x: Math.max(80, Math.round(vw / 2)), y: 12 });
    };

    if (autoMenus.has('image-embed-toolbar')) {
      await runMenuProbe('image-embed-toolbar', async () => {
        await openSeededOverviewPage();
        await app.waitFor({ objectName: 'image-embed-0' }, 15_000);
        await app.waitFor({ objectName: 'image-toolbar-toggle-0' }, 15_000);
        await scrollIntoUpperViewport('image-embed-0', 220);
        return verifyDesktopPopup(app, {
          id: 'image-embed-toolbar',
          openFn: async () => {
            if (await app.exists({ objectName: 'link-hover-preview' })) {
              await app.key('Escape');
              await app
                .waitFor({ objectName: 'link-hover-preview', gone: true }, 5_000)
                .catch(() => {});
            }
            await app.click({ objectName: 'image-toolbar-toggle-0' });
          },
          popupSelector: { objectName: 'image-toolbar-0' },
          anchorSelector: { objectName: 'image-embed-0' },
          dismissMode: 'escape+outside',
          outsideClickFn: async () => {
            const [fig] = await app.find({ objectName: 'image-embed-0' });
            const st = await app.state();
            const vw = st.window?.width ?? 1200;
            if (fig?.geometry && fig.geometry.x + fig.geometry.width + 24 < vw - 16) {
              await app.click({
                x: Math.round(fig.geometry.x + fig.geometry.width + 24),
                y: Math.max(24, Math.round(fig.geometry.y + 12)),
              });
            } else {
              await clickSafePageOutside();
            }
          },
          takeShot,
          shotName: 'qa-desktop-menu-image-embed-toolbar',
        });
      });
    }

    if (autoMenus.has('rail-hover-tooltips')) {
      await runMenuProbe('rail-hover-tooltips', async () => {
        await onJournal();
        const [railBefore] = await app.find({ objectName: 'desktop-rail' });
        const [railNav] = await app.find({ objectName: 'desktop-rail-nav' });
        if (!railBefore || !railNav) {
          return { ok: false, issues: ['desktop-rail or desktop-rail-nav missing'], shotFile: null, health: null };
        }
        const navButtons = await app.find({ type: 'button', within: railNav.handle, limit: 30 });
        const journalBtn = navButtons[0];
        if (!journalBtn) {
          return { ok: false, issues: ['no navigation buttons inside desktop-rail-nav'], shotFile: null, health: null };
        }

        // 1. Pointer hover widens the rail cleanly without horizontal overflow.
        await app.click({ handle: journalBtn.handle });
        await app.idle().catch(() => {});
        const expandedInspect = await app.control
          .call('inspect', { handle: railBefore.handle, depth: 0, properties: true })
          .catch(() => null);
        const expandedAttr = expandedInspect?.root?.properties?.attributes?.['data-expanded'];
        const expandedWidth = expandedInspect?.root?.geometry?.width ?? 0;
        const hoverIssues = [];
        if (expandedAttr !== 'true' || expandedWidth <= railBefore.geometry.width) {
          hoverIssues.push(
            `desktop-rail did not expand on pointer enter (data-expanded=${expandedAttr}, width ${expandedWidth} vs ${railBefore.geometry.width})`,
          );
        }

        // Collapse rail by moving pointer outside it onto neutral journal-stream-meta left edge.
        const [meta] = await app.find({ objectName: 'journal-stream-meta' });
        if (meta?.geometry) {
          await app.click({
            x: Math.round(meta.geometry.x + 8),
            y: Math.round(meta.geometry.y + meta.geometry.height / 2),
          });
        }
        await app.idle().catch(() => {});

        // 2. Keyboard Tab focus on collapsed rail displays focus tooltip inside viewport and Escape closes it.
        const tipRes = await verifyDesktopPopup(app, {
          id: 'rail-hover-tooltips',
          openFn: async () => {
            const [navNow] = await app.find({ objectName: 'desktop-rail-nav' });
            const btnsNow = navNow
              ? await app.find({ type: 'button', within: navNow.handle, limit: 30 })
              : [];
            if (!btnsNow[0]) throw new Error('rail nav button missing before focus tooltip probe');
            await app.click({ handle: btnsNow[0].handle, device: 'touch' });
            await app.key('Tab');
          },
          popupSelector: { objectName: 'shell-rail-focus-tip' },
          requireActionableItems: false,
          dismissMode: 'escape',
          takeShot,
          shotName: 'qa-desktop-menu-rail-tooltip',
        });

        const allIssues = [...hoverIssues, ...tipRes.issues];
        return {
          ok: allIssues.length === 0,
          issues: allIssues,
          shotFile: tipRes.shotFile,
          health: tipRes.health,
        };
      });
    }

    if (autoMenus.has('block-context-menu')) {
      await runMenuProbe('block-context-menu', async () => {
        await openSeededOverviewPage();
        const openBlockMenu = async () => {
          await app.click({ text: 'Zwykły blok QA do menu kontekstowego', exact: false });
          const [pageView] = await app.find({ objectName: 'page-view' });
          const actionBtn = await until(async () => {
            const btns = await app.find({ type: 'button', within: pageView?.handle, limit: 200 });
            return btns.find((b) => b.objectName.startsWith('block-actions-')) ?? null;
          }, 'block-actions-* trigger to reveal on focused block', 10_000);
          await app.click({ handle: actionBtn.handle });
        };
        return verifyDesktopPopup(app, {
          id: 'block-context-menu',
          openFn: openBlockMenu,
          popupSelector: { objectName: 'block-menu' },
          dismissMode: 'escape+outside',
          outsideClickFn: clickSafePageOutside,
          takeShot,
          shotName: 'qa-desktop-menu-block-context-menu',
        });
      });
    }

    if (autoMenus.has('slash-command-menu')) {
      await runMenuProbe('slash-command-menu', async () => {
        await openSeededOverviewPage();
        try {
          return await verifyDesktopPopup(app, {
            id: 'slash-command-menu',
            openFn: async () => {
              await app.click({ text: 'Zwykły blok QA do menu kontekstowego', exact: false });
              await app.key('End');
              await app.type(' /');
            },
            popupSelector: { objectName: 'editor-autocomplete' },
            dismissMode: 'escape',
            takeShot,
            shotName: 'qa-desktop-menu-slash-command-menu',
          });
        } finally {
          await app.key('Backspace', 2).catch(() => {});
          await app.key('Escape').catch(() => {});
        }
      });
    }

    if (autoMenus.has('page-more-menu')) {
      await runMenuProbe('page-more-menu', async () => {
        await openSeededOverviewPage();
        return verifyDesktopPopup(app, {
          id: 'page-more-menu',
          openFn: async () => {
            await app.click({ objectName: 'page-desktop-more-btn' });
          },
          popupSelector: { objectName: 'page-desktop-more-menu' },
          anchorSelector: { objectName: 'page-desktop-more-btn' },
          dismissMode: 'escape+outside',
          outsideClickFn: clickSafePageOutside,
          takeShot,
          shotName: 'qa-desktop-menu-page-more-menu',
        });
      });
    }

    if (autoMenus.has('page-icon-cover-popover')) {
      await runMenuProbe('page-icon-cover-popover', async () => {
        await openSeededOverviewPage();
        return verifyDesktopPopup(app, {
          id: 'page-icon-cover-popover',
          openFn: async () => {
            await app.click({ objectName: 'page-desktop-more-btn' });
            await app.waitFor({ objectName: 'page-icon-cover-btn' }, 10_000);
            await app.click({ objectName: 'page-icon-cover-btn' });
          },
          popupSelector: { objectName: 'page-icon-cover-popover' },
          dismissMode: 'escape',
          takeShot,
          shotName: 'qa-desktop-menu-page-icon-cover',
        });
      });
    }

    if (autoMenus.has('table-column-popover')) {
      await runMenuProbe('table-column-popover', async () => {
        await openSeededOverviewPage();
        return verifyDesktopPopup(app, {
          id: 'table-column-popover',
          openFn: async () => {
            await app.waitFor({ objectName: 'itable-cell-0-0' }, 15_000);
            await scrollIntoUpperViewport('itable-cell-0-0', 360);
            await app.click({ objectName: 'itable-cell-0-0' });
            await app.waitFor({ objectName: 'itable-col-menu-0' }, 10_000);
            await app.click({ objectName: 'itable-col-menu-0' });
          },
          popupSelector: { objectName: 'itable-sort-filter-popover' },
          anchorSelector: { objectName: 'itable-col-menu-0' },
          dismissMode: 'escape',
          takeShot,
          shotName: 'qa-desktop-menu-table-column-popover',
        });
      });
    }

    if (autoMenus.has('journal-jump-popover')) {
      await runMenuProbe('journal-jump-popover', async () => {
        await onJournal();
        return verifyDesktopPopup(app, {
          id: 'journal-jump-popover',
          openFn: async () => {
            await app.click({ objectName: 'journal-jump-btn' });
          },
          popupSelector: { objectName: 'journal-jump-dialog' },
          anchorSelector: { objectName: 'journal-jump-btn' },
          dismissMode: 'escape',
          takeShot,
          shotName: 'qa-desktop-menu-journal-jump',
        });
      });
    }

    if (autoMenus.has('tasks-filter-sort-panel')) {
      await runMenuProbe('tasks-filter-sort-panel', async () => {
        await navigateDesktopDestination(app, { id: 'tasks', testid: 'tasks-view' });
        return verifyDesktopPopup(app, {
          id: 'tasks-filter-sort-panel',
          openFn: async () => {
            await app.click({ objectName: 'tasks-filter-toggle' });
          },
          popupSelector: { objectName: 'tasks-filter-panel' },
          anchorSelector: { objectName: 'tasks-filter-toggle' },
          dismissMode: 'toggle',
          dismissFn: async () => {
            await app.click({ objectName: 'tasks-filter-toggle' });
          },
          checkVerticalBounds: false,
          takeShot,
          shotName: 'qa-desktop-menu-tasks-filter-panel',
        });
      });
    }

    if (autoMenus.has('task-status-menu')) {
      await runMenuProbe('task-status-menu', async () => {
        await navigateDesktopDestination(app, { id: 'tasks', testid: 'tasks-view' });
        const [tasksView] = await app.find({ objectName: 'tasks-view' });
        const checkboxes = await app.find({ type: 'checkbox', within: tasksView?.handle, limit: 20 });
        if (!checkboxes[0]) {
          return { ok: false, issues: ['no task checkbox found in tasks-view'], shotFile: null, health: null };
        }
        return verifyDesktopPopup(app, {
          id: 'task-status-menu',
          openFn: async () => {
            await app.click({ handle: checkboxes[0].handle, button: 'right' });
          },
          popupSelector: { objectName: 'task-status-menu' },
          dismissMode: 'escape',
          takeShot,
          shotName: 'qa-desktop-menu-task-status',
        });
      });
    }

    if (autoMenus.has('calendar-add-event-popover')) {
      await runMenuProbe('calendar-add-event-popover', async () => {
        await navigateDesktopDestination(app, { id: 'calendar', testid: 'calendar-view' });
        return verifyDesktopPopup(app, {
          id: 'calendar-add-event-popover',
          openFn: async () => {
            await app.click({ objectName: 'calendar-add-btn' });
          },
          popupSelector: { objectName: 'calendar-add-dialog' },
          anchorSelector: { objectName: 'calendar-add-btn' },
          dismissMode: 'escape',
          takeShot,
          shotName: 'qa-desktop-menu-calendar-add',
        });
      });
    }

    if (autoMenus.has('bases-columns-popover')) {
      await runMenuProbe('bases-columns-popover', async () => {
        await navigateDesktopDestination(app, { id: 'bases', testid: 'bases-view' });
        return verifyDesktopPopup(app, {
          id: 'bases-columns-popover',
          openFn: async () => {
            await app.waitFor({ objectName: 'base-columns-btn' }, 15_000);
            await app.click({ objectName: 'base-columns-btn' });
          },
          popupSelector: { objectName: 'base-columns-popover' },
          anchorSelector: { objectName: 'base-columns-btn' },
          dismissMode: 'escape',
          takeShot,
          shotName: 'qa-desktop-menu-bases-columns',
        });
      });
    }

    if (autoMenus.has('allpages-sort-filter-controls')) {
      await runMenuProbe('allpages-sort-filter-controls', async () => {
        await navigateDesktopDestination(app, { id: 'allPages', testid: 'all-pages-view' });
        const [sortSelect] = await app.find({ objectName: 'allpages-sort-select' });
        const [sortDir] = await app.find({ objectName: 'allpages-sort-direction' });
        const extraIssues = [];
        if (!sortSelect || sortSelect.obscured) extraIssues.push('allpages-sort-select missing or obscured');
        if (!sortDir || sortDir.obscured) extraIssues.push('allpages-sort-direction missing or obscured');

        const [allPagesView] = await app.find({ objectName: 'all-pages-view' });
        const checks = await app.find({
          type: 'checkbox',
          within: allPagesView?.handle,
          visibleOnly: false,
          limit: 50,
        });
        const rowCheck = checks.find((c) => c.objectName.startsWith('allpages-row-check-'));
        if (!rowCheck) {
          return {
            ok: false,
            issues: [...extraIssues, 'no allpages-row-check-* checkbox found'],
            shotFile: null,
            health: null,
          };
        }

        await app.control.call('setProperty', { handle: rowCheck.handle, name: 'checked', value: true });
        await app.waitFor({ objectName: 'allpages-bulk-bar' }, 10_000);
        let popRes;
        try {
          popRes = await verifyDesktopPopup(app, {
            id: 'allpages-sort-filter-controls',
            openFn: async () => {
              await app.click({ objectName: 'allpages-bulk-tag' });
            },
            popupSelector: { objectName: 'allpages-bulk-tag-popover' },
            anchorSelector: { objectName: 'allpages-bulk-tag' },
            dismissMode: 'escape',
            takeShot,
            shotName: 'qa-desktop-menu-allpages-bulk-tag',
          });
        } finally {
          await app.click({ objectName: 'allpages-bulk-clear' }).catch(() => {});
          await app.waitFor({ objectName: 'allpages-bulk-bar', gone: true }, 10_000).catch(() => {});
        }
        const issues = [...extraIssues, ...popRes.issues];
        return { ok: issues.length === 0, issues, shotFile: popRes.shotFile, health: popRes.health };
      });
    }

    if (autoMenus.has('pagetree-context-menu')) {
      await runMenuProbe('pagetree-context-menu', async () => {
        await onJournal();
        const [tree] = await app.find({ objectName: 'page-tree' });
        if (!tree) {
          return { ok: false, issues: ['page-tree not visible'], shotFile: null, health: null };
        }
        let rows = await app.find({ text: 'Fiszki QA', within: tree.handle });
        if (rows.length === 0) {
          rows = await app.find({ text: 'Brulion QA Przegląd', within: tree.handle });
        }
        if (rows.length === 0) {
          rows = await app.find({ text: 'Projekty', within: tree.handle });
        }
        if (!rows[0]) {
          return { ok: false, issues: ['no seeded row found in page-tree for context menu'], shotFile: null, health: null };
        }
        return verifyDesktopPopup(app, {
          id: 'pagetree-context-menu',
          openFn: async () => {
            await app.click({ handle: rows[0].handle, button: 'right' });
          },
          popupSelector: { objectName: 'pagetree-context-menu' },
          dismissMode: 'escape',
          takeShot,
          shotName: 'qa-desktop-menu-pagetree-context',
        });
      });
    }

    if (autoMenus.has('tab-context-menu')) {
      await runMenuProbe('tab-context-menu', async () => {
        await onJournal();
        const [strip] = await app.find({ objectName: 'tab-strip' });
        const tabs = strip ? await app.find({ type: 'tab', within: strip.handle }) : [];
        if (!tabs[0]) {
          return { ok: false, issues: ['no tab found in tab-strip'], shotFile: null, health: null };
        }
        return verifyDesktopPopup(app, {
          id: 'tab-context-menu',
          openFn: async () => {
            await app.click({ handle: tabs[0].handle, button: 'right' });
          },
          popupSelector: { objectName: 'tab-context-menu' },
          dismissMode: 'escape',
          takeShot,
          shotName: 'qa-desktop-menu-tab-context',
        });
      });
    }

    // 5. Native desktop checks (Focus Mode F8 + keyboard shortcuts).
    const autoNative = new Set(
      filtered.nativeDesktop.filter((n) => n.automated === 'auto').map((n) => n.id),
    );
    if (autoNative.has('desktop-focus-mode')) {
      const prevBorderless =
        (await app.state().catch(() => null))?.qaCoverage?.appearances?.at(-1)?.borderlessSheet ??
        initialBorderlessSheet;
      let inFocusMode = false;
      try {
        const focusIssues = [];
        const focusMetrics = [];

        const measureFocusSurface = async ({
          modeLabel,
          viewObjectName,
          sampleText = null,
        }) => {
          const st = await app.state();
          const viewportWidth = st.window?.width ?? 1200;
          const minColumnWidth = Math.min(500, Math.max(240, viewportWidth - 140));
          const minTextWidth = Math.min(400, Math.max(200, viewportWidth - 160));

          const [viewEl] = await app.find({ objectName: viewObjectName });
          if (!viewEl) {
            focusIssues.push(`${modeLabel}: missing ${viewObjectName} in Focus Mode`);
            return;
          }

          const [appendBtn] = await app.find({
            objectName: 'outliner-append-trigger',
            within: viewEl.handle,
          });
          const blockContents = await app.find({
            type: 'presentation',
            within: viewEl.handle,
            limit: 10,
          });
          const colEl = blockContents[0] ?? appendBtn;
          const colWidth = colEl?.geometry?.width ?? 0;
          if (!colEl || colWidth < minColumnWidth) {
            focusIssues.push(
              `${modeLabel}: block column collapsed to ${colWidth}px (expected >= ${minColumnWidth}px on ${viewportWidth}px viewport)`,
            );
          }

          if (sampleText) {
            const [textEl] = await app.find({
              text: sampleText,
              within: viewEl.handle,
            });
            const textWidth = textEl?.geometry?.width ?? 0;
            const textHeight = textEl?.geometry?.height ?? 0;
            if (!textEl || textWidth < minTextWidth) {
              focusIssues.push(
                `${modeLabel}: text block "${sampleText}" collapsed to ${textWidth}x${textHeight}px (expected width >= ${minTextWidth}px)`,
              );
            } else {
              focusMetrics.push(`${modeLabel}=${colWidth}px(text ${textWidth}px)`);
            }
          } else if (blockContents[0]) {
            const spans = await app.find({
              type: 'span',
              within: blockContents[0].handle,
              limit: 5,
            });
            const textSpan = spans.find((s) => (s.text ?? '').trim().length >= 20) ?? spans[0];
            const textWidth = textSpan?.geometry?.width ?? 0;
            const textHeight = textSpan?.geometry?.height ?? 0;
            if (textSpan && (textSpan.text ?? '').trim().length >= 30 && textWidth < minTextWidth) {
              focusIssues.push(
                `${modeLabel}: first journal text span collapsed to ${textWidth}x${textHeight}px (expected width >= ${minTextWidth}px)`,
              );
            } else {
              focusMetrics.push(
                textSpan ? `${modeLabel}=${colWidth}px(text ${textWidth}px)` : `${modeLabel}=${colWidth}px`,
              );
            }
          } else if (colEl) {
            focusMetrics.push(`${modeLabel}=${colWidth}px`);
          }
        };

        for (const borderless of [true, false]) {
          const sheetTag = borderless ? 'borderless' : 'framed';
          await setDesktopBorderlessSheet(app, borderless);
          await onJournal();
          await app.key('F8');
          inFocusMode = true;
          await app.waitFor({ objectName: 'desktop-rail', gone: true }, 10_000);
          await app.idle().catch(() => {});

          await measureFocusSurface({
            modeLabel: `journal[${sheetTag}]`,
            viewObjectName: 'journal-view',
          });

          if (seed) {
            await app.control.call('open', { ref: 'Projekty/Brulion QA Przegląd' });
            await app.waitFor({ objectName: 'page-view' }, 20_000);
            await app.idle().catch(() => {});
            await measureFocusSurface({
              modeLabel: `page[${sheetTag}]`,
              viewObjectName: 'page-view',
              sampleText: 'Zwykły blok QA',
            });
          }

          await app.key('F8');
          inFocusMode = false;
          await app.waitFor({ objectName: 'desktop-rail' }, 10_000);
          await app.idle().catch(() => {});
        }

        await setDesktopBorderlessSheet(app, prevBorderless);
        await onJournal();
        await app.key('F8');
        inFocusMode = true;
        await app.waitFor({ objectName: 'desktop-rail', gone: true }, 10_000);
        const healthRes = await recordHealth(
          'nativeDesktop',
          'desktop-focus-mode',
          'qa-desktop-focus-mode',
        );
        await app.key('F8');
        inFocusMode = false;
        await app.waitFor({ objectName: 'desktop-rail' }, 10_000);

        const focusEntry = probeResults.at(-1);
        if (focusIssues.length > 0) {
          for (const msg of focusIssues) {
            anomalies.push({ where: 'nativeDesktop/desktop-focus-mode', message: msg });
          }
          if (focusEntry && focusEntry.id === 'desktop-focus-mode') {
            focusEntry.status = 'BUG';
            focusEntry.note = [...healthRes.issues, ...focusIssues].join(' | ');
          }
        } else if (
          focusEntry &&
          focusEntry.id === 'desktop-focus-mode' &&
          focusEntry.status === 'PASS' &&
          focusMetrics.length > 0
        ) {
          focusEntry.note = `${focusEntry.note}; Focus Mode widths: ${focusMetrics.join(', ')}`;
        }
      } catch (err) {
        anomalies.push({ where: 'nativeDesktop/desktop-focus-mode', message: err.message });
        probeResults.push({
          bucket: 'nativeDesktop',
          id: 'desktop-focus-mode',
          status: 'BUG',
          note: err.message,
        });
        if (
          inFocusMode &&
          (await app.find({ objectName: 'desktop-rail' }).catch(() => [])).length === 0
        ) {
          await app.key('F8').catch(() => {});
        }
        await setDesktopBorderlessSheet(app, prevBorderless).catch(() => {});
      }
    }
    if (autoNative.has('desktop-keyboard-shortcuts')) {
      try {
        await onJournal();
        await app.key('Ctrl+K');
        await until(
          async () => (await app.state()).openPopups?.some((p) => p.type === 'dialog'),
          'Command Palette dialog to open on Ctrl+K',
          10_000,
        );
        await app.key('Escape');
        await until(
          async () => ((await app.state()).openPopups?.length ?? 0) === 0,
          'Command Palette dialog to close on Escape',
          10_000,
        );
        await app.key('Ctrl+O');
        await until(
          async () => (await app.state()).openPopups?.some((p) => p.type === 'dialog'),
          'Quick Switcher dialog to open on Ctrl+O',
          10_000,
        );
        await app.key('Escape');
        await until(
          async () => ((await app.state()).openPopups?.length ?? 0) === 0,
          'Quick Switcher dialog to close on Escape',
          10_000,
        );
        probeResults.push({
          bucket: 'nativeDesktop',
          id: 'desktop-keyboard-shortcuts',
          status: 'PASS',
          note: 'Ctrl+K, Ctrl+O, and Escape round-tripped cleanly',
        });
        await applyFocusAfterClose('nativeDesktop', 'desktop-keyboard-shortcuts');
      } catch (err) {
        anomalies.push({ where: 'nativeDesktop/desktop-keyboard-shortcuts', message: err.message });
        probeResults.push({
          bucket: 'nativeDesktop',
          id: 'desktop-keyboard-shortcuts',
          status: 'BUG',
          note: err.message,
        });
        await closeAllPopups(app).catch(() => {});
      }
    }

    // 6. Desktop 2-way pairwise option matrix sweep (theme x language x density x borderlessSheet x editorMode x vimMode).
    if (includeMatrix) {
      const desktopMatrix = optionMatrixForPlatform(manifest, 'desktop');
      const allProfiles = generatePairwiseMatrix(desktopMatrix.dimensions);
      const profiles = maxMatrixProfiles ? allProfiles.slice(0, maxMatrixProfiles) : allProfiles;
      const probeDests = (desktopMatrix.probeDestinations ?? ['journal', 'tasks', 'calendar', 'settings'])
        .map((id) => manifest.destinations.find((d) => d.id === id))
        .filter(Boolean);

      const current = {
        theme: null,
        language: initialLanguage,
        density: initialDensity,
        borderlessSheet: initialBorderlessSheet,
        editorMode: initialEditorMode,
        vimMode: initialVimMode,
      };

      for (let i = 0; i < profiles.length; i += 1) {
        const profile = profiles[i];
        const tag = `p${i + 1}-${profile.theme}-${profile.language}-${profile.density}-${profile.vimMode ? 'vim' : 'novim'}`;
        await applyDesktopMatrixProfile(app, profile, current);

        let profileOk = true;
        for (const dest of probeDests) {
          await navigateDesktopDestination(app, dest);
          const st = await app.state();
          const health = st.layoutHealth ?? { overflow: false, renderError: null };
          // Findings do not cost the profile its pairwise coverage: the report's layout gate
          // fails on any that no allow-list entry excuses.
          for (const message of layout.read(`matrix/${dest.id}`, st.layoutHealth)) {
            anomalies.push({ where: `matrix[${tag}]/${dest.id}`, message });
          }
          if (health.renderError || health.overflow) {
            profileOk = false;
            anomalies.push({
              where: `matrix[${tag}]/${dest.id}`,
              message: health.renderError
                ? `render-error: ${health.renderError}`
                : `overflow ${health.scrollWidth} > ${health.clientWidth}`,
            });
            await takeShot(`qa-desktop-matrix-${tag}-${dest.id}-ERR`);
          }
        }
        await navigateDesktopDestination(app, probeDests[0]);
        await takeShot(`qa-desktop-matrix-${tag}`);
        if (profileOk) {
          observedMatrixRows.push(profile);
        }
      }
    }
  } finally {
    // Restore original desktop settings cleanly.
    await closeAllPopups(app).catch(() => {});
    await app.control.call('set', { key: 'themeMode', value: initialTheme }).catch(() => {});
    await app.control.call('set', { key: 'density', value: initialDensity }).catch(() => {});
    await app.control
      .call('set', { key: 'editorSourceMode', value: initialEditorMode === 'source' })
      .catch(() => {});
    await app.control.call('set', { key: 'vimMode', value: initialVimMode }).catch(() => {});
    await setDesktopBorderlessSheet(app, initialBorderlessSheet).catch(() => {});
    await setDesktopLanguage(app, initialLanguage).catch(() => {});
    await app.control.call('navigate', { route: 'journal' }).catch(() => {});
  }

  const finalState = await app.state().catch(() => null);
  const runtimeSnapshot = finalState?.qaCoverage ?? null;

  const report = evaluateCoverage(manifest, runtimeSnapshot, {
    domain,
    platform: 'desktop',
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
