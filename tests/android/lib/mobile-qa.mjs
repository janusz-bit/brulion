// SPDX-License-Identifier: MIT
//
// Helpers for partially-automated mobile QA on Brulion:
//   - Canonical surface manifest loader and domain filter (tests/android/mobile-surface-manifest.json)
//   - Deterministic 2-way pairwise (all-pairs) covering-array generator & verifier
//   - Runtime coverage evaluator comparing `window.__BRULION_QA_COVERAGE__` + sweep results
//     against every destination, settings section, overlay, chrome surface, and native check
//   - Markdown plan and Coverage Matrix report renderers for AI QA agents and CI artifacts
//
// Zero external dependencies (Node 22 stdlib only).

import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
export const DEFAULT_MANIFEST_PATH = path.resolve(HERE, '../mobile-surface-manifest.json');

export const BUCKETS = [
  { key: 'destinations', label: 'Destinations (views)', snapshotKey: 'destinations', platforms: null },
  { key: 'settingsSections', label: 'Settings sections', snapshotKey: 'settingsSections', platforms: null },
  { key: 'overlays', label: 'Shell overlays & modals', snapshotKey: 'overlays', platforms: null },
  { key: 'surfaces', label: 'Shell chrome surfaces', snapshotKey: 'surfaces', platforms: null },
  {
    key: 'menus',
    label: 'Hover controls, dropdowns, popovers & context menus',
    snapshotKey: 'menus',
    platforms: null,
  },
  { key: 'nativeAndroid', label: 'Native Android surfaces', snapshotKey: null, platforms: ['android'] },
  { key: 'nativeDesktop', label: 'Native Desktop surfaces', snapshotKey: null, platforms: ['desktop'] },
];

/** Effective automation mode of a manifest item for `platform` (`automatedByPlatform` overrides `automated`). */
export function effectiveAutomation(item, platform = 'android') {
  if (platform && item?.automatedByPlatform && typeof item.automatedByPlatform[platform] === 'string') {
    return item.automatedByPlatform[platform];
  }
  return item?.automated ?? 'agent';
}

/** Returns the active pairwise option matrix config for `platform`. */
export function optionMatrixForPlatform(manifest, platform = 'android') {
  if (platform === 'desktop' && manifest?.desktopOptionMatrix) {
    return manifest.desktopOptionMatrix;
  }
  return manifest?.optionMatrix ?? { dimensions: {}, probeDestinations: [] };
}

/** Loads and parses `tests/android/mobile-surface-manifest.json`. */
export async function loadSurfaceManifest(manifestPath = DEFAULT_MANIFEST_PATH) {
  const raw = await readFile(manifestPath, 'utf8');
  return JSON.parse(raw);
}

/**
 * Filters all manifest buckets by optional `domain`, `automated` mode(s), and `platform`.
 * Defaults to `platform: 'android'`.
 */
export function filterSurfaceEntries(manifest, { domain = null, automated = null, platform = 'android' } = {}) {
  const allowedAuto =
    automated === null
      ? null
      : new Set(Array.isArray(automated) ? automated : [automated]);

  if (domain && !manifest.domains.some((d) => d.id === domain)) {
    const valid = manifest.domains.map((d) => d.id).join(', ');
    throw new Error(`unknown QA domain "${domain}" (valid: ${valid})`);
  }

  const keep = (item) => {
    if (domain && item.domain !== domain) return false;
    if (platform && Array.isArray(item.platforms) && !item.platforms.includes(platform)) {
      return false;
    }
    const mode = effectiveAutomation(item, platform);
    if (allowedAuto && !allowedAuto.has(mode)) return false;
    return true;
  };

  const out = {};
  for (const bucket of BUCKETS) {
    if (platform && Array.isArray(bucket.platforms) && !bucket.platforms.includes(platform)) {
      out[bucket.key] = [];
      continue;
    }
    const list = Array.isArray(manifest[bucket.key]) ? manifest[bucket.key] : [];
    out[bucket.key] = list.filter(keep).map((item) => ({
      ...item,
      automated: effectiveAutomation(item, platform),
    }));
  }
  return out;
}

// --- 2-way pairwise (all-pairs) covering array ------------------------------------------------

function pairKey(d1, v1, d2, v2) {
  return `${d1}=${JSON.stringify(v1)}|${d2}=${JSON.stringify(v2)}`;
}

