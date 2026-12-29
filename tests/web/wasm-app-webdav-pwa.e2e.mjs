// SPDX-License-Identifier: MIT
// Browser WASM E2E tests for browser WebDAV sync and PWA Service Worker build upgrades /
// mismatch recovery handshakes.
import { test, expect } from '@playwright/test';
import { cpSync, existsSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import { tmpdir } from 'node:os';
import { extname, join, normalize, resolve, sep } from 'node:path';
import {
  CORE_DESTINATIONS,
  MIME_TYPES,
  attachErrorCollectors,
  navigateViaChrome,
  siteDir,
  startWasmSiteServer,
  waitForWasmAppBoot,
} from './lib/wasm-app-helpers.mjs';

let siteServer;
let baseUrl;

test.beforeAll(async () => {
  siteServer = await startWasmSiteServer();
  baseUrl = siteServer.baseUrl;
});

test.afterAll(async () => {
  await siteServer?.close();
});

function createWebdavFixtureServer(basePath = '/dav/Brulion') {
  const normBase = basePath.replace(/\/+$/, '');
  const files = new Map();
  const dirs = new Set(['']);
  const requests = [];
  let etagSeq = 1;

  const nextEtag = () => `e2e-etag-${etagSeq++}`;
  const ensureParents = (relPath) => {
    const segs = relPath.split('/').filter(Boolean);
    let acc = '';
    for (let i = 0; i < segs.length - 1; i += 1) {
      acc = acc ? `${acc}/${segs[i]}` : segs[i];
      dirs.add(acc);
    }
  };
  const putFile = (relPath, data, contentType = 'text/markdown; charset=utf-8') => {
    const clean = relPath.replace(/^\/+|\/+$/g, '');
    ensureParents(clean);
    const bytes = Buffer.isBuffer(data)
      ? Buffer.from(data)
      : data instanceof Uint8Array
        ? Buffer.from(data)
        : Buffer.from(String(data), 'utf8');
    const etag = nextEtag();
    files.set(clean, {
      bytes,
      etag,
      lastModified: new Date(1_760_000_000_000 + etagSeq * 1000).toUTCString(),
      contentType,
    });
    return etag;
  };
  const encodeHref = (relPath, isDir) => {
    if (!relPath) return `${normBase}/`;
    const enc = relPath
      .split('/')
      .filter(Boolean)
      .map((s) => encodeURIComponent(s))
      .join('/');
    return isDir ? `${normBase}/${enc}/` : `${normBase}/${enc}`;
  };
  const escXml = (s) =>
    s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
  const stripEtag = (raw) =>
    String(raw || '')
      .trim()
      .replace(/^W\//i, '')
      .replace(/^"(.*)"$/, '$1');

  const corsHeaders = {
    'Access-Control-Allow-Origin': '*',
    'Access-Control-Allow-Methods': 'OPTIONS, PROPFIND, GET, HEAD, PUT, MKCOL, DELETE',
    'Access-Control-Allow-Headers': 'Authorization, Content-Type, Depth, If-Match, If-None-Match',
    'Access-Control-Expose-Headers': 'ETag, Last-Modified, Content-Length',
  };

  const davServer = http.createServer((req, res) => {
    const method = (req.method || 'GET').toUpperCase();
    if (method === 'OPTIONS') {
      res.writeHead(204, corsHeaders);
      res.end();
      return;
    }

    const parsed = new URL(req.url || '/', 'http://127.0.0.1');
    const decodedPath = parsed.pathname
      .split('/')
      .map((seg) => decodeURIComponent(seg))
      .join('/')
      .replace(/\/+$/, '');
    let relPath = null;
    if (decodedPath === normBase) {
      relPath = '';
    } else if (decodedPath.startsWith(`${normBase}/`)) {
      relPath = decodedPath.slice(normBase.length + 1);
    }
    if (relPath === null) {
      res.writeHead(404, corsHeaders);
      res.end('Not Found');
      return;
    }

    requests.push({
      method,
      path: relPath,
      ifMatch: req.headers['if-match'] || null,
      ifNoneMatch: req.headers['if-none-match'] || null,
    });

    const chunks = [];
    req.on('data', (chunk) => chunks.push(chunk));
    req.on('end', () => {
      const body = Buffer.concat(chunks);

      if (method === 'PROPFIND') {
        if (!dirs.has(relPath)) {
          res.writeHead(404, corsHeaders);
          res.end('Not Found');
          return;
        }
        const depth = String(req.headers.depth ?? '1');
        const blocks = [
          `<d:response><d:href>${escXml(encodeHref(relPath, true))}</d:href>` +
            `<d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop>` +
            `<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`,
        ];
        if (depth !== '0') {
          const prefix = relPath ? `${relPath}/` : '';
          for (const dir of dirs) {
            if (!dir || dir === relPath || !dir.startsWith(prefix)) continue;
            if (dir.slice(prefix.length).includes('/')) continue;
            blocks.push(
              `<d:response><d:href>${escXml(encodeHref(dir, true))}</d:href>` +
                `<d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop>` +
                `<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`,
            );
          }
          for (const [fPath, file] of files) {
            if (!fPath.startsWith(prefix)) continue;
            if (fPath.slice(prefix.length).includes('/')) continue;
            blocks.push(
              `<d:response><d:href>${escXml(encodeHref(fPath, false))}</d:href>` +
                `<d:propstat><d:prop><d:resourcetype/>` +
                `<d:getetag>&quot;${escXml(file.etag)}&quot;</d:getetag>` +
                `<d:getlastmodified>${escXml(file.lastModified)}</d:getlastmodified>` +
                `<d:getcontentlength>${file.bytes.length}</d:getcontentlength>` +
                `</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`,
            );
          }
        }
        res.writeHead(207, {
          ...corsHeaders,
          'Content-Type': 'application/xml; charset=utf-8',
        });
        res.end(
          `<?xml version="1.0" encoding="utf-8"?><d:multistatus xmlns:d="DAV:">${blocks.join('')}</d:multistatus>`,
        );
        return;
      }

      if (method === 'MKCOL') {
        if (dirs.has(relPath)) {
          res.writeHead(405, corsHeaders);
          res.end();
          return;
        }
        const parent = relPath.includes('/') ? relPath.slice(0, relPath.lastIndexOf('/')) : '';
        if (!dirs.has(parent)) {
          res.writeHead(409, corsHeaders);
          res.end();
          return;
        }
        dirs.add(relPath);
        res.writeHead(201, corsHeaders);
        res.end();
        return;
      }

      if (method === 'GET' || method === 'HEAD') {
        const entry = files.get(relPath);
        if (!entry) {
          res.writeHead(404, corsHeaders);
          res.end('Not Found');
          return;
        }
        res.writeHead(200, {
          ...corsHeaders,
          'Content-Type': entry.contentType,
          ETag: `"${entry.etag}"`,
          'Last-Modified': entry.lastModified,
          'Content-Length': String(entry.bytes.length),
        });
        res.end(method === 'HEAD' ? undefined : entry.bytes);
        return;
      }

      if (method === 'PUT') {
        const existing = files.get(relPath);
        if (req.headers['if-none-match'] === '*' && existing) {
          res.writeHead(412, corsHeaders);
          res.end('Precondition Failed');
          return;
        }
        if (req.headers['if-match']) {
          const expected = stripEtag(req.headers['if-match']);
          if (!existing || existing.etag !== expected) {
            res.writeHead(412, corsHeaders);
            res.end('Precondition Failed');
            return;
          }
        }
        const parent = relPath.includes('/') ? relPath.slice(0, relPath.lastIndexOf('/')) : '';
        if (!dirs.has(parent)) {
          res.writeHead(409, corsHeaders);
          res.end('Conflict');
          return;
        }
        const etag = nextEtag();
        const lastModified = new Date(1_760_000_000_000 + etagSeq * 1000).toUTCString();
        files.set(relPath, {
          bytes: body,
          etag,
          lastModified,
          contentType: String(req.headers['content-type'] || 'application/octet-stream'),
        });
        res.writeHead(existing ? 204 : 201, {
          ...corsHeaders,
          ETag: `"${etag}"`,
          'Last-Modified': lastModified,
        });
        res.end();
        return;
      }

      if (method === 'DELETE') {
        const existing = files.get(relPath);
        if (!existing) {
          res.writeHead(404, corsHeaders);
          res.end('Not Found');
          return;
        }
        if (req.headers['if-match']) {
          const expected = stripEtag(req.headers['if-match']);
          if (existing.etag !== expected) {
            res.writeHead(412, corsHeaders);
            res.end('Precondition Failed');
            return;
          }
        }
        files.delete(relPath);
        res.writeHead(204, corsHeaders);
        res.end();
        return;
      }

      res.writeHead(405, corsHeaders);
      res.end();
    });
  });

  return { server: davServer, files, dirs, requests, putFile };
}

test('browser WebDAV sync keeps nested Polish folders and binary attachments, is idempotent on run 2, and propagates remote deletion', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  const fixture = createWebdavFixtureServer('/dav/Brulion');
  const pngBytes = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x01, 0xfe]);
  fixture.putFile('Projekty/Plan.md', '# Plan projektu\n- Zadanie z serwera\n');
  fixture.putFile(
    'Projekty/2026/Żółć i Łódź.md',
    '# Zażółć gęślą jaźń\n- Wielopoziomowy folder\n',
  );
  fixture.putFile('assets/schemat-łódź.png', pngBytes, 'image/png');

  await new Promise((resolveListen) => fixture.server.listen(0, '127.0.0.1', resolveListen));
  const davAddress = fixture.server.address();
  const davServerUrl = `http://127.0.0.1:${davAddress.port}/dav`;

  try {
    await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
    await waitForWasmAppBoot(page);

    const settingsDest = CORE_DESTINATIONS.find((d) => d.id === 'settings');
    await navigateViaChrome(page, isMobile, settingsDest);
    const settingsView = page.getByTestId('settings-view');
    const syncNav = settingsView.getByTestId('settings-nav-sync');
    if (await syncNav.isVisible()) {
      await syncNav.click();
    }
    const syncSection = settingsView.getByTestId('settings-sync-section');
    await expect(syncSection).toBeVisible();

    // Configure WebDAV pointing to our local fixture server and save.
    await syncSection.getByRole('tab', { name: 'WebDAV', exact: true }).click();
    await syncSection.getByTestId('sync-server-url-input').fill(davServerUrl);
    await syncSection.getByTestId('sync-remote-folder-input').fill('Brulion');
    await syncSection.getByTestId('sync-save-btn').click();

    const syncNowBtn = syncSection.getByRole('button', { name: 'Synchronizuj teraz' });
    await expect(syncNowBtn).toBeVisible();

    // Run #1: download nested Polish notes + binary attachment and upload starter vault notes.
    await syncNowBtn.click();
    await expect
      .poll(async () => {
        const tree = await page.evaluate(() =>
          JSON.parse(window.__BRULION_WASM__.rpc('tree.list', '{}')),
        );
        const ids = tree.folders.flatMap((f) => f.pages.map((p) => p.id));
        return ids.includes('Projekty/Plan.md') && ids.includes('Projekty/2026/Żółć i Łódź.md');
      })
      .toBe(true);

    const afterRun1 = await page.evaluate(() => {
      const tree = JSON.parse(window.__BRULION_WASM__.rpc('tree.list', '{}'));
      const ids = tree.folders.flatMap((f) => f.pages.map((p) => p.id)).sort();
      const attachments = JSON.parse(window.__BRULION_WASM__.rpc('attachments.list', '{}'));
      const attBytes = Array.from(window.__BRULION_WASM__.readVaultFile('assets/schemat-łódź.png') ?? []);
      return { ids, attachmentPaths: attachments.items.map((a) => a.path), attBytes };
    });

    expect(afterRun1.ids).toContain('Projekty/Plan.md');
    expect(afterRun1.ids).toContain('Projekty/2026/Żółć i Łódź.md');
    // Must never duplicate nested notes at vault root!
    expect(afterRun1.ids).not.toContain('Plan.md');
    expect(afterRun1.ids).not.toContain('Żółć i Łódź.md');
    // Binary attachment arrived byte-for-byte.
    expect(afterRun1.attachmentPaths).toContain('assets/schemat-łódź.png');
    expect(afterRun1.attBytes).toEqual(Array.from(pngBytes));
    // Starter notes were uploaded with If-None-Match: *.
    expect(fixture.files.has('Witaj w Brulionie.md')).toBe(true);
    const welcomePut = fixture.requests.find(
      (r) => r.method === 'PUT' && r.path === 'Witaj w Brulionie.md',
    );
    expect(welcomePut?.ifNoneMatch).toBe('*');

    // Run #2: consecutive run with no changes must transfer nothing and create zero duplicates.
    fixture.requests.length = 0;
    await syncNowBtn.click();
    await expect
      .poll(() => fixture.requests.some((r) => r.method === 'PROPFIND'))
      .toBe(true);
    await expect(syncNowBtn).toBeEnabled();
    // Wait briefly for the sync pass to finish settling.
    await expect
      .poll(() => page.locator('.b-toast').filter({ hasText: /aktualny|up to date/i }).count())
      .toBeGreaterThan(0);

    const run2Mutations = fixture.requests.filter((r) =>
      ['PUT', 'DELETE', 'GET'].includes(r.method),
    );
    expect(run2Mutations).toEqual([]);
    const idsAfterRun2 = await page.evaluate(() => {
      const tree = JSON.parse(window.__BRULION_WASM__.rpc('tree.list', '{}'));
      return tree.folders.flatMap((f) => f.pages.map((p) => p.id)).sort();
    });
    expect(idsAfterRun2).toEqual(afterRun1.ids);

    // Run #3: delete `Projekty/Plan.md` on the remote WebDAV server -> removed locally!
    fixture.files.delete('Projekty/Plan.md');
    fixture.requests.length = 0;
    await syncNowBtn.click();
    await expect
      .poll(async () => {
        const tree = await page.evaluate(() =>
          JSON.parse(window.__BRULION_WASM__.rpc('tree.list', '{}')),
        );
        const ids = tree.folders.flatMap((f) => f.pages.map((p) => p.id));
        return !ids.includes('Projekty/Plan.md');
      })
      .toBe(true);

    // Deleted note must not be re-uploaded; sibling nested note and attachment stay intact.
    expect(fixture.files.has('Projekty/Plan.md')).toBe(false);
    const idsAfterRun3 = await page.evaluate(() => {
      const tree = JSON.parse(window.__BRULION_WASM__.rpc('tree.list', '{}'));
      return tree.folders.flatMap((f) => f.pages.map((p) => p.id)).sort();
    });
    expect(idsAfterRun3).toContain('Projekty/2026/Żółć i Łódź.md');
    expect(idsAfterRun3).not.toContain('Projekty/Plan.md');

    // Verify the live UI reflects the synced nested Polish note and removed remote-deleted note.
    const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
    await navigateViaChrome(page, isMobile, allPagesDest);
    const allPagesView = page.getByTestId('all-pages-view');
    await expect(allPagesView).toContainText('Żółć i Łódź');
    await expect(allPagesView).not.toContainText('Projekty/Plan.md');

    errors.assertClean();
  } finally {
    await new Promise((resolveClose) => fixture.server.close(resolveClose));
  }
});

