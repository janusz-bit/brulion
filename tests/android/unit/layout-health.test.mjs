// SPDX-License-Identifier: MIT
//
// Unit tests for the Node side of the layout-health probe (`tests/android/lib/layout-health.mjs`):
// the reviewed allow-list (validation, matching, stale entries), the tracker the sweeps share,
// `evaluateCoverage`'s `layout` section and its gate, the Android helpers that call the page's
// probe, and `--check-coverage` on a report with an unexcused finding or a stale entry.

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  applyLayoutIssues,
  classifyLayoutFindings,
  createLayoutTracker,
  formatFinding,
  loadLayoutAllowList,
  staleAllowEntries,
  validateLayoutAllowList,
} from '../lib/layout-health.mjs';
import {
  evaluateCoverage,
  evaluatePopupHealth,
  layoutGateFailures,
  loadSurfaceManifest,
  renderCoverageReportMarkdown,
} from '../lib/mobile-qa.mjs';
import { inspectPopupHealth, inspectScreenHealth } from '../lib/sweep.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../..');
const CLIS = [
  ['mobile', path.join(ROOT, 'scripts/mobile-qa-sweep.mjs')],
  ['desktop', path.join(ROOT, 'scripts/desktop-qa-sweep.mjs')],
];

const manifest = await loadSurfaceManifest();

const REASON =
  'A parent bullet beside its fold arrow is 28×44: every level stays 44 px high and a wider gutter would push each outline level right.';
const RULE = "DESIGN.md Do's and Don'ts: touch targets ≥ 44 px";

function entry(overrides = {}) {
  return {
    kind: 'target-size',
    platform: 'android',
    surface: 'destinations/journal',
    objectName: 'block-bullet-*',
    max: 2,
    theme: 'any',
    rule: RULE,
    reason: REASON,
    since: '2026-12-21',
    ...overrides,
  };
}

const list = (...entries) => ({ version: 1, entries });

function finding(overrides = {}) {
  return {
    kind: 'target-size',
    rule: RULE,
    objectName: 'block-bullet-b1',
    role: 'button',
    text: 'Punkt',
    theme: 'dark',
    language: 'pl',
    detail: { width: 28, height: 44, min: 44 },
    ...overrides,
  };
}

test('the committed allow-list validates against the committed manifest', async () => {
  const committed = await loadLayoutAllowList();
  validateLayoutAllowList(committed, manifest);
});

test('a valid entry passes validation', () => {
  assert.doesNotThrow(() => validateLayoutAllowList(list(entry()), manifest));
  assert.doesNotThrow(() => validateLayoutAllowList(list(), manifest));
  assert.doesNotThrow(() =>
    validateLayoutAllowList(list(entry({ surface: '*', objectName: 'rail-*' })), manifest),
  );
  assert.doesNotThrow(() =>
    validateLayoutAllowList(list(entry({ surface: 'matrix/journal', theme: 'light' })), manifest),
  );
  assert.doesNotThrow(() =>
    validateLayoutAllowList(
      list(
        entry({
          kind: 'placeholder',
          objectName: undefined,
          text: 'Zamieniono {count} wystąpień',
          rule: 'docs/UI-COPY.md: every {placeholder} is filled before the text is shown',
        }),
      ),
      manifest,
    ),
  );
});

test('validation throws on each malformed entry', () => {
  const bad = (overrides, pattern) =>
    assert.throws(() => validateLayoutAllowList(list(entry(overrides)), manifest), pattern);

  bad({ kind: 'colour' }, /kind "colour"/);
  bad({ platform: 'ios' }, /platform "ios"/);
  bad({ surface: 'destinations/nope' }, /surface "destinations\/nope"/);
  bad({ surface: 'matrix/nope' }, /surface "matrix\/nope"/);
  bad({ surface: 'journal' }, /surface "journal"/);
  bad({ objectName: undefined }, /exactly one of/);
  bad({ text: 'Punkt' }, /exactly one of/);
  bad({ surface: '*', objectName: '*' }, /excuse everything/);
  bad({ max: 0 }, /"max"/);
  bad({ max: 1.5 }, /"max"/);
  bad({ max: undefined }, /"max"/);
  bad({ theme: 'sepia' }, /theme "sepia"/);
  bad({ reason: 'za krótko' }, /"reason"/);
  bad({ reason: undefined }, /"reason"/);
  bad({ rule: 'a rule of my own' }, /"rule" must name the DESIGN.md rule/);
  bad({ rule: 'docs/UI-COPY.md: copy' }, /"rule" must name the DESIGN.md rule/);
  assert.throws(() => validateLayoutAllowList(null, manifest), /expected/);
  assert.throws(() => validateLayoutAllowList({ version: 2, entries: [] }, manifest), /expected/);
  assert.throws(() => validateLayoutAllowList({ version: 1 }, manifest), /expected/);
});

