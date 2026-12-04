#!/usr/bin/env node
// The gallery from Rust in headless Chromium (build-web.sh's site): winit's web backend, wgpu on
// WebGPU (Chromium's, on SwiftShader's Vulkan) and on WebGL2 (?renderer=webgl2, SwiftShader's GL),
// every section's frame against the C++ gallery's own (rust/crates/atrament-ui/tests/goldens, the
// CPU renderer at 1280×800 — the native Rust gallery is level with them): within 2 levels per
// channel but the statistics footer. Then the hidden textarea: a click focuses the search field
// (the textarea takes the keyboard), keys type Polish letters, an Android-style `input` event
// (insertText), an input method's composition (imeSetComposition, then its commit), Backspace and
// a paste — the field's text read back from the textarea's mirror. Then accessibility: the hidden
// DOM mirror of the semantic tree (webaccessibility.rs) turned on by its "Enable accessibility"
// button, read through Chromium's accessibility tree (CDP's Accessibility domain: what a screen
// reader gets), a node activated and focused through its element.
//
//   node rust/crates/atrament-winit/web/check-web.mjs --dist DIR [--shots DIR]
// (Node >= 22 and Chromium: `nix shell nixpkgs#nodejs nixpkgs#chromium`; check-web.sh runs it.)
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { inflateSync } from 'node:zlib';
import { join, resolve, dirname } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { setTimeout as sleep } from 'node:timers/promises';

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, '../../../..');
const { evaluate, launchChromium, startStaticServer } = await import(join(repo, 'tests/bench/mobile/cdp.mjs'));

const args = { shots: null };
for (let i = 2; i < process.argv.length; i++) {
  if (process.argv[i] === '--dist') args.dist = resolve(process.argv[++i]);
  else if (process.argv[i] === '--shots') args.shots = resolve(process.argv[++i]);
  else if (process.argv[i] === '--only') args.only = process.argv[++i]; // frames | a11y | services
}
if (!args.dist) throw new Error('--dist DIR');
const W = 1280, H = 800, FOOTER = 31;
// Chromium's WebGPU on SwiftShader's Vulkan (no GPU needed).
const WEBGPU_ARGS = ['--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=swiftshader',
  '--use-webgpu-adapter=swiftshader'];

function decodePng(buf) {
  let pos = 8, width = 0, height = 0, channels = 0;
  const idat = [];
  while (pos < buf.length) {
    const len = buf.readUInt32BE(pos), type = buf.toString('ascii', pos + 4, pos + 8);
    const data = buf.subarray(pos + 8, pos + 8 + len);
    if (type === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      channels = { 2: 3, 6: 4 }[data[9]];
      if (data[8] !== 8 || !channels || data[12] !== 0) throw new Error('unexpected PNG format');
    } else if (type === 'IDAT') idat.push(data);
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
      for (let ch = 0; ch < 4; ch++) out[(y * width + x) * 4 + ch] = ch < channels ? line[x * channels + ch] : 255;
    prev = line;
  }
  return { width, height, data: out };
}

// The largest difference per channel (RGB) and how many pixels differ by more than 2, the footer
// left out.
function compare(a, b) {
  let largest = 0, over = 0;
  for (let y = 0; y < H - FOOTER; y++)
    for (let x = 0; x < W; x++) {
      const i = (y * W + x) * 4;
      const d = Math.max(Math.abs(a.data[i] - b.data[i]), Math.abs(a.data[i + 1] - b.data[i + 1]),
        Math.abs(a.data[i + 2] - b.data[i + 2]));
      largest = Math.max(largest, d);
      if (d > 2) over++;
    }
  return { largest, over };
}

async function openPage(url, profile, webgpu) {
  const b = await launchChromium(profile, { args: [`--window-size=${W},${H}`, '--lang=pl-PL', ...(webgpu ? WEBGPU_ARGS : [])] });
  const logs = [];
  b.cdp.on((m) => {
    if (m.method === 'Runtime.consoleAPICalled') logs.push(m.params.args.map((a) => a.value ?? a.description).join(' '));
    if (m.method === 'Runtime.exceptionThrown') logs.push(`exception: ${m.params.exceptionDetails.exception?.description}`);
  });
  await b.cdp.send('Runtime.enable');
  await b.cdp.send('Page.enable');
  await b.cdp.send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false });
  await b.cdp.send('Page.navigate', { url });
  // The device and the first frames.
  for (const end = Date.now() + 60000; Date.now() < end; await sleep(100)) {
    if (logs.some((l) => l.startsWith('atrament:'))) break;
    const error = await evaluate(b.cdp, 'window.atramentError ?? null').catch(() => null);
    if (error) throw new Error(`the page failed: ${error}\n${logs.join('\n')}`);
  }
  await sleep(1500);
  return { ...b, logs };
}

