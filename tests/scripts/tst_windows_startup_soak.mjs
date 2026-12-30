// SPDX-License-Identifier: MIT
// Unit & integration tests for Windows Error Reporting (`LocalDumps`) capture in
// `.github/workflows/desktop-e2e.yml` and the manual/CI Windows startup soak harness
// (`scripts/windows-startup-soak.mjs`).
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(fileURLToPath(new URL('.', import.meta.url)), '../..');
const WORKFLOW_PATH = path.join(ROOT, '.github', 'workflows', 'desktop-e2e.yml');
const SCRIPT_TESTS_WORKFLOW = path.join(ROOT, '.github', 'workflows', 'script-tests.yml');
const SOAK_SCRIPT = path.join(ROOT, 'scripts', 'windows-startup-soak.mjs');

/**
 * Writes an executable Node stub acting like `brulion.exe --remote-control` (with `e2e`
 * loopback TCP control via `BRULION_E2E_CONTROL`). Behaviour is controlled via env vars.
 */
function writeFakeAppStub(dir) {
  const stubJs = path.join(dir, 'fake-brulion.mjs');
  const script = `#!/usr/bin/env node
import fs from 'node:fs';
import net from 'node:net';
import path from 'node:path';

const mode = process.env.FAKE_BRULION_MODE ?? 'ok';
const dumpDir = process.env.FAKE_BRULION_DUMP_DIR ?? '';
const failOnRun = Number(process.env.FAKE_BRULION_FAIL_ON ?? '0');
const counterFile = process.env.FAKE_BRULION_COUNTER_FILE ?? '';
const exitCode = Number(process.env.FAKE_BRULION_EXIT_CODE ?? '0');

let runIndex = 1;
if (counterFile) {
  const prev = fs.existsSync(counterFile) ? Number(fs.readFileSync(counterFile, 'utf8').trim()) : 0;
  runIndex = prev + 1;
  fs.writeFileSync(counterFile, String(runIndex));
}

process.stderr.write('[brulion INFO startup] startup: setup: total 42.0 ms\\n');
process.stderr.write('[brulion INFO startup] startup: first app.bootstrap answered 612.5 ms after start (waited for setup 0.0 ms, dispatch 1.9 ms)\\n');

const shouldFail = failOnRun > 0 && runIndex === failOnRun;

if (mode === 'timed-crash' && shouldFail) {
  if (dumpDir) {
    fs.mkdirSync(dumpDir, { recursive: true });
    fs.writeFileSync(path.join(dumpDir, 'brulion.exe.timed.dmp'), 'MDMP-fake');
  }
  setTimeout(() => process.exit(exitCode || 17), 40);
} else if (mode === 'timed-ok') {
  process.on('SIGTERM', () => process.exit(0));
  process.on('SIGINT', () => process.exit(0));
  setInterval(() => {}, 1000);
} else {
  const controlFile = process.env.BRULION_E2E_CONTROL;
  if (!controlFile) {
    process.stderr.write('missing BRULION_E2E_CONTROL\\n');
    process.exit(2);
  }
  const token = 'test-token-zażółć';
  const server = net.createServer((socket) => {
    socket.setEncoding('utf8');
    let buf = '';
    let authed = false;
    socket.on('data', (chunk) => {
      buf += chunk;
      for (;;) {
        const nl = buf.indexOf('\\n');
        if (nl === -1) break;
        const line = buf.slice(0, nl).trim();
        buf = buf.slice(nl + 1);
        if (!line) continue;
        const req = JSON.parse(line);
        if (req.method === 'hello') {
          if (req.params?.token !== token) {
            socket.write(JSON.stringify({ id: req.id, ok: false, error: { code: 'unauthorized', message: 'bad token' } }) + '\\n');
            continue;
          }
          authed = true;
          socket.write(JSON.stringify({ id: req.id, ok: true, result: { protocolVersion: 1 } }) + '\\n');
          continue;
        }
        if (!authed) {
          socket.write(JSON.stringify({ id: req.id, ok: false, error: { code: 'unauthorized', message: 'no hello' } }) + '\\n');
          continue;
        }
        if (req.method === 'state') {
          if (shouldFail && mode === 'crash-after-bootstrap') {
            if (dumpDir) {
              fs.mkdirSync(dumpDir, { recursive: true });
              fs.writeFileSync(path.join(dumpDir, 'brulion.exe.1234.dmp'), 'MDMP-fake-dump');
            }
            socket.destroy();
            server.close();
            process.exit(exitCode || 42);
          }
          socket.write(JSON.stringify({ id: req.id, ok: true, result: { window: { width: 1200, height: 800, visible: true } } }) + '\\n');
          continue;
        }
        if (req.method === 'quit') {
          if (shouldFail && mode === 'dump-on-zero-exit' && dumpDir) {
            fs.mkdirSync(dumpDir, { recursive: true });
            fs.writeFileSync(path.join(dumpDir, 'brulion.exe.9999.dmp'), 'MDMP-silent-dump');
          }
          socket.write(JSON.stringify({ id: req.id, ok: true, result: { ok: true } }) + '\\n');
          setTimeout(() => {
            server.close();
            process.exit(0);
          }, 15);
          continue;
        }
        socket.write(JSON.stringify({ id: req.id, ok: false, error: { code: 'unknown_method', message: req.method } }) + '\\n');
      }
    });
  });
  server.listen(0, '127.0.0.1', () => {
    const addr = server.address();
    fs.mkdirSync(path.dirname(controlFile), { recursive: true });
    fs.writeFileSync(controlFile, JSON.stringify({ port: addr.port, token, pid: process.pid }));
  });
}
`;
  fs.writeFileSync(stubJs, script, { mode: 0o755 });
  return stubJs;
}

