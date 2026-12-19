import {
  getGlobalWasmBridge,
  isTauriRuntime,
  normalizeVaultAssetPath,
  vaultAssetMimeType,
  vaultCopyImage,
  vaultRevealImage,
  vaultSaveImageCopy,
  vaultShareImage,
  type PlatformKind,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

export interface NotebookImageTarget {
  /** Display URL shown in `<img>` (`asset://...`, `blob:...`, `data:...`, etc.). */
  src: string;
  /** Vault-relative path when the image lives inside the active notebook (`assets/zdjęcie.jpg`). */
  vaultPath?: string;
  /** Human-readable name / alt text used as fallback filename and share title. */
  alt?: string;
  /** Optional already-loaded `<img>` element to reuse when rasterizing to PNG. */
  imgElement?: HTMLImageElement | null;
}

export interface ImageActionCapabilities {
  canCopy: boolean;
  canShare: boolean;
  canSaveCopy: boolean;
  canReveal: boolean;
  isAndroid: boolean;
  isDesktopNative: boolean;
}

export interface ImageCopyOutcome {
  ok: boolean;
  error?: string;
}

export interface ImageShareOutcome {
  ok: boolean;
  cancelled?: boolean;
  error?: string;
}

export interface ImageSaveOutcome {
  ok: boolean;
  cancelled?: boolean;
  savedPath?: string;
  error?: string;
}

const MIME_TO_EXT: Readonly<Record<string, string>> = {
  'image/png': 'png',
  'image/apng': 'png',
  'image/jpeg': 'jpg',
  'image/gif': 'gif',
  'image/webp': 'webp',
  'image/svg+xml': 'svg',
  'image/avif': 'avif',
  'image/bmp': 'bmp',
  'image/x-icon': 'ico',
  'image/tiff': 'tiff',
  'image/heic': 'heic',
  'image/heif': 'heif',
  'image/jxl': 'jxl',
};

/** Whether the browser supports sharing image files via Web Share API Level 2. */
export function canWebShareImageFiles(): boolean {
  if (typeof navigator === 'undefined') return false;
  if (typeof navigator.share !== 'function' || typeof navigator.canShare !== 'function') {
    return false;
  }
  if (typeof File === 'undefined') return false;
  try {
    const probe = new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47])], 'probe.png', {
      type: 'image/png',
    });
    return navigator.canShare({ files: [probe] });
  } catch {
    return false;
  }
}

/**
 * Capabilities for a notebook image on the current runtime & platform:
 * - Android Tauri: Copy image (`BrulionFileProvider` clipboard URI) + Share (Android Sharesheet).
 * - Desktop Tauri: Copy image (GTK3 / `arboard`) + Save copy… (Save As dialog) + Show in folder.
 * - Browser / WASM: Copy image (`ClipboardItem` PNG) + Web Share (where supported) or Download.
 */
export function getImageActionCapabilities(
  platform: PlatformKind,
  hasVaultPath: boolean,
): ImageActionCapabilities {
  const native = isTauriRuntime();
  const isAndroid = native && platform === 'android';
  const isDesktopNative =
    native && platform !== 'android' && platform !== 'ios' && platform !== 'web';
  if (isAndroid) {
    return {
      canCopy: true,
      canShare: hasVaultPath,
      canSaveCopy: false,
      canReveal: false,
      isAndroid: true,
      isDesktopNative: false,
    };
  }
  if (isDesktopNative) {
    return {
      canCopy: true,
      canShare: false,
      canSaveCopy: hasVaultPath,
      canReveal: hasVaultPath,
      isAndroid: false,
      isDesktopNative: true,
    };
  }
  const webShare = canWebShareImageFiles();
  return {
    canCopy: true,
    canShare: webShare,
    canSaveCopy: !webShare,
    canReveal: false,
    isAndroid: false,
    isDesktopNative: false,
  };
}

