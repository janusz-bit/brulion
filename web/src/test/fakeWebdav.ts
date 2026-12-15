/**
 * In-memory fakes for the browser WebDAV sync tests: a WebDAV server answering `fetch`
 * (PROPFIND / GET / PUT / MKCOL / DELETE with ETags and preconditions) and a notebook client whose
 * page ids are vault paths, as `brulion-app-shell`'s are.
 */
import type { BrulionClient } from '@/rpc/client';

export interface FakeRequest {
  method: string;
  path: string;
  headers: Record<string, string>;
}

interface FakeFile {
  data: string;
  etag: string;
}

function lowerHeaders(init?: RequestInit): Record<string, string> {
  const out: Record<string, string> = {};
  const raw = init?.headers;
  if (!raw) return out;
  if (raw instanceof Headers) {
    raw.forEach((v, k) => {
      out[k.toLowerCase()] = v;
    });
    return out;
  }
  if (Array.isArray(raw)) {
    for (const [k, v] of raw) out[k.toLowerCase()] = v;
    return out;
  }
  for (const [k, v] of Object.entries(raw)) out[k.toLowerCase()] = String(v);
  return out;
}

function parentOf(path: string): string {
  const idx = path.lastIndexOf('/');
  return idx === -1 ? '' : path.slice(0, idx);
}

function encodePath(path: string): string {
  return path
    .split('/')
    .map((s) => encodeURIComponent(s))
    .join('/');
}

export class FakeWebdavServer {
  readonly origin = 'https://dav.example.org';
  /** The sync folder's path on the server (`remoteFolder` "Brulion" under the server URL). */
  readonly rootPath = '/Brulion';
  readonly files = new Map<string, FakeFile>();
  readonly dirs = new Set<string>(['']);
  readonly requests: FakeRequest[] = [];
  /** Folders whose PROPFIND answers 500. */
  readonly failingDirs = new Set<string>();
  /** Folders (by prefix) that list two fresh subfolders forever (a server-side loop). */
  loopPrefix: string | null = null;
  /** Called before a PUT is applied (to simulate a concurrent writer). */
  beforePut: ((path: string, headers: Record<string, string>) => void) | null = null;
  /** Called before any request is answered. */
  onRequest: ((req: FakeRequest) => void) | null = null;
  private counter = 0;

  get baseUrl(): string {
    return `${this.origin}${this.rootPath}`;
  }

  /** A server-side write (another device): creates the folders too. */
  putFile(path: string, data: string): void {
    let dir = parentOf(path);
    while (dir && !this.dirs.has(dir)) {
      this.dirs.add(dir);
      dir = parentOf(dir);
    }
    this.files.set(path, { data, etag: this.nextEtag() });
  }

  text(path: string): string | undefined {
    return this.files.get(path)?.data;
  }

  count(method: string): number {
    return this.requests.filter((r) => r.method === method).length;
  }

  clearLog(): void {
    this.requests.length = 0;
  }

  private nextEtag(): string {
    this.counter += 1;
    return `"e${this.counter}"`;
  }

