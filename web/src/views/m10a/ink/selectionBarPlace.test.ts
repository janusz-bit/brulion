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

const CONTROLS = { controls: [TOOLS, ZOOM], messages: [] };

describe('placeSelectionBar', () => {
  it('is centred above the selection, and below it where there is no room above', () => {
    expect(placeSelectionBar(BAR, AREA, CONTROLS, box(600, 350, 100, 60))).toEqual({
      x: 499,
      y: 302,
    });
    // The tools are in the way.
    expect(placeSelectionBar(BAR, AREA, CONTROLS, box(600, 200, 100, 60))).toEqual({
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
      const over = { controls: [TOOLS, ZOOM], messages: [MESSAGE] };
      const bar = { ...BAR, ...placeSelectionBar(BAR, AREA, over, selection)! };
      expect(bar.x, edge).toBeGreaterThanOrEqual(AREA.x);
      expect(bar.y, edge).toBeGreaterThanOrEqual(AREA.y);
      expect(bar.x + bar.width, edge).toBeLessThanOrEqual(AREA.x + AREA.width);
      expect(bar.y + bar.height, edge).toBeLessThanOrEqual(AREA.y + AREA.height);
      expect(taken.filter((other) => touches(bar, other)), edge).toEqual([]);
    }
  });

  it('is under the tools with no room beside the selection', () => {
    expect(placeSelectionBar(BAR, AREA, CONTROLS, AREA)).toEqual({ x: 589, y: 175 });
    expect(placeSelectionBar(BAR, AREA, CONTROLS, null)).toEqual({ x: 589, y: 175 });
    // On a phone the tools take three rows, and the message is above the zoom.
    const phone = box(21, 123, 370, 380);
    const over = {
      controls: [box(29, 131, 354, 150), box(33, 439, 144, 52)],
      messages: [box(33, 361, 346, 70)],
    };
    expect(placeSelectionBar({ width: 354, height: 52 }, phone, over, phone)).toEqual({
      x: 29,
      y: 289,
    });
  });

  it('covers a message where nothing else is free, never the tools or the zoom', () => {
    // 360x800: the bar takes two rows, and the message three.
    const phone = box(21, 123, 318, 380);
    const over = {
      controls: [box(29, 131, 302, 150), box(33, 439, 144, 52)],
      messages: [box(33, 341, 294, 90)],
    };
    const bar = { width: 302, height: 88 };
    const selection = box(100, 300, 60, 40);
    const place = placeSelectionBar(bar, phone, over, selection)!;
    expect(over.controls.filter((other) => touches({ ...bar, ...place }, other))).toEqual([]);
    expect(place).toEqual({ x: 29, y: 289 });
  });

  it('stands beside the zoom in a strip with no room above it', () => {
    // 844x390 with a keyboard: 150 px of the canvas are seen, and the zoom is over the shape.
    const strip = box(22, 40, 518, 150);
    const over = { controls: [box(34, 138, 181, 40), box(120, 50, 330, 42)], messages: [] };
    const shape = box(60, 100, 80, 40);
    expect(placeSelectionBar(BAR, strip, over, shape)).toEqual({ x: 223, y: 100 });
    // Of two places aside the nearer one, and none beyond the edge.
    const middle = { controls: [box(300, 45, 20, 140)], messages: [] };
    expect(placeSelectionBar({ width: 200, height: 40 }, strip, middle, box(280, 60, 90, 90))).toEqual({
      x: 328,
      y: 48,
    });
  });

  it('stands beside an open panel, and lies under it only where nothing else is free', () => {
    // 860x700: the panel of the style over the left of the canvas.
    const area = box(120, 100, 720, 500);
    const panels = [box(132, 160, 280, 400)];
    const over = { controls: [box(180, 112, 600, 42)], messages: [], panels };
    const place = placeSelectionBar(BAR, area, over, box(430, 300, 40, 40));
    expect(place).toEqual({ x: 420, y: 252 });
    const phone = box(21, 123, 318, 380);
    expect(
      placeSelectionBar(
        { width: 302, height: 88 },
        phone,
        { controls: [box(29, 131, 302, 150)], messages: [], panels: [box(33, 183, 280, 270)] },
        box(100, 300, 60, 40),
      ),
    ).toEqual({ x: 29, y: 348 });
  });

  it('has no place where too little of the canvas is seen', () => {
    for (const height of [0, 20, 55]) {
      const strip = box(337, 0, 806, height);
      expect(
        placeSelectionBar(BAR, strip, { controls: [], messages: [] }, box(600, 0, 10, 10)),
      ).toBeNull();
    }
    // The zoom is at the bottom of what is seen, and leaves no room above it nor beside it.
    expect(placeSelectionBar(BAR, box(337, 500, 480, 95), CONTROLS, box(400, 510, 30, 30))).toBeNull();
  });
});
