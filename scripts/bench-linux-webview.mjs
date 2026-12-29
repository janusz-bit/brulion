#!/usr/bin/env node
// SPDX-License-Identifier: MIT
//
// Reproducible Linux WebView & native rendering engine benchmark harness for Brulion.
//
// Measures cold-start latency, 500-block and 1,500-block Polish wikilink note open latency,
// multi-step scroll & frame-commit latency, process-tree VmRSS (including WebKitWebProcess /
// renderer breakdown), and Nix store closure size across:
//   1. `tauri`       — real Brulion Tauri v2 desktop binary driven via `--remote-control` IPC
//   2. `dom-engine`  — standalone WebView/browser engine (`webkitgtk_4_1` MiniBrowser,
//                      `webkitgtk_6_0` GTK4 MiniBrowser, `ungoogled-chromium` / CEF Blink proxy)
//                      running an identical 500- & 1,500-block Nocny 2 outliner DOM/CSS workload
//   3. `gtk4-native` — native Linux GTK4 + Libadwaita + Blood (`brulion-gtk4`) binary against the
//                      identical seeded vault (`BRULION_VAULT_PATH`)
//
// Zero external npm dependencies (Node.js 22+ built-in modules only).

import { spawn, spawnSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { fileURLToPath } from 'node:url';

const SCRIPT_FILE = fileURLToPath(import.meta.url);
const REPO_ROOT = path.resolve(path.dirname(SCRIPT_FILE), '..');

const VALID_DISPLAY_BACKENDS = new Set(['auto', 'wayland', 'xvfb', 'inherit']);
const VALID_TARGET_KINDS = new Set(['tauri', 'dom-engine', 'gtk4-native']);

const POLISH_LINK_TARGETS = Array.from({ length: 15 }, (_, i) =>
  i === 0 ? 'Żółw i gęś' : `Łąka projektu ${String(i).padStart(2, '0')}`,
);

const POLISH_WORDS = [
  'zażółć',
  'gęślą',
  'jaźń',
  'kaczeńce',
  'źdźbło',
  'łąka',
  'ścieżka',
  'wędrówka',
  'księżyc',
  'żółw',
  'chrząszcz',
  'świerszcz',
  'pszczoła',
  'miód',
  'jabłko',
  'gruszka',
  'śliwka',
  'rozdział',
  'odnośnik',
  'poprawka',
];

const POLISH_TAGS = ['projekt', 'pilne', 'dom', 'praca', 'pomysł', 'zdrowie', 'książki', 'podróże'];

function round2(value) {
  return Math.round(value * 100) / 100;
}

function kibToMiB(kib) {
  if (kib === null || kib === undefined) {
    return null;
  }
  return round2(kib / 1024);
}

function bytesToMiB(bytes) {
  if (bytes === null || bytes === undefined) {
    return null;
  }
  return round2(bytes / (1024 * 1024));
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/**
 * Deterministically generates a Brulion outliner Markdown note with `blockCount` list blocks,
 * Polish diacritics (`ąćęłńóśźż`), two `[[wikilinks]]` per block, `#tags`, `TODO`/`DONE` tasks,
 * and nested indentation.
 */
export function buildBenchmarkNote(blockCount) {
  if (!Number.isInteger(blockCount) || blockCount < 1) {
    throw new Error(`blockCount must be a positive integer, got ${blockCount}`);
  }
  const lines = [
    '- Pierwszy akapit o żółwiu i gęsi (ąćęłńóśźż) z linkiem [[Żółw i gęś]] oraz [[Łąka projektu 01]] #projekt',
  ];
  for (let i = 1; i < blockCount; i += 1) {
    const seed = i * 31 + 7;
    const phrase = Array.from(
      { length: 8 },
      (_, k) => POLISH_WORDS[(seed + k * 11) % POLISH_WORDS.length],
    ).join(' ');
    const targetA = POLISH_LINK_TARGETS[i % POLISH_LINK_TARGETS.length];
    const targetB = POLISH_LINK_TARGETS[(i + 5) % POLISH_LINK_TARGETS.length];
    const tag = i % 3 === 0 ? ` #${POLISH_TAGS[seed % POLISH_TAGS.length]}` : '';
    const prefix = i % 7 === 2 ? 'TODO ' : i % 7 === 5 ? 'DONE ' : '';
    const indent = i % 4 === 3 ? '  ' : '';
    lines.push(`${indent}- ${prefix}Wiersz ${i}: ${phrase} [[${targetA}]] oraz [[${targetB}]]${tag}`);
  }
  return `${lines.join('\n')}\n`;
}

/**
 * Deterministically generates the synthetic benchmark vault files (`Note500Links.md`,
 * `Note1500Links.md`, all 15 Polish wikilink target notes, optional extra notes, and a journal).
 */
export function buildSyntheticVaultNotes({ extraNotes = 0 } = {}) {
  if (!Number.isInteger(extraNotes) || extraNotes < 0) {
    throw new Error(`extraNotes must be a non-negative integer, got ${extraNotes}`);
  }
  /** @type {Record<string, string>} */
  const files = {};
  for (const title of POLISH_LINK_TARGETS) {
    files[`${title}.md`] =
      `# ${title}\n\n- Cel odnośnika z polskimi znakami ąćęłńóśźż — Zażółć gęślą jaźń.\n`;
  }
  files['Note500Links.md'] = buildBenchmarkNote(500);
  files['Note1500Links.md'] = buildBenchmarkNote(1500);
  for (let i = 0; i < extraNotes; i += 1) {
    const name = `Syntetyczna notatka ${String(i + 1).padStart(4, '0')}`;
    files[`${name}.md`] = `# ${name}\n\n${buildBenchmarkNote(20)}`;
  }
  const today = new Date().toISOString().slice(0, 10);
  files[`journals/${today}.md`] =
    '- Dziennik startowy z polskimi znakami ąćęłńóśźż [[Żółw i gęś]]\n';
  return files;
}

/**
 * Computes `{ count, min, p50, p95, mean, max }` over a non-empty array of non-negative numbers.
 */
export function computeSummaryStats(samples) {
  if (!Array.isArray(samples) || samples.length === 0) {
    throw new Error('samples must be a non-empty array of finite non-negative numbers');
  }
  for (const v of samples) {
    if (typeof v !== 'number' || !Number.isFinite(v) || v < 0) {
      throw new Error(`sample must be a finite non-negative number, got ${v}`);
    }
  }
  const sorted = [...samples].sort((a, b) => a - b);
  const n = sorted.length;
  const mid = Math.floor(n / 2);
  const p50 = n % 2 === 1 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;

  const p95Pos = 0.95 * (n - 1);
  const lo = Math.floor(p95Pos);
  const hi = Math.ceil(p95Pos);
  const frac = p95Pos - lo;
  const p95 = sorted[lo] + (sorted[hi] - sorted[lo]) * frac;

  const sum = sorted.reduce((acc, x) => acc + x, 0);
  return {
    count: n,
    min: round2(sorted[0]),
    p50: round2(p50),
    p95: round2(p95),
    mean: round2(sum / n),
    max: round2(sorted[n - 1]),
  };
}

/**
 * Extracts `VmRSS` and `VmHWM` (in KiB) from `/proc/<pid>/status` content.
 */
export function parseProcStatusVmRssKiB(statusText) {
  if (typeof statusText !== 'string') {
    return { rssKiB: 0, hwmKiB: 0 };
  }
  const rssMatch = statusText.match(/^VmRSS:\s*(\d+)\s*kB/m);
  const hwmMatch = statusText.match(/^VmHWM:\s*(\d+)\s*kB/m);
  const rssKiB = rssMatch ? Number.parseInt(rssMatch[1], 10) : 0;
  const hwmKiB = hwmMatch ? Number.parseInt(hwmMatch[1], 10) : rssKiB;
  return { rssKiB, hwmKiB };
}

function parseProcStatEntry(statText) {
  // Format: "<pid> (<comm with arbitrary spaces/parens/UTF-8>) <state> <ppid> ..."
  const openParen = statText.indexOf('(');
  const closeParen = statText.lastIndexOf(')');
  if (openParen === -1 || closeParen === -1 || closeParen <= openParen) {
    return null;
  }
  const pid = Number.parseInt(statText.slice(0, openParen).trim(), 10);
  const name = statText.slice(openParen + 1, closeParen);
  const rest = statText.slice(closeParen + 1).trim().split(/\s+/);
  const ppid = Number.parseInt(rest[1] ?? '', 10);
  if (!Number.isInteger(pid) || !Number.isInteger(ppid)) {
    return null;
  }
  return { pid, ppid, name };
}

function classifyProcessRole(pid, rootPid, name) {
  if (pid === rootPid) {
    return 'mainKiB';
  }
  const lower = name.toLowerCase();
  if (lower.includes('webkitweb') || lower.includes('renderer') || lower.includes('type=renderer')) {
    return 'webProcessKiB';
  }
  if (lower.includes('webkitgpu') || lower.includes('gpu')) {
    return 'gpuProcessKiB';
  }
  if (lower.includes('webkitnetwork') || lower.includes('network')) {
    return 'networkProcessKiB';
  }
  return 'otherKiB';
}

/**
 * Walks `procRoot` (default `/proc`) to sum `VmRSS` and `VmHWM` across `rootPid` and all its
 * descendant processes (e.g. `WebKitWebProcess`, `WebKitGPUProcess`, `WebKitNetworkProcess`, or
 * Chromium zygote/renderer/GPU subprocesses).
 */
export function sampleProcessTreeRss(rootPid, procRoot = '/proc') {
  const empty = {
    totalRssKiB: 0,
    totalHwmKiB: 0,
    processCount: 0,
    byRole: {
      mainKiB: 0,
      webProcessKiB: 0,
      gpuProcessKiB: 0,
      networkProcessKiB: 0,
      otherKiB: 0,
    },
    processes: [],
  };
  if (!Number.isInteger(rootPid) || rootPid <= 0 || !fs.existsSync(procRoot)) {
    return empty;
  }

  let entries;
  try {
    entries = fs.readdirSync(procRoot);
  } catch {
    return empty;
  }

  /** @type {Map<number, { pid: number, ppid: number, name: string }>} */
  const procMap = new Map();
  /** @type {Map<number, number[]>} */
  const childrenByPid = new Map();

  for (const entry of entries) {
    if (!/^\d+$/.test(entry)) {
      continue;
    }
    try {
      const statRaw = fs.readFileSync(path.join(procRoot, entry, 'stat'), 'utf8');
      const parsed = parseProcStatEntry(statRaw);
      if (!parsed) {
        continue;
      }
      procMap.set(parsed.pid, parsed);
      const siblings = childrenByPid.get(parsed.ppid) ?? [];
      siblings.push(parsed.pid);
      childrenByPid.set(parsed.ppid, siblings);
    } catch {
      // Process exited during scan; ignore cleanly.
    }
  }

  if (!procMap.has(rootPid)) {
    return empty;
  }

  const visited = new Set();
  const queue = [rootPid];
  const byRole = { ...empty.byRole };
  const processes = [];
  let totalRssKiB = 0;
  let totalHwmKiB = 0;

  while (queue.length > 0) {
    const pid = queue.shift();
    if (pid === undefined || visited.has(pid)) {
      continue;
    }
    visited.add(pid);
    const meta = procMap.get(pid);
    if (!meta) {
      continue;
    }
    for (const childPid of childrenByPid.get(pid) ?? []) {
      if (!visited.has(childPid)) {
        queue.push(childPid);
      }
    }

    let rssKiB = 0;
    let hwmKiB = 0;
    try {
      const statusRaw = fs.readFileSync(path.join(procRoot, String(pid), 'status'), 'utf8');
      ({ rssKiB, hwmKiB } = parseProcStatusVmRssKiB(statusRaw));
    } catch {
      continue;
    }

    totalRssKiB += rssKiB;
    totalHwmKiB += hwmKiB;
    const role = classifyProcessRole(pid, rootPid, meta.name);
    byRole[role] += rssKiB;
    processes.push({ pid, name: meta.name, rssKiB, hwmKiB });
  }

  return {
    totalRssKiB,
    totalHwmKiB,
    processCount: processes.length,
    byRole,
    processes,
  };
}

function optionalStats(values) {
  const valid = values.filter((v) => typeof v === 'number' && Number.isFinite(v) && v >= 0);
  return valid.length > 0 ? computeSummaryStats(valid) : null;
}

/**
 * Aggregates raw trial runs of a benchmark target into summary statistics (`ms` and `MiB`).
 */
export function aggregateTargetRuns(targetMeta, runs) {
  if (!targetMeta || typeof targetMeta.label !== 'string' || !targetMeta.label.trim()) {
    throw new Error('targetMeta.label must be a non-empty string');
  }
  if (!Array.isArray(runs) || runs.length === 0) {
    throw new Error(`runs for ${targetMeta.label} must be a non-empty array`);
  }

  const coldStartMs = optionalStats(runs.map((r) => r.coldStartMs));
  const open500Ms = optionalStats(runs.map((r) => r.open500Ms));
  const scroll500StepMs = optionalStats(
    runs.flatMap((r) => (Array.isArray(r.scroll500StepsMs) ? r.scroll500StepsMs : [])),
  );
  const scroll500FrameMs = optionalStats(
    runs.flatMap((r) => (Array.isArray(r.scroll500FramesMs) ? r.scroll500FramesMs : [])),
  );
  const open1500Ms = optionalStats(runs.map((r) => r.open1500Ms));
  const scroll1500StepMs = optionalStats(
    runs.flatMap((r) => (Array.isArray(r.scroll1500StepsMs) ? r.scroll1500StepsMs : [])),
  );
  const scroll1500FrameMs = optionalStats(
    runs.flatMap((r) => (Array.isArray(r.scroll1500FramesMs) ? r.scroll1500FramesMs : [])),
  );

  const rssIdleMiB = optionalStats(runs.map((r) => kibToMiB(r.rssIdleKiB)));
  const rssAfter500MiB = optionalStats(runs.map((r) => kibToMiB(r.rssAfter500KiB)));
  const rssAfter1500MiB = optionalStats(runs.map((r) => kibToMiB(r.rssAfter1500KiB)));
  const webProcessRssMiB = optionalStats(runs.map((r) => kibToMiB(r.webProcessRssKiB)));
  const closureMiB =
    typeof targetMeta.closureBytes === 'number' && targetMeta.closureBytes > 0
      ? bytesToMiB(targetMeta.closureBytes)
      : null;

  return {
    label: targetMeta.label,
    kind: targetMeta.kind ?? 'unknown',
    engine: targetMeta.engine ?? targetMeta.label,
    binary: targetMeta.binary ?? null,
    notes: targetMeta.notes ?? null,
    runCount: runs.length,
    closureBytes: targetMeta.closureBytes ?? null,
    closureMiB,
    metrics: {
      coldStartMs,
      open500Ms,
      scroll500StepMs,
      scroll500FrameMs,
      open1500Ms,
      scroll1500StepMs,
      scroll1500FrameMs,
      rssIdleMiB,
      rssAfter500MiB,
      rssAfter1500MiB,
      webProcessRssMiB,
    },
  };
}

function metricDelta(baseVal, candVal) {
  if (
    typeof baseVal !== 'number' ||
    typeof candVal !== 'number' ||
    !Number.isFinite(baseVal) ||
    !Number.isFinite(candVal) ||
    baseVal <= 0
  ) {
    return null;
  }
  const diff = round2(candVal - baseVal);
  const pctChange = round2(((candVal - baseVal) / baseVal) * 100);
  const ratio = round2(candVal / baseVal);
  const speedup = candVal > 0 ? round2(baseVal / candVal) : null;
  return { diff, pctChange, ratio, speedup };
}

/**
 * Computes relative deltas and speedup factors between `baselineTarget` and `candidateTarget`.
 * Any unmeasured (`null`) dimension produces `null` — never fabricated zeros.
 */
export function computeComparisonDeltas(baselineTarget, candidateTarget) {
  const bm = baselineTarget.metrics;
  const cm = candidateTarget.metrics;
  return {
    coldStartP50: metricDelta(bm.coldStartMs?.p50, cm.coldStartMs?.p50),
    open500P50: metricDelta(bm.open500Ms?.p50, cm.open500Ms?.p50),
    scroll500P50: metricDelta(bm.scroll500StepMs?.p50, cm.scroll500StepMs?.p50),
    open1500P50: metricDelta(bm.open1500Ms?.p50, cm.open1500Ms?.p50),
    scroll1500P50: metricDelta(bm.scroll1500StepMs?.p50, cm.scroll1500StepMs?.p50),
    rssIdleP50: metricDelta(bm.rssIdleMiB?.p50, cm.rssIdleMiB?.p50),
    rssAfter500P50: metricDelta(bm.rssAfter500MiB?.p50, cm.rssAfter500MiB?.p50),
    rssAfter1500P50: metricDelta(bm.rssAfter1500MiB?.p50, cm.rssAfter1500MiB?.p50),
    webProcessRssP50: metricDelta(bm.webProcessRssMiB?.p50, cm.webProcessRssMiB?.p50),
    closureMiB: metricDelta(baselineTarget.closureMiB, candidateTarget.closureMiB),
  };
}

/**
 * Builds the structured JSON comparison report validating that `baselineLabel` exists.
 */
export function buildComparisonReport({ environment, baselineLabel, targets }) {
  if (!Array.isArray(targets) || targets.length === 0) {
    throw new Error('targets must be a non-empty array');
  }
  const chosenBaselineLabel = baselineLabel ?? targets[0].label;
  const baseline = targets.find((t) => t.label === chosenBaselineLabel);
  if (!baseline) {
    throw new Error(`baseline target "${chosenBaselineLabel}" not found among measured targets`);
  }

  const enrichedTargets = targets.map((t) => ({
    ...t,
    isBaseline: t.label === baseline.label,
    deltasVsBaseline: t.label === baseline.label ? null : computeComparisonDeltas(baseline, t),
  }));

  return {
    schema: 'brulion-linux-webview-bench.v1',
    generatedAt: new Date().toISOString(),
    baselineLabel: baseline.label,
    environment: environment ?? {},
    targets: enrichedTargets,
  };
}

function fmtCell(stat, unit, delta, isBaseline, includeP95 = false) {
  if (!stat) {
    return 'n/a';
  }
  const main = includeP95 ? `${stat.p50} / ${stat.p95} ${unit}` : `${stat.p50} ${unit}`;
  if (isBaseline) {
    return `${main} *(baseline)*`;
  }
  if (!delta) {
    return main;
  }
  const sign = delta.pctChange > 0 ? '+' : '';
  return `${main} (${sign}${delta.pctChange}%)`;
}

function fmtClosureCell(closureMiB, delta, isBaseline) {
  if (typeof closureMiB !== 'number') {
    return 'n/a';
  }
  const main = `${closureMiB} MiB`;
  if (isBaseline) {
    return `${main} *(baseline)*`;
  }
  if (!delta) {
    return main;
  }
  const sign = delta.pctChange > 0 ? '+' : '';
  return `${main} (${sign}${delta.pctChange}%)`;
}

/**
 * Formats a `buildComparisonReport` object as a Markdown comparison table.
 */
export function formatMarkdownComparisonTable(report) {
  const env = report.environment ?? {};
  const lines = [];
  lines.push('### Linux WebView & Rendering Engine Benchmark Comparison');
  lines.push('');
  if (env.os || env.cpu || env.displayBackend) {
    lines.push(
      `- **Host:** ${[env.os, env.cpu, env.displayBackend].filter(Boolean).join(' · ')}`,
    );
  }
  lines.push(`- **Baseline:** \`${report.baselineLabel}\``);
  lines.push('');
  lines.push(
    '| Target | Kind | Cold start (p50) | 500-block open | 500-block scroll (p50 / p95) | 1,500-block open | 1,500-block scroll (p50 / p95) | Idle RSS | 1,500-block Total RSS | WebProcess / Renderer RSS | Nix Closure |',
  );
  lines.push('| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |');

  for (const t of report.targets) {
    const m = t.metrics;
    const d = t.deltasVsBaseline;
    const base = Boolean(t.isBaseline);
    lines.push(
      `| ${t.label} | \`${t.kind}\` | ${fmtCell(m.coldStartMs, 'ms', d?.coldStartP50, base)} | ${fmtCell(m.open500Ms, 'ms', d?.open500P50, base)} | ${fmtCell(m.scroll500StepMs, 'ms', d?.scroll500P50, base, true)} | ${fmtCell(m.open1500Ms, 'ms', d?.open1500P50, base)} | ${fmtCell(m.scroll1500StepMs, 'ms', d?.scroll1500P50, base, true)} | ${fmtCell(m.rssIdleMiB, 'MiB', d?.rssIdleP50, base)} | ${fmtCell(m.rssAfter1500MiB, 'MiB', d?.rssAfter1500P50, base)} | ${fmtCell(m.webProcessRssMiB, 'MiB', d?.webProcessRssP50, base)} | ${fmtClosureCell(t.closureMiB, d?.closureMiB, base)} |`,
    );
  }
  lines.push('');
  return lines.join('\n');
}

function parsePositiveInt(raw, flagName) {
  if (typeof raw !== 'string' || !/^[1-9]\d*$/.test(raw)) {
    throw new Error(`${flagName} requires a positive integer, got ${JSON.stringify(raw)}`);
  }
  return Number.parseInt(raw, 10);
}

function parseNonNegativeInt(raw, flagName) {
  if (typeof raw !== 'string' || !/^\d+$/.test(raw)) {
    throw new Error(`${flagName} requires a non-negative integer, got ${JSON.stringify(raw)}`);
  }
  return Number.parseInt(raw, 10);
}

function ensureExecutableExists(filePath, flagName) {
  if (!filePath || !fs.existsSync(filePath)) {
    throw new Error(`${flagName}: binary does not exist at ${JSON.stringify(filePath)}`);
  }
  return path.resolve(filePath);
}

function parseTargetSpec(spec) {
  // Format: <kind>:<label>=<binaryPath>
  const colonIdx = spec.indexOf(':');
  const eqIdx = spec.indexOf('=');
  if (colonIdx <= 0 || eqIdx <= colonIdx + 1 || eqIdx === spec.length - 1) {
    throw new Error(
      `Invalid --target "${spec}" (expected <tauri|dom-engine|gtk4-native>:<label>=<binaryPath>)`,
    );
  }
  const kind = spec.slice(0, colonIdx).trim();
  const label = spec.slice(colonIdx + 1, eqIdx).trim();
  const binary = spec.slice(eqIdx + 1).trim();
  if (!VALID_TARGET_KINDS.has(kind)) {
    throw new Error(
      `Invalid --target kind "${kind}" (expected one of ${[...VALID_TARGET_KINDS].join(', ')})`,
    );
  }
  const resolved = ensureExecutableExists(binary, `--target ${label}`);
  return { kind, label, binary: resolved };
}

/**
 * Fail-closed CLI parser for `scripts/bench-linux-webview.mjs`.
 */
export function parseCliArgs(argv) {
  const opts = {
    help: false,
    runs: 3,
    scrollSteps: 20,
    timeoutMs: 60_000,
    displayBackend: 'auto',
    webkitDisableDmabuf: false,
    useBenchNotebook: false,
    extraNotes: 0,
    autoDiscover: true,
    baselineLabel: null,
    jsonOut: null,
    markdownOut: null,
    targets: [],
  };

  const nextVal = (i, flag) => {
    if (i + 1 >= argv.length) {
      throw new Error(`Option ${flag} requires a value`);
    }
    return argv[i + 1];
  };

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    switch (arg) {
      case '-h':
      case '--help':
        opts.help = true;
        break;
      case '--runs':
        opts.runs = parsePositiveInt(nextVal(i, arg), arg);
        i += 1;
        break;
      case '--scroll-steps':
        opts.scrollSteps = parsePositiveInt(nextVal(i, arg), arg);
        i += 1;
        break;
      case '--timeout-ms':
        opts.timeoutMs = parsePositiveInt(nextVal(i, arg), arg);
        i += 1;
        break;
      case '--display-backend': {
        const val = nextVal(i, arg);
        if (!VALID_DISPLAY_BACKENDS.has(val)) {
          throw new Error(
            `Invalid --display-backend "${val}" (expected auto, wayland, xvfb, or inherit)`,
          );
        }
        opts.displayBackend = val;
        i += 1;
        break;
      }
      case '--webkit-disable-dmabuf':
        opts.webkitDisableDmabuf = true;
        break;
      case '--use-bench-notebook':
        opts.useBenchNotebook = true;
        break;
      case '--extra-notes':
        opts.extraNotes = parseNonNegativeInt(nextVal(i, arg), arg);
        i += 1;
        break;
      case '--no-auto-discover':
        opts.autoDiscover = false;
        break;
      case '--baseline':
        opts.baselineLabel = nextVal(i, arg);
        i += 1;
        break;
      case '--json-out':
        opts.jsonOut = nextVal(i, arg);
        i += 1;
        break;
      case '--markdown-out':
        opts.markdownOut = nextVal(i, arg);
        i += 1;
        break;
      case '--target':
        opts.targets.push(parseTargetSpec(nextVal(i, arg)));
        i += 1;
        break;
      case '--tauri-bin':
        opts.targets.push({
          kind: 'tauri',
          label: 'webkitgtk_4_1 (Tauri v2 app)',
          binary: ensureExecutableExists(nextVal(i, arg), arg),
        });
        i += 1;
        break;
      case '--webkit4-minibrowser':
        opts.targets.push({
          kind: 'dom-engine',
          label: 'webkitgtk_4_1 (MiniBrowser DOM)',
          binary: ensureExecutableExists(nextVal(i, arg), arg),
        });
        i += 1;
        break;
      case '--webkit6-minibrowser':
        opts.targets.push({
          kind: 'dom-engine',
          label: 'webkitgtk_6_0 (GTK4 MiniBrowser DOM)',
          binary: ensureExecutableExists(nextVal(i, arg), arg),
        });
        i += 1;
        break;
      case '--chromium-bin':
        opts.targets.push({
          kind: 'dom-engine',
          label: 'chromium-blink (CEF engine proxy DOM)',
          binary: ensureExecutableExists(nextVal(i, arg), arg),
        });
        i += 1;
        break;
      case '--gtk4-bin':
        opts.targets.push({
          kind: 'gtk4-native',
          label: 'brulion-gtk4 (Native GTK4 + Blood)',
          binary: ensureExecutableExists(nextVal(i, arg), arg),
        });
        i += 1;
        break;
      default:
        throw new Error(`Unknown option: ${arg}`);
    }
  }
  return opts;
}

function usageText() {
  return `Usage: node scripts/bench-linux-webview.mjs [options]

Reproducible Linux WebView & rendering engine benchmark harness for Brulion.

Options:
  --tauri-bin <path>            Brulion Tauri v2 desktop binary (driven via --remote-control)
  --webkit4-minibrowser <path>  WebKitGTK 4.1 (GTK3) MiniBrowser binary for DOM/scroll comparison
  --webkit6-minibrowser <path>  WebKitGTK 6.0 (GTK4) MiniBrowser binary for DOM/scroll comparison
  --chromium-bin <path>         Chromium / ungoogled-chromium binary (Blink/V8/Skia CEF proxy)
  --gtk4-bin <path>             Native Linux GTK4 + Libadwaita + Blood binary (brulion-gtk4)
  --target <kind>:<label>=<bin> Custom target (kind: tauri | dom-engine | gtk4-native)
  --baseline <label>            Target label to compute % deltas against (default: first target)
  --runs <N>                    Benchmark runs per target (default: 3)
  --scroll-steps <N>            Scroll steps per 500- and 1,500-block note (default: 20)
  --timeout-ms <N>              Per-stage timeout in milliseconds (default: 60000)
  --display-backend <mode>      auto | wayland | xvfb | inherit (default: auto)
  --webkit-disable-dmabuf       Set WEBKIT_DISABLE_DMABUF_RENDERER=1 for WebKit targets
  --use-bench-notebook          Also seed background notes via scripts/bench-notebook.py
  --extra-notes <N>             Number of background notes to seed (default: 0)
  --no-auto-discover            Disable automatic discovery of installed NixOS / /nix/store binaries
  --json-out <file>             Write structured JSON benchmark report to <file>
  --markdown-out <file>         Write Markdown comparison table to <file>
  -h, --help                    Show this help message
`;
}

function findCommandOnPath(cmd) {
  const dirs = (process.env.PATH ?? '').split(path.delimiter).filter(Boolean);
  for (const dir of dirs) {
    const candidate = path.join(dir, cmd);
    try {
      fs.accessSync(candidate, fs.constants.X_OK);
      return candidate;
    } catch {
      // continue
    }
  }
  return null;
}

let cachedNixStoreEntries = null;

function listNixStoreEntries() {
  if (cachedNixStoreEntries !== null) {
    return cachedNixStoreEntries;
  }
  if (!fs.existsSync('/nix/store')) {
    cachedNixStoreEntries = [];
    return cachedNixStoreEntries;
  }
  try {
    cachedNixStoreEntries = fs
      .readdirSync('/nix/store')
      .filter((name) => !name.endsWith('.drv'))
      .sort();
  } catch {
    cachedNixStoreEntries = [];
  }
  return cachedNixStoreEntries;
}

function findNixStoreBinary(dirGlobPrefix, relBinary) {
  const entries = listNixStoreEntries();
  for (let i = entries.length - 1; i >= 0; i -= 1) {
    if (!entries[i].includes(dirGlobPrefix)) {
      continue;
    }
    const candidate = path.join('/nix/store', entries[i], relBinary);
    try {
      fs.accessSync(candidate, fs.constants.X_OK);
      return candidate;
    } catch {
      // continue
    }
  }
  return null;
}

function autoDiscoverTargets() {
  const discovered = [];
  const tauriBin =
    findCommandOnPath('brulion') ?? findNixStoreBinary('-brulion-tauri-', 'bin/brulion');
  if (tauriBin) {
    discovered.push({
      kind: 'tauri',
      label: 'webkitgtk_4_1 (Tauri v2 app)',
      binary: tauriBin,
    });
  }

  const wk4Mini = findNixStoreBinary('+abi=4.1', 'libexec/webkit2gtk-4.1/MiniBrowser');
  if (wk4Mini) {
    discovered.push({
      kind: 'dom-engine',
      label: 'webkitgtk_4_1 (MiniBrowser DOM)',
      binary: wk4Mini,
    });
  }

  const wk6Mini = findNixStoreBinary('+abi=6.0', 'libexec/webkitgtk-6.0/MiniBrowser');
  if (wk6Mini) {
    discovered.push({
      kind: 'dom-engine',
      label: 'webkitgtk_6_0 (GTK4 MiniBrowser DOM)',
      binary: wk6Mini,
    });
  }

  const chromiumBin =
    findCommandOnPath('chromium') ??
    findCommandOnPath('google-chrome-stable') ??
    findNixStoreBinary('-ungoogled-chromium-', 'bin/chromium') ??
    findNixStoreBinary('-chromium-', 'bin/chromium');
  if (chromiumBin) {
    discovered.push({
      kind: 'dom-engine',
      label: 'chromium-blink (CEF engine proxy DOM)',
      binary: chromiumBin,
    });
  }

  const gtk4Bin =
    findCommandOnPath('brulion-gtk4') ?? findNixStoreBinary('-brulion-gtk4-', 'bin/brulion-gtk4');
  if (gtk4Bin) {
    discovered.push({
      kind: 'gtk4-native',
      label: 'brulion-gtk4 (Native GTK4 + Blood)',
      binary: gtk4Bin,
    });
  }

  return discovered;
}

function resolveNixStoreRoot(filePath) {
  try {
    const real = fs.realpathSync(filePath);
    const m = real.match(/^(\/nix\/store\/[^/]+)/);
    if (m) {
      return m[1];
    }
  } catch {
    // ignore
  }
  const direct = filePath.match(/^(\/nix\/store\/[^/]+)/);
  return direct ? direct[1] : null;
}

function queryNixClosureBytes(binaryPath) {
  // Prefer the outer wrapped store path if binaryPath itself lives in /nix/store, else realpath.
  const storeRoot =
    binaryPath.match(/^(\/nix\/store\/[^/]+)/)?.[1] ?? resolveNixStoreRoot(binaryPath);
  if (!storeRoot || !findCommandOnPath('nix')) {
    return null;
  }
  const res = spawnSync('nix', ['path-info', '-S', storeRoot], {
    encoding: 'utf8',
    timeout: 15_000,
  });
  if (res.status !== 0 || !res.stdout) {
    return null;
  }
  const parts = res.stdout.trim().split(/\s+/);
  const bytes = Number.parseInt(parts[parts.length - 1] ?? '', 10);
  return Number.isFinite(bytes) && bytes > 0 ? bytes : null;
}

let cachedGSettingsDirs = null;

function discoverGSettingsXdgDataDirs() {
  if (cachedGSettingsDirs !== null) {
    return cachedGSettingsDirs;
  }
  const dirs = [];
  if (process.env.XDG_DATA_DIRS) {
    dirs.push(process.env.XDG_DATA_DIRS);
  }
  if (fs.existsSync('/run/current-system/sw/share')) {
    dirs.push('/run/current-system/sw/share');
  }
  if (!dirs.some((d) => d.includes('gsettings-schemas'))) {
    const entries = listNixStoreEntries();
    for (const prefix of ['-gsettings-desktop-schemas-', '-gtk+3-', '-gtk4-']) {
      try {
        let match = null;
        for (let i = entries.length - 1; i >= 0; i -= 1) {
          if (entries[i].includes(prefix)) {
            match = entries[i];
            break;
          }
        }
        if (match) {
          const schemaParent = path.join('/nix/store', match, 'share', 'gsettings-schemas');
          if (fs.existsSync(schemaParent)) {
            for (const sub of fs.readdirSync(schemaParent)) {
              dirs.push(path.join(schemaParent, sub));
            }
          }
        }
      } catch {
        // ignore
      }
    }
  }
  cachedGSettingsDirs = dirs.join(':');
  return cachedGSettingsDirs;
}

async function terminateChildProcessTree(child, graceMs = 3_000) {
  if (!child || (child.exitCode !== null || child.signalCode !== null)) {
    return;
  }
  const rootPid = child.pid;
  const tree = rootPid ? sampleProcessTreeRss(rootPid) : { processes: [] };
  const descendantPids = tree.processes
    .map((p) => p.pid)
    .filter((pid) => pid !== rootPid)
    .reverse();

  const exited = new Promise((resolve) => child.once('exit', resolve));
  try {
    child.kill('SIGTERM');
  } catch {
    // ignore
  }
  const finished = await Promise.race([
    exited.then(() => true),
    sleep(graceMs).then(() => false),
  ]);
  if (!finished) {
    try {
      child.kill('SIGKILL');
    } catch {
      // ignore
    }
    await Promise.race([exited, sleep(2_000)]);
  }
  for (const pid of descendantPids) {
    try {
      process.kill(pid, 'SIGKILL');
    } catch {
      // already exited
    }
  }
}

async function withIsolatedDisplay(mode, fn) {
  if (mode === 'inherit') {
    return fn({
      backendName: 'inherit',
      env: { ...process.env, XDG_DATA_DIRS: discoverGSettingsXdgDataDirs() },
    });
  }

  const xvfbBin = findCommandOnPath('Xvfb') ?? findNixStoreBinary('-xvfb-', 'bin/Xvfb');
  // Prefer the unprivileged kwin_wayland binary over NixOS's /run/wrappers/bin/kwin_wayland
  // cap_sys_nice wrapper so SIGKILL cleanly reaps the virtual compositor on teardown.
  const kwinBin =
    (fs.existsSync('/run/current-system/sw/bin/kwin_wayland')
      ? '/run/current-system/sw/bin/kwin_wayland'
      : null) ??
    findNixStoreBinary('-kwin-', 'bin/kwin_wayland') ??
    findCommandOnPath('kwin_wayland');
  const dbusDaemonBin = findCommandOnPath('dbus-daemon');

  const chosen =
    mode === 'auto'
      ? xvfbBin && dbusDaemonBin
        ? 'xvfb'
        : kwinBin && dbusDaemonBin
          ? 'wayland'
          : null
      : mode;

  if (!chosen) {
    throw new Error(
      'No isolated display server available (install Xvfb or kwin_wayland + dbus-daemon, or pass --display-backend inherit)',
    );
  }
  if (!dbusDaemonBin) {
    throw new Error('dbus-daemon is required for isolated display benchmarking');
  }

  const workDir = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-bench-disp-'));
  const runtimeDir = path.join(workDir, 'run');
  fs.mkdirSync(runtimeDir, { recursive: true, mode: 0o700 });

  let dbusPid = null;
  let displayChild = null;

  try {
    // 1. Start isolated session D-Bus daemon.
    const dbusRes = spawnSync(
      dbusDaemonBin,
      ['--session', '--fork', '--print-address=1', '--print-pid=1'],
      { encoding: 'utf8', timeout: 10_000 },
    );
    if (dbusRes.status !== 0) {
      throw new Error(`dbus-daemon failed: ${dbusRes.stderr}`);
    }
    const [dbusAddr, dbusPidRaw] = dbusRes.stdout.trim().split('\n').map((s) => s.trim());
    dbusPid = Number.parseInt(dbusPidRaw ?? '', 10);

    const baseEnv = {
      ...process.env,
      DBUS_SESSION_BUS_ADDRESS: dbusAddr,
      XDG_RUNTIME_DIR: runtimeDir,
      XDG_DATA_DIRS: discoverGSettingsXdgDataDirs(),
      NO_AT_BRIDGE: '1',
    };
    delete baseEnv.DISPLAY;
    delete baseEnv.WAYLAND_DISPLAY;

    if (chosen === 'wayland') {
      if (!kwinBin) {
        throw new Error('kwin_wayland not found for --display-backend wayland');
      }
      const socketName = `wayland-brl-${process.pid}-${crypto.randomBytes(3).toString('hex')}`;
      const kwinEnv = { ...baseEnv };
      if (fs.existsSync('/dev/igpu-render')) {
        kwinEnv.KWIN_RENDER_NODES = '/dev/igpu-render';
      } else if (fs.existsSync('/dev/dri/renderD128')) {
        kwinEnv.KWIN_RENDER_NODES = '/dev/dri/renderD128';
      }
      displayChild = spawn(
        kwinBin,
        ['--virtual', '--width', '1280', '--height', '800', '--socket', socketName],
        { env: kwinEnv, detached: true, stdio: ['ignore', 'ignore', 'pipe'] },
      );
      displayChild.stderr.on('data', () => {});
      const socketPath = path.join(runtimeDir, socketName);
      const deadline = Date.now() + 15_000;
      while (!fs.existsSync(socketPath)) {
        if (displayChild.exitCode !== null) {
          throw new Error(`kwin_wayland exited prematurely (${displayChild.exitCode})`);
        }
        if (Date.now() > deadline) {
          throw new Error('Timed out waiting for kwin_wayland virtual socket');
        }
        await sleep(50);
      }
      return await fn({
        backendName: `wayland (kwin_wayland --virtual${kwinEnv.KWIN_RENDER_NODES ? `, ${kwinEnv.KWIN_RENDER_NODES}` : ''})`,
        env: {
          ...kwinEnv,
          WAYLAND_DISPLAY: socketName,
        },
      });
    }

    if (!xvfbBin) {
      throw new Error('Xvfb not found for --display-backend xvfb');
    }
    const dispFile = path.join(workDir, 'display');
    const dispFd = fs.openSync(dispFile, 'w');
    displayChild = spawn(
      xvfbBin,
      ['-displayfd', '3', '-screen', '0', '1280x800x24', '-dpi', '96', '-nolisten', 'tcp', '-noreset'],
      {
        env: baseEnv,
        stdio: ['ignore', 'ignore', 'pipe', dispFd],
      },
    );
    displayChild.stderr.on('data', () => {});
    fs.closeSync(dispFd);
    const deadline = Date.now() + 15_000;
    while (!fs.existsSync(dispFile) || fs.readFileSync(dispFile, 'utf8').trim() === '') {
      if (displayChild.exitCode !== null) {
        throw new Error(`Xvfb exited prematurely (${displayChild.exitCode})`);
      }
      if (Date.now() > deadline) {
        throw new Error('Timed out waiting for Xvfb displayfd');
      }
      await sleep(50);
    }
    const dispNum = fs.readFileSync(dispFile, 'utf8').trim();
    return await fn({
      backendName: 'xvfb (1280x800x24, software GL)',
      env: {
        ...baseEnv,
        DISPLAY: `:${dispNum}`,
        GDK_BACKEND: 'x11',
        WEBKIT_DISABLE_DMABUF_RENDERER: '1',
        LIBGL_ALWAYS_SOFTWARE: '1',
      },
    });
  } finally {
    if (displayChild?.pid) {
      try {
        process.kill(-displayChild.pid, 'SIGKILL');
      } catch {
        // not detached (xvfb) or already exited
      }
    }
    await terminateChildProcessTree(displayChild, 1_000);
    if (dbusPid && Number.isInteger(dbusPid)) {
      try {
        process.kill(dbusPid, 'SIGKILL');
      } catch {
        // ignore
      }
    }
    fs.rmSync(workDir, { recursive: true, force: true });
  }
}

/** Minimal NDJSON client for Brulion's `--remote-control` Unix socket. */
class RemoteControlClient {
  #socket;
  #buffer = '';
  #nextId = 1;
  #pending = new Map();
  #closed = false;

  constructor(socket) {
    this.#socket = socket;
    socket.setEncoding('utf8');
    socket.on('data', (chunk) => this.#onData(chunk));
    const onClose = () => {
      this.#closed = true;
      for (const { reject, method, timer } of this.#pending.values()) {
        clearTimeout(timer);
        reject(new Error(`${method}: control socket closed`));
      }
      this.#pending.clear();
    };
    socket.on('close', onClose);
    socket.on('error', onClose);
  }

  static async connect(socketPath, timeoutMs = 10_000) {
    const socket = await new Promise((resolve, reject) => {
      const s = net.connect({ path: socketPath });
      const timer = setTimeout(() => {
        s.destroy();
        reject(new Error('socket connect timeout'));
      }, timeoutMs);
      s.once('connect', () => {
        clearTimeout(timer);
        resolve(s);
      });
      s.once('error', (err) => {
        clearTimeout(timer);
        reject(err);
      });
    });
    const client = new RemoteControlClient(socket);
    await client.call('hello', { client: 'bench-linux-webview' }, timeoutMs);
    return client;
  }

  #onData(chunk) {
    this.#buffer += chunk;
    for (;;) {
      const idx = this.#buffer.indexOf('\n');
      if (idx === -1) {
        return;
      }
      const line = this.#buffer.slice(0, idx).trim();
      this.#buffer = this.#buffer.slice(idx + 1);
      if (!line) {
        continue;
      }
      const msg = JSON.parse(line);
      const entry = this.#pending.get(msg.id);
      if (!entry) {
        continue;
      }
      this.#pending.delete(msg.id);
      clearTimeout(entry.timer);
      if (msg.ok) {
        entry.resolve(msg.result);
      } else {
        entry.reject(new Error(`${entry.method}: ${msg.error?.code ?? 'err'}: ${msg.error?.message ?? ''}`));
      }
    }
  }

  call(method, params = {}, timeoutMs = 30_000) {
    if (this.#closed) {
      return Promise.reject(new Error(`${method}: socket closed`));
    }
    const id = this.#nextId;
    this.#nextId += 1;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.#pending.delete(id);
        reject(new Error(`${method}: timed out after ${timeoutMs} ms`));
      }, timeoutMs);
      this.#pending.set(id, { resolve, reject, method, timer });
      this.#socket.write(`${JSON.stringify({ id, method, params })}\n`);
    });
  }

  close() {
    this.#closed = true;
    this.#socket.destroy();
  }
}

