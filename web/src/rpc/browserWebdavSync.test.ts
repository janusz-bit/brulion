import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport } from './index';
import {
  browserRunWebdavSync,
  browserTestSyncConnection,
  getBrowserSyncConfig,
  saveBrowserSyncConfig,
} from './browserParity';
import { registerActiveBrowserClient } from './browserClient';
import {
  syncCancel,
  syncGetPendingDeletions,
  syncResolveDeletionGuard,
} from './nativeBridge';
import type { WasmBridge } from './transports/wasm';

interface FakeDavFile {
  bytes: Uint8Array;
  etag: string;
  lastModified: string;
  contentType: string;
}

interface RecordedRequest {
  method: string;
  path: string;
  headers: Record<string, string>;
}

interface FakeWebdavOptions {
  basePath?: string;
  failPropfindPaths?: Set<string>;
  infiniteDirPrefix?: string;
  omitEtagOnPut?: boolean;
  onBeforePut?: (
    relPath: string,
    headers: Record<string, string>,
    server: FakeWebdavServer,
  ) => void;
  onBeforeDelete?: (
    relPath: string,
    headers: Record<string, string>,
    server: FakeWebdavServer,
  ) => void;
  onBeforeGet?: (relPath: string, server: FakeWebdavServer) => void;
}

class FakeWebdavServer {
  readonly basePath: string;
  readonly files = new Map<string, FakeDavFile>();
  readonly dirs = new Set<string>(['']);
  readonly requests: RecordedRequest[] = [];
  private etagCounter = 1;
  private failPropfindPaths: Set<string>;
  private infiniteDirPrefix?: string;
  private omitEtagOnPut: boolean;
  private onBeforePut?: FakeWebdavOptions['onBeforePut'];
  private onBeforeDelete?: FakeWebdavOptions['onBeforeDelete'];
  private onBeforeGet?: FakeWebdavOptions['onBeforeGet'];

  constructor(options: FakeWebdavOptions = {}) {
    this.basePath = (options.basePath ?? '/dav/Vault').replace(/\/+$/, '');
    this.failPropfindPaths = options.failPropfindPaths ?? new Set();
    this.infiniteDirPrefix = options.infiniteDirPrefix;
    this.omitEtagOnPut = Boolean(options.omitEtagOnPut);
    this.onBeforePut = options.onBeforePut;
    this.onBeforeDelete = options.onBeforeDelete;
    this.onBeforeGet = options.onBeforeGet;
  }

  private nextEtag(): string {
    const id = `etag-${this.etagCounter}`;
    this.etagCounter += 1;
    return id;
  }

  private ensureParentDirs(relPath: string): void {
    const parts = relPath.split('/').filter(Boolean);
    let acc = '';
    for (let i = 0; i < parts.length - 1; i += 1) {
      acc = acc ? `${acc}/${parts[i]!}` : parts[i]!;
      this.dirs.add(acc);
    }
  }

  putText(relPath: string, text: string): string {
    return this.putBytes(relPath, new TextEncoder().encode(text), 'text/markdown; charset=utf-8');
  }

  putBytes(relPath: string, bytes: Uint8Array, contentType = 'application/octet-stream'): string {
    const clean = relPath.replace(/^\/+|\/+$/g, '');
    this.ensureParentDirs(clean);
    const etag = this.nextEtag();
    this.files.set(clean, {
      bytes: new Uint8Array(bytes),
      etag,
      lastModified: new Date(1_760_000_000_000 + this.etagCounter * 1000).toUTCString(),
      contentType,
    });
    return etag;
  }

  getText(relPath: string): string | undefined {
    const entry = this.files.get(relPath.replace(/^\/+|\/+$/g, ''));
    return entry ? new TextDecoder().decode(entry.bytes) : undefined;
  }

  getBytes(relPath: string): Uint8Array | undefined {
    const entry = this.files.get(relPath.replace(/^\/+|\/+$/g, ''));
    return entry ? new Uint8Array(entry.bytes) : undefined;
  }

  deleteFile(relPath: string): boolean {
    return this.files.delete(relPath.replace(/^\/+|\/+$/g, ''));
  }

  clearRequests(): void {
    this.requests.length = 0;
  }

  private normalizeHeaderMap(headers?: HeadersInit): Record<string, string> {
    const out: Record<string, string> = {};
    if (!headers) return out;
    if (headers instanceof Headers) {
      headers.forEach((v, k) => {
        out[k.toLowerCase()] = v;
      });
      return out;
    }
    if (Array.isArray(headers)) {
      for (const [k, v] of headers) {
        out[k.toLowerCase()] = v;
      }
      return out;
    }
    for (const [k, v] of Object.entries(headers)) {
      if (typeof v === 'string') {
        out[k.toLowerCase()] = v;
      }
    }
    return out;
  }

  private decodeRelPath(urlStr: string): string | null {
    const parsed = new URL(urlStr);
    const decoded = parsed.pathname
      .split('/')
      .map((seg) => decodeURIComponent(seg))
      .join('/')
      .replace(/\/+$/, '');
    if (decoded === this.basePath) return '';
    if (decoded.startsWith(`${this.basePath}/`)) {
      return decoded.slice(this.basePath.length + 1);
    }
    return null;
  }

  private encodeHref(relPath: string, isDir: boolean): string {
    const base = this.basePath;
    if (!relPath) return `${base}/`;
    const encoded = relPath
      .split('/')
      .filter(Boolean)
      .map((seg) => encodeURIComponent(seg))
      .join('/');
    return isDir ? `${base}/${encoded}/` : `${base}/${encoded}`;
  }