/** Derives a safe single-segment filename with extension for downloads and share sheets. */
export function resolveImageFileName(target: NotebookImageTarget, mime?: string | null): string {
  const fromVault = target.vaultPath?.trim().split(/[\\/]/).pop()?.trim();
  const fromAlt = target.alt?.trim().split(/[\\/]/).pop()?.trim();
  const raw = fromVault || fromAlt || 'image';
  const sanitized = Array.from(raw, (ch) =>
    (ch.codePointAt(0) ?? 0) < 0x20 || '<>:"/\\|?*'.includes(ch) ? '_' : ch,
  ).join('');
  const cleaned = sanitized.replace(/^\.+/, '').trim() || 'image';
  if (/\.[a-z0-9]{1,8}$/i.test(cleaned)) {
    return cleaned;
  }
  const ext = (mime && MIME_TO_EXT[mime.toLowerCase()]) || 'png';
  return `${cleaned}.${ext}`;
}

function isPngTarget(target: NotebookImageTarget): boolean {
  const mime = target.vaultPath ? vaultAssetMimeType(target.vaultPath) : null;
  if (mime === 'image/png') return true;
  if (/^data:image\/png(?:;|,)/i.test(target.src)) return true;
  return /\.png(?:[?#]|$)/i.test(target.src);
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = '';
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

function readWasmVaultImageBytes(vaultPath: string | undefined): { bytes: Uint8Array; mime: string } | null {
  if (!vaultPath) return null;
  const bridge = getGlobalWasmBridge();
  if (!bridge || typeof bridge.readVaultFile !== 'function') return null;
  const norm = normalizeVaultAssetPath(vaultPath);
  if (!norm) return null;
  const mime = vaultAssetMimeType(norm) ?? 'image/png';
  try {
    const raw = bridge.readVaultFile(norm);
    if (!raw || raw.byteLength === 0) return null;
    const bytes = new Uint8Array(raw.byteLength);
    bytes.set(raw);
    return { bytes, mime };
  } catch {
    return null;
  }
}

async function blobToBase64(blob: Blob): Promise<string> {
  if (typeof blob.arrayBuffer === 'function') {
    const buf = await blob.arrayBuffer();
    return bytesToBase64(new Uint8Array(buf));
  }
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const result = typeof reader.result === 'string' ? reader.result : '';
      const comma = result.indexOf(',');
      resolve(comma >= 0 ? result.slice(comma + 1) : result);
    };
    reader.onerror = () => reject(reader.error ?? new Error('Could not read image blob'));
    reader.readAsDataURL(blob);
  });
}

function loadHtmlImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.decoding = 'async';
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error('Image could not be loaded for rasterization'));
    img.src = src;
  });
}

async function rasterizeImageToPngBlob(target: NotebookImageTarget): Promise<Blob> {
  if (typeof document === 'undefined') {
    throw new Error('Canvas unavailable outside browser');
  }
  let img = target.imgElement ?? null;
  if (!img || !img.complete || img.naturalWidth === 0 || img.naturalHeight === 0) {
    img = await loadHtmlImage(target.src);
  }
  const width = img.naturalWidth || img.width;
  const height = img.naturalHeight || img.height;
  if (!width || !height) {
    throw new Error('Image has zero dimensions');
  }
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d');
  if (!ctx) {
    throw new Error('2D canvas context unavailable');
  }
  ctx.drawImage(img, 0, 0, width, height);
  return new Promise<Blob>((resolve, reject) => {
    canvas.toBlob((blob) => {
      if (blob) resolve(blob);
      else reject(new Error('Could not encode image as PNG'));
    }, 'image/png');
  });
}

/** Loads original lossless bytes of a notebook image as a `Blob` (for Web Share / download). */
export async function loadOriginalImageBlob(target: NotebookImageTarget): Promise<{
  blob: Blob;
  mime: string;
  fileName: string;
}> {
  const wasmHit = readWasmVaultImageBytes(target.vaultPath);
  if (wasmHit) {
    const blob = new Blob([wasmHit.bytes as Uint8Array<ArrayBuffer>], { type: wasmHit.mime });
    return {
      blob,
      mime: wasmHit.mime,
      fileName: resolveImageFileName(target, wasmHit.mime),
    };
  }
  const response = await fetch(target.src);
  if (!response.ok) {
    throw new Error(`HTTP ${response.status}`);
  }
  const blob = await response.blob();
  const inferredMime =
    (blob.type && blob.type !== 'application/octet-stream' ? blob.type : null) ??
    (target.vaultPath ? vaultAssetMimeType(target.vaultPath) : null) ??
    'image/png';
  const typedBlob = blob.type === inferredMime ? blob : new Blob([blob], { type: inferredMime });
  return {
    blob: typedBlob,
    mime: inferredMime,
    fileName: resolveImageFileName(target, inferredMime),
  };
}

