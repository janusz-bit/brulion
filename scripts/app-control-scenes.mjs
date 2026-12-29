#!/usr/bin/env node
// SPDX-License-Identifier: MIT
//
// The scene runner behind `scripts/app-control.sh scenes | diff | label` (Node 22, standard library
// only; run it through that script, which also fetches a CI build for `--pr`).
//
//   scenes <scenes.json> --out DIR [--app FILE] [--cli FILE] [--lang pl|en|de] [--build-json FILE]
//       Starts the app once per window size (one instance at a time, named sc-<W>x<H>), connects
//       once over its persistent Control socket (`tests/desktop/lib/control.mjs`), and in each
//       theme and scene runs the scene's steps and takes the picture:
//       DIR/<scene>--<theme>--<WxH>.png, its label DIR/<same>.png.json (what the picture shows, its
//       source, commit, size, theme and runtime) and DIR/manifest.json.
//   diff <before> <after> --out DIR [--tolerance N] [--fail-on-change]
//       Pairs the pictures of two such folders by name and writes DIR/diff.json, DIR/diff.md and a
//       DIR/<key>.diff.png per changed picture. Exit 2 on a missing or false label.
//   label <file.png> --source browser-build|mock [--theme dark|light] [--scene N] [--lang L]
//       Writes the label of a picture taken some other way (never `real-app`).
//   validate <scenes.json>
//       Checks a scene list and prints its shots.
//
// Exit codes: 0 done, 1 a scene or the app failed, 2 wrong use or a bad scene list or label.
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { writeQaVaultToDir } from '../tests/android/lib/qa-vault.mjs';
import { Control, ControlError } from '../tests/desktop/lib/control.mjs';
import { readPng } from '../tests/desktop/lib/png.mjs';
import {
  buildInfo,
  buildLabel,
  commitInfo,
  diffSets,
  labelPicture,
  planShots,
  renderDiffMarkdown,
  runtimeInfo,
  sha256File,
  validateScenes,
  writeLabel,
  SceneError,
} from '../tests/desktop/lib/scenes.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const control = path.join(root, 'scripts', 'app-control.sh');
const SEED_PAGE = 'Projekty/Brulion QA Przegląd';
/** The theme switch's veil animation (320 ms) must be over before a picture (tests/desktop/lib/sweep.mjs). */
const THEME_SETTLE_MS = 400;
const IDLE_TIMEOUT_MS = 8000;
const DEFAULT_CALL_TIMEOUT_MS = 20_000;
const CONTROL_CLIENT_NAME = 'app-control-scenes';

class Usage extends Error {}
class Failure extends Error {}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function parseOptions(args, { values = [], flags = [], positional = 0 }) {
  const options = {};
  const rest = [];
  for (let at = 0; at < args.length; at += 1) {
    const arg = args[at];
    if (values.includes(arg)) {
      if (at + 1 >= args.length) {
        throw new Usage(`${arg} requires an argument`);
      }
      options[arg.slice(2)] = args[(at += 1)];
    } else if (flags.includes(arg)) {
      options[arg.slice(2)] = true;
    } else if (arg.startsWith('--')) {
      throw new Usage(`unknown option ${arg}`);
    } else {
      rest.push(arg);
    }
  }
  if (rest.length !== positional) {
    throw new Usage(`expected ${positional} argument(s), got ${rest.length}`);
  }
  return { options, rest };
}

/** `scripts/app-control.sh <args>`: its exit status and everything it printed. */
function appControl(args) {
  const done = spawnSync('bash', [control, ...args], { encoding: 'utf8', timeout: 240_000, maxBuffer: 1 << 26 });
  return { status: done.status, out: `${done.stdout ?? ''}${done.stderr ?? ''}`, stdout: done.stdout ?? '' };
}

/** Fallback for non-Control CLI subcommands (e.g. single-instance socket verbs like `app today`). */
function cliOnce(name, args) {
  const done = appControl(['cli', '--name', name, ...args]);
  let answer = null;
  try {
    answer = JSON.parse(done.stdout);
  } catch {
    // Not JSON (an error text): `done.out` shows it.
  }
  return { ...done, answer };
}

