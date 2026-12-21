#!/usr/bin/env node
// SPDX-License-Identifier: MIT
//
// Partially-automated mobile QA helper & sweep runner for Brulion (docs/TAURI.md,
// .agents/skills/mobile-qa/SKILL.md).
//
// Usage:
//   node scripts/mobile-qa-sweep.mjs --plan [--domain <id>] [--platform android|desktop|web] [--format md|json]
//   node scripts/mobile-qa-sweep.mjs --seed-dir <folder>
//   node scripts/mobile-qa-sweep.mjs --android [--domain <id>] [--out <dir>] [--no-matrix] [--no-seed] [--no-shots] [--strict-auto]
//   node scripts/mobile-qa-sweep.mjs --check-coverage <qa-report.json> [--strict-auto] [--require-pairwise]
//
// Zero external dependencies (Node 22 stdlib only).

import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { Adb, resolveSerial } from '../tests/android/lib/adb.mjs';
import { BrulionApp, tid } from '../tests/android/lib/app.mjs';
import {
  generatePairwiseMatrix,
  layoutGateFailures,
  loadSurfaceManifest,
  optionMatrixForPlatform,
  renderQaPlanMarkdown,
} from '../tests/android/lib/mobile-qa.mjs';
import { buildQaVaultSpec, writeQaVaultToDir } from '../tests/android/lib/qa-vault.mjs';
import { runAndroidQaSweep } from '../tests/android/lib/sweep.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

function usage() {
  console.log(`Brulion mobile QA sweep & planning tool

Commands:
  --plan                      Print the domain surface checklist and 2-way pairwise option matrix
  --seed-dir <dir>            Write the kitchen-sink QA vault into <dir> (for app-control.sh or adb push)
  --android                   Run the automated Android sweep over adb + WebView CDP (writes qa-report.{md,json})
  --check-coverage <file>     Validate an existing qa-report.json and fail on bugs or coverage gaps

Options:
  --domain <id>               Limit to one QA domain (editor, planning, knowledge, settings, ai-extensions, menus, android-native)
  --platform <name>           Manifest platform filter for --plan (default: android)
  --format md|json            Output format for --plan (default: md)
  --out <dir>                 Output folder for screenshots and qa-report.{md,json} (default: dist-android-qa)
  --no-matrix                 Skip the pairwise option matrix sweep during --android
  --no-seed                   Skip seeding the QA vault via RPC during --android
  --no-shots                  Skip saving PNG screenshots during --android
  --strict-auto               Exit non-zero if any automated surface was missed
  --require-pairwise          Exit non-zero in --check-coverage if pairwise option coverage < 100%
  -h, --help                  Show this help`);
}