  fetch = async (input: RequestInfo | URL, init?: RequestInit): Promise<Response> => {
    const url = new URL(String(input));
    const method = (init?.method ?? 'GET').toUpperCase();
    const headers = lowerHeaders(init);
    let pathname = url.pathname
      .split('/')
      .map((s) => decodeURIComponent(s))
      .join('/');
    if (!pathname.startsWith(this.rootPath)) {
      return new Response('outside', { status: 404 });
    }
    pathname = pathname.slice(this.rootPath.length).replace(/^\/+|\/+$/g, '');
    const req = { method, path: pathname, headers };
    this.requests.push(req);
    this.onRequest?.(req);

    switch (method) {
      case 'PROPFIND':
        return this.propfind(pathname);
      case 'GET': {
        const file = this.files.get(pathname);
        if (!file) return new Response('missing', { status: 404 });
        return new Response(file.data, { status: 200, headers: { ETag: file.etag } });
      }
      case 'PUT': {
        this.beforePut?.(pathname, headers);
        if (!this.dirs.has(parentOf(pathname))) return new Response('no parent', { status: 409 });
        const existing = this.files.get(pathname);
        if (headers['if-none-match'] === '*' && existing) {
          return new Response('exists', { status: 412 });
        }
        if (headers['if-match'] && (!existing || existing.etag !== headers['if-match'])) {
          return new Response('changed', { status: 412 });
        }
        const etag = this.nextEtag();
        this.files.set(pathname, { data: String(init?.body ?? ''), etag });
        return new Response(null, { status: existing ? 204 : 201, headers: { ETag: etag } });
      }
      case 'MKCOL': {
        if (this.dirs.has(pathname)) return new Response('exists', { status: 405 });
        if (!this.dirs.has(parentOf(pathname))) return new Response('no parent', { status: 409 });
        this.dirs.add(pathname);
        return new Response(null, { status: 201 });
      }
      case 'DELETE': {
        const existing = this.files.get(pathname);
        if (!existing) return new Response('missing', { status: 404 });
        if (headers['if-match'] && existing.etag !== headers['if-match']) {
          return new Response('changed', { status: 412 });
        }
        this.files.delete(pathname);
        return new Response(null, { status: 204 });
      }
      default:
        return new Response('unsupported', { status: 405 });
    }
  };

  private propfind(dir: string): Response {
    if (this.failingDirs.has(dir)) return new Response('boom', { status: 500 });
    const isLoop = this.loopPrefix !== null && dir.startsWith(this.loopPrefix);
    if (!this.dirs.has(dir) && !isLoop) return new Response('missing', { status: 404 });
    const href = (rel: string, collection: boolean) =>
      `${encodePath(this.rootPath)}${rel ? `/${encodePath(rel)}` : ''}${collection ? '/' : ''}`;
    const parts: string[] = [
      `<d:response><d:href>${href(dir, true)}</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`,
    ];
    const prefix = dir ? `${dir}/` : '';
    for (const sub of this.dirs) {
      if (sub && parentOf(sub) === dir) {
        parts.push(
          `<d:response><d:href>${href(sub, true)}</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`,
        );
      }
    }
    if (isLoop) {
      for (const name of ['a', 'b']) {
        parts.push(
          `<d:response><d:href>${href(`${prefix}${name}`, true)}</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>`,
        );
      }
    }
    for (const [path, file] of this.files) {
      if (parentOf(path) === dir && path.startsWith(prefix)) {
        parts.push(
          `<d:response><d:href>${href(path, false)}</d:href><d:propstat><d:prop><d:resourcetype/><d:getetag>${file.etag.replace(/"/g, '&quot;')}</d:getetag><d:getcontentlength>${new TextEncoder().encode(file.data).length}</d:getcontentlength></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`,
        );
      }
    }
    return new Response(`<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">${parts.join('')}</d:multistatus>`, {
      status: 207,
      headers: { 'Content-Type': 'application/xml; charset=utf-8' },
    });
  }
}

export interface FakeVaultCall {
  method: string;
  params: Record<string, unknown>;
}

/** A notebook whose page ids are vault paths (`brulion-app-shell` semantics, simplified). */
export class FakeVault {
  readonly pages = new Map<string, string>();
  readonly attachments: string[] = [];
  readonly calls: FakeVaultCall[] = [];
  readonly trash: string[] = [];
  newPagesFolder = '';

  constructor(initial: Record<string, string> = {}) {
    for (const [path, text] of Object.entries(initial)) this.pages.set(path, text);
  }

  writes(): FakeVaultCall[] {
    return this.calls.filter((c) =>
      ['page.write', 'page.create', 'page.delete', 'page.move'].includes(c.method),
    );
  }

  clearLog(): void {
    this.calls.length = 0;
  }