function seedVaultDirectory(vaultDir, { useBenchNotebook = false, extraNotes = 0 } = {}) {
  fs.mkdirSync(vaultDir, { recursive: true });
  if (useBenchNotebook && extraNotes > 0) {
    const benchScript = path.join(REPO_ROOT, 'scripts', 'bench-notebook.py');
    const res = spawnSync('python3', [benchScript, vaultDir, '--notes', String(extraNotes), '--blocks', '20'], {
      encoding: 'utf8',
      timeout: 60_000,
    });
    if (res.status !== 0) {
      throw new Error(`bench-notebook.py failed: ${res.stderr}`);
    }
  }
  const files = buildSyntheticVaultNotes({ extraNotes: useBenchNotebook ? 0 : extraNotes });
  for (const [rel, content] of Object.entries(files)) {
    const full = path.join(vaultDir, rel);
    fs.mkdirSync(path.dirname(full), { recursive: true });
    fs.writeFileSync(full, content, 'utf8');
  }
}

async function callWaitFor(control, label, condition, timeoutMs) {
  try {
    return await control.call('waitFor', { ...condition, ms: timeoutMs }, timeoutMs + 5_000);
  } catch (err) {
    throw new Error(`${label} (${JSON.stringify(condition)}): ${err?.message ?? err}`);
  }
}

