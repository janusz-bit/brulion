// SPDX-License-Identifier: MIT
//
// Pure universal invariant gates, worker count resolution, timing stats, and manifest coverage
// reporting for the declarative `flow-spec.v1` warm-tab runner (`docs/UI-FLOW-SPEC.md` §4.3).
//
// Zero external dependencies (Node 22 stdlib + repo helpers only) so every negative failure path
// is unit-testable in `tests/scripts/tst_flow_runner.mjs` without Playwright or Chromium.

import { classifyLayoutFindings, formatFinding } from '../../android/lib/layout-health.mjs';
import { verifyPairwiseCoverage } from '../../android/lib/mobile-qa.mjs';
import { MAX_WEB_WORKERS, resolveWasmAppWorkers } from './wasm-app-config.mjs';

/**
 * Destinations in `tests/android/mobile-surface-manifest.json` that cannot execute genuinely in
 * standalone browser WASM (`brulion-wasm` over `MemFs` without Tauri, Android, or scripted ACP).
 */
export const BROWSER_UNSUPPORTED_DESTINATIONS = Object.freeze({
  projects: 'Requires desktop/paired host git & worktree runtime (AgentsView ACP turns run via scripted harness)',
  extension: 'Requires an approved custom Luau extension page runtime (desktop/Android Tauri)',
  webViewer: 'Requires native Tauri WebView embedding (CORS/X-Frame-Options block arbitrary sites in browser)',
});

/**
 * Settings sections in `tests/android/mobile-surface-manifest.json` that do not render in the
 * browser WASM edition (`platforms: ["android"]`).
 */
export const BROWSER_UNSUPPORTED_SETTINGS_SECTIONS = Object.freeze({
  android: 'Android-only permissions, SAF folder sync, ringtone pickers, and notification channels',
});

/**
 * Overlays that cannot be deterministically opened in standalone browser WASM without native OS/sync
 * triggers, camera hardware, or the Phase F3 scripted ACP/extension harness.
 */
export const BROWSER_UNSUPPORTED_OVERLAYS = Object.freeze({
  'sync-deletion-guard': 'Triggered only by live remote sync holding mass deletions',
  'drawing-board': 'Interactive canvas editor (covered by dedicated drawing tests)',
  scan: 'Device-only camera document scanner',
  start: 'Shown only before onboarding / after closing active notebook',
  intro: 'Fresh-install onboarding wizard',
  'quick-capture': 'Triggered via OS URI/hotkey or dedicated capture test',
  'tray-preview': 'Desktop tray calendar preview popup',
  'chat-pane': 'Requires desktop/paired ACP agent (deferred to Phase F3)',
  'media-fullscreen': 'Triggered by tapping embedded image/video inside a note',
  'ai-report': 'Requires an AI response message (deferred to Phase F3)',
  'writing-dialog': 'Requires AI writing preset execution (deferred to Phase F3)',
  macro: 'Requires user-defined extension macro (deferred to native/extension tests)',
  'extension-approval': 'Requires Luau extension requesting capability',
  'extension-question': 'Requires Luau extension calling brulion.ui prompt',
  'extension-settings': 'Requires extension settings action inside ExtensionsView',
  'unsaved-source': 'Requires write failure while leaving edited Source mode',
});

const DOUBLE_BRACE_PLACEHOLDER_RE = /\{\{\s*([A-Za-z_][A-Za-z0-9_.-]*)\s*\}\}/g;
const SINGLE_BRACE_PLACEHOLDER_RE = /\{([A-Za-z_][A-Za-z0-9_]*)\}/g;
const KNOWN_NOTE_TEMPLATE_TOKENS = new Set([
  'date',
  'time',
  'title',
  'week',
  'month',
  'year',
  'cursor',
  'args',
  'arg1',
  'arg2',
  'arg3',
]);

/**
 * Resolves worker count for the warm-tab flow runner:
 * - Explicit CLI `--workers N` must be a positive integer (clamped to `[1, MAX_WEB_WORKERS]`).
 * - Otherwise delegates to `resolveWasmAppWorkers(env)` (`1` locally, `4` on CI, or
 *   `BRULION_WEB_WORKERS`).
 */
