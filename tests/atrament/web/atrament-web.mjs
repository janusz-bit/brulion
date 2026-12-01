#!/usr/bin/env node
// Atrament's gallery in headless Chromium, with no Qt (docs/ATRAMENT.md "M4, the browser"): checks
// of the browser platform and measurements of its size, first visit and frames. Dependency-free
// (Node >= 22; tests/bench/mobile/cdp.mjs); the site is the build's atrament/gallery/web/
// (scripts/atrament-web-build.sh).
//
//   node tests/atrament/web/atrament-web.mjs --dist DIR --check [--shots DIR]
//   node tests/atrament/web/atrament-web.mjs --dist DIR --gpu [--shots DIR]     (a --webgpu build)
//   node tests/atrament/web/atrament-web.mjs --dist DIR --webgl2 [--shots DIR]  (the same, WebGL2)
//   node tests/atrament/web/atrament-web.mjs --dist DIR --bench [--loads 5] [--encoding br]
//       [--throttle 20000,40] [--cpu-throttle 4] [--renderer cpu|gpu|webgl2] [--out results.json]
//       [--first-visit-only | --no-frames]   (another site with Atrament's web platform, the page
//       probe's: its first visits only, or the repeat visit too — not the gallery's frames)
//   node tests/atrament/web/atrament-web.mjs --dist DIR --check-page [--gpu] [--webgl2] [--shots DIR]
//
// --check-page (the page probe's site, scripts/web-core-probe.sh --page: the app's page drawn by
// PageView without Qt Quick): the first frame, the core's work and the page printed, the sample
// page's rows drawn by Atrament as in the app (only its properties foreign, the app's QML row),
// no exception. With --gpu / --webgl2: the page (its later fonts come) drawn by WebGPU / WebGL2
// against ?renderer=cpu, as the gallery's sections below; --webgl2 on a page without navigator.gpu
// (the GPU presenter's fallback by itself, said on the console).
//
// --check (exit code 1 on a failure): the first frame drawn, a click choosing a section, keys typed
// into a field (Polish letters, Backspace), an input method's composition (CDP's imeSetComposition:
// compositionupdate / compositionend in the hidden textarea), Android-style `input` events
// (insertText, deleteContentBackward), copy and paste through the page's clipboard events, the
// wheel and a finger scrolling the long list.
// --gpu: the GPU renderer (gpu/gpupresenter.h, WebGPU on SwiftShader) against the CPU renderer
// (?renderer=cpu) on every section of the gallery: the GPU drew the frames, and the screenshots
// differ by at most 2 levels per channel (the GPU renderer's tolerance against the CPU's).
// --webgl2: the same through the GPU stream's WebGL2 fallback (?renderer=webgl2, Chromium without
// WebGPU's flags).
// --bench: the files' sizes raw / gzip / brotli; first visits (a fresh profile each, the network
// emulated at --throttle kbit/s,RTT ms) until the first frame; a repeat visit (the service worker's
// cache); then, at --cpu-throttle, the frames
// of a scroll of the long list (wheel steps) and of typing: each frame's time (elements, layout,
// scene, CPU raster, putImageData) as median / p95, and the module's linear memory after them.
import { readdirSync, readFileSync, statSync, writeFileSync, mkdirSync, rmSync } from 'node:fs';
import { crc32, deflateSync, inflateSync } from 'node:zlib';
import { join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { setTimeout as sleep } from 'node:timers/promises';
import { compress, evaluate, launchChromium, startStaticServer } from '../../bench/mobile/cdp.mjs';

function parseArgs(argv) {
  const a = { loads: 5, encoding: 'br', cpuThrottle: 4, timeout: 60 };
  for (let i = 0; i < argv.length; i++) {
    const k = argv[i];
    const v = () => argv[++i];
    if (k === '--dist') a.dist = resolve(v());
    else if (k === '--check') a.check = true;
    else if (k === '--check-page') a.checkPage = true;
    else if (k === '--bench') a.bench = true;
    else if (k === '--gpu') a.gpu = true;
    else if (k === '--webgl2') a.webgl2 = true;
    else if (k === '--shots') a.shots = resolve(v());
    else if (k === '--loads') a.loads = Number(v());
    else if (k === '--encoding') a.encoding = v();
    else if (k === '--throttle') a.throttle = v();
    else if (k === '--cpu-throttle') a.cpuThrottle = Number(v());
    else if (k === '--out') a.out = resolve(v());
    else if (k === '--renderer') a.renderer = v();
    else if (k === '--timeout') a.timeout = Number(v());
    else if (k === '--first-visit-only') a.firstVisitOnly = true;
    else if (k === '--no-frames') a.noFrames = true;
    else throw new Error(`unknown option ${k}`);
  }
  if (!a.dist || (!a.check && !a.checkPage && !a.bench && !a.gpu && !a.webgl2))
    throw new Error('--dist and --check, --check-page, --gpu, --webgl2 or --bench are required');
  return a;
}

const W = 1100, H = 800;
// Where the gallery's controls section has its search field (at 1100 × 800).
const SEARCH = [600, 602];

// Chromium's WebGPU on SwiftShader's Vulkan (no GPU needed).
const WEBGPU_ARGS = ['--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=swiftshader',
  '--use-webgpu-adapter=swiftshader'];

// `hideWebGpu`: no navigator.gpu on the page (a browser without WebGPU, whatever Chromium has).
async function openPage(url, profile, { throttle, cpuThrottle, webgpu, hideWebGpu } = {}) {
  const b = await launchChromium(profile, { args: [`--window-size=${W},${H}`, '--lang=pl-PL', ...(webgpu ? WEBGPU_ARGS : [])] });
  const problems = [];
  b.cdp.on((msg) => {
    if (msg.method === 'Runtime.exceptionThrown') {
      const d = msg.params.exceptionDetails;
      problems.push(d.exception?.description ?? d.text);
    }
  });
  await b.cdp.send('Runtime.enable');
  await b.cdp.send('Page.enable');
  await b.cdp.send('Network.enable');
  await b.cdp.send('Network.setCacheDisabled', { cacheDisabled: true });
  await b.cdp.send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false });
  if (hideWebGpu)
    await b.cdp.send('Page.addScriptToEvaluateOnNewDocument',
      { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined });" });
  if (throttle) {
    const [kbps, rtt] = throttle.split(',').map(Number);
    await b.cdp.send('Network.emulateNetworkConditions', { offline: false, latency: rtt || 0,
      downloadThroughput: (kbps * 1000) / 8, uploadThroughput: (kbps * 1000) / 8 });
  }
  if (cpuThrottle > 1) await b.cdp.send('Emulation.setCPUThrottlingRate', { rate: cpuThrottle });
  await b.cdp.send('Page.navigate', { url });
  b.problems = problems;
  return b;
}

