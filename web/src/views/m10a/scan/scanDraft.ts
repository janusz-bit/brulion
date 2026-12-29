import { diagLogEvent } from '@/rpc';
import { allPages, type ScanLook, type ScanPage, type ScanQuad, type ScanRotation, type ScanWork } from './scanPages';

export const SCAN_DRAFT_DB_NAME = 'brulion-scan-drafts';
export const SCAN_DRAFT_STORE_NAME = 'drafts';
export const SCAN_DRAFT_DB_VERSION = 1;
const SCAN_DRAFT_SCHEMA_VERSION = 1;

const VALID_LOOKS = new Set<ScanLook>(['original', 'color', 'gray', 'bw']);
const VALID_ROTATIONS = new Set<ScanRotation>([0, 90, 180, 270]);
const VALID_MIME_RE = /^[a-z0-9.+-]+\/[a-z0-9.+-]+$/i;
const DATA_URL_BASE64_RE = /^data:([^;,]*);base64,([\s\S]*)$/;
const BASE64_CHUNK_SIZE = 0x8000;

export type ScanDraftMode = 'capture' | 'edit';

export interface ScanDraftSnapshot {
  title: string;
  mode: ScanDraftMode;
  work: ScanWork;
}

export interface RestoredScanDraft extends ScanDraftSnapshot {
  savedAt: number;
}

export type LoadScanDraftResult =
  | { status: 'restored'; draft: RestoredScanDraft }
  | { status: 'empty' }
  | { status: 'unavailable' }
  | { status: 'corrupt'; error: string }
  | { status: 'error'; error: string };

export type WriteScanDraftResult =
  | { ok: true }
  | { ok: false; reason: 'unavailable' }
  | { ok: false; reason: 'error'; error: string };

type StoredImage =
  | { kind: 'bytes'; mime: string; bytes: Uint8Array }
  | { kind: 'url'; url: string };

interface StoredScanPage {
  id: string;
  source: StoredImage;
  /** Null when the preview is the same image as `source`, avoiding double-storing large photos. */
  preview: StoredImage | null;
  quad: ScanQuad;
  look: ScanLook;
  rotation: ScanRotation;
  brightness: number;
  contrast: number;
  name?: string;
  previewKey?: string;
  search: { from: ScanQuad; asked: boolean } | null;
}

interface StoredScanDraft {
  version: typeof SCAN_DRAFT_SCHEMA_VERSION;
  savedAt: number;
  title: string;
  mode: ScanDraftMode;
  pages: StoredScanPage[];
  draft: StoredScanPage | null;
  currentId: string | null;
}