async function waitForControlReady(child, socketPath, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  let control = null;
  while (Date.now() < deadline) {
    if (child.exitCode !== null) {
      throw new Error(`Tauri app exited early (code=${child.exitCode}, signal=${child.signalCode})`);
    }
    if (fs.existsSync(socketPath)) {
      try {
        control = await RemoteControlClient.connect(socketPath, 5_000);
        break;
      } catch {
        // retry until socket accepts
      }
    }
    await sleep(25);
  }
  if (!control) {
    throw new Error(`Timed out waiting for control socket ${socketPath}`);
  }
  while (Date.now() < deadline) {
    const state = await control.call('state', {}, 10_000);
    if (state?.window && state?.ready) {
      break;
    }
    await sleep(25);
  }
  return control;
}

async function settleBestEffort(control, maxMs = 1_500) {
  await control.call('waitFor', { idle: true, ms: maxMs }, maxMs + 2_000).catch(() => {});
}

async function clickWhenShown(control, selector, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs;
  let lastErr = null;
  while (Date.now() < deadline) {
    try {
      return await control.call('click', selector, 10_000);
    } catch (err) {
      lastErr = err;
      if (!String(err?.message ?? '').includes('not_found')) {
        throw err;
      }
      await sleep(100);
    }
  }
  throw lastErr ?? new Error(`click timed out for ${JSON.stringify(selector)}`);
}