// (`awaitPromise`: the expression's promise awaited — else a promise is a truthy object.)
async function waitFor(cdp, expression, timeoutS, what, awaitPromise = false) {
  for (const end = Date.now() + timeoutS * 1000; Date.now() < end; await sleep(50)) {
    const v = await evaluate(cdp, expression, awaitPromise).catch(() => null);
    if (v) return v;
  }
  throw new Error(`timed out waiting for ${what}`);
}

const frames = (cdp) => evaluate(cdp, 'window.atramentWeb ? window.atramentWeb.frames : 0');

// Waits until no frame was drawn for `quietMs` (the page settled after an input).
async function settle(cdp, quietMs = 300, timeoutS = 20) {
  let last = await frames(cdp), since = Date.now();
  for (const end = Date.now() + timeoutS * 1000; Date.now() < end; await sleep(50)) {
    const now = await frames(cdp);
    if (now !== last) {
      last = now;
      since = Date.now();
    } else if (Date.now() - since >= quietMs) {
      return now;
    }
  }
  return last;
}

// A hash of the canvas's pixels in a rectangle (device px = CSS px here).
const pixels = (cdp, x, y, w, h) => evaluate(cdp, `(() => {
  const c = document.getElementById('atrament');
  const d = c.getContext('2d').getImageData(${x}, ${y}, ${w}, ${h}).data;
  let hash = 0, colours = new Set();
  for (let i = 0; i < d.length; i += 4) {
    const v = (d[i] << 16) | (d[i + 1] << 8) | d[i + 2];
    colours.add(v);
    hash = (hash * 31 + v) | 0;
  }
  return { hash, colours: colours.size };
})()`);

async function mouse(cdp, type, x, y, extra = {}) {
  await cdp.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1, ...extra });
}
async function click(cdp, x, y) {
  await mouse(cdp, 'mouseMoved', x, y, { button: 'none' });
  await mouse(cdp, 'mousePressed', x, y);
  await mouse(cdp, 'mouseReleased', x, y);
}

// A key as Chromium's own keyboard would give it (keydown with its text, keyup).
const KEYS = { Backspace: { code: 'Backspace', keyCode: 8 }, Enter: { code: 'Enter', keyCode: 13 },
  a: { code: 'KeyA', keyCode: 65 }, c: { code: 'KeyC', keyCode: 67 }, v: { code: 'KeyV', keyCode: 86 } };
async function key(cdp, k, { text, modifiers = 0 } = {}) {
  const info = KEYS[k] ?? { code: '', keyCode: 0 };
  const t = text ?? (k.length === 1 && !(modifiers & 2) ? k : undefined);
  await cdp.send('Input.dispatchKeyEvent', { type: t ? 'keyDown' : 'rawKeyDown', key: k, code: info.code,
    windowsVirtualKeyCode: info.keyCode, text: t, unmodifiedText: t, modifiers });
  await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code: info.code, windowsVirtualKeyCode: info.keyCode,
    modifiers });
}

const focusedText = (cdp) => evaluate(cdp, 'window.atramentWeb.focusedText()');

// --- checks ---------------------------------------------------------------------------------------

