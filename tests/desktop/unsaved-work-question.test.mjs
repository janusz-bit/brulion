// SPDX-License-Identifier: MIT
//
// Unsaved drawing protection in the real desktop app (desktop default size and 412×915 phone width):
//   1. A clean DrawingBoardModal closes at once on Escape with no question.
//   2. Drawing a stroke with the pointer (drag) marks the board "Niezapisane" with 1 elem.;
//      pressing Escape opens the discard question with the safe "Edytuj dalej" button focused and
//      keeps the element count unchanged.
//   3. Pressing Escape in the question returns to the drawing without closing the dialog;
//      pressing "Odrzuć" closes the dialog and discards the unsaved stroke.
//   4. A drawing picked in the board's library goes into the note the board was opened for
//      ("Wstaw do notatki"), and the note's file gets its embed.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

/**
 * Draws one stroke on what is seen of the canvas, between the floating tools and the zoom. It is
 * measured each time: a badge more in the header moves the canvas, and the window may be lower than
 * asked for (a CI Mac's is 656 px). The remote control's pointer goes to whatever lies under it, it
 * is not captured by the canvas as a real one is.
 */
async function drawStroke(app, label, { up = false } = {}) {
  await app.idle();
  const [canvas] = await app.find({ objectName: 'drawing-svg-canvas' });
  const [lastTool] = await app.find({ objectName: 'drawing-tool-eraser' });
  const [zoom] = await app.find({ objectName: 'drawing-zoom-pill' });
  assert.ok(canvas && lastTool && zoom, `${label}: the canvas, its tools and the zoom are there`);
  const { x, width } = canvas.geometry;
  const top = lastTool.geometry.y + lastTool.geometry.height + 12;
  const bottom = zoom.geometry.y - 8;
  assert.ok(bottom - top >= 40, `${label}: room to draw between the tools and the zoom (${top}–${bottom})`);
  const from = { x: Math.round(x + width * 0.25), y: Math.round(up ? bottom : top) };
  const to = { x: Math.round(x + width * 0.72), y: Math.round(up ? top : bottom) };
  await app.control.call('drag', { from, to });
}

async function verifyDrawingDiscardQuestion(app, label, checkMobileTargets = false) {
  // 1. Clean board closes immediately on Escape.
  await app.control.call('command', { id: 'open-drawing' });
  await app.waitFor({ objectName: 'drawing-board-modal' });
  await app.idle();
  await app.key('Escape');
  await until(
    async () => (await app.state()).openPopups.length === 0,
    `${label}: clean DrawingBoardModal closes at once on Escape`,
  );

  // 2. Reopen, draw a stroke with the pointer, and press Escape.
  await app.control.call('command', { id: 'open-drawing' });
  await app.waitFor({ objectName: 'drawing-board-modal' });
  await app.waitFor({ objectName: 'drawing-svg-canvas' });
  await app.idle();

  // On phone width the style panel starts folded; make sure freedraw tool is active and canvas is visible.
  await app.click({ objectName: 'drawing-tool-freedraw' });
  await drawStroke(app, label);
  await app.waitFor({ objectName: 'drawing-unsaved-badge' });
  await app.waitFor({ text: '1 elem.', exact: true });

  await app.key('Escape');
  await app.waitFor({ objectName: 'drawing-discard-confirm' });

  const stateAtPrompt = await app.state();
  assert.equal(
    stateAtPrompt.focusedItem?.objectName,
    'drawing-discard-keep',
    `${label}: safe Keep editing button is focused (${JSON.stringify(stateAtPrompt.focusedItem)})`,
  );

  const [modal] = await app.find({ objectName: 'drawing-board-modal' });
  assert.ok(modal, `${label}: drawing-board-modal remains open`);
  const countBadges = await app.find({ text: '1 elem.', exact: true, within: modal.handle });
  assert.equal(countBadges.length, 1, `${label}: element count unchanged at 1 elem.`);

  if (checkMobileTargets) {
    const lh = stateAtPrompt.layoutHealth;
    assert.equal(
      lh.overflow,
      false,
      `${label}: zero horizontal overflow (${JSON.stringify(lh.overflowing)})`,
    );
    const targetFindings = lh.findings.filter((f) => f.kind === 'target-size');
    assert.deepEqual(
      targetFindings,
      [],
      `${label}: zero < 44 px target-size findings (${JSON.stringify(targetFindings)})`,
    );
  }

  // 3. Escape while the question is open returns to the drawing without closing the modal.
  await app.key('Escape');
  await app.waitFor({ objectName: 'drawing-discard-confirm', gone: true });
  assert.equal(
    await app.exists({ objectName: 'drawing-board-modal' }),
    true,
    `${label}: modal stays open after Escape dismisses the question`,
  );
  assert.equal(
    await app.exists({ text: '1 elem.', exact: true }),
    true,
    `${label}: stroke is still present after dismissing the question`,
  );

  // 4. Close button -> Keep editing returns focus to the stage (not <body>) so Ctrl+Z works;
  //    Redo restores the stroke, and Close -> Discard closes the board.
  await app.click({ objectName: 'drawing-close-btn' });
  await app.waitFor({ objectName: 'drawing-discard-confirm' });
  await app.click({ objectName: 'drawing-discard-keep' });
  await app.waitFor({ objectName: 'drawing-discard-confirm', gone: true });
  const stateAfterKeep = await app.state();
  assert.equal(
    stateAfterKeep.focusedItem?.objectName,
    'drawing-ink-stage',
    `${label}: focus returns to drawing-ink-stage after Close -> Keep editing (${JSON.stringify(stateAfterKeep.focusedItem)})`,
  );
  await app.key('Ctrl+Z');
  await app.waitFor({ text: '0 elem.', exact: true });
  await app.key('Ctrl+Shift+Z');
  await app.waitFor({ text: '1 elem.', exact: true });

  await app.click({ objectName: 'drawing-close-btn' });
  await app.waitFor({ objectName: 'drawing-discard-confirm' });
  await app.click({ objectName: 'drawing-discard-btn' });
  await until(
    async () => (await app.state()).openPopups.length === 0,
    `${label}: DrawingBoardModal closes after confirming Discard`,
  );

  // 5. Reopening via IPC `open-drawing` starts blank with 0 elements; stashing via palette,
  //    restoring via `drawing-stash-restore`, drawing a 2nd stroke, and stashing again keeps both
  //    strokes (R1).
  await app.control.call('command', { id: 'open-drawing' });
  await app.waitFor({ objectName: 'drawing-board-modal' });
  await app.waitFor({ text: '0 elem.', exact: true });
  await app.click({ objectName: 'drawing-tool-freedraw' });
  await drawStroke(app, label);
  await app.waitFor({ text: '1 elem.', exact: true });
  await app.key('Ctrl+K');
  await app.waitFor({ objectName: 'drawing-board-modal', gone: true });
  await app.key('Escape');

  await app.control.call('command', { id: 'open-drawing' });
  await app.waitFor({ objectName: 'drawing-board-modal' });
  await app.waitFor({ text: '0 elem.', exact: true });
  await app.click({ objectName: 'drawing-stash-restore' });
  await app.waitFor({ text: '1 elem.', exact: true });
  await app.click({ objectName: 'drawing-tool-freedraw' });
  await drawStroke(app, label, { up: true });
  await app.waitFor({ text: '2 elem.', exact: true });
  await app.key('Ctrl+K');
  await app.waitFor({ objectName: 'drawing-board-modal', gone: true });
  await app.key('Escape');

  await app.control.call('command', { id: 'open-drawing' });
  await app.waitFor({ objectName: 'drawing-board-modal' });
  await app.click({ objectName: 'drawing-stash-restore' });
  await app.waitFor({ text: '2 elem.', exact: true });
  await app.click({ objectName: 'drawing-close-btn' });
  await app.waitFor({ objectName: 'drawing-discard-confirm' });
  await app.click({ objectName: 'drawing-discard-btn' });
  await until(
    async () => (await app.state()).openPopups.length === 0,
    `${label}: restored 2-stroke DrawingBoardModal closes cleanly on Discard`,
  );
}

