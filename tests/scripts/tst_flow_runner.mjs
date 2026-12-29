// SPDX-License-Identifier: MIT
//
// Node 22 fail-first unit tests for the declarative `flow-spec.v1` validator, universal invariant
// gates, coverage reporter, worker resolution, and committed `tests/web/flows/*.flow.json` corpus.
// Zero Playwright or browser build required.

import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import { encodePng } from '../desktop/lib/png.mjs';
import { parseFlowRunnerArgs } from '../web/flow-runner.mjs';
import {
  FAKE_AGENT_ERROR_MESSAGE,
  FAKE_AGENT_PLAN_STEPS,
  FAKE_AGENT_QUESTION_CARD,
  FAKE_AGENT_UNITS_NEW,
  classifyFakeAgentPrompt,
} from '../../scripts/ux-bench/fake-agent.mjs?lib=1';
import {
  FrameRingBuffer,
  buildFrameKey,
  compareCapturedFrames,
  diffPngBuffers,
  formatFrameOverlayLabel,
  parseFramesMode,
  renderFilmstripHtml,
  writeFilmstripReport,
} from '../web/lib/flow-filmstrip.mjs';

import {
  DEFAULT_FLOW_FIXED_NOW_MS,
  FLOW_FIXTURE_IDS,
  buildFlowSnapshot,
} from '../web/lib/flow-fixtures.mjs';
import { loadLayoutAllowList } from '../android/lib/layout-health.mjs';
import { loadSurfaceManifest, verifyPairwiseCoverage } from '../android/lib/mobile-qa.mjs';

import {
  FLOW_ACTIONS,
  FLOW_SPEC_SCHEMA_VERSION,
  VALID_DENSITIES,
  VALID_EDITOR_MODES,
  VALID_FLOW_DOMAINS,
  VALID_LANGUAGES,
  VALID_THEMES,
  VALID_VIEWPORTS,
  applyAppearanceToSnapshotJson,
  collectFlowSpecErrors,
  loadAndValidateFlowSpecs,
  parseViewport,
  validateFlowSpec,
} from '../web/lib/flow-spec.mjs';

import {
  BROWSER_UNSUPPORTED_DESTINATIONS,
  BROWSER_UNSUPPORTED_SETTINGS_SECTIONS,
  evaluateJsErrorsGate,
  evaluateLatencyGate,
  evaluateLayoutHealthGate,
  evaluateStepGates,
  evaluateTextLeaksGate,
  evaluateVaultFileGate,
  findTextLeaks,
  percentile,
  resolveFlowRunnerWorkers,
  summarizeBrowserCoverage,
  summarizeTimings,
} from '../web/lib/flow-gates.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, '../..');
const FLOWS_DIR = path.join(ROOT, 'tests/web/flows');

const manifest = await loadSurfaceManifest();
const allowList = await loadLayoutAllowList();
const validDestinations = new Set(manifest.destinations.map((d) => d.id));
const validSettingsSections = new Set(manifest.settingsSections.map((s) => s.id));
const validFixtures = new Set(FLOW_FIXTURE_IDS);
const validationOpts = {
  validDestinations,
  validSettingsSections,
  validFixtures,
  validDomains: new Set(VALID_FLOW_DOMAINS),
};

function makeValidFlow(overrides = {}) {
  return {
    schema: FLOW_SPEC_SCHEMA_VERSION,
    id: 'sample-valid-flow-pl',
    domain: 'planning',
    fixture: 'qa-vault-pl',
    clockUtcMs: DEFAULT_FLOW_FIXED_NOW_MS,
    viewport: '1280x800',
    appearance: {
      theme: 'dark',
      language: 'pl',
      density: 'comfortable',
      borderlessSheet: true,
      editorMode: 'outliner',
      vimMode: false,
    },
    budgets: { maxStepMs: 500, maxLongTaskMs: 150 },
    steps: [
      { action: 'navigate', to: 'tasks' },
      { action: 'assertVisible', objectName: 'tasks-view' },
      { action: 'type', objectName: 'tasks-filter-search', text: 'żółty' },
      { action: 'assertVaultFile', path: 'journals/2026-12-22.md', contains: 'zażółć gęślą jaźń' },
      { action: 'captureFrame', label: 'tasks-filtered' },
    ],
    ...overrides,
  };
}

function makeCleanHealth(overrides = {}) {
  return {
    scrollWidth: 1280,
    clientWidth: 1280,
    overflow: false,
    overflowing: [],
    renderError: null,
    bodyLength: 420,
    popups: [],
    clippedPopups: [],
    findings: [],
    thresholds: {
      textContrast: 4.5,
      largeTextContrast: 3,
      touchTargetPx: 44,
      touchTargetSource: 'token',
    },
    checks: {
      contrast: { scanned: 20, unmeasured: 0, unmeasuredReasons: {}, truncated: false },
      targets: { skipped: 'not phone shell' },
      hoverOnly: { skipped: 'hover device' },
      placeholders: { scanned: 20 },
      focusReturn: { tracked: 0, lost: 0, ignored: 0 },
    },
    probeMs: 3.4,
    ...overrides,
  };
}

// ---- Validator tests ---------------------------------------------------------------------------

test('validateFlowSpec accepts a well-formed flow-spec.v1 spec and preserves Polish diacritics', () => {
  const flow = makeValidFlow();
  const validated = validateFlowSpec(flow, { source: 'inline.flow.json', ...validationOpts });
  assert.equal(validated.id, 'sample-valid-flow-pl');
  assert.equal(validated.steps.length, 5);
  assert.ok(FLOW_ACTIONS.includes('assertVaultFile'));
  assert.deepEqual(VALID_THEMES, ['dark', 'light']);
  assert.deepEqual(VALID_LANGUAGES, ['pl', 'en', 'de']);
  assert.ok(VALID_DENSITIES.includes('comfortable') && VALID_DENSITIES.includes('compact'));
  assert.deepEqual(VALID_EDITOR_MODES, ['outliner', 'source']);
  assert.ok(VALID_VIEWPORTS.includes('1280x800') && VALID_VIEWPORTS.includes('360x800'));
});

