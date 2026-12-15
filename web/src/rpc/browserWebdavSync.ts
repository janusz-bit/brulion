/**
 * Browser WebDAV / Nextcloud sync engine (the browser edition's counterpart of `brulion-sync`).
 *
 * Runs entirely over `fetch` (PROPFIND / GET / PUT / MKCOL / DELETE) and the notebook's JSON-RPC
 * (`tree.list`, `page.read`, `page.write`, `page.create`, `page.move`, `page.delete`), and keeps the
 * listing of the last sync per server and notebook in `localStorage` so it can tell a deletion
 * from a new file (docs/WASM.md, "Browser WebDAV sync"):
 *
 * - Paths map 1:1: `Projekty/Plan.md` on the server is `Projekty/Plan.md` in the notebook (nested
 *   folders, journals, Polish letters, spaces). A remote note the notebook cannot store under the
 *   same path is skipped and reported, never created elsewhere.
 * - The whole remote tree is listed; a folder that cannot be listed (or a tree beyond
 *   `MAX_REMOTE_DIRS` folders) fails the sync before anything is written or deleted.
 * - Uploads are conditional: `If-None-Match: *` for a new file, `If-Match: <etag>` for an update;
 *   `412 Precondition Failed` fetches the server's version and merges instead of overwriting.
 * - Deletions propagate both ways (a file deleted on one side and unchanged on the other); a mass
 *   deletion waits for confirmation through the deletion guard (`needsConfirmation`).
 * - Both sides changed: a three-way merge against the last synced text, otherwise the local version
 *   stays at the path and the server's version is kept as `Name.conflict-web-<stamp>.md` (the
 *   native engine's conflict copy naming, listed by `conflicts.list`).
 * - Attachments (non-Markdown files) and encrypted notes are not synced in the browser; they are
 *   reported in the result (`skipped`, `skippedPaths`).
 */

import type { BrulionClient } from './client';
import type { SyncDeletionItemDto, SyncRunResult } from './nativeBridge';
import type { TreePageRef } from './protocol';
import { mergeThreeWay } from './browserSyncMerge';
import {
  KEY_BROWSER_SYNC_PENDING,
  KEY_BROWSER_SYNC_STATE_PREFIX,
  type BrowserPendingDeletions,
  readBrowserPendingDeletions,
} from './browserSyncKeys';

/** The legacy per-file ETag map of the first browser sync (migrated into the sync state). */
export const KEY_LEGACY_SYNC_ETAGS = 'brulion:browser-sync-etags';

/** Safety bound against redirect / symlink loops on the server; exceeding it fails the sync. */
export const MAX_REMOTE_DIRS = 10_000;

/** The native engine's mass-deletion rule (`brulion-sync` `trips_mass_deletion_guard`). */
const MASS_DELETION_RATIO = 0.25;
const MASS_DELETION_MIN_FILES = 10;
const EMPTY_SIDE_GUARD_MIN = 2;

/** Base texts kept for three-way merges: per file and in total (UTF-16 units). */
const MAX_BASE_TEXT_PER_FILE = 256 * 1024;
const MAX_BASE_TEXT_TOTAL = 2 * 1024 * 1024;

/** How often one file is retried after a `412 Precondition Failed`. */
const MAX_PRECONDITION_RETRIES = 2;

/** The device name in conflict copies made by the browser (`Name.conflict-web-<stamp>.md`). */
const CONFLICT_DEVICE = 'web';

/* -------------------------------------------------------------------------- */
/* Types                                                                      */
/* -------------------------------------------------------------------------- */

export interface WebdavSyncOptions {
  /** The deletion guard's decision for the deletions held back by the previous run. */
  decision?: 'allow' | 'keep';
}

export interface WebdavSyncContext extends WebdavSyncOptions {
  client: BrulionClient;
  /** The sync folder's URL without a trailing slash. */
  baseUrl: string;
  authHeaders: Record<string, string>;
  providerLabel: string;
  lastSyncedAt: string;
  /** Wall clock (for conflict copy names); injectable for tests. */
  now?: () => Date;
}

interface RemoteFile {
  relPath: string;
  url: string;
  etag?: string;
  lastModified?: string;
  size?: number;
}

interface RemoteListing {
  files: Map<string, RemoteFile>;
  dirs: Set<string>;
  /** Files the browser does not sync (attachments, `.markdown` files it cannot create). */
  otherFiles: string[];
}

interface LocalNote {
  relPath: string;
  pageId: string;
  text: string;
  hash: string;
}

/** One file of the last sync's listing: what both sides held afterwards. */
interface BaseEntry {
  /** Content hash both sides had (`legacy:` prefix: the first browser sync's hash). */
  hash: string;
  /** The server's version (`etag:` / `lm:`), or null when the server gave none. */
  version: string | null;
  /** The text itself, for three-way merges (absent for large files). */
  text?: string;
}

interface BrowserSyncState {
  v: 1;
  files: Record<string, BaseEntry>;
  /** Remote notes the notebook cannot store under their path, by the version that was tried. */
  unstorable?: Record<string, string | null>;
}

class SyncCancelledError extends Error {
  constructor() {
    super('Sync cancelled');
    this.name = 'SyncCancelledError';
  }
}

/* -------------------------------------------------------------------------- */
/* Small helpers                                                              */
/* -------------------------------------------------------------------------- */

