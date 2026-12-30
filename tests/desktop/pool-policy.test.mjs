// SPDX-License-Identifier: MIT
//
// The rules of the desktop tests' warm-process pool (lib/pool.mjs) that need no app: which suites
// may share one, in what order a run takes them, and what the pool does with its app. (The pool
// with the real app is tested by pooled-vault-isolation.test.mjs.) Starts no app.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { discoverTestFiles } from '../../scripts/desktop-test-partition.mjs';
import { plan } from './lib/pool-run.mjs';
import {
  AppPool,
  FRESH_ONLY,
  POOL_ENV,
  REVERSE_ENV,
  classifyFile,
  classifySuite,
  orderFiles,
  planRuns,
  poolEnabled,
  reverseRequested,
  splitTestArguments,
} from './lib/pool.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');

// (Built from parts: this file's own text must not read as a suite that asks for the pool.)
const startApp = (options) => `const session = ${'use'}App({ after, afterEach }, ${options});`;
const pooledSource = (body = '') => `${startApp('{ setup: true, pooled: true }')}\n${body}`;

test('a suite is pooled only when it says so', () => {
  assert.equal(classifySuite('tasks.test.mjs', pooledSource()).mode, 'pooled');
  const unmarked = classifySuite('tasks.test.mjs', startApp('{ setup: true }'));
  assert.equal(unmarked.mode, 'fresh');
  assert.equal(unmarked.marked, false);
  assert.equal(classifySuite('tasks.test.mjs', startApp('{ pooled: false }')).mode, 'fresh');
  assert.equal(classifySuite('x.test.mjs', '// pooled: true, in a comment').mode, 'fresh');
});

test('the words of a suite that needs an app of its own keep it off the pool, even when it says pooled', () => {
  const kept = [
    ['cold-start.test.mjs', 'cold start'],
    ['first-run.test.mjs', 'cold start'],
    ['locked-start.test.mjs', 'App Lock / PIN'],
    ['lock-covers-everything.test.mjs', 'App Lock / PIN'],
    ['pin-code.test.mjs', 'App Lock / PIN'],
    ['restart-keeps-notes.test.mjs', 'restart persistence'],
    ['settings-persist.test.mjs', 'restart persistence'],
    ['profile-web-storage.test.mjs', 'profile migration'],
    ['legacy-import.test.mjs', 'profile migration'],
    ['quit-flushes-drafts.test.mjs', 'quit flush'],
    ['drafts-flush.test.mjs', 'quit flush'],
    ['index-cache.test.mjs', 'index cache of a start'],
  ];
  for (const [file, why] of kept) {
    const verdict = classifySuite(file, pooledSource());
    assert.equal(verdict.mode, 'fresh', file);
    assert.equal(verdict.why, why, file);
    assert.equal(verdict.marked, true, `${file} is marked, and kept off by its name`);
  }
});

test('what a suite does keeps it off the pool, even when it says pooled', () => {
  const kept = [
    ['starts the app itself', "const app = await App.start(new Profile(), ['--size', '412x915']);"],
    ['restarts the app', 'await session.restart();'],
    ['kills the app', 'await app.kill();'],
    ['stops the app', 'await (await session.app()).stop();'],
    ['asks the app to quit', "await app.control.call('quit');"],
    ['starts the app locked', "await App.start(profile, [], { locked: true });"],
    ['uses App Lock', 'await app.click({ objectName: "applock-set-pin" });'],
    ['sets the app environment', `${'use'}App({ after, afterEach }, { env: { TZ: 'Pacific/Kiritimati' }, pooled: true });`],
    ['sets the app environment (shorthand)', `${'use'}App({ after, afterEach }, { setup: true, pooled: true, env });`],
    [
      'sets the app environment (comment with paren)',
      `${'use'}App(\n  { after, afterEach },\n  // comment (with parens).\n  { setup: true, pooled: true, env: { FOO: '1' } },\n);`,
    ],
  ];
  for (const [why, line] of kept) {
    const verdict = classifySuite('notes.test.mjs', pooledSource(line));
    assert.equal(verdict.mode, 'fresh', why);
    assert.equal(verdict.marked, true, why);
  }
  // …and each reason is named once, so that a run tells why a suite is not pooled.
  assert.equal(new Set(FRESH_ONLY.map((rule) => rule.why)).size >= 9, true);
});

test('a name that only contains such a word does not keep a suite off the pool', () => {
  for (const file of ['block-quotes.test.mjs', 'pinned-tabs.test.mjs', 'wiki-links.test.mjs', 'tasks.test.mjs']) {
    assert.equal(classifySuite(file, pooledSource()).mode, 'pooled', file);
  }
});