async function shot(cdp) {
  const r = await cdp.send('Page.captureScreenshot', { format: 'png', clip: { x: 0, y: 0, width: W, height: H, scale: 1 } });
  return Buffer.from(r.data, 'base64');
}

const server = await startStaticServer({ dist: args.dist });
const base = `http://127.0.0.1:${server.address().port}/index.html`;
let failed = false;
const say = (ok, text) => {
  console.log(`  ${ok ? 'ok ' : 'FAIL'} ${text}`);
  if (!ok) failed = true;
};
const goldens = join(repo, 'rust/crates/atrament-ui/tests/goldens');
try {
  for (const [mode, webgpu, query] of args.only === 'a11y' || args.only === 'services' ? [] : [['WebGPU', true, ''], ['WebGL2', false, '&renderer=webgl2']]) {
    console.log(`${mode}:`);
    for (let section = 0; section < 4; section++) {
      const profile = join(tmpdir(), `atr-web-${process.pid}-${mode}-${section}`);
      const b = await openPage(`${base}?section=${section}&size=${W}x${H}${query}`, profile, webgpu);
      try {
        const adapter = b.logs.find((l) => l.startsWith('atrament:')) ?? '(no adapter said)';
        const png = await shot(b.cdp);
        if (args.shots) {
          mkdirSync(args.shots, { recursive: true });
          writeFileSync(join(args.shots, `${mode}-${section}.png`), png);
        }
        const { largest, over } = compare(decodePng(png), decodePng(readFileSync(join(goldens, `gallery-${section}.png`))));
        say(largest <= 2, `section ${section}: largest difference ${largest}, ${over} pixels over 2 — ${adapter}`);
        if (section === 1 && mode === 'WebGPU') await inputChecks(b.cdp);
      } finally {
        await b.close();
      }
    }
  }
  if (args.only !== 'frames' && args.only !== 'services') {
  console.log('Accessibility:');
  const b = await openPage(`${base}?section=1&size=${W}x${H}`, join(tmpdir(), `atr-web-${process.pid}-a11y`), true);
  try {
    await a11yChecks(b.cdp);
    if (failed) console.log(b.logs.join('\n'));
  } finally {
    await b.close();
  }
  }
  if (args.only !== 'frames' && args.only !== 'a11y') {
    console.log('Services:');
    const b = await openPage(`${base}?check=services&size=640x480`, join(tmpdir(), `atr-web-${process.pid}-services`), true);
    try {
      await servicesChecks(b);
    } finally {
      await b.close();
    }
  }
} finally {
  server.close();
}
process.exit(failed ? 1 : 0);