/** Fast 53-bit content hash (cyrb53) with the length, for change detection between runs. */
export function syncContentHash(text: string): string {
  let h1 = 0xdeadbeef;
  let h2 = 0x41c6ce57;
  for (let i = 0; i < text.length; i += 1) {
    const ch = text.charCodeAt(i);
    h1 = Math.imul(h1 ^ ch, 2654435761);
    h2 = Math.imul(h2 ^ ch, 1597334677);
  }
  h1 = Math.imul(h1 ^ (h1 >>> 16), 2246822507);
  h1 ^= Math.imul(h2 ^ (h2 >>> 13), 3266489909);
  h2 = Math.imul(h2 ^ (h2 >>> 16), 2246822507);
  h2 ^= Math.imul(h1 ^ (h1 >>> 13), 3266489909);
  return `${text.length}:${(h2 >>> 0).toString(16)}${(h1 >>> 0).toString(16).padStart(8, '0')}`;
}

/** The first browser sync's FNV-1a hash (only to read its migrated state). */
function legacyContentHash(text: string): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < text.length; i += 1) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return `${text.length}:${(hash >>> 0).toString(16)}`;
}

function sameContent(base: BaseEntry, text: string, hash: string): boolean {
  if (base.hash.startsWith('legacy:')) {
    return base.hash.slice('legacy:'.length) === legacyContentHash(text);
  }
  return base.hash === hash;
}

function remoteVersion(file: RemoteFile): string | null {
  if (file.etag) return `etag:${file.etag}`;
  if (file.lastModified) return `lm:${file.lastModified}:${file.size ?? ''}`;
  return null;
}

export function encodeRelativeUrlPath(relPath: string): string {
  return relPath
    .split('/')
    .filter(Boolean)
    .map((seg) => encodeURIComponent(seg))
    .join('/');
}

function safeDecode(segment: string): string {
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}

function decodedPath(pathname: string): string {
  return pathname
    .split('/')
    .map(safeDecode)
    .join('/')
    .replace(/\/+$/, '');
}

/** A path the notebook hides (a segment starting with '.'): `.trash/`, `.brulion/`, `.git/`. */
function isHiddenPath(relPath: string): boolean {
  return relPath.split('/').some((seg) => seg.startsWith('.'));
}

function isMarkdownPath(relPath: string): boolean {
  return /\.(md|markdown)$/i.test(relPath);
}

function dirname(relPath: string): string {
  const idx = relPath.lastIndexOf('/');
  return idx === -1 ? '' : relPath.slice(0, idx);
}

function basename(relPath: string): string {
  const idx = relPath.lastIndexOf('/');
  return idx === -1 ? relPath : relPath.slice(idx + 1);
}

function splitExtension(relPath: string): [string, string] {
  const base = basename(relPath);
  const dot = base.lastIndexOf('.');
  if (dot <= 0) return [relPath, ''];
  const extLen = base.length - dot;
  return [relPath.slice(0, relPath.length - extLen), relPath.slice(relPath.length - extLen)];
}

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

/** `dir/Name.md` → `dir/Name.conflict-web-<yyyyMMdd-HHmmss>.md` (as `brulion-sync`). */
export function browserConflictCopyPath(relPath: string, when: Date): string {
  const [stem, ext] = splitExtension(relPath);
  const stamp =
    `${when.getFullYear()}${pad2(when.getMonth() + 1)}${pad2(when.getDate())}-` +
    `${pad2(when.getHours())}${pad2(when.getMinutes())}${pad2(when.getSeconds())}`;
  return `${stem}.conflict-${CONFLICT_DEVICE}-${stamp}${ext}`;
}

function isBrowserConflictCopyOf(candidate: string, relPath: string): boolean {
  const [stem, ext] = splitExtension(relPath);
  const prefix = `${stem}.conflict-${CONFLICT_DEVICE}-`;
  return (
    candidate.startsWith(prefix) &&
    candidate.endsWith(ext) &&
    /^\d{8}-\d{6}( \d+)?$/.test(candidate.slice(prefix.length, candidate.length - ext.length))
  );
}

/** The native mass-deletion rule (`brulion-sync` `trips_mass_deletion_guard`). */
export function tripsMassDeletionGuard(deletions: number, files: number): boolean {
  if (deletions <= 0) return false;
  if (deletions >= files && deletions >= EMPTY_SIDE_GUARD_MIN) return true;
  return deletions >= MASS_DELETION_MIN_FILES && deletions > files * MASS_DELETION_RATIO;
}

function errorMessage(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (err && typeof err === 'object' && 'message' in err) {
    return String((err as { message: unknown }).message);
  }
  return String(err);
}

/* -------------------------------------------------------------------------- */
/* Persistent state                                                           */
/* -------------------------------------------------------------------------- */

function readJson<T>(key: string): T | null {
  try {
    if (typeof localStorage === 'undefined') return null;
    const raw = localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : null;
  } catch {
    return null;
  }
}

function loadState(stateKey: string, baseUrl: string): BrowserSyncState {
  const stored = readJson<BrowserSyncState>(stateKey);
  if (stored && stored.v === 1 && stored.files && typeof stored.files === 'object') {
    return { v: 1, files: { ...stored.files }, unstorable: { ...stored.unstorable } };
  }
  // First run of this engine: adopt what the first browser sync recorded for this server.
  const legacy = readJson<Record<string, { etag?: string; lastModified?: string; contentHash?: string }>>(
    KEY_LEGACY_SYNC_ETAGS,
  );
  const files: Record<string, BaseEntry> = {};
  if (legacy) {
    const prefix = `${baseUrl}::`;
    for (const [key, meta] of Object.entries(legacy)) {
      if (!key.startsWith(prefix) || !meta || typeof meta.contentHash !== 'string') continue;
      files[key.slice(prefix.length)] = {
        hash: `legacy:${meta.contentHash}`,
        version: meta.etag ? `etag:${meta.etag}` : null,
      };
    }
  }
  return { v: 1, files, unstorable: {} };
}

