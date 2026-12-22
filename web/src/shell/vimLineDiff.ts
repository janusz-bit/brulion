/**
 * What a Vim key did to the lines the outliner fed to the engine (one line per visible block):
 * the rows it inserted, the rows it removed, the rows it rewrote. The outliner turns each into
 * the block commands that do the same.
 */

/** A run of `count` rows: `start` is the row of the first one. */
export interface RowRun {
  start: number;
  count: number;
}

function sameLines(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((line, i) => line === b[i]);
}

/**
 * The rows `next` gained over `prev` when `next` is `prev` with a run of rows put in, or `null`
 * when it is not (a key that rewrote lines too). Equal neighbours make the run's place
 * ambiguous (`O` on an empty line): the place that holds the cursor (`cursorRow`, where `o`,
 * `O`, `p` and `P` leave it) wins.
 */
export function findInsertedRows(
  prev: readonly string[],
  next: readonly string[],
  cursorRow: number,
): RowRun | null {
  const count = next.length - prev.length;
  if (count <= 0) return null;
  const places: number[] = [];
  for (let start = 0; start <= prev.length; start += 1) {
    const rebuilt = [...next.slice(0, start), ...next.slice(start + count)];
    if (sameLines(rebuilt, prev)) places.push(start);
  }
  if (places.length === 0) return null;
  const holdingCursor = places.find((start) => cursorRow >= start && cursorRow < start + count);
  return { start: holdingCursor ?? places[0]!, count };
}

/**
 * The rows `prev` lost when `next` is `prev` with a run of rows taken out, or `null` when it is
 * not (`J` joins two lines, so one row goes and another is rewritten). A deletion always takes
 * the row the cursor stood on (`dd`, `dk`, `2dd`, `dG`): among equal neighbours the run holding
 * `cursorRow` wins.
 */
export function findDeletedRows(
  prev: readonly string[],
  next: readonly string[],
  cursorRow: number,
): RowRun | null {
  const count = prev.length - next.length;
  if (count <= 0) return null;
  const places: number[] = [];
  for (let start = 0; start + count <= prev.length; start += 1) {
    const rebuilt = [...prev.slice(0, start), ...prev.slice(start + count)];
    if (sameLines(rebuilt, next)) places.push(start);
  }
  if (places.length === 0) return null;
  const holdingCursor = places.find((start) => cursorRow >= start && cursorRow < start + count);
  return { start: holdingCursor ?? places[0]!, count };
}

/**
 * A key that took rows out and rewrote others (`J`): the rows that stay with their new text,
 * and the run that goes. Lines at both ends that are alike are untouched; of the rows between,
 * the first ones are rewritten and the rest go.
 */
export function splitRewriteAndDelete(
  prev: readonly string[],
  next: readonly string[],
): { rewrites: Array<{ row: number; text: string }>; deleted: RowRun } | null {
  if (next.length >= prev.length) return null;
  let head = 0;
  while (head < next.length && prev[head] === next[head]) head += 1;
  let tail = 0;
  while (
    tail < next.length - head &&
    prev[prev.length - 1 - tail] === next[next.length - 1 - tail]
  ) {
    tail += 1;
  }
  const keptRows = next.length - head - tail;
  const rewrites: Array<{ row: number; text: string }> = [];
  for (let i = 0; i < keptRows; i += 1) {
    rewrites.push({ row: head + i, text: next[head + i]! });
  }
  const deletedStart = head + keptRows;
  const deletedCount = prev.length - tail - deletedStart;
  if (deletedCount <= 0) return null;
  return { rewrites, deleted: { start: deletedStart, count: deletedCount } };
}
