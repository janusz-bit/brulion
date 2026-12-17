/**
 * Browser / WASM WebDAV / Nextcloud Sync Engine.
 *
 * Implements bidirectional sync over `fetch` (PROPFIND / MKCOL / GET / HEAD / PUT / DELETE) with:
 * - 1:1 vault-relative path mapping (nested folders, journals, templates, Unicode/Polish names)
 * - Complete directory traversal with explicit errors on subdirectory failures or safety limits
 * - Conditional uploads (`If-None-Match: *` for new files, `If-Match` for updates & deletes) and
 *   HTTP `412 Precondition Failed` recovery
 * - Persistent per-vault/per-server base state enabling local & remote deletion propagation with
 *   mass-deletion / empty-side safety guard confirmation (`SyncDeletionGuardModal`)
 * - Line-based three-way merge (`mergeText3`) with union rule for concurrent appends, and
 *   deterministic `.sync-conflict-YYYYMMDD-HHMMSS-BROWSER.<ext>` sibling copies on real conflicts
 *   (recognized by `brulion-app-shell`'s `conflicts.list` / `conflicts.resolve`)
 * - Full binary attachment sync via `WasmBridge` vault-file helpers, or explicit skipped reporting
 *   when running in RPC-only mode without direct binary vault access
 * - Strict E2EE plaintext refusal (E2EE sync requires the native desktop or Android app)
 */

import type { BrulionClient } from './client';
import { getActiveBrowserClient } from './browserClient';
import type {
  SaveSyncConfigPayload,
  SyncConfigDto,
  SyncDeletionItemDto,
  SyncRunResult,
  SyncTestResult,
} from './nativeBridge';
import type { TreePageRef } from './protocol';
import { getGlobalWasmBridge, type WasmBridge } from './transports/wasm';

const KEY_SYNC_CFG = 'brulion:browser-sync-cfg';
const KEY_SYNC_SECRET = 'brulion:browser-sync-secret';
const KEY_SYNC_E2E_SECRET = 'brulion:browser-sync-e2e-secret';
const KEY_SYNC_STATE_V2 = 'brulion:browser-sync-state-v2';

const DEFAULT_MAX_REMOTE_DIRS = 10_000;
const DEFAULT_MAX_REMOTE_DEPTH = 64;
const DEFAULT_MAX_REMOTE_ENTRIES = 500_000;
const EMPTY_SIDE_GUARD_MIN = 2;
const MASS_DELETION_MIN_FILES = 10;
const MASS_DELETION_RATIO = 0.25;
const MAX_MERGE_ATTEMPTS = 3;
const MAX_BASE_TEXT_CHARS = 128_000;
const MAX_DIFF_CELLS = 2_000_000;

const SYNC_TEXT_EXTENSIONS = new Set([
  'md',
  'markdown',
  'txt',
  'json',
  'csv',
  'canvas',
  'css',
  'ics',
  'opml',
  'html',
  'svg',
]);

const PROPFIND_XML_BODY =
  '<?xml version="1.0" encoding="utf-8"?>' +
  '<d:propfind xmlns:d="DAV:">' +
  '<d:prop>' +
  '<d:resourcetype/>' +
  '<d:getetag/>' +
  '<d:getlastmodified/>' +
  '<d:getcontentlength/>' +
  '</d:prop>' +
  '</d:propfind>';

export interface BrowserSyncRunOptions {
  /**
   * Execute deletions held back by the mass-deletion safety guard — only when this run's
   * deletions are exactly `expectedDeletions`; otherwise nothing is deleted and the fresh list
   * is held back again. Without `expectedDeletions` the guard applies as usual.
   */
  confirmDeletions?: boolean;
  /** The deletions the user approved in the deletion guard (path + direction). */
  expectedDeletions?: SyncDeletionItemDto[];
  /** Keep all existing files on both sides and rebuild sync state without deleting anything. */
  startOver?: boolean;
  /** Override safety limits (primarily for tests). */
  maxDirs?: number;
  maxDepth?: number;
  maxEntries?: number;
  /** Optional deterministic clock for conflict copy timestamps (tests). */
  now?: () => Date;
}

interface WebdavRemoteEntry {
  relPath: string;
  etag: string;
  lastModified?: string;
  size?: number;
  url: string;
}

interface SyncBaseEntry {
  contentHash: string;
  etag: string;
  lastModified?: string;
  size: number;
  kind: 'text' | 'binary';
  baseText?: string;
}

interface BrowserSyncScopeState {
  version: 2;
  files: Record<string, SyncBaseEntry>;
  pendingDeletions: SyncDeletionItemDto[];
  lastSyncedAt?: string;
}

type PersistedSyncStateStore = Record<string, BrowserSyncScopeState>;

interface LocalVaultFile {
  relPath: string;
  bytes: Uint8Array;
  hash: string;
  text: string | null;
  kind: 'text' | 'binary';
  pageId?: string;
}

interface SyncVaultBackend {
  vaultPath: string;
  supportsBinary: boolean;
  listFiles(): Promise<{ files: Map<string, LocalVaultFile>; skippedLocalPaths: string[] }>;
  /** Content hash of the file as it is now, or `null` when it does not exist. */
  readCurrentHash(relPath: string): Promise<string | null>;
  writeFile(relPath: string, bytes: Uint8Array): Promise<void>;
  deleteFile(relPath: string): Promise<boolean>;
  finalize(): Promise<void>;
}

interface ActiveSyncController {
  controller: AbortController;
  cancelled: boolean;
}

let activeSyncRun: ActiveSyncController | null = null;

/* -------------------------------------------------------------------------- */
/* Storage & encoding helpers                                                 */
/* -------------------------------------------------------------------------- */

function readJson<T>(key: string, fallback: T): T {
  try {
    if (typeof localStorage === 'undefined') return fallback;
    const raw = localStorage.getItem(key);
    if (!raw) return fallback;
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

function writeJson(key: string, val: unknown): boolean {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(key, JSON.stringify(val));
      return true;
    }
  } catch {
    return false;
  }
  return false;
}

function readSecret(key: string): string {
  try {
    if (typeof sessionStorage !== 'undefined') {
      const s = sessionStorage.getItem(key);
      if (s !== null) return s;
    }
    if (typeof localStorage !== 'undefined') {
      return localStorage.getItem(key) ?? '';
    }
  } catch {
    // Ignore storage errors
  }
  return '';
}

function writeSecret(key: string, val: string | null | undefined, clear?: boolean): void {
  try {
    if (clear) {
      sessionStorage?.removeItem(key);
      localStorage?.removeItem(key);
      return;
    }
    if (typeof val === 'string' && val.length > 0) {
      sessionStorage?.setItem(key, val);
    }
  } catch {
    // Ignore storage errors
  }
}

/** Normalized `http://` or `https://` origin of `raw`, or `null` for empty, malformed, schemeless, or non-HTTP(S) URLs. */
function httpOrigin(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  try {
    const parsed = new URL(trimmed);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
      return null;
    }
    if (!parsed.hostname || parsed.origin === 'null') {
      return null;
    }
    return parsed.origin;
  } catch {
    return null;
  }
}

/**
 * Destination binding `(provider + normalized HTTP(S) origin)` for a remote Nextcloud/WebDAV
 * password, or `null` when `provider` is non-remote or `serverUrl` has no valid HTTP(S) origin.
 */
function syncPasswordDestination(provider: string, serverUrl: string): string | null {
  if (provider !== 'nextcloud' && provider !== 'webdav') {
    return null;
  }
  const origin = httpOrigin(serverUrl);
  return origin ? `${provider} ${origin}` : null;
}

/** Storage key recording the destination `(provider + origin)` a secret under `key` was saved for. */
const destinationKey = (key: string): string => `brulion:browser-destination-of:${key}`;

/**
 * Reads the secret under `key` only when its bound destination matches `destination` (fail-closed
 * when `destination` is `null`). Both the secret and its destination are read from the same store;
 * `legacy` resolves a secret stored in shared `localStorage` before destination binding existed.
 */
function boundSecret(
  key: string,
  destination: string | null,
  legacy: () => string | null,
): string {
  if (destination === null) return '';
  try {
    const hasSession =
      typeof sessionStorage !== 'undefined' && sessionStorage.getItem(key) !== null;
    const store = hasSession
      ? sessionStorage
      : typeof localStorage !== 'undefined'
        ? localStorage
        : null;
    if (!store) return '';
    const secret = store.getItem(key) ?? '';
    if (!secret) return '';
    let givenFor = store.getItem(destinationKey(key));
    // The shared config describes this secret only while no other tab has replaced it.
    if (
      givenFor === null &&
      typeof localStorage !== 'undefined' &&
      localStorage.getItem(key) === secret
    ) {
      givenFor = legacy();
    }
    return givenFor === destination ? secret : '';
  } catch {
    return '';
  }
}

/** Stores `secret` bound to `destination`; clears stored entries when `secret` or `destination` is empty. */
function writeBoundSecret(key: string, secret: string, destination: string | null): void {
  writeSecret(key, null, true);
  writeSecret(destinationKey(key), null, true);
  if (secret && destination) {
    writeSecret(destinationKey(key), destination);
    writeSecret(key, secret);
  }
}

/** Returns the stored WebDAV/Nextcloud password iff it was bound to `(provider, origin of serverUrl)`. */
function storedSyncPassword(provider: string, serverUrl: string): string {
  const destination = syncPasswordDestination(provider, serverUrl);
  return boundSecret(KEY_SYNC_SECRET, destination, () => {
    const saved = readJson<Partial<SyncConfigDto> | null>(KEY_SYNC_CFG, null);
    if (!saved) return null;
    return syncPasswordDestination(saved.provider ?? 'local', saved.serverUrl ?? '');
  });
}

function base64EncodeUtf8(input: string): string {
  const bytes = new TextEncoder().encode(input);
  let bin = '';
  for (let i = 0; i < bytes.length; i += 1) {
    bin += String.fromCharCode(bytes[i]!);
  }
  return btoa(bin);
}

function formatCorsOrFetchError(err: unknown, service: string): string {
  const msg = err instanceof Error ? err.message : String(err);
  if (/failed to fetch|networkerror|load failed|cors/i.test(msg)) {
    return `${service} request blocked by browser CORS or network policy. Enable CORS on your server or use the desktop/Android app.`;
  }
  return msg;
}

function contentHashBytes(bytes: Uint8Array): string {
  // Deterministic 64-bit FNV-1a hash with byte-length prefix
  let hash = 0xcbf29ce484222325n;
  const prime = 0x100000001b3n;
  const mask = 0xffffffffffffffffn;
  for (let i = 0; i < bytes.length; i += 1) {
    hash ^= BigInt(bytes[i]!);
    hash = (hash * prime) & mask;
  }
  return `${bytes.byteLength}:${hash.toString(16).padStart(16, '0')}`;
}

