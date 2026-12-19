import type { TranslationKey } from '@/i18n/pl';
import type { BrulionClient, PageSaveAttachmentResult } from '@/rpc';

/** Maximum attachment payload size accepted by `brulion-app-shell` (`MAX_ATTACHMENT_BYTES`). */
export const VAULT_IMAGE_MAX_BYTES = 32 * 1024 * 1024;
export const VAULT_IMAGE_MAX_MIB = VAULT_IMAGE_MAX_BYTES / (1024 * 1024);
export const VAULT_IMAGE_ACCEPT = 'image/*';

const SUPPORTED_IMAGE_EXT_RE = /\.(?:png|jpe?g|webp|gif|svg|avif|bmp|ico)$/i;

const MIME_TO_EXTENSION: Record<string, string> = {
  'image/png': 'png',
  'image/jpeg': 'jpg',
  'image/jpg': 'jpg',
  'image/webp': 'webp',
  'image/gif': 'gif',
  'image/svg+xml': 'svg',
  'image/avif': 'avif',
  'image/bmp': 'bmp',
  'image/x-ms-bmp': 'bmp',
  'image/x-icon': 'ico',
  'image/vnd.microsoft.icon': 'ico',
};

export interface SavedVaultImage {
  path: string;
  embedMarkdown: string;
  sizeBytes: number;
  filename: string;
}

export type VaultImageErrorKind = 'unsupported-type' | 'too-large' | 'read-failed' | 'rpc-failed';

export interface VaultImageError {
  kind: VaultImageErrorKind;
  filename: string;
  message?: string;
}

export interface SaveVaultImagesOptions {
  client: Pick<BrulionClient, 'call'>;
  files: readonly File[];
  /** Optional clock for deterministic clipboard filenames in tests. */
  now?: Date;
  /** Optional hook invoked after at least one image is saved (e.g. to refresh attachments). */
  onSaved?: (saved: SavedVaultImage[]) => void | Promise<void>;
}

export interface SaveVaultImagesResult {
  saved: SavedVaultImage[];
  errors: VaultImageError[];
}

export function extensionForImageMime(mimeType: string): string {
  const normalized = mimeType.trim().toLowerCase().split(';', 1)[0]?.trim() ?? '';
  if (normalized in MIME_TO_EXTENSION) {
    return MIME_TO_EXTENSION[normalized]!;
  }
  const match = /^image\/([a-z0-9]+)/.exec(normalized);
  if (match?.[1]) {
    return match[1] === 'jpeg' ? 'jpg' : match[1];
  }
  return 'png';
}

/**
 * Checks whether `file` is a supported image (`image/*` MIME type, or an image file extension
 * when the platform/browser leaves `file.type` empty or `application/octet-stream`).
 */
export function isSupportedImageFile(file: Pick<File, 'name' | 'type'>): boolean {
  const mime = file.type.trim().toLowerCase().split(';', 1)[0]?.trim() ?? '';
  if (mime) {
    if (mime.startsWith('image/')) return true;
    if (mime !== 'application/octet-stream') return false;
  }
  return SUPPORTED_IMAGE_EXT_RE.test(file.name.trim());
}

function formatLocalTimestamp(now: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0');
  return [
    now.getFullYear(),
    pad(now.getMonth() + 1),
    pad(now.getDate()),
    '-',
    pad(now.getHours()),
    pad(now.getMinutes()),
    pad(now.getSeconds()),
  ].join('');
}

function sanitizeImageBasename(rawName: string): string {
  // Keep only the final path segment (strip directories if a browser exposes them).
  const segment = rawName.split(/[/\\]/).pop() ?? '';
  // Strip wikilink delimiters (`# ^ | [ ]`) and collapse control chars/whitespace like Rust's
  // `sanitize_attachment_name`, preserving Unicode/Polish letters (`ąćęłńóśźż`).
  let out = '';
  for (const ch of segment) {
    if (ch === '#' || ch === '^' || ch === '|' || ch === '[' || ch === ']') continue;
    const code = ch.codePointAt(0) ?? 0;
    const mapped = code < 0x20 || code === 0x7f || /\s/.test(ch) ? ' ' : ch;
    if (mapped === ' ' && out.endsWith(' ')) continue;
    out += mapped;
  }
  return out.replace(/^[.\s]+|[.\s]+$/g, '');
}

/**
 * Produces a vault-safe image filename preserving Unicode/Polish diacritics (`zdjęcie-żółć.png`)
 * and generating a timestamped fallback (`pasted-image-YYYYMMDD-HHMMSS.<ext>`) for nameless
 * clipboard images.
 */
export function buildVaultImageFilename(
  file: Pick<File, 'name' | 'type'>,
  now: Date = new Date(),
): string {
  const clean = sanitizeImageBasename(file.name);
  const ext = extensionForImageMime(file.type);
  if (!clean || clean.toLowerCase() === 'blob') {
    return `pasted-image-${formatLocalTimestamp(now)}.${ext}`;
  }
  if (!SUPPORTED_IMAGE_EXT_RE.test(clean)) {
    return `${clean}.${ext}`;
  }
  return clean;
}