/** Loads a notebook image as an `image/png` `Blob` (direct bytes if already PNG, else canvas). */
export async function loadImageAsPngBlob(target: NotebookImageTarget): Promise<Blob> {
  const wasmHit = readWasmVaultImageBytes(target.vaultPath);
  if (wasmHit && wasmHit.mime === 'image/png') {
    return new Blob([wasmHit.bytes as Uint8Array<ArrayBuffer>], { type: 'image/png' });
  }
  if (isPngTarget(target)) {
    try {
      const { blob, mime } = await loadOriginalImageBlob(target);
      if (mime === 'image/png' && blob.size > 0) {
        return blob;
      }
    } catch {
      // Fall through to canvas rasterization.
    }
  }
  return rasterizeImageToPngBlob(target);
}

function triggerBrowserDownload(blob: Blob, fileName: string): void {
  if (typeof document === 'undefined' || typeof URL === 'undefined' || !URL.createObjectURL) {
    throw new Error('Browser download unavailable');
  }
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = fileName;
  anchor.rel = 'noopener';
  anchor.style.display = 'none';
  document.body.appendChild(anchor);
  try {
    anchor.click();
  } finally {
    anchor.remove();
    window.setTimeout(() => {
      try {
        URL.revokeObjectURL(url);
      } catch {
        // Ignore already-revoked object URLs.
      }
    }, 10_000);
  }
}

async function copyImageInBrowser(target: NotebookImageTarget): Promise<ImageCopyOutcome> {
  if (
    typeof navigator === 'undefined' ||
    typeof navigator.clipboard?.write !== 'function' ||
    typeof ClipboardItem === 'undefined'
  ) {
    return { ok: false, error: 'Clipboard image API unavailable' };
  }
  const pngPromise = loadImageAsPngBlob(target);
  try {
    // Pass Promise<Blob> directly so Safari/WebKit keeps user gesture activation alive.
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': pngPromise })]);
    return { ok: true };
  } catch (promiseErr) {
    try {
      const pngBlob = await pngPromise;
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': pngBlob })]);
      return { ok: true };
    } catch (directErr) {
      const message =
        directErr instanceof Error
          ? directErr.message
          : promiseErr instanceof Error
            ? promiseErr.message
            : String(directErr);
      return { ok: false, error: message };
    }
  }
}

/**
 * Copies a notebook image to the system clipboard across desktop Tauri (GTK3 / `arboard`),
 * Android Tauri (`BrulionFileProvider` `ClipData` URI), and browser WASM (`ClipboardItem`).
 */
export async function copyNotebookImage(
  target: NotebookImageTarget,
  platformOverride?: PlatformKind,
): Promise<ImageCopyOutcome> {
  const platform = platformOverride ?? useAppStore.getState().platform;
  const vaultPath = target.vaultPath?.trim();

  if (isTauriRuntime() && vaultPath && platform !== 'web' && platform !== 'ios') {
    try {
      const needsPreRaster =
        (platform === 'macos' || platform === 'windows') && !isPngTarget(target);
      let initialFallback: string | undefined;
      if (needsPreRaster) {
        const pngBlob = await rasterizeImageToPngBlob(target);
        initialFallback = await blobToBase64(pngBlob);
      }
      const first = await vaultCopyImage(vaultPath, initialFallback);
      if (first.ok) {
        return { ok: true };
      }
      if (first.needsFallbackPng && !initialFallback) {
        const pngBlob = await rasterizeImageToPngBlob(target);
        const retry = await vaultCopyImage(vaultPath, await blobToBase64(pngBlob));
        return retry.ok
          ? { ok: true }
          : { ok: false, error: retry.error ?? retry.status };
      }
      return { ok: false, error: first.error ?? first.status };
    } catch (err) {
      return { ok: false, error: err instanceof Error ? err.message : String(err) };
    }
  }

  return copyImageInBrowser(target);
}