  private escapeXml(s: string): string {
    return s
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  private stripEtagQuotes(raw: string): string {
    return raw
      .trim()
      .replace(/^W\//i, '')
      .replace(/^"(.*)"$/, '$1');
  }

  readonly fetch: typeof fetch = async (input, init) => {
    const urlStr = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
    const method = (init?.method ?? 'GET').toUpperCase();
    const headers = this.normalizeHeaderMap(init?.headers);
    const relPath = this.decodeRelPath(urlStr);
    if (relPath === null) {
      return new Response('Not Found', { status: 404 });
    }
    this.requests.push({ method, path: relPath, headers });

    if (method === 'PROPFIND') {
      if (this.failPropfindPaths.has(relPath)) {
        return new Response('Internal Server Error', { status: 500 });
      }
      if (this.infiniteDirPrefix && (relPath === '' || relPath.startsWith(this.infiniteDirPrefix))) {
        const nextChild = relPath === '' ? `${this.infiniteDirPrefix}/d1` : `${relPath}/sub`;
        const xml =
          `<?xml version="1.0" encoding="utf-8"?>` +
          `<d:multistatus xmlns:d="DAV:">` +
          `<d:response><d:href>${this.escapeXml(this.encodeHref(relPath, true))}</d:href>` +
          `<d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>` +
          `<d:response><d:href>${this.escapeXml(this.encodeHref(nextChild, true))}</d:href>` +
          `<d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>` +
          `</d:multistatus>`;
        return new Response(xml, {
          status: 207,
          headers: { 'Content-Type': 'application/xml; charset=utf-8' },
        });
      }

      if (!this.dirs.has(relPath)) {
        return new Response('Not Found', { status: 404 });
      }

      const depth = headers['depth'] ?? '1';
      const blocks: string[] = [];
      blocks.push(
        `<d:response>` +
          `<d:href>${this.escapeXml(this.encodeHref(relPath, true))}</d:href>` +
          `<d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop>` +
          `<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`,
      );

      if (depth !== '0') {
        const prefix = relPath ? `${relPath}/` : '';
        for (const dir of this.dirs) {
          if (!dir || dir === relPath) continue;
          if (!dir.startsWith(prefix)) continue;
          const tail = dir.slice(prefix.length);
          if (tail.includes('/')) continue;
          blocks.push(
            `<d:response>` +
              `<d:href>${this.escapeXml(this.encodeHref(dir, true))}</d:href>` +
              `<d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop>` +
              `<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`,
          );
        }
        for (const [filePath, file] of this.files) {
          if (!filePath.startsWith(prefix)) continue;
          const tail = filePath.slice(prefix.length);
          if (tail.includes('/')) continue;
          blocks.push(
            `<d:response>` +
              `<d:href>${this.escapeXml(this.encodeHref(filePath, false))}</d:href>` +
              `<d:propstat><d:prop>` +
              `<d:resourcetype/>` +
              `<d:getetag>&quot;${this.escapeXml(file.etag)}&quot;</d:getetag>` +
              `<d:getlastmodified>${this.escapeXml(file.lastModified)}</d:getlastmodified>` +
              `<d:getcontentlength>${file.bytes.byteLength}</d:getcontentlength>` +
              `</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`,
          );
        }
      }

      return new Response(
        `<?xml version="1.0" encoding="utf-8"?><d:multistatus xmlns:d="DAV:">${blocks.join('')}</d:multistatus>`,
        { status: 207, headers: { 'Content-Type': 'application/xml; charset=utf-8' } },
      );
    }

    if (method === 'MKCOL') {
      if (this.dirs.has(relPath)) {
        return new Response('Method Not Allowed', { status: 405 });
      }
      const parent = relPath.includes('/') ? relPath.slice(0, relPath.lastIndexOf('/')) : '';
      if (!this.dirs.has(parent)) {
        return new Response('Conflict', { status: 409 });
      }
      this.dirs.add(relPath);
      return new Response('', { status: 201 });
    }

    if (method === 'GET' || method === 'HEAD') {
      if (method === 'GET') {
        this.onBeforeGet?.(relPath, this);
      }
      const entry = this.files.get(relPath);
      if (!entry) {
        return new Response('Not Found', { status: 404 });
      }
      return new Response(method === 'HEAD' ? null : new Uint8Array(entry.bytes), {
        status: 200,
        headers: {
          'Content-Type': entry.contentType,
          ETag: `"${entry.etag}"`,
          'Last-Modified': entry.lastModified,
          'Content-Length': String(entry.bytes.byteLength),
        },
      });
    }

    if (method === 'PUT') {
      this.onBeforePut?.(relPath, headers, this);
      const existing = this.files.get(relPath);
      if (headers['if-none-match'] === '*' && existing) {
        return new Response('Precondition Failed', { status: 412 });
      }
      if (headers['if-match']) {
        const expected = this.stripEtagQuotes(headers['if-match']);
        if (!existing || existing.etag !== expected) {
          return new Response('Precondition Failed', { status: 412 });
        }
      }
      const parent = relPath.includes('/') ? relPath.slice(0, relPath.lastIndexOf('/')) : '';
      if (!this.dirs.has(parent)) {
        return new Response('Conflict', { status: 409 });
      }
      let bytes: Uint8Array;
      if (typeof init?.body === 'string') {
        bytes = new TextEncoder().encode(init.body);
      } else if (init?.body instanceof Uint8Array) {
        bytes = new Uint8Array(init.body);
      } else if (init?.body instanceof ArrayBuffer) {
        bytes = new Uint8Array(init.body);
      } else {
        bytes = new Uint8Array();
      }
      const etag = this.nextEtag();
      const lastModified = new Date(1_760_000_000_000 + this.etagCounter * 1000).toUTCString();
      this.files.set(relPath, {
        bytes,
        etag,
        lastModified,
        contentType: headers['content-type'] ?? 'application/octet-stream',
      });
      const putResHeaders: Record<string, string> = {
        'Last-Modified': lastModified,
      };
      if (!this.omitEtagOnPut) {
        putResHeaders.ETag = `"${etag}"`;
      }
      return new Response(null, {
        status: existing ? 204 : 201,
        headers: putResHeaders,
      });
    }

    if (method === 'DELETE') {
      this.onBeforeDelete?.(relPath, headers, this);
      const existing = this.files.get(relPath);
      if (!existing) {
        return new Response('Not Found', { status: 404 });
      }
      if (headers['if-match']) {
        const expected = this.stripEtagQuotes(headers['if-match']);
        if (existing.etag !== expected) {
          return new Response('Precondition Failed', { status: 412 });
        }
      }
      this.files.delete(relPath);
      return new Response(null, { status: 204 });
    }

    return new Response('Method Not Allowed', { status: 405 });
  };
}

function configureWebdav(remoteFolder = 'Vault', e2eEnabled = false): void {
  saveBrowserSyncConfig({
    provider: 'webdav',
    serverUrl: 'https://dav.example.test/dav',
    remoteFolder,
    username: 'jan',
    password: 'secret',
    localFolder: '',
    e2eEnabled,
    syncIntervalMinutes: 0,
  });
}

async function listPagesByPath(client: BrulionClient): Promise<Map<string, { id: string; folderId: string; title: string }>> {
  const tree = await client.call('tree.list', {});
  const out = new Map<string, { id: string; folderId: string; title: string }>();
  for (const folder of tree.folders) {
    for (const p of folder.pages) {
      let relPath: string;
      if (p.id.endsWith('.md')) {
        relPath = p.id;
      } else if (folder.id === 'folder-notes' || folder.id === 'pages' || folder.id === 'root') {
        relPath = `${p.title}.md`;
      } else if (folder.id === 'folder-projects') {
        relPath = `Projekty/${p.title}.md`;
      } else if (folder.id === 'folder-journals') {
        relPath = `journals/${p.title}.md`;
      } else if (folder.id === 'folder-templates') {
        relPath = `templates/${p.title}.md`;
      } else {
        relPath = `${folder.id}/${p.title}.md`;
      }
      out.set(relPath, { id: p.id, folderId: folder.id, title: p.title });
    }
  }
  return out;
}

function createInMemoryWasmVaultBridge(
  initialFiles: Record<string, string | Uint8Array>,
): {
  bridge: WasmBridge;
  files: Map<string, Uint8Array>;
  reloadCount: () => number;
} {
  const files = new Map<string, Uint8Array>();
  for (const [k, v] of Object.entries(initialFiles)) {
    files.set(k, typeof v === 'string' ? new TextEncoder().encode(v) : new Uint8Array(v));
  }
  let reloads = 0;

  const bridge: WasmBridge = {
    rpc: (method) => {
      if (method === 'vault.status') {
        return JSON.stringify({ open: true, path: '/brulion-web', name: 'Brulion' });
      }
      return JSON.stringify({});
    },
    subscribe: () => () => {},
    listVaultFiles: () =>
      JSON.stringify(
        Array.from(files.entries())
          .sort(([a], [b]) => a.localeCompare(b))
          .map(([path, bytes]) => ({ path, size: bytes.byteLength, mtime: 1_760_000_000_000 })),
      ),
    readVaultFile: (relPath: string) => {
      const hit = files.get(relPath);
      return hit ? new Uint8Array(hit) : null;
    },
    writeVaultFile: (relPath: string, bytes: Uint8Array) => {
      files.set(relPath, new Uint8Array(bytes));
    },
    deleteVaultFile: (relPath: string) => files.delete(relPath),
    reloadVault: () => {
      reloads += 1;
    },
  };

  return { bridge, files, reloadCount: () => reloads };
}

describe('Browser WebDAV sync engine', () => {
  beforeEach(() => {
    window.localStorage.clear();
    window.sessionStorage.clear();
    delete window.__BRULION_WASM__;
  });

  afterEach(() => {
    delete window.__BRULION_WASM__;
    vi.restoreAllMocks();
  });

  it('preserves exact nested folders, journals, and Polish diacritics across two idempotent runs', async () => {
    const server = new FakeWebdavServer();
    server.putText('Projekty/Plan.md', '# Plan\n- Zrobić zakupy\n');
    server.putText('Projekty/2026/Q4/Żółć i Łódź.md', '# Zażółć gęślą jaźń\n- Końcówka roku\n');
    server.putText('journals/2026_12_14.md', '- Dzisiejszy wpis w dzienniku ąćęłńóśźż\n');
    server.putText('Notatka ze spacją ąćęłńóśźż.md', '# Notatka główna\n');

    vi.stubGlobal('fetch', server.fetch);
    configureWebdav();
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    registerActiveBrowserClient(client);

    const run1 = await browserRunWebdavSync(client);
    expect(run1.ok).toBe(true);
    expect(run1.downloaded).toBe(4);
    expect(run1.conflicts).toBe(0);

    const localMap = await listPagesByPath(client);
    expect(localMap.has('Projekty/Plan.md')).toBe(true);
    expect(localMap.has('Projekty/2026/Q4/Żółć i Łódź.md')).toBe(true);
    expect(localMap.has('journals/2026_12_14.md')).toBe(true);
    expect(localMap.has('Notatka ze spacją ąćęłńóśźż.md')).toBe(true);
    // Must NOT land duplicates at vault root
    expect(localMap.has('Plan.md')).toBe(false);
    expect(localMap.has('Żółć i Łódź.md')).toBe(false);
    expect(localMap.has('2026_12_14.md')).toBe(false);

    // Second consecutive run with no changes must transfer nothing
    server.clearRequests();
    const run2 = await browserRunWebdavSync(client);
    expect(run2.ok).toBe(true);
    expect(run2.uploaded).toBe(0);
    expect(run2.downloaded).toBe(0);
    expect(run2.deleted).toBe(0);
    expect(run2.merged).toBe(0);
    expect(run2.conflicts).toBe(0);
    expect(server.requests.filter((r) => r.method === 'PUT' || r.method === 'DELETE' || r.method === 'GET')).toEqual([]);
    // Must NOT upload bogus root copies to server
    expect(server.files.has('Plan.md')).toBe(false);
    expect(server.files.has('Żółć i Łódź.md')).toBe(false);
  });

  it('lists more than 64 directories completely without silent truncation or clobbering', async () => {
    const server = new FakeWebdavServer();
    for (let i = 1; i <= 75; i += 1) {
      const dir = `Dir_${String(i).padStart(3, '0')}`;
      server.putText(`${dir}/Note_${i}.md`, `# Remote note ${i}\n- Server v2\n`);
    }

    vi.stubGlobal('fetch', server.fetch);
    configureWebdav();
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    registerActiveBrowserClient(client);

    // Create an older local copy at Dir_075/Note_75.md (beyond the old MAX_DIRS = 64 cap)
    await client.call('folder.create', { name: 'Dir_075' });
    const created = await client.call('page.create', { title: 'Note_75', folderId: 'Dir_075' });
    await client.call('page.write', { pageId: created.id, content: '# Local note 75\n- Stale local\n' });

    const run1 = await browserRunWebdavSync(client);
    expect(run1.ok).toBe(true);
    // All 74 other remote notes must be downloaded (not stopped at 64 dirs!)
    expect(run1.downloaded).toBe(74);
    // Dir_075/Note_75.md must NOT have silently clobbered remote v2 without conflict handling
    const localMap = await listPagesByPath(client);
    expect(localMap.has('Dir_070/Note_70.md')).toBe(true);
    expect(localMap.has('Dir_075/Note_75.md')).toBe(true);
    const conflictEntries = Array.from(server.files.keys()).filter((k) =>
      k.startsWith('Dir_075/Note_75.sync-conflict-'),
    );
    expect(conflictEntries.length).toBe(1);
    expect(server.getText(conflictEntries[0]!)).toContain('Server v2');
  });

  it('fails explicitly on subdirectory PROPFIND errors and on directory safety cap overflow without modifying files', async () => {
    // 1. Subdirectory PROPFIND 500 error
    const failingServer = new FakeWebdavServer({
      failPropfindPaths: new Set(['Projekty/Tajne']),
    });
    failingServer.putText('Projekty/Tajne/Sekret.md', '# Sekret\n');

    vi.stubGlobal('fetch', failingServer.fetch);
    configureWebdav();
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    registerActiveBrowserClient(client);

    const errRes = await browserRunWebdavSync(client);
    expect(errRes.ok).toBe(false);
    expect(errRes.error ?? errRes.message).toMatch(/PROPFIND|500|Projekty\/Tajne/i);
    expect(failingServer.requests.filter((r) => r.method === 'PUT' || r.method === 'DELETE')).toEqual([]);

    // 2. Infinite virtual directory loop exceeds safety limit -> explicit error, zero writes
    const loopServer = new FakeWebdavServer({ infiniteDirPrefix: 'loop' });
    vi.stubGlobal('fetch', loopServer.fetch);

    const loopRes = await browserRunWebdavSync(client);
    expect(loopRes.ok).toBe(false);
    expect(loopRes.error ?? loopRes.message).toMatch(/limit|depth|directories|PROPFIND/i);
    expect(loopServer.requests.filter((r) => r.method === 'PUT' || r.method === 'DELETE')).toEqual([]);
  });

  it('sends If-None-Match: * for new uploads, If-Match for updates, and resolves HTTP 412 without clobbering', async () => {
    let injectConcurrentUpdate = false;
    const server = new FakeWebdavServer({
      onBeforePut: (relPath, headers, srv) => {
        if (injectConcurrentUpdate && relPath === 'Projekty/Wspólna.md' && headers['if-match']) {
          injectConcurrentUpdate = false;
          srv.putText(
            'Projekty/Wspólna.md',
            'Linia 1\nLinia 2\nLinia 3\nLinia 4 (zdalna zmiana żółć)\n',
          );
        }
      },
    });
    vi.stubGlobal('fetch', server.fetch);
    configureWebdav();

    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    registerActiveBrowserClient(client);
    await client.call('folder.create', { name: 'Projekty' });
    const p = await client.call('page.create', { title: 'Wspólna', folderId: 'Projekty' });
    await client.call('page.write', {
      pageId: p.id,
      content: 'Linia 1\nLinia 2\nLinia 3\nLinia 4\n',
    });

    // Run 1: new file upload MUST send If-None-Match: *
    const run1 = await browserRunWebdavSync(client);
    expect(run1.ok).toBe(true);
    const firstPut = server.requests.find(
      (r) => r.method === 'PUT' && r.path === 'Projekty/Wspólna.md',
    );
    expect(firstPut?.headers['if-none-match']).toBe('*');

    // Run 2: edit line 1 locally; server concurrently edits line 4 right before PUT -> 412 -> 3-way merge!
    await client.call('page.write', {
      pageId: p.id,
      content: 'Linia 1 (lokalna zmiana ąćę)\nLinia 2\nLinia 3\nLinia 4\n',
    });
    server.clearRequests();
    injectConcurrentUpdate = true;

    const run2 = await browserRunWebdavSync(client);
    expect(run2.ok).toBe(true);
    expect(run2.merged).toBe(1);
    expect(run2.conflicts).toBe(0);

    const puts = server.requests.filter(
      (r) => r.method === 'PUT' && r.path === 'Projekty/Wspólna.md',
    );
    expect(puts.length).toBe(2);
    expect(puts[0]!.headers['if-match']).toBeTruthy();
    expect(puts[1]!.headers['if-match']).toBeTruthy();
    expect(puts[1]!.headers['if-match']).not.toBe(puts[0]!.headers['if-match']);

    const mergedRemote = server.getText('Projekty/Wspólna.md');
    expect(mergedRemote).toContain('Linia 1 (lokalna zmiana ąćę)');
    expect(mergedRemote).toContain('Linia 4 (zdalna zmiana żółć)');
    const mergedLocal = await client.call('page.read', { pageId: p.id });
    expect(mergedLocal.content).toBe(mergedRemote);
  });

  it('propagates single local and remote deletions cleanly and respects modification-wins over deletion', async () => {
    const server = new FakeWebdavServer();
    vi.stubGlobal('fetch', server.fetch);
    configureWebdav();

    const { bridge, files } = createInMemoryWasmVaultBridge({
      'A.md': '# A\n',
      'B.md': '# B\n',
      'C.md': '# C\n',
      'D.md': '# D\n',
      'Projekty/E.md': '# E\n',
    });
    window.__BRULION_WASM__ = bridge;

    const run1 = await browserRunWebdavSync(null);
    expect(run1.ok).toBe(true);
    expect(run1.uploaded).toBe(5);

    // 1. Delete 1 file remotely -> deletes locally on next sync
    server.deleteFile('Projekty/E.md');
    const run2 = await browserRunWebdavSync(null);
    expect(run2.ok).toBe(true);
    expect(run2.deleted).toBe(1);
    expect(files.has('Projekty/E.md')).toBe(false);
    expect(server.files.has('Projekty/E.md')).toBe(false);

    // 2. Delete 1 file locally -> sends conditional DELETE with If-Match to remote
    server.clearRequests();
    files.delete('D.md');
    const run3 = await browserRunWebdavSync(null);
    expect(run3.ok).toBe(true);
    expect(run3.deleted).toBe(1);
    expect(server.files.has('D.md')).toBe(false);
    const delReq = server.requests.find((r) => r.method === 'DELETE' && r.path === 'D.md');
    expect(delReq?.headers['if-match']).toBeTruthy();

    // 3. Local edit vs remote delete -> modification wins (re-uploads with If-None-Match: *)
    server.deleteFile('C.md');
    files.set('C.md', new TextEncoder().encode('# C updated locally\n'));
    server.clearRequests();
    const run4 = await browserRunWebdavSync(null);
    expect(run4.ok).toBe(true);
    expect(run4.uploaded).toBe(1);
    expect(run4.deleted).toBe(0);
    expect(server.getText('C.md')).toBe('# C updated locally\n');

    // 4. Subsequent sync is completely idempotent
    server.clearRequests();
    const run5 = await browserRunWebdavSync(null);
    expect(run5.ok).toBe(true);
    expect(run5.uploaded + run5.downloaded + run5.deleted + run5.merged + run5.conflicts).toBe(0);
    expect(server.requests.filter((r) => r.method !== 'PROPFIND')).toEqual([]);
  });

  it('holds back mass deletions through the deletion-guard flow (cancel, keep, allow)', async () => {
    const server = new FakeWebdavServer();
    vi.stubGlobal('fetch', server.fetch);
    configureWebdav();

    const initial: Record<string, string> = {};
    for (let i = 1; i <= 12; i += 1) {
      initial[`Note_${String(i).padStart(2, '0')}.md`] = `# Note ${i}\n`;
    }
    const { bridge, files } = createInMemoryWasmVaultBridge(initial);
    window.__BRULION_WASM__ = bridge;

    const first = await browserRunWebdavSync(null);
    expect(first.ok).toBe(true);
    expect(first.uploaded).toBe(12);

    // Delete 10 of 12 notes on the remote server (> 25% and >= 10 files)
    for (let i = 1; i <= 10; i += 1) {
      server.deleteFile(`Note_${String(i).padStart(2, '0')}.md`);
    }

    const paused = await browserRunWebdavSync(null);
    expect(paused.ok).toBe(false);
    expect(paused.needsConfirmation).toBe(true);
    expect(paused.deleted).toBe(0);
    expect(paused.pendingDeletions?.length).toBe(10);
    expect(paused.pendingDeletions?.every((d) => d.direction === 'local')).toBe(true);
    // Nothing deleted yet!
    expect(files.size).toBe(12);

    // nativeBridge syncGetPendingDeletions exposes the held-back deletions on WASM
    const pending = await syncGetPendingDeletions();
    expect(pending.length).toBe(10);

    // Cancel keeps sync paused without deleting anything
    const cancelled = await syncResolveDeletionGuard('cancel');
    expect(cancelled.needsConfirmation).toBe(true);
    expect(files.size).toBe(12);
    expect((await syncGetPendingDeletions()).length).toBe(10);

    // Keep & re-upload restores remote copies without deleting local files
    const kept = await syncResolveDeletionGuard('keep');
    expect(kept.ok).toBe(true);
    expect(kept.needsConfirmation).toBe(false);
    expect(kept.deleted).toBe(0);
    expect(kept.uploaded).toBe(10);
    expect(files.size).toBe(12);
    expect(server.files.size).toBe(12);
    expect(await syncGetPendingDeletions()).toEqual([]);

    // Now delete 10 files locally -> guard pauses remote deletions -> Allow executes them
    for (let i = 1; i <= 10; i += 1) {
      files.delete(`Note_${String(i).padStart(2, '0')}.md`);
    }
    const pausedRemote = await browserRunWebdavSync(null);
    expect(pausedRemote.ok).toBe(false);
    expect(pausedRemote.needsConfirmation).toBe(true);
    expect(pausedRemote.pendingDeletions?.length).toBe(10);
    expect(pausedRemote.pendingDeletions?.every((d) => d.direction === 'remote')).toBe(true);
    expect(server.files.size).toBe(12);

    const allowed = await syncResolveDeletionGuard('allow');
    expect(allowed.ok).toBe(true);
    expect(allowed.needsConfirmation).toBe(false);
    expect(allowed.deleted).toBe(10);
    expect(server.files.size).toBe(2);
    expect(await syncGetPendingDeletions()).toEqual([]);
  });

  it('merges non-overlapping both-sides edits cleanly and creates deterministic sync-conflict copies on real conflicts without looping', async () => {
    const server = new FakeWebdavServer();
    vi.stubGlobal('fetch', server.fetch);
    configureWebdav();

    const { bridge, files } = createInMemoryWasmVaultBridge({
      'Projekty/Merge.md': 'A\nB\nC\nD\nE\n',
      'Projekty/Conflict.md': 'Header\nShared line\nFooter\n',
    });
    window.__BRULION_WASM__ = bridge;

    const run1 = await browserRunWebdavSync(null);
    expect(run1.ok).toBe(true);

    // Non-overlapping edit on Merge.md; overlapping edit on Conflict.md
    files.set('Projekty/Merge.md', new TextEncoder().encode('A-local\nB\nC\nD\nE\n'));
    server.putText('Projekty/Merge.md', 'A\nB\nC\nD\nE-remote\n');

    files.set(
      'Projekty/Conflict.md',
      new TextEncoder().encode('Header\nLocal edit żółć\nFooter\n'),
    );
    server.putText('Projekty/Conflict.md', 'Header\nRemote edit łódź\nFooter\n');

    const run2 = await browserRunWebdavSync(null);
    expect(run2.ok).toBe(true);
    expect(run2.merged).toBe(1);
    expect(run2.conflicts).toBe(1);
    expect(run2.state).toBe('conflict');

    // Clean 3-way merge preserved both sides on local & remote
    const expectedMerged = 'A-local\nB\nC\nD\nE-remote\n';
    expect(new TextDecoder().decode(files.get('Projekty/Merge.md'))).toBe(expectedMerged);
    expect(server.getText('Projekty/Merge.md')).toBe(expectedMerged);

    // Real conflict kept local version at original path and saved remote version in sync-conflict copy on both sides
    expect(new TextDecoder().decode(files.get('Projekty/Conflict.md'))).toContain('Local edit żółć');
    expect(server.getText('Projekty/Conflict.md')).toContain('Local edit żółć');

    const localCopies = Array.from(files.keys()).filter((p) =>
      /^Projekty\/Conflict\.sync-conflict-\d{8}-\d{6}-BROWSER\.md$/.test(p),
    );
    expect(localCopies.length).toBe(1);
    expect(new TextDecoder().decode(files.get(localCopies[0]!))).toContain('Remote edit łódź');
    expect(server.getText(localCopies[0]!)).toContain('Remote edit łódź');

    // Subsequent run MUST be completely idempotent (no infinite conflict loop!)
    server.clearRequests();
    const run3 = await browserRunWebdavSync(null);
    expect(run3.ok).toBe(true);
    expect(run3.state).toBe('synced');
    expect(run3.conflicts).toBe(0);
    expect(run3.uploaded).toBe(0);
    expect(run3.downloaded).toBe(0);
    expect(run3.merged).toBe(0);
    expect(run3.deleted).toBe(0);
    expect(server.requests.filter((r) => r.method !== 'PROPFIND')).toEqual([]);
  });

  it('syncs binary attachments byte-for-byte via WasmBridge and explicitly reports skipped attachments in RPC-only mode', async () => {
    const pngBytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0xff, 0x42]);
    const pdfBytes = new Uint8Array([0x25, 0x50, 0x44, 0x46, 0x2d, 0x31, 0x2e, 0x37, 0x00, 0xfe]);

    // 1. Full WasmBridge binary vault access: attachments sync byte-for-byte in both directions
    const server1 = new FakeWebdavServer({ basePath: '/dav/VaultBin' });
    server1.putBytes('assets/obrazek-żółć.png', pngBytes, 'image/png');
    vi.stubGlobal('fetch', server1.fetch);
    configureWebdav('VaultBin');

    const { bridge, files, reloadCount } = createInMemoryWasmVaultBridge({
      'Projekty/Notatka.md': '# Z załącznikiem\n![[obrazek-żółć.png]]\n',
      'Projekty/raport-łódź.pdf': pdfBytes,
    });
    window.__BRULION_WASM__ = bridge;

    const binRun1 = await browserRunWebdavSync(null);
    expect(binRun1.ok).toBe(true);
    expect(binRun1.uploaded).toBe(2);
    expect(binRun1.downloaded).toBe(1);
    expect(binRun1.skipped ?? 0).toBe(0);
    expect(Array.from(files.get('assets/obrazek-żółć.png') ?? [])).toEqual(Array.from(pngBytes));
    expect(Array.from(server1.getBytes('Projekty/raport-łódź.pdf') ?? [])).toEqual(Array.from(pdfBytes));
    expect(reloadCount()).toBe(1);

    // Second run transfers nothing and does not reload unnecessarily
    server1.clearRequests();
    const binRun2 = await browserRunWebdavSync(null);
    expect(binRun2.ok).toBe(true);
    expect(binRun2.uploaded + binRun2.downloaded + binRun2.deleted + binRun2.merged + binRun2.conflicts).toBe(0);
    expect(reloadCount()).toBe(1);

    // 2. RPC-only fallback (no WasmBridge binary methods): attachments are explicitly skipped & reported
    delete window.__BRULION_WASM__;
    const server2 = new FakeWebdavServer({ basePath: '/dav/VaultRpcOnly' });
    server2.putText('Notatka.md', '# Hello\n');
    server2.putBytes('assets/obrazek-żółć.png', pngBytes, 'image/png');
    server2.putBytes('docs/raport.pdf', pdfBytes, 'application/pdf');
    vi.stubGlobal('fetch', server2.fetch);
    configureWebdav('VaultRpcOnly');

    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    registerActiveBrowserClient(client);
    const rpcRun = await browserRunWebdavSync(client);
    expect(rpcRun.ok).toBe(true);
    expect(rpcRun.skipped).toBeGreaterThanOrEqual(2);
    expect(rpcRun.skippedPaths).toContain('assets/obrazek-żółć.png');
    expect(rpcRun.skippedPaths).toContain('docs/raport.pdf');
    expect(rpcRun.message).toMatch(/skipped/i);
  });

  it('keeps E2EE refusal intact without sending any network request', async () => {
    const server = new FakeWebdavServer();
    vi.stubGlobal('fetch', server.fetch);
    configureWebdav('Vault', true);

    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    const res = await browserRunWebdavSync(client);
    expect(res.ok).toBe(false);
    expect(res.encrypted).toBe(false);
    expect(res.error).toMatch(/E2E|encrypt|native/i);
    expect(server.requests).toEqual([]);
  });

  it('handles HTTP 412 on If-None-Match: * (concurrent remote creation) and HTTP 412 on DELETE without data loss', async () => {
    let injectCreateRace = true;
    let injectDeleteRace = false;
    const server = new FakeWebdavServer({
      onBeforePut: (relPath, headers, srv) => {
        if (injectCreateRace && relPath === 'Race.md' && headers['if-none-match'] === '*') {
          injectCreateRace = false;
          srv.putText('Race.md', '# Created concurrently on another device\n');
        }
      },
      onBeforeDelete: (relPath, _headers, srv) => {
        if (injectDeleteRace && relPath === 'KeepMe.md') {
          injectDeleteRace = false;
          srv.putText('KeepMe.md', '# Updated on server right before local delete\n');
        }
      },
    });
    vi.stubGlobal('fetch', server.fetch);
    configureWebdav();

    const { bridge, files } = createInMemoryWasmVaultBridge({
      'Race.md': '# Created locally\n',
      'KeepMe.md': '# Original\n',
      'Stay1.md': '# Stay 1\n',
      'Stay2.md': '# Stay 2\n',
    });
    window.__BRULION_WASM__ = bridge;

    // Run 1: Race.md hits 412 on If-None-Match: * -> saves remote copy & uploads local safely
    const run1 = await browserRunWebdavSync(null);
    expect(run1.ok).toBe(true);
    expect(run1.conflicts).toBe(1);
    const raceCopies = Array.from(files.keys()).filter((k) => k.startsWith('Race.sync-conflict-'));
    expect(raceCopies.length).toBe(1);
    expect(new TextDecoder().decode(files.get(raceCopies[0]!))).toContain('another device');
    expect(server.getText('Race.md')).toContain('Created locally');

    // Run 2: Delete KeepMe.md locally while server concurrently updates it -> DELETE returns 412 -> re-downloaded!
    files.delete('KeepMe.md');
    injectDeleteRace = true;
    const run2 = await browserRunWebdavSync(null);
    expect(run2.ok).toBe(true);
    expect(run2.deleted).toBe(0);
    expect(run2.downloaded).toBe(1);
    expect(new TextDecoder().decode(files.get('KeepMe.md'))).toContain('Updated on server');
  });

  it('unions concurrent journal appends cleanly and triggers empty-side guard when all notes vanish', async () => {
    const server = new FakeWebdavServer();
    vi.stubGlobal('fetch', server.fetch);
    configureWebdav();

    const { bridge, files } = createInMemoryWasmVaultBridge({
      'journals/2026_12_14.md': '- Rano: kawa\n',
      'Notatka & Plan.md': '# Plan\n',
      'Trzecia.md': '# Trzecia\n',
    });
    window.__BRULION_WASM__ = bridge;

    const r1 = await browserRunWebdavSync(null);
    expect(r1.ok).toBe(true);

    // Both devices append to the same journal day
    files.set(
      'journals/2026_12_14.md',
      new TextEncoder().encode('- Rano: kawa\n- Lokalny wpis ąćę\n'),
    );
    server.putText('journals/2026_12_14.md', '- Rano: kawa\n- Zdalny wpis żółć\n');

    const r2 = await browserRunWebdavSync(null);
    expect(r2.ok).toBe(true);
    expect(r2.merged).toBe(1);
    expect(r2.conflicts).toBe(0);
    const mergedJournal = new TextDecoder().decode(files.get('journals/2026_12_14.md'));
    expect(mergedJournal).toContain('- Lokalny wpis ąćę');
    expect(mergedJournal).toContain('- Zdalny wpis żółć');

    // Wipe ALL 3 files on remote (even though < 10 files, empty-side guard >= 2 must trip!)
    server.files.clear();
    const r3 = await browserRunWebdavSync(null);
    expect(r3.ok).toBe(false);
    expect(r3.needsConfirmation).toBe(true);
    expect(r3.pendingDeletions?.length).toBe(3);
    expect(files.size).toBe(3);
  });

  it('probes HEAD when PUT omits ETag so second sync remains idempotent, and supports RPC-only deletions', async () => {
    const server = new FakeWebdavServer({ omitEtagOnPut: true });
    // Seed an initial remote file with an ETag so serverSupportsEtags=true
    server.putText('Seed.md', '# Seed\n');
    vi.stubGlobal('fetch', server.fetch);
    configureWebdav();

    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    registerActiveBrowserClient(client);

    const run1 = await browserRunWebdavSync(client);
    expect(run1.ok).toBe(true);
    expect(server.requests.some((r) => r.method === 'HEAD')).toBe(true);

    // Second run must be completely idempotent (no GET/PUT/DELETE)
    server.clearRequests();
    const run2 = await browserRunWebdavSync(client);
    expect(run2.ok).toBe(true);
    expect(run2.uploaded + run2.downloaded + run2.deleted + run2.merged + run2.conflicts).toBe(0);
    expect(server.requests.filter((r) => r.method !== 'PROPFIND')).toEqual([]);

    // Delete Seed.md remotely in RPC-only mode -> removed locally via page.delete
    server.deleteFile('Seed.md');
    const run3 = await browserRunWebdavSync(client);
    expect(run3.ok).toBe(true);
    expect(run3.deleted).toBe(1);
    const localAfter = await listPagesByPath(client);
    expect(localAfter.has('Seed.md')).toBe(false);
  });

  it('supports cooperative cancellation via syncCancel on WASM runtime', async () => {
    const { bridge } = createInMemoryWasmVaultBridge({ 'A.md': '# A\n' });
    window.__BRULION_WASM__ = bridge;
    configureWebdav();

    let rejectFetch: ((err: unknown) => void) | null = null;
    vi.stubGlobal(
      'fetch',
      vi.fn((_input, init?: RequestInit) => {
        return new Promise<Response>((_resolve, reject) => {
          rejectFetch = reject;
          init?.signal?.addEventListener('abort', () => {
            reject(new DOMException('Aborted', 'AbortError'));
          });
        });
      }),
    );

    const pendingRun = browserRunWebdavSync(null);
    // Yield a microtask so browserRunWebdavSync reaches fetch
    await Promise.resolve();
    const cancelled = await syncCancel();
    expect(cancelled).toBe(true);
    if (rejectFetch) {
      // already rejected by AbortSignal listener
    }
    const res = await pendingRun;
    expect(res.ok).toBe(false);
    expect(res.message).toMatch(/cancel/i);
  });

  describe('deletion guard "allow" checks the approved list', () => {
    const archived = (n: number) => `Archiwum/Zażółć-ąćęłńóśźż-${n}.md`;
    const kept = (n: number) => `Notatka-${n}.md`;
    const range = (count: number) => Array.from({ length: count }, (_, i) => i);

    async function trippedGuard(deletedOnRemote: boolean) {
      const server = new FakeWebdavServer();
      vi.stubGlobal('fetch', server.fetch);
      configureWebdav();
      const initial: Record<string, string> = {};
      for (const n of range(12)) initial[archived(n)] = `# Archiwum ${n} ąę\n`;
      for (const n of range(28)) initial[kept(n)] = `# Notatka ${n} żółw\n`;
      const vault = createInMemoryWasmVaultBridge(initial);
      window.__BRULION_WASM__ = vault.bridge;
      expect((await browserRunWebdavSync(null)).uploaded).toBe(40);

      for (const n of range(12)) {
        if (deletedOnRemote) server.deleteFile(archived(n));
        else vault.files.delete(archived(n));
      }
      const paused = await browserRunWebdavSync(null);
      expect(paused.needsConfirmation).toBe(true);
      const approved = paused.pendingDeletions ?? [];
      expect(approved.map((d) => d.path).sort()).toEqual(range(12).map(archived).sort());
      return { server, files: vault.files, approved };
    }

    it('refuses and deletes nothing when the remote was emptied meanwhile', async () => {
      const { server, files, approved } = await trippedGuard(true);
      for (const path of Array.from(server.files.keys())) server.deleteFile(path);

      const res = await syncResolveDeletionGuard('allow', approved);
      expect(res.ok).toBe(false);
      expect(res.deleted).toBe(0);
      expect(res.message).toMatch(/changed/);
      expect(files.size).toBe(40);
    });

    it('refuses and deletes nothing when the local vault was emptied meanwhile', async () => {
      const { server, files, approved } = await trippedGuard(false);
      for (const n of range(28)) files.delete(kept(n));

      const res = await syncResolveDeletionGuard('allow', approved);
      expect(res.ok).toBe(false);
      expect(res.deleted).toBe(0);
      expect(server.files.size).toBe(40);
    });

    it('refuses an extra deletion and shows the fresh list instead', async () => {
      const { server, files, approved } = await trippedGuard(true);
      server.deleteFile(kept(0));

      const res = await syncResolveDeletionGuard('allow', approved);
      expect(res.ok).toBe(false);
      expect(res.deleted).toBe(0);
      expect(res.needsConfirmation).toBe(true);
      expect(res.pendingDeletions?.length).toBe(13);
      expect(files.size).toBe(40);
      expect((await syncGetPendingDeletions()).length).toBe(13);
    });

    it('deletes exactly the approved Polish-named notes when the list still matches', async () => {
      const { server, files, approved } = await trippedGuard(true);

      const res = await syncResolveDeletionGuard('allow', approved);
      expect(res.ok).toBe(true);
      expect(res.deleted).toBe(12);
      expect(range(12).some((n) => files.has(archived(n)))).toBe(false);
      expect(range(28).every((n) => files.has(kept(n)))).toBe(true);
      expect(server.files.size).toBe(28);
      expect(await syncGetPendingDeletions()).toEqual([]);
    });

    it('without a list checks the held-back one, and refuses when nothing is held back', async () => {
      const { server, approved } = await trippedGuard(false);
      expect(approved.every((d) => d.direction === 'remote')).toBe(true);

      const res = await syncResolveDeletionGuard('allow');
      expect(res.ok).toBe(true);
      expect(res.deleted).toBe(12);
      expect(server.files.size).toBe(28);

      // Something deleted on the server now: "allow" with nothing approved deletes nothing.
      server.deleteFile(kept(0));
      const again = await syncResolveDeletionGuard('allow');
      expect(again.ok).toBe(false);
      expect(again.deleted).toBe(0);
    });
  });
});

