// A page's file rewritten by another program (an editor, Syncthing) while a table cell, a property
// or the title of the page has the focus. A field nothing was typed into writes nothing when it is
// left; a typed cell goes to its own row, wherever that is by then, and when the very cell was
// changed, both stay (docs/TAURI.md "What is typed is never dropped").
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const table = (...rows) => ['- | Rzecz | Ile |', '  | --- | --- |', ...rows.map((r) => `  | ${r} |`), ''].join('\n');
const BEFORE = table('Kawa | 12', 'Żółty ser | 5');

/** The rows of the note's table, without the padding the app writes. */
const rowsOf = (file) =>
  fs
    .readFileSync(file, 'utf8')
    .split('\n')
    .filter((line) => line.includes('|') && !line.includes('--'))
    .slice(1)
    .map((line) => line.replace(/^[-\s]*\|\s*|\s*\|\s*$/g, '').split(/\s*\|\s*/).join(' | '));

async function openNote(app, name, text) {
  const file = await app.writeNote(`${name}.md`, text);
  await app.control.call('open', { ref: name });
  await app.waitFor({ route: { view: 'page', path: `${name}.md` } });
  return file;
}

/** Opens the cell's field, as a click does, and waits until it has the focus. */
async function openCell(app, name) {
  await app.waitFor({ objectName: name });
  await app.click({ objectName: name });
  await until(
    async () => (await app.state()).focusedItem?.objectName === 'itable-cell-input',
    'the cell is being edited',
  );
}

test('a cell that is only focused leaves the change of another program alone', async () => {
  const app = await session.app();
  const file = await openNote(app, 'Fokus', BEFORE);
  await openCell(app, 'itable-cell-0-1');

  const outside = table('Kawa | 20', 'Żółty ser | 5', 'Źdźbło | 1');
  fs.writeFileSync(file, outside);
  await app.waitFor({ objectName: 'itable-cell-2-0' }, 20_000);
  await app.key('Tab');
  await app.key('Escape');
  await app.idle();
  assert.equal(fs.readFileSync(file, 'utf8'), outside);
});

test('a typed cell goes to its own row when a row came above it', async () => {
  const app = await session.app();
  const file = await openNote(app, 'Wiersz', BEFORE);
  await openCell(app, 'itable-cell-0-1');
  await app.key('End');
  await app.type('5');

  fs.writeFileSync(file, table('Źdźbło | 1', 'Kawa | 12', 'Żółty ser | 5'));
  await app.waitFor({ objectName: 'itable-cell-2-0' }, 20_000);
  await app.key('Return');
  await until(() => fs.readFileSync(file, 'utf8').includes('125'), 'the typed cell reaches the file');
  assert.deepEqual(rowsOf(file), ['Źdźbło | 1', 'Kawa | 125', 'Żółty ser | 5']);
});

test('the very cell typed into changed on disk: both rows are kept, and it is said', async () => {
  const app = await session.app();
  const file = await openNote(app, 'Sporna komórka', BEFORE);
  await openCell(app, 'itable-cell-0-1');
  await app.key('End');
  await app.type('5');

  fs.writeFileSync(file, table('Kawa | 20', 'Żółty ser | 5', 'Źdźbło | 1'));
  await app.waitFor({ objectName: 'itable-cell-2-0' }, 20_000);
  await app.key('Return');
  await until(() => fs.readFileSync(file, 'utf8').includes('125'), 'the typed cell reaches the file');
  assert.deepEqual(rowsOf(file), ['Kawa | 20', 'Kawa | 125', 'Żółty ser | 5', 'Źdźbło | 1']);
  await until(
    async () => (await app.state()).lastToasts.some((toast) => toast.text.includes('w osobnym wierszu')),
    'the toast about the kept row',
  );
});

test('a property and the title that are only focused write nothing over a change', async () => {
  const app = await session.app();
  const note = (stan) => `---\nstan: ${stan}\n---\n- blok\n`;
  const file = await openNote(app, 'Pola', note('otwarte'));
  if (!(await app.exists({ objectName: 'typed-prop-row-stan' }))) {
    await app.click({ objectName: 'page-properties-toggle' });
  }
  await app.waitFor({ objectName: 'typed-prop-input-stan' });
  await app.click({ objectName: 'typed-prop-input-stan' });
  const outside = note('zamknięte — żółw');
  fs.writeFileSync(file, outside);
  await until(
    async () => (await app.state()).focusedItem?.text === 'zamknięte — żółw',
    'the open field follows the property',
    20_000,
  );
  await app.key('Return');
  await app.idle();
  assert.equal(fs.readFileSync(file, 'utf8'), outside);

  // The title has the focus when another page is opened over it: neither page gets a new name.
  const other = await app.writeNote('Druga.md', '- druga\n');
  await app.key('F2');
  await until(async () => (await app.state()).focusedItem?.text === 'Pola', 'the title has the focus');
  await app.control.call('open', { ref: 'Druga' });
  await app.waitFor({ route: { view: 'page', path: 'Druga.md' } });
  await app.idle();
  assert.ok(fs.existsSync(file) && fs.existsSync(other));
});
