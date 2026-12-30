// SPDX-License-Identifier: MIT
//
// Work that is in no file yet — strokes on the drawing board, a comment being written — is kept in
// the window's memory alone. Quitting the app used to take it away without a word. Here the real app
// is asked to quit with both: "Edytuj dalej" leaves them as they were, also after another notebook
// was opened, and "Odrzuć" ends the app.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';
import { drawStroke } from './lib/drawing.mjs';

const session = useApp({ after, afterEach }, { setup: true });

/** Longer than the shell waits for a window that does not answer (`QUIT_GRACE`). */
const PAST_THE_GRACE_MS = 5_000;
const NOTE = 'Żółw na łące';
const BLOCK = 'Ogród: żywopłot z grabu';
const SAID = 'Czy żółw zje sałatę? Zażółć gęślą jaźń';

const lines = async (app) =>
  (await app.find({ objectName: 'unsaved-draft' })).map(({ text }) => text).sort();

/** Asks the app to quit: it stays, is seen again, and asks about `expected` in one question. */
async function quitAsks(app, expected) {
  await app.control.call('quit');
  await app.waitFor({ objectName: 'unsaved-source' }, undefined, 'the app asks before it quits');
  assert.deepEqual(await lines(app), [...expected].sort());
  await until(
    async () => (await app.state()).focusedItem?.objectName === 'unsaved-source-keep',
    'the safe answer has the focus',
  );
  // Seen, not only there: the drawing board used to lie over the question, and took its clicks.
  for (const objectName of ['unsaved-source-keep', 'unsaved-source-discard']) {
    const [button] = await app.find({ objectName });
    assert.deepEqual([button.onScreen, button.obscured ?? false], [true, false], `${objectName} is seen`);
  }
  await sleep(PAST_THE_GRACE_MS);
  assert.equal(app.running, true, 'the app stays while the user is asked');
  assert.equal((await app.state()).window.visible, true, 'and its window is shown again');
}

async function stay(app) {
  await app.key('Return');
  await app.waitFor({ objectName: 'unsaved-source', gone: true });
}

async function discard(app) {
  // The app may be gone before it has answered the click.
  await app.click({ objectName: 'unsaved-source-discard' }).catch((err) => {
    assert.match(err.message, /^click: the app closed the connection/);
  });
  await until(() => !app.running, 'the app has quit');
  assert.equal(app.child.exitCode, 0);
}

async function drawOn(app, what) {
  await app.control.call('command', { id: 'open-drawing' });
  await app.waitFor({ objectName: 'drawing-svg-canvas' });
  await app.idle();
  await app.click({ objectName: 'drawing-tool-freedraw' });
  await drawStroke(app, what);
  await app.waitFor({ text: '1 elem.', exact: true });
  await app.waitFor({ objectName: 'drawing-unsaved-badge' });
}

async function openNote(app) {
  await app.writeNote(`${NOTE}.md`, `- ${BLOCK}\n`);
  await until(async () => {
    await app.control.call('open', { ref: NOTE }).catch(() => {});
    return (await app.state()).pageTitle === NOTE;
  }, 'the note is open');
  await app.waitFor({ text: BLOCK, exact: true }, 20_000);
}

/** Types a comment on the open note's block and leaves it unsaved. */
async function writeComment(app) {
  await app.click({ text: BLOCK, exact: true }, { button: 'right' });
  await app.click({ objectName: 'block-menu-comment' });
  await app.waitFor({ objectName: 'comment-target-block' });
  await app.click({ objectName: 'comment-body-input' });
  await app.type(SAID);
}

test('a stroke that is not saved is asked about before the app quits', async () => {
  const app = await session.app();
  await drawOn(app, 'the stroke');

  const expected = ['Twój nowy rysunek nie jest zapisany.'];
  await quitAsks(app, expected);
  await stay(app);
  assert.equal(app.running, true);
  assert.equal(await app.exists({ objectName: 'drawing-board-modal' }), true, 'the board is open');
  assert.equal(await app.exists({ text: '1 elem.', exact: true }), true, 'with the stroke');
  assert.equal(await app.exists({ objectName: 'drawing-unsaved-badge' }), true);

  // One stroke more, and the next quit asks anew.
  await app.click({ objectName: 'drawing-tool-freedraw' });
  await drawStroke(app, 'the second stroke', { up: true });
  await app.waitFor({ text: '2 elem.', exact: true });
  await quitAsks(app, expected);
  await discard(app);
});

