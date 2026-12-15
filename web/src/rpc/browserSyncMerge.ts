/**
 * Line-based three-way merge for the browser WebDAV sync (`browserWebdavSync.ts`).
 *
 * Mirrors what `brulion-sync`'s `merge3` does for the native apps closely enough for the browser
 * edition: both sides' edits against the last synced text (`base`) are combined when they touch
 * different lines; when both sides changed the same (or adjacent) lines differently, the merge
 * gives up (`null`) and the caller keeps both versions with a conflict copy. Line endings and
 * untouched bytes are preserved byte-for-byte (each line keeps its own terminator).
 */

/** Largest middle region (after trimming the common prefix and suffix) compared line by line. */
const MAX_DIFF_CELLS = 4_000_000;

interface Hunk {
  /** Replaced base lines `[baseStart, baseEnd)`. */
  baseStart: number;
  baseEnd: number;
  /** Replacement lines `[sideStart, sideEnd)` of the side's text. */
  sideStart: number;
  sideEnd: number;
  side: 0 | 1;
}

/** Splits text into lines that keep their terminators (`"a\r\nb"` → `["a\r\n", "b"]`). */
export function splitLinesKeepEnds(text: string): string[] {
  if (text.length === 0) return [];
  const out: string[] = [];
  let start = 0;
  for (let i = 0; i < text.length; i += 1) {
    if (text.charCodeAt(i) === 10) {
      out.push(text.slice(start, i + 1));
      start = i + 1;
    }
  }
  if (start < text.length) out.push(text.slice(start));
  return out;
}

/**
 * The hunks turning `base` into `side` (longest-common-subsequence diff over the region between
 * the common prefix and suffix), or `null` when that region is too large to compare.
 */
function diffHunks(base: string[], side: string[], tag: 0 | 1): Hunk[] | null {
  let prefix = 0;
  while (prefix < base.length && prefix < side.length && base[prefix] === side[prefix]) {
    prefix += 1;
  }
  let suffix = 0;
  while (
    suffix < base.length - prefix &&
    suffix < side.length - prefix &&
    base[base.length - 1 - suffix] === side[side.length - 1 - suffix]
  ) {
    suffix += 1;
  }
  const n = base.length - prefix - suffix;
  const m = side.length - prefix - suffix;
  if (n === 0 && m === 0) return [];
  if (n === 0 || m === 0) {
    return [
      {
        baseStart: prefix,
        baseEnd: prefix + n,
        sideStart: prefix,
        sideEnd: prefix + m,
        side: tag,
      },
    ];
  }
  if ((n + 1) * (m + 1) > MAX_DIFF_CELLS) return null;

  // lcs[i][j] = LCS length of base[prefix+i..] and side[prefix+j..] (suffix table).
  const width = m + 1;
  const lcs = new Uint32Array((n + 1) * width);
  for (let i = n - 1; i >= 0; i -= 1) {
    for (let j = m - 1; j >= 0; j -= 1) {
      lcs[i * width + j] =
        base[prefix + i] === side[prefix + j]
          ? lcs[(i + 1) * width + j + 1]! + 1
          : Math.max(lcs[(i + 1) * width + j]!, lcs[i * width + j + 1]!);
    }
  }

  const hunks: Hunk[] = [];
  let i = 0;
  let j = 0;
  let open: Hunk | null = null;
  const flush = () => {
    if (open) {
      hunks.push(open);
      open = null;
    }
  };
  while (i < n || j < m) {
    if (i < n && j < m && base[prefix + i] === side[prefix + j]) {
      flush();
      i += 1;
      j += 1;
      continue;
    }
    if (!open) {
      open = {
        baseStart: prefix + i,
        baseEnd: prefix + i,
        sideStart: prefix + j,
        sideEnd: prefix + j,
        side: tag,
      };
    }
    if (j < m && (i >= n || lcs[i * width + j + 1]! >= lcs[(i + 1) * width + j]!)) {
      j += 1;
      open.sideEnd = prefix + j;
    } else {
      i += 1;
      open.baseEnd = prefix + i;
    }
  }
  flush();
  return hunks;
}

/** `base[start, end)` with the given hunks (all inside that range, sorted) applied. */
function applyHunks(
  base: string[],
  start: number,
  end: number,
  hunks: Hunk[],
  sides: [string[], string[]],
): string[] {
  const out: string[] = [];
  let pos = start;
  for (const h of hunks) {
    for (let k = pos; k < h.baseStart; k += 1) out.push(base[k]!);
    const side = sides[h.side];
    for (let k = h.sideStart; k < h.sideEnd; k += 1) out.push(side[k]!);
    pos = h.baseEnd;
  }
  for (let k = pos; k < end; k += 1) out.push(base[k]!);
  return out;
}

/**
 * Three-way merge of `local` and `remote` against their common ancestor `base`.
 *
 * Returns the merged text when the edits do not overlap (or overlap with identical results), or
 * `null` on a real conflict (or when the texts are too large to compare).
 */
export function mergeThreeWay(base: string, local: string, remote: string): string | null {
  if (local === remote) return local;
  if (local === base) return remote;
  if (remote === base) return local;

  const baseLines = splitLinesKeepEnds(base);
  const localLines = splitLinesKeepEnds(local);
  const remoteLines = splitLinesKeepEnds(remote);
  const localHunks = diffHunks(baseLines, localLines, 0);
  const remoteHunks = diffHunks(baseLines, remoteLines, 1);
  if (!localHunks || !remoteHunks) return null;

  const all = [...localHunks, ...remoteHunks].sort(
    (a, b) => a.baseStart - b.baseStart || a.baseEnd - b.baseEnd || a.side - b.side,
  );
  const sides: [string[], string[]] = [localLines, remoteLines];
  const out: string[] = [];
  let pos = 0;
  let idx = 0;
  while (idx < all.length) {
    // A group of hunks whose base ranges overlap or touch: edits next to each other on both
    // sides are a conflict, as in diff3.
    const group: Hunk[] = [all[idx]!];
    let groupStart = all[idx]!.baseStart;
    let groupEnd = all[idx]!.baseEnd;
    idx += 1;
    while (idx < all.length && all[idx]!.baseStart <= groupEnd) {
      const h = all[idx]!;
      group.push(h);
      groupEnd = Math.max(groupEnd, h.baseEnd);
      groupStart = Math.min(groupStart, h.baseStart);
      idx += 1;
    }
    for (let k = pos; k < groupStart; k += 1) out.push(baseLines[k]!);
    const fromLocal = group.filter((h) => h.side === 0);
    const fromRemote = group.filter((h) => h.side === 1);
    if (fromLocal.length === 0 || fromRemote.length === 0) {
      out.push(...applyHunks(baseLines, groupStart, groupEnd, group, sides));
    } else {
      const a = applyHunks(baseLines, groupStart, groupEnd, fromLocal, sides);
      const b = applyHunks(baseLines, groupStart, groupEnd, fromRemote, sides);
      if (a.length !== b.length || a.some((line, k) => line !== b[k])) {
        return null;
      }
      out.push(...a);
    }
    pos = groupEnd;
  }
  for (let k = pos; k < baseLines.length; k += 1) out.push(baseLines[k]!);
  return out.join('');
}