function asErrorMessage(err: unknown, fallback: string): string {
  if (err instanceof Error && err.message) return err.message;
  if (typeof err === 'string' && err) return err;
  return fallback;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function scanDraftKey(vaultPath: string): string {
  return `draft:${vaultPath}`;
}

function resolveIndexedDb(): IDBFactory | null {
  try {
    if (typeof indexedDB !== 'undefined' && indexedDB) return indexedDB;
    const g = globalThis as typeof globalThis & { indexedDB?: IDBFactory };
    return g.indexedDB ?? null;
  } catch {
    return null;
  }
}

export function isScanDraftStorageAvailable(): boolean {
  return resolveIndexedDb() !== null;
}

/** Returns a promise that resolves once any in-flight draft write/clear for `vaultPath` settles, or null if idle. */
export function flushScanDraft(vaultPath: string): Promise<void> | null {
  if (!activeDrainsByVault.has(vaultPath)) return null;
  return (async () => {
    while (activeDrainsByVault.has(vaultPath)) {
      await activeDrainsByVault.get(vaultPath);
    }
  })();
}

function encodeDataUrlToStoredImage(url: string): StoredImage {
  const match = DATA_URL_BASE64_RE.exec(url);
  if (match) {
    const rawMime = (match[1] ?? '').trim();
    const mime = VALID_MIME_RE.test(rawMime) ? rawMime : 'image/jpeg';
    const b64 = match[2] ?? '';
    try {
      const binary = atob(b64);
      const bytes = new Uint8Array(binary.length);
      for (let i = 0; i < binary.length; i += 1) {
        bytes[i] = binary.charCodeAt(i);
      }
      return { kind: 'bytes', mime, bytes };
    } catch (err) {
      // Fall through to URL representation if base64 decoding fails.
      void diagLogEvent(
        'app',
        'warning',
        `scan draft base64 decode failed, storing URL fallback: ${asErrorMessage(err, String(err))}`,
      );
    }
  }
  return { kind: 'url', url };
}

function toUint8Array(value: unknown): Uint8Array | null {
  if (value instanceof Uint8Array) return value;
  if (value instanceof ArrayBuffer) return new Uint8Array(value);
  if (ArrayBuffer.isView(value) && Object.prototype.toString.call(value) === '[object Uint8Array]') {
    return new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
  }
  return null;
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = '';
  for (let i = 0; i < bytes.length; i += BASE64_CHUNK_SIZE) {
    const slice = bytes.subarray(i, i + BASE64_CHUNK_SIZE);
    binary += String.fromCharCode(...slice);
  }
  return btoa(binary);
}

function decodeStoredImage(raw: unknown): string | null {
  if (!isRecord(raw)) return null;
  if (raw.kind === 'bytes') {
    const mime = raw.mime;
    if (typeof mime !== 'string' || !VALID_MIME_RE.test(mime)) return null;
    const bytes = toUint8Array(raw.bytes);
    if (!bytes || bytes.byteLength === 0) return null;
    return `data:${mime};base64,${bytesToBase64(bytes)}`;
  }
  if (raw.kind === 'url') {
    const url = raw.url;
    if (typeof url === 'string' && url.startsWith('data:image/')) return url;
    return null;
  }
  return null;
}

function isValidPoint(raw: unknown): raw is { x: number; y: number } {
  if (!isRecord(raw)) return false;
  return (
    typeof raw.x === 'number' &&
    Number.isFinite(raw.x) &&
    raw.x >= 0 &&
    raw.x <= 1 &&
    typeof raw.y === 'number' &&
    Number.isFinite(raw.y) &&
    raw.y >= 0 &&
    raw.y <= 1
  );
}

function decodeQuad(raw: unknown): ScanQuad | null {
  if (!isRecord(raw)) return null;
  const { tl, tr, br, bl } = raw;
  if (!isValidPoint(tl) || !isValidPoint(tr) || !isValidPoint(br) || !isValidPoint(bl)) return null;
  return {
    tl: { x: tl.x, y: tl.y },
    tr: { x: tr.x, y: tr.y },
    br: { x: br.x, y: br.y },
    bl: { x: bl.x, y: bl.y },
  };
}

function encodePage(page: ScanPage): StoredScanPage {
  return {
    id: page.id,
    source: encodeDataUrlToStoredImage(page.sourceUrl),
    preview: page.previewUrl !== page.sourceUrl ? encodeDataUrlToStoredImage(page.previewUrl) : null,
    quad: {
      tl: { x: page.quad.tl.x, y: page.quad.tl.y },
      tr: { x: page.quad.tr.x, y: page.quad.tr.y },
      br: { x: page.quad.br.x, y: page.quad.br.y },
      bl: { x: page.quad.bl.x, y: page.quad.bl.y },
    },
    look: page.look,
    rotation: page.rotation,
    brightness: page.brightness,
    contrast: page.contrast,
    ...(page.name !== undefined ? { name: page.name } : {}),
    ...(page.previewKey !== undefined ? { previewKey: page.previewKey } : {}),
    search: page.search
      ? {
          from: {
            tl: { x: page.search.from.tl.x, y: page.search.from.tl.y },
            tr: { x: page.search.from.tr.x, y: page.search.from.tr.y },
            br: { x: page.search.from.br.x, y: page.search.from.br.y },
            bl: { x: page.search.from.bl.x, y: page.search.from.bl.y },
          },
          asked: page.search.asked,
        }
      : null,
  };
}

function decodePage(raw: unknown): ScanPage | null {
  if (!isRecord(raw)) return null;
  if (typeof raw.id !== 'string' || raw.id.length === 0) return null;
  const sourceUrl = decodeStoredImage(raw.source);
  if (!sourceUrl) return null;
  const previewUrl = raw.preview === null ? sourceUrl : decodeStoredImage(raw.preview);
  if (!previewUrl) return null;
  const quad = decodeQuad(raw.quad);
  if (!quad) return null;
  if (typeof raw.look !== 'string' || !VALID_LOOKS.has(raw.look as ScanLook)) return null;
  if (typeof raw.rotation !== 'number' || !VALID_ROTATIONS.has(raw.rotation as ScanRotation)) return null;
  if (typeof raw.brightness !== 'number' || !Number.isFinite(raw.brightness) || raw.brightness < -50 || raw.brightness > 50) {
    return null;
  }
  if (typeof raw.contrast !== 'number' || !Number.isFinite(raw.contrast) || raw.contrast < -50 || raw.contrast > 50) {
    return null;
  }
  if (raw.name !== undefined && typeof raw.name !== 'string') return null;
  if (raw.previewKey !== undefined && typeof raw.previewKey !== 'string') return null;
  let search: ScanPage['search'] = null;
  if (raw.search !== null && raw.search !== undefined) {
    if (!isRecord(raw.search)) return null;
    const from = decodeQuad(raw.search.from);
    if (!from || typeof raw.search.asked !== 'boolean') return null;
    search = { from, asked: raw.search.asked };
  }
  return {
    id: raw.id,
    sourceUrl,
    previewUrl,
    quad,
    look: raw.look as ScanLook,
    rotation: raw.rotation as ScanRotation,
    brightness: raw.brightness,
    contrast: raw.contrast,
    ...(raw.name !== undefined ? { name: raw.name } : {}),
    ...(raw.previewKey !== undefined ? { previewKey: raw.previewKey } : {}),
    search,
  };
}

function encodeDraft(snapshot: ScanDraftSnapshot): StoredScanDraft {
  return {
    version: SCAN_DRAFT_SCHEMA_VERSION,
    savedAt: Date.now(),
    title: snapshot.title,
    mode: snapshot.mode,
    pages: snapshot.work.pages.map(encodePage),
    draft: snapshot.work.draft ? encodePage(snapshot.work.draft) : null,
    currentId: snapshot.work.currentId,
  };
}

function decodeDraft(raw: unknown): LoadScanDraftResult {
  if (!isRecord(raw)) {
    return { status: 'corrupt', error: 'Stored scan draft is not an object' };
  }
  if (raw.version !== SCAN_DRAFT_SCHEMA_VERSION) {
    return { status: 'corrupt', error: `Unsupported scan draft version: ${String(raw.version)}` };
  }
  if (typeof raw.title !== 'string') {
    return { status: 'corrupt', error: 'Stored scan draft title is invalid' };
  }
  if (raw.mode !== 'capture' && raw.mode !== 'edit') {
    return { status: 'corrupt', error: 'Stored scan draft mode is invalid' };
  }
  if (!Array.isArray(raw.pages)) {
    return { status: 'corrupt', error: 'Stored scan draft pages list is invalid' };
  }
  if (raw.currentId !== null && typeof raw.currentId !== 'string') {
    return { status: 'corrupt', error: 'Stored scan draft currentId is invalid' };
  }
  const pages: ScanPage[] = [];
  const seenIds = new Set<string>();
  for (const item of raw.pages) {
    const page = decodePage(item);
    if (!page || seenIds.has(page.id)) {
      return { status: 'corrupt', error: 'Stored scan draft contains an invalid or duplicate page' };
    }
    seenIds.add(page.id);
    pages.push(page);
  }
  let draft: ScanPage | null = null;
  if (raw.draft !== null) {
    draft = decodePage(raw.draft);
    if (!draft || seenIds.has(draft.id)) {
      return { status: 'corrupt', error: 'Stored scan draft active page is invalid or duplicate' };
    }
  }
  if (pages.length === 0 && draft === null) {
    return { status: 'empty' };
  }
  const currentId = raw.currentId && pages.some((p) => p.id === raw.currentId) ? raw.currentId : null;
  const mode: ScanDraftMode = raw.mode === 'edit' && !draft && !currentId ? 'capture' : raw.mode;
  const savedAt = typeof raw.savedAt === 'number' && Number.isFinite(raw.savedAt) ? raw.savedAt : 0;
  return {
    status: 'restored',
    draft: {
      title: raw.title,
      mode,
      work: { pages, draft, currentId },
      savedAt,
    },
  };
}

let cachedIdb: IDBFactory | null = null;
let cachedDbPromise: Promise<IDBDatabase> | null = null;
const activeDrainsByVault = new Map<string, Promise<void>>();

function openScanDraftDb(idb: IDBFactory): Promise<IDBDatabase> {
  if (cachedIdb === idb && cachedDbPromise) return cachedDbPromise;
  cachedIdb = idb;
  const promise = new Promise<IDBDatabase>((resolve, reject) => {
    let req: IDBOpenDBRequest;
    try {
      req = idb.open(SCAN_DRAFT_DB_NAME, SCAN_DRAFT_DB_VERSION);
    } catch (err) {
      reject(err);
      return;
    }
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(SCAN_DRAFT_STORE_NAME)) {
        db.createObjectStore(SCAN_DRAFT_STORE_NAME);
      }
    };
    req.onsuccess = () => {
      const db = req.result;
      db.onversionchange = () => {
        db.close();
        if (cachedDbPromise === promise) cachedDbPromise = null;
      };
      db.onclose = () => {
        if (cachedDbPromise === promise) cachedDbPromise = null;
      };
      resolve(db);
    };
    req.onerror = () => reject(req.error ?? new Error(`Failed to open IndexedDB "${SCAN_DRAFT_DB_NAME}"`));
    req.onblocked = () => reject(new Error(`IndexedDB "${SCAN_DRAFT_DB_NAME}" open was blocked`));
  });
  cachedDbPromise = promise;
  promise.catch(() => {
    if (cachedDbPromise === promise) cachedDbPromise = null;
  });
  return promise;
}

