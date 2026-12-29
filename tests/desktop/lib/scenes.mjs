// Scenes for pictures of the real app (scripts/app-control.sh scenes): the scene list and its
// validation, the plan of shots (size, then theme, then scene), the label that travels beside
// every picture, and the by-name comparison of two sets of pictures (scripts/app-control.sh diff).
// Pure functions and small file helpers over Node's standard library; the runner that starts the
// app is scripts/app-control-scenes.mjs. The format is documented in
// .agents/skills/app-control/SKILL.md ("Scenes and comparisons") and docs/TAURI.md.
import { spawnSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { decodePng, encodePng, readPng } from './png.mjs';

export const SCENES_SCHEMA = 1;
export const LABEL_SCHEMA = 1;
export const THEMES = ['dark', 'light'];
/** Where a picture came from; only the runner may claim `real-app`. */
export const SOURCES = ['real-app', 'browser-build', 'mock'];
export const SEEDS = ['qa-vault'];
const LANGS = ['pl', 'en', 'de'];
const SIZE_RE = /^[0-9]{3,5}x[0-9]{3,5}$/;
const NAME_RE = /^[a-z0-9]+(-[a-z0-9]+)*$/;
const NAME_MAX = 48;
const FILE_KEYS = ['schema', 'sizes', 'themes', 'lang', 'seed', 'scenes'];
const SCENE_KEYS = ['name', 'steps', 'sizes', 'themes'];
/** Options that would make a step drive another app or notebook than the instance's. */
const FOREIGN_OPTIONS = ['--vault', '--profile', '--socket'];
const THEME_KEYS = ['theme', 'themeMode', 'theme_mode'];

/** The problems of a scene list, each with the JSON path of what is wrong. */
export class SceneError extends Error {
  constructor(problems) {
    super(problems.join('\n'));
    this.name = 'SceneError';
    this.problems = problems;
  }
}

const isObject = (value) => value !== null && typeof value === 'object' && !Array.isArray(value);

function checkSubset(problems, where, value, allowed, what, describe) {
  if (!Array.isArray(value) || value.length === 0) {
    problems.push(`${where}: a non-empty list of ${what} (${describe})`);
    return null;
  }
  const seen = new Set();
  let ok = true;
  value.forEach((item, at) => {
    if (typeof item !== 'string' || !allowed(item)) {
      problems.push(`${where}[${at}]: ${JSON.stringify(item)} is not one of ${describe}`);
      ok = false;
    } else if (seen.has(item)) {
      problems.push(`${where}[${at}]: ${JSON.stringify(item)} is listed twice`);
      ok = false;
    }
    seen.add(item);
  });
  return ok ? value : null;
}

function checkSteps(problems, where, steps) {
  if (!Array.isArray(steps) || steps.length === 0) {
    problems.push(`${where}: a non-empty list of steps (each a brulion-cli command as a list of words, starting with "app")`);
    return;
  }
  steps.forEach((step, at) => {
    const here = `${where}[${at}]`;
    if (!Array.isArray(step) || step.length === 0 || step.some((word) => typeof word !== 'string')) {
      problems.push(`${here}: a step is a list of strings, e.g. ["app", "navigate", "tasks"]`);
      return;
    }
    if (step[0] !== 'app') {
      problems.push(`${here}: ${JSON.stringify(step)} does not start with "app" (a scene drives the running app only)`);
      return;
    }
    if (step[1] === 'quit') {
      problems.push(`${here}: "app quit" is not allowed (the runner stops the instance)`);
    }
    if (step[1] === 'screenshot') {
      problems.push(`${here}: "app screenshot" is not allowed (the runner takes the picture and writes its label)`);
    }
    if (step[1] === 'set' && THEME_KEYS.includes(step[2])) {
      problems.push(`${here}: "app set ${step[2]}" is not allowed (the runner sets the theme, so the label stays true)`);
    }
    for (const word of step) {
      const option = word.split('=')[0];
      if (FOREIGN_OPTIONS.includes(option)) {
        problems.push(`${here}: ${option} is not allowed (it would drive another app or notebook than the instance's)`);
      }
    }
  });
}

/**
 * Checks a parsed scene list (format 1) and returns it with the defaults filled in:
 * `{ schema, sizes, themes, lang, seed, scenes: [{ name, steps, sizes, themes }] }`. Every problem
 * is reported at once, as a `SceneError` whose lines start with the JSON path.
 */
export function validateScenes(doc) {
  const problems = [];
  if (!isObject(doc)) {
    throw new SceneError(['$: the scene list is a JSON object']);
  }
  for (const key of Object.keys(doc)) {
    if (!FILE_KEYS.includes(key)) {
      problems.push(`$.${key}: unknown key (known: ${FILE_KEYS.join(', ')})`);
    }
  }
  if (doc.schema !== SCENES_SCHEMA) {
    problems.push(`$.schema: must be ${SCENES_SCHEMA}`);
  }
  const sizes = checkSubset(problems, '$.sizes', doc.sizes, (s) => SIZE_RE.test(s), 'sizes', '<width>x<height>, e.g. 1200x800');
  const themes =
    doc.themes === undefined
      ? THEMES
      : checkSubset(problems, '$.themes', doc.themes, (s) => THEMES.includes(s), 'themes', THEMES.join(' or '));
  const lang = doc.lang ?? 'pl';
  if (!LANGS.includes(lang)) {
    problems.push(`$.lang: ${JSON.stringify(lang)} is not one of ${LANGS.join(', ')}`);
  }
  const seed = doc.seed ?? null;
  if (seed !== null) {
    const folder =
      typeof seed === 'string' && seed !== '' && !path.isAbsolute(seed) && !seed.split(/[\\/]/).includes('..');
    if (!SEEDS.includes(seed) && !folder) {
      problems.push(`$.seed: ${JSON.stringify(seed)} is neither "qa-vault" nor a folder beside the scene file (no absolute path, no "..")`);
    }
  }

  const scenes = [];
  if (!Array.isArray(doc.scenes) || doc.scenes.length === 0) {
    problems.push('$.scenes: a non-empty list of scenes');
  } else {
    const names = new Set();
    doc.scenes.forEach((scene, at) => {
      const where = `$.scenes[${at}]`;
      if (!isObject(scene)) {
        problems.push(`${where}: a scene is an object {name, steps}`);
        return;
      }
      for (const key of Object.keys(scene)) {
        if (!SCENE_KEYS.includes(key)) {
          problems.push(`${where}.${key}: unknown key (known: ${SCENE_KEYS.join(', ')})`);
        }
      }
      const { name } = scene;
      if (typeof name !== 'string' || name.length > NAME_MAX || !NAME_RE.test(name)) {
        problems.push(
          `${where}.name: ${JSON.stringify(name)} is not a name: lowercase ASCII letters and digits joined by single hyphens, at most ${NAME_MAX} characters (it becomes a file name; "--" separates the parts of a picture's key)`,
        );
      } else if (names.has(name)) {
        problems.push(`${where}.name: ${JSON.stringify(name)} is used by an earlier scene`);
      } else {
        names.add(name);
      }
      checkSteps(problems, `${where}.steps`, scene.steps);
      let sceneSizes = sizes;
      if (scene.sizes !== undefined) {
        sceneSizes = checkSubset(problems, `${where}.sizes`, scene.sizes, (s) => SIZE_RE.test(s), 'sizes', '<width>x<height>');
        for (const [index, size] of (sceneSizes ?? []).entries()) {
          if (sizes && !sizes.includes(size)) {
            problems.push(`${where}.sizes[${index}]: ${size} is not among the file's sizes (${sizes.join(', ')}): a scene can narrow them, not add to them`);
          }
        }
      }
      let sceneThemes = themes;
      if (scene.themes !== undefined) {
        sceneThemes = checkSubset(problems, `${where}.themes`, scene.themes, (s) => THEMES.includes(s), 'themes', THEMES.join(' or '));
        for (const [index, theme] of (sceneThemes ?? []).entries()) {
          if (themes && !themes.includes(theme)) {
            problems.push(`${where}.themes[${index}]: ${theme} is not among the file's themes (${themes.join(', ')}): a scene can narrow them, not add to them`);
          }
        }
      }
      scenes.push({ name, steps: scene.steps, sizes: sceneSizes, themes: sceneThemes });
    });
  }
  if (problems.length > 0) {
    throw new SceneError(problems);
  }
  return { schema: SCENES_SCHEMA, sizes, themes, lang, seed, scenes };
}

/** `<scene>--<theme>--<WxH>`: what pairs a picture of one set with its picture in another. */
export function pictureKey(scene, theme, size) {
  return `${scene}--${theme}--${size}`;
}

/** `{ scene, theme, size }` of a key, or `null` when a name is not made by `pictureKey`. */
export function parseKey(key) {
  const parts = key.split('--');
  if (parts.length !== 3) {
    return null;
  }
  const [scene, theme, size] = parts;
  if (!NAME_RE.test(scene) || !THEMES.includes(theme) || !SIZE_RE.test(size)) {
    return null;
  }
  return { scene, theme, size };
}

/**
 * The shots a validated scene list asks for, in the order they are taken: one window size after
 * another (one instance at a time), within it one theme after another, within it the scenes.
 * Each: `{ key, scene, theme, size, steps }`.
 */
export function planShots(doc) {
  const shots = [];
  const sizes = doc.sizes.filter((size) => doc.scenes.some((scene) => scene.sizes.includes(size)));
  for (const size of sizes) {
    for (const theme of doc.themes) {
      for (const scene of doc.scenes) {
        if (scene.sizes.includes(size) && scene.themes.includes(theme)) {
          shots.push({ key: pictureKey(scene.name, theme, size), scene: scene.name, theme, size, steps: scene.steps });
        }
      }
    }
  }
  return shots;
}

// ---- The label ---------------------------------------------------------------------------------

/** The SHA-256 of a file, read in pieces (a debug build of the app is close to a gigabyte). */
export function sha256File(file) {
  const hash = crypto.createHash('sha256');
  const chunk = Buffer.alloc(1 << 20);
  const fd = fs.openSync(file, 'r');
  try {
    for (let read = fs.readSync(fd, chunk, 0, chunk.length, null); read > 0; read = fs.readSync(fd, chunk, 0, chunk.length, null)) {
      hash.update(chunk.subarray(0, read));
    }
  } finally {
    fs.closeSync(fd);
  }
  return hash.digest('hex');
}

function git(root, ...args) {
  const done = spawnSync('git', ['-C', root, ...args], { encoding: 'utf8' });
  return done.status === 0 ? done.stdout.trim() : null;
}

const insideFolder = (file, folder) => {
  const relative = path.relative(path.resolve(folder), path.resolve(file));
  return relative !== '' && !relative.startsWith('..') && !path.isAbsolute(relative);
};

/**
 * Which commit a picture shows. A build that came with its `build.json` (CI) says so itself
 * (`from: "ci-build"`: on a pull request `head` is the branch's commit and `merge` the one CI built).
 * Otherwise it is the checkout's `HEAD` and whether it is dirty (`from: "checkout"`) — not proven
 * to be the binary's, because a binary carries no build stamp. A binary outside the checkout with
 * no `build.json` gives `null`: the commit is never guessed.
 */
export function commitInfo({ root, buildJson = null, binary = null }) {
  if (buildJson) {
    const head = buildJson.head ?? null;
    return { sha: head, from: 'ci-build', head, merge: buildJson.merge ?? head, dirty: false };
  }
  if (binary !== null && !insideFolder(binary, root)) {
    return null;
  }
  const sha = git(root, 'rev-parse', 'HEAD');
  if (sha === null) {
    return null;
  }
  const status = git(root, 'status', '--porcelain');
  return {
    sha,
    from: 'checkout',
    dirty: status !== null && status !== '',
    note: "the checkout's HEAD, not proven to be the binary's: a binary carries no build stamp",
  };
}

const ARCHES = { x64: 'x86_64', arm64: 'aarch64' };

/** Where the picture was taken: operating system, CPU, distribution, whether the binary is Nix-wrapped. */
export function runtimeInfo({ binary = null, display = null } = {}) {
  let distro = null;
  try {
    const release = fs.readFileSync('/etc/os-release', 'utf8');
    const field = (key) => release.match(new RegExp(`^${key}=("?)(.*)\\1$`, 'm'))?.[2] ?? null;
    distro = [field('ID'), field('VERSION_ID')].filter(Boolean).join(' ') || null;
  } catch {
    // Not Linux (or no os-release): no distribution.
  }
  let wrapped = 'none';
  if (binary !== null) {
    try {
      wrapped = fs.realpathSync(binary).startsWith('/nix/store/') ? 'nix' : 'none';
    } catch {
      wrapped = 'none';
    }
  }
  const system = { linux: 'Linux', darwin: 'macOS', win32: 'Windows' }[process.platform] ?? process.platform;
  return { os: system, arch: ARCHES[process.arch] ?? process.arch, distro, wrapped, display };
}

/** The `build` part of a label: what a CI `build.json` and the binary itself say about the build. */
export function buildInfo({ buildJson = null, binary = null }) {
  const out = {};
  if (buildJson) {
    for (const key of ['ciRun', 'pr', 'arch', 'profile', 'runner', 'webkitgtk']) {
      if (buildJson[key] !== undefined) {
        out[key] = buildJson[key];
      }
    }
  }
  if (binary !== null && fs.existsSync(binary)) {
    out.binarySha256 = sha256File(binary);
    if (!buildJson) {
      out.binaryMtime = fs.statSync(binary).mtime.toISOString();
    }
  }
  return out;
}

/**
 * The label of one picture (schema 1): what it shows (scene, theme, language), how big it is
 * (requested, pixels, devicePixelRatio), where it comes from (`source`, commit, build, runtime) and
 * when it was taken. `source` is one of `SOURCES`; the size is whatever the PNG really holds.
 */
export function buildLabel({
  key,
  scene,
  theme,
  lang,
  requested,
  pixels,
  devicePixelRatio = 1,
  source,
  commit,
  build = {},
  runtime,
  takenAt = new Date().toISOString().replace(/\.\d+Z$/, 'Z'),
  tool = 'scripts/app-control.sh scenes',
  settled = true,
}) {
  if (!SOURCES.includes(source)) {
    throw new Error(`source ${JSON.stringify(source)} is not one of ${SOURCES.join(', ')}`);
  }
  if (!THEMES.includes(theme)) {
    throw new Error(`theme ${JSON.stringify(theme)} is not one of ${THEMES.join(', ')} ("system" depends on the host)`);
  }
  if (!/^[0-9]+x[0-9]+$/.test(pixels)) {
    throw new Error(`pixels ${JSON.stringify(pixels)} is not <width>x<height>`);
  }
  return {
    schema: LABEL_SCHEMA,
    key,
    scene,
    theme,
    lang,
    size: { requested, pixels, devicePixelRatio },
    source,
    commit: commit ?? null,
    build,
    runtime,
    settled,
    takenAt,
    tool,
  };
}

/** Writes a label beside its picture: `<picture>.png.json`. */
export function writeLabel(pngFile, label) {
  fs.writeFileSync(`${pngFile}.json`, `${JSON.stringify(label, null, 2)}\n`);
}

/** Reads `<picture>.png.json`; `null` when there is none. A label that is not JSON throws. */
export function readLabel(pngFile) {
  const file = `${pngFile}.json`;
  if (!fs.existsSync(file)) {
    return null;
  }
  try {
    return JSON.parse(fs.readFileSync(file, 'utf8'));
  } catch (err) {
    throw new Error(`${file} is not JSON: ${err.message}`);
  }
}

/**
 * Labels a picture made some other way (a Playwright shot of the browser build, a mock): the label
 * `scenes` writes, with the source named by the caller. It never says `real-app`: only `scenes`,
 * which started the app itself, can claim that. The size is read from the PNG.
 */
export function labelPicture({ png, source, theme, scene = null, lang = 'pl', root, buildJson = null }) {
  if (source === 'real-app') {
    throw new Error('the source real-app can only be claimed by `scenes`, which starts the app itself (use browser-build or mock)');
  }
  if (!SOURCES.includes(source)) {
    throw new Error(`--source is one of ${SOURCES.filter((s) => s !== 'real-app').join(', ')}`);
  }
  if (!fs.existsSync(png)) {
    throw new Error(`${png}: no such picture`);
  }
  const size = readPng(fs.readFileSync(png));
  const pixels = `${size.width}x${size.height}`;
  const key = path.basename(png).replace(/\.png$/, '');
  const parsed = parseKey(key);
  if (parsed) {
    if (theme && parsed.theme !== theme) {
      throw new Error(`${key}.png is named for the ${parsed.theme} theme, --theme says ${theme}`);
    }
    if (scene && parsed.scene !== scene) {
      throw new Error(`${key}.png is named for the scene ${parsed.scene}, --scene says ${scene}`);
    }
    if (parsed.size !== pixels) {
      throw new Error(`${key}.png is named for ${parsed.size} and holds ${pixels}`);
    }
  }
  const finalTheme = parsed?.theme ?? theme;
  if (!finalTheme) {
    throw new Error(`${path.basename(png)} is not named <scene>--<theme>--<WxH>.png: say the theme with --theme dark|light`);
  }
  const label = buildLabel({
    key,
    scene: parsed?.scene ?? scene ?? key,
    theme: finalTheme,
    lang,
    requested: pixels,
    pixels,
    source,
    commit: commitInfo({ root, buildJson }),
    build: buildInfo({ buildJson }),
    runtime: runtimeInfo(),
    tool: 'scripts/app-control.sh label',
  });
  writeLabel(png, label);
  return label;
}

// ---- Comparing two sets ------------------------------------------------------------------------

const DIM = 0.3;
const CHANGED_COLOR = [0xff, 0x00, 0x40];

/**
 * Reads a folder of pictures with their labels: `Map(key → { file, label, error? })`. Pictures are
 * paired by the key (the file name without `.png`), never by their order.
 */
export function readSet(folder) {
  if (!fs.existsSync(folder) || !fs.statSync(folder).isDirectory()) {
    throw new Error(`${folder} is not a folder of pictures`);
  }
  const set = new Map();
  for (const name of fs.readdirSync(folder).sort()) {
    if (!name.endsWith('.png')) {
      continue;
    }
    const file = path.join(folder, name);
    set.set(name.slice(0, -4), { file });
  }
  return set;
}

function labelErrors(key, side, entry) {
  const errors = [];
  let label;
  try {
    label = readLabel(entry.file);
  } catch (err) {
    return { errors: [`${side}: ${err.message}`] };
  }
  if (label === null) {
    return {
      errors: [`${side}: ${key}.png has no label (${key}.png.json): write it with \`scripts/app-control.sh label ${key}.png --source browser-build|mock --theme dark|light\`, or take the pictures with \`scenes\``],
    };
  }
  const parsed = parseKey(key);
  if (label.key !== key) {
    errors.push(`${side}: the label of ${key}.png says key ${JSON.stringify(label.key)}`);
  }
  if (parsed) {
    if (label.scene !== parsed.scene || label.theme !== parsed.theme || label.size?.requested !== parsed.size) {
      errors.push(
        `${side}: the label of ${key}.png says ${label.scene}/${label.theme}/${label.size?.requested}, its name says ${parsed.scene}/${parsed.theme}/${parsed.size}`,
      );
    }
  }
  if (!SOURCES.includes(label.source)) {
    errors.push(`${side}: the label of ${key}.png has source ${JSON.stringify(label.source)} (${SOURCES.join(', ')})`);
  }
  return { label, errors };
}

/** Compares two pictures' pixels: `{ changed, total, bbox }`; `tolerance` is per channel. */
export function comparePixels(before, after, tolerance) {
  const { width, height } = before;
  const diff = Buffer.alloc(width * height * 3);
  let changed = 0;
  let x0 = width;
  let y0 = height;
  let x1 = -1;
  let y1 = -1;
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const a = (y * width + x) * before.channels;
      const b = (y * width + x) * after.channels;
      const out = (y * width + x) * 3;
      const delta = Math.max(
        Math.abs(before.data[a] - after.data[b]),
        Math.abs(before.data[a + 1] - after.data[b + 1]),
        Math.abs(before.data[a + 2] - after.data[b + 2]),
      );
      if (delta > tolerance) {
        changed += 1;
        x0 = Math.min(x0, x);
        y0 = Math.min(y0, y);
        x1 = Math.max(x1, x);
        y1 = Math.max(y1, y);
        diff[out] = CHANGED_COLOR[0];
        diff[out + 1] = CHANGED_COLOR[1];
        diff[out + 2] = CHANGED_COLOR[2];
      } else {
        diff[out] = Math.round(before.data[a] * DIM);
        diff[out + 1] = Math.round(before.data[a + 1] * DIM);
        diff[out + 2] = Math.round(before.data[a + 2] * DIM);
      }
    }
  }
  return { changed, total: width * height, bbox: changed > 0 ? [x0, y0, x1, y1] : null, diff };
}