test('validateFlowSpec rejects malformed specs, unknown actions, extra fields, bad enums, missing fixtures, and invalid budgets', () => {
  const cases = [
    ['non-object root', null, /expected a JSON object/i],
    ['wrong schema version', makeValidFlow({ schema: 2 }), /schema.*expected 1/i],
    ['missing id', makeValidFlow({ id: '' }), /id/i],
    ['unsafe id chars', makeValidFlow({ id: '../evil flow' }), /id/i],
    ['unknown top-level key', { ...makeValidFlow(), extraKey: true }, /extraKey.*unexpected/i],
    ['unknown domain', makeValidFlow({ domain: 'telepathy' }), /domain.*telepathy/i],
    ['unknown fixture', makeValidFlow({ fixture: 'no-such-vault' }), /fixture.*no-such-vault/i],
    ['invalid clockUtcMs', makeValidFlow({ clockUtcMs: '2026-12-22' }), /clockUtcMs/i],
    ['invalid viewport', makeValidFlow({ viewport: '999x123' }), /viewport.*999x123/i],
    ['invalid theme', makeValidFlow({ appearance: { theme: 'sepia' } }), /appearance\.theme/i],
    ['invalid language', makeValidFlow({ appearance: { language: 'fr' } }), /appearance\.language/i],
    ['invalid density', makeValidFlow({ appearance: { density: 'microscopic' } }), /appearance\.density/i],
    ['invalid editorMode', makeValidFlow({ appearance: { editorMode: 'wysiwyg' } }), /appearance\.editorMode/i],
    ['non-boolean borderlessSheet', makeValidFlow({ appearance: { borderlessSheet: 'yes' } }), /borderlessSheet/i],
    ['extra appearance key', makeValidFlow({ appearance: { theme: 'dark', sparkle: true } }), /sparkle.*unexpected/i],
    ['non-positive maxStepMs', makeValidFlow({ budgets: { maxStepMs: 0 } }), /maxStepMs/i],
    ['negative maxLongTaskMs', makeValidFlow({ budgets: { maxLongTaskMs: -5 } }), /maxLongTaskMs/i],
    ['extra budget key', makeValidFlow({ budgets: { maxStepMs: 500, maxGpuMs: 10 } }), /maxGpuMs.*unexpected/i],
    ['empty steps', makeValidFlow({ steps: [] }), /steps.*non-empty/i],
    ['unknown action', makeValidFlow({ steps: [{ action: 'evalJs', code: 'alert(1)' }] }), /unknown action.*evalJs/i],
    ['unknown destination in navigate', makeValidFlow({ steps: [{ action: 'navigate', to: 'mars' }] }), /unknown destination.*mars/i],
    ['unknown section in openSettingsSection', makeValidFlow({ steps: [{ action: 'openSettingsSection', section: 'quantum' }] }), /unknown settings section.*quantum/i],
    ['extra field on step', makeValidFlow({ steps: [{ action: 'key', sequence: 'Enter', sneaky: 1 }] }), /sneaky.*unexpected/i],
    ['click without selector', makeValidFlow({ steps: [{ action: 'click' }] }), /selector/i],
    ['assertText without assertion', makeValidFlow({ steps: [{ action: 'assertText', objectName: 'tasks-view' }] }), /contains|equals|notContains/i],
    ['assertVaultFile path traversal', makeValidFlow({ steps: [{ action: 'assertVaultFile', path: '../etc/passwd', exists: true }] }), /unsafe|path/i],
    ['assertVaultFile backslash traversal', makeValidFlow({ steps: [{ action: 'assertVaultFile', path: 'a\\b.md', exists: true }] }), /unsafe|path/i],
    ['assertVaultFile absolute path', makeValidFlow({ steps: [{ action: 'assertVaultFile', path: '/journals/2026-12-22.md', exists: true }] }), /unsafe|path/i],
    ['assertVaultFile without assertion', makeValidFlow({ steps: [{ action: 'assertVaultFile', path: 'journals/2026-12-22.md' }] }), /contains|notContains|exists|equals/i],
    ['captureFrame bad label', makeValidFlow({ steps: [{ action: 'captureFrame', label: '../bad label!' }] }), /label/i],
    ['setAppearance empty object', makeValidFlow({ steps: [{ action: 'setAppearance' }] }), /setAppearance/i],
  ];

  for (const [label, badSpec, expectedRe] of cases) {
    const errors = collectFlowSpecErrors(badSpec, validationOpts);
    assert.ok(errors.length > 0, `expected validation error for: ${label}`);
    assert.match(
      errors.join('\n'),
      expectedRe,
      `case "${label}" error did not match ${expectedRe}: ${errors.join(' | ')}`,
    );
    assert.throws(
      () => validateFlowSpec(badSpec, { source: `${label}.flow.json`, ...validationOpts }),
      expectedRe,
    );
  }
});

test('parseViewport classifies desktop, portrait, narrow, and landscape phone viewports', () => {
  assert.deepEqual(parseViewport('1280x800'), {
    width: 1280,
    height: 800,
    isMobile: false,
    hasTouch: false,
    qaViewport: 'desktop',
  });
  assert.deepEqual(parseViewport('412x915'), {
    width: 412,
    height: 915,
    isMobile: true,
    hasTouch: true,
    qaViewport: 'portrait',
  });
  assert.deepEqual(parseViewport('360x800'), {
    width: 360,
    height: 800,
    isMobile: true,
    hasTouch: true,
    qaViewport: 'narrow',
  });
  assert.deepEqual(parseViewport('844x390'), {
    width: 844,
    height: 390,
    isMobile: true,
    hasTouch: true,
    qaViewport: 'landscape',
  });
  assert.throws(() => parseViewport('invalid'), /viewport/i);
});

