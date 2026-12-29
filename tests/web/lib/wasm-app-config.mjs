// SPDX-License-Identifier: MIT
// Zero-dependency configuration helpers for `tests/web/wasm-app.config.mjs` so worker resolution
// and spec-file matching can be unit-tested in `tests/scripts/tst_app_control_scenes.mjs` without
// installing `@playwright/test`.

export const WASM_APP_TEST_MATCH = 'wasm-app*.e2e.mjs';
export const DEFAULT_LOCAL_WORKERS = 1;
export const DEFAULT_CI_WORKERS = 4;
export const MAX_WEB_WORKERS = 16;

function isCiEnv(env) {
  const raw = env?.CI;
  if (!raw) return false;
  const normalized = String(raw).trim().toLowerCase();
  return normalized !== '' && normalized !== '0' && normalized !== 'false';
}

/**
 * Resolves Playwright worker count for the browser WASM E2E suite:
 * - Honors `BRULION_WEB_WORKERS` when set to a positive integer (clamped to `[1, MAX_WEB_WORKERS]`).
 * - Invalid, zero, negative, or non-integer values fall back safely to the environment default.
 * - Defaults conservatively to `1` locally (protecting low-RAM hosts like the Raspberry Pi 4) and
 *   scales up to `4` on multi-core CI runners (`CI=true`).
 */
export function resolveWasmAppWorkers(env = process.env) {
  const fallback = isCiEnv(env) ? DEFAULT_CI_WORKERS : DEFAULT_LOCAL_WORKERS;
  const raw = env?.BRULION_WEB_WORKERS;
  if (raw === undefined || raw === null) {
    return fallback;
  }
  const trimmed = String(raw).trim();
  if (!/^[1-9]\d*$/.test(trimmed)) {
    return fallback;
  }
  const parsed = Number.parseInt(trimmed, 10);
  if (!Number.isSafeInteger(parsed) || parsed < 1) {
    return fallback;
  }
  return Math.min(parsed, MAX_WEB_WORKERS);
}

/**
 * Matches a relative path under `tests/web/` against `WASM_APP_TEST_MATCH` (`wasm-app*.e2e.mjs`).
 * Ensures `clipper.e2e.mjs`, `publish.e2e.mjs`, helper modules, and legacy `*.spec.mjs` are never
 * selected by `wasm-app.config.mjs`.
 */
export function matchesWasmAppSpec(relativePath) {
  if (typeof relativePath !== 'string' || relativePath.includes('/') || relativePath.includes('\\')) {
    return false;
  }
  return /^wasm-app[^/\\]*\.e2e\.mjs$/.test(relativePath);
}
