// The Code terminal (the Agents view's terminal dock) gets the keys of one fast burst — a
// command typed by one `app type`, as the UX benchmark types it — in the order they were pressed.
// Each key used to be an invoke of its own that nothing waited for, and `code_pty_input` was an
// `async` command: invokes that reached a busy app together ran at once on the async runtime's
// threads and overtook one another — "git status" reached the shell as "igt status". The command,
// with Polish letters and punctuation, must reach the shell exactly: in the file it writes and on
// the terminal's screen.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';

const skip =
  process.platform === 'win32' && 'the terminal runs cmd.exe through pipes on Windows: another command line';

// A POSIX shell of known behaviour and a UTF-8 locale, whatever the machine running the tests has.
const utf8 = process.platform === 'darwin' ? 'en_US.UTF-8' : 'C.UTF-8';
const env = { SHELL: '/bin/sh', LANG: utf8, LC_ALL: utf8 };
const session = skip ? null : useApp({ after, afterEach }, { setup: true, env });

const written = 'Zażółć gęślą jaźń: 1+2=3, ok?!';
/** The command of round `n`, typed in one burst: it prints `written` and keeps it in a file. */
const command = (n) => `printf '%s\\n' '${written}' | tee typed-${n}.txt`;
// (A race shows in some bursts, not in each: several rounds.)
const ROUNDS = 4;

/**
 * Runs `work` while the app's own process (its window's thread and the async runtime; the page
 * types on in the web process) is stopped for `stopMs` again and again: the keys typed meanwhile
 * reach it together, as on a busy machine — the moment the unordered invokes overtook one another.
 */
async function withStalls(pid, work, { stopMs = 120, runMs = 40 } = {}) {
  let done = false;
  const stalls = (async () => {
    while (!done) {
      process.kill(pid, 'SIGSTOP');
      await sleep(stopMs);
      process.kill(pid, 'SIGCONT');
      await sleep(runMs);
    }
  })();
  try {
    return await work();
  } finally {
    done = true;
    await stalls;
    process.kill(pid, 'SIGCONT');
  }
}

/** The profile's `shell-state.json` (under its home on Linux and macOS). */
function shellStateFile(home) {
  const found = fs
    .readdirSync(home, { recursive: true })
    .map((entry) => String(entry))
    .find((entry) => path.basename(entry) === 'shell-state.json');
  assert.ok(found, `no shell-state.json under ${home}`);
  return path.join(home, found);
}

let prepared = null;
/** The app restarted with one Code project, "kolejność" (an empty folder): `{ app, root }`. */
function projectApp() {
  prepared ??= (async () => {
    await session.app();
    const home = session.profile().home;
    const root = path.join(home, 'kolejność');
    fs.mkdirSync(root, { recursive: true });
    const app = await session.restart();
    // (Written while the app is down: it reads its projects at its start.)
    await app.stop();
    const file = shellStateFile(home);
    const state = JSON.parse(fs.readFileSync(file, 'utf8'));
    state.codeProjects = [{ id: 'kolejnosc', name: 'kolejność', rootPath: root, addedAt: '2026-12-15 09:00' }];
    fs.writeFileSync(file, `${JSON.stringify(state, null, 2)}\n`);
    return { app: await session.restart(), root };
  })();
  return prepared;
}

test('commands typed in one burst reach the terminal in the order they were typed', { skip }, async () => {
  assert.ok([...command(1)].length >= 40, `the command is ${[...command(1)].length} characters`);
  const { app, root } = await projectApp();

  await app.control.call('navigate', { route: 'agents' });
  await app.waitFor({ objectName: 'agents-toggle-terminal' }, 20_000);
  await app.click({ objectName: 'agents-toggle-terminal' });
  await app.waitFor({ objectName: 'code-terminal-output' }, 20_000);
  // The login shell has started (the machine's profile may print a greeting) once the screen
  // stops changing.
  await app.idle(30_000);
  if ((await app.state()).focusedItem?.objectName !== 'code-terminal-output') {
    await app.click({ objectName: 'code-terminal-output' });
  }
  assert.equal((await app.state()).focusedItem?.objectName, 'code-terminal-output');
  // A full history: each key's echo then sends the page a large screen, and the app is as busy as
  // in a long session.
  await app.type('seq 1 6000\n');
  await app.idle(60_000);

  const got = [];
  for (let n = 1; n <= ROUNDS; n += 1) {
    const typed = await withStalls(app.child.pid, () => app.type(command(n)));
    assert.equal(typed.keys, [...command(n)].length);
    await app.key('Return');
    // The shell ran exactly what was typed (or something else, which writes no such file).
    const file = path.join(root, `typed-${n}.txt`);
    const read = () => (fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : null);
    await until(() => read() === `${written}\n`, `typed-${n}.txt`, 10_000).catch(() => {});
    got.push(read());
    await app.idle(30_000);
  }
  const lines = await app.find({ text: 'typed-', within: await app.handleOf('code-terminal-output') });
  assert.deepEqual(
    got,
    Array.from({ length: ROUNDS }, () => `${written}\n`),
    `the terminal shows ${JSON.stringify(lines.map((l) => l.text))}`,
  );
  // … and printed it on the screen, letter for letter. (Read from what it printed, not the
  // command's own line: with the prompt before it, that may wrap.)
  await until(
    async () => (await app.find({ text: written, within: await app.handleOf('code-terminal-output') })).length > 0,
    `the terminal shows "${written}"`,
  );
});