/**
 * Generates a compact, deterministic 2-way covering array (every pair of values across every
 * pair of dimensions appears in at least one configuration row).
 *
 * @param {Record<string, readonly unknown[]>} dimensions
 * @returns {Array<Record<string, unknown>>}
 */
export function generatePairwiseMatrix(dimensions) {
  const originalKeys = Object.keys(dimensions);
  if (originalKeys.length === 0) return [];
  for (const key of originalKeys) {
    if (!Array.isArray(dimensions[key]) || dimensions[key].length === 0) {
      throw new Error(`dimension "${key}" must be a non-empty array`);
    }
  }
  if (originalKeys.length === 1) {
    const [only] = originalKeys;
    return dimensions[only].map((value) => ({ [only]: value }));
  }

  // Order dimensions by descending cardinality so the largest pair sets anchor rows early.
  const ordered = [...originalKeys].sort((a, b) => {
    const diff = dimensions[b].length - dimensions[a].length;
    return diff !== 0 ? diff : a.localeCompare(b);
  });

  /** @type {Map<string, { d1: string, v1: unknown, d2: string, v2: unknown }>} */
  const uncovered = new Map();
  for (let i = 0; i < ordered.length; i += 1) {
    for (let j = i + 1; j < ordered.length; j += 1) {
      const d1 = ordered[i];
      const d2 = ordered[j];
      for (const v1 of dimensions[d1]) {
        for (const v2 of dimensions[d2]) {
          uncovered.set(pairKey(d1, v1, d2, v2), { d1, v1, d2, v2 });
        }
      }
    }
  }

  // Track usage counts per (dim, value) to break ties evenly across options.
  const valueUsage = new Map();
  const usageKey = (d, v) => `${d}=${JSON.stringify(v)}`;
  const getUsage = (d, v) => valueUsage.get(usageKey(d, v)) ?? 0;

  const rows = [];

  while (uncovered.size > 0) {
    // Seed the row with the first uncovered pair involving the two dimensions with the most
    // remaining uncovered pairs (deterministic iteration order).
    let seed = null;
    for (const pair of uncovered.values()) {
      seed = pair;
      break;
    }

    const row = new Map();
    row.set(seed.d1, seed.v1);
    row.set(seed.d2, seed.v2);

    // Fill every remaining dimension with the value maximizing newly covered pairs.
    for (const dim of ordered) {
      if (row.has(dim)) continue;
      let bestVal = dimensions[dim][0];
      let bestScore = -1;
      let bestUsage = Number.POSITIVE_INFINITY;

      for (const candidate of dimensions[dim]) {
        let score = 0;
        for (const [assignedDim, assignedVal] of row.entries()) {
          const [d1, v1, d2, v2] =
            ordered.indexOf(assignedDim) < ordered.indexOf(dim)
              ? [assignedDim, assignedVal, dim, candidate]
              : [dim, candidate, assignedDim, assignedVal];
          if (uncovered.has(pairKey(d1, v1, d2, v2))) {
            score += 1;
          }
        }
        const usage = getUsage(dim, candidate);
        if (score > bestScore || (score === bestScore && usage < bestUsage)) {
          bestScore = score;
          bestUsage = usage;
          bestVal = candidate;
        }
      }
      row.set(dim, bestVal);
    }

    // Mark all pairs covered by this row.
    for (let i = 0; i < ordered.length; i += 1) {
      for (let j = i + 1; j < ordered.length; j += 1) {
        const d1 = ordered[i];
        const d2 = ordered[j];
        uncovered.delete(pairKey(d1, row.get(d1), d2, row.get(d2)));
      }
    }
    for (const [d, v] of row.entries()) {
      valueUsage.set(usageKey(d, v), getUsage(d, v) + 1);
    }

    // Emit object in the caller's original key order.
    const formatted = {};
    for (const key of originalKeys) {
      formatted[key] = row.get(key);
    }
    rows.push(formatted);
  }

  return rows;
}

/**
 * Verifies 2-way pairwise coverage of `rows` against `dimensions`.
 * Returns `{ ok, totalPairs, coveredPairs, missingPairs }`.
 */