export function resolveFlowRunnerWorkers(env = process.env, cliWorkers = undefined) {
  if (cliWorkers === undefined || cliWorkers === null) {
    return resolveWasmAppWorkers(env);
  }
  const raw = typeof cliWorkers === 'number' ? String(cliWorkers) : String(cliWorkers).trim();
  if (!/^[1-9]\d*$/.test(raw)) {
    throw new RangeError(
      `Invalid --workers value '${String(cliWorkers)}' (expected a positive integer 1..=${MAX_WEB_WORKERS})`,
    );
  }
  const parsed = Number.parseInt(raw, 10);
  if (!Number.isSafeInteger(parsed) || parsed < 1) {
    throw new RangeError(`Invalid --workers value '${String(cliWorkers)}'`);
  }
  return Math.min(parsed, MAX_WEB_WORKERS);
}

/**
 * Scans rendered text for broken formatting leaks:
 * - Always flags `[object Object]`.
 * - When `scanPlaceholders` is `true` (UI chrome text excluding user notes/code/inputs), flags
 *   both `{{placeholder}}` and `{placeholder}` tokens (skipping documented note template tokens
 *   matching `web/src/shell/layoutMetrics.ts`).
 */
export function findTextLeaks(text, { scanPlaceholders = true } = {}) {
  const source = typeof text === 'string' ? text : '';
  const leaks = [];
  if (source.includes('[object Object]')) {
    leaks.push('rendered text contains "[object Object]"');
  }
  if (scanPlaceholders) {
    const doubleHits = new Set();
    DOUBLE_BRACE_PLACEHOLDER_RE.lastIndex = 0;
    for (let m = DOUBLE_BRACE_PLACEHOLDER_RE.exec(source); m; m = DOUBLE_BRACE_PLACEHOLDER_RE.exec(source)) {
      if (KNOWN_NOTE_TEMPLATE_TOKENS.has(m[1])) continue;
      doubleHits.add(m[0]);
    }
    for (const token of doubleHits) {
      leaks.push(`UI text contains raw placeholder ${token}`);
    }

    const singleHits = new Set();
    SINGLE_BRACE_PLACEHOLDER_RE.lastIndex = 0;
    for (let m = SINGLE_BRACE_PLACEHOLDER_RE.exec(source); m; m = SINGLE_BRACE_PLACEHOLDER_RE.exec(source)) {
      const before = source[m.index - 1];
      const after = source[m.index + m[0].length];
      if (before === '{' || after === '}') continue;
      singleHits.add(m[0]);
    }
    for (const token of singleHits) {
      leaks.push(`UI text contains unresolved placeholder ${token}`);
    }
  }
  return leaks;
}

/** Universal runtime error gate: `window.__BRULION_JS_ERRORS__`, `pageerror`, and `console.error`. */
export function evaluateJsErrorsGate({ jsErrorsSnapshot, pageErrors = [], consoleErrors = [] }) {
  const violations = [];
  const snapCount = jsErrorsSnapshot?.count ?? 0;
  if (snapCount > 0) {
    const details = (jsErrorsSnapshot?.entries ?? [])
      .map((e) => `${e.kind}: ${e.message}`)
      .join('; ');
    violations.push(`jsErrorLog recorded ${snapCount} error(s)${details ? ` (${details})` : ''}`);
  }
  for (const err of pageErrors) {
    violations.push(`uncaught pageerror: ${String(err)}`);
  }
  for (const msg of consoleErrors) {
    violations.push(`console.error: ${String(msg)}`);
  }
  return { ok: violations.length === 0, violations };
}