describe('Browser WebDAV sync: local edits made while the sync runs', () => {
  const enc = new TextEncoder();
  const dec = new TextDecoder();
  const FRESH = 'Zażółć gęślą jaźń — świeża edycja';
  const MEETING = 'Projekty/Spotkanie ąćęłńóśźż.md';

  beforeEach(() => {
    window.localStorage.clear();
    window.sessionStorage.clear();
    delete window.__BRULION_WASM__;
  });

  afterEach(() => {
    delete window.__BRULION_WASM__;
    vi.restoreAllMocks();
  });

  it('download: keeps a note edited during the GET and merges it on the next run', async () => {
    let onGet: ((relPath: string) => void) | null = null;
    const server = new FakeWebdavServer({ onBeforeGet: (relPath) => onGet?.(relPath) });
    vi.stubGlobal('fetch', server.fetch);
    configureWebdav();

    const base = 'Linia 1\nLinia 2\nLinia 3\nLinia 4\n';
    const { bridge, files } = createInMemoryWasmVaultBridge({ [MEETING]: base, 'Inna.md': '# Inna\n' });
    window.__BRULION_WASM__ = bridge;
    expect((await browserRunWebdavSync(null)).ok).toBe(true);

    server.putText(MEETING, 'Linia 1\nLinia 2\nLinia 3\nLinia 4 zdalna łódź\n');
    const fresh = `${FRESH}\nLinia 2\nLinia 3\nLinia 4\n`;
    onGet = (relPath) => {
      if (relPath === MEETING) {
        onGet = null;
        files.set(MEETING, enc.encode(fresh));
      }
    };

    const run2 = await browserRunWebdavSync(null);
    expect(run2.ok).toBe(true);
    expect(run2.downloaded).toBe(0);
    expect(dec.decode(files.get(MEETING))).toBe(fresh);

    const run3 = await browserRunWebdavSync(null);
    expect(run3.ok).toBe(true);
    expect(run3.merged).toBe(1);
    const merged = `${FRESH}\nLinia 2\nLinia 3\nLinia 4 zdalna łódź\n`;
    expect(dec.decode(files.get(MEETING))).toBe(merged);
    expect(server.getText(MEETING)).toBe(merged);
  });

  it('download: keeps a note created locally during the GET of a new remote note', async () => {
    let onGet: ((relPath: string) => void) | null = null;
    const server = new FakeWebdavServer({ onBeforeGet: (relPath) => onGet?.(relPath) });
    vi.stubGlobal('fetch', server.fetch);
    configureWebdav();

    const { bridge, files } = createInMemoryWasmVaultBridge({ 'Inna.md': '# Inna\n' });
    window.__BRULION_WASM__ = bridge;
    server.putText(MEETING, '# Zdalna notatka\n');
    onGet = (relPath) => {
      if (relPath === MEETING) {
        onGet = null;
        files.set(MEETING, enc.encode(`${FRESH}\r\n`));
      }
    };

    const run1 = await browserRunWebdavSync(null);
    expect(run1.ok).toBe(true);
    expect(dec.decode(files.get(MEETING))).toBe(`${FRESH}\r\n`);

    // The next run sees both sides and keeps both versions.
    const run2 = await browserRunWebdavSync(null);
    expect(run2.ok).toBe(true);
    expect(dec.decode(files.get(MEETING))).toBe(`${FRESH}\r\n`);
    expect(server.getText(MEETING)).toBe(`${FRESH}\r\n`);
  });

  it('merge: keeps a note edited while the remote GET is in flight and does not advance its state', async () => {
    let onGet: ((relPath: string) => void) | null = null;
    const server = new FakeWebdavServer({ onBeforeGet: (relPath) => onGet?.(relPath) });
    vi.stubGlobal('fetch', server.fetch);
    configureWebdav();

    const { bridge, files } = createInMemoryWasmVaultBridge({ [MEETING]: 'A\nB\nC\nD\nE\n' });
    window.__BRULION_WASM__ = bridge;
    expect((await browserRunWebdavSync(null)).ok).toBe(true);

    files.set(MEETING, enc.encode('A-lokalna\nB\nC\nD\nE\n'));
    server.putText(MEETING, 'A\nB\nC\nD\nE-zdalna\n');
    const fresh = `A-lokalna\n${FRESH}\nC\nD\nE\n`;
    onGet = (relPath) => {
      if (relPath === MEETING) {
        onGet = null;
        files.set(MEETING, enc.encode(fresh));
      }
    };

    server.clearRequests();
    const run2 = await browserRunWebdavSync(null);
    expect(run2.ok).toBe(true);
    expect(run2.merged).toBe(0);
    expect(run2.conflicts).toBe(0);
    expect(dec.decode(files.get(MEETING))).toBe(fresh);
    expect(server.getText(MEETING)).toBe('A\nB\nC\nD\nE-zdalna\n');
    expect(server.requests.filter((r) => r.method === 'PUT')).toEqual([]);
    expect(Array.from(files.keys()).filter((p) => p.includes('sync-conflict'))).toEqual([]);

    // State was not advanced: the next run merges the fresh edit against the old base.
    const run3 = await browserRunWebdavSync(null);
    expect(run3.ok).toBe(true);
    expect(run3.merged).toBe(1);
    const merged = `A-lokalna\n${FRESH}\nC\nD\nE-zdalna\n`;
    expect(dec.decode(files.get(MEETING))).toBe(merged);
    expect(server.getText(MEETING)).toBe(merged);
  });

  it('delete-local: does not hard-delete a note edited before the deletion runs', async () => {
    let onGet: ((relPath: string) => void) | null = null;
    const server = new FakeWebdavServer({ onBeforeGet: (relPath) => onGet?.(relPath) });
    vi.stubGlobal('fetch', server.fetch);
    configureWebdav();

    const { bridge, files } = createInMemoryWasmVaultBridge({
      [MEETING]: '# Spotkanie\r\n',
      'A.md': '# A\n',
      'B.md': '# B\n',
      'C.md': '# C\n',
      'D.md': '# D\n',
    });
    window.__BRULION_WASM__ = bridge;
    expect((await browserRunWebdavSync(null)).ok).toBe(true);

    server.deleteFile(MEETING);
    server.putText('A.md', '# A zdalnie\n');
    const fresh = `# Spotkanie\r\n${FRESH}\r\n`;
    onGet = (relPath) => {
      if (relPath === 'A.md') {
        onGet = null;
        files.set(MEETING, enc.encode(fresh));
      }
    };

    const run2 = await browserRunWebdavSync(null);
    expect(run2.ok).toBe(true);
    expect(run2.downloaded).toBe(1);
    expect(run2.deleted).toBe(0);
    expect(Array.from(files.get(MEETING) ?? [])).toEqual(Array.from(enc.encode(fresh)));

    // The next run uploads the edit (modification wins over the remote deletion).
    const run3 = await browserRunWebdavSync(null);
    expect(run3.ok).toBe(true);
    expect(run3.uploaded).toBe(1);
    expect(run3.deleted).toBe(0);
    expect(Array.from(server.getBytes(MEETING) ?? [])).toEqual(Array.from(enc.encode(fresh)));
    expect(Array.from(files.get(MEETING) ?? [])).toEqual(Array.from(enc.encode(fresh)));
  });

  it('412 fallback: keeps a note recreated locally while its DELETE is in flight', async () => {
    let onDelete: ((relPath: string, srv: FakeWebdavServer) => void) | null = null;
    const server = new FakeWebdavServer({
      onBeforeDelete: (relPath, _headers, srv) => onDelete?.(relPath, srv),
    });
    vi.stubGlobal('fetch', server.fetch);
    configureWebdav();

    const { bridge, files } = createInMemoryWasmVaultBridge({
      [MEETING]: '# Oryginał\n',
      'A.md': '# A\n',
      'B.md': '# B\n',
      'C.md': '# C\n',
    });
    window.__BRULION_WASM__ = bridge;
    expect((await browserRunWebdavSync(null)).ok).toBe(true);

    files.delete(MEETING);
    const fresh = `${FRESH}\n`;
    onDelete = (relPath, srv) => {
      if (relPath === MEETING) {
        onDelete = null;
        srv.putText(MEETING, '# Zmienione na serwerze\n');
        files.set(MEETING, enc.encode(fresh));
      }
    };

    const run2 = await browserRunWebdavSync(null);
    expect(run2.ok).toBe(true);
    expect(run2.downloaded).toBe(0);
    expect(run2.deleted).toBe(0);
    expect(dec.decode(files.get(MEETING))).toBe(fresh);

    // The next run reconciles: the local note stays at its path and is uploaded, the
    // server's version is kept as a conflict copy.
    const run3 = await browserRunWebdavSync(null);
    expect(run3.ok).toBe(true);
    expect(dec.decode(files.get(MEETING))).toBe(fresh);
    expect(server.getText(MEETING)).toBe(fresh);
    const copies = Array.from(files.keys()).filter((p) => p.includes('.sync-conflict-'));
    expect(copies.length).toBe(1);
    expect(dec.decode(files.get(copies[0]!))).toBe('# Zmienione na serwerze\n');
  });
});

