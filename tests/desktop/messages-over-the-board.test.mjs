// SPDX-License-Identifier: MIT
//
// A message ("Zapisano rysunek …") while a dialog fills the window. In the window's corner it lay on the
// drawing board's "Zapisz rysunek" and "Zamknij", and in a low window (CI's Windows and Mac) it took
// their clicks for as long as it was there. Now it stands on the canvas: whatever the size, no button
// of the board is under it, and the board can be closed at once.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { useApp } from './lib/app.mjs';
import { drawStroke } from './lib/drawing.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const MESSAGE = { type: 'status', text: 'Zapisano rysunek' };

const overlap = (a, b) =>
  a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

async function openBoard(app) {
  await app.control.call('command', { id: 'open-drawing' });
  await app.waitFor({ objectName: 'drawing-svg-canvas' });
}

/** Draws a stroke and saves it: the message is there from now on, for 4.5 s. */
async function drawAndSave(app, label) {
  await app.click({ objectName: 'drawing-tool-freedraw' });
  await drawStroke(app, label);
  await app.waitFor({ objectName: 'drawing-unsaved-badge' });
  await app.click({ objectName: 'drawing-save-btn' });
  await app.waitFor(MESSAGE, undefined, `${label}: the message`);
}

/**
 * What can be pressed in the dialog, with the message that is there: `null` when it went meanwhile
 * (a slow machine).
 */
async function pressable(app, dialog) {
  const [message] = await app.find(MESSAGE);
  if (!message) return null;
  const own = (await app.find({ type: 'button', within: message.handle })).map(({ handle }) => handle);
  const within = await app.handleOf(dialog);
  const items = [];
  for (const type of ['button', 'input', 'radio', 'tab']) {
    items.push(...(await app.find({ type, within, limit: 100 })));
  }
  const [still] = await app.find(MESSAGE);
  if (still?.handle !== message.handle) return null;
  return { message, items: items.filter(({ handle }) => !own.includes(handle)) };
}

const named = ({ objectName, text }) => objectName || text;

for (const size of ['1200x800', '1028x749', '1024x656', '412x915']) {
  test(`${size}: the message after a save is on no button of the drawing board`, async () => {
    const app = await session.restart(['--size', size]);
    let seen = null;
    for (let attempt = 1; !seen && attempt <= 3; attempt += 1) {
      await openBoard(app);
      await drawAndSave(app, `${size}, ${attempt}`);
      seen = await pressable(app, 'drawing-board-modal');
      // Closed while the message is there: the click arrives, and the message stays to be read.
      await app.click({ objectName: 'drawing-close-btn' });
      await app.waitFor({ objectName: 'drawing-board-modal', gone: true }, 3_000);
    }
    assert.ok(seen, 'the message is there long enough to look at the board');
    const names = seen.items.map(named);
    for (const name of ['drawing-save-btn', 'drawing-close-btn', 'drawing-filename-input', 'drawing-zoom-in']) {
      assert.ok(names.includes(name), `${name} is among ${names}`);
    }
    const under = seen.items.filter(({ geometry }) => overlap(geometry, seen.message.geometry));
    assert.deepEqual(under.map(named), [], `under the message at ${JSON.stringify(seen.message.geometry)}`);
  });
}

test('a message that is there when the scanner opens is off its buttons, too', async () => {
  const app = await session.restart(['--size', '1028x749']);
  let seen = null;
  for (let attempt = 1; !seen && attempt <= 3; attempt += 1) {
    await openBoard(app);
    await drawAndSave(app, `the scanner, ${attempt}`);
    await app.key('Escape');
    await app.waitFor({ objectName: 'drawing-board-modal', gone: true }, 3_000);
    await app.control.call('command', { id: 'scan-open' });
    await app.waitFor({ objectName: 'scan-stage' });
    seen = await pressable(app, 'scan-view');
    await app.click({ objectName: 'scan-close-btn' });
    await app.waitFor({ objectName: 'scan-view', gone: true });
  }
  assert.ok(seen, 'the message is there long enough to look at the scanner');
  assert.ok(seen.items.map(named).includes('scan-close-btn'));
  assert.deepEqual(seen.items.filter(({ obscured }) => obscured).map(named), []);
});