// The page probe (--check-page): what it printed, its first frame, its rows.
async function checkPage(args, url) {
  const failures = [];
  const expect = (ok, what, detail = '') => {
    console.log(`${ok ? 'PASS' : 'FAIL'}  ${what}${detail ? `  (${detail})` : ''}`);
    if (!ok) failures.push(what);
  };
  const profile = join(tmpdir(), `atrament-web-page-${process.pid}`);
  rmSync(profile, { recursive: true, force: true });
  const b = await openPage(`${url}index.html`, profile);
  const printed = [];
  b.cdp.on((m) => {
    if (m.method === 'Runtime.consoleAPICalled')
      printed.push(m.params.args.map((a) => a.value ?? a.description).join(' '));
  });
  try {
    await waitFor(b.cdp, 'window.atramentWeb && window.atramentWeb.frames > 0', args.timeout, 'the first frame');
    await settle(b.cdp, 500, 30);
    const line = (prefix) => printed.find((l) => l.startsWith(prefix)) ?? '';
    expect(/^pages 3, blocks \d+/.test(line('pages ')), 'the core reached: a notebook opened, indexed, calculated, Luau', line('pages '));
    expect(/: \d+ rows/.test(line('page ')), 'the sample page loaded through PageController', line('page '));
    // (The page's properties are the one row the app still hosts as QML: "Rows Atrament does not
    // draw yet".)
    const foreign = line('foreign rows: ').split(' ').slice(3);
    expect(line('foreign rows: ') !== '' && foreign.every((view) => view === 'frontmatter'),
      'every row Atrament draws in the app drawn by it (only the properties foreign)', line('foreign rows: '));
    // The fonts the first frame does without, fetched as the page runs and added at once.
    await waitFor(b.cdp, 'window.brulionLaterFonts !== undefined', args.timeout, 'the later fonts');
    expect(/^later fonts: 10 faces$/.test(line('later fonts: ')) && !line('a later font did not come'),
      'the later fonts came after the first frame and were added', line('later fonts: '));
    if (args.shots) {
      mkdirSync(args.shots, { recursive: true });
      const r = await b.cdp.send('Page.captureScreenshot', { format: 'png' });
      writeFileSync(join(args.shots, 'page.png'), Buffer.from(r.data, 'base64'));
    }
    expect(b.problems.length === 0, 'no exception on the page', b.problems.join(' | '));
  } finally {
    await b.close();
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(failures.length ? `${failures.length} check(s) failed` : 'all checks passed');
  return failures.length === 0;
}

async function check(args, url) {
  const failures = [];
  const expect = (ok, what, detail = '') => {
    console.log(`${ok ? 'PASS' : 'FAIL'}  ${what}${detail ? `  (${detail})` : ''}`);
    if (!ok) failures.push(what);
  };
  const profile = join(tmpdir(), `atrament-web-check-${process.pid}`);
  rmSync(profile, { recursive: true, force: true });
  const b = await openPage(url, profile);
  const { cdp } = b;
  const shot = async (name) => {
    if (!args.shots) return;
    mkdirSync(args.shots, { recursive: true });
    const r = await cdp.send('Page.captureScreenshot', { format: 'png' });
    writeFileSync(join(args.shots, `${name}.png`), Buffer.from(r.data, 'base64'));
  };
  try {
    await waitFor(cdp, 'window.atramentWeb && window.atramentWeb.frames > 0', args.timeout, 'the first frame');
    await settle(cdp);
    const first = await pixels(cdp, 0, 0, W, H);
    expect(first.colours > 50, 'the first frame shows the gallery', `${first.colours} colours`);
    await shot('typography');

    // The sidebar's second item: the controls.
    const header = await pixels(cdp, 240, 20, 600, 60);
    await click(cdp, 100, 134);
    await settle(cdp);
    expect((await pixels(cdp, 240, 20, 600, 60)).hash !== header.hash, 'a click on the sidebar shows another section');
    await shot('controls');

    // The search field ("Szukaj w notatkach…", the controls' "Pola tekstowe").
    await click(cdp, ...SEARCH);
    await settle(cdp, 150);
    const field = (await focusedText(cdp)) !== null ? SEARCH : null;
    expect(field !== null, 'a click focuses a text field', field ? `at ${field}` : 'none found');
    if (field) {
      for (const k of ['Z', 'a', 'ż', 'ó', 'ł', 'ć']) await key(cdp, k);
      await settle(cdp, 150);
      expect((await focusedText(cdp)) === 'Zażółć', 'keys type Polish letters', JSON.stringify(await focusedText(cdp)));
      await key(cdp, 'Backspace');
      await settle(cdp, 150);
      expect((await focusedText(cdp)) === 'Zażół', 'Backspace deletes a letter', JSON.stringify(await focusedText(cdp)));
      expect(await evaluate(cdp, 'document.activeElement.tagName') === 'TEXTAREA', 'the hidden textarea has the keyboard');

      // An input method's composition, then its commit.
      await cdp.send('Input.imeSetComposition', { text: ' gę', selectionStart: 3, selectionEnd: 3 });
      await settle(cdp, 150);
      expect((await focusedText(cdp)) === 'Zażół gę', 'a composition shows in the field', JSON.stringify(await focusedText(cdp)));
      await cdp.send('Input.insertText', { text: ' gęś' });
      await settle(cdp, 150);
      expect((await focusedText(cdp)) === 'Zażół gęś', 'the composition is committed', JSON.stringify(await focusedText(cdp)));

      // The textarea mirrors the field around the caret (what Gboard reads), after a sentinel space.
      const area = await evaluate(cdp, "[document.activeElement.value, document.activeElement.selectionStart]");
      expect(area[0] === ' Zażół gęś' && area[1] === 10, 'the textarea mirrors the field around the caret',
        JSON.stringify(area));
      // An autocorrect: the input method replaces the word before the caret ("gęś" → "gęsi").
      await cdp.send('Input.imeSetComposition', { text: 'gęsi', selectionStart: 4, selectionEnd: 4,
        replacementStart: 7, replacementEnd: 10 });
      await cdp.send('Input.insertText', { text: 'gęsi' });
      await settle(cdp, 150);
      expect((await focusedText(cdp)) === 'Zażół gęsi', 'an autocorrect replaces the word in the field',
        JSON.stringify(await focusedText(cdp)));
      // And back ("gęsi" → "gęś"), as the next checks expect.
      await cdp.send('Input.imeSetComposition', { text: 'gęś', selectionStart: 3, selectionEnd: 3,
        replacementStart: 7, replacementEnd: 11 });
      await cdp.send('Input.insertText', { text: 'gęś' });
      await settle(cdp, 150);

      // Android's keyboards in Chrome: keydown 229, then `input` events.
      await evaluate(cdp, `(() => {
        const a = document.activeElement;
        a.dispatchEvent(new KeyboardEvent('keydown', { key: 'Unidentified', keyCode: 229, bubbles: true }));
        a.value += 'lą';
        a.dispatchEvent(new InputEvent('input', { inputType: 'insertText', data: 'lą', bubbles: true }));
        a.dispatchEvent(new KeyboardEvent('keydown', { key: 'Unidentified', keyCode: 229, bubbles: true }));
        a.value = a.value.slice(0, -1);
        a.dispatchEvent(new InputEvent('input', { inputType: 'deleteContentBackward', bubbles: true }));
      })()`);
      await settle(cdp, 150);
      expect((await focusedText(cdp)) === 'Zażół gęśl', "Android's insertText and deleteContentBackward",
        JSON.stringify(await focusedText(cdp)));

      // Copy (ctrl-a ctrl-c: the page's `copy` event takes what the app copied) and paste.
      await key(cdp, 'a', { modifiers: 2 });
      await key(cdp, 'c', { modifiers: 2 });
      await settle(cdp, 150);
      expect(await evaluate(cdp, 'window.atramentWeb.clipboard') === 'Zażół gęśl', 'ctrl-c copies the selection',
        JSON.stringify(await evaluate(cdp, 'window.atramentWeb.clipboard')));
      const copied = await evaluate(cdp, `(() => {
        const dt = new DataTransfer();
        const e = new ClipboardEvent('copy', { clipboardData: dt, bubbles: true, cancelable: true });
        document.activeElement.dispatchEvent(e);
        return dt.getData('text/plain');
      })()`);
      expect(copied === 'Zażół gęśl', 'a copy event gives the page the app\'s clipboard', JSON.stringify(copied));
      await evaluate(cdp, `(() => {
        const dt = new DataTransfer();
        dt.setData('text/plain', 'jaźń');
        document.activeElement.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
      })()`);
      await settle(cdp, 150);
      expect((await focusedText(cdp)) === 'jaźń', 'a paste event replaces the selection', JSON.stringify(await focusedText(cdp)));
      await shot('typed');

      // The page's focus gone and back (another tab, a click outside): a click on the field, still
      // Atrament's focused one, gives the keyboard back to the textarea — an input method needs it.
      await evaluate(cdp, "document.activeElement.blur(); document.getElementById('atrament').focus()");
      await click(cdp, ...SEARCH);
      await settle(cdp, 150);
      expect(await evaluate(cdp, 'document.activeElement.tagName') === 'TEXTAREA',
        'a click on the focused field takes the keyboard back', await evaluate(cdp, 'document.activeElement.tagName'));
      await cdp.send('Input.imeSetComposition', { text: 'ż', selectionStart: 1, selectionEnd: 1 });
      await cdp.send('Input.insertText', { text: 'ż' });
      await settle(cdp, 150);
      expect((await focusedText(cdp)).endsWith('ż'), 'and its composition reaches the field', JSON.stringify(await focusedText(cdp)));
    }

    // Zoom (here CSS zoom; a browser's zoom and another screen change the same box): the canvas
    // is drawn at its device pixels. (Headless Chromium's device metrics emulation does not change
    // that box, so a ratio of 2 alone is not checked here.)
    await evaluate(cdp, "document.documentElement.style.zoom = '1.5'");
    await settle(cdp, 300);
    const zoomed = await evaluate(cdp, "(() => { const c = document.getElementById('atrament'); return [c.width, c.height]; })()");
    expect(zoomed[0] === 1.5 * W && zoomed[1] === 1.5 * H, 'zoom draws the canvas at its device pixels', JSON.stringify(zoomed));
    await evaluate(cdp, "document.documentElement.style.zoom = ''");
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false });
    await settle(cdp, 300);

    // The system's file picker (Platform::pickFiles): the page's file input, the chosen file written
    // into the module's file system with its Polish name and text, its path the answer.
    const chosen = join(tmpdir(), `atrament-web-pick-${process.pid}`);
    mkdirSync(chosen, { recursive: true });
    const file = join(chosen, 'Zażółć gęślą.md');
    writeFileSync(file, '# Jaźń\n- [ ] zadanie\n');
    await cdp.send('Page.setInterceptFileChooserDialog', { enabled: true });
    const opened = new Promise((resolve) => cdp.on((m) => { if (m.method === 'Page.fileChooserOpened') resolve(m.params); }));
    await cdp.send('Runtime.evaluate', { expression: "window.atramentWeb.pickForTest(0, 'text/markdown')", userGesture: true });
    const chooser = await Promise.race([opened, sleep(5000).then(() => null)]);
    expect(chooser !== null && chooser.mode === 'selectSingle', 'pickFiles opens the browser\'s file chooser',
      chooser ? chooser.mode : 'none');
    if (chooser) {
      await cdp.send('DOM.setFileInputFiles', { files: [file], backendNodeId: chooser.backendNodeId });
      const paths = await waitFor(cdp, 'window.atramentWeb.testPicked', 10, 'the picked paths');
      const text = paths.length === 1 ? await evaluate(cdp, `window.atramentWeb.readFile(${JSON.stringify(paths[0])})`) : null;
      expect(paths.length === 1 && paths[0].endsWith('/Zażółć gęślą.md') && text === '# Jaźń\n- [ ] zadanie\n',
        'the chosen file comes back as a path in the module\'s files', JSON.stringify(paths));
    }
    await cdp.send('Page.setInterceptFileChooserDialog', { enabled: false });
    rmSync(chosen, { recursive: true, force: true });
    // The browser's image decoders (Platform::decodeImageAsync): a PNG with alpha decoded to
    // premultiplied RGBA, scaled to fit maxSide, broken bytes answering nothing.
    const decode = async (bytes, maxSide) => {
      await evaluate(cdp, `window.atramentWeb.decodeForTest(new Uint8Array(${JSON.stringify([...bytes])}), ${maxSide})`);
      return waitFor(cdp, 'window.atramentWeb.testDecoded', 10, 'the decoded picture');
    };
    // 4 × 2: opaque red, half-transparent blue (straight 0,0,200,128), the rest opaque white.
    const px = [];
    for (let i = 0; i < 8; i++)
      px.push(...(i === 0 ? [255, 0, 0, 255] : i === 1 ? [0, 0, 200, 128] : [255, 255, 255, 255]));
    const png = encodePng(4, 2, px);
    const full = await decode(png, 0);
    expect(full.width === 4 && full.height === 2 && JSON.stringify(full.pixels.slice(0, 8)) === '[255,0,0,255,0,0,100,128]',
      'a PNG decoded by the browser, premultiplied', JSON.stringify([full.width, full.height, full.pixels.slice(0, 8)]));
    const small = await decode(png, 2);
    expect(small.width === 2 && small.height === 1, 'scaled to fit maxSide, both sides alike', `${small.width} × ${small.height}`);
    const broken = await decode(Buffer.from('to nie jest obraz'), 0);
    expect(broken.width === 0 && broken.pixels === null, 'broken bytes: nothing decoded');
    // A photo taken sideways: a JPEG of 4 × 2 (left red, right blue) made by the page's canvas, an
    // EXIF APP1 with Orientation 6 put after its SOI (as tests/common/exifjpeg.h does) — decoded
    // upright, 2 × 4, the left column now the top row.
    await evaluate(cdp, `(async () => {
      const c = new OffscreenCanvas(4, 2);
      const g = c.getContext('2d');
      g.fillStyle = '#f00'; g.fillRect(0, 0, 2, 2);
      g.fillStyle = '#00f'; g.fillRect(2, 0, 2, 2);
      const jpeg = new Uint8Array(await (await c.convertToBlob({ type: 'image/jpeg', quality: 1 })).arrayBuffer());
      const tiff = [0x49, 0x49, 0x2a, 0, 8, 0, 0, 0, 1, 0, 0x12, 1, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0];
      const payload = [0x45, 0x78, 0x69, 0x66, 0, 0, ...tiff];
      const app1 = [0xff, 0xe1, (payload.length + 2) >> 8, (payload.length + 2) & 0xff, ...payload];
      window.atramentWeb.decodeForTest(new Uint8Array([...jpeg.slice(0, 2), ...app1, ...jpeg.slice(2)]), 0);
    })()`, true);
    const turned = await waitFor(cdp, 'window.atramentWeb.testDecoded', 10, 'the turned photo');
    const top = turned.pixels ? turned.pixels.slice(0, 4) : [], bottom = turned.pixels ? turned.pixels.slice(-4) : [];
    expect(turned.width === 2 && turned.height === 4 && top[0] > 200 && top[2] < 60 && bottom[2] > 200 && bottom[0] < 60,
      'a photo stored sideways decoded upright by its EXIF orientation', JSON.stringify([turned.width, turned.height, top, bottom]));

    // Saving has no file input: no picker.
    expect(await evaluate(cdp, "window.atramentWeb.pickForTest(3, '')") === 0, 'no picker for saving');

    // Drag and drop onto the canvas (DragEvents with a DataTransfer, as a drag from another app):
    // over the gallery nothing takes a drop, so the dropEffect is none and the browser's default
    // stays; the drop's handler reads its texts and writes its files under /dropped/<n>/.
    const dnd = await evaluate(cdp, `(async () => {
      const c = document.getElementById('atrament');
      const dt = new DataTransfer();
      dt.setData('text/plain', 'Zażółć gęślą jaźń');
      dt.items.add(new File(['# Notatka\\nłąka'], 'notatka.md', { type: 'text/markdown' }));
      const at = { clientX: 300, clientY: 300, bubbles: true, cancelable: true, dataTransfer: dt };
      c.dispatchEvent(new DragEvent('dragenter', at));
      const over = new DragEvent('dragover', at);
      c.dispatchEvent(over);
      c.dispatchEvent(new DragEvent('drop', at));
      for (let i = 0; i < 50 && window.atramentWeb.drops < 1; i++) await new Promise((r) => setTimeout(r, 20));
      await new Promise((r) => setTimeout(r, 50));
      let file = null;
      try { file = window.atramentWeb.readFile('/dropped/1/notatka.md'); } catch { /* not written */ }
      return { effect: dt.dropEffect, prevented: over.defaultPrevented, file };
    })()`, true);
    expect(dnd.effect === 'none' && !dnd.prevented, 'a drag over nothing that takes it is refused (dropEffect none)',
      JSON.stringify(dnd));
    expect(dnd.file === '# Notatka\nłąka', 'a dropped file is written under /dropped/<n>/', JSON.stringify(dnd));

    // The long list: the wheel, then a finger.
    await click(cdp, 100, 176);
    await settle(cdp);
    const list = await pixels(cdp, 240, 120, 820, 560);
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: 600, y: 400, deltaX: 0, deltaY: 600 });
    await settle(cdp);
    const wheeled = await pixels(cdp, 240, 120, 820, 560);
    expect(wheeled.hash !== list.hash, 'the wheel scrolls the long list');
    await shot('wheel');
    const points = (y) => [{ x: 600, y, id: 1 }];
    await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: points(600) });
    for (let y = 580; y >= 300; y -= 20) {
      await cdp.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: points(y) });
      await sleep(16);
    }
    await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    await settle(cdp, 500);
    expect((await pixels(cdp, 240, 120, 820, 560)).hash !== wheeled.hash, 'a finger scrolls the long list');

    // The system's look and motion (Platform::appearance): the page's media queries, a change of
    // them a new frame (the core ends its animations for reduced motion: its own tests).
    const look = () => evaluate(cdp, 'window.atramentWeb.appearance()');
    expect((await look()) === 0, 'no preference: a light, moving, normal-contrast look', String(await look()));
    const f0 = await frames(cdp);
    await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' },
      { name: 'prefers-color-scheme', value: 'dark' }] });
    await settle(cdp, 300);
    expect((await look()) === 3 && (await frames(cdp)) > f0, 'reduced motion and dark: reported, a frame drawn',
      `${await look()}, ${(await frames(cdp)) - f0} frames`);
    await cdp.send('Emulation.setEmulatedMedia', { features: [] });
    await settle(cdp, 300);

    // A touchpad's pinch (ctrl+wheel in small fractional steps) is Atrament's, not the page's zoom;
    // two fingers on the list pinch (Atrament's PinchEvent) instead of scrolling it.
    await evaluate(cdp, `window.__wheels = []; window.addEventListener('wheel', (e) => __wheels.push(e.defaultPrevented))`);
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: 600, y: 400, deltaX: 0, deltaY: -3.5, modifiers: 2 });
    await settle(cdp, 300);
    expect(JSON.stringify(await evaluate(cdp, '__wheels')) === '[true]', "a touchpad's pinch is not the page's zoom",
      JSON.stringify(await evaluate(cdp, '__wheels')));
    await mouse(cdp, 'mouseMoved', 600, 400, { button: 'none' });
    await settle(cdp, 300);
    const before2 = await pixels(cdp, 240, 120, 820, 560);
    const two = (a, b) => [{ x: 600, y: a, id: 1 }, { x: 700, y: b, id: 2 }];
    await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: two(500, 500) });
    for (let d = 0; d <= 200; d += 40)
      await cdp.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: two(500 - d, 500 - d) });
    await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    await settle(cdp, 500);
    // (No hover after the fingers: the mouse back where it was, the same rows.)
    await mouse(cdp, 'mouseMoved', 600, 400, { button: 'none' });
    await settle(cdp, 300);
    expect((await pixels(cdp, 240, 120, 820, 560)).hash === before2.hash, 'two fingers pinch, not scroll the list');

    // A flick on the long list (y 600 → 300, inside it) glides on after the finger is up; with
    // reduced motion the core ends it at once, where it would have gone.
    const flick = async () => {
      let t = Date.now() / 1000; // (explicit timestamps 8 ms apart: the velocity is measured from them)
      const touch = (type, touchPoints) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints, timestamp: (t += 0.008) });
      await touch('touchStart', points(600));
      for (let y = 550; y >= 300; y -= 50)
        await touch('touchMove', points(y));
      await touch('touchEnd', []);
      const f0 = await frames(cdp);
      await sleep(400);
      const after = (await frames(cdp)) - f0;
      await settle(cdp, 800);
      return after;
    };
    const glides = await flick();
    await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
    await settle(cdp, 300);
    const stops = await flick();
    await cdp.send('Emulation.setEmulatedMedia', { features: [] });
    await settle(cdp, 300);
    expect(glides > 5 && stops <= 2, 'a flick glides on; with reduced motion it ends at once',
      `${glides} frames after a flick, then ${stops}`);

    // A screen reader: the page's button turns the tree on; the browser's own accessibility tree
    // (what NVDA, VoiceOver, TalkBack read) then has Atrament's nodes, and activating one — as a
    // screen reader clicks it — acts in Atrament.
    const axNames = async (role) => {
      const { nodes } = await cdp.send('Accessibility.getFullAXTree');
      return nodes.filter((n) => !n.ignored && n.role?.value === role).map((n) => n.name?.value ?? '');
    };
    expect((await axNames('button')).includes('Włącz obsługę czytnika ekranu'), 'the page offers a screen reader its tree');
    // Out of sight, but shown where the keyboard reaches it (a skip link).
    const enableAt = (focus) => evaluate(cdp, `(() => {
      const b = document.getElementById('atrament-a11y-enable');
      if (${focus}) b.focus({ focusVisible: true });
      const r = b.getBoundingClientRect();
      return r.left >= 0 && r.width > 1;
    })()`);
    expect(!(await enableAt(false)), 'the enable button is out of sight');
    expect(await enableAt(true), 'the enable button shows when the keyboard reaches it');
    await evaluate(cdp, "document.getElementById('atrament-a11y-enable').click()");
    await waitFor(cdp, "document.querySelectorAll('#atrament-a11y [role=tab]').length >= 4", 10, 'the hidden DOM');
    const tabs = await axNames('tab');
    expect(['Typografia', 'Kontrolki', 'Długa lista', 'Rysowanie'].every((t) => tabs.includes(t)),
      "the browser's tree has the gallery's tabs", JSON.stringify(tabs));
    expect((await axNames('heading')).includes('Długa lista'), "the browser's tree has the section's heading");
    await evaluate(cdp, `[...document.querySelectorAll('#atrament-a11y [role=tab]')]
      .find((e) => e.getAttribute('aria-label') === 'Typografia').click()`);
    await settle(cdp);
    expect((await axNames('heading')).includes('Typografia'), "a screen reader's click chooses a tab",
      JSON.stringify(await axNames('heading')));
    const selected = await evaluate(cdp, `[...document.querySelectorAll('#atrament-a11y [role=tab]')]
      .filter((e) => e.getAttribute('aria-selected') === 'true').map((e) => e.getAttribute('aria-label'))`);
    expect(JSON.stringify(selected) === '["Typografia"]', 'the chosen tab is selected', JSON.stringify(selected));
    await shot('accessibility');
    expect(b.problems.length === 0, 'no exception on the page', b.problems.join(' | ').slice(0, 300));
  } catch (e) {
    expect(false, 'the checks ran', e.message);
  } finally {
    await b.close();
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(failures.length ? `${failures.length} check(s) failed` : 'all checks passed');
  return failures.length === 0;
}

