// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Helpers for the Android E2E index-cache test and job summary (docs/TAURI.md "The index cache",
// "Android end-to-end tests"): parsing `startup: index:` lines from logcat or `diag_get_logs`,
// formatting and parsing cold-start diagnostics, and inspecting the app's private device-state
// folder (`<app data>/vaults/<id>`).

import { PACKAGE } from './adb.mjs';
import { waitUntil } from './app.mjs';

/** Matches `src-tauri/src/backend.rs` (`index_load_summary`) emitted by `src-tauri/src/lib.rs`. */
export const STARTUP_INDEX_RE =
  /startup: index: (\d+) notes, (\d+) from the index cache, (\d+) parsed \(cache ([^;]+); full-text index ([^)]+)\) in (\d+) ms/;

const LOGCAT_THREADTIME_RE =
  /^\d{2}-\d{2}\s+\d{2}:\d{2}:\d{2}\.\d+\s+(\d+)\s+\d+\s+[VDIWEFA]\s+[^:]+:\s*(.*)$/;

const COLD_START_DIAG_RE =
  /^cold start(?:\s*\(([^)]+)\))?:\s*journal on screen\s+(\d+)\s*ms\s+after am start(?:;\s*index:\s*(.+?))?;\s*WebView marks\s*\([^)]*\):\s*script\s+(-?\d+),\s*runtime\s+(-?\d+),\s*interactive\s+(-?\d+)\s*$/;

