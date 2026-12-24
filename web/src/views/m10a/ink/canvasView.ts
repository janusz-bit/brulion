/**
 * The one way from the window to a drawing and back, for the pointer and for what stands beside the
 * drawing. A canvas shows a part of the drawing (`view`, its `viewBox`) whole and centred, as an SVG
 * does by itself: what the canvas has more of one side shows more of the drawing there.
 */
import type { Box } from './selectionBarPlace';

export interface Point {
  x: number;
  y: number;
}

/** A pointer in the window. */
interface Pointer {
  clientX: number;
  clientY: number;
}

/**
 * Where the drawing's point 0,0 is in the window, and how many pixels a unit takes. Without a `view`
 * a unit is a pixel, from the canvas's upper left corner.
 */
function shownBy(canvas: Box, view: Box | null): Point & { scale: number } {
  if (!view) return { x: canvas.x, y: canvas.y, scale: 1 };
  // (A canvas that is not laid out has no size.)
  const isLaidOut = canvas.width > 0 && canvas.height > 0;
  const scale = isLaidOut
    ? Math.min(canvas.width / view.width, canvas.height / view.height)
    : 1;
  const margin = (side: number, shown: number) => (isLaidOut ? (side - shown * scale) / 2 : 0);
  return {
    x: canvas.x + margin(canvas.width, view.width) - view.x * scale,
    y: canvas.y + margin(canvas.height, view.height) - view.y * scale,
    scale,
  };
}

const finite = (value: number) => (Number.isFinite(value) ? value : 0);

function toDrawing(canvas: Box, view: Box | null, at: Pointer): Point {
  const { x, y, scale } = shownBy(canvas, view);
  return { x: (finite(at.clientX) - x) / scale, y: (finite(at.clientY) - y) / scale };
}

/** The point of the drawing under the pointer, to a tenth of a unit. */
export function pointUnder(canvas: Box, view: Box | null, at: Pointer): Point {
  const { x, y } = toDrawing(canvas, view, at);
  return { x: Math.round(x * 10) / 10, y: Math.round(y * 10) / 10 };
}

/** What `box` of the drawing takes up in the window. */
export function inWindow(canvas: Box, view: Box | null, box: Box): Box {
  const { x, y, scale } = shownBy(canvas, view);
  return {
    x: x + box.x * scale,
    y: y + box.y * scale,
    width: box.width * scale,
    height: box.height * scale,
  };
}

/** The upper left corner of `view` moved so that `held`, a point of the drawing, is under the pointer. */
export function panToHold(canvas: Box, view: Box, held: Point, at: Pointer): Point {
  const now = toDrawing(canvas, view, at);
  const hundredth = (value: number) => Math.round(value * 100) / 100;
  return { x: hundredth(view.x + held.x - now.x), y: hundredth(view.y + held.y - now.y) };
}

export const viewBoxOf = ({ x, y, width, height }: Box) => `${x} ${y} ${width} ${height}`;
