// scripts/app-control.sh, the script agents start the app aside with (the app-control skill):
// it brings the app up at the size asked for, runs brulion-cli against it, takes its picture and
// leaves nothing behind. Linux and macOS with a built brulion-cli; a picture on Linux.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { appBinary, canScreenshot, usesPort } from './lib/app.mjs';
import { readPng } from './lib/png.mjs';

const root = path.resolve(fileURLToPath(new URL('.', import.meta.url)), '../..');
const script = path.join(root, 'scripts', 'app-control.sh');
const cli = process.env.BRULION_CLI ?? '';
const skip =
  (usesPort && 'the script drives the app through its socket') ||
  (!cli && 'no brulion-cli (BRULION_CLI, or scripts/desktop-test.sh --cli)');
const name = `t${process.pid}`;

function run(...args) {
  const done = spawnSync('bash', [script, ...args], { encoding: 'utf8', timeout: 180_000 });
  return { status: done.status, out: `${done.stdout}${done.stderr}` };
}

after(() => {
  if (!skip) {
    run('down', '--name', name);
  }
});

test('an instance comes up at a phone\'s size, is driven, pictured and removed', { skip }, () => {
  const up = run('up', '--name', name, '--size', '412x915', '--app', appBinary(), '--cli', cli);
  assert.equal(up.status, 0, up.out);
  const notebook = up.out.match(/notebook:\s+(.+)/)?.[1]?.trim();
  assert.ok(notebook && fs.existsSync(path.join(notebook, 'journals')), up.out);
  // A second `up` of the same name is refused, not started over the first.
  const again = run('up', '--name', name, '--app', appBinary(), '--cli', cli);
  assert.equal(again.status, 2, again.out);
  assert.match(again.out, /runs already/);

  const state = run('cli', '--name', name, 'app', 'state');
  assert.equal(state.status, 0, state.out);
  const shown = JSON.parse(state.out).result;
  assert.equal(shown.language, 'pl');
  assert.deepEqual(shown.openPopups, []);
  assert.ok(Math.abs(shown.window.width - 412) <= 2, JSON.stringify(shown.window));
  assert.equal(path.resolve(shown.vault.path), path.resolve(notebook));

  // A note written into the notebook's folder can be opened and read in the app (the phone's
  // layout has no page tree on screen, so the page is opened by its name once the app knows it).
  fs.writeFileSync(path.join(notebook, 'Od agenta.md'), '- Zażółć gęślą jaźń\n');
  let opened;
  for (let attempt = 0; attempt < 40; attempt += 1) {
    opened = run('cli', '--name', name, 'app', 'open', 'Od agenta');
    if (opened.status === 0) {
      break;
    }
    spawnSync('sleep', ['0.5']);
  }
  assert.equal(opened.status, 0, opened.out);
  const seen = run('cli', '--name', name, 'app', 'wait', '--text', 'Zażółć gęślą jaźń', '--exact');
  assert.equal(seen.status, 0, seen.out);

  if (canScreenshot) {
    const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-ctl-'));
    try {
      const shot = run('shot', '--name', name, path.join(folder, 'okno.png'));
      assert.equal(shot.status, 0, shot.out);
      const picture = readPng(fs.readFileSync(path.join(folder, 'okno.png')));
      assert.deepEqual([picture.width, picture.height], [412, 915]);
      assert.ok(picture.colors > 8);
    } finally {
      fs.rmSync(folder, { recursive: true, force: true });
    }
  }

  const down = run('down', '--name', name);
  assert.equal(down.status, 0, down.out);
  assert.equal(fs.existsSync(path.dirname(path.dirname(notebook))), false, 'the instance folder is gone');
  const status = run('status', '--name', name);
  assert.equal(status.status, 1, status.out);
});
