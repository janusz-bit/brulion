import { afterEach, describe, expect, it, vi } from 'vitest';
import type { DrawingElementDto } from '@/rpc';
import * as theme from '@/styles/theme';
import { INK_SWATCHES } from './InkControls';
import { fromDarkSheet, inkOf, isDarkSheet, onDarkSheet, penWidth, seenOn } from './sheetInk';

/** The colours of `INK_SWATCHES` in both looks of the app (`tokens.css`). */
const PICKED = {
  dark: ['#ededf0', '#ff7a66', '#86b7ff', '#7fd1a8', '#ff5d7a', '#b9a2ff', '#f2b33d'],
  light: ['#1f2430', '#b8461c', '#2a5fc0', '#1b7046', '#c01f43', '#5f3fc9', '#7d5000'],
};
/** The sheets of the picture in a note (`display_paper` in `palette.rs`). */
const SHEET = { dark: '#121212', light: '#ffffff' };

const channels = (hex: string) => [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16));
function contrast(a: string, b: string): number {
  const light = (hex: string) =>
    channels(hex)
      .map((v) => v / 255)
      .map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4))
      .reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i]!, 0);
  const [high, low] = [light(a), light(b)].sort((x, y) => y - x) as [number, number];
  return (high + 0.05) / (low + 0.05);
}

const pen = { kind: 'freedraw' } as const;
const drawn = (more: Partial<DrawingElementDto>): DrawingElementDto => ({
  id: 'a',
  kind: 'freedraw',
  x: 0,
  y: 0,
  width: 1,
  height: 1,
  points: [],
  strokeColor: '#1e1e1e',
  strokeWidth: 1,
  ...more,
});

afterEach(() => vi.restoreAllMocks());

describe('the colours of a dark sheet', () => {
  it('are those of the file format', () => {
    // (The rows of `dark_css_as_the_regular_expression`, `rust/crates/brulion-drawing/src/xml.rs`.)
    for (const [color, dark] of [
      ['#000', '#ededed'],
      ['#ffffff', '#121212'],
      ['#123', '#c5d4e3'],
      ['#ABC', '#41505e'],
      ['#FFFFFF80', '#12121280'],
      ['none', 'none'],
      ['#12345', '#12345'],
    ] as const) {
      expect(onDarkSheet(color), color).toBe(dark);
    }
  });

  it('are seen as they were picked, and can be read on either sheet', () => {
    for (const look of ['dark', 'light'] as const) {
      const colors = PICKED[look];
      vi.spyOn(theme, 'resolveTokenColorForSvg').mockImplementation(
        (token) => colors[INK_SWATCHES.findIndex((swatch) => swatch.token === token)]!,
      );
      INK_SWATCHES.forEach(({ id, token }, i) => {
        const strokeColor = inkOf({ strokeColor: token }, pen, look === 'dark').strokeColor!;
        const on = (sheet: 'dark' | 'light') =>
          seenOn(drawn({ strokeColor }), sheet === 'dark').strokeColor;
        for (const sheet of ['dark', 'light'] as const) {
          expect(contrast(on(sheet), SHEET[sheet]), `${look} ${id} on ${sheet}`).toBeGreaterThan(3);
        }
        // (Amber and green a little duller: a file has no colour that a dark sheet shows so.)
        const seen = channels(on(look));
        channels(colors[i]!).forEach((v, at) => {
          expect(Math.abs(v - seen[at]!), `${look} ${id}`).toBeLessThanOrEqual(60);
        });
      });
    }
    expect(onDarkSheet(fromDarkSheet('#86b7ff'))).toBe('#86b7ff');
  });

  it('leave a highlighter its colour, a bit stronger', () => {
    const highlighter = { kind: 'freedraw', highlighter: true } as const;
    expect(inkOf({ strokeColor: '#ffec99' }, highlighter, true).strokeColor).toBe('#ffec99');
    const el = drawn({ highlighter: true, strokeColor: '#ffec99', opacity: 0.4 });
    expect(seenOn(el, true)).toMatchObject({ strokeColor: '#ffec99', opacity: 0.5 });
    expect(seenOn(el, false)).toMatchObject({ strokeColor: '#ffec99', opacity: 0.4 });
  });

  it('are none on a slide, the locked picture at the bottom', () => {
    const slide = drawn({ kind: 'image', locked: true });
    expect(isDarkSheet(true, [])).toBe(true);
    expect(isDarkSheet(true, [slide, drawn({})])).toBe(false);
    expect(isDarkSheet(true, [drawn({}), slide])).toBe(true);
    expect(isDarkSheet(true, [drawn({ kind: 'image' })])).toBe(true);
    expect(isDarkSheet(false, [])).toBe(false);
  });
});

describe('the thickness of a pen', () => {
  it('is what was picked, though a file counts it otherwise', () => {
    for (const strokeWidth of [1, 3, 24]) {
      const inFile = inkOf({ strokeWidth }, pen, false).strokeWidth!;
      expect(inFile).toBeCloseTo(strokeWidth / 6.01, 2);
      expect(seenOn(drawn({ strokeWidth: inFile }), false).strokeWidth).toBeCloseTo(strokeWidth, 1);
    }
    expect(inkOf({ strokeWidth: 3 }, { kind: 'rect' }, false).strokeWidth).toBe(3);
    expect(seenOn(drawn({ kind: 'line', strokeWidth: 3 }), true).strokeWidth).toBe(3);
  });

  it('goes with the pressure as in the file', () => {
    expect(penWidth(3, 0.5)).toBe(3);
    // 8.5 × sin(π/2 × 0.8) and × sin(π/2 × 0.2), for a width of one in the file.
    expect(penWidth(6.0104, 1)).toBeCloseTo(8.084, 2);
    expect(penWidth(6.0104, 0)).toBeCloseTo(2.627, 2);
  });
});
