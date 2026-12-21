/**
 * The layout-health probe's arithmetic (docs/TAURI.md "Layout-health probe"): colour parsing and
 * WCAG contrast, the size of a touch target, the `{placeholder}` scan and the selector helpers of
 * the hover-only check. Pure functions: no DOM, so each is unit-tested on plain values.
 *
 * The thresholds are DESIGN.md's ("Do's and Don'ts": text ≥ 4.5:1, large text ≥ 3:1, touch
 * targets ≥ 44 px); `layoutProbeThresholds.test.ts` fails when the document and these constants
 * drift apart.
 */

/** A colour in sRGB: channels 0–255, alpha 0–1. */
export interface Rgba {
  r: number;
  g: number;
  b: number;
  a: number;
}

/** DESIGN.md "Do's and Don'ts": text is kept at 4.5:1 or more. */
export const DESIGN_TEXT_CONTRAST = 4.5;
/** DESIGN.md "Do's and Don'ts": large text and marks are kept at 3:1 or more. */
export const DESIGN_LARGE_TEXT_CONTRAST = 3;
/** DESIGN.md "Do's and Don'ts": a touch target is 44 px or more (used when no token exists). */
export const DESIGN_TOUCH_TARGET_PX = 44;
/** Sub-pixel layout: a target of 43.5 px or more counts as 44. */
export const TARGET_TOLERANCE_PX = 0.5;

const clamp = (value: number, low: number, high: number): number =>
  Math.min(high, Math.max(low, value));

/** One channel of the functional notation: a number, or a percentage of `full`. */
function channel(token: string, full: number): number | null {
  const match = /^([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)(%?)$/i.exec(token);
  if (!match) {
    return null;
  }
  const value = Number.parseFloat(match[1]!);
  return match[2] === '%' ? (value / 100) * full : value;
}

function alphaOf(token: string | undefined): number | null {
  if (token === undefined) {
    return 1;
  }
  const value = channel(token, 1);
  return value === null ? null : clamp(value, 0, 1);
}

const FUNCTIONAL = new RegExp('^rgba?\\(\\s*([^)]*?)\\s*\\)$', 'i');
const COLOR_SRGB = /^color\(\s*srgb\s+([^)]*?)\s*\)$/i;

/**
 * Reads a computed colour: the functional notation (comma or space/slash form, percent alpha),
 * `color(srgb …)` (what an engine serialises `color-mix()` as) and `transparent`. Anything else
 * (`oklch`, a named colour, `currentcolor`) is `null`: the probe counts it as unmeasured and never
 * passes it.
 */
export function parseCssColor(value: string): Rgba | null {
  const text = value.trim();
  if (text.toLowerCase() === 'transparent') {
    return { r: 0, g: 0, b: 0, a: 0 };
  }
  const functional = FUNCTIONAL.exec(text);
  if (functional) {
    const tokens = functional[1]!.split(/[\s,/]+/).filter((token) => token !== '');
    if (tokens.length !== 3 && tokens.length !== 4) {
      return null;
    }
    const channels = tokens.slice(0, 3).map((token) => channel(token, 255));
    const alpha = alphaOf(tokens[3]);
    if (channels.some((c) => c === null) || alpha === null) {
      return null;
    }
    const [r, g, b] = channels as number[];
    return { r: clamp(r!, 0, 255), g: clamp(g!, 0, 255), b: clamp(b!, 0, 255), a: alpha };
  }
  const srgb = COLOR_SRGB.exec(text);
  if (srgb) {
    const tokens = srgb[1]!.split(/[\s/]+/).filter((token) => token !== '');
    if (tokens.length !== 3 && tokens.length !== 4) {
      return null;
    }
    const channels = tokens.slice(0, 3).map((token) => channel(token, 1));
    const alpha = alphaOf(tokens[3]);
    if (channels.some((c) => c === null) || alpha === null) {
      return null;
    }
    const [r, g, b] = channels as number[];
    return {
      r: clamp(r! * 255, 0, 255),
      g: clamp(g! * 255, 0, 255),
      b: clamp(b! * 255, 0, 255),
      a: alpha,
    };
  }
  return null;
}

