// SPDX-License-Identifier: MIT
//
// The drawing board's canvas is higher than the sheet it shows, on a phone nearly three times. The
// pointer was read as if the sheet were stretched over the canvas: a stroke landed up to 150 px beside
// it, and was saved squashed. Here a shape is drawn, taken by a handle and moved, and a line is drawn
// beside it: each is where the pointer was, on the screen and in the file.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { useApp } from './lib/app.mjs';
import { X11Client } from './lib/x11.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const CANVAS = { objectName: 'drawing-svg-canvas' };
const SHEET = { width: 800, height: 480 };

const isNear = (is, expected, tolerance, what) =>
  assert.ok(Math.abs(is - expected) <= tolerance, `${what}: ${is}, not ${expected} (±${tolerance})`);

/** Drags on the canvas between two parts of what is seen of it between the tools and the zoom. */
async function drag(app, from, to) {
  await app.idle();
  const [{ geometry: g }] = await app.find(CANVAS);
  const [tools] = await app.find({ objectName: 'drawing-tool-dock' });
  const [zoom] = await app.find({ objectName: 'drawing-zoom-pill', visibleOnly: false });
  const [board] = await app.find({ objectName: 'drawing-board-modal' });
  const top = tools.geometry.y + tools.geometry.height + 8;
  const bottom = Math.min(zoom.geometry.y, board.geometry.y + board.geometry.height) - 8;
  const at = ([x, y]) => ({
    x: Math.round(g.x + g.width * x),
    y: Math.round(top + (bottom - top) * y),
  });
  const way = { from: at(from), to: at(to) };
  await app.control.call('drag', way);
  return way;
}

for (const size of ['1200x800', '1028x749', '1024x656', '412x915']) {
  test(`${size}: a stroke, a selection and its handle are under the pointer, and in the file as drawn`, async () => {
    const app = await session.restart(['--size', size]);
    await app.control.call('command', { id: 'open-drawing' });
    await app.waitFor(CANVAS);
    const [{ geometry: canvas }] = await app.find(CANVAS);
    const unit = Math.min(canvas.width / SHEET.width, canvas.height / SHEET.height);

    await app.click({ objectName: 'drawing-tool-rect' });
    const shape = await drag(app, [0.3, 0.4], [0.7, 0.8]);
    await app.click({ objectName: 'drawing-tool-select' });
    await drag(app, [0.05, 0.6], [0.5, 0.6]);
    await app.waitFor({ objectName: 'drawing-selection-bar' });

    // Its handle is 4 units outside the corner, where the pointer let go: the X display's own pointer
    // takes it there. (What is inside a drawing is no item of the remote control, whose pointer cannot
    // be captured by the canvas either.)
    const pulled = { x: 0, y: 0 };
    if (process.platform === 'linux') {
      Object.assign(pulled, { x: 34, y: -22 });
      const x11 = await X11Client.connect();
      try {
        const { window } = await app.state();
        const origin = await x11.positionOfWindow(window.width, window.height);
        const from = {
          x: Math.round(origin.x + shape.to.x + 4 * unit),
          y: Math.round(origin.y + shape.to.y + 4 * unit),
        };
        await x11.drag(from, { x: from.x + pulled.x, y: from.y + pulled.y });
      } finally {
        x11.close();
      }
    }

    await app.click({ objectName: 'drawing-tool-freedraw' });
    const line = await drag(app, [0.1, 0.05], [0.25, 0.95]);
    await app.waitFor({ text: '2 elem.', exact: true });
    const file = `Szkice/Prosto ${size}.excalidraw`;
    await app.click({ objectName: 'drawing-format-excalidraw' });
    await app.click({ objectName: 'drawing-filename-input' });
    await app.key('Ctrl+a');
    await app.type(file);
    await app.click({ objectName: 'drawing-save-btn' });
    await app.waitFor({ type: 'status', text: 'Zapisano rysunek' });
    const saved = fs.readFileSync(path.join(await app.vault(), file), 'utf8');
    const [rect, stroke] = JSON.parse(saved).elements;

    const units = (pixels) => pixels / unit;
    isNear(rect.width, units(shape.to.x - shape.from.x + pulled.x), 3, 'the shape in the file, across');
    isNear(rect.height, units(shape.to.y - shape.from.y + pulled.y), 3, 'the shape in the file, down');
    const [x, y] = stroke.points.at(-1);
    const [x0, y0] = stroke.points[0];
    isNear(x - x0, units(line.to.x - line.from.x), 3, 'the stroke in the file, across');
    isNear(y - y0, units(line.to.y - line.from.y), 3, 'the stroke in the file, down');
    isNear(stroke.x + x0 - rect.x, units(line.from.x - shape.from.x), 3, 'the two in the file, across');
    isNear(stroke.y + y0 - rect.y, units(line.from.y - shape.from.y), 3, 'the two in the file, down');
  });
}

test('a sketch goes on from where it began: the hand and "zoom in" keep strokes under the pointer', async () => {
  const app = await session.restart(['--size', '1024x656']);
  await app.control.call('navigate', { route: 'canvas' });
  await app.click({ text: 'Szkic / Rysunek', exact: true });
  await app.waitFor({ objectName: 'drawing-svg' });
  await app.idle();
  const [{ geometry: g }] = await app.find({ objectName: 'drawing-svg' });
  const at = (x, y) => ({ x: Math.round(g.x + x), y: Math.round(g.y + y) });
  const way = async (tool, from, to) => {
    await app.click({ objectName: `drawing-tool-${tool}` });
    await app.idle();
    await app.control.call('drag', { from, to });
  };
  // It used to shrink to 40% with the first touch of the hand, and to half with "zoom in". (The hand
  // is beside the zoom, which would take the pointer.)
  await way('line', at(60, 60), at(160, 60));
  await way('hand', at(240, 150), at(270, 190));
  await way('line', at(60, 100), at(160, 100));
  await app.click({ objectName: 'drawing-zoom-in' });
  await way('line', at(60, 100), at(160, 100));
  await app.waitFor({ text: '3 elementy', exact: true });

  const file = 'Szkice/Trzy kreski.excalidraw';
  await app.click({ objectName: 'drawing-sketch-format-excalidraw' });
  await app.click({ objectName: 'drawing-sketch-path-input' });
  await app.key('Ctrl+a');
  await app.type(file);
  await app.click({ objectName: 'drawing-sketch-save-btn' });
  await app.waitFor({ type: 'status', text: 'Zapisano rysunek' });
  const { elements } = JSON.parse(fs.readFileSync(path.join(await app.vault(), file), 'utf8'));
  const lines = elements.map(({ x, y, points }) => [x, y, points.at(-1)[0] - points[0][0]]);
  const expected = [
    [60, 60, 100],
    // The sheet went 30 px to the right and 40 px down under the hand.
    [30, 60, 100],
    [60 / 1.25 - 30, 100 / 1.25 - 40, 100 / 1.25],
  ];
  lines.forEach((line, i) =>
    line.forEach((value, k) => isNear(value, expected[i][k], 1, `line ${i + 1}, ${['x', 'y', 'length'][k]}`)),
  );
});
