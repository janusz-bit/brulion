/** What a Vim key did to the lines fed to the engine (one per visible block). */
export interface VimLineChange {
  /** Rows that stay with another text (`x`, `cc`, the first line of `J`). */
  rewrites: Array<{ row: number; text: string }>;
  /** Where rows came in (`o`, `O`, `p`, `P`) or went (`dd`, `J`), and how many. */
  start: number;
  inserted: number;
  deleted: number;
}

/**
 * The change from `prev` to `next`. Among equal neighbours the place of a run of rows is
 * ambiguous (`O` on an empty line, `dd` of one of two alike): the one that holds `cursorRow`
 * wins — where the cursor is after rows came in, where it was before rows went.
 */
export function diffVimLines(
  prev: readonly string[],
  next: readonly string[],
  cursorRow: number,
): VimLineChange {
  const count = Math.abs(next.length - prev.length);
  const [longer, shorter] = next.length > prev.length ? [next, prev] : [prev, next];
  const runs = (start: number) => ({
    start,
    inserted: longer === next ? count : 0,
    deleted: longer === next ? 0 : count,
  });
  if (count > 0) {
    // One run of rows in or out, and nothing else.
    const places = [];
    for (let start = 0; start <= shorter.length; start += 1) {
      if (shorter.every((line, i) => line === longer[i < start ? i : i + count])) places.push(start);
    }
    const start = places.find((at) => cursorRow >= at && cursorRow < at + count) ?? places[0];
    if (start !== undefined) return { rewrites: [], ...runs(start) };
  }
  // Rows rewritten too: alike ends are untouched, of the rows between the first are rewritten.
  let head = 0;
  while (head < shorter.length && prev[head] === next[head]) head += 1;
  let tail = 0;
  while (tail < shorter.length - head && prev.at(-1 - tail) === next.at(-1 - tail)) tail += 1;
  const end = shorter.length - tail;
  const rewrites = [];
  for (let row = head; row < end; row += 1) {
    if (prev[row] !== next[row]) rewrites.push({ row, text: next[row]! });
  }
  return { rewrites, ...runs(end) };
}
