// SPDX-License-Identifier: MIT
//
// Source mode saves by itself. A note or a journal day that cannot be written used to say nothing
// about it, and leaving it or quitting the app took the text away. Here the file really cannot be
// written: a folder stands in its place. (A read-only file is no obstacle for root, and tests may run
// as root.)
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';
import { webProcesses } from './lib/web-processes.mjs';
import { X11Client } from './lib/x11.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const NOTE = 'Źródło bez zapisu';
const TYPED = 'dopisane: gęś, ąćęłńóśźż';

/** Puts a folder in the place of the file; the function it answers puts the file back. */
async function blockFile(app, relative) {
  const vault = await app.vault();
  const file = path.join(vault, relative);
  const aside = path.join(path.dirname(vault), 'odłożone.md');
  fs.renameSync(file, aside);
  fs.mkdirSync(file);
  return () => {
    fs.rmdirSync(file);
    fs.renameSync(aside, file);
  };
}

const setSourceMode = (app, value) => app.control.call('set', { key: 'editorSourceMode', value });
/** Longer than the shell waits for a window that does not answer (`QUIT_GRACE`). */
const PAST_THE_GRACE_MS = 5_000;
const notSaved = (name) => ({ text: `Nie udało się zapisać „${name}”` });
const editorText = async (app, objectName) => (await app.find({ objectName }))[0]?.text ?? '';

/** `leave` is held up by the question; "Edytuj dalej", which has the focus, stays with the text. */
async function staysAfter(app, leave, what) {
  await leave();
  await app.waitFor({ objectName: 'unsaved-source' }, undefined, what);
  await until(
    async () => (await app.state()).focusedItem?.objectName === 'unsaved-source-keep',
    `${what}: the safe answer has the focus`,
  );
  await app.key('Return');
  await app.waitFor({ objectName: 'unsaved-source', gone: true });
}

/** The window is gone from the display. */
const isGone = (x11, page) => x11.getGeometry(page.windowId).then(() => false, () => true);

/** The note in a window of its own, with the caret in its text: `typed` is typed there and saved. */
async function openNoteWindow(app, x11, name, typed) {
  await until(async () => {
    await app.control.call('open', { ref: name }).catch(() => {});
    return (await app.state()).pageTitle === name;
  }, 'the note is open');
  const [page] = await Promise.all([
    x11.waitForMappedWindow({ minWidth: 900, minHeight: 700 }),
    app.control.call('command', { id: 'page-open-window' }),
  ]);
  await x11.warpPointer(page.x + page.width / 2, page.y + Math.round(page.height * 0.6));
  await until(async () => {
    await x11.click();
    await sleep(300);
    await x11.pressKeys(...typed);
    await sleep(1_000);
    return (await app.read(`${name}.md`)).includes(typed);
  }, 'the window takes the typing');
  return page;
}

test('a note that cannot be saved is told once, asked about, and saved once it can be', async () => {
  const app = await session.app();
  await setSourceMode(app, true);
  const file = await app.writeNote(`${NOTE}.md`, '# Źródło\n\nPierwszy wiersz: żółw\n');
  await app.control.call('open', { ref: NOTE });
  await app.waitFor({ objectName: 'source-editor' });
  await app.click({ objectName: 'source-editor' });
  await app.key('Ctrl+End');

  const putBack = await blockFile(app, `${NOTE}.md`);
  await app.type(TYPED);
  await app.waitFor(notSaved(NOTE));
  // Typing on and the next tries say it no more.
  await app.type(' i dalej');
  await sleep(7_000);
  const told = (await app.state()).lastToasts.filter((toast) => toast.text.includes('Nie udało się zapisać'));
  assert.equal(told.length, 1, JSON.stringify(told));
  assert.ok((await editorText(app, 'source-editor')).includes(`${TYPED} i dalej`));

  // Another view, the outline of the same note, and the end of the app: each asks first.
  await staysAfter(app, () => app.control.call('navigate', { route: 'tasks' }), 'another view');
  assert.equal((await app.state()).currentRoute.view, 'page');
  await staysAfter(app, () => app.click({ text: 'Konspekt', exact: true, type: 'tab' }), 'the outline');
  await staysAfter(app, () => app.control.call('quit'), 'quitting');
  await sleep(PAST_THE_GRACE_MS);
  assert.equal(app.running, true, 'the app stays while the user is with the text');
  assert.equal((await app.state()).window.visible, true, 'and its window is shown again');
  assert.ok((await editorText(app, 'source-editor')).includes(`${TYPED} i dalej`));

  putBack();
  await app.waitFor({ ...notSaved(NOTE), gone: true }, 70_000, 'the next try saves it');
  assert.equal(fs.readFileSync(file, 'utf8'), `# Źródło\n\nPierwszy wiersz: żółw\n${TYPED} i dalej`);

  // Saved: nothing holds the user up.
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ route: 'tasks' });
  assert.equal(await app.exists({ objectName: 'unsaved-source' }), false);
});