async function completeOnboardingIfShown(control) {
  const found = await control.call('find', { objectName: 'intro-view' }, 10_000);
  if (!found?.items?.length) {
    return false;
  }
  await clickWhenShown(control, { objectName: 'intro-lang-pl' }, 10_000);
  await callWaitFor(control, 'intro-pl', { text: 'Witaj w Brulionie', exact: true }, 15_000);
  for (let step = 0; step < 4; step += 1) {
    await clickWhenShown(control, { objectName: 'intro-next-btn' }, 10_000);
  }
  await callWaitFor(control, 'intro-gone', { objectName: 'intro-view', gone: true }, 15_000);
  await settleBestEffort(control, 1_500);
  return true;
}

async function benchmarkTauriTarget(target, withDisplay, opts) {
  const profileBase = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-bench-tauri-'));
  const warmHomeDir = path.join(profileBase, 'warm-home');
  fs.mkdirSync(warmHomeDir, { recursive: true });

  const makeEnv = (display, homeDir, runDir, instancePath) => {
    const env = {
      ...display.env,
      HOME: homeDir,
      XDG_CONFIG_HOME: path.join(homeDir, '.config'),
      XDG_DATA_HOME: path.join(homeDir, '.local', 'share'),
      XDG_CACHE_HOME: path.join(runDir, '.cache'),
      XDG_STATE_HOME: path.join(runDir, '.local', 'state'),
      XDG_RUNTIME_DIR: display.env.XDG_RUNTIME_DIR ?? runDir,
      BRULION_APP_INSTANCE: instancePath,
      BRULION_ISOLATED_PROFILE: '1',
      BRULION_KEYCHAIN_BACKEND: 'file',
      BRULION_SPELL_BUNDLED_ONLY: '1',
      GTK_A11Y: 'none',
    };
    if (opts.webkitDisableDmabuf) {
      env.WEBKIT_DISABLE_DMABUF_RENDERER = '1';
    }
    return env;
  };

  try {
    // Untimed warm-up pass once to finish first-run onboarding (`intro-view`) and persist vault
    // configuration; each timed trial copies this clean initialized home directory so every trial
    // starts from identical disk state with zero cross-trial tab or WebKitData lock carryover.
    await withDisplay(async (display) => {
      const warmRunDir = path.join(profileBase, 'warmup-run');
      fs.mkdirSync(warmRunDir, { recursive: true, mode: 0o700 });
      const instance = path.join(warmRunDir, 'brl-warm');
      const socketPath = `${instance}-control`;
      const child = spawn(target.binary, ['--remote-control', '--size', '1280x800'], {
        env: makeEnv(display, warmHomeDir, warmRunDir, instance),
        detached: true,
        stdio: ['ignore', 'pipe', 'pipe'],
      });
      child.stdout.on('data', () => {});
      child.stderr.on('data', () => {});
      let control = null;
      try {
        control = await waitForControlReady(child, socketPath, opts.timeoutMs);
        await completeOnboardingIfShown(control);
        const stateAfterSetup = await control.call('state', {}, 10_000);
        const activeVault = stateAfterSetup?.vault?.path ?? path.join(warmHomeDir, 'Brulion');
        seedVaultDirectory(activeVault, {
          useBenchNotebook: opts.useBenchNotebook,
          extraNotes: opts.extraNotes,
        });
        await callWaitFor(control, 'seeded-note500-visible', { text: 'Note500Links', exact: true }, 20_000);
        process.stderr.write('[bench-linux-webview]   warmup complete\n');
        await control.call('quit', {}, 5_000).catch(() => {});
      } finally {
        control?.close();
        if (child.pid) {
          try {
            process.kill(-child.pid, 'SIGKILL');
          } catch {
            // ignore
          }
        }
        await terminateChildProcessTree(child, 1_000);
      }
    });

    const runs = [];
    for (let runIdx = 0; runIdx < opts.runs; runIdx += 1) {
      await withDisplay(async (display) => {
        const runDir = path.join(profileBase, `run-${runIdx}`);
        const trialHomeDir = path.join(profileBase, `home-${runIdx}`);
        fs.mkdirSync(runDir, { recursive: true, mode: 0o700 });
        fs.cpSync(warmHomeDir, trialHomeDir, { recursive: true });
        for (const relCfg of [
          ['.config', 'io.github.januszbit.brulion', 'shell-state.json'],
          ['.local', 'share', 'io.github.januszbit.brulion', 'shell-state.json'],
        ]) {
          const p = path.join(trialHomeDir, ...relCfg);
          if (fs.existsSync(p)) {
            fs.writeFileSync(
              p,
              fs.readFileSync(p, 'utf8').replaceAll(warmHomeDir, trialHomeDir),
              'utf8',
            );
          }
        }
        const instance = path.join(runDir, 'brl-bench');
        const socketPath = `${instance}-control`;

        const t0 = performance.now();
        const child = spawn(target.binary, ['--remote-control', '--size', '1280x800'], {
          env: makeEnv(display, trialHomeDir, runDir, instance),
          detached: true,
          stdio: ['ignore', 'pipe', 'pipe'],
        });
        child.stdout.on('data', () => {});
        child.stderr.on('data', () => {});
        let control = null;
        try {
          control = await waitForControlReady(child, socketPath, opts.timeoutMs);
          const coldStartMs = round2(performance.now() - t0);
          await settleBestEffort(control, 1_000);
          const idleTree = sampleProcessTreeRss(child.pid);

          // 1. Open Note500Links and measure open + scroll step latencies.
          const open500T0 = performance.now();
          await control.call('open', { ref: 'Note500Links' }, opts.timeoutMs);
          await callWaitFor(
            control,
            'open500-route',
            { route: { view: 'page', path: 'Note500Links.md' } },
            opts.timeoutMs,
          );
          await callWaitFor(
            control,
            'open500-first-block',
            { text: 'Pierwszy akapit o żółwiu i gęsi', exact: false },
            opts.timeoutMs,
          );
          const open500Ms = round2(performance.now() - open500T0);
          await settleBestEffort(control, 1_000);
          const tree500 = sampleProcessTreeRss(child.pid);

          const scroll500StepsMs = [];
          const halfSteps = Math.max(1, Math.floor(opts.scrollSteps / 2));
          for (let s = 0; s < opts.scrollSteps; s += 1) {
            const dy = s < halfSteps ? 320 : -320;
            const st0 = performance.now();
            await control.call('scroll', { dy }, opts.timeoutMs);
            scroll500StepsMs.push(round2(performance.now() - st0));
          }

          // 2. Open Note1500Links and measure open + scroll step latencies + WebProcess RSS.
          const open1500T0 = performance.now();
          await control.call('open', { ref: 'Note1500Links' }, opts.timeoutMs);
          await callWaitFor(
            control,
            'open1500-route',
            { route: { view: 'page', path: 'Note1500Links.md' } },
            opts.timeoutMs,
          );
          await callWaitFor(
            control,
            'open1500-first-block',
            { text: 'Pierwszy akapit o żółwiu i gęsi', exact: false },
            opts.timeoutMs,
          );
          const open1500Ms = round2(performance.now() - open1500T0);
          await settleBestEffort(control, 1_000);

          const scroll1500StepsMs = [];
          for (let s = 0; s < opts.scrollSteps; s += 1) {
            const dy = s < halfSteps ? 320 : -320;
            const st0 = performance.now();
            await control.call('scroll', { dy }, opts.timeoutMs);
            scroll1500StepsMs.push(round2(performance.now() - st0));
          }
          const tree1500 = sampleProcessTreeRss(child.pid);

          runs.push({
            coldStartMs,
            open500Ms,
            scroll500StepsMs,
            open1500Ms,
            scroll1500StepsMs,
            rssIdleKiB: idleTree.totalRssKiB,
            rssAfter500KiB: tree500.totalRssKiB,
            rssAfter1500KiB: tree1500.totalRssKiB,
            webProcessRssKiB: tree1500.byRole.webProcessKiB || null,
          });
          process.stderr.write(
            `[bench-linux-webview]   trial ${runIdx + 1}/${opts.runs}: coldStart=${coldStartMs}ms open500=${open500Ms}ms open1500=${open1500Ms}ms rss1500=${kibToMiB(tree1500.totalRssKiB)}MiB (webProc=${kibToMiB(tree1500.byRole.webProcessKiB)}MiB)\n`,
          );

          await control.call('quit', {}, 5_000).catch(() => {});
        } finally {
          control?.close();
          if (child.pid) {
            try {
              process.kill(-child.pid, 'SIGKILL');
            } catch {
              // ignore
            }
          }
          await terminateChildProcessTree(child, 1_000);
        }
      });
    }

    return aggregateTargetRuns(
      {
        ...target,
        engine: 'WebKitGTK 4.1 (GTK3 via Tauri v2 / wry)',
        closureBytes: queryNixClosureBytes(target.binary),
      },
      runs,
    );
  } finally {
    fs.rmSync(profileBase, { recursive: true, force: true });
  }
}