function readSiteBuildId(dir) {
  const html = readFileSync(join(dir, 'index.html'), 'utf8');
  const match = html.match(/<meta\s+name="brulion-build-id"\s+content="([^"]+)"/i);
  return match ? match[1].trim() : '';
}

function deriveAlternateBuildId(sourceId) {
  const chars = Array.from(sourceId);
  const flipCount = Math.min(6, chars.length);
  for (let i = chars.length - flipCount; i < chars.length; i += 1) {
    const ch = chars[i];
    if (ch >= '0' && ch <= '9') {
      chars[i] = ch === '0' ? '1' : '0';
    } else if (ch >= 'a' && ch <= 'z') {
      chars[i] = ch === 'a' ? 'b' : 'a';
    } else if (ch >= 'A' && ch <= 'Z') {
      chars[i] = ch === 'A' ? 'B' : 'A';
    }
  }
  const alt = chars.join('');
  if (alt === sourceId) {
    throw new Error(`Failed to derive a distinct same-length build id from "${sourceId}"`);
  }
  return alt;
}

function replaceExactBytes(buffer, needleStr, replacementStr) {
  const needle = Buffer.from(needleStr, 'utf8');
  const replacement = Buffer.from(replacementStr, 'utf8');
  if (needle.length !== replacement.length) {
    throw new Error(
      `Exact-length byte replacement requires equal lengths (${needle.length} vs ${replacement.length})`,
    );
  }
  const copy = Buffer.from(buffer);
  let offset = 0;
  let count = 0;
  while (offset <= copy.length - needle.length) {
    const idx = copy.indexOf(needle, offset);
    if (idx === -1) break;
    replacement.copy(copy, idx);
    count += 1;
    offset = idx + needle.length;
  }
  return { buffer: copy, count };
}