test('validation refuses two entries that give the same reason', () => {
  assert.throws(
    () => validateLayoutAllowList(list(entry(), entry({ objectName: 'other-*' })), manifest),
    /repeats the "reason"/,
  );
  assert.doesNotThrow(() =>
    validateLayoutAllowList(
      list(entry(), entry({ objectName: 'other-*', reason: `${REASON} (a second, distinct case)` })),
      manifest,
    ),
  );
});

test('an entry allows at most max findings in one read; the next one is new', () => {
  const found = [1, 2, 3].map((i) => finding({ objectName: `block-bullet-b${i}` }));
  const { newFindings, allowed, used } = classifyLayoutFindings(
    found,
    { platform: 'android', surface: 'destinations/journal' },
    list(entry({ max: 2 })),
  );
  assert.equal(allowed.length, 2);
  assert.deepEqual(newFindings.map((f) => f.objectName), ['block-bullet-b3']);
  assert.deepEqual(used, [0]);
});

test('an entry matches on kind, platform, surface, theme and its pattern, and on nothing else', () => {
  const ctx = { platform: 'android', surface: 'destinations/journal' };
  const allowedBy = (e, f = finding(), c = ctx) =>
    classifyLayoutFindings([f], c, list(e)).allowed.length === 1;

  assert.equal(allowedBy(entry()), true);
  assert.equal(allowedBy(entry(), finding({ kind: 'contrast' })), false);
  assert.equal(allowedBy(entry({ platform: 'desktop' })), false, 'a desktop entry does not excuse Android');
  assert.equal(allowedBy(entry({ platform: 'any' })), true);
  assert.equal(allowedBy(entry(), finding(), { platform: 'android', surface: 'destinations/tasks' }), false);
  assert.equal(allowedBy(entry({ surface: '*' }), finding(), { platform: 'android', surface: 'matrix/tasks' }), true);
  assert.equal(allowedBy(entry({ theme: 'light' }), finding({ theme: 'dark' })), false);
  assert.equal(allowedBy(entry({ theme: 'light' }), finding({ theme: 'light' })), true);
  assert.equal(allowedBy(entry({ theme: 'any' }), finding({ theme: '' })), true);
  assert.equal(allowedBy(entry({ objectName: 'block-bullet-b1' })), true);
  assert.equal(allowedBy(entry({ objectName: 'block-bullet-b2' })), false, 'an exact name is exact');
  assert.equal(allowedBy(entry({ objectName: '*-bullet-*' })), true);
  assert.equal(allowedBy(entry({ objectName: 'block.bullet.*' })), false, 'a dot is a dot, not any character');
});

test('text patterns match exactly, in NFC: "Zażółć" decomposed is "Zażółć"', () => {
  const ctx = { platform: 'desktop', surface: 'destinations/journal' };
  const textEntry = entry({ platform: 'desktop', objectName: undefined, text: 'Zażółć gęślą jaźń' });
  const decomposed = 'Zażółć gęślą jaźń'.normalize('NFD');
  assert.notEqual(decomposed, 'Zażółć gęślą jaźń');
  assert.equal(
    classifyLayoutFindings([finding({ objectName: '', text: decomposed })], ctx, list(textEntry)).allowed.length,
    1,
  );
  assert.equal(
    classifyLayoutFindings([finding({ objectName: '', text: 'Zażółć' })], ctx, list(textEntry)).allowed.length,
    0,
    'a prefix is not the text',
  );
});

