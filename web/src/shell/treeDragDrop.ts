import { normalizeFolderPath } from './folderTree';

/** Custom MIME type used for intra-tree HTML5 drag-and-drop payloads. */
export const TREE_DRAG_MIME = 'application/x-brulion-tree-item';

export type TreeDragPayload =
  | { kind: 'page'; id: string; folderId: string; title: string }
  | { kind: 'folder'; id: string; path: string; name: string };

/**
 * Returns `true` when moving `sourceFolderPath` into `targetFolderPath` would drop the folder
 * into itself or any of its descendants (case-insensitive, separator-normalized).
 */
export function isFolderDropCycle(sourceFolderPath: string, targetFolderPath: string): boolean {
  const src = normalizeFolderPath(sourceFolderPath).toLowerCase();
  const dst = normalizeFolderPath(targetFolderPath).toLowerCase();
  if (!src || !dst) return false;
  return dst === src || dst.startsWith(`${src}/`);
}

/**
 * Returns `true` when `targetFolderId` is the exact folder that already holds the dragged page
 * or is the immediate parent of the dragged folder (no-op drop).
 */
export function isSameDropParent(
  drag: TreeDragPayload,
  targetFolderId: string,
  targetFolderPath: string,
): boolean {
  if (drag.kind === 'page') {
    const srcFolder = normalizeFolderPath(drag.folderId).toLowerCase();
    const dstId = normalizeFolderPath(targetFolderId).toLowerCase();
    const dstPath = normalizeFolderPath(targetFolderPath).toLowerCase();
    return Boolean(srcFolder && (srcFolder === dstId || srcFolder === dstPath));
  }
  const src = normalizeFolderPath(drag.path).toLowerCase();
  const slash = src.lastIndexOf('/');
  const parent = slash > 0 ? src.slice(0, slash) : '';
  const dst = normalizeFolderPath(targetFolderPath).toLowerCase();
  return parent === dst;
}

/**
 * Parses a serialized `TreeDragPayload` from `dataTransfer.getData(TREE_DRAG_MIME)`.
 * Returns `null` when missing or malformed.
 */
export function parseTreeDragPayload(raw: string): TreeDragPayload | null {
  if (!raw) return null;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object') return null;
    const obj = parsed as Record<string, unknown>;
    if (
      obj.kind === 'page' &&
      typeof obj.id === 'string' &&
      obj.id.length > 0 &&
      typeof obj.folderId === 'string' &&
      typeof obj.title === 'string'
    ) {
      return { kind: 'page', id: obj.id, folderId: obj.folderId, title: obj.title };
    }
    if (
      obj.kind === 'folder' &&
      typeof obj.id === 'string' &&
      obj.id.length > 0 &&
      typeof obj.path === 'string' &&
      obj.path.length > 0 &&
      typeof obj.name === 'string'
    ) {
      return { kind: 'folder', id: obj.id, path: obj.path, name: obj.name };
    }
    return null;
  } catch {
    return null;
  }
}

/** Converts an `ArrayBuffer` into a raw base64 string without a `data:` prefix. */
export function arrayBufferToBase64(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer);
  const chunkSize = 0x8000;
  let binary = '';
  for (let i = 0; i < bytes.length; i += chunkSize) {
    const slice = bytes.subarray(i, i + chunkSize);
    binary += String.fromCharCode(...slice);
  }
  return btoa(binary);
}

/** Reads a browser/OS `File` into raw base64, falling back to `FileReader` if `arrayBuffer` is absent. */
export async function readFileAsBase64(file: File): Promise<string> {
  if (typeof file.arrayBuffer === 'function') {
    return arrayBufferToBase64(await file.arrayBuffer());
  }
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      if (reader.result instanceof ArrayBuffer) {
        resolve(arrayBufferToBase64(reader.result));
      } else {
        reject(new Error(`Could not read file "${file.name}"`));
      }
    };
    reader.onerror = () => reject(reader.error ?? new Error(`Could not read file "${file.name}"`));
    reader.readAsArrayBuffer(file);
  });
}
