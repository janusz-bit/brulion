// Unit and CLI contract tests for scripts/bench-linux-webview.mjs:
//   - deterministic 500- and 1,500-block synthetic Polish notes (ąćęłńóśźż, wikilinks, tags, tasks);
//   - summary statistics (min, p50 odd/even, p95, mean, max) and invalid-sample rejection;
//   - Linux /proc process-tree VmRSS/VmHWM parsing (including comm names with spaces, parens, and UTF-8);
//   - multi-run aggregation, baseline delta/speedup calculation, and honest null/n/a handling;
//   - Markdown comparison table rendering;
//   - fail-closed CLI argument parsing and non-zero subprocess exit codes on invalid invocations.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import {
  aggregateTargetRuns,
  buildBenchmarkNote,
  buildComparisonReport,
  buildSyntheticVaultNotes,
  computeComparisonDeltas,
  computeSummaryStats,
  formatMarkdownComparisonTable,
  parseCliArgs,
  parseProcStatusVmRssKiB,
  sampleProcessTreeRss,
} from '../../scripts/bench-linux-webview.mjs';

const ROOT = path.resolve(fileURLToPath(new URL('.', import.meta.url)), '../..');
const SCRIPT_PATH = path.join(ROOT, 'scripts', 'bench-linux-webview.mjs');

test('buildBenchmarkNote generates deterministic 500- and 1,500-block Polish wikilink notes', () => {
  const note500A = buildBenchmarkNote(500);
  const note500B = buildBenchmarkNote(500);
  assert.equal(note500A, note500B, 'synthetic note generator must be 100% deterministic');

  const blocks500 = note500A
    .trimEnd()
    .split('\n')
    .filter((line) => /^\s*- /.test(line));
  assert.equal(blocks500.length, 500, 'must emit exactly 500 outline list blocks');
  assert.ok(note500A.includes('ąćęłńóśźż'), 'must include full Polish diacritic set');
  assert.ok(note500A.includes('[[Żółw i gęś]]'), 'must include Polish wikilink target');
  assert.ok(note500A.includes('TODO '), 'must include TODO task blocks');
  assert.ok(note500A.includes('DONE '), 'must include DONE task blocks');
  assert.ok(note500A.includes('#książki') || note500A.includes('#podróże'), 'must include Polish tags');

  const note1500 = buildBenchmarkNote(1500);
  const blocks1500 = note1500
    .trimEnd()
    .split('\n')
    .filter((line) => /^\s*- /.test(line));
  assert.equal(blocks1500.length, 1500, 'must emit exactly 1,500 outline list blocks');
  const wikilinkMatches = note1500.match(/\[\[[^\]]+\]\]/g) ?? [];
  assert.ok(
    wikilinkMatches.length >= 3000,
    `expected >= 3,000 wikilinks in 1,500-block note, got ${wikilinkMatches.length}`,
  );

  for (const bad of [0, -1, 1.5, Number.NaN, Number.POSITIVE_INFINITY]) {
    assert.throws(
      () => buildBenchmarkNote(bad),
      /positive integer/i,
      `expected buildBenchmarkNote(${bad}) to throw`,
    );
  }

  const files = buildSyntheticVaultNotes({ extraNotes: 4 });
  assert.ok(files['Note500Links.md']?.includes('Wiersz 499'), 'vault includes Note500Links.md');
  assert.ok(files['Note1500Links.md']?.includes('Wiersz 1499'), 'vault includes Note1500Links.md');
  assert.ok(files['Żółw i gęś.md']?.includes('ąćęłńóśźż'), 'vault includes Żółw i gęś.md');
});

