// SPDX-License-Identifier: MIT
//
// Full-surface desktop QA sweep against the real Tauri v2 desktop app (Linux, macOS, Windows):
// seeds the kitchen-sink Polish/EN/DE QA vault, walks every automated desktop view (20), all 19
// desktop Settings sections, desktop chrome surfaces, automated shell overlays, Focus Mode (F8),
// keyboard shortcuts, and the 8-profile 2-way pairwise option matrix (theme x language x density x
// borderlessSheet x editorMode x vimMode), asserting zero render errors, zero horizontal overflow,
// and 100% pairwise coverage.

import assert from 'node:assert/strict';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { useApp } from './lib/app.mjs';
import { runDesktopQaSweep } from './lib/sweep.mjs';

const session = useApp({ after, afterEach }, { setup: true });

test('desktop QA sweep covers all automated views, all 19 desktop Settings sections, overlays, and pairwise options', async (t) => {
  const app = await session.app();
  const outDir = process.env.BRULION_E2E_ARTIFACTS
    ? path.join(process.env.BRULION_E2E_ARTIFACTS, 'desktop-qa-sweep')
    : null;

  const { report } = await runDesktopQaSweep(app, {
    outDir,
    seed: true,
    includeMatrix: true,
    screenshots: Boolean(outDir),
  });

  t.diagnostic(
    `desktop QA sweep: ${report.totals.passed}/${report.totals.total} surfaces passed, ` +
      `auto missing=${report.totals.autoMissing}, bugs=${report.totals.bugs}, ` +
      `pairwise=${report.pairwise.coveredPairs}/${report.pairwise.totalPairs}`,
  );

  assert.equal(
    report.buckets.settingsSections.total,
    19,
    'Desktop manifest includes all 19 desktop Settings sections',
  );
  assert.equal(
    report.buckets.settingsSections.passed,
    19,
    `expected all 19 desktop Settings sections to pass: ${JSON.stringify(
      report.buckets.settingsSections.entries.filter((e) => e.status !== 'PASS'),
    )}`,
  );

  const destFails = report.buckets.destinations.entries.filter(
    (e) => e.automated === 'auto' && e.status !== 'PASS',
  );
  assert.deepEqual(
    destFails,
    [],
    `automated desktop destinations failed or missed: ${JSON.stringify(destFails)}`,
  );

  const surfaceFails = report.buckets.surfaces.entries.filter(
    (e) => e.automated === 'auto' && e.status !== 'PASS',
  );
  assert.deepEqual(
    surfaceFails,
    [],
    `desktop chrome surfaces failed: ${JSON.stringify(surfaceFails)}`,
  );

  // Every automated desktop overlay (including Conflicts Resolver) must pass cleanly.
  const overlayFails = report.buckets.overlays.entries.filter(
    (e) => e.automated === 'auto' && e.status !== 'PASS',
  );
  assert.deepEqual(
    overlayFails,
    [],
    `automated desktop overlays failed or missed: ${JSON.stringify(overlayFails)}`,
  );

  // Every automated hover toolbar, dropdown, popover, and context menu must pass cleanly.
  const menuFails = report.buckets.menus.entries.filter(
    (e) => e.automated === 'auto' && e.status !== 'PASS',
  );
  assert.deepEqual(
    menuFails,
    [],
    `automated desktop menus/popovers failed or missed: ${JSON.stringify(menuFails)}`,
  );

  const nativeFails = report.buckets.nativeDesktop.entries.filter(
    (e) => e.automated === 'auto' && e.status !== 'PASS',
  );
  assert.deepEqual(
    nativeFails,
    [],
    `automated desktop native checks failed: ${JSON.stringify(nativeFails)}`,
  );

  const focusEntry = report.buckets.nativeDesktop.entries.find(
    (e) => e.id === 'desktop-focus-mode',
  );
  assert.equal(focusEntry?.status, 'PASS', 'desktop-focus-mode must pass');
  assert.match(
    focusEntry?.note ?? '',
    /Focus Mode widths: journal\[borderless\]=\d+px\(text \d+px\), page\[borderless\]=\d+px\(text \d+px\), journal\[framed\]=\d+px\(text \d+px\), page\[framed\]=\d+px\(text \d+px\)/,
    `expected Focus Mode block-width verification across borderless and framed Journal/Page views: ${focusEntry?.note}`,
  );

  // DESIGN.md's rules (contrast, target size, focus return, hover-only controls, placeholders):
  // every finding is in the reviewed allow-list, and every entry of it still matches something.
  assert.deepEqual(
    report.layout.newFindings,
    [],
    `layout findings no allow-list entry excuses: ${JSON.stringify(report.layout.newFindings)}`,
  );
  assert.deepEqual(
    report.layout.staleAllowEntries,
    [],
    `stale layout allow-list entries (delete them): ${JSON.stringify(report.layout.staleAllowEntries)}`,
  );

  assert.equal(
    report.pairwise.ok,
    true,
    `incomplete desktop pairwise option coverage: ${JSON.stringify(report.pairwise)}`,
  );
  assert.deepEqual(
    report.anomalies,
    [],
    `desktop QA sweep found anomalies: ${JSON.stringify(report.anomalies)}`,
  );
});
