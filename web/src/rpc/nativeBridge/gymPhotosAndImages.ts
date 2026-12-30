import { convertFileSrc } from '@tauri-apps/api/core';
import { isTauriRuntime } from '../transports/tauri';
import { invoke } from './internal';

// ---------------------------------------------------------------------------
// Offline cache for pinned free-exercise-db exercise photos (Tauri asset
// protocol on desktop/Android, Cache Storage API in the browser).
// ---------------------------------------------------------------------------

export const PINNED_FREE_EXERCISE_DB_COMMIT = 'f00c92c7dcf1216a928a52c3706c7ce8e2f71ed5';

export const PINNED_FREE_EXERCISE_DB_PREFIX = `https://raw.githubusercontent.com/yuhonas/free-exercise-db/${PINNED_FREE_EXERCISE_DB_COMMIT}/exercises/`;

export const GYM_PHOTO_CACHE_NAME = 'brulion-gym-photos-v1';

export const GYM_PHOTO_CACHE_MAX_BYTES = 100 * 1024 * 1024;

export const GYM_PHOTO_MAX_BYTES = 5 * 1024 * 1024;

const GYM_PHOTO_MIN_BYTES = 32;

const GYM_PHOTO_TOUCH_INTERVAL_MS = 60_000;

const GYM_PHOTO_FOLDER_RE = /^[A-Za-z0-9_\-(),']{1,128}$/;

const GYM_PHOTO_FRAME_RE = /^[0-7]\.jpg$/;

export interface GymPhotoCacheResolveDto {
  cached: boolean;
  filePath?: string;
  fromCache: boolean;
  sizeBytes: number;
  error?: string;
}

export interface GymPhotoCacheStatusDto {
  count: number;
  totalBytes: number;
  maxBytes: number;
  cacheDir: string;
}

export interface GymPhotoCacheClearDto {
  removedFiles: number;
  freedBytes: number;
}

export interface GymPhotoResolvedResult {
  ok: boolean;
  src: string | null;
  fromCache: boolean;
  sizeBytes: number;
  error?: string;
}

/**
 * Strictly validates that `raw` is an `https://` frame address of the pinned `free-exercise-db`
 * commit (`<PINNED_FREE_EXERCISE_DB_PREFIX><plain-folder>/<0..=7>.jpg`).
 */
export function safePinnedExercisePhotoUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  for (let i = 0; i < trimmed.length; i += 1) {
    const code = trimmed.charCodeAt(i);
    if (code <= 0x20 || code === 0x7f) return null;
    const ch = trimmed[i];
    if (ch === '?' || ch === '#' || ch === '\\' || ch === '%') return null;
  }
  if (!trimmed.startsWith(PINNED_FREE_EXERCISE_DB_PREFIX)) return null;
  const rest = trimmed.slice(PINNED_FREE_EXERCISE_DB_PREFIX.length);
  const slash = rest.indexOf('/');
  if (slash <= 0 || rest.indexOf('/', slash + 1) !== -1) return null;
  const folder = rest.slice(0, slash);
  const file = rest.slice(slash + 1);
  if (folder === '.' || folder === '..' || !GYM_PHOTO_FOLDER_RE.test(folder)) return null;
  if (!GYM_PHOTO_FRAME_RE.test(file)) return null;
  return trimmed;
}

function bytesContainSequence(data: Uint8Array, start: number, needle: number[]): boolean {
  const end = data.length - needle.length;
  for (let i = Math.max(0, start); i <= end; i += 1) {
    let matched = true;
    for (let j = 0; j < needle.length; j += 1) {
      if (data[i + j] !== needle[j]) {
        matched = false;
        break;
      }
    }
    if (matched) return true;
  }
  return false;
}

