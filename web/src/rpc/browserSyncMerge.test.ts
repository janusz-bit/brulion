import { describe, expect, it } from 'vitest';
import { mergeThreeWay, splitLinesKeepEnds } from './browserSyncMerge';

describe('mergeThreeWay', () => {
  const base = 'a\nb\nc\nd\ne\n';

  it('takes the only side that changed', () => {
    expect(mergeThreeWay(base, base, 'a\nB\nc\nd\ne\n')).toBe('a\nB\nc\nd\ne\n');
    expect(mergeThreeWay(base, 'a\nb\nc\nd\nE\n', base)).toBe('a\nb\nc\nd\nE\n');
  });

  it('combines edits of separate lines, insertions and deletions', () => {
    expect(mergeThreeWay(base, 'A\nb\nc\nd\ne\n', 'a\nb\nc\nd\nE\n')).toBe('A\nb\nc\nd\nE\n');
    expect(mergeThreeWay(base, 'a\nb\nnowa linia\nc\nd\ne\n', 'a\nb\nc\nd\n')).toBe(
      'a\nb\nnowa linia\nc\nd\n',
    );
  });

  it('accepts the same change made on both sides', () => {
    expect(mergeThreeWay(base, 'a\nżółw\nc\nd\ne\n', 'a\nżółw\nc\nd\nE\n')).toBe('a\nżółw\nc\nd\nE\n');
  });

  it('gives up on different edits of the same or adjacent lines', () => {
    expect(mergeThreeWay(base, 'a\nb\ntu\nd\ne\n', 'a\nb\ntam\nd\ne\n')).toBeNull();
    expect(mergeThreeWay(base, 'a\nb\nC\nd\ne\n', 'a\nb\nc\nD\ne\n')).toBeNull();
    expect(mergeThreeWay('', 'jedno\n', 'drugie\n')).toBeNull();
  });

  it('preserves CRLF line endings and a missing final newline byte-for-byte', () => {
    const crlf = 'x\r\ny\r\nz';
    expect(mergeThreeWay(crlf, 'X\r\ny\r\nz', 'x\r\ny\r\nZ')).toBe('X\r\ny\r\nZ');
    expect(splitLinesKeepEnds(crlf)).toEqual(['x\r\n', 'y\r\n', 'z']);
  });
});
