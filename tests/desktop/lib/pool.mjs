// SPDX-License-Identifier: MIT
//
// Opt-in warm-process pooling for the desktop tests (docs/TAURI.md "Desktop end-to-end tests";
// docs/UI-FLOW-SPEC.md F4). Starting the real app costs seconds and each start
// is a chance to flake, so a suite that only reads and writes notes through the window — a
// *stateless* one — may share one running app with the other such suites: between two of them the
// app is moved to a new, empty notebook and everything a test could have changed is put back
// (`command test-pool-reset`, src-tauri/src/ipc_server.rs).
//
// A suite asks for this with `useApp(…, { pooled: true })`, and only runs pooled when the run asks
// for it (`scripts/desktop-test.sh --pool`, `BRULION_DESKTOP_POOL=1`); by default every suite has
// an app of its own, as before. What follows is the part that needs no app: which suites may be
// pooled, in what order they run, and the pool's own bookkeeping.
import fs from 'node:fs';
import path from 'node:path';

/** The environment variable that turns the pool on for a run. */
export const POOL_ENV = 'BRULION_DESKTOP_POOL';
/** …and the one that reverses the order the files run in (`--reverse`). */
export const REVERSE_ENV = 'BRULION_DESKTOP_REVERSE';
/** …and the one the pool's runner sets: the pool is shut down by it and not by the last suite. */
export const MANAGED_ENV = 'BRULION_DESKTOP_POOL_MANAGED';
/** …and the list of files the runner's entry loads (JSON). */
export const FILES_ENV = 'BRULION_DESKTOP_POOL_FILES';

export function poolEnabled(env = process.env) {
  return env[POOL_ENV] === '1';
}

export function reverseRequested(env = process.env) {
  return env[REVERSE_ENV] === '1';
}

/**
 * A test of a file's name for words in it: `nameWith('lock*', 'pin')` matches `lock-screen`,
 * `app-locked` and `pin`, not `block-quotes` or `pinned-tabs`. A word with `*` also matches the
 * ones that begin with it (`locked`); a word of several parts (`cold-start`) matches them in
 * a row. The name is the file's, without `.test.mjs`.
 */
function nameWith(...words) {
  const alternatives = words.map((word) =>
    word.endsWith('*') ? `${word.slice(0, -1)}[a-z]*` : word,
  );
  return new RegExp(`(^|-)(${alternatives.join('|')})(-|$)`);
}

function hasUseAppEnv(source) {
  const noComments = source.replace(/\/\*[\s\S]*?\*\/|(?<!:)\/\/.*$/gm, '');
  return /\buseApp\([^)]*\{[^}]*\benv\s*[:,}]/s.test(noComments);
}

/**
 * What keeps a suite on a process of its own whatever it says: it starts the app itself, restarts
 * or kills it, locks it, moves its profile, or reads what a start (and not a test) does. Each is
 * a pattern of the file's name or of its source with the reason it is named in.
 */
