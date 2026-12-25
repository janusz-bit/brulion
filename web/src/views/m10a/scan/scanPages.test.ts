import { describe, expect, it } from 'vitest';
import { DEFAULT_QUAD, FULL_FRAME_QUAD, outlinesPage, withCornerMoved, type ScanQuad } from './scanPages';

const quad = (tl: number[], tr: number[], br: number[], bl: number[]): ScanQuad => {
  const at = ([x, y]: number[]) => ({ x: x!, y: y! });
  return { tl: at(tl), tr: at(tr), br: at(br), bl: at(bl) };
};

describe('the corners of a page', () => {
  it.each([
    ['the photo', FULL_FRAME_QUAD, true],
    ['a sheet askew', quad([0.2, 0.1], [0.9, 0.2], [0.8, 0.9], [0.1, 0.8]), true],
    ['a receipt', quad([0.45, 0.02], [0.5, 0.02], [0.5, 0.98], [0.45, 0.98]), true],
    ['the left and the right ones changed over', quad([0.9, 0.1], [0.1, 0.1], [0.1, 0.9], [0.9, 0.9]), false],
    ['two crossed', quad([0.1, 0.1], [0.9, 0.1], [0.1, 0.9], [0.9, 0.9]), false],
    ['one inside the others', quad([0.8, 0.7], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]), false],
    ['three on a line', quad([0.5, 0.5], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]), false],
    ['all in one place', quad([0.5, 0.5], [0.5, 0.5], [0.5, 0.5], [0.5, 0.5]), false],
    ['one without a number', quad([Number.NaN, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]), false],
  ])('%s: %s', (_name, corners, expected) => {
    expect(outlinesPage(corners)).toBe(expected);
  });

  it('moves a corner where it is put, and no further than a page allows', () => {
    expect(withCornerMoved(DEFAULT_QUAD, 'tl', { x: 0.3, y: 0.2 }).tl).toEqual({ x: 0.3, y: 0.2 });
    for (const [corner, to] of [
      ['tl', { x: 1, y: 0.06 }],
      ['tr', { x: 0, y: 1 }],
      ['br', { x: 0, y: 0 }],
      ['bl', { x: 1, y: 0.94 }],
    ] as const) {
      const moved = withCornerMoved(DEFAULT_QUAD, corner, to);
      expect(outlinesPage(moved), corner).toBe(true);
      expect(moved[corner], corner).not.toEqual(DEFAULT_QUAD[corner]);
      // Pushed on, it stays where it is.
      const again = withCornerMoved(moved, corner, to)[corner];
      expect(again.x).toBeCloseTo(moved[corner].x, 2);
      expect(again.y).toBeCloseTo(moved[corner].y, 2);
    }
  });
});