test('desktop-e2e.yml configures Windows Error Reporting LocalDumps for brulion.exe and uploads captured dumps', () => {
  const workflow = fs.readFileSync(WORKFLOW_PATH, 'utf8');

  assert.match(
    workflow,
    /HKLM:\\SOFTWARE\\Microsoft\\Windows\\Windows Error Reporting\\LocalDumps\\brulion\.exe/,
    'desktop-e2e.yml must configure WER LocalDumps registry key for brulion.exe',
  );
  assert.match(
    workflow,
    /['"]DumpFolder['"]/,
    'desktop-e2e.yml must set LocalDumps DumpFolder',
  );
  assert.match(
    workflow,
    /['"]DumpType['"][^\n]*-Value\s+[12]\b/,
    'desktop-e2e.yml must set LocalDumps DumpType to 1 (mini) or 2 (full)',
  );
  assert.match(
    workflow,
    /['"]DumpCount['"][^\n]*-Value\s+[1-9][0-9]*\b/,
    'desktop-e2e.yml must set a bounded positive LocalDumps DumpCount',
  );
  assert.match(
    workflow,
    /e2e-artifacts\\crash-dumps/,
    'desktop-e2e.yml must direct LocalDumps into e2e-artifacts\\crash-dumps so failed-run artifact upload includes them',
  );
  assert.match(
    workflow,
    /cdb\.exe/,
    'desktop-e2e.yml must attempt cdb.exe triage on captured .dmp files when available',
  );

  // Ordering invariant: LocalDumps setup must precede running desktop tests,
  // and dump inspection must run after tests and before uploading artifacts.
  const werIdx = workflow.indexOf('LocalDumps\\brulion.exe');
  const runTestsIdx = workflow.search(/run:\s*scripts\/desktop-test\.sh(?:\s+--pool)?\s+--artifacts e2e-artifacts\b/);
  const inspectIdx = workflow.indexOf('cdb.exe');
  const uploadIdx = workflow.indexOf('name: desktop-e2e-${{ matrix.cache }}');
  assert.ok(werIdx > 0 && runTestsIdx > werIdx, 'LocalDumps must be configured before running desktop tests');
  assert.ok(inspectIdx > runTestsIdx, 'crash dump inspection must run after desktop tests');
  assert.ok(uploadIdx > inspectIdx, 'artifact upload must happen after crash dump inspection');

  // Unexpected dumps when tests did not fail must also be uploaded.
  assert.match(
    workflow,
    /desktop-e2e-Windows-crash-dumps/,
    'desktop-e2e.yml must upload unexpected Windows crash dumps even when tests do not fail',
  );
});

test('script-tests.yml triggers on scripts/windows-startup-soak.mjs', () => {
  const workflow = fs.readFileSync(SCRIPT_TESTS_WORKFLOW, 'utf8');
  assert.match(
    workflow,
    /scripts\/windows-startup-soak\.mjs/,
    'script-tests.yml must watch and test scripts/windows-startup-soak.mjs',
  );
});

test('windows-startup-soak.mjs classifies Windows NTSTATUS crash codes and validates CLI args', async () => {
  const mod = await import('../../scripts/windows-startup-soak.mjs');

  assert.deepEqual(mod.classifyExitCode(0, null), {
    crashed: false,
    code: 0,
    hex: '0x00000000',
    name: 'OK',
  });

  // Unsigned and signed 32-bit representations of 0xC0000005 and 0xC0000374.
  for (const raw of [3221225477, -1073741819]) {
    const info = mod.classifyExitCode(raw, null);
    assert.equal(info.crashed, true);
    assert.equal(info.hex, '0xC0000005');
    assert.equal(info.name, 'STATUS_ACCESS_VIOLATION');
  }
  for (const raw of [3221226356, -1073740940]) {
    const info = mod.classifyExitCode(raw, null);
    assert.equal(info.crashed, true);
    assert.equal(info.hex, '0xC0000374');
    assert.equal(info.name, 'STATUS_HEAP_CORRUPTION');
  }
  const sig = mod.classifyExitCode(null, 'SIGSEGV');
  assert.equal(sig.crashed, true);
  assert.equal(sig.name, 'SIGNAL:SIGSEGV');

  // Default run count matches the 2,000-start acceptance bar.
  const defaults = mod.parseArgs([]);
  assert.equal(defaults.runs, 2000);
  assert.equal(defaults.mode, 'control');
  assert.equal(defaults.stopOnFailure, true);

  // Polish paths and custom options parse cleanly.
  const parsed = mod.parseArgs([
    '--app',
    'C:\\Użytkownicy\\Żółw\\brulion.exe',
    '--runs',
    '15',
    '--settle-ms',
    '250',
    '--dumps-dir',
    'C:\\Zrzuty\\gęślą-jaźń',
    '--size',
    '412x915',
    '--no-stop-on-failure',
  ]);
  assert.equal(parsed.app, 'C:\\Użytkownicy\\Żółw\\brulion.exe');
  assert.equal(parsed.runs, 15);
  assert.equal(parsed.settleMs, 250);
  assert.equal(parsed.dumpsDir, 'C:\\Zrzuty\\gęślą-jaźń');
  assert.equal(parsed.size, '412x915');
  assert.equal(parsed.stopOnFailure, false);

  for (const badArgs of [
    ['--runs', '0'],
    ['--runs', '-5'],
    ['--runs', 'abc'],
    ['--mode', 'bogus'],
    ['--size', 'wide'],
    ['--unknown-flag'],
  ]) {
    assert.throws(() => mod.parseArgs(badArgs), `must reject ${JSON.stringify(badArgs)}`);
  }
});

test('windows-startup-soak.mjs passes clean control-mode cycles and records bootstrap lines', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-soak-ok-'));
  try {
    const stub = writeFakeAppStub(tmp);
    const dumpDir = path.join(tmp, 'zrzuty-żółw');
    const reportPath = path.join(tmp, 'raport-ąćęłńóśźż.json');
    fs.mkdirSync(dumpDir, { recursive: true });

    const res = spawnSync(
      process.execPath,
      [
        SOAK_SCRIPT,
        '--app',
        stub,
        '--runs',
        '3',
        '--settle-ms',
        '20',
        '--timeout-ms',
        '10000',
        '--dumps-dir',
        dumpDir,
        '--report',
        reportPath,
      ],
      { encoding: 'utf8', env: { ...process.env, FAKE_BRULION_MODE: 'ok' } },
    );

    assert.equal(res.status, 0, `expected exit 0, got ${res.status}\nstdout:\n${res.stdout}\nstderr:\n${res.stderr}`);
    const report = JSON.parse(fs.readFileSync(reportPath, 'utf8'));
    assert.equal(report.passed, 3);
    assert.equal(report.failed, 0);
    assert.equal(report.failures.length, 0);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test('windows-startup-soak.mjs detects crash right after bootstrap and newly created .dmp files', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-soak-crash-'));
  try {
    const stub = writeFakeAppStub(tmp);
    const dumpDir = path.join(tmp, 'zrzuty-żółw');
    const counterFile = path.join(tmp, 'counter.txt');
    const reportPath = path.join(tmp, 'crash-report.json');
    fs.mkdirSync(dumpDir, { recursive: true });
    // Pre-existing dump must not be attributed to the new crash.
    fs.writeFileSync(path.join(dumpDir, 'old.dmp'), 'old');

    const res = spawnSync(
      process.execPath,
      [
        SOAK_SCRIPT,
        '--app',
        stub,
        '--runs',
        '4',
        '--settle-ms',
        '20',
        '--timeout-ms',
        '10000',
        '--dumps-dir',
        dumpDir,
        '--report',
        reportPath,
      ],
      {
        encoding: 'utf8',
        env: {
          ...process.env,
          FAKE_BRULION_MODE: 'crash-after-bootstrap',
          FAKE_BRULION_FAIL_ON: '2',
          FAKE_BRULION_COUNTER_FILE: counterFile,
          FAKE_BRULION_DUMP_DIR: dumpDir,
          FAKE_BRULION_EXIT_CODE: '42',
        },
      },
    );

    assert.equal(res.status, 1, `expected failure exit 1, got ${res.status}\n${res.stdout}\n${res.stderr}`);
    const report = JSON.parse(fs.readFileSync(reportPath, 'utf8'));
    assert.equal(report.passed, 1, 'run 1 passed before run 2 crashed');
    assert.equal(report.failed, 1, 'stop-on-failure stopped at run 2');
    assert.equal(report.failures[0].run, 2);
    assert.equal(report.failures[0].exit.code, 42);
    assert.ok(
      report.failures[0].newDumps.some((f) => f.endsWith('brulion.exe.1234.dmp')),
      `must report new .dmp file: ${JSON.stringify(report.failures[0].newDumps)}`,
    );
    assert.ok(
      !report.failures[0].newDumps.some((f) => f.endsWith('old.dmp')),
      'must not misattribute pre-existing .dmp files',
    );
    assert.match(report.failures[0].output, /first app\.bootstrap answered/);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test('windows-startup-soak.mjs fails when a new .dmp appears even if the process exited 0', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-soak-dump0-'));
  try {
    const stub = writeFakeAppStub(tmp);
    const dumpDir = path.join(tmp, 'dumps');
    const counterFile = path.join(tmp, 'counter.txt');
    const reportPath = path.join(tmp, 'report.json');
    fs.mkdirSync(dumpDir, { recursive: true });

    const res = spawnSync(
      process.execPath,
      [
        SOAK_SCRIPT,
        '--app',
        stub,
        '--runs',
        '2',
        '--settle-ms',
        '10',
        '--timeout-ms',
        '10000',
        '--dumps-dir',
        dumpDir,
        '--report',
        reportPath,
      ],
      {
        encoding: 'utf8',
        env: {
          ...process.env,
          FAKE_BRULION_MODE: 'dump-on-zero-exit',
          FAKE_BRULION_FAIL_ON: '1',
          FAKE_BRULION_COUNTER_FILE: counterFile,
          FAKE_BRULION_DUMP_DIR: dumpDir,
        },
      },
    );

    assert.equal(res.status, 1, `expected exit 1 on unexpected dump, got ${res.status}`);
    const report = JSON.parse(fs.readFileSync(reportPath, 'utf8'));
    assert.equal(report.failed, 1);
    assert.ok(report.failures[0].newDumps.some((f) => f.endsWith('brulion.exe.9999.dmp')));
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test('windows-startup-soak.mjs supports timed mode for release builds and catches early crashes', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-soak-timed-'));
  try {
    const stub = writeFakeAppStub(tmp);
    const dumpDir = path.join(tmp, 'dumps');
    const counterFile = path.join(tmp, 'counter.txt');
    fs.mkdirSync(dumpDir, { recursive: true });

    const okRun = spawnSync(
      process.execPath,
      [
        SOAK_SCRIPT,
        '--app',
        stub,
        '--mode',
        'timed',
        '--runs',
        '2',
        '--hold-ms',
        '80',
        '--dumps-dir',
        dumpDir,
      ],
      { encoding: 'utf8', env: { ...process.env, FAKE_BRULION_MODE: 'timed-ok' } },
    );
    assert.equal(okRun.status, 0, `timed ok failed: ${okRun.stdout}\n${okRun.stderr}`);

    const crashRun = spawnSync(
      process.execPath,
      [
        SOAK_SCRIPT,
        '--app',
        stub,
        '--mode',
        'timed',
        '--runs',
        '2',
        '--hold-ms',
        '300',
        '--dumps-dir',
        dumpDir,
      ],
      {
        encoding: 'utf8',
        env: {
          ...process.env,
          FAKE_BRULION_MODE: 'timed-crash',
          FAKE_BRULION_FAIL_ON: '1',
          FAKE_BRULION_COUNTER_FILE: counterFile,
          FAKE_BRULION_DUMP_DIR: dumpDir,
          FAKE_BRULION_EXIT_CODE: '17',
        },
      },
    );
    assert.equal(crashRun.status, 1, `timed crash must fail, got ${crashRun.status}`);
    assert.match(crashRun.stderr + crashRun.stdout, /brulion\.exe\.timed\.dmp/);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});
