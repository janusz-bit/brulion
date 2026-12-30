// SPDX-License-Identifier: MIT
//
// The test file of a pooled run (`pool-run.mjs`): loads the pooled suites one after another in the
// one process that holds the pool's app, in the order `BRULION_DESKTOP_POOL_FILES` gives, and ends
// the app when the last of them has run. Not a suite itself.
import path from 'node:path';
import { after, test } from 'node:test';
import { pathToFileURL } from 'node:url';
import { shutdownPool } from './app.mjs';
import { FILES_ENV } from './pool.mjs';

const files = JSON.parse(process.env[FILES_ENV] ?? '[]');

for (const file of files) {
  try {
    await import(pathToFileURL(path.resolve(process.cwd(), file)).href);
  } catch (err) {
    // A file that cannot be loaded fails by name, and the others still run.
    test(`load ${file}`, () => {
      throw err;
    });
  }
}

// Registered last: it runs after the files' own hooks.
after(() => shutdownPool());