/** Universal `collectLayoutHealth()` gate checked against `tests/android/layout-health-allow.json`. */
export function evaluateLayoutHealthGate({ health, surface, platform = 'desktop', allowList, tracker }) {
  const violations = [];
  if (!health || typeof health !== 'object') {
    return {
      ok: false,
      violations: ['layout probe returned empty/null result'],
      allowedCount: 0,
      newFindings: [],
    };
  }
  if (health.probeMissing) {
    return {
      ok: false,
      violations: ['layout probe missing: window.__BRULION_QA_COVERAGE__.layoutProbe() unavailable'],
      allowedCount: 0,
      newFindings: [],
    };
  }
  if (health.renderError !== null && health.renderError !== undefined) {
    violations.push(`layout renderError: ${String(health.renderError)}`);
  }
  if (health.overflow === true) {
    const offenders = (health.overflowing ?? [])
      .map((o) => o.testid || o.cls || o.tag)
      .filter(Boolean)
      .join(', ');
    violations.push(
      `horizontal overflow: scrollWidth=${health.scrollWidth} > clientWidth=${health.clientWidth}` +
        (offenders ? ` (${offenders})` : ''),
    );
  }
  const clipped = health.clippedPopups ?? [];
  if (clipped.length > 0) {
    for (const p of clipped) {
      violations.push(
        `clipped popup: ${p.objectName || p.role} edges=[${(p.clippedEdges ?? []).join(',')}]` +
          ((p.clippedByAncestors ?? []).length ? ` ancestors=[${p.clippedByAncestors.join(',')}]` : ''),
      );
    }
  }
  if (health.checks?.targets?.truncated) {
    violations.push(
      `layout probe touch-target check truncated after ${health.checks.targets.scanned} controls`,
    );
  }

  let allowedCount = 0;
  let newFindings = [];
  if (tracker) {
    const beforeNew = tracker.report().newFindings.length;
    const issues = tracker.read(surface, health);
    const afterReport = tracker.report();
    newFindings = afterReport.newFindings.slice(beforeNew);
    allowedCount = afterReport.allowed.length;
    for (const issue of issues) {
      if (!violations.includes(issue)) violations.push(issue);
    }
  } else {
    const classified = classifyLayoutFindings(health.findings ?? [], { platform, surface }, allowList);
    allowedCount = classified.allowed.length;
    newFindings = classified.newFindings;
    for (const finding of classified.newFindings) {
      violations.push(formatFinding(finding));
    }
  }

  return {
    ok: violations.length === 0,
    violations,
    allowedCount,
    newFindings,
  };
}

/** Universal broken-formatting gate: `[object Object]` anywhere, raw placeholders in UI copy. */
export function evaluateTextLeaksGate({ visibleText = '', uiCopyText = '' }) {
  const violations = [
    ...findTextLeaks(visibleText, { scanPlaceholders: false }),
    ...findTextLeaks(uiCopyText, { scanPlaceholders: true }),
  ];
  const unique = [...new Set(violations)];
  return { ok: unique.length === 0, violations: unique };
}

/** Step-latency and browser Long Task budget gate. */
export function evaluateLatencyGate({ stepDurationMs, longTasksMs = [], budgets = {} }) {
  const violations = [];
  if (
    typeof budgets.maxStepMs === 'number' &&
    typeof stepDurationMs === 'number' &&
    stepDurationMs > budgets.maxStepMs
  ) {
    violations.push(
      `step duration ${Math.round(stepDurationMs)} ms exceeded maxStepMs ${budgets.maxStepMs} ms`,
    );
  }
  if (typeof budgets.maxLongTaskMs === 'number') {
    for (const taskMs of longTasksMs) {
      if (typeof taskMs === 'number' && taskMs > budgets.maxLongTaskMs) {
        violations.push(
          `long task ${Math.round(taskMs)} ms exceeded maxLongTaskMs ${budgets.maxLongTaskMs} ms`,
        );
      }
    }
  }
  return { ok: violations.length === 0, violations };
}

/** Evaluates a declarative `assertVaultFile` step against real `MemFs` bytes decoded as UTF-8. */
export function evaluateVaultFileGate({ path: relPath, content, assertion }) {
  const violations = [];
  const exists = content !== null && content !== undefined;

  if (assertion.exists === false && exists) {
    violations.push(`vault file '${relPath}' unexpectedly exists`);
    return { ok: false, violations };
  }
  if (assertion.exists === true && !exists) {
    violations.push(`vault file '${relPath}' is missing`);
    return { ok: false, violations };
  }
  if (
    !exists &&
    (assertion.contains !== undefined ||
      assertion.equals !== undefined ||
      assertion.notContains !== undefined)
  ) {
    violations.push(`vault file '${relPath}' is missing`);
    return { ok: false, violations };
  }

  if (exists) {
    if (assertion.equals !== undefined && content !== assertion.equals) {
      violations.push(`vault file '${relPath}' content does not equal expected text`);
    }
    if (assertion.contains !== undefined && !content.includes(assertion.contains)) {
      violations.push(`vault file '${relPath}' does not contain '${assertion.contains}'`);
    }
    if (assertion.notContains !== undefined && content.includes(assertion.notContains)) {
      violations.push(`vault file '${relPath}' unexpectedly contains '${assertion.notContains}'`);
    }
  }

  return { ok: violations.length === 0, violations };
}

