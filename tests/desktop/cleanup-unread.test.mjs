// SPDX-License-Identifier: MIT
//
// The clean-up beside a board it cannot read. A board that a sync had written only half of, or left
// conflict marks in, gave the scan no links: the pictures only that board shows were offered for
// the trash without a word. Here another program (this test) damages and mends the board's file.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const PICTURE = 'assets/tło żółwia.png';
const ORPHAN = 'assets/sierota ćma.png';
const BOARD = 'Plany ogrodu.canvas';
const card = `{"id":"a","type":"file","file":"${PICTURE}","x":0,"y":0,"width":250,"height":100}`;
const board = `{\n\t"nodes":[\n\t\t${card}\n\t],\n\t"edges":[]\n}`;
const conflict = board.replace(`\t\t${card}`, `<<<<<<< HEAD\n\t\t${card}\n=======\n>>>>>>> telefon`);

const row = (file) => ({ text: path.posix.basename(file), exact: true });

async function scan(app) {
  await app.click({ objectName: 'cleanup-scan-btn' });
  await app.idle();
}

test('what a damaged board shows is not offered, and the view names the board', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const write = (name, bytes) => {
    fs.mkdirSync(path.dirname(path.join(vault, name)), { recursive: true });
    fs.writeFileSync(path.join(vault, name), bytes);
  };
  write(PICTURE, 'a');
  write(ORPHAN, 'b');
  write(BOARD, conflict);
  await app.click({ objectName: 'statusbar-maintenance-btn' });
  await app.click({ text: 'Porządki', exact: true });
  await app.waitFor({ objectName: 'cleanup-scan-btn' });
  await scan(app);
  await app.waitFor(row(ORPHAN));
  await app.waitFor({ text: BOARD });
  assert.equal(await app.exists(row(PICTURE)), false);

  // Half of the file: what is left of its text still counts, the rest is told with the list, and
  // asked about before a move.
  write(BOARD, board.slice(0, board.indexOf('.png') + 5));
  await scan(app);
  await app.waitFor({ text: 'Brakuje jego części' });
  await app.waitFor(row(ORPHAN));
  assert.equal(await app.exists(row(PICTURE)), false);
  await app.click(row(ORPHAN));
  await app.click({ objectName: 'cleanup-trash-selected-btn' });
  await app.waitFor({ objectName: 'cleanup-trash-confirm-btn' });
  await app.click({ text: 'Anuluj', type: 'button' });
  await app.click(row(ORPHAN)); // (not chosen any more)
  assert.ok(fs.existsSync(path.join(vault, ORPHAN)));

  // The whole board: nothing left to say, and the orphan is offered again.
  write(BOARD, board);
  await scan(app);
  await app.waitFor(row(ORPHAN));
  assert.equal(await app.exists({ text: BOARD }), false);
  assert.equal(await app.exists(row(PICTURE)), false);

  // Chosen, and then used by a page from elsewhere: it stays, and the app says so.
  await app.click(row(ORPHAN));
  write('Ćma.md', `- ![[${ORPHAN}]]\n`);
  await app.click({ objectName: 'cleanup-trash-selected-btn' });
  await app.waitFor({ text: '1 plik zostaje: coś może go używać' });
  assert.ok(fs.existsSync(path.join(vault, ORPHAN)));

  fs.rmSync(path.join(vault, 'Ćma.md'));
  await scan(app);
  await app.waitFor(row(ORPHAN));
  await app.click(row(ORPHAN));
  await app.click({ objectName: 'cleanup-trash-selected-btn' });
  await until(() => !fs.existsSync(path.join(vault, ORPHAN)), 'the orphan is in the trash');
  assert.ok(fs.existsSync(path.join(vault, PICTURE)));
});
