// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Turns the node:test JUnit report of the Android E2E lane into a Markdown job summary that
// names each failed step: `node tests/android/summary.mjs dist-android-e2e/report.xml`.

import { readFile } from 'node:fs/promises';

const file = process.argv[2] ?? 'dist-android-e2e/report.xml';
const xml = await readFile(file, 'utf8').catch(() => null);
if (xml === null) {
  console.log('### Android E2E\n\nNo test report: the tests did not run (see the job log).');
  process.exit(0);
}

const decodeOnce = (s) =>
  s
    .replaceAll('&quot;', '"')
    .replaceAll('&apos;', "'")
    .replaceAll('&lt;', '<')
    .replaceAll('&gt;', '>')
    .replaceAll('&amp;', '&');
// node:test escapes a failure message once more inside the attribute.
const decode = (s) => decodeOnce(decodeOnce(s));

const cases = [];
for (const m of xml.matchAll(/<testcase\b([^>]*?)(\/>|>([\s\S]*?)<\/testcase>)/g)) {
  const attrs = Object.fromEntries([...m[1].matchAll(/(\w+)="([^"]*)"/g)].map(([, k, v]) => [k, decode(v)]));
  const body = m[3] ?? '';
  const failure = /<failure\b[^>]*message="([^"]*)"/.exec(body);
  const skipped = /<skipped\b/.test(body);
  cases.push({
    name: attrs.name,
    time: Number(attrs.time ?? 0),
    status: failure ? 'failed' : skipped ? 'skipped' : 'passed',
    message: failure ? decode(failure[1]) : '',
  });
}

const failed = cases.filter((c) => c.status === 'failed');
const icon = { passed: '✅', failed: '❌', skipped: '⏭️' };
const lines = [
  `### Android E2E: ${failed.length ? `${failed.length} failed` : 'all passed'} (${cases.length} tests)`,
  '',
  '| | Step | Time |',
  '|---|---|---|',
  ...cases.map((c) => `| ${icon[c.status]} | ${c.name} | ${c.time.toFixed(1)} s |`),
];
if (failed.length) {
  lines.push('', '#### Failed steps', '');
  for (const c of failed) {
    lines.push(`- **${c.name}**: ${c.message.split('\n')[0].slice(0, 400)}`);
  }
  lines.push('', 'Screenshots and logcat: the `android-e2e-results` artifact.');
}
console.log(lines.join('\n'));
