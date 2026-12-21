import { describe, expect, it } from 'vitest';
import {
  compositeOver,
  contrastRatio,
  contrastThreshold,
  DESIGN_LARGE_TEXT_CONTRAST,
  DESIGN_TEXT_CONTRAST,
  DESIGN_TOUCH_TARGET_PX,
  findPlaceholders,
  isLargeText,
  parseCssColor,
  relativeLuminance,
  splitSelectorList,
  stripHover,
  targetTooSmall,
  type Rgba,
} from './layoutMetrics';

const white: Rgba = { r: 255, g: 255, b: 255, a: 1 };
const black: Rgba = { r: 0, g: 0, b: 0, a: 1 };
const grey = (level: number): Rgba => ({ r: level, g: level, b: level, a: 1 });

describe('parseCssColor', () => {
  it('reads the comma form, the space/slash form and percent alpha', () => {
    expect(parseCssColor('rgb(170, 170, 170)')).toEqual({ r: 170, g: 170, b: 170, a: 1 });
    expect(parseCssColor('rgba(10, 20, 30, 0.5)')).toEqual({ r: 10, g: 20, b: 30, a: 0.5 });
    expect(parseCssColor('rgb(10 20 30 / 0.25)')).toEqual({ r: 10, g: 20, b: 30, a: 0.25 });
    expect(parseCssColor('rgb(10 20 30 / 40%)')).toEqual({ r: 10, g: 20, b: 30, a: 0.4 });
    expect(parseCssColor('rgb(100% 0% 50%)')).toEqual({ r: 255, g: 0, b: 127.5, a: 1 });
  });

  it('reads color(srgb …), which is how an engine serialises color-mix()', () => {
    const parsed = parseCssColor('color(srgb 0.5 0.5 0.5 / 0.8)')!;
    expect(parsed.r).toBeCloseTo(127.5);
    expect(parsed.a).toBe(0.8);
    expect(parseCssColor('color(srgb 1 0 0)')).toEqual({ r: 255, g: 0, b: 0, a: 1 });
  });

  it('reads transparent and clamps out-of-range channels', () => {
    expect(parseCssColor('transparent')).toEqual({ r: 0, g: 0, b: 0, a: 0 });
    expect(parseCssColor('rgb(300, -4, 0)')).toEqual({ r: 255, g: 0, b: 0, a: 1 });
  });

  it('gives null for what it cannot read, so the probe never passes it', () => {
    expect(parseCssColor('oklch(0.7 0.1 30)')).toBeNull();
    expect(parseCssColor('currentcolor')).toBeNull();
    expect(parseCssColor('red')).toBeNull();
    expect(parseCssColor('rgb(1 2)')).toBeNull();
    expect(parseCssColor('rgb(a, b, c)')).toBeNull();
    expect(parseCssColor('color(display-p3 1 0 0)')).toBeNull();
    expect(parseCssColor('')).toBeNull();
  });
});

describe('contrast', () => {
  it('computes the WCAG ratio', () => {
    expect(contrastRatio(black, white)).toBeCloseTo(21, 5);
    expect(contrastRatio(white, white)).toBeCloseTo(1, 5);
    // The pair the Qt-era lint was tested with: 4.54 passes 4.5, 4.00 fails.
    expect(contrastRatio(grey(0x76), white)).toBeCloseTo(4.542, 2);
    expect(contrastRatio(grey(0x76), white)).toBeGreaterThanOrEqual(DESIGN_TEXT_CONTRAST);
    expect(contrastRatio(grey(0x7f), white)).toBeCloseTo(4.004, 2);
    expect(contrastRatio(grey(0x7f), white)).toBeLessThan(DESIGN_TEXT_CONTRAST);
  });

  it('is symmetric and agrees with DESIGN.md’s ink faint on Layer 4, in both modes', () => {
    const faintDark: Rgba = { r: 0x94, g: 0x94, b: 0x9c, a: 1 };
    const layer4Dark: Rgba = { r: 0x26, g: 0x26, b: 0x2b, a: 1 };
    expect(contrastRatio(faintDark, layer4Dark)).toBeCloseTo(5.0, 1);
    expect(contrastRatio(layer4Dark, faintDark)).toBeCloseTo(contrastRatio(faintDark, layer4Dark), 10);
    const faintPaper: Rgba = { r: 0x5b, g: 0x61, b: 0x6e, a: 1 };
    const layer4Paper: Rgba = { r: 0xd8, g: 0xdd, b: 0xe4, a: 1 };
    expect(contrastRatio(faintPaper, layer4Paper)).toBeCloseTo(4.55, 1);
  });

  it('has relative luminance 0 for black and 1 for white', () => {
    expect(relativeLuminance(black)).toBe(0);
    expect(relativeLuminance(white)).toBeCloseTo(1, 10);
  });

  it('composites a translucent colour over an opaque one', () => {
    const half = compositeOver({ r: 0, g: 0, b: 0, a: 0.5 }, white);
    expect(half.a).toBe(1);
    expect(half.r).toBeCloseTo(127.5, 5);
    expect(compositeOver({ r: 9, g: 9, b: 9, a: 0 }, white)).toEqual(white);
    expect(compositeOver(grey(10), white)).toEqual(grey(10));
    expect(compositeOver({ r: 1, g: 1, b: 1, a: 0 }, { r: 2, g: 2, b: 2, a: 0 }).a).toBe(0);
  });

  it('takes the large-text threshold at the WCAG edges', () => {
    expect(isLargeText(24, 400)).toBe(true);
    expect(isLargeText(23.9, 400)).toBe(false);
    expect(isLargeText(18.66, 700)).toBe(true);
    expect(isLargeText(18, 700)).toBe(false);
    expect(isLargeText(20, 600)).toBe(false);
    expect(contrastThreshold(false)).toBe(DESIGN_TEXT_CONTRAST);
    expect(contrastThreshold(true)).toBe(DESIGN_LARGE_TEXT_CONTRAST);
  });
});

