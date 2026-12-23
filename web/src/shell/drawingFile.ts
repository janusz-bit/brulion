import type { DrawingSaveParams } from '@/rpc';

/** A drawing file as a board last read or wrote it; `hash` as the shell answered it. */
export interface DrawingFileVersion {
  path: string;
  hash: string;
}

/** Equal for the names the shell takes for one file, typed composed or decomposed (macOS). */
function fileKey(path: string): string {
  return path.normalize('NFC').replace(/\.svg$/i, '.svg');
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

let lastNamedAt = 0;

/** A name for a new drawing, by the clock: a save takes only a free one, so two boards started in
 * one second get two. */
export function newDrawingName(kind: 'drawing' | 'sketch'): string {
  lastNamedAt = Math.max(Date.now(), lastNamedAt + 1000);
  const stamp = new Date(lastNamedAt).toISOString().replace(/[-:T]/g, '').slice(0, 14);
  return `assets/${kind}-${stamp}`;
}
