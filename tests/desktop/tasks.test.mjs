// Tasks as a user ticks them: a `- [ ]` block is a checkbox in the journal and a row of the Tasks
// view; ticking it writes the done mark (docs/SYNTAX.md §5: `[x]` and `✅ <today>`) into that
// line and nothing else — a file with CRLF line endings stays CRLF —, unticking takes it back.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const ORIGINAL = '# Zakupy\r\n\r\n- [ ] Kupić żółty ser\r\n- zwykły blok: gęś\r\n  - dziecko z tabulacją\tźdźbło\r\n';

/** The file with the task done today, every other byte as it was. */
const done = (today) => ORIGINAL.replace('- [ ] Kupić żółty ser\r\n', `- [x] Kupić żółty ser ✅ ${today}\r\n`);

/** The task's checkbox in what `within` holds (the window when not given); its name is the
 * task's text, with the done date once it has one. */
async function checkbox(app, within) {
  const [box] = await app.find({ type: 'checkbox', text: 'Kupić żółty ser', within });
  return box;
}

async function fileBecomes(file, expected, what) {
  try {
    await until(() => fs.readFileSync(file, 'utf8') === expected, what);
  } finally {
    assert.equal(fs.readFileSync(file, 'utf8'), expected, what);
  }
}

test('a task ticked in the journal writes the done mark and nothing else, CRLF kept', async () => {
  const app = await session.app();
  const today = await app.today();
  // Today's journal as another program (an editor on Windows) wrote it.
  const file = await app.writeNote(`journals/${today}.md`, ORIGINAL);
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
  await app.waitFor({ text: 'Kupić żółty ser', exact: true }, 20_000);
  assert.equal((await checkbox(app)).checked, false);

  await app.click({ handle: (await checkbox(app)).handle });
  await fileBecomes(file, done(today), 'the done mark reaches the file');
  await until(async () => (await checkbox(app))?.checked === true, 'the box shows it ticked');

  // Unticked, the file is what it was, byte for byte.
  await app.click({ handle: (await checkbox(app)).handle });
  await fileBecomes(file, ORIGINAL, 'the file is as it was');
  await until(async () => (await checkbox(app))?.checked === false, 'the box shows it open');
});

test('the Tasks view lists the open task; ticked there, the file gets the same mark', async () => {
  const app = await session.app();
  const today = await app.today();
  const file = path.join(await app.vault(), 'journals', `${today}.md`);
  assert.equal(fs.readFileSync(file, 'utf8'), ORIGINAL);
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ route: 'tasks' });
  await app.waitFor({ text: 'Kupić żółty ser', exact: true });
  const view = await app.handleOf('tasks-view');
  assert.equal((await checkbox(app, view)).checked, false);

  await app.click({ handle: (await checkbox(app, view)).handle });
  await fileBecomes(file, done(today), 'the done mark reaches the file');
  // Done, it leaves the open tasks.
  await app.waitFor({ text: 'Kupić żółty ser', exact: true, gone: true });

  // Among the finished ones it is ticked; unticked there it is open again, the file as it was.
  await app.click({ text: 'Ukończone', type: 'button' });
  await until(async () => (await checkbox(app, await app.handleOf('tasks-view')))?.checked === true, 'the done task is listed');
  await app.click({ handle: (await checkbox(app, await app.handleOf('tasks-view'))).handle });
  await fileBecomes(file, ORIGINAL, 'the file is as it was');
});
