// SPDX-License-Identifier: MIT

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  evaluateCoverage,
  filterSurfaceEntries,
  generatePairwiseMatrix,
  loadSurfaceManifest,
  renderCoverageReportMarkdown,
  renderQaPlanMarkdown,
  verifyPairwiseCoverage,
} from '../lib/mobile-qa.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../..');
const SWEEP_CLI = path.join(ROOT, 'scripts/mobile-qa-sweep.mjs');

test('pairwise generator achieves 100% 2-way coverage on Brulion option matrix with compact row count', async () => {
  const manifest = await loadSurfaceManifest();
  const dims = manifest.optionMatrix.dimensions;

  const matrix = generatePairwiseMatrix(dims);
  const fullCartesian = Object.values(dims).reduce((acc, vals) => acc * vals.length, 1);

  assert.ok(matrix.length > 0, 'generated at least one profile');
  assert.ok(
    matrix.length <= 14 && matrix.length < fullCartesian / 5,
    `expected compact pairwise matrix (got ${matrix.length} vs Cartesian ${fullCartesian})`,
  );

  const check = verifyPairwiseCoverage(dims, matrix);
  assert.equal(check.ok, true, `missing pairs: ${check.missingPairs.join(', ')}`);
  assert.equal(check.coveredPairs, check.totalPairs);
  assert.deepEqual(check.missingPairs, []);

  // Deterministic across repeated runs.
  assert.deepEqual(generatePairwiseMatrix(dims), matrix);
});

test('verifyPairwiseCoverage detects missing option pairs when a configuration is dropped', () => {
  const dims = {
    theme: ['dark', 'light'],
    language: ['pl', 'en', 'de'],
    density: ['comfortable', 'compact'],
  };
  const matrix = generatePairwiseMatrix(dims);
  assert.equal(verifyPairwiseCoverage(dims, matrix).ok, true);

  // Removing rows must leave uncovered pairs and return ok: false.
  const truncated = matrix.slice(0, 2);
  const partial = verifyPairwiseCoverage(dims, truncated);
  assert.equal(partial.ok, false);
  assert.ok(partial.missingPairs.length > 0);
  assert.ok(partial.coveredPairs < partial.totalPairs);
});

test('filterSurfaceEntries filters cleanly by domain, platform, and automation level', async () => {
  const manifest = await loadSurfaceManifest();

  const androidSettings = filterSurfaceEntries(manifest, { domain: 'settings', platform: 'android' });
  assert.equal(androidSettings.settingsSections.length, 20);
  assert.ok(androidSettings.settingsSections.some((s) => s.id === 'android'));

  const desktopSettings = filterSurfaceEntries(manifest, { domain: 'settings', platform: 'desktop' });
  assert.equal(desktopSettings.settingsSections.length, 19);
  assert.equal(desktopSettings.settingsSections.some((s) => s.id === 'android'), false);

  const autoOnly = filterSurfaceEntries(manifest, { automated: 'auto', platform: 'android' });
  assert.ok(autoOnly.destinations.every((d) => d.automated === 'auto'));
  assert.ok(autoOnly.overlays.every((o) => o.automated === 'auto'));

  assert.throws(
    () => filterSurfaceEntries(manifest, { domain: 'nonexistent' }),
    /unknown QA domain/,
  );
});