test('stale entries are reported on a full run only, and only for the platform that ran', () => {
  const all = list(
    entry(),
    entry({ platform: 'desktop', objectName: 'rail-*', reason: `${REASON} Desktop's rail.` }),
    entry({ platform: 'any', objectName: 'any-*', reason: `${REASON} Both platforms.` }),
  );
  const full = staleAllowEntries(all, [0], { platform: 'android', fullRun: true });
  assert.deepEqual(full.map((e) => e.index), [2], 'the desktop entry is not judged on Android');
  assert.equal(full[0].pattern, 'any-*');
  assert.deepEqual(staleAllowEntries(all, [], { platform: 'android', fullRun: false }), []);
  assert.deepEqual(staleAllowEntries(all, [0, 2], { platform: 'android', fullRun: true }), []);
  assert.deepEqual(
    staleAllowEntries(all, [], { platform: 'desktop', fullRun: true }).map((e) => e.index),
    [0 + 1, 2],
  );
});

test('an optional entry is never stale, and "optional" must be a boolean', () => {
  const all = list(entry(), entry({ optional: true, objectName: 'alarm-*', reason: `${REASON} Only while an alarm is pending.` }));
  assert.doesNotThrow(() => validateLayoutAllowList(all, manifest));
  assert.deepEqual(
    staleAllowEntries(all, [], { platform: 'android', fullRun: true }).map((e) => e.index),
    [0],
  );
  assert.throws(() => validateLayoutAllowList(list(entry({ optional: 'yes' })), manifest), /"optional"/);
});

test('formatFinding says what, where and by which rule it is broken', () => {
  assert.equal(
    formatFinding({
      kind: 'contrast',
      objectName: 'faded',
      text: 'Zażółć',
      theme: 'light',
      language: 'pl',
      detail: { ratio: 2.32, threshold: 4.5, large: false, fg: '170 170 170', bg: '255 255 255' },
    }),
    'layout contrast: faded "Zażółć" 2.32:1 < 4.5:1, text 170 170 170 on 255 255 255 [light/pl]',
  );
  assert.match(formatFinding(finding()), /layout target-size: block-bullet-b1 "Punkt" 28×44 px < 44 px \[dark\/pl\]/);
  assert.match(
    formatFinding({ kind: 'hover-only', objectName: 'x', text: '', detail: { hiddenBy: 'opacity', revealedBy: '.row:hover .act' } }),
    /hidden by opacity until \.row:hover \.act/,
  );
  assert.match(
    formatFinding({ kind: 'placeholder', objectName: '', text: 'Usuń {name}', detail: { placeholder: 'name', in: 'aria-label' } }),
    /unresolved \{name\} in aria-label/,
  );
  assert.match(
    formatFinding({ kind: 'focus-lost', objectName: 'open-btn', text: 'open-btn', detail: { overlay: 'palette', opener: 'open-btn', openerConnected: false } }),
    /focus did not return to open-btn after palette closed \(opener removed\)/,
  );
});

test('the tracker returns issues for new findings only and keeps what it excused', () => {
  const tracker = createLayoutTracker({
    list: list(entry({ max: 1 })),
    platform: 'android',
    fullRun: true,
  });
  const health = {
    findings: [finding({ objectName: 'block-bullet-b1' }), finding({ objectName: 'block-bullet-b2' }), finding({ kind: 'contrast', objectName: 'faded', detail: { ratio: 2, threshold: 4.5, fg: 'a', bg: 'b' } })],
  };
  const issues = tracker.read('destinations/journal', health);
  assert.equal(issues.length, 2);
  assert.match(issues[0], /block-bullet-b2/);
  assert.match(issues[1], /layout contrast: faded/);
  const report = tracker.report();
  assert.equal(report.findings.length, 3);
  assert.equal(report.newFindings.length, 2);
  assert.equal(report.allowed.length, 1);
  assert.equal(report.allowed[0].surface, 'destinations/journal');
  assert.deepEqual(report.staleAllowEntries, []);
});

test('the tracker reports an allow entry nothing matched, on a full run', () => {
  const full = createLayoutTracker({ list: list(entry()), platform: 'android', fullRun: true });
  full.read('destinations/journal', { findings: [] });
  assert.equal(full.report().staleAllowEntries.length, 1);
  const partial = createLayoutTracker({ list: list(entry()), platform: 'android', fullRun: false });
  partial.read('destinations/journal', { findings: [] });
  assert.deepEqual(partial.report().staleAllowEntries, []);
});