// The semantic tree as the browser's accessibility tree.
async function a11yChecks(cdp) {
  // (A headless page has no focus of its own: focus events as on a focused page.)
  await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
  const count = () => evaluate(cdp, "document.querySelectorAll('#atrament-a11y [id^=atrament-node-]').length");
  say((await count()) === 0 && (await evaluate(cdp, "!!document.getElementById('atrament-a11y-enable')")),
    'off until asked: no nodes, the enable button first on the page');
  await evaluate(cdp, "document.getElementById('atrament-a11y-enable').click()");
  for (const end = Date.now() + 5000; Date.now() < end && (await count()) === 0; await sleep(100));
  say((await count()) > 20, `the enable button builds the hidden DOM (${await count()} nodes)`);
  await cdp.send('Accessibility.enable');
  const tree = async () => (await cdp.send('Accessibility.getFullAXTree')).nodes.filter((n) => !n.ignored);
  const find = (nodes, role, name) => nodes.find((n) => n.role?.value === role && n.name?.value === name);
  const value = (n) => n?.value?.value;
  const prop = (n, k) => n?.properties?.find((p) => p.name === k)?.value?.value;
  let nodes = await tree();
  const want = [['button', 'Zapisz'], ['switch', 'Synchronizacja w tle'], ['slider', 'Rozmiar tekstu'],
    ['textbox', 'Szukaj'], ['tab', 'Kontrolki'], ['tablist', 'Sekcje']];
  for (const [role, name] of want)
    say(!!find(nodes, role, name), `the browser's tree has ${role} "${name}"`);
  say(prop(find(nodes, 'tab', 'Kontrolki'), 'selected') === true, 'the shown section\'s tab is selected');
  const slider = find(nodes, 'slider', 'Rozmiar tekstu');
  say(String(value(slider)) === '100' || prop(slider, 'valuetext') === '100 %',
    `the slider's value (${value(slider)}, ${prop(slider, 'valuetext')})`);
  const notes = find(nodes, 'textbox', 'Notatka');
  say(!!notes, 'the note field is there');
  // Its place over the canvas: the element where the button is drawn.
  const box = await evaluate(cdp, `(() => { const r = document.querySelector('[role=button][aria-label="Zapisz"]').getBoundingClientRect();
    return [r.left, r.top, r.width, r.height].map(Math.round).join(','); })()`);
  const [bx, by, bw, bh] = box.split(',').map(Number);
  say(bw > 20 && bh > 20 && bx >= 0 && by >= 0 && bx + bw <= W && by + bh <= H, `the button's element over its drawing (${box})`);
  // A screen reader's activation: the element's click is the button's.
  await evaluate(cdp, "document.querySelector('[role=button][aria-label=\"Zapisz\"]').click()");
  let saved = null;
  for (const end = Date.now() + 5000; Date.now() < end; await sleep(100)) {
    nodes = await tree();
    saved = nodes.find((n) => /Zapisano 1 raz/.test(n.name?.value ?? ''));
    if (saved) break;
  }
  say(!!saved, `a click on the button's element saves (${saved?.name?.value ?? 'nothing'})`);
  // Its focus: the field focused, the textarea takes the keyboard and its name.
  await evaluate(cdp, "document.querySelector('[role=textbox][aria-label=\"Szukaj\"]').focus()");
  let active = null;
  for (const end = Date.now() + 5000; Date.now() < end; await sleep(100))
    if ((active = await evaluate(cdp, 'document.activeElement?.id ?? null')) === 'atrament-input') break;
  say(active === 'atrament-input', `focusing the field's element focuses the field (${active})`);
  const label = await evaluate(cdp, "document.getElementById('atrament-input').getAttribute('aria-label')");
  say(label === 'Szukaj', `the textarea is named as the field (${label})`);
  const described = await evaluate(cdp, "document.getElementById('atrament').getAttribute('aria-activedescendant')");
  say(/^atrament-node-[0-9a-f]+$/.test(described ?? ''), `the canvas's active descendant is the focused node (${described})`);
}

// The hidden textarea: what the field holds is its mirror (a sentinel space before the field's
// start).
async function inputChecks(cdp) {
  const value = () => evaluate(cdp, "document.getElementById('atrament-input')?.value ?? null");
  const active = () => evaluate(cdp, 'document.activeElement?.id ?? null');
  const until = async (want) => {
    let v;
    for (const end = Date.now() + 5000; Date.now() < end; await sleep(50)) if ((v = await value()) === want) break;
    return v;
  };
  const mouse = (type) => cdp.send('Input.dispatchMouseEvent', { type, x: 400, y: 605, button: 'left', clickCount: 1 });
  await mouse('mouseMoved');
  await mouse('mousePressed');
  await mouse('mouseReleased');
  await sleep(300);
  say((await active()) === 'atrament-input', `a click on the search field gives the textarea the keyboard (${await active()})`);
  const key = async (key, code, text, modifiers = 0) => {
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, text, unmodifiedText: text, modifiers });
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, modifiers });
  };
  await key('Z', 'KeyZ', 'Z', 8);
  await key('a', 'KeyA', 'a');
  say((await until(' Za')) === ' Za', `keys type: "${await value()}"`);
  await cdp.send('Input.insertText', { text: 'żółć' });
  say((await until(' Zażółć')) === ' Zażółć', `an \`input\` event's text (Android's keyboards): "${await value()}"`);
  await cdp.send('Input.imeSetComposition', { text: 'gę', selectionStart: 2, selectionEnd: 2 });
  say((await until(' Zażółćgę')) === ' Zażółćgę', `a composition shown in the field: "${await value()}"`);
  await cdp.send('Input.insertText', { text: 'gęś' });
  say((await until(' Zażółćgęś')) === ' Zażółćgęś', `the composition committed: "${await value()}"`);
  await key('Backspace', 'Backspace', '');
  say((await until(' Zażółćgę')) === ' Zażółćgę', `Backspace: "${await value()}"`);
  await evaluate(cdp, `(() => { const dt = new DataTransfer(); dt.setData('text/plain', ' jaźń');
    document.getElementById('atrament-input').dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true })); })()`);
  say((await until(' Zażółćgę jaźń')) === ' Zażółćgę jaźń', `a paste: "${await value()}"`);
}