describe('targetTooSmall', () => {
  it('fails what is under the minimum and passes what is at it', () => {
    expect(targetTooSmall(40, 44, DESIGN_TOUCH_TARGET_PX)).toBe(true);
    expect(targetTooSmall(44, 40, DESIGN_TOUCH_TARGET_PX)).toBe(true);
    expect(targetTooSmall(44, 44, DESIGN_TOUCH_TARGET_PX)).toBe(false);
    expect(targetTooSmall(48, 48, DESIGN_TOUCH_TARGET_PX)).toBe(false);
  });

  it('forgives sub-pixel layout only: 43.6 passes, 43.4 fails', () => {
    expect(targetTooSmall(43.6, 44, DESIGN_TOUCH_TARGET_PX)).toBe(false);
    expect(targetTooSmall(44, 43.4, DESIGN_TOUCH_TARGET_PX)).toBe(true);
  });

  it('follows the token when the minimum is larger', () => {
    expect(targetTooSmall(44, 44, 48)).toBe(true);
  });
});

describe('findPlaceholders', () => {
  it('finds the names of unfilled placeholders', () => {
    expect(findPlaceholders('Zamieniono {count} wystąpień')).toEqual(['count']);
    expect(findPlaceholders('Usuń {name} z {folder}')).toEqual(['name', 'folder']);
    expect(findPlaceholders('{a}{b}')).toEqual(['a', 'b']);
    expect(findPlaceholders('Zażółć {gęślą}')).toEqual([]);
  });

  it('ignores note templates, spaced braces and numbers', () => {
    expect(findPlaceholders('Szablon {{date}}')).toEqual([]);
    expect(findPlaceholders('{{date}} i {count}')).toEqual(['count']);
    expect(findPlaceholders('{ x }')).toEqual([]);
    expect(findPlaceholders('{1}')).toEqual([]);
    expect(findPlaceholders('')).toEqual([]);
    expect(findPlaceholders('a { b')).toEqual([]);
  });
});

describe('splitSelectorList', () => {
  it('splits on the commas of the top level only', () => {
    expect(splitSelectorList('.a, .b:hover .c')).toEqual(['.a', '.b:hover .c']);
    expect(splitSelectorList('.a:is(.b, .c):hover .d')).toEqual(['.a:is(.b, .c):hover .d']);
    expect(splitSelectorList('[data-x="a,b"], .c')).toEqual(['[data-x="a,b"]', '.c']);
    expect(splitSelectorList('.a[title=\'x,y\']')).toEqual(['.a[title=\'x,y\']']);
    expect(splitSelectorList('')).toEqual([]);
  });
});

describe('stripHover', () => {
  it('gives the selector of what is on screen at rest', () => {
    expect(stripHover('.row:hover .btn')).toBe('.row .btn');
    expect(stripHover('.btn:hover')).toBe('.btn');
    expect(stripHover('.a:is(.b, .c):hover .d')).toBe('.a:is(.b, .c) .d');
    expect(stripHover(':hover > .x')).toBe('* > .x');
    expect(stripHover(':hover')).toBe('*');
    expect(stripHover('.chat:is(:hover) .x')).toBe('.chat .x');
    expect(stripHover('.a :hover .b')).toBe('.a * .b');
  });

  it('gives null where the rule cannot say what is shown at rest', () => {
    expect(stripHover('.a:not(:hover) .b')).toBeNull();
    expect(stripHover('.slider:hover::-webkit-slider-thumb')).toBeNull();
    expect(stripHover('.plain .selector')).toBeNull();
  });
});
