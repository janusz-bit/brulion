// What is typed into a block reaches its file also when the block is not left first. A block's
// text is saved when the caret leaves it — but a shortcut to another view (Ctrl+, Ctrl+J, Ctrl+W,
// Ctrl+Tab), a tray action, a notification or a link from another program closes the view with
// the caret still in the block, and what was typed since the block was entered used to go with
// it, without a word.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

async function showJournal(app) {
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
}

/** The journal file ends with `lines` (each a block), whatever the new notebook had before. */
async function journalEndsWith(app, journal, lines) {
  const tail = lines.map((line) => `${line}\n`).join('');
  await until(async () => (await app.read(journal)).endsWith(tail), `the journal ends with ${JSON.stringify(tail)}`);
}

test('typing is saved when a shortcut closes the view with the caret still in the block', async () => {
  const app = await session.app();
  const journal = await app.journalFile();
  await app.click({ objectName: 'outliner-append-trigger' });
  await app.type('Pierwsze zdanie: żółw');
  await app.key('Return');
  await app.type('drugi blok, pisany do końca');
  assert.equal((await app.state()).focusedItem.text, 'drugi blok, pisany do końca');

  // Ctrl+, opens the settings. Nothing took the caret out of the block first.
  await app.key('Ctrl+,');
  await app.waitFor({ route: 'settings' });
  await app.idle();
  await journalEndsWith(app, journal, ['- Pierwsze zdanie: żółw', '- drugi blok, pisany do końca']);
  assert.deepEqual((await app.state()).lastToasts, []);

  // Back in the journal the block reads what was typed.
  await showJournal(app);
  await app.waitFor({ text: 'drugi blok, pisany do końca', exact: true });
});

test('typing is saved when the app is told from outside to show another view', async () => {
  const app = await session.app();
  const journal = await app.journalFile();
  await showJournal(app);
  await app.openBlock({ text: 'Pierwsze zdanie: żółw', exact: true });
  await app.key('End');
  await app.type(' — dopisane');
  assert.equal((await app.state()).focusedItem.text, 'Pierwsze zdanie: żółw — dopisane');

  // What a tray action, a notification or a link from another program does.
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ route: 'tasks' });
  await app.idle();
  await journalEndsWith(app, journal, [
    '- Pierwsze zdanie: żółw — dopisane',
    '- drugi blok, pisany do końca',
  ]);
});

test('the "Dodaj blok…" row\'s text is saved too', async () => {
  const app = await session.app();
  const journal = await app.journalFile();
  await showJournal(app);
  await app.click({ objectName: 'outliner-append-trigger' });
  await app.type('wiersz dodawania, nie zatwierdzony: gęś');

  await app.key('Ctrl+,');
  await app.waitFor({ route: 'settings' });
  await app.idle();
  await journalEndsWith(app, journal, [
    '- Pierwsze zdanie: żółw — dopisane',
    '- drugi blok, pisany do końca',
    '- wiersz dodawania, nie zatwierdzony: gęś',
  ]);

  // Once: going back and forth adds nothing more.
  await showJournal(app);
  await app.idle();
  const text = await app.read(journal);
  assert.equal(text.split('wiersz dodawania').length - 1, 1, text);
});
