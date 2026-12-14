// The editor's input rules (`->` → `→`, `--` → `—`, `...` → `…`) while a whole text is typed in
// one go, as `brulion-cli app type` and a fast typist do. The rule is asked of the backend, and
// its answer comes after the next characters were typed: it used to be thrown away then, so
// `a -> b` kept its `->` unless the typing paused right after the `>`.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { after, afterEach, test } from 'node:test';
import { until, useApp, usesPort } from './lib/app.mjs';

const cli = process.env.BRULION_CLI ?? '';
const skipCli =
  (usesPort && 'the command line speaks to the socket, not to the test port') ||
  (!cli && 'no brulion-cli (BRULION_CLI, or scripts/desktop-test.sh --cli)');

const session = useApp({ after, afterEach }, { setup: true });

async function editedText(app) {
  return (await app.state()).focusedItem?.text;
}

/** The block being edited reads `expected` (the rule's answer may come a moment after the keys). */
async function blockBecomes(app, expected) {
  try {
    await until(async () => (await editedText(app)) === expected, `the block reads ${JSON.stringify(expected)}`);
  } finally {
    assert.equal(await editedText(app), expected);
  }
}

const NOTE_FILE = 'Reguły pisania.md';
const NOTE = '- strzałka:\n- pauza:\n- wielokropek:\n- razem:\n- kod:\n- z wiersza poleceń:\n';
let written = false;

/**
 * The caret at the end of the note's block that reads `label` — a block's own editor: the
 * outliner's "add a block" row is another field. Also after a test that failed inside a block.
 */
async function editBlock(app, label) {
  if ((await app.state()).focusedItem) {
    await app.key('Escape');
    await app.idle();
  }
  if (!written) {
    await app.writeNote(NOTE_FILE, NOTE);
    written = true;
  }
  await app.control.call('open', { ref: 'Reguły pisania' });
  await app.waitFor({ route: { view: 'page', path: NOTE_FILE } });
  await app.click({ text: label, exact: true });
  await app.key('End');
  assert.equal(await editedText(app), label);
}

async function fileHas(app, line) {
  try {
    await until(
      async () => (await app.read(NOTE_FILE)).includes(`${line}\n`),
      `the note's file has ${JSON.stringify(line)}`,
    );
  } catch (err) {
    assert.fail(`${err.message}; it holds ${JSON.stringify(await app.read(NOTE_FILE))}`);
  }
}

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

test('`a -> b`, `--` and `...` typed in one go are replaced, each in its place', async () => {
  const app = await session.app();

  await editBlock(app, 'strzałka:');
  await app.type(' a -> b');
  await blockBecomes(app, 'strzałka: a → b');
  // The caret stayed at the end of what was typed, not after the arrow.
  await app.type(' i dalej');
  await blockBecomes(app, 'strzałka: a → b i dalej');

  await editBlock(app, 'pauza:');
  await app.type(' zażółć -- gęślą jaźń');
  await blockBecomes(app, 'pauza: zażółć — gęślą jaźń');

  await editBlock(app, 'wielokropek:');
  await app.type(' źdźbło... i tak dalej');
  await blockBecomes(app, 'wielokropek: źdźbło… i tak dalej');

  // All of them in one text: each answer comes after the next matches were typed.
  await editBlock(app, 'razem:');
  await app.type(' żółw -> gęś -- łoś ... ćma => koniec');
  await blockBecomes(app, 'razem: żółw → gęś — łoś … ćma ⇒ koniec');

  await app.key('Escape');
  await app.idle();
  await fileHas(app, '- strzałka: a → b i dalej');
  await fileHas(app, '- pauza: zażółć — gęślą jaźń');
  await fileHas(app, '- wielokropek: źdźbło… i tak dalej');
  await fileHas(app, '- razem: żółw → gęś — łoś … ćma ⇒ koniec');
  assert.deepEqual((await app.state()).lastToasts, []);
});

test('a rule inside inline code stays as typed, the one after it is replaced', async () => {
  const app = await session.app();
  await editBlock(app, 'kod:');
  // The editor closes the backtick by itself and steps over it when it is typed.
  await app.type(' `a -> b` i tekst c -> d');
  await blockBecomes(app, 'kod: `a -> b` i tekst c → d');
  await app.key('Escape');
  await app.idle();
  await fileHas(app, '- kod: `a -> b` i tekst c → d');
});

test('`brulion-cli app type "a -> b"` writes the arrow', { skip: skipCli }, async () => {
  const app = await session.app();
  await editBlock(app, 'z wiersza poleceń:');
  const typed = run('app', 'type', ' a -> b, c -- d, e...');
  assert.equal(typed.status, 0, typed.stdout + typed.stderr);
  await blockBecomes(app, 'z wiersza poleceń: a → b, c — d, e…');
  assert.equal(run('app', 'key', 'Escape').status, 0);
  assert.equal(run('app', 'wait', '--idle').status, 0);
  await fileHas(app, '- z wiersza poleceń: a → b, c — d, e…');
});
