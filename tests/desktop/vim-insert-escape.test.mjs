// Vim mode in the block editor: what is typed in insert mode is kept when `Esc` returns to normal
// mode. `Esc` used to hand the block back to the text it had before the insert (the outliner's
// Vim handler re-synced the draft from the store without saving the typing first), so the typing
// was lost from the screen and never reached the file.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const ORIGINAL = '- pierwszy blok\n- drugi blok\n- trzeci blok\n';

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

test('Esc from Vim insert mode keeps (and saves) the Polish text typed after `A` and after `i`', async () => {
  const app = await session.app();
  const file = await app.writeNote('Vim wstawianie.md', ORIGINAL);
  await app.control.call('open', { ref: 'Vim wstawianie' });
  await app.waitFor({ route: { view: 'page', path: 'Vim wstawianie.md' } });

  // Turn Vim mode on (the status bar's "VIM" button), then enter the second block.
  await app.click({ objectName: 'statusbar-vim-btn' });
  await until(
    async () => (await app.find({ objectName: 'statusbar-vim-btn' }))[0]?.pressed === true ||
      (await app.exists({ text: 'VIM · NORMAL', exact: false })),
    'Vim mode is on',
  );
  await app.openBlock({ text: 'drugi blok', exact: true });

  // `A` appends at the end of the line; the text typed there survives Esc and is in the file.
  await app.key('Shift+A');
  await app.type(' ŻÓŁW ąćęłńóśźż');
  assert.equal(await editedText(app), 'drugi blok ŻÓŁW ąćęłńóśźż');
  await app.key('Escape');
  await app.idle();
  assert.equal(await editedText(app), 'drugi blok ŻÓŁW ąćęłńóśźż', 'the block keeps the typing');
  await fileBecomes(
    file,
    '- pierwszy blok\n- drugi blok ŻÓŁW ąćęłńóśźż\n- trzeci blok\n',
    'the typing is saved on Esc',
  );

  // `i` inserts before the caret (still in normal mode after Esc): same.
  await app.key('0');
  await app.key('i');
  await app.type('Zażółć ');
  await app.key('Escape');
  await app.idle();
  assert.equal(await editedText(app), 'Zażółć drugi blok ŻÓŁW ąćęłńóśźż');
  await fileBecomes(
    file,
    '- pierwszy blok\n- Zażółć drugi blok ŻÓŁW ąćęłńóśźż\n- trzeci blok\n',
    'the second insert is saved on Esc',
  );
});
