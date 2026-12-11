// The notebook is a folder of files other programs change too (an editor, Syncthing): the app
// must show what happens on disk, and what happens in the app must be on disk.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

test('a note written by another program shows up, opens, and follows the file', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const file = path.join(vault, 'Zewnętrzna notatka.md');
  assert.equal(await app.exists({ text: 'Zewnętrzna notatka', exact: true }), false);

  fs.writeFileSync(file, '# Zewnętrzna notatka\n\n- Dopisane spoza aplikacji: żółw\n');
  // The page tree learns of it from the folder's watcher.
  await app.waitFor({ text: 'Zewnętrzna notatka', exact: true }, 20_000);

  const opened = await app.control.call('open', { ref: 'Zewnętrzna notatka' });
  assert.deepEqual(opened.route, { view: 'page', path: 'Zewnętrzna notatka.md' });
  await app.waitFor({ route: { view: 'page', path: 'Zewnętrzna notatka.md' } });
  await app.waitFor({ text: 'Dopisane spoza aplikacji: żółw', exact: true });

  // The file changes under the open page: the page shows the new text without being asked.
  fs.writeFileSync(file, '# Zewnętrzna notatka\n\n- Dopisane spoza aplikacji: żółw\n- Druga linia z dysku\n');
  await app.waitFor({ text: 'Druga linia z dysku', exact: true }, 20_000);
  // What the app shows it did not write back differently.
  await app.idle();
  assert.equal(
    fs.readFileSync(file, 'utf8'),
    '# Zewnętrzna notatka\n\n- Dopisane spoza aplikacji: żółw\n- Druga linia z dysku\n',
  );
});

test('an edit in the app is written into that very file, the rest of it untouched', async () => {
  const app = await session.app();
  const file = path.join(await app.vault(), 'Zewnętrzna notatka.md');
  await app.click({ text: 'Druga linia z dysku', exact: true });
  assert.equal((await app.state()).focusedItem.text, 'Druga linia z dysku');
  await app.key('End');
  await app.type(' i z aplikacji');
  await app.key('Escape');
  await app.idle();
  await until(
    () => fs.readFileSync(file, 'utf8').includes('- Druga linia z dysku i z aplikacji'),
    'the edit reaches the file',
  );
  assert.equal(
    fs.readFileSync(file, 'utf8'),
    '# Zewnętrzna notatka\n\n- Dopisane spoza aplikacji: żółw\n- Druga linia z dysku i z aplikacji\n',
  );
});

test('quick capture goes to today\'s journal, also while another page is shown', async () => {
  const app = await session.app();
  assert.equal((await app.state()).currentRoute.view, 'page');
  const captured = await app.control.call('capture', { text: 'Kupić żółty ser' });
  assert.equal(captured.kind, 'note');
  const journal = await app.journalFile();
  assert.equal(captured.path.replaceAll('\\', '/'), journal.replaceAll('\\', '/'));
  await until(async () => (await app.read(journal)).includes('- Kupić żółty ser'), 'the capture is in the journal file');

  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
  await app.waitFor({ text: 'Kupić żółty ser', exact: true });
});

test('a note deleted by another program is gone from the app', async () => {
  const app = await session.app();
  const file = path.join(await app.vault(), 'Zewnętrzna notatka.md');
  assert.equal(await app.exists({ text: 'Zewnętrzna notatka', exact: true }), true);
  fs.rmSync(file);
  await app.waitFor({ text: 'Zewnętrzna notatka', exact: true, gone: true }, 20_000);
  const failed = await app.control.call('open', { ref: 'Zewnętrzna notatka' }).catch((err) => err);
  assert.equal(failed.code, 'not_found');
});