test('computeSummaryStats computes exact medians, p95, and rejects malformed samples', () => {
  const odd = computeSummaryStats([40, 10, 30, 20, 50]);
  assert.deepEqual(odd, {
    count: 5,
    min: 10,
    p50: 30,
    p95: 48,
    mean: 30,
    max: 50,
  });

  const even = computeSummaryStats([10, 20, 30, 100]);
  assert.equal(even.count, 4);
  assert.equal(even.min, 10);
  assert.equal(even.p50, 25);
  assert.equal(even.mean, 40);
  assert.equal(even.max, 100);

  const twenty = Array.from({ length: 20 }, (_, i) => i + 1);
  const s20 = computeSummaryStats(twenty);
  assert.equal(s20.p50, 10.5);
  assert.equal(s20.p95, 19.05);

  assert.throws(() => computeSummaryStats([]), /non-empty/i);
  assert.throws(() => computeSummaryStats([10, Number.NaN]), /finite non-negative/i);
  assert.throws(() => computeSummaryStats([10, -0.5]), /finite non-negative/i);
});

test('parseProcStatusVmRssKiB and sampleProcessTreeRss sum Linux multi-process WebView trees accurately', () => {
  const statusSample = [
    'Name:\tWebKitWebProces',
    'State:\tS (sleeping)',
    'Pid:\t1002',
    'PPid:\t1000',
    'VmPeak:\t 4200000 kB',
    'VmSize:\t 3950000 kB',
    'VmHWM:\t 1963008 kB',
    'VmRSS:\t 1512448 kB',
    'Threads:\t24',
  ].join('\n');
  assert.deepEqual(parseProcStatusVmRssKiB(statusSample), {
    rssKiB: 1512448,
    hwmKiB: 1963008,
  });

  const tmpProc = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-proc-test-'));
  try {
    const writeProc = (pid, ppid, comm, rssKiB, hwmKiB = rssKiB) => {
      const dir = path.join(tmpProc, String(pid));
      fs.mkdirSync(dir, { recursive: true });
      // Include spaces, parentheses, and Polish diacritics in comm to test last-paren parsing!
      fs.writeFileSync(
        path.join(dir, 'stat'),
        `${pid} (${comm}) S ${ppid} ${pid} ${pid} 0 -1 4194304 100 0 0 0 10 5 0 0 20 0 8 0 12345 100000 500 18446744073709551615\n`,
      );
      fs.writeFileSync(
        path.join(dir, 'status'),
        `Name:\t${comm}\nPid:\t${pid}\nPPid:\t${ppid}\nVmHWM:\t${hwmKiB} kB\nVmRSS:\t${rssKiB} kB\n`,
      );
    };

    writeProc(1000, 1, 'brulion (żółw)', 143360, 155000);
    writeProc(1001, 1000, 'WebKitNetworkProcess', 51200, 55000);
    writeProc(1002, 1000, 'WebKitWebProcess', 1433600, 1963008);
    writeProc(1003, 1002, 'WebKitGPUProcess', 92160, 102400);
    // Unrelated process outside PID 1000's tree — must be excluded.
    writeProc(2000, 1, 'WebKitWebProcess', 999999, 999999);

    const tree = sampleProcessTreeRss(1000, tmpProc);
    assert.equal(tree.processCount, 4);
    assert.equal(tree.totalRssKiB, 143360 + 51200 + 1433600 + 92160);
    assert.equal(tree.totalHwmKiB, 155000 + 55000 + 1963008 + 102400);
    assert.equal(tree.byRole.mainKiB, 143360);
    assert.equal(tree.byRole.networkProcessKiB, 51200);
    assert.equal(tree.byRole.webProcessKiB, 1433600);
    assert.equal(tree.byRole.gpuProcessKiB, 92160);

    const missing = sampleProcessTreeRss(99999, tmpProc);
    assert.equal(missing.processCount, 0);
    assert.equal(missing.totalRssKiB, 0);
  } finally {
    fs.rmSync(tmpProc, { recursive: true, force: true });
  }
});