test('an app asked to quit twice asks too, and stays when the text gets saved meanwhile', async () => {
  const app = await session.app();
  await setSourceMode(app, true);
  const name = 'Dwa razy zakończ';
  const file = await app.writeNote(`${name}.md`, 'Pierwszy wiersz: żółw\n');
  await until(async () => {
    await app.control.call('open', { ref: name }).catch(() => {});
    return (await app.state()).pageTitle === name;
  }, 'the note is open');
  await app.click({ objectName: 'source-editor' });
  await app.key('Ctrl+End');
  const putBack = await blockFile(app, `${name}.md`);
  await app.type(TYPED);
  await app.waitFor(notSaved(name));

  await app.control.call('quit');
  await app.control.call('quit');
  await app.waitFor({ objectName: 'unsaved-source' }, undefined, 'the app asks');
  await sleep(PAST_THE_GRACE_MS);
  assert.equal(app.running, true, 'the app stays and waits for the answer');

  // Nobody answers, and the next try saves the text: the user may be at work elsewhere by now.
  putBack();
  await app.waitFor({ objectName: 'unsaved-source', gone: true }, 70_000, 'nothing is left to ask');
  assert.equal(fs.readFileSync(file, 'utf8'), `Pierwszy wiersz: żółw\n${TYPED}`);
  await sleep(PAST_THE_GRACE_MS);
  assert.equal(app.running, true, 'no quit goes on by itself');
  assert.equal((await app.state()).window.visible, true);

  // Asked again it quits.
  await app.control.call('quit');
  await until(() => !app.running, 'the app has quit');
  assert.equal(app.child.exitCode, 0);
  // (For the tests below.)
  await session.restart();
});

test('a journal day that cannot be saved is asked about too, and may be let go of', async () => {
  const app = await session.app();
  await setSourceMode(app, true);
  const journal = await app.journalFile();
  const before = await app.read(journal);
  await app.control.call('navigate', { route: 'journal' });
  const { objectName } = await until(async () => {
    const items = await app.find({ type: 'textbox' });
    return items.find((item) => item.objectName?.startsWith('journal-day-source-'));
  }, 'the day shows its Markdown');
  await app.click({ objectName });
  await app.key('Ctrl+End');

  const putBack = await blockFile(app, journal);
  await app.type(TYPED);
  await app.waitFor({ text: 'Nie udało się zapisać' });
  await staysAfter(app, () => app.control.call('open', { ref: NOTE }), 'a note');
  assert.ok((await editorText(app, objectName)).includes(TYPED));

  await app.control.call('open', { ref: NOTE });
  await app.click({ objectName: 'unsaved-source-discard' });
  await app.waitFor({ route: { view: 'page', path: `${NOTE}.md` } });
  await app.waitFor({ text: 'Nie udało się zapisać', gone: true });
  putBack();
  await app.idle();
  assert.equal(await app.read(journal), before);
});