function buildDomBenchHtml(scrollSteps) {
  const note500 = buildBenchmarkNote(500);
  const note1500 = buildBenchmarkNote(1500);
  return `<!doctype html>
<html lang="pl">
<head>
<meta charset="utf-8">
<title>Brulion Nocny 2 Outliner Engine Benchmark (ąćęłńóśźż)</title>
<style>
  :root {
    --brulion-ground: #0c0d10;
    --brulion-layer-0: #000000;
    --brulion-layer-1: #13151a;
    --brulion-layer-2: #1b1e26;
    --brulion-ink: #ededf0;
    --brulion-ink-muted: #989ba6;
    --brulion-accent: #ff6b5e;
  }
  * { box-sizing: border-box; }
  html, body {
    margin: 0;
    padding: 0;
    width: 100%;
    height: 100%;
    background: var(--brulion-layer-0);
    color: var(--brulion-ink);
    font: 15px/1.55 Inter, system-ui, -apple-system, sans-serif;
    overflow: hidden;
  }
  .rail-fixed {
    position: fixed;
    top: 0;
    left: 0;
    bottom: 0;
    width: 56px;
    background: var(--brulion-layer-0);
    z-index: 10;
  }
  .toolbar-fixed {
    position: fixed;
    top: 0;
    left: 56px;
    right: 0;
    height: 44px;
    background: var(--brulion-layer-1);
    display: flex;
    align-items: center;
    padding: 0 20px;
    font-weight: 600;
    z-index: 10;
  }
  .shell-sheet {
    position: absolute;
    top: 44px;
    left: 56px;
    right: 0;
    bottom: 0;
    background: var(--brulion-ground);
    border-radius: 12px 0 0 0;
    overflow-y: auto;
    padding: 28px 48px 96px;
  }
  .outliner-blocks {
    max-width: 760px;
    margin: 0 auto;
  }
  .block-row {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 4px 6px;
    border-radius: 6px;
  }
  .block-row.nested {
    margin-left: 24px;
  }
  .bullet {
    width: 6px;
    height: 6px;
    margin-top: 9px;
    border-radius: 999px;
    background: var(--brulion-ink-muted);
    flex: 0 0 auto;
  }
  .task-box {
    width: 15px;
    height: 15px;
    margin-top: 4px;
    border-radius: 4px;
    border: 1.5px solid var(--brulion-ink-muted);
    flex: 0 0 auto;
  }
  .task-box.done {
    background: var(--brulion-accent);
    border-color: var(--brulion-accent);
  }
  .wikilink {
    color: var(--brulion-accent);
    background: rgba(255, 107, 94, 0.12);
    padding: 0 5px;
    border-radius: 4px;
    text-decoration: none;
  }
  .tag-pill {
    color: var(--brulion-ink-muted);
    background: var(--brulion-layer-2);
    padding: 1px 7px;
    border-radius: 999px;
    font-size: 12.5px;
  }
</style>
</head>
<body>
  <aside class="rail-fixed"></aside>
  <header class="toolbar-fixed">Brulion — Benchmark silnika renderującego (Zażółć gęślą jaźń)</header>
  <main id="sheet" class="shell-sheet">
    <h1 id="title">Start</h1>
    <div id="blocks" class="outliner-blocks"></div>
  </main>
<script>
const NOTE_500 = ${JSON.stringify(note500)};
const NOTE_1500 = ${JSON.stringify(note1500)};
const SCROLL_STEPS = ${JSON.stringify(scrollSteps)};

function nextFrameBounded(maxWaitMs = 40) {
  return new Promise((resolve) => {
    let settled = false;
    const finish = (fromRaf) => {
      if (settled) return;
      settled = true;
      resolve(fromRaf);
    };
    requestAnimationFrame(() => {
      setTimeout(() => finish(true), 0);
    });
    // Headless virtual Wayland compositors (e.g. kwin_wayland --virtual) do not emit continuous
    // wl_surface.frame callbacks after initial map; bound the wait so benchmarks never deadlock.
    setTimeout(() => finish(false), maxWaitMs);
  });
}

function nextMacrotask() {
  return new Promise((resolve) => {
    const ch = new MessageChannel();
    ch.port1.onmessage = () => resolve();
    ch.port2.postMessage(null);
  });
}

async function postStage(path, body) {
  const res = await fetch(path, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(body),
  });
  return res.json();
}

function renderInlineFragment(parent, text) {
  const re = /(\\[\\[[^\\]]+\\]\\]|#[\\p{L}\\p{N}_-]+)/gu;
  let last = 0;
  let m;
  while ((m = re.exec(text)) !== null) {
    if (m.index > last) {
      parent.appendChild(document.createTextNode(text.slice(last, m.index)));
    }
    const tok = m[0];
    if (tok.startsWith('[[')) {
      const a = document.createElement('span');
      a.className = 'wikilink';
      a.textContent = tok.slice(2, -2);
      parent.appendChild(a);
    } else {
      const t = document.createElement('span');
      t.className = 'tag-pill';
      t.textContent = tok;
      parent.appendChild(t);
    }
    last = re.lastIndex;
  }
  if (last < text.length) {
    parent.appendChild(document.createTextNode(text.slice(last)));
  }
}

async function mountNote(title, rawMarkdown) {
  const sheet = document.getElementById('sheet');
  const container = document.getElementById('blocks');
  document.getElementById('title').textContent = title;
  container.textContent = '';
  sheet.scrollTop = 0;

  const t0 = performance.now();
  const frag = document.createDocumentFragment();
  const lines = rawMarkdown.trimEnd().split('\\n');
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    const nested = line.startsWith('  - ');
    let body = nested ? line.slice(4) : line.slice(2);
    const row = document.createElement('div');
    row.className = nested ? 'block-row nested' : 'block-row';

    if (body.startsWith('TODO ') || body.startsWith('DONE ')) {
      const box = document.createElement('span');
      box.className = body.startsWith('DONE ') ? 'task-box done' : 'task-box';
      row.appendChild(box);
      body = body.slice(5);
    } else {
      const bullet = document.createElement('span');
      bullet.className = 'bullet';
      row.appendChild(bullet);
    }

    const content = document.createElement('div');
    content.className = 'block-content';
    renderInlineFragment(content, body);
    row.appendChild(content);
    frag.appendChild(row);
  }
  container.appendChild(frag);
  // Force synchronous style + layout + hit-test tree flush across all mounted blocks.
  void container.offsetHeight;
  void document.elementFromPoint(640, 400);
  await nextMacrotask();
  const layoutMs = performance.now() - t0;
  await nextFrameBounded(40);
  return layoutMs;
}

async function runScrollPass() {
  const sheet = document.getElementById('sheet');
  const steps = [];
  const frames = [];
  const half = Math.max(1, Math.floor(SCROLL_STEPS / 2));
  for (let i = 0; i < SCROLL_STEPS; i += 1) {
    const dy = i < half ? 320 : -320;
    const t0 = performance.now();
    sheet.scrollTop = Math.max(0, sheet.scrollTop + dy);
    void sheet.scrollTop;
    const hit = document.elementFromPoint(640, 400);
    if (hit) void hit.getBoundingClientRect();
    await nextMacrotask();
    steps.push(Math.round((performance.now() - t0) * 100) / 100);

    const ft0 = performance.now();
    const gotRaf = await nextFrameBounded(40);
    if (gotRaf) {
      frames.push(Math.round((performance.now() - ft0) * 100) / 100);
    }
  }
  return { steps, frames };
}

(async () => {
  try {
    await nextFrameBounded(40);
    await postStage('/stage', { stage: 'idle' });

    const open500Ms = Math.round((await mountNote('Note500Links', NOTE_500)) * 100) / 100;
    await postStage('/stage', { stage: 'after500' });
    const pass500 = await runScrollPass();

    const open1500Ms = Math.round((await mountNote('Note1500Links', NOTE_1500)) * 100) / 100;
    await postStage('/stage', { stage: 'after1500' });
    const pass1500 = await runScrollPass();

    await postStage('/done', {
      open500Ms,
      scroll500StepsMs: pass500.steps,
      scroll500FramesMs: pass500.frames,
      open1500Ms,
      scroll1500StepsMs: pass1500.steps,
      scroll1500FramesMs: pass1500.frames,
    });
  } catch (err) {
    await postStage('/error', { message: String(err && err.stack ? err.stack : err) });
  }
})();
</script>
</body>
</html>`;
}