function cloneSiteWithBuildId(srcDir, destDir, sourceBuildId, targetBuildId) {
  cpSync(srcDir, destDir, { recursive: true });

  const replaceTextFile = (filePath) => {
    if (!existsSync(filePath)) return false;
    const raw = readFileSync(filePath, 'utf8');
    if (raw.includes(sourceBuildId)) {
      writeFileSync(filePath, raw.replaceAll(sourceBuildId, targetBuildId), 'utf8');
      return true;
    }
    return false;
  };

  replaceTextFile(join(destDir, 'index.html'));
  replaceTextFile(join(destDir, '404.html'));
  replaceTextFile(join(destDir, 'sw.js'));
  replaceTextFile(join(destDir, 'wasm', 'brulion_wasm.js'));

  const assetsDir = join(destDir, 'assets');
  const jsFiles = readdirSync(assetsDir).filter((name) => name.endsWith('.js'));
  const renames = new Map();
  // Vite/Rollup base64url chunk hashes may contain or end with `-` (e.g. `index-BwX4Y9s-.js`).
  // Appending `-buildA00` before `.js` guarantees a distinct, 1-to-1 Build A filename for every chunk.
  const buildAChunkName = (name) => {
    const renamed = name.replace(/\.js$/, '-buildA00.js');
    if (renamed === name) {
      throw new Error(`Expected .js asset name to produce a distinct Build A name: "${name}"`);
    }
    return renamed;
  };

  for (const name of jsFiles) {
    const full = join(assetsDir, name);
    const modified = replaceTextFile(full);
    if (modified) {
      renames.set(name, buildAChunkName(name));
    }
  }

  // Keep Vite's content-addressing invariant: any chunk whose contents change (including chunks
  // importing a renamed chunk) gets its own Build A filename hash, so Build A's SW cache never
  // serves a mutated chunk under Build B's filename.
  let expanded = true;
  while (expanded) {
    expanded = false;
    for (const name of jsFiles) {
      if (renames.has(name)) continue;
      const src = readFileSync(join(assetsDir, name), 'utf8');
      for (const oldName of renames.keys()) {
        if (src.includes(oldName)) {
          renames.set(name, buildAChunkName(name));
          expanded = true;
          break;
        }
      }
    }
  }

  for (const [oldName, newName] of renames) {
    if (oldName !== newName) {
      renameSync(join(assetsDir, oldName), join(assetsDir, newName));
    }
  }

  const orderedRenames = [...renames.entries()].sort((a, b) => b[0].length - a[0].length);
  const applyRenames = (filePath) => {
    if (!existsSync(filePath)) return;
    let src = readFileSync(filePath, 'utf8');
    let changed = false;
    for (const [oldName, newName] of orderedRenames) {
      if (oldName !== newName && src.includes(oldName)) {
        src = src.replaceAll(oldName, newName);
        changed = true;
      }
    }
    if (changed) {
      writeFileSync(filePath, src, 'utf8');
    }
  };

  applyRenames(join(destDir, 'index.html'));
  applyRenames(join(destDir, '404.html'));
  applyRenames(join(destDir, 'sw.js'));
  for (const name of readdirSync(assetsDir)) {
    if (name.endsWith('.js')) {
      applyRenames(join(assetsDir, name));
    }
  }

  const wasmBinPath = join(destDir, 'wasm', 'brulion_wasm_bg.wasm');
  const { buffer: patchedWasm, count } = replaceExactBytes(
    readFileSync(wasmBinPath),
    sourceBuildId,
    targetBuildId,
  );
  if (count < 1) {
    throw new Error(
      `Expected build id "${sourceBuildId}" to be embedded inside ${wasmBinPath} (found 0 occurrences)`,
    );
  }
  writeFileSync(wasmBinPath, patchedWasm);
}