function decodeStrictUtf8(bytes: Uint8Array): string | null {
  let slice = bytes;
  if (
    slice.byteLength >= 3 &&
    slice[0] === 0xef &&
    slice[1] === 0xbb &&
    slice[2] === 0xbf
  ) {
    slice = slice.subarray(3);
  }
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(slice);
  } catch {
    return null;
  }
}

function encodeRelativeUrlPath(relPath: string): string {
  return relPath
    .split('/')
    .filter(Boolean)
    .map((seg) => encodeURIComponent(seg))
    .join('/');
}

/* -------------------------------------------------------------------------- */
/* Path & MIME classification (aligned with brulion-sync)                     */
/* -------------------------------------------------------------------------- */

function normalizeSyncPath(raw: string): string | null {
  const unified = raw.normalize('NFC').replace(/\\/g, '/').replace(/^\/+|\/+$/g, '');
  if (!unified || unified.includes('\0')) return null;
  const segs = unified.split('/');
  for (const seg of segs) {
    if (!seg || seg === '.' || seg === '..') {
      return null;
    }
  }
  return segs.join('/');
}

function isNotebookSettingsPath(relPath: string): boolean {
  return relPath === '.brulion/config.json' || relPath === '.brulion/dictionary.txt';
}

function isBrulionCommentPath(relPath: string): boolean {
  const prefix = '.brulion/comments/';
  if (!relPath.startsWith(prefix)) return false;
  const rest = relPath.slice(prefix.length);
  return rest.length > 3 && rest.endsWith('.md') && !rest.includes('/') && !rest.startsWith('.');
}

function isBrulionChatPath(relPath: string): boolean {
  const prefix = '.brulion/chats/';
  if (!relPath.startsWith(prefix)) return false;
  const rest = relPath.slice(prefix.length);
  return rest.length > 5 && rest.endsWith('.json') && !rest.includes('/') && !rest.startsWith('.');
}

export function isSyncableBrowserPath(relPath: string): boolean {
  const norm = normalizeSyncPath(relPath);
  if (!norm) return false;
  if (
    isNotebookSettingsPath(norm) ||
    isBrulionCommentPath(norm) ||
    isBrulionChatPath(norm)
  ) {
    return true;
  }
  const segs = norm.split('/');
  for (const seg of segs) {
    const lower = seg.toLowerCase();
    if (lower.startsWith('.')) return false;
    if (lower === 'thumbs.db' || lower === 'desktop.ini') return false;
  }
  const base = segs[segs.length - 1]!.toLowerCase();
  if (
    base.endsWith('.tmp') ||
    base.endsWith('.part') ||
    base.endsWith('~') ||
    base.startsWith('~$')
  ) {
    return false;
  }
  return true;
}

function isSyncableBrowserDir(relPath: string): boolean {
  const norm = normalizeSyncPath(relPath);
  if (!norm) return false;
  if (norm === '.brulion' || norm === '.brulion/comments' || norm === '.brulion/chats') {
    return true;
  }
  return norm.split('/').every((seg) => !seg.startsWith('.'));
}

function fileExtensionLower(relPath: string): string {
  const base = relPath.includes('/') ? relPath.slice(relPath.lastIndexOf('/') + 1) : relPath;
  const dot = base.lastIndexOf('.');
  if (dot <= 0) return '';
  return base.slice(dot + 1).toLowerCase();
}

function isMarkdownPath(relPath: string): boolean {
  const ext = fileExtensionLower(relPath);
  return ext === 'md' || ext === 'markdown';
}

function isSyncTextPath(relPath: string): boolean {
  return SYNC_TEXT_EXTENSIONS.has(fileExtensionLower(relPath));
}

function guessContentType(relPath: string): string {
  switch (fileExtensionLower(relPath)) {
    case 'md':
    case 'markdown':
      return 'text/markdown; charset=utf-8';
    case 'txt':
      return 'text/plain; charset=utf-8';
    case 'json':
    case 'canvas':
      return 'application/json; charset=utf-8';
    case 'css':
      return 'text/css; charset=utf-8';
    case 'html':
      return 'text/html; charset=utf-8';
    case 'svg':
      return 'image/svg+xml';
    case 'csv':
      return 'text/csv; charset=utf-8';
    case 'png':
      return 'image/png';
    case 'jpg':
    case 'jpeg':
      return 'image/jpeg';
    case 'webp':
      return 'image/webp';
    case 'gif':
      return 'image/gif';
    case 'pdf':
      return 'application/pdf';
    case 'mp3':
      return 'audio/mpeg';
    case 'ogg':
      return 'audio/ogg';
    case 'wav':
      return 'audio/wav';
    case 'webm':
      return 'video/webm';
    case 'mp4':
      return 'video/mp4';
    default:
      return 'application/octet-stream';
  }
}

/* -------------------------------------------------------------------------- */
/* WebDAV URL, XML & ETag parsing                                             */
/* -------------------------------------------------------------------------- */

function buildWebdavUrl(cfg: {
  provider: string;
  serverUrl: string;
  username: string;
  remoteFolder: string;
}): string {
  const base = cfg.serverUrl.trim().replace(/\/+$/, '');
  const folder = cfg.remoteFolder.trim().replace(/^\/+|\/+$/g, '');
  const encodedFolder = folder ? encodeRelativeUrlPath(folder) : '';
  if (cfg.provider === 'nextcloud' && cfg.username.trim()) {
    const user = encodeURIComponent(cfg.username.trim());
    const suffix = encodedFolder ? `/${encodedFolder}` : '';
    return `${base}/remote.php/dav/files/${user}${suffix}`;
  }
  return encodedFolder ? `${base}/${encodedFolder}` : base;
}

function decodeXmlEntities(raw: string): string {
  return raw
    .replace(/&#x([0-9a-fA-F]+);/g, (_m, hex: string) => {
      const code = Number.parseInt(hex, 16);
      return Number.isFinite(code) ? String.fromCodePoint(code) : _m;
    })
    .replace(/&#(\d+);/g, (_m, dec: string) => {
      const code = Number.parseInt(dec, 10);
      return Number.isFinite(code) ? String.fromCodePoint(code) : _m;
    })
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'")
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&amp;/g, '&');
}

export function normalizeWebdavEtag(raw: string | null | undefined): string {
  if (!raw) return '';
  let s = decodeXmlEntities(raw).trim();
  if (/^W\//i.test(s)) {
    s = s.slice(2).trim();
  }
  if (s.length >= 2 && s.startsWith('"') && s.endsWith('"')) {
    s = s.slice(1, -1);
  }
  return s;
}

function quoteEtag(etag: string): string {
  const norm = normalizeWebdavEtag(etag);
  return norm ? `"${norm}"` : '';
}

function safeDecodePathname(pathname: string): string {
  return pathname
    .split('/')
    .map((seg) => {
      try {
        return decodeURIComponent(seg);
      } catch {
        return seg;
      }
    })
    .join('/')
    .normalize('NFC');
}

function extractRelativeWebdavPath(
  rawHref: string,
  baseUrl: string,
  currentDirUrl: string,
  currentRelPrefix: string,
): string | null {
  try {
    const decodedHref = decodeXmlEntities(rawHref).trim();
    const resolved = new URL(
      decodedHref,
      currentDirUrl.endsWith('/') ? currentDirUrl : `${currentDirUrl}/`,
    );
    const entryPath = safeDecodePathname(resolved.pathname).replace(/\/+$/, '');
    const basePath = safeDecodePathname(new URL(baseUrl).pathname).replace(/\/+$/, '');
    const curPath = safeDecodePathname(new URL(currentDirUrl).pathname).replace(/\/+$/, '');

    if (entryPath === basePath || entryPath === curPath) {
      return '';
    }
    if (basePath && entryPath.startsWith(`${basePath}/`)) {
      return normalizeSyncPath(entryPath.slice(basePath.length + 1));
    }
    const trimmedBase = basePath.replace(/^\/+/, '');
    if (trimmedBase) {
      const marker = `/${trimmedBase}/`;
      const idx = entryPath.indexOf(marker);
      if (idx !== -1) {
        return normalizeSyncPath(entryPath.slice(idx + marker.length));
      }
      if (entryPath.endsWith(`/${trimmedBase}`)) {
        return '';
      }
    }
    if (curPath && entryPath.startsWith(`${curPath}/`)) {
      const tail = entryPath.slice(curPath.length + 1).replace(/^\/+|\/+$/g, '');
      return normalizeSyncPath(currentRelPrefix ? `${currentRelPrefix}/${tail}` : tail);
    }
    return normalizeSyncPath(entryPath);
  } catch {
    return null;
  }
}

function selectOkPropstatBlock(responseBlock: string): string {
  const propstats = Array.from(
    responseBlock.matchAll(/<[^:>]*:?propstat\b[^>]*>([\s\S]*?)<\/[^:>]*:?propstat>/gi),
  );
  if (propstats.length === 0) return responseBlock;
  const okBlocks = propstats
    .map((m) => m[1] ?? '')
    .filter((b) => {
      const statusMatch = b.match(/<[^:>]*:?status\b[^>]*>([^<]+)<\/[^:>]*:?status>/i);
      return !statusMatch || /\b200\b/.test(statusMatch[1] ?? '');
    });
  return okBlocks.length > 0 ? okBlocks.join('\n') : responseBlock;
}