test('aggregateTargetRuns, computeComparisonDeltas, and formatMarkdownComparisonTable produce honest comparisons', () => {
  const baseline = aggregateTargetRuns(
    {
      label: 'webkitgtk_4_1 (Tauri v2 baseline)',
      kind: 'tauri',
      engine: 'WebKitGTK 2.54.3 (GTK3 / ABI 4.1)',
      binary: '/nix/store/demo-brulion-tauri/bin/brulion',
      closureBytes: 1179129176,
    },
    [
      {
        coldStartMs: 620,
        open500Ms: 224.7,
        scroll500StepsMs: [29.8, 30.3, 31.1, 30.4, 30.2],
        open1500Ms: 6260,
        scroll1500StepsMs: [59.4, 60.6, 62.0, 60.8, 60.1],
        rssIdleKiB: 286720,
        rssAfter500KiB: 716800,
        rssAfter1500KiB: 2010112,
        webProcessRssKiB: 1820000,
      },
      {
        coldStartMs: 600,
        open500Ms: 229.1,
        scroll500StepsMs: [30.1, 30.5, 30.3, 30.9, 30.0],
        open1500Ms: 6180,
        scroll1500StepsMs: [60.2, 60.9, 61.5, 60.4, 60.6],
        rssIdleKiB: 282624,
        rssAfter500KiB: 720896,
        rssAfter1500KiB: 1998848,
        webProcessRssKiB: 1800000,
      },
    ],
  );

  const chromiumCandidate = aggregateTargetRuns(
    {
      label: 'chromium-blink (CEF engine proxy — żółć)',
      kind: 'dom-engine',
      engine: 'Blink / V8 / Skia (Chromium 159)',
      binary: '/nix/store/demo-chromium/bin/chromium',
      closureBytes: 1905088360,
    },
    [
      {
        coldStartMs: 480,
        open500Ms: 95.0,
        scroll500StepsMs: [6.2, 6.5, 6.8, 6.4, 6.6],
        open1500Ms: 310,
        scroll1500StepsMs: [7.1, 7.4, 7.8, 7.2, 7.5],
        rssIdleKiB: 310000,
        rssAfter500KiB: 390000,
        rssAfter1500KiB: 460800,
        webProcessRssKiB: 245760,
      },
    ],
  );

  const gtk4Native = aggregateTargetRuns(
    {
      label: 'brulion-gtk4 (Native GTK4 + Blood)',
      kind: 'gtk4-native',
      engine: 'GTK4 4.24 + Libadwaita 1.10 + Blood v0.0.24',
      binary: '/nix/store/demo-brulion-gtk4/bin/brulion-gtk4',
      closureBytes: 1058952824,
    },
    [
      {
        coldStartMs: 185,
        open500Ms: null,
        scroll500StepsMs: null,
        open1500Ms: null,
        scroll1500StepsMs: null,
        rssIdleKiB: 96256,
        rssAfter500KiB: null,
        rssAfter1500KiB: null,
        webProcessRssKiB: null,
      },
    ],
  );

  const deltas = computeComparisonDeltas(baseline, chromiumCandidate);
  assert.ok(deltas.scroll500P50.pctChange < -70, `expected >70% reduction, got ${deltas.scroll500P50.pctChange}`);
  assert.ok(deltas.scroll500P50.speedup > 4.0, `expected >4x speedup, got ${deltas.scroll500P50.speedup}`);
  assert.ok(deltas.closureMiB.pctChange > 50, `expected >50% larger closure, got ${deltas.closureMiB.pctChange}`);

  const gtkDeltas = computeComparisonDeltas(baseline, gtk4Native);
  assert.ok(gtkDeltas.coldStartP50.pctChange < -65, 'GTK4 cold start should show >65% reduction');
  assert.equal(
    gtkDeltas.scroll500P50,
    null,
    'unmeasured metrics must yield null delta, never fabricated numbers',
  );

  assert.throws(
    () =>
      buildComparisonReport({
        environment: { host: 'nixos-test' },
        baselineLabel: 'missing-label',
        targets: [baseline, chromiumCandidate],
      }),
    /baseline.*missing-label/i,
  );

  const report = buildComparisonReport({
    environment: {
      os: 'NixOS 27.05 x86_64',
      cpu: '13th Gen Intel Core i5-13450HX',
      displayBackend: 'wayland (kwin_wayland --virtual)',
    },
    baselineLabel: baseline.label,
    targets: [baseline, chromiumCandidate, gtk4Native],
  });
  const md = formatMarkdownComparisonTable(report);
  assert.ok(md.includes('webkitgtk_4_1 (Tauri v2 baseline)'), 'table includes baseline row');
  assert.ok(md.includes('chromium-blink (CEF engine proxy — żółć)'), 'table preserves Polish UTF-8');
  assert.ok(md.includes('brulion-gtk4 (Native GTK4 + Blood)'), 'table includes native GTK4 row');
  assert.ok(md.includes('n/a'), 'table marks unmeasured cells as n/a');
  assert.ok(md.includes('baseline'), 'table annotates baseline');
});

