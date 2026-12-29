// SPDX-License-Identifier: MIT
//
// Frame ring buffer, visual diffing, and self-contained HTML filmstrip reporting for the
// declarative `flow-spec.v1` warm-tab UI flow runner (`docs/UI-FLOW-SPEC.md` §4.4, Phase F3).
//
// Zero external dependencies (Node 22 stdlib only). Reuses `decodePng` / `encodePng` from
// `tests/desktop/lib/png.mjs` and `diffSets` / `comparePixels` / `buildLabel` / `writeLabel` /
// `renderDiffMarkdown` from `tests/desktop/lib/scenes.mjs` without duplicating pixel diff logic.

import fs from 'node:fs';
import path from 'node:path';
import { decodePng, encodePng, readPng } from '../../desktop/lib/png.mjs';
import {
  buildLabel,
  comparePixels,
  diffSets,
  renderDiffMarkdown,
  writeLabel,
} from '../../desktop/lib/scenes.mjs';

export const DEFAULT_RING_BUFFER_SIZE = 6;
export const VALID_FRAME_MODES = Object.freeze(['off', 'checkpoints', 'all']);

/** Fixed-capacity ring buffer keeping the last N step frames for automatic on-failure capture. */
export class FrameRingBuffer {
  /** @param {number} [capacity] */
  constructor(capacity = DEFAULT_RING_BUFFER_SIZE) {
    if (!Number.isInteger(capacity) || capacity < 1) {
      throw new RangeError(`Invalid ring buffer capacity '${String(capacity)}' (expected integer >= 1)`);
    }
    this.capacity = capacity;
    this._items = [];
  }

  get size() {
    return this._items.length;
  }

  /** Appends a frame entry, evicting the oldest entry when full. */
  push(entry) {
    if (this._items.length >= this.capacity) {
      this._items.shift();
    }
    this._items.push(entry);
  }

  /** Returns a shallow copy of buffered frames in chronological order. */
  snapshot() {
    return [...this._items];
  }

  /** Drains and returns all buffered frames in chronological order. */
  flush() {
    const out = this._items;
    this._items = [];
    return out;
  }

  clear() {
    this._items = [];
  }
}

/** Sanitizes a path segment for safe filenames inside `flow-report/`. */
export function sanitizeFrameSegment(raw, fallback = 'frame') {
  const cleaned = String(raw ?? '')
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9._-]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 64);
  return cleaned.length > 0 ? cleaned : fallback;
}

/** Builds a concise, human-readable step target label for filmstrip metadata overlays. */
export function formatStepTarget(step) {
  if (!step || typeof step !== 'object') return '';
  if (step.action === 'navigate') return step.section ? `${step.to}/${step.section}` : String(step.to ?? '');
  if (step.action === 'openSettingsSection') return String(step.section ?? '');
  if (step.action === 'captureFrame') return String(step.label ?? '');
  if (step.action === 'key') return String(step.sequence ?? '');
  if (step.action === 'assertVaultFile') return String(step.path ?? '');
  if (step.action === 'scroll') return `${step.direction ?? 'down'}${step.objectName ? ` (${step.objectName})` : ''}`;
  if (step.objectName) return String(step.objectName);
  if (step.selector) return String(step.selector);
  if (step.label) return String(step.label);
  if (step.type) return String(step.type);
  if (step.route) return String(step.route);
  if (step.text !== undefined) return String(step.text).slice(0, 40);
  return '';
}

/**
 * Formats the canonical filmstrip metadata overlay (`docs/UI-FLOW-SPEC.md` §3.4):
 * `Flow / Fixture / Step NNN Action: target`
 */
export function formatFrameOverlayLabel({ flowId, fixture, stepIndex, action, target = '' }) {
  const stepNum = String(Math.max(0, Number(stepIndex ?? 0)) + 1).padStart(3, '0');
  const suffix = target ? `: ${target}` : '';
  return `${flowId} / ${fixture} / Step ${stepNum} ${action}${suffix}`;
}

/** Builds a deterministic, collision-free frame key (without `.png` extension). */
export function buildFrameKey({ flowId, stepIndex, label }) {
  const stepNum = String(Math.max(0, Number(stepIndex ?? 0)) + 1).padStart(3, '0');
  const safeFlow = sanitizeFrameSegment(flowId, 'flow');
  const safeLabel = sanitizeFrameSegment(label || `step-${stepNum}`, `step-${stepNum}`);
  return `${safeFlow}--step-${stepNum}--${safeLabel}`;
}

