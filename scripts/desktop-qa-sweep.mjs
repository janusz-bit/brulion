#!/usr/bin/env node
// SPDX-License-Identifier: MIT
//
// Partially-automated desktop QA helper & sweep runner for Brulion (docs/TAURI.md,
// .agents/skills/desktop-qa/SKILL.md).
//
// Usage:
//   node scripts/desktop-qa-sweep.mjs --plan [--domain <id>] [--format md|json]
//   node scripts/desktop-qa-sweep.mjs --seed-dir <folder>
//   node scripts/desktop-qa-sweep.mjs --run [--name <app-control-instance> | --socket <path> | --start]
//                                           [--domain <id>] [--out <dir>] [--no-matrix] [--no-seed]
//                                           [--no-shots] [--strict-auto]
//   node scripts/desktop-qa-sweep.mjs --check-coverage <qa-report.json> [--strict-auto] [--require-pairwise]
//
// Zero external dependencies (Node 22 stdlib only).

import { spawnSync } from 'node:child_process';
import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  generatePairwiseMatrix,
  layoutGateFailures,
  loadSurfaceManifest,
  optionMatrixForPlatform,
  renderQaPlanMarkdown,
} from '../tests/android/lib/mobile-qa.mjs';
import { buildQaVaultSpec, writeQaVaultToDir } from '../tests/android/lib/qa-vault.mjs';
import { App, Profile } from '../tests/desktop/lib/app.mjs';
import { Control } from '../tests/desktop/lib/control.mjs';
import { runDesktopQaSweep, wrapControlAsApp } from '../tests/desktop/lib/sweep.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const APP_CONTROL = path.join(ROOT, 'scripts/app-control.sh');

function usage() {
  console.log(`Brulion desktop QA sweep & planning tool

Commands:
  --plan                      Print the desktop surface checklist and 2-way pairwise option matrix
  --seed-dir <dir>            Write the kitchen-sink QA vault into <dir>
  --run                       Run the automated desktop sweep against a running app-control.sh instance
                              (or start an isolated app with --start inside scripts/desktop-test.sh / Xvfb)
  --check-coverage <file>     Validate an existing qa-report.json and fail on bugs or coverage gaps

Options:
  --name <instance>           app-control.sh instance name to connect to (default: main)
  --socket <path>             Direct path to the desktop app control socket
  --start                     Launch a fresh isolated desktop App instance instead of connecting to app-control.sh
  --size <WxH>                Window size when used with --start (default: 1200x800)
  --domain <id>               Limit to one QA domain (editor, planning, knowledge, settings, ai-extensions, menus, desktop-native)
  --format md|json            Output format for --plan (default: md)
  --out <dir>                 Output folder for screenshots and qa-report.{md,json} (default: dist-desktop-qa)
  --no-matrix                 Skip the pairwise option matrix sweep during --run
  --no-seed                   Skip seeding the QA vault into the open notebook folder during --run
  --no-shots                  Skip saving PNG screenshots during --run
  --strict-auto               Exit non-zero if any automated surface was missed
  --require-pairwise          Exit non-zero in --check-coverage if pairwise option coverage < 100%
  -h, --help                  Show this help`);
}

function parseArgs(argv) {
  const opts = {
    mode: null,
    name: 'main',
    socket: null,
    start: false,
    size: '1200x800',
    domain: null,
    format: 'md',
    outDir: path.join(ROOT, 'dist-desktop-qa'),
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
    } else if (arg === '--run') {
      opts.mode = 'run';
    } else if (arg === '--seed-dir') {
      opts.mode = 'seed-dir';
      opts.seedDir = argv[++i];
      if (!opts.seedDir) throw new Error('--seed-dir requires a folder path');
    } else if (arg === '--check-coverage') {
      opts.mode = 'check-coverage';
      opts.reportFile = argv[++i];
      if (!opts.reportFile) throw new Error('--check-coverage requires a qa-report.json path');
    } else if (arg === '--name') {
      opts.name = argv[++i];
      if (!opts.name) throw new Error('--name requires an instance name');
    } else if (arg === '--socket') {
      opts.socket = argv[++i];
      if (!opts.socket) throw new Error('--socket requires a path');
    } else if (arg === '--start') {
      opts.start = true;
    } else if (arg === '--size') {
      opts.size = argv[++i];
      if (!opts.size) throw new Error('--size requires WxH');
    } else if (arg === '--domain') {
      opts.domain = argv[++i];
      if (!opts.domain) throw new Error('--domain requires an id');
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

function resolveAppControlSocket(name) {
  const res = spawnSync('bash', [APP_CONTROL, 'env', '--name', name], { encoding: 'utf8' });
  if (res.status !== 0) {
    throw new Error(
      `app-control.sh env --name ${name} failed: ${(res.stderr || res.stdout).trim()}`,
    );
  }
  const m = /BRULION_APP_INSTANCE='([^']+)'/.exec(res.stdout);
  if (!m) {
    throw new Error(`could not resolve BRULION_APP_INSTANCE from app-control.sh env --name ${name}`);
  }
  return `${m[1]}-control`;
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));

  if (opts.mode === 'plan') {
    const manifest = await loadSurfaceManifest();
    if (opts.format === 'json') {
      const desktopMatrix = optionMatrixForPlatform(manifest, 'desktop');
      const matrix = generatePairwiseMatrix(desktopMatrix.dimensions);
      console.log(JSON.stringify({ domain: opts.domain ?? 'all', platform: 'desktop', matrix, manifest }, null, 2));
    } else {
      process.stdout.write(renderQaPlanMarkdown(manifest, { domain: opts.domain, platform: 'desktop' }));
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
      `Desktop QA coverage: ${report.totals.passed}/${report.totals.total} passed, ` +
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

  if (opts.mode === 'run') {
    let profile = null;
    let launchedApp = null;
    let rawControl = null;
    try {
      let targetApp;
      if (opts.start) {
        profile = new Profile();
        launchedApp = await App.start(profile, ['--size', opts.size]);
        await launchedApp.finishSetup();
        targetApp = launchedApp;
      } else {
        const socketPath = opts.socket ?? resolveAppControlSocket(opts.name);
        rawControl = await Control.connect({ path: socketPath }, 'desktop-qa-sweep');
        targetApp = wrapControlAsApp(rawControl);
      }

      const { report } = await runDesktopQaSweep(targetApp, {
        domain: opts.domain,
        outDir: opts.outDir,
        seed: opts.seed,
        includeMatrix: opts.matrix,
        screenshots: opts.screenshots,
      });

      console.log(
        `\nDesktop QA sweep complete → ${path.join(opts.outDir, 'qa-report.md')}\n` +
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
      if (rawControl) rawControl.close();
      if (launchedApp) await launchedApp.stop().catch(() => {});
      if (profile) profile.remove();
    }
  }
}

main().catch((err) => {
  console.error(`desktop-qa-sweep: ${err.message}`);
  process.exit(1);
});