export function shellQuote(s) {
  return `'${String(s).replaceAll("'", `'\\''`)}'`;
}

/**
 * Parses one `startup: index: …` log line, returning its counts, cache status, full-text status
 * and elapsed milliseconds, or `null` if the line does not match.
 */
export function parseStartupIndexLine(text) {
  const m = STARTUP_INDEX_RE.exec(String(text ?? ''));
  if (!m) return null;
  return {
    raw: m[0],
    summary: m[0].slice('startup: index: '.length),
    notes: Number(m[1]),
    fromCache: Number(m[2]),
    parsed: Number(m[3]),
    cache: m[4],
    fullText: m[5],
    elapsedMs: Number(m[6]),
  };
}

/**
 * Finds the latest `startup: index: …` entry in `adb logcat -d -v threadtime` output.
 * When `pid` is given, only lines emitted by that process ID are considered.
 */
export function findStartupIndexInLogcat(logcatText, pid = null) {
  let found = null;
  for (const line of String(logcatText ?? '').split(/\r?\n/)) {
    const row = LOGCAT_THREADTIME_RE.exec(line);
    if (!row) continue;
    if (pid !== null && Number(row[1]) !== pid) continue;
    const parsed = parseStartupIndexLine(row[2]);
    if (parsed) found = parsed;
  }
  return found;
}

/**
 * Finds the latest current-process `startup: index: …` entry returned by `diag_get_logs`.
 * Entries flagged `earlier: true` (from previous runs) are ignored.
 */
export function findStartupIndexInDiagLogs(logs) {
  const entries = Array.isArray(logs?.entries) ? logs.entries : [];
  let found = null;
  for (const entry of entries) {
    if (entry?.earlier) continue;
    const parsed = parseStartupIndexLine(entry?.message);
    if (parsed) found = parsed;
  }
  return found;
}

/** Formats a cold-start diagnostic line consumed by `tests/android/summary.mjs`. */
export function formatColdStartDiagnostic({ label = '', journalMs, marks, index = null }) {
  const prefix = label ? `cold start (${label})` : 'cold start';
  const indexPart = index ? `; index: ${typeof index === 'string' ? index : index.summary}` : '';
  return (
    `${prefix}: journal on screen ${Math.round(journalMs)} ms after am start` +
    `${indexPart}; WebView marks (ms after navigation start): ` +
    `script ${marks.boot}, runtime ${marks.runtime}, interactive ${marks.interactive}`
  );
}

/** Parses a cold-start diagnostic line back into structured metrics for `tests/android/summary.mjs`. */
export function parseColdStartDiagnostic(text, fallbackLabel = 'cold start') {
  const m = COLD_START_DIAG_RE.exec(String(text ?? '').trim());
  if (!m) return null;
  return {
    label: (m[1] ?? '').trim() || fallbackLabel,
    journalMs: Number(m[2]),
    index: (m[3] ?? '').trim(),
    marks: {
      boot: Number(m[4]),
      runtime: Number(m[5]),
      interactive: Number(m[6]),
    },
  };
}

/**
 * Builds a POSIX shell snippet that reports either `ABSENT` or two lines (`<inode> <bytes>` and
 * `<checksum> …`) for a file in the app's private storage.
 */
export function buildPrivateFileProbe(filePath) {
  const q = shellQuote(filePath);
  return (
    `if [ -f ${q} ]; then ` +
    `(stat -c '%i %s' ${q} 2>/dev/null || printf '0 %s\\n' "$(wc -c < ${q})"); ` +
    `(sha256sum ${q} 2>/dev/null || cksum ${q}); ` +
    `else echo ABSENT; fi`
  );
}

/** Parses the stdout of {@link buildPrivateFileProbe}: `null` when absent, else `{ inode, size, digest }`. */
export function parsePrivateFileProbe(output) {
  const lines = String(output ?? '')
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
  if (lines.length === 0) {
    throw new Error('empty response while inspecting private app file');
  }
  if (lines[0] === 'ABSENT') {
    return null;
  }
  const statMatch = /^(\d+)\s+(\d+)$/.exec(lines[0]);
  if (!statMatch) {
    throw new Error(`unexpected private file stat output: ${JSON.stringify(output)}`);
  }
  const digest = lines[1]?.split(/\s+/)[0] ?? '';
  if (!digest) {
    throw new Error(`missing private file checksum in output: ${JSON.stringify(output)}`);
  }
  return {
    inode: statMatch[1],
    size: Number(statMatch[2]),
    digest,
  };
}

/**
 * Resolves a command runner able to inspect the app's private data directory (`<app data>`):
 * 1. direct `adb shell` (when `adbd` already runs as root),
 * 2. `run-as <package>` (debuggable APKs, including non-rooted devices),
 * 3. `su 0` / `su root` (userdebug emulators shipping `su`, without restarting `adbd`),
 * 4. `adb root` (AOSP userdebug emulators such as CI's `android-34;default;x86_64` with the
 *    release-signed E2E APK; call while no CDP port forward is active, and call `cleanup()` after).
 */
export async function resolvePrivateShell(
  adb,
  appDataDir,
  { pkg = PACKAGE, waitTimeoutMs = 15_000, waitIntervalMs = 250 } = {},
) {
  const probe = `test -d ${shellQuote(appDataDir)} && echo OK`;
  const noop = async () => {};

  if ((await adb.shell(probe).catch(() => '')).trim() === 'OK') {
    return { method: 'direct', run: (cmd) => adb.shell(cmd), cleanup: noop };
  }

  const runAsCmd = (cmd) => `run-as ${pkg} sh -c ${shellQuote(cmd)}`;
  if ((await adb.shell(runAsCmd(probe)).catch(() => '')).trim() === 'OK') {
    return { method: 'run-as', run: (cmd) => adb.shell(runAsCmd(cmd)), cleanup: noop };
  }

  for (const user of ['0', 'root']) {
    const suCmd = (cmd) => `su ${user} sh -c ${shellQuote(cmd)}`;
    if ((await adb.shell(suCmd(probe)).catch(() => '')).trim() === 'OK') {
      return { method: `su-${user}`, run: (cmd) => adb.shell(suCmd(cmd)), cleanup: noop };
    }
  }

  const rootOut = await adb.run(['root'], { timeoutMs: 30_000 }).catch((err) => err.message);
  if (!/cannot run as root/i.test(String(rootOut ?? ''))) {
    await adb.run(['wait-for-device'], { timeoutMs: 30_000 }).catch(() => {});
    const ok = await waitUntil(
      async () => ((await adb.shell(probe).catch(() => '')).trim() === 'OK' ? true : null),
      { timeoutMs: waitTimeoutMs, intervalMs: waitIntervalMs, message: `adbd as root to access ${appDataDir}` },
    ).catch(() => false);
    if (ok) {
      return {
        method: 'adb-root',
        run: (cmd) => adb.shell(cmd),
        cleanup: async () => {
          await adb.run(['unroot'], { timeoutMs: 30_000 }).catch(() => {});
          await adb.run(['wait-for-device'], { timeoutMs: 30_000 }).catch(() => {});
          await waitUntil(
            async () => ((await adb.shell('echo OK').catch(() => '')).trim() === 'OK' ? true : null),
            { timeoutMs: waitTimeoutMs, intervalMs: waitIntervalMs, message: 'adbd to reconnect after unroot' },
          ).catch(() => {});
        },
      };
    }
  }

  throw new Error(
    `cannot inspect private app storage ${appDataDir}: direct shell, run-as ${pkg}, su, and adb root (${String(rootOut ?? '').trim()}) all failed`,
  );
}