/** Validates raster image magic bytes and basic structural integrity (rejects HTML/SVG/corrupt). */
export function sniffGymPhotoMime(data: Uint8Array): string | null {
  if (data.byteLength < GYM_PHOTO_MIN_BYTES || data.byteLength > GYM_PHOTO_MAX_BYTES) {
    return null;
  }
  // JPEG: SOI (FF D8 FF) + EOI (FF D9)
  if (data[0] === 0xff && data[1] === 0xd8 && data[2] === 0xff) {
    return bytesContainSequence(data, 2, [0xff, 0xd9]) ? 'image/jpeg' : null;
  }
  // PNG: 8-byte signature + IHDR at offset 12 + IEND chunk
  if (
    data.byteLength >= 33 &&
    data[0] === 0x89 &&
    data[1] === 0x50 &&
    data[2] === 0x4e &&
    data[3] === 0x47 &&
    data[4] === 0x0d &&
    data[5] === 0x0a &&
    data[6] === 0x1a &&
    data[7] === 0x0a &&
    data[12] === 0x49 &&
    data[13] === 0x48 &&
    data[14] === 0x44 &&
    data[15] === 0x52 &&
    bytesContainSequence(data, 16, [0x49, 0x45, 0x4e, 0x44])
  ) {
    return 'image/png';
  }
  // WebP: RIFF <len> WEBP
  if (
    data.byteLength >= 16 &&
    data[0] === 0x52 &&
    data[1] === 0x49 &&
    data[2] === 0x46 &&
    data[3] === 0x46 &&
    data[8] === 0x57 &&
    data[9] === 0x45 &&
    data[10] === 0x42 &&
    data[11] === 0x50
  ) {
    const riffLen = (data[4]! | (data[5]! << 8) | (data[6]! << 16) | (data[7]! << 24)) >>> 0;
    return riffLen >= 12 && riffLen + 8 <= data.byteLength ? 'image/webp' : null;
  }
  // GIF87a / GIF89a + trailer 0x3B
  if (
    data[0] === 0x47 &&
    data[1] === 0x49 &&
    data[2] === 0x46 &&
    data[3] === 0x38 &&
    (data[4] === 0x37 || data[4] === 0x39) &&
    data[5] === 0x61
  ) {
    return bytesContainSequence(data, 6, [0x3b]) ? 'image/gif' : null;
  }
  // AVIF: ISO BMFF `ftyp` box containing `avif` or `avis`
  if (data[4] === 0x66 && data[5] === 0x74 && data[6] === 0x79 && data[7] === 0x70) {
    const boxSize = ((data[0]! << 24) | (data[1]! << 16) | (data[2]! << 8) | data[3]!) >>> 0;
    const end = Math.min(data.byteLength, Math.max(16, boxSize));
    for (let at = 8; at + 4 <= end; at += at === 8 ? 8 : 4) {
      if (
        data[at] === 0x61 &&
        data[at + 1] === 0x76 &&
        data[at + 2] === 0x69 &&
        (data[at + 3] === 0x66 || data[at + 3] === 0x73)
      ) {
        return 'image/avif';
      }
    }
  }
  return null;
}

export function hasBrowserGymPhotoCache(): boolean {
  return (
    typeof globalThis.caches !== 'undefined' &&
    globalThis.caches !== null &&
    typeof globalThis.caches.open === 'function'
  );
}

export function isGymPhotoCacheAvailable(): boolean {
  return isTauriRuntime() || hasBrowserGymPhotoCache();
}

const gymPhotoInFlight = new Map<string, Promise<GymPhotoResolvedResult>>();

const gymPhotoBlobUrls = new Map<string, string>();

let gymPhotoCacheEpoch = 0;

function revokeBlobUrl(url: string): void {
  if (url.startsWith('blob:') && typeof URL !== 'undefined' && typeof URL.revokeObjectURL === 'function') {
    try {
      URL.revokeObjectURL(url);
    } catch {
      // ignore in test environments
    }
  }
}

export function resetGymPhotoCacheMemory(): void {
  gymPhotoCacheEpoch += 1;
  gymPhotoInFlight.clear();
  for (const objectUrl of gymPhotoBlobUrls.values()) {
    revokeBlobUrl(objectUrl);
  }
  gymPhotoBlobUrls.clear();
}

export function evictGymPhotoMemoryUrl(pinnedUrl: string): void {
  const existing = gymPhotoBlobUrls.get(pinnedUrl);
  if (existing) {
    revokeBlobUrl(existing);
    gymPhotoBlobUrls.delete(pinnedUrl);
  }
}

function makeBrowserPhotoObjectUrl(pinnedUrl: string, bytes: Uint8Array, mime: string): string {
  const existing = gymPhotoBlobUrls.get(pinnedUrl);
  if (existing) return existing;
  let objectUrl: string;
  if (typeof URL !== 'undefined' && typeof URL.createObjectURL === 'function') {
    const copy = new Uint8Array(bytes.byteLength);
    copy.set(bytes);
    objectUrl = URL.createObjectURL(new Blob([copy], { type: mime }));
  } else {
    let binary = '';
    for (let i = 0; i < bytes.byteLength; i += 1) {
      binary += String.fromCharCode(bytes[i]!);
    }
    objectUrl = `data:${mime};base64,${btoa(binary)}`;
  }
  gymPhotoBlobUrls.set(pinnedUrl, objectUrl);
  return objectUrl;
}

