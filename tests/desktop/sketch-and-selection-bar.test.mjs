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
 * Drags on the canvas named `canvas`; the places are parts of what is seen of it below its upper
 * `taken` pixels. (In a low window the view scrolls, and the canvas goes on below its edge: under the
 * status bar, or the dialog's.)
 */
async function drag(app, canvas, from, to, taken = 0) {
  await app.idle();
  const [{ geometry: g }] = await app.find({ objectName: canvas });
  const [dialog] = await app.find({ objectName: 'drawing-board-modal' });
  const edge = dialog ? bottom(dialog.geometry) : (await app.state()).window.height - 40;
  const top = g.y + taken;
  const height = Math.min(bottom(g), edge) - top;
  const at = ([x, y]) => ({ x: Math.round(g.x + g.width * x), y: Math.round(top + height * y) });
  await app.control.call('drag', { from: at(from), to: at(to) });
}

async function openSketch(app) {
  await app.control.call('navigate', { route: 'canvas' });
  await app.click({ text: 'Szkic / Rysunek', exact: true });
  await app.waitFor({ objectName: 'drawing-svg' });
}

async function draw(app, canvas, tool, from, to, taken) {
  await app.click({ objectName: `drawing-tool-${tool}` });
  await drag(app, canvas, from, to, taken);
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

/** The contrast of two colours (WCAG 2). */
function contrast(...colours) {
  const light = (hex) =>
    [1, 3, 5]
      .map((at) => Number.parseInt(hex.slice(at, at + 2), 16) / 255)
      .map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4))
      .reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
  const [high, low] = colours.map(light).sort((a, b) => b - a);
  return (high + 0.05) / (low + 0.05);
}

for (const theme of ['dark', 'light']) {
  test(`a sketch drawn in the ${theme} theme is in its picture as on the board: its ink, and how thick it is`, async () => {
    const app = await session.restart();
    await app.control.call('set', { key: 'theme', value: theme });
    await openSketch(app);
    await draw(app, 'drawing-svg', 'freedraw', [0.1, 0.3], [0.6, 0.3]);
    await draw(app, 'drawing-svg', 'rect', [0.2, 0.5], [0.4, 0.7]);
    const file = `assets/Pismo żółwia ${theme}.svg`;
    await app.click({ objectName: 'drawing-sketch-path-input' });
    await app.key('Ctrl+a');
    await app.type(file);
    await app.click({ objectName: 'drawing-sketch-save-btn' });
    await app.waitFor({ type: 'status', text: 'Zapisano rysunek' }, 5_000, 'the sketch is saved');

    const svg = fs.readFileSync(path.join(await app.vault(), file), 'utf8');
    const [, paper = '#ffffff'] = /<rect x="0" y="0"[^>]* fill="(#\w{6})"/.exec(svg) ?? [];
    assert.equal(contrast(paper, '#000000') < 2, theme === 'dark', `${theme}: the paper is ${paper}`);
    const [, outline, ink] = /<path d="(M[^"]* Q[^"]*)" fill="(#\w{6})"/.exec(svg);
    const [, edge] = /<path d="M[^"]*" fill="none" stroke="(#\w{6})"/.exec(svg);
    for (const colour of [ink, edge]) {
      assert.ok(contrast(colour, paper) > 7, `${theme}: ${colour} on ${paper}`);
    }
    // Level on the board, and 3 px thick.
    const ys = [...outline.matchAll(/-?[\d.]+,(-?[\d.]+)/g)].map(([, y]) => Number(y));
    const thick = Math.max(...ys) - Math.min(...ys);
    assert.ok(Math.abs(thick - 3) < 0.2, `${theme}: ${thick} px thick, not 3`);
  });
}

/**
 * A canvas as wide as in a window of 412 px has room for the bar and a message: its eight buttons are
 * in one row. (On Windows a phone's canvas is narrower by the scrollbar, and the bar has two rows.)
 */
const ROOMY = 412 - 42;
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
  if (s.width >= ROOMY || Math.max(...gaps) >= g.height + 2 * GAP) messages.forEach(isClearOf);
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

/**
 * How much of the canvas the tools lie over at its top while one selects, when they take the most
 * rows. (Four at 360 px on Windows, whose scrollbar has a width: more than half of a low canvas. The
 * canvas hears nothing of a drag over them: a pointer made by script cannot be captured.)
 */
async function takenByTheTools(app, canvas) {
  await app.click({ objectName: 'drawing-tool-select' });
  await app.idle();
  const [{ geometry: g }] = await app.find({ objectName: canvas });
  const [{ geometry: tools }] = await app.find({ objectName: 'drawing-tool-dock' });
  return Math.max(0, bottom(tools) + 2 - g.y);
}

// A shape at each edge below the tools (at the right one a board that scrolls has its scrollbar), and
// where a drag begins that ends on it: beside the zoom and the shape.
const PLACES = {
  'on the left': [[0.01, 0.4], [0.08, 0.55], [0.3, 0.2]],
  'on the right': [[0.87, 0.4], [0.94, 0.55], [0.7, 0.2]],
  'under the tools': [[0.4, 0.02], [0.6, 0.12], [0.3, 0.5]],
  'at the bottom': [[0.65, 0.8], [0.85, 0.94], [0.5, 0.3]],
  'over all of it': [[0.1, 0.02], [0.94, 0.94], [0.03, 0.3]],
};

for (const size of ['1200x800', '1028x749', '1024x656', '412x915', '360x800']) {
  for (const [name, board] of Object.entries(BOARDS)) {
    test(`${size}, ${name}: the bar of a selection is whole and free, wherever that is`, async () => {
      const app = await session.restart(['--size', size]);
      await board.open(app);
      await app.waitFor({ type: 'status', gone: true });
      for (const [place, [from, to, beside]] of Object.entries(PLACES)) {
        if (place !== 'on the left') await app.click({ text: 'Wyczyść', exact: true });
        const taken = await takenByTheTools(app, board.canvas);
        await draw(app, board.canvas, 'rect', from, to, taken);
        await app.waitFor({ text: board.one, exact: true }, undefined, `${place}: a shape is drawn`);
        await app.click({ objectName: 'drawing-tool-select' });
        const middle = [(from[0] + to[0]) / 2, (from[1] + to[1]) / 2];
        await drag(app, board.canvas, beside, middle, taken);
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
