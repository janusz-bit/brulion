// SPDX-License-Identifier: MIT
//
// The sketch of the Canvas view. Saved, it was all but invisible (a plain stroke at 5%), a stroke of
// the highlighter let the save fail, and a sketch that was not saved was gone with the view, or with
// the app, without a word. Then the bar over a selection, on the sketch board and on the drawing
// board: it lay outside the canvas, on a phone over the tools.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const ASKED = 'Twój szkic w widoku „Tablica” nie jest zapisany.';
const FILE = 'Szkice/Żółw na łące.excalidraw';

/**
 * Drags on the canvas named `canvas`; the places are parts of what is seen of it. (In a low window
 * the view scrolls, and the canvas goes on below its edge: under the status bar, or the dialog's.)
 */
async function drag(app, canvas, from, to) {
  await app.idle();
  const [{ geometry: g }] = await app.find({ objectName: canvas });
  const [dialog] = await app.find({ objectName: 'drawing-board-modal' });
  const edge = dialog ? bottom(dialog.geometry) : (await app.state()).window.height - 40;
  const height = Math.min(bottom(g), edge) - g.y;
  const at = ([x, y]) => ({ x: Math.round(g.x + g.width * x), y: Math.round(g.y + height * y) });
  await app.control.call('drag', { from: at(from), to: at(to) });
}

async function openSketch(app) {
  await app.control.call('navigate', { route: 'canvas' });
  await app.click({ text: 'Szkic / Rysunek', exact: true });
  await app.waitFor({ objectName: 'drawing-svg' });
}

async function draw(app, canvas, tool, from, to) {
  await app.click({ objectName: `drawing-tool-${tool}` });
  await drag(app, canvas, from, to);
}

const right = (g) => g.x + g.width;
const bottom = (g) => g.y + g.height;
const strokes = async (app) => (await app.find({ objectName: 'drawing-stroke-count' }))[0]?.text;

async function drawThree(app) {
  await draw(app, 'drawing-svg', 'freedraw', [0.1, 0.2], [0.4, 0.5]);
  await draw(app, 'drawing-svg', 'rect', [0.6, 0.1], [0.9, 0.3]);
  await draw(app, 'drawing-svg', 'highlighter', [0.1, 0.65], [0.8, 0.65]);
  assert.equal(await strokes(app), '3 elementy');
}

test('a sketch is there again after another view, is asked about at a quit, and is saved as it was drawn', async () => {
  const app = await session.app();
  await openSketch(app);
  await drawThree(app);

  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ objectName: 'drawing-svg', gone: true });
  await app.control.call('quit');
  await app.waitFor({ objectName: 'unsaved-source' }, undefined, 'the app asks before it quits');
  const lines = (await app.find({ objectName: 'unsaved-draft' })).map(({ text }) => text);
  assert.deepEqual(lines, [ASKED]);
  await app.click({ objectName: 'unsaved-source-keep' });
  await openSketch(app);
  assert.equal(await strokes(app), '3 elementy', 'the sketch is as it was');

  await app.click({ objectName: 'drawing-sketch-format-excalidraw' });
  await app.click({ objectName: 'drawing-sketch-path-input' });
  await app.key('Ctrl+a');
  await app.type(FILE);
  await app.click({ objectName: 'drawing-sketch-save-btn' });
  await app.waitFor({ type: 'status', text: 'Zapisano rysunek' }, 5_000, 'the sketch is saved');
  const file = path.join(await app.vault(), FILE);
  const { elements } = JSON.parse(fs.readFileSync(file, 'utf8'));
  assert.deepEqual(
    elements.map(({ type, opacity }) => [type, opacity]),
    [['freedraw', 100], ['rectangle', 100], ['freedraw', 40]],
  );

  // The drawing board opens it with all there is, and has nothing to save.
  await app.writeNote('Ogród.md', `- [[${FILE}|mój żółw]]\n`);
  await app.control.call('open', { ref: 'Ogród' });
  await app.click({ text: 'mój żółw', exact: true });
  await app.waitFor({ objectName: 'drawing-svg-canvas' });
  await app.waitFor({ text: '3 elem.', exact: true });
  assert.equal(await app.exists({ objectName: 'drawing-unsaved-badge' }), false);
  await app.click({ objectName: 'drawing-close-btn' });

  await app.control.call('quit');
  await until(() => !app.running, 'a saved sketch holds no quit up');
  assert.equal(app.child.exitCode, 0);
});

/** What the bar keeps between itself and all else (`selectionBarPlace.ts`). */
const GAP = 8;
const BAR = { objectName: 'drawing-selection-bar', visibleOnly: false };
const overlap = (a, b) => a.x < right(b) && b.x < right(a) && a.y < bottom(b) && b.y < bottom(a);

/**
 * The bar of the selection is whole on its canvas and in the window, with nothing over or under it
 * (or a message under it, where there is no room for both).
 */
