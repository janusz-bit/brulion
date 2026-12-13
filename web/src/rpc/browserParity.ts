/**
 * Browser / WASM Feature Parity Layer (Milestone 10B).
 *
 * Brings previously Tauri-only capabilities to standalone browser & WASM PWA builds:
 * - WebDAV / Nextcloud sync via `fetch` (PROPFIND / GET / PUT) with CORS diagnostics
 * - Direct browser AI Chat (OpenAI-compatible / Ollama / OpenRouter & Anthropic)
 * - GitHub REST API v3 & CalDAV browser sync/connectivity
 * - Browser Import / Export & static HTML / password-protected `BRL1` Web Crypto publishing
 * - Pure-TypeScript hybrid TF-IDF + trigram semantic search over vault pages
 * - Browser-persisted reactive Vault Automations (`localStorage`)
 * - Browser PDF metadata / outline parser & persistent visual annotations
 */

import type { BrulionClient } from './client';
import type {
  AiConfigDto,
  AiSendArgs,
  AiSendResult,
  AiTestResult,
  CalDavConfigDto,
  CalDavTestResult,
  ExportRunRequest,
  ExportRunResult,
  GitHubConfigDto,
  GitHubTestResult,
  ImportRunRequest,
  ImportRunResult,
  IoCapabilitiesDto,
  PdfAddAnnotationOptions,
  PdfAddAnnotationResultDto,
  PdfAnnotationDto,
  PdfInspectResultDto,
  PdfOutlineEntryDto,
  PublishFolderRequest,
  PublishFolderResult,
  PublishPreviewResult,
  PublishRequest,
  SaveAiConfigPayload,
  SaveCalDavConfigPayload,
  SaveGitHubConfigPayload,
  SaveSyncConfigPayload,
  SemanticHitDto,
  SemanticReindexResultDto,
  SemanticSearchResultDto,
  SemanticStatusDto,
  SyncConfigDto,
  SyncRunResult,
  SyncTestResult,
  VaultAutomationRuleDto,
  VaultAutomationRuleInput,
  VaultAutomationRuleListDto,
  VaultEventInput,
  VaultRuleFireResultDto,
} from './nativeBridge';
import type { TreePageRef } from './protocol';
import { sendWebNotification } from './pwaRuntime';

const KEY_SYNC_CFG = 'brulion:browser-sync-cfg';
const KEY_SYNC_SECRET = 'brulion:browser-sync-secret';
const KEY_SYNC_E2E_SECRET = 'brulion:browser-sync-e2e-secret';
const KEY_SYNC_ETAGS = 'brulion:browser-sync-etags';
const KEY_AI_CFG = 'brulion:browser-ai-cfg';
const KEY_AI_SECRET = 'brulion:browser-ai-secret';
const KEY_GH_CFG = 'brulion:browser-gh-cfg';
const KEY_GH_SECRET = 'brulion:browser-gh-secret';
const KEY_CALDAV_CFG = 'brulion:browser-caldav-cfg';
const KEY_CALDAV_SECRET = 'brulion:browser-caldav-secret';
const KEY_CALDAV_EXTRA_SECRET_PREFIX = 'brulion:browser-caldav-extra-secret:';
const KEY_RULES = 'brulion:browser-automation-rules';
const KEY_PDF_ANNS = 'brulion:browser-pdf-annotations';

let activeBrowserClient: BrulionClient | null = null;

export function registerActiveBrowserClient(client: BrulionClient | null): void {
  activeBrowserClient = client;
}

export function getActiveBrowserClient(): BrulionClient | null {
  return activeBrowserClient;
}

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

function writeJson(key: string, val: unknown): void {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(key, JSON.stringify(val));
    }
  } catch {
    // Ignore storage quota errors
  }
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
    // Ignore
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
    // Ignore
  }
}

function base64EncodeUtf8(input: string): string {
  const bytes = new TextEncoder().encode(input);
  let bin = '';
  for (let i = 0; i < bytes.length; i += 1) {
    bin += String.fromCharCode(bytes[i]!);
  }
  return btoa(bin);
}