test("a note's own window saves what is typed before it closes, and asks when it cannot", async (t) => {
  if (process.platform !== 'linux') {
    t.skip('keys go to a window of its own through the X display alone');
    return;
  }
  const app = await session.app();
  await setSourceMode(app, true);
  await app.writeNote('Własne okno.md', 'woda\n');
  const read = () => app.read('Własne okno.md');
  const x11 = await X11Client.connect(process.env.DISPLAY);
  const isClosed = (page) => isGone(x11, page);
  const openWindow = (typed) => openNoteWindow(app, x11, 'Własne okno', typed);
  try {
    await x11.watchSubstructure();
    const first = await openWindow('mleko');
    // Closed right after a key: the text is not lost with the window.
    await x11.pressKeys(...'kawa', 'Control+w');
    await until(() => isClosed(first), 'the window closes');
    await until(async () => (await read()).includes('kawa'), 'with its text saved');

    const second = await openWindow('sok');
    const putBack = await blockFile(app, 'Własne okno.md');
    await x11.pressKeys(...'herbata', 'Control+w');
    await sleep(PAST_THE_GRACE_MS);
    assert.equal(await isClosed(second), false, 'the window stays and asks');
    // The safe answer has the focus.
    await x11.pressKeys('Enter');
    putBack();
    await until(async () => (await read()).includes('herbata'), 'the next try saves it', 70_000);
    await x11.pressKeys('Control+w');
    await until(() => isClosed(second), 'the window closes');
  } finally {
    await x11.warpPointer(x11.width - 1, x11.height - 1);
    x11.close();
  }
});

test("a note's own window closes though the process that draws it has ended", async (t) => {
  if (process.platform !== 'linux') {
    t.skip("the page's process is found, and the window asked to close, on Linux alone");
    return;
  }
  const app = await session.app();
  await setSourceMode(app, true);
  await app.writeNote('Martwe okno.md', 'woda\n');
  const x11 = await X11Client.connect(process.env.DISPLAY);
  try {
    await x11.watchSubstructure();
    // The second time in the new window of the same note.
    for (const typed of ['mleko', 'kawa']) {
      const ofOthers = webProcesses(app.child.pid);
      // (It has taken typing: its page is up, and is the one that closes it.)
      const page = await openNoteWindow(app, x11, 'Martwe okno', typed);
      const own = webProcesses(app.child.pid).filter((pid) => !ofOthers.includes(pid));
      assert.equal(own.length, 1, `one process draws the window: ${own}`);
      process.kill(own[0], 'SIGKILL');
      await until(() => !webProcesses(app.child.pid).includes(own[0]), 'the process has ended');
      assert.equal(await isGone(x11, page), false, 'the window is still there, blank');

      await x11.askToClose(page.windowId);
      await until(() => isGone(x11, page), 'the window closes');
      assert.equal(app.running, true);
    }
  } finally {
    await x11.warpPointer(x11.width - 1, x11.height - 1);
    x11.close();
  }
});

test("a text of a note's own window goes into no note of the same name in another notebook", async (t) => {
  if (process.platform !== 'linux') {
    t.skip('keys go to a window of its own through the X display alone');
    return;
  }
  const app = await session.app();
  await setSourceMode(app, true);
  const first = await app.vault();
  const second = path.join(path.dirname(first), 'Drugi');
  const switcher = async () => {
    await app.click({ objectName: 'pagetree-vault-btn' });
    await app.waitFor({ objectName: 'vault-switcher-modal' });
  };
  const isOpen = async (vault) => {
    await until(async () => (await app.vault()) === vault, `the notebook ${vault} is open`);
    await app.idle();
  };
  const switchTo = async (vault) => {
    await switcher();
    await app.click({ objectName: `vault-row-${vault}` });
    await isOpen(vault);
  };
  await switcher();
  const form = await app.handleOf('vault-create-form');
  const [name, folder] = await app.find({ type: 'textbox', within: form });
  await app.control.call('click', { handle: name.handle });
  await app.type('Drugi');
  await app.control.call('click', { handle: folder.handle });
  await app.key('Ctrl+a');
  await app.type(second);
  await app.key('Return');
  await isOpen(second);
  const other = 'Lista z drugiego notatnika: żółw\n';
  const file = await app.writeNote('Wspólna.md', other);
  await switchTo(first);
  await app.writeNote('Wspólna.md', 'woda\n');

  const x11 = await X11Client.connect(process.env.DISPLAY);
  try {
    await x11.watchSubstructure();
    await openNoteWindow(app, x11, 'Wspólna', 'mleko');
    const putBack = await blockFile(app, 'Wspólna.md');
    await x11.pressKeys(...'herbata');
    await sleep(2_000);
    await switchTo(second);
    putBack();
    // (Longer than the first three tries take.)
    await sleep(40_000);
    assert.equal(fs.readFileSync(file, 'utf8'), other);
    await switchTo(first);
    const saved = await until(
      async () => {
        const text = await app.read('Wspólna.md');
        return text.includes('herbata') ? text : null;
      },
      'the text goes into its own note',
      70_000,
    );
    assert.match(saved, /^woda\n(mleko)+herbata$/);
    assert.equal(fs.readFileSync(file, 'utf8'), other);
    await x11.pressKeys('Control+w');
  } finally {
    await x11.warpPointer(x11.width - 1, x11.height - 1);
    x11.close();
  }
});

