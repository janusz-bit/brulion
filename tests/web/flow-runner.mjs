#!/usr/bin/env node
// SPDX-License-Identifier: MIT
//
// CLI entrypoint for the declarative `flow-spec.v1` warm-tab parallel UI flow runner
// (`docs/UI-FLOW-SPEC.md` §4.3–§4.4).
//
// Usage:
//   node tests/web/flow-runner.mjs [options]
//
// Options:
//   --dist DIR          Built Rust+WASM site dir (default: $BRULION_WASM_SITE or dist-wasm-web/site)
//   --flows DIR         Directory containing *.flow.json files (default: tests/web/flows)
//   --flow ID           Run only flows whose id matches or contains ID
//   --workers N         Warm Chromium tabs per viewport pool (default: BRULION_WEB_WORKERS or 1 local / 4 CI)
//   --report DIR        Write flow-report.json and flow-report.md into DIR
//   --frames[=MODE]     Capture CDP screenshots: checkpoints (default when flag set), all, or off
//   --ring-size N       Max last-N step frames buffered for on-failure filmstrip (default: 6)
//   --visual-diff       Compare captured frames against baseline PNGs and emit diff.png + filmstrip.html
//   --baseline DIR      Baseline PNG directory for --visual-diff
//   --tolerance N       Per-channel pixel diff tolerance 0..255 (default: 0)
//   --strict-coverage   Fail if any browser-supported destination, Settings section, or pairwise pair is missing
//   --validate-only     Validate all flow specs without launching Chromium
//   -h, --help          Show this help text

import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { FLOW_FIXTURE_IDS } from './lib/flow-fixtures.mjs';
import { DEFAULT_RING_BUFFER_SIZE, parseFramesMode } from './lib/flow-filmstrip.mjs';
import { formatFlowReportMarkdown } from './lib/flow-gates.mjs';
import { runFlowSuite } from './lib/flow-runner.mjs';
import { VALID_FLOW_DOMAINS, loadAndValidateFlowSpecs } from './lib/flow-spec.mjs';
import { loadSurfaceManifest } from '../android/lib/mobile-qa.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const DEFAULT_FLOWS_DIR = path.join(HERE, 'flows');
const DEFAULT_REPORT_DIR = path.join(HERE, 'flow-report');

export function parseFlowRunnerArgs(argv) {
  const opts = {
    distDir: process.env.BRULION_WASM_SITE || path.resolve(HERE, '../../dist-wasm-web/site'),
    flowsDir: DEFAULT_FLOWS_DIR,
    flowFilter: null,
    workers: undefined,
    reportDir: DEFAULT_REPORT_DIR,
    framesMode: 'off',
    ringSize: DEFAULT_RING_BUFFER_SIZE,
    visualDiff: false,
    baselineDir: null,
    tolerance: 0,
    strictCoverage: false,
    validateOnly: false,
    help: false,
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    const next = () => {
      i += 1;
      if (i >= argv.length) throw new Error(`Option ${arg} requires an argument`);
      return argv[i];
    };
    if (arg.startsWith('--frames=')) {
      opts.framesMode = parseFramesMode(arg.slice('--frames='.length));
      continue;
    }
    switch (arg) {
      case '--dist':
        opts.distDir = path.resolve(next());
        break;
      case '--flows':
        opts.flowsDir = path.resolve(next());
        break;
      case '--flow':
        opts.flowFilter = next();
        break;
      case '--workers':
        opts.workers = next();
        break;
      case '--report':
        opts.reportDir = path.resolve(next());
        break;
      case '--frames':
        opts.framesMode = parseFramesMode('checkpoints');
        break;
      case '--ring-size': {
        const raw = next();
        if (!/^[1-9]\d*$/.test(raw)) {
          throw new RangeError(`Invalid --ring-size value '${raw}' (expected positive integer)`);
        }
        opts.ringSize = Number.parseInt(raw, 10);
        break;
      }
      case '--visual-diff':
        opts.visualDiff = true;
        break;
      case '--baseline':
        opts.baselineDir = path.resolve(next());
        opts.visualDiff = true;
        break;
      case '--tolerance': {
        const raw = next();
        if (!/^\d+$/.test(raw)) {
          throw new RangeError(`Invalid --tolerance value '${raw}' (expected integer 0..255)`);
        }
        const tol = Number.parseInt(raw, 10);
        if (tol < 0 || tol > 255) {
          throw new RangeError(`Invalid --tolerance value '${raw}' (expected integer 0..255)`);
        }
        opts.tolerance = tol;
        break;
      }
      case '--strict-coverage':
        opts.strictCoverage = true;
        break;
      case '--validate-only':
        opts.validateOnly = true;
        break;
      case '-h':
      case '--help':
        opts.help = true;
        break;
      default:
        throw new Error(`Unknown option: ${arg}`);
    }
  }
  if (opts.visualDiff && opts.framesMode === 'off') {
    opts.framesMode = 'checkpoints';
  }
  return opts;
}

const isMain = process.argv[1] && path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url));
if (isMain) {
  const opts = parseFlowRunnerArgs(process.argv.slice(2));
  if (opts.help) {
    console.log(
      [
        'Usage: node tests/web/flow-runner.mjs [options]',
        '',
        '  --dist DIR          Built Rust+WASM site dir (default: dist-wasm-web/site)',
        '  --flows DIR         Directory with *.flow.json specs (default: tests/web/flows)',
        '  --flow ID           Filter flows by id substring',
        '  --workers N         Warm tabs per viewport pool (default: BRULION_WEB_WORKERS, 1 local / 4 CI)',
        '  --report DIR        Output directory for flow-report.{json,md} and filmstrip.html',
        '  --frames[=MODE]     Capture CDP screenshots: checkpoints (default when set), all, or off',
        '  --ring-size N       Max last-N step frames buffered for on-failure filmstrip (default: 6)',
        '  --visual-diff       Compare captured frames against baseline PNGs (emits diff.png + filmstrip.html)',
        '  --baseline DIR      Baseline PNG directory for --visual-diff',
        '  --tolerance N       Per-channel pixel diff tolerance 0..255 (default: 0)',
        '  --strict-coverage   Fail on uncovered browser-supported destinations/settings/pairwise pairs',
        '  --validate-only     Validate specs only (no Chromium required)',
      ].join('\n'),
    );
    process.exit(0);
  }

  if (opts.validateOnly) {
    const manifest = await loadSurfaceManifest();
    const specs = loadAndValidateFlowSpecs(opts.flowsDir, {
      validDestinations: new Set(manifest.destinations.map((d) => d.id)),
      validSettingsSections: new Set(manifest.settingsSections.map((s) => s.id)),
      validFixtures: new Set(FLOW_FIXTURE_IDS),
      validDomains: new Set(VALID_FLOW_DOMAINS),
    });
    console.log(`[flow-runner] validated ${specs.length} flow spec(s) in ${opts.flowsDir}`);
    process.exit(0);
  }

  const report = await runFlowSuite(opts);
  console.log(formatFlowReportMarkdown(report));
  process.exit(report.ok ? 0 : 1);
}