test('applyAppearanceToSnapshotJson injects exact AppSettingsSnapshot camelCase keys without mutating fixture files', () => {
  const baseJson = JSON.stringify(buildFlowSnapshot('qa-vault-pl'));
  const patched = JSON.parse(
    applyAppearanceToSnapshotJson(baseJson, {
      theme: 'light',
      language: 'de',
      density: 'compact',
      editorMode: 'source',
      vimMode: true,
    }),
  );
  assert.equal(patched.settings.dark, false);
  assert.equal(patched.settings.themeMode, 'light');
  assert.equal(patched.settings.language, 'de');
  assert.equal(patched.settings.density, 'compact');
  assert.equal(patched.settings.editorSourceMode, true);
  assert.equal(patched.settings.vimMode, true);
  assert.deepEqual(patched.files, JSON.parse(baseJson).files);
});

// ---- Negative invariant gate tests -------------------------------------------------------------

test('evaluateJsErrorsGate genuinely fails on jsErrorLog entries, pageerror, and console.error', () => {
  assert.equal(
    evaluateJsErrorsGate({
      jsErrorsSnapshot: { since: '2026-12-22T12:00:00Z', count: 0, entries: [], ignored: 0 },
      pageErrors: [],
      consoleErrors: [],
    }).ok,
    true,
  );

  const jsErr = evaluateJsErrorsGate({
    jsErrorsSnapshot: {
      since: '2026-12-22T12:00:00Z',
      count: 1,
      entries: [{ kind: 'error', message: 'TypeError: boom żółć', source: 'app.js', line: 10, column: 2, at: '' }],
      ignored: 0,
    },
    pageErrors: [],
    consoleErrors: [],
  });
  assert.equal(jsErr.ok, false);
  assert.match(jsErr.violations.join('\n'), /TypeError: boom żółć/);

  const pageErr = evaluateJsErrorsGate({
    jsErrorsSnapshot: { since: '2026-12-22T12:00:00Z', count: 0, entries: [], ignored: 0 },
    pageErrors: ['ReferenceError: missing is not defined'],
    consoleErrors: [],
  });
  assert.equal(pageErr.ok, false);
  assert.match(pageErr.violations.join('\n'), /pageerror.*missing is not defined/i);

  const consoleErr = evaluateJsErrorsGate({
    jsErrorsSnapshot: { since: '2026-12-22T12:00:00Z', count: 0, entries: [], ignored: 0 },
    pageErrors: [],
    consoleErrors: ['Failed to load resource: 500'],
  });
  assert.equal(consoleErr.ok, false);
  assert.match(consoleErr.violations.join('\n'), /console\.error.*500/i);
});

test('evaluateLayoutHealthGate fails on overflow, renderError, clippedPopups, missing probe, truncated targets, and unallowlisted findings', () => {
  const okRes = evaluateLayoutHealthGate({
    health: makeCleanHealth(),
    surface: 'destinations/journal',
    platform: 'desktop',
    allowList,
  });
  assert.equal(okRes.ok, true);

  const missingRes = evaluateLayoutHealthGate({
    health: { probeMissing: true },
    surface: 'destinations/journal',
    platform: 'desktop',
    allowList,
  });
  assert.equal(missingRes.ok, false);
  assert.match(missingRes.violations.join('\n'), /probe missing/i);

  const overflowRes = evaluateLayoutHealthGate({
    health: makeCleanHealth({
      scrollWidth: 480,
      clientWidth: 390,
      overflow: true,
      overflowing: [{ tag: 'div', testid: 'wide-card', cls: 'card', right: 480, width: 460 }],
    }),
    surface: 'destinations/tasks',
    platform: 'android',
    allowList,
  });
  assert.equal(overflowRes.ok, false);
  assert.match(overflowRes.violations.join('\n'), /overflow.*480.*390.*wide-card/i);

  const renderErrRes = evaluateLayoutHealthGate({
    health: makeCleanHealth({ renderError: 'Crash in żółty view' }),
    surface: 'destinations/journal',
    platform: 'desktop',
    allowList,
  });
  assert.equal(renderErrRes.ok, false);
  assert.match(renderErrRes.violations.join('\n'), /renderError.*Crash in żółty view/);

  const clippedRes = evaluateLayoutHealthGate({
    health: makeCleanHealth({
      clippedPopups: [
        {
          objectName: 'page-desktop-more-menu',
          role: 'menu',
          placement: 'below',
          rect: { left: 1100, top: 700, right: 1350, bottom: 860, width: 250, height: 160 },
          clippedEdges: ['right', 'bottom'],
          obscuredItems: [],
          coveredBy: [],
          clippedByAncestors: [],
        },
      ],
    }),
    surface: 'destinations/page',
    platform: 'desktop',
    allowList,
  });
  assert.equal(clippedRes.ok, false);
  assert.match(clippedRes.violations.join('\n'), /clipped popup.*page-desktop-more-menu/i);

  const truncRes = evaluateLayoutHealthGate({
    health: makeCleanHealth({
      checks: {
        ...makeCleanHealth().checks,
        targets: { scanned: 200, truncated: true, byArea: [], cut: [] },
      },
    }),
    surface: 'destinations/journal',
    platform: 'android',
    allowList,
  });
  assert.equal(truncRes.ok, false);
  assert.match(truncRes.violations.join('\n'), /truncated/i);

  const unallowlistedFinding = {
    kind: 'contrast',
    rule: "DESIGN.md Do's and Don'ts: keep text ≥ 4.5:1, large text ≥ 3:1",
    objectName: 'custom-unlisted-badge',
    role: 'span',
    text: 'Napis',
    theme: 'dark',
    language: 'pl',
    detail: { ratio: 2.1, threshold: 4.5, large: false, fontSizePx: 12, fg: '100 100 100', bg: '20 20 20' },
  };
  const findingRes = evaluateLayoutHealthGate({
    health: makeCleanHealth({ findings: [unallowlistedFinding] }),
    surface: 'destinations/journal',
    platform: 'desktop',
    allowList,
  });
  assert.equal(findingRes.ok, false);
  assert.match(findingRes.violations.join('\n'), /custom-unlisted-badge/);

  // Allowlisted finding passes up to max=16, fails when count exceeds max=16.
  const allowFinding = {
    kind: 'contrast',
    rule: "DESIGN.md Do's and Don'ts: keep text ≥ 4.5:1, large text ≥ 3:1",
    objectName: 'calendar-grid > span.calendar-cell__num',
    role: 'span',
    text: '22',
    theme: 'dark',
    language: 'pl',
    detail: { ratio: 3.1, threshold: 4.5, large: false, fontSizePx: 12, fg: '114 114 117', bg: '14 14 17' },
  };
  const allowedRes = evaluateLayoutHealthGate({
    health: makeCleanHealth({ findings: Array.from({ length: 16 }, () => allowFinding) }),
    surface: 'destinations/calendar',
    platform: 'desktop',
    allowList,
  });
  assert.equal(allowedRes.ok, true);
  assert.equal(allowedRes.allowedCount, 16);

  const overMaxRes = evaluateLayoutHealthGate({
    health: makeCleanHealth({ findings: Array.from({ length: 17 }, () => allowFinding) }),
    surface: 'destinations/calendar',
    platform: 'desktop',
    allowList,
  });
  assert.equal(overMaxRes.ok, false);
  assert.equal(overMaxRes.allowedCount, 16);
  assert.equal(overMaxRes.newFindings.length, 1);
});