function parseWebdavPropfindXml(
  xml: string,
  baseUrl: string,
  currentDirUrl: string,
  currentRelPrefix: string,
): { files: WebdavRemoteEntry[]; subdirs: Array<{ relPath: string; url: string }> } {
  const files: WebdavRemoteEntry[] = [];
  const subdirs: Array<{ relPath: string; url: string }> = [];
  const responseRe = /<[^:>]*:?response\b[^>]*>([\s\S]*?)<\/[^:>]*:?response>/gi;
  let match: RegExpExecArray | null = responseRe.exec(xml);
  let foundResponseBlocks = false;

  while (match) {
    foundResponseBlocks = true;
    const block = match[1] ?? '';
    const hrefMatch = block.match(/<[^:>]*:?href\b[^>]*>([^<]+)<\/[^:>]*:?href>/i);
    if (hrefMatch && hrefMatch[1]) {
      const rawHref = decodeXmlEntities(hrefMatch[1]).trim();
      const relPath = extractRelativeWebdavPath(rawHref, baseUrl, currentDirUrl, currentRelPrefix);
      if (relPath && relPath.length > 0 && relPath !== currentRelPrefix) {
        const propBlock = selectOkPropstatBlock(block);
        const isCollection =
          /<[^:>]*:?collection\b/i.test(propBlock) || rawHref.endsWith('/');
        const fullUrl = `${baseUrl}/${encodeRelativeUrlPath(relPath)}`;
        if (isCollection) {
          if (isSyncableBrowserDir(relPath)) {
            subdirs.push({ relPath, url: `${fullUrl}/` });
          }
        } else if (isSyncableBrowserPath(relPath)) {
          const etagMatch = propBlock.match(/<[^:>]*:?getetag\b[^>]*>([^<]+)<\/[^:>]*:?getetag>/i);
          const lmMatch = propBlock.match(
            /<[^:>]*:?getlastmodified\b[^>]*>([^<]+)<\/[^:>]*:?getlastmodified>/i,
          );
          const sizeMatch = propBlock.match(
            /<[^:>]*:?getcontentlength\b[^>]*>([^<]+)<\/[^:>]*:?getcontentlength>/i,
          );
          const parsedSize =
            sizeMatch && sizeMatch[1] ? Number.parseInt(sizeMatch[1].trim(), 10) : Number.NaN;
          files.push({
            relPath,
            etag: normalizeWebdavEtag(etagMatch?.[1]),
            lastModified: lmMatch?.[1] ? decodeXmlEntities(lmMatch[1]).trim() : undefined,
            size: Number.isFinite(parsedSize) && parsedSize >= 0 ? parsedSize : undefined,
            url: fullUrl,
          });
        }
      }
    }
    match = responseRe.exec(xml);
  }

  if (!foundResponseBlocks) {
    const hrefMatches = Array.from(xml.matchAll(/<[^:>]*:?href\b[^>]*>([^<]+)<\/[^:>]*:?href>/gi));
    for (const m of hrefMatches) {
      const rawHref = decodeXmlEntities(m[1] ?? '').trim();
      if (!rawHref || rawHref.endsWith('/')) continue;
      const relPath = extractRelativeWebdavPath(rawHref, baseUrl, currentDirUrl, currentRelPrefix);
      if (relPath && relPath !== currentRelPrefix && isSyncableBrowserPath(relPath)) {
        files.push({
          relPath,
          etag: '',
          url: `${baseUrl}/${encodeRelativeUrlPath(relPath)}`,
        });
      }
    }
  }

  return { files, subdirs };
}

interface RemoteListingResult {
  entries: Map<string, WebdavRemoteEntry>;
  serverSupportsEtags: boolean;
}

async function listRemoteWebdavEntries(
  baseUrl: string,
  authHeaders: Record<string, string>,
  signal: AbortSignal,
  limits: { maxDirs: number; maxDepth: number; maxEntries: number },
): Promise<RemoteListingResult> {
  const entries = new Map<string, WebdavRemoteEntry>();
  const queue: Array<{ url: string; relPrefix: string; depth: number }> = [
    { url: baseUrl, relPrefix: '', depth: 0 },
  ];
  const visitedPaths = new Set<string>();
  const visitedUrls = new Set<string>();
  let serverSupportsEtags = false;

  while (queue.length > 0) {
    if (signal.aborted) {
      throw new Error('Sync cancelled');
    }
    const current = queue.shift()!;
    if (current.depth > limits.maxDepth) {
      throw new Error(
        `WebDAV directory listing exceeded maximum depth limit (${limits.maxDepth}) at "${current.relPrefix}"`,
      );
    }
    const normUrlKey = current.url.replace(/\/+$/, '');
    if (visitedPaths.has(current.relPrefix) || visitedUrls.has(normUrlKey)) {
      continue;
    }
    if (visitedPaths.size >= limits.maxDirs) {
      throw new Error(
        `WebDAV directory listing exceeded safety limit of ${limits.maxDirs} directories`,
      );
    }
    visitedPaths.add(current.relPrefix);
    visitedUrls.add(normUrlKey);

    const propRes = await fetch(current.url, {
      method: 'PROPFIND',
      headers: {
        ...authHeaders,
        Depth: '1',
        'Content-Type': 'application/xml; charset=utf-8',
      },
      body: PROPFIND_XML_BODY,
      signal,
    });
    if (!propRes.ok && propRes.status !== 207) {
      const targetLabel = current.relPrefix ? ` for "${current.relPrefix}"` : '';
      throw new Error(`WebDAV PROPFIND failed${targetLabel} (HTTP ${propRes.status})`);
    }

    const xml = await propRes.text();
    const { files, subdirs } = parseWebdavPropfindXml(
      xml,
      baseUrl,
      current.url,
      current.relPrefix,
    );
    for (const file of files) {
      if (file.etag) serverSupportsEtags = true;
      entries.set(file.relPath, file);
      if (entries.size > limits.maxEntries) {
        throw new Error(
          `WebDAV listing exceeded safety limit of ${limits.maxEntries} entries`,
        );
      }
    }
    for (const dir of subdirs) {
      const dirUrlKey = dir.url.replace(/\/+$/, '');
      if (!visitedPaths.has(dir.relPath) && !visitedUrls.has(dirUrlKey)) {
        queue.push({ url: dir.url, relPrefix: dir.relPath, depth: current.depth + 1 });
      }
    }
  }

  return { entries, serverSupportsEtags };
}

/* -------------------------------------------------------------------------- */
/* Line-based Three-Way Merge (mirrors brulion-sync/src/merge.rs)             */
/* -------------------------------------------------------------------------- */

interface SplitText {
  lines: string[];
  eol: '\n' | '\r\n' | '';
  finalNewline: boolean;
}

function splitTextLines(text: string): SplitText {
  if (!text) {
    return { lines: [], eol: '', finalNewline: false };
  }
  const lf = (text.match(/\n/g) ?? []).length;
  const crlf = (text.match(/\r\n/g) ?? []).length;
  const eol: '\n' | '\r\n' | '' = lf > 0 ? (crlf * 2 >= lf ? '\r\n' : '\n') : '';
  const normalized = text.replace(/\r\n/g, '\n');
  const finalNewline = normalized.endsWith('\n');
  const body = finalNewline ? normalized.slice(0, -1) : normalized;
  return {
    lines: body.split('\n'),
    eol,
    finalNewline,
  };
}

function joinTextLines(lines: string[], eol: string, finalNewline: boolean): string {
  if (lines.length === 0) return '';
  const joined = lines.join(eol);
  return finalNewline ? `${joined}${eol}` : joined;
}

