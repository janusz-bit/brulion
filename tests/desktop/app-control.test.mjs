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
import { diffSets, readLabel } from './lib/scenes.mjs';

const root = path.resolve(fileURLToPath(new URL('.', import.meta.url)), '../..');
const script = path.join(root, 'scripts', 'app-control.sh');
const cli = process.env.BRULION_CLI ?? '';
const skip =
  (usesPort && 'the script drives the app through its socket') ||
  (!cli && 'no brulion-cli (BRULION_CLI, or scripts/desktop-test.sh --cli)');
const name = `t${process.pid}`;

function run(...args) {
  const done = spawnSync('bash', [script, ...args], { encoding: 'utf8', timeout: 600_000 });
  return { status: done.status, out: `${done.stdout}${done.stderr}` };
}

after(() => {
  if (!skip) {
    run('down', '--name', name);
    for (const size of ['1200x800', '412x915']) {
      run('down', '--name', `sc-${size}`);
    }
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

// `scenes`: the same scenes in both themes at the desktop and the phone size, one instance per size,
// a label beside each picture, and `diff` pairing two sets by name (docs/TAURI.md "Scenes, labelled
// pictures and a pull request's build"). The pictures are the app's own, so Linux only.
test(
  'scenes take every picture in both themes at both sizes, labelled, and leave no instance behind',
  { skip: skip || (!canScreenshot && 'pictures are taken on Linux only for now') },
  () => {
    const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-sceny-żółw-'));
    try {
      const list = path.join(folder, 'sceny.json');
      fs.writeFileSync(
        list,
        JSON.stringify({
          schema: 1,
          sizes: ['1200x800', '412x915'],
          lang: 'pl',
          scenes: [
            { name: 'dziennik', steps: [['app', 'navigate', 'journal'], ['app', 'wait', '--route', 'journal']] },
            { name: 'zadania', steps: [['app', 'navigate', 'tasks'], ['app', 'wait', '--route', 'tasks']] },
          ],
        }),
      );
      const out = path.join(folder, 'wynik');
      const done = run('scenes', list, '--out', out, '--app', appBinary(), '--cli', cli);
      assert.equal(done.status, 0, done.out);
      const keys = [];
      for (const size of ['1200x800', '412x915']) {
        for (const scene of ['dziennik', 'zadania']) {
          for (const theme of ['dark', 'light']) {
            keys.push(`${scene}--${theme}--${size}`);
          }
        }
      }
      assert.deepEqual(
        fs.readdirSync(out).filter((file) => file.endsWith('.png')).sort(),
        keys.map((key) => `${key}.png`).sort(),
      );
      for (const key of keys) {
        const file = path.join(out, `${key}.png`);
        const [, theme, size] = key.split('--');
        const picture = readPng(fs.readFileSync(file));
        assert.equal(`${picture.width}x${picture.height}`, size, key);
        assert.ok(picture.colors > 8, `${key} is not blank`);
        const label = readLabel(file);
        assert.equal(label.source, 'real-app');
        assert.equal(label.theme, theme);
        assert.equal(label.size.pixels, size);
        assert.equal(label.lang, 'pl');
      }
      assert.equal(JSON.parse(fs.readFileSync(path.join(out, 'manifest.json'), 'utf8')).keys.length, 8);
      // Both themes were really on screen: for every scene and size dark and light differ.
      for (const size of ['1200x800', '412x915']) {
        for (const scene of ['dziennik', 'zadania']) {
          const dark = fs.readFileSync(path.join(out, `${scene}--dark--${size}.png`));
          const light = fs.readFileSync(path.join(out, `${scene}--light--${size}.png`));
          assert.ok(!dark.equals(light), `${scene} ${size}: dark and light are the same picture`);
        }
      }
      // A set compared with itself: every picture identical.
      const same = diffSets(out, out, { outDir: path.join(folder, 'diff') });
      assert.deepEqual(same.errors, []);
      assert.equal(same.counts.identical, 8);
      const compared = run('diff', out, out, '--out', path.join(folder, 'diff2'), '--fail-on-change');
      assert.equal(compared.status, 0, compared.out);
      for (const size of ['1200x800', '412x915']) {
        assert.equal(run('status', '--name', `sc-${size}`).status, 1, `instance sc-${size} is gone`);
      }
    } finally {
      fs.rmSync(folder, { recursive: true, force: true });
    }
  },
);

// `up` waits for the app's window by reading `app state`. That answer can be far bigger than a
// pipe's buffer (every element on screen): it must not be cut off and taken for a failure (under
// `pipefail`, `… | grep -q` stopped reading at the first match, brulion-cli died of SIGPIPE and a
// healthy instance was torn down as "did not come up"). Stand-ins for the app, brulion-cli, Xvfb
// and dbus-run-session; Linux only (setsid).
const stubSkip =
  (process.platform !== 'linux' && 'the stand-ins need Linux (setsid, Xvfb\'s -displayfd)') ||
  (spawnSync('sh', ['-c', 'command -v setsid'], { encoding: 'utf8' }).status !== 0 && 'no setsid');

test('up takes a state far bigger than a pipe\'s buffer for a window that answers', { skip: stubSkip }, () => {
  const folder = fs.mkdtempSync('/tmp/brl-ac-');
  const stubName = `s${process.pid}`;
  const bin = path.join(folder, 'bin');
  fs.mkdirSync(bin);
  const stub = (file, body) => fs.writeFileSync(path.join(bin, file), `#!/usr/bin/env bash\n${body}\n`, { mode: 0o755 });
  stub('Xvfb', 'echo 97 >&3\nexec sleep 300');
  stub('dbus-run-session', '[[ $1 == -- ]] && shift\nexec "$@"');
  stub('brulion', 'exec sleep 300');
  // 200 KiB of JSON printed as brulion-cli prints it (a line per value), "window" near its start.
  stub(
    'brulion-cli',
    [
      '[[ $1 == app && $2 == state ]] || exit 1',
      'printf \'{\\n  "result": {\\n    "window": { "width": 412, "height": 915 },\\n    "language": "pl",\\n    "elements": [\\n\'',
      'for i in $(seq 5000); do printf \'      "Zażółć gęślą jaźń — ąćęłńóśźż %d",\\n\' "$i"; done',
      'printf \'      "koniec"\\n    ]\\n  }\\n}\\n\'',
    ].join('\n'),
  );
  const cliStub = path.join(bin, 'brulion-cli');
  const env = { ...process.env, PATH: `${bin}:${process.env.PATH}`, XDG_RUNTIME_DIR: folder };
  const go = (...args) => {
    const done = spawnSync('bash', [script, ...args, '--name', stubName, '--cli', cliStub], { encoding: 'utf8', env, timeout: 120_000 });
    return { status: done.status, out: `${done.stdout}${done.stderr}` };
  };
  try {
    const big = spawnSync(cliStub, ['app', 'state'], { encoding: 'utf8', maxBuffer: 1 << 24 });
    assert.ok(Buffer.byteLength(big.stdout) >= 200 * 1024, `${Buffer.byteLength(big.stdout)} bytes`);
    assert.ok(big.stdout.indexOf('"window"') < 64);
    const up = go('up', '--size', '412x915', '--no-setup', '--app', path.join(bin, 'brulion'));
    assert.equal(up.status, 0, up.out);
    assert.match(up.out, /Brulion runs \(instance s\d+, window 412x915\)/);
    const status = go('status');
    assert.equal(status.status, 0, status.out);
  } finally {
    go('down');
    fs.rmSync(folder, { recursive: true, force: true });
  }
});
