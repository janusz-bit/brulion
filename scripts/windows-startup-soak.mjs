#!/usr/bin/env node
// SPDX-License-Identifier: MIT
// Manual / CI startup soak harness for catching intermittent early crashes of `brulion.exe`
// on Windows (e.g. 0xC0000005 STATUS_ACCESS_VIOLATION and 0xC0000374 STATUS_HEAP_CORRUPTION
// ~1.0–1.7 s after start, right after `first app.bootstrap answered`).
//
// Usage:
//   node scripts/windows-startup-soak.mjs [options]
//
// Options:
//   --app <path>            Path to brulion.exe (default: src-tauri/target/debug/brulion[.exe])
//   --runs <N>              Number of consecutive start/stop cycles (default: 2000)
//   --mode <control|timed>  control (default, requires e2e build) or timed (release build)
//   --settle-ms <ms>        Post-window-ready soak dwell in control mode (default: 2000)
//   --hold-ms <ms>          Alive window before stopping in timed mode (default: 3000)
//   --timeout-ms <ms>       Per-run startup/quit timeout in control mode (default: 30000)
//   --size <WxH>            Optional --size WxH passed to the app (e.g. 412x915)
//   --dumps-dir <dir>       Directory to monitor for newly created *.dmp files (WER LocalDumps)
//   --report <file>         Write a JSON summary report to this file
//   --no-stop-on-failure    Continue remaining iterations after a failure
//   -h, --help              Show this help text
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { Control } from '../tests/desktop/lib/control.mjs';

const ROOT = path.resolve(fileURLToPath(new URL('.', import.meta.url)), '..');

const KNOWN_NTSTATUS = new Map([
  [0xc0000005, 'STATUS_ACCESS_VIOLATION'],
  [0xc0000374, 'STATUS_HEAP_CORRUPTION'],
  [0xc0000409, 'STATUS_STACK_BUFFER_OVERRUN'],
  [0xc00000fd, 'STATUS_STACK_OVERFLOW'],
  [0xc000001d, 'STATUS_ILLEGAL_INSTRUCTION'],
  [0xc0000094, 'STATUS_INTEGER_DIVIDE_BY_ZERO'],
  [0xc0000135, 'STATUS_DLL_NOT_FOUND'],
  [0xc0000139, 'STATUS_ENTRYPOINT_NOT_FOUND'],
]);

export function defaultAppPath() {
  const name = process.platform === 'win32' ? 'brulion.exe' : 'brulion';
  return process.env.BRULION_APP ?? path.join(ROOT, 'src-tauri', 'target', 'debug', name);
}

/**
 * Classifies a child process exit code or signal, decoding known Windows NTSTATUS crash codes
 * from either unsigned (`3221225477`) or signed 32-bit (`-1073741819`) representations.
 */
export function classifyExitCode(code, signal) {
  if (signal) {
    return {
      crashed: true,
      code: null,
      hex: null,
      name: `SIGNAL:${signal}`,
    };
  }
  if (code === 0) {
    return {
      crashed: false,
      code: 0,
      hex: '0x00000000',
      name: 'OK',
    };
  }
  if (typeof code !== 'number' || !Number.isFinite(code)) {
    return {
      crashed: true,
      code: null,
      hex: null,
      name: 'UNKNOWN_EXIT',
    };
  }
  const u32 = code >>> 0;
  const hex = `0x${u32.toString(16).toUpperCase().padStart(8, '0')}`;
  const name = KNOWN_NTSTATUS.get(u32) ?? `EXIT_${u32}`;
  return {
    crashed: true,
    code,
    hex,
    name,
  };
}

function parsePositiveInt(flag, raw) {
  if (typeof raw !== 'string' || !/^[1-9][0-9]*$/.test(raw)) {
    throw new Error(`${flag} must be a positive integer, got ${JSON.stringify(raw)}`);
  }
  return Number.parseInt(raw, 10);
}

function parseNonNegativeInt(flag, raw) {
  if (typeof raw !== 'string' || !/^[0-9]+$/.test(raw)) {
    throw new Error(`${flag} must be a non-negative integer, got ${JSON.stringify(raw)}`);
  }
  return Number.parseInt(raw, 10);
}

