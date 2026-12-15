/**
 * Pictures of a remote thread's messages: what the composer may attach (checked here for an
 * answer at once — the host checks again, it is the one that decides) and how a transcript loads
 * the ones a message came with.
 *
 * The limits mirror `brulion-acp`'s `MAX_REMOTE_PICTURES`, `MAX_REMOTE_PICTURE_BYTES` and
 * `MAX_REMOTE_PICTURES_BYTES`.
 */
import { acpRemoteThreadPicture } from '@/rpc';

export const REMOTE_PICTURES_MAX_COUNT = 8;
export const REMOTE_PICTURE_MAX_BYTES = 4 * 1024 * 1024;
export const REMOTE_PICTURES_MAX_BYTES = 8 * 1024 * 1024;
/** The file picker's filter (the bytes decide: `sniffPictureMime`). */
export const REMOTE_PICTURE_ACCEPT = 'image/png,image/jpeg,image/webp,image/gif';

export type RemotePictureMime = 'image/png' | 'image/jpeg' | 'image/gif' | 'image/webp';

/** A picture attached in the composer, not sent yet. */
export interface ComposerPicture {
  id: string;
  name: string;
  mimeType: RemotePictureMime;
  size: number;
  /** The bytes, in base64. */
  data: string;
  previewUrl: string;
}

/** Why a file was not attached. */
export type PictureRefusal =
  | { kind: 'type'; name: string }
  | { kind: 'size'; name: string }
  | { kind: 'unreadable'; name: string }
  | { kind: 'total' }
  | { kind: 'count' };

function startsWith(bytes: Uint8Array, offset: number, signature: number[]): boolean {
  if (bytes.length < offset + signature.length) return false;
  return signature.every((b, i) => bytes[offset + i] === b);
}

/** A picture's type by its first bytes; `null` for anything but PNG, JPEG, GIF and WebP. */
export function sniffPictureMime(bytes: Uint8Array): RemotePictureMime | null {
  if (startsWith(bytes, 0, [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])) return 'image/png';
  if (startsWith(bytes, 0, [0xff, 0xd8, 0xff])) return 'image/jpeg';
  if (
    startsWith(bytes, 0, [0x47, 0x49, 0x46, 0x38, 0x37, 0x61]) ||
    startsWith(bytes, 0, [0x47, 0x49, 0x46, 0x38, 0x39, 0x61])
  ) {
    return 'image/gif';
  }
  if (startsWith(bytes, 0, [0x52, 0x49, 0x46, 0x46]) && startsWith(bytes, 8, [0x57, 0x45, 0x42, 0x50])) {
    return 'image/webp';
  }
  return null;
}

function readAsDataUrl(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error ?? new Error('unreadable'));
    reader.onload = () => resolve(typeof reader.result === 'string' ? reader.result : '');
    reader.readAsDataURL(file);
  });
}

function headBytes(base64: string): Uint8Array {
  // 16 base64 characters are the first 12 bytes: enough for every signature.
  const head = atob(base64.slice(0, 16));
  return Uint8Array.from(head, (ch) => ch.charCodeAt(0));
}

let nextPictureId = 1;

async function readComposerPicture(file: File): Promise<ComposerPicture | PictureRefusal> {
  const name = file.name.trim() || 'picture';
  if (file.size > REMOTE_PICTURE_MAX_BYTES) return { kind: 'size', name };
  let data: string;
  try {
    const url = await readAsDataUrl(file);
    data = url.slice(url.indexOf(',') + 1);
  } catch {
    return { kind: 'unreadable', name };
  }
  let mimeType: RemotePictureMime | null = null;
  try {
    mimeType = sniffPictureMime(headBytes(data));
  } catch {
    mimeType = null;
  }
  if (!mimeType) return { kind: 'type', name };
  const id = `pic-${nextPictureId}`;
  nextPictureId += 1;
  return {
    id,
    name,
    mimeType,
    size: file.size,
    data,
    previewUrl: `data:${mimeType};base64,${data}`,
  };
}

/**
 * `files` added to the composer's `current` pictures: those that are pictures within the limits,
 * and why each of the others was left out (the first reason of a kind is enough to say).
 */