test('in the tree: every suite that asks for the pool may have it, and no suite that needs a start is pooled', () => {
  const files = discoverTestFiles(here);
  assert.ok(files.length > 100, `found ${files.length} suites`);
  const mistakes = [];
  const pooled = [];
  for (const file of files) {
    const verdict = classifyFile(here, file);
    if (verdict.marked && verdict.mode !== 'pooled') {
      mistakes.push(`${file} asks for the pool but ${verdict.why}`);
    }
    if (verdict.mode === 'pooled') {
      pooled.push(file);
    }
  }
  assert.deepEqual(mistakes, [], 'a suite that cannot be pooled must not ask for it');
  assert.ok(pooled.length >= 45, `only ${pooled.length} suites are pooled`);

  // The tests of a start, a lock, a restart, a profile, a quit, custom env, OS clipboard,
  // paired-computer state, or root crash/recovery logs — the ones that exist.
  const mustStayFresh = [
    'cold-start.test.mjs',
    'first-run.test.mjs',
    'index-cache.test.mjs',
    'locked-start.test.mjs',
    'lock-covers-everything.test.mjs',
    'profile-web-storage.test.mjs',
    'drafts-asked-about.test.mjs',
    'dates.test.mjs',
    'remote-threads.test.mjs',
    'cli.test.mjs',
    'desktop-qa-sweep.test.mjs',
    'extension-timers-notify.test.mjs',
    'image-copy-share.test.mjs',
    'remote-terminal.test.mjs',
    'render-errors.test.mjs',
    'secret-clipboard.test.mjs',
  ].filter((file) => fs.existsSync(path.join(here, file)));
  assert.ok(mustStayFresh.length >= 15, 'the suites this guards are there');
  for (const file of mustStayFresh) {
    assert.equal(classifyFile(here, file).mode, 'fresh', file);
    assert.ok(!pooled.includes(file), file);
  }

  // A suite that restarts, kills or starts the app is never pooled, whatever its name.
  for (const file of files) {
    const source = fs.readFileSync(path.join(here, file), 'utf8');
    if (/\.restart\(|\bApp\.start\(|\.kill\(\)/.test(source) && !file.startsWith('pool')) {
      assert.ok(!pooled.includes(file), `${file} starts or ends the app itself`);
    }
  }
});

test('files run in the order given, or the reverse of it, and the list given is left alone', () => {
  const given = ['a.test.mjs', 'b.test.mjs', 'c.test.mjs'];
  assert.deepEqual(orderFiles(given), given);
  assert.deepEqual(orderFiles(given, { reverse: true }), ['c.test.mjs', 'b.test.mjs', 'a.test.mjs']);
  assert.deepEqual(given, ['a.test.mjs', 'b.test.mjs', 'c.test.mjs']);
});

test('the arguments of node --test are told apart from its files', () => {
  assert.deepEqual(
    splitTestArguments([
      '--test-concurrency=1',
      '--test-reporter=spec',
      '--test-name-pattern',
      'Żółć',
      '--test-timeout',
      '1000',
      'a.test.mjs',
      'sub/b.test.mjs',
    ]),
    {
      flags: ['--test-concurrency=1', '--test-reporter=spec', '--test-name-pattern', 'Żółć', '--test-timeout', '1000'],
      files: ['a.test.mjs', 'sub/b.test.mjs'],
    },
  );
  assert.deepEqual(splitTestArguments([]), { flags: [], files: [] });
});

test('a run is one pooled group, then the suites that have an app each; without the pool, only those', () => {
  const classify = (file) => ({ mode: file.startsWith('p-') ? 'pooled' : 'fresh' });
  const files = ['p-1.test.mjs', 'f-1.test.mjs', 'p-2.test.mjs'];
  assert.deepEqual(planRuns(files, classify), [
    { kind: 'pooled', files: ['p-1.test.mjs', 'p-2.test.mjs'] },
    { kind: 'fresh', files: ['f-1.test.mjs'] },
  ]);
  assert.deepEqual(planRuns(files, classify, { pool: false }), [{ kind: 'fresh', files }]);
  assert.deepEqual(planRuns(['f-1.test.mjs'], classify), [{ kind: 'fresh', files: ['f-1.test.mjs'] }]);
  assert.deepEqual(planRuns([], classify), []);
});

test('the pool and the order are asked for by the environment, and nothing else turns them on', () => {
  assert.equal(poolEnabled({}), false);
  assert.equal(poolEnabled({ [POOL_ENV]: '0' }), false);
  assert.equal(poolEnabled({ [POOL_ENV]: 'true' }), false);
  assert.equal(poolEnabled({ [POOL_ENV]: '1' }), true);
  assert.equal(reverseRequested({}), false);
  assert.equal(reverseRequested({ [REVERSE_ENV]: '1' }), true);
});

test("the pool's runner plans from a folder of suites: the pooled ones together, reversed on request", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'pool-plan-'));
  try {
    fs.mkdirSync(path.join(dir, 'sub'));
    const suites = {
      'a-notes.test.mjs': pooledSource(),
      'b-lock.test.mjs': pooledSource(),
      'c-views.test.mjs': pooledSource(),
      'd-plain.test.mjs': startApp('{ setup: true }'),
      'sub/e-deep.test.mjs': pooledSource(),
    };
    for (const [file, source] of Object.entries(suites)) {
      fs.writeFileSync(path.join(dir, file), source);
    }
    const asked = (extra) => plan(['--test-reporter=spec'], { dir, env: { [POOL_ENV]: '1', ...extra } });

    const forward = asked({});
    assert.deepEqual(forward.flags, ['--test-reporter=spec']);
    assert.deepEqual(forward.runs, [
      { kind: 'pooled', files: ['a-notes.test.mjs', 'c-views.test.mjs', 'sub/e-deep.test.mjs'] },
      { kind: 'fresh', files: ['b-lock.test.mjs', 'd-plain.test.mjs'] },
    ]);

    const reversed = asked({ [REVERSE_ENV]: '1' });
    assert.deepEqual(reversed.runs, [
      { kind: 'pooled', files: ['sub/e-deep.test.mjs', 'c-views.test.mjs', 'a-notes.test.mjs'] },
      { kind: 'fresh', files: ['d-plain.test.mjs', 'b-lock.test.mjs'] },
    ]);

    // Named files are taken as they are; the pool off puts them all on apps of their own.
    const named = plan(['c-views.test.mjs', 'a-notes.test.mjs'], { dir, env: { [POOL_ENV]: '1' } });
    assert.deepEqual(named.runs, [{ kind: 'pooled', files: ['c-views.test.mjs', 'a-notes.test.mjs'] }]);
    const off = plan([], { dir, env: { [REVERSE_ENV]: '1' } });
    assert.deepEqual(off.runs.map((run) => run.kind), ['fresh']);
    assert.equal(off.runs[0].files.length, 5);
    assert.equal(off.runs[0].files[0], 'sub/e-deep.test.mjs');
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

/** An `AppPool` over fake apps that note what is done to them. */
function fakePool({ failReset = () => false } = {}) {
  const log = [];
  let made = 0;
  const pool = new AppPool({
    start: async (key) => {
      made += 1;
      log.push(`start ${made} [${key}]`);
      return { id: made, resets: 0 };
    },
    reset: async (app) => {
      app.resets += 1;
      if (failReset(app)) {
        log.push(`reset ${app.id} failed`);
        throw new Error('reset failed');
      }
      log.push(`reset ${app.id}`);
    },
    stop: async (app) => {
      log.push(`stop ${app.id}`);
    },
  });
  return { pool, log };
}

test('the pool starts one app and resets it for each suite that comes', async () => {
  const { pool, log } = fakePool();
  const first = await pool.acquire('');
  first.release();
  const second = await pool.acquire('');
  assert.equal(second.app, first.app, 'the same app');
  second.release();
  const third = await pool.acquire('');
  assert.equal(third.app, first.app);
  assert.deepEqual(log, ['start 1 []', 'reset 1', 'reset 1', 'reset 1']);
  assert.deepEqual(pool.stats, { starts: 1, resets: 3, discards: 0, takenOver: 0 });
  await pool.shutdown();
  assert.deepEqual(log.at(-1), 'stop 1');
});

test('a suite that does not give the app back loses it to the next one', async () => {
  // (The runner loads the files together: a file's `after` runs when the last has finished.)
  const { pool } = fakePool();
  const first = await pool.acquire('');
  assert.equal(pool.leased, true);
  const second = await pool.acquire('');
  assert.equal(pool.stats.takenOver, 1);
  first.release(); // late: the app is the second's now
  assert.equal(pool.leased, true, "the late release did not take the second's lease");
  second.release();
  assert.equal(pool.leased, false);
  second.release(); // twice is as once
  await pool.shutdown();
});

test('an app of another environment is a new app, and the old one is ended first', async () => {
  const { pool, log } = fakePool();
  (await pool.acquire('{"TZ":"UTC"}')).release();
  (await pool.acquire('{"TZ":"UTC"}')).release();
  (await pool.acquire('{"TZ":"Europe/Warsaw"}')).release();
  assert.deepEqual(log, [
    'start 1 [{"TZ":"UTC"}]',
    'reset 1',
    'reset 1',
    'stop 1',
    'start 2 [{"TZ":"Europe/Warsaw"}]',
    'reset 2',
  ]);
  await pool.shutdown();
  await pool.shutdown(); // once only
  assert.equal(log.filter((line) => line.startsWith('stop')).length, 2);
});

test('an app that fails its reset is thrown away, not lent on with what the last suite left', async () => {
  let failures = 1;
  const { pool, log } = fakePool({ failReset: () => failures-- > 0 });
  await assert.rejects(pool.acquire(''), /reset failed/);
  assert.deepEqual(log, ['start 1 []', 'reset 1 failed', 'stop 1']);
  const lease = await pool.acquire('');
  assert.equal(lease.app.id, 2, 'a new app');
  assert.equal(pool.leased, true);
  await pool.shutdown();
});

test('scripts/desktop-test.sh takes --pool and --reverse and says what they do', () => {
  const help = spawnSync('bash', [path.join(root, 'scripts', 'desktop-test.sh'), '--help'], {
    encoding: 'utf8',
  });
  assert.equal(help.status, 0);
  assert.match(help.stdout, /--pool\b/);
  assert.match(help.stdout, /--reverse\b/);
  assert.match(help.stdout, /pooled: true/);
});

test('pool-entry.mjs scopes afterEach and after hooks per suite without cross-suite fan-out', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'pool-entry-scope-'));
  try {
    const logFile = path.join(dir, 'events.log');
    const writeLog = (event) =>
      `fs.appendFileSync(${JSON.stringify(logFile)}, ${JSON.stringify(event + '\n')});`;
    fs.writeFileSync(
      path.join(dir, 'a.test.mjs'),
      `import fs from 'node:fs'; import { after, afterEach, test } from 'node:test';
       afterEach(() => { ${writeLog('a:afterEach')} });
       after(() => { ${writeLog('a:after')} });
       test('a1', () => { ${writeLog('a:1')} });
       test('a2', () => { ${writeLog('a:2')} });`,
    );
    fs.writeFileSync(
      path.join(dir, 'b.test.mjs'),
      `import fs from 'node:fs'; import { after, afterEach, test } from 'node:test';
       afterEach(() => { ${writeLog('b:afterEach')} });
       after(() => { ${writeLog('b:after')} });
       test('b1', () => { ${writeLog('b:1')} });`,
    );
    const childEnv = { ...process.env, BRULION_DESKTOP_POOL_FILES: JSON.stringify(['a.test.mjs', 'b.test.mjs']) };
    delete childEnv.NODE_TEST_CONTEXT;
    const done = spawnSync(
      process.execPath,
      ['--test', '--test-concurrency=1', path.join(here, 'lib', 'pool-entry.mjs')],
      {
        cwd: dir,
        env: childEnv,
        encoding: 'utf8',
      },
    );
    assert.equal(done.status, 0, done.stdout + done.stderr);
    const events = fs.readFileSync(logFile, 'utf8').trim().split('\n');
    assert.deepEqual(events, [
      'a:1',
      'a:afterEach',
      'a:2',
      'a:afterEach',
      'a:after',
      'b:1',
      'b:afterEach',
      'b:after',
    ]);

    // A suite with a broken import must fail the run non-zero while later suites still execute.
    fs.writeFileSync(path.join(dir, 'broken.test.mjs'), 'this is not valid javascript (');
    const brokenLog = path.join(dir, 'broken.log');
    fs.writeFileSync(
      path.join(dir, 'c.test.mjs'),
      `import fs from 'node:fs'; import { test } from 'node:test';
       test('c1', () => { fs.appendFileSync(${JSON.stringify(brokenLog)}, 'c:1\\n'); });`,
    );
    const brokenEnv = { ...childEnv, BRULION_DESKTOP_POOL_FILES: JSON.stringify(['broken.test.mjs', 'c.test.mjs']) };
    const failed = spawnSync(
      process.execPath,
      ['--test', '--test-concurrency=1', path.join(here, 'lib', 'pool-entry.mjs')],
      {
        cwd: dir,
        env: brokenEnv,
        encoding: 'utf8',
      },
    );
    assert.notEqual(failed.status, 0, failed.stdout + failed.stderr);
    assert.equal(fs.readFileSync(brokenLog, 'utf8'), 'c:1\n');
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