function buildDomEngineArgs(binaryPath, url, profileDir, displayBackendName) {
  const base = path.basename(binaryPath).toLowerCase();
  if (base.includes('minibrowser')) {
    return [
      '--private',
      '--dark-mode',
      '--features=!PreferPageRenderingUpdatesNear60FPS,+AcceleratedCompositingForFixedPosition',
      url,
    ];
  }
  // Chromium / Chrome / Electron-style Blink flags. `--no-sandbox` is used strictly inside this
  // ephemeral loopback synthetic-HTML benchmark harness so unprivileged CI/container/agent
  // environments without userns/SUID helper privileges can launch the Blink renderer.
  const isWayland = displayBackendName.startsWith('wayland');
  const args = [
    '--no-sandbox',
    '--headless=new',
    `--user-data-dir=${profileDir}`,
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-extensions',
    '--disable-sync',
    '--disable-background-networking',
    '--window-size=1280,800',
    url,
  ];
  if (!isWayland) {
    args.splice(args.length - 1, 0, '--disable-gpu');
  }
  return args;
}

function describeDomEngine(binaryPath) {
  const lower = binaryPath.toLowerCase();
  if (lower.includes('webkitgtk-6.0') || lower.includes('abi=6.0')) {
    return 'WebKitGTK 6.0 (GTK4 MiniBrowser, -Prefer60FPS +AccelFixed)';
  }
  if (lower.includes('webkit2gtk-4.1') || lower.includes('abi=4.1')) {
    return 'WebKitGTK 4.1 (GTK3 MiniBrowser, -Prefer60FPS +AccelFixed)';
  }
  if (lower.includes('chromium') || lower.includes('chrome')) {
    return 'Chromium Blink / V8 / Skia (--headless=new Viz compositor, CEF engine family)';
  }
  return path.basename(binaryPath);
}