  get client(): BrulionClient {
    return { call: (method: string, params?: unknown) => this.call(method, params ?? {}) } as unknown as BrulionClient;
  }

  private folderOf(folderId: unknown): string {
    if (typeof folderId !== 'string') return this.newPagesFolder;
    const stripped = folderId.replace(/^folder:/, '').trim();
    if (['', 'root', 'pages', 'folder-pages'].includes(stripped)) return this.newPagesFolder;
    return stripped.replace(/^\/+|\/+$/g, '');
  }

  async call(method: string, rawParams: unknown): Promise<unknown> {
    const params = (rawParams ?? {}) as Record<string, unknown>;
    this.calls.push({ method, params });
    switch (method) {
      case 'vault.status':
        return { open: true, name: 'Test', path: '/brulion-web', pageCount: this.pages.size, recentVaults: [] };
      case 'tree.list': {
        const byFolder = new Map<string, string[]>();
        for (const path of [...this.pages.keys()].sort()) {
          const folder = parentOf(path);
          byFolder.set(folder, [...(byFolder.get(folder) ?? []), path]);
        }
        return {
          folders: [...byFolder].map(([folder, paths]) => ({
            id: folder || 'pages',
            name: folder || 'Pages',
            pageCount: paths.length,
            pages: paths.map((id) => ({
              id,
              title: id.slice(id.lastIndexOf('/') + 1).replace(/\.md$/, ''),
              folderId: folder || 'pages',
              folderName: folder || 'Pages',
              openTasks: 0,
              overdueTasks: 0,
              updatedAt: '',
            })),
          })),
          favorites: [],
          recent: [],
          totalPages: this.pages.size,
          openTasks: 0,
          overdueTasks: 0,
        };
      }
      case 'page.read': {
        const id = String(params.pageId);
        const content = this.pages.get(id);
        if (content === undefined) throw new Error(`Page not found: ${id}`);
        return { id, content, blocks: [], title: id, folderId: '', folderName: '', favorite: false, mode: 'document', properties: [], tags: [] };
      }
      case 'page.write': {
        const id = String(params.pageId);
        if (!this.pages.has(id)) throw new Error(`Page not found: ${id}`);
        this.pages.set(id, String(params.content));
        return { id, content: String(params.content) };
      }
      case 'page.create': {
        const folder = this.folderOf(params.folderId);
        const title = String(params.title ?? 'Untitled').replace(/[:*?"<>|#^[\]]/g, ' ').trim();
        const wanted = folder ? `${folder}/${title}.md` : `${title}.md`;
        const twin = [...this.pages.keys()].find((p) => p.toLowerCase() === wanted.toLowerCase());
        if (twin) return { id: twin, content: this.pages.get(twin) };
        this.pages.set(wanted, '---\nbrulion: outline\n---\n');
        return { id: wanted, content: this.pages.get(wanted) };
      }
      case 'page.move': {
        const id = String(params.pageId);
        const text = this.pages.get(id);
        if (text === undefined) throw new Error(`Page not found: ${id}`);
        const folder = String(params.folderId ?? '').replace(/^\/+|\/+$/g, '');
        const name = id.slice(id.lastIndexOf('/') + 1);
        const target = folder ? `${folder}/${name}` : name;
        this.pages.delete(id);
        this.pages.set(target, text);
        return { id: target, content: text };
      }
      case 'page.delete': {
        const id = String(params.pageId);
        const deleted = this.pages.delete(id);
        if (deleted) this.trash.push(id);
        return { deleted, pageId: id };
      }
      case 'attachments.list':
        return {
          items: this.attachments.map((path) => ({ id: path, path, name: path, kind: 'other', referencedBy: [], sizeBytes: 1, updatedAt: '' })),
          totalBytes: this.attachments.length,
        };
      default:
        throw new Error(`FakeVault: unsupported method ${method}`);
    }
  }
}
