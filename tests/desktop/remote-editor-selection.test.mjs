// The remote control names the selection of the focused editor (`focusedItem.selection`, in UTF-16
// units of its value), so a test reads where the caret is instead of typing a marker to find it.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

// The emoji is two UTF-16 units: the offsets are the DOM's, not the characters'.
const TEXT = 'Zażółć 🙂 gęślą jaźń';

test("the focused block editor's selection follows the caret, in UTF-16 units", async () => {
  const app = await session.app();
  await app.writeNote('Zaznaczenie.md', `- ${TEXT}\n`);
  await app.control.call('open', { ref: 'Zaznaczenie' });
  await app.waitFor({ route: { view: 'page', path: 'Zaznaczenie.md' } });
  await app.waitFor({ text: TEXT, exact: true });

  // A click past the end of the block's text opens its editor with the caret at the end.
  const [shown] = await app.find({ text: TEXT, exact: true, type: 'span' });
  assert.ok(shown, 'the block shows its text');
  const box = shown.geometry;
  await app.click({ x: box.x + box.width + 24, y: box.y + Math.round(box.height / 2) });
  let focused = (await app.state()).focusedItem;
  assert.equal(focused?.tag, 'textarea', 'the click opened the block editor');
  assert.equal(focused.text, TEXT);
  assert.equal(TEXT.length, 20);
  assert.deepEqual(focused.selection, { start: 20, end: 20 });

  // Keys answer the item with the focus: Home moves the caret to the start.
  focused = (await app.key('Home')).focusedItem;
  assert.deepEqual(focused.selection, { start: 0, end: 0 });

  // Typing answers it too, past what was typed — "ę" and the emoji are 1 + 2 units.
  focused = (await app.type('ę🙂')).focusedItem;
  assert.equal(focused.text, `ę🙂${TEXT}`);
  assert.deepEqual(focused.selection, { start: 3, end: 3 });

  // Shift stretches the selection to the end of the line.
  focused = (await app.key('Shift+End')).focusedItem;
  assert.deepEqual(focused.selection, { start: 3, end: 23 });
  assert.deepEqual((await app.state()).focusedItem.selection, { start: 3, end: 23 });

  // `find` describes the editor the same way.
  const [editor] = await app.find({ type: 'textarea' });
  assert.deepEqual(editor?.selection, { start: 3, end: 23 });

  await app.key('Escape');
});
