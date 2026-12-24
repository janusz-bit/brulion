// SPDX-License-Identifier: MIT
//
// The Node side of the layout-health probe (`web/src/shell/layoutProbe.ts`), shared by the desktop
// sweep (`tests/desktop/lib/sweep.mjs`) and the Android sweep (`tests/android/lib/sweep.mjs`):
//   - the reviewed allow-list `tests/android/layout-health-allow.json`: its loader, its validation
//     against the surface manifest, and the matching of findings against it;
//   - `createLayoutTracker`: collects the findings of every health read of a sweep, tells the
//     sweep which are new (issues of the surface, so a BUG) and which entries went stale;
//   - `formatFinding` for the issue text.
//
// A finding is excused only by an entry here, with a reason and the named rule it breaks — never
// by changing the probe. The list only shrinks: an entry nothing matched fails a full run.
//
// Zero external dependencies (Node 22 stdlib only).

import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { BUCKETS } from './mobile-qa.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
export const DEFAULT_ALLOW_LIST_PATH = path.resolve(HERE, '../layout-health-allow.json');

export const FINDING_KINDS = ['contrast', 'target-size', 'focus-lost', 'hover-only', 'placeholder'];
const PLATFORMS = new Set(['desktop', 'android', 'any']);
/** A reason is a sentence, not a word: it has to tell a reviewer why the finding is accepted. */
export const MIN_REASON_LENGTH = 40;
const RULE_PREFIX = 'DESIGN.md';
/** Placeholders are a copy rule, not a design one (docs/UI-COPY.md). */
const COPY_RULE_PREFIX = 'docs/UI-COPY.md';

/** Loads `tests/android/layout-health-allow.json`. */
export async function loadLayoutAllowList(listPath = DEFAULT_ALLOW_LIST_PATH) {
  return JSON.parse(await readFile(listPath, 'utf8'));
}

const nfc = (value) => String(value ?? '').normalize('NFC');

function globToRegExp(glob) {
  const escaped = nfc(glob)
    .split('*')
    .map((part) => part.replace(/[.+?^${}()|[\]\\]/g, '\\$&'))
    .join('.*');
  return new RegExp(`^${escaped}$`);
}

/** The surfaces a finding may be attributed to: `<bucket>/<id>` of the manifest, or `matrix/<dest>`. */
function knownSurfaces(manifest) {
  const surfaces = new Set();
  for (const { key } of BUCKETS) {
    for (const item of manifest?.[key] ?? []) surfaces.add(`${key}/${item.id}`);
  }
  for (const dest of manifest?.destinations ?? []) surfaces.add(`matrix/${dest.id}`);
  return surfaces;
}

/**
 * Throws when the allow-list is malformed: an unknown kind, platform or surface, a pattern that
 * names no target (or two), a limit that is not a positive integer, a reason that is not a
 * sentence or repeats another entry's, a rule that is not named from DESIGN.md.
 */
export function validateLayoutAllowList(list, manifest) {
  if (!list || typeof list !== 'object' || list.version !== 1 || !Array.isArray(list.entries)) {
    throw new Error('layout-health allow-list: expected {"version": 1, "entries": [...]}');
  }
  const surfaces = knownSurfaces(manifest);
  const reasons = new Set();
  list.entries.forEach((entry, index) => {
    const where = `layout-health allow-list entry ${index}`;
    const fail = (message) => {
      throw new Error(`${where}: ${message}`);
    };
    if (!entry || typeof entry !== 'object') fail('is not an object');
    if (!FINDING_KINDS.includes(entry.kind)) {
      fail(`kind "${entry.kind}" is not one of ${FINDING_KINDS.join(', ')}`);
    }
    if (!PLATFORMS.has(entry.platform)) {
      fail(`platform "${entry.platform}" is not one of desktop, android, any`);
    }
    if (entry.surface !== '*' && !surfaces.has(entry.surface)) {
      fail(`surface "${entry.surface}" is neither "*", a manifest "<bucket>/<id>" nor "matrix/<destination>"`);
    }
    const hasName = typeof entry.objectName === 'string' && entry.objectName !== '';
    const hasText = typeof entry.text === 'string' && entry.text !== '';
    if (hasName === hasText) fail('needs exactly one of "objectName" (a glob with *) or "text" (exact)');
    if (entry.surface === '*' && hasName && /^\**$/.test(entry.objectName)) {
      fail('a "*" surface with an all-matching glob would excuse everything');
    }
    if (!Number.isInteger(entry.max) || entry.max < 1) fail('"max" must be an integer of 1 or more');
    if (entry.optional !== undefined && typeof entry.optional !== 'boolean') {
      fail('"optional" must be true or false');
    }
    if (entry.theme !== undefined && !['any', 'dark', 'light'].includes(entry.theme)) {
      fail(`theme "${entry.theme}" is not one of any, dark, light`);
    }
    if (typeof entry.reason !== 'string' || entry.reason.trim().length < MIN_REASON_LENGTH) {
      fail(`"reason" must be a sentence of at least ${MIN_REASON_LENGTH} characters`);
    }
    const reason = nfc(entry.reason).trim();
    if (reasons.has(reason)) fail('repeats the "reason" of another entry: say why this one differs');
    reasons.add(reason);
    const named =
      typeof entry.rule === 'string' &&
      (entry.rule.startsWith(RULE_PREFIX) ||
        (entry.kind === 'placeholder' && entry.rule.startsWith(COPY_RULE_PREFIX)));
    if (!named) {
      fail(
        `"rule" must name the DESIGN.md rule broken (starting with "${RULE_PREFIX}"` +
          `${entry.kind === 'placeholder' ? ` or "${COPY_RULE_PREFIX}"` : ''})`,
      );
    }
  });
  return list;
}

