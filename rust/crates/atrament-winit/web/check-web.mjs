#!/usr/bin/env node
// The gallery from Rust in headless Chromium (build-web.sh's site): winit's web backend, wgpu on
// WebGPU (Chromium's, on SwiftShader's Vulkan) and on WebGL2 (?renderer=webgl2, SwiftShader's GL),
// every section's frame against the C++ gallery's own (rust/crates/atrament-ui/tests/goldens, the
// CPU renderer at 1280×800 — the native Rust gallery is level with them): within 2 levels per
// channel but the statistics footer. Then the hidden textarea: a click focuses the search field
// (the textarea takes the keyboard), keys type Polish letters, an Android-style `input` event
// (insertText), an input method's composition (imeSetComposition, then its commit), Backspace and
// a paste — the field's text read back from the textarea's mirror.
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
  for (const [mode, webgpu, query] of [['WebGPU', true, ''], ['WebGL2', false, '&renderer=webgl2']]) {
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
} finally {
  server.close();
}
process.exit(failed ? 1 : 0);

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
