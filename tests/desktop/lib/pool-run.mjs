#!/usr/bin/env node
// SPDX-License-Identifier: MIT
//
// `node --test` for `scripts/desktop-test.sh --pool`: the same arguments (flags of `node --test`
// and test files; none: every `*.test.mjs` under the working directory, tests/desktop), run as
// two groups — the suites that ask for the pool and may have it (`pool.mjs`) together in one
// process with one app, the others each in a process of their own as always.
// `BRULION_DESKTOP_REVERSE=1` runs the files of each group in reverse order. The exit code is the
// first failing run's.
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { discoverTestFiles } from '../../../scripts/desktop-test-partition.mjs';
import {
  FILES_ENV,
  MANAGED_ENV,
  POOL_ENV,
  classifyFile,
  orderFiles,
  planRuns,
  poolEnabled,
  reverseRequested,
  splitTestArguments,
} from './pool.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));

/** The runs for `args`, as `{ kind, files }`, in the order they are made. */
export function plan(args, { dir = process.cwd(), env = process.env } = {}) {
  const { flags, files: given } = splitTestArguments(args);
  const files = orderFiles(given.length > 0 ? given : discoverTestFiles(dir), {
    reverse: reverseRequested(env),
  });
  return {
    flags,
    runs: planRuns(files, (file) => classifyFile(dir, file), { pool: poolEnabled(env) }),
  };
}

function main() {
  const { flags, runs } = plan(process.argv.slice(2));
  let status = 0;
  for (const run of runs) {
    const env = { ...process.env };
    let command;
    if (run.kind === 'pooled') {
      env[POOL_ENV] = '1';
      env[MANAGED_ENV] = '1';
      env[FILES_ENV] = JSON.stringify(run.files);
      command = [path.join(here, 'pool-entry.mjs')];
      console.log(`[desktop-test] pool: ${run.files.length} stateless suites share one app`);
    } else {
      // A suite that says `pooled` and may not be gets an app of its own, not the pool's.
      delete env[POOL_ENV];
      command = run.files;
      console.log(`[desktop-test] fresh: ${run.files.length} suites, each with an app of its own`);
    }
    const done = spawnSync(process.execPath, ['--test', ...flags, ...command], {
      env,
      stdio: 'inherit',
    });
    const code = done.status ?? (done.signal ? 1 : 0);
    if (code !== 0 && status === 0) {
      status = code;
    }
  }
  process.exit(status);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main();
}