export function verifyPairwiseCoverage(dimensions, rows) {
  const keys = Object.keys(dimensions);
  if (keys.length === 0) {
    return { ok: true, totalPairs: 0, coveredPairs: 0, missingPairs: [] };
  }
  if (keys.length === 1) {
    const [only] = keys;
    const seen = new Set((rows ?? []).map((r) => JSON.stringify(r?.[only])));
    const missing = dimensions[only]
      .filter((v) => !seen.has(JSON.stringify(v)))
      .map((v) => `${only}=${JSON.stringify(v)}`);
    return {
      ok: missing.length === 0,
      totalPairs: dimensions[only].length,
      coveredPairs: dimensions[only].length - missing.length,
      missingPairs: missing,
    };
  }

  const required = new Set();
  for (let i = 0; i < keys.length; i += 1) {
    for (let j = i + 1; j < keys.length; j += 1) {
      const d1 = keys[i];
      const d2 = keys[j];
      for (const v1 of dimensions[d1]) {
        for (const v2 of dimensions[d2]) {
          required.add(pairKey(d1, v1, d2, v2));
        }
      }
    }
  }

  const seen = new Set();
  for (const row of rows ?? []) {
    if (!row || typeof row !== 'object') continue;
    for (let i = 0; i < keys.length; i += 1) {
      for (let j = i + 1; j < keys.length; j += 1) {
        const d1 = keys[i];
        const d2 = keys[j];
        if (!(d1 in row) || !(d2 in row)) continue;
        const k = pairKey(d1, row[d1], d2, row[d2]);
        if (required.has(k)) seen.add(k);
      }
    }
  }

  const missingPairs = [...required].filter((k) => !seen.has(k)).sort();
  return {
    ok: missingPairs.length === 0,
    totalPairs: required.size,
    coveredPairs: seen.size,
    missingPairs,
  };
}

// --- Popup / dropdown / popover geometry & reachability health --------------------------------

function normalizeRect(rect) {
  if (!rect || typeof rect !== 'object') return null;
  const left = Number.isFinite(rect.left) ? rect.left : Number(rect.x);
  const top = Number.isFinite(rect.top) ? rect.top : Number(rect.y);
  const width = Number.isFinite(rect.width)
    ? rect.width
    : Number.isFinite(rect.right) && Number.isFinite(left)
      ? rect.right - left
      : Number.NaN;
  const height = Number.isFinite(rect.height)
    ? rect.height
    : Number.isFinite(rect.bottom) && Number.isFinite(top)
      ? rect.bottom - top
      : Number.NaN;
  if (![left, top, width, height].every(Number.isFinite)) return null;
  return {
    left,
    top,
    right: left + width,
    bottom: top + height,
    width,
    height,
  };
}

/**
 * Evaluates whether an open menu, dropdown, popover, tooltip, or hover-revealed toolbar fits
 * cleanly inside the viewport without clipping, flips properly near bottom/right edges, and
 * exposes non-obscured interactive options.
 */