export async function addComposerPictures(
  current: ComposerPicture[],
  files: File[],
): Promise<{ pictures: ComposerPicture[]; refusals: PictureRefusal[] }> {
  const pictures = [...current];
  const refusals: PictureRefusal[] = [];
  let total = pictures.reduce((sum, p) => sum + p.size, 0);
  for (const file of files) {
    if (pictures.length >= REMOTE_PICTURES_MAX_COUNT) {
      refusals.push({ kind: 'count' });
      break;
    }
    const read = await readComposerPicture(file);
    if ('kind' in read) {
      refusals.push(read);
      continue;
    }
    if (total + read.size > REMOTE_PICTURES_MAX_BYTES) {
      refusals.push({ kind: 'total' });
      continue;
    }
    total += read.size;
    pictures.push(read);
  }
  return { pictures, refusals };
}

/** The picture files of a paste or a drop (none: the event is somebody else's). */
export function pictureFilesOf(transfer: DataTransfer | null | undefined): File[] {
  if (!transfer) return [];
  const files = Array.from(transfer.files ?? []);
  if (files.length > 0) return files.filter((f) => f.type.startsWith('image/'));
  return Array.from(transfer.items ?? [])
    .filter((item) => item.kind === 'file' && item.type.startsWith('image/'))
    .map((item) => item.getAsFile())
    .filter((f): f is File => f !== null);
}

/** What a remote command's error starts with when the host refused a message's pictures. */
export function isPicturesRefusal(message: string): boolean {
  return message.trimStart().startsWith('bad_pictures:');
}

const pictureUrls = new Map<string, Promise<string>>();

/**
 * A remote thread's picture as a `data:` URL, asked of its host once (`acp_remote_thread_picture`);
 * a failed load is forgotten, so showing the picture again asks again.
 */
export function loadRemotePicture(deviceId: string, picturePath: string): Promise<string> {
  const key = `${deviceId}\n${picturePath}`;
  const known = pictureUrls.get(key);
  if (known) return known;
  const loading = acpRemoteThreadPicture({ deviceId, picturePath })
    .then((picture) => {
      const mime = /^image\/(?:png|jpeg|gif|webp)$/.test(picture.mimeType) ? picture.mimeType : '';
      if (!mime || !picture.data) throw new Error('no picture');
      return `data:${mime};base64,${picture.data}`;
    })
    .catch((err: unknown) => {
      pictureUrls.delete(key);
      throw err;
    });
  pictureUrls.set(key, loading);
  return loading;
}

/** Forgets every loaded picture (tests). */
export function clearRemotePictures(): void {
  pictureUrls.clear();
}

const CHAT_PICTURE_NAME = /^chat-[0-9a-f]{16}-(.+\.(?:png|jpe?g|gif|webp))$/;

/**
 * The own name ("photo.jpg") of a picture sent to a conversation, by its path in the notebook
 * ("assets/chat-<token>-photo.jpg"); `null` for any other path (as `brulion-acp`'s
 * `is_chat_picture_path`).
 */
export function chatPictureName(path: string): string | null {
  if (!path) return null;
  for (const ch of path) {
    const code = ch.codePointAt(0) ?? 0;
    if (code < 0x20 || code === 0x7f || '\\[]|'.includes(ch)) return null;
  }
  const parts = path.split('/');
  if (parts.some((part) => part === '' || part.startsWith('.'))) return null;
  const file = parts[parts.length - 1]!;
  const dot = file.lastIndexOf('.');
  if (dot < 0) return null;
  const m = CHAT_PICTURE_NAME.exec(file.slice(0, dot) + file.slice(dot).toLowerCase());
  if (!m) return null;
  const own = file.slice('chat-'.length + 16 + 1);
  return own.lastIndexOf('.') > 0 ? own : null;
}

/**
 * A message of one of this notebook's own threads without the lines of the pictures another
 * device sent with it (`![[assets/chat-<token>-photo.jpg]]`), and those pictures (as
 * `brulion-acp`'s `split_chat_pictures`; for a remote thread its reader does this in Rust).
 */
export function splitChatPictures(text: string): {
  text: string;
  pictures: Array<{ path: string; name: string }>;
} {
  const pictures: Array<{ path: string; name: string }> = [];
  const kept: string[] = [];
  for (const line of text.split('\n')) {
    const trimmed = line.trim();
    const path =
      trimmed.startsWith('![[') && trimmed.endsWith(']]') ? trimmed.slice(3, -2) : '';
    const name = path ? chatPictureName(path) : null;
    if (name) pictures.push({ path, name });
    else kept.push(line);
  }
  if (pictures.length === 0) return { text, pictures };
  return { text: kept.join('\n').trimEnd(), pictures };
}