export async function loadScanDraft(vaultPath: string): Promise<LoadScanDraftResult> {
  while (activeDrainsByVault.has(vaultPath)) {
    await activeDrainsByVault.get(vaultPath);
  }
  const idb = resolveIndexedDb();
  if (!idb) return { status: 'unavailable' };
  try {
    const db = await openScanDraftDb(idb);
    const raw = await new Promise<unknown>((resolve, reject) => {
      const tx = db.transaction(SCAN_DRAFT_STORE_NAME, 'readonly');
      let result: unknown;
      let hasResult = false;
      tx.onabort = () => reject(tx.error ?? new Error('Aborted reading scan draft'));
      tx.onerror = () => reject(tx.error ?? new Error('Failed reading scan draft'));
      const req = tx.objectStore(SCAN_DRAFT_STORE_NAME).get(scanDraftKey(vaultPath));
      req.onsuccess = () => {
        result = req.result;
        hasResult = true;
        resolve(result);
      };
      req.onerror = () => reject(req.error ?? new Error('Failed reading scan draft'));
      tx.oncomplete = () => {
        if (!hasResult) resolve(undefined);
      };
    });
    if (raw === undefined || raw === null) return { status: 'empty' };
    return decodeDraft(raw);
  } catch (err) {
    return { status: 'error', error: asErrorMessage(err, 'IndexedDB read failed') };
  }
}