function parseArgs(argv) {
  const opts = {
    mode: null,
    domain: null,
    platform: 'android',
    format: 'md',
    outDir: path.join(ROOT, 'dist-android-qa'),
    seedDir: null,
    reportFile: null,
    matrix: true,
    seed: true,
    screenshots: true,
    strictAuto: false,
    requirePairwise: false,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '-h' || arg === '--help') {
      usage();
      process.exit(0);
    } else if (arg === '--plan') {
      opts.mode = 'plan';
    } else if (arg === '--android') {
      opts.mode = 'android';
    } else if (arg === '--seed-dir') {
      opts.mode = 'seed-dir';
      opts.seedDir = argv[++i];
      if (!opts.seedDir) throw new Error('--seed-dir requires a folder path');
    } else if (arg === '--check-coverage') {
      opts.mode = 'check-coverage';
      opts.reportFile = argv[++i];
      if (!opts.reportFile) throw new Error('--check-coverage requires a qa-report.json path');
    } else if (arg === '--domain') {
      opts.domain = argv[++i];
      if (!opts.domain) throw new Error('--domain requires an id');
    } else if (arg === '--platform') {
      opts.platform = argv[++i];
      if (!opts.platform) throw new Error('--platform requires a value');
    } else if (arg === '--format') {
      opts.format = argv[++i];
      if (opts.format !== 'md' && opts.format !== 'json') {
        throw new Error('--format must be md or json');
      }
    } else if (arg === '--out') {
      opts.outDir = path.resolve(argv[++i] ?? '');
    } else if (arg === '--no-matrix') {
      opts.matrix = false;
    } else if (arg === '--no-seed') {
      opts.seed = false;
    } else if (arg === '--no-shots') {
      opts.screenshots = false;
    } else if (arg === '--strict-auto') {
      opts.strictAuto = true;
    } else if (arg === '--require-pairwise') {
      opts.requirePairwise = true;
    } else {
      throw new Error(`unknown argument: ${arg}`);
    }
  }

  if (!opts.mode) {
    usage();
    process.exit(2);
  }
  return opts;
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));

  if (opts.mode === 'plan') {
    const manifest = await loadSurfaceManifest();
    if (opts.format === 'json') {
      const matrix = generatePairwiseMatrix(optionMatrixForPlatform(manifest, opts.platform).dimensions);
      console.log(JSON.stringify({ domain: opts.domain ?? 'all', platform: opts.platform, matrix, manifest }, null, 2));
    } else {
      process.stdout.write(renderQaPlanMarkdown(manifest, { domain: opts.domain, platform: opts.platform }));
    }
    return;
  }

  if (opts.mode === 'seed-dir') {
    const target = path.resolve(opts.seedDir);
    const res = await writeQaVaultToDir(target, buildQaVaultSpec());
    console.log(`Seeded QA vault in ${res.targetDir} (${res.files.length} files):`);
    for (const file of res.files) {
      console.log(`  - ${file}`);
    }
    return;
  }

  if (opts.mode === 'check-coverage') {
    const report = JSON.parse(await readFile(path.resolve(opts.reportFile), 'utf8'));
    const failures = [];
    if (report.totals.bugs > 0) failures.push(`${report.totals.bugs} bug(s) recorded`);
    if (opts.strictAuto && report.totals.autoMissing > 0) {
      failures.push(`${report.totals.autoMissing} automated surface(s) missing`);
    }
    failures.push(...layoutGateFailures(report));
    if (opts.requirePairwise && !report.pairwise?.ok) {
      failures.push(
        `pairwise coverage incomplete (${report.pairwise?.coveredPairs ?? 0}/${report.pairwise?.totalPairs ?? 0})`,
      );
    }
    console.log(
      `QA coverage: ${report.totals.passed}/${report.totals.total} passed, ` +
        `${report.totals.bugs} bugs, ${report.totals.blocked} blocked, ${report.totals.missing} missing ` +
        `(auto missing: ${report.totals.autoMissing}, agent remaining: ${report.totals.agentMissing}, ` +
        `pairwise: ${report.pairwise.coveredPairs}/${report.pairwise.totalPairs})`,
    );
    if (failures.length > 0) {
      console.error(`Coverage gate failed: ${failures.join('; ')}`);
      process.exit(1);
    }
    return;
  }

  if (opts.mode === 'android') {
    const serial = await resolveSerial();
    const adb = new Adb(serial);
    await adb.waitForBoot();
    const app = new BrulionApp({
      adb,
      artifactsDir: opts.outDir,
      port: process.env.BRULION_E2E_PORT ? Number(process.env.BRULION_E2E_PORT) : undefined,
    });
    try {
      await app.launch();
      await app.waitForSelector(tid('mobile-pill'), { timeoutMs: 45_000 });
      const { report } = await runAndroidQaSweep(app, adb, {
        domain: opts.domain,
        outDir: opts.outDir,
        seed: opts.seed,
        includeMatrix: opts.matrix,
        screenshots: opts.screenshots,
      });
      console.log(
        `\nAndroid QA sweep complete → ${path.join(opts.outDir, 'qa-report.md')}\n` +
          `Passed: ${report.totals.passed}/${report.totals.total} | ` +
          `Bugs: ${report.totals.bugs} | Auto missing: ${report.totals.autoMissing} | ` +
          `Agent checklist left: ${report.totals.agentMissing} | ` +
          `Pairwise: ${report.pairwise.coveredPairs}/${report.pairwise.totalPairs}`,
      );
      if (
        report.totals.bugs > 0 ||
        layoutGateFailures(report).length > 0 ||
        (opts.strictAuto && report.totals.autoMissing > 0)
      ) {
        process.exitCode = 1;
      }
    } finally {
      await app.disconnect().catch(() => {});
    }
  }
}

main().catch((err) => {
  console.error(`mobile-qa-sweep: ${err.message}`);
  process.exit(1);
});
