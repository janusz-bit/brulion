// Undo and redo as a user presses them after an edit in a block (docs/UI.md "Block editor":
// Ctrl+Z, Ctrl+Shift+Z): what the block shows and what the file holds afterwards.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const ORIGINAL = '- pierwszy blok\n- drugi blok: źdźbło\n- trzeci blok\n';
const EDITED = '- pierwszy blok\n- drugi blok: źdźbło z dopiskiem\n- trzeci blok\n';

async function fileBecomes(file, expected, what) {
  try {
    await until(() => fs.readFileSync(file, 'utf8') === expected, what);
  } finally {
    assert.equal(fs.readFileSync(file, 'utf8'), expected, what);
  }
}

async function editedText(app) {
  return (await app.state()).focusedItem?.text;
}

test('Ctrl+Z in a block takes back the last edit there, Ctrl+Shift+Z brings it again', async () => {
  const app = await session.app();
  const file = await app.writeNote('Cofanie.md', ORIGINAL);
  await app.control.call('open', { ref: 'Cofanie' });
  await app.waitFor({ route: { view: 'page', path: 'Cofanie.md' } });

  // An edit, saved when the block is left.
  await app.click({ text: 'drugi blok: źdźbło', exact: true });
  await app.key('End');
  await app.type(' z dopiskiem');
  await app.key('Escape');
  await fileBecomes(file, EDITED, 'the edit is saved');

  // Back in the block, the keys undo and redo it — in the block and in the file.
  await app.click({ text: 'drugi blok: źdźbło z dopiskiem', exact: true });
  assert.equal(await editedText(app), 'drugi blok: źdźbło z dopiskiem');
  await app.key('Ctrl+Z');
  await until(async () => (await editedText(app)) === 'drugi blok: źdźbło', 'the block shows the text before');
  await fileBecomes(file, ORIGINAL, 'the file is as it was');

  await app.key('Ctrl+Shift+Z');
  await until(async () => (await editedText(app)) === 'drugi blok: źdźbło z dopiskiem', 'the block shows the edit again');
  await fileBecomes(file, EDITED, 'the file has the edit again');

  await app.key('Escape');
  await app.idle();
  assert.equal(fs.readFileSync(file, 'utf8'), EDITED);
  assert.ok(await app.exists({ text: 'drugi blok: źdźbło z dopiskiem', exact: true }));
});

test('Ctrl+Z right after leaving the block takes back its edit', {
  todo: 'Escape only blurs the block (BlockItem handleKeyDown): no block is selected, and nothing on the page handles Ctrl+Z then — docs/UI.md "Block editor" promises Esc selects the block and Ctrl+Z undoes there',
}, async () => {
  const app = await session.app();
  const file = await app.writeNote('Cofanie po wyjściu.md', ORIGINAL);
  await app.control.call('open', { ref: 'Cofanie po wyjściu' });
  await app.waitFor({ route: { view: 'page', path: 'Cofanie po wyjściu.md' } });
  await app.click({ text: 'drugi blok: źdźbło', exact: true });
  await app.key('End');
  await app.type(' z dopiskiem');
  await app.key('Escape');
  await fileBecomes(file, EDITED, 'the edit is saved');

  const pressed = await app.key('Ctrl+Z');
  assert.deepEqual(pressed.handled, [true]);
  await fileBecomes(file, ORIGINAL, 'the file is as it was');
});