/** Saves the state; base texts are dropped when they do not fit in the storage quota. */
function saveState(stateKey: string, state: BrowserSyncState): void {
  if (typeof localStorage === 'undefined') return;
  let budget = MAX_BASE_TEXT_TOTAL;
  const withTexts: Record<string, BaseEntry> = {};
  const withoutTexts: Record<string, BaseEntry> = {};
  for (const path of Object.keys(state.files).sort()) {
    const entry = state.files[path]!;
    const bare: BaseEntry = { hash: entry.hash, version: entry.version };
    withoutTexts[path] = bare;
    if (
      typeof entry.text === 'string' &&
      entry.text.length <= MAX_BASE_TEXT_PER_FILE &&
      entry.text.length <= budget
    ) {
      budget -= entry.text.length;
      withTexts[path] = { ...bare, text: entry.text };
    } else {
      withTexts[path] = bare;
    }
  }
  const unstorable = state.unstorable ?? {};
  try {
    localStorage.setItem(stateKey, JSON.stringify({ v: 1, files: withTexts, unstorable }));
  } catch {
    try {
      localStorage.setItem(stateKey, JSON.stringify({ v: 1, files: withoutTexts, unstorable }));
    } catch {
      // Out of storage: the next run compares contents instead of trusting the listing.
    }
  }
}

function savePending(stateKey: string, items: SyncDeletionItemDto[]): void {
  try {
    if (typeof localStorage === 'undefined') return;
    if (items.length === 0) {
      localStorage.removeItem(KEY_BROWSER_SYNC_PENDING);
      return;
    }
    const value: BrowserPendingDeletions = { stateKey, items };
    localStorage.setItem(KEY_BROWSER_SYNC_PENDING, JSON.stringify(value));
  } catch {
    // Ignore storage quota errors.
  }
}

function pendingForState(stateKey: string): SyncDeletionItemDto[] {
  const stored = readJson<BrowserPendingDeletions>(KEY_BROWSER_SYNC_PENDING);
  if (!stored || stored.stateKey !== stateKey) return [];
  return readBrowserPendingDeletions();
}

/* -------------------------------------------------------------------------- */
/* Remote listing                                                             */
/* -------------------------------------------------------------------------- */

const PROPFIND_BODY =
  '<?xml version="1.0" encoding="utf-8"?>' +
  '<d:propfind xmlns:d="DAV:"><d:prop>' +
  '<d:resourcetype/><d:getetag/><d:getlastmodified/><d:getcontentlength/>' +
  '</d:prop></d:propfind>';

function tagText(block: string, tag: string): string | undefined {
  const re = new RegExp(`<(?:[A-Za-z0-9_-]+:)?${tag}\\b[^>]*>([^<]*)</(?:[A-Za-z0-9_-]+:)?${tag}>`, 'i');
  const value = block.match(re)?.[1]?.trim();
  return value ? value : undefined;
}