test('evaluateTextLeaksGate fails on [object Object] and raw {{placeholder}} leaks', () => {
  assert.deepEqual(findTextLeaks('Zażółć gęślą jaźń ąćęłńóśźż'), []);
  assert.equal(
    evaluateTextLeaksGate({ visibleText: 'Normalny tekst', uiCopyText: 'Przycisk zapisz' }).ok,
    true,
  );

  const objLeak = evaluateTextLeaksGate({
    visibleText: 'Wynik: [object Object] w widoku',
    uiCopyText: 'Przycisk zapisz',
  });
  assert.equal(objLeak.ok, false);
  assert.match(objLeak.violations.join('\n'), /\[object Object\]/);

  const rawPlaceholder = evaluateTextLeaksGate({
    visibleText: 'Ok',
    uiCopyText: 'Witaj {{userName}} w aplikacji',
  });
  assert.equal(rawPlaceholder.ok, false);
  assert.match(rawPlaceholder.violations.join('\n'), /\{\{userName\}\}/);

  const singlePlaceholder = evaluateTextLeaksGate({
    visibleText: 'Ok',
    uiCopyText: 'Znaleziono {count} wyników',
  });
  assert.equal(singlePlaceholder.ok, false);
  assert.match(singlePlaceholder.violations.join('\n'), /\{count\}/);

  assert.deepEqual(findTextLeaks('Szablon {{date}}'), []);
  const combined = findTextLeaks('Witaj {{userName}} i {count}');
  assert.equal(combined.length, 2);
  assert.match(combined.join('\n'), /\{\{userName\}\}/);
  assert.match(combined.join('\n'), /\{count\}/);
});

test('evaluateLatencyGate fails on step-duration and Long Task budget breaches', () => {
  assert.equal(
    evaluateLatencyGate({
      stepDurationMs: 120,
      longTasksMs: [45, 90],
      budgets: { maxStepMs: 500, maxLongTaskMs: 150 },
    }).ok,
    true,
  );

  const stepSlow = evaluateLatencyGate({
    stepDurationMs: 650,
    longTasksMs: [40],
    budgets: { maxStepMs: 500, maxLongTaskMs: 150 },
  });
  assert.equal(stepSlow.ok, false);
  assert.match(stepSlow.violations.join('\n'), /step duration.*650.*500/i);

  const longTaskSlow = evaluateLatencyGate({
    stepDurationMs: 100,
    longTasksMs: [210],
    budgets: { maxStepMs: 500, maxLongTaskMs: 150 },
  });
  assert.equal(longTaskSlow.ok, false);
  assert.match(longTaskSlow.violations.join('\n'), /long task.*210.*150/i);
});

test('evaluateVaultFileGate fails on missing file or wrong content with Polish diacritics', () => {
  const ok = evaluateVaultFileGate({
    path: 'journals/2026-12-22.md',
    content: '- [ ] Sprawdź żółty plik #pilne\n',
    assertion: { exists: true, contains: 'żółty plik', notContains: 'błąd' },
  });
  assert.equal(ok.ok, true);

  const missing = evaluateVaultFileGate({
    path: 'journals/2026-12-22.md',
    content: null,
    assertion: { exists: true },
  });
  assert.equal(missing.ok, false);
  assert.match(missing.violations.join('\n'), /missing/i);

  const wrongContent = evaluateVaultFileGate({
    path: 'journals/2026-12-22.md',
    content: '- [ ] Sprawdź zolty plik\n',
    assertion: { contains: 'żółty plik' },
  });
  assert.equal(wrongContent.ok, false);
  assert.match(wrongContent.violations.join('\n'), /żółty plik/);

  const forbidden = evaluateVaultFileGate({
    path: 'journals/2026-12-22.md',
    content: 'tajny sekret wyciekł',
    assertion: { notContains: 'tajny sekret' },
  });
  assert.equal(forbidden.ok, false);
  assert.match(forbidden.violations.join('\n'), /unexpectedly contains/i);
});

