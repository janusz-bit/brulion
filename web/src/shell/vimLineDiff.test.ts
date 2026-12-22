import { describe, expect, it } from 'vitest';
import { findDeletedRows, findInsertedRows, splitRewriteAndDelete } from './vimLineDiff';

describe('findInsertedRows', () => {
  it('finds the line `o` opened below the cursor line', () => {
    expect(findInsertedRows(['A', 'B', 'C'], ['A', 'B', '', 'C'], 2)).toEqual({ start: 2, count: 1 });
  });

  it('finds the line `O` opened on the first line', () => {
    expect(findInsertedRows(['A', 'B'], ['', 'A', 'B'], 0)).toEqual({ start: 0, count: 1 });
  });

  it('tells `o` from `O` on an empty line by where the cursor went', () => {
    expect(findInsertedRows([''], ['', ''], 1)).toEqual({ start: 1, count: 1 });
    expect(findInsertedRows([''], ['', ''], 0)).toEqual({ start: 0, count: 1 });
    expect(findInsertedRows(['A', '', 'B'], ['A', '', '', 'B'], 2)).toEqual({ start: 2, count: 1 });
    expect(findInsertedRows(['A', '', 'B'], ['A', '', '', 'B'], 1)).toEqual({ start: 1, count: 1 });
  });

  it('finds a pasted run of several lines with Polish text', () => {
    expect(
      findInsertedRows(['żółw', 'gęś'], ['żółw', 'ąę', 'łń', 'gęś'], 2),
    ).toEqual({ start: 1, count: 2 });
  });

  it('is null when the lines were rewritten as well', () => {
    expect(findInsertedRows(['A', 'B'], ['A!', '', 'B'], 1)).toBeNull();
    expect(findInsertedRows(['A'], ['A'], 0)).toBeNull();
  });
});

describe('findDeletedRows', () => {
  it('finds the line `dd` took out', () => {
    expect(findDeletedRows(['A', 'B', 'C'], ['A', 'C'], 1)).toEqual({ start: 1, count: 1 });
    expect(findDeletedRows(['A', 'B', 'C'], ['B', 'C'], 0)).toEqual({ start: 0, count: 1 });
    expect(findDeletedRows(['A', 'B', 'C'], ['A', 'B'], 2)).toEqual({ start: 2, count: 1 });
  });

  it('finds two lines for `2dd` and `dk`', () => {
    expect(findDeletedRows(['A', 'B', 'C', 'D'], ['A', 'D'], 1)).toEqual({ start: 1, count: 2 });
    expect(findDeletedRows(['A', 'B', 'C', 'D'], ['A', 'D'], 2)).toEqual({ start: 1, count: 2 });
  });

  it('takes the line the cursor stood on among equal lines', () => {
    expect(findDeletedRows(['x', 'x', 'x'], ['x', 'x'], 2)).toEqual({ start: 2, count: 1 });
    expect(findDeletedRows(['x', 'x', 'x'], ['x', 'x'], 0)).toEqual({ start: 0, count: 1 });
  });

  it('is null when a line was rewritten (`J`)', () => {
    expect(findDeletedRows(['A', 'B', 'C'], ['A B', 'C'], 0)).toBeNull();
  });
});

describe('splitRewriteAndDelete', () => {
  it('splits `J` into the rewritten line and the line that goes', () => {
    expect(splitRewriteAndDelete(['A', 'B', 'C'], ['A B', 'C'])).toEqual({
      rewrites: [{ row: 0, text: 'A B' }],
      deleted: { start: 1, count: 1 },
    });
  });

  it('is null when no row goes', () => {
    expect(splitRewriteAndDelete(['A'], ['B'])).toBeNull();
  });
});