export function evaluatePopupHealth({
  objectName = 'popup',
  rect,
  viewport,
  anchorRect = null,
  placement = null,
  items = [],
  tolerancePx = 2,
  requireActionableItems = true,
  checkVerticalBounds = true,
  coveredBy = [],
  clippedByAncestors = [],
} = {}) {
  const box = normalizeRect(rect);
  const vw = Number(viewport?.width ?? 0);
  const vh = Number(viewport?.height ?? 0);
  const issues = [];
  const clippedEdges = [];

  if (!box || box.width <= 0 || box.height <= 0) {
    issues.push(`${objectName}: popup box is collapsed or missing (${JSON.stringify(rect)})`);
    return {
      ok: false,
      objectName,
      placement,
      clippedEdges,
      obscuredItems: [],
      coveredBy: [],
      clippedByAncestors: [],
      actionableCount: 0,
      flippedVertical: false,
      shiftedHorizontal: false,
      issues,
    };
  }

  if (vw > 0) {
    if (box.left < -tolerancePx) clippedEdges.push('left');
    if (box.right > vw + tolerancePx) clippedEdges.push('right');
  }
  if (checkVerticalBounds && vh > 0) {
    if (box.top < -tolerancePx) clippedEdges.push('top');
    if (box.bottom > vh + tolerancePx) clippedEdges.push('bottom');
  }
  if (clippedEdges.length > 0) {
    issues.push(
      `${objectName}: clipped past viewport ${clippedEdges.join('/')} edge(s) ` +
        `(rect ${Math.round(box.left)},${Math.round(box.top)}..${Math.round(box.right)},${Math.round(box.bottom)} ` +
        `in ${Math.round(vw)}x${Math.round(vh)})`,
    );
  }

  const anchor = normalizeRect(anchorRect);
  let flippedVertical = placement === 'above';
  let shiftedHorizontal = false;
  if (anchor && vh > 0 && checkVerticalBounds) {
    const wouldOverflowBottom = anchor.bottom + box.height > vh + tolerancePx;
    if (wouldOverflowBottom) {
      if (box.bottom <= anchor.top + tolerancePx || placement === 'above' || placement === 'sheet') {
        flippedVertical = true;
      } else if (clippedEdges.includes('bottom')) {
        issues.push(`${objectName}: failed to flip above anchor near bottom viewport edge`);
      }
    }
  }
  if (anchor && vw > 0) {
    const wouldOverflowRight = anchor.left + box.width > vw + tolerancePx;
    if (wouldOverflowRight && box.right <= vw + tolerancePx) {
      shiftedHorizontal = true;
    }
  }

  // Fixed chrome (the status bar, the phone's pill) drawn over the popup, and scrolling or clipping
  // ancestors that cut it off: the popup is inside the window and still not all there to touch.
  if (coveredBy.length > 0) {
    issues.push(`${objectName}: covered by fixed chrome (${coveredBy.join(', ')})`);
  }
  if (clippedByAncestors.length > 0) {
    issues.push(`${objectName}: clipped by an ancestor (${clippedByAncestors.join(', ')})`);
  }

  const obscuredItems = [];
  let actionableCount = 0;
  for (const item of items ?? []) {
    if (!item || item.visible === false) continue;
    if (item.onScreen !== false && item.obscured === true) {
      obscuredItems.push(item.objectName || item.text || item.type || 'item');
      continue;
    }
    if (item.enabled !== false) {
      actionableCount += 1;
    }
  }
  if (obscuredItems.length > 0) {
    issues.push(`${objectName}: obscured interactive option(s): ${obscuredItems.join(', ')}`);
  }
  if (requireActionableItems && actionableCount === 0) {
    issues.push(`${objectName}: no reachable actionable options inside open popup`);
  }

  return {
    ok: issues.length === 0,
    objectName,
    placement,
    clippedEdges,
    obscuredItems,
    coveredBy,
    clippedByAncestors,
    actionableCount,
    flippedVertical,
    shiftedHorizontal,
    issues,
  };
}

// --- Coverage evaluation ----------------------------------------------------------------------

/**
 * Evaluates actual QA session coverage against the canonical surface manifest.
 *
 * @param {object} manifest
 * @param {object | null} runtimeSnapshot  result of `window.__BRULION_QA_COVERAGE__.snapshot()`
 * @param {object} [extra]
 * @param {string | null} [extra.domain]
 * @param {string} [extra.platform]
 * @param {Array<{ bucket: string, id: string, status: 'PASS' | 'BUG' | 'BLOCKED', note?: string, screenshot?: string }>} [extra.probeResults]
 * @param {Array<Record<string, unknown>>} [extra.observedMatrixRows]
 * @param {Array<{ where: string, message: string }>} [extra.anomalies]
 * @param {{ findings: object[], newFindings: object[], allowed: object[], staleAllowEntries: object[] } | null} [extra.layout]
 *   the layout-health tracker's report (`createLayoutTracker(...).report()`), kept in the report
 */
