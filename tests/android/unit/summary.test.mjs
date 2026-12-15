// SPDX-License-Identifier: AGPL-3.0-or-later

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../..');
const SUMMARY_SCRIPT = path.join(ROOT, 'tests/android/summary.mjs');

const SAMPLE_REPORT = `<?xml version="1.0" encoding="utf-8"?>
<testsuites>
\t<testcase name="first run: onboarding leads to a usable notebook" time="12.954419" classname="test"/>
\t<testcase name="the entry survives a force-stop and relaunch" time="3.480917" classname="test"/>
\t<!-- cold start: journal on screen 2889 ms after am start; WebView marks (ms after navigation start): script 240, runtime 242, interactive 365 -->
\t<testcase name="browsing Calendar months keeps scheduled alarms, and Bases &amp; Settings fit without overflow" time="5.327560" classname="test"/>
\t<testcase name="the index cache is written on background and used by the next cold start" time="15.204111" classname="test"/>
\t<!-- cold start (index cache absent): journal on screen 3120 ms after am start; index: 220 notes, 0 from the index cache, 220 parsed (cache absent; full-text index built later) in 185 ms; WebView marks (ms after navigation start): script 238, runtime 241, interactive 362 -->
\t<!-- cold start (index cache used): journal on screen 2410 ms after am start; index: 220 notes, 220 from the index cache, 0 parsed (cache used; full-text index from the cache) in 38 ms; WebView marks (ms after navigation start): script 232, runtime 235, interactive 351 -->
\t<!-- tests 4 -->
\t<!-- pass 4 -->
\t<!-- fail 0 -->
</testsuites>
`;

const FAILED_REPORT = `<?xml version="1.0" encoding="utf-8"?>
<testsuites>
\t<testcase name="the index cache is written on background and used by the next cold start" time="8.120000" classname="test" failure="expected cache used &amp;amp; 0 parsed">
\t\t<failure type="testCodeFailure" message="expected cache used &amp;amp; 0 parsed">trace</failure>
\t</testcase>
\t<!-- cold start (index cache absent): journal on screen 3400 ms after am start; index: 220 notes, 0 from the index cache, 220 parsed (cache absent; full-text index built later) in 210 ms; WebView marks (ms after navigation start): script 250, runtime 255, interactive 380 -->
</testsuites>
`;

const NO_COLD_START_REPORT = `<?xml version="1.0" encoding="utf-8"?>
<testsuites>
\t<testcase name="first run: onboarding leads to a usable notebook" time="12.954419" classname="test"/>
</testsuites>
`;

function runSummaryCli(xml) {
  const dir = mkdtempSync(path.join(os.tmpdir(), 'brulion-android-summary-'));
  try {
    const file = path.join(dir, 'report.xml');
    writeFileSync(file, xml, 'utf8');
    return execFileSync(process.execPath, [SUMMARY_SCRIPT, file], { encoding: 'utf8' });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('summary CLI includes Cold start table with absent and used index-cache starts', () => {
  const md = runSummaryCli(SAMPLE_REPORT);
  assert.match(md, /^### Android E2E: all passed \(4 tests\)/m);
  assert.match(md, /#### Cold start/);
  assert.match(
    md,
    /\| the entry survives a force-stop and relaunch \| 2889 ms \| – \| 240 \/ 242 \/ 365 ms \|/,
  );
  assert.match(
    md,
    /\| index cache absent \| 3120 ms \| 220 notes, 0 from the index cache, 220 parsed \(cache absent; full-text index built later\) in 185 ms \| 238 \/ 241 \/ 362 ms \|/,
  );
  assert.match(
    md,
    /\| index cache used \| 2410 ms \| 220 notes, 220 from the index cache, 0 parsed \(cache used; full-text index from the cache\) in 38 ms \| 232 \/ 235 \/ 351 ms \|/,
  );
});

test('summary CLI keeps cold-start diagnostics recorded before a step fails', () => {
  const md = runSummaryCli(FAILED_REPORT);
  assert.match(md, /^### Android E2E: 1 failed \(1 tests\)/m);
  assert.match(md, /#### Cold start/);
  assert.match(md, /\| index cache absent \| 3400 ms \|/);
  assert.match(md, /#### Failed steps/);
  assert.match(
    md,
    /- \*\*the index cache is written on background and used by the next cold start\*\*: expected cache used & 0 parsed/,
  );
});

test('summary CLI omits Cold start section when report has no cold-start diagnostics', () => {
  const md = runSummaryCli(NO_COLD_START_REPORT);
  assert.match(md, /^### Android E2E: all passed \(1 tests\)/m);
  assert.doesNotMatch(md, /#### Cold start/);
});

test('summary module exports parseJunitReport and renderSummary', async () => {
  const mod = await import('../summary.mjs');
  assert.equal(typeof mod.parseJunitReport, 'function');
  assert.equal(typeof mod.renderSummary, 'function');

  const parsed = mod.parseJunitReport(SAMPLE_REPORT);
  assert.equal(parsed.cases.length, 4);
  assert.equal(parsed.coldStarts.length, 3);
  assert.deepEqual(parsed.coldStarts[1], {
    label: 'index cache absent',
    journalMs: 3120,
    index: '220 notes, 0 from the index cache, 220 parsed (cache absent; full-text index built later) in 185 ms',
    marks: { boot: 238, runtime: 241, interactive: 362 },
  });
  assert.deepEqual(parsed.coldStarts[2], {
    label: 'index cache used',
    journalMs: 2410,
    index: '220 notes, 220 from the index cache, 0 parsed (cache used; full-text index from the cache) in 38 ms',
    marks: { boot: 232, runtime: 235, interactive: 351 },
  });
  assert.equal(mod.renderSummary(null), '### Android E2E\n\nNo test report: the tests did not run (see the job log).');
});
