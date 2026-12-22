// SPDX-License-Identifier: MIT
//
// The drawing board's canvas, for the tests that draw on it.
import assert from 'node:assert/strict';

/**
 * Draws one stroke on what is seen of the canvas, between the floating tools and the zoom. It is
 * measured each time: a badge more in the header moves the canvas, the window may be lower than
 * asked for (a CI Mac's is 656 px), and the tools take a row more where a scrollbar has a width
 * (Windows). The remote control's pointer goes to whatever lies under it, it
 * is not captured by the canvas as a real one is.
 */
export async function drawStroke(app, label, { up = false } = {}) {
  await app.idle();
  const [canvas] = await app.find({ objectName: 'drawing-svg-canvas' });
  const [tools] = await app.find({ objectName: 'drawing-tool-dock' });
  const [zoom] = await app.find({ objectName: 'drawing-zoom-pill' });
  assert.ok(canvas && tools && zoom, `${label}: the canvas, its tools and the zoom are there`);
  const { x, width } = canvas.geometry;
  const top = tools.geometry.y + tools.geometry.height + 8;
  const bottom = zoom.geometry.y - 8;
  assert.ok(bottom - top >= 30, `${label}: room to draw between the tools and the zoom (${top}–${bottom})`);
  const from = { x: Math.round(x + width * 0.25), y: Math.round(up ? bottom : top) };
  const to = { x: Math.round(x + width * 0.72), y: Math.round(up ? top : bottom) };
  await app.control.call('drag', { from, to });
}