// --- the GPU renderer against the CPU renderer -----------------------------------------------------

// A PNG of `width` × `height` straight RGBA pixels (8-bit, filter 0): a picture for the decoder.
function encodePng(width, height, rgba) {
  const chunk = (type, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type, 'ascii'), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(body) >>> 0);
    return Buffer.concat([len, body, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr.set([8, 6, 0, 0, 0], 8);
  const rows = [];
  for (let y = 0; y < height; y++)
    rows.push(Buffer.from([0]), Buffer.from(rgba.slice(y * width * 4, (y + 1) * width * 4)));
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', ihdr),
    chunk('IDAT', deflateSync(Buffer.concat(rows))), chunk('IEND', Buffer.alloc(0))]);
}

// A screenshot's pixels: Chromium's PNG (8-bit RGB or RGBA, not interlaced) decoded.
function decodePng(buf) {
  let pos = 8, width = 0, height = 0, channels = 0;
  const idat = [];
  while (pos < buf.length) {
    const len = buf.readUInt32BE(pos), type = buf.toString('ascii', pos + 4, pos + 8), data = buf.subarray(pos + 8, pos + 8 + len);
    if (type === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      channels = { 2: 3, 6: 4 }[data[9]];
      if (data[8] !== 8 || !channels || data[12] !== 0) throw new Error('unexpected PNG format');
    } else if (type === 'IDAT') {
      idat.push(data);
    }
    pos += 12 + len;
  }
  const raw = inflateSync(Buffer.concat(idat));
  const stride = width * channels, out = Buffer.alloc(width * height * 4);
  let prev = Buffer.alloc(stride);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)], line = Buffer.from(raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1)));
    for (let i = 0; i < stride; i++) {
      const a = i >= channels ? line[i - channels] : 0, b = prev[i], c = i >= channels ? prev[i - channels] : 0;
      const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
      const pred = [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][filter];
      line[i] = (line[i] + pred) & 255;
    }
    for (let x = 0; x < width; x++)
      for (let ch = 0; ch < 4; ch++)
        out[(y * width + x) * 4 + ch] = ch < channels ? line[x * channels + ch] : 255;
    prev = line;
  }
  return { width, height, data: out };
}