function unescapeXml(text: string): string {
  return text
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'")
    .replace(/&#(\d+);/g, (_m, d: string) => String.fromCodePoint(Number(d)))
    .replace(/&#x([0-9a-f]+);/gi, (_m, h: string) => String.fromCodePoint(parseInt(h, 16)))
    .replace(/&amp;/g, '&');
}

/**
 * `entryPath` relative to the sync folder `basePath` (both decoded), or null when outside it.
 * A reverse proxy may drop leading segments of the URL in the hrefs it returns
 * (`/dav/Brulion/x.md` answered as `/Brulion/x.md`): the trailing segments of `basePath` must
 * still match, at least one of them.
 */
function relativeToSyncFolder(entryPath: string, basePath: string): string | null {
  const trim = (p: string) => p.replace(/^\/+|\/+$/g, '');
  const segments = trim(basePath).split('/').filter(Boolean);
  const entry = trim(entryPath);
  for (let skip = 0; skip < Math.max(segments.length, 1); skip += 1) {
    const candidate = segments.slice(skip).join('/');
    if (!candidate && skip > 0) break;
    if (entry === candidate) return '';
    if (!candidate) return entry;
    if (entry.startsWith(`${candidate}/`)) return trim(entry.slice(candidate.length + 1));
  }
  return null;
}

interface PropfindEntry {
  relPath: string;
  isCollection: boolean;
  etag?: string;
  lastModified?: string;
  size?: number;
}

/**
 * Parses a `207 Multi-Status` body. Every `href` must lie inside the sync folder: anything else
 * fails the sync rather than being read as "not on the server".
 */
export function parsePropfindResponse(xml: string, baseUrl: string, dirUrl: string): PropfindEntry[] {
  if (!/<(?:[A-Za-z0-9_-]+:)?multistatus\b/i.test(xml)) {
    throw new Error('WebDAV PROPFIND returned no multistatus listing');
  }
  const basePath = decodedPath(new URL(baseUrl).pathname);
  const out: PropfindEntry[] = [];
  const responseRe =
    /<(?:[A-Za-z0-9_-]+:)?response\b[^>]*>([\s\S]*?)<\/(?:[A-Za-z0-9_-]+:)?response>/gi;
  for (const match of xml.matchAll(responseRe)) {
    const block = match[1] ?? '';
    const rawHref = tagText(block, 'href');
    if (!rawHref) continue;
    const href = unescapeXml(rawHref);
    let entryPath: string;
    try {
      entryPath = decodedPath(new URL(href, dirUrl.endsWith('/') ? dirUrl : `${dirUrl}/`).pathname);
    } catch {
      throw new Error(`WebDAV PROPFIND returned an invalid href: ${href}`);
    }
    const relPath = relativeToSyncFolder(entryPath, basePath);
    if (relPath === null) {
      throw new Error(`WebDAV PROPFIND returned a path outside the sync folder: ${href}`);
    }
    if (relPath.split('/').some((seg) => seg === '.' || seg === '..')) {
      throw new Error(`WebDAV PROPFIND returned an unsafe path: ${href}`);
    }
    const isCollection =
      /<(?:[A-Za-z0-9_-]+:)?collection\b/i.test(block) || (href.split('?')[0] ?? '').endsWith('/');
    const sizeText = tagText(block, 'getcontentlength');
    const size = sizeText !== undefined && /^\d+$/.test(sizeText) ? Number(sizeText) : undefined;
    const etag = tagText(block, 'getetag');
    const lastModified = tagText(block, 'getlastmodified');
    out.push({
      relPath,
      isCollection,
      ...(etag ? { etag: unescapeXml(etag) } : {}),
      ...(lastModified ? { lastModified } : {}),
      ...(size !== undefined ? { size } : {}),
    });
  }
  return out;
}

/* -------------------------------------------------------------------------- */
/* The run                                                                    */
/* -------------------------------------------------------------------------- */

let activeAbort: AbortController | null = null;
let cancelRequested = false;

/** Asks the running browser sync to stop; `true` when one was running. */
export function cancelWebdavSync(): boolean {
  if (!activeAbort) return false;
  cancelRequested = true;
  activeAbort.abort();
  return true;
}

export async function runWebdavSyncEngine(ctx: WebdavSyncContext): Promise<SyncRunResult> {
  const abort = new AbortController();
  activeAbort = abort;
  cancelRequested = false;
  try {
    return await new WebdavSyncRun(ctx, abort.signal).run();
  } finally {
    if (activeAbort === abort) activeAbort = null;
    cancelRequested = false;
  }
}

interface PutOutcome {
  ok: boolean;
  /** `412 Precondition Failed`: the server's file is not what the condition expected. */
  precondition: boolean;
  version: string | null;
  etag?: string;
}

interface RemoteContent {
  text: string;
  etag?: string;
  version: string | null;
}

class WebdavSyncRun {
  private readonly client: BrulionClient;
  private uploaded = 0;
  private downloaded = 0;
  private deleted = 0;
  private merged = 0;
  private conflicts = 0;
  private readonly skipped = new Set<string>();
  private readonly localIds = new Set<string>();
  private remote: RemoteListing = { files: new Map(), dirs: new Set(), otherFiles: [] };
  private local = new Map<string, LocalNote>();
  private state: BrowserSyncState = { v: 1, files: {} };
  private stateKey = '';

  constructor(
    private readonly ctx: WebdavSyncContext,
    private readonly signal: AbortSignal,
  ) {
    this.client = ctx.client;
  }

  async run(): Promise<SyncRunResult> {
    let loaded = false;
    try {
      const status = await this.client.call('vault.status', {});
      this.stateKey = `${KEY_BROWSER_SYNC_STATE_PREFIX}${status.path ?? ''}::${this.ctx.baseUrl}`;

      // Nothing is written or deleted until both sides are listed completely.
      this.remote = await this.listRemote();
      this.local = await this.listLocal();
      this.state = loadState(this.stateKey, this.ctx.baseUrl);
      for (const path of Object.keys(this.state.unstorable ?? {})) {
        if (!this.remote.files.has(path)) delete this.state.unstorable![path];
      }
      loaded = true;

      const localDeletes: LocalNote[] = [];
      const remoteDeletes: RemoteFile[] = [];
      const paths = new Set<string>([
        ...this.local.keys(),
        ...this.remote.files.keys(),
        ...Object.keys(this.state.files),
      ]);
      for (const path of [...paths].sort()) {
        this.checkCancelled();
        const deletion = await this.syncPath(path);
        if (deletion?.kind === 'local') localDeletes.push(deletion.note);
        if (deletion?.kind === 'remote') remoteDeletes.push(deletion.file);
      }

      const pending = await this.applyDeletions(localDeletes, remoteDeletes);
      return this.result(true, pending);
    } catch (err) {
      const message =
        err instanceof SyncCancelledError || cancelRequested
          ? 'Sync cancelled'
          : formatFetchError(err);
      return this.result(false, [], message);
    } finally {
      if (loaded) saveState(this.stateKey, this.state);
    }
  }

  /* ------------------------------ listing ------------------------------- */

  private async listRemote(): Promise<RemoteListing> {
    const files = new Map<string, RemoteFile>();
    const dirs = new Set<string>();
    const otherFiles: string[] = [];
    const queue: string[] = [''];
    const visited = new Set<string>();
    while (queue.length > 0) {
      this.checkCancelled();
      const relDir = queue.shift()!;
      if (visited.has(relDir)) continue;
      visited.add(relDir);
      if (visited.size > MAX_REMOTE_DIRS) {
        throw new Error(
          `The server folder has more than ${MAX_REMOTE_DIRS} folders (a loop?); sync stopped before changing anything`,
        );
      }
      const dirUrl = relDir ? `${this.ctx.baseUrl}/${encodeRelativeUrlPath(relDir)}/` : `${this.ctx.baseUrl}/`;
      const res = await this.fetch(dirUrl, {
        method: 'PROPFIND',
        headers: {
          ...this.ctx.authHeaders,
          Depth: '1',
          'Content-Type': 'application/xml; charset=utf-8',
        },
        body: PROPFIND_BODY,
      });
      if (res.status === 404 && !relDir) {
        // A sync folder that is not on the server yet: make it (its parent must exist).
        const made = await this.fetch(`${this.ctx.baseUrl}/`, {
          method: 'MKCOL',
          headers: this.ctx.authHeaders,
        });
        if (!made.ok && made.status !== 405) {
          throw new Error(`WebDAV sync folder not found and MKCOL failed (HTTP ${made.status})`);
        }
        continue;
      }
      if (res.status !== 207 && !res.ok) {
        throw new Error(
          relDir
            ? `WebDAV PROPFIND failed for folder ${relDir} (HTTP ${res.status}); sync stopped before changing anything`
            : `WebDAV PROPFIND failed (HTTP ${res.status})`,
        );
      }
      const entries = parsePropfindResponse(await res.text(), this.ctx.baseUrl, dirUrl);
      for (const entry of entries) {
        if (!entry.relPath || entry.relPath === relDir) continue;
        if (isHiddenPath(entry.relPath)) continue;
        if (entry.isCollection) {
          dirs.add(entry.relPath);
          if (!visited.has(entry.relPath)) queue.push(entry.relPath);
          continue;
        }
        if (isMarkdownPath(entry.relPath)) {
          files.set(entry.relPath, {
            relPath: entry.relPath,
            url: `${this.ctx.baseUrl}/${encodeRelativeUrlPath(entry.relPath)}`,
            ...(entry.etag ? { etag: entry.etag } : {}),
            ...(entry.lastModified ? { lastModified: entry.lastModified } : {}),
            ...(entry.size !== undefined ? { size: entry.size } : {}),
          });
        } else {
          otherFiles.push(entry.relPath);
        }
      }
    }
    for (const path of otherFiles) this.skipped.add(path);
    return { files, dirs, otherFiles };
  }

  private async listLocal(): Promise<Map<string, LocalNote>> {
    const tree = await this.client.call('tree.list', {});
    const pages: TreePageRef[] = [];
    const seen = new Set<string>();
    for (const folder of tree.folders) {
      for (const page of folder.pages) {
        if (!seen.has(page.id)) {
          seen.add(page.id);
          pages.push(page);
        }
      }
    }
    const notes = new Map<string, LocalNote>();
    for (const page of pages) {
      this.checkCancelled();
      const relPath = pageRelativePath(page);
      this.localIds.add(page.id);
      if (!relPath || isHiddenPath(relPath)) continue;
      if (page.encrypted || !isMarkdownPath(relPath)) {
        this.skipped.add(relPath);
        continue;
      }
      if (notes.has(relPath)) {
        this.skipped.add(relPath);
        continue;
      }
      const detail = await this.client.call('page.read', { pageId: page.id });
      if (detail.encrypted || detail.unwritten) {
        if (detail.encrypted) this.skipped.add(relPath);
        continue;
      }
      const text = typeof detail.content === 'string' ? detail.content : '';
      notes.set(relPath, { relPath, pageId: page.id, text, hash: syncContentHash(text) });
    }
    try {
      const attachments = await this.client.call('attachments.list', {});
      for (const item of attachments.items ?? []) {
        const path = (item.path ?? '').replace(/\\/g, '/').replace(/^\/+/, '');
        if (path && !isHiddenPath(path) && !isMarkdownPath(path)) this.skipped.add(path);
      }
    } catch {
      // Not every notebook can list attachments; remote attachments are still reported.
    }
    return notes;
  }

  /* ------------------------------ per file ------------------------------ */

  private async syncPath(
    path: string,
  ): Promise<{ kind: 'local'; note: LocalNote } | { kind: 'remote'; file: RemoteFile } | null> {
    const local = this.local.get(path);
    const remote = this.remote.files.get(path);
    const base = this.state.files[path];

    if (!local && !remote) {
      // Gone on both sides (or never synced): forget it.
      delete this.state.files[path];
      return null;
    }

    if (local && !remote) {
      if (base && sameContent(base, local.text, local.hash)) {
        // Deleted on the server and unchanged here: delete here (through the guard).
        return { kind: 'local', note: local };
      }
      // New here, or changed here after the server deleted it: the edit wins.
      await this.uploadNew(local);
      return null;
    }

    if (!local && remote) {
      if (base && (await this.remoteMatchesBase(remote, base))) {
        // Deleted here and unchanged on the server: delete there (through the guard).
        return { kind: 'remote', file: remote };
      }
      await this.download(remote);
      return null;
    }

    // On both sides.
    const note = local!;
    const file = remote!;
    if (base) {
      const localChanged = !sameContent(base, note.text, note.hash);
      const version = remoteVersion(file);
      if (!localChanged && version !== null && version === base.version) return null;
      if (localChanged && version !== null && version === base.version) {
        await this.uploadUpdate(note, file);
        return null;
      }
    }
    await this.reconcile(note, file, base);
    return null;
  }

  /** The server's file is still what the last sync left there. */
  private async remoteMatchesBase(file: RemoteFile, base: BaseEntry): Promise<boolean> {
    const version = remoteVersion(file);
    if (version !== null && base.version !== null) return version === base.version;
    const content = await this.get(file);
    if (!content) return false;
    return sameContent(base, content.text, syncContentHash(content.text));
  }

  /** Both sides have the file and at least the server's side may have changed. */
  private async reconcile(note: LocalNote, file: RemoteFile, base: BaseEntry | undefined) {
    for (let attempt = 0; attempt <= MAX_PRECONDITION_RETRIES; attempt += 1) {
      this.checkCancelled();
      const content = await this.get(file);
      if (!content) {
        // Deleted on the server while syncing: the next run sees the deletion.
        return;
      }
      const remoteHash = syncContentHash(content.text);
      if (remoteHash === note.hash && content.text === note.text) {
        this.record(note.relPath, note.text, content.version);
        return;
      }
      const localChanged = !base || !sameContent(base, note.text, note.hash);
      const remoteChanged = !base || !sameContent(base, content.text, remoteHash);
      if (base && !remoteChanged) {
        // Only the version moved (metadata, a rewrite with the same bytes): plain upload.
        const put = await this.put(note.relPath, note.text, { ifMatch: content.etag });
        if (put.precondition) continue;
        this.record(note.relPath, note.text, put.version);
        this.uploaded += 1;
        return;
      }
      if (base && !localChanged) {
        // Fast-forward: only the server changed.
        await this.writeLocal(note, content.text);
        this.record(note.relPath, content.text, content.version);
        this.downloaded += 1;
        return;
      }
      const outcome = await this.resolveConflict(note, content, base);
      if (outcome !== 'retry') return;
    }
    // Still racing another writer: leave the file for the next run.
    this.conflicts += 1;
  }

  /**
   * Both sides changed: merge against the last synced text, otherwise keep the server's version
   * as a conflict copy and the local version at the path (as `brulion-sync` does).
   */
  private async resolveConflict(
    note: LocalNote,
    remote: RemoteContent,
    base: BaseEntry | undefined,
  ): Promise<'done' | 'retry'> {
    if (base && typeof base.text === 'string') {
      const merged = mergeThreeWay(base.text, note.text, remote.text);
      if (merged !== null) {
        let version = remote.version;
        if (merged !== remote.text) {
          const put = await this.put(note.relPath, merged, { ifMatch: remote.etag });
          if (put.precondition) return 'retry';
          version = put.version;
        }
        if (merged !== note.text) await this.writeLocal(note, merged);
        this.record(note.relPath, merged, version);
        this.merged += 1;
        return 'done';
      }
    }

    const remoteHash = syncContentHash(remote.text);
    let copyPath = [...this.local.values()].find(
      (n) => isBrowserConflictCopyOf(n.relPath, note.relPath) && n.hash === remoteHash,
    )?.relPath;
    let createdCopy = false;
    if (!copyPath) {
      const wanted = browserConflictCopyPath(note.relPath, (this.ctx.now ?? (() => new Date()))());
      const created = await this.createLocal(wanted, remote.text);
      if (!created.ok) {
        throw new Error(`Cannot keep the server's version of ${note.relPath}: ${created.reason}`);
      }
      copyPath = wanted;
      createdCopy = true;
      this.local.set(wanted, {
        relPath: wanted,
        pageId: created.pageId,
        text: remote.text,
        hash: remoteHash,
      });
    }

    const put = await this.put(note.relPath, note.text, { ifMatch: remote.etag });
    if (put.precondition) return 'retry';
    this.record(note.relPath, note.text, put.version);
    this.conflicts += 1;

    if (createdCopy || !this.remote.files.has(copyPath)) {
      const copyPut = await this.put(copyPath, remote.text, { ifNoneMatch: true });
      if (copyPut.ok) {
        this.record(copyPath, remote.text, copyPut.version);
        this.remote.files.set(copyPath, {
          relPath: copyPath,
          url: `${this.ctx.baseUrl}/${encodeRelativeUrlPath(copyPath)}`,
          ...(copyPut.etag ? { etag: copyPut.etag } : {}),
        });
      }
    }
    return 'done';
  }

  private async uploadNew(note: LocalNote): Promise<void> {
    const put = await this.put(note.relPath, note.text, { ifNoneMatch: true });
    if (put.precondition) {
      // Created on the server since the listing: compare and merge instead of overwriting.
      const file: RemoteFile = {
        relPath: note.relPath,
        url: `${this.ctx.baseUrl}/${encodeRelativeUrlPath(note.relPath)}`,
      };
      await this.reconcile(note, file, undefined);
      return;
    }
    this.record(note.relPath, note.text, put.version);
    this.remote.files.set(note.relPath, {
      relPath: note.relPath,
      url: `${this.ctx.baseUrl}/${encodeRelativeUrlPath(note.relPath)}`,
      ...(put.etag ? { etag: put.etag } : {}),
    });
    this.uploaded += 1;
  }

  private async uploadUpdate(note: LocalNote, file: RemoteFile): Promise<void> {
    const put = await this.put(note.relPath, note.text, file.etag ? { ifMatch: file.etag } : {});
    if (put.precondition) {
      await this.reconcile(note, file, this.state.files[note.relPath]);
      return;
    }
    this.record(note.relPath, note.text, put.version);
    this.uploaded += 1;
  }

  private async download(file: RemoteFile): Promise<void> {
    if (!/\.md$/i.test(file.relPath)) {
      // Only `.md` notes can be created in the browser notebook.
      this.skipped.add(file.relPath);
      return;
    }
    const unstorable = (this.state.unstorable ??= {});
    const version = remoteVersion(file);
    if (version !== null && unstorable[file.relPath] === version) {
      // Tried before and the notebook could not store it under this path: still reported.
      this.skipped.add(file.relPath);
      return;
    }
    const content = await this.get(file);
    if (!content) return;
    const created = await this.createLocal(file.relPath, content.text);
    if (!created.ok) {
      unstorable[file.relPath] = version;
      this.skipped.add(file.relPath);
      return;
    }
    delete unstorable[file.relPath];
    this.local.set(file.relPath, {
      relPath: file.relPath,
      pageId: created.pageId,
      text: content.text,
      hash: syncContentHash(content.text),
    });
    this.record(file.relPath, content.text, content.version);
    this.downloaded += 1;
  }

  /* ------------------------------ deletions ----------------------------- */

  private async applyDeletions(
    localDeletes: LocalNote[],
    remoteDeletes: RemoteFile[],
  ): Promise<SyncDeletionItemDto[]> {
    const items: SyncDeletionItemDto[] = [
      ...localDeletes.map((n) => ({ path: n.relPath, direction: 'local' as const })),
      ...remoteDeletes.map((f) => ({ path: f.relPath, direction: 'remote' as const })),
    ];
    const previous = pendingForState(this.stateKey);

    if (this.ctx.decision === 'keep') {
      // Keep every file: put back what the other side deleted.
      for (const note of localDeletes) {
        this.checkCancelled();
        delete this.state.files[note.relPath];
        await this.uploadNew(note);
      }
      for (const file of remoteDeletes) {
        this.checkCancelled();
        delete this.state.files[file.relPath];
        await this.download(file);
      }
      savePending(this.stateKey, []);
      return [];
    }

    const confirmed =
      this.ctx.decision === 'allow'
        ? new Set(previous.map((item) => `${item.direction}:${item.path}`))
        : new Set<string>();
    const unconfirmedLocal = localDeletes.filter((n) => !confirmed.has(`local:${n.relPath}`)).length;
    const unconfirmedRemote = remoteDeletes.filter((f) => !confirmed.has(`remote:${f.relPath}`)).length;
    const hold =
      tripsMassDeletionGuard(unconfirmedLocal, this.local.size) ||
      tripsMassDeletionGuard(unconfirmedRemote, this.remote.files.size);
    if (hold) {
      savePending(this.stateKey, items);
      return items;
    }

    for (const note of localDeletes) {
      this.checkCancelled();
      await this.client.call('page.delete', { pageId: note.pageId });
      this.localIds.delete(note.pageId);
      delete this.state.files[note.relPath];
      this.deleted += 1;
    }
    for (const file of remoteDeletes) {
      this.checkCancelled();
      const res = await this.fetch(file.url, {
        method: 'DELETE',
        headers: { ...this.ctx.authHeaders, ...(file.etag ? { 'If-Match': file.etag } : {}) },
      });
      if (res.status === 412) {
        // Changed on the server since the listing: the next run downloads it again.
        continue;
      }
      if (!res.ok && res.status !== 404) {
        throw new Error(`WebDAV DELETE failed for ${file.relPath} (HTTP ${res.status})`);
      }
      delete this.state.files[file.relPath];
      this.deleted += 1;
    }
    savePending(this.stateKey, []);
    return [];
  }

  /* ------------------------------ primitives ---------------------------- */

  private record(path: string, text: string, version: string | null): void {
    this.state.files[path] = { hash: syncContentHash(text), version, text };
  }

  private checkCancelled(): void {
    if (cancelRequested || this.signal.aborted) throw new SyncCancelledError();
  }

  private async fetch(url: string, init: RequestInit): Promise<Response> {
    this.checkCancelled();
    try {
      return await fetch(url, { ...init, signal: this.signal });
    } catch (err) {
      if (cancelRequested || this.signal.aborted) throw new SyncCancelledError();
      throw err;
    }
  }

  private async get(file: RemoteFile): Promise<RemoteContent | null> {
    const res = await this.fetch(file.url, { method: 'GET', headers: this.ctx.authHeaders });
    if (res.status === 404) return null;
    if (!res.ok) throw new Error(`WebDAV GET failed for ${file.relPath} (HTTP ${res.status})`);
    const text = await res.text();
    const headerEtag = res.headers?.get('etag') ?? undefined;
    const etag = headerEtag || file.etag;
    const version = headerEtag ? `etag:${headerEtag}` : remoteVersion(file);
    return { text, ...(etag ? { etag } : {}), version };
  }

  private async put(
    relPath: string,
    text: string,
    cond: { ifMatch?: string; ifNoneMatch?: boolean },
  ): Promise<PutOutcome> {
    await this.ensureRemoteDirs(relPath);
    const headers: Record<string, string> = {
      ...this.ctx.authHeaders,
      'Content-Type': 'text/markdown; charset=utf-8',
    };
    if (cond.ifNoneMatch) headers['If-None-Match'] = '*';
    else if (cond.ifMatch) headers['If-Match'] = cond.ifMatch;
    const res = await this.fetch(`${this.ctx.baseUrl}/${encodeRelativeUrlPath(relPath)}`, {
      method: 'PUT',
      headers,
      body: text,
    });
    if (res.status === 412) return { ok: false, precondition: true, version: null };
    if (!res.ok) throw new Error(`WebDAV PUT failed for ${relPath} (HTTP ${res.status})`);
    const etag = res.headers?.get('etag') ?? undefined;
    return {
      ok: true,
      precondition: false,
      version: etag ? `etag:${etag}` : null,
      ...(etag ? { etag } : {}),
    };
  }

  private async ensureRemoteDirs(relPath: string): Promise<void> {
    const parts = relPath.split('/');
    let acc = '';
    for (let i = 0; i < parts.length - 1; i += 1) {
      acc = acc ? `${acc}/${parts[i]!}` : parts[i]!;
      if (this.remote.dirs.has(acc)) continue;
      const res = await this.fetch(`${this.ctx.baseUrl}/${encodeRelativeUrlPath(acc)}/`, {
        method: 'MKCOL',
        headers: this.ctx.authHeaders,
      });
      // 405: the folder is already there.
      if (!res.ok && res.status !== 405) {
        throw new Error(`WebDAV MKCOL failed for ${acc} (HTTP ${res.status})`);
      }
      this.remote.dirs.add(acc);
    }
  }

  private async writeLocal(note: LocalNote, text: string): Promise<void> {
    await this.client.call('page.write', { pageId: note.pageId, content: text });
    note.text = text;
    note.hash = syncContentHash(text);
  }

  /** Creates the note at exactly `relPath` (folders included), or explains why it cannot. */
  private async createLocal(
    relPath: string,
    text: string,
  ): Promise<{ ok: true; pageId: string } | { ok: false; reason: string }> {
    const file = basename(relPath);
    const dir = dirname(relPath);
    if (!/\.md$/i.test(file)) {
      return { ok: false, reason: 'the browser notebook creates only .md notes' };
    }
    const title = file.slice(0, -3);
    let id: string;
    try {
      // A trailing slash keeps folders named like `page.create`'s aliases ("pages") literal.
      const created = await this.client.call(
        'page.create',
        dir ? { title, folderId: `${dir}/` } : { title },
      );
      id = created.id;
    } catch (err) {
      return { ok: false, reason: errorMessage(err) };
    }
    if (id !== relPath) {
      if (this.localIds.has(id)) {
        return { ok: false, reason: `it would be the existing note ${id}` };
      }
      if (basename(id) === file) {
        // Made in the notebook's folder for new pages: move it where it belongs.
        try {
          const moved = await this.client.call('page.move', {
            pageId: id,
            folderId: dir ? `${dir}/` : '',
          });
          id = moved.id;
        } catch {
          // Reported below.
        }
      }
      if (id !== relPath) {
        try {
          await this.client.call('page.delete', { pageId: id });
        } catch {
          // Best effort: the note is empty.
        }
        return { ok: false, reason: `the browser notebook would store it as ${id}` };
      }
    }
    try {
      await this.client.call('page.write', { pageId: id, content: text });
    } catch (err) {
      // Never leave the new page's starter text behind: it would go up as the note next time.
      try {
        await this.client.call('page.delete', { pageId: id });
      } catch {
        // Best effort.
      }
      throw err;
    }
    this.localIds.add(id);
    return { ok: true, pageId: id };
  }

  /* ------------------------------ result -------------------------------- */

  private result(ok: boolean, pending: SyncDeletionItemDto[], error?: string): SyncRunResult {
    const skippedPaths = [...this.skipped].sort();
    const counts =
      `↑${this.uploaded} ↓${this.downloaded}` +
      (this.deleted ? ` ✕${this.deleted}` : '') +
      (this.merged ? `, ${this.merged} merged` : '') +
      (this.conflicts ? `, ${this.conflicts} conflict${this.conflicts === 1 ? '' : 's'}` : '') +
      (skippedPaths.length ? `, ${skippedPaths.length} not synced in the browser` : '');
    const base = {
      provider: this.ctx.providerLabel,
      uploaded: this.uploaded,
      downloaded: this.downloaded,
      deleted: this.deleted,
      merged: this.merged,
      conflicts: this.conflicts,
      encrypted: false,
      skipped: skippedPaths.length,
      skippedPaths,
    };
    if (!ok) {
      return {
        ...base,
        ok: false,
        state: 'offline',
        lastSyncedAt: '—',
        message: error ?? 'Sync failed',
        error: error ?? 'Sync failed',
        needsConfirmation: false,
        pendingDeletions: [],
      };
    }
    return {
      ...base,
      ok: true,
      state: this.conflicts > 0 ? 'conflict' : 'synced',
      lastSyncedAt: this.ctx.lastSyncedAt,
      message:
        pending.length > 0
          ? `Sync paused: it would delete ${pending.length} files (${counts})`
          : `Synced via browser WebDAV (${counts})`,
      needsConfirmation: pending.length > 0,
      pendingDeletions: pending,
    };
  }
}

/** The vault-relative path of a page (its id; mock notebooks without paths: folder/title). */
function pageRelativePath(page: TreePageRef): string {
  const id = page.id.replace(/\\/g, '/').replace(/^\/+/, '');
  if (/\.(md|markdown|mdenc|encrypted)$/i.test(id)) return id;
  const sanitize = (seg: string) =>
    seg.replace(/[\\:*?"<>|]/g, '_').replace(/^\.+$/, '_').trim() || 'note';
  const folders = (page.folderName || '')
    .replace(/\\/g, '/')
    .split('/')
    .map((s) => s.trim())
    .filter((s) => s.length > 0 && s !== '.' && s !== '..')
    .map(sanitize);
  const fileName = `${sanitize(page.title.replace(/[/\\]/g, '_'))}.md`;
  return folders.length > 0 ? `${folders.join('/')}/${fileName}` : fileName;
}

function formatFetchError(err: unknown): string {
  const msg = errorMessage(err);
  if (/failed to fetch|networkerror|load failed|cors/i.test(msg)) {
    return 'WebDAV request blocked by browser CORS or network policy. Enable CORS on your server or use the desktop/Android app.';
  }
  return msg;
}
