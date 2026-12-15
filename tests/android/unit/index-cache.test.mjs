// SPDX-License-Identifier: AGPL-3.0-or-later

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import {
  buildPrivateFileProbe,
  findStartupIndexInDiagLogs,
  findStartupIndexInLogcat,
  formatColdStartDiagnostic,
  parseColdStartDiagnostic,
  parsePrivateFileProbe,
  parseStartupIndexLine,
  resolvePrivateShell,
} from '../lib/index-cache.mjs';

test('parseStartupIndexLine parses absent and used Rust startup lines', () => {
  const absent = parseStartupIndexLine(
    '[brulion INFO startup] startup: index: 220 notes, 0 from the index cache, 220 parsed (cache absent; full-text index built later) in 184 ms',
  );
  assert.deepEqual(absent, {
    raw: 'startup: index: 220 notes, 0 from the index cache, 220 parsed (cache absent; full-text index built later) in 184 ms',
    summary: '220 notes, 0 from the index cache, 220 parsed (cache absent; full-text index built later) in 184 ms',
    notes: 220,
    fromCache: 0,
    parsed: 220,
    cache: 'absent',
    fullText: 'built later',
    elapsedMs: 184,
  });

  const used = parseStartupIndexLine(
    'startup: index: 220 notes, 220 from the index cache, 0 parsed (cache used; full-text index from the cache) in 37 ms',
  );
  assert.deepEqual(used, {
    raw: 'startup: index: 220 notes, 220 from the index cache, 0 parsed (cache used; full-text index from the cache) in 37 ms',
    summary: '220 notes, 220 from the index cache, 0 parsed (cache used; full-text index from the cache) in 37 ms',
    notes: 220,
    fromCache: 220,
    parsed: 0,
    cache: 'used',
    fullText: 'from the cache',
    elapsedMs: 37,
  });

  assert.equal(parseStartupIndexLine('startup: setup: config 10.0 ms'), null);
});

test('findStartupIndexInLogcat scopes matches to the requested PID', () => {
  const logcat = [
    '12-14 23:37:15.739  2839  2860 I RustStdoutStderr: [brulion INFO startup] startup: index: 220 notes, 0 from the index cache, 220 parsed (cache absent; full-text index built later) in 190 ms',
    '12-14 23:37:26.665  3077  3100 I RustStdoutStderr: [brulion INFO startup] startup: index: 220 notes, 220 from the index cache, 0 parsed (cache used; full-text index from the cache) in 41 ms',
  ].join('\n');

  assert.equal(findStartupIndexInLogcat(logcat, 2839)?.cache, 'absent');
  assert.equal(findStartupIndexInLogcat(logcat, 3077)?.cache, 'used');
  assert.equal(findStartupIndexInLogcat(logcat, 3077)?.parsed, 0);
  assert.equal(findStartupIndexInLogcat(logcat, 9999), null);
});

test('findStartupIndexInDiagLogs ignores earlier runs and parses current entry', () => {
  const logs = {
    entries: [
      {
        earlier: true,
        message:
          'startup: index: 220 notes, 0 from the index cache, 220 parsed (cache absent; full-text index built later) in 190 ms',
      },
      {
        earlier: false,
        message: 'device state: /data/user/0/io.github.januszbit.brulion/vaults/0123456789abcdef',
      },
      {
        earlier: false,
        message:
          'startup: index: 220 notes, 220 from the index cache, 0 parsed (cache used; full-text index from the cache) in 38 ms',
      },
    ],
  };

  const parsed = findStartupIndexInDiagLogs(logs);
  assert.equal(parsed?.cache, 'used');
  assert.equal(parsed?.fromCache, 220);
  assert.equal(parsed?.parsed, 0);

  assert.equal(
    findStartupIndexInDiagLogs({ entries: [logs.entries[0]] }),
    null,
    'entries from earlier runs must not match the current start',
  );
});

test('formatColdStartDiagnostic and parseColdStartDiagnostic round-trip cleanly', () => {
  const index = parseStartupIndexLine(
    'startup: index: 220 notes, 220 from the index cache, 0 parsed (cache used; full-text index from the cache) in 35 ms',
  );
  const line = formatColdStartDiagnostic({
    label: 'index cache used',
    journalMs: 2410.4,
    marks: { boot: 230, runtime: 235, interactive: 350 },
    index,
  });
  assert.deepEqual(parseColdStartDiagnostic(line), {
    label: 'index cache used',
    journalMs: 2410,
    index: index.summary,
    marks: { boot: 230, runtime: 235, interactive: 350 },
  });

  const legacy = formatColdStartDiagnostic({
    journalMs: 2889,
    marks: { boot: 240, runtime: 242, interactive: 365 },
  });
  assert.deepEqual(parseColdStartDiagnostic(legacy, 'relaunch'), {
    label: 'relaunch',
    journalMs: 2889,
    index: '',
    marks: { boot: 240, runtime: 242, interactive: 365 },
  });
});