// One view's screenshot: `query` the page's (?section=n, ?renderer=…), `ready` what to wait for
// besides the first frame (the page probe's later fonts).
async function viewShot(url, profile, query, { webgpu, hideWebGpu, ready }) {
  const b = await openPage(`${url}?${query}`, profile, { webgpu, hideWebGpu });
  const printed = [];
  b.cdp.on((m) => {
    if (m.method === 'Runtime.consoleAPICalled')
      printed.push(m.params.args.map((a) => a.value ?? a.description).join(' '));
  });
  try {
    await waitFor(b.cdp, 'window.atramentWeb && window.atramentWeb.frames > 0', 60, 'the first frame');
    if (ready) await waitFor(b.cdp, ready, 60, ready);
    await settle(b.cdp, 500, 30);
    await mouse(b.cdp, 'mouseMoved', W - 2, H - 2, { button: 'none' }); // no hover anywhere
    await settle(b.cdp, 300, 10);
    const gpuFrames = await evaluate(b.cdp, 'window.atramentWeb.gpuFrames || 0');
    const r = await b.cdp.send('Page.captureScreenshot', { format: 'png' });
    return { gpuFrames, png: Buffer.from(r.data, 'base64'), problems: b.problems, printed };
  } finally {
    await b.close();
    rmSync(profile, { recursive: true, force: true });
  }
}

