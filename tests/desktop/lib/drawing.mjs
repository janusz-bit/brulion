// SPDX-License-Identifier: MIT
//
// The drawing board's canvas, for the tests that draw on it.
import assert from 'node:assert/strict';

/**
 * Draws one stroke on what is seen of the canvas, between the floating tools and the zoom. It is
 * measured each time: a badge more in the header moves the canvas, the window may be lower than
 * asked for (a CI Mac's is 656 px, and its title bar is part of it), and the tools take a row more
 * where a scrollbar has a width (Windows). In a low window the board scrolls, and the canvas goes
 * on below its edge, on a phone under "Close" and "Save", which stay at that edge. The remote
 * control's pointer goes to whatever lies under it, it is not captured by the canvas as a real one
 * is: a stroke let go below that edge would never end.
 */
export async function drawStroke(app, label, { up = false } = {}) {
  await app.idle();
  const [canvas] = await app.find({ objectName: 'drawing-svg-canvas' });
  const [tools] = await app.find({ objectName: 'drawing-tool-dock' });
  const [zoom] = await app.find({ objectName: 'drawing-zoom-pill', visibleOnly: false });
  const [board] = await app.find({ objectName: 'drawing-board-modal' });
  const [save] = await app.find({ objectName: 'drawing-save-btn', visibleOnly: false });
  assert.ok(
    canvas && tools && zoom && board && save,
    `${label}: the board, its canvas, tools, zoom and "Save" are there`,
  );
  const { x, width } = canvas.geometry;
  const top = tools.geometry.y + tools.geometry.height + 8;
  const edge = board.geometry.y + board.geometry.height;
  // (The row with "Save" begins 8 px above it.)
  const bottom = Math.min(zoom.geometry.y, edge, save.geometry.y - 8) - 8;
  assert.ok(bottom - top >= 30, `${label}: room to draw under the tools (${top}–${bottom})`);
  const from = { x: Math.round(x + width * 0.25), y: Math.round(up ? bottom : top) };
  const to = { x: Math.round(x + width * 0.72), y: Math.round(up ? top : bottom) };
  await app.control.call('drag', { from, to });
}