export async function saveScanDraft(vaultPath: string, snapshot: ScanDraftSnapshot): Promise<WriteScanDraftResult> {
  const idb = resolveIndexedDb();
  if (!idb) return { ok: false, reason: 'unavailable' };
  try {
    const db = await openScanDraftDb(idb);
    const payload = encodeDraft(snapshot);
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction(SCAN_DRAFT_STORE_NAME, 'readwrite');
      tx.oncomplete = () => resolve();
      tx.onabort = () => reject(tx.error ?? new Error('Aborted saving scan draft'));
      tx.onerror = () => reject(tx.error ?? new Error('Failed saving scan draft'));
      try {
        const req = tx.objectStore(SCAN_DRAFT_STORE_NAME).put(payload, scanDraftKey(vaultPath));
        req.onerror = () => reject(req.error ?? new Error('Failed saving scan draft'));
      } catch (err) {
        reject(err);
        try {
          tx.abort();
        } catch (abortErr) {
          void diagLogEvent(
            'app',
            'warning',
            `scan draft save transaction abort failed: ${asErrorMessage(abortErr, String(abortErr))}`,
          );
        }
      }
    });
    return { ok: true };
  } catch (err) {
    return { ok: false, reason: 'error', error: asErrorMessage(err, 'IndexedDB write failed') };
  }
}

export async function clearScanDraft(vaultPath: string): Promise<WriteScanDraftResult> {
  const idb = resolveIndexedDb();
  if (!idb) return { ok: false, reason: 'unavailable' };
  try {
    const db = await openScanDraftDb(idb);
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction(SCAN_DRAFT_STORE_NAME, 'readwrite');
      tx.oncomplete = () => resolve();
      tx.onabort = () => reject(tx.error ?? new Error('Aborted clearing scan draft'));
      tx.onerror = () => reject(tx.error ?? new Error('Failed clearing scan draft'));
      try {
        const req = tx.objectStore(SCAN_DRAFT_STORE_NAME).delete(scanDraftKey(vaultPath));
        req.onerror = () => reject(req.error ?? new Error('Failed clearing scan draft'));
      } catch (err) {
        reject(err);
        try {
          tx.abort();
        } catch (abortErr) {
          void diagLogEvent(
            'app',
            'warning',
            `scan draft clear transaction abort failed: ${asErrorMessage(abortErr, String(abortErr))}`,
          );
        }
      }
    });
    return { ok: true };
  } catch (err) {
    return { ok: false, reason: 'error', error: asErrorMessage(err, 'IndexedDB delete failed') };
  }
}