// The gallery's sections, or (--check-page) the page probe's page once its later fonts came.
const galleryViews = [0, 1, 2, 3].map((n) => ({ name: `section${n}`, query: `section=${n}` }));
const pageViews = [{ name: 'page', query: '', ready: 'window.brulionLaterFonts !== undefined' }];

// `renderer`: the page's ?renderer for the GPU side (null: its default, WebGPU); `webgpu`: Chromium
// with WebGPU's flags; `hideWebGpu`: a page without navigator.gpu, where the GPU presenter falls back
// to WebGL2 by itself.
async function gpuCheck(args, url, { renderer = null, webgpu = true, hideWebGpu = false, views = galleryViews } = {}) {
  const failures = [];
  const expect = (ok, what, detail = '') => {
    console.log(`${ok ? 'PASS' : 'FAIL'}  ${what}${detail ? `  (${detail})` : ''}`);
    if (!ok) failures.push(what);
  };
  const query = (view, r) => [view.query, r ? `renderer=${r}` : ''].filter(Boolean).join('&');
  for (const view of views) {
    const gpu = await viewShot(url, join(tmpdir(), `atrament-web-gpu-${process.pid}`), query(view, renderer),
      { webgpu, hideWebGpu, ready: view.ready });
    const cpu = await viewShot(url, join(tmpdir(), `atrament-web-cpu-${process.pid}`), query(view, 'cpu'),
      { webgpu, ready: view.ready });
    if (args.shots) {
      mkdirSync(args.shots, { recursive: true });
      writeFileSync(join(args.shots, `${view.name}-${renderer || (hideWebGpu ? 'fallback' : 'gpu')}.png`), gpu.png);
      writeFileSync(join(args.shots, `${view.name}-cpu.png`), cpu.png);
    }
    expect(gpu.gpuFrames > 0 && cpu.gpuFrames === 0, `${view.name}: the GPU drew it, ?renderer=cpu the CPU`,
      `${gpu.gpuFrames} / ${cpu.gpuFrames} GPU frames`);
    if (hideWebGpu) {
      const said = gpu.printed.find((l) => l.includes('no WebGPU')) ?? '';
      expect(said.includes('the WebGL2 renderer draws'), `${view.name}: without WebGPU, WebGL2 by itself`, said);
    }
    const a = decodePng(gpu.png), b = decodePng(cpu.png);
    // (The gallery's footer — frame count and timings, different by design — left out: its last 30 px.)
    let worst = 0, over = 0;
    for (let i = 0; i < a.width * (a.height - 30) * 4; i += 4)
      for (let ch = 0; ch < 3; ch++) {
        const d = Math.abs(a.data[i + ch] - b.data[i + ch]);
        worst = Math.max(worst, d);
        if (d > 2) over++;
      }
    expect(over === 0, `${view.name}: GPU and CPU frames within 2 levels`,
      `${over} channel values beyond, worst ${worst}`);
    expect(gpu.problems.length === 0 && cpu.problems.length === 0, `${view.name}: no exception`,
      [...gpu.problems, ...cpu.problems].join(' | ').slice(0, 200));
  }
  console.log(failures.length ? `${failures.length} check(s) failed` : 'all checks passed');
  return failures.length === 0;
}

