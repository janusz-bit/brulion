#!/usr/bin/env node
// SPDX-License-Identifier: MIT
//
// The scene runner behind `scripts/app-control.sh scenes | diff | label` (Node 22, standard library
// only; run it through that script, which also fetches a CI build for `--pr`).
//
//   scenes <scenes.json> --out DIR [--app FILE] [--cli FILE] [--lang pl|en|de] [--build-json FILE]
//       Starts the app once per window size (one instance at a time, named sc-<W>x<H>), and in each,
//       per theme and scene, runs the scene's brulion-cli steps and takes the picture:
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

class Usage extends Error {}
class Failure extends Error {}

const sleep = (ms) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);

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

function cliOk(name, args, what) {
  const done = cliOnce(name, args);
  if (done.status !== 0) {
    throw new Failure(`${what}: \`brulion-cli ${args.join(' ')}\` exited ${done.status}\n${done.out.trim()}`);
  }
  return done;
}

/**
 * Waits for the page to stop changing (`app wait --idle`). A page that never does (something
 * animates, an image keeps loading) is no reason to lose the run: it is told, and the label says
 * `settled: false`, so whoever compares two pictures knows the moment was not still.
 */
function waitSettled(name, what) {
  const done = cliOnce(name, ['app', 'wait', '--idle', '--timeout', String(IDLE_TIMEOUT_MS)]);
  if (done.status === 0) {
    return true;
  }
  if (done.status === 3) {
    console.error(`app-control: ${what}: the page was still changing after ${IDLE_TIMEOUT_MS} ms: the picture is taken anyway and labelled settled: false`);
    return false;
  }
  throw new Failure(`${what}: \`brulion-cli app wait --idle\` exited ${done.status}\n${done.out.trim()}`);
}

function closePopups(name) {
  for (let attempt = 0; attempt < 3; attempt += 1) {
    const state = cliOnce(name, ['app', 'state']);
    const popups = state.answer?.result?.openPopups;
    if (!Array.isArray(popups) || popups.length === 0) {
      return;
    }
    cliOnce(name, ['app', 'key', 'Escape']);
    cliOnce(name, ['app', 'wait', '--idle']);
  }
}

/** Sets the theme and proves it with the app's own settings (the run fails when it did not take). */
function setTheme(name, theme) {
  cliOk(name, ['app', 'set', 'theme', theme], `theme ${theme}`);
  sleep(THEME_SETTLE_MS);
  cliOk(name, ['app', 'wait', '--idle'], `theme ${theme}`);
  const settings = cliOk(name, ['app', 'settings'], `theme ${theme}`).answer?.result?.settings ?? [];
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

async function seedNotebook({ seed, scenesDir, notebook, name }) {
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
      opened = cliOnce(name, ['app', 'open', page]).status === 0;
      if (!opened) {
        sleep(500);
      }
    }
    if (!opened) {
      throw new Failure(`the app did not show the seeded notebook (${page}) within 30 s`);
    }
  }
  cliOk(name, ['app', 'navigate', 'journal'], 'after seeding');
  cliOk(name, ['app', 'wait', '--idle'], 'after seeding');
}

function takeShot({ name, file, shot, lang, source, commit, build, runtime, settled }) {
  const taken = cliOk(name, ['app', 'screenshot', file], `${shot.key}: screenshot`).answer?.result;
  const ratio = Number(taken?.devicePixelRatio ?? 1) || 1;
  const picture = readPng(fs.readFileSync(file));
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
  writeLabel(file, label);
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
    try {
      const notebook = up.out.match(/notebook:\s+(.+)/)?.[1]?.trim();
      if (!notebook) {
        throw new Failure(`\`up\` did not say where the notebook is:\n${up.out.trim()}`);
      }
      await seedNotebook({ seed: doc.seed, scenesDir: path.dirname(file), notebook, name });
      for (const theme of doc.themes) {
        const themed = shots.filter((shot) => shot.size === size && shot.theme === theme);
        if (themed.length === 0) {
          continue;
        }
        setTheme(name, theme);
        for (const shot of themed) {
          closePopups(name);
          for (const step of shot.steps) {
            const done = cliOnce(name, step);
            if (done.status !== 0) {
              throw new Failure(`scene ${shot.scene} (${theme}, ${size}), step ${JSON.stringify(step)} exited ${done.status}:\n${done.out.trim()}`);
            }
          }
          const settled = waitSettled(name, `scene ${shot.scene} (${theme}, ${size})`);
          const picture = path.join(out, `${shot.key}.png`);
          takeShot({ name, file: picture, shot, lang, source: 'real-app', commit, build, runtime, settled });
          keys.push(shot.key);
          console.log(`${shot.key}.png`);
        }
      }
    } finally {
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