describe.each(['webdav', 'nextcloud'] as const)(
  'Browser %s secret origin scoping (saveBrowserSyncConfig / browserTestSyncConnection / browserRunWebdavSync)',
  (provider) => {
    const otherRemoteProvider: 'webdav' | 'nextcloud' =
      provider === 'nextcloud' ? 'webdav' : 'nextcloud';
    const basePayload = {
      provider,
      serverUrl: 'https://chmura.example.org/dav/',
      remoteFolder: 'Notatki',
      username: 'jan',
      password: 'hasło-tajne-żółć',
      localFolder: '',
      e2eEnabled: false,
      e2ePassphrase: 'lokalne-hasło-e2e-żółć',
      syncIntervalMinutes: 15,
    } as const;

    const basicAuth = (user: string, pass: string): string =>
      `Basic ${Buffer.from(`${user}:${pass}`, 'utf8').toString('base64')}`;

    async function captureFetchRequests(
      run: () => Promise<unknown>,
    ): Promise<Array<{ url: string; authorization?: string }>> {
      const seen: Array<{ url: string; authorization?: string }> = [];
      const spy = vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
        const url =
          typeof input === 'string'
            ? input
            : input instanceof URL
              ? input.toString()
              : input.url;
        let authorization: string | undefined;
        const hdrs = init?.headers;
        if (hdrs instanceof Headers) {
          authorization = hdrs.get('authorization') ?? undefined;
        } else if (Array.isArray(hdrs)) {
          const found = hdrs.find(([k]) => k.toLowerCase() === 'authorization');
          authorization = found?.[1];
        } else if (hdrs) {
          for (const [k, v] of Object.entries(hdrs)) {
            if (k.toLowerCase() === 'authorization' && typeof v === 'string') {
              authorization = v;
            }
          }
        }
        seen.push({ url, authorization });
        return new Response('<d:multistatus xmlns:d="DAV:"></d:multistatus>', { status: 207 });
      });
      try {
        await run();
      } finally {
        spy.mockRestore();
      }
      return seen;
    }

    beforeEach(() => {
      localStorage.clear();
      sessionStorage.clear();
    });

    afterEach(() => {
      localStorage.clear();
      sessionStorage.clear();
      vi.restoreAllMocks();
    });

    it.each([
      'https://chmura.example.org/dav/',
      'https://CHMURA.example.org:443/inna/ścieżka/',
      'https://chmura.example.org',
    ])(
      'preserves stored password across same-origin remoteFolder/username/path updates (%s)',
      async (sameServerUrl) => {
        saveBrowserSyncConfig({ ...basePayload });

        const draftCalls = await captureFetchRequests(() =>
          browserTestSyncConnection({
            ...basePayload,
            serverUrl: sameServerUrl,
            remoteFolder: 'Notatki żółć',
            username: 'użytkownik_ąćę',
            password: null,
          }),
        );
        expect(draftCalls).toHaveLength(1);
        expect(draftCalls[0]!.authorization).toBe(
          basicAuth('użytkownik_ąćę', 'hasło-tajne-żółć'),
        );

        const saved = saveBrowserSyncConfig({
          ...basePayload,
          serverUrl: sameServerUrl,
          remoteFolder: 'Notatki żółć',
          username: 'użytkownik_ąćę',
          password: null,
          e2ePassphrase: null,
          syncIntervalMinutes: 30,
        });
        expect(saved.hasPassword).toBe(true);
        expect(saved.hasE2ePassphrase).toBe(true);
        expect(getBrowserSyncConfig().hasPassword).toBe(true);
        expect(getBrowserSyncConfig().hasE2ePassphrase).toBe(true);

        const postSaveCalls = await captureFetchRequests(() => browserTestSyncConnection());
        expect(postSaveCalls).toHaveLength(1);
        expect(postSaveCalls[0]!.authorization).toBe(
          basicAuth('użytkownik_ąćę', 'hasło-tajne-żółć'),
        );
      },
    );

    const differentOrMalformedTargets = [
      { label: 'scheme downgrade https -> http', serverUrl: 'http://chmura.example.org/dav/' },
      { label: 'different port', serverUrl: 'https://chmura.example.org:8443/dav/' },
      { label: 'different host', serverUrl: 'https://evil.example.net/dav/' },
      { label: 'subdomain suffix', serverUrl: 'https://chmura.example.org.żółć.pl/dav/' },
      { label: 'switched remote provider', provider: otherRemoteProvider },
      { label: 'schemeless host', serverUrl: 'chmura.example.org' },
      { label: 'malformed text', serverUrl: 'nie adres' },
      { label: 'empty host URL', serverUrl: 'https://' },
      { label: 'file scheme', serverUrl: 'file:///etc/passwd' },
      { label: 'ftp scheme', serverUrl: 'ftp://chmura.example.org/dav/' },
      { label: 'javascript scheme', serverUrl: 'javascript:alert(1)' },
      { label: 'blank URL', serverUrl: '' },
    ] as const;

    it.each(differentOrMalformedTargets)(
      'never sends stored password during unsaved browserTestSyncConnection ($label)',
      async (override) => {
        saveBrowserSyncConfig({ ...basePayload });

        const draftCalls = await captureFetchRequests(() =>
          browserTestSyncConnection({
            ...basePayload,
            ...override,
            remoteFolder: 'Notatki żółć',
            password: null,
          }),
        );
        for (const req of draftCalls) {
          expect(req.authorization).toBeUndefined();
        }

        // Unsaved connection test must not drop the stored password for the saved origin.
        expect(getBrowserSyncConfig().hasPassword).toBe(true);
        const savedCalls = await captureFetchRequests(() => browserTestSyncConnection());
        expect(savedCalls).toHaveLength(1);
        expect(savedCalls[0]!.authorization).toBe(basicAuth('jan', 'hasło-tajne-żółć'));
      },
    );

    it.each([
      ...differentOrMalformedTargets,
      { label: 'switched to local provider', provider: 'local' as const },
      { label: 'switched to folder provider', provider: 'folder' as const },
    ])(
      'drops stored password on saveBrowserSyncConfig ($label) while preserving E2E passphrase',
      async (override) => {
        for (const omittedPassword of [null, '']) {
          saveBrowserSyncConfig({ ...basePayload });
          const next = saveBrowserSyncConfig({
            ...basePayload,
            ...override,
            password: omittedPassword,
            e2ePassphrase: null,
          });
          expect(next.hasPassword).toBe(false);
          expect(getBrowserSyncConfig().hasPassword).toBe(false);
          expect(next.hasE2ePassphrase).toBe(true);
          expect(getBrowserSyncConfig().hasE2ePassphrase).toBe(true);

          const calls = await captureFetchRequests(() => browserTestSyncConnection());
          for (const req of calls) {
            expect(req.authorization).toBeUndefined();
          }
        }

        // Saving the original server again without re-entering the password must not resurrect it.
        const back = saveBrowserSyncConfig({ ...basePayload, password: null, e2ePassphrase: null });
        expect(back.hasPassword).toBe(false);
        expect(back.hasE2ePassphrase).toBe(true);
      },
    );

    it('accepts an explicit replacement password on a new server and honors clearPassword', async () => {
      saveBrowserSyncConfig({ ...basePayload });

      const movedPayload = {
        ...basePayload,
        provider: otherRemoteProvider,
        serverUrl: 'https://nowa.żółć.example/dav/',
        remoteFolder: 'Notatki żółć',
        username: 'użytkownik_ąćę',
        password: 'nowe-hasło-ąćę',
      };
      const draftCalls = await captureFetchRequests(() => browserTestSyncConnection(movedPayload));
      expect(draftCalls).toHaveLength(1);
      expect(draftCalls[0]!.authorization).toBe(
        basicAuth('użytkownik_ąćę', 'nowe-hasło-ąćę'),
      );

      const savedMoved = saveBrowserSyncConfig(movedPayload);
      expect(savedMoved.hasPassword).toBe(true);

      const clearTestCalls = await captureFetchRequests(() =>
        browserTestSyncConnection({ ...movedPayload, password: null, clearPassword: true }),
      );
      expect(clearTestCalls).toHaveLength(1);
      expect(clearTestCalls[0]!.authorization).toBeUndefined();

      const cleared = saveBrowserSyncConfig({ ...movedPayload, password: null, clearPassword: true });
      expect(cleared.hasPassword).toBe(false);
      expect(getBrowserSyncConfig().hasPassword).toBe(false);
    });

    it('migrates legacy unbound localStorage KEY_SYNC_SECRET on same origin and blocks cross-origin or cross-tab leaks', async () => {
      // 1. Legacy unbound secret in localStorage for the saved origin works on same origin, never on another.
      localStorage.setItem(
        'brulion:browser-sync-cfg',
        JSON.stringify({
          provider,
          serverUrl: 'https://chmura.example.org/dav/',
          remoteFolder: 'Notatki',
          username: 'jan',
          hasPassword: true,
          localFolder: '',
          e2eEnabled: false,
          hasE2ePassphrase: false,
          syncIntervalMinutes: 0,
        }),
      );
      localStorage.setItem('brulion:browser-sync-secret', 'dawne-hasło-żółć');

      expect(getBrowserSyncConfig().hasPassword).toBe(true);
      const crossCalls = await captureFetchRequests(() =>
        browserTestSyncConnection({
          ...basePayload,
          serverUrl: 'https://evil.example.net/dav/',
          password: null,
        }),
      );
      expect(crossCalls).toHaveLength(1);
      expect(crossCalls[0]!.authorization).toBeUndefined();

      const migrated = saveBrowserSyncConfig({
        ...basePayload,
        remoteFolder: 'Notatki żółć',
        password: null,
      });
      expect(migrated.hasPassword).toBe(true);
      const sameCalls = await captureFetchRequests(() => browserTestSyncConnection());
      expect(sameCalls).toHaveLength(1);
      expect(sameCalls[0]!.authorization).toBe(basicAuth('jan', 'dawne-hasło-żółć'));

      // 2. If another tab rewrites shared localStorage config to a different origin, this tab's
      //    sessionStorage secret must not be sent by browserTestSyncConnection or browserRunWebdavSync.
      localStorage.setItem(
        'brulion:browser-sync-cfg',
        JSON.stringify({
          ...migrated,
          serverUrl: 'https://inny.example.net/dav/',
        }),
      );
      expect(getBrowserSyncConfig().hasPassword).toBe(false);
      const tabTestCalls = await captureFetchRequests(() => browserTestSyncConnection());
      expect(tabTestCalls).toHaveLength(1);
      expect(tabTestCalls[0]!.authorization).toBeUndefined();

      const tabSyncCalls = await captureFetchRequests(() => browserRunWebdavSync(null));
      expect(tabSyncCalls.length).toBeGreaterThan(0);
      for (const req of tabSyncCalls) {
        expect(req.authorization).toBeUndefined();
      }
    });
  },
);