test('evaluateStepGates respects expectError honestly (fails if expected error did not occur)', () => {
  const unexpectedPass = evaluateStepGates({
    step: { action: 'click', objectName: 'bad-btn', expectError: true },
    surface: 'destinations/journal',
    platform: 'desktop',
    allowList,
    jsErrorsSnapshot: { since: '2026-12-22T12:00:00Z', count: 0, entries: [], ignored: 0 },
    pageErrors: [],
    consoleErrors: [],
    health: makeCleanHealth(),
    visibleText: 'All good',
    uiCopyText: 'All good',
    stepDurationMs: 10,
    longTasksMs: [],
    budgets: { maxStepMs: 500, maxLongTaskMs: 150 },
  });
  assert.equal(unexpectedPass.ok, false);
  assert.match(unexpectedPass.violations.join('\n'), /expectError/i);

  const expectedErrorSeen = evaluateStepGates({
    step: { action: 'click', objectName: 'bad-btn', expectError: true },
    surface: 'destinations/journal',
    platform: 'desktop',
    allowList,
    jsErrorsSnapshot: {
      since: '2026-12-22T12:00:00Z',
      count: 1,
      entries: [{ kind: 'error', message: 'Expected failure', source: 'x.js', line: 1, column: 1, at: '' }],
      ignored: 0,
    },
    pageErrors: [],
    consoleErrors: [],
    health: makeCleanHealth(),
    visibleText: 'All good',
    uiCopyText: 'All good',
    stepDurationMs: 10,
    longTasksMs: [],
    budgets: { maxStepMs: 500, maxLongTaskMs: 150 },
  });
  assert.equal(expectedErrorSeen.ok, true);
});

// ---- Workers, timings & coverage reporter ------------------------------------------------------

test('resolveFlowRunnerWorkers defaults conservatively locally, scales on CI, and rejects invalid CLI flags', () => {
  assert.equal(resolveFlowRunnerWorkers({}, undefined), 1);
  assert.equal(resolveFlowRunnerWorkers({ CI: 'true' }, undefined), 4);
  assert.equal(resolveFlowRunnerWorkers({ BRULION_WEB_WORKERS: '3' }, undefined), 3);
  assert.equal(resolveFlowRunnerWorkers({ BRULION_WEB_WORKERS: '2' }, 6), 6);
  assert.equal(resolveFlowRunnerWorkers({}, 99), 16);
  assert.throws(() => resolveFlowRunnerWorkers({}, 0), /workers/i);
  assert.throws(() => resolveFlowRunnerWorkers({}, -2), /workers/i);
  assert.throws(() => resolveFlowRunnerWorkers({}, 'abc'), /workers/i);
});

test('percentile and summarizeTimings compute honest p50/p95 stats', () => {
  assert.equal(percentile([], 50), 0);
  assert.equal(percentile([10, 20, 30, 40, 50], 50), 30);
  assert.equal(percentile([10, 20, 30, 40, 50], 95), 50);
  const stats = summarizeTimings([{ durationMs: 12 }, { durationMs: 48 }, { durationMs: 100 }]);
  assert.equal(stats.count, 3);
  assert.equal(stats.maxMs, 100);
  assert.equal(stats.p50Ms, 48);
});

test('summarizeBrowserCoverage distinguishes browser-supported vs native-only surfaces honestly', () => {
  const report = summarizeBrowserCoverage({
    coverageSnapshot: {
      destinations: ['journal', 'tasks'],
      settingsSections: ['appearance', 'editor'],
      overlays: ['palette'],
      surfaces: ['desktop-rail'],
      menus: ['tasks-filter-sort-panel'],
      appearances: [
        {
          theme: 'dark',
          language: 'pl',
          density: 'comfortable',
          borderlessSheet: true,
          viewport: 'desktop',
          editorMode: 'outliner',
          vimMode: false,
        },
      ],
    },
    manifest,
  });

  assert.ok(report.destinations.nativeOnly.some((x) => x.id === 'webViewer'));
  assert.ok(report.settingsSections.nativeOnly.some((x) => x.id === 'android'));
  assert.ok(report.destinations.browserSupported.includes('journal'));
  assert.ok(report.destinations.missing.includes('calendar'));
  assert.ok(report.settingsSections.missing.includes('sync'));
  assert.ok(BROWSER_UNSUPPORTED_SETTINGS_SECTIONS.android);
  assert.ok(BROWSER_UNSUPPORTED_DESTINATIONS.webViewer);
});

// ---- Committed flow corpus verification --------------------------------------------------------