const day = (label) => (typeof label?.takenAt === 'string' ? label.takenAt.slice(0, 10) : null);

function warningsFor(key, before, after) {
  const warnings = [];
  const note = (text) => warnings.push({ key, text });
  if (before.source !== after.source) {
    const pair = [before.source, after.source];
    note(
      pair.includes('mock') && pair.includes('real-app')
        ? `mock vs real-app is not a before/after of the app (${before.source} → ${after.source})`
        : `different sources (${before.source} → ${after.source})`,
    );
  }
  for (const field of ['distro', 'wrapped', 'arch']) {
    if ((before.runtime?.[field] ?? null) !== (after.runtime?.[field] ?? null)) {
      note(`runtime.${field} differs (${before.runtime?.[field] ?? 'unknown'} → ${after.runtime?.[field] ?? 'unknown'}): fonts and rendering may differ`);
    }
  }
  if (before.commit?.sha && before.commit.sha === after.commit?.sha) {
    note(`both sides are commit ${before.commit.sha.slice(0, 12)}: that is not a before/after of a change`);
  }
  for (const [which, label] of [['before', before], ['after', after]]) {
    if (label.settled === false) {
      note(`the ${which} picture was taken while the page was still changing (settled: false): a difference may be a moment, not a change`);
    }
  }
  if (before.lang !== after.lang) {
    note(`different languages (${before.lang} → ${after.lang})`);
  }
  if (day(before) && day(after) && day(before) !== day(after)) {
    note(`taken on different days (${day(before)} → ${day(after)}): a scene that shows today's date differs by itself`);
  }
  return warnings;
}