async function pruneBrowserGymPhotoCache(
  cache: Cache,
  maxBytes: number,
  protectedUrl?: string,
): Promise<void> {
  const keys = await cache.keys();
  const entries: Array<{ url: string; size: number; used: number }> = [];
  let totalBytes = 0;
  for (const req of keys) {
    const res = await cache.match(req);
    if (!res) continue;
    const sizeHeader = Number(res.headers.get('X-Brulion-Size'));
    const size =
      Number.isFinite(sizeHeader) && sizeHeader > 0
        ? sizeHeader
        : (await res.clone().arrayBuffer()).byteLength;
    const usedHeader = Number(res.headers.get('X-Brulion-Used'));
    const used = Number.isFinite(usedHeader) ? usedHeader : 0;
    totalBytes += size;
    entries.push({ url: req.url, size, used });
  }
  if (totalBytes <= maxBytes) return;
  entries.sort((a, b) => a.used - b.used || a.url.localeCompare(b.url));
  for (const entry of entries) {
    if (totalBytes <= maxBytes) break;
    if (protectedUrl && entry.url === protectedUrl) continue;
    if (await cache.delete(entry.url)) {
      evictGymPhotoMemoryUrl(entry.url);
      totalBytes = Math.max(0, totalBytes - entry.size);
    }
  }
}

export async function gymPhotoCacheResolve(
  url: string,
  allowNetwork = true,
  maxCacheBytes = GYM_PHOTO_CACHE_MAX_BYTES,
): Promise<GymPhotoResolvedResult> {
  const pinned = safePinnedExercisePhotoUrl(url);
  if (!pinned) {
    return {
      ok: false,
      src: null,
      fromCache: false,
      sizeBytes: 0,
      error: 'EINVAL: only pinned free-exercise-db https:// URLs are allowed',
    };
  }

  if (isTauriRuntime()) {
    const epoch = gymPhotoCacheEpoch;
    const flightKey = `${epoch}:tauri:${pinned}:${allowNetwork ? '1' : '0'}`;
    const existing = gymPhotoInFlight.get(flightKey);
    if (existing) return existing;
    const task = (async (): Promise<GymPhotoResolvedResult> => {
      try {
        const res = await invoke<Partial<GymPhotoCacheResolveDto>>('gym_photo_cache_resolve', {
          url: pinned,
          allowNetwork,
        });
        if (res?.cached && typeof res.filePath === 'string' && res.filePath.length > 0) {
          return {
            ok: true,
            src: convertFileSrc(res.filePath),
            fromCache: Boolean(res.fromCache),
            sizeBytes: typeof res.sizeBytes === 'number' ? res.sizeBytes : 0,
          };
        }
        return {
          ok: false,
          src: null,
          fromCache: false,
          sizeBytes: 0,
          error: typeof res?.error === 'string' ? res.error : undefined,
        };
      } catch (err) {
        return {
          ok: false,
          src: null,
          fromCache: false,
          sizeBytes: 0,
          error: err instanceof Error ? err.message : String(err ?? ''),
        };
      } finally {
        gymPhotoInFlight.delete(flightKey);
      }
    })();
    gymPhotoInFlight.set(flightKey, task);
    return task;
  }

  if (hasBrowserGymPhotoCache()) {
    const epoch = gymPhotoCacheEpoch;
    const flightKey = `${epoch}:web:${pinned}:${allowNetwork ? '1' : '0'}`;
    const existing = gymPhotoInFlight.get(flightKey);
    if (existing) return existing;
    const task = (async (): Promise<GymPhotoResolvedResult> => {
      try {
        const cache = await globalThis.caches.open(GYM_PHOTO_CACHE_NAME);
        const hit = await cache.match(pinned);
        if (hit) {
          const buf = await hit.arrayBuffer();
          const bytes = new Uint8Array(buf);
          const mime = sniffGymPhotoMime(bytes);
          if (!mime) {
            await cache.delete(pinned);
            evictGymPhotoMemoryUrl(pinned);
          } else {
            const now = Date.now();
            const prevUsed = Number(hit.headers.get('X-Brulion-Used'));
            if (!Number.isFinite(prevUsed) || now - prevUsed >= GYM_PHOTO_TOUCH_INTERVAL_MS) {
              try {
                await cache.put(
                  pinned,
                  new Response(bytes, {
                    status: 200,
                    headers: {
                      'Content-Type': mime,
                      'X-Brulion-Size': String(bytes.byteLength),
                      'X-Brulion-Used': String(now),
                    },
                  }),
                );
              } catch {
                // Quota or read-only touch errors never block serving the valid cached image.
              }
            }
            if (epoch !== gymPhotoCacheEpoch) {
              return { ok: false, src: null, fromCache: false, sizeBytes: 0 };
            }
            return {
              ok: true,
              src: makeBrowserPhotoObjectUrl(pinned, bytes, mime),
              fromCache: true,
              sizeBytes: bytes.byteLength,
            };
          }
        }

        if (!allowNetwork || typeof globalThis.fetch !== 'function') {
          return { ok: false, src: null, fromCache: false, sizeBytes: 0 };
        }

        const resp = await globalThis.fetch(pinned, {
          mode: 'cors',
          credentials: 'omit',
          referrerPolicy: 'no-referrer',
          redirect: 'error',
        });
        if (!resp.ok) {
          return {
            ok: false,
            src: null,
            fromCache: false,
            sizeBytes: 0,
            error: `HTTP ${resp.status}`,
          };
        }
        const announced = Number(resp.headers.get('content-length'));
        if (Number.isFinite(announced) && announced > GYM_PHOTO_MAX_BYTES) {
          return {
            ok: false,
            src: null,
            fromCache: false,
            sizeBytes: 0,
            error: 'EINVAL: photo exceeds size limit',
          };
        }
        const buf = await resp.arrayBuffer();
        const bytes = new Uint8Array(buf);
        const mime = sniffGymPhotoMime(bytes);
        if (!mime || bytes.byteLength > maxCacheBytes) {
          return {
            ok: false,
            src: null,
            fromCache: false,
            sizeBytes: 0,
            error: 'EINVAL: invalid or oversized exercise photo',
          };
        }
        if (epoch !== gymPhotoCacheEpoch) {
          return { ok: false, src: null, fromCache: false, sizeBytes: 0 };
        }
        try {
          await cache.put(
            pinned,
            new Response(bytes, {
              status: 200,
              headers: {
                'Content-Type': mime,
                'X-Brulion-Size': String(bytes.byteLength),
                'X-Brulion-Used': String(Date.now()),
              },
            }),
          );
          await pruneBrowserGymPhotoCache(cache, maxCacheBytes, pinned);
        } catch {
          // Storage quota failure still lets the verified image display for this session.
        }
        return {
          ok: true,
          src: makeBrowserPhotoObjectUrl(pinned, bytes, mime),
          fromCache: false,
          sizeBytes: bytes.byteLength,
        };
      } catch (err) {
        return {
          ok: false,
          src: null,
          fromCache: false,
          sizeBytes: 0,
          error: err instanceof Error ? err.message : String(err ?? ''),
        };
      } finally {
        gymPhotoInFlight.delete(flightKey);
      }
    })();
    gymPhotoInFlight.set(flightKey, task);
    return task;
  }

  return {
    ok: true,
    src: pinned,
    fromCache: false,
    sizeBytes: 0,
  };
}