/** Returns the largest numeric suffix among `scan-page-N` IDs so new imports never collide after restore. */
export function maxScanPageSeq(work: ScanWork): number {
  let max = 0;
  for (const page of allPages(work)) {
    const match = /^scan-page-(\d+)$/.exec(page.id);
    if (match) max = Math.max(max, Number(match[1]));
  }
  return max;
}

function sameQuad(a: ScanQuad, b: ScanQuad): boolean {
  return (
    a.tl.x === b.tl.x &&
    a.tl.y === b.tl.y &&
    a.tr.x === b.tr.x &&
    a.tr.y === b.tr.y &&
    a.br.x === b.br.x &&
    a.br.y === b.br.y &&
    a.bl.x === b.bl.x &&
    a.bl.y === b.bl.y
  );
}

function samePage(a: ScanPage | null, b: ScanPage | null): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  return (
    a.id === b.id &&
    a.sourceUrl === b.sourceUrl &&
    a.previewUrl === b.previewUrl &&
    a.previewKey === b.previewKey &&
    a.look === b.look &&
    a.rotation === b.rotation &&
    a.brightness === b.brightness &&
    a.contrast === b.contrast &&
    a.name === b.name &&
    sameQuad(a.quad, b.quad) &&
    ((a.search === null && b.search === null) ||
      (a.search !== null &&
        b.search !== null &&
        a.search.asked === b.search.asked &&
        sameQuad(a.search.from, b.search.from)))
  );
}

export function isScanDraftSnapshotEqual(a: ScanDraftSnapshot | null, b: ScanDraftSnapshot | null): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  if (
    a.title !== b.title ||
    a.mode !== b.mode ||
    a.work.currentId !== b.work.currentId ||
    a.work.pages.length !== b.work.pages.length ||
    !samePage(a.work.draft, b.work.draft)
  ) {
    return false;
  }
  return a.work.pages.every((page, idx) => samePage(page, b.work.pages[idx] ?? null));
}

export interface ScanDraftWriter {
  save(snapshot: ScanDraftSnapshot): Promise<void>;
  clear(): Promise<void>;
  vaultPath: string;
}

/**
 * Serializes draft writes and clears for a single vault with latest-wins coalescing:
 * rapid edits never pile up multi-megabyte IndexedDB writes, and a `clear()` always runs
 * after any in-flight `save()` and cancels any queued `save()`.
 */
export function createScanDraftWriter(
  vaultPath: string,
  callbacks: {
    onSaveError?: (error: string) => void;
    onClearError?: (error: string) => void;
    onSaveOk?: () => void;
  } = {},
): ScanDraftWriter {
  let runningPromise: Promise<void> | null = null;
  let pending: { kind: 'save'; snapshot: ScanDraftSnapshot } | { kind: 'clear' } | null = null;

  const drain = (): Promise<void> => {
    if (runningPromise) return runningPromise;
    const prevDrain = activeDrainsByVault.get(vaultPath);
    let promise: Promise<void> | null = null;
    promise = (async () => {
      if (prevDrain) await prevDrain;
      try {
        while (pending) {
          const next = pending;
          pending = null;
          if (next.kind === 'save') {
            const res = await saveScanDraft(vaultPath, next.snapshot);
            if (res.ok) callbacks.onSaveOk?.();
            else if (res.reason === 'error') callbacks.onSaveError?.(res.error);
          } else {
            const res = await clearScanDraft(vaultPath);
            if (!res.ok && res.reason === 'error') callbacks.onClearError?.(res.error);
          }
        }
      } finally {
        runningPromise = null;
        if (activeDrainsByVault.get(vaultPath) === promise) {
          activeDrainsByVault.delete(vaultPath);
        }
      }
    })();
    runningPromise = promise;
    activeDrainsByVault.set(vaultPath, promise);
    return promise;
  };

  return {
    vaultPath,
    save(snapshot) {
      pending = { kind: 'save', snapshot };
      return drain();
    },
    clear() {
      pending = { kind: 'clear' };
      return drain();
    },
  };
}
