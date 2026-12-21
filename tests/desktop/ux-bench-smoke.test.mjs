// Real-app smoke check of the UX benchmark's Brulion driver (scripts/ux-bench/run-round.sh,
// scripts/ux-bench/brulion.mjs, docs/UX-BENCHMARK.md): runs `run-round.sh --round 0 --apps brulion
// --skip-build` against the built Tauri desktop app and brulion-cli across both primary variants
// (`desktop-dark-new` at 1440×900 and `phone-dark-new` at 412×915 touch), verifying that every
// scenario completes with status "ok" and writes valid, non-blank PNG screenshots.
//
// Needs Linux screenshots (`canScreenshot`), the app's control socket, and a built `brulion-cli`.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { SCENARIOS } from '../../scripts/ux-bench/lib/scenarios.mjs';
import { appBinary, canScreenshot, usesPort } from './lib/app.mjs';
import { readPng } from './lib/png.mjs';

const root = path.resolve(fileURLToPath(new URL('.', import.meta.url)), '../..');
const runRound = path.join(root, 'scripts', 'ux-bench', 'run-round.sh');
const cli = process.env.BRULION_CLI ?? '';
const skip =
  (!canScreenshot && 'the UX benchmark takes window screenshots on Linux (Xvfb)') ||
  (usesPort && 'app-control.sh drives the app through its control socket') ||
  (!cli && 'no brulion-cli (BRULION_CLI, or scripts/desktop-test.sh --cli)');

function copyFailureArtifacts(roundDir) {
  const destRoot = process.env.BRULION_E2E_ARTIFACTS;
  if (!destRoot || !fs.existsSync(roundDir)) return;
  const dest = path.join(destRoot, 'ux-bench-smoke');
  fs.rmSync(dest, { recursive: true, force: true });
  fs.mkdirSync(dest, { recursive: true });
  for (const sub of ['logs', 'manifest.json']) {
    const src = path.join(roundDir, sub);
    if (fs.existsSync(src)) {
      fs.cpSync(src, path.join(dest, sub), { recursive: true });
    }
  }
  const runsSrc = path.join(roundDir, 'runs', 'brulion');
  if (!fs.existsSync(runsSrc)) return;
  for (const variant of fs.readdirSync(runsSrc)) {
    const vdir = path.join(runsSrc, variant);
    for (const sc of fs.readdirSync(vdir)) {
      const rf = path.join(vdir, sc, 'result.json');
      if (!fs.existsSync(rf)) continue;
      const result = JSON.parse(fs.readFileSync(rf, 'utf8'));
      if (result.status !== 'ok') {
        fs.cpSync(path.join(vdir, sc), path.join(dest, 'failed', variant, sc), { recursive: true });
      }
    }
  }
}

test(
  'run-round.sh --round 0 --apps brulion completes every scenario across primary desktop and phone variants',
  { skip, timeout: 1_200_000 },
  () => {
    const roundDir = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-uxb-r0-'));
    const onlyFilter = process.env.UXB_SMOKE_ONLY?.trim() ?? '';
    const args = [
      runRound,
      '--round',
      '0',
      '--skip-build',
      '--apps',
      'brulion',
      '--out',
      roundDir,
      ...(onlyFilter ? ['--only', onlyFilter] : []),
    ];
    try {
      const done = spawnSync('bash', args, {
        cwd: root,
        encoding: 'utf8',
        timeout: 1_140_000,
        maxBuffer: 16 * 1024 * 1024,
        env: {
          ...process.env,
          BRULION_BIN: appBinary(),
          BRULION_CLI: cli,
          UXB_AGENT_DELAY_MS: process.env.UXB_AGENT_DELAY_MS ?? '80',
        },
      });
      const brulionLogPath = path.join(roundDir, 'logs', 'brulion.log');
      const brulionLog = fs.existsSync(brulionLogPath)
        ? fs.readFileSync(brulionLogPath, 'utf8')
        : '';
      const combinedOut = `${done.stdout ?? ''}\n${done.stderr ?? ''}\n${brulionLog}`;

      if (done.status !== 0) {
        copyFailureArtifacts(roundDir);
      }
      assert.equal(done.status, 0, `run-round.sh failed (exit ${done.status}):\n${combinedOut}`);

      const manifestFile = path.join(roundDir, 'manifest.json');
      assert.equal(fs.existsSync(manifestFile), true, 'manifest.json exists');
      const manifest = JSON.parse(fs.readFileSync(manifestFile, 'utf8'));
      assert.ok(manifest.brulion?.rev, `manifest records brulion rev: ${JSON.stringify(manifest)}`);

      const onlySet = onlyFilter ? new Set(onlyFilter.split(',').filter(Boolean)) : null;
      const brulionScenarios = SCENARIOS.filter(
        (s) => s.apps.includes('brulion') && (!onlySet || onlySet.has(s.id)),
      );
      const expectedByVariant = {
        'desktop-dark-new': {
          width: 1440,
          height: 900,
          scenarios: brulionScenarios.filter((s) => s.id !== 'phone').map((s) => s.id),
        },
        'phone-dark-new': {
          width: 412,
          height: 915,
          scenarios: brulionScenarios
            .filter((s) => s.id === 'phone' || s.id === 'first-run' || s.group === 'agents')
            .map((s) => s.id),
        },
      };

      for (const [variant, spec] of Object.entries(expectedByVariant)) {
        for (const scenarioId of spec.scenarios) {
          const scDir = path.join(roundDir, 'runs', 'brulion', variant, scenarioId);
          const rf = path.join(scDir, 'result.json');
          assert.equal(
            fs.existsSync(rf),
            true,
            `missing result.json for ${variant}/${scenarioId}`,
          );
          const result = JSON.parse(fs.readFileSync(rf, 'utf8'));
          assert.equal(
            result.status,
            'ok',
            `${variant}/${scenarioId} failed: ${result.error ?? JSON.stringify(result)}`,
          );
          assert.ok(
            result.shots.length >= 1,
            `${variant}/${scenarioId} recorded at least one screenshot`,
          );
          for (const shot of result.shots) {
            assert.notEqual(
              shot.name,
              'error',
              `${variant}/${scenarioId} must not record an error screenshot`,
            );
            const pngPath = path.join(scDir, shot.file);
            assert.equal(
              fs.existsSync(pngPath),
              true,
              `missing screenshot ${variant}/${scenarioId}/${shot.file}`,
            );
            const picture = readPng(fs.readFileSync(pngPath));
            assert.deepEqual(
              [picture.width, picture.height],
              [spec.width, spec.height],
              `${variant}/${scenarioId}/${shot.file} dimensions`,
            );
            assert.ok(
              picture.colors > 8,
              `${variant}/${scenarioId}/${shot.file} is not blank (colors=${picture.colors})`,
            );
          }
        }
      }
    } catch (err) {
      copyFailureArtifacts(roundDir);
      throw err;
    } finally {
      fs.rmSync(roundDir, { recursive: true, force: true });
    }
  },
);
