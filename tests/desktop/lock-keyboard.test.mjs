// The lock screen has the keyboard for itself, in the real app and with real keys (Linux: the
// display's XTEST, as a keyboard would press them; the remote control refuses to act while the
// app is locked). Ctrl+J opens today's journal, the lock comes at different moments on the way,
// and the PIN is typed: it unlocks the app only if every character of it reached the lock's
// field, and nothing of it may be in the journal.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';
import { X11Client } from './lib/x11.mjs';

const PIN = '7391';
const session = useApp({ after, afterEach }, { setup: true });

test(
  'Ctrl+J, the lock at any moment after it, the PIN: every key is the lock’s and none the journal’s',
  { skip: process.platform !== 'linux' && 'real keys are pressed on X11 only' },
  async () => {
    const app = await session.app();
    // A long journal: it takes a while to draw.
    const journal = await app.journalFile();
    const lines = Array.from({ length: 200 }, (_, i) => `- Wpis ${i} o żółwiu, #tag${i % 7} i [[Strona ${i}]]`);
    const text = `${lines.join('\n')}\n`;
    fs.writeFileSync(path.join(await app.vault(), journal), text);
    await app.waitFor({ text: 'Wpis 199 o żółwiu', exact: false }, 20_000);
    await app.control.call('command', { id: 'open-applock' });
    await app.waitFor({ objectName: 'applock-modal' });
    for (const field of ['applock-new-input', 'applock-confirm-input']) {
      await app.click({ objectName: field });
      await app.type(PIN);
    }
    await app.click({ objectName: 'applock-save-btn' });
    await app.waitFor({ objectName: 'applock-remove-btn' });
    await app.key('Escape');
    await app.waitFor({ objectName: 'applock-modal', gone: true });

    const x11 = await X11Client.connect();
    try {
      await x11.focusLargestWindow();
      for (const delay of [0, 10, 40, 160, 400]) {
        await app.control.call('navigate', { route: 'tasks' });
        await app.waitFor({ objectName: 'tasks-view' });
        await app.idle();
        await x11.pressKeys(['Ctrl+j']);
        await sleep(delay);
        await app.control.call('command', { id: 'lock-vault' });
        // `state` alone is answered while the app is locked. The lock's field has the keyboard a
        // frame after the lock is drawn, and in between nothing behind it has.
        await until(async () => {
          const { focusedItem, openPopups } = await app.state();
          if (!openPopups.some((popup) => popup.objectName === 'lock-screen-overlay')) return false;
          assert.notEqual(focusedItem?.objectName, 'outliner-append-input', `${delay} ms`);
          return focusedItem?.secret === true;
        }, `the lock's field has the keyboard (the lock ${delay} ms after Ctrl+J)`);
        await x11.pressKeys([...PIN, 'Return']);
        // (`find` is refused while the app is locked.)
        await until(
          () => app.find({ objectName: 'app-shell' }),
          `the PIN unlocks the app (the lock ${delay} ms after Ctrl+J)`,
          10_000,
        );
        await app.idle();
        assert.equal(await app.read(journal), text, `the journal is as it was (${delay} ms)`);
        assert.deepEqual(await app.find({ text: PIN }), [], `the PIN is nowhere on the page (${delay} ms)`);
      }
    } finally {
      x11.close();
    }
    await app.assertNoJsErrors();
  },
);
