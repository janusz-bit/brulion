// Headless Chromium E2E test of the browser edition's WebDAV sync (web/src/rpc/browserWebdavSync.ts)
// against the real Rust+WASM + Vite bundle (`scripts/wasm-web-pack.sh` → dist-wasm-web/site) and a
// small in-process WebDAV server (PROPFIND / GET / PUT / MKCOL / DELETE with ETags,
// preconditions and CORS). Run by `scripts/web-test.sh` (wasm-app.config.mjs).
//
// Checks that remote notes in nested folders, journals and Polish names land at exactly their
// paths, that two consecutive runs leave no duplicates and the second one transfers nothing, and
// that a note deleted on the server is deleted in the notebook.
import { test, expect } from '@playwright/test';
import { existsSync, readFileSync, statSync } from 'node:fs';
import http from 'node:http';
import { dirname, extname, join, normalize, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const siteDir = resolve(process.env.BRULION_WASM_SITE || resolve(here, '../../dist-wasm-web/site'));

const MIME_TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.wasm': 'application/wasm',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.json': 'application/json; charset=utf-8',
  '.webmanifest': 'application/manifest+json',
  '.woff2': 'font/woff2',
  '.ttf': 'font/ttf',
};

/** The built static site (SPA fallback for extensionless routes). */
function createSiteServer(root) {
  const indexHtml = join(root, 'index.html');
  return http.createServer((req, res) => {
    let pathname;
    try {
      pathname = decodeURIComponent(new URL(req.url || '/', 'http://127.0.0.1').pathname);
    } catch {
      res.writeHead(400).end();
      return;
    }
    let file = normalize(join(root, pathname));
    if (!file.startsWith(root + sep) && file !== root) {
      res.writeHead(403).end();
      return;
    }
    if (existsSync(file) && statSync(file).isDirectory()) file = join(file, 'index.html');
    if (!existsSync(file)) {
      if (extname(pathname)) {
        res.writeHead(404).end();
        return;
      }
      file = indexHtml;
    }
    res.writeHead(200, {
      'Content-Type': MIME_TYPES[extname(file).toLowerCase()] || 'application/octet-stream',
      'Cache-Control': 'no-store',
    });
    res.end(readFileSync(file));
  });
}

const DAV_ROOT = '/dav/Brulion';