function createSwappableStaticSiteServer(initialRootDir, options = {}) {
  let currentRoot = resolve(initialRootDir);
  const requests = [];

  const srv = http.createServer((req, res) => {
    const method = req.method || 'GET';
    if (method !== 'GET' && method !== 'HEAD') {
      res.writeHead(405, { 'Content-Type': 'text/plain; charset=utf-8', Connection: 'close' });
      res.end('Method Not Allowed');
      return;
    }

    const parsed = new URL(req.url || '/', 'http://127.0.0.1');
    let pathname;
    try {
      pathname = decodeURIComponent(parsed.pathname);
    } catch {
      res.writeHead(400, { 'Content-Type': 'text/plain; charset=utf-8', Connection: 'close' });
      res.end('Bad Request');
      return;
    }

    requests.push({
      pathname,
      search: parsed.search,
      url: req.url || '/',
      isNavigate:
        req.headers['sec-fetch-mode'] === 'navigate' ||
        req.headers['sec-fetch-dest'] === 'document',
    });

    const override = options.resolveOverride?.(pathname, parsed.searchParams, req) ?? null;
    const rootForReq = override?.rootDir ? resolve(override.rootDir) : currentRoot;
    const indexHtmlPath = join(rootForReq, 'index.html');

    let filePath = normalize(join(rootForReq, pathname));
    if (!filePath.startsWith(rootForReq + sep) && filePath !== rootForReq) {
      res.writeHead(403, { 'Content-Type': 'text/plain; charset=utf-8', Connection: 'close' });
      res.end('Forbidden');
      return;
    }

    let servedPath = null;
    if (existsSync(filePath)) {
      const st = statSync(filePath);
      if (st.isDirectory()) {
        const dirIndex = join(filePath, 'index.html');
        if (existsSync(dirIndex) && statSync(dirIndex).isFile()) {
          servedPath = dirIndex;
        }
      } else if (st.isFile()) {
        servedPath = filePath;
      }
    }

    if (!servedPath) {
      if (pathname === '/favicon.ico') {
        res.writeHead(204, { Connection: 'close' });
        res.end();
        return;
      }
      if (!extname(pathname)) {
        servedPath = indexHtmlPath;
      } else {
        res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8', Connection: 'close' });
        res.end('Not Found');
        return;
      }
    }

    try {
      const data = readFileSync(servedPath);
      const contentType = MIME_TYPES[extname(servedPath).toLowerCase()] || 'application/octet-stream';
      res.writeHead(200, {
        'Content-Type': contentType,
        'Content-Length': data.byteLength,
        'Cache-Control': 'no-store',
        Connection: 'close',
      });
      if (method === 'HEAD') {
        res.end();
      } else {
        res.end(data);
      }
    } catch {
      res.writeHead(500, { 'Content-Type': 'text/plain; charset=utf-8', Connection: 'close' });
      res.end('Internal Server Error');
    }
  });

  return {
    server: srv,
    requests,
    setRootDir(nextDir) {
      currentRoot = resolve(nextDir);
    },
  };
}