test('a comment being written is asked about, together with a drawing', async () => {
  const app = await session.restart();
  await openNote(app);
  await writeComment(app);

  const comment = `Twój komentarz do notatki „${NOTE}” nie jest zapisany.`;
  await quitAsks(app, [comment]);
  await stay(app);
  const [body] = await app.find({ objectName: 'comment-body-input' });
  assert.equal(body.text, SAID);

  await drawOn(app, 'the stroke beside the comment');
  await quitAsks(app, [comment, `Twój rysunek do notatki „${NOTE}” nie jest zapisany.`]);
  await discard(app);
});

test('a comment goes with its note when several notes are deleted at once', async () => {
  const app = await session.restart();
  await app.writeNote('Grab.md', '- liście\n');
  await openNote(app);
  await writeComment(app);
  await app.control.call('navigate', { route: 'allPages' });
  await app.waitFor({ objectName: 'all-pages-view' });
  await app.click({ objectName: 'allpages-select-toggle' });
  for (const file of ['Grab.md', `${NOTE}.md`]) {
    await app.click({ objectName: `allpages-row-check-${file}` });
  }
  await app.click({ objectName: 'allpages-bulk-delete' });
  await app.click({ objectName: 'allpages-bulk-delete-confirm' });
  await app.waitFor({ objectName: `allpages-row-${NOTE}.md`, gone: true });
  await app.idle();
  await app.control.call('quit');
  await until(() => !app.running, 'the app has quit without a question');
  assert.equal(app.child.exitCode, 0);
});

test('drafts of a notebook that was left are there when it is back, and asked about from the other', async () => {
  const app = await session.restart();
  const first = await app.vault();
  // (The app tells every path with slashes, on Windows too. Put it under `profile.base` so
  // `profile.remove()` cleans it up on Windows instead of polluting `os.homedir()`.)
  const second = path.posix.join(
    fs.realpathSync.native(session.profile().base).replaceAll('\\', '/'),
    'Drugi',
  );
  const isOpen = async (vault) => {
    await until(async () => (await app.vault()) === vault, `the notebook ${vault} is open`);
    await app.idle();
  };
  const openSwitcher = async () => {
    await app.click({ objectName: 'pagetree-vault-btn' });
    await app.waitFor({ objectName: 'vault-switcher-modal' });
  };
  await openNote(app);
  await drawOn(app, 'the stroke');
  // The palette takes the board's place: the drawing stays as a draft.
  await app.key('Ctrl+K');
  await app.waitFor({ objectName: 'drawing-board-modal', gone: true });
  await app.key('Escape');

  // Nothing is lost with the notebook, so nothing is asked.
  await openSwitcher();
  const form = await app.handleOf('vault-create-form');
  const [name, folder] = await app.find({ type: 'textbox', within: form });
  await app.control.call('click', { handle: name.handle });
  await app.type('Drugi');
  await app.control.call('click', { handle: folder.handle });
  await app.key('Ctrl+a');
  await app.type(second);
  await app.key('Return');
  await isOpen(second);

  const expected = [
    `Twój rysunek do notatki „${NOTE}” nie jest zapisany. Należy do notatnika „${path.basename(first)}”.`,
  ];
  await quitAsks(app, expected);
  await stay(app);

  await openSwitcher();
  await app.click({ objectName: `vault-row-${first}` });
  await isOpen(first);
  await openNote(app);
  await app.control.call('command', { id: 'open-drawing' });
  await app.waitFor({ objectName: 'drawing-board-modal' });
  if (await app.exists({ objectName: 'drawing-stash-restore' })) {
    await app.click({ objectName: 'drawing-stash-restore' });
  }
  await app.waitFor({ text: '1 elem.', exact: true }, undefined, 'the stroke is there');

  // Discarded on its board, it holds no quit up any more.
  await app.click({ objectName: 'drawing-close-btn' });
  await app.click({ objectName: 'drawing-discard-btn' });
  await app.waitFor({ objectName: 'drawing-board-modal', gone: true });
  await app.control.call('quit');
  await until(() => !app.running, 'the app has quit');
  assert.equal(app.child.exitCode, 0);
});
