// `brulion-cli app …` against the real app: the command line an AI agent or a script drives the
// window with finds the app by itself, passes its answers on and turns its errors into exit codes
// (docs/CLI.md "Remote control"). Needs a built brulion-cli (BRULION_CLI) and the app's socket
// (Unix domain socket on Linux/macOS; Windows named pipe `\\.\pipe\brulion-<hash>-control`).
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { canScreenshot, until, useApp } from './lib/app.mjs';
import { readPng } from './lib/png.mjs';

const cli = process.env.BRULION_CLI ?? '';
const skip =
  (process.env.BRULION_E2E_TRANSPORT === 'tcp' &&
    'the command line speaks to the socket/pipe, not to the test port') ||
  (!cli && 'no brulion-cli (BRULION_CLI, or scripts/desktop-test.sh --cli)');

const session = skip ? null : useApp({ after, afterEach }, { setup: true });

/** Runs brulion-cli in the app's profile: its exit status and what it printed, parsed. */
function run(...args) {
  const done = spawnSync(cli, args, { env: session.profile().environment(), encoding: 'utf8' });
  let answer = null;
  try {
    answer = JSON.parse(done.stdout);
  } catch {
    // Not JSON: the test shows the raw output below.
  }
  return { status: done.status, answer, stdout: done.stdout, stderr: done.stderr };
}

test('the command line finds the running app and reads what it shows', { skip }, async () => {
  const app = await session.app();
  const state = run('app', 'state');
  assert.equal(state.status, 0, state.stdout + state.stderr);
  assert.equal(state.answer.ok, true);
  assert.equal(state.answer.result.currentRoute.view, 'journal');
  assert.equal(state.answer.result.vault.path, await app.vault());

  const found = run('app', 'find', 'Dodaj blok');
  assert.equal(found.status, 0, found.stdout + found.stderr);
  assert.deepEqual(
    found.answer.result.items.map((item) => item.objectName),
    ['outliner-append-trigger'],
  );
});

test('click, type and key through the command line write a note', { skip }, async () => {
  const app = await session.app();
  assert.equal(run('app', 'click', '--object-name', 'outliner-append-trigger').status, 0);
  const typed = run('app', 'type', 'Z wiersza poleceń: zażółć gęślą jaźń');
  assert.equal(typed.status, 0, typed.stdout + typed.stderr);
  assert.equal(typed.answer.result.focusedItem.text, 'Z wiersza poleceń: zażółć gęślą jaźń');
  assert.equal(run('app', 'key', 'Return, Escape').status, 0);
  assert.equal(run('app', 'wait', '--idle').status, 0);
  const journal = await app.journalFile();
  await until(
    async () => (await app.read(journal)).includes('- Z wiersza poleceń: zażółć gęślą jaźń'),
    'the line typed through the command line is in the journal file',
  );
});

test('the app\'s errors become exit codes, and --read-only touches nothing', { skip }, async () => {
  const app = await session.app();
  const missing = run('app', 'click', 'Nie ma takiego napisu');
  assert.equal(missing.status, 3, missing.stdout);
  assert.equal(missing.answer.error.code, 'not_found');

  const late = run('app', 'wait', '--text', 'Nigdy się nie pojawi', '--timeout', '300');
  assert.equal(late.status, 3, late.stdout);
  assert.equal(late.answer.error.code, 'timeout');

  const stale = run('app', 'click', 'h99999999');
  assert.equal(stale.status, 3, stale.stdout);

  const refused = run('--read-only', 'app', 'click', '--object-name', 'outliner-append-trigger');
  assert.equal(refused.status, 7, refused.stdout);
  assert.equal(await app.exists({ objectName: 'outliner-append-input' }), false);
});

test('a screenshot through the command line is a PNG of the window', { skip: skip || (!canScreenshot && 'Linux only for now') }, async () => {
  await session.app();
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-cli-'));
  try {
    const file = path.join(folder, 'okno.png');
    const shot = run('app', 'screenshot', file);
    assert.equal(shot.status, 0, shot.stdout + shot.stderr);
    assert.equal(shot.answer.result.path, file);
    const picture = readPng(fs.readFileSync(file));
    assert.equal(picture.width, shot.answer.result.width);
    assert.ok(picture.colors > 8);
  } finally {
    fs.rmSync(folder, { recursive: true, force: true });
  }
});

test('without the app the command line says so', { skip }, async () => {
  await (await session.app()).stop();
  const state = run('app', 'state');
  assert.equal(state.status, 5, state.stdout);
  assert.equal(state.answer.error.code, 'app_not_running');
});
