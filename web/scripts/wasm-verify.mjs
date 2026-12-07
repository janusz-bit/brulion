#!/usr/bin/env node
/**
 * Optional browser WASM bundle verification & staging helper for `brulion-web`.
 *
 * Usage:
 *   npm run wasm:verify                    # Inspect `web/src/wasm/` & `web/dist/` readiness (non-fatal if WASM not built)
 *   node scripts/wasm-verify.mjs --strict  # Exit non-zero if `web/src/wasm/brulion_wasm.js` or `.wasm` is missing/invalid
 *   node scripts/wasm-verify.mjs --copy-to-dist  # Copy generated `web/src/wasm/` artifacts into `web/dist/wasm/`
 */

import { copyFileSync, existsSync, mkdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const SCRIPT_DIR = dirname(fileURLToPath(import.meta.url));
const WEB_ROOT = resolve(SCRIPT_DIR, '..');
const WASM_SRC_DIR = resolve(WEB_ROOT, 'src', 'wasm');
const DIST_DIR = resolve(WEB_ROOT, 'dist');
const DIST_WASM_DIR = resolve(DIST_DIR, 'wasm');

const JS_ENTRY = resolve(WASM_SRC_DIR, 'brulion_wasm.js');
const WASM_BIN = resolve(WASM_SRC_DIR, 'brulion_wasm_bg.wasm');

const args = new Set(process.argv.slice(2));
const strict = args.has('--strict');
const copyToDist = args.has('--copy-to-dist');

function formatKb(bytes) {
  return `${(bytes / 1024).toFixed(1)} KiB`;
}

const hasJs = existsSync(JS_ENTRY);
const hasWasm = existsSync(WASM_BIN);

if (!hasJs || !hasWasm) {
  const missing = [!hasJs && 'src/wasm/brulion_wasm.js', !hasWasm && 'src/wasm/brulion_wasm_bg.wasm'].filter(Boolean);
  const message =
    `[wasm:verify] Optional browser WASM bundle not generated yet (missing: ${missing.join(', ')}).\n` +
    `[wasm:verify] Standard Tauri v2 / Android WebView / mock preview builds work without it.\n` +
    `[wasm:verify] To build the browser WASM bundle, run: cd web && npm run wasm:build`;
  if (strict) {
    console.error(message);
    process.exit(1);
  }
  console.log(message);
  process.exit(0);
}

const jsSource = readFileSync(JS_ENTRY, 'utf8');
const requiredExports = ['WasmAppShell', 'install_global_bridge'];
const missingExports = requiredExports.filter((sym) => !jsSource.includes(sym));

if (missingExports.length > 0) {
  console.error(
    `[wasm:verify] Invalid brulion_wasm.js — missing expected exports: ${missingExports.join(', ')}`,
  );
  process.exit(1);
}

const wasmSize = statSync(WASM_BIN).size;
console.log(
  `[wasm:verify] Found valid brulion_wasm bundle (JS + ${formatKb(wasmSize)} WASM binary).`,
);

if (copyToDist) {
  if (!existsSync(DIST_DIR)) {
    console.error('[wasm:verify] Cannot copy to dist/wasm: run `npm run build` first.');
    process.exit(1);
  }
  mkdirSync(DIST_WASM_DIR, { recursive: true });
  copyFileSync(JS_ENTRY, resolve(DIST_WASM_DIR, 'brulion_wasm.js'));
  copyFileSync(WASM_BIN, resolve(DIST_WASM_DIR, 'brulion_wasm_bg.wasm'));
  console.log('[wasm:verify] Staged WASM bundle into dist/wasm/ for browser auto-boot.');
}
