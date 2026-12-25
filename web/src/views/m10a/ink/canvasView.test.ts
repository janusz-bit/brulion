import { describe, expect, it } from 'vitest';
import { coverOf, inWindow, panToHold, pointUnder, viewBoxOf, type View } from './canvasView';
import type { Box } from './selectionBarPlace';

const box = (x: number, y: number, width: number, height: number): Box => ({ x, y, width, height });
const at = (clientX: number, clientY: number) => ({ clientX, clientY });

const SHEET = box(0, 0, 800, 480);
/** The drawing board at 412x915, at 1024x656, at 1200x800, and a canvas wider than the sheet. */
const CANVASES = {
  phone: box(21, 123, 370, 611),
  'low window': box(333, 106, 637, 438),
  desktop: box(337, 113, 806, 482),
  wide: box(10, 20, 1600, 480),
};

describe('from the window to the drawing', () => {
  it('has the middle of the sheet in the middle of the canvas, and one scale both ways', () => {
    for (const [name, canvas] of Object.entries(CANVASES)) {
      const [x, y] = [canvas.x + canvas.width / 2, canvas.y + canvas.height / 2];
      expect(pointUnder(canvas, SHEET, at(x, y)), name).toEqual({ x: 400, y: 240 });
      const middle = pointUnder(canvas, SHEET, at(x, y));
      const right = pointUnder(canvas, SHEET, at(x + 100, y));
      const below = pointUnder(canvas, SHEET, at(x, y + 100));
      expect(right.x - middle.x, name).toBeCloseTo(below.y - middle.y);
    }
  });

  it('goes on beside the sheet where the canvas is higher or wider', () => {
    // 370 px show 800 units: the sheet is 222 px high, 194.5 px below the canvas's edge.
    const phone = pointUnder(CANVASES.phone, SHEET, at(21, 123));
    expect(phone.x).toBe(0);
    expect(phone.y).toBeCloseTo(-194.5 / 0.4625, 1);
    expect(pointUnder(CANVASES.wide, SHEET, at(10, 20))).toEqual({ x: -400, y: 0 });
  });

  it('goes from the upper left corner with a scale, whatever the size of the canvas', () => {
    const view = { x: 5, y: -10, scale: 2 };
    for (const [name, canvas] of Object.entries(CANVASES)) {
      const place = at(canvas.x + 30, canvas.y + 50);
      expect(pointUnder(canvas, view, place), name).toEqual({ x: 20, y: 15 });
      expect(inWindow(canvas, view, box(20, 15, 4, 3)), name).toEqual(
        box(place.clientX, place.clientY, 8, 6),
      );
    }
  });

  it('is a pixel a unit from a canvas that is not laid out', () => {
    expect(pointUnder(box(0, 0, 0, 0), box(5, 6, 800, 480), at(31, 143))).toEqual({ x: 36, y: 149 });
    const pixels = { x: 0, y: 0, scale: 1 };
    expect(pointUnder(CANVASES.phone, pixels, at(Number.NaN, 143))).toEqual({ x: -21, y: 20 });
  });

  it('leads back to the same place, at every zoom and pan', () => {
    for (const [name, canvas] of Object.entries(CANVASES)) {
      for (const view of [SHEET, box(-300, 120, 8000, 4800), box(410.5, -77.25, 100, 60)]) {
        const place = [canvas.x + canvas.width * 0.2, canvas.y + canvas.height * 0.9] as const;
        const point = pointUnder(canvas, view, at(...place));
        const { x, y } = inWindow(canvas, view, box(point.x, point.y, 0, 0));
        // (The point is rounded to a tenth of a unit.)
        const pixel = Math.min(canvas.width / view.width, canvas.height / view.height) / 10;
        expect(Math.abs(x - place[0]), name).toBeLessThanOrEqual(pixel);
        expect(Math.abs(y - place[1]), name).toBeLessThanOrEqual(pixel);
      }
    }
  });

  it('keeps what the hand holds under it', () => {
    for (const [name, canvas] of Object.entries(CANVASES)) {
      for (const zoom of [0.1, 1, 2.44, 8]) {
        const view = box(30, -40, 800 / zoom, 480 / zoom);
        const [from, to] = [at(canvas.x + 60, canvas.y + 200), at(canvas.x + 310, canvas.y + 90)];
        const held = pointUnder(canvas, view, from);
        const moved = { ...view, ...panToHold(canvas, view, held, to) };
        const under = pointUnder(canvas, moved, to);
        expect(under.x, name).toBeCloseTo(held.x, 0);
        expect(under.y, name).toBeCloseTo(held.y, 0);
      }
    }
  });

  it('has a sheet that covers all a canvas shows, whatever the proportions of the two', () => {
    const canvases = {
      ...CANVASES,
      'small phone': box(21, 148, 318, 600),
      'phone on its side': box(22, 90, 800, 220),
      'a strip': box(0, 0, 1900, 150),
    };
    const views: Record<string, View> = {
      sheet: SHEET,
      wide: box(-40, 10, 2400, 480),
      high: box(0, -300, 800, 2000),
      'wide, far away': box(-9000, 0, 24000, 4800),
      sketch: { x: -300, y: 70.5, scale: 0.25 },
      'sketch, close': { x: 12, y: 0, scale: 6 },
    };
    for (const [name, canvas] of Object.entries(canvases)) {
      for (const [what, view] of Object.entries(views)) {
        const from = pointUnder(canvas, view, at(canvas.x, canvas.y));
        const to = pointUnder(canvas, view, at(canvas.x + canvas.width, canvas.y + canvas.height));
        const sheet = coverOf(view);
        const isCovered =
          sheet.x <= from.x + 0.1 &&
          sheet.y <= from.y + 0.1 &&
          sheet.x + sheet.width >= to.x &&
          sheet.y + sheet.height >= to.y;
        expect(isCovered, `${what} on ${name}: ${JSON.stringify({ sheet, from, to })}`).toBe(true);
      }
    }
  });

  it('writes the view as the SVG reads it', () => {
    expect(viewBoxOf(box(-1.5, 2, 800, 480))).toBe('-1.5 2 800 480');
  });
});
