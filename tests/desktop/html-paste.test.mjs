// Rich-text paste in the real desktop app (WebKitGTK on Linux, WKWebView, WebView2): HTML on the
// clipboard becomes Markdown converted by the Rust shell (`editor.pasteHtml`), a web list becomes
// blocks without a doubled marker, a `javascript:` link keeps only its label, and a plain paste
// (Ctrl+Shift+V's) stays plain. Driven through the remote control's `paste`, which hands the
// focused editor a paste event as the clipboard would, and `brulion-cli app paste`.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { after, afterEach, test } from 'node:test';
import { until, useApp, usesPort } from './lib/app.mjs';

const cli = process.env.BRULION_CLI ?? '';
const skipCli =
  (usesPort && 'the command line speaks to the socket, not to the test port') ||
  (!cli && 'no brulion-cli (BRULION_CLI, or scripts/desktop-test.sh --cli)');

const session = useApp({ after, afterEach }, { setup: true });

const NOTE_FILE = 'Wklejanie.md';
const NOTE = '- Lista:\n- Link:\n- Zwykły:\n- Z wiersza poleceń:\n';
let written = false;

const LIST_HTML =
  '<meta charset="utf-8"><ul><li><a href="https://example.pl/ścieżka">Zażółć</a></li>' +
  '<li>gęślą <b>jaźń</b></li></ul>';
const LIST_TEXT = 'Zażółć\ngęślą jaźń';

async function editedText(app) {
  return (await app.state()).focusedItem?.text;
}

async function blockBecomes(app, expected) {
  try {
    await until(async () => (await editedText(app)) === expected, `the block reads ${JSON.stringify(expected)}`);
  } finally {
    assert.equal(await editedText(app), expected);
  }
}

/** The caret at the end of the note's block that reads `label`. */
async function editBlock(app, label) {
  if ((await app.state()).focusedItem) {
    await app.key('Escape');
    await app.idle();
  }
  if (!written) {
    await app.writeNote(NOTE_FILE, NOTE);
    written = true;
  }
  await app.control.call('open', { ref: 'Wklejanie' });
  await app.waitFor({ route: { view: 'page', path: NOTE_FILE } });
  await app.click({ text: label, exact: true });
  await app.key('End');
  assert.equal(await editedText(app), label);
}

async function fileHas(app, text) {
  try {
    await until(async () => (await app.read(NOTE_FILE)).includes(text), `the note's file has ${JSON.stringify(text)}`);
  } catch (err) {
    assert.fail(`${err.message}; it holds ${JSON.stringify(await app.read(NOTE_FILE))}`);
  }
}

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

test('a web list pasted into a new block becomes list items, not "- - a"', async () => {
  const app = await session.app();
  await editBlock(app, 'Lista:');
  await app.key('Return');
  await app.idle();
  const pasted = await app.control.call('paste', { html: LIST_HTML, text: LIST_TEXT });
  assert.equal(pasted.prevented, true, JSON.stringify(pasted));
  await fileHas(app, '- Lista:\n- [Zażółć](https://example.pl/ścieżka)\n- gęślą **jaźń**\n- Link:\n');
  // The caret is in the last pasted block.
  await blockBecomes(app, 'gęślą **jaźń**');
  assert.ok(!(await app.read(NOTE_FILE)).includes('- - '));
  assert.deepEqual((await app.state()).lastToasts, []);
});

test('a javascript: link keeps only its label; bold stays bold', async () => {
  const app = await session.app();
  await editBlock(app, 'Link:');
  await app.control.call('paste', {
    html: ' <a href="javascript:alert(1)">kliknij</a> <b>tutaj</b>',
    text: ' kliknij tutaj',
  });
  await blockBecomes(app, 'Link: kliknij **tutaj**');
  await app.key('Escape');
  await app.idle();
  await fileHas(app, '- Link: kliknij **tutaj**\n');
  assert.ok(!(await app.read(NOTE_FILE)).includes('javascript'));
});

test('a plain paste (Ctrl+Shift+V) is not converted', async () => {
  const app = await session.app();
  await editBlock(app, 'Zwykły:');
  const pasted = await app.control.call('paste', {
    html: ' <b>gruby</b> <i>pochyły</i>',
    text: ' gruby pochyły',
    plain: true,
  });
  assert.equal(pasted.prevented, false, JSON.stringify(pasted));
  assert.equal(pasted.inserted, true, JSON.stringify(pasted));
  await blockBecomes(app, 'Zwykły: gruby pochyły');
  await app.key('Escape');
  await app.idle();
  await fileHas(app, '- Zwykły: gruby pochyły\n');
});

test('`brulion-cli app paste --html … --text …` pastes converted Markdown', { skip: skipCli }, async () => {
  const app = await session.app();
  await editBlock(app, 'Z wiersza poleceń:');
  const pasted = run('app', 'paste', '--html', ' <i>źdźbło</i> <b>łąki</b>', '--text', ' źdźbło łąki');
  assert.equal(pasted.status, 0, pasted.stdout + pasted.stderr);
  assert.equal(pasted.answer?.result?.prevented, true, pasted.stdout);
  await blockBecomes(app, 'Z wiersza poleceń: *źdźbło* **łąki**');
  assert.equal(run('app', 'key', 'Escape').status, 0);
  assert.equal(run('app', 'wait', '--idle').status, 0);
  await fileHas(app, '- Z wiersza poleceń: *źdźbło* **łąki**\n');
});