/**
 * Shares a notebook image via Android's native Sharesheet (`ACTION_SEND`) or the browser's
 * Web Share API Level 2 (falling back to downloading the original file when unsupported).
 */
export async function shareNotebookImage(
  target: NotebookImageTarget,
  options?: { chooserTitle?: string; platform?: PlatformKind },
): Promise<ImageShareOutcome> {
  const platform = options?.platform ?? useAppStore.getState().platform;
  const vaultPath = target.vaultPath?.trim();

  if (isTauriRuntime() && platform === 'android' && vaultPath) {
    try {
      const res = await vaultShareImage(vaultPath, {
        title: resolveImageFileName(target),
        chooserTitle: options?.chooserTitle,
      });
      return res.ok ? { ok: true } : { ok: false, error: res.error ?? res.status };
    } catch (err) {
      return { ok: false, error: err instanceof Error ? err.message : String(err) };
    }
  }

  try {
    const { blob, mime, fileName } = await loadOriginalImageBlob(target);
    if (
      typeof navigator !== 'undefined' &&
      typeof navigator.share === 'function' &&
      typeof navigator.canShare === 'function' &&
      typeof File !== 'undefined'
    ) {
      const file = new File([blob], fileName, { type: mime });
      if (navigator.canShare({ files: [file] })) {
        try {
          await navigator.share({ files: [file], title: fileName });
          return { ok: true };
        } catch (err) {
          if (err instanceof DOMException && err.name === 'AbortError') {
            return { ok: true, cancelled: true };
          }
          if (err && typeof err === 'object' && 'name' in err && err.name === 'AbortError') {
            return { ok: true, cancelled: true };
          }
          throw err;
        }
      }
    }
    triggerBrowserDownload(blob, fileName);
    return { ok: true };
  } catch (err) {
    return { ok: false, error: err instanceof Error ? err.message : String(err) };
  }
}

/**
 * Saves a lossless copy of a notebook image: native Save As dialog on desktop Tauri, or browser
 * file download in WebAssembly / web mode.
 */
export async function saveNotebookImageCopy(
  target: NotebookImageTarget,
  options?: { dialogTitle?: string; platform?: PlatformKind },
): Promise<ImageSaveOutcome> {
  const platform = options?.platform ?? useAppStore.getState().platform;
  const vaultPath = target.vaultPath?.trim();

  if (
    isTauriRuntime() &&
    vaultPath &&
    platform !== 'android' &&
    platform !== 'ios' &&
    platform !== 'web'
  ) {
    try {
      const res = await vaultSaveImageCopy(vaultPath, { dialogTitle: options?.dialogTitle });
      if (res.cancelled) {
        return { ok: false, cancelled: true };
      }
      return res.ok
        ? { ok: true, savedPath: res.savedPath }
        : { ok: false, error: res.error };
    } catch (err) {
      return { ok: false, error: err instanceof Error ? err.message : String(err) };
    }
  }

  try {
    const { blob, fileName } = await loadOriginalImageBlob(target);
    triggerBrowserDownload(blob, fileName);
    return { ok: true, savedPath: fileName };
  } catch (err) {
    return { ok: false, error: err instanceof Error ? err.message : String(err) };
  }
}

/** Reveals a notebook image file in the desktop OS file manager. */
export async function revealNotebookImage(
  target: NotebookImageTarget,
  platformOverride?: PlatformKind,
): Promise<boolean> {
  const platform = platformOverride ?? useAppStore.getState().platform;
  const vaultPath = target.vaultPath?.trim();
  if (
    !isTauriRuntime() ||
    !vaultPath ||
    platform === 'android' ||
    platform === 'ios' ||
    platform === 'web'
  ) {
    return false;
  }
  try {
    return await vaultRevealImage(vaultPath);
  } catch {
    return false;
  }
}