test('committed tests/web/flows/*.flow.json validate cleanly, cover core surfaces, Polish diacritics, and 100% 2-way pairwise matrix', () => {
  assert.ok(fs.existsSync(FLOWS_DIR), 'tests/web/flows directory must exist');
  const specs = loadAndValidateFlowSpecs(FLOWS_DIR, validationOpts);
  assert.ok(specs.length >= 15, `expected at least 15 committed flows, found ${specs.length}`);

  // All browser-supported destinations visited by navigate/open actions or explicit page/pdf steps.
  const navigatedDestinations = new Set();
  const visitedSettingsSections = new Set();
  const visitedOverlays = new Set();
  let sawPolishDiacritics = false;

  for (const spec of specs) {
    const raw = JSON.stringify(spec);
    if (/[ąćęłńóśźżĄĆĘŁŃÓŚŹŻ]/.test(raw)) sawPolishDiacritics = true;
    for (const step of spec.steps) {
      if (step.action === 'navigate') {
        navigatedDestinations.add(step.to);
        if (step.section) visitedSettingsSections.add(step.section);
      }
      if (step.action === 'openSettingsSection') {
        visitedSettingsSections.add(step.section);
      }
      if (step.action === 'assertVisible' && step.objectName) {
        if (step.objectName === 'page-view') navigatedDestinations.add('page');
        if (step.objectName === 'pdf-view') navigatedDestinations.add('pdf');
        if (step.objectName === 'component-gallery') visitedOverlays.add('component-gallery');
        if (step.objectName === 'vault-switcher-modal') visitedOverlays.add('vault-switcher');
        if (step.objectName === 'notification-center-popover') visitedOverlays.add('notifications');
        if (step.objectName === 'global-replace-modal') visitedOverlays.add('global-replace');
        if (step.objectName === 'conflict-resolver-modal') visitedOverlays.add('conflicts');
        if (step.objectName === 'shortcuts-modal') visitedOverlays.add('shortcuts');
        if (step.objectName === 'vault-maintenance-modal') visitedOverlays.add('maintenance');
        if (step.objectName === 'theme-pages-modal') visitedOverlays.add('theme-pages');
        if (step.objectName === 'applock-modal') visitedOverlays.add('app-lock');
        if (step.objectName === 'logs-modal') visitedOverlays.add('logs');
        if (step.objectName === 'template-picker-modal') visitedOverlays.add('template-picker');
        if (step.objectName === 'folder-create-modal') visitedOverlays.add('folder-action');
      }
      if (step.action === 'assertVisible' && step.selector === '.b-modal--palette') {
        visitedOverlays.add('palette');
      }
      if (
        step.action === 'assertVisible' &&
        (step.objectName === 'switcher-close-btn' ||
          step.selector === '.b-modal--palette .palette-input')
      ) {
        visitedOverlays.add('switcher');
      }
    }
  }

  assert.ok(sawPolishDiacritics, 'committed flow corpus must include Polish diacritics (ąćęłńóśźż)');

  const expectedBrowserDestinations = manifest.destinations
    .map((d) => d.id)
    .filter((id) => !(id in BROWSER_UNSUPPORTED_DESTINATIONS));
  const missingDestinations = expectedBrowserDestinations.filter((id) => !navigatedDestinations.has(id));
  assert.deepEqual(missingDestinations, [], `uncovered browser destinations: ${missingDestinations.join(', ')}`);

  const expectedBrowserSections = manifest.settingsSections
    .map((s) => s.id)
    .filter((id) => !(id in BROWSER_UNSUPPORTED_SETTINGS_SECTIONS));
  const missingSections = expectedBrowserSections.filter((id) => !visitedSettingsSections.has(id));
  assert.deepEqual(missingSections, [], `uncovered browser settings sections: ${missingSections.join(', ')}`);

  const expectedCoreOverlays = [
    'palette',
    'switcher',
    'component-gallery',
    'vault-switcher',
    'notifications',
    'global-replace',
    'conflicts',
    'shortcuts',
    'maintenance',
    'theme-pages',
    'app-lock',
    'logs',
    'template-picker',
    'folder-action',
  ];
  const missingOverlays = expectedCoreOverlays.filter((id) => !visitedOverlays.has(id));
  assert.deepEqual(missingOverlays, [], `uncovered core overlays: ${missingOverlays.join(', ')}`);

  // Verify 100% 2-way pairwise covering array across all 6 UI dimensions.
  const pairwiseDimensions = {
    theme: ['dark', 'light'],
    language: ['pl', 'en', 'de'],
    density: ['comfortable', 'compact'],
    borderlessSheet: [true, false],
    editorMode: ['outliner', 'source'],
    viewport: ['1280x800', '412x915', '360x800', '844x390'],
  };
  const pairwiseRows = specs
    .filter((s) => s.id.startsWith('pairwise-'))
    .map((s) => ({
      theme: s.appearance?.theme,
      language: s.appearance?.language,
      density: s.appearance?.density,
      borderlessSheet: s.appearance?.borderlessSheet,
      editorMode: s.appearance?.editorMode,
      viewport: s.viewport,
    }));
  const pairwiseCheck = verifyPairwiseCoverage(pairwiseDimensions, pairwiseRows);
  assert.equal(
    pairwiseCheck.ok,
    true,
    `pairwise matrix missing pairs: ${pairwiseCheck.missingPairs.join(', ')}`,
  );
  assert.equal(pairwiseCheck.totalPairs, 92);

  // Verify Phase F3 AgentsView scripted ACP flows are present and valid.
  const acpFlows = specs.filter((s) => s.fixture === 'code-agent-session' && s.acp);
  assert.ok(acpFlows.length >= 3, `expected at least 3 scripted ACP flows, found ${acpFlows.length}`);
  assert.ok(acpFlows.some((s) => s.acp.scenario === 'approval'));
  assert.ok(acpFlows.some((s) => s.acp.scenario === 'cancel'));
  assert.ok(acpFlows.some((s) => s.id === 'agents-acp-error-turn'));
});

// ---- Phase F3: ACP schema, fake-agent parity, ring buffer, visual diff & filmstrip -------------

function makeSolidPng({ width = 32, height = 24, r = 14, g = 14, b = 17, block = null }) {
  const data = Buffer.alloc(width * height * 4);
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const idx = (y * width + x) * 4;
      const inBlock =
        block && x >= block.x && x < block.x + block.w && y >= block.y && y < block.y + block.h;
      data[idx] = inBlock ? block.r : r;
      data[idx + 1] = inBlock ? block.g : g;
      data[idx + 2] = inBlock ? block.b : b;
      data[idx + 3] = 255;
    }
  }
  return encodePng({ width, height, channels: 4, data });
}