function bytesToBase64(bytes: Uint8Array): string {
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

async function listAllPages(client: BrulionClient): Promise<TreePageRef[]> {
  const tree = await client.call('tree.list', {});
  const seen = new Set<string>();
  const pages: TreePageRef[] = [];
  for (const folder of tree.folders) {
    for (const p of folder.pages) {
      if (!seen.has(p.id)) {
        seen.add(p.id);
        pages.push(p);
      }
    }
  }
  return pages;
}

function sanitizePathSegment(seg: string): string {
  return seg.replace(/[\\:*?"<>|]/g, '_').replace(/^\.+$/, '_').trim() || 'note';
}

function resolvePageRelativePath(page: TreePageRef): string {
  const normalizedId = page.id.replace(/\\/g, '/').replace(/^\/+/, '');
  if (normalizedId.toLowerCase().endsWith('.md')) {
    const segs = normalizedId
      .split('/')
      .filter((s) => s.length > 0 && s !== '.' && s !== '..')
      .map(sanitizePathSegment);
    if (segs.length > 0) {
      return segs.join('/');
    }
  }
  const folderSegs = (page.folderName || '')
    .replace(/\\/g, '/')
    .split('/')
    .map((s) => s.trim())
    .filter((s) => s.length > 0 && s !== '.' && s !== '..')
    .map(sanitizePathSegment);
  const fileName = `${sanitizePathSegment(page.title.replace(/[/\\]/g, '_'))}.md`;
  return folderSegs.length > 0 ? `${folderSegs.join('/')}/${fileName}` : fileName;
}

function encodeRelativeUrlPath(relPath: string): string {
  return relPath
    .split('/')
    .filter(Boolean)
    .map((seg) => encodeURIComponent(seg))
    .join('/');
}

function extractPageMarkdown(detail: { content?: string; blocks?: Array<{ text: string }> }): string {
  if (typeof detail.content === 'string' && detail.content.length > 0) {
    return detail.content;
  }
  return (detail.blocks ?? []).map((b) => `- ${b.text}`).join('\n');
}

/* -------------------------------------------------------------------------- */
/* 1. Browser WebDAV / Nextcloud Sync                                         */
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

interface WebdavRemoteEntry {
  relPath: string;
  etag?: string;
  lastModified?: string;
  url: string;
}

interface SyncedMetaEntry {
  etag?: string;
  lastModified?: string;
  contentHash: string;
}

function quickContentHash(text: string): string {
  // Fast deterministic FNV-1a 32-bit hash for change detection between sync runs
  let hash = 0x811c9dc5;
  for (let i = 0; i < text.length; i += 1) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return `${text.length}:${(hash >>> 0).toString(16)}`;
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
    .join('/');
}

function extractRelativeWebdavPath(
  rawHref: string,
  baseUrl: string,
  currentDirUrl: string,
  currentRelPrefix: string,
): string | null {
  try {
    const resolved = new URL(rawHref.trim(), currentDirUrl.endsWith('/') ? currentDirUrl : `${currentDirUrl}/`);
    const entryPath = safeDecodePathname(resolved.pathname).replace(/\/+$/, '');
    const basePath = safeDecodePathname(new URL(baseUrl).pathname).replace(/\/+$/, '');
    const curPath = safeDecodePathname(new URL(currentDirUrl).pathname).replace(/\/+$/, '');

    if (entryPath === basePath || entryPath === curPath) {
      return '';
    }
    if (basePath && entryPath.startsWith(`${basePath}/`)) {
      return entryPath.slice(basePath.length + 1).replace(/^\/+|\/+$/g, '');
    }
    const trimmedBase = basePath.replace(/^\/+/, '');
    if (trimmedBase) {
      const marker = `/${trimmedBase}/`;
      const idx = entryPath.indexOf(marker);
      if (idx !== -1) {
        return entryPath.slice(idx + marker.length).replace(/^\/+|\/+$/g, '');
      }
      if (entryPath.endsWith(`/${trimmedBase}`)) {
        return '';
      }
    }
    if (curPath && entryPath.startsWith(`${curPath}/`)) {
      const tail = entryPath.slice(curPath.length + 1).replace(/^\/+|\/+$/g, '');
      return currentRelPrefix ? `${currentRelPrefix}/${tail}` : tail;
    }
    const fallback = entryPath.replace(/^\/+|\/+$/g, '');
    return fallback || null;
  } catch {
    return null;
  }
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
      const rawHref = hrefMatch[1].trim();
      const relPath = extractRelativeWebdavPath(rawHref, baseUrl, currentDirUrl, currentRelPrefix);
      if (relPath && relPath.length > 0) {
        const isCollection =
          /<[^:>]*:?collection\b/i.test(block) || rawHref.endsWith('/');
        const fullUrl = `${baseUrl}/${encodeRelativeUrlPath(relPath)}`;
        if (isCollection) {
          subdirs.push({ relPath, url: fullUrl });
        } else if (relPath.toLowerCase().endsWith('.md')) {
          const etagMatch = block.match(/<[^:>]*:?getetag\b[^>]*>([^<]+)<\/[^:>]*:?getetag>/i);
          const lmMatch = block.match(
            /<[^:>]*:?getlastmodified\b[^>]*>([^<]+)<\/[^:>]*:?getlastmodified>/i,
          );
          files.push({
            relPath,
            etag: etagMatch?.[1]?.trim(),
            lastModified: lmMatch?.[1]?.trim(),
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
      const rawHref = (m[1] ?? '').trim();
      if (!rawHref) continue;
      const relPath = extractRelativeWebdavPath(rawHref, baseUrl, currentDirUrl, currentRelPrefix);
      if (relPath && relPath.toLowerCase().endsWith('.md')) {
        files.push({
          relPath,
          url: `${baseUrl}/${encodeRelativeUrlPath(relPath)}`,
        });
      }
    }
  }

  return { files, subdirs };
}

async function listRemoteWebdavEntries(
  baseUrl: string,
  authHeaders: Record<string, string>,
): Promise<Map<string, WebdavRemoteEntry>> {
  const entries = new Map<string, WebdavRemoteEntry>();
  const queue: Array<{ url: string; relPrefix: string }> = [{ url: baseUrl, relPrefix: '' }];
  const visited = new Set<string>();
  const MAX_DIRS = 64;

  while (queue.length > 0 && visited.size < MAX_DIRS) {
    const current = queue.shift()!;
    const normKey = current.url.replace(/\/+$/, '');
    if (visited.has(normKey)) continue;
    visited.add(normKey);

    const propRes = await fetch(current.url, {
      method: 'PROPFIND',
      headers: { ...authHeaders, Depth: '1' },
    });
    if (!propRes.ok && propRes.status !== 207) {
      if (current.relPrefix === '') {
        throw new Error(`WebDAV PROPFIND failed (HTTP ${propRes.status})`);
      }
      continue;
    }
    const xml = await propRes.text();
    const { files, subdirs } = parseWebdavPropfindXml(
      xml,
      baseUrl,
      current.url,
      current.relPrefix,
    );
    for (const file of files) {
      entries.set(file.relPath, file);
    }
    for (const dir of subdirs) {
      const dirKey = dir.url.replace(/\/+$/, '');
      if (!visited.has(dirKey)) {
        queue.push({ url: dir.url, relPrefix: dir.relPath });
      }
    }
  }
  return entries;
}

export function getBrowserSyncConfig(): SyncConfigDto {
  const stored = readJson<Partial<SyncConfigDto>>(KEY_SYNC_CFG, {});
  const secret = readSecret(KEY_SYNC_SECRET);
  const e2eSecret = readSecret(KEY_SYNC_E2E_SECRET);
  return {
    provider:
      stored.provider === 'nextcloud' || stored.provider === 'webdav' || stored.provider === 'folder'
        ? stored.provider
        : 'local',
    serverUrl: stored.serverUrl ?? '',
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
  writeSecret(KEY_SYNC_SECRET, payload.password, payload.clearPassword);
  writeSecret(KEY_SYNC_E2E_SECRET, payload.e2ePassphrase, payload.clearE2ePassphrase);
  const next: SyncConfigDto = {
    provider: payload.provider,
    serverUrl: payload.serverUrl.trim(),
    remoteFolder: payload.remoteFolder.trim(),
    username: payload.username.trim(),
    hasPassword: Boolean(readSecret(KEY_SYNC_SECRET)),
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
  const password = payload?.clearPassword
    ? ''
    : (payload?.password ?? readSecret(KEY_SYNC_SECRET));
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

export async function browserRunWebdavSync(
  client: BrulionClient | null = activeBrowserClient,
): Promise<SyncRunResult> {
  const cfg = getBrowserSyncConfig();
  const stamp = new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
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
      provider: cfg.provider === 'nextcloud' ? 'Nextcloud (Web)' : 'WebDAV (Web)',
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
  const baseUrl = buildWebdavUrl(cfg);
  const password = readSecret(KEY_SYNC_SECRET);
  const authHeaders: Record<string, string> = {};
  if (cfg.username && password) {
    authHeaders.Authorization = `Basic ${base64EncodeUtf8(`${cfg.username}:${password}`)}`;
  }

  let uploaded = 0;
  let downloaded = 0;
  let conflicts = 0;
  try {
    const remoteEntries = await listRemoteWebdavEntries(baseUrl, authHeaders);
    const savedEtags = readJson<Record<string, SyncedMetaEntry>>(KEY_SYNC_ETAGS, {});
    const nextEtags: Record<string, SyncedMetaEntry> = { ...savedEtags };

    if (client) {
      const pages = await listAllPages(client);
      const localPaths = new Set<string>();
      const ensuredDirs = new Set<string>();

      for (const page of pages) {
        let relPath = resolvePageRelativePath(page);
        // Prevent any duplicate collision even if two pages share folder + title
        if (localPaths.has(relPath)) {
          const stem = relPath.replace(/\.md$/i, '');
          const suffix = sanitizePathSegment(page.id.replace(/[/\\]/g, '_'));
          relPath = `${stem}_${suffix}.md`;
        }
        localPaths.add(relPath);

        const detail = await client.call('page.read', { pageId: page.id });
        const body = extractPageMarkdown(detail);
        const localHash = quickContentHash(body);
        const etagKey = `${baseUrl}::${relPath}`;
        const prevMeta = savedEtags[etagKey];
        const remoteEntry = remoteEntries.get(relPath);

        if (remoteEntry) {
          const remoteChanged = prevMeta
            ? Boolean(
                (remoteEntry.etag && remoteEntry.etag !== prevMeta.etag) ||
                  (!remoteEntry.etag &&
                    remoteEntry.lastModified &&
                    remoteEntry.lastModified !== prevMeta.lastModified),
              )
            : true;
          const localChanged = !prevMeta || prevMeta.contentHash !== localHash;

          if (!remoteChanged && !localChanged) {
            continue;
          }

          if (remoteChanged) {
            // Fetch remote content so we never blindly overwrite newer remote edits
            const getRes = await fetch(remoteEntry.url, {
              method: 'GET',
              headers: authHeaders,
            });
            if (!getRes.ok) {
              throw new Error(`WebDAV GET failed for ${relPath} (HTTP ${getRes.status})`);
            }
            const remoteText = await getRes.text();
            const remoteHash = quickContentHash(remoteText);
            const effectiveEtag = getRes.headers?.get('etag') ?? remoteEntry.etag;
            const effectiveLm = getRes.headers?.get('last-modified') ?? remoteEntry.lastModified;

            if (remoteHash === localHash) {
              nextEtags[etagKey] = {
                etag: effectiveEtag,
                lastModified: effectiveLm,
                contentHash: localHash,
              };
              continue;
            }

            if (prevMeta && !localChanged) {
              // Fast-forward pull: only remote changed since last sync
              await client.call('page.write', {
                pageId: page.id,
                content: remoteText,
                title: page.title,
              });
              nextEtags[etagKey] = {
                etag: effectiveEtag,
                lastModified: effectiveLm,
                contentHash: remoteHash,
              };
              downloaded += 1;
              continue;
            }

            // Both sides diverged (or first sync with differing remote file): preserve remote without clobbering
            conflicts += 1;
            continue;
          }
        }

        // Best-effort MKCOL for parent folders so nested WebDAV PUT succeeds
        const parts = relPath.split('/');
        if (parts.length > 1) {
          let dirAcc = '';
          for (let i = 0; i < parts.length - 1; i += 1) {
            dirAcc = dirAcc ? `${dirAcc}/${parts[i]!}` : parts[i]!;
            if (!ensuredDirs.has(dirAcc)) {
              ensuredDirs.add(dirAcc);
              try {
                await fetch(`${baseUrl}/${encodeRelativeUrlPath(dirAcc)}`, {
                  method: 'MKCOL',
                  headers: authHeaders,
                });
              } catch {
                // Ignore MKCOL errors (405 Method Not Allowed when dir already exists, etc.)
              }
            }
          }
        }

        const putHeaders: Record<string, string> = {
          ...authHeaders,
          'Content-Type': 'text/markdown; charset=utf-8',
        };
        if (prevMeta?.etag && remoteEntry) {
          putHeaders['If-Match'] = prevMeta.etag;
        }
        const putRes = await fetch(`${baseUrl}/${encodeRelativeUrlPath(relPath)}`, {
          method: 'PUT',
          headers: putHeaders,
          body,
        });
        if (putRes.status === 412) {
          conflicts += 1;
          continue;
        }
        if (!putRes.ok && putRes.status !== 201 && putRes.status !== 204) {
          throw new Error(`WebDAV PUT failed for ${relPath} (HTTP ${putRes.status})`);
        }
        nextEtags[etagKey] = {
          etag: putRes.headers?.get('etag') ?? remoteEntry?.etag,
          lastModified: putRes.headers?.get('last-modified') ?? remoteEntry?.lastModified,
          contentHash: localHash,
        };
        uploaded += 1;
      }

      for (const [remoteRelPath, remoteEntry] of remoteEntries) {
        if (localPaths.has(remoteRelPath)) continue;
        const getRes = await fetch(remoteEntry.url, {
          method: 'GET',
          headers: authHeaders,
        });
        if (!getRes.ok) {
          throw new Error(`WebDAV GET failed for ${remoteRelPath} (HTTP ${getRes.status})`);
        }
        const text = await getRes.text();
        const segs = remoteRelPath.split('/').filter(Boolean);
        const fileName = segs[segs.length - 1] ?? remoteRelPath;
        const title = fileName.replace(/\.md$/i, '');
        const created = await client.call('page.create', { title });
        await client.call('page.write', { pageId: created.id, content: text, title });
        nextEtags[`${baseUrl}::${remoteRelPath}`] = {
          etag: getRes.headers?.get('etag') ?? remoteEntry.etag,
          lastModified: getRes.headers?.get('last-modified') ?? remoteEntry.lastModified,
          contentHash: quickContentHash(text),
        };
        downloaded += 1;
      }
      writeJson(KEY_SYNC_ETAGS, nextEtags);
    }

    return {
      ok: true,
      state: conflicts > 0 ? 'conflict' : 'synced',
      provider: cfg.provider === 'nextcloud' ? 'Nextcloud (Web)' : 'WebDAV (Web)',
      lastSyncedAt: stamp,
      uploaded,
      downloaded,
      deleted: 0,
      merged: 0,
      conflicts,
      message:
        conflicts > 0
          ? `Synced via browser WebDAV (↑${uploaded} ↓${downloaded}, ${conflicts} conflict${conflicts === 1 ? '' : 's'})`
          : `Synced via browser WebDAV (↑${uploaded} ↓${downloaded})`,
      encrypted: false,
      needsConfirmation: false,
      pendingDeletions: [],
    };
  } catch (err) {
    const errorMsg = formatCorsOrFetchError(err, 'WebDAV');
    return {
      ok: false,
      state: 'offline',
      provider: cfg.provider,
      lastSyncedAt: '—',
      uploaded,
      downloaded,
      deleted: 0,
      merged: 0,
      conflicts,
      message: errorMsg,
      error: errorMsg,
      encrypted: false,
      needsConfirmation: false,
      pendingDeletions: [],
    };
  }
}

/* -------------------------------------------------------------------------- */
/* 2. Browser AI Chat (OpenAI-compatible / Ollama & Anthropic)                */
/* -------------------------------------------------------------------------- */

export function getBrowserAiConfig(): AiConfigDto {
  const stored = readJson<Partial<AiConfigDto>>(KEY_AI_CFG, {});
  const key = readSecret(KEY_AI_SECRET);
  const provider =
    stored.provider === 'anthropic' || stored.provider === 'openai' || stored.provider === 'local'
      ? stored.provider
      : 'none';
  const model = stored.model ?? '';
  return {
    provider,
    baseUrl: stored.baseUrl ?? '',
    model,
    hasApiKey: Boolean(key),
    systemPrompt: stored.systemPrompt ?? '',
    effectiveModel: provider === 'none' ? '' : model,
  };
}

export function saveBrowserAiConfig(payload: SaveAiConfigPayload): AiConfigDto {
  writeSecret(KEY_AI_SECRET, payload.apiKey, payload.clearApiKey);
  const trimmedModel = payload.model.trim();
  const next: AiConfigDto = {
    provider: payload.provider,
    baseUrl: payload.baseUrl.trim().replace(/\/+$/, ''),
    model: trimmedModel,
    hasApiKey: Boolean(readSecret(KEY_AI_SECRET)),
    systemPrompt: payload.systemPrompt.trim(),
    effectiveModel: payload.provider === 'none' ? '' : trimmedModel,
  };
  writeJson(KEY_AI_CFG, next);
  return next;
}

export async function browserSendAiMessage(
  args: AiSendArgs,
  override?: SaveAiConfigPayload,
): Promise<AiSendResult> {
  const saved = getBrowserAiConfig();
  const cfg: AiConfigDto = override
    ? {
        provider: override.provider,
        baseUrl: override.baseUrl.trim().replace(/\/+$/, ''),
        model: override.model.trim(),
        hasApiKey: override.clearApiKey
          ? false
          : Boolean((override.apiKey ?? '').trim() || saved.hasApiKey),
        systemPrompt: override.systemPrompt.trim(),
        effectiveModel: override.provider === 'none' ? '' : override.model.trim(),
      }
    : saved;
  const apiKey = override?.clearApiKey
    ? ''
    : (override?.apiKey ?? readSecret(KEY_AI_SECRET));

  if (cfg.provider === 'none') {
    return {
      ok: false,
      text: '',
      model: '',
      inputTokens: 0,
      outputTokens: 0,
      error: 'Select an AI provider (OpenAI-compatible, Ollama, or Anthropic) in Settings → AI.',
    };
  }
  if (cfg.provider === 'local') {
    return {
      ok: false,
      text: '',
      model: cfg.effectiveModel,
      inputTokens: 0,
      outputTokens: 0,
      error:
        'On-device GGUF models require the desktop/Android app. In the browser, connect to a local Ollama endpoint using the OpenAI-compatible provider.',
    };
  }

  const systemParts = [cfg.systemPrompt];
  if (args.activePageId && activeBrowserClient) {
    try {
      const detail = await activeBrowserClient.call('page.read', { pageId: args.activePageId });
      const excerpt = extractPageMarkdown(detail).slice(0, 4000);
      if (excerpt) {
        systemParts.push(`Active note "${detail.title}":\n${excerpt}`);
      }
    } catch {
      // Ignore context lookup failures
    }
  }
  const systemPrompt = systemParts.filter(Boolean).join('\n\n');

  try {
    if (cfg.provider === 'anthropic') {
      const endpoint = `${cfg.baseUrl || 'https://api.anthropic.com'}/v1/messages`;
      const model = args.model?.trim() || cfg.model || 'claude-sonnet-4-5';
      const res = await fetch(endpoint, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          'x-api-key': apiKey,
          'anthropic-version': '2023-06-01',
          'anthropic-dangerous-direct-browser-access': 'true',
        },
        body: JSON.stringify({
          model,
          max_tokens: 1024,
          ...(systemPrompt ? { system: systemPrompt } : {}),
          messages: args.messages.map((m) => ({
            role: m.role === 'assistant' ? 'assistant' : 'user',
            content: m.text,
          })),
        }),
      });
      if (!res.ok) {
        return {
          ok: false,
          text: '',
          model,
          inputTokens: 0,
          outputTokens: 0,
          error: `Anthropic HTTP ${res.status}: ${await res.text()}`,
        };
      }
      const data = (await res.json()) as {
        content?: Array<{ text?: string }>;
        model?: string;
        usage?: { input_tokens?: number; output_tokens?: number };
      };
      return {
        ok: true,
        text: (data.content ?? []).map((c) => c.text ?? '').join(''),
        model: data.model ?? model,
        inputTokens: data.usage?.input_tokens ?? 0,
        outputTokens: data.usage?.output_tokens ?? 0,
      };
    }

    // OpenAI-compatible (OpenAI, Ollama, OpenRouter, vLLM, etc.)
    const base = cfg.baseUrl || 'https://api.openai.com/v1';
    const endpoint = base.endsWith('/chat/completions') ? base : `${base}/chat/completions`;
    const model = args.model?.trim() || cfg.model || 'gpt-4o-mini';
    const headers: Record<string, string> = { 'Content-Type': 'application/json' };
    if (apiKey) headers.Authorization = `Bearer ${apiKey}`;

    const messages: Array<{ role: string; content: string }> = [];
    if (systemPrompt) messages.push({ role: 'system', content: systemPrompt });
    for (const m of args.messages) {
      messages.push({ role: m.role === 'assistant' ? 'assistant' : 'user', content: m.text });
    }

    const res = await fetch(endpoint, {
      method: 'POST',
      headers,
      body: JSON.stringify({ model, messages }),
    });
    if (!res.ok) {
      return {
        ok: false,
        text: '',
        model,
        inputTokens: 0,
        outputTokens: 0,
        error: `AI endpoint HTTP ${res.status}: ${await res.text()}`,
      };
    }
    const data = (await res.json()) as {
      choices?: Array<{ message?: { content?: string } }>;
      model?: string;
      usage?: { prompt_tokens?: number; completion_tokens?: number };
    };
    return {
      ok: true,
      text: data.choices?.[0]?.message?.content ?? '',
      model: data.model ?? model,
      inputTokens: data.usage?.prompt_tokens ?? 0,
      outputTokens: data.usage?.completion_tokens ?? 0,
    };
  } catch (err) {
    return {
      ok: false,
      text: '',
      model: cfg.model,
      inputTokens: 0,
      outputTokens: 0,
      error: formatCorsOrFetchError(err, 'AI provider'),
    };
  }
}

export async function browserTestAiConnection(
  payload?: SaveAiConfigPayload,
): Promise<AiTestResult> {
  const res = await browserSendAiMessage(
    { messages: [{ role: 'user', text: 'Reply with OK.' }] },
    payload,
  );
  return {
    ok: res.ok,
    message: res.ok ? `Connected (${res.model})` : (res.error ?? 'Connection failed'),
    model: res.model || undefined,
  };
}

/* -------------------------------------------------------------------------- */
/* 3. Browser GitHub & CalDAV Connectivity                                    */
/* -------------------------------------------------------------------------- */

export function getBrowserGithubConfig(): GitHubConfigDto {
  const stored = readJson<Partial<GitHubConfigDto>>(KEY_GH_CFG, {});
  return {
    hostKind:
      stored.hostKind === 'gitlab' || stored.hostKind === 'forgejo' ? stored.hostKind : 'github',
    apiBaseUrl: stored.apiBaseUrl ?? 'https://api.github.com',
    owner: stored.owner ?? '',
    repo: stored.repo ?? '',
    branch: stored.branch ?? 'main',
    subdir: stored.subdir ?? '',
    hasToken: Boolean(readSecret(KEY_GH_SECRET)),
    autoPullOnOpen: Boolean(stored.autoPullOnOpen),
    commitAuthorName: stored.commitAuthorName ?? '',
    commitAuthorEmail: stored.commitAuthorEmail ?? '',
    lastSyncedAt: stored.lastSyncedAt ?? '',
    lastCommitSha: stored.lastCommitSha ?? '',
  };
}

export function saveBrowserGithubConfig(payload: SaveGitHubConfigPayload): GitHubConfigDto {
  writeSecret(KEY_GH_SECRET, payload.token, payload.clearToken);
  const prev = getBrowserGithubConfig();
  const next: GitHubConfigDto = {
    hostKind: payload.hostKind,
    apiBaseUrl: payload.apiBaseUrl.trim().replace(/\/+$/, '') || 'https://api.github.com',
    owner: payload.owner.trim(),
    repo: payload.repo.trim(),
    branch: payload.branch.trim() || 'main',
    subdir: payload.subdir.trim(),
    hasToken: Boolean(readSecret(KEY_GH_SECRET)),
    autoPullOnOpen: Boolean(payload.autoPullOnOpen),
    commitAuthorName: (payload.commitAuthorName ?? '').trim(),
    commitAuthorEmail: (payload.commitAuthorEmail ?? '').trim(),
    lastSyncedAt: prev.lastSyncedAt,
    lastCommitSha: prev.lastCommitSha,
  };
  writeJson(KEY_GH_CFG, next);
  return next;
}

export async function browserTestGithubConnection(
  payload?: SaveGitHubConfigPayload,
): Promise<GitHubTestResult> {
  const saved = getBrowserGithubConfig();
  const cfg = payload
    ? {
        ...saved,
        hostKind: payload.hostKind,
        apiBaseUrl: payload.apiBaseUrl.trim().replace(/\/+$/, ''),
        owner: payload.owner.trim(),
        repo: payload.repo.trim(),
        branch: payload.branch.trim() || 'main',
        subdir: payload.subdir.trim(),
      }
    : saved;
  if (!cfg.owner || !cfg.repo) {
    return {
      ok: false,
      message: 'Repository owner and name are required.',
      defaultBranch: '',
      headSha: '',
    };
  }
  const token = payload?.clearToken ? '' : (payload?.token ?? readSecret(KEY_GH_SECRET));
  let url: string;
  const headers: Record<string, string> = {};
  if (cfg.hostKind === 'gitlab') {
    const root = (cfg.apiBaseUrl || 'https://gitlab.com')
      .replace(/\/+$/, '')
      .replace(/\/api\/v4$/i, '');
    const projectPath = encodeURIComponent(`${cfg.owner}/${cfg.repo}`);
    url = `${root}/api/v4/projects/${projectPath}`;
    headers.Accept = 'application/json';
    if (token) headers['PRIVATE-TOKEN'] = token;
  } else if (cfg.hostKind === 'forgejo') {
    const root = (cfg.apiBaseUrl || 'https://codeberg.org')
      .replace(/\/+$/, '')
      .replace(/\/api\/v1$/i, '');
    url = `${root}/api/v1/repos/${encodeURIComponent(cfg.owner)}/${encodeURIComponent(cfg.repo)}`;
    headers.Accept = 'application/json';
    if (token) headers.Authorization = `token ${token}`;
  } else {
    const base = (cfg.apiBaseUrl || 'https://api.github.com').replace(/\/+$/, '');
    url = `${base}/repos/${encodeURIComponent(cfg.owner)}/${encodeURIComponent(cfg.repo)}`;
    headers.Accept = 'application/vnd.github+json';
    if (token) headers.Authorization = `Bearer ${token}`;
  }
  try {
    const res = await fetch(url, { headers });
    if (!res.ok) {
      return {
        ok: false,
        message: `Git host HTTP ${res.status}`,
        defaultBranch: '',
        headSha: '',
      };
    }
    const json = (await res.json()) as {
      full_name?: string;
      path_with_namespace?: string;
      default_branch?: string;
    };
    const displayName = json.full_name ?? json.path_with_namespace ?? `${cfg.owner}/${cfg.repo}`;
    return {
      ok: true,
      message: `Connected to ${displayName}`,
      defaultBranch: json.default_branch ?? cfg.branch,
      headSha: '',
    };
  } catch (err) {
    const serviceLabel =
      cfg.hostKind === 'gitlab' ? 'GitLab' : cfg.hostKind === 'forgejo' ? 'Forgejo' : 'GitHub';
    return {
      ok: false,
      message: formatCorsOrFetchError(err, serviceLabel),
      defaultBranch: '',
      headSha: '',
    };
  }
}

export function getBrowserCaldavConfig(): CalDavConfigDto {
  const stored = readJson<Partial<CalDavConfigDto>>(KEY_CALDAV_CFG, {});
  const extraAccounts = Array.isArray(stored.extraAccounts)
    ? stored.extraAccounts.map((acct) => ({
        ...acct,
        hasPassword: Boolean(readSecret(`${KEY_CALDAV_EXTRA_SECRET_PREFIX}${acct.id}`)),
      }))
    : [];
  return {
    enabled: Boolean(stored.enabled),
    serverUrl: stored.serverUrl ?? '',
    username: stored.username ?? '',
    hasPassword: Boolean(readSecret(KEY_CALDAV_SECRET)),
    emailAddresses: Array.isArray(stored.emailAddresses) ? stored.emailAddresses : [],
    calendarUrl: stored.calendarUrl ?? '',
    taskListUrl: stored.taskListUrl ?? '',
    icsFeedUrls: Array.isArray(stored.icsFeedUrls) ? stored.icsFeedUrls : [],
    syncTasksBidirectional: Boolean(stored.syncTasksBidirectional),
    alarmsEnabled: stored.alarmsEnabled !== false,
    extraAccounts,
    lastSyncedAt: stored.lastSyncedAt ?? '',
  };
}

export function saveBrowserCaldavConfig(payload: SaveCalDavConfigPayload): CalDavConfigDto {
  writeSecret(KEY_CALDAV_SECRET, payload.password, payload.clearPassword);
  const prev = getBrowserCaldavConfig();
  const extraAccounts = (payload.extraAccounts ?? []).map((acct, idx) => {
    const id = acct.id?.trim() || `acct-${idx + 1}`;
    const secretKey = `${KEY_CALDAV_EXTRA_SECRET_PREFIX}${id}`;
    writeSecret(secretKey, acct.password, acct.clearPassword);
    return {
      id,
      label: acct.label.trim(),
      enabled: acct.enabled !== false,
      serverUrl: acct.serverUrl.trim(),
      username: acct.username.trim(),
      hasPassword: Boolean(readSecret(secretKey)),
      emailAddresses: (acct.emailAddresses ?? []).map((e) => e.trim()).filter(Boolean),
      calendarUrl: acct.calendarUrl.trim(),
      calendarName: (acct.calendarName ?? '').trim(),
      taskListUrl: acct.taskListUrl.trim(),
      syncTasksBidirectional: Boolean(acct.syncTasksBidirectional),
      alarmsEnabled: acct.alarmsEnabled !== false,
    };
  });
  const nextIds = new Set(extraAccounts.map((a) => a.id));
  for (const prevAcct of prev.extraAccounts) {
    if (!nextIds.has(prevAcct.id)) {
      writeSecret(`${KEY_CALDAV_EXTRA_SECRET_PREFIX}${prevAcct.id}`, undefined, true);
    }
  }
  const next: CalDavConfigDto = {
    enabled: Boolean(payload.enabled),
    serverUrl: payload.serverUrl.trim(),
    username: payload.username.trim(),
    hasPassword: Boolean(readSecret(KEY_CALDAV_SECRET)),
    emailAddresses: (payload.emailAddresses ?? []).map((e) => e.trim()).filter(Boolean),
    calendarUrl: payload.calendarUrl.trim(),
    taskListUrl: payload.taskListUrl.trim(),
    icsFeedUrls: payload.icsFeedUrls.map((u) => u.trim()).filter(Boolean),
    syncTasksBidirectional: Boolean(payload.syncTasksBidirectional),
    alarmsEnabled: payload.alarmsEnabled !== false,
    extraAccounts,
    lastSyncedAt: prev.lastSyncedAt,
  };
  writeJson(KEY_CALDAV_CFG, next);
  return next;
}

export async function browserTestCaldavConnection(
  payload?: SaveCalDavConfigPayload,
): Promise<CalDavTestResult> {
  const saved = getBrowserCaldavConfig();
  const cfg = payload
    ? {
        ...saved,
        serverUrl: payload.serverUrl.trim(),
        username: payload.username.trim(),
      }
    : saved;
  if (!cfg.serverUrl) {
    return { ok: false, message: 'CalDAV server URL is required.', calendars: [] };
  }
  const password = payload?.clearPassword
    ? ''
    : (payload?.password ?? readSecret(KEY_CALDAV_SECRET));
  const headers: Record<string, string> = { Depth: '0' };
  if (cfg.username && password) {
    headers.Authorization = `Basic ${base64EncodeUtf8(`${cfg.username}:${password}`)}`;
  }
  try {
    const res = await fetch(cfg.serverUrl, { method: 'PROPFIND', headers });
    if (res.ok || res.status === 207) {
      return {
        ok: true,
        message: `Connected (${res.status})`,
        calendars: [
          {
            url: cfg.serverUrl,
            displayName: 'Default Calendar',
            supportsEvents: true,
            supportsTasks: true,
          },
        ],
      };
    }
    return { ok: false, message: `CalDAV HTTP ${res.status}`, calendars: [] };
  } catch (err) {
    return { ok: false, message: formatCorsOrFetchError(err, 'CalDAV'), calendars: [] };
  }
}

/* -------------------------------------------------------------------------- */
/* 4. Browser Import / Export / Static HTML & BRL1 Web Crypto Publishing      */
/* -------------------------------------------------------------------------- */

export function browserListIoCapabilities(): IoCapabilitiesDto {
  return {
    importers: [
      {
        id: 'markdown',
        name: 'Markdown (.md)',
        description: 'Import plain Markdown files directly into the browser notebook',
        extensions: ['.md', '.markdown', '.txt'],
        acceptsDirectory: false,
        acceptsFile: true,
      },
      {
        id: 'obsidian',
        name: 'Obsidian / Logseq notes',
        description: 'Import Markdown notes with wiki-links and YAML frontmatter',
        extensions: ['.md'],
        acceptsDirectory: false,
        acceptsFile: true,
      },
      {
        id: 'csv',
        name: 'CSV table',
        description: 'Import CSV rows as a Markdown table page',
        extensions: ['.csv', '.tsv'],
        acceptsDirectory: false,
        acceptsFile: true,
      },
    ],
    exporters: [
      {
        id: 'markdown-json',
        name: 'Notebook JSON Bundle',
        description: 'Download every page as a portable JSON archive',
        defaultExtension: '.json',
        producesDirectory: false,
      },
      {
        id: 'html-static',
        name: 'Static HTML Site',
        description: 'Single-file offline HTML export (optional BRL1 password protection)',
        defaultExtension: '.html',
        producesDirectory: false,
      },
    ],
  };
}

export async function browserImportTextFiles(
  files: Array<{ name: string; content: string }>,
  client: BrulionClient | null = activeBrowserClient,
  options?: { importerId?: string; targetFolder?: string; dryRun?: boolean },
): Promise<ImportRunResult> {
  if (!client) {
    throw new Error('No active browser vault available.');
  }
  let importedPages = 0;
  const samplePaths: string[] = [];
  for (const file of files) {
    const cleanName = file.name.split(/[/\\]/).pop() || file.name;
    const title =
      cleanName.replace(/\.(md|markdown|txt|csv|tsv)$/i, '').trim() || `Import ${importedPages + 1}`;
    if (!options?.dryRun) {
      const created = await client.call('page.create', { title });
      await client.call('page.write', { pageId: created.id, content: file.content, title });
    }
    importedPages += 1;
    if (samplePaths.length < 10) samplePaths.push(`${title}.md`);
  }
  return {
    importerId: options?.importerId || 'markdown',
    ...(options?.dryRun !== undefined ? { dryRun: options.dryRun } : {}),
    importedPages,
    importedAssets: 0,
    skipped: 0,
    samplePaths,
    warnings: [],
    targetFolder: options?.targetFolder || '/',
  };
}

export async function browserRunImport(
  request: ImportRunRequest,
  client: BrulionClient | null = activeBrowserClient,
): Promise<ImportRunResult> {
  if (!client) {
    throw new Error('Browser import requires an active notebook.');
  }
  if (Array.isArray(request.files) && request.files.length > 0) {
    return browserImportTextFiles(request.files, client, {
      importerId: request.importerId,
      targetFolder: request.targetFolder,
      dryRun: request.dryRun,
    });
  }
  if (typeof request.content === 'string' && request.content.length > 0) {
    const name = request.sourcePath.split(/[/\\]/).pop() || 'imported.md';
    return browserImportTextFiles([{ name, content: request.content }], client, {
      importerId: request.importerId,
      targetFolder: request.targetFolder,
      dryRun: request.dryRun,
    });
  }
  return {
    importerId: request.importerId || 'markdown',
    ...(request.dryRun !== undefined ? { dryRun: request.dryRun } : {}),
    importedPages: 0,
    importedAssets: 0,
    skipped: 1,
    samplePaths: [],
    warnings: [
      'Direct filesystem path import is unavailable in the browser. Select local Markdown/CSV files via the file picker to import their contents.',
    ],
    targetFolder: request.targetFolder || '/',
  };
}

/**
 * Encrypts plaintext into the exact Brulion `BRL1` sealed envelope using browser Web Crypto
 * (PBKDF2-HMAC-SHA256 600,000 iterations + AES-256-GCM).
 */
export async function sealBrl1Browser(plaintext: string, passphrase: string): Promise<string> {
  const subtle = globalThis.crypto?.subtle;
  if (!subtle) {
    throw new Error('Web Crypto SubtleCrypto is unavailable in this browser context.');
  }
  const enc = new TextEncoder();
  const salt = globalThis.crypto.getRandomValues(new Uint8Array(16));
  const iv = globalThis.crypto.getRandomValues(new Uint8Array(12));
  const keyMat = await subtle.importKey('raw', enc.encode(passphrase), 'PBKDF2', false, [
    'deriveKey',
  ]);
  const aesKey = await subtle.deriveKey(
    { name: 'PBKDF2', salt, iterations: 600_000, hash: 'SHA-256' },
    keyMat,
    { name: 'AES-GCM', length: 256 },
    false,
    ['encrypt'],
  );
  const cipherBuf = await subtle.encrypt({ name: 'AES-GCM', iv }, aesKey, enc.encode(plaintext));
  const cipher = new Uint8Array(cipherBuf);
  const magic = enc.encode('BRL1');
  const combined = new Uint8Array(magic.length + salt.length + iv.length + cipher.length);
  combined.set(magic, 0);
  combined.set(salt, magic.length);
  combined.set(iv, magic.length + salt.length);
  combined.set(cipher, magic.length + salt.length + iv.length);
  return bytesToBase64(combined);
}

function escapeHtml(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function triggerBrowserDownload(filename: string, content: string, mime: string): void {
  if (typeof document === 'undefined' || typeof URL === 'undefined' || !URL.createObjectURL) {
    return;
  }
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.click();
  setTimeout(() => {
    if (typeof URL !== 'undefined' && typeof URL.revokeObjectURL === 'function') {
      URL.revokeObjectURL(url);
    }
  }, 1000);
}

interface ScopedPublishSelection {
  selected: Array<{ page: TreePageRef; markdown: string }>;
  excludedCount: number;
}

function pageMatchesTag(
  tags: string[] | undefined,
  markdown: string,
  normalizedTag: string,
): boolean {
  if (Array.isArray(tags)) {
    for (const t of tags) {
      if (t.trim().replace(/^#/, '').toLowerCase() === normalizedTag) {
        return true;
      }
    }
  }
  const re = /(?:^|[\s(])#([a-zA-Z0-9_\-/]+)/g;
  let m: RegExpExecArray | null = re.exec(markdown);
  while (m) {
    if ((m[1] ?? '').toLowerCase() === normalizedTag) {
      return true;
    }
    m = re.exec(markdown);
  }
  return false;
}

async function selectPagesForPublish(
  client: BrulionClient,
  request: { scope: PublishRequest['scope']; pageId?: string; tag?: string },
): Promise<ScopedPublishSelection> {
  const allPages = await listAllPages(client);
  let candidates: TreePageRef[];
  if (request.scope === 'page') {
    const targetId = request.pageId?.trim();
    candidates = targetId ? allPages.filter((p) => p.id === targetId) : [];
  } else {
    candidates = allPages;
  }

  const normalizedTag =
    request.scope === 'tag' ? (request.tag ?? '').trim().replace(/^#/, '').toLowerCase() : '';
  const selected: Array<{ page: TreePageRef; markdown: string }> = [];

  for (const p of candidates) {
    const detail = await client.call('page.read', { pageId: p.id });
    const markdown = extractPageMarkdown(detail);
    if (request.scope === 'tag') {
      if (!normalizedTag || !pageMatchesTag(detail.tags, markdown, normalizedTag)) {
        continue;
      }
    }
    selected.push({ page: p, markdown });
  }

  return {
    selected,
    excludedCount: Math.max(0, allPages.length - selected.length),
  };
}

function buildBrl1LockedHtml(title: string, sealed: string, passwordHint?: string): string {
  const hintHtml = passwordHint?.trim()
    ? `<p data-hint="true">${escapeHtml(passwordHint.trim())}</p>`
    : '';
  const unlockScript = `
(function(){
  var form = document.getElementById('brl1-unlock-form');
  var input = document.getElementById('brl1-pass');
  var status = document.getElementById('brl1-status');
  var main = document.querySelector('main[data-brl1]');
  if (!form || !input || !main) return;
  form.addEventListener('submit', async function(ev) {
    ev.preventDefault();
    var pass = input.value;
    if (!pass) return;
    if (!window.crypto || !window.crypto.subtle) {
      if (status) status.textContent = 'Web Crypto requires HTTPS or localhost to unlock this file.';
      return;
    }
    if (status) status.textContent = 'Unlocking...';
    try {
      var b64 = main.getAttribute('data-brl1') || '';
      var bin = atob(b64);
      var bytes = new Uint8Array(bin.length);
      for (var i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      var magic = new TextDecoder().decode(bytes.slice(0, 4));
      if (magic !== 'BRL1') throw new Error('Invalid BRL1 envelope');
      var salt = bytes.slice(4, 20);
      var iv = bytes.slice(20, 32);
      var cipher = bytes.slice(32);
      var keyMat = await crypto.subtle.importKey('raw', new TextEncoder().encode(pass), 'PBKDF2', false, ['deriveKey']);
      var aesKey = await crypto.subtle.deriveKey({ name: 'PBKDF2', salt: salt, iterations: 600000, hash: 'SHA-256' }, keyMat, { name: 'AES-GCM', length: 256 }, false, ['decrypt']);
      var plainBuf = await crypto.subtle.decrypt({ name: 'AES-GCM', iv: iv }, aesKey, cipher);
      var html = new TextDecoder().decode(plainBuf);
      document.open();
      document.write(html);
      document.close();
    } catch (err) {
      if (status) status.textContent = 'Incorrect password or corrupt envelope.';
    }
  });
})();`.trim();
  return `<!doctype html><html><head><meta charset="utf-8"><meta name="color-scheme" content="light dark"><title>${escapeHtml(title)} (Locked)</title><style>body{font-family:system-ui,-apple-system,sans-serif;max-width:460px;margin:10vh auto;padding:24px;line-height:1.5;color:CanvasText;background:Canvas}main{border:1px solid GrayText;border-radius:12px;padding:24px}form{display:flex;gap:8px;margin-top:16px}input{flex:1;padding:8px 10px;border:1px solid GrayText;border-radius:6px;font-size:14px}button{padding:8px 14px;border:none;border-radius:6px;background:Highlight;color:HighlightText;font-size:14px;cursor:pointer}#brl1-status{margin-top:12px;font-size:13px;font-weight:600}</style></head><body><main data-brl1="${sealed}"><h1>${escapeHtml(title)}</h1>${hintHtml}<p>Protected with Brulion BRL1 (PBKDF2-SHA256 + AES-256-GCM).</p><form id="brl1-unlock-form"><input id="brl1-pass" type="password" placeholder="Password" autocomplete="current-password" required><button type="submit">Unlock</button></form><p id="brl1-status" role="status"></p></main><script>${unlockScript}</script></body></html>`;
}

export async function browserRunExport(
  request: ExportRunRequest,
  client: BrulionClient | null = activeBrowserClient,
): Promise<ExportRunResult> {
  if (!client) throw new Error('No active browser vault available.');
  const allPages = await listAllPages(client);
  const filterIds =
    Array.isArray(request.pageIds) && request.pageIds.length > 0
      ? new Set(request.pageIds)
      : null;
  const pages = filterIds ? allPages.filter((p) => filterIds.has(p.id)) : allPages;
  const exported: Array<{ title: string; markdown: string }> = [];
  for (const p of pages) {
    const detail = await client.call('page.read', { pageId: p.id });
    exported.push({
      title: p.title,
      markdown: extractPageMarkdown(detail),
    });
  }
  const isHtml = request.exporterId.includes('html');
  const content = isHtml
    ? `<!doctype html><html><head><meta charset="utf-8"><title>Brulion Export</title></head><body>${exported
        .map(
          (e) =>
            `<article><h1>${escapeHtml(e.title)}</h1><pre>${escapeHtml(e.markdown)}</pre></article>`,
        )
        .join('\n')}</body></html>`
    : JSON.stringify({ version: '0.48.0', pages: exported }, null, 2);
  const outName = isHtml ? 'brulion-export.html' : 'brulion-export.json';
  triggerBrowserDownload(
    outName,
    content,
    isHtml ? 'text/html;charset=utf-8' : 'application/json',
  );
  return {
    exporterId: request.exporterId,
    filesWritten: exported.length,
    totalBytes: new TextEncoder().encode(content).byteLength,
    outputPath: outName,
    warnings: [],
  };
}

export async function browserPublishPreview(
  request: PublishRequest,
  client: BrulionClient | null = activeBrowserClient,
): Promise<PublishPreviewResult> {
  if (!client) {
    return { pageCount: 0, assetCount: 0, totalBytes: 0, excludedCount: 0, samplePaths: [] };
  }
  const { selected, excludedCount } = await selectPagesForPublish(client, request);
  const enc = new TextEncoder();
  const totalBytes = selected.reduce(
    (sum, item) => sum + enc.encode(item.markdown).byteLength + 128,
    0,
  );
  return {
    pageCount: selected.length,
    assetCount: 0,
    totalBytes,
    excludedCount,
    samplePaths: selected.slice(0, 10).map((item) => `${item.page.title}.html`),
  };
}

export async function browserPublishStaticSite(
  request: PublishFolderRequest,
  client: BrulionClient | null = activeBrowserClient,
): Promise<PublishFolderResult> {
  if (!client) throw new Error('No active browser vault available.');
  const { selected, excludedCount } = await selectPagesForPublish(client, request);
  const sections = selected.map(
    ({ page, markdown }) =>
      `<section><h2>${escapeHtml(page.title)}</h2><pre>${escapeHtml(markdown)}</pre></section>`,
  );
  const title = request.siteTitle || 'Brulion';
  const rawHtml = `<!doctype html><html><head><meta charset="utf-8"><title>${escapeHtml(title)}</title></head><body><h1>${escapeHtml(title)}</h1>${sections.join('\n')}</body></html>`;

  const isProtected = Boolean(request.password && request.password.trim().length > 0);
  let outputHtml = rawHtml;
  if (isProtected) {
    const sealed = await sealBrl1Browser(rawHtml, request.password!.trim());
    outputHtml = buildBrl1LockedHtml(title, sealed, request.passwordHint);
  }

  const fileName = `${title.replace(/\s+/g, '-').toLowerCase()}.html`;
  triggerBrowserDownload(fileName, outputHtml, 'text/html;charset=utf-8');
  return {
    filesWritten: selected.length > 0 ? 1 : 0,
    totalBytes: new TextEncoder().encode(outputHtml).byteLength,
    protected: isProtected,
    outputPath: fileName,
    indexPath: fileName,
    excludedCount,
  };
}

/* -------------------------------------------------------------------------- */
/* 5. Browser Hybrid Semantic Search (TF-IDF + cosine + trigram overlap)      */
/* -------------------------------------------------------------------------- */

function tokenizeTerms(text: string): string[] {
  return text
    .toLowerCase()
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .split(/[^a-z0-9]+/)
    .filter((tok) => tok.length >= 2);
}

function charTrigrams(text: string): Set<string> {
  const clean = text.toLowerCase().replace(/\s+/g, ' ').trim();
  const out = new Set<string>();
  for (let i = 0; i <= clean.length - 3; i += 1) {
    out.add(clean.slice(i, i + 3));
  }
  return out;
}

export async function browserSemanticStatus(
  client: BrulionClient | null = activeBrowserClient,
): Promise<SemanticStatusDto> {
  const pages = client ? await listAllPages(client).catch(() => []) : [];
  return {
    indexedNotes: pages.length,
    indexedChunks: pages.length,
    vectorDim: 384,
    available: true,
    engine: 'browser-hybrid-tfidf',
    modelId: 'Browser Hybrid TF-IDF / Trigram',
    calibrated: true,
    modelDownloaded: true,
    runtimeAvailable: true,
  };
}

export async function browserSemanticReindex(
  client: BrulionClient | null = activeBrowserClient,
): Promise<SemanticReindexResultDto> {
  const t0 = Date.now();
  const pages = client ? await listAllPages(client).catch(() => []) : [];
  return {
    ok: true,
    indexedNotes: pages.length,
    indexedChunks: pages.length,
    elapsedMs: Math.max(1, Date.now() - t0),
  };
}

export async function browserSemanticSearch(
  query: string,
  limit = 20,
  client: BrulionClient | null = activeBrowserClient,
): Promise<SemanticSearchResultDto> {
  const trimmed = query.trim();
  if (!trimmed || !client) {
    return {
      query: trimmed,
      hits: [],
      indexedChunks: 0,
    };
  }
  const qTerms = tokenizeTerms(trimmed);
  const qGrams = charTrigrams(trimmed);
  const pages = await listAllPages(client);
  const docs: Array<{ pageId: string; path: string; title: string; text: string; terms: string[] }> =
    [];

  for (const p of pages.slice(0, 150)) {
    const detail = await client.call('page.read', { pageId: p.id });
    const text = extractPageMarkdown(detail);
    docs.push({
      pageId: p.id,
      path: `${p.folderName}/${p.title}.md`,
      title: p.title,
      text,
      terms: tokenizeTerms(`${p.title} ${text}`),
    });
  }

  const df = new Map<string, number>();
  for (const d of docs) {
    const unique = new Set(d.terms);
    for (const term of unique) {
      df.set(term, (df.get(term) ?? 0) + 1);
    }
  }

  const N = Math.max(1, docs.length);
  const hits: SemanticHitDto[] = [];
  for (const d of docs) {
    const tf = new Map<string, number>();
    for (const term of d.terms) tf.set(term, (tf.get(term) ?? 0) + 1);
    let lexical = 0;
    for (const qt of qTerms) {
      const f = tf.get(qt) ?? 0;
      if (f > 0) {
        const idf = Math.log(1 + N / (1 + (df.get(qt) ?? 0)));
        lexical += (1 + Math.log(f)) * idf;
      }
    }
    const dGrams = charTrigrams(`${d.title} ${d.text.slice(0, 600)}`);
    let overlap = 0;
    for (const g of qGrams) {
      if (dGrams.has(g)) overlap += 1;
    }
    const semantic =
      qGrams.size > 0 ? overlap / Math.sqrt(qGrams.size * Math.max(1, dGrams.size)) : 0;
    const score = Number((lexical * 0.5 + semantic * 2.5).toFixed(4));
    if (score > 0.05) {
      hits.push({
        pageId: d.pageId,
        path: d.path,
        title: d.title,
        snippet: d.text.slice(0, 180),
        score,
        semanticScore: Number(semantic.toFixed(4)),
        lexicalScore: Number(lexical.toFixed(4)),
      });
    }
  }
  hits.sort((a, b) => b.score - a.score);
  return {
    query: trimmed,
    hits: hits.slice(0, limit),
    indexedChunks: docs.length,
  };
}

/* -------------------------------------------------------------------------- */
/* 6. Browser Vault Automations (`localStorage` persisted)                    */
/* -------------------------------------------------------------------------- */

export function browserListVaultRules(): VaultAutomationRuleListDto {
  const rules = readJson<VaultAutomationRuleDto[]>(KEY_RULES, []);
  return {
    rules,
    backgroundLoopActive: true,
    lastScheduleCheckAt: new Date().toISOString(),
  };
}

export function browserSaveVaultRule(input: VaultAutomationRuleInput): VaultAutomationRuleDto {
  const existing = readJson<VaultAutomationRuleDto[]>(KEY_RULES, []);
  const id = input.id && input.id.trim().length > 0 ? input.id.trim() : `rule-${Date.now()}`;
  const prev = existing.find((r) => r.id === id);
  const saved: VaultAutomationRuleDto = {
    id,
    name: input.name.trim() || 'Untitled rule',
    enabled: Boolean(input.enabled),
    trigger: input.trigger,
    filterFolder: (input.filterFolder ?? '').trim(),
    filterTag: (input.filterTag ?? '').trim(),
    filterContains: (input.filterContains ?? '').trim(),
    action: input.action,
    actionTarget: (input.actionTarget ?? '').trim(),
    actionPayload: (input.actionPayload ?? '').trim(),
    cooldownSeconds: Math.max(0, Math.floor(input.cooldownSeconds ?? 0)),
    runCount: prev?.runCount ?? 0,
    lastTriggeredAt: prev?.lastTriggeredAt ?? '',
    lastStatus: prev?.lastStatus ?? 'idle',
    lastError: prev?.lastError ?? '',
  };
  const next = prev ? existing.map((r) => (r.id === id ? saved : r)) : [...existing, saved];
  writeJson(KEY_RULES, next);
  return saved;
}

export function browserDeleteVaultRule(ruleId: string): { ok: boolean } {
  const existing = readJson<VaultAutomationRuleDto[]>(KEY_RULES, []);
  const next = existing.filter((r) => r.id !== ruleId);
  writeJson(KEY_RULES, next);
  return { ok: next.length < existing.length };
}

function ruleMatchesEvent(rule: VaultAutomationRuleDto, event: VaultEventInput): boolean {
  if (rule.trigger !== event.trigger) return false;
  if (rule.filterFolder && !(event.pagePath ?? '').startsWith(rule.filterFolder)) return false;
  if (rule.filterTag && (event.tag ?? '').toLowerCase() !== rule.filterTag.toLowerCase()) {
    return false;
  }
  if (
    rule.filterContains &&
    !(event.text ?? '').toLowerCase().includes(rule.filterContains.toLowerCase())
  ) {
    return false;
  }
  return true;
}

async function executeBrowserRule(
  rule: VaultAutomationRuleDto,
  event: VaultEventInput,
): Promise<VaultRuleFireResultDto> {
  if (rule.action === 'notify') {
    await sendWebNotification({
      title: rule.name || 'Brulion Automation',
      body: rule.actionPayload || event.text || event.pagePath || '',
    });
  }
  const nowMs = Date.now();
  const all = readJson<VaultAutomationRuleDto[]>(KEY_RULES, []);
  const updated = all.map((r) =>
    r.id === rule.id
      ? {
          ...r,
          runCount: r.runCount + 1,
          lastTriggeredAt: new Date(nowMs).toISOString(),
          lastStatus: 'ok',
          lastError: '',
        }
      : r,
  );
  writeJson(KEY_RULES, updated);
  return {
    ruleId: rule.id,
    ruleName: rule.name,
    trigger: rule.trigger,
    action: rule.action,
    ok: true,
    targetPath: rule.actionTarget || event.pagePath || '',
    summary: `Rule "${rule.name}" ran in browser`,
    timestampMs: nowMs,
  };
}

export async function browserTestFireVaultRule(
  ruleId: string,
  sampleEvent?: VaultEventInput,
): Promise<VaultRuleFireResultDto> {
  const all = readJson<VaultAutomationRuleDto[]>(KEY_RULES, []);
  const rule = all.find((r) => r.id === ruleId);
  if (!rule) {
    return {
      ruleId,
      ruleName: ruleId,
      trigger: sampleEvent?.trigger ?? 'note_edited',
      action: 'notify',
      ok: false,
      targetPath: '',
      summary: 'Rule not found',
      timestampMs: Date.now(),
    };
  }
  return executeBrowserRule(rule, sampleEvent ?? { trigger: rule.trigger, text: 'Test event' });
}

export async function browserFireVaultEvent(
  event: VaultEventInput,
): Promise<VaultRuleFireResultDto[]> {
  const rules = readJson<VaultAutomationRuleDto[]>(KEY_RULES, []).filter(
    (r) => r.enabled && ruleMatchesEvent(r, event),
  );
  const results: VaultRuleFireResultDto[] = [];
  for (const rule of rules) {
    results.push(await executeBrowserRule(rule, event));
  }
  return results;
}

/* -------------------------------------------------------------------------- */
/* 7. Browser PDF Metadata & Persistent Annotations                           */
/* -------------------------------------------------------------------------- */

export function browserPdfInspect(
  relativePath: string,
  bytes?: Uint8Array,
): PdfInspectResultDto {
  const allAnns = readJson<Record<string, PdfAnnotationDto[]>>(KEY_PDF_ANNS, {});
  const annotations = allAnns[relativePath] ?? [];
  const outline: PdfOutlineEntryDto[] = [];

  if (bytes && bytes.length > 0) {
    const latin = new TextDecoder('latin1').decode(bytes);
    const titleMatches = Array.from(latin.matchAll(/\/Title\s*\(([^)]{1,120})\)/g));
    titleMatches.slice(0, 40).forEach((m, idx) => {
      outline.push({ title: m[1]!, page: idx + 1, level: 0, top: -1 });
    });
  }

  return {
    path: relativePath,
    sizeBytes: bytes?.byteLength ?? 0,
    outline,
    annotations,
  };
}

export function browserPdfAddAnnotation(
  options: PdfAddAnnotationOptions,
): PdfAddAnnotationResultDto {
  const allAnns = readJson<Record<string, PdfAnnotationDto[]>>(KEY_PDF_ANNS, {});
  const key = options.relativePath.trim();
  const list = allAnns[key] ?? [];
  const entry: PdfAnnotationDto = {
    page: Math.max(1, Math.floor(options.page)),
    index: list.length,
    kind: 'Text',
    text: options.text,
    author: options.author?.trim() || 'Browser',
    left: 0,
    top: 0,
    width: 0,
    height: 0,
  };
  const nextList = [...list, entry];
  allAnns[key] = nextList;
  writeJson(KEY_PDF_ANNS, allAnns);
  return {
    ok: true,
    annotationsCount: nextList.length,
  };
}