export function evaluateCoverage(manifest, runtimeSnapshot, extra = {}) {
  const {
    domain = null,
    platform = 'android',
    probeResults = [],
    observedMatrixRows = [],
    anomalies = [],
    layout = null,
  } = extra;

  const filtered = filterSurfaceEntries(manifest, { domain, platform });
  const snap = runtimeSnapshot ?? {};

  // Index probe results by `bucket:id`.
  const probeByKey = new Map();
  for (const probe of probeResults) {
    probeByKey.set(`${probe.bucket}:${probe.id}`, probe);
  }

  const buckets = {};
  const totals = {
    total: 0,
    passed: 0,
    bugs: 0,
    blocked: 0,
    missing: 0,
    autoTotal: 0,
    autoPassed: 0,
    autoMissing: 0,
    agentMissing: 0,
  };

  for (const { key, label, snapshotKey } of BUCKETS) {
    const runtimeSet = new Set(snapshotKey && Array.isArray(snap[snapshotKey]) ? snap[snapshotKey] : []);
    const entries = filtered[key].map((item) => {
      const probe = probeByKey.get(`${key}:${item.id}`);
      const seenInRuntime = runtimeSet.has(item.id);
      let status;
      let note = probe?.note ?? '';

      if (probe?.status === 'BUG') {
        status = 'BUG';
      } else if (probe?.status === 'PASS' || seenInRuntime) {
        status = 'PASS';
        if (!note && seenInRuntime) note = 'Observed live via __BRULION_QA_COVERAGE__';
      } else if (probe?.status === 'BLOCKED') {
        status = 'BLOCKED';
      } else if (item.automated === 'device-only') {
        status = 'BLOCKED';
        note = 'Requires physical device / system UI interaction (device-only)';
      } else {
        status = 'MISSING';
        note =
          item.automated === 'auto'
            ? 'Not reached during automated sweep'
            : 'Requires agent interactive QA step';
      }

      totals.total += 1;
      if (status === 'PASS') totals.passed += 1;
      else if (status === 'BUG') totals.bugs += 1;
      else if (status === 'BLOCKED') totals.blocked += 1;
      else totals.missing += 1;

      if (item.automated === 'auto') {
        totals.autoTotal += 1;
        if (status === 'PASS') totals.autoPassed += 1;
        else if (status === 'MISSING') totals.autoMissing += 1;
      } else if (item.automated === 'agent' && status === 'MISSING') {
        totals.agentMissing += 1;
      }

      return {
        id: item.id,
        domain: item.domain,
        automated: item.automated,
        status,
        seenInRuntime,
        screenshot: probe?.screenshot ?? null,
        note,
        howToReach: item.howToReach ?? item.reach ?? '',
        optionsToCheck: item.optionsToCheck ?? [],
      };
    });

    buckets[key] = {
      label,
      total: entries.length,
      passed: entries.filter((e) => e.status === 'PASS').length,
      bugs: entries.filter((e) => e.status === 'BUG').length,
      blocked: entries.filter((e) => e.status === 'BLOCKED').length,
      missing: entries.filter((e) => e.status === 'MISSING').length,
      entries,
    };
  }

  // Pairwise appearance coverage: combine runtime appearances + explicit matrix probe rows.
  const combinedAppearanceRows = [
    ...(Array.isArray(snap.appearances) ? snap.appearances : []),
    ...observedMatrixRows,
  ];
  const activeMatrix = optionMatrixForPlatform(manifest, platform);
  const pairwise = verifyPairwiseCoverage(
    activeMatrix.dimensions ?? {},
    combinedAppearanceRows,
  );

  return {
    generatedAt: new Date().toISOString(),
    domain: domain ?? 'all',
    platform,
    totals,
    pairwise,
    buckets,
    anomalies,
    layout: layout ?? { findings: [], newFindings: [], allowed: [], staleAllowEntries: [] },
  };
}

/**
 * Whether a coverage report fails the layout gate: findings no allow-list entry excuses, or
 * entries nothing matched on a full run. Returns the reasons (empty when it passes).
 */
export function layoutGateFailures(report) {
  const failures = [];
  const fresh = report?.layout?.newFindings ?? [];
  const stale = report?.layout?.staleAllowEntries ?? [];
  if (fresh.length > 0) {
    failures.push(`${fresh.length} new layout finding(s) not in the reviewed allow-list`);
  }
  if (stale.length > 0) {
    failures.push(`${stale.length} stale layout allow-list entr${stale.length === 1 ? 'y' : 'ies'}`);
  }
  return failures;
}

// --- Markdown renderers -----------------------------------------------------------------------

const escapeCell = (value) => String(value ?? '').replaceAll('|', '\\|').replaceAll('\n', ' ');