test('parseCliArgs and CLI entrypoint fail closed on invalid flags, bad counts, and missing binaries', () => {
  assert.throws(() => parseCliArgs(['--unknown-flag']), /unknown option/i);
  assert.throws(() => parseCliArgs(['--runs']), /requires a value/i);
  assert.throws(() => parseCliArgs(['--runs', '0']), /positive integer/i);
  assert.throws(() => parseCliArgs(['--scroll-steps', '-3']), /positive integer/i);
  assert.throws(() => parseCliArgs(['--display-backend', 'xwayland-magic']), /display-backend/i);
  assert.throws(() => parseCliArgs(['--target', 'badformat']), /target/i);
  assert.throws(
    () => parseCliArgs(['--tauri-bin', '/nonexistent/path/to/brulion-missing-bin']),
    /does not exist|not found/i,
  );

  // Subprocess CLI invocations must exit non-zero on invalid options or missing targets.
  const badFlagRun = spawnSync(process.execPath, [SCRIPT_PATH, '--definitely-invalid-flag'], {
    encoding: 'utf8',
  });
  assert.notEqual(badFlagRun.status, 0, 'CLI must exit non-zero on unknown flag');
  assert.match(badFlagRun.stderr, /unknown option/i);

  const noTargetsRun = spawnSync(process.execPath, [SCRIPT_PATH, '--no-auto-discover'], {
    encoding: 'utf8',
  });
  assert.notEqual(noTargetsRun.status, 0, 'CLI must exit non-zero when zero benchmark targets resolve');
  assert.match(noTargetsRun.stderr, /no benchmark targets/i);

  const helpRun = spawnSync(process.execPath, [SCRIPT_PATH, '--help'], {
    encoding: 'utf8',
  });
  assert.equal(helpRun.status, 0, '--help must exit 0');
  assert.match(helpRun.stdout, /bench-linux-webview\.mjs/);
});