/** Parses `--frames` / `--frames=all` / `--frames=checkpoints` / `--frames=off`. */
export function parseFramesMode(rawValue) {
  if (rawValue === undefined || rawValue === null || rawValue === false || rawValue === 'off') {
    return 'off';
  }
  if (rawValue === true || rawValue === 'checkpoints' || rawValue === '') {
    return 'checkpoints';
  }
  if (rawValue === 'all') {
    return 'all';
  }
  throw new RangeError(
    `Invalid --frames mode '${String(rawValue)}' (expected off, checkpoints, or all)`,
  );
}

/** Writes a PNG buffer plus its `scenes.mjs` label sidecar (`<key>.png.json`). */
export function writeLabeledFrame({ framesDir, frame, lang = 'pl', theme = 'dark', takenAt }) {
  fs.mkdirSync(framesDir, { recursive: true });
  const key = frame.key || buildFrameKey(frame);
  const pngPath = path.join(framesDir, `${key}.png`);
  fs.writeFileSync(pngPath, frame.pngBuffer);
  const info = readPng(frame.pngBuffer);
  const pixels = `${info.width}x${info.height}`;
  const label = buildLabel({
    key,
    scene: sanitizeFrameSegment(frame.label || frame.action || 'step', 'step'),
    theme: theme === 'light' ? 'light' : 'dark',
    lang: lang === 'en' || lang === 'de' ? lang : 'pl',
    requested: frame.viewport || pixels,
    pixels,
    source: 'browser-build',
    commit: null,
    runtime: { os: process.platform, arch: process.arch, distro: null, wrapped: 'none', display: null },
    takenAt,
    tool: 'tests/web/flow-runner.mjs',
  });
  writeLabel(pngPath, label);
  return {
    key,
    fileName: `${key}.png`,
    pngPath,
    width: info.width,
    height: info.height,
  };
}

/**
 * Compares captured frame PNGs against a baseline PNG directory using `tests/desktop/lib/scenes.mjs`.
 *
 * - Writes `actualDir/<key>.png` + sidecar labels.
 * - Ensures any unlabelled baseline PNG in `baselineDir` is still comparable (copies raw baseline
 *   PNGs into a staging dir with matching `browser-build` sidecars if missing labels, leaving the
 *   user's `baselineDir` completely untouched).
 * - Emits `<key>.diff.png` (and copies the first changed diff to `diff.png` for convenience),
 *   `diff.json`, and `diff.md` inside `outDir`.
 */