test('a locked app that is asked to quit stays with a text it could not save', async (t) => {
  if (process.platform !== 'linux') {
    t.skip('the PIN is typed with the keys of the X display');
    return;
  }
  const app = await session.app();
  await setSourceMode(app, true);
  const file = await app.writeNote('Za blokadą.md', 'woda\n');
  await app.control.call('command', { id: 'open-applock' });
  await app.waitFor({ objectName: 'applock-modal' });
  for (const field of ['applock-new-input', 'applock-confirm-input']) {
    await app.click({ objectName: field });
    await app.type('4829');
  }
  await app.click({ objectName: 'applock-save-btn' });
  await app.waitFor({ objectName: 'applock-remove-btn' });
  await app.key('Escape');
  await app.waitFor({ objectName: 'applock-modal', gone: true });
  await until(async () => {
    await app.control.call('open', { ref: 'Za blokadą' }).catch(() => {});
    return (await app.state()).pageTitle === 'Za blokadą';
  }, 'the note is open');
  await app.click({ objectName: 'source-editor' });
  await app.key('Ctrl+End');
  const putBack = await blockFile(app, 'Za blokadą.md');
  await app.type(TYPED);
  await app.waitFor(notSaved('Za blokadą'));

  // (A locked app answers `state` alone. What the lock screen says of the text is checked in
  // web/src/shell/sourceNotSavedWindows.test.tsx.)
  const isLocked = async () => (await app.state()).locked;
  const x11 = await X11Client.connect(process.env.DISPLAY);
  try {
    await app.control.call('command', { id: 'lock-vault' });
    await until(isLocked, 'the app is locked');
    await app.control.call('quit');
    await sleep(PAST_THE_GRACE_MS);
    assert.equal(app.running, true, 'the app stays with the text');
    const locked = await app.state();
    assert.equal(locked.locked, true);
    assert.equal(locked.window.visible, true);
    assert.ok(!JSON.stringify(locked).includes('Za blokadą'), JSON.stringify(locked));

    await x11.warpPointer(Math.round(x11.width / 2), Math.round(x11.height / 2));
    // Typed again only when it did not reach the lock screen: checking a PIN takes seconds in a debug
    // build, and a second Enter would answer the question that comes after it.
    await until(async () => {
      await x11.pressKeys('Control+a', '4', '8', '2', '9', 'Enter');
      return until(async () => !(await isLocked()), 'the lock screen goes', 12_000);
    }, 'the PIN opens the app', 40_000);
    // Now it asks, by the note's name.
    await app.waitFor({ objectName: 'unsaved-source' });
    await app.waitFor({ text: 'Za blokadą' });
    await app.click({ objectName: 'unsaved-source-keep' });
    await app.waitFor({ objectName: 'unsaved-source', gone: true });
    putBack();
    await until(() => fs.readFileSync(file, 'utf8') === `woda\n${TYPED}`, 'it is saved', 70_000);
    assert.equal(app.running, true);
  } finally {
    await x11.warpPointer(x11.width - 1, x11.height - 1);
    x11.close();
  }
});