test('PWA upgrade: swapping Build A to Build B serves matching WASM on first reload and offline reload still boots', async ({
  page,
}) => {
  const buildIdB = readSiteBuildId(siteDir);
  expect(
    buildIdB.length,
    'Expected dist-wasm-web/site/index.html to carry a non-empty <meta name="brulion-build-id">',
  ).toBeGreaterThan(0);

  const buildIdA = deriveAlternateBuildId(buildIdB);
  const workDir = mkdtempSync(join(tmpdir(), 'brulion-pwa-swap-'));
  const siteA = join(workDir, 'site-a');
  cloneSiteWithBuildId(siteDir, siteA, buildIdB, buildIdA);

  const swappable = createSwappableStaticSiteServer(siteA);
  await new Promise((ok) => swappable.server.listen(0, '127.0.0.1', ok));
  const { port } = swappable.server.address();
  const swapBaseUrl = `http://127.0.0.1:${port}`;

  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(err?.stack || String(err)));

  try {
    // 1. Load Build A and wait until its Service Worker activates and controls the page.
    await page.goto(`${swapBaseUrl}/`, { waitUntil: 'domcontentloaded' });
    await waitForWasmAppBoot(page);

    await expect
      .poll(
        async () =>
          page.evaluate(async () => {
            if (!('serviceWorker' in navigator)) return null;
            const reg = await navigator.serviceWorker.ready;
            const keys = await caches.keys();
            return {
              controlled: Boolean(navigator.serviceWorker.controller),
              active: Boolean(reg.active),
              caches: keys,
            };
          }),
        { timeout: 15_000 },
      )
      .toEqual(
        expect.objectContaining({
          controlled: true,
          active: true,
          caches: expect.arrayContaining([`brulion-pwa-v${buildIdA}`]),
        }),
      );

    const buildInfoA = await page.evaluate(() => ({
      handshake: window.__BRULION_BUILD__,
      bridgeBuildId: window.__BRULION_WASM__?.buildId ?? null,
      status: JSON.parse(window.__BRULION_WASM__.rpc('vault.status', '{}')),
    }));
    expect(buildInfoA.handshake).toEqual(
      expect.objectContaining({
        frontendBuildId: buildIdA,
        wasmBuildId: buildIdA,
        matched: true,
      }),
    );
    expect(buildInfoA.bridgeBuildId).toBe(buildIdA);
    expect(buildInfoA.status.open).toBe(true);

    // 2. Swap the served directory from Build A to Build B and reload ONCE.
    swappable.setRootDir(siteDir);
    await page.reload({ waitUntil: 'domcontentloaded' });
    await waitForWasmAppBoot(page);

    const buildInfoB = await page.evaluate(() => ({
      handshake: window.__BRULION_BUILD__,
      bridgeBuildId: window.__BRULION_WASM__?.buildId ?? null,
      datasetFrontend: document.documentElement.dataset.brulionFrontendBuildId ?? null,
      datasetWasm: document.documentElement.dataset.brulionWasmBuildId ?? null,
      status: JSON.parse(window.__BRULION_WASM__.rpc('vault.status', '{}')),
      bootstrap: JSON.parse(window.__BRULION_WASM__.rpc('app.bootstrap', '{}')),
    }));

    expect(buildInfoB.handshake).toEqual(
      expect.objectContaining({
        frontendBuildId: buildIdB,
        wasmBuildId: buildIdB,
        matched: true,
      }),
    );
    expect(buildInfoB.bridgeBuildId).toBe(buildIdB);
    expect(buildInfoB.datasetFrontend).toBe(buildIdB);
    expect(buildInfoB.datasetWasm).toBe(buildIdB);
    expect(buildInfoB.status.open).toBe(true);
    expect(buildInfoB.status.pageCount).toBeGreaterThan(0);
    expect(buildInfoB.bootstrap.platform).toBe('web');

    // Wait until Build B's versioned WASM is present in Cache Storage so offline reload is deterministic.
    await expect
      .poll(
        async () =>
          page.evaluate(async (id) => {
            const match = await caches.match(`./wasm/brulion_wasm_bg.wasm?v=${encodeURIComponent(id)}`);
            return Boolean(match);
          }, buildIdB),
        { timeout: 15_000 },
      )
      .toBe(true);

    // 3. Go offline and reload: app must still boot cleanly from cache with matching Build B ids & working RPC.
    await page.context().setOffline(true);
    await page.reload({ waitUntil: 'domcontentloaded' });
    await waitForWasmAppBoot(page);

    const offlineInfo = await page.evaluate(() => ({
      onLine: navigator.onLine,
      handshake: window.__BRULION_BUILD__,
      bridgeBuildId: window.__BRULION_WASM__?.buildId ?? null,
      status: JSON.parse(window.__BRULION_WASM__.rpc('vault.status', '{}')),
    }));
    expect(offlineInfo.onLine).toBe(false);
    expect(offlineInfo.handshake).toEqual(
      expect.objectContaining({
        frontendBuildId: buildIdB,
        wasmBuildId: buildIdB,
        matched: true,
      }),
    );
    expect(offlineInfo.bridgeBuildId).toBe(buildIdB);
    expect(offlineInfo.status.open).toBe(true);

    // 4. Go back online, activate Build B's waiting Service Worker so Build A's cache is pruned,
    //    then go offline again and verify Build B's own precache still boots cleanly.
    await page.context().setOffline(false);
    await page.evaluate(async () => {
      const reg = await navigator.serviceWorker.getRegistration();
      if (!reg) return;
      await reg.update().catch(() => {});
      const target = reg.waiting || reg.installing;
      if (target && target.state !== 'installed' && target.state !== 'activated') {
        await new Promise((done) => {
          const onChange = () => {
            if (target.state === 'installed' || target.state === 'activated' || target.state === 'redundant') {
              target.removeEventListener('statechange', onChange);
              done();
            }
          };
          target.addEventListener('statechange', onChange);
        });
      }
      if (reg.waiting) {
        const changed = new Promise((done) =>
          navigator.serviceWorker.addEventListener('controllerchange', () => done(), { once: true }),
        );
        reg.waiting.postMessage({ type: 'SKIP_WAITING' });
        await changed;
      }
    });

    await expect
      .poll(async () => page.evaluate(() => caches.keys()), { timeout: 15_000 })
      .toEqual([`brulion-pwa-v${buildIdB}`]);

    await page.context().setOffline(true);
    await page.reload({ waitUntil: 'domcontentloaded' });
    await waitForWasmAppBoot(page);

    const postPruneOfflineInfo = await page.evaluate(() => ({
      onLine: navigator.onLine,
      handshake: window.__BRULION_BUILD__,
      bridgeBuildId: window.__BRULION_WASM__?.buildId ?? null,
      status: JSON.parse(window.__BRULION_WASM__.rpc('vault.status', '{}')),
    }));
    expect(postPruneOfflineInfo.onLine).toBe(false);
    expect(postPruneOfflineInfo.handshake).toEqual(
      expect.objectContaining({
        frontendBuildId: buildIdB,
        wasmBuildId: buildIdB,
        matched: true,
      }),
    );
    expect(postPruneOfflineInfo.bridgeBuildId).toBe(buildIdB);
    expect(postPruneOfflineInfo.status.open).toBe(true);
    expect(pageErrors).toEqual([]);
  } finally {
    await page.context().setOffline(false).catch(() => {});
    await new Promise((ok) => swappable.server.close(ok));
    rmSync(workDir, { recursive: true, force: true });
  }
});

