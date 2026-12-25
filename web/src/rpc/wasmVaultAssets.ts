import type { AttachmentsListParams, AttachmentsListResult } from './protocol';
import type { WasmBridge } from './transports/wasm';

/**
 * Pictures, PDFs and sounds of the browser (WebAssembly) edition's notebook.
 *
 * The notebook lives in the WASM shell's `MemFs`, not on the web server: `/<vault path>` on the
 * site's origin is a 404. The shell's `attachments.list` gives no `previewUrl` (a list of
 * megabytes of base64 would be worse), so the browser makes one here from the file's bytes
 * (`readVaultFile`): a `blob:` URL with the file's MIME type — an SVG as a `data:` URL instead,
 * whose origin is opaque, so a picture opened on its own ("Open image in new tab") cannot run a
 * script with the app's origin (and read the notebook from IndexedDB).
 *
 * One URL per file, kept while the file is unchanged (its size and modification time from
 * `listVaultFiles`) and revoked when the file changes or goes, when another notebook is opened, and
 * when the transport is disposed — never while the latest list still names it.
 */

const MIME_BY_EXTENSION: Readonly<Record<string, string>> = {
  png: 'image/png',
  apng: 'image/apng',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  jfif: 'image/jpeg',
  pjpeg: 'image/jpeg',
  pjp: 'image/jpeg',
  gif: 'image/gif',
  webp: 'image/webp',
  svg: 'image/svg+xml',
  avif: 'image/avif',
  bmp: 'image/bmp',
  ico: 'image/x-icon',
  cur: 'image/x-icon',
  tif: 'image/tiff',
  tiff: 'image/tiff',
  heic: 'image/heic',
  heif: 'image/heif',
  jxl: 'image/jxl',
  pdf: 'application/pdf',
  mp3: 'audio/mpeg',
  m4a: 'audio/mp4',
  aac: 'audio/aac',
  ogg: 'audio/ogg',
  oga: 'audio/ogg',
  opus: 'audio/ogg',
  wav: 'audio/wav',
  flac: 'audio/flac',
  weba: 'audio/webm',
  '3gp': 'video/3gpp',
  mp4: 'video/mp4',
  m4v: 'video/mp4',
  webm: 'video/webm',
  ogv: 'video/ogg',
  mov: 'video/quicktime',
  mkv: 'video/x-matroska',
};

/**
 * The MIME type the browser is given for a notebook file `path`, by its extension (any case), or
 * `null` for a file the app does not show (a note, an archive, a document): no URL is made for it.
 */
export function vaultAssetMimeType(path: string): string | null {
  const name = path.split('/').pop() ?? '';
  const dot = name.lastIndexOf('.');
  if (dot < 0) return null;
  const ext = name.slice(dot + 1).toLowerCase();
  return MIME_BY_EXTENSION[ext] ?? null;
}

/** A path as the notebook names it: `/` separators, no `./` or leading `/`. */
export function normalizeVaultAssetPath(raw: string): string {
  return raw
    .trim()
    .replace(/\\/g, '/')
    .replace(/^(?:\.\/)+/, '')
    .replace(/^\/+/, '');
}

export interface ObjectUrlApi {
  createObjectURL(blob: Blob): string;
  revokeObjectURL(url: string): void;
}

function defaultObjectUrlApi(): ObjectUrlApi | null {
  if (
    typeof URL === 'undefined' ||
    typeof URL.createObjectURL !== 'function' ||
    typeof URL.revokeObjectURL !== 'function' ||
    typeof Blob === 'undefined'
  ) {
    return null;
  }
  return {
    createObjectURL: (blob) => URL.createObjectURL(blob),
    revokeObjectURL: (url) => URL.revokeObjectURL(url),
  };
}