export function compareCapturedFrames({
  frames,
  baselineDir,
  outDir,
  tolerance = 0,
  lang = 'pl',
  theme = 'dark',
}) {
  if (!Number.isInteger(tolerance) || tolerance < 0 || tolerance > 255) {
    throw new RangeError(`Invalid visual-diff tolerance '${String(tolerance)}' (expected 0..255)`);
  }
  fs.mkdirSync(outDir, { recursive: true });
  const actualDir = path.join(outDir, 'actual');
  const diffDir = path.join(outDir, 'diff');
  const stagedBaselineDir = path.join(outDir, '.baseline-staged');
  fs.mkdirSync(actualDir, { recursive: true });
  fs.mkdirSync(diffDir, { recursive: true });

  const writtenByKey = new Map();
  for (const frame of frames) {
    const written = writeLabeledFrame({
      framesDir: actualDir,
      frame,
      lang: frame.appearance?.language ?? lang,
      theme: frame.appearance?.theme ?? theme,
    });
    writtenByKey.set(written.key, written);
  }

  // Stage baseline directory with sidecar labels if any baseline PNG lacks `.png.json`.
  const hasBaselineDir = Boolean(baselineDir) && fs.existsSync(baselineDir) && fs.statSync(baselineDir).isDirectory();
  if (!hasBaselineDir) {
    const entries = [...writtenByKey.keys()].sort().map((key) => ({ key, status: 'added' }));
    const counts = { changed: 0, 'size-changed': 0, added: entries.length, removed: 0, identical: 0 };
    const result = {
      ok: true,
      baselineMissing: true,
      tolerance,
      errors: [],
      entries,
      warnings: baselineDir
        ? [{ key: '*', text: `baseline directory '${baselineDir}' not found; recorded ${entries.length} frame(s)` }]
        : [],
      counts,
      primaryDiffPicture: null,
      diffDir,
    };
    fs.writeFileSync(path.join(outDir, 'diff.json'), `${JSON.stringify(result, null, 2)}\n`, 'utf8');
    fs.writeFileSync(path.join(outDir, 'diff.md'), renderDiffMarkdown(result, { tolerance }), 'utf8');
    return result;
  }

  fs.mkdirSync(stagedBaselineDir, { recursive: true });
  for (const entry of fs.readdirSync(baselineDir).sort()) {
    if (!entry.endsWith('.png')) continue;
    const srcPng = path.join(baselineDir, entry);
    const dstPng = path.join(stagedBaselineDir, entry);
    const bytes = fs.readFileSync(srcPng);
    fs.writeFileSync(dstPng, bytes);
    const srcLabel = `${srcPng}.json`;
    if (fs.existsSync(srcLabel)) {
      fs.copyFileSync(srcLabel, `${dstPng}.json`);
    } else {
      const info = readPng(bytes);
      const key = entry.slice(0, -4);
      const label = buildLabel({
        key,
        scene: sanitizeFrameSegment(key, 'baseline'),
        theme: 'dark',
        lang: 'pl',
        requested: `${info.width}x${info.height}`,
        pixels: `${info.width}x${info.height}`,
        source: 'browser-build',
        commit: null,
        runtime: { os: process.platform, arch: process.arch, distro: null, wrapped: 'none', display: null },
        tool: 'tests/web/flow-runner.mjs',
      });
      writeLabel(dstPng, label);
    }
  }

  const diffResult = diffSets(stagedBaselineDir, actualDir, { outDir: diffDir, tolerance });

  let primaryDiffPicture = null;
  const firstChanged = diffResult.entries.find((e) => e.status === 'changed' && e.diffPicture);
  if (firstChanged) {
    const src = path.join(diffDir, firstChanged.diffPicture);
    const topLevelDiff = path.join(outDir, 'diff.png');
    fs.copyFileSync(src, topLevelDiff);
    primaryDiffPicture = 'diff.png';
  }

  const hasRegression =
    diffResult.errors.length > 0 ||
    (diffResult.counts.changed ?? 0) > 0 ||
    (diffResult.counts['size-changed'] ?? 0) > 0 ||
    (diffResult.counts.removed ?? 0) > 0;

  const summary = {
    ok: !hasRegression,
    baselineMissing: false,
    tolerance,
    ...diffResult,
    primaryDiffPicture,
    diffDir,
  };

  fs.writeFileSync(path.join(outDir, 'diff.json'), `${JSON.stringify(summary, null, 2)}\n`, 'utf8');
  fs.writeFileSync(path.join(outDir, 'diff.md'), renderDiffMarkdown(diffResult, { tolerance }), 'utf8');

  // Remove staging directory so report stays clean.
  fs.rmSync(stagedBaselineDir, { recursive: true, force: true });

  return summary;
}

/**
 * Convenience helper to compare two in-memory PNG buffers directly using `scenes.mjs::comparePixels`
 * and encode the diff PNG buffer. Useful for unit tests and single-frame comparisons.
 */
export function diffPngBuffers(beforeBytes, afterBytes, { tolerance = 0 } = {}) {
  const before = decodePng(beforeBytes);
  const after = decodePng(afterBytes);
  if (before.width !== after.width || before.height !== after.height) {
    return {
      status: 'size-changed',
      sizes: { before: `${before.width}x${before.height}`, after: `${after.width}x${after.height}` },
      changedPixels: null,
      ratio: null,
      bbox: null,
      diffPngBuffer: null,
    };
  }
  const compared = comparePixels(before, after, tolerance);
  if (compared.changed === 0) {
    return {
      status: 'identical',
      changedPixels: 0,
      ratio: 0,
      bbox: null,
      diffPngBuffer: null,
    };
  }
  return {
    status: 'changed',
    changedPixels: compared.changed,
    ratio: compared.changed / compared.total,
    bbox: compared.bbox,
    diffPngBuffer: encodePng({
      width: before.width,
      height: before.height,
      channels: 3,
      data: compared.diff,
    }),
  };
}