test('PWA mismatch handshake: stale WASM recovers via fresh fetch and one-shot reload never loops', async ({
  browser,
}, testInfo) => {
  const buildIdB = readSiteBuildId(siteDir);
  expect(buildIdB.length).toBeGreaterThan(0);

  const buildIdA = deriveAlternateBuildId(buildIdB);
  const workDir = mkdtempSync(join(tmpdir(), 'brulion-pwa-mismatch-'));
  const siteA = join(workDir, 'site-a');
  cloneSiteWithBuildId(siteDir, siteA, buildIdB, buildIdA);

  // Part A: stale WASM on initial ?v=B request, fresh WASM on ?v=B&fresh=... -> recovers without reload.
  const freshServer = createSwappableStaticSiteServer(siteDir, {
    resolveOverride(pathname, searchParams) {
      if (pathname.startsWith('/wasm/') && !searchParams.has('fresh')) {
        return { rootDir: siteA };
      }
      return null;
    },
  });
  await new Promise((ok) => freshServer.server.listen(0, '127.0.0.1', ok));
  const freshUrl = `http://127.0.0.1:${freshServer.server.address().port}`;

  // Part B: stubborn stale WASM on ALL requests -> activates waiting SW and reloads at most ONCE (no loop).
  const stuckServer = createSwappableStaticSiteServer(siteDir, {
    resolveOverride(pathname) {
      if (pathname.startsWith('/wasm/')) {
        return { rootDir: siteA };
      }
      return null;
    },
  });
  await new Promise((ok) => stuckServer.server.listen(0, '127.0.0.1', ok));
  const stuckUrl = `http://127.0.0.1:${stuckServer.server.address().port}`;

  const contextOpts = testInfo.project.use;
  const ctxA = await browser.newContext(contextOpts);
  const ctxB = await browser.newContext(contextOpts);

  try {
    // Part A check
    const pageA = await ctxA.newPage();
    const errorsA = attachErrorCollectors(pageA);
    await pageA.goto(`${freshUrl}/`, { waitUntil: 'domcontentloaded' });
    await waitForWasmAppBoot(pageA);

    const recovered = await pageA.evaluate(() => ({
      handshake: window.__BRULION_BUILD__,
      bridgeBuildId: window.__BRULION_WASM__?.buildId ?? null,
      status: JSON.parse(window.__BRULION_WASM__.rpc('vault.status', '{}')),
    }));
    expect(recovered.handshake).toEqual({
      frontendBuildId: buildIdB,
      wasmBuildId: buildIdB,
      matched: true,
      status: 'recovered_fresh',
    });
    expect(recovered.bridgeBuildId).toBe(buildIdB);
    expect(recovered.status.open).toBe(true);
    expect(
      freshServer.requests.some((r) => r.pathname === '/wasm/brulion_wasm.js' && r.search.includes('fresh=')),
    ).toBe(true);
    expect(freshServer.requests.filter((r) => r.pathname === '/' && r.isNavigate)).toHaveLength(1);
    errorsA.assertClean();

    // Part B check: must reload at most once and stop with boot-error (no infinite reload loop)
    const pageB = await ctxB.newPage();
    await pageB.goto(`${stuckUrl}/`, { waitUntil: 'domcontentloaded' });
    await expect(pageB.getByTestId('boot-error')).toBeVisible({ timeout: 20_000 });
    await pageB.waitForTimeout(500);

    const docNavigations = stuckServer.requests.filter((r) => r.pathname === '/' && r.isNavigate);
    expect(docNavigations.length).toBe(2);
    const guardVal = await pageB.evaluate(() => sessionStorage.getItem('brulion:wasm-build-reload'));
    expect(guardVal).toBe(buildIdB);
    await expect(pageB.getByTestId('boot-error')).toContainText(/mismatch/i);
  } finally {
    await ctxA.close().catch(() => {});
    await ctxB.close().catch(() => {});
    await new Promise((ok) => freshServer.server.close(ok));
    await new Promise((ok) => stuckServer.server.close(ok));
    rmSync(workDir, { recursive: true, force: true });
  }
});