test('validateFlowSpec accepts valid acp config and rejects invalid scenario/keys/delayMs', () => {
  const valid = validateFlowSpec(
    makeValidFlow({
      fixture: 'code-agent-session',
      domain: 'ai-extensions',
      acp: {
        scenario: 'approval',
        threadId: 'acp-flow-thread',
        sessionId: 'scripted-acp-1',
        delayMs: 0,
      },
    }),
    { source: 'acp-valid.flow.json', ...validationOpts },
  );
  assert.equal(valid.acp.scenario, 'approval');

  const badCases = [
    ['non-object acp', makeValidFlow({ acp: 'approval' }), /acp.*object/i],
    ['invalid scenario', makeValidFlow({ acp: { scenario: 'teleport' } }), /acp\.scenario/i],
    ['unexpected acp key', makeValidFlow({ acp: { scenario: 'idle', shellCmd: 'rm -rf' } }), /shellCmd.*unexpected/i],
    ['negative delayMs', makeValidFlow({ acp: { scenario: 'idle', delayMs: -1 } }), /acp\.delayMs/i],
    ['non-string threadId', makeValidFlow({ acp: { scenario: 'idle', threadId: 42 } }), /acp\.threadId/i],
  ];
  for (const [label, spec, re] of badCases) {
    const errors = collectFlowSpecErrors(spec, validationOpts);
    assert.ok(errors.length > 0, `expected error for ${label}`);
    assert.match(errors.join('\n'), re);
  }
});

test('fake-agent.mjs exports canonical scenario constants and classifies coding/explain/error/question prompts', () => {
  assert.equal(FAKE_AGENT_PLAN_STEPS.length, 3);
  assert.ok(FAKE_AGENT_UNITS_NEW.includes('"tbsp": 14.79'));
  assert.ok(FAKE_AGENT_ERROR_MESSAGE.includes('Scripted agent fault'));
  assert.equal(FAKE_AGENT_QUESTION_CARD.options.length, 2);
  assert.equal(classifyFakeAgentPrompt('add tablespoons'), 'coding');
  assert.equal(classifyFakeAgentPrompt('explain unit conversion'), 'explain');
  assert.equal(classifyFakeAgentPrompt('trigger error now'), 'error');
  assert.equal(classifyFakeAgentPrompt('ask a question'), 'question');
  assert.equal(classifyFakeAgentPrompt('hello'), 'default');
});

test('fake-agent.mjs starts its ACP stdio loop when dynamically imported without ?lib=1', async () => {
  const { spawn } = await import('node:child_process');
  const { pathToFileURL } = await import('node:url');
  const fakeAgentPath = path.resolve(
    path.dirname(fileURLToPath(import.meta.url)),
    '../../scripts/ux-bench/fake-agent.mjs',
  );
  const child = spawn(
    process.execPath,
    ['--input-type=module', '-e', `await import(${JSON.stringify(pathToFileURL(fakeAgentPath).href)});`],
    { stdio: ['pipe', 'pipe', 'pipe'] },
  );
  try {
    let stdout = '';
    child.stdout.setEncoding('utf8');
    const answerPromise = new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error(`timed out; stdout=${stdout}`)), 5000);
      child.stdout.on('data', (chunk) => {
        stdout += chunk;
        const line = stdout.split('\n').find((l) => l.trim().length > 0);
        if (line) {
          clearTimeout(timer);
          resolve(JSON.parse(line));
        }
      });
      child.on('exit', (code) => {
        if (!stdout.trim()) {
          clearTimeout(timer);
          reject(new Error(`fake-agent exited with code ${code} without replying`));
        }
      });
    });
    child.stdin.write(
      JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'initialize',
        params: { protocolVersion: 1 },
      }) + '\n',
    );
    const msg = await answerPromise;
    assert.equal(msg.id, 1);
    assert.equal(msg.result?.agentInfo?.name, 'bench-agent');
  } finally {
    child.kill();
  }
});

test('code-agent-session fixture seeds valid .brulion/chats JSON thread with question card and pantry/units.py', () => {
  const snap = buildFlowSnapshot('code-agent-session', { fixedNow: DEFAULT_FLOW_FIXED_NOW_MS });
  const rawThread = snap.files['.brulion/chats/acp-flow-thread.json'];
  assert.ok(rawThread, 'code-agent-session must seed .brulion/chats/acp-flow-thread.json');
  const thread = JSON.parse(rawThread.data);
  assert.equal(thread.id, 'acp-flow-thread');
  assert.equal(thread.acpAgentId, 'bench');
  assert.equal(thread.messages.length, 2);
  assert.equal(thread.messages[1].question.id, FAKE_AGENT_QUESTION_CARD.id);
  assert.ok(snap.files['pantry/units.py'].data.includes('"tsp": 4.93'));
});

test('FrameRingBuffer keeps only the last N frames and flushes chronologically', () => {
  assert.throws(() => new FrameRingBuffer(0), /capacity/i);
  const ring = new FrameRingBuffer(3);
  for (let i = 1; i <= 5; i += 1) {
    ring.push({ id: `f-${i}` });
  }
  assert.equal(ring.size, 3);
  assert.deepEqual(
    ring.flush().map((f) => f.id),
    ['f-3', 'f-4', 'f-5'],
  );
  assert.equal(ring.size, 0);
});

test('parseFlowRunnerArgs keeps --frames off by default and parses --frames=all, --ring-size, --visual-diff, --baseline, and --tolerance', () => {
  const defaults = parseFlowRunnerArgs([]);
  assert.equal(defaults.framesMode, 'off');
  assert.equal(defaults.visualDiff, false);
  assert.equal(defaults.tolerance, 0);

  assert.equal(parseFlowRunnerArgs(['--frames']).framesMode, 'checkpoints');
  assert.equal(parseFlowRunnerArgs(['--frames=all']).framesMode, 'all');
  assert.equal(parseFlowRunnerArgs(['--frames=off']).framesMode, 'off');
  assert.equal(parseFramesMode(undefined), 'off');
  assert.throws(() => parseFramesMode('bogus'), /--frames/i);

  const diffOpts = parseFlowRunnerArgs(['--baseline', '/tmp/base', '--tolerance', '4', '--ring-size', '10']);
  assert.equal(diffOpts.visualDiff, true);
  assert.equal(diffOpts.framesMode, 'checkpoints');
  assert.equal(diffOpts.tolerance, 4);
  assert.equal(diffOpts.ringSize, 10);
  assert.throws(() => parseFlowRunnerArgs(['--tolerance', '300']), /tolerance/i);
  assert.throws(() => parseFlowRunnerArgs(['--ring-size', '0']), /ring-size/i);
});