async function assertBarIsFree(app, stageName, label) {
  await app.idle();
  const [stage] = await app.find({ objectName: stageName });
  const [bar] = await app.find(BAR);
  assert.ok(bar, `${label}: something is selected`);
  const g = bar.geometry;
  const s = stage.geometry;
  const where = `${label}: ${JSON.stringify({ bar: g, stage: s })}`;
  assert.ok(g.x >= s.x && g.y >= s.y && right(g) <= right(s) && bottom(g) <= bottom(s), where);
  const { window, layoutHealth } = await app.state();
  assert.ok(right(g) <= window.width && bottom(g) <= window.height, `${where} ${JSON.stringify(window)}`);
  assert.equal(layoutHealth.overflow, false, where);
  const buttons = await app.find({ type: 'button', within: bar.handle, visibleOnly: false });
  assert.equal(buttons.length, 8, where);
  for (const { objectName, geometry, obscured } of buttons) {
    const isWhole = geometry.x >= g.x && right(geometry) <= right(g);
    assert.deepEqual([isWhole, obscured ?? false], [true, false], `${where}: ${objectName}`);
  }
  const controls = [
    ...(await app.find({ objectName: 'drawing-tool-dock' })),
    ...(await app.find({ objectName: 'drawing-zoom-pill' })),
  ];
  const isClearOf = (item) => {
    const name = item.objectName || item.text;
    assert.equal(overlap(g, item.geometry), false, `${where}: clear of ${name} ${JSON.stringify(item.geometry)}`);
  };
  controls.forEach(isClearOf);
  // A message as well, unless the canvas has no such place between them all, from its top to its end.
  const messages = await app.find({ type: 'status' });
  const taken = [...controls, ...messages]
    .map(({ geometry }) => geometry)
    .filter((other) => overlap(other, s))
    .sort((a, b) => a.y - b.y);
  let free = s.y;
  const gaps = [...taken, { y: bottom(s), height: 0 }].map((other) => {
    const gap = other.y - free;
    free = Math.max(free, bottom(other));
    return gap;
  });
  if (Math.max(...gaps) >= g.height + 2 * GAP) messages.forEach(isClearOf);
}

const BOARDS = {
  'the sketch board': {
    canvas: 'drawing-svg',
    one: '1 element',
    save: 'drawing-sketch-save-btn',
    open: openSketch,
    close: (app) => app.click({ text: 'Wyczyść', exact: true }),
  },
  'the drawing board': {
    canvas: 'drawing-svg-canvas',
    one: '1 elem.',
    save: 'drawing-save-btn',
    async open(app) {
      await app.control.call('command', { id: 'open-drawing' });
      await app.waitFor({ objectName: 'drawing-svg-canvas' });
    },
    async close(app) {
      await app.click({ objectName: 'drawing-close-btn' });
      if (await app.exists({ objectName: 'drawing-discard-btn' })) {
        await app.click({ objectName: 'drawing-discard-btn' });
      }
      await app.waitFor({ objectName: 'drawing-board-modal', gone: true });
    },
  },
};

// A shape at each edge (at the right one a board that scrolls has its scrollbar), and where a drag
// begins that ends on it: on the canvas, beside the tools, the zoom and the shape. (On a phone the
// tools take 42% of a low canvas: three rows while one selects, and on Windows, whose scrollbar has a
// width, while one draws, too.)
const PLACES = {
  'on the left': [[0.01, 0.5], [0.08, 0.6], [0.3, 0.7]],
  'on the right': [[0.87, 0.5], [0.94, 0.6], [0.7, 0.7]],
  'under the tools': [[0.4, 0.46], [0.6, 0.5], [0.3, 0.7]],
  'at the bottom': [[0.65, 0.9], [0.85, 0.97], [0.5, 0.6]],
  'over all of it': [[0.1, 0.46], [0.94, 0.97], [0.03, 0.6]],
};

for (const size of ['1200x800', '1028x749', '1024x656', '412x915', '360x800']) {
  for (const [name, board] of Object.entries(BOARDS)) {
    test(`${size}, ${name}: the bar of a selection is whole and free, wherever that is`, async () => {
      const app = await session.restart(['--size', size]);
      await board.open(app);
      await app.waitFor({ type: 'status', gone: true });
      for (const [place, [from, to, beside]] of Object.entries(PLACES)) {
        if (place !== 'on the left') await app.click({ text: 'Wyczyść', exact: true });
        await draw(app, board.canvas, 'rect', from, to);
        await app.waitFor({ text: board.one, exact: true }, undefined, `${place}: a shape is drawn`);
        await app.click({ objectName: 'drawing-tool-select' });
        const middle = [(from[0] + to[0]) / 2, (from[1] + to[1]) / 2];
        await drag(app, board.canvas, beside, middle);
        await assertBarIsFree(app, board.canvas, place);
      }
      // And with a message on the canvas, or over it. (CI's Mac and Windows give a phone's window less
      // of a height: "Save" is then under the bottom bar, or has scrolled the canvas away.)
      const { width, height } = (await app.state()).window;
      if (width > 412 || height >= Number(size.split('x')[1])) {
        await app.click({ objectName: board.save });
        await app.waitFor({ type: 'status', text: 'Zapisano rysunek' });
        await assertBarIsFree(app, board.canvas, 'with a message');
      }
      await board.close(app);
    });
  }
}
