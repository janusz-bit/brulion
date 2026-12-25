/**
 * The one place between the ink of a drawing's file, which is what the elements on a board hold, and
 * the ink that is seen: the colours of a dark sheet, and how thick a pen is.
 *
 * A file has its colours in the terms of a light sheet. A dark one shows them as Excalidraw's dark
 * mode does (`palette.rs`), here, in the picture a note shows and in every other program; what is
 * picked on a dark sheet goes into the file the other way round. An element nobody changed keeps
 * what its file says.
 */
import type { DrawingElementDto } from '@/rpc';
import { resolveTokenColorForSvg } from '@/styles/theme';
import type { InkStyle } from './InkControls';

type Channels = [number, number, number];

/** How much of a colour the dark mode inverts (`invert(93%)`). */
const INVERTED = 0.93;
/** `hue-rotate(180deg)`, by rows. It is its own inverse. */
const HUE_TURNED = [
  [-0.574, 1.43, 0.144],
  [0.426, 0.43, 0.144],
  [0.426, 1.43, -0.856],
] as const;

const within = (value: number) => Math.min(255, Math.max(0, value));
const turned = (rgb: Channels): Channels =>
  HUE_TURNED.map((row) =>
    within(row[0] * rgb[0] + row[1] * rgb[1] + row[2] * rgb[2]),
  ) as Channels;

const darkened = (rgb: Channels): Channels =>
  turned(rgb.map((v) => Math.round(v * (1 - INVERTED) + (255 - v) * INVERTED)) as Channels);

/** `color` with `change` made to it; one that is no hex colour as it is. An opacity in it stays. */
function changed(color: string, change: (rgb: Channels) => Channels): string {
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i.exec(color.trim())?.[1];
  if (!hex) return color;
  const long = hex.length === 3 ? [...hex].map((digit) => digit + digit).join('') : hex;
  const rgb = [0, 2, 4].map((at) => Number.parseInt(long.slice(at, at + 2), 16)) as Channels;
  const two = (value: number) => Math.round(within(value)).toString(16).padStart(2, '0');
  return `#${change(rgb).map(two).join('')}${long.slice(6).toLowerCase()}`;
}

/** A colour of a file as a dark sheet shows it (`dark_rgba` in `palette.rs`). */
export function onDarkSheet(color: string): string {
  return changed(color, darkened);
}

const distance = (a: Channels, b: Channels) => Math.hypot(...a.map((v, at) => v - b[at]!));

/** The colour of a file that a dark sheet shows as `color`, or as near to it as there is. */
export function fromDarkSheet(color: string): string {
  return changed(color, (seen) => {
    let best = turned(seen).map((v) =>
      Math.round(within((255 * INVERTED - v) / (2 * INVERTED - 1))),
    ) as Channels;
    let far = distance(darkened(best), seen);
    // (Where a channel has met its end the others make up for it, in ever smaller steps.)
    for (let step = 32; step >= 1; ) {
      const from = best;
      for (let at = 0; at < 3; at += 1) {
        for (const by of [-step, step]) {
          const next = from.map((v, i) => (i === at ? within(v + by) : v)) as Channels;
          const nextFar = distance(darkened(next), seen);
          if (nextFar < far) [best, far] = [next, nextFar];
        }
      }
      if (best === from) step /= 2;
    }
    return best;
  });
}

/** A colour picked in the app, `appIsDark` or not, as a file has it. (A highlighter's is never turned.) */
function picked(color: string, isHighlighter: boolean, appIsDark: boolean): string {
  const seen = resolveTokenColorForSvg(color);
  return appIsDark && !isHighlighter ? fromDarkSheet(seen) : seen;
}

/** How thick a stroke of the pen is for each unit of its width, at the pressure `at` (`stroke.rs`). */
const thickness = (at: number) => 2 * 4.25 * Math.sin((Math.PI / 2) * (0.2 + 0.6 * at));
/** At a pressure of a half: that of a mouse, and of a finger. */
const PEN = thickness(0.5);

/** How thick the stroke is at the pressure `at`, for one that is `width` thick at a half. */
export function penWidth(width: number, at: number): number {
  return (width * thickness(Math.min(1, Math.max(0, at)))) / PEN;
}

type Ink = Partial<Pick<DrawingElementDto, 'strokeColor' | 'fillColor' | 'strokeWidth'>> &
  Partial<Pick<DrawingElementDto, 'strokeDash' | 'opacity' | 'svgPath'>>;

/** What `patch` of the style, as it is picked in the app, changes in an element. */
export function inkOf(
  patch: Partial<InkStyle>,
  { kind, highlighter }: Pick<DrawingElementDto, 'kind' | 'highlighter'>,
  appIsDark: boolean,
): Ink {
  const color = (of: string) => picked(of, Boolean(highlighter), appIsDark);
  const { strokeColor, fillColor, strokeWidth, dash, opacity } = patch;
  const ink: Ink = {};
  if (strokeColor !== undefined) ink.strokeColor = color(strokeColor);
  if (fillColor !== undefined) ink.fillColor = fillColor ? color(fillColor) : 'none';
  if (strokeWidth !== undefined) {
    const isPen = kind === 'freedraw';
    ink.strokeWidth = isPen ? Math.round((strokeWidth / PEN) * 1000) / 1000 : strokeWidth;
    // (Its outline was made for the width before.)
    ink.svgPath = undefined;
  }
  if (dash !== undefined) ink.strokeDash = dash;
  if (opacity !== undefined) ink.opacity = opacity;
  return ink;
}

/** An element as it is seen on a sheet, `isDark` or not: what a board draws, never what it holds. */
export function seenOn(el: DrawingElementDto, isDark: boolean): DrawingElementDto {
  const strokeWidth = el.kind === 'freedraw' ? el.strokeWidth * PEN : el.strokeWidth;
  if (!isDark) return { ...el, strokeWidth };
  if (el.highlighter) {
    return { ...el, strokeWidth, opacity: Math.min(1, (el.opacity ?? 1) * 1.25) };
  }
  return {
    ...el,
    strokeWidth,
    strokeColor: onDarkSheet(el.strokeColor),
    ...(el.fillColor ? { fillColor: onDarkSheet(el.fillColor) } : {}),
  };
}

/** An outline of the file (`svgPath`: pairs of numbers alone) moved by `dx` and `dy`. */
export function movedOutline(path: string, dx: number, dy: number): string {
  const by = (value: string, d: number) => String(Math.round((Number(value) + d) * 100) / 100);
  return path.replace(/(-?[\d.]+),(-?[\d.]+)/g, (_, x: string, y: string) => `${by(x, dx)},${by(y, dy)}`);
}

/** The height of a line of text, for each unit of its size (Excalidraw's own). */
export const LINE_HEIGHT = 1.25;

/** The lines of a text, each with the place its letters stand on (`text_lines` in `geometry.rs`). */
export function textLines({ text, y }: DrawingElementDto, size: number): Array<[line: string, y: number]> {
  return (text ?? '')
    .replace(/\r/g, '')
    .split('\n')
    .map((line, i) => [line, y + (i + 0.5) * size * LINE_HEIGHT + 0.35 * size]);
}
