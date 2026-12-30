// SPDX-License-Identifier: MIT
//
// The test file of a pooled run (`pool-run.mjs`): loads the pooled suites one after another in the
// one process that holds the pool's app, in the order `BRULION_DESKTOP_POOL_FILES` gives, and ends
// the app when the last of them has run. Not a suite itself.
import path from 'node:path';
import { after, describe, test } from 'node:test';
import { pathToFileURL } from 'node:url';
import { shutdownPool } from './app.mjs';
import { FILES_ENV } from './pool.mjs';

const files = JSON.parse(process.env[FILES_ENV] ?? '[]');

// Wrap each suite in its own `describe()` so Node scopes `afterEach` and `after` hooks to that
// file instead of running every earlier file's `afterEach` on every later test (and releasing each
// lease right at its own suite boundary). Keep `try/catch` inside `describe()` because Node 22
// otherwise exits 0 when an async `describe()` callback throws with zero registered tests.
for (const file of files) {
  describe(file, async () => {
    try {
      await import(pathToFileURL(path.resolve(process.cwd(), file)).href);
    } catch (err) {
      test(`load ${file}`, () => {
        throw err;
      });
    }
  });
}

// Registered last: it runs after the files' own suites finish.
after(() => shutdownPool());