/** An in-memory WebDAV server for one sync folder (`DAV_ROOT`), with CORS for the app's origin. */
function createWebdavServer() {
  const files = new Map(); // relPath -> { data: Buffer, etag }
  const dirs = new Set(['']);
  const log = [];
  let counter = 0;
  const nextEtag = () => `"w${(counter += 1)}"`;
  const parentOf = (p) => (p.includes('/') ? p.slice(0, p.lastIndexOf('/')) : '');
  const encode = (p) => p.split('/').map(encodeURIComponent).join('/');
  const put = (path, text) => {
    for (let dir = parentOf(path); dir && !dirs.has(dir); dir = parentOf(dir)) dirs.add(dir);
    files.set(path, { data: Buffer.from(text, 'utf8'), etag: nextEtag() });
  };
  const cors = {
    'Access-Control-Allow-Origin': '*',
    'Access-Control-Allow-Methods': 'GET, PUT, DELETE, PROPFIND, MKCOL, OPTIONS',
    'Access-Control-Allow-Headers': 'Authorization, Content-Type, Depth, If-Match, If-None-Match',
    'Access-Control-Expose-Headers': 'ETag',
  };
  const server = http.createServer((req, res) => {
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => {
      const method = req.method || 'GET';
      if (method === 'OPTIONS') {
        res.writeHead(204, cors).end();
        return;
      }
      const url = new URL(req.url || '/', 'http://127.0.0.1');
      let path = url.pathname.split('/').map(decodeURIComponent).join('/');
      if (!path.startsWith(DAV_ROOT)) {
        res.writeHead(404, cors).end();
        return;
      }
      path = path.slice(DAV_ROOT.length).replace(/^\/+|\/+$/g, '');
      log.push({ method, path, ifMatch: req.headers['if-match'], ifNoneMatch: req.headers['if-none-match'] });
      if (req.headers.authorization !== `Basic ${Buffer.from('jan:hasło').toString('base64')}`) {
        res.writeHead(401, cors).end();
        return;
      }
      const reply = (status, body = '', headers = {}) => {
        res.writeHead(status, { ...cors, ...headers });
        res.end(body);
      };
      switch (method) {
        case 'PROPFIND': {
          if (!dirs.has(path)) return reply(404);
          const href = (p, dir) => `${DAV_ROOT}${p ? `/${encode(p)}` : ''}${dir ? '/' : ''}`;
          const parts = [
            `<d:response><d:href>${href(path, true)}</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`,
          ];
          for (const dir of dirs) {
            if (dir && parentOf(dir) === path) {
              parts.push(
                `<d:response><d:href>${href(dir, true)}</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`,
              );
            }
          }
          for (const [p, f] of files) {
            if (parentOf(p) === path) {
              parts.push(
                `<d:response><d:href>${href(p, false)}</d:href><d:propstat><d:prop><d:resourcetype/><d:getetag>${f.etag.replace(/"/g, '&quot;')}</d:getetag><d:getcontentlength>${f.data.length}</d:getcontentlength></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`,
              );
            }
          }
          return reply(
            207,
            `<?xml version="1.0" encoding="utf-8"?><d:multistatus xmlns:d="DAV:">${parts.join('')}</d:multistatus>`,
            { 'Content-Type': 'application/xml; charset=utf-8' },
          );
        }
        case 'GET': {
          const f = files.get(path);
          if (!f) return reply(404);
          return reply(200, f.data, { ETag: f.etag, 'Content-Type': 'text/markdown; charset=utf-8' });
        }
        case 'PUT': {
          if (!dirs.has(parentOf(path))) return reply(409);
          const existing = files.get(path);
          if (req.headers['if-none-match'] === '*' && existing) return reply(412);
          if (req.headers['if-match'] && (!existing || existing.etag !== req.headers['if-match'])) {
            return reply(412);
          }
          const etag = nextEtag();
          files.set(path, { data: Buffer.concat(chunks), etag });
          return reply(existing ? 204 : 201, '', { ETag: etag });
        }
        case 'MKCOL': {
          if (dirs.has(path)) return reply(405);
          if (!dirs.has(parentOf(path))) return reply(409);
          dirs.add(path);
          return reply(201);
        }
        case 'DELETE': {
          const f = files.get(path);
          if (!f) return reply(404);
          if (req.headers['if-match'] && f.etag !== req.headers['if-match']) return reply(412);
          files.delete(path);
          return reply(204);
        }
        default:
          return reply(405);
      }
    });
  });
  return { server, files, dirs, log, put };
}

function listen(server) {
  return new Promise((resolvePromise) => {
    server.listen(0, '127.0.0.1', () => resolvePromise(`http://127.0.0.1:${server.address().port}`));
  });
}

/** Vault-relative paths of every note in the notebook (`tree.list` over the real WASM bridge). */
async function vaultPaths(page) {
  return page.evaluate(() => {
    const tree = JSON.parse(window.__BRULION_WASM__.rpc('tree.list', '{}'));
    return [...new Set(tree.folders.flatMap((f) => f.pages.map((p) => p.id)))].sort();
  });
}

async function readNote(page, pageId) {
  return page.evaluate(
    (id) => JSON.parse(window.__BRULION_WASM__.rpc('page.read', JSON.stringify({ pageId: id }))).content,
    pageId,
  );
}

let site;
let siteUrl;
let dav;
let davUrl;

test.beforeAll(async () => {
  test.skip(!existsSync(join(siteDir, 'index.html')), `no built site in ${siteDir} (scripts/wasm-web-pack.sh)`);
  site = createSiteServer(siteDir);
  siteUrl = await listen(site);
  dav = createWebdavServer();
  davUrl = await listen(dav.server);
});

test.afterAll(async () => {
  await new Promise((r) => (site ? site.close(r) : r()));
  await new Promise((r) => (dav ? dav.server.close(r) : r()));
});