function escapeHtml(value) {
  return String(value ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

/**
 * Renders a self-contained HTML filmstrip report (`flow-report/filmstrip.html`) with per-step
 * metadata overlays (`Flow / Fixture / Step NNN Action: target`), failure highlights, timings,
 * and side-by-side visual diff previews when `--visual-diff` ran.
 */
export function renderFilmstripHtml({
  report,
  frames = [],
  visualDiff = null,
  baselineRelPrefix = 'baseline',
  title = 'Brulion UI Flow Filmstrip',
}) {
  const diffByKey = new Map();
  if (visualDiff?.entries) {
    for (const entry of visualDiff.entries) {
      diffByKey.set(entry.key, entry);
    }
  }

  const totalFrames = frames.length;
  const failedFrames = frames.filter((f) => f.failed).length;
  const changedCount = visualDiff?.counts?.changed ?? 0;

  const cardsHtml = frames
    .map((frame) => {
      const overlay =
        frame.overlay ||
        formatFrameOverlayLabel({
          flowId: frame.flowId,
          fixture: frame.fixture,
          stepIndex: frame.stepIndex,
          action: frame.action,
          target: frame.target ?? '',
        });
      const diffEntry = diffByKey.get(frame.key);
      const diffStatus = diffEntry?.status ?? null;
      const statusClass = frame.failed
        ? 'card--fail'
        : diffStatus === 'changed' || diffStatus === 'size-changed'
          ? 'card--diff'
          : 'card--ok';
      const badgeText = frame.failed
        ? 'FAIL'
        : diffStatus === 'changed'
          ? `DIFF ${((diffEntry.ratio ?? 0) * 100).toFixed(2)}%`
          : diffStatus === 'size-changed'
            ? 'SIZE CHANGED'
            : diffStatus === 'identical'
              ? 'IDENTICAL'
              : frame.trigger === 'ring-buffer'
                ? 'RING'
                : 'FRAME';

      const imgSrc = frame.relPath ? escapeHtml(frame.relPath) : '';
      const diffBlock =
        diffEntry?.status === 'changed' && diffEntry.diffPicture
          ? `<div class="diff-strip">
               <figure><figcaption>Baseline</figcaption><img src="${escapeHtml(`${baselineRelPrefix}/${frame.key}.png`)}" alt="Baseline ${escapeHtml(frame.key)}" loading="lazy"></figure>
               <figure><figcaption>Actual</figcaption><img src="${imgSrc}" alt="Actual ${escapeHtml(frame.key)}" loading="lazy"></figure>
               <figure><figcaption>Diff (${escapeHtml(diffEntry.changedPixels)} px)</figcaption><img src="${escapeHtml(`diff/${diffEntry.diffPicture}`)}" alt="Diff ${escapeHtml(frame.key)}" loading="lazy"></figure>
             </div>`
          : imgSrc
            ? `<div class="frame-img-wrap"><img src="${imgSrc}" alt="${escapeHtml(overlay)}" loading="lazy"></div>`
            : '';

      const metaLine = [
        frame.viewport ? `vp ${frame.viewport}` : null,
        typeof frame.durationMs === 'number' ? `${Math.round(frame.durationMs)} ms` : null,
        frame.label ? `label: ${frame.label}` : null,
      ]
        .filter(Boolean)
        .join(' · ');

      const violationsHtml =
        Array.isArray(frame.violations) && frame.violations.length > 0
          ? `<ul class="violations">${frame.violations.map((v) => `<li>${escapeHtml(v)}</li>`).join('')}</ul>`
          : '';

      return `<article class="card ${statusClass}" data-flow="${escapeHtml(frame.flowId)}" data-key="${escapeHtml(frame.key)}">
        <header class="card__head">
          <div class="overlay">${escapeHtml(overlay)}</div>
          <span class="badge">${escapeHtml(badgeText)}</span>
        </header>
        ${diffBlock}
        <footer class="card__foot">
          <span>${escapeHtml(metaLine)}</span>
        </footer>
        ${violationsHtml}
      </article>`;
    })
    .join('\n');

  const diffBanner = visualDiff
    ? `<div class="summary-pill ${visualDiff.ok ? 'pill--ok' : 'pill--fail'}">Visual diff: ${changedCount} changed · ${visualDiff.counts?.identical ?? 0} identical · tol ${visualDiff.tolerance}</div>`
    : '';

  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escapeHtml(title)}</title>
<style>
  :root {
    color-scheme: dark;
    --bg: #0e0e11;
    --surface: #16161b;
    --border: #2a2a33;
    --fg: #f0f0f5;
    --muted: #9898a6;
    --ok: #3fbf7f;
    --warn: #e5a93b;
    --fail: #ef5368;
    --accent: #ef7055;
  }
  * { box-sizing: border-box; }
  body {
    margin: 0;
    padding: 20px;
    background: var(--bg);
    color: var(--fg);
    font-family: ui-sans-serif, system-ui, -apple-system, sans-serif;
    line-height: 1.45;
  }
  header.page-head {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 18px;
    padding-bottom: 12px;
    border-bottom: 1px solid var(--border);
  }
  h1 { margin: 0; font-size: 18px; letter-spacing: -0.01em; }
  .pills { display: flex; flex-wrap: wrap; gap: 8px; font-size: 12px; }
  .summary-pill {
    padding: 3px 10px;
    border-radius: 999px;
    background: var(--surface);
    border: 1px solid var(--border);
    color: var(--muted);
  }
  .pill--ok { border-color: var(--ok); color: var(--ok); }
  .pill--fail { border-color: var(--fail); color: var(--fail); }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(460px, 1fr));
    gap: 16px;
  }
  .card {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 10px;
    overflow: hidden;
  }
  .card--fail { border-color: var(--fail); }
  .card--diff { border-color: var(--warn); }
  .card__head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 9px 12px;
    background: rgba(255, 255, 255, 0.03);
    border-bottom: 1px solid var(--border);
  }
  .overlay {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 12px;
    color: var(--fg);
    overflow-wrap: anywhere;
  }
  .badge {
    flex: 0 0 auto;
    font-size: 11px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: 999px;
    border: 1px solid var(--border);
    color: var(--muted);
  }
  .card--ok .badge { border-color: var(--ok); color: var(--ok); }
  .card--fail .badge { border-color: var(--fail); color: var(--fail); }
  .card--diff .badge { border-color: var(--warn); color: var(--warn); }
  .frame-img-wrap { padding: 8px; background: #09090c; }
  .frame-img-wrap img { display: block; width: 100%; height: auto; border-radius: 4px; }
  .diff-strip {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 6px;
    padding: 8px;
    background: #09090c;
  }
  .diff-strip figure { margin: 0; }
  .diff-strip figcaption { font-size: 11px; color: var(--muted); margin-bottom: 4px; }
  .diff-strip img { display: block; width: 100%; height: auto; border-radius: 4px; }
  .card__foot {
    padding: 7px 12px;
    font-size: 11px;
    color: var(--muted);
    border-top: 1px solid var(--border);
  }
  ul.violations {
    margin: 0;
    padding: 8px 24px 10px;
    color: var(--fail);
    font-size: 12px;
    border-top: 1px solid rgba(239, 83, 104, 0.25);
    background: rgba(239, 83, 104, 0.06);
  }
</style>
</head>
<body>
  <header class="page-head">
    <h1>${escapeHtml(title)}</h1>
    <div class="pills">
      <div class="summary-pill ${report?.ok ? 'pill--ok' : 'pill--fail'}">${report?.ok ? 'PASS' : 'FAIL'} · ${report?.passedFlows ?? 0}/${report?.totalFlows ?? 0} flows</div>
      <div class="summary-pill">${totalFrames} frame(s) · ${failedFrames} failed</div>
      ${diffBanner}
    </div>
  </header>
  <main class="grid">
    ${cardsHtml || '<p style="color:var(--muted)">No frames captured.</p>'}
  </main>
</body>
</html>
`;
}

/** Writes `flow-report/filmstrip.html` and returns the output path. */
export function writeFilmstripReport({ reportDir, report, frames, visualDiff = null, baselineDir = null }) {
  fs.mkdirSync(reportDir, { recursive: true });
  const baselineRelPrefix = baselineDir
    ? path.relative(reportDir, baselineDir).replaceAll('\\', '/') || '.'
    : 'baseline';
  const html = renderFilmstripHtml({ report, frames, visualDiff, baselineRelPrefix });
  const outPath = path.join(reportDir, 'filmstrip.html');
  fs.writeFileSync(outPath, html, 'utf8');
  return outPath;
}