test('runCli executes end-to-end against stand-in dom-engine executables and writes JSON + Markdown reports', () => {
  const workDir = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-bench-e2e-'));
  try {
    const makeFakeEngine = (fileName, open500, step500, open1500, step1500) => {
      const binPath = path.join(workDir, fileName);
      const code = `#!/usr/bin/env node
const urlArg = process.argv.find((a) => a.startsWith('--app=')) || process.argv[process.argv.length - 1];
const url = urlArg.replace(/^--app=/, '');
const origin = new URL(url).origin;
(async () => {
  const htmlRes = await fetch(url);
  if (!htmlRes.ok) throw new Error('failed GET /bench');
  const html = await htmlRes.text();
  if (!html.includes('ąćęłńóśźż')) throw new Error('missing Polish diacritics in benchmark HTML');
  const post = (p, b) => fetch(origin + p, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(b),
  });
  await post('/stage', { stage: 'idle' });
  await post('/stage', { stage: 'after500' });
  await post('/stage', { stage: 'after1500' });
  await post('/done', {
    open500Ms: ${open500},
    scroll500StepsMs: [${step500}, ${step500 + 1}, ${step500 + 0.5}],
    open1500Ms: ${open1500},
    scroll1500StepsMs: [${step1500}, ${step1500 + 1.5}, ${step1500 + 0.5}],
  });
  await new Promise((r) => setTimeout(r, 5000));
})().catch((e) => { console.error(e); process.exit(1); });
`;
      fs.writeFileSync(binPath, code, { mode: 0o755 });
      return binPath;
    };

    const baseBin = makeFakeEngine('fake-webkit4', 120, 30, 420, 60);
    const candBin = makeFakeEngine('fake-chromium', 45, 7, 130, 8);
    const jsonOut = path.join(workDir, 'report.json');
    const mdOut = path.join(workDir, 'report.md');

    const res = spawnSync(
      process.execPath,
      [
        SCRIPT_PATH,
        '--display-backend',
        'inherit',
        '--runs',
        '2',
        '--scroll-steps',
        '4',
        '--target',
        `dom-engine:webkitgtk_4_1-standin=${baseBin}`,
        '--target',
        `dom-engine:chromium-żółw-standin=${candBin}`,
        '--baseline',
        'webkitgtk_4_1-standin',
        '--json-out',
        jsonOut,
        '--markdown-out',
        mdOut,
      ],
      { encoding: 'utf8', timeout: 30_000 },
    );

    assert.equal(res.status, 0, `expected exit 0, stderr=${res.stderr}`);
    const parsed = JSON.parse(fs.readFileSync(jsonOut, 'utf8'));
    assert.equal(parsed.schema, 'brulion-linux-webview-bench.v1');
    assert.equal(parsed.targets.length, 2);
    assert.equal(parsed.targets[0].isBaseline, true);
    assert.equal(parsed.targets[1].isBaseline, false);
    assert.ok(parsed.targets[1].deltasVsBaseline.scroll500P50.pctChange < -70);

    const md = fs.readFileSync(mdOut, 'utf8');
    assert.ok(md.includes('webkitgtk_4_1-standin'));
    assert.ok(md.includes('chromium-żółw-standin'));
    assert.ok(md.includes('*(baseline)*'));
  } finally {
    fs.rmSync(workDir, { recursive: true, force: true });
  }
});

test('docs/LINUX-WEBVIEW-EVALUATION.md covers Options A-D, sign-off matrix, and valid repo paths', () => {
  const docPath = path.join(ROOT, 'docs', 'LINUX-WEBVIEW-EVALUATION.md');
  assert.ok(fs.existsSync(docPath), 'docs/LINUX-WEBVIEW-EVALUATION.md must exist');
  const text = fs.readFileSync(docPath, 'utf8');

  for (const required of [
    'Option A: `tauri-runtime-cef`',
    'Option B: WebKitGTK 6.0 / GTK4',
    'Option C: Servo / Verso / Blitz',
    'Option D: Accelerate Parallel Native Linux GTK4',
    'Owner Sign-Off Decision Matrix',
    'scripts/bench-linux-webview.mjs',
    'ąćęłńóśźż',
  ]) {
    assert.ok(text.includes(required), `evaluation report must include ${JSON.stringify(required)}`);
  }

  // Every backticked concrete repository file/folder path cited in the report must exist.
  const prefixes = [
    'rust/',
    'src-tauri/',
    'src-wasm/',
    'web/',
    'plugins/',
    'blood/',
    'contracts/',
    'scripts/',
    'tests/',
    'docs/',
    'nix/',
    '.github/',
  ];
  const backtickMatches = text.matchAll(/`([^`\n]+)`/g);
  for (const match of backtickMatches) {
    const token = match[1].trim();
    if (
      token.includes(' ') ||
      token.includes('*') ||
      token.includes('<') ||
      token.includes('{') ||
      token === 'src-tauri-cef/'
    ) {
      continue;
    }
    if (!prefixes.some((p) => token.startsWith(p))) {
      continue;
    }
    const cleanRel = token.split(':')[0].split('#')[0].replace(/\/+$/, '');
    if (!cleanRel) {
      continue;
    }
    assert.ok(
      fs.existsSync(path.join(ROOT, cleanRel)),
      `docs/LINUX-WEBVIEW-EVALUATION.md references non-existent repository path: ${cleanRel}`,
    );
  }
});