/** Renders a domain-scoped QA plan + pairwise combination matrix in Markdown. */
export function renderQaPlanMarkdown(manifest, { domain = null, platform = 'android' } = {}) {
  const filtered = filterSurfaceEntries(manifest, { domain, platform });
  const activeMatrix = optionMatrixForPlatform(manifest, platform);
  const matrix = generatePairwiseMatrix(activeMatrix.dimensions);
  const dimNames = Object.keys(activeMatrix.dimensions);
  const fullCartesian = dimNames.reduce(
    (acc, k) => acc * activeMatrix.dimensions[k].length,
    1,
  );

  const titlePrefix = platform === 'desktop' ? 'Brulion Desktop QA Plan' : 'Brulion Mobile QA Plan';
  const lines = [
    `# ${titlePrefix} (${domain ?? 'all domains'} · ${platform})`,
    '',
    '## Domains',
    '',
    '| Domain | Scope | Auto | Agent | Device-only |',
    '|---|---|---|---|---|',
  ];

  const allItems = BUCKETS.flatMap((b) => filtered[b.key] ?? []);

  for (const d of manifest.domains) {
    if (domain && d.id !== domain) continue;
    const items = allItems.filter((it) => it.domain === d.id);
    if (!domain && items.length === 0) continue;
    const autoCount = items.filter((it) => it.automated === 'auto').length;
    const agentCount = items.filter((it) => it.automated === 'agent').length;
    const devCount = items.filter((it) => it.automated === 'device-only').length;
    lines.push(
      `| \`${d.id}\` | ${escapeCell(d.title)} | ${autoCount} | ${agentCount} | ${devCount} |`,
    );
  }

  lines.push(
    '',
    `## Pairwise option matrix (${matrix.length} profiles cover 100% of 2-way pairs vs ${fullCartesian} full Cartesian)`,
    '',
    `| # | ${dimNames.map(escapeCell).join(' | ')} |`,
    `|---|${dimNames.map(() => '---').join('|')}|`,
    ...matrix.map(
      (row, idx) => `| ${idx + 1} | ${dimNames.map((k) => escapeCell(row[k])).join(' | ')} |`,
    ),
  );

  for (const { key, label } of BUCKETS) {
    const items = filtered[key];
    if (items.length === 0) continue;
    lines.push(
      '',
      `## ${label} (${items.length})`,
      '',
      '| ID | Domain | Mode | Reach / TestID | Options & states to check |',
      '|---|---|---|---|---|',
    );
    for (const item of items) {
      const reach = item.testid
        ? `\`${item.testid}\`${item.howToReach ? ` (${item.howToReach})` : ''}`
        : item.howToReach || item.reach || '–';
      lines.push(
        `| \`${item.id}\` | \`${item.domain}\` | \`${item.automated}\` | ${escapeCell(reach)} | ${escapeCell((item.optionsToCheck ?? []).join('; '))} |`,
      );
    }
  }

  return `${lines.join('\n')}\n`;
}