test('diffPngBuffers and compareCapturedFrames pass identical frames with 0 diff and detect a deliberate 1-block change with diff.png + filmstrip.html', () => {
  const basePng = makeSolidPng({ width: 32, height: 24, r: 14, g: 14, b: 17 });
  const identicalPng = makeSolidPng({ width: 32, height: 24, r: 14, g: 14, b: 17 });
  const changedPng = makeSolidPng({
    width: 32,
    height: 24,
    r: 14,
    g: 14,
    b: 17,
    block: { x: 8, y: 6, w: 6, h: 4, r: 239, g: 112, b: 85 },
  });

  const sameRes = diffPngBuffers(basePng, identicalPng);
  assert.equal(sameRes.status, 'identical');
  assert.equal(sameRes.changedPixels, 0);
  assert.equal(sameRes.diffPngBuffer, null);

  const diffRes = diffPngBuffers(basePng, changedPng);
  assert.equal(diffRes.status, 'changed');
  assert.equal(diffRes.changedPixels, 24);
  assert.deepEqual(diffRes.bbox, [8, 6, 13, 9]);
  assert.ok(diffRes.diffPngBuffer && diffRes.diffPngBuffer.length > 0);

  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'brulion-flow-diff-'));
  try {
    const baselineDir = path.join(tmp, 'baseline');
    const reportDir = path.join(tmp, 'flow-report');
    fs.mkdirSync(baselineDir, { recursive: true });
    const key = buildFrameKey({
      flowId: 'agents-acp-approval-diff',
      stepIndex: 8,
      label: 'acp-approval-and-diff',
    });
    fs.writeFileSync(path.join(baselineDir, `${key}.png`), basePng);

    // 1. Identical baseline vs actual passes with 0 changed pixels.
    const identicalDiff = compareCapturedFrames({
      frames: [
        {
          key,
          flowId: 'agents-acp-approval-diff',
          fixture: 'code-agent-session',
          stepIndex: 8,
          action: 'captureFrame',
          label: 'acp-approval-and-diff',
          viewport: '1280x800',
          pngBuffer: identicalPng,
        },
      ],
      baselineDir,
      outDir: path.join(tmp, 'identical-report'),
      tolerance: 0,
    });
    assert.equal(identicalDiff.ok, true);
    assert.equal(identicalDiff.counts.identical, 1);
    assert.equal(identicalDiff.counts.changed, 0);
    assert.equal(identicalDiff.primaryDiffPicture, null);

    // 2. Deliberate 1-block change fails visual diff and emits diff.png, diff.json, diff.md, filmstrip.html.
    const changedDiff = compareCapturedFrames({
      frames: [
        {
          key,
          flowId: 'agents-acp-approval-diff',
          fixture: 'code-agent-session',
          stepIndex: 8,
          action: 'captureFrame',
          label: 'acp-approval-and-diff',
          viewport: '1280x800',
          pngBuffer: changedPng,
        },
      ],
      baselineDir,
      outDir: reportDir,
      tolerance: 0,
    });
    assert.equal(changedDiff.ok, false);
    assert.equal(changedDiff.counts.changed, 1);
    assert.equal(changedDiff.primaryDiffPicture, 'diff.png');
    assert.ok(fs.existsSync(path.join(reportDir, 'diff.png')));
    assert.ok(fs.existsSync(path.join(reportDir, 'diff', `${key}.diff.png`)));
    assert.ok(fs.existsSync(path.join(reportDir, 'diff.json')));
    assert.ok(fs.existsSync(path.join(reportDir, 'diff.md')));

    const overlay = formatFrameOverlayLabel({
      flowId: 'agents-acp-approval-diff',
      fixture: 'code-agent-session',
      stepIndex: 8,
      action: 'captureFrame',
      target: 'acp-approval-and-diff',
    });
    assert.equal(
      overlay,
      'agents-acp-approval-diff / code-agent-session / Step 009 captureFrame: acp-approval-and-diff',
    );

    const filmstripPath = writeFilmstripReport({
      reportDir,
      report: { ok: false, passedFlows: 0, totalFlows: 1 },
      frames: [
        {
          key,
          flowId: 'agents-acp-approval-diff',
          fixture: 'code-agent-session',
          stepIndex: 8,
          action: 'captureFrame',
          target: 'acp-approval-and-diff',
          label: 'acp-approval-and-diff',
          overlay,
          viewport: '1280x800',
          durationMs: 42,
          failed: false,
          trigger: 'checkpoint',
          relPath: `actual/${key}.png`,
        },
      ],
      visualDiff: changedDiff,
      baselineDir,
    });
    const html = fs.readFileSync(filmstripPath, 'utf8');
    assert.ok(html.includes(overlay), 'filmstrip.html must include step metadata overlay');
    assert.ok(html.includes(`${key}.diff.png`), 'filmstrip.html must link generated diff picture');
    assert.ok(html.includes('24 px'), 'filmstrip.html must display changed pixel count');

    const escaped = renderFilmstripHtml({
      report: { ok: true, passedFlows: 1, totalFlows: 1 },
      frames: [
        {
          key: 'xss',
          flowId: '<script>alert(1)</script>',
          fixture: 'empty',
          stepIndex: 0,
          action: 'click',
          target: 'btn',
        },
      ],
    });
    assert.ok(!escaped.includes('<script>alert(1)</script>'), 'HTML metadata overlays must be escaped');
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});