/**
 * Evaluates all universal per-step invariants together.
 * When `step.expectError === true`, requires at least one violation across the runtime/layout/leak
 * gates so negative flows fail loudly if the expected error silently disappears.
 */
export function evaluateStepGates({
  step,
  surface,
  platform = 'desktop',
  allowList,
  tracker,
  jsErrorsSnapshot,
  pageErrors = [],
  consoleErrors = [],
  health,
  visibleText = '',
  uiCopyText = '',
  stepDurationMs = 0,
  longTasksMs = [],
  budgets = {},
}) {
  const jsGate = evaluateJsErrorsGate({ jsErrorsSnapshot, pageErrors, consoleErrors });
  const layoutGate = evaluateLayoutHealthGate({ health, surface, platform, allowList, tracker });
  const leakGate = evaluateTextLeaksGate({ visibleText, uiCopyText });
  const latencyGate = evaluateLatencyGate({ stepDurationMs, longTasksMs, budgets });

  const allViolations = [
    ...jsGate.violations,
    ...layoutGate.violations,
    ...leakGate.violations,
    ...latencyGate.violations,
  ];

  if (step?.expectError === true) {
    const sawError = jsGate.violations.length > 0 || layoutGate.violations.length > 0 || leakGate.violations.length > 0;
    if (!sawError) {
      return {
        ok: false,
        violations: ['expectError was true, but no runtime/layout/formatting error occurred'],
        allowedLayoutCount: layoutGate.allowedCount,
        latencyViolations: latencyGate.violations,
      };
    }
    return {
      ok: latencyGate.ok,
      violations: latencyGate.violations,
      allowedLayoutCount: layoutGate.allowedCount,
      expectedErrorObserved: allViolations,
    };
  }

  return {
    ok: allViolations.length === 0,
    violations: allViolations,
    allowedLayoutCount: layoutGate.allowedCount,
    newLayoutFindings: layoutGate.newFindings,
  };
}

/** Computes a nearest-rank percentile (0..100) for timing arrays. */
export function percentile(values, p) {
  if (!Array.isArray(values) || values.length === 0) return 0;
  const sorted = [...values].filter((v) => typeof v === 'number' && Number.isFinite(v)).sort((a, b) => a - b);
  if (sorted.length === 0) return 0;
  const rank = Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1));
  return Math.round(sorted[rank] * 100) / 100;
}

/** Summarizes step/reset latency records with p50, p95, and max values. */
export function summarizeTimings(records) {
  const durations = (records ?? []).map((r) => r?.durationMs).filter((n) => typeof n === 'number' && Number.isFinite(n));
  return {
    count: durations.length,
    p50Ms: percentile(durations, 50),
    p95Ms: percentile(durations, 95),
    maxMs: durations.length ? Math.round(Math.max(...durations) * 100) / 100 : 0,
  };
}

function summarizeBucket(manifestItems, coveredSet, unsupportedMap) {
  const browserSupported = [];
  const nativeOnly = [];
  for (const item of manifestItems ?? []) {
    if (item.id in unsupportedMap) {
      nativeOnly.push({ id: item.id, reason: unsupportedMap[item.id] });
    } else {
      browserSupported.push(item.id);
    }
  }
  const covered = browserSupported.filter((id) => coveredSet.has(id));
  const missing = browserSupported.filter((id) => !coveredSet.has(id));
  return {
    browserSupported,
    covered,
    missing,
    nativeOnly,
    coveragePct: browserSupported.length ? Math.round((covered.length / browserSupported.length) * 1000) / 10 : 100,
  };
}

/**
 * Compares accumulated `window.__BRULION_QA_COVERAGE__` against `tests/android/mobile-surface-manifest.json`,
 * honestly distinguishing browser-supported surfaces from native-only surfaces.
 */
