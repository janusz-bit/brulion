// Tests of the scene list, the label and the by-name picture comparison behind
// `scripts/app-control.sh scenes | diff | label` (tests/desktop/lib/scenes.mjs, the PNG reader and
// writer in tests/desktop/lib/png.mjs, scripts/app-control-scenes.mjs). Node's standard library
// only, on fixture pictures made here; the `scenes` run itself is exercised against stand-ins for
// the app, brulion-cli, Xvfb and dbus-run-session (Linux, setsid). Run:
//   node --test tests/scripts/tst_app_control_scenes.mjs
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import zlib from 'node:zlib';
import { decodePng, encodePng, readPng } from '../desktop/lib/png.mjs';
import {
  SceneError,
  buildInfo,
  buildLabel,
  commitInfo,
  diffSets,
  labelPicture,
  parseKey,
  pictureKey,
  planShots,
  readLabel,
  renderDiffMarkdown,
  validateScenes,
  writeLabel,
} from '../desktop/lib/scenes.mjs';

const root = path.resolve(fileURLToPath(new URL('.', import.meta.url)), '../..');
const runner = path.join(root, 'scripts', 'app-control-scenes.mjs');
const control = path.join(root, 'scripts', 'app-control.sh');
const core = JSON.parse(fs.readFileSync(path.join(root, 'scripts', 'app-control-scenes', 'core.json'), 'utf8'));

const folders = [];
function temp(prefix = 'brl-sceny-') {
  // A Polish name: the labels and paths must carry non-ASCII text through.
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), `${prefix}żółw-`));
  folders.push(folder);
  return folder;
}
after(() => {
  for (const folder of folders) {
    fs.rmSync(folder, { recursive: true, force: true });
  }
});

/** A `width`x`height` RGB picture whose pixel at (x, y) is `paint(x, y)` → [r, g, b]. */
function picture(width, height, paint, channels = 3) {
  const data = Buffer.alloc(width * height * channels);
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const [r, g, b] = paint(x, y);
      const at = (y * width + x) * channels;
      data[at] = r;
      data[at + 1] = g;
      data[at + 2] = b;
      if (channels === 4) {
        data[at + 3] = 255;
      }
    }
  }
  return { width, height, channels, data };
}

function rejected(doc) {
  try {
    validateScenes(doc);
  } catch (err) {
    assert.ok(err instanceof SceneError, String(err));
    return err.problems.join('\n');
  }
  assert.fail(`accepted: ${JSON.stringify(doc)}`);
  return '';
}

const scene = (extra = {}) => ({
  name: 'journal',
  steps: [['app', 'navigate', 'journal']],
  ...extra,
});
const list = (extra = {}, scenes = [scene()]) => ({ schema: 1, sizes: ['1200x800', '412x915'], scenes, ...extra });

// ---- The scene list ----------------------------------------------------------------------------

test('the shipped scene list is valid', () => {
  const doc = validateScenes(core);
  assert.deepEqual(doc.sizes, ['1200x800', '412x915']);
  assert.deepEqual(doc.themes, ['dark', 'light']);
  assert.equal(doc.scenes.length, 8);
  assert.ok(doc.scenes.every((entry) => entry.steps.length > 0));
});