// The services page: its console lines.
async function servicesChecks(b) {
  const lines = (prefix) => b.logs.filter((l) => l.startsWith(`atrament-check: ${prefix}`));
  for (const end = Date.now() + 10000; Date.now() < end && lines('decoded').length < 5; await sleep(100));
  const decoded = (name) => lines(`decoded ${name}`)[0] ?? '(none)';
  const largest = (line) => Number(/largest (\d+)/.exec(line)?.[1] ?? 999);
  const sizes = (line) => /(\d+x\d+) own (\d+x\d+)/.exec(line);
  for (const [name, within] of [['png-opaque', 0], ['png-translucent', 2], ['jpeg-small', 2]]) {
    const line = decoded(name), s = sizes(line);
    say(!!s && s[1] === s[2] && largest(line) <= within,
      `createImageBitmap decodes ${name} as atrament-image does, within ${within} (${line})`);
  }
  // (33×21 within 16: the longer side 16, the other 21 × 16 / 33 rounded.)
  say(decoded('scaled') === 'atrament-check: decoded scaled 16x10', `a picture decoded within a side (${decoded('scaled')})`);
  say(decoded('gif') === 'atrament-check: decoded gif 2x1 [255, 0, 0, 255, 0, 0, 255, 255]',
    `a GIF, which only the browser reads here (${decoded('gif')})`);
  // The picker: Chromium's file chooser intercepted, files set on the input the page made.
  const dir = join(tmpdir(), `atr-web-${process.pid}-files`);
  mkdirSync(dir, { recursive: true });
  const files = [join(dir, 'notatka-żółć.md'), join(dir, 'lista zakupów.txt')];
  writeFileSync(files[0], 'Zażółć gęślą jaźń\n');
  writeFileSync(files[1], 'chleb, masło, żurek\n');
  await b.cdp.send('Page.setInterceptFileChooserDialog', { enabled: true });
  let chooser = null;
  b.cdp.on((m) => { if (m.method === 'Page.fileChooserOpened') chooser = m.params; });
  const mouse = (type) => b.cdp.send('Input.dispatchMouseEvent', { type, x: 140, y: 44, button: 'left', clickCount: 1 });
  await mouse('mouseMoved');
  await mouse('mousePressed');
  await mouse('mouseReleased');
  for (const end = Date.now() + 5000; Date.now() < end && !chooser; await sleep(50));
  say(!!chooser && chooser.mode === 'selectMultiple', `the file chooser opens for several files (${chooser?.mode})`);
  if (!chooser) return;
  await b.cdp.send('DOM.setFileInputFiles', { files, backendNodeId: chooser.backendNodeId });
  for (const end = Date.now() + 5000; Date.now() < end && lines('picked').length === 0; await sleep(50));
  const urls = (lines('picked')[0] ?? '').replace('atrament-check: picked ', '').split(' ').filter((u) => u);
  say(urls.length === 2 && urls.every((u) => u.startsWith('blob:')), `two blob: URLs answered (${urls.length})`);
  say(decodeURIComponent(urls[0]?.split('#')[1] ?? '') === 'notatka-żółć.md', `each named (${urls[0]?.split('#')[1]})`);
  const text = await evaluate(b.cdp, `fetch(${JSON.stringify(urls[0] ?? '')}).then((r) => r.text())`, true).catch(() => null);
  say(text === 'Zażółć gęślą jaźń\n', `the URL reads the file (${JSON.stringify(text)})`);
  say(!(await evaluate(b.cdp, "!!document.querySelector('input[type=file]')")), 'the file input is gone');
}