/** Reads a `Blob`/`File` as a raw base64 payload (without the `data:...;base64,` header). */
export function readFileAsBase64(file: Blob): Promise<string> {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const raw = typeof reader.result === 'string' ? reader.result : '';
      const comma = raw.indexOf(',');
      resolve(comma >= 0 ? raw.slice(comma + 1) : raw);
    };
    reader.onerror = () => reject(reader.error ?? new Error('Failed to read image file'));
    reader.onabort = () => reject(new Error('Image file read aborted'));
    reader.readAsDataURL(file);
  });
}

/** Formats the Markdown embed from `page.saveAttachment`'s response; never fabricates a dummy path. */
export function formatVaultImageEmbed(
  result: Pick<PageSaveAttachmentResult, 'embedMarkdown' | 'path'>,
): string {
  const embed = result.embedMarkdown?.trim();
  if (embed) return embed;
  const relPath = result.path?.trim();
  if (relPath) return `![[${relPath}]]`;
  throw new Error('Backend returned an empty attachment path');
}

/** Returns true when a DragEvent or ClipboardEvent transfer carries file payload(s). */
export function hasFileTransfer(transfer: DataTransfer | null | undefined): boolean {
  if (!transfer) return false;
  if (Array.from(transfer.types ?? []).includes('Files')) return true;
  if ((transfer.files?.length ?? 0) > 0) return true;
  return Array.from(transfer.items ?? []).some((item) => item.kind === 'file');
}

/** Extracts all `File` entries from a `DataTransfer` (clipboard or drag-and-drop) without duplicates. */
export function extractDataTransferFiles(transfer: DataTransfer | null | undefined): File[] {
  if (!transfer) return [];
  const direct = Array.from(transfer.files ?? []);
  if (direct.length > 0) return direct;
  return Array.from(transfer.items ?? [])
    .filter((item) => item.kind === 'file')
    .map((item) => item.getAsFile())
    .filter((file): file is File => file !== null);
}

/** Extracts only supported image `File` entries from a `DataTransfer`. */
export function extractImageFilesFromDataTransfer(
  transfer: DataTransfer | null | undefined,
): File[] {
  return extractDataTransferFiles(transfer).filter((file) => isSupportedImageFile(file));
}

/**
 * Inserts `embed` into `text` replacing `[start, end)`, separating it with spaces when adjacent
 * to non-whitespace characters, and returns the resulting text and caret right after the embed.
 */
export function insertEmbedIntoText(
  text: string,
  start: number,
  end: number,
  embed: string,
): { text: string; caret: number } {
  const safeStart = Math.max(0, Math.min(text.length, start));
  const safeEnd = Math.max(safeStart, Math.min(text.length, end));
  const before = text.slice(0, safeStart);
  const after = text.slice(safeEnd);
  const lead = before.length > 0 && !/\s$/.test(before) ? ' ' : '';
  const trail = after.length > 0 && !/^\s/.test(after) ? ' ' : '';
  const nextText = `${before}${lead}${embed}${trail}${after}`;
  const caret = before.length + lead.length + embed.length;
  return { text: nextText, caret };
}

/**
 * Validates, base64-encodes, and saves one or more image files into the active vault via
 * `page.saveAttachment` (without `pageId`, so the caller inserts the returned `![[...]]` embed
 * at the exact cursor/block without appending a duplicate line or dropping the editor session).
 */
export async function saveVaultImages({
  client,
  files,
  now = new Date(),
  onSaved,
}: SaveVaultImagesOptions): Promise<SaveVaultImagesResult> {
  const saved: SavedVaultImage[] = [];
  const errors: VaultImageError[] = [];

  for (const file of files) {
    const displayName = file.name.trim() || 'image';

    if (!isSupportedImageFile(file)) {
      errors.push({ kind: 'unsupported-type', filename: displayName });
      continue;
    }

    if (file.size > VAULT_IMAGE_MAX_BYTES) {
      errors.push({ kind: 'too-large', filename: displayName });
      continue;
    }

    const filename = buildVaultImageFilename(file, now);
    let base64Data: string;
    try {
      base64Data = await readFileAsBase64(file);
    } catch (err) {
      errors.push({
        kind: 'read-failed',
        filename,
        message: err instanceof Error ? err.message : String(err),
      });
      continue;
    }

    try {
      const res = await client.call('page.saveAttachment', {
        filename,
        base64Data,
      });
      const embedMarkdown = formatVaultImageEmbed(res);
      saved.push({
        path: res.path,
        embedMarkdown,
        sizeBytes: res.sizeBytes,
        filename,
      });
    } catch (err) {
      errors.push({
        kind: 'rpc-failed',
        filename,
        message: err instanceof Error ? err.message : String(err),
      });
    }
  }

  if (saved.length > 0 && onSaved) {
    try {
      await onSaved(saved);
    } catch {
      // Refresh failures must never discard already-saved image embeds.
    }
  }

  return { saved, errors };
}

type TranslateFn = (key: TranslationKey, vars?: Record<string, string | number>) => string;

export function formatVaultImageErrorMessage(error: VaultImageError, t: TranslateFn): string {
  switch (error.kind) {
    case 'unsupported-type':
      return t('imageInsertUnsupportedType', { name: error.filename });
    case 'too-large':
      return t('imageInsertTooLarge', { name: error.filename, limit: VAULT_IMAGE_MAX_MIB });
    case 'read-failed':
      return t('imageInsertReadFailed', { name: error.filename });
    case 'rpc-failed':
      return t('imageInsertSaveFailed', {
        name: error.filename,
        error: error.message || 'RPC error',
      });
  }
}