test('browser WebDAV sync keeps folders, transfers nothing the second time and propagates a remote deletion', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'desktop', 'data-level test: the desktop rail has the sync button');
  test.setTimeout(120_000);

  dav.files.clear();
  dav.dirs.clear();
  dav.dirs.add('');
  dav.log.length = 0;
  dav.put('Projekty/Plan.md', '# Plan\n- krok 1\n');
  dav.put('Głęboki/Poziom 2/Zażółć gęślą jaźń.md', '# Jaźń\n- ąćęłńóśźż\n');
  dav.put('journals/2026_12_01.md', '- dzień z serwera\n');
  dav.put('Notatki ze spotkań/Spotkanie zespołu.md', '# Spotkanie\n');

  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err?.stack || err)));

  await page.addInitScript(
    ({ serverUrl }) => {
      if (!localStorage.getItem('brulion:browser-sync-cfg')) {
        localStorage.setItem(
          'brulion:browser-sync-cfg',
          JSON.stringify({
            provider: 'webdav',
            serverUrl,
            remoteFolder: 'Brulion',
            username: 'jan',
            localFolder: '',
            e2eEnabled: false,
            syncIntervalMinutes: 0,
          }),
        );
      }
      sessionStorage.setItem('brulion:browser-sync-secret', 'hasło');
    },
    { serverUrl: `${davUrl}/dav` },
  );

  await page.goto(siteUrl);
  await expect(page.getByTestId('app-shell')).toBeVisible({ timeout: 90_000 });
  await expect(page.getByTestId('journal-view')).toBeVisible();
  const localBefore = await vaultPaths(page);
  expect(localBefore.length).toBeGreaterThan(0);

  const syncNow = page.getByRole('button', { name: 'Synchronizuj teraz' }).first();

  // Run 1: download the server's notes into their folders, upload the notebook's own.
  await syncNow.click();
  await expect(page.getByText(/Zsynchronizowano \(↑\d+ ↓4 /).first()).toBeVisible({ timeout: 30_000 });
  const afterFirst = await vaultPaths(page);
  for (const path of [
    'Projekty/Plan.md',
    'Głęboki/Poziom 2/Zażółć gęślą jaźń.md',
    'journals/2026_12_01.md',
    'Notatki ze spotkań/Spotkanie zespołu.md',
  ]) {
    expect(afterFirst).toContain(path);
  }
  expect(afterFirst).not.toContain('Plan.md');
  expect(afterFirst).not.toContain('Zażółć gęślą jaźń.md');
  expect(afterFirst).toHaveLength(localBefore.length + 4);
  expect(await readNote(page, 'Głęboki/Poziom 2/Zażółć gęślą jaźń.md')).toBe('# Jaźń\n- ąćęłńóśźż\n');
  for (const path of localBefore) {
    expect([...dav.files.keys()]).toContain(path);
  }
  expect(dav.log.filter((r) => r.method === 'PUT').every((r) => r.ifNoneMatch === '*')).toBe(true);

  // Run 2: nothing changed, nothing moves.
  dav.log.length = 0;
  await syncNow.click();
  await expect(page.getByText('Brulion jest aktualny — brak zmian do synchronizacji').first()).toBeVisible({
    timeout: 30_000,
  });
  expect(dav.log.filter((r) => ['PUT', 'DELETE', 'MKCOL'].includes(r.method))).toEqual([]);
  expect(await vaultPaths(page)).toEqual(afterFirst);
  expect(dav.files.size).toBe(afterFirst.length);

  // A note deleted on the server is deleted in the notebook.
  dav.files.delete('Projekty/Plan.md');
  await syncNow.click();
  await expect(page.getByText('Zsynchronizowano (↑0 ↓0 ⇄0 −1)').first()).toBeVisible({ timeout: 30_000 });
  const afterDelete = await vaultPaths(page);
  expect(afterDelete).not.toContain('Projekty/Plan.md');
  expect(afterDelete).toHaveLength(afterFirst.length - 1);
  expect(dav.files.has('Głęboki/Poziom 2/Zażółć gęślą jaźń.md')).toBe(true);

  expect(pageErrors).toEqual([]);
});
