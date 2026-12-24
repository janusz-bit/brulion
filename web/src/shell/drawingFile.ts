import type { DrawingSaveParams } from '@/rpc';

/** A drawing file as a board last read or wrote it; `hash` as the shell answered it. */
export interface DrawingFileVersion {
  path: string;
  hash: string;
}

export type DrawingFormat = 'svg' | 'excalidraw';

/** What a drawing's name ends with (`drawing_suffix` in `editor_extras.rs`). */
const SUFFIX = /\.excalidraw\.md$|\.excalidraw$|\.svg$/i;

const NEW_SUFFIX: Record<DrawingFormat, string> = { svg: '.svg', excalidraw: '.excalidraw.md' };

/** The format of a drawing file, by its name: the plugin's note and a bare scene are both Excalidraw. */
export function drawingFormatOf(path: string): DrawingFormat {
  return /\.excalidraw(\.md)?$/i.test(path) ? 'excalidraw' : 'svg';
}

/** Equal for the names the shell takes for one file, typed composed or decomposed (macOS). */
function fileKey(path: string): string {
  return path.normalize('NFC').replace(SUFFIX, (suffix) => suffix.toLowerCase());
}

/**
 * The file a board saves to when `typed` is in its name field and `format` is chosen; `from`: the
 * file its work came from, which it goes back to when that format is chosen again. An SVG goes into
 * `assets/`, an Excalidraw file where it is typed, and a bare name into `assets/`, or beside a
 * `from` that is in no folder. A folder alone gets a name by the clock.
 */
export function drawingPathIn(
  format: DrawingFormat,
  typed: string,
  from: string | null,
  kind: 'drawing' | 'sketch' = 'drawing',
): string {
  let path = typed.trim().replace(/^\/+/, '');
  let stem = path.replace(SUFFIX, '');
  if (!stem || stem.endsWith('/')) {
    stem += newDrawingName(kind);
    path = stem;
  }
  const suffix = path.slice(stem.length);
  let named = path;
  if (!suffix || drawingFormatOf(path) !== format) {
    const place = (name: string) => fileKey(name.replace(SUFFIX, '').replace(/^assets\//, ''));
    if (from && drawingFormatOf(from) === format && place(from) === place(path)) return from;
    named = stem + NEW_SUFFIX[format];
  }
  const placed =
    named.startsWith('assets/') ||
    (format === 'excalidraw' && (named.includes('/') || (from !== null && !from.includes('/'))));
  return placed ? named : `assets/${named}`;
}

/**
 * Where a board saves to and what the save may replace there: the file its work was made from
 * (`from`), as long as nothing else changed it; any other name has to be free, and the new file
 * takes over what the board does not show (pictures, frames) from the version in `from`.
 */
export function drawingSaveTarget(
  path: string,
  from: DrawingFileVersion | null,
): Pick<DrawingSaveParams, 'path' | 'expectedHash' | 'onlyNew'> {
  return from && fileKey(from.path) === fileKey(path)
    ? { path: from.path, expectedHash: from.hash }
    : { path, onlyNew: true, ...(from ? { expectedHash: from.hash } : {}) };
}

/**
 * The opacity of an element of a file (whole percent) as the boards have it, from 0 to 1. One that
 * says none is opaque, a highlighter too: a save would write another one over it.
 */
export function toBoardOpacity(opacity: number | undefined): number {
  if (typeof opacity !== 'number' || !Number.isFinite(opacity)) return 1;
  const unit = opacity > 1 ? opacity / 100 : opacity;
  return Math.max(0.05, Math.min(1, unit));
}

/** The opacity of an element on a board as `drawing.save` takes it. */
export function toProtocolOpacity(opacity: number | undefined): number {
  return Math.round(toBoardOpacity(opacity) * 100);
}

let lastNamedAt = 0;

/** A name for a new drawing, by the clock: a save takes only a free one, so two boards started in
 * one second get two. */
function newDrawingName(kind: 'drawing' | 'sketch'): string {
  lastNamedAt = Math.max(Date.now(), lastNamedAt + 1000);
  const stamp = new Date(lastNamedAt).toISOString().replace(/[-:T]/g, '').slice(0, 14);
  return `${kind}-${stamp}`;
}