function entryMatches(entry, finding, ctx) {
  if (entry.kind !== finding.kind) return false;
  if (entry.platform !== 'any' && entry.platform !== ctx.platform) return false;
  if (entry.surface !== '*' && entry.surface !== ctx.surface) return false;
  if (entry.theme && entry.theme !== 'any' && entry.theme !== finding.theme) return false;
  if (typeof entry.objectName === 'string' && entry.objectName !== '') {
    return globToRegExp(entry.objectName).test(nfc(finding.objectName));
  }
  return nfc(entry.text) === nfc(finding.text);
}

/**
 * Splits the findings of one health read of `ctx.surface` into the allowed and the new ones. An
 * entry allows at most `max` findings in a read; the rest are new. `used` lists the entries that
 * excused something.
 */
export function classifyLayoutFindings(findings, ctx, list) {
  const entries = list?.entries ?? [];
  const taken = new Map();
  const newFindings = [];
  const allowed = [];
  for (const finding of findings ?? []) {
    const index = entries.findIndex(
      (entry, i) => entryMatches(entry, finding, ctx) && (taken.get(i) ?? 0) < entry.max,
    );
    if (index < 0) {
      newFindings.push(finding);
    } else {
      taken.set(index, (taken.get(index) ?? 0) + 1);
      allowed.push({ finding, entry: index });
    }
  }
  return { newFindings, allowed, used: [...taken.keys()] };
}

/**
 * Entries nothing matched. Only a full run (no `--domain`, the matrix on) can say so: a run of
 * one domain legitimately skips surfaces. Entries for the other platform are not judged, nor are
 * `optional` ones: what they excuse is on screen only at some times (an alarm that is pending),
 * and their reason says so.
 */
export function staleAllowEntries(list, usage, { platform, fullRun }) {
  if (!fullRun) return [];
  const used = new Set(usage);
  return (list?.entries ?? [])
    .map((entry, index) => ({ entry, index }))
    .filter(
      ({ entry, index }) =>
        (entry.platform === 'any' || entry.platform === platform) && entry.optional !== true && !used.has(index),
    )
    .map(({ entry, index }) => ({
      index,
      kind: entry.kind,
      surface: entry.surface,
      pattern: entry.objectName ?? entry.text,
      reason: entry.reason,
    }));
}

/** One line for the issue text of a surface. */
export function formatFinding(finding) {
  const d = finding.detail ?? {};
  const name = finding.objectName ? `${finding.objectName} ` : '';
  const quoted = finding.text ? `"${finding.text}"` : '';
  const where = [finding.theme, finding.language].filter(Boolean).join('/');
  let what;
  switch (finding.kind) {
    case 'contrast':
      what = `${d.ratio}:1 < ${d.threshold}:1${d.large ? ' (large text)' : ''}, text ${d.fg} on ${d.bg}`;
      break;
    case 'target-size':
      what = `${d.width}×${d.height} px < ${d.min} px`;
      break;
    case 'hover-only':
      what = `hidden by ${d.hiddenBy} until ${d.revealedBy}`;
      break;
    case 'placeholder':
      what = `unresolved {${d.placeholder}} in ${d.in}`;
      break;
    case 'focus-lost':
      what = `focus did not return to ${d.opener} after ${d.overlay} closed${d.openerConnected ? '' : ' (opener removed)'}`;
      break;
    default:
      what = JSON.stringify(d);
  }
  return `layout ${finding.kind}: ${name}${quoted} ${what}${where ? ` [${where}]` : ''}`.replace(/\s+/g, ' ');
}