test('DrawingBoardModal asks before discarding a pointer-drawn stroke on Escape at desktop and phone width (412×915)', async () => {
  let app = await session.app();
  await verifyDrawingDiscardQuestion(app, 'desktop', false);

  app = await session.restart(['--size', '412x915']);
  await app.waitFor({ objectName: 'mobile-pill' });
  await verifyDrawingDiscardQuestion(app, 'phone 412×915', true);
});

test('a drawing picked in the library goes into the note the board was opened for', async () => {
  // (The size of the last window is kept: back from the phone's.)
  const app = await session.restart(['--size', '1200x800']);
  const vault = await app.vault();
  const read = (note) => fs.readFileSync(path.join(vault, note), 'utf8');
  const openBoardOn = async (note) => {
    await app.control.call('open', { ref: note.replace(/\.md$/, '') });
    await app.waitFor({ route: { view: 'page', path: note } });
    await app.idle();
    await app.control.call('command', { id: 'open-drawing' });
    await app.waitFor({ objectName: 'drawing-insert-checkbox' });
  };
  await app.writeNote('Szkic żółwia.md', '- Pierwsza notatka\n');
  await app.writeNote('Ogród.md', '- Druga notatka\n');

  // The first note's board makes the drawing the library then offers.
  await openBoardOn('Szkic żółwia.md');
  await app.click({ objectName: 'drawing-tool-freedraw' });
  const [canvas] = await app.find({ objectName: 'drawing-svg-canvas' });
  const { x, y, width, height } = canvas.geometry;
  await app.control.call('drag', {
    from: { x: Math.round(x + width * 0.25), y: Math.round(y + height * 0.35) },
    to: { x: Math.round(x + width * 0.7), y: Math.round(y + height * 0.65) },
  });
  await app.waitFor({ text: '1 elem.', exact: true });
  await app.click({ objectName: 'drawing-save-btn' });
  const embed = /!\[\[(assets\/[^\]]+\.svg)\]\]/;
  await until(async () => embed.test(read('Szkic żółwia.md')), 'the first note has the embed');
  const [, drawing] = embed.exec(read('Szkic żółwia.md'));
  await app.waitFor({ objectName: 'drawing-unsaved-badge', gone: true });
  await app.key('Escape');
  await app.waitFor({ objectName: 'drawing-board-modal', gone: true });

  await openBoardOn('Ogród.md');
  await app.waitFor({ text: '0 elem.', exact: true });
  await app.click({ objectName: 'drawing-load-svg-0' });
  await app.waitFor({ text: '1 elem.', exact: true });
  assert.equal(await app.exists({ objectName: 'drawing-insert-checkbox' }), true);
  await app.click({ objectName: 'drawing-save-btn' });
  await until(async () => read('Ogród.md').includes(`![[${drawing}]]`), 'the second note has it too');
  assert.match(read('Ogród.md'), /^- Druga notatka\n/);
  await app.key('Escape');
  await app.waitFor({ objectName: 'drawing-board-modal', gone: true });
});