function resolveControlSocket(name) {
  const done = appControl(['env', '--name', name]);
  if (done.status !== 0) {
    throw new Failure(`instance ${name}: \`scripts/app-control.sh env\` exited ${done.status}\n${done.out.trim()}`);
  }
  const line = done.stdout.split(/\r?\n/).find((entry) => entry.startsWith("export BRULION_APP_INSTANCE='"));
  if (!line || !line.endsWith("'")) {
    throw new Failure(`instance ${name}: \`scripts/app-control.sh env\` did not report BRULION_APP_INSTANCE\n${done.out.trim()}`);
  }
  const instance = line.slice("export BRULION_APP_INSTANCE='".length, -1).replaceAll("'\\''", "'");
  return `${instance}-control`;
}

// ---- Translating `brulion-cli app …` steps to Control JSON-RPC ---------------------------------

const OPTION_ALIASES = {
  'object-name': 'objectName',
  objectName: 'objectName',
  'block-id': 'blockId',
  blockId: 'blockId',
  'include-hidden': 'includeHidden',
  includeHidden: 'includeHidden',
  'hold-ms': 'holdMs',
  holdMs: 'holdMs',
};

function canonicalOption(rawName) {
  return OPTION_ALIASES[rawName] ?? rawName;
}

function parseStepArgs(args, { values = [], ints = [], flags = [] } = {}) {
  const valueSet = new Set(values);
  const intSet = new Set(ints);
  const flagSet = new Set(flags);
  const opts = {};
  const positional = [];
  let afterDoubleDash = false;

  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i];
    if (afterDoubleDash || !arg.startsWith('--')) {
      positional.push(arg);
      continue;
    }
    if (arg === '--') {
      afterDoubleDash = true;
      continue;
    }
    const eq = arg.indexOf('=');
    const rawKey = eq === -1 ? arg.slice(2) : arg.slice(2, eq);
    const key = canonicalOption(rawKey);
    if (flagSet.has(key)) {
      if (eq !== -1) {
        return null;
      }
      opts[key] = true;
      continue;
    }
    if (valueSet.has(key) || intSet.has(key)) {
      let val;
      if (eq !== -1) {
        val = arg.slice(eq + 1);
      } else {
        if (i + 1 >= args.length) {
          return null;
        }
        val = args[(i += 1)];
      }
      if (intSet.has(key)) {
        const parsed = Number.parseInt(val, 10);
        if (!Number.isFinite(parsed) || !/^-?\d+$/.test(val.trim())) {
          return null;
        }
        opts[key] = parsed;
      } else {
        opts[key] = val;
      }
      continue;
    }
    // Unknown option: fall back cleanly to `brulion-cli`.
    return null;
  }

  return { opts, positional };
}

function parsePointWord(word) {
  const m = /^\s*(-?\d+(?:\.\d+)?)\s*(?:[,x]\s*|\s+)(-?\d+(?:\.\d+)?)\s*$/.exec(word);
  if (!m) return null;
  const x = Number(m[1]);
  const y = Number(m[2]);
  return Number.isFinite(x) && Number.isFinite(y) ? { x, y } : null;
}

function targetFromWord(word) {
  const trimmed = word.trim();
  if (!trimmed) return {};
  if (/^h\d+$/.test(trimmed)) return { handle: trimmed };
  const point = parsePointWord(trimmed);
  if (point) return point;
  return { text: trimmed };
}

function parseJsonWord(word) {
  const trimmed = word.trim();
  if (!trimmed) return undefined;
  try {
    return JSON.parse(trimmed);
  } catch {
    return trimmed;
  }
}

function parseRouteArg(raw) {
  const trimmed = raw.trim();
  if (trimmed.startsWith('{')) {
    const parsed = JSON.parse(trimmed);
    if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) {
      throw new Failure(`route must be a view name or a JSON object, got ${JSON.stringify(raw)}`);
    }
    return parsed;
  }
  return trimmed;
}

function buildPointerParams(opts, positional, extra = {}) {
  const targetWord = positional.join(' ').trim();
  const params = targetFromWord(targetWord);
  for (const key of ['handle', 'text', 'objectName', 'type', 'button', 'modifiers', 'device']) {
    if (opts[key] !== undefined) params[key] = opts[key];
  }
  if (opts.x !== undefined || opts.y !== undefined) {
    params.x = opts.x ?? 0;
    params.y = opts.y ?? 0;
  }
  if (opts.exact) params.exact = true;
  Object.assign(params, extra);
  return params;
}