export function parseArgs(argv) {
  const opts = {
    app: defaultAppPath(),
    runs: 2000,
    mode: 'control',
    settleMs: 2000,
    holdMs: 3000,
    timeoutMs: 30_000,
    size: null,
    dumpsDir: null,
    report: null,
    stopOnFailure: true,
    help: false,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    const next = () => {
      if (i + 1 >= argv.length) {
        throw new Error(`${arg} requires a value`);
      }
      i += 1;
      return argv[i];
    };
    switch (arg) {
      case '-h':
      case '--help':
        opts.help = true;
        break;
      case '--app':
        opts.app = next();
        break;
      case '--runs':
        opts.runs = parsePositiveInt('--runs', next());
        break;
      case '--mode': {
        const val = next();
        if (val !== 'control' && val !== 'timed') {
          throw new Error(`--mode must be "control" or "timed", got ${JSON.stringify(val)}`);
        }
        opts.mode = val;
        break;
      }
      case '--settle-ms':
        opts.settleMs = parseNonNegativeInt('--settle-ms', next());
        break;
      case '--hold-ms':
        opts.holdMs = parsePositiveInt('--hold-ms', next());
        break;
      case '--timeout-ms':
        opts.timeoutMs = parsePositiveInt('--timeout-ms', next());
        break;
      case '--size': {
        const val = next();
        if (!/^[1-9][0-9]{2,4}[xX][1-9][0-9]{2,4}$/.test(val)) {
          throw new Error(`--size must be WIDTHxHEIGHT (e.g. 412x915), got ${JSON.stringify(val)}`);
        }
        opts.size = val;
        break;
      }
      case '--dumps-dir':
        opts.dumpsDir = next();
        break;
      case '--report':
        opts.report = next();
        break;
      case '--stop-on-failure':
        opts.stopOnFailure = true;
        break;
      case '--no-stop-on-failure':
        opts.stopOnFailure = false;
        break;
      default:
        throw new Error(`Unknown option: ${arg}`);
    }
  }
  return opts;
}

export function listDumps(dumpsDir) {
  if (!dumpsDir || !fs.existsSync(dumpsDir)) {
    return new Set();
  }
  const found = new Set();
  for (const entry of fs.readdirSync(dumpsDir, { withFileTypes: true })) {
    if (entry.isFile() && entry.name.toLowerCase().endsWith('.dmp')) {
      found.add(path.join(dumpsDir, entry.name));
    }
  }
  return found;
}

export function detectNewDumps(dumpsDir, beforeSet) {
  const after = listDumps(dumpsDir);
  const added = [];
  for (const file of after) {
    if (!beforeSet.has(file)) {
      added.push(file);
    }
  }
  return added.sort();
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function deadline(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms).unref());
}

/** Races `promise` against a timer of `ms`, always clearing the timer when settled. */
async function raceTimeout(promise, ms) {
  let timer;
  try {
    return await Promise.race([
      promise,
      new Promise((resolve) => {
        timer = setTimeout(() => resolve(null), ms);
      }),
    ]);
  } finally {
    clearTimeout(timer);
  }
}

async function terminateChild(child) {
  if (child.exitCode === null && child.signalCode === null) {
    const gone = new Promise((resolve) => child.once('exit', (code, signal) => resolve({ code, signal })));
    try {
      child.kill();
    } catch {
      // Already exited.
    }
    const done = await Promise.race([gone, deadline(5000).then(() => null)]);
    if (!done) {
      try {
        child.kill('SIGKILL');
      } catch {
        // Already exited.
      }
      await Promise.race([gone, deadline(5000)]);
    }
  }
  child.stdout?.destroy();
  child.stderr?.destroy();
}