/** Renders the Coverage Matrix report (ready for AI agent review or CI summary). */
export function renderCoverageReportMarkdown(report) {
  const { totals, pairwise, buckets, anomalies } = report;
  const pairPct =
    pairwise.totalPairs > 0
      ? Math.round((pairwise.coveredPairs / pairwise.totalPairs) * 100)
      : 100;

  const titlePrefix =
    report.platform === 'desktop'
      ? 'Brulion Desktop QA Coverage Report'
      : 'Brulion Mobile QA Coverage Report';
  const lines = [
    `# ${titlePrefix} (${report.domain} · ${report.platform})`,
    '',
    `- **Generated:** ${report.generatedAt}`,
    `- **Surfaces:** ${totals.passed}/${totals.total} passed · ${totals.bugs} bugs · ${totals.blocked} blocked · ${totals.missing} missing`,
    `- **Automated scope:** ${totals.autoPassed}/${totals.autoTotal} passed (${totals.autoMissing} missing)`,
    `- **Remaining for interactive agent pass:** ${totals.agentMissing} agent-tagged item(s)`,
    `- **Pairwise option pairs:** ${pairwise.coveredPairs}/${pairwise.totalPairs} (${pairPct}%)`,
    '',
    '## Bucket summary',
    '',
    '| Category | Passed | Bugs | Blocked | Missing | Total |',
    '|---|---|---|---|---|---|',
  ];

  for (const { key } of BUCKETS) {
    const b = buckets[key];
    if (!b || b.total === 0) continue;
    lines.push(`| ${b.label} | ${b.passed} | ${b.bugs} | ${b.blocked} | ${b.missing} | ${b.total} |`);
  }

  if (anomalies.length > 0) {
    lines.push('', '## Anomalies & runtime errors', '');
    for (const a of anomalies) {
      lines.push(`- **${escapeCell(a.where)}**: ${escapeCell(a.message)}`);
    }
  }

  const layout = report.layout ?? { findings: [], newFindings: [], allowed: [], staleAllowEntries: [] };
  lines.push(
    '',
    '## Layout findings (DESIGN.md)',
    '',
    `${layout.findings.length} finding(s): ${layout.newFindings.length} new, ${layout.allowed.length} allowed by ` +
      `\`tests/android/layout-health-allow.json\`, ${layout.staleAllowEntries.length} stale allow-list entr` +
      `${layout.staleAllowEntries.length === 1 ? 'y' : 'ies'}.`,
  );
  const shown = [
    ...layout.newFindings.map((f) => ({ ...f, status: '**NEW**' })),
    ...layout.allowed.map((f) => ({ ...f, status: 'allowed' })),
  ];
  if (shown.length > 0) {
    lines.push('', '| Surface | Kind | Status | Element | Detail | Rule |', '|---|---|---|---|---|---|');
    for (const f of shown.slice(0, 200)) {
      const detail = Object.entries(f.detail ?? {})
        .map(([k, v]) => `${k}=${v}`)
        .join(' ');
      lines.push(
        `| \`${escapeCell(f.surface)}\` | ${f.kind} | ${f.status} | ${escapeCell(f.objectName || f.text || '–')} | ${escapeCell(detail || f.text || '')} | ${escapeCell(f.rule ?? '')} |`,
      );
    }
    if (shown.length > 200) lines.push('', `… and ${shown.length - 200} more (see qa-report.json)`);
  }
  if (layout.staleAllowEntries.length > 0) {
    lines.push('', '### Stale allow-list entries (delete them)', '');
    for (const e of layout.staleAllowEntries) {
      lines.push(`- #${e.index} \`${e.kind}\` on \`${escapeCell(e.surface)}\`: \`${escapeCell(e.pattern)}\``);
    }
  }

  const unjudged = layout.unjudgedTargets ?? [];
  if (unjudged.length > 0) {
    lines.push('', `### Touch targets not judged: read partly out of view (${unjudged.length})`, '');
    for (const t of unjudged.slice(0, 50)) {
      lines.push(`- \`${escapeCell(t.surface)}\`: ${escapeCell(t.objectName || t.text || '–')}`);
    }
    if (unjudged.length > 50) lines.push(`- … and ${unjudged.length - 50} more (see qa-report.json)`);
  }

  if (pairwise.missingPairs.length > 0) {
    lines.push(
      '',
      `## Uncovered option pairs (${pairwise.missingPairs.length})`,
      '',
      ...pairwise.missingPairs.slice(0, 20).map((p) => `- \`${p}\``),
    );
    if (pairwise.missingPairs.length > 20) {
      lines.push(`- … and ${pairwise.missingPairs.length - 20} more`);
    }
  }

  for (const { key } of BUCKETS) {
    const b = buckets[key];
    if (b.entries.length === 0) continue;
    lines.push(
      '',
      `## ${b.label}`,
      '',
      '| ID | Domain | Mode | Status | Screenshot | Notes |',
      '|---|---|---|---|---|---|',
    );
    for (const e of b.entries) {
      lines.push(
        `| \`${e.id}\` | \`${e.domain}\` | \`${e.automated}\` | **${e.status}** | ${e.screenshot ? `\`${escapeCell(e.screenshot)}\`` : '–'} | ${escapeCell(e.note)} |`,
      );
    }
  }

  const remainingAgent = Object.entries(buckets).flatMap(([bucketKey, b]) =>
    b.entries
      .filter((e) => e.status === 'MISSING')
      .map((e) => ({ bucket: bucketKey, ...e })),
  );
  if (remainingAgent.length > 0) {
    lines.push('', '## Remaining checklist for AI agent', '');
    for (const item of remainingAgent) {
      lines.push(
        `- [ ] \`${item.bucket}/${item.id}\` (\`${item.domain}\`, ${item.automated}): ${item.howToReach || 'see manifest'} — check: ${(item.optionsToCheck ?? []).join('; ')}`,
      );
    }
  }

  return `${lines.join('\n')}\n`;
}