test('buildPrivateFileProbe works in POSIX sh and detects creation and atomic replacement', () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), 'brulion-probe-'));
  try {
    const file = path.join(dir, 'index-cache.bin');
    const runProbe = () =>
      parsePrivateFileProbe(execFileSync('sh', ['-c', buildPrivateFileProbe(file)], { encoding: 'utf8' }));

    assert.equal(runProbe(), null);

    writeFileSync(file, 'zażółć pierwsza wersja', 'utf8');
    const first = runProbe();
    assert.ok(first);
    assert.ok(first.size > 0);
    assert.ok(first.digest.length > 0);

    const tmp = path.join(dir, '.brulion.tmp-next');
    writeFileSync(tmp, 'zażółć druga wersja — dłuższa niż pierwsza', 'utf8');
    renameSync(tmp, file);
    const second = runProbe();
    assert.ok(second);
    assert.notEqual(second.digest, first.digest);
    assert.notEqual(second.size, first.size);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('resolvePrivateShell selects run-as, su, or adb root in order and cleans up adb root', async () => {
  const appDataDir = '/data/user/0/io.github.januszbit.brulion';

  // 1. run-as succeeds on debuggable APKs
  {
    const seen = [];
    const adb = {
      async shell(cmd) {
        seen.push(cmd);
        if (cmd.startsWith('run-as ')) return 'OK\n';
        throw new Error('permission denied');
      },
      async run() {
        throw new Error('adb root should not be called when run-as works');
      },
    };
    const priv = await resolvePrivateShell(adb, appDataDir, { waitTimeoutMs: 500, waitIntervalMs: 10 });
    assert.equal(priv.method, 'run-as');
    assert.equal((await priv.run('echo hi')).trim(), 'OK');
    await priv.cleanup();
    assert.ok(seen.some((c) => c.startsWith('run-as io.github.januszbit.brulion sh -c ')));
  }

  // 2. su 0 succeeds when run-as rejects a release APK
  {
    const adb = {
      async shell(cmd) {
        if (cmd.startsWith('su 0 ')) return 'OK\n';
        throw new Error('denied');
      },
      async run() {
        throw new Error('adb root should not be called when su 0 works');
      },
    };
    const priv = await resolvePrivateShell(adb, appDataDir, { waitTimeoutMs: 500, waitIntervalMs: 10 });
    assert.equal(priv.method, 'su-0');
    await priv.cleanup();
  }

  // 3. adb root fallback succeeds and cleanup restores unroot
  {
    let rooted = false;
    const runs = [];
    const adb = {
      async shell(cmd) {
        if (rooted && !cmd.startsWith('run-as ') && !cmd.startsWith('su ')) return 'OK\n';
        if (!rooted && cmd === 'echo OK') return 'OK\n';
        throw new Error('permission denied');
      },
      async run(args) {
        runs.push(args.join(' '));
        if (args[0] === 'root') {
          rooted = true;
          return 'restarting adbd as root\n';
        }
        if (args[0] === 'unroot') {
          rooted = false;
          return 'restarting adbd as non root\n';
        }
        return '';
      },
    };
    const priv = await resolvePrivateShell(adb, appDataDir, { waitTimeoutMs: 500, waitIntervalMs: 10 });
    assert.equal(priv.method, 'adb-root');
    assert.equal(rooted, true);
    await priv.cleanup();
    assert.equal(rooted, false);
    assert.deepEqual(runs, ['root', 'wait-for-device', 'unroot', 'wait-for-device']);
  }

  // 4. fails clearly when no strategy can inspect private storage
  {
    const adb = {
      async shell() {
        throw new Error('denied');
      },
      async run(args) {
        if (args[0] === 'root') return 'adbd cannot run as root in production builds\n';
        return '';
      },
    };
    await assert.rejects(
      () => resolvePrivateShell(adb, appDataDir, { waitTimeoutMs: 200, waitIntervalMs: 10 }),
      /cannot inspect private app storage/,
    );
  }
});
