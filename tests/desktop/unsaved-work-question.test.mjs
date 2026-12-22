// SPDX-License-Identifier: MIT
//
// Unsaved drawing protection in the real desktop app (desktop default size and 412×915 phone width):
//   1. A clean DrawingBoardModal closes at once on Escape with no question.
//   2. Drawing a stroke with the pointer (drag) marks the board "Niezapisane" with 1 elem.;
//      pressing Escape opens the discard question with the safe "Edytuj dalej" button focused and
//      keeps the element count unchanged.
//   3. Pressing Escape in the question returns to the drawing without closing the dialog;
//      pressing "Odrzuć" closes the dialog and discards the unsaved stroke.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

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
  const [canvas] = await app.find({ objectName: 'drawing-svg-canvas' });
  assert.ok(canvas, `${label}: drawing-svg-canvas found`);
  const x1 = Math.round(canvas.geometry.x + canvas.geometry.width * 0.25);
  const y1 = Math.round(canvas.geometry.y + canvas.geometry.height * 0.35);
  const x2 = Math.round(canvas.geometry.x + canvas.geometry.width * 0.72);
  const y2 = Math.round(canvas.geometry.y + canvas.geometry.height * 0.65);

  await app.control.call('drag', {
    from: { x: x1, y: y1 },
    to: { x: x2, y: y2 },
  });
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
  await app.control.call('drag', {
    from: { x: x1, y: y1 },
    to: { x: x2, y: y2 },
  });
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
  await app.control.call('drag', {
    from: { x: x1, y: y2 },
    to: { x: x2, y: y1 },
  });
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
