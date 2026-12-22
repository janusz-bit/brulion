import { describe, expect, it } from 'vitest';
import { diffVimLines } from './vimLineDiff';

const rows = (start: number, inserted: number, deleted: number) => ({ rewrites: [], start, inserted, deleted });

describe('diffVimLines', () => {
  it.each([
    ['`o` below the cursor line', ['A', 'B', 'C'], ['A', 'B', '', 'C'], 2, rows(2, 1, 0)],
    ['`O` on the first line', ['A', 'B'], ['', 'A', 'B'], 0, rows(0, 1, 0)],
    ['`o` on an empty line', ['A', '', 'B'], ['A', '', '', 'B'], 2, rows(2, 1, 0)],
    ['`O` on an empty line', ['A', '', 'B'], ['A', '', '', 'B'], 1, rows(1, 1, 0)],
    ['two lines pasted', ['żółw', 'gęś'], ['żółw', 'ąę', 'łń', 'gęś'], 2, rows(1, 2, 0)],
    ['`dd` in the middle', ['A', 'B', 'C'], ['A', 'C'], 1, rows(1, 0, 1)],
    ['`dd` on the last line', ['A', 'B', 'C'], ['A', 'B'], 2, rows(2, 0, 1)],
    ['`2dd`', ['A', 'B', 'C', 'D'], ['A', 'D'], 1, rows(1, 0, 2)],
    ['`dk`', ['A', 'B', 'C', 'D'], ['A', 'D'], 2, rows(1, 0, 2)],
    ['`dd` among equal lines', ['x', 'x', 'x'], ['x', 'x'], 2, rows(2, 0, 1)],
    ['a motion', ['A', 'B'], ['A', 'B'], 1, rows(2, 0, 0)],
  ])('%s', (_, prev, next, cursor, expected) => {
    expect(diffVimLines(prev, next, cursor)).toEqual(expected);
  });

  it('tells the rows rewritten from the rows that went or came', () => {
    expect(diffVimLines(['A', 'B', 'C'], ['A B', 'C'], 0)).toEqual({
      rewrites: [{ row: 0, text: 'A B' }],
      start: 1,
      inserted: 0,
      deleted: 1,
    });
    expect(diffVimLines(['A', 'B', 'C'], ['A', 'b', 'C'], 1).rewrites).toEqual([{ row: 1, text: 'b' }]);
    expect(diffVimLines(['A', 'B'], ['A!', 'nowy', 'B'], 1)).toEqual({
      rewrites: [{ row: 0, text: 'A!' }],
      start: 1,
      inserted: 1,
      deleted: 0,
    });
  });
});