test('evaluateCoverage distinguishes PASS, BUG, BLOCKED, and MISSING and renders fix-ready Markdown', async () => {
  const manifest = await loadSurfaceManifest();
  const matrix = generatePairwiseMatrix(manifest.optionMatrix.dimensions);

  const report = evaluateCoverage(
    manifest,
    {
      destinations: ['journal', 'tasks', 'settings'],
      settingsSections: ['appearance', 'android'],
      overlays: ['palette', 'switcher'],
      surfaces: ['mobile-drawer'],
      appearances: matrix.slice(0, 2),
    },
    {
      probeResults: [
        { bucket: 'destinations', id: 'calendar', status: 'BUG', note: 'horizontal overflow 420 > 412', screenshot: '04-calendar.png' },
        { bucket: 'nativeAndroid', id: 'android-share-sheet', status: 'PASS', note: 'ShareActivity saved Polish text' },
      ],
      anomalies: [{ where: 'calendar', message: 'scrollWidth 420 > clientWidth 412' }],
    },
  );

  const destMap = new Map(report.buckets.destinations.entries.map((e) => [e.id, e]));
  assert.equal(destMap.get('journal')?.status, 'PASS');
  assert.equal(destMap.get('calendar')?.status, 'BUG');
  assert.equal(destMap.get('bases')?.status, 'MISSING');

  const nativeMap = new Map(report.buckets.nativeAndroid.entries.map((e) => [e.id, e]));
  assert.equal(nativeMap.get('android-share-sheet')?.status, 'PASS');
  assert.equal(nativeMap.get('android-app-lock-biometric')?.status, 'BLOCKED');

  assert.ok(report.totals.bugs === 1);
  assert.ok(report.totals.autoMissing > 0, 'unvisited auto items are flagged as missing');
  assert.equal(report.pairwise.ok, false, 'partial appearance matrix reports missing pairs');

  const md = renderCoverageReportMarkdown(report);
  assert.match(md, /# Brulion Mobile QA Coverage Report/);
  assert.match(md, /\| `calendar` \| `planning` \| `auto` \| \*\*BUG\*\* \| `04-calendar\.png` \|/);
  assert.match(md, /## Remaining checklist for AI agent/);
  assert.match(md, /`destinations\/bases`/);

  const planMd = renderQaPlanMarkdown(manifest, { domain: 'settings' });
  assert.match(planMd, /# Brulion Mobile QA Plan \(settings/);
  assert.match(planMd, /`android`/);
  assert.match(planMd, /Pairwise option matrix/);
});

test('mobile-qa-sweep CLI supports --plan, --seed-dir, and --check-coverage gates', async () => {
  const planOut = execFileSync(process.execPath, [SWEEP_CLI, '--plan', '--domain', 'settings'], {
    encoding: 'utf8',
  });
  assert.match(planOut, /# Brulion Mobile QA Plan \(settings/);
  assert.match(planOut, /`android`/);

  const planJson = JSON.parse(
    execFileSync(process.execPath, [SWEEP_CLI, '--plan', '--format', 'json'], {
      encoding: 'utf8',
    }),
  );
  assert.ok(Array.isArray(planJson.matrix) && planJson.matrix.length >= 6);
  assert.equal(planJson.manifest.settingsSections.length, 20);

  const tmp = await mkdtemp(path.join(os.tmpdir(), 'brulion-sweep-cli-'));
  try {
    const vaultDir = path.join(tmp, 'vault');
    const seedOut = execFileSync(process.execPath, [SWEEP_CLI, '--seed-dir', vaultDir], {
      encoding: 'utf8',
    });
    assert.match(seedOut, /QA-Tablica\.base/);
    const baseText = await readFile(path.join(vaultDir, 'QA-Tablica.base'), 'utf8');
    assert.match(baseText, /Tablica QA/);

    const manifest = await loadSurfaceManifest();
    const fullMatrix = generatePairwiseMatrix(manifest.optionMatrix.dimensions);
    const badReport = evaluateCoverage(manifest, { destinations: ['journal'], appearances: fullMatrix.slice(0, 1) });
    const badPath = path.join(tmp, 'bad-report.json');
    await writeFile(badPath, JSON.stringify(badReport));

    assert.throws(
      () =>
        execFileSync(
          process.execPath,
          [SWEEP_CLI, '--check-coverage', badPath, '--strict-auto', '--require-pairwise'],
          { encoding: 'utf8', stdio: 'pipe' },
        ),
      /Command failed/,
      '--check-coverage exits non-zero when automated surfaces or pairwise pairs are missing',
    );
  } finally {
    await rm(tmp, { recursive: true, force: true });
  }
});

test('desktop platform manifest exposes 19 settings sections, 20 auto destinations, 5 desktop surfaces, and 100% pairwise matrix', async () => {
  const manifest = await loadSurfaceManifest();
  const desktop = filterSurfaceEntries(manifest, { platform: 'desktop' });

  assert.equal(desktop.settingsSections.length, 19);
  assert.equal(desktop.settingsSections.some((s) => s.id === 'android'), false);

  const autoDests = desktop.destinations.filter((d) => d.automated === 'auto').map((d) => d.id);
  assert.equal(autoDests.length, 20, `expected 20 automated desktop destinations, got ${autoDests.length}`);
  assert.ok(autoDests.includes('projects'));
  assert.ok(autoDests.includes('webViewer'));

  assert.equal(desktop.surfaces.length, 5);
  assert.ok(desktop.surfaces.some((s) => s.id === 'desktop-rail'));
  assert.ok(desktop.surfaces.some((s) => s.id === 'status-bar'));
  assert.ok(desktop.menus.length >= 18, `expected >= 18 desktop menus/popovers, got ${desktop.menus.length}`);
  assert.ok(desktop.menus.some((m) => m.id === 'image-embed-toolbar' && m.automated === 'auto'));
  assert.ok(desktop.menus.some((m) => m.id === 'rail-hover-tooltips' && m.automated === 'auto'));
  assert.ok(desktop.menus.some((m) => m.id === 'pagetree-context-menu' && m.automated === 'auto'));
  assert.equal(desktop.nativeAndroid.length, 0);
  assert.ok(desktop.nativeDesktop.length >= 5);

  const dims = manifest.desktopOptionMatrix.dimensions;
  const matrix = generatePairwiseMatrix(dims);
  const fullCartesian = Object.values(dims).reduce((acc, vals) => acc * vals.length, 1);
  assert.ok(matrix.length <= 10 && matrix.length < fullCartesian / 8, `got ${matrix.length} vs ${fullCartesian}`);
  assert.equal(verifyPairwiseCoverage(dims, matrix).ok, true);

  const autoMenus = desktop.menus.filter((m) => m.automated === 'auto').map((m) => m.id);
  const report = evaluateCoverage(
    manifest,
    {
      destinations: autoDests,
      settingsSections: desktop.settingsSections.map((s) => s.id),
      surfaces: desktop.surfaces.map((s) => s.id),
      menus: autoMenus,
      appearances: matrix,
    },
    { platform: 'desktop' },
  );
  assert.equal(report.pairwise.ok, true);
  assert.equal(report.buckets.settingsSections.passed, 19);
  assert.equal(report.buckets.surfaces.passed, 5);
  assert.equal(report.buckets.menus.passed, autoMenus.length);

  const planMd = renderQaPlanMarkdown(manifest, { platform: 'desktop' });
  assert.match(planMd, /# Brulion Desktop QA Plan/);
  assert.match(planMd, /`desktop-native`/);
  assert.match(planMd, /`menus`/);
  assert.match(planMd, /\| vimMode \|/);
});

test('desktop-qa-sweep CLI supports --plan, --seed-dir, and --check-coverage gates', async () => {
  const desktopCli = path.join(ROOT, 'scripts/desktop-qa-sweep.mjs');
  const planOut = execFileSync(process.execPath, [desktopCli, '--plan', '--domain', 'desktop-native'], {
    encoding: 'utf8',
  });
  assert.match(planOut, /# Brulion Desktop QA Plan \(desktop-native · desktop\)/);
  assert.match(planOut, /`desktop-focus-mode`/);

  const planJson = JSON.parse(
    execFileSync(process.execPath, [desktopCli, '--plan', '--format', 'json'], {
      encoding: 'utf8',
    }),
  );
  assert.equal(planJson.platform, 'desktop');
  assert.ok(Array.isArray(planJson.matrix) && planJson.matrix.length >= 6);
  assert.equal(typeof planJson.matrix[0].vimMode, 'boolean');

  const tmp = await mkdtemp(path.join(os.tmpdir(), 'brulion-desktop-cli-'));
  try {
    const vaultDir = path.join(tmp, 'vault');
    const seedOut = execFileSync(process.execPath, [desktopCli, '--seed-dir', vaultDir], {
      encoding: 'utf8',
    });
    assert.match(seedOut, /QA-Mapa\.canvas/);

    const manifest = await loadSurfaceManifest();
    const badReport = evaluateCoverage(manifest, { destinations: ['journal'] }, { platform: 'desktop' });
    const badPath = path.join(tmp, 'bad-desktop-report.json');
    await writeFile(badPath, JSON.stringify(badReport));

    assert.throws(
      () =>
        execFileSync(
          process.execPath,
          [desktopCli, '--check-coverage', badPath, '--strict-auto', '--require-pairwise'],
          { encoding: 'utf8', stdio: 'pipe' },
        ),
      /Command failed/,
      '--check-coverage exits non-zero when desktop automated surfaces or pairwise pairs are missing',
    );
  } finally {
    await rm(tmp, { recursive: true, force: true });
  }
});