export async function gymPhotoCacheStatus(): Promise<GymPhotoCacheStatusDto> {
  if (isTauriRuntime()) {
    try {
      const res = await invoke<Partial<GymPhotoCacheStatusDto>>('gym_photo_cache_status');
      return {
        count: typeof res?.count === 'number' ? res.count : 0,
        totalBytes: typeof res?.totalBytes === 'number' ? res.totalBytes : 0,
        maxBytes: typeof res?.maxBytes === 'number' ? res.maxBytes : GYM_PHOTO_CACHE_MAX_BYTES,
        cacheDir: typeof res?.cacheDir === 'string' ? res.cacheDir : '',
      };
    } catch {
      return { count: 0, totalBytes: 0, maxBytes: GYM_PHOTO_CACHE_MAX_BYTES, cacheDir: '' };
    }
  }
  if (hasBrowserGymPhotoCache()) {
    try {
      if (typeof globalThis.caches.has === 'function') {
        const exists = await globalThis.caches.has(GYM_PHOTO_CACHE_NAME);
        if (!exists) {
          return {
            count: 0,
            totalBytes: 0,
            maxBytes: GYM_PHOTO_CACHE_MAX_BYTES,
            cacheDir: GYM_PHOTO_CACHE_NAME,
          };
        }
      }
      const cache = await globalThis.caches.open(GYM_PHOTO_CACHE_NAME);
      const keys = await cache.keys();
      let count = 0;
      let totalBytes = 0;
      for (const req of keys) {
        if (!safePinnedExercisePhotoUrl(req.url)) continue;
        const res = await cache.match(req);
        if (!res) continue;
        const sizeHeader = Number(res.headers.get('X-Brulion-Size'));
        const size =
          Number.isFinite(sizeHeader) && sizeHeader > 0
            ? sizeHeader
            : (await res.clone().arrayBuffer()).byteLength;
        if (size < GYM_PHOTO_MIN_BYTES || size > GYM_PHOTO_MAX_BYTES) continue;
        count += 1;
        totalBytes += size;
      }
      return {
        count,
        totalBytes,
        maxBytes: GYM_PHOTO_CACHE_MAX_BYTES,
        cacheDir: GYM_PHOTO_CACHE_NAME,
      };
    } catch {
      return {
        count: 0,
        totalBytes: 0,
        maxBytes: GYM_PHOTO_CACHE_MAX_BYTES,
        cacheDir: GYM_PHOTO_CACHE_NAME,
      };
    }
  }
  return { count: 0, totalBytes: 0, maxBytes: GYM_PHOTO_CACHE_MAX_BYTES, cacheDir: '' };
}