async function benchmarkDomEngineTarget(target, withDisplay, opts) {
  const html = buildDomBenchHtml(opts.scrollSteps);
  const runs = [];

  for (let runIdx = 0; runIdx < opts.runs; runIdx += 1) {
    await withDisplay(async (display) => {
      const profileDir = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-bench-dom-'));
    let child = null;
    let spawnT0 = 0;
    let coldStartMs = null;
    let rssIdleKiB = null;
    let rssAfter500KiB = null;
    let rssAfter1500KiB = null;
    let webProcessRssKiB = null;

    let resolveRun;
    let rejectRun;
    const runPromise = new Promise((resolve, reject) => {
      resolveRun = resolve;
      rejectRun = reject;
    });

    let lastStage = 'spawned';
    const server = http.createServer((req, res) => {
      if (req.method === 'GET' && req.url?.startsWith('/bench')) {
        lastStage = 'GET /bench';
        res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' });
        res.end(html);
        return;
      }
      if (req.method === 'POST') {
        const chunks = [];
        req.on('data', (c) => chunks.push(c));
        req.on('end', () => {
          let payload = {};
          try {
            payload = JSON.parse(Buffer.concat(chunks).toString('utf8'));
          } catch {
            // ignore
          }
          if (req.url === '/stage') {
            lastStage = `stage:${payload.stage}`;
            const tree = child?.pid ? sampleProcessTreeRss(child.pid) : null;
            if (payload.stage === 'idle') {
              coldStartMs = round2(performance.now() - spawnT0);
              rssIdleKiB = tree?.totalRssKiB ?? null;
            } else if (payload.stage === 'after500') {
              rssAfter500KiB = tree?.totalRssKiB ?? null;
            } else if (payload.stage === 'after1500') {
              rssAfter1500KiB = tree?.totalRssKiB ?? null;
              webProcessRssKiB = tree ? tree.byRole.webProcessKiB || tree.byRole.otherKiB || null : null;
            }
            res.writeHead(200, { 'content-type': 'application/json' });
            res.end('{"ok":true}');
            return;
          }
          if (req.url === '/done') {
            res.writeHead(200, { 'content-type': 'application/json' });
            res.end('{"ok":true}');
            resolveRun(payload);
            return;
          }
          if (req.url === '/error') {
            res.writeHead(200, { 'content-type': 'application/json' });
            res.end('{"ok":false}');
            rejectRun(new Error(`In-page DOM benchmark error: ${payload.message}`));
            return;
          }
          res.writeHead(404);
          res.end();
        });
        return;
      }
      res.writeHead(404);
      res.end();
    });

    await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
    const addr = server.address();
    const port = typeof addr === 'object' && addr ? addr.port : 0;
    const url = `http://127.0.0.1:${port}/bench?nonce=${crypto.randomUUID()}`;

    try {
      const env = {
        ...display.env,
        HOME: profileDir,
        XDG_CONFIG_HOME: path.join(profileDir, '.config'),
        XDG_CACHE_HOME: path.join(profileDir, '.cache'),
        XDG_DATA_HOME: path.join(profileDir, '.local', 'share'),
      };
      if (target.binary.toLowerCase().includes('chrom')) {
        // Avoid 25s xdg-desktop-portal D-Bus activation timeouts in isolated headless D-Bus buses.
        delete env.DBUS_SESSION_BUS_ADDRESS;
      }
      if (opts.webkitDisableDmabuf) {
        env.WEBKIT_DISABLE_DMABUF_RENDERER = '1';
      }
      const args = buildDomEngineArgs(target.binary, url, profileDir, display.backendName);
      spawnT0 = performance.now();
      child = spawn(target.binary, args, {
        env,
        stdio: ['ignore', 'ignore', 'pipe'],
      });

      const stderrChunks = [];
      child.stderr.on('data', (c) => stderrChunks.push(c.toString()));
      child.once('exit', (code, sig) => {
        rejectRun(
          new Error(
            `${target.label} exited before finishing benchmark (code=${code}, sig=${sig}): ${stderrChunks.join('').slice(-500)}`,
          ),
        );
      });

      const timer = setTimeout(() => {
        rejectRun(
          new Error(
            `${target.label} timed out after ${opts.timeoutMs} ms (lastStage=${lastStage}, stderr=${stderrChunks.join('').slice(-400)})`,
          ),
        );
      }, opts.timeoutMs);

      let result;
      try {
        result = await runPromise;
      } finally {
        clearTimeout(timer);
      }

      runs.push({
        coldStartMs,
        open500Ms: result.open500Ms,
        scroll500StepsMs: result.scroll500StepsMs,
        scroll500FramesMs: result.scroll500FramesMs ?? result.scroll500StepsMs,
        open1500Ms: result.open1500Ms,
        scroll1500StepsMs: result.scroll1500StepsMs,
        scroll1500FramesMs: result.scroll1500FramesMs ?? result.scroll1500StepsMs,
        rssIdleKiB,
        rssAfter500KiB,
        rssAfter1500KiB,
        webProcessRssKiB,
      });
      } finally {
        await terminateChildProcessTree(child);
        await new Promise((resolve) => server.close(resolve));
        fs.rmSync(profileDir, { recursive: true, force: true });
      }
    });
  }

  return aggregateTargetRuns(
    {
      ...target,
      engine: describeDomEngine(target.binary),
      closureBytes: queryNixClosureBytes(target.binary),
    },
    runs,
  );
}