const STATUSES = ['changed', 'size-changed', 'added', 'removed', 'identical'];

/**
 * Compares two folders of labelled pictures by key. Result: `{ errors, entries, warnings, counts }`.
 * With `errors` (a missing or false label, a picture that cannot be read) nothing is compared.
 * Each entry: `{ key, status: changed | size-changed | added | removed | identical, before?, after?,
 * changedPixels?, ratio?, bbox? }`; with `outDir`, a changed picture gets `<key>.diff.png` (the
 * before picture dimmed to 30 %, the changed pixels #ff0040). `tolerance` is the largest difference
 * of a channel that still counts as the same (default 0).
 */
export function diffSets(beforeDir, afterDir, { outDir = null, tolerance = 0 } = {}) {
  const sets = { before: readSet(beforeDir), after: readSet(afterDir) };
  const errors = [];
  const labels = { before: new Map(), after: new Map() };
  for (const side of ['before', 'after']) {
    for (const [key, entry] of sets[side]) {
      const read = labelErrors(key, side, entry);
      errors.push(...read.errors);
      if (read.label) {
        labels[side].set(key, read.label);
      }
    }
  }
  const pictures = { before: new Map(), after: new Map() };
  for (const side of ['before', 'after']) {
    for (const [key, entry] of sets[side]) {
      try {
        pictures[side].set(key, decodePng(fs.readFileSync(entry.file)));
      } catch (err) {
        errors.push(`${side}: ${key}.png cannot be read: ${err.message}`);
      }
    }
  }
  if (errors.length > 0) {
    return { errors, entries: [], warnings: [], counts: {} };
  }

  if (outDir) {
    fs.mkdirSync(outDir, { recursive: true });
  }
  const entries = [];
  const warnings = [];
  const keys = [...new Set([...sets.before.keys(), ...sets.after.keys()])].sort();
  for (const key of keys) {
    const beforeLabel = labels.before.get(key);
    const afterLabel = labels.after.get(key);
    if (!beforeLabel) {
      entries.push({ key, status: 'added', after: summary(afterLabel) });
      continue;
    }
    if (!afterLabel) {
      entries.push({ key, status: 'removed', before: summary(beforeLabel) });
      continue;
    }
    warnings.push(...warningsFor(key, beforeLabel, afterLabel));
    const a = pictures.before.get(key);
    const b = pictures.after.get(key);
    const base = { key, before: summary(beforeLabel), after: summary(afterLabel) };
    if (a.width !== b.width || a.height !== b.height) {
      entries.push({ ...base, status: 'size-changed', sizes: { before: `${a.width}x${a.height}`, after: `${b.width}x${b.height}` } });
      continue;
    }
    const compared = comparePixels(a, b, tolerance);
    if (compared.changed === 0) {
      entries.push({ ...base, status: 'identical', changedPixels: 0, ratio: 0, bbox: null });
      continue;
    }
    const entry = {
      ...base,
      status: 'changed',
      changedPixels: compared.changed,
      ratio: compared.changed / compared.total,
      bbox: compared.bbox,
    };
    if (outDir) {
      entry.diffPicture = `${key}.diff.png`;
      fs.writeFileSync(
        path.join(outDir, entry.diffPicture),
        encodePng({ width: a.width, height: a.height, channels: 3, data: compared.diff }),
      );
    }
    entries.push(entry);
  }
  const counts = Object.fromEntries(STATUSES.map((status) => [status, entries.filter((e) => e.status === status).length]));
  entries.sort(
    (x, y) =>
      STATUSES.indexOf(x.status) - STATUSES.indexOf(y.status) || (y.ratio ?? 0) - (x.ratio ?? 0) || x.key.localeCompare(y.key),
  );
  return { errors, entries, warnings, counts };
}

