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

/** It stays for 4.5 s. A machine too slow to look at all of it in that time tries again. */
const MESSAGE = { type: 'status', text: 'Zapisano rysunek' };
const ATTEMPTS = 3;

const overlap = (a, b) =>
  a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

const named = ({ objectName, text }) => objectName || text;

/** Opens the board, draws a stroke and saves it: the message is there from now on. */
async function drawAndSave(app, label) {
  await app.control.call('command', { id: 'open-drawing' });
  await app.waitFor({ objectName: 'drawing-svg-canvas' });
  await app.click({ objectName: 'drawing-tool-freedraw' });
  await drawStroke(app, label);
  await app.waitFor({ objectName: 'drawing-unsaved-badge' });
  await app.click({ objectName: 'drawing-save-btn' });
  await app.waitFor(MESSAGE, undefined, `${label}: the message`);
}

/** What can be pressed inside the item named `objectName`. */
async function pressable(app, objectName) {
  const within = await app.handleOf(objectName);
  const items = [];
  for (const type of ['button', 'input', 'radio', 'tab']) {
    items.push(...(await app.find({ type, within, limit: 100 })));
  }
  return items;
}

/** The message, and what can be pressed in the dialog beside its own buttons; `null` when it has gone. */
async function look(app, dialog) {
  const [message] = await app.find(MESSAGE);
  if (!message) return null;
  const own = (await app.find({ type: 'button', within: message.handle })).map(({ handle }) => handle);
  const items = (await pressable(app, dialog)).filter(({ handle }) => !own.includes(handle));
  const [still] = await app.find(MESSAGE);
  return still?.handle === message.handle ? { message, items } : null;
}

const under = ({ message, items }) =>
  items.filter(({ geometry }) => overlap(geometry, message.geometry)).map(named);

for (const size of ['1200x800', '1028x749', '1024x656', '412x915']) {
  test(`${size}: the message after a save is on no button of the drawing board`, async () => {
    const app = await session.restart(['--size', size]);
    let seen = null;
    for (let attempt = 1; !seen && attempt <= ATTEMPTS; attempt += 1) {
      await drawAndSave(app, `${size}, ${attempt}`);
      seen = await look(app, 'drawing-board-modal');
      // The board is closed while the message is there: the click arrives, and the message stays.
      await app.click({ objectName: 'drawing-close-btn' });
      await app.waitFor({ objectName: 'drawing-board-modal', gone: true });
      if (!(await app.exists(MESSAGE))) seen = null;
    }
    assert.ok(seen, 'the message is there before and after the board is closed');
    const names = seen.items.map(named);
    for (const name of ['drawing-save-btn', 'drawing-close-btn', 'drawing-filename-input', 'drawing-zoom-in']) {
      assert.ok(names.includes(name), `${name} is among ${names}`);
    }
    assert.deepEqual(under(seen), [], `under the message at ${JSON.stringify(seen.message.geometry)}`);
  });
}

test('a message that is there when the scanner opens is off its buttons, too', async () => {
  const app = await session.restart(['--size', '1028x749']);
  let seen = null;
  for (let attempt = 1; !seen && attempt <= ATTEMPTS; attempt += 1) {
    await drawAndSave(app, `the scanner, ${attempt}`);
    await app.key('Escape');
    await app.waitFor({ objectName: 'drawing-board-modal', gone: true });
    await app.control.call('command', { id: 'scan-open' });
    await app.waitFor({ objectName: 'scan-stage' });
    seen = await look(app, 'scan-view');
    if (seen) {
      // (On the surface itself are the buttons of the drop zone; how close they are is the text's length.)
      const surface = (await pressable(app, 'scan-stage')).map(({ handle }) => handle);
      seen.items = seen.items.filter(({ handle }) => !surface.includes(handle));
    }
    await app.click({ objectName: 'scan-close-btn' });
    await app.waitFor({ objectName: 'scan-view', gone: true });
  }
  assert.ok(seen, 'the message is there long enough to look at the scanner');
  const names = seen.items.map(named);
  for (const name of ['scan-close-btn', 'scan-save-btn', 'scan-import-btn', 'scan-shutter-btn']) {
    assert.ok(names.includes(name), `${name} is among ${names}`);
  }
  assert.deepEqual(under(seen), [], `under the message at ${JSON.stringify(seen.message.geometry)}`);
});