async function benchmarkGtk4NativeTarget(target, withDisplay, opts) {
  const dbusSendBin = findCommandOnPath('dbus-send');
  if (!dbusSendBin) {
    throw new Error('dbus-send is required to detect GTK4 AdwApplication readiness');
  }

  const baseDir = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-bench-gtk4-'));
  const vaultDir = path.join(baseDir, 'Brulion');
  seedVaultDirectory(vaultDir, {
    useBenchNotebook: opts.useBenchNotebook,
    extraNotes: opts.extraNotes,
  });

  try {
    const runs = [];
    for (let runIdx = 0; runIdx < opts.runs; runIdx += 1) {
      await withDisplay(async (display) => {
        const homeDir = path.join(baseDir, `home-${runIdx}`);
      fs.mkdirSync(homeDir, { recursive: true });
      const env = {
        ...display.env,
        HOME: homeDir,
        XDG_CONFIG_HOME: path.join(homeDir, '.config'),
        XDG_DATA_HOME: path.join(homeDir, '.local', 'share'),
        XDG_CACHE_HOME: path.join(homeDir, '.cache'),
        BRULION_VAULT_PATH: vaultDir,
      };

      const t0 = performance.now();
      const child = spawn(target.binary, [], {
        env,
        stdio: ['ignore', 'ignore', 'pipe'],
      });
      const stderrChunks = [];
      child.stderr.on('data', (c) => stderrChunks.push(c.toString()));

      try {
        const deadline = Date.now() + opts.timeoutMs;
        let ready = false;
        while (Date.now() < deadline) {
          if (child.exitCode !== null) {
            throw new Error(
              `brulion-gtk4 exited early (${child.exitCode}): ${stderrChunks.join('').slice(-400)}`,
            );
          }
          const probe = spawnSync(
            dbusSendBin,
            [
              '--session',
              '--print-reply',
              '--dest=io.github.januszbit.Brulion',
              '/io/github/januszbit/Brulion',
              'org.gtk.Actions.List',
            ],
            { env, encoding: 'utf8', timeout: 2_000 },
          );
          if (probe.status === 0 && probe.stdout.includes('command-palette')) {
            ready = true;
            break;
          }
          await sleep(15);
        }
        if (!ready) {
          throw new Error(`Timed out waiting for brulion-gtk4 org.gtk.Actions readiness`);
        }
        const coldStartMs = round2(performance.now() - t0);
        // Allow GTK4 GSK first frame + initial vault render to settle briefly before RSS sample.
        await sleep(150);
        const tree = sampleProcessTreeRss(child.pid);

        runs.push({
          coldStartMs,
          open500Ms: null,
          scroll500StepsMs: null,
          open1500Ms: null,
          scroll1500StepsMs: null,
          rssIdleKiB: tree.totalRssKiB,
          rssAfter500KiB: null,
          rssAfter1500KiB: null,
          webProcessRssKiB: null,
        });
        } finally {
          await terminateChildProcessTree(child);
        }
      });
    }

    return aggregateTargetRuns(
      {
        ...target,
        engine: 'Native GTK4 + Libadwaita + Blood v0.0.24 + Rust FFI (zero WebView)',
        closureBytes: queryNixClosureBytes(target.binary),
        notes:
          'brulion-gtk4 does not yet expose the brulion-cli app remote-control socket; cold start + vault open + single-process RSS and Nix closure are measured live, interactive note open/scroll cells are marked n/a.',
      },
      runs,
    );
  } finally {
    fs.rmSync(baseDir, { recursive: true, force: true });
  }
}

function collectHostEnvironment(displayBackendName) {
  const cpus = os.cpus();
  return {
    os: `${os.type()} ${os.release()} (${os.arch()})`,
    cpu: cpus[0]?.model?.trim() ?? 'unknown CPU',
    logicalCores: cpus.length,
    totalMemGiB: round2(os.totalmem() / (1024 ** 3)),
    loadAvg: os.loadavg().map(round2),
    nodeVersion: process.version,
    displayBackend: displayBackendName,
  };
}

export async function runCli(argv = process.argv.slice(2)) {
  const opts = parseCliArgs(argv);
  if (opts.help) {
    process.stdout.write(usageText());
    return 0;
  }

  const targets = opts.targets.length > 0 ? opts.targets : opts.autoDiscover ? autoDiscoverTargets() : [];
  if (targets.length === 0) {
    throw new Error(
      'No benchmark targets configured or auto-discovered (pass --tauri-bin / --chromium-bin / --gtk4-bin / --target)',
    );
  }

  let report;
  if (opts.displayBackend === 'wayland') {
    // kwin_wayland --virtual stalls if reused across sequential client teardown cycles;
    // give each trial its own isolated virtual Wayland compositor instance.
    let recordedBackendName = 'wayland';
    const perTrialDisplay = (fn) =>
      withIsolatedDisplay('wayland', async (disp) => {
        recordedBackendName = disp.backendName;
        return fn(disp);
      });
    const results = [];
    for (const target of targets) {
      process.stderr.write(
        `[bench-linux-webview] Running ${target.label} (${target.kind}: ${target.binary}) x${opts.runs} on wayland...\n`,
      );
      if (target.kind === 'tauri') {
        results.push(await benchmarkTauriTarget(target, perTrialDisplay, opts));
      } else if (target.kind === 'dom-engine') {
        results.push(await benchmarkDomEngineTarget(target, perTrialDisplay, opts));
      } else if (target.kind === 'gtk4-native') {
        results.push(await benchmarkGtk4NativeTarget(target, perTrialDisplay, opts));
      } else {
        throw new Error(`Unsupported target kind: ${target.kind}`);
      }
    }
    report = buildComparisonReport({
      environment: collectHostEnvironment(recordedBackendName),
      baselineLabel: opts.baselineLabel ?? results[0].label,
      targets: results,
    });
  } else {
    report = await withIsolatedDisplay(opts.displayBackend, async (display) => {
      const sharedDisplay = (fn) => fn(display);
      const results = [];
      for (const target of targets) {
        process.stderr.write(
          `[bench-linux-webview] Running ${target.label} (${target.kind}: ${target.binary}) x${opts.runs} on ${display.backendName}...\n`,
        );
        if (target.kind === 'tauri') {
          results.push(await benchmarkTauriTarget(target, sharedDisplay, opts));
        } else if (target.kind === 'dom-engine') {
          results.push(await benchmarkDomEngineTarget(target, sharedDisplay, opts));
        } else if (target.kind === 'gtk4-native') {
          results.push(await benchmarkGtk4NativeTarget(target, sharedDisplay, opts));
        } else {
          throw new Error(`Unsupported target kind: ${target.kind}`);
        }
      }
      return buildComparisonReport({
        environment: collectHostEnvironment(display.backendName),
        baselineLabel: opts.baselineLabel ?? results[0].label,
        targets: results,
      });
    });
  }

  const markdown = formatMarkdownComparisonTable(report);
  if (opts.jsonOut) {
    fs.mkdirSync(path.dirname(path.resolve(opts.jsonOut)), { recursive: true });
    fs.writeFileSync(opts.jsonOut, `${JSON.stringify(report, null, 2)}\n`, 'utf8');
  }
  if (opts.markdownOut) {
    fs.mkdirSync(path.dirname(path.resolve(opts.markdownOut)), { recursive: true });
    fs.writeFileSync(opts.markdownOut, markdown, 'utf8');
  }

  process.stdout.write(`${markdown}\n`);
  if (!opts.jsonOut) {
    process.stdout.write(`\`\`\`json\n${JSON.stringify(report, null, 2)}\n\`\`\`\n`);
  }
  return 0;
}

const isMainModule =
  process.argv[1] && path.resolve(process.argv[1]) === path.resolve(SCRIPT_FILE);

if (isMainModule) {
  runCli().then(
    (code) => {
      process.exitCode = code;
    },
    (err) => {
      process.stderr.write(`[bench-linux-webview] ERROR: ${err?.message ?? err}\n`);
      process.exitCode = 1;
    },
  );
}