function arraysEqual(a: string[], b: string[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

/**
 * Returns matching index pairs `[ai, bi]` forming a longest common subsequence of `a` and `b`.
 * Trims common prefix/suffix first and caps DP memory at `MAX_DIFF_CELLS`.
 */
function lcsMatchPairs(a: string[], b: string[]): Array<[number, number]> {
  let prefix = 0;
  while (prefix < a.length && prefix < b.length && a[prefix] === b[prefix]) {
    prefix += 1;
  }
  let suffix = 0;
  while (
    suffix < a.length - prefix &&
    suffix < b.length - prefix &&
    a[a.length - 1 - suffix] === b[b.length - 1 - suffix]
  ) {
    suffix += 1;
  }

  const pairs: Array<[number, number]> = [];
  for (let i = 0; i < prefix; i += 1) {
    pairs.push([i, i]);
  }

  const midA = a.slice(prefix, a.length - suffix);
  const midB = b.slice(prefix, b.length - suffix);
  const n = midA.length;
  const m = midB.length;

  if (n > 0 && m > 0 && n * m <= MAX_DIFF_CELLS) {
    const stride = m + 1;
    const dp = new Int32Array((n + 1) * stride);
    for (let i = n - 1; i >= 0; i -= 1) {
      const rowOffset = i * stride;
      const nextRowOffset = (i + 1) * stride;
      const lineA = midA[i]!;
      for (let j = m - 1; j >= 0; j -= 1) {
        if (lineA === midB[j]!) {
          dp[rowOffset + j] = dp[nextRowOffset + j + 1]! + 1;
        } else {
          const down = dp[nextRowOffset + j]!;
          const right = dp[rowOffset + j + 1]!;
          dp[rowOffset + j] = down >= right ? down : right;
        }
      }
    }
    let i = 0;
    let j = 0;
    while (i < n && j < m) {
      if (midA[i] === midB[j]) {
        pairs.push([prefix + i, prefix + j]);
        i += 1;
        j += 1;
      } else if (dp[(i + 1) * stride + j]! >= dp[i * stride + j + 1]!) {
        i += 1;
      } else {
        j += 1;
      }
    }
  }

  for (let s = suffix - 1; s >= 0; s -= 1) {
    pairs.push([a.length - 1 - s, b.length - 1 - s]);
  }
  return pairs;
}

function unionLines(local: string[], remote: string[]): string[] {
  const matches = lcsMatchPairs(local, remote);
  const out: string[] = [];
  const localOnlyCounts = new Map<string, number>();

  let li = 0;
  let ri = 0;
  const segments: Array<{ common?: string[]; a: string[]; b: string[] }> = [];
  for (const [ml, mr] of matches) {
    if (li < ml || ri < mr) {
      const segA = local.slice(li, ml);
      const segB = remote.slice(ri, mr);
      for (const line of segA) {
        localOnlyCounts.set(line, (localOnlyCounts.get(line) ?? 0) + 1);
      }
      segments.push({ a: segA, b: segB });
    }
    segments.push({ common: [local[ml]!], a: [], b: [] });
    li = ml + 1;
    ri = mr + 1;
  }
  if (li < local.length || ri < remote.length) {
    const segA = local.slice(li);
    const segB = remote.slice(ri);
    for (const line of segA) {
      localOnlyCounts.set(line, (localOnlyCounts.get(line) ?? 0) + 1);
    }
    segments.push({ a: segA, b: segB });
  }

  for (const seg of segments) {
    if (seg.common) {
      out.push(...seg.common);
      continue;
    }
    out.push(...seg.a);
    for (const line of seg.b) {
      const remaining = localOnlyCounts.get(line) ?? 0;
      if (remaining > 0) {
        localOnlyCounts.set(line, remaining - 1);
      } else {
        out.push(line);
      }
    }
  }
  return out;
}

interface AddedLines {
  before: string[];
  after: string[];
}

function addedAround(base: string[], side: string[]): AddedLines | null {
  if (base.length === 0 || side.length <= base.length) return null;
  const extra = side.length - base.length;
  if (arraysEqual(side.slice(0, base.length), base)) {
    return { before: [], after: side.slice(base.length) };
  }
  if (arraysEqual(side.slice(extra), base)) {
    return { before: side.slice(0, extra), after: [] };
  }
  let found: AddedLines | null = null;
  for (let at = 1; at < extra; at += 1) {
    if (!arraysEqual(side.slice(at, at + base.length), base)) continue;
    if (found) return null;
    found = { before: side.slice(0, at), after: side.slice(at + base.length) };
  }
  return found;
}

function besideChange(base: string[], changed: string[], added: AddedLines): string[] | null {
  if (changed.length === 0) return null;
  const n = base.length;
  if (added.before.length === 0) {
    const na = added.after.length;
    if (changed.length >= na && arraysEqual(changed.slice(changed.length - na), added.after)) {
      return [...changed];
    }
    const core = Math.min(n, changed.length);
    return [...changed.slice(0, core), ...unionLines(changed.slice(core), added.after)];
  }
  if (added.after.length === 0) {
    const nb = added.before.length;
    if (changed.length >= nb && arraysEqual(changed.slice(0, nb), added.before)) {
      return [...changed];
    }
    const head = Math.max(0, changed.length - n);
    return [...unionLines(added.before, changed.slice(0, head)), ...changed.slice(head)];
  }
  if (changed.length !== n) return null;
  return [...added.before, ...changed, ...added.after];
}

function resolveDiff3Region(base: string[], local: string[], remote: string[]): string[] | null {
  if (arraysEqual(local, remote)) return [...local];
  if (arraysEqual(local, base)) return [...remote];
  if (arraysEqual(remote, base)) return [...local];
  if (base.length === 0) {
    return unionLines(local, remote);
  }
  const remoteAdded = addedAround(base, remote);
  if (remoteAdded) {
    const merged = besideChange(base, local, remoteAdded);
    if (merged) return merged;
  }
  const localAdded = addedAround(base, local);
  if (localAdded) {
    const merged = besideChange(base, remote, localAdded);
    if (merged) return merged;
  }
  return null;
}

export interface TextMerge3Result {
  clean: boolean;
  text: string;
}

/**
 * Line-based 3-way merge of `local` and `remote` relative to `base`.
 * Returns `{ clean: true, text }` when all changes merge cleanly (including non-overlapping edits
 * and pure concurrent insertions such as appending to a journal), or `{ clean: false, text }`
 * when overlapping regions conflict.
 */
export function mergeText3(base: string, local: string, remote: string): TextMerge3Result {
  if (local === remote || base === remote) {
    return { clean: true, text: local };
  }
  if (base === local) {
    return { clean: true, text: remote };
  }

  const o = splitTextLines(base);
  const a = splitTextLines(local);
  const b = splitTextLines(remote);

  // Map each base line index -> matching index in local & remote
  const baseToLocal = new Int32Array(o.lines.length).fill(-1);
  for (const [bi, li] of lcsMatchPairs(o.lines, a.lines)) {
    baseToLocal[bi] = li;
  }
  const baseToRemote = new Int32Array(o.lines.length).fill(-1);
  for (const [bi, ri] of lcsMatchPairs(o.lines, b.lines)) {
    baseToRemote[bi] = ri;
  }

  const mergedLines: string[] = [];
  let clean = true;
  let bo = 0;
  let bl = 0;
  let br = 0;

  for (let i = 0; i <= o.lines.length; i += 1) {
    const isSyncPoint =
      i === o.lines.length || (baseToLocal[i]! !== -1 && baseToRemote[i]! !== -1);
    if (!isSyncPoint) continue;

    const endO = i;
    const endL = i === o.lines.length ? a.lines.length : baseToLocal[i]!;
    const endR = i === o.lines.length ? b.lines.length : baseToRemote[i]!;

    if (endO > bo || endL > bl || endR > br) {
      const segO = o.lines.slice(bo, endO);
      const segL = a.lines.slice(bl, endL);
      const segR = b.lines.slice(br, endR);
      const resolved = resolveDiff3Region(segO, segL, segR);
      if (resolved) {
        mergedLines.push(...resolved);
      } else {
        clean = false;
        mergedLines.push(...segL);
      }
    }

    if (i < o.lines.length) {
      mergedLines.push(o.lines[i]!);
      bo = i + 1;
      bl = endL + 1;
      br = endR + 1;
    }
  }

  const finalNewline =
    a.lines.length === 0
      ? b.finalNewline
      : b.lines.length === 0
        ? a.finalNewline
        : a.finalNewline === o.finalNewline
          ? b.finalNewline
          : a.finalNewline;
  const eol = a.eol || b.eol || o.eol || '\n';
  return {
    clean,
    text: joinTextLines(mergedLines, eol, finalNewline),
  };
}

/* -------------------------------------------------------------------------- */
/* Conflict copy path generation (matches brulion_util::parse_syncthing_conflict) */
/* -------------------------------------------------------------------------- */

function splitExtension(relPath: string): { stem: string; ext: string } {
  const slash = relPath.lastIndexOf('/');
  const base = slash >= 0 ? relPath.slice(slash + 1) : relPath;
  const dot = base.lastIndexOf('.');
  if (dot > 0) {
    const extLen = base.length - dot;
    return {
      stem: relPath.slice(0, relPath.length - extLen),
      ext: relPath.slice(relPath.length - extLen),
    };
  }
  return { stem: relPath, ext: '' };
}

function formatConflictTimestamp(date: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0');
  const y = String(date.getFullYear()).padStart(4, '0');
  const mo = pad(date.getMonth() + 1);
  const d = pad(date.getDate());
  const h = pad(date.getHours());
  const mi = pad(date.getMinutes());
  const s = pad(date.getSeconds());
  return `${y}${mo}${d}-${h}${mi}${s}`;
}

function buildUniqueConflictCopyPath(
  relPath: string,
  takenPaths: Set<string>,
  nowFn: () => Date,
): string {
  const { stem, ext } = splitExtension(relPath);
  const baseMs = nowFn().getTime();
  for (let offsetSec = 0; offsetSec < 10_000; offsetSec += 1) {
    const stamp = formatConflictTimestamp(new Date(baseMs + offsetSec * 1000));
    // Matches `brulion_util::paths::parse_syncthing_conflict`:
    // `^(.*)\.sync-conflict-(\d{8})-(\d{6})-([A-Z0-9]{7})(\.[^./]*)?$`
    const candidate = `${stem}.sync-conflict-${stamp}-BROWSER${ext}`;
    if (!takenPaths.has(candidate)) {
      takenPaths.add(candidate);
      return candidate;
    }
  }
  const fallback = `${stem}.sync-conflict-${formatConflictTimestamp(new Date())}-BROWSER${ext}`;
  takenPaths.add(fallback);
  return fallback;
}

/* -------------------------------------------------------------------------- */
/* Persistent scope state                                                     */
/* -------------------------------------------------------------------------- */

function scopeKey(vaultPath: string, baseUrl: string): string {
  return `${vaultPath.replace(/\/+$/, '') || '/brulion-web'}::${baseUrl.replace(/\/+$/, '')}`;
}

function loadScopeState(key: string): BrowserSyncScopeState {
  const store = readJson<PersistedSyncStateStore>(KEY_SYNC_STATE_V2, {});
  const existing = store[key];
  if (existing && existing.version === 2 && existing.files && typeof existing.files === 'object') {
    return {
      version: 2,
      files: { ...existing.files },
      pendingDeletions: Array.isArray(existing.pendingDeletions)
        ? existing.pendingDeletions
            .filter((d): d is SyncDeletionItemDto => Boolean(d && typeof d.path === 'string'))
            .map((d) => ({
              path: d.path,
              direction: d.direction === 'remote' ? 'remote' : 'local',
            }))
        : [],
      lastSyncedAt: existing.lastSyncedAt,
    };
  }
  return { version: 2, files: {}, pendingDeletions: [] };
}

function saveScopeState(key: string, state: BrowserSyncScopeState): void {
  const store = readJson<PersistedSyncStateStore>(KEY_SYNC_STATE_V2, {});
  store[key] = state;
  if (writeJson(KEY_SYNC_STATE_V2, store)) {
    return;
  }
  // If browser storage quota is exceeded, strip cached baseText fields while preserving hashes & ETags
  const strippedFiles: Record<string, SyncBaseEntry> = {};
  for (const [path, meta] of Object.entries(state.files)) {
    strippedFiles[path] = {
      contentHash: meta.contentHash,
      etag: meta.etag,
      ...(meta.lastModified ? { lastModified: meta.lastModified } : {}),
      size: meta.size,
      kind: meta.kind,
    };
  }
  store[key] = { ...state, files: strippedFiles };
  writeJson(KEY_SYNC_STATE_V2, store);
}

/* -------------------------------------------------------------------------- */
/* Vault backends (WasmBridge direct binary I/O vs BrulionClient RPC fallback) */
/* -------------------------------------------------------------------------- */

function hasWasmVaultFileApi(
  bridge: WasmBridge | undefined,
): bridge is WasmBridge &
  Required<
    Pick<
      WasmBridge,
      'listVaultFiles' | 'readVaultFile' | 'writeVaultFile' | 'deleteVaultFile' | 'reloadVault'
    >
  > {
  return Boolean(
    bridge &&
      typeof bridge.listVaultFiles === 'function' &&
      typeof bridge.readVaultFile === 'function' &&
      typeof bridge.writeVaultFile === 'function' &&
      typeof bridge.deleteVaultFile === 'function' &&
      typeof bridge.reloadVault === 'function',
  );
}

function extractPageMarkdown(detail: { content?: string; blocks?: Array<{ text: string }> }): string {
  if (typeof detail.content === 'string') {
    return detail.content;
  }
  return (detail.blocks ?? []).map((b) => `- ${b.text}`).join('\n');
}

function resolveRpcPageRelativePath(page: TreePageRef, folderId: string): string | null {
  const normId = page.id.normalize('NFC').replace(/\\/g, '/').replace(/^\/+/, '');
  if (isMarkdownPath(normId)) {
    return normalizeSyncPath(normId);
  }
  let dir = '';
  const trimmedFolder = folderId.trim();
  if (
    trimmedFolder === '' ||
    trimmedFolder === 'root' ||
    trimmedFolder === 'pages' ||
    trimmedFolder === 'folder-pages' ||
    trimmedFolder === 'folder-notes'
  ) {
    dir = '';
  } else if (trimmedFolder === 'folder-projects') {
    dir = 'Projekty';
  } else if (trimmedFolder === 'folder-journals' || page.isJournal) {
    dir = 'journals';
  } else if (trimmedFolder === 'folder-templates') {
    dir = 'templates';
  } else {
    dir = trimmedFolder.replace(/^folder:/, '').trim();
  }
  const cleanTitle = page.title.normalize('NFC').replace(/[/\\]/g, '_').trim() || 'note';
  const fileName = isMarkdownPath(cleanTitle) ? cleanTitle : `${cleanTitle}.md`;
  return normalizeSyncPath(dir ? `${dir}/${fileName}` : fileName);
}

async function createSyncVaultBackend(
  client: BrulionClient | null,
): Promise<SyncVaultBackend | null> {
  const bridge = getGlobalWasmBridge();
  if (hasWasmVaultFileApi(bridge)) {
    let vaultPath = '/brulion-web';
    try {
      const rawStatus = await bridge.rpc('vault.status', '{}');
      const status = JSON.parse(rawStatus) as { open?: boolean; path?: string; isDocsVault?: boolean };
      if (status.isDocsVault) {
        throw new Error('Cannot sync the read-only documentation notebook.');
      }
      if (typeof status.path === 'string' && status.path.trim().length > 0) {
        vaultPath = status.path.trim();
      }
    } catch (err) {
      if (err instanceof Error && /documentation notebook/i.test(err.message)) {
        throw err;
      }
    }

    let dirty = false;
    return {
      vaultPath,
      supportsBinary: true,
      async listFiles() {
        const raw = bridge.listVaultFiles();
        const entries = JSON.parse(raw) as Array<{ path: string; size: number; mtime: number }>;
        const files = new Map<string, LocalVaultFile>();
        for (const entry of entries) {
          const norm = normalizeSyncPath(entry.path);
          if (!norm || !isSyncableBrowserPath(norm)) continue;
          const bytes = bridge.readVaultFile(norm);
          if (!bytes) continue;
          const rawCopy = new Uint8Array(bytes);
          const text = isSyncTextPath(norm) ? decodeStrictUtf8(rawCopy) : null;
          files.set(norm, {
            relPath: norm,
            bytes: rawCopy,
            hash: contentHashBytes(rawCopy),
            text,
            kind: text !== null ? 'text' : 'binary',
          });
        }
        return { files, skippedLocalPaths: [] };
      },
      async readCurrentHash(relPath: string) {
        const bytes = bridge.readVaultFile(relPath);
        return bytes ? contentHashBytes(new Uint8Array(bytes)) : null;
      },
      async writeFile(relPath: string, bytes: Uint8Array) {
        bridge.writeVaultFile(relPath, bytes);
        dirty = true;
      },
      async deleteFile(relPath: string) {
        const removed = bridge.deleteVaultFile(relPath);
        if (removed) dirty = true;
        return removed;
      },
      async finalize() {
        if (dirty) {
          bridge.reloadVault();
        }
      },
    };
  }

  if (!client) {
    return null;
  }

  let vaultPath = '/brulion-web';
  try {
    const status = await client.call('vault.status', {});
    if (status.isDocsVault) {
      throw new Error('Cannot sync the read-only documentation notebook.');
    }
    if (status.path && status.path.trim().length > 0) {
      vaultPath = status.path.trim();
    }
  } catch (err) {
    if (err instanceof Error && /documentation notebook/i.test(err.message)) {
      throw err;
    }
  }

  const pageIdByRelPath = new Map<string, string>();
  const ensuredFolders = new Set<string>();

  return {
    vaultPath,
    supportsBinary: false,
    async listFiles() {
      pageIdByRelPath.clear();
      ensuredFolders.clear();
      const tree = await client.call('tree.list', {});
      const files = new Map<string, LocalVaultFile>();
      const seenPageIds = new Set<string>();
      const encoder = new TextEncoder();

      for (const folder of tree.folders) {
        if (folder.id) {
          ensuredFolders.add(folder.id);
        }
        for (const page of folder.pages) {
          if (seenPageIds.has(page.id)) continue;
          seenPageIds.add(page.id);
          const relPath = resolveRpcPageRelativePath(page, folder.id);
          if (!relPath || !isSyncableBrowserPath(relPath)) continue;
          const detail = await client.call('page.read', { pageId: page.id });
          const body = extractPageMarkdown(detail);
          const bytes = encoder.encode(body);
          pageIdByRelPath.set(relPath, page.id);
          files.set(relPath, {
            relPath,
            bytes,
            hash: contentHashBytes(bytes),
            text: body,
            kind: 'text',
            pageId: page.id,
          });
        }
      }

      const skippedLocalPaths: string[] = [];
      try {
        const attRes = await client.call('attachments.list', {});
        for (const item of attRes.items ?? []) {
          const norm = normalizeSyncPath(item.path);
          if (norm && isSyncableBrowserPath(norm) && !isMarkdownPath(norm)) {
            skippedLocalPaths.push(norm);
          }
        }
      } catch {
        // Optional RPC in minimal mocks
      }

      return { files, skippedLocalPaths };
    },
    async readCurrentHash(relPath: string) {
      let pageId = pageIdByRelPath.get(relPath);
      if (!pageId) {
        // Not seen at listing time: it may have been created since.
        const tree = await client.call('tree.list', {});
        for (const folder of tree.folders) {
          const hit = folder.pages.find(
            (page) => resolveRpcPageRelativePath(page, folder.id) === relPath,
          );
          if (hit) {
            pageId = hit.id;
            break;
          }
        }
        if (!pageId) return null;
      }
      let detail;
      try {
        detail = await client.call('page.read', { pageId });
      } catch {
        return null;
      }
      return contentHashBytes(new TextEncoder().encode(extractPageMarkdown(detail)));
    },
    async writeFile(relPath: string, bytes: Uint8Array) {
      const content = decodeStrictUtf8(bytes);
      if (content === null) {
        throw new Error(`Cannot write binary file "${relPath}" via RPC-only fallback`);
      }
      const existingId = pageIdByRelPath.get(relPath);
      if (existingId) {
        await client.call('page.write', { pageId: existingId, content });
        return;
      }

      const slash = relPath.lastIndexOf('/');
      const dir = slash >= 0 ? relPath.slice(0, slash) : '';
      const fileName = slash >= 0 ? relPath.slice(slash + 1) : relPath;
      const stem = fileName.replace(/\.(md|markdown)$/i, '');

      if (dir && !ensuredFolders.has(dir) && dir !== 'journals' && dir !== 'templates') {
        try {
          await client.call('folder.create', { name: dir });
        } catch {
          // Folder may already exist or be a system folder
        }
        ensuredFolders.add(dir);
      }

      const created = await client.call('page.create', {
        title: stem,
        folderId: dir || 'root',
      });
      await client.call('page.write', { pageId: created.id, content });
      pageIdByRelPath.set(relPath, created.id);
    },
    async deleteFile(relPath: string) {
      const existingId = pageIdByRelPath.get(relPath);
      if (!existingId) return false;
      const res = await client.call('page.delete', { pageId: existingId });
      pageIdByRelPath.delete(relPath);
      return Boolean(res.deleted);
    },
    async finalize() {
      // RPC mutations already emit vault.changed
    },
  };
}

/* -------------------------------------------------------------------------- */
/* Sync decision table & guard (mirrors brulion-sync/src/syncengine.rs)       */
/* -------------------------------------------------------------------------- */

type SyncPlanAction =
  | 'noop'
  | 'upload'
  | 'download'
  | 'reconcile'
  | 'delete-local'
  | 'delete-remote'
  | 'forget';

function isRemoteEntryChanged(remote: WebdavRemoteEntry, base: SyncBaseEntry): boolean {
  if (remote.etag && base.etag) {
    return remote.etag !== base.etag;
  }
  if (remote.etag && !base.etag) {
    return true;
  }
  if (remote.lastModified && base.lastModified && remote.lastModified !== base.lastModified) {
    return true;
  }
  if (typeof remote.size === 'number' && remote.size !== base.size) {
    return true;
  }
  return false;
}

function planSyncAction(
  hasLocal: boolean,
  hasRemote: boolean,
  base: SyncBaseEntry | undefined,
  localChanged: boolean,
  remoteChanged: boolean,
): SyncPlanAction {
  if (!base) {
    if (hasLocal && hasRemote) return 'reconcile';
    if (hasLocal) return 'upload';
    if (hasRemote) return 'download';
    return 'forget';
  }
  if (hasLocal && hasRemote) {
    if (localChanged && remoteChanged) return 'reconcile';
    if (localChanged) return 'upload';
    if (remoteChanged) return 'download';
    return 'noop';
  }
  if (hasLocal) {
    return localChanged ? 'upload' : 'delete-local';
  }
  if (hasRemote) {
    return remoteChanged ? 'download' : 'delete-remote';
  }
  return 'forget';
}

function tripsMassDeletionGuard(deletions: number, sideFiles: number): boolean {
  if (deletions <= 0) return false;
  if (deletions >= sideFiles && deletions >= EMPTY_SIDE_GUARD_MIN) {
    return true;
  }
  return deletions >= MASS_DELETION_MIN_FILES && deletions > sideFiles * MASS_DELETION_RATIO;
}

function makeBaseEntry(
  bytes: Uint8Array,
  text: string | null,
  etag: string,
  lastModified?: string,
): SyncBaseEntry {
  const entry: SyncBaseEntry = {
    contentHash: contentHashBytes(bytes),
    etag: normalizeWebdavEtag(etag),
    ...(lastModified ? { lastModified } : {}),
    size: bytes.byteLength,
    kind: text !== null ? 'text' : 'binary',
  };
  if (text !== null && text.length <= MAX_BASE_TEXT_CHARS) {
    entry.baseText = text;
  }
  return entry;
}

/* -------------------------------------------------------------------------- */
/* Low-level WebDAV HTTP operations                                           */
/* -------------------------------------------------------------------------- */

async function ensureRemoteParentDirs(
  baseUrl: string,
  relPath: string,
  authHeaders: Record<string, string>,
  ensuredDirs: Set<string>,
  signal: AbortSignal,
): Promise<void> {
  const parts = relPath.split('/');
  if (parts.length <= 1) return;
  let dirAcc = '';
  for (let i = 0; i < parts.length - 1; i += 1) {
    dirAcc = dirAcc ? `${dirAcc}/${parts[i]!}` : parts[i]!;
    if (ensuredDirs.has(dirAcc)) continue;
    ensuredDirs.add(dirAcc);
    if (signal.aborted) throw new Error('Sync cancelled');
    const res = await fetch(`${baseUrl}/${encodeRelativeUrlPath(dirAcc)}`, {
      method: 'MKCOL',
      headers: authHeaders,
      signal,
    });
    // 201 Created, 200/204 OK, 301/405 already exists
    if (
      !res.ok &&
      res.status !== 201 &&
      res.status !== 204 &&
      res.status !== 301 &&
      res.status !== 405
    ) {
      throw new Error(`WebDAV MKCOL failed for "${dirAcc}" (HTTP ${res.status})`);
    }
  }
}

interface RemoteFetchedFile {
  bytes: Uint8Array;
  text: string | null;
  hash: string;
  etag: string;
  lastModified?: string;
}

async function fetchRemoteFile(
  url: string,
  relPath: string,
  authHeaders: Record<string, string>,
  signal: AbortSignal,
  fallbackEtag = '',
  fallbackLm?: string,
): Promise<RemoteFetchedFile> {
  if (signal.aborted) throw new Error('Sync cancelled');
  const res = await fetch(url, {
    method: 'GET',
    headers: authHeaders,
    signal,
  });
  if (!res.ok) {
    throw new Error(`WebDAV GET failed for ${relPath} (HTTP ${res.status})`);
  }
  const bytes = new Uint8Array(await res.arrayBuffer());
  const text = isSyncTextPath(relPath) ? decodeStrictUtf8(bytes) : null;
  return {
    bytes,
    text,
    hash: contentHashBytes(bytes),
    etag: normalizeWebdavEtag(res.headers?.get('etag')) || normalizeWebdavEtag(fallbackEtag),
    lastModified: res.headers?.get('last-modified') ?? fallbackLm,
  };
}

interface ConditionalPutResult {
  preconditionFailed: boolean;
  etag: string;
  lastModified?: string;
}

async function putRemoteFileConditional(
  baseUrl: string,
  relPath: string,
  bytes: Uint8Array,
  authHeaders: Record<string, string>,
  ensuredDirs: Set<string>,
  signal: AbortSignal,
  condition: { kind: 'if-none-match' } | { kind: 'if-match'; etag: string } | { kind: 'none' },
  serverSupportsEtags: boolean,
): Promise<ConditionalPutResult> {
  await ensureRemoteParentDirs(baseUrl, relPath, authHeaders, ensuredDirs, signal);
  if (signal.aborted) throw new Error('Sync cancelled');

  const putHeaders: Record<string, string> = {
    ...authHeaders,
    'Content-Type': guessContentType(relPath),
  };
  if (condition.kind === 'if-none-match') {
    putHeaders['If-None-Match'] = '*';
  } else if (condition.kind === 'if-match') {
    const quoted = quoteEtag(condition.etag);
    if (quoted) {
      putHeaders['If-Match'] = quoted;
    }
  }

  const url = `${baseUrl}/${encodeRelativeUrlPath(relPath)}`;
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  const putRes = await fetch(url, {
    method: 'PUT',
    headers: putHeaders,
    body: copy,
    signal,
  });

  if (putRes.status === 412) {
    return { preconditionFailed: true, etag: '' };
  }
  if (!putRes.ok && putRes.status !== 201 && putRes.status !== 204) {
    throw new Error(`WebDAV PUT failed for ${relPath} (HTTP ${putRes.status})`);
  }

  let etag = normalizeWebdavEtag(putRes.headers?.get('etag'));
  let lastModified = putRes.headers?.get('last-modified') ?? undefined;

  if (!etag && serverSupportsEtags && !signal.aborted) {
    try {
      const headRes = await fetch(url, {
        method: 'HEAD',
        headers: authHeaders,
        signal,
      });
      if (headRes.ok) {
        etag = normalizeWebdavEtag(headRes.headers?.get('etag'));
        lastModified = headRes.headers?.get('last-modified') ?? lastModified;
      }
    } catch {
      // Optional ETag probe after PUT
    }
  }

  return { preconditionFailed: false, etag, lastModified };
}

/* -------------------------------------------------------------------------- */
/* Public Browser Sync Config & Connection API                                */
/* -------------------------------------------------------------------------- */

export function getBrowserSyncConfig(): SyncConfigDto {
  const stored = readJson<Partial<SyncConfigDto>>(KEY_SYNC_CFG, {});
  const provider =
    stored.provider === 'nextcloud' || stored.provider === 'webdav' || stored.provider === 'folder'
      ? stored.provider
      : 'local';
  const serverUrl = stored.serverUrl ?? '';
  const secret = storedSyncPassword(provider, serverUrl);
  const e2eSecret = readSecret(KEY_SYNC_E2E_SECRET);
  return {
    provider,
    serverUrl,
    remoteFolder: stored.remoteFolder ?? 'Brulion',
    username: stored.username ?? '',
    hasPassword: Boolean(secret),
    localFolder: stored.localFolder ?? '',
    e2eEnabled: Boolean(stored.e2eEnabled),
    hasE2ePassphrase: Boolean(e2eSecret),
    syncIntervalMinutes: stored.syncIntervalMinutes ?? 0,
  };
}

export function saveBrowserSyncConfig(payload: SaveSyncConfigPayload): SyncConfigDto {
  const serverUrl = payload.serverUrl.trim();
  const destination = syncPasswordDestination(payload.provider, serverUrl);
  const rawPassword =
    typeof payload.password === 'string' && payload.password.length > 0 ? payload.password : '';
  // Never carry a stored password over to a different provider, origin, or malformed URL.
  const password =
    payload.clearPassword || destination === null
      ? ''
      : rawPassword || storedSyncPassword(payload.provider, serverUrl);
  writeBoundSecret(KEY_SYNC_SECRET, password, destination);
  writeSecret(KEY_SYNC_E2E_SECRET, payload.e2ePassphrase, payload.clearE2ePassphrase);
  const next: SyncConfigDto = {
    provider: payload.provider,
    serverUrl,
    remoteFolder: payload.remoteFolder.trim(),
    username: payload.username.trim(),
    hasPassword: Boolean(password),
    localFolder: payload.localFolder.trim(),
    e2eEnabled: Boolean(payload.e2eEnabled),
    hasE2ePassphrase: Boolean(readSecret(KEY_SYNC_E2E_SECRET)),
    syncIntervalMinutes: Math.max(0, Math.floor(payload.syncIntervalMinutes ?? 0)),
  };
  writeJson(KEY_SYNC_CFG, next);
  return next;
}

export async function browserTestSyncConnection(
  payload?: SaveSyncConfigPayload,
): Promise<SyncTestResult> {
  const saved = getBrowserSyncConfig();
  const cfg = payload
    ? {
        ...saved,
        provider: payload.provider,
        serverUrl: payload.serverUrl.trim(),
        remoteFolder: payload.remoteFolder.trim(),
        username: payload.username.trim(),
        localFolder: payload.localFolder.trim(),
        e2eEnabled: Boolean(payload.e2eEnabled),
        syncIntervalMinutes: Math.max(0, Math.floor(payload.syncIntervalMinutes ?? 0)),
      }
    : saved;
  if (cfg.provider !== 'nextcloud' && cfg.provider !== 'webdav') {
    return { ok: true, message: 'Browser offline vault active (IndexedDB).' };
  }
  if (!cfg.serverUrl) {
    return { ok: false, message: 'Server URL is required for WebDAV/Nextcloud sync.' };
  }
  const url = buildWebdavUrl(cfg);
  const targetOrigin = httpOrigin(url);
  const storedPassword =
    targetOrigin !== null && targetOrigin === httpOrigin(cfg.serverUrl)
      ? storedSyncPassword(cfg.provider, cfg.serverUrl)
      : '';
  const password = payload?.clearPassword
    ? ''
    : typeof payload?.password === 'string' && payload.password.length > 0
      ? payload.password
      : storedPassword;
  const headers: Record<string, string> = { Depth: '0' };
  if (cfg.username && password) {
    headers.Authorization = `Basic ${base64EncodeUtf8(`${cfg.username}:${password}`)}`;
  }
  try {
    const res = await fetch(url, { method: 'PROPFIND', headers });
    if (res.ok || res.status === 207) {
      return { ok: true, message: `Connected (${res.status})`, resolvedUrl: url };
    }
    return { ok: false, message: `Server returned HTTP ${res.status}`, resolvedUrl: url };
  } catch (err) {
    return { ok: false, message: formatCorsOrFetchError(err, 'WebDAV'), resolvedUrl: url };
  }
}

/* -------------------------------------------------------------------------- */
/* Cancel & Deletion Guard Public API                                         */
/* -------------------------------------------------------------------------- */

export function browserCancelWebdavSync(): boolean {
  if (!activeSyncRun) return false;
  activeSyncRun.cancelled = true;
  activeSyncRun.controller.abort();
  return true;
}

async function resolveCurrentScopeKey(client: BrulionClient | null): Promise<string | null> {
  const cfg = getBrowserSyncConfig();
  if ((cfg.provider !== 'nextcloud' && cfg.provider !== 'webdav') || !cfg.serverUrl) {
    return null;
  }
  const baseUrl = buildWebdavUrl(cfg);
  const bridge = getGlobalWasmBridge();
  let vaultPath = '/brulion-web';
  if (bridge) {
    try {
      const status = JSON.parse(await bridge.rpc('vault.status', '{}')) as { path?: string };
      if (typeof status.path === 'string' && status.path.trim()) {
        vaultPath = status.path.trim();
      }
    } catch {
      // fallback to default
    }
  } else if (client) {
    try {
      const status = await client.call('vault.status', {});
      if (status.path?.trim()) vaultPath = status.path.trim();
    } catch {
      // fallback to default
    }
  }
  return scopeKey(vaultPath, baseUrl);
}

function browserSyncProviderLabel(): string {
  const cfg = getBrowserSyncConfig();
  return cfg.provider === 'nextcloud'
    ? 'Nextcloud (Web)'
    : cfg.provider === 'webdav'
      ? 'WebDAV (Web)'
      : 'Browser IndexedDB';
}

export async function browserGetPendingSyncDeletions(
  client: BrulionClient | null = getActiveBrowserClient(),
): Promise<SyncDeletionItemDto[]> {
  const key = await resolveCurrentScopeKey(client);
  if (!key) return [];
  return loadScopeState(key).pendingDeletions;
}

function deletionKey(item: SyncDeletionItemDto): string {
  return `${item.direction}\u0000${item.path}`;
}

/** Whether two deletion lists hold the same paths in the same directions (any order). */
function sameDeletionList(a: SyncDeletionItemDto[], b: SyncDeletionItemDto[]): boolean {
  if (a.length !== b.length) return false;
  const left = a.map(deletionKey).sort();
  const right = b.map(deletionKey).sort();
  return left.every((key, i) => key === right[i]);
}

/**
 * Resolves a paused deletion guard. `'allow'` deletes only `expected` — the list the guard
 * showed (or, when omitted, the list held back for this notebook) — and only while a fresh pass
 * would make exactly those deletions.
 */
export async function browserResolveSyncDeletionGuard(
  decision: 'allow' | 'keep' | 'cancel',
  client: BrulionClient | null = getActiveBrowserClient(),
  expected?: SyncDeletionItemDto[],
): Promise<SyncRunResult> {
  if (decision === 'cancel') {
    const pending = await browserGetPendingSyncDeletions(client);
    const providerLabel = browserSyncProviderLabel();
    return {
      ok: false,
      state: pending.length > 0 ? 'conflict' : 'local',
      provider: providerLabel,
      lastSyncedAt: '—',
      uploaded: 0,
      downloaded: 0,
      deleted: 0,
      merged: 0,
      conflicts: 0,
      message:
        pending.length > 0
          ? `Sync paused: ${pending.length} deletions held back by safety guard`
          : 'Sync cancelled',
      encrypted: false,
      needsConfirmation: pending.length > 0,
      pendingDeletions: pending,
    };
  }
  if (decision === 'allow') {
    const approved = expected ?? (await browserGetPendingSyncDeletions(client));
    if (approved.length === 0) {
      return {
        ok: false,
        state: 'local',
        provider: browserSyncProviderLabel(),
        lastSyncedAt: '—',
        uploaded: 0,
        downloaded: 0,
        deleted: 0,
        merged: 0,
        conflicts: 0,
        message: 'No deletions are waiting for confirmation; sync again to review them',
        encrypted: false,
        needsConfirmation: false,
        pendingDeletions: [],
      };
    }
    return browserRunWebdavSync(client, { confirmDeletions: true, expectedDeletions: approved });
  }
  return browserRunWebdavSync(client, { startOver: true });
}

/* -------------------------------------------------------------------------- */
/* Main Browser WebDAV Sync Execution                                         */
/* -------------------------------------------------------------------------- */

export async function browserRunWebdavSync(
  client: BrulionClient | null = getActiveBrowserClient(),
  options: BrowserSyncRunOptions = {},
): Promise<SyncRunResult> {
  const cfg = getBrowserSyncConfig();
  const stamp = new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  const providerLabel =
    cfg.provider === 'nextcloud' ? 'Nextcloud (Web)' : 'WebDAV (Web)';

  if (cfg.provider !== 'nextcloud' && cfg.provider !== 'webdav') {
    return {
      ok: true,
      state: 'local',
      provider: 'Browser IndexedDB',
      lastSyncedAt: stamp,
      uploaded: 0,
      downloaded: 0,
      deleted: 0,
      merged: 0,
      conflicts: 0,
      message: 'Stored locally in browser IndexedDB',
      encrypted: false,
      needsConfirmation: false,
      pendingDeletions: [],
    };
  }
  if (cfg.e2eEnabled) {
    const errorMsg =
      'End-to-end encrypted (E2EE) WebDAV sync requires the native desktop or Android app. Browser sync refused to upload plaintext notes.';
    return {
      ok: false,
      state: 'offline',
      provider: providerLabel,
      lastSyncedAt: '—',
      uploaded: 0,
      downloaded: 0,
      deleted: 0,
      merged: 0,
      conflicts: 0,
      message: errorMsg,
      error: errorMsg,
      encrypted: false,
      needsConfirmation: false,
      pendingDeletions: [],
    };
  }
  if (!cfg.serverUrl) {
    return {
      ok: false,
      state: 'offline',
      provider: cfg.provider,
      lastSyncedAt: '—',
      uploaded: 0,
      downloaded: 0,
      deleted: 0,
      merged: 0,
      conflicts: 0,
      message: 'Configure a WebDAV/Nextcloud server URL first.',
      encrypted: false,
      needsConfirmation: false,
      pendingDeletions: [],
    };
  }
  if (activeSyncRun) {
    const errorMsg = 'Synchronization is already in progress.';
    return {
      ok: false,
      state: 'offline',
      provider: providerLabel,
      lastSyncedAt: '—',
      uploaded: 0,
      downloaded: 0,
      deleted: 0,
      merged: 0,
      conflicts: 0,
      message: errorMsg,
      error: errorMsg,
      encrypted: false,
      needsConfirmation: false,
      pendingDeletions: [],
    };
  }

  const runHandle: ActiveSyncController = {
    controller: new AbortController(),
    cancelled: false,
  };
  activeSyncRun = runHandle;

  const baseUrl = buildWebdavUrl(cfg);
  const targetOrigin = httpOrigin(baseUrl);
  const password =
    targetOrigin !== null && targetOrigin === httpOrigin(cfg.serverUrl)
      ? storedSyncPassword(cfg.provider, cfg.serverUrl)
      : '';
  const authHeaders: Record<string, string> = {};
  if (cfg.username && password) {
    authHeaders.Authorization = `Basic ${base64EncodeUtf8(`${cfg.username}:${password}`)}`;
  }

  let uploaded = 0;
  let downloaded = 0;
  let deleted = 0;
  let merged = 0;
  let conflicts = 0;
  const skippedPathSet = new Set<string>();

  let vault: SyncVaultBackend | null = null;
  let currentScopeKey = '';
  let nextState: BrowserSyncScopeState | null = null;

  try {
    vault = await createSyncVaultBackend(client);
    const { entries: remoteEntries, serverSupportsEtags } = await listRemoteWebdavEntries(
      baseUrl,
      authHeaders,
      runHandle.controller.signal,
      {
        maxDirs: options.maxDirs ?? DEFAULT_MAX_REMOTE_DIRS,
        maxDepth: options.maxDepth ?? DEFAULT_MAX_REMOTE_DEPTH,
        maxEntries: options.maxEntries ?? DEFAULT_MAX_REMOTE_ENTRIES,
      },
    );

    if (!vault) {
      return {
        ok: true,
        state: 'synced',
        provider: providerLabel,
        lastSyncedAt: stamp,
        uploaded: 0,
        downloaded: 0,
        deleted: 0,
        merged: 0,
        conflicts: 0,
        message: 'Connected to WebDAV (no open browser notebook)',
        encrypted: false,
        needsConfirmation: false,
        pendingDeletions: [],
      };
    }

    currentScopeKey = scopeKey(vault.vaultPath, baseUrl);
    const prevState = loadScopeState(currentScopeKey);
    nextState = {
      version: 2,
      files: { ...prevState.files },
      pendingDeletions: [],
      lastSyncedAt: new Date().toISOString(),
    };

    const { files: localFiles, skippedLocalPaths } = await vault.listFiles();
    for (const p of skippedLocalPaths) {
      skippedPathSet.add(p);
    }

    // Filter out non-markdown remote files when running in RPC-only mode (and explicitly report them!)
    const activeRemoteEntries = new Map<string, WebdavRemoteEntry>();
    for (const [relPath, entry] of remoteEntries) {
      if (!vault.supportsBinary && !isMarkdownPath(relPath)) {
        skippedPathSet.add(relPath);
        continue;
      }
      activeRemoteEntries.set(relPath, entry);
    }

    const ensuredDirs = new Set<string>();
    const takenPaths = new Set<string>([...localFiles.keys(), ...activeRemoteEntries.keys()]);
    const nowFn = options.now ?? (() => new Date());

    // Re-check a local file right before the sync writes or deletes it: the user may have
    // edited, created or removed it during the network round trips since `listFiles()`
    // (mirrors `check_local_unchanged` in brulion-sync's syncrun.rs). When it changed, the
    // path is left alone and its sync state is not advanced, so the next run picks it up.
    const localUnchanged = async (relPath: string): Promise<boolean> => {
      const expected = localFiles.get(relPath)?.hash ?? null;
      return (await vault!.readCurrentHash(relPath)) === expected;
    };

    // Helper: reconcile a file where both sides exist and differ (or after HTTP 412)
    const reconcileFile = async (
      relPath: string,
      local: LocalVaultFile,
      initialRemote: RemoteFetchedFile | null,
      baseEntry: SyncBaseEntry | undefined,
    ): Promise<void> => {
      const url = `${baseUrl}/${encodeRelativeUrlPath(relPath)}`;
      let currentLocal = local;
      let currentRemote = initialRemote;

      for (let attempt = 0; attempt < MAX_MERGE_ATTEMPTS; attempt += 1) {
        if (runHandle.controller.signal.aborted) {
          throw new Error('Sync cancelled');
        }
        const remote =
          currentRemote ??
          (await fetchRemoteFile(
            url,
            relPath,
            authHeaders,
            runHandle.controller.signal,
            activeRemoteEntries.get(relPath)?.etag,
            activeRemoteEntries.get(relPath)?.lastModified,
          ));
        currentRemote = null;

        if (!(await localUnchanged(relPath))) {
          return;
        }

        if (remote.hash === currentLocal.hash) {
          nextState!.files[relPath] = makeBaseEntry(
            currentLocal.bytes,
            currentLocal.text,
            remote.etag,
            remote.lastModified,
          );
          return;
        }

        // Attempt clean 3-way merge when both are valid UTF-8 text and we have a common base
        if (
          currentLocal.text !== null &&
          remote.text !== null &&
          baseEntry &&
          typeof baseEntry.baseText === 'string'
        ) {
          const mergeOutcome = mergeText3(baseEntry.baseText, currentLocal.text, remote.text);
          if (mergeOutcome.clean) {
            const mergedBytes = new TextEncoder().encode(mergeOutcome.text);
            const putRes = await putRemoteFileConditional(
              baseUrl,
              relPath,
              mergedBytes,
              authHeaders,
              ensuredDirs,
              runHandle.controller.signal,
              remote.etag ? { kind: 'if-match', etag: remote.etag } : { kind: 'none' },
              serverSupportsEtags,
            );
            if (putRes.preconditionFailed) {
              continue;
            }
            if (!(await localUnchanged(relPath))) {
              return;
            }
            await vault!.writeFile(relPath, mergedBytes);
            nextState!.files[relPath] = makeBaseEntry(
              mergedBytes,
              mergeOutcome.text,
              putRes.etag || remote.etag,
              putRes.lastModified ?? remote.lastModified,
            );
            merged += 1;
            return;
          }
        }

        // Real conflict (or no common base / binary divergence):
        // 1. Save the remote version safely locally as a deterministic `.sync-conflict-...-BROWSER.<ext>` copy.
        const conflictPath = buildUniqueConflictCopyPath(relPath, takenPaths, nowFn);
        await vault!.writeFile(conflictPath, remote.bytes);

        // 2. Keep the local version at the original path and upload conditionally with If-Match.
        const putOriginal = await putRemoteFileConditional(
          baseUrl,
          relPath,
          currentLocal.bytes,
          authHeaders,
          ensuredDirs,
          runHandle.controller.signal,
          remote.etag ? { kind: 'if-match', etag: remote.etag } : { kind: 'none' },
          serverSupportsEtags,
        );
        if (putOriginal.preconditionFailed) {
          // Clean up speculative conflict copy before retrying with the newer remote version
          await vault!.deleteFile(conflictPath);
          takenPaths.delete(conflictPath);
          continue;
        }

        nextState!.files[relPath] = makeBaseEntry(
          currentLocal.bytes,
          currentLocal.text,
          putOriginal.etag || remote.etag,
          putOriginal.lastModified ?? remote.lastModified,
        );

        // 3. Upload the conflict copy to the remote server so other devices see both versions
        //    and the next sync run is completely idempotent.
        const putCopy = await putRemoteFileConditional(
          baseUrl,
          conflictPath,
          remote.bytes,
          authHeaders,
          ensuredDirs,
          runHandle.controller.signal,
          { kind: 'if-none-match' },
          serverSupportsEtags,
        );
        if (!putCopy.preconditionFailed) {
          nextState!.files[conflictPath] = makeBaseEntry(
            remote.bytes,
            remote.text,
            putCopy.etag,
            putCopy.lastModified,
          );
        }

        conflicts += 1;
        return;
      }

      throw new Error(
        `WebDAV precondition failed (HTTP 412) after ${MAX_MERGE_ATTEMPTS} retries for "${relPath}"`,
      );
    };

    // Build unified sorted path list
    const allPaths = Array.from(
      new Set([
        ...localFiles.keys(),
        ...activeRemoteEntries.keys(),
        ...Object.keys(prevState.files),
      ]),
    ).sort();

    // Plan actions for every path
    const planned = new Map<string, SyncPlanAction>();
    for (const relPath of allPaths) {
      if (!vault.supportsBinary && !isMarkdownPath(relPath)) {
        continue;
      }
      const local = localFiles.get(relPath);
      const remote = activeRemoteEntries.get(relPath);
      const savedBase = prevState.files[relPath];
      // In start-over ("Keep & re-upload") mode, treat missing-on-one-side files as new so nothing is deleted.
      const effectiveBase =
        options.startOver && Boolean(local) !== Boolean(remote) ? undefined : savedBase;
      const localChanged = Boolean(
        local && (!effectiveBase || local.hash !== effectiveBase.contentHash),
      );
      const remoteChanged = Boolean(
        remote && (!effectiveBase || isRemoteEntryChanged(remote, effectiveBase)),
      );
      planned.set(
        relPath,
        planSyncAction(Boolean(local), Boolean(remote), effectiveBase, localChanged, remoteChanged),
      );
    }

    // Pass 1: all non-deletion operations (upload, download, reconcile, forget)
    const deletionPaths: string[] = [];
    for (const relPath of allPaths) {
      if (runHandle.controller.signal.aborted) {
        throw new Error('Sync cancelled');
      }
      const action = planned.get(relPath);
      if (!action || action === 'noop') continue;

      if (action === 'delete-local' || action === 'delete-remote') {
        deletionPaths.push(relPath);
        continue;
      }

      if (action === 'forget') {
        delete nextState.files[relPath];
        continue;
      }

      const local = localFiles.get(relPath);
      const remote = activeRemoteEntries.get(relPath);
      const baseEntry = prevState.files[relPath];

      if (action === 'upload' && local) {
        const condition: { kind: 'if-none-match' } | { kind: 'if-match'; etag: string } | { kind: 'none' } =
          !remote
            ? { kind: 'if-none-match' }
            : remote.etag || baseEntry?.etag
              ? { kind: 'if-match', etag: remote.etag || baseEntry!.etag }
              : { kind: 'none' };

        const putRes = await putRemoteFileConditional(
          baseUrl,
          relPath,
          local.bytes,
          authHeaders,
          ensuredDirs,
          runHandle.controller.signal,
          condition,
          serverSupportsEtags,
        );

        if (putRes.preconditionFailed) {
          // Concurrent remote modification or creation -> fetch remote & reconcile cleanly
          await reconcileFile(relPath, local, null, remote ? baseEntry : undefined);
        } else {
          nextState.files[relPath] = makeBaseEntry(
            local.bytes,
            local.text,
            putRes.etag || remote?.etag || '',
            putRes.lastModified ?? remote?.lastModified,
          );
          uploaded += 1;
        }
        continue;
      }

      if (action === 'download' && remote) {
        const fetched = await fetchRemoteFile(
          remote.url,
          relPath,
          authHeaders,
          runHandle.controller.signal,
          remote.etag,
          remote.lastModified,
        );
        if (local && fetched.hash === local.hash) {
          // Content identical; only refresh metadata
          nextState.files[relPath] = makeBaseEntry(
            local.bytes,
            local.text,
            fetched.etag,
            fetched.lastModified,
          );
          continue;
        }
        if (!(await localUnchanged(relPath))) {
          continue;
        }
        await vault.writeFile(relPath, fetched.bytes);
        nextState.files[relPath] = makeBaseEntry(
          fetched.bytes,
          fetched.text,
          fetched.etag,
          fetched.lastModified,
        );
        downloaded += 1;
        continue;
      }

      if (action === 'reconcile' && local && remote) {
        const fetched = await fetchRemoteFile(
          remote.url,
          relPath,
          authHeaders,
          runHandle.controller.signal,
          remote.etag,
          remote.lastModified,
        );
        await reconcileFile(relPath, local, fetched, baseEntry);
      }
    }

    // Mass-deletion / empty-side safety guard before executing Pass 2 deletions. Confirming
    // applies only the approved list: any other set of deletions is held back whole.
    const approvedDeletions = options.confirmDeletions ? options.expectedDeletions : undefined;
    if ((deletionPaths.length > 0 || approvedDeletions) && !options.startOver) {
      let localDeleteCount = 0;
      let remoteDeleteCount = 0;
      const pendingItems: SyncDeletionItemDto[] = [];
      for (const relPath of deletionPaths) {
        const action = planned.get(relPath);
        const direction = action === 'delete-remote' ? 'remote' : 'local';
        pendingItems.push({ path: relPath, direction });
        if (!isNotebookSettingsPath(relPath)) {
          if (direction === 'local') localDeleteCount += 1;
          else remoteDeleteCount += 1;
        }
      }

      const localNonConfig = Array.from(localFiles.keys()).filter(
        (p) => !isNotebookSettingsPath(p),
      ).length;
      const remoteNonConfig = Array.from(activeRemoteEntries.keys()).filter(
        (p) => !isNotebookSettingsPath(p),
      ).length;

      const listChanged =
        approvedDeletions !== undefined && !sameDeletionList(pendingItems, approvedDeletions);
      const shouldHold = approvedDeletions
        ? listChanged
        : tripsMassDeletionGuard(localDeleteCount, localNonConfig) ||
          tripsMassDeletionGuard(remoteDeleteCount, remoteNonConfig);

      if (shouldHold) {
        nextState.pendingDeletions = pendingItems;
        saveScopeState(currentScopeKey, nextState);
        await vault.finalize();
        const skippedPaths = Array.from(skippedPathSet).sort();
        return {
          ok: false,
          state: 'conflict',
          provider: providerLabel,
          lastSyncedAt: stamp,
          uploaded,
          downloaded,
          deleted: 0,
          merged,
          conflicts,
          message: listChanged
            ? `The list of files to delete has changed since it was approved; nothing was deleted. Check the ${pendingItems.length} deletion(s) again.`
            : `Sync paused: ${pendingItems.length} deletions held back by safety guard`,
          encrypted: false,
          needsConfirmation: pendingItems.length > 0,
          pendingDeletions: pendingItems,
          ...(skippedPaths.length > 0 ? { skipped: skippedPaths.length, skippedPaths } : {}),
        };
      }
    }

    // Pass 2: execute deletions
    for (const relPath of deletionPaths) {
      if (runHandle.controller.signal.aborted) {
        throw new Error('Sync cancelled');
      }
      const action = planned.get(relPath);
      if (action === 'delete-local') {
        if (!(await localUnchanged(relPath))) {
          continue;
        }
        const removed = await vault.deleteFile(relPath);
        delete nextState.files[relPath];
        if (removed) {
          deleted += 1;
        }
      } else if (action === 'delete-remote') {
        const remote = activeRemoteEntries.get(relPath);
        const baseEntry = prevState.files[relPath];
        const delHeaders: Record<string, string> = { ...authHeaders };
        const etagForDelete = remote?.etag || baseEntry?.etag || '';
        const quoted = quoteEtag(etagForDelete);
        if (quoted) {
          delHeaders['If-Match'] = quoted;
        }
        const url = remote?.url ?? `${baseUrl}/${encodeRelativeUrlPath(relPath)}`;
        const delRes = await fetch(url, {
          method: 'DELETE',
          headers: delHeaders,
          signal: runHandle.controller.signal,
        });
        if (delRes.status === 412) {
          // Changed on the server since PROPFIND -> modification wins over local deletion!
          const fetched = await fetchRemoteFile(
            url,
            relPath,
            authHeaders,
            runHandle.controller.signal,
          );
          if (!(await localUnchanged(relPath))) {
            continue;
          }
          await vault.writeFile(relPath, fetched.bytes);
          nextState.files[relPath] = makeBaseEntry(
            fetched.bytes,
            fetched.text,
            fetched.etag,
            fetched.lastModified,
          );
          downloaded += 1;
          continue;
        }
        if (!delRes.ok && delRes.status !== 204 && delRes.status !== 404 && delRes.status !== 410) {
          throw new Error(`WebDAV DELETE failed for ${relPath} (HTTP ${delRes.status})`);
        }
        delete nextState.files[relPath];
        if (delRes.status !== 404 && delRes.status !== 410) {
          deleted += 1;
        }
      }
    }

    saveScopeState(currentScopeKey, nextState);
    await vault.finalize();

    const skippedPaths = Array.from(skippedPathSet).sort();
    const skippedSuffix =
      skippedPaths.length > 0
        ? `, ${skippedPaths.length} attachment${skippedPaths.length === 1 ? '' : 's'} skipped`
        : '';

    let message: string;
    if (conflicts > 0) {
      message = `Synced via browser WebDAV (↑${uploaded} ↓${downloaded} ⇄${merged} −${deleted}, ${conflicts} conflict${conflicts === 1 ? '' : 's'}${skippedSuffix})`;
    } else if (uploaded === 0 && downloaded === 0 && deleted === 0 && merged === 0) {
      message =
        skippedPaths.length > 0
          ? `Up to date (${skippedPaths.length} attachment${skippedPaths.length === 1 ? '' : 's'} skipped)`
          : 'Already up to date';
    } else {
      message = `Synced via browser WebDAV (↑${uploaded} ↓${downloaded} ⇄${merged} −${deleted}${skippedSuffix})`;
    }

    return {
      ok: true,
      state: conflicts > 0 ? 'conflict' : 'synced',
      provider: providerLabel,
      lastSyncedAt: stamp,
      uploaded,
      downloaded,
      deleted,
      merged,
      conflicts,
      message,
      encrypted: false,
      needsConfirmation: false,
      pendingDeletions: [],
      ...(skippedPaths.length > 0 ? { skipped: skippedPaths.length, skippedPaths } : {}),
    };
  } catch (err) {
    // Persist any completed Pass 1 metadata updates so retries don't re-transfer completed files
    if (currentScopeKey && nextState) {
      saveScopeState(currentScopeKey, nextState);
    }
    if (vault) {
      try {
        await vault.finalize();
      } catch {
        // Ignore finalize error after primary failure
      }
    }
    const errorMsg = runHandle.cancelled
      ? 'Sync cancelled'
      : formatCorsOrFetchError(err, 'WebDAV');
    return {
      ok: false,
      state: 'offline',
      provider: cfg.provider,
      lastSyncedAt: '—',
      uploaded,
      downloaded,
      deleted,
      merged,
      conflicts,
      message: errorMsg,
      error: errorMsg,
      encrypted: false,
      needsConfirmation: false,
      pendingDeletions: [],
    };
  } finally {
    if (activeSyncRun === runHandle) {
      activeSyncRun = null;
    }
  }
}
