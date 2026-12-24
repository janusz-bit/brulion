import { describe, expect, it } from 'vitest';
import { placeSelectionBar, type Box } from './selectionBarPlace';

const box = (x: number, y: number, width: number, height: number): Box => ({ x, y, width, height });

/** The drawing board at 1200x800: its canvas, with the tools at its top and the zoom at its bottom. */
const AREA = box(337, 113, 806, 482);
const TOOLS = box(489, 125, 502, 42);
const ZOOM = box(348, 543, 181, 40);
const MESSAGE = box(760, 530, 371, 53);
const BAR = { width: 302, height: 40 };

const touches = (a: Box, b: Box) =>
  a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

describe('placeSelectionBar', () => {
  it('is centred above the selection, and below it where there is no room above', () => {
    expect(placeSelectionBar(BAR, AREA, [TOOLS, ZOOM], box(600, 350, 100, 60))).toEqual({
      x: 499,
      y: 302,
    });
    // The tools are in the way.
    expect(placeSelectionBar(BAR, AREA, [TOOLS, ZOOM], box(600, 200, 100, 60))).toEqual({
      x: 499,
      y: 268,
    });
  });

  it('stays whole at each edge, clear of the tools, the zoom and a message', () => {
    const taken = [TOOLS, ZOOM, MESSAGE];
    for (const [edge, selection] of Object.entries({
      left: box(320, 350, 30, 30),
      right: box(1130, 350, 40, 30),
      top: box(600, 90, 100, 40),
      bottom: box(600, 560, 100, 60),
      'lower left': box(337, 580, 20, 20),
      'lower right': box(1120, 580, 40, 40),
      'all of it': AREA,
      'more than all of it': box(-500, -500, 3000, 3000),
      'out of sight': box(4000, 4000, 10, 10),
    })) {
      const bar = { ...BAR, ...placeSelectionBar(BAR, AREA, taken, selection) };
      expect(bar.x, edge).toBeGreaterThanOrEqual(AREA.x);
      expect(bar.y, edge).toBeGreaterThanOrEqual(AREA.y);
      expect(bar.x + bar.width, edge).toBeLessThanOrEqual(AREA.x + AREA.width);
      expect(bar.y + bar.height, edge).toBeLessThanOrEqual(AREA.y + AREA.height);
      expect(taken.filter((other) => touches(bar, other)), edge).toEqual([]);
    }
  });

  it('is under the tools with no room beside the selection', () => {
    expect(placeSelectionBar(BAR, AREA, [TOOLS, ZOOM], AREA)).toEqual({ x: 589, y: 175 });
    // On a phone the tools take three rows, and the message is above the zoom.
    const phone = box(21, 123, 370, 380);
    const taken = [box(29, 131, 354, 150), box(33, 439, 144, 52), box(33, 361, 346, 70)];
    expect(placeSelectionBar({ width: 354, height: 52 }, phone, taken, phone)).toEqual({
      x: 29,
      y: 289,
    });
  });

  it('is on the canvas also where nothing is free, or the place of the selection is not known', () => {
    const low = box(0, 0, 320, 100);
    expect(placeSelectionBar(BAR, low, [box(0, 0, 320, 100)], box(10, 10, 20, 20))).toEqual({
      x: 8,
      y: 52,
    });
    expect(placeSelectionBar(BAR, AREA, [TOOLS], null)).toEqual({ x: 589, y: 175 });
  });
});
