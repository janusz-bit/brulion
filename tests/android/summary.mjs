// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Turns the node:test JUnit report of the Android E2E lane into a Markdown job summary that
// names each failed step and includes cold-start timings (with and without the index cache):
// `node tests/android/summary.mjs dist-android-e2e/report.xml`.

import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseColdStartDiagnostic } from './lib/index-cache.mjs';

const decodeOnce = (s) =>
  s
    .replaceAll('&quot;', '"')
    .replaceAll('&apos;', "'")
    .replaceAll('&lt;', '<')
    .replaceAll('&gt;', '>')
    .replaceAll('&amp;', '&');
// node:test escapes a failure message once more inside the attribute.
const decode = (s) => decodeOnce(decodeOnce(s));

const escapeCell = (s) => String(s ?? '').replaceAll('|', '\\|');

/** Parses a `node:test` JUnit XML report into test cases and cold-start timing diagnostics. */
export function parseJunitReport(xml) {
  const cases = [];
  const coldStarts = [];
  let lastCaseName = '';

  const tokenRe = /<testcase\b([^>]*?)(\/>|>([\s\S]*?)<\/testcase>)|<!--([\s\S]*?)-->/g;
  for (const m of xml.matchAll(tokenRe)) {
    if (m[4] !== undefined) {
      const parsed = parseColdStartDiagnostic(decodeOnce(m[4]), lastCaseName || 'cold start');
      if (parsed) coldStarts.push(parsed);
      continue;
    }
    const attrs = Object.fromEntries(
      [...m[1].matchAll(/(\w+)="([^"]*)"/g)].map(([, k, v]) => [k, decode(v)]),
    );
    const body = m[3] ?? '';
    const failure = /<failure\b[^>]*message="([^"]*)"/.exec(body);
    const skipped = /<skipped\b/.test(body);
    lastCaseName = attrs.name ?? '';
    cases.push({
      name: lastCaseName,
      time: Number(attrs.time ?? 0),
      status: failure ? 'failed' : skipped ? 'skipped' : 'passed',
      message: failure ? decode(failure[1]) : '',
    });
  }

  return { cases, coldStarts };
}

/** Renders the Markdown summary for a JUnit XML string (or `null` when no report exists). */
export function renderSummary(xml) {
  if (xml === null) {
    return '### Android E2E\n\nNo test report: the tests did not run (see the job log).';
  }
  const { cases, coldStarts } = parseJunitReport(xml);
  const failed = cases.filter((c) => c.status === 'failed');
  const icon = { passed: '✅', failed: '❌', skipped: '⏭️' };
  const lines = [
    `### Android E2E: ${failed.length ? `${failed.length} failed` : 'all passed'} (${cases.length} tests)`,
    '',
    '| | Step | Time |',
    '|---|---|---|',
    ...cases.map((c) => `| ${icon[c.status]} | ${escapeCell(c.name)} | ${c.time.toFixed(1)} s |`),
  ];
  if (coldStarts.length) {
    lines.push(
      '',
      '#### Cold start',
      '',
      '| Start | Journal on screen | Index | WebView (script / runtime / interactive) |',
      '|---|---|---|---|',
      ...coldStarts.map(
        (s) =>
          `| ${escapeCell(s.label)} | ${s.journalMs} ms | ${escapeCell(s.index || '–')} | ` +
          `${s.marks.boot} / ${s.marks.runtime} / ${s.marks.interactive} ms |`,
      ),
    );
  }
  if (failed.length) {
    lines.push('', '#### Failed steps', '');
    for (const c of failed) {
      lines.push(`- **${c.name}**: ${c.message.split('\n')[0].slice(0, 400)}`);
    }
    lines.push('', 'Screenshots and logcat: the `android-e2e-results` artifact.');
  }
  return lines.join('\n');
}

const isMain = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const file = process.argv[2] ?? 'dist-android-e2e/report.xml';
  const xml = await readFile(file, 'utf8').catch(() => null);
  console.log(renderSummary(xml));
}
