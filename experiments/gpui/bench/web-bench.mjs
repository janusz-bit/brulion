#!/usr/bin/env node
// The GPUI prototype in headless Chromium (docs/GPUI-EVALUATION.md "The browser"): serves
// out/web, loads `?bench` N times in fresh profiles with the CPU throttled (as
// tests/bench/mobile/wasm-bench.mjs measures Brulion's web build: SwiftShader, --cpu-throttle 4),
// and collects the scenario's JSON lines from the console plus the load's times:
//   navigation → the first frame presented (BENCH-FIRST-FRAME), the bytes transferred.
//
//   node bench/web-bench.mjs --dist out/web --out DIR [--loads 3] [--cpu-throttle 4] [--webgpu]
// CHROME: the Chromium binary.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, extname } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { tmpdir } from 'node:os';

const a = { loads: 3, cpuThrottle: 4, webgpu: false };
for (let i = 2; i < process.argv.length; i++) {
  const k = process.argv[i];
  if (k === '--dist') a.dist = process.argv[++i];
  else if (k === '--out') a.out = process.argv[++i];
  else if (k === '--loads') a.loads = Number(process.argv[++i]);
  else if (k === '--cpu-throttle') a.cpuThrottle = Number(process.argv[++i]);
  else if (k === '--webgpu') a.webgpu = true;
}
mkdirSync(a.out, { recursive: true });
const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm' };
const server = createServer((req, res) => {
  const path = join(a.dist, decodeURIComponent(new URL(req.url, 'http://x').pathname.replace(/\/$/, '/index.html')));
  if (!existsSync(path)) { res.writeHead(404); res.end(); return; }
  res.writeHead(200, { 'content-type': types[extname(path)] || 'application/octet-stream' });
  res.end(readFileSync(path));
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const port = server.address().port;

class Cdp {
  constructor(url) { this.ws = new WebSocket(url); this.id = 1; this.pending = new Map(); this.handlers = []; }
  open() {
    this.ws.onmessage = (e) => {
      const m = JSON.parse(e.data);
      if (m.id && this.pending.has(m.id)) { this.pending.get(m.id)(m); this.pending.delete(m.id); }
      else this.handlers.forEach((h) => h(m));
    };
    return new Promise((r) => { this.ws.onopen = r; });
  }
  send(method, params = {}) {
    const id = this.id++;
    this.ws.send(JSON.stringify({ id, method, params }));
    return new Promise((r) => this.pending.set(id, r));
  }
}

const results = [];
for (let load = 1; load <= a.loads; load++) {
  const profile = join(tmpdir(), `gpui-web-${process.pid}-${load}`);
  rmSync(profile, { recursive: true, force: true });
  mkdirSync(profile, { recursive: true });
  const chrome = spawn(process.env.CHROME || 'chromium', [
    '--headless=new', `--user-data-dir=${profile}`, '--remote-debugging-port=0', '--no-first-run',
    '--no-default-browser-check', '--disable-background-networking', '--disable-component-update',
    '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist',
    ...(a.webgpu ? ['--enable-unsafe-webgpu', '--enable-features=Vulkan'] : []),
    '--window-size=1280,800', '--hide-scrollbars', 'about:blank',
  ], { stdio: ['ignore', 'ignore', 'pipe'] });
  let port2;
  for (const end = Date.now() + 30000; Date.now() < end && !port2; await sleep(100)) {
    const f = join(profile, 'DevToolsActivePort');
    if (existsSync(f)) port2 = Number(readFileSync(f, 'utf8').split('\n')[0]);
  }
  const page = (await (await fetch(`http://127.0.0.1:${port2}/json/list`)).json()).find((t) => t.type === 'page');
  const cdp = new Cdp(page.webSocketDebuggerUrl);
  await cdp.open();
  const lines = [];
  let firstFrame = null, done = false, bytes = 0, problems = [];
  cdp.handlers.push((m) => {
    if (m.method === 'Runtime.consoleAPICalled') {
      const text = m.params.args.map((x) => x.value ?? x.description ?? '').join(' ');
      if (text === 'BENCH-FIRST-FRAME') firstFrame = m.params.timestamp;
      else if (text.startsWith('BENCH ')) { lines.push(text.slice(6)); if (text.includes('"event":"done"')) done = true; }
      else if (m.params.type === 'error') problems.push(text.slice(0, 300));
    }
    if (m.method === 'Runtime.exceptionThrown') problems.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
    if (m.method === 'Network.loadingFinished') bytes += m.params.encodedDataLength;
  });
  await cdp.send('Runtime.enable');
  await cdp.send('Network.enable');
  await cdp.send('Page.enable');
  if (a.cpuThrottle > 1) await cdp.send('Emulation.setCPUThrottlingRate', { rate: a.cpuThrottle });
  const navStart = Date.now();
  await cdp.send('Page.navigate', { url: `http://127.0.0.1:${port}/?bench` });
  for (const end = Date.now() + 300000; Date.now() < end && !done; await sleep(200));
  const adapter = await cdp.send('Runtime.evaluate', { expression: 'navigator.gpu ? "webgpu-api" : "no-webgpu"', returnByValue: true });
  const shot = await cdp.send('Page.captureScreenshot', { format: 'png' });
  writeFileSync(join(a.out, `web-load${load}.png`), Buffer.from(shot.result.data, 'base64'));
  writeFileSync(join(a.out, `web-load${load}.jsonl`), lines.join('\n') + '\n');
  const r = { load, cpuThrottle: a.cpuThrottle, navToFirstFrameMs: firstFrame ? firstFrame - navStart : null, bytes, done,
    gpuApi: adapter.result?.result?.value, problems: problems.slice(0, 5) };
  results.push(r);
  console.log(JSON.stringify(r));
  chrome.kill('SIGTERM');
  for (const end = Date.now() + 10000; Date.now() < end && chrome.exitCode === null; await sleep(100));
  if (chrome.exitCode === null) chrome.kill('SIGKILL');
  rmSync(profile, { recursive: true, force: true });
}
writeFileSync(join(a.out, 'web-summary.json'), JSON.stringify(results, null, 1));
server.close();
