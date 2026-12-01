// Headless Chromium over the DevTools protocol, dependency-free (Node >= 22: the global WebSocket),
// and a static server for a built site — shared by the browser benchmarks and tests
// (wasm-bench.mjs, tests/atrament/web/atrament-web.mjs).
//
//   const server = await startStaticServer({ dist, encoding: 'br' });   // server.address().port
//   const b = await launchChromium(profile, { args: ['--window-size=1280,800'] });
//   await evaluate(b.cdp, 'document.title');
//   await b.close();
import { spawn, execFileSync } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync } from 'node:fs';
import { join, extname } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { gzipSync, brotliCompressSync, constants as zc } from 'node:zlib';

export const MIME = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.mjs': 'text/javascript',
  '.wasm': 'application/wasm', '.json': 'application/json', '.webmanifest': 'application/manifest+json',
  '.svg': 'image/svg+xml', '.png': 'image/png', '.ico': 'image/x-icon', '.css': 'text/css', '.data': 'application/octet-stream' };

// Files compressed as a CDN would (Content-Encoding); `.data` (Emscripten's preloaded files) too.
const COMPRESSIBLE = /\.(wasm|js|html|json|webmanifest|svg|css|data|ttf|otf)$/;

export function compress(raw, encoding) {
  if (encoding === 'gzip') return gzipSync(raw, { level: 9 });
  if (encoding === 'br')
    return brotliCompressSync(raw, { params: { [zc.BROTLI_PARAM_QUALITY]: 11, [zc.BROTLI_PARAM_SIZE_HINT]: raw.length } });
  return raw;
}

// Serves `dist` on 127.0.0.1 (`port` 0: any), its bodies precompressed with `encoding` (none, gzip,
// br); `route(url, res)` answers a request itself when it returns true.
export function startStaticServer({ dist, encoding = 'none', port = 0, route = () => false }) {
  const cache = new Map();
  const body = (file) => {
    const key = `${file}|${encoding}`;
    if (cache.has(key)) return cache.get(key);
    const raw = readFileSync(file);
    const enc = COMPRESSIBLE.test(file) && encoding !== 'none' ? encoding : null;
    const r = { data: enc ? compress(raw, enc) : raw, enc, raw: raw.length };
    cache.set(key, r);
    return r;
  };
  // Compress every file before listening: compressing a 40 MB .wasm on its first request
  // (brotli q11: ~1 min) would block the server and distort or break the first load.
  if (encoding !== 'none') {
    const walk = (d) => {
      for (const n of readdirSync(d)) {
        const p = join(d, n);
        if (statSync(p).isDirectory()) walk(p);
        else body(p);
      }
    };
    walk(dist);
  }
  const server = createServer((req, res) => {
    const url = new URL(req.url, 'http://x');
    if (route(url, res)) return;
    let path = decodeURIComponent(url.pathname);
    if (path.endsWith('/')) path += 'index.html';
    const file = join(dist, path);
    if (!file.startsWith(dist) || !existsSync(file) || !statSync(file).isFile()) {
      res.writeHead(404);
      res.end();
      return;
    }
    const b = body(file);
    const headers = { 'Content-Type': MIME[extname(file)] || 'application/octet-stream', 'Content-Length': b.data.length,
      'Cache-Control': 'no-cache' };
    if (b.enc) headers['Content-Encoding'] = b.enc;
    res.writeHead(200, headers);
    res.end(b.data);
  });
  return new Promise((resolve) => server.listen(port, '127.0.0.1', () => resolve(server)));
}

// Chromium: $CHROME or chromium/chromium-browser/google-chrome on PATH.
export function findChrome() {
  if (process.env.CHROME) return process.env.CHROME;
  for (const name of ['chromium', 'chromium-browser', 'google-chrome', 'google-chrome-stable']) {
    try {
      return execFileSync('sh', ['-c', `command -v ${name}`], { encoding: 'utf8' }).trim();
    } catch {
      // next
    }
  }
  throw new Error('Chromium not found: set CHROME');
}

export class Cdp {
  constructor(url) {
    this.ws = new WebSocket(url);
    this.nextId = 1;
    this.pending = new Map();
    this.listeners = [];
    this.ws.addEventListener('message', (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.id && this.pending.has(msg.id)) {
        const { resolve, reject } = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (msg.error) reject(new Error(`${msg.error.message} (${msg.error.code})`));
        else resolve(msg.result);
      } else if (msg.method) {
        for (const l of this.listeners) l(msg);
      }
    });
  }
  open() {
    return new Promise((resolve, reject) => {
      this.ws.addEventListener('open', resolve, { once: true });
      this.ws.addEventListener('error', () => reject(new Error('DevTools connection failed')), { once: true });
    });
  }
  send(method, params = {}) {
    const id = this.nextId++;
    this.ws.send(JSON.stringify({ id, method, params }));
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject }));
  }
  on(fn) { this.listeners.push(fn); }
  close() { this.ws.close(); }
}

// Headless Chromium in `profile` (made if missing) with its first page's DevTools session; `args`
// are added to the defaults (no first run, no background networking, SwiftShader's GL).
// close() ends the browser (Browser.close, else SIGTERM, then SIGKILL after 20 s).
export async function launchChromium(profile, { args = [] } = {}) {
  mkdirSync(profile, { recursive: true });
  rmSync(join(profile, 'DevToolsActivePort'), { force: true });
  rmSync(join(profile, 'Default', 'Sessions'), { recursive: true, force: true });
  const noSandbox = process.env.BRULION_CHROME_NO_SANDBOX === '1' || process.env.CI === 'true';
  const chrome = spawn(findChrome(), [
    '--headless=new', `--user-data-dir=${profile}`, '--remote-debugging-port=0', '--no-first-run',
    '--no-default-browser-check', '--disable-background-networking', '--disable-component-update',
    '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist', '--hide-scrollbars',
    '--mute-audio', ...args, ...(noSandbox ? ['--no-sandbox'] : []), 'about:blank',
  ], { stdio: ['ignore', 'ignore', 'pipe'] });
  let log = '';
  chrome.stderr.on('data', (d) => { log += d; });
  let port;
  for (const end = Date.now() + 30000; Date.now() < end && !port; await sleep(100)) {
    const f = join(profile, 'DevToolsActivePort');
    if (existsSync(f)) port = Number(readFileSync(f, 'utf8').split('\n')[0]);
  }
  if (!port) throw new Error(`Chromium did not start: ${log.slice(-1500)}`);
  const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const page = targets.find((t) => t.type === 'page');
  const cdp = new Cdp(page.webSocketDebuggerUrl);
  await cdp.open();
  const close = async () => {
    try {
      const v = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
      const b = new Cdp(v.webSocketDebuggerUrl);
      await b.open();
      await b.send('Browser.close').catch(() => {});
    } catch {
      chrome.kill('SIGTERM');
    }
    cdp.close();
    for (const end = Date.now() + 20000; Date.now() < end && chrome.exitCode === null; await sleep(100));
    if (chrome.exitCode === null) chrome.kill('SIGKILL');
  };
  return { chrome, cdp, close };
}

export async function evaluate(cdp, expression, awaitPromise = false) {
  const r = await cdp.send('Runtime.evaluate', { expression, awaitPromise, returnByValue: true });
  if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
  return r.result.value;
}
