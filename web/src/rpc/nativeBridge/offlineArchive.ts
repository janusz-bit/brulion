import { isTauriRuntime } from '../transports/tauri';
import { invokeTyped } from './internal';

// ---------------------------------------------------------------------------
// SSRF-guarded offline archiving of X, Bluesky, Reddit, YouTube, media/developer
// embeds, and web pages/articles into canonical Markdown + vault `assets/`.
// Runs exclusively in Rust on desktop/Android; the browser WASM edition returns
// an honest `browser_unsupported` result without stubs.
// ---------------------------------------------------------------------------

export interface OfflineArchiveResult {
  ok: boolean;
  kind?: string;
  canonicalUrl?: string;
  title?: string;
  author?: string;
  siteName?: string;
  markdown?: string;
  archivePageId?: string;
  archivePageTitle?: string;
  savedImages: number;
  failedImages: number;
  errorCode?: string;
  error?: string;
  unsupported?: boolean;
}

export interface OfflineArchiveOptions {
  isAuto?: boolean;
  pagePath?: string;
  createArchivePage?: boolean;
}

export const BROWSER_OFFLINE_ARCHIVE_UNSUPPORTED_ERROR =
  'Saving links offline is unavailable in the browser edition due to CORS and SSRF limits.';

const inFlightArchives = new Map<string, Promise<OfflineArchiveResult>>();

/**
 * Fetches and archives a public `http(s)` post or web page offline via Rust (`offline_archive_url`).
 *
 * - On desktop and Android (Tauri): runs with SSRF, DNS, redirect, cookie/referrer, App Lock,
 *   locked `.mdenc`, byte-cap, and raster magic-byte checks, saving images into the vault's
 *   attachments folder and creating a full archived note for substantive web pages.
 * - In the browser WASM edition: returns an explicit `browser_unsupported` result honestly.
 */
export async function offlineArchiveUrl(
  url: string,
  options: OfflineArchiveOptions = {},
): Promise<OfflineArchiveResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      savedImages: 0,
      failedImages: 0,
      unsupported: true,
      errorCode: 'browser_unsupported',
      error: BROWSER_OFFLINE_ARCHIVE_UNSUPPORTED_ERROR,
    };
  }

  const isAuto = options.isAuto ?? false;
  const pagePath = options.pagePath ?? null;
  const createArchivePage = options.createArchivePage ?? true;
  const flightKey = `${url}:${isAuto ? '1' : '0'}:${pagePath ?? ''}:${createArchivePage ? '1' : '0'}`;
  const existing = inFlightArchives.get(flightKey);
  if (existing) return existing;

  const task = (async (): Promise<OfflineArchiveResult> => {
    try {
      const res = await invokeTyped('offline_archive_url', {
        url,
        isAuto,
        pagePath,
        createArchivePage,
      });
      if (!res?.ok) {
        return {
          ok: false,
          savedImages: res?.savedImages ?? 0,
          failedImages: res?.failedImages ?? 0,
          errorCode: res?.errorCode ?? 'archive_failed',
          error: res?.error ?? undefined,
        };
      }
      return {
        ok: true,
        kind: res.kind ?? undefined,
        canonicalUrl: res.canonicalUrl ?? undefined,
        title: res.title ?? undefined,
        author: res.author ?? undefined,
        siteName: res.siteName ?? undefined,
        markdown: res.markdown ?? undefined,
        archivePageId: res.archivePageId ?? undefined,
        archivePageTitle: res.archivePageTitle ?? undefined,
        savedImages: res.savedImages ?? 0,
        failedImages: res.failedImages ?? 0,
      };
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err ?? '');
      const errorCode = message.startsWith('locked:')
        ? 'locked'
        : message.startsWith('note_locked:')
          ? 'note_locked'
          : message.startsWith('no_vault:')
            ? 'no_vault'
            : message.startsWith('disabled:')
              ? 'disabled'
              : 'invoke_failed';
      return {
        ok: false,
        savedImages: 0,
        failedImages: 0,
        errorCode,
        error: message,
      };
    } finally {
      inFlightArchives.delete(flightKey);
    }
  })();

  inFlightArchives.set(flightKey, task);
  return task;
}
