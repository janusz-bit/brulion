#!/usr/bin/env node
// SPDX-License-Identifier: MIT
//
// Deterministic Longest-Processing-Time (LPT) partitioner for `tests/desktop/**/*.test.mjs`.
// Used by `scripts/desktop-test.sh --workers N` on Linux so heavy suites land in separate
// Xvfb workers and finish together without a single-worker tail straggler.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

// Approximate Linux CI durations (seconds) for the heaviest suites so greedy bin-packing
// spreads them across distinct workers first. Unlisted files receive DEFAULT_WEIGHT.
export const SUITE_WEIGHTS = Object.freeze({
  'ux-bench-smoke.test.mjs': 280,
  'desktop-qa-sweep.test.mjs': 140,
  'mobile-layout-touch-targets.test.mjs': 125,
  'encrypted-notes.test.mjs': 115,
  'typing-during-steps.test.mjs': 105,
  'messages-on-their-way.test.mjs': 95,
  'window-notebook.test.mjs': 90,
  'scanner-photo.test.mjs': 85,
  'tablet-rail-and-log-chips.test.mjs': 75,
  'flashcards-gym-settings.test.mjs': 70,
  'unreadable-drawing.test.mjs': 65,
  'paired-computer-agent.test.mjs': 65,
  'code-terminal-order.test.mjs': 60,
  'unsaved-work-question.test.mjs': 60,
  'share-own-agents.test.mjs': 55,
  'sketch-and-selection-bar.test.mjs': 55,
  'lock-covers-everything.test.mjs': 50,
  'profile-web-storage.test.mjs': 50,
  'render-errors.test.mjs': 45,
  'canvas-saves.test.mjs': 45,
});

export const DEFAULT_WEIGHT = 30;

/** Recursively discovers all `*.test.mjs` files under `dir`, returning sorted POSIX relative paths. */
export function discoverTestFiles(dir, prefix = '') {
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const rel = prefix ? `${prefix}/${entry.name}` : entry.name;
    if (entry.isDirectory()) {
      out.push(...discoverTestFiles(path.join(dir, entry.name), rel));
    } else if (entry.isFile() && entry.name.endsWith('.test.mjs')) {
      out.push(rel);
    }
  }
  return out.sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
}

/**
 * Partitions `files` into `min(workers, files.length)` load-balanced buckets using LPT
 * (largest estimated duration first into the lightest bucket, ties broken by bucket index).
 */
export function partitionTestFiles(files, workers, { weights = SUITE_WEIGHTS, defaultWeight = DEFAULT_WEIGHT } = {}) {
  if (!Number.isInteger(workers) || workers < 1) {
    throw new RangeError(`workers must be a positive integer, got ${workers}`);
  }
  const unique = [...files];
  if (unique.length === 0) return [];
  const count = Math.min(workers, unique.length);
  const weightOf = (file) => weights[path.posix.basename(file)] ?? defaultWeight;

  // Sort by descending weight, then lexicographically for determinism.
  const ordered = unique.sort((a, b) => {
    const diff = weightOf(b) - weightOf(a);
    if (diff !== 0) return diff;
    return a < b ? -1 : a > b ? 1 : 0;
  });

  const buckets = Array.from({ length: count }, () => ({ load: 0, files: [] }));
  for (const file of ordered) {
    let best = 0;
    for (let i = 1; i < buckets.length; i += 1) {
      if (buckets[i].load < buckets[best].load) best = i;
    }
    buckets[best].files.push(file);
    buckets[best].load += weightOf(file);
  }
  return buckets.map((b) => b.files);
}

// CLI mode: `node scripts/desktop-test-partition.mjs <tests-dir> <workers> <out-dir>`
// Writes `<out-dir>/bucket-1.list` ... `<out-dir>/bucket-K.list` (one relative path per line)
// and prints K on stdout.
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [dir, workersRaw, outDir] = process.argv.slice(2);
  if (!dir || !workersRaw || !outDir) {
    console.error('usage: desktop-test-partition.mjs <tests-dir> <workers> <out-dir>');
    process.exit(2);
  }
  const workers = Number(workersRaw);
  if (!Number.isInteger(workers) || workers < 1) {
    console.error(`desktop-test-partition: invalid workers count: ${workersRaw}`);
    process.exit(2);
  }
  const files = discoverTestFiles(dir);
  const weights = process.env.UXB_SMOKE_ONLY?.trim()
    ? { ...SUITE_WEIGHTS, 'ux-bench-smoke.test.mjs': 80 }
    : SUITE_WEIGHTS;
  const buckets = partitionTestFiles(files, workers, { weights });
  fs.mkdirSync(outDir, { recursive: true });
  buckets.forEach((bucket, idx) => {
    fs.writeFileSync(path.join(outDir, `bucket-${idx + 1}.list`), `${bucket.join('\n')}\n`);
  });
  console.log(String(buckets.length));
}