test('a target read partly out of view is no finding and is named in the report', async () => {
  const tracker = createLayoutTracker({ list: list(), platform: 'android', fullRun: false });
  const health = {
    findings: [],
    checks: {
      targets: {
        scanned: 9,
        truncated: false,
        byArea: [{ objectName: 'x', text: 'Żółw' }],
        cut: [{ objectName: 'intro-accent-red', text: 'Czerwień | ąćę' }],
      },
    },
  };
  assert.deepEqual(tracker.read('overlays/intro', health), []);
  assert.deepEqual(tracker.read('overlays/intro', health), [], 'the same reading again');
  assert.deepEqual(tracker.read('overlays/other', health, { kinds: ['focus-lost'] }), []);
  const layout = tracker.report();
  assert.deepEqual(layout.newFindings, []);
  assert.deepEqual(layout.unjudgedTargets, [
    { surface: 'overlays/intro', objectName: 'intro-accent-red', text: 'Czerwień | ąćę' },
  ]);
  const report = evaluateCoverage(manifest, {}, { layout });
  const markdown = renderCoverageReportMarkdown(report);
  assert.match(markdown, /### Touch targets not judged: read partly out of view \(1\)\n\n- `overlays\/intro`: intro-accent-red\n/);
  assert.doesNotMatch(
    renderCoverageReportMarkdown(evaluateCoverage(manifest, {}, { layout: { ...layout, unjudgedTargets: [] } })),
    /not judged/,
  );
});

test('a focus loss is counted once, however many reads carry it; a kinds filter limits a read', () => {
  const tracker = createLayoutTracker({ list: list(), platform: 'desktop', fullRun: false });
  const lost = {
    kind: 'focus-lost',
    seq: 1,
    objectName: 'open-btn',
    text: 'open-btn',
    theme: 'dark',
    language: 'pl',
    detail: { overlay: 'palette', opener: 'open-btn', openerConnected: true },
  };
  const contrast = finding({ kind: 'contrast', detail: { ratio: 2, threshold: 4.5, fg: 'a', bg: 'b' } });
  assert.equal(tracker.read('overlays/palette', { findings: [lost] }, { kinds: ['focus-lost'] }).length, 1);
  assert.equal(tracker.lastSeq, 1);
  assert.equal(tracker.read('destinations/tasks', { findings: [lost] }).length, 0, 'seen already');
  assert.equal(tracker.read('destinations/tasks', { findings: [contrast] }, { kinds: ['focus-lost'] }).length, 0);
  assert.equal(tracker.read('destinations/tasks', { findings: [contrast] }).length, 1);
  assert.equal(tracker.read('destinations/tasks', null).length, 0);
});

test('a baseline hides the focus findings a long-lived page already held', () => {
  const tracker = createLayoutTracker({ list: list(), platform: 'desktop', fullRun: false });
  const old = { kind: 'focus-lost', seq: 6, objectName: 'open-btn', text: 'x', theme: 'dark', language: 'pl', detail: { overlay: 'dialog', opener: 'open-btn', openerConnected: true } };
  tracker.baseline({ findings: [old] });
  assert.equal(tracker.lastSeq, 6);
  assert.equal(tracker.read('destinations/journal', { findings: [old] }).length, 0);
  assert.equal(tracker.read('menus/x', { findings: [{ ...old, seq: 7 }] }).length, 1);
  tracker.baseline(null);
});

test('a build without the probe is a finding of its own, never a pass', () => {
  const tracker = createLayoutTracker({ list: list(), platform: 'android', fullRun: false });
  const issues = tracker.read('destinations/journal', { probeMissing: true });
  assert.equal(issues.length, 1);
  assert.match(issues[0], /layout probe missing/);
  assert.equal(tracker.report().newFindings.length, 1);
  tracker.read('destinations/journal', { probeMissing: true });
  assert.equal(tracker.report().newFindings.length, 1, 'once per surface');
});

test('a target check cut at its time budget is a finding of its own, never a pass', () => {
  const tracker = createLayoutTracker({ list: list(), platform: 'android', fullRun: false });
  const cut = { findings: [], checks: { targets: { scanned: 25, truncated: true } } };
  assert.match(tracker.read('destinations/journal', cut)[0], /cut after 25 controls/);
  tracker.read('destinations/journal', cut);
  assert.deepEqual(
    tracker.report().newFindings.map((f) => [f.kind, f.surface]),
    [['probe-cut', 'destinations/journal']],
    'once per surface',
  );
  const whole = { findings: [], checks: { targets: { scanned: 40, truncated: false } } };
  assert.deepEqual(tracker.read('destinations/tasks', whole), []);
});

test('applyLayoutIssues turns a PASS of the surface into a BUG and records the anomaly', () => {
  const results = [{ bucket: 'overlays', id: 'palette', status: 'PASS', note: 'OK' }];
  const anomalies = [];
  applyLayoutIssues(results, anomalies, 'overlays', 'palette', []);
  assert.equal(results[0].status, 'PASS');
  applyLayoutIssues(results, anomalies, 'overlays', 'palette', ['layout focus-lost: x']);
  assert.equal(results[0].status, 'BUG');
  assert.equal(results[0].note, 'layout focus-lost: x');
  assert.deepEqual(anomalies, [{ where: 'overlays/palette', message: 'layout focus-lost: x' }]);
  applyLayoutIssues(results, anomalies, 'overlays', 'palette', ['second']);
  assert.equal(results[0].note, 'layout focus-lost: x | second');
  applyLayoutIssues(results, anomalies, 'overlays', 'switcher', ['third']);
  assert.deepEqual(results.at(-1), { bucket: 'overlays', id: 'switcher', status: 'BUG', note: 'third' });
});

test('evaluateCoverage keeps the layout report, and the markdown shows it', () => {
  const tracker = createLayoutTracker({ list: list(entry({ max: 1 })), platform: 'android', fullRun: true });
  tracker.read('destinations/journal', { findings: [finding({ objectName: 'block-bullet-b1' }), finding({ objectName: 'block-bullet-b2' })] });
  const report = evaluateCoverage(manifest, { destinations: ['journal'] }, { platform: 'android', layout: tracker.report() });
  assert.equal(report.layout.findings.length, 2);
  assert.equal(report.layout.newFindings.length, 1);
  assert.equal(report.layout.allowed.length, 1);
  const md = renderCoverageReportMarkdown(report);
  assert.match(md, /## Layout findings \(DESIGN\.md\)/);
  assert.match(md, /2 finding\(s\): 1 new, 1 allowed by `tests\/android\/layout-health-allow\.json`, 0 stale/);
  assert.match(md, /\| `destinations\/journal` \| target-size \| \*\*NEW\*\* \| block-bullet-b2 \|/);
  assert.match(md, /\| `destinations\/journal` \| target-size \| allowed \| block-bullet-b1 \|/);

  const plain = evaluateCoverage(manifest, null, {});
  assert.deepEqual(plain.layout, { findings: [], newFindings: [], allowed: [], staleAllowEntries: [] });
  assert.match(renderCoverageReportMarkdown(plain), /0 finding\(s\): 0 new, 0 allowed/);
});

test('layoutGateFailures fails on a new finding and on a stale entry, and on nothing else', () => {
  assert.deepEqual(layoutGateFailures({}), []);
  assert.deepEqual(layoutGateFailures({ layout: { newFindings: [], staleAllowEntries: [] } }), []);
  assert.match(
    layoutGateFailures({ layout: { newFindings: [{}, {}], staleAllowEntries: [] } })[0],
    /2 new layout finding\(s\)/,
  );
  assert.match(
    layoutGateFailures({ layout: { newFindings: [], staleAllowEntries: [{}] } })[0],
    /1 stale layout allow-list entry/,
  );
  assert.equal(
    layoutGateFailures({ layout: { newFindings: [{}], staleAllowEntries: [{}, {}] } }).length,
    2,
  );
});

test('--check-coverage fails on an unexcused finding and on a stale entry, in both CLIs', async () => {
  const tmp = await mkdtemp(path.join(os.tmpdir(), 'brulion-layout-gate-'));
  try {
    const clean = evaluateCoverage(manifest, {}, {});
    const withFinding = {
      ...clean,
      layout: { findings: [finding()], newFindings: [finding()], allowed: [], staleAllowEntries: [] },
    };
    const withStale = {
      ...clean,
      layout: {
        findings: [],
        newFindings: [],
        allowed: [],
        staleAllowEntries: [{ index: 0, kind: 'target-size', surface: 'destinations/journal', pattern: 'x', reason: REASON }],
      },
    };
    for (const [name, cli] of CLIS) {
      const run = (report, file) => {
        const target = path.join(tmp, `${name}-${file}.json`);
        return writeFile(target, JSON.stringify(report)).then(() =>
          execFileSync(process.execPath, [cli, '--check-coverage', target], { encoding: 'utf8', stdio: 'pipe' }),
        );
      };
      await run(clean, 'clean');
      await assert.rejects(run(withFinding, 'finding'), (err) => /new layout finding/.test(err.stderr));
      await assert.rejects(run(withStale, 'stale'), (err) => /stale layout allow-list entry/.test(err.stderr));
    }
  } finally {
    await rm(tmp, { recursive: true, force: true });
  }
});

// --- the page-side calls the Android sweep makes -------------------------------------------------

/** An `app` whose `evaluate` runs the function here, against a stub window. */
function fakeApp(probe) {
  return {
    async evaluate(fn, ...args) {
      const previous = globalThis.window;
      globalThis.window = { innerWidth: 412, __BRULION_QA_COVERAGE__: probe ? { layoutProbe: async () => probe } : {} };
      try {
        return await fn(...args);
      } finally {
        globalThis.window = previous;
      }
    },
  };
}

test('inspectScreenHealth reads the app’s probe, starts the focus watch, and adds innerWidth', async () => {
  let started = 0;
  const health = await inspectScreenHealth(
    fakeApp({
      startFocusTracking: () => {
        started += 1;
      },
      collectLayoutHealth: () => ({ scrollWidth: 412, clientWidth: 412, overflow: false, findings: [finding()] }),
    }),
  );
  assert.equal(started, 1);
  assert.equal(health.innerWidth, 412);
  assert.equal(health.findings.length, 1);
});

test('inspectScreenHealth says probeMissing when the build has no probe', async () => {
  assert.deepEqual(await inspectScreenHealth(fakeApp(null)), { probeMissing: true, innerWidth: 412 });
});

test('inspectPopupHealth judges what the probe measured, including fixed chrome and clipping ancestors', async () => {
  const popup = {
    objectName: 'zoom-menu',
    placement: null,
    rect: { left: 100, top: 700, right: 300, bottom: 820, width: 200, height: 120 },
    viewport: { width: 412, height: 915 },
    items: [{ objectName: 'zoom-100', text: '100%', visible: true, enabled: true, onScreen: true, obscured: false }],
    coveredBy: ['mobile-pill'],
    clippedByAncestors: ['pdfv-toolbar:bottom'],
  };
  const res = await inspectPopupHealth(fakeApp({ inspectPopup: () => popup }), '[data-testid="zoom-menu"]', { id: 'pdf-zoom-menu' });
  assert.equal(res.ok, false);
  assert.deepEqual(res.coveredBy, ['mobile-pill']);
  assert.ok(res.issues.some((i) => /covered by fixed chrome \(mobile-pill\)/.test(i)));
  assert.ok(res.issues.some((i) => /clipped by an ancestor \(pdfv-toolbar:bottom\)/.test(i)));

  const clean = await inspectPopupHealth(
    fakeApp({ inspectPopup: () => ({ ...popup, coveredBy: [], clippedByAncestors: [] }) }),
    '[data-testid="zoom-menu"]',
  );
  assert.equal(clean.ok, true);

  const missing = await inspectPopupHealth(fakeApp({ inspectPopup: () => null }), '[data-testid="gone"]', { id: 'gone' });
  assert.equal(missing.ok, false);

  const noProbe = await inspectPopupHealth(fakeApp(null), '[data-testid="x"]', { id: 'x' });
  assert.equal(noProbe.ok, false);
  assert.match(noProbe.issues[0], /no layout probe/);
});

test('evaluatePopupHealth reports covered and clipped popups even inside the viewport', () => {
  const base = {
    objectName: 'menu',
    rect: { left: 10, top: 10, right: 200, bottom: 100 },
    viewport: { width: 412, height: 915 },
    items: [{ objectName: 'a', visible: true, enabled: true, onScreen: true, obscured: false }],
  };
  assert.equal(evaluatePopupHealth(base).ok, true);
  assert.equal(evaluatePopupHealth({ ...base, coveredBy: ['status-bar'] }).ok, false);
  assert.equal(evaluatePopupHealth({ ...base, clippedByAncestors: ['toolbar:right'] }).ok, false);
});