// --- measurements ---------------------------------------------------------------------------------

const quantile = (xs, q) => {
  if (!xs.length) return null;
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.min(s.length - 1, Math.floor(q * s.length))];
};
const round = (x, d = 1) => (x === null ? null : Math.round(x * 10 ** d) / 10 ** d);

function sizes(dist) {
  const rows = [];
  for (const f of readdirSync(dist, { recursive: true }).sort()) {
    if (statSync(join(dist, f)).isDirectory()) continue;
    const raw = readFileSync(join(dist, f));
    rows.push({ file: f, raw: raw.length, gzip: compress(raw, 'gzip').length, br: compress(raw, 'br').length });
  }
  rows.push(rows.reduce((t, r) => ({ file: 'total', raw: t.raw + r.raw, gzip: t.gzip + r.gzip, br: t.br + r.br }),
    { raw: 0, gzip: 0, br: 0 }));
  return rows;
}

// The page as --renderer asks for it (cpu, gpu: WebGPU on SwiftShader, webgl2; none: the page's
// default in Chromium without WebGPU's flags).
const rendered = (args, url) => [args.renderer ? `${url}?renderer=${args.renderer}` : url,
  { webgpu: args.renderer === 'gpu' }];

async function firstVisit(args, url, n) {
  const profile = join(tmpdir(), `atrament-web-bench-${process.pid}-${n}`);
  rmSync(profile, { recursive: true, force: true });
  const [page, options] = rendered(args, url);
  const b = await openPage(page, profile, { ...options, throttle: args.throttle });
  try {
    await waitFor(b.cdp, 'window.atramentWeb && window.atramentWeb.firstFrameAt', args.timeout, 'the first frame');
    // (The memory as the first frame left it: the module's linear memory and the page's JS heap.)
    return await evaluate(b.cdp, `(() => {
      const nav = performance.getEntriesByType('navigation')[0];
      const res = performance.getEntriesByType('resource');
      const first = window.atramentWeb.firstFrameAt;
      return { first_frame_ms: first,
        transferred_bytes: (nav ? nav.transferSize : 0)
          + res.filter((r) => r.responseEnd <= first).reduce((t, r) => t + r.transferSize, 0),
        first_frame_build_ms: window.atramentWeb.frameTimes[0] ?? null,
        gpu: (window.atramentWeb.gpuFrames || 0) > 0,
        wasm_memory_bytes: window.atramentWeb.memoryBytes(),
        js_heap_bytes: performance.memory ? performance.memory.usedJSHeapSize : null };
    })()`);
  } finally {
    await b.close();
    rmSync(profile, { recursive: true, force: true });
  }
}

// A repeat visit: the first visit in a fresh profile (the service worker installs and caches the
// site), then the page loaded again in it; its first frame and what it downloaded.
async function repeatVisit(args, url) {
  const profile = join(tmpdir(), `atrament-web-repeat-${process.pid}`);
  rmSync(profile, { recursive: true, force: true });
  const [page, options] = rendered(args, url);
  const b = await openPage(page, profile, { ...options, throttle: args.throttle });
  try {
    await b.cdp.send('Network.setCacheDisabled', { cacheDisabled: false });
    await waitFor(b.cdp, 'window.atramentWeb && window.atramentWeb.firstFrameAt', args.timeout, 'the first frame');
    // (The site's own cache, whatever its name: every file it lists cached.)
    await waitFor(b.cdp, `navigator.serviceWorker.ready.then(async () => {
      const names = await caches.keys();
      return names.length > 0 && (await (await caches.open(names[0])).keys()).length >= 4;
    })`, 30, 'the service worker\'s cache', true);
    await b.cdp.send('Page.navigate', { url: page });
    await sleep(200);
    await waitFor(b.cdp, 'window.atramentWeb && window.atramentWeb.firstFrameAt', args.timeout, 'the first frame again');
    return await evaluate(b.cdp, `(() => {
      const res = performance.getEntriesByType('resource');
      const nav = performance.getEntriesByType('navigation')[0];
      return { first_frame_ms: window.atramentWeb.firstFrameAt,
        transferred_bytes: (nav ? nav.transferSize : 0) + res.reduce((t, r) => t + r.transferSize, 0),
        from_service_worker: res.filter((r) => r.workerStart > 0).length };
    })()`);
  } finally {
    await b.close();
    rmSync(profile, { recursive: true, force: true });
  }
}