/** `top` painted over `bottom` (source-over). */
export function compositeOver(top: Rgba, bottom: Rgba): Rgba {
  const a = top.a + bottom.a * (1 - top.a);
  if (a <= 0) {
    return { r: 0, g: 0, b: 0, a: 0 };
  }
  const mix = (t: number, b: number): number =>
    (t * top.a + b * bottom.a * (1 - top.a)) / a;
  return { r: mix(top.r, bottom.r), g: mix(top.g, bottom.g), b: mix(top.b, bottom.b), a };
}

function linear(channelValue: number): number {
  const c = channelValue / 255;
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

/** WCAG 2.x relative luminance of an sRGB colour (alpha ignored: composite first). */
export function relativeLuminance(c: Rgba): number {
  return 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b);
}

/** WCAG 2.x contrast ratio of two opaque colours, 1–21. */
export function contrastRatio(fg: Rgba, bg: Rgba): number {
  const a = relativeLuminance(fg);
  const b = relativeLuminance(bg);
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}

/** WCAG "large text": 24 px, or 14 pt (18.66 px) in bold. */
export function isLargeText(fontSizePx: number, fontWeight: number): boolean {
  return fontSizePx >= 24 || (fontSizePx >= 18.66 && fontWeight >= 700);
}

export function contrastThreshold(large: boolean): number {
  return large ? DESIGN_LARGE_TEXT_CONTRAST : DESIGN_TEXT_CONTRAST;
}

/** Whether a box is under the touch-target minimum (to within sub-pixel layout). */
export function targetTooSmall(width: number, height: number, minPx: number): boolean {
  const least = minPx - TARGET_TOLERANCE_PX;
  return width < least || height < least;
}

/**
 * The `{name}` placeholders a string still holds: a translation whose parameters were not
 * filled in. `{{date}}` (a note template), `{ x }` and `{1}` are not placeholders.
 */
export function findPlaceholders(text: string): string[] {
  const found: string[] = [];
  const pattern = /\{([A-Za-z_][A-Za-z0-9_]*)\}/g;
  for (let match = pattern.exec(text); match; match = pattern.exec(text)) {
    const before = text[match.index - 1];
    const after = text[match.index + match[0].length];
    if (before === '{' || after === '}') {
      continue;
    }
    found.push(match[1]!);
  }
  return found;
}

/** A selector list as its parts: the commas of the top level only (not those in `:is(a, b)`). */
export function splitSelectorList(list: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let quote = '';
  let start = 0;
  for (let i = 0; i < list.length; i += 1) {
    const ch = list[i]!;
    if (quote !== '') {
      if (ch === '\\') {
        i += 1;
      } else if (ch === quote) {
        quote = '';
      }
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (ch === '(' || ch === '[') {
      depth += 1;
    } else if (ch === ')' || ch === ']') {
      depth = Math.max(0, depth - 1);
    } else if (ch === ',' && depth === 0) {
      parts.push(list.slice(start, i).trim());
      start = i + 1;
    }
  }
  parts.push(list.slice(start).trim());
  return parts.filter((part) => part !== '');
}

/**
 * The selector of what is on screen at rest: `.row:hover .btn` is `.row .btn`. `null` when the
 * rule cannot say so: its subject is a pseudo-element (`::-webkit-slider-thumb`), or it is a
 * `:not(:hover)` rule, which hides on hover.
 */
export function stripHover(selector: string): string | null {
  if (!selector.includes(':hover')) {
    return null;
  }
  if (/:not\([^)]*:hover/.test(selector) || selector.includes('::')) {
    return null;
  }
  // A bare `:hover` (the whole compound) stands for any element; one on a compound is dropped.
  const out = selector
    .replace(/:(?:is|where)\(\s*:hover\s*\)/g, ':hover')
    .replace(/(^|[\s>+~(,]):hover/g, '$1*')
    .replace(/:hover/g, '')
    .trim();
  return out === '' ? '*' : out;
}