function summary(label) {
  return {
    source: label.source,
    commit: label.commit?.sha ?? null,
    commitFrom: label.commit?.from ?? null,
    takenAt: label.takenAt ?? null,
  };
}

const side = (s) => (s ? `${s.source}@${s.commit ? s.commit.slice(0, 9) : 'unknown'}` : '—');
const pct = (ratio) => `${(ratio * 100).toFixed(ratio > 0 && ratio < 0.0001 ? 4 : 2)} %`;

/** The comparison as a Markdown table to paste into a pull request (the biggest change first). */
export function renderDiffMarkdown(result, { tolerance = 0 } = {}) {
  const { counts, entries, warnings } = result;
  const lines = [
    `Compared by name: ${STATUSES.map((status) => `${counts[status]} ${status}`).join(', ')} (tolerance ${tolerance}).`,
    '',
  ];
  const shown = entries.filter((entry) => entry.status !== 'identical');
  if (shown.length > 0) {
    lines.push('| Picture | Before | After | Result | Changed | Box |', '|---|---|---|---|---|---|');
    for (const entry of shown) {
      const changed = entry.status === 'changed' ? pct(entry.ratio) : entry.status === 'size-changed' ? `${entry.sizes.before} → ${entry.sizes.after}` : '—';
      const box = entry.bbox ? `[${entry.bbox.join(', ')}]` : '—';
      lines.push(`| ${entry.key} | ${side(entry.before)} | ${side(entry.after)} | ${entry.status} | ${changed} | ${box} |`);
    }
    lines.push('');
  } else {
    lines.push('Nothing differs.', '');
  }
  if (warnings.length > 0) {
    lines.push('Warnings:', '');
    for (const warning of warnings) {
      lines.push(`- ${warning.key}: ${warning.text}`);
    }
    lines.push('');
  }
  return `${lines.join('\n')}\n`.replace(/\n{3,}$/, '\n');
}