export function summarizeBrowserCoverage({ coverageSnapshot, manifest }) {
  const snap = coverageSnapshot ?? {};
  const destSet = new Set(snap.destinations ?? []);
  const secSet = new Set(snap.settingsSections ?? []);
  const overlaySet = new Set(snap.overlays ?? []);
  const surfaceSet = new Set(snap.surfaces ?? []);
  const menuSet = new Set(snap.menus ?? []);

  const pairwiseDimensions = {
    theme: ['dark', 'light'],
    language: ['pl', 'en', 'de'],
    density: ['comfortable', 'compact'],
    borderlessSheet: [true, false],
    editorMode: ['outliner', 'source'],
    viewport: ['desktop', 'portrait', 'narrow', 'landscape'],
  };
  const pairwise = verifyPairwiseCoverage(pairwiseDimensions, snap.appearances ?? []);

  return {
    destinations: summarizeBucket(manifest?.destinations, destSet, BROWSER_UNSUPPORTED_DESTINATIONS),
    settingsSections: summarizeBucket(manifest?.settingsSections, secSet, BROWSER_UNSUPPORTED_SETTINGS_SECTIONS),
    overlays: summarizeBucket(manifest?.overlays, overlaySet, BROWSER_UNSUPPORTED_OVERLAYS),
    surfaces: {
      covered: [...surfaceSet].sort(),
      totalInManifest: (manifest?.surfaces ?? []).length,
    },
    menus: {
      covered: [...menuSet].sort(),
      totalInManifest: (manifest?.menus ?? []).length,
    },
    appearancesCount: (snap.appearances ?? []).length,
    pairwise,
  };
}

/** Renders a concise Markdown report for CI artifacts and PR summaries. */
export function formatFlowReportMarkdown(report) {
  const lines = [
    '# UI Flow Runner Report (`flow-spec.v1`)',
    '',
    `- **Status:** ${report.ok ? 'PASS' : 'FAIL'}`,
    `- **Flows:** ${report.passedFlows}/${report.totalFlows} passed (${report.failedFlows} failed)`,
    `- **Steps:** ${report.totalSteps} executed`,
    `- **Workers:** ${report.workers} (warm-tab main-frame navigations: ${report.mainFrameNavigations})`,
    `- **Reset latency (backend):** p50 ${report.resetBackendTimings.p50Ms} ms · p95 ${report.resetBackendTimings.p95Ms} ms · max ${report.resetBackendTimings.maxMs} ms`,
    `- **Reset latency (total):** p50 ${report.resetTotalTimings.p50Ms} ms · p95 ${report.resetTotalTimings.p95Ms} ms · max ${report.resetTotalTimings.maxMs} ms`,
    `- **Step latency:** p50 ${report.stepTimings.p50Ms} ms · p95 ${report.stepTimings.p95Ms} ms · max ${report.stepTimings.maxMs} ms`,
    '',
    '## Surface coverage vs `tests/android/mobile-surface-manifest.json`',
    '',
    '| Bucket | Covered (browser-supported) | Missing | Native-only / deferred |',
    '| --- | --- | --- | --- |',
    `| Destinations | ${report.coverage.destinations.covered.length}/${report.coverage.destinations.browserSupported.length} (${report.coverage.destinations.coveragePct}%) | ${report.coverage.destinations.missing.join(', ') || '—'} | ${report.coverage.destinations.nativeOnly.map((x) => x.id).join(', ') || '—'} |`,
    `| Settings sections | ${report.coverage.settingsSections.covered.length}/${report.coverage.settingsSections.browserSupported.length} (${report.coverage.settingsSections.coveragePct}%) | ${report.coverage.settingsSections.missing.join(', ') || '—'} | ${report.coverage.settingsSections.nativeOnly.map((x) => x.id).join(', ') || '—'} |`,
    `| Overlays | ${report.coverage.overlays.covered.length}/${report.coverage.overlays.browserSupported.length} (${report.coverage.overlays.coveragePct}%) | ${report.coverage.overlays.missing.join(', ') || '—'} | ${report.coverage.overlays.nativeOnly.length} native/deferred |`,
    `| Pairwise appearance matrix | ${report.coverage.pairwise.coveredPairs}/${report.coverage.pairwise.totalPairs} pairs | ${report.coverage.pairwise.missingPairs.length} missing | — |`,
    '',
  ];

  if (report.failures.length > 0) {
    lines.push('## Failures', '');
    for (const f of report.failures) {
      lines.push(`### ${f.flowId}${f.stepIndex !== null ? ` (step ${f.stepIndex}: ${f.action})` : ''}`);
      for (const v of f.violations) {
        lines.push(`- ${v}`);
      }
      lines.push('');
    }
  }

  return `${lines.join('\n')}\n`;
}
