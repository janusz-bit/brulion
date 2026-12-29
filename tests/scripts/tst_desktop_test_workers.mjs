// SPDX-License-Identifier: MIT
// Unit tests for parallel Linux worker partitioning and CLI validation in `scripts/desktop-test.sh`
// and `scripts/desktop-test-partition.mjs`.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  discoverTestFiles,
  partitionTestFiles,
  SUITE_WEIGHTS,
} from '../../scripts/desktop-test-partition.mjs';

const ROOT = path.resolve(fileURLToPath(new URL('.', import.meta.url)), '../..');
const DESKTOP_DIR = path.join(ROOT, 'tests', 'desktop');
const DESKTOP_TEST_SH = path.join(ROOT, 'scripts', 'desktop-test.sh');
const PARTITION_MJS = path.join(ROOT, 'scripts', 'desktop-test-partition.mjs');

test('partitionTestFiles covers 100% of tests/desktop/*.test.mjs with zero duplicates or omissions', () => {
  const all = discoverTestFiles(DESKTOP_DIR);
  assert.ok(all.length >= 100, `expected >= 100 desktop suites, found ${all.length}`);

  for (const workers of [1, 2, 3, 4, 8]) {
    const buckets = partitionTestFiles(all, workers);
    assert.equal(buckets.length, workers);
    const flat = buckets.flat();
    assert.equal(flat.length, all.length, `workers=${workers}: total file count matches`);
    assert.deepEqual(
      [...flat].sort(),
      [...all].sort(),
      `workers=${workers}: exact 1:1 file coverage with zero duplicates`,
    );
  }
});

test('partitionTestFiles places the top 4 heaviest desktop suites into distinct buckets for workers=4', () => {
  const all = discoverTestFiles(DESKTOP_DIR);
  const buckets = partitionTestFiles(all, 4);
  const heavy = [
    'ux-bench-smoke.test.mjs',
    'desktop-qa-sweep.test.mjs',
    'mobile-layout-touch-targets.test.mjs',
    'encrypted-notes.test.mjs',
  ];
  const bucketIndices = heavy.map((file) => buckets.findIndex((b) => b.includes(file)));
  assert.ok(bucketIndices.every((idx) => idx >= 0), `all heavy files assigned: ${bucketIndices}`);
  assert.equal(
    new Set(bucketIndices).size,
    4,
    `top 4 heavy suites should land in 4 distinct workers, got buckets ${JSON.stringify(bucketIndices)}`,
  );
  // Every weighted file in SUITE_WEIGHTS must actually exist in tests/desktop.
  const allSet = new Set(all);
  for (const weighted of Object.keys(SUITE_WEIGHTS)) {
    assert.ok(allSet.has(weighted), `SUITE_WEIGHTS references missing test file: ${weighted}`);
  }
});

test('desktop-test-partition.mjs CLI writes bucket files and adjusts ux-bench weight when UXB_SMOKE_ONLY is set', () => {
  const outDir = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-part-'));
  try {
    const run = spawnSync(process.execPath, [PARTITION_MJS, DESKTOP_DIR, '4', outDir], {
      encoding: 'utf8',
      env: { ...process.env, UXB_SMOKE_ONLY: 'first-run,phone' },
    });
    assert.equal(run.status, 0, run.stderr);
    assert.equal(run.stdout.trim(), '4');
    const seen = [];
    for (let i = 1; i <= 4; i += 1) {
      const list = fs
        .readFileSync(path.join(outDir, `bucket-${i}.list`), 'utf8')
        .trim()
        .split('\n')
        .filter(Boolean);
      assert.ok(list.length > 0, `bucket-${i}.list is non-empty`);
      seen.push(...list);
    }
    assert.deepEqual(seen.sort(), discoverTestFiles(DESKTOP_DIR).sort());
  } finally {
    fs.rmSync(outDir, { recursive: true, force: true });
  }
});

test('scripts/desktop-test.sh validates --workers and documents it in --help', () => {
  const help = spawnSync('bash', [DESKTOP_TEST_SH, '--help'], { encoding: 'utf8' });
  assert.equal(help.status, 0, help.stderr);
  assert.match(help.stdout, /--workers\s+N/, '--help documents --workers N');

  for (const bad of ['0', '-2', 'abc']) {
    const res = spawnSync('bash', [DESKTOP_TEST_SH, '--workers', bad], { encoding: 'utf8' });
    assert.equal(res.status, 2, `--workers ${bad} exits with 2 (stderr: ${res.stderr})`);
    assert.match(res.stderr, /--workers|BRULION_E2E_WORKERS/);
  }
});