/**
 * Collects the layout findings of one sweep. `read(surface, health)` takes the `layoutHealth` of
 * a health read and returns the issues (strings) for what is new; the focus findings it has seen
 * before (by `seq`) are not counted twice. `report()` is what `evaluateCoverage` takes as
 * `extra.layout`.
 */
export function createLayoutTracker({ list, platform, fullRun }) {
  const all = [];
  const newFindings = [];
  const allowed = [];
  const unjudged = new Map();
  const usage = new Set();
  let lastSeq = 0;

  const classify = (surface, findings) => {
    const result = classifyLayoutFindings(findings, { platform, surface }, list);
    for (const f of findings) all.push({ surface, ...f });
    for (const f of result.newFindings) newFindings.push({ surface, ...f });
    for (const a of result.allowed) allowed.push({ surface, entry: a.entry, ...a.finding });
    for (const i of result.used) usage.add(i);
    return result.newFindings.map(formatFinding);
  };

  return {
    /**
     * Forgets the focus findings a long-lived page already holds (an app that ran before this
     * sweep): only what happens during the sweep is the sweep's.
     */
    baseline(health) {
      for (const f of health?.findings ?? []) {
        if (f.kind === 'focus-lost') lastSeq = Math.max(lastSeq, f.seq);
      }
    },
    /** The newest focus `seq` seen: pass it to the page's `collectFocusFindings`. */
    get lastSeq() {
      return lastSeq;
    },
    /**
     * `kinds` limits the read to some kinds (after an overlay closed, only its focus matters: the
     * page behind it was judged when it was read).
     */
    read(surface, health, { kinds = null } = {}) {
      if (!health) return [];
      if (health.probeMissing) {
        const issue =
          'layout probe missing: the app does not offer window.__BRULION_QA_COVERAGE__.layoutProbe()';
        if (!newFindings.some((f) => f.kind === 'probe-missing' && f.surface === surface)) {
          newFindings.push({ kind: 'probe-missing', surface, text: issue });
        }
        return [issue];
      }
      // A check that ran out of time says nothing about the rest: that is no pass.
      const cut = [];
      if (!kinds && health.checks?.targets?.truncated) {
        const issue = `the check of touch targets was cut after ${health.checks.targets.scanned} controls`;
        cut.push(issue);
        if (!newFindings.some((f) => f.kind === 'probe-cut' && f.surface === surface)) {
          newFindings.push({ kind: 'probe-cut', surface, text: issue });
        }
      }
      // Neither is a target of which a part was out of view: no finding, and named in the report.
      for (const { objectName, text } of (!kinds && health.checks?.targets?.cut) || []) {
        unjudged.set(JSON.stringify([surface, objectName, text]), { surface, objectName, text });
      }
      const seen = (health.findings ?? []).filter((f) => {
        if (kinds && !kinds.includes(f.kind)) return false;
        return f.kind !== 'focus-lost' || f.seq > lastSeq;
      });
      for (const f of seen) {
        if (f.kind === 'focus-lost') lastSeq = Math.max(lastSeq, f.seq);
      }
      return [...cut, ...classify(surface, seen)];
    },
    report() {
      return {
        findings: all,
        newFindings,
        allowed,
        staleAllowEntries: staleAllowEntries(list, usage, { platform, fullRun }),
        unjudgedTargets: [...unjudged.values()],
      };
    },
  };
}

/**
 * Marks a surface a BUG for issues found after its result was written (a focus that did not
 * return once an overlay closed): the anomaly is recorded and the PASS becomes a BUG.
 */
export function applyLayoutIssues(probeResults, anomalies, bucket, id, issues) {
  if (!issues || issues.length === 0) return;
  for (const message of issues) anomalies.push({ where: `${bucket}/${id}`, message });
  const result = probeResults.find((r) => r.bucket === bucket && r.id === id);
  if (result) {
    result.note = result.status === 'PASS' ? issues.join(' | ') : `${result.note} | ${issues.join(' | ')}`;
    result.status = 'BUG';
  } else {
    probeResults.push({ bucket, id, status: 'BUG', note: issues.join(' | ') });
  }
}
