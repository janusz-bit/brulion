/**
 * The one way from the window to a drawing and back, for the pointer and for what stands beside the
 * drawing.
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
 * The part of a drawing that a canvas shows. A `Box` is the `viewBox` of its SVG, shown whole and
 * centred: what the canvas has more of one side shows more of the drawing there. With a `scale` the
 * point `x`, `y` is in the canvas's upper left corner, and a unit takes so many pixels, whatever the
 * size of the canvas.
 */
export type View = Box | (Point & { scale: number });

/** Where the drawing's point 0,0 is in the window, and how many pixels a unit takes. */
function shownBy(canvas: Box, view: View): Point & { scale: number } {
  if ('scale' in view) {
    const { x, y, scale } = view;
    return { x: canvas.x - x * scale, y: canvas.y - y * scale, scale };
  }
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

function toDrawing(canvas: Box, view: View, at: Pointer): Point {
  const { x, y, scale } = shownBy(canvas, view);
  return { x: (finite(at.clientX) - x) / scale, y: (finite(at.clientY) - y) / scale };
}

/** The point of the drawing under the pointer, to a tenth of a unit. */
export function pointUnder(canvas: Box, view: View, at: Pointer): Point {
  const { x, y } = toDrawing(canvas, view, at);
  return { x: Math.round(x * 10) / 10, y: Math.round(y * 10) / 10 };
}

/** What `box` of the drawing takes up in the window. */
export function inWindow(canvas: Box, view: View, box: Box): Box {
  const { x, y, scale } = shownBy(canvas, view);
  return {
    x: x + box.x * scale,
    y: y + box.y * scale,
    width: box.width * scale,
    height: box.height * scale,
  };
}

/** The corner of `view` moved so that `held`, a point of the drawing, is under the pointer. */
export function panToHold(canvas: Box, view: View, held: Point, at: Pointer): Point {
  const now = toDrawing(canvas, view, at);
  const hundredth = (value: number) => Math.round(value * 100) / 100;
  return { x: hundredth(view.x + held.x - now.x), y: hundredth(view.y + held.y - now.y) };
}

/** More pixels than a canvas has on any side. */
const ANY_CANVAS = 10_000;
/** How many times longer than its other side no canvas is. */
const ANY_SHAPE = 20;

/** A box of the drawing with all in it that any canvas shows of `view`: the sheet goes on there. */
export function coverOf(view: View): Box {
  if ('scale' in view) {
    const side = ANY_CANVAS / view.scale;
    return { x: view.x, y: view.y, width: side, height: side };
  }
  const side = Math.max(view.width, view.height) * ANY_SHAPE;
  const [x, y] = [view.x + (view.width - side) / 2, view.y + (view.height - side) / 2];
  return { x, y, width: side, height: side };
}

export const viewBoxOf = ({ x, y, width, height }: Box) => `${x} ${y} ${width} ${height}`;