async function runControlIteration(opts, runIndex) {
  const workDir = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-soak-run-'));
  const controlFile = path.join(workDir, 'control.json');
  const dumpsBefore = listDumps(opts.dumpsDir);
  const output = [];
  const startedAt = Date.now();
  const args = ['--remote-control', ...(opts.size ? ['--size', opts.size] : [])];
  const child = spawn(opts.app, args, {
    env: {
      ...process.env,
      BRULION_E2E_CONTROL: controlFile,
    },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  child.stdout.on('data', (chunk) => output.push(chunk.toString()));
  child.stderr.on('data', (chunk) => output.push(chunk.toString()));

  let exited = null;
  const exitPromise = new Promise((resolve) => {
    child.once('exit', (code, signal) => {
      exited = { code, signal };
      resolve(exited);
    });
  });

  let control = null;
  let failureReason = null;
  try {
    const connectDeadline = Date.now() + opts.timeoutMs;
    while (!control) {
      if (exited) {
        throw new Error(`app exited before control port became ready`);
      }
      if (fs.existsSync(controlFile)) {
        try {
          const parsed = JSON.parse(fs.readFileSync(controlFile, 'utf8'));
          control = await Control.connect({ port: parsed.port, token: parsed.token }, 'windows-startup-soak');
          break;
        } catch {
          // Control file may still be flushing or listening socket still binding.
        }
      }
      if (Date.now() >= connectDeadline) {
        throw new Error(`timed out waiting for control port after ${opts.timeoutMs} ms`);
      }
      await sleep(50);
    }

    const readyDeadline = Date.now() + opts.timeoutMs;
    for (;;) {
      if (exited) {
        throw new Error(`app exited while waiting for window to answer`);
      }
      if (control.closed) {
        await Promise.race([exitPromise, deadline(2000)]);
        throw new Error(`app closed control connection while waiting for window`);
      }
      try {
        const st = await control.call('state', {}, Math.min(5000, opts.timeoutMs));
        if (st?.window) {
          break;
        }
      } catch (err) {
        if (exited || control.closed) {
          await Promise.race([exitPromise, deadline(2000)]);
          throw new Error(`app lost connection during state poll (${err.message})`);
        }
      }
      if (Date.now() >= readyDeadline) {
        throw new Error(`window did not answer within ${opts.timeoutMs} ms`);
      }
      await sleep(50);
    }

    if (opts.settleMs > 0) {
      await raceTimeout(exitPromise, opts.settleMs);
      if (exited) {
        throw new Error(`app exited spontaneously during ${opts.settleMs} ms post-bootstrap settle window`);
      }
    }

    try {
      await control.call('quit', {}, Math.min(10_000, opts.timeoutMs));
    } catch {
      // Expected if quit closes the connection before returning.
    }
    const quitResult = await Promise.race([exitPromise, deadline(opts.timeoutMs).then(() => null)]);
    if (!quitResult) {
      throw new Error(`app did not exit within ${opts.timeoutMs} ms after quit`);
    }
  } catch (err) {
    failureReason = err instanceof Error ? err.message : String(err);
  } finally {
    control?.close();
    await terminateChild(child);
    // Give WER a brief moment to flush any in-flight crash dump before scanning.
    if (failureReason || (exited && exited.code !== 0)) {
      await sleep(100);
    }
    fs.rmSync(workDir, { recursive: true, force: true });
  }

  const exit = exited
    ? classifyExitCode(exited.code, exited.signal)
    : classifyExitCode(child.exitCode, child.signalCode);
  const newDumps = detectNewDumps(opts.dumpsDir, dumpsBefore);
  const elapsedMs = Date.now() - startedAt;

  if (!failureReason && exit.crashed) {
    failureReason = `non-zero exit ${exit.name}${exit.hex ? ` (${exit.hex})` : ''}`;
  }
  if (!failureReason && newDumps.length > 0) {
    failureReason = `unexpected crash dump(s) written: ${newDumps.join(', ')}`;
  }

  return {
    run: runIndex,
    ok: failureReason === null,
    reason: failureReason,
    elapsedMs,
    exit,
    newDumps,
    output: output.join(''),
  };
}

async function runTimedIteration(opts, runIndex) {
  const dumpsBefore = listDumps(opts.dumpsDir);
  const output = [];
  const startedAt = Date.now();
  const args = opts.size ? ['--size', opts.size] : [];
  const child = spawn(opts.app, args, {
    env: { ...process.env },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  child.stdout.on('data', (chunk) => output.push(chunk.toString()));
  child.stderr.on('data', (chunk) => output.push(chunk.toString()));

  let exited = null;
  const exitPromise = new Promise((resolve) => {
    child.once('exit', (code, signal) => {
      exited = { code, signal };
      resolve(exited);
    });
  });

  await raceTimeout(exitPromise, opts.holdMs);

  let failureReason = null;
  let exit = { crashed: false, code: 0, hex: '0x00000000', name: 'OK' };
  if (exited) {
    exit = classifyExitCode(exited.code, exited.signal);
    failureReason = `app exited prematurely before ${opts.holdMs} ms hold elapsed (${exit.name}${exit.hex ? ` / ${exit.hex}` : ''})`;
  } else {
    await terminateChild(child);
  }

  if (failureReason) {
    await sleep(100);
  }
  const newDumps = detectNewDumps(opts.dumpsDir, dumpsBefore);
  if (!failureReason && newDumps.length > 0) {
    failureReason = `unexpected crash dump(s) written: ${newDumps.join(', ')}`;
  }

  return {
    run: runIndex,
    ok: failureReason === null,
    reason: failureReason,
    elapsedMs: Date.now() - startedAt,
    exit,
    newDumps,
    output: output.join(''),
  };
}

export async function runSoak(opts) {
  if (!fs.existsSync(opts.app)) {
    throw new Error(`App binary not found at ${opts.app} (pass --app <path> or set BRULION_APP)`);
  }

  const startedAt = new Date().toISOString();
  const failures = [];
  let passed = 0;

  for (let run = 1; run <= opts.runs; run += 1) {
    const result =
      opts.mode === 'control'
        ? await runControlIteration(opts, run)
        : await runTimedIteration(opts, run);

    if (result.ok) {
      passed += 1;
      if (run === 1 || run % 50 === 0 || run === opts.runs) {
        process.stdout.write(`[soak] ${run}/${opts.runs} passed (${result.elapsedMs} ms)\n`);
      }
    } else {
      failures.push(result);
      const exitDetail = result.exit?.crashed
        ? ` | exit=${result.exit.name}${result.exit.hex ? ` (${result.exit.hex})` : ''}`
        : '';
      process.stderr.write(
        `[soak] FAIL run ${run}/${opts.runs}: ${result.reason}${exitDetail}` +
          (result.newDumps.length > 0 ? ` | dumps: ${result.newDumps.join(', ')}` : '') +
          '\n',
      );
      if (result.output.trim()) {
        process.stderr.write(`--- app output (run ${run}) ---\n${result.output.trimEnd()}\n---\n`);
      }
      if (opts.stopOnFailure) {
        break;
      }
    }
  }

  const summary = {
    startedAt,
    finishedAt: new Date().toISOString(),
    app: opts.app,
    mode: opts.mode,
    requestedRuns: opts.runs,
    passed,
    failed: failures.length,
    failures,
  };

  if (opts.report) {
    fs.mkdirSync(path.dirname(path.resolve(opts.report)), { recursive: true });
    fs.writeFileSync(opts.report, `${JSON.stringify(summary, null, 2)}\n`, 'utf8');
  }

  return summary;
}

function usageText() {
  return [
    'Usage: node scripts/windows-startup-soak.mjs [options]',
    '',
    'Starts and cleanly stops Brulion N times (default: 2000), detecting any early crash',
    '(0xC0000005, 0xC0000374, non-zero exit, signal) or newly created WER *.dmp file.',
    '',
    'Options:',
    '  --app <path>            Path to brulion.exe (default: src-tauri/target/debug/brulion[.exe])',
    '  --runs <N>              Number of start/stop cycles (default: 2000)',
    '  --mode <control|timed>  control (default, e2e build) or timed (release build)',
    '  --settle-ms <ms>        Post-bootstrap dwell before quit in control mode (default: 2000)',
    '  --hold-ms <ms>          Alive window before stop in timed mode (default: 3000)',
    '  --timeout-ms <ms>       Per-run startup/quit timeout in control mode (default: 30000)',
    '  --size <WxH>            Optional --size WxH passed to the app (e.g. 412x915)',
    '  --dumps-dir <dir>       WER LocalDumps directory to watch for new *.dmp files',
    '  --report <file>         Write JSON report to this path',
    '  --no-stop-on-failure    Continue all iterations even after a failure',
    '  -h, --help              Show this help text',
  ].join('\n');
}

async function main() {
  let opts;
  try {
    opts = parseArgs(process.argv.slice(2));
  } catch (err) {
    process.stderr.write(`windows-startup-soak: ${err.message}\n`);
    process.exit(2);
  }
  if (opts.help) {
    process.stdout.write(`${usageText()}\n`);
    process.exit(0);
  }
  const summary = await runSoak(opts);
  process.stdout.write(
    `[soak] finished: ${summary.passed} passed, ${summary.failed} failed (requested ${summary.requestedRuns})\n`,
  );
  process.exit(summary.failed === 0 ? 0 : 1);
}

const isMain =
  process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  main().catch((err) => {
    process.stderr.write(`windows-startup-soak: ${err.stack ?? err.message}\n`);
    process.exit(1);
  });
}