export const FRESH_ONLY = Object.freeze([
  { why: 'cold start', name: nameWith('cold-start', 'startup', 'boot', 'first-run') },
  { why: 'App Lock / PIN', name: nameWith('lock*', 'pin', 'pin-code', 'applock', 'app-lock') },
  { why: 'restart persistence', name: nameWith('restart*', 'persist*', 'reopen*', 'relaunch*') },
  { why: 'profile migration', name: nameWith('migrat*', 'legacy', 'profile*') },
  { why: 'quit flush', name: nameWith('quit*', 'flush*', 'crash*', 'kill*', 'shutdown', 'exit*') },
  { why: 'index cache of a start', name: nameWith('index-cache') },
  { why: 'starts the app itself', source: /\bApp\.start\(/ },
  { why: 'makes its own profile', source: /\bnew Profile\(/ },
  { why: 'restarts the app', source: /\.restart\(/ },
  { why: 'kills the app', source: /\.kill\(\)/ },
  { why: 'stops the app', source: /\.app\(\)\)\.stop\(|\bapp\.stop\(/ },
  { why: 'asks the app to quit', source: /['"`]quit['"`]/ },
  { why: 'starts the app locked', source: /\blocked:\s*true\b/ },
  { why: 'uses App Lock', source: /applock|app-lock|appLock/i },
  { why: 'sets the app environment', check: hasUseAppEnv },
]);

/** The opt-in a suite carries: `pooled: true` in the options of its `useApp(…)`. */
const MARKED = /\buseApp\([^)]*\{[^}]*\bpooled:\s*true\b/s;

/**
 * `{ mode: 'pooled' | 'fresh', why }` for the suite `file` whose text is `source`. A suite is
 * pooled only when it says so and nothing in `FRESH_ONLY` applies; one that says so and is kept
 * fresh is told apart (`marked: true`) so that the tests of this file can name the mistake.
 */
export function classifySuite(file, source) {
  const name = path.posix.basename(file.replaceAll('\\', '/')).replace(/\.test\.mjs$/, '');
  const marked = MARKED.test(source);
  for (const rule of FRESH_ONLY) {
    if (
      (rule.name && rule.name.test(name)) ||
      (rule.source && rule.source.test(source)) ||
      (rule.check && rule.check(source))
    ) {
      return { mode: 'fresh', why: rule.why, marked };
    }
  }
  if (!marked) {
    return { mode: 'fresh', why: 'not marked `pooled: true`', marked };
  }
  return { mode: 'pooled', why: 'marked `pooled: true`', marked };
}

/** `classifySuite` of the file at `dir/file`. */
export function classifyFile(dir, file) {
  return classifySuite(file, fs.readFileSync(path.resolve(dir, file), 'utf8'));
}

/** `files` in the order they are run (a copy; reversed on request). */
export function orderFiles(files, { reverse = false } = {}) {
  const ordered = [...files];
  return reverse ? ordered.reverse() : ordered;
}

/** Flags of `node --test` that take a value (what `splitTestArguments` must not take for a file). */
const VALUE_FLAGS = new Set([
  '--test-name-pattern',
  '--test-skip-pattern',
  '--test-reporter',
  '--test-reporter-destination',
  '--test-concurrency',
  '--test-shard',
  '--test-timeout',
]);

/**
 * The arguments for `node --test` in `flags` (as given) and the test files among them in `files`:
 * what is no flag and no value of one.
 */
export function splitTestArguments(args) {
  const flags = [];
  const files = [];
  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i];
    if (VALUE_FLAGS.has(arg)) {
      flags.push(arg);
      if (i + 1 < args.length) {
        i += 1;
        flags.push(args[i]);
      }
    } else if (arg.startsWith('-')) {
      flags.push(arg);
    } else {
      files.push(arg);
    }
  }
  return { flags, files };
}

/**
 * The runs of one `desktop-test.sh --pool` worker: the pooled suites in one process through the
 * pool's entry, the rest each in a process of their own; `files` already in the order wanted.
 * Pooled suites come first: they are the ones that gain from running together, and the order
 * between the two groups is of no consequence (each suite starts from a profile of its own).
 * Without `pool` (a run that only reverses) every file is of the second group.
 */
export function planRuns(files, classify, { pool = true } = {}) {
  const pooled = [];
  const fresh = [];
  for (const file of files) {
    (pool && classify(file).mode === 'pooled' ? pooled : fresh).push(file);
  }
  const runs = [];
  if (pooled.length > 0) {
    runs.push({ kind: 'pooled', files: pooled });
  }
  if (fresh.length > 0) {
    runs.push({ kind: 'fresh', files: fresh });
  }
  return runs;
}

/**
 * One app that is lent to a suite after another. `start(key)` makes the app for a kind of suite
 * (`key`: what makes two apps differ, e.g. their environment), `reset(app)` gives it the next suite
 * as an app that has just started, `stop(app)` ends it. An app that fails its reset is thrown away
 * — whatever the last suite left would reach the next — and the next suite starts a new one.
 *
 * Suites run one after another in the process that holds the pool. The runner loads their files
 * together, so a file's `after` hooks run only when the last file has finished: a lease is
 * therefore taken over by the next `acquire` (the lessee before it is done by then), and
 * `release` is for a lessee that wants to give the app back at once.
 */
export class AppPool {
  #start;
  #reset;
  #stop;
  #entry = null;
  #lease = 0;
  /** How many apps were started, reset, thrown away and leases taken over (for the pool's tests). */
  stats = { starts: 0, resets: 0, discards: 0, takenOver: 0 };

  constructor({ start, reset, stop }) {
    this.#start = start;
    this.#reset = reset;
    this.#stop = stop;
  }

  /** Whether a lease is out that nobody has given back or taken over. */
  get leased() {
    return this.#lease > 0 && this.#entry?.leased === this.#lease;
  }

  /** A lease on an app for the kind of suite `key` names: `{ app, release() }`. */
  async acquire(key = '') {
    if (this.leased) {
      this.stats.takenOver += 1;
    }
    // A lease out is out of date from here on, whatever fails below.
    const lease = ++this.#lease;
    if (this.#entry) {
      this.#entry.leased = 0;
    }
    if (this.#entry && this.#entry.key !== key) {
      await this.#discard();
    }
    if (!this.#entry) {
      this.stats.starts += 1;
      this.#entry = { key, app: await this.#start(key), leased: 0 };
    }
    try {
      this.stats.resets += 1;
      await this.#reset(this.#entry.app);
    } catch (err) {
      await this.#discard();
      throw err;
    }
    this.#entry.leased = lease;
    const { app } = this.#entry;
    return {
      app,
      release: () => {
        if (this.#entry?.leased === lease) {
          this.#entry.leased = 0;
        }
      },
    };
  }

  async #discard() {
    const entry = this.#entry;
    this.#entry = null;
    if (entry) {
      this.stats.discards += 1;
      await this.#stop(entry.app);
    }
  }

  /** Ends the app, if there is one. */
  async shutdown() {
    await this.#discard();
  }
}