/**
 * Translates a scene step (`["app", verb, ...args]`) to a Control JSON-RPC call
 * `{ method, params, timeoutMs, checkLuauOk? }`, mirroring `rust/crates/brulion-cli/src/commands/app.rs`.
 * Returns `null` for non-Control CLI subcommands (e.g. single-instance `app today`, `app open capture`,
 * `app capture` without text, `app chat …`, `--file`/`--stdin`, or unknown verbs/flags) so the caller
 * falls back to `brulion-cli` without losing compatibility.
 */
export function translateAppStep(step) {
  if (!Array.isArray(step) || step.length < 2 || step[0] !== 'app') {
    return null;
  }
  const [, verb, ...rest] = step;

  switch (verb) {
    case 'state':
    case 'commands':
    case 'settings':
    case 'extensions':
    case 'reload':
    case 'changes': {
      const parsed = parseStepArgs(rest);
      if (!parsed || parsed.positional.length > 0) return null;
      return { method: verb, params: {}, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'command': {
      const parsed = parseStepArgs(rest);
      if (!parsed || parsed.positional.length !== 1) return null;
      return { method: 'command', params: { id: parsed.positional[0].trim() }, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'open': {
      const parsed = parseStepArgs(rest, {
        values: ['blockId', 'heading'],
        ints: ['line'],
        flags: ['side'],
      });
      if (!parsed) return null;
      const target = parsed.positional.join(' ').trim();
      if (target === 'capture') return null;
      const params = { ref: target || 'today' };
      if (parsed.opts.line !== undefined) params.line = parsed.opts.line;
      if (parsed.opts.blockId !== undefined) params.blockId = parsed.opts.blockId;
      if (parsed.opts.heading !== undefined) params.heading = parsed.opts.heading;
      if (parsed.opts.side) params.side = true;
      return { method: 'open', params, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'navigate': {
      const parsed = parseStepArgs(rest, { flags: ['side'] });
      if (!parsed || parsed.positional.length === 0) return null;
      const params = { route: parseRouteArg(parsed.positional.join(' ')) };
      if (parsed.opts.side) params.side = true;
      return { method: 'navigate', params, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'find': {
      const parsed = parseStepArgs(rest, {
        values: ['objectName', 'type', 'within'],
        ints: ['limit'],
        flags: ['exact', 'includeHidden'],
      });
      if (!parsed) return null;
      const params = {};
      const text = parsed.positional.join(' ');
      if (text) params.text = text;
      for (const key of ['objectName', 'type', 'within']) {
        if (parsed.opts[key] !== undefined) params[key] = parsed.opts[key];
      }
      if (parsed.opts.exact) params.exact = true;
      if (parsed.opts.includeHidden) params.visibleOnly = false;
      if (parsed.opts.limit !== undefined) params.limit = parsed.opts.limit;
      if (!('text' in params) && !('objectName' in params) && !('type' in params)) return null;
      return { method: 'find', params, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'click':
    case 'double-click': {
      const parsed = parseStepArgs(rest, {
        values: ['handle', 'text', 'objectName', 'type', 'button', 'modifiers', 'device'],
        ints: ['x', 'y'],
        flags: ['exact'],
      });
      if (!parsed) return null;
      const method = verb === 'click' ? 'click' : 'doubleClick';
      return { method, params: buildPointerParams(parsed.opts, parsed.positional), timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'long-press': {
      const parsed = parseStepArgs(rest, {
        values: ['handle', 'text', 'objectName', 'type', 'device'],
        ints: ['x', 'y', 'ms'],
        flags: ['exact'],
      });
      if (!parsed) return null;
      const extra = parsed.opts.ms !== undefined ? { ms: parsed.opts.ms } : {};
      return {
        method: 'longPress',
        params: buildPointerParams(parsed.opts, parsed.positional, extra),
        timeoutMs: DEFAULT_CALL_TIMEOUT_MS,
      };
    }

    case 'scroll': {
      const parsed = parseStepArgs(rest, {
        values: ['handle', 'text', 'objectName', 'type', 'device'],
        ints: ['x', 'y', 'dx', 'dy'],
        flags: ['exact'],
      });
      if (!parsed || (parsed.opts.dx === undefined && parsed.opts.dy === undefined)) return null;
      return {
        method: 'scroll',
        params: buildPointerParams(parsed.opts, parsed.positional, {
          dx: parsed.opts.dx ?? 0,
          dy: parsed.opts.dy ?? 0,
        }),
        timeoutMs: DEFAULT_CALL_TIMEOUT_MS,
      };
    }

    case 'drag': {
      const parsed = parseStepArgs(rest, {
        values: ['button', 'modifiers', 'device'],
        ints: ['holdMs'],
      });
      if (!parsed || parsed.positional.length !== 2) return null;
      const params = {
        from: targetFromWord(parsed.positional[0]),
        to: targetFromWord(parsed.positional[1]),
      };
      for (const key of ['button', 'modifiers', 'device']) {
        if (parsed.opts[key] !== undefined) params[key] = parsed.opts[key];
      }
      if (parsed.opts.holdMs !== undefined) params.holdMs = parsed.opts.holdMs;
      return { method: 'drag', params, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'type': {
      const parsed = parseStepArgs(rest);
      if (!parsed || parsed.positional.length === 0) return null;
      const text = parsed.positional.join(' ');
      if (!text) return null;
      const timeoutMs = Math.min(900_000, text.length * 30 + 30_000);
      return { method: 'type', params: { text }, timeoutMs };
    }

    case 'paste': {
      const parsed = parseStepArgs(rest, {
        values: ['html', 'text'],
        flags: ['plain'],
      });
      if (!parsed || parsed.positional.length > 0) return null;
      const params = {};
      if (parsed.opts.html) params.html = parsed.opts.html;
      if (parsed.opts.text) params.text = parsed.opts.text;
      if (parsed.opts.plain) params.plain = true;
      if (!params.html && !params.text) return null;
      return { method: 'paste', params, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'key': {
      const parsed = parseStepArgs(rest, { ints: ['count'] });
      if (!parsed || parsed.positional.length === 0) return null;
      const params = { sequence: parsed.positional.join(' ') };
      if (parsed.opts.count !== undefined) params.count = parsed.opts.count;
      return { method: 'key', params, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'wait': {
      const parsed = parseStepArgs(rest, {
        values: ['route', 'text', 'objectName', 'type', 'handle'],
        ints: ['timeout'],
        flags: ['exact', 'idle', 'gone'],
      });
      if (!parsed || parsed.positional.length > 0) return null;
      const params = {};
      if (parsed.opts.route !== undefined) params.route = parseRouteArg(parsed.opts.route);
      for (const key of ['text', 'objectName', 'type', 'handle']) {
        if (parsed.opts[key] !== undefined) params[key] = parsed.opts[key];
      }
      for (const flag of ['exact', 'idle', 'gone']) {
        if (parsed.opts[flag]) params[flag] = true;
      }
      const ms = Math.max(0, Math.min(120_000, parsed.opts.timeout ?? 5000));
      params.ms = ms;
      return { method: 'waitFor', params, timeoutMs: ms + 10_000 };
    }

    case 'set': {
      const parsed = parseStepArgs(rest);
      if (!parsed || parsed.positional.length < 2) return null;
      const [key, ...valueParts] = parsed.positional;
      const value = parseJsonWord(valueParts.join(' '));
      if (value === undefined) return null;
      return { method: 'set', params: { key: key.trim(), value }, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'set-property': {
      const parsed = parseStepArgs(rest);
      if (!parsed || parsed.positional.length < 3) return null;
      const [handle, propName, ...valueParts] = parsed.positional;
      const value = parseJsonWord(valueParts.join(' '));
      if (value === undefined) return null;
      return {
        method: 'setProperty',
        params: { handle: handle.trim(), name: propName.trim(), value },
        timeoutMs: DEFAULT_CALL_TIMEOUT_MS,
      };
    }

    case 'eval': {
      const parsed = parseStepArgs(rest, { values: ['extension'] });
      if (!parsed || parsed.positional.length === 0) return null;
      const code = parsed.positional.join(' ');
      if (!code.trim()) return null;
      const params = { code };
      if (parsed.opts.extension !== undefined) params.extension = parsed.opts.extension;
      return { method: 'eval', params, timeoutMs: 60_000, checkLuauOk: true };
    }

    case 'load': {
      const parsed = parseStepArgs(rest, { values: ['code', 'title', 'permissions'] });
      if (!parsed || parsed.positional.length !== 1 || !parsed.opts.code?.trim()) return null;
      const params = { id: parsed.positional[0].trim(), source: parsed.opts.code };
      if (parsed.opts.title !== undefined) params.title = parsed.opts.title;
      if (parsed.opts.permissions !== undefined) params.permissions = parsed.opts.permissions;
      return { method: 'load', params, timeoutMs: 60_000, checkLuauOk: true };
    }

    case 'unload': {
      const parsed = parseStepArgs(rest);
      if (!parsed || parsed.positional.length !== 1) return null;
      return { method: 'unload', params: { id: parsed.positional[0].trim() }, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'console': {
      const parsed = parseStepArgs(rest, { ints: ['since', 'limit'] });
      if (!parsed || parsed.positional.length > 0) return null;
      const params = {};
      if (parsed.opts.since !== undefined) params.since = Math.max(0, parsed.opts.since);
      if (parsed.opts.limit !== undefined) params.limit = Math.max(1, Math.min(1000, parsed.opts.limit));
      return { method: 'console', params, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'theme': {
      const parsed = parseStepArgs(rest, { values: ['tokens'], flags: ['clear', 'catalog'] });
      if (!parsed || parsed.positional.length > 0) return null;
      const params = {};
      if (parsed.opts.tokens !== undefined) {
        const obj = JSON.parse(parsed.opts.tokens);
        if (obj === null || typeof obj !== 'object' || Array.isArray(obj)) return null;
        params.tokens = obj;
      }
      if (parsed.opts.clear) params.clear = true;
      if (parsed.opts.catalog) params.catalog = true;
      return { method: 'theme', params, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'contributions': {
      const parsed = parseStepArgs(rest, { values: ['slot'] });
      if (!parsed || parsed.positional.length > 0) return null;
      const params = {};
      if (parsed.opts.slot) params.slot = parsed.opts.slot.trim();
      return { method: 'contributions', params, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'inspect': {
      const parsed = parseStepArgs(rest, { ints: ['depth', 'limit'], flags: ['properties'] });
      if (!parsed || parsed.positional.length > 1) return null;
      const params = {};
      if (parsed.positional.length === 1 && parsed.positional[0].trim()) {
        params.handle = parsed.positional[0].trim();
      }
      if (parsed.opts.depth !== undefined) params.depth = Math.max(0, Math.min(8, parsed.opts.depth));
      if (parsed.opts.properties) params.properties = true;
      if (parsed.opts.limit !== undefined) params.limit = Math.max(1, Math.min(2000, parsed.opts.limit));
      return { method: 'inspect', params, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'events': {
      const parsed = parseStepArgs(rest, { ints: ['since', 'wait'] });
      if (!parsed || parsed.positional.length > 0) return null;
      const params = {};
      if (parsed.opts.since !== undefined) params.since = Math.max(0, parsed.opts.since);
      const wait = Math.max(0, Math.min(30_000, parsed.opts.wait ?? 0));
      if (wait > 0) params.wait = wait;
      return { method: 'events', params, timeoutMs: wait + 15_000 };
    }

    case 'revert': {
      const parsed = parseStepArgs(rest, { values: ['who'] });
      if (!parsed || parsed.positional.length > 0) return null;
      const params = {};
      if (parsed.opts.who !== undefined) params.who = parsed.opts.who;
      return { method: 'revert', params, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    case 'capture': {
      const parsed = parseStepArgs(rest);
      if (!parsed) return null;
      const text = parsed.positional.join(' ');
      if (!text.trim()) return null;
      return { method: 'capture', params: { text }, timeoutMs: DEFAULT_CALL_TIMEOUT_MS };
    }

    default:
      return null;
  }
}

async function ctrlCallOk(ctrl, method, params, what, timeoutMs = DEFAULT_CALL_TIMEOUT_MS) {
  try {
    return await ctrl.call(method, params, timeoutMs);
  } catch (err) {
    throw new Failure(`${what}: \`${method}\` failed: ${err.message}`);
  }
}

async function runSceneStep(ctrl, name, step, where) {
  const translated = translateAppStep(step);
  if (translated === null) {
    const done = cliOnce(name, step);
    if (done.status !== 0) {
      throw new Failure(`${where}, step ${JSON.stringify(step)} exited ${done.status}:\n${done.out.trim()}`);
    }
    return done.answer?.result;
  }
  let result;
  try {
    result = await ctrl.call(translated.method, translated.params, translated.timeoutMs);
  } catch (err) {
    throw new Failure(`${where}, step ${JSON.stringify(step)} failed: ${err.message}`);
  }
  if (translated.checkLuauOk && result && result.ok === false) {
    throw new Failure(`${where}, step ${JSON.stringify(step)} failed: ${result.error ?? 'extension error'}`);
  }
  return result;
}

/**
 * Waits for the page to stop changing (`waitFor { idle: true }`). A page that never does (something
 * animates, an image keeps loading) is no reason to lose the run: it is told, and the label says
 * `settled: false`, so whoever compares two pictures knows the moment was not still.
 */
async function waitSettled(ctrl, what) {
  try {
    await ctrl.call('waitFor', { idle: true, ms: IDLE_TIMEOUT_MS }, IDLE_TIMEOUT_MS + 10_000);
    return true;
  } catch (err) {
    if (err instanceof ControlError && err.code === 'timeout') {
      console.error(`app-control: ${what}: the page was still changing after ${IDLE_TIMEOUT_MS} ms: the picture is taken anyway and labelled settled: false`);
      return false;
    }
    throw new Failure(`${what}: \`app wait --idle\` failed: ${err.message}`);
  }
}

async function closePopups(ctrl) {
  for (let attempt = 0; attempt < 3; attempt += 1) {
    const state = await ctrl.call('state', {}, DEFAULT_CALL_TIMEOUT_MS).catch(() => null);
    const popups = state?.openPopups;
    if (!Array.isArray(popups) || popups.length === 0) {
      return;
    }
    await ctrl.call('key', { sequence: 'Escape' }, DEFAULT_CALL_TIMEOUT_MS).catch(() => null);
    await ctrl.call('waitFor', { idle: true, ms: 5000 }, 15_000).catch(() => null);
  }
}

/** Sets the theme and proves it with the app's own settings (the run fails when it did not take). */
async function setTheme(ctrl, theme) {
  await ctrlCallOk(ctrl, 'set', { key: 'theme', value: theme }, `theme ${theme}`);
  await sleep(THEME_SETTLE_MS);
  await ctrlCallOk(ctrl, 'waitFor', { idle: true, ms: 5000 }, `theme ${theme}`, 15_000);
  const settings = (await ctrlCallOk(ctrl, 'settings', {}, `theme ${theme}`))?.settings ?? [];
  const current = settings.find((entry) => entry.key === 'themeMode')?.value;
  if (current !== theme) {
    throw new Failure(`theme ${theme}: \`app settings\` says themeMode is ${JSON.stringify(current)} after \`app set theme ${theme}\``);
  }
}

function copyMarkdown(from, to) {
  let copied = 0;
  for (const entry of fs.readdirSync(from, { withFileTypes: true })) {
    const source = path.join(from, entry.name);
    const target = path.join(to, entry.name);
    if (entry.isDirectory()) {
      fs.mkdirSync(target, { recursive: true });
      copied += copyMarkdown(source, target);
    } else if (entry.isFile() && entry.name.endsWith('.md')) {
      fs.copyFileSync(source, target);
      copied += 1;
    }
  }
  return copied;
}

async function seedNotebook({ seed, scenesDir, notebook, ctrl }) {
  if (seed === null) {
    return;
  }
  let page = SEED_PAGE;
  if (seed === 'qa-vault') {
    await writeQaVaultToDir(notebook);
  } else {
    const folder = path.resolve(scenesDir, seed);
    if (!fs.existsSync(folder) || !fs.statSync(folder).isDirectory()) {
      throw new Usage(`$.seed: ${folder} is not a folder`);
    }
    if (copyMarkdown(folder, notebook) === 0) {
      throw new Usage(`$.seed: ${folder} holds no .md files`);
    }
    page = null;
  }
  // The app's watcher shows the files within a second or two: wait until a seeded page opens.
  if (page !== null) {
    let opened = false;
    for (let attempt = 0; attempt < 60 && !opened; attempt += 1) {
      opened = await ctrl.call('open', { ref: page }, DEFAULT_CALL_TIMEOUT_MS).then(() => true, () => false);
      if (!opened) {
        await sleep(500);
      }
    }
    if (!opened) {
      throw new Failure(`the app did not show the seeded notebook (${page}) within 30 s`);
    }
  }
  await ctrlCallOk(ctrl, 'navigate', { route: 'journal' }, 'after seeding');
  await ctrlCallOk(ctrl, 'waitFor', { idle: true, ms: 5000 }, 'after seeding', 15_000);
}

async function takeShot({ ctrl, file, shot, lang, source, commit, build, runtime, settled }) {
  const absFile = path.resolve(file);
  const taken = await ctrlCallOk(ctrl, 'screenshot', { path: absFile }, `${shot.key}: screenshot`);
  const ratio = Number(taken?.devicePixelRatio ?? 1) || 1;
  const picture = readPng(fs.readFileSync(absFile));
  const [width, height] = shot.size.split('x').map(Number);
  const expected = [Math.round(width * ratio), Math.round(height * ratio)];
  if (picture.width !== expected[0] || picture.height !== expected[1]) {
    // Never a label with a size that is not true.
    throw new Failure(
      `${shot.key}: the picture is ${picture.width}x${picture.height}, the window was asked to be ${shot.size} at devicePixelRatio ${ratio} (${expected.join('x')})`,
    );
  }
  const label = buildLabel({
    key: shot.key,
    scene: shot.scene,
    theme: shot.theme,
    lang,
    requested: shot.size,
    pixels: `${picture.width}x${picture.height}`,
    devicePixelRatio: ratio,
    source,
    commit,
    build,
    runtime,
    settled,
  });
  writeLabel(absFile, label);
  return label;
}

async function runScenes(args) {
  const { options, rest } = parseOptions(args, {
    values: ['--out', '--app', '--cli', '--lang', '--build-json'],
    positional: 1,
  });
  if (!options.out) {
    throw new Usage('scenes needs --out DIR');
  }
  const file = path.resolve(rest[0]);
  let doc;
  try {
    doc = validateScenes(JSON.parse(fs.readFileSync(file, 'utf8')));
  } catch (err) {
    if (err instanceof SceneError) {
      throw new Usage(`${rest[0]}:\n${err.problems.map((p) => `  ${p}`).join('\n')}`);
    }
    throw new Usage(`${rest[0]}: ${err.message}`);
  }
  const lang = options.lang ?? doc.lang;
  if (!['pl', 'en', 'de'].includes(lang)) {
    throw new Usage('--lang is pl, en or de');
  }
  let buildJson = null;
  if (options['build-json']) {
    buildJson = JSON.parse(fs.readFileSync(options['build-json'], 'utf8'));
  }
  const app = options.app ? path.resolve(options.app) : null;
  const out = path.resolve(options.out);
  fs.mkdirSync(out, { recursive: true });

  const shots = planShots(doc);
  const commit = commitInfo({ root, buildJson, binary: app });
  const build = app ? buildInfo({ buildJson, binary: app }) : buildInfo({ buildJson });
  const startedAt = new Date().toISOString().replace(/\.\d+Z$/, 'Z');
  const keys = [];
  const sizes = [...new Set(shots.map((shot) => shot.size))];
  const upArgs = ['--lang', lang];
  if (app) {
    upArgs.push('--app', app);
  }
  if (options.cli) {
    upArgs.push('--cli', path.resolve(options.cli));
  }
  const runtime = runtimeInfo({ binary: app, display: process.platform === 'linux' ? 'xvfb' : 'screen' });

  for (const size of sizes) {
    const name = `sc-${size}`;
    if (appControl(['status', '--name', name]).status === 0) {
      throw new Failure(`instance ${name} runs already (scripts/app-control.sh down --name ${name})`);
    }
    const up = appControl(['up', '--name', name, '--size', size, ...upArgs]);
    if (up.status !== 0) {
      appControl(['down', '--name', name]);
      throw new Failure(`the app did not start at ${size}:\n${up.out.trim()}`);
    }
    let ctrl = null;
    try {
      const notebook = up.out.match(/notebook:\s+(.+)/)?.[1]?.trim();
      if (!notebook) {
        throw new Failure(`\`up\` did not say where the notebook is:\n${up.out.trim()}`);
      }
      const socketPath = resolveControlSocket(name);
      ctrl = await Control.connect({ path: socketPath }, CONTROL_CLIENT_NAME);
      await seedNotebook({ seed: doc.seed, scenesDir: path.dirname(file), notebook, ctrl });
      for (const theme of doc.themes) {
        const themed = shots.filter((shot) => shot.size === size && shot.theme === theme);
        if (themed.length === 0) {
          continue;
        }
        await setTheme(ctrl, theme);
        for (const shot of themed) {
          await closePopups(ctrl);
          const where = `scene ${shot.scene} (${theme}, ${size})`;
          for (const step of shot.steps) {
            await runSceneStep(ctrl, name, step, where);
          }
          const settled = await waitSettled(ctrl, where);
          const picture = path.join(out, `${shot.key}.png`);
          await takeShot({ ctrl, file: picture, shot, lang, source: 'real-app', commit, build, runtime, settled });
          keys.push(shot.key);
          console.log(`${shot.key}.png`);
        }
      }
    } finally {
      if (ctrl) {
        ctrl.close();
      }
      appControl(['down', '--name', name]);
    }
  }

  fs.writeFileSync(
    path.join(out, 'manifest.json'),
    `${JSON.stringify(
      {
        schema: 1,
        scenesFile: file,
        scenesSha256: sha256File(file),
        lang,
        source: 'real-app',
        commit,
        build,
        runtime,
        takenAt: startedAt,
        tool: 'scripts/app-control.sh scenes',
        keys,
      },
      null,
      2,
    )}\n`,
  );
  console.log(`${keys.length} pictures and their labels in ${out}`);
}

function runDiff(args) {
  const { options, rest } = parseOptions(args, { values: ['--out', '--tolerance'], flags: ['--fail-on-change'], positional: 2 });
  if (!options.out) {
    throw new Usage('diff needs --out DIR');
  }
  const tolerance = options.tolerance === undefined ? 0 : Number(options.tolerance);
  if (!Number.isInteger(tolerance) || tolerance < 0 || tolerance > 255) {
    throw new Usage('--tolerance is a whole number from 0 to 255 (a channel\'s largest difference that still counts as the same)');
  }
  const [beforeDir, afterDir] = rest;
  let result;
  try {
    result = diffSets(beforeDir, afterDir, { outDir: path.resolve(options.out), tolerance });
  } catch (err) {
    throw new Usage(err.message);
  }
  if (result.errors.length > 0) {
    throw new Usage(`the sets cannot be compared:\n${result.errors.map((e) => `  ${e}`).join('\n')}`);
  }
  const out = path.resolve(options.out);
  fs.writeFileSync(
    path.join(out, 'diff.json'),
    `${JSON.stringify({ schema: 1, before: path.resolve(beforeDir), after: path.resolve(afterDir), tolerance, counts: result.counts, entries: result.entries, warnings: result.warnings }, null, 2)}\n`,
  );
  const markdown = renderDiffMarkdown(result, { tolerance });
  fs.writeFileSync(path.join(out, 'diff.md'), markdown);
  process.stdout.write(markdown);
  console.log(`diff.json, diff.md and ${result.counts.changed} diff picture(s) in ${out}`);
  const different = result.entries.some((entry) => entry.status !== 'identical');
  return options['fail-on-change'] && different ? 1 : 0;
}

function runLabel(args) {
  const { options, rest } = parseOptions(args, { values: ['--source', '--theme', '--scene', '--lang', '--build-json'], positional: 1 });
  if (!options.source) {
    throw new Usage('label needs --source browser-build|mock');
  }
  const buildJson = options['build-json'] ? JSON.parse(fs.readFileSync(options['build-json'], 'utf8')) : null;
  let label;
  try {
    label = labelPicture({
      png: path.resolve(rest[0]),
      source: options.source,
      theme: options.theme,
      scene: options.scene,
      lang: options.lang ?? 'pl',
      root,
      buildJson,
    });
  } catch (err) {
    throw new Usage(err.message);
  }
  console.log(`${path.resolve(rest[0])}.json (${label.source}, ${label.theme}, ${label.size.pixels})`);
}

function runValidate(args) {
  const { rest } = parseOptions(args, { positional: 1 });
  let doc;
  try {
    doc = validateScenes(JSON.parse(fs.readFileSync(rest[0], 'utf8')));
  } catch (err) {
    if (err instanceof SceneError) {
      throw new Usage(`${rest[0]}:\n${err.problems.map((p) => `  ${p}`).join('\n')}`);
    }
    throw new Usage(`${rest[0]}: ${err.message}`);
  }
  for (const shot of planShots(doc)) {
    console.log(shot.key);
  }
}

async function main(argv) {
  const [command, ...args] = argv;
  switch (command) {
    case 'scenes':
      await runScenes(args);
      return 0;
    case 'diff':
      return runDiff(args);
    case 'label':
      runLabel(args);
      return 0;
    case 'validate':
      runValidate(args);
      return 0;
    default:
      throw new Usage(`unknown command ${command ?? ''} (scenes, diff, label, validate)`);
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then(
    (code) => process.exit(code),
    (err) => {
      if (err instanceof Usage) {
        console.error(`app-control: ${err.message}`);
        process.exit(2);
      }
      console.error(`app-control: ${err instanceof Failure ? err.message : (err.stack ?? err)}`);
      process.exit(1);
    },
  );
}
