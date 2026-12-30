// Vim mode in the block editor: a task typed with its marker is in the note once. The block keeps
// showing the marker after `Esc` while the note already holds a task that reads without it, and the
// next key saved the same text again: the shell took it for a change made meanwhile and kept it as
// a second block.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

test('a task typed with its marker in Vim mode is in the note once, and is typed on', async () => {
  const app = await session.app();
  const file = 'Vim zadania.md';
  const fileBecomes = async (expected, what) => {
    await app.idle();
    try {
      await until(async () => (await app.read(file)) === expected, what);
    } finally {
      assert.equal(await app.read(file), expected, what);
    }
  };
  const hasFocus = (text) =>
    until(async () => (await app.state()).focusedItem?.text === text, `the caret is in "${text}"`);
  await app.writeNote(file, '- pierwszy\n- ostatni\n');
  await app.control.call('open', { ref: 'Vim zadania' });
  await app.waitFor({ route: { view: 'page', path: file } });
  await app.click({ objectName: 'statusbar-vim-btn' });
  await until(
    async () =>
      (await app.find({ objectName: 'statusbar-vim-btn' }))[0]?.pressed === true ||
      (await app.exists({ text: 'VIM · NORMAL', exact: false })),
    'Vim mode is on',
  );

  await app.click({ text: 'pierwszy', exact: true });
  await hasFocus('pierwszy');
  await app.key('Escape');
  const typed = [];
  for (const task of ['TODO zażółć', '[ ] gęślą', 'DONE jaźń']) {
    const note = () => `- pierwszy\n${typed.map((text) => `- ${text}\n`).join('')}- ostatni\n`;
    await app.key('o');
    await app.type(task);
    await until(async () => (await app.state()).focusedItem?.text === task, `${task}: typed`);
    typed.push(task);
    await app.key('Escape');
    await fileBecomes(note(), `${task}: saved with Esc`);
    // The next key, still in the block; then typed on.
    await app.key('h');
    await fileBecomes(note(), `${task}: a key that writes nothing`);
    await app.key('Shift+A');
    await app.type(' żółw');
    await app.key('Escape');
    typed[typed.length - 1] = `${task} żółw`;
    await fileBecomes(note(), `${task}: typed on`);
  }
  // Up through the tasks to the first block, and out of the outline.
  for (let row = 0; row < typed.length; row += 1) await app.key('k');
  await hasFocus('pierwszy');
  await fileBecomes(
    `- pierwszy\n${typed.map((text) => `- ${text}\n`).join('')}- ostatni\n`,
    'nothing is written by moving away',
  );
  await app.assertNoJsErrors();
});
