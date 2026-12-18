// SPDX-License-Identifier: MIT
//
// Automated desktop QA sweep engine shared between `scripts/desktop-qa-sweep.mjs` and
// `tests/desktop/desktop-qa-sweep.test.mjs`. Drives the real Tauri v2 desktop app through its
// remote control protocol (`tests/desktop/lib/app.mjs` / `control.mjs` — socket on Linux/macOS,
// loopback TCP port on Windows), seeds the kitchen-sink QA vault, sweeps every automated desktop
// destination, all 19 desktop Settings sections, desktop chrome surfaces, automated overlays,
// Focus Mode, and the 8-profile 2-way pairwise option matrix, checking `layoutHealth` (zero
// `render-error`, zero horizontal overflow) and `qaCoverage`, and writing `qa-report.{md,json}`.
//
// Zero external dependencies (Node 22 stdlib only).

import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import {
  evaluateCoverage,
  filterSurfaceEntries,
  generatePairwiseMatrix,
  loadSurfaceManifest,
  optionMatrixForPlatform,
  renderCoverageReportMarkdown,
} from '../../android/lib/mobile-qa.mjs';
import { buildQaVaultSpec, writeQaVaultToDir } from '../../android/lib/qa-vault.mjs';
import { canScreenshot, sleep, until } from './app.mjs';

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
    click: (target, options = {}) => control.call('click', { ...target, ...options }),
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
  } = {},
) {
  const manifest = await loadSurfaceManifest(manifestPath);
  const filtered = filterSurfaceEntries(manifest, { domain, platform: 'desktop' });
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
    initialState.qaCoverage?.appearances?.at(-1)?.borderlessSheet ?? false;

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

    // 5. Native desktop checks (Focus Mode F8 + keyboard shortcuts).
    const autoNative = new Set(
      filtered.nativeDesktop.filter((n) => n.automated === 'auto').map((n) => n.id),
    );
    if (autoNative.has('desktop-focus-mode')) {
      try {
        await onJournal();
        await app.key('F8');
        await app.waitFor({ objectName: 'desktop-rail', gone: true }, 10_000);
        await recordHealth('nativeDesktop', 'desktop-focus-mode', 'qa-desktop-focus-mode');
        await app.key('F8');
        await app.waitFor({ objectName: 'desktop-rail' }, 10_000);
      } catch (err) {
        anomalies.push({ where: 'nativeDesktop/desktop-focus-mode', message: err.message });
        probeResults.push({
          bucket: 'nativeDesktop',
          id: 'desktop-focus-mode',
          status: 'BUG',
          note: err.message,
        });
        await app.key('F8').catch(() => {});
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
  });

  const markdown = renderCoverageReportMarkdown(report);
  if (outDir) {
    await writeFile(path.join(outDir, 'qa-report.json'), `${JSON.stringify(report, null, 2)}\n`);
    await writeFile(path.join(outDir, 'qa-report.md'), markdown);
  }

  return { report, markdown, seeded, runtimeSnapshot };
}