async function frameTimes(args, url) {
  const profile = join(tmpdir(), `atrament-web-frames-${process.pid}`);
  rmSync(profile, { recursive: true, force: true });
  const b = await openPage(args.renderer ? `${url}?renderer=${args.renderer}` : url, profile,
    { cpuThrottle: args.cpuThrottle, webgpu: args.renderer !== 'webgl2' });
  const { cdp } = b;
  const since = () => evaluate(cdp, 'window.atramentWeb.frameTimes.length');
  const times = (from) => evaluate(cdp, `window.atramentWeb.frameTimes.slice(${from})`);
  try {
    await waitFor(cdp, 'window.atramentWeb && window.atramentWeb.frames > 0', args.timeout, 'the first frame');
    await settle(cdp, 500, 60);
    const out = {};
    // Scrolling the long list: 60 wheel steps of 120 px, a frame each.
    await click(cdp, 100, 176);
    await settle(cdp, 500, 60);
    let from = await since();
    for (let i = 0; i < 60; i++) {
      await cdp.send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: 600, y: 400, deltaX: 0, deltaY: 120 });
      await settle(cdp, 30, 10);
    }
    const scroll = await times(from);
    out.scroll = { frames: scroll.length, median_ms: round(quantile(scroll, 0.5), 2), p95_ms: round(quantile(scroll, 0.95), 2) };
    // Typing into the search field of the controls.
    await click(cdp, 100, 134);
    await settle(cdp, 500, 60);
    await click(cdp, ...SEARCH);
    await settle(cdp, 150);
    from = await since();
    for (const ch of 'Zażółć gęślą jaźń') {
      await key(cdp, ch);
      await settle(cdp, 30, 10);
    }
    const typing = await times(from);
    out.typing = { frames: typing.length, median_ms: round(quantile(typing, 0.5), 2), p95_ms: round(quantile(typing, 0.95), 2) };
    out.wasm_memory_mb = round((await evaluate(cdp, 'window.atramentWeb.memoryBytes()')) / 1048576);
    return out;
  } finally {
    await b.close();
    rmSync(profile, { recursive: true, force: true });
  }
}

async function bench(args, url) {
  const result = { sizes: sizes(args.dist), encoding: args.encoding, throttle: args.throttle ?? null,
    cpu_throttle: args.cpuThrottle, visits: [] };
  console.log('file                         raw       gzip       br');
  for (const r of result.sizes)
    console.log(`${r.file.padEnd(26)} ${String(r.raw).padStart(9)} ${String(r.gzip).padStart(9)} ${String(r.br).padStart(9)}`);
  for (let i = 0; i < args.loads; i++) result.visits.push(await firstVisit(args, url, i));
  const ff = result.visits.map((v) => v.first_frame_ms);
  const mb = (key) => round(quantile(result.visits.map((v) => v[key] ?? 0), 0.5) / 1048576);
  result.first_visit = { median_first_frame_ms: round(quantile(ff, 0.5)), max_first_frame_ms: round(Math.max(...ff)),
    transferred_bytes: result.visits[0]?.transferred_bytes ?? null, gpu: result.visits.every((v) => v.gpu),
    wasm_memory_mb: mb('wasm_memory_bytes'), js_heap_mb: mb('js_heap_bytes') };
  console.log(`first visit (${args.encoding}${args.throttle ? `, ${args.throttle}` : ''}): first frame ` +
    `${result.first_visit.median_first_frame_ms} ms median (max ${result.first_visit.max_first_frame_ms}), ` +
    `${result.first_visit.transferred_bytes} bytes transferred, ${result.first_visit.gpu ? 'GPU' : 'CPU'} frames, ` +
    `wasm memory ${result.first_visit.wasm_memory_mb} MB, JS heap ${result.first_visit.js_heap_mb} MB`);
  if (args.firstVisitOnly) {
    // (A site that is not the gallery: no service worker, no gallery to scroll.)
    if (args.out) writeFileSync(args.out, JSON.stringify(result, null, 2));
    return true;
  }
  result.repeat_visit = await repeatVisit(args, url);
  console.log(`repeat visit: first frame ${round(result.repeat_visit.first_frame_ms)} ms, ` +
    `${result.repeat_visit.transferred_bytes} bytes transferred, ${result.repeat_visit.from_service_worker} files from the service worker`);
  if (args.noFrames) {
    if (args.out) writeFileSync(args.out, JSON.stringify(result, null, 2));
    // (The page probe's site: a repeat visit is the service worker's.)
    const fromCache = result.repeat_visit.from_service_worker > 0
      && result.repeat_visit.transferred_bytes < (result.first_visit.transferred_bytes ?? 0) / 10;
    console.log(`${fromCache ? 'PASS' : 'FAIL'}  a repeat visit starts from the service worker's cache`);
    return fromCache;
  }
  result.frames = await frameTimes(args, url);
  console.log(`frames at ${args.cpuThrottle}× CPU: scroll ${JSON.stringify(result.frames.scroll)}, typing ` +
    `${JSON.stringify(result.frames.typing)}; wasm memory ${result.frames.wasm_memory_mb} MB`);
  if (args.out) writeFileSync(args.out, JSON.stringify(result, null, 2));
  return true;
}

const args = parseArgs(process.argv.slice(2));
const server = await startStaticServer({ dist: args.dist, encoding: args.bench ? args.encoding : 'none' });
const url = `http://127.0.0.1:${server.address().port}/`;
let ok = true;
try {
  if (args.check) ok = (await check(args, url)) && ok;
  if (args.checkPage) ok = (await checkPage(args, url)) && ok;
  const views = args.checkPage ? pageViews : galleryViews;
  if (args.gpu) ok = (await gpuCheck(args, url, { views })) && ok;
  // (The page probe: the fallback itself — a page without WebGPU and no ?renderer.)
  const webgl2 = args.checkPage ? { hideWebGpu: true } : { renderer: 'webgl2' };
  if (args.webgl2) ok = (await gpuCheck(args, url, { ...webgl2, webgpu: false, views })) && ok;
  if (args.bench) ok = (await bench(args, url)) && ok;
} finally {
  server.close();
}
process.exit(ok ? 0 : 1);