export function bytesToBase64(bytes: Uint8Array): string {
  let binary = '';
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

export interface VaultAssetUrls {
  /**
   * The URL of one notebook file (`Załączniki/zdjęcie ż.png`), read from the shell on first use:
   * `null` when the file is not there, cannot be read or is not something the app shows.
   */
  urlFor(relPath: string): string | null;
  /** Gives each listed picture, PDF and sound its `previewUrl` (the result is changed in place). */
  enrichAttachments(
    result: AttachmentsListResult,
    params?: AttachmentsListParams,
  ): AttachmentsListResult;
  /** Revokes every URL (another notebook was opened, or the transport is gone). */
  clear(): void;
  /** The URLs alive now, by path (for tests and diagnostics). */
  liveUrls(): Map<string, string>;
}

interface CacheEntry {
  /** `size:mtime` from `listVaultFiles` (or the size alone when that is missing). */
  stamp: string;
  url: string;
  /** A `blob:` URL to revoke (a `data:` URL holds nothing). */
  revocable: boolean;
}

export function createVaultAssetUrls(
  bridge: Pick<WasmBridge, 'readVaultFile' | 'listVaultFiles'>,
  objectUrls: ObjectUrlApi | null = defaultObjectUrlApi(),
): VaultAssetUrls {
  const cache = new Map<string, CacheEntry>();

  const revoke = (entry: CacheEntry) => {
    if (!entry.revocable || !objectUrls) return;
    try {
      objectUrls.revokeObjectURL(entry.url);
    } catch {
      // Already gone.
    }
  };

  const drop = (path: string) => {
    const entry = cache.get(path);
    if (!entry) return;
    cache.delete(path);
    revoke(entry);
  };

  /** Size and modification time of every file of the notebook, or `null` when unknown. */
  const readStamps = (): Map<string, string> | null => {
    if (typeof bridge.listVaultFiles !== 'function') return null;
    try {
      const parsed = JSON.parse(bridge.listVaultFiles()) as unknown;
      if (!Array.isArray(parsed)) return null;
      const stamps = new Map<string, string>();
      for (const raw of parsed) {
        if (!raw || typeof raw !== 'object') continue;
        const { path, size, mtime } = raw as { path?: unknown; size?: unknown; mtime?: unknown };
        if (typeof path !== 'string') continue;
        stamps.set(path, `${String(size)}:${String(mtime)}`);
      }
      return stamps;
    } catch {
      // No notebook open (or the documentation notebook): nothing to tell.
      return null;
    }
  };

  const readBytes = (path: string): Uint8Array | null => {
    if (typeof bridge.readVaultFile !== 'function') return null;
    try {
      const bytes: unknown = bridge.readVaultFile(path);
      if (!bytes || !ArrayBuffer.isView(bytes)) return null;
      // (A typed array of another realm — a worker, a test's — is taken by its bytes.)
      return bytes instanceof Uint8Array
        ? bytes
        : new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    } catch {
      // A path the shell refuses (`..`, `.git/`) or no notebook open.
      return null;
    }
  };

  const makeUrl = (bytes: Uint8Array, mime: string): { url: string; revocable: boolean } => {
    if (mime === 'image/svg+xml' || !objectUrls) {
      return { url: `data:${mime};base64,${bytesToBase64(bytes)}`, revocable: false };
    }
    const blob = new Blob([bytes as Uint8Array<ArrayBuffer>], { type: mime });
    return { url: objectUrls.createObjectURL(blob), revocable: true };
  };

  /** Reads `path` and caches a fresh URL for it (revoking the one it replaces). */
  const store = (path: string, mime: string, stampOf: (bytes: Uint8Array) => string) => {
    const bytes = readBytes(path);
    if (!bytes) {
      drop(path);
      return null;
    }
    const { url, revocable } = makeUrl(bytes, mime);
    const previous = cache.get(path);
    cache.set(path, { stamp: stampOf(bytes), url, revocable });
    if (previous) revoke(previous);
    return url;
  };

  const lookup = (path: string): string | null => {
    const mime = vaultAssetMimeType(path);
    if (!mime) return null;
    const cached = cache.get(path);
    if (cached) return cached.url;
    let stamps: Map<string, string> | null | undefined;
    return store(path, mime, (bytes) => {
      stamps ??= readStamps();
      return stamps?.get(path) ?? String(bytes.length);
    });
  };

  return {
    urlFor(relPath) {
      const path = normalizeVaultAssetPath(relPath);
      if (!path) return null;
      const url = lookup(path);
      if (url || !path.includes('%')) return url;
      // `![](Za%C5%82%C4%85czniki/zdj%C4%99cie%20%C5%BC.png)`: a Markdown link's escaped name.
      let decoded: string;
      try {
        decoded = decodeURIComponent(path);
      } catch {
        return null;
      }
      return decoded !== path ? lookup(normalizeVaultAssetPath(decoded)) : null;
    },

    enrichAttachments(result, params) {
      const items = Array.isArray(result?.items) ? result.items : [];
      let stamps: Map<string, string> | null | undefined;
      const stampsNow = () => (stamps === undefined ? (stamps = readStamps()) : stamps);
      const listed = new Set<string>();

      for (const item of items) {
        if (!item || typeof item.path !== 'string') continue;
        if (item.previewUrl && /^(?:https?:|data:|blob:|asset:)/i.test(item.previewUrl.trim())) {
          continue;
        }
        const path = normalizeVaultAssetPath(item.path);
        const mime = vaultAssetMimeType(path);
        if (!path || !mime) continue;
        listed.add(path);
        const stamp = stampsNow()?.get(path) ?? String(item.sizeBytes);
        const cached = cache.get(path);
        const url =
          cached && cached.stamp === stamp
            ? cached.url
            : store(path, mime, (bytes) => stampsNow()?.get(path) ?? String(bytes.length));
        if (url) {
          item.previewUrl = url;
        }
      }

      // Whatever is cached and was not listed: kept while the file is there unchanged; gone or
      // changed files give their URL back. (Without `listVaultFiles` only a list of everything can
      // tell a file is gone.)
      const known = stampsNow();
      const listsEverything =
        (!params?.kind || params.kind === 'all') && !(params?.query ?? '').trim();
      for (const [path, entry] of Array.from(cache.entries())) {
        if (listed.has(path)) continue;
        if (known) {
          if (known.get(path) !== entry.stamp) drop(path);
        } else if (listsEverything) {
          drop(path);
        }
      }
      return result;
    },

    clear() {
      for (const path of Array.from(cache.keys())) {
        drop(path);
      }
    },

    liveUrls() {
      return new Map(Array.from(cache.entries(), ([path, entry]) => [path, entry.url]));
    },
  };
}

let activeVaultAssetUrls: VaultAssetUrls | null = null;

/** Makes `urls` the browser edition's notebook files (`null`: none, as in Tauri and the mock). */
export function setActiveVaultAssetUrls(urls: VaultAssetUrls | null): void {
  activeVaultAssetUrls = urls;
}

export function getActiveVaultAssetUrls(): VaultAssetUrls | null {
  return activeVaultAssetUrls;
}

/**
 * The browser edition's URL of a notebook file: `undefined` outside the browser edition (Tauri,
 * the mock), `null` when the notebook has no such file there — never an address on the web server.
 */
export function resolveWasmVaultAssetUrl(relPath: string): string | null | undefined {
  if (!activeVaultAssetUrls) return undefined;
  return activeVaultAssetUrls.urlFor(relPath);
}