export async function gymPhotoCacheClear(): Promise<GymPhotoCacheClearDto> {
  resetGymPhotoCacheMemory();
  if (isTauriRuntime()) {
    const res = await invoke<Partial<GymPhotoCacheClearDto>>('gym_photo_cache_clear');
    return {
      removedFiles: typeof res?.removedFiles === 'number' ? res.removedFiles : 0,
      freedBytes: typeof res?.freedBytes === 'number' ? res.freedBytes : 0,
    };
  }
  if (hasBrowserGymPhotoCache()) {
    try {
      const before = await gymPhotoCacheStatus();
      await globalThis.caches.delete(GYM_PHOTO_CACHE_NAME);
      return { removedFiles: before.count, freedBytes: before.totalBytes };
    } catch {
      return { removedFiles: 0, freedBytes: 0 };
    }
  }
  return { removedFiles: 0, freedBytes: 0 };
}

export interface VaultImageCopyResult {
  ok: boolean;
  status: string;
  path: string;
  needsFallbackPng: boolean;
  error?: string;
}

export interface VaultImageShareResult {
  ok: boolean;
  status: string;
  path: string;
  error?: string;
}

export interface VaultImageSaveResult {
  ok: boolean;
  cancelled: boolean;
  savedPath?: string;
  error?: string;
}

/**
 * Copies a notebook image to the OS clipboard via the vault-jailed Rust command
 * (`vault_copy_image` in `src-tauri/src/image_actions.rs`).
 */
export async function vaultCopyImage(
  relPath: string,
  fallbackPngBase64?: string,
): Promise<VaultImageCopyResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      status: 'unsupported',
      path: relPath,
      needsFallbackPng: false,
      error: 'Native runtime unavailable',
    };
  }
  return invoke<VaultImageCopyResult>('vault_copy_image', {
    relPath,
    ...(fallbackPngBase64 ? { fallbackPngBase64 } : {}),
  });
}

/**
 * Opens Android's native `ACTION_SEND` Sharesheet for a notebook image via `vault_share_image`.
 */
export async function vaultShareImage(
  relPath: string,
  options?: { title?: string; chooserTitle?: string },
): Promise<VaultImageShareResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      status: 'unsupported',
      path: relPath,
      error: 'Native runtime unavailable',
    };
  }
  return invoke<VaultImageShareResult>('vault_share_image', {
    relPath,
    ...(options?.title ? { title: options.title } : {}),
    ...(options?.chooserTitle ? { chooserTitle: options.chooserTitle } : {}),
  });
}

/**
 * Opens a desktop Save As dialog and writes a lossless byte-for-byte copy of a notebook image
 * via `vault_save_image_copy`.
 */
export async function vaultSaveImageCopy(
  relPath: string,
  options?: { dialogTitle?: string },
): Promise<VaultImageSaveResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      cancelled: false,
      error: 'Native runtime unavailable',
    };
  }
  return invoke<VaultImageSaveResult>('vault_save_image_copy', {
    relPath,
    ...(options?.dialogTitle ? { dialogTitle: options.dialogTitle } : {}),
  });
}

/**
 * Reveals a notebook image in the desktop OS file manager via `vault_reveal_image`.
 */
export async function vaultRevealImage(relPath: string): Promise<boolean> {
  if (!isTauriRuntime()) {
    return false;
  }
  return Boolean(await invoke<boolean>('vault_reveal_image', { relPath }));
}
