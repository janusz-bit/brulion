import { convertFileSrc } from '@tauri-apps/api/core';
import { isTauriRuntime } from '../transports/tauri';
import { invokeTyped } from './internal';

// ---------------------------------------------------------------------------
// SSRF-guarded, device-local rich link previews (OpenGraph / oEmbed).
// Metadata and thumbnail fetches run exclusively in Rust on desktop/Android;
// the browser WASM edition explicitly returns an honest unsupported error.
// ---------------------------------------------------------------------------

export interface LinkPreviewResult {
  ok: boolean;
  fromCache: boolean;
  url?: string;
  title?: string;
  description?: string;
  siteName?: string;
  imageUrl?: string;
  /** Safe asset-protocol URL of the cached local thumbnail (never a raw remote URL). */
  thumbnailSrc?: string;
  errorCode?: string;
  error?: string;
  unsupported?: boolean;
}

export interface LinkPreviewCacheStatus {
  supported: boolean;
  count: number;
  totalBytes: number;
  maxBytes: number;
  cacheDir: string;
}

export interface LinkPreviewCacheClearResult {
  removedFiles: number;
  freedBytes: number;
}

export interface LinkPreviewFetchOptions {
  allowNetwork?: boolean;
  isAuto?: boolean;
  pagePath?: string;
}

export const BROWSER_LINK_PREVIEW_UNSUPPORTED_ERROR =
  'Rich link previews are unavailable in the browser edition due to CORS and SSRF restrictions.';

const inFlightPreviews = new Map<string, Promise<LinkPreviewResult>>();
let cacheEpoch = 0;

/**
 * Fetches (or retrieves from the device-local cache) sanitized OpenGraph/oEmbed metadata for a
 * standalone public web bookmark URL.
 *
 * - On desktop and Android (Tauri): executes strictly in Rust via `link_preview_fetch` with SSRF,
 *   DNS, redirect, cookie/referrer, App Lock, and locked `.mdenc` protections.
 * - In the browser WASM edition: returns an explicit `browser_unsupported` error honestly instead
 *   of attempting cross-origin fetches or returning a fake stub.
 */
export async function linkPreviewFetch(
  url: string,
  options: LinkPreviewFetchOptions = {},
): Promise<LinkPreviewResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      fromCache: false,
      unsupported: true,
      errorCode: 'browser_unsupported',
      error: BROWSER_LINK_PREVIEW_UNSUPPORTED_ERROR,
    };
  }

  const allowNetwork = options.allowNetwork ?? true;
  const isAuto = options.isAuto ?? false;
  const pagePath = options.pagePath ?? null;
  const epoch = cacheEpoch;
  const flightKey = `${epoch}:${url}:${allowNetwork ? '1' : '0'}:${isAuto ? '1' : '0'}:${pagePath ?? ''}`;
  const existing = inFlightPreviews.get(flightKey);
  if (existing) return existing;

  const task = (async (): Promise<LinkPreviewResult> => {
    try {
      const res = await invokeTyped('link_preview_fetch', {
        url,
        allowNetwork,
        isAuto,
        pagePath,
      });
      if (!res?.ok) {
        return {
          ok: false,
          fromCache: false,
          errorCode: res?.errorCode ?? 'fetch_failed',
          error: res?.error ?? undefined,
        };
      }
      const thumbnailSrc =
        typeof res.thumbnailPath === 'string' && res.thumbnailPath.length > 0
          ? convertFileSrc(res.thumbnailPath)
          : undefined;
      return {
        ok: true,
        fromCache: Boolean(res.fromCache),
        url: res.url ?? undefined,
        title: res.title ?? undefined,
        description: res.description ?? undefined,
        siteName: res.siteName ?? undefined,
        imageUrl: res.imageUrl ?? undefined,
        thumbnailSrc,
      };
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err ?? '');
      const errorCode = message.startsWith('locked:')
        ? 'locked'
        : message.startsWith('note_locked:')
          ? 'note_locked'
          : message.startsWith('disabled:')
            ? 'disabled'
            : 'invoke_failed';
      return {
        ok: false,
        fromCache: false,
        errorCode,
        error: message,
      };
    } finally {
      inFlightPreviews.delete(flightKey);
    }
  })();

  inFlightPreviews.set(flightKey, task);
  return task;
}

/** Returns device-local link preview cache usage (or `supported: false` in the browser edition). */
export async function linkPreviewCacheStatus(): Promise<LinkPreviewCacheStatus> {
  if (!isTauriRuntime()) {
    return {
      supported: false,
      count: 0,
      totalBytes: 0,
      maxBytes: 0,
      cacheDir: '',
    };
  }
  try {
    const res = await invokeTyped('link_preview_cache_status');
    return {
      supported: true,
      count: typeof res.count === 'number' ? res.count : 0,
      totalBytes: typeof res.totalBytes === 'number' ? res.totalBytes : 0,
      maxBytes: typeof res.maxBytes === 'number' ? res.maxBytes : 0,
      cacheDir: typeof res.cacheDir === 'string' ? res.cacheDir : '',
    };
  } catch {
    return {
      supported: false,
      count: 0,
      totalBytes: 0,
      maxBytes: 0,
      cacheDir: '',
    };
  }
}

/** Clears the device-local link preview metadata and thumbnail cache. */
export async function linkPreviewCacheClear(): Promise<LinkPreviewCacheClearResult> {
  cacheEpoch += 1;
  inFlightPreviews.clear();
  if (!isTauriRuntime()) {
    return { removedFiles: 0, freedBytes: 0 };
  }
  const res = await invokeTyped('link_preview_cache_clear');
  return {
    removedFiles: typeof res.removedFiles === 'number' ? res.removedFiles : 0,
    freedBytes: typeof res.freedBytes === 'number' ? res.freedBytes : 0,
  };
}