test('a scene list that breaks a rule is refused with the JSON path of the problem', () => {
  assert.match(rejected(list({}, [scene({ name: 'Dziennik' })])), /\$\.scenes\[0\]\.name: "Dziennik" is not a name/);
  assert.match(rejected(list({}, [scene({ name: 'a--b' })])), /\$\.scenes\[0\]\.name: "a--b"/);
  assert.match(rejected(list({}, [scene({ name: 'zażółć' })])), /\$\.scenes\[0\]\.name/);
  assert.match(rejected(list({}, [scene(), scene()])), /\$\.scenes\[1\]\.name: "journal" is used by an earlier scene/);
  assert.match(rejected(list({ sizes: ['412×915'] })), /\$\.sizes\[0\]: "412×915" is not one of/);
  assert.match(rejected(list({ themes: ['dark', 'system'] })), /\$\.themes\[1\]: "system"/);
  assert.match(rejected(list({}, [scene({ steps: [['page', 'create']] })])), /\$\.scenes\[0\]\.steps\[0\].*does not start with "app"/);
  assert.match(rejected(list({}, [scene({ steps: [['app', 'quit']] })])), /\$\.scenes\[0\]\.steps\[0\]: "app quit" is not allowed/);
  assert.match(rejected(list({}, [scene({ steps: [['app', 'screenshot', 'x.png']] })])), /"app screenshot" is not allowed/);
  assert.match(rejected(list({}, [scene({ steps: [['app', 'set', 'theme', 'dark']] })])), /"app set theme" is not allowed/);
  assert.match(rejected(list({}, [scene({ steps: [['app', 'set', 'themeMode', 'dark']] })])), /"app set themeMode" is not allowed/);
  assert.match(rejected(list({}, [scene({ steps: [['app', 'state', '--vault', '/tmp/x']] })])), /--vault is not allowed/);
  assert.match(rejected(list({}, [scene({ steps: [['app', 'state', '--profile=x']] })])), /--profile is not allowed/);
  assert.match(rejected(list({}, [scene({ steps: [['app', 'state', '--socket', '/tmp/s']] })])), /--socket is not allowed/);
  assert.match(rejected(list({ koty: 1 })), /\$\.koty: unknown key/);
  assert.match(rejected(list({}, [scene({ nazwa: 'x' })])), /\$\.scenes\[0\]\.nazwa: unknown key/);
  assert.match(rejected(list({}, [])), /\$\.scenes: a non-empty list/);
  assert.match(rejected(list({}, [scene({ sizes: ['800x600'] })])), /\$\.scenes\[0\]\.sizes\[0\]: 800x600 is not among the file's sizes/);
  assert.match(rejected({ schema: 2, sizes: ['1200x800'], scenes: [scene()] }), /\$\.schema: must be 1/);
  assert.match(rejected(list({ seed: '../czyjeś' })), /\$\.seed/);
  assert.match(rejected(list({ seed: '/etc' })), /\$\.seed/);
  assert.match(rejected(list({ lang: 'xx' })), /\$\.lang/);
  assert.match(rejected(null), /\$: the scene list is a JSON object/);
});

test('every problem of a scene list is reported at once', () => {
  const text = rejected(list({ sizes: ['x'] }, [scene({ name: 'A' }), scene({ steps: [] })]));
  assert.match(text, /\$\.sizes\[0\]/);
  assert.match(text, /\$\.scenes\[0\]\.name/);
  assert.match(text, /\$\.scenes\[1\]\.steps/);
});

test('the defaults of a scene list: both themes, Polish, no seed', () => {
  const doc = validateScenes(list());
  assert.deepEqual(doc.themes, ['dark', 'light']);
  assert.equal(doc.lang, 'pl');
  assert.equal(doc.seed, null);
  assert.deepEqual(doc.scenes[0].sizes, ['1200x800', '412x915']);
});

// ---- The plan ----------------------------------------------------------------------------------

test('shots are planned size by size, theme by theme, scene by scene, 30 for the shipped list', () => {
  const shots = planShots(validateScenes(core));
  assert.equal(shots.length, 7 * 2 * 2 + 1 * 2);
  assert.equal(new Set(shots.map((shot) => shot.key)).size, shots.length);
  // The order the runner relies on: one instance per size, one theme switch per theme.
  const order = shots.map((shot) => `${shot.size} ${shot.theme}`);
  assert.deepEqual([...new Set(order)], ['1200x800 dark', '1200x800 light', '412x915 dark', '412x915 light']);
  assert.deepEqual(
    order,
    [...order].sort((a, b) => [...new Set(order)].indexOf(a) - [...new Set(order)].indexOf(b)),
  );
  assert.equal(shots[0].key, 'journal--dark--1200x800');
  assert.ok(!shots.some((shot) => shot.scene === 'settings' && shot.size === '412x915'));
  assert.equal(shots.filter((shot) => shot.scene === 'settings').length, 2);
});

test('a scene can narrow the sizes and themes of the file', () => {
  const doc = validateScenes(
    list({}, [scene(), scene({ name: 'noc', sizes: ['412x915'], themes: ['dark'] })]),
  );
  assert.deepEqual(
    planShots(doc).map((shot) => shot.key),
    [
      'journal--dark--1200x800',
      'journal--light--1200x800',
      'journal--dark--412x915',
      'noc--dark--412x915',
      'journal--light--412x915',
    ],
  );
});

test('the sizes are taken in the order of the file, whichever scene names them first', () => {
  const doc = validateScenes(list({}, [scene({ name: 'telefon', sizes: ['412x915'] }), scene()]));
  assert.deepEqual([...new Set(planShots(doc).map((shot) => shot.size))], ['1200x800', '412x915']);
});

test('a build\'s label has its CI facts and the binary\'s SHA-256, read in pieces', () => {
  const binary = path.join(temp(), 'brulion');
  const bytes = crypto.randomBytes(3 * (1 << 20) + 17);
  fs.writeFileSync(binary, bytes);
  const info = buildInfo({ binary, buildJson: { ciRun: 5, pr: 9, arch: 'aarch64', profile: 'debug', runner: 'ubuntu24', webkitgtk: '2.46', head: 'x' } });
  assert.equal(info.binarySha256, crypto.createHash('sha256').update(bytes).digest('hex'));
  assert.deepEqual(
    { ciRun: info.ciRun, pr: info.pr, arch: info.arch, profile: info.profile, runner: info.runner, webkitgtk: info.webkitgtk },
    { ciRun: 5, pr: 9, arch: 'aarch64', profile: 'debug', runner: 'ubuntu24', webkitgtk: '2.46' },
  );
  assert.equal('head' in info, false, 'the commit is in `commit`, not in `build`');
  assert.equal('binaryMtime' in info, false, 'a CI build has no mtime to speak of');
  assert.ok('binaryMtime' in buildInfo({ binary }));
});

test('a key is made of the scene, the theme and the size, and read back', () => {
  assert.equal(pictureKey('all-pages', 'light', '412x915'), 'all-pages--light--412x915');
  assert.deepEqual(parseKey('all-pages--light--412x915'), { scene: 'all-pages', theme: 'light', size: '412x915' });
  assert.equal(parseKey('zrzut.png'), null);
  assert.equal(parseKey('a--b--c'), null);
  assert.equal(parseKey('a--system--412x915'), null);
});

// ---- PNG ---------------------------------------------------------------------------------------

const CRC = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) {
      c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[n] = c >>> 0;
  }
  return table;
})();
function crc(bytes) {
  let c = 0xffffffff;
  for (const byte of bytes) {
    c = CRC[(c ^ byte) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}
function chunk(type, body) {
  const out = Buffer.alloc(12 + body.length);
  out.writeUInt32BE(body.length, 0);
  out.write(type, 4, 'latin1');
  body.copy(out, 8);
  out.writeUInt32BE(crc(out.subarray(4, 8 + body.length)), 8 + body.length);
  return out;
}
const SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
function pngOf({ width, height, depth = 8, colorType = 2, interlace = 0 }, raw) {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = depth;
  header[9] = colorType;
  header[12] = interlace;
  return Buffer.concat([SIGNATURE, chunk('IHDR', header), chunk('IDAT', zlib.deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
}

const paethPredictor = (a, b, c) => {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
};

/** Filters row `y` of `image` with PNG filter type `filter`, written from the PNG specification. */
function filterRow(image, y, filter) {
  const stride = image.width * image.channels;
  const row = image.data.subarray(y * stride, (y + 1) * stride);
  const previous = y > 0 ? image.data.subarray((y - 1) * stride, y * stride) : Buffer.alloc(stride);
  const out = Buffer.alloc(stride + 1);
  out[0] = filter;
  for (let x = 0; x < stride; x += 1) {
    const left = x >= image.channels ? row[x - image.channels] : 0;
    const up = previous[x];
    const upLeft = x >= image.channels ? previous[x - image.channels] : 0;
    const predictor = [0, left, up, (left + up) >> 1, paethPredictor(left, up, upLeft)][filter];
    out[x + 1] = (row[x] - predictor) & 0xff;
  }
  return out;
}

test('an RGB and an RGBA picture survive encodePng and decodePng', () => {
  for (const channels of [3, 4]) {
    const image = picture(13, 7, (x, y) => [x * 19, y * 33, (x * y) % 256], channels);
    const again = decodePng(encodePng(image));
    assert.equal(again.width, 13);
    assert.equal(again.height, 7);
    assert.equal(again.channels, channels);
    assert.ok(again.data.equals(image.data));
  }
});

test('decodePng undoes every PNG filter type (none, sub, up, average, Paeth)', () => {
  const image = picture(9, 5, (x, y) => [(x * 37 + y * 11) % 256, (x * x + y * 53) % 256, (200 + x * y * 7) % 256]);
  for (let filter = 0; filter <= 4; filter += 1) {
    // One row of each type in one picture: row y uses filter y.
    const raw = Buffer.concat(Array.from({ length: 5 }, (_, y) => filterRow(image, y, (y + filter) % 5)));
    const decoded = decodePng(pngOf({ width: 9, height: 5 }, raw));
    assert.ok(decoded.data.equals(image.data), `filters rotated by ${filter}`);
  }
});

test('interlaced, palette and 16-bit pictures are refused with the reader\'s explicit error', () => {
  const raw = Buffer.alloc(1 + 3 * 2);
  assert.throws(() => decodePng(pngOf({ width: 2, height: 1, interlace: 1 }, raw)), /does not read/);
  assert.throws(() => decodePng(pngOf({ width: 2, height: 1, colorType: 3 }, raw)), /does not read/);
  assert.throws(() => decodePng(pngOf({ width: 2, height: 1, depth: 16 }, raw)), /does not read/);
  assert.throws(() => decodePng(Buffer.from('GIF89a')), /not a PNG file/);
  assert.throws(() => encodePng({ width: 2, height: 1, channels: 2, data: Buffer.alloc(4) }), /3 or 4/);
  assert.throws(() => encodePng({ width: 2, height: 1, channels: 3, data: Buffer.alloc(5) }), /bytes of pixels/);
});

test('readPng gives what it always gave: the size and the colours of its sample grid', () => {
  assert.deepEqual(readPng(encodePng(picture(40, 30, () => [9, 9, 9]))), { width: 40, height: 30, colors: 1 });
  const two = readPng(encodePng(picture(40, 30, (x) => (x < 20 ? [0, 0, 0] : [255, 255, 255]))));
  assert.deepEqual(two, { width: 40, height: 30, colors: 2 });
  // The same on a hand-filtered picture (readPng shares the unfiltering with decodePng).
  const image = picture(8, 5, (x, y) => [x * 30, y * 40, 7]);
  const raw = Buffer.concat(Array.from({ length: 5 }, (_, y) => filterRow(image, y, y)));
  assert.deepEqual(readPng(pngOf({ width: 8, height: 5 }, raw)), readPng(encodePng(image)));
});

// ---- The label ---------------------------------------------------------------------------------

function git(repo, ...args) {
  const done = spawnSync('git', ['-C', repo, '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', '-c', 'commit.gpgsign=false', ...args], {
    encoding: 'utf8',
    env: { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_SYSTEM: '/dev/null' },
  });
  assert.equal(done.status, 0, done.stderr);
  return done.stdout.trim();
}

function repository() {
  const repo = temp('brl-repo-');
  git(repo, 'init', '-q');
  fs.writeFileSync(path.join(repo, 'plik.txt'), 'a\n');
  git(repo, 'add', '.');
  git(repo, 'commit', '-q', '-m', 'first');
  return repo;
}

test('a label has what the pictures are judged by', () => {
  const label = buildLabel({
    key: 'tasks--dark--412x915',
    scene: 'tasks',
    theme: 'dark',
    lang: 'pl',
    requested: '412x915',
    pixels: '412x915',
    source: 'real-app',
    commit: null,
    runtime: { os: 'Linux', arch: 'x86_64', distro: 'nixos', wrapped: 'none', display: 'xvfb' },
  });
  assert.equal(label.schema, 1);
  assert.deepEqual(label.size, { requested: '412x915', pixels: '412x915', devicePixelRatio: 1 });
  for (const field of ['key', 'scene', 'theme', 'lang', 'source', 'commit', 'build', 'runtime', 'takenAt', 'tool']) {
    assert.ok(field in label, field);
  }
  assert.match(label.takenAt, /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/);
  assert.throws(() => buildLabel({ ...label, requested: '1x1', pixels: '1x1', source: 'screenshot' }), /source "screenshot" is not one of real-app, browser-build, mock/);
  assert.throws(() => buildLabel({ ...label, requested: '1x1', pixels: '1x1', source: 'mock', theme: 'system' }), /theme "system"/);
});

test('the commit of a CI build is the build\'s own; a checkout\'s is the checkout\'s and says so', () => {
  const ci = commitInfo({ root, buildJson: { head: 'a'.repeat(40), merge: 'b'.repeat(40) } });
  assert.deepEqual(ci, { sha: 'a'.repeat(40), from: 'ci-build', head: 'a'.repeat(40), merge: 'b'.repeat(40), dirty: false });

  const repo = repository();
  const head = git(repo, 'rev-parse', 'HEAD');
  const clean = commitInfo({ root: repo, binary: path.join(repo, 'target', 'brulion') });
  assert.equal(clean.sha, head);
  assert.equal(clean.from, 'checkout');
  assert.equal(clean.dirty, false);
  assert.match(clean.note, /not proven to be the binary's/);
  fs.writeFileSync(path.join(repo, 'zażółć.txt'), 'b\n');
  assert.equal(commitInfo({ root: repo }).dirty, true);
});

test('a binary outside the checkout with no build.json gets no commit: it is never guessed', () => {
  const repo = repository();
  const outside = path.join(temp('brl-bin-'), 'brulion');
  fs.writeFileSync(outside, '#!/bin/sh\n');
  assert.equal(commitInfo({ root: repo, binary: outside }), null);
  assert.equal(commitInfo({ root: temp('brl-norepo-'), binary: null }), null);
});

test('label writes the label of a browser-build or mock picture, reading the size from the PNG', () => {
  const folder = temp();
  const file = path.join(folder, 'tasks--light--412x915.png');
  fs.writeFileSync(file, encodePng(picture(412, 915, () => [250, 250, 250])));
  const label = labelPicture({ png: file, source: 'browser-build', theme: 'light', root });
  assert.equal(label.source, 'browser-build');
  assert.equal(label.size.pixels, '412x915');
  assert.equal(label.scene, 'tasks');
  assert.deepEqual(readLabel(file), label);
  assert.equal(fs.existsSync(`${file}.json`), true);

  const free = path.join(folder, 'szkic.png');
  fs.writeFileSync(free, encodePng(picture(20, 10, () => [1, 2, 3])));
  assert.throws(() => labelPicture({ png: free, source: 'mock', root }), /say the theme with --theme/);
  assert.equal(labelPicture({ png: free, source: 'mock', theme: 'dark', scene: 'szkic', root }).scene, 'szkic');
});

test('label refuses real-app, an unknown source, a theme or size that disagrees with the name', () => {
  const folder = temp();
  const file = path.join(folder, 'tasks--light--200x100.png');
  fs.writeFileSync(file, encodePng(picture(200, 100, () => [1, 2, 3])));
  assert.throws(() => labelPicture({ png: file, source: 'real-app', theme: 'light', root }), /only be claimed by `scenes`/);
  assert.throws(() => labelPicture({ png: file, source: 'screenshot', theme: 'light', root }), /--source is one of browser-build, mock/);
  assert.throws(() => labelPicture({ png: file, source: 'mock', theme: 'dark', root }), /named for the light theme/);
  assert.throws(() => labelPicture({ png: file, source: 'mock', theme: 'light', scene: 'inna', root }), /named for the scene tasks/);
  const wrong = path.join(folder, 'tasks--light--999x999.png');
  fs.writeFileSync(wrong, encodePng(picture(200, 100, () => [1, 2, 3])));
  assert.throws(() => labelPicture({ png: wrong, source: 'mock', root }), /named for 999x999 and holds 200x100/);
  assert.equal(fs.existsSync(`${wrong}.json`), false);
  assert.throws(() => labelPicture({ png: path.join(folder, 'brak.png'), source: 'mock', theme: 'dark', root }), /no such picture/);
});

// ---- Comparing sets ----------------------------------------------------------------------------

const RUNTIME = { os: 'Linux', arch: 'x86_64', distro: 'nixos 27.05', wrapped: 'none', display: 'xvfb' };

/** A folder of labelled pictures: `shots` is `[key, picture, label overrides]`. */
function set(shots, overrides = {}) {
  const folder = temp('brl-set-');
  for (const [key, image, extra = {}] of shots) {
    const file = path.join(folder, `${key}.png`);
    fs.writeFileSync(file, encodePng(image));
    const parsed = parseKey(key);
    writeLabel(
      file,
      buildLabel({
        key,
        scene: parsed.scene,
        theme: parsed.theme,
        lang: 'pl',
        requested: parsed.size,
        pixels: `${image.width}x${image.height}`,
        source: 'real-app',
        commit: { sha: 'c'.repeat(40), from: 'ci-build', head: 'c'.repeat(40), merge: 'd'.repeat(40), dirty: false },
        runtime: RUNTIME,
        takenAt: '2026-12-21T10:00:00Z',
        ...overrides,
        ...extra,
      }),
    );
  }
  return folder;
}
const grey = (w = 120, h = 100) => picture(w, h, () => [40, 40, 40]);
const withPixel = (image, x, y, rgb) => {
  const copy = { ...image, data: Buffer.from(image.data) };
  copy.data.set(rgb, (y * image.width + x) * image.channels);
  return copy;
};

test('two identical sets are all identical', () => {
  const a = set([['journal--dark--120x100', grey()], ['tasks--dark--120x100', grey()]]);
  const b = set([['journal--dark--120x100', grey()], ['tasks--dark--120x100', grey()]]);
  const result = diffSets(a, b, { outDir: temp('brl-out-') });
  assert.deepEqual(result.errors, []);
  assert.deepEqual(result.counts, { changed: 0, 'size-changed': 0, added: 0, removed: 0, identical: 2 });
});

test('one changed pixel is found with its count, box and a diff picture that marks it', () => {
  const out = temp('brl-out-');
  const a = set([['journal--dark--120x100', grey()]]);
  const b = set([['journal--dark--120x100', withPixel(grey(), 7, 3, [200, 40, 40])]]);
  const result = diffSets(a, b, { outDir: out });
  const [entry] = result.entries;
  assert.equal(entry.status, 'changed');
  assert.equal(entry.changedPixels, 1);
  assert.deepEqual(entry.bbox, [7, 3, 7, 3]);
  assert.equal(entry.ratio, 1 / 12000);
  const diff = decodePng(fs.readFileSync(path.join(out, 'journal--dark--120x100.diff.png')));
  const at = (x, y) => [...diff.data.subarray((y * diff.width + x) * 3, (y * diff.width + x) * 3 + 3)];
  assert.deepEqual(at(7, 3), [0xff, 0x00, 0x40]);
  assert.deepEqual(at(0, 0), [12, 12, 12], 'the rest is the before picture, dimmed to 30 %');
});

test('sets are paired by name, not by order or by what a listing gives', () => {
  const pictures = {
    'a--dark--120x100': grey(),
    'b--dark--120x100': withPixel(grey(), 1, 1, [255, 255, 255]),
    'c--dark--120x100': withPixel(grey(), 2, 2, [255, 0, 0]),
  };
  const forward = Object.entries(pictures);
  const backward = [...forward].reverse();
  const result = diffSets(set(forward), set(backward), { outDir: temp('brl-out-') });
  assert.deepEqual(result.errors, []);
  assert.deepEqual(result.counts, { changed: 0, 'size-changed': 0, added: 0, removed: 0, identical: 3 });
  // A picture missing at the front shifts every position and no name: only by name are b and c still b and c.
  const shifted = diffSets(set(forward), set(backward.filter(([key]) => key !== 'a--dark--120x100')), { outDir: temp('brl-out-') });
  assert.deepEqual(shifted.counts, { changed: 0, 'size-changed': 0, added: 0, removed: 1, identical: 2 });
  assert.deepEqual(shifted.entries.filter((e) => e.status === 'removed').map((e) => e.key), ['a--dark--120x100']);
  // …and when one picture really changes, it is that one that is named.
  const changed = diffSets(
    set(forward),
    set(backward.map(([key, image]) => (key === 'b--dark--120x100' ? [key, grey()] : [key, image]))),
    { outDir: temp('brl-out-') },
  );
  assert.deepEqual(changed.entries.filter((e) => e.status === 'changed').map((e) => e.key), ['b--dark--120x100']);
});

test('added, removed and size-changed pictures are told apart', () => {
  const a = set([['gone--dark--120x100', grey()], ['both--dark--120x100', grey()], ['big--dark--120x100', grey(120, 100)]]);
  const b = set([['new--dark--120x100', grey()], ['both--dark--120x100', grey()], ['big--dark--120x100', grey(120, 110)]]);
  const result = diffSets(a, b, { outDir: temp('brl-out-') });
  const status = Object.fromEntries(result.entries.map((e) => [e.key, e.status]));
  assert.deepEqual(status, {
    'big--dark--120x100': 'size-changed',
    'new--dark--120x100': 'added',
    'gone--dark--120x100': 'removed',
    'both--dark--120x100': 'identical',
  });
  assert.deepEqual(result.entries.find((e) => e.status === 'size-changed').sizes, { before: '120x100', after: '120x110' });
});

test('a tolerance hides a difference of that size per channel and no more', () => {
  const a = set([['journal--dark--120x100', grey()]]);
  const b = set([['journal--dark--120x100', withPixel(grey(), 4, 4, [42, 40, 40])]]);
  assert.equal(diffSets(a, b, { outDir: temp('brl-out-'), tolerance: 2 }).counts.identical, 1);
  assert.equal(diffSets(a, b, { outDir: temp('brl-out-'), tolerance: 1 }).counts.changed, 1);
  assert.equal(diffSets(a, b, { outDir: temp('brl-out-') }).counts.changed, 1);
});

test('a picture with no label, or a label that disagrees with its name, is an error naming it', () => {
  const a = set([['journal--dark--120x100', grey()]]);
  const b = set([['journal--dark--120x100', grey()]]);
  fs.rmSync(path.join(b, 'journal--dark--120x100.png.json'));
  const missing = diffSets(a, b, { outDir: temp('brl-out-') });
  assert.equal(missing.errors.length, 1);
  assert.match(missing.errors[0], /after: journal--dark--120x100\.png has no label.*app-control\.sh label/);
  assert.deepEqual(missing.entries, []);

  const liar = set([['journal--dark--120x100', grey(), { theme: 'light' }]]);
  const wrong = diffSets(a, liar, { outDir: temp('brl-out-') });
  assert.match(wrong.errors.join('\n'), /the label of journal--dark--120x100\.png says journal\/light\/120x100, its name says journal\/dark\/120x100/);

  const broken = set([['journal--dark--120x100', grey()]]);
  fs.writeFileSync(path.join(broken, 'journal--dark--120x100.png'), 'not a png');
  assert.match(diffSets(a, broken, { outDir: temp('brl-out-') }).errors.join('\n'), /journal--dark--120x100\.png cannot be read/);
});

test('sets that are not what they claim to be are warned about, never silently compared', () => {
  const a = set([['journal--dark--120x100', grey()]], { source: 'mock' });
  const b = set([['journal--dark--120x100', grey()]]);
  const result = diffSets(a, b, { outDir: temp('brl-out-') });
  const texts = result.warnings.map((w) => w.text).join('\n');
  assert.match(texts, /mock vs real-app is not a before\/after of the app/);
  assert.match(texts, /both sides are commit cccccccccccc/);

  const other = set([['journal--dark--120x100', grey()]], {
    runtime: { ...RUNTIME, distro: 'ubuntu 24.04', wrapped: 'nix', arch: 'aarch64' },
    lang: 'en',
    takenAt: '2026-12-22T10:00:00Z',
  });
  const text = diffSets(b, other, { outDir: temp('brl-out-') }).warnings.map((w) => w.text).join('\n');
  assert.match(text, /runtime\.distro differs \(nixos 27\.05 → ubuntu 24\.04\)/);
  assert.match(text, /runtime\.wrapped differs/);
  assert.match(text, /runtime\.arch differs/);
  assert.match(text, /different languages \(pl → en\)/);
  assert.match(text, /taken on different days \(2026-12-21 → 2026-12-22\)/);
});

test('the comparison reads as a table to paste into a pull request, the biggest change first', () => {
  const a = set([['a--dark--120x100', grey()], ['b--dark--120x100', grey()], ['c--dark--120x100', grey()]]);
  const b = set([
    ['a--dark--120x100', withPixel(grey(), 0, 0, [255, 0, 0])],
    ['b--dark--120x100', picture(120, 100, (x) => (x < 60 ? [40, 40, 40] : [250, 250, 250]))],
    ['c--dark--120x100', grey()],
  ]);
  const result = diffSets(a, b, { outDir: temp('brl-out-') });
  const markdown = renderDiffMarkdown(result);
  assert.match(markdown, /1 identical/);
  const rows = markdown.split('\n').filter((line) => line.startsWith('| ') && !line.startsWith('| Picture') && !line.startsWith('|---'));
  assert.equal(rows.length, 2);
  assert.match(rows[0], /^\| b--dark--120x100 \| real-app@ccccccccc \| real-app@ccccccccc \| changed \| 50\.00 % \| \[60, 0, 119, 99\] \|$/);
  assert.match(rows[1], /^\| a--dark--120x100 .*\[0, 0, 0, 0\]/);
});

// ---- The scripts, as they are called -----------------------------------------------------------

function node(...args) {
  const done = spawnSync(process.execPath, [runner, ...args], { encoding: 'utf8' });
  return { status: done.status, out: `${done.stdout}${done.stderr}` };
}
function bash(env, ...args) {
  const done = spawnSync('bash', [control, ...args], { encoding: 'utf8', env: { ...process.env, ...env }, timeout: 180_000 });
  return { status: done.status, out: `${done.stdout}${done.stderr}` };
}

test('diff through the script: files for a pull request, exit 0, 1 with --fail-on-change, 2 for a bad label', () => {
  const a = set([['journal--dark--120x100', grey()]]);
  const b = set([['journal--dark--120x100', withPixel(grey(), 7, 3, [255, 255, 255])]]);
  const out = temp('brl-out-');
  const done = bash({}, 'diff', a, b, '--out', out);
  assert.equal(done.status, 0, done.out);
  const json = JSON.parse(fs.readFileSync(path.join(out, 'diff.json'), 'utf8'));
  assert.equal(json.counts.changed, 1);
  assert.equal(json.entries[0].key, 'journal--dark--120x100');
  assert.match(fs.readFileSync(path.join(out, 'diff.md'), 'utf8'), /\| journal--dark--120x100 \|/);
  assert.ok(fs.existsSync(path.join(out, 'journal--dark--120x100.diff.png')));

  assert.equal(bash({}, 'diff', a, b, '--out', temp('brl-out-'), '--fail-on-change').status, 1);
  assert.equal(bash({}, 'diff', a, a, '--out', temp('brl-out-'), '--fail-on-change').status, 0);
  fs.rmSync(path.join(b, 'journal--dark--120x100.png.json'));
  const bad = bash({}, 'diff', a, b, '--out', temp('brl-out-'));
  assert.equal(bad.status, 2, bad.out);
  assert.match(bad.out, /has no label/);
  assert.equal(bash({}, 'diff', a, b).status, 2, 'diff needs --out');
  assert.equal(bash({}, 'diff', a, b, '--out', temp(), '--tolerance', '999').status, 2);
});

test('label through the script: a mock picture is labelled, real-app is refused', () => {
  const folder = temp();
  const file = path.join(folder, 'szkic.png');
  fs.writeFileSync(file, encodePng(picture(30, 20, () => [9, 9, 9])));
  const done = bash({}, 'label', file, '--source', 'mock', '--theme', 'dark');
  assert.equal(done.status, 0, done.out);
  assert.equal(JSON.parse(fs.readFileSync(`${file}.json`, 'utf8')).source, 'mock');
  const refused = bash({}, 'label', file, '--source', 'real-app', '--theme', 'dark');
  assert.equal(refused.status, 2);
  assert.match(refused.out, /only be claimed by `scenes`/);
});

test('validate prints the shots of a good list and the path of each problem of a bad one', () => {
  const folder = temp();
  const good = node('validate', path.join(root, 'scripts', 'app-control-scenes', 'core.json'));
  assert.equal(good.status, 0, good.out);
  assert.equal(good.out.trim().split('\n').length, 30);
  const bad = path.join(folder, 'zła.json');
  fs.writeFileSync(bad, JSON.stringify(list({}, [scene({ name: 'Dziennik' })])));
  const refused = node('validate', bad);
  assert.equal(refused.status, 2);
  assert.match(refused.out, /\$\.scenes\[0\]\.name: "Dziennik"/);
});

// ---- `scenes` against stand-ins ----------------------------------------------------------------

const stubSkip =
  (process.platform !== 'linux' && "the stand-ins need Linux (setsid, Xvfb's -displayfd)") ||
  (spawnSync('sh', ['-c', 'command -v setsid'], { encoding: 'utf8' }).status !== 0 && 'no setsid');

/**
 * Stand-ins for the app, brulion-cli, Xvfb and dbus-run-session. The app listens on a real Unix
 * domain socket at `${BRULION_APP_INSTANCE}-control` speaking the Control JSON-lines protocol
 * (`tests/desktop/lib/control.mjs`), logs every connection/call to `socket-events.jsonl`, keeps
 * theme/route/popups in memory, and writes PNG screenshots of the requested window size.
 * `brulion-cli` logs every subprocess invocation to `cli-calls.jsonl` and forwards `app ...`
 * commands over the same Control socket (used by `app-control.sh up` and `down`).
 */
function standIns() {
  const folder = fs.mkdtempSync('/tmp/brl-sc-');
  folders.push(folder);
  const bin = path.join(folder, 'bin');
  fs.mkdirSync(bin);
  const socketLog = path.join(folder, 'socket-events.jsonl');
  const cliLog = path.join(folder, 'cli-calls.jsonl');
  const stub = (file, body, interpreter = '#!/usr/bin/env bash') => fs.writeFileSync(path.join(bin, file), `${interpreter}\n${body}\n`, { mode: 0o755 });
  stub('Xvfb', 'echo 97 >&3\nexec sleep 300');
  stub('dbus-run-session', '[[ $1 == -- ]] && shift\nexec "$@"');
  stub(
    'brulion',
    `
import fs from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { encodePng } from ${JSON.stringify(path.join(root, 'tests/desktop/lib/png.mjs'))};

const args = process.argv.slice(2);
const home = process.env.HOME;
fs.writeFileSync(path.join(home, 'appargs'), args.join(' '));
const sizeIdx = args.indexOf('--size');
const [w, h] = (sizeIdx >= 0 ? args[sizeIdx + 1] : '1200x800').split('x').map(Number);
const instance = process.env.BRULION_APP_INSTANCE;
const socketPath = \`\${instance}-control\`;
const logFile = ${JSON.stringify(socketLog)};
const log = (entry) => fs.appendFileSync(logFile, JSON.stringify({ instance, ...entry }) + '\\n');

let theme = 'system';
let route = 'journal';
let openPopups = process.env.STUB_OPEN_POPUP ? ['dialog'] : [];
let nextConnId = 1;

try { fs.unlinkSync(socketPath); } catch {}

const server = net.createServer((socket) => {
  const connId = nextConnId++;
  let client = null;
  let buf = '';
  log({ event: 'connect', connId });
  socket.setEncoding('utf8');
  socket.on('data', (chunk) => {
    buf += chunk;
    for (;;) {
      const nl = buf.indexOf('\\n');
      if (nl === -1) return;
      const line = buf.slice(0, nl).trim();
      buf = buf.slice(nl + 1);
      if (!line) continue;
      const req = JSON.parse(line);
      const { id, method, params = {} } = req;
      const ok = (result = {}) => socket.write(JSON.stringify({ id, ok: true, result }) + '\\n');
      const err = (code, message) => socket.write(JSON.stringify({ id, ok: false, error: { code, message } }) + '\\n');

      if (method === 'hello') {
        client = params.client ?? 'unknown';
        log({ event: 'hello', connId, client });
        ok({ protocol: 1 });
        continue;
      }
      log({ event: 'call', connId, client, method, params });

      if (JSON.stringify(params).includes('FAIL')) {
        err('not_found', 'stand-in: this step fails');
      } else if (method === 'state') {
        ok({ window: { width: w, height: h }, language: 'pl', openPopups: [...openPopups] });
      } else if (method === 'settings') {
        ok({ settings: [{ key: 'themeMode', value: theme }] });
      } else if (method === 'set' && (params.key === 'theme' || params.key === 'themeMode')) {
        if (!process.env.STUB_IGNORE_THEME) theme = params.value;
        ok({ key: params.key, value: params.value });
      } else if (method === 'navigate') {
        route = typeof params.route === 'string' ? params.route : JSON.stringify(params.route);
        if (process.env.STUB_OPEN_POPUP) openPopups = ['dialog'];
        ok({ route: params.route });
      } else if (method === 'open') {
        route = String(params.ref ?? '');
        ok({ ref: params.ref });
      } else if (method === 'key') {
        if (params.sequence === 'Escape') openPopups = [];
        ok({});
      } else if (method === 'waitFor') {
        if (params.objectName === 'intro-view') {
          err('timeout', 'no intro');
        } else if (params.idle && Number(params.ms ?? 0) >= 6000 && process.env.STUB_NEVER_IDLE) {
          err('timeout', 'still changing');
        } else {
          ok({});
        }
      } else if (method === 'screenshot') {
        const dark = (theme === 'system' ? 'dark' : theme) === 'dark';
        const shade = (route.length * 17) % 60;
        const data = Buffer.alloc(w * h * 3);
        for (let at = 0; at < data.length; at += 3) {
          const v = dark ? 20 + shade : 230 - shade;
          data[at] = v;
          data[at + 1] = v;
          data[at + 2] = v;
        }
        fs.writeFileSync(params.path, encodePng({ width: w, height: h, channels: 3, data }));
        ok({ path: params.path, width: w, height: h, devicePixelRatio: 1 });
      } else if (method === 'quit') {
        ok({});
        server.close(() => {
          try { fs.unlinkSync(socketPath); } catch {}
          process.exit(0);
        });
      } else {
        ok({});
      }
    }
  });
});

server.listen(socketPath);
process.on('SIGTERM', () => {
  server.close(() => {
    try { fs.unlinkSync(socketPath); } catch {}
    process.exit(0);
  });
});
`,
    '#!/usr/bin/env node',
  );
  stub(
    'brulion-cli',
    `
import fs from 'node:fs';
import { Control, ControlError } from ${JSON.stringify(path.join(root, 'tests/desktop/lib/control.mjs'))};

const args = process.argv.slice(2);
const instance = process.env.BRULION_APP_INSTANCE;
fs.appendFileSync(${JSON.stringify(cliLog)}, JSON.stringify({ instance, args }) + '\\n');

const [, verb, a, b] = args;
const ctrl = await Control.connect({ path: \`\${instance}-control\` }, 'brulion-cli');
try {
  let method = verb;
  let params = {};
  if (verb === 'set') {
    params = { key: a, value: b };
  } else if (verb === 'navigate') {
    params = { route: a && a.startsWith('{') ? JSON.parse(a) : a };
  } else if (verb === 'open') {
    params = { ref: a };
  } else if (verb === 'screenshot') {
    params = { path: a };
  } else if (verb === 'key') {
    params = { sequence: a };
  } else if (verb === 'type') {
    params = { text: args.slice(2).join(' ') };
  } else if (verb === 'click') {
    params = a === '--type' ? { type: b } : a === '--object-name' ? { objectName: b } : { text: a };
  } else if (verb === 'wait') {
    method = 'waitFor';
    for (let i = 2; i < args.length; i += 1) {
      if (args[i] === '--idle') params.idle = true;
      else if (args[i] === '--gone') params.gone = true;
      else if (args[i] === '--timeout') params.ms = Number(args[++i]);
      else if (args[i] === '--object-name') params.objectName = args[++i];
      else if (args[i] === '--type') params.type = args[++i];
      else if (args[i] === '--route') {
        const raw = args[++i];
        params.route = raw.startsWith('{') ? JSON.parse(raw) : raw;
      }
    }
  }
  const result = await ctrl.call(method, params, 20_000);
  console.log(JSON.stringify({ ok: true, result }));
} catch (err) {
  if (err instanceof ControlError && err.code === 'timeout') {
    console.error(err.message);
    process.exit(3);
  }
  console.error(err.message);
  process.exit(5);
} finally {
  ctrl.close();
}
`,
    '#!/usr/bin/env node',
  );
  return folder;
}

function scenesRun(folder, extra = [], env = {}) {
  const bin = path.join(folder, 'bin');
  const scenes = path.join(folder, 'sceny.json');
  fs.writeFileSync(
    scenes,
    JSON.stringify({
      schema: 1,
      sizes: ['412x915', '600x700'],
      lang: 'pl',
      scenes: [
        { name: 'dziennik', steps: [['app', 'navigate', 'journal']] },
        { name: 'zadania', steps: [['app', 'navigate', 'tasks']], sizes: ['600x700'] },
      ],
    }),
  );
  const out = path.join(folder, 'wynik żółw');
  return {
    dir: out,
    scenes,
    ...bash(
      { PATH: `${bin}:${process.env.PATH}`, XDG_RUNTIME_DIR: folder, ...env },
      'scenes',
      scenes,
      '--out',
      out,
      '--app',
      path.join(bin, 'brulion'),
      '--cli',
      path.join(bin, 'brulion-cli'),
      ...extra,
    ),
  };
}

test('scenes takes every picture in both themes at each size, labelled, and removes its instances', { skip: stubSkip }, () => {
  const folder = standIns();
  const done = scenesRun(folder);
  assert.equal(done.status, 0, done.out);
  const keys = [
    'dziennik--dark--412x915',
    'dziennik--dark--600x700',
    'dziennik--light--412x915',
    'dziennik--light--600x700',
    'zadania--dark--600x700',
    'zadania--light--600x700',
  ];
  assert.deepEqual(
    fs.readdirSync(done.dir).filter((name) => name.endsWith('.png')).sort(),
    keys.map((key) => `${key}.png`),
  );
  for (const key of keys) {
    const label = readLabel(path.join(done.dir, `${key}.png`));
    const parsed = parseKey(key);
    assert.equal(label.key, key);
    assert.equal(label.source, 'real-app');
    assert.equal(label.theme, parsed.theme);
    assert.equal(label.scene, parsed.scene);
    assert.equal(label.lang, 'pl');
    assert.equal(label.settled, true);
    assert.equal(label.size.requested, parsed.size);
    assert.equal(label.size.pixels, parsed.size);
    assert.equal(label.runtime.os, 'Linux');
    assert.equal(label.commit, null, 'a binary outside the checkout with no build.json: the commit is not guessed');
    const picture = readPng(fs.readFileSync(path.join(done.dir, `${key}.png`)));
    assert.equal(`${picture.width}x${picture.height}`, parsed.size);
  }
  const manifest = JSON.parse(fs.readFileSync(path.join(done.dir, 'manifest.json'), 'utf8'));
  assert.deepEqual(manifest.keys.sort(), keys);
  assert.match(manifest.scenesSha256, /^[0-9a-f]{64}$/);
  // Both themes really were shown: for every scene and size, dark and light differ.
  for (const key of keys.filter((k) => k.includes('--dark--'))) {
    const dark = fs.readFileSync(path.join(done.dir, `${key}.png`));
    const light = fs.readFileSync(path.join(done.dir, `${key.replace('--dark--', '--light--')}.png`));
    assert.ok(!dark.equals(light), `${key}: dark and light are the same picture`);
  }
  for (const size of ['412x915', '600x700']) {
    assert.equal(bash({ XDG_RUNTIME_DIR: folder }, 'status', '--name', `sc-${size}`).status, 1);
  }
});

test('a page that never stops changing still gets its picture, labelled settled: false, and a warning', { skip: stubSkip }, () => {
  const folder = standIns();
  const done = scenesRun(folder, [], { STUB_NEVER_IDLE: '1' });
  assert.equal(done.status, 0, done.out);
  assert.match(done.out, /scene dziennik \(dark, 412x915\): the page was still changing after \d+ ms/);
  const label = readLabel(path.join(done.dir, 'dziennik--dark--412x915.png'));
  assert.equal(label.settled, false);
  // A comparison says so, too.
  const result = diffSets(done.dir, done.dir, { outDir: temp('brl-out-') });
  assert.match(result.warnings.map((w) => w.text).join('\n'), /the before picture was taken while the page was still changing/);
});

test('scenes fails, naming the scene and the step, when a step fails, and takes the instance down', { skip: stubSkip }, () => {
  const folder = standIns();
  const scenes = path.join(folder, 'zla.json');
  fs.writeFileSync(
    scenes,
    JSON.stringify({ schema: 1, sizes: ['412x915'], scenes: [{ name: 'dziennik', steps: [['app', 'navigate', 'journal'], ['app', 'click', 'FAIL']] }] }),
  );
  const bin = path.join(folder, 'bin');
  const done = bash(
    { PATH: `${bin}:${process.env.PATH}`, XDG_RUNTIME_DIR: folder },
    'scenes', scenes, '--out', path.join(folder, 'out'), '--app', path.join(bin, 'brulion'), '--cli', path.join(bin, 'brulion-cli'),
  );
  assert.equal(done.status, 1, done.out);
  assert.match(done.out, /scene dziennik \((dark|light), 412x915\), step \["app","click","FAIL"\] failed:/);
  assert.match(done.out, /stand-in: this step fails/);
  assert.equal(bash({ XDG_RUNTIME_DIR: folder }, 'status', '--name', 'sc-412x915').status, 1);
});

test('scenes fails when the theme did not take: a picture is never labelled with a theme it does not show', { skip: stubSkip }, () => {
  const folder = standIns();
  const done = scenesRun(folder, [], { STUB_IGNORE_THEME: '1' });
  assert.equal(done.status, 1, done.out);
  assert.match(done.out, /theme dark: `app settings` says themeMode is "system" after `app set theme dark`/);
  assert.equal(fs.existsSync(path.join(done.dir, 'manifest.json')), false);
});

test('scenes refuses a bad scene list, --app with --pr, and options of up', { skip: stubSkip }, () => {
  const folder = standIns();
  const bin = path.join(folder, 'bin');
  const env = { PATH: `${bin}:${process.env.PATH}`, XDG_RUNTIME_DIR: folder };
  const bad = path.join(folder, 'zla.json');
  fs.writeFileSync(bad, JSON.stringify({ schema: 1, sizes: ['412x915'], scenes: [{ name: 'Dziennik', steps: [['app', 'quit']] }] }));
  const refused = bash(env, 'scenes', bad, '--out', path.join(folder, 'out'), '--app', path.join(bin, 'brulion'), '--cli', path.join(bin, 'brulion-cli'));
  assert.equal(refused.status, 2, refused.out);
  assert.match(refused.out, /\$\.scenes\[0\]\.name/);
  assert.match(refused.out, /\$\.scenes\[0\]\.steps\[0\]: "app quit" is not allowed/);
  assert.equal(fs.existsSync(path.join(folder, 'out', 'manifest.json')), false);

  const both = bash(env, 'scenes', bad, '--out', path.join(folder, 'out'), '--pr', '1', '--app', path.join(bin, 'brulion'));
  assert.equal(both.status, 2);
  assert.match(both.out, /fetches the app and brulion-cli itself/);
  const size = bash(env, 'scenes', bad, '--out', path.join(folder, 'out'), '--size', '412x915');
  assert.equal(size.status, 2);
  assert.match(size.out, /takes its window sizes from the scene file/);
  assert.equal(bash(env, 'up', '--pr', 'abc').status, 2);
  assert.equal(bash(env, 'up', '--pr', '1', '--app', 'x').status, 2);
  assert.equal(bash(env, 'shot', '--pr', '1', 'a.png').status, 2);
});

test('scenes reuses one persistent Control socket per instance with zero per-step brulion-cli spawns (popups + Polish text)', { skip: stubSkip }, () => {
  const folder = standIns();
  const bin = path.join(folder, 'bin');
  const scenes = path.join(folder, 'sceny-socket.json');
  fs.writeFileSync(
    scenes,
    JSON.stringify({
      schema: 1,
      sizes: ['412x915', '600x700'],
      themes: ['dark', 'light'],
      lang: 'pl',
      scenes: [
        {
          name: 'dziennik',
          steps: [
            ['app', 'navigate', 'journal'],
            ['app', 'wait', '--route', 'journal'],
          ],
        },
        {
          name: 'szukaj',
          steps: [
            ['app', 'navigate', 'search'],
            ['app', 'click', '--type', 'searchbox'],
            ['app', 'type', 'zażółć gęślą jaźń ąćęłńóśźż'],
          ],
        },
      ],
    }),
  );
  const out = path.join(folder, 'wynik-żółw');
  const done = bash(
    { PATH: `${bin}:${process.env.PATH}`, XDG_RUNTIME_DIR: folder, STUB_OPEN_POPUP: '1' },
    'scenes',
    scenes,
    '--out',
    out,
    '--app',
    path.join(bin, 'brulion'),
    '--cli',
    path.join(bin, 'brulion-cli'),
  );
  assert.equal(done.status, 0, done.out);

  const socketEvents = fs
    .readFileSync(path.join(folder, 'socket-events.jsonl'), 'utf8')
    .trim()
    .split('\n')
    .map((line) => JSON.parse(line));
  const cliCalls = fs
    .readFileSync(path.join(folder, 'cli-calls.jsonl'), 'utf8')
    .trim()
    .split('\n')
    .map((line) => JSON.parse(line));

  // Exactly one persistent Control connection from `app-control-scenes` per launched instance (2 sizes).
  const sceneHellos = socketEvents.filter((e) => e.event === 'hello' && e.client === 'app-control-scenes');
  assert.equal(
    sceneHellos.length,
    2,
    `expected exactly 1 persistent Control socket connection per launched instance (2 total), got ${sceneHellos.length}`,
  );
  assert.equal(new Set(sceneHellos.map((e) => e.instance)).size, 2);

  // Every theme/scene/popup/screenshot call ran over the persistent `app-control-scenes` socket.
  const sceneCalls = socketEvents.filter((e) => e.event === 'call' && e.client === 'app-control-scenes');
  for (const expectedMethod of ['set', 'settings', 'state', 'key', 'navigate', 'click', 'type', 'waitFor', 'screenshot']) {
    assert.ok(
      sceneCalls.some((c) => c.method === expectedMethod),
      `expected persistent Control call for method ${expectedMethod}`,
    );
  }
  assert.ok(
    sceneCalls.some((c) => c.method === 'key' && c.params?.sequence === 'Escape'),
    'expected closePopups to dismiss openPopups via Escape over the persistent Control socket',
  );
  assert.ok(
    sceneCalls.some((c) => c.method === 'type' && c.params?.text === 'zażółć gęślą jaźń ąćęłńóśźż'),
    'expected Polish diacritics to traverse the persistent Control socket verbatim',
  );

  // Zero per-step brulion-cli subprocess spawns for Control commands during the scene/theme loop.
  const forbiddenCliVerbs = new Set(['set', 'settings', 'navigate', 'click', 'type', 'key', 'screenshot']);
  const leakedCli = cliCalls.filter((entry) => entry.args[0] === 'app' && forbiddenCliVerbs.has(entry.args[1]));
  assert.deepEqual(
    leakedCli,
    [],
    `expected zero per-step brulion-cli spawns for scene/theme steps, found: ${JSON.stringify(leakedCli)}`,
  );
});

test('translateAppStep maps every supported brulion-cli app command to Control JSON-RPC and leaves non-Control commands as null', async () => {
  const mod = await import(new URL('../../scripts/app-control-scenes.mjs', import.meta.url));
  assert.equal(typeof mod.translateAppStep, 'function', 'app-control-scenes.mjs must export translateAppStep');
  const { translateAppStep } = mod;

  // Every step in the shipped core.json translates cleanly.
  for (const entry of core.scenes) {
    for (const step of entry.steps) {
      const mapped = translateAppStep(step);
      assert.ok(mapped && typeof mapped.method === 'string', `core.json step failed to translate: ${JSON.stringify(step)}`);
    }
  }

  assert.deepEqual(translateAppStep(['app', 'state']), { method: 'state', params: {}, timeoutMs: 20_000 });
  assert.deepEqual(translateAppStep(['app', 'navigate', 'tasks', '--side']), {
    method: 'navigate',
    params: { route: 'tasks', side: true },
    timeoutMs: 20_000,
  });
  assert.deepEqual(translateAppStep(['app', 'navigate', '{"view":"page","path":"Żółć.md"}']), {
    method: 'navigate',
    params: { route: { view: 'page', path: 'Żółć.md' } },
    timeoutMs: 20_000,
  });
  assert.deepEqual(translateAppStep(['app', 'open', 'Projekty/Brulion QA Przegląd', '--line', '12', '--side']), {
    method: 'open',
    params: { ref: 'Projekty/Brulion QA Przegląd', line: 12, side: true },
    timeoutMs: 20_000,
  });
  assert.deepEqual(translateAppStep(['app', 'click', 'h12', '--button', 'right', '--modifiers', 'ctrl+shift']), {
    method: 'click',
    params: { handle: 'h12', button: 'right', modifiers: 'ctrl+shift' },
    timeoutMs: 20_000,
  });
  assert.deepEqual(translateAppStep(['app', 'click', '120,340', '--device', 'touch']), {
    method: 'click',
    params: { x: 120, y: 340, device: 'touch' },
    timeoutMs: 20_000,
  });
  assert.deepEqual(translateAppStep(['app', 'click', '--object-name=shellPalette', '--exact']), {
    method: 'click',
    params: { objectName: 'shellPalette', exact: true },
    timeoutMs: 20_000,
  });
  assert.deepEqual(translateAppStep(['app', 'scroll', '--object-name', 'page-view', '--dy', '240']), {
    method: 'scroll',
    params: { objectName: 'page-view', dx: 0, dy: 240 },
    timeoutMs: 20_000,
  });
  assert.deepEqual(translateAppStep(['app', 'drag', '10,20', '30,40', '--hold-ms', '450']), {
    method: 'drag',
    params: { from: { x: 10, y: 20 }, to: { x: 30, y: 40 }, holdMs: 450 },
    timeoutMs: 20_000,
  });
  assert.deepEqual(translateAppStep(['app', 'wait', '--route', '{"view":"page"}', '--timeout', '9000']), {
    method: 'waitFor',
    params: { route: { view: 'page' }, ms: 9000 },
    timeoutMs: 19_000,
  });
  assert.deepEqual(translateAppStep(['app', 'wait', '--idle', '--gone', '--object-name', 'intro-view']), {
    method: 'waitFor',
    params: { idle: true, gone: true, objectName: 'intro-view', ms: 5000 },
    timeoutMs: 15_000,
  });
  assert.deepEqual(translateAppStep(['app', 'type', 'zażółć gęślą jaźń']), {
    method: 'type',
    params: { text: 'zażółć gęślą jaźń' },
    timeoutMs: 30_000 + 'zażółć gęślą jaźń'.length * 30,
  });
  assert.deepEqual(translateAppStep(['app', 'key', 'Ctrl+K', '--count', '2']), {
    method: 'key',
    params: { sequence: 'Ctrl+K', count: 2 },
    timeoutMs: 20_000,
  });
  assert.deepEqual(translateAppStep(['app', 'set', 'editorFontSize', '16']), {
    method: 'set',
    params: { key: 'editorFontSize', value: 16 },
    timeoutMs: 20_000,
  });
  assert.deepEqual(translateAppStep(['app', 'set', 'density', 'compact']), {
    method: 'set',
    params: { key: 'density', value: 'compact' },
    timeoutMs: 20_000,
  });
  assert.deepEqual(translateAppStep(['app', 'set', 'vimMode', 'true']), {
    method: 'set',
    params: { key: 'vimMode', value: true },
    timeoutMs: 20_000,
  });
  assert.deepEqual(translateAppStep(['app', 'set-property', 'h7', 'opacity', '0.5']), {
    method: 'setProperty',
    params: { handle: 'h7', name: 'opacity', value: 0.5 },
    timeoutMs: 20_000,
  });
  assert.deepEqual(translateAppStep(['app', 'eval', 'return 2 + 2']), {
    method: 'eval',
    params: { code: 'return 2 + 2' },
    timeoutMs: 60_000,
    checkLuauOk: true,
  });

  // Non-Control CLI subcommands return null so the runner falls back cleanly to brulion-cli.
  assert.equal(translateAppStep(['app', 'today']), null);
  assert.equal(translateAppStep(['app', 'open', 'capture']), null);
  assert.equal(translateAppStep(['app', 'capture']), null);
  assert.equal(translateAppStep(['app', 'chat', 'list']), null);
});

test('wasm-app.config.mjs resolves BRULION_WEB_WORKERS safely and matches only wasm-app*.e2e.mjs specs', async () => {
  const { resolveWasmAppWorkers, matchesWasmAppSpec, WASM_APP_TEST_MATCH } = await import(
    new URL('../web/lib/wasm-app-config.mjs', import.meta.url),
  );

  // Conservative local default for constrained hosts (e.g. Raspberry Pi 4), parallel default on CI.
  assert.equal(resolveWasmAppWorkers({}), 1);
  assert.equal(resolveWasmAppWorkers({ CI: '' }), 1);
  assert.equal(resolveWasmAppWorkers({ CI: '0' }), 1);
  assert.equal(resolveWasmAppWorkers({ CI: 'false' }), 1);
  assert.equal(resolveWasmAppWorkers({ CI: 'true' }), 4);
  assert.equal(resolveWasmAppWorkers({ CI: '1' }), 4);

  // Explicit BRULION_WEB_WORKERS overrides defaults and clamps extreme values.
  assert.equal(resolveWasmAppWorkers({ BRULION_WEB_WORKERS: '4' }), 4);
  assert.equal(resolveWasmAppWorkers({ CI: 'true', BRULION_WEB_WORKERS: '1' }), 1);
  assert.equal(resolveWasmAppWorkers({ BRULION_WEB_WORKERS: ' 2 ' }), 2);
  assert.equal(resolveWasmAppWorkers({ BRULION_WEB_WORKERS: '99' }), 16);

  // Invalid / zero / negative / non-integer values fall back safely to the environment default.
  for (const bad of ['0', '-1', '-4', '1.5', 'abc', '4px', 'NaN', 'Infinity', '   ']) {
    assert.equal(resolveWasmAppWorkers({ BRULION_WEB_WORKERS: bad }), 1, `local fallback for ${JSON.stringify(bad)}`);
    assert.equal(resolveWasmAppWorkers({ CI: 'true', BRULION_WEB_WORKERS: bad }), 4, `CI fallback for ${JSON.stringify(bad)}`);
  }

  // Test match pattern covers all split wasm-app specs and excludes clipper, publish, and legacy specs.
  assert.equal(WASM_APP_TEST_MATCH, 'wasm-app*.e2e.mjs');
  assert.equal(matchesWasmAppSpec('wasm-app.e2e.mjs'), true);
  assert.equal(matchesWasmAppSpec('wasm-app-scanner.e2e.mjs'), true);
  assert.equal(matchesWasmAppSpec('wasm-app-żółw.e2e.mjs'), true);
  assert.equal(matchesWasmAppSpec('clipper.e2e.mjs'), false);
  assert.equal(matchesWasmAppSpec('publish.e2e.mjs'), false);
  assert.equal(matchesWasmAppSpec('wasm-app.spec.mjs'), false);
  assert.equal(matchesWasmAppSpec('lib/wasm-app-helpers.mjs'), false);

  // Config file wires both the resolver and the literal testMatch expected by tst_ci_coverage.py.
  const configText = fs.readFileSync(path.join(root, 'tests', 'web', 'wasm-app.config.mjs'), 'utf8');
  assert.match(configText, /testMatch:\s*['"]wasm-app\*\.e2e\.mjs['"]/);
  assert.match(configText, /resolveWasmAppWorkers/);
  assert.match(configText, /fullyParallel:\s*true/);
});
