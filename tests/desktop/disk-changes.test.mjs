// A page's file changed by another program (an editor, Syncthing) while one of its blocks is
// open for editing. Neither the change nor what is being typed is dropped (docs/ARCHITECTURE.md
// "Data safety"): other blocks simply change around the one edited; when the very block edited
// changed, both texts are kept — the block as it was changed and, right below, what was typed —
// and when it was removed, what was typed is kept as a new block. Both are said in a toast.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

async function editedText(app) {
  return (await app.state()).focusedItem?.text;
}

/** Opens `name` and starts typing ` — moje` at the end of its block `text`. */
async function startTyping(app, name, text) {
  await app.control.call('open', { ref: name });
  await app.waitFor({ route: { view: 'page', path: `${name}.md` } });
  await app.click({ text, exact: true });
  await app.key('End');
  await app.type(' — moje');
  assert.equal(await editedText(app), `${text} — moje`);
}

test('another block changed on disk while one is typed into: both the change and the typing stay', async () => {
  const app = await session.app();
  const file = await app.writeNote('Wspólna.md', '- pierwszy blok\n- drugi blok\n');
  await startTyping(app, 'Wspólna', 'drugi blok');

  fs.writeFileSync(file, '- pierwszy blok z dysku: żółw\n- drugi blok\n- trzeci z dysku\n');
  await app.waitFor({ text: 'trzeci z dysku', exact: true }, 20_000);
  await app.waitFor({ text: 'pierwszy blok z dysku: żółw', exact: true });
  // The block is still being edited, with what was typed.
  assert.equal(await editedText(app), 'drugi blok — moje');

  await app.type(' i dalej');
  await app.key('Escape');
  await app.idle();
  await until(() => fs.readFileSync(file, 'utf8').includes('i dalej'), 'the typing reaches the file');
  assert.equal(
    fs.readFileSync(file, 'utf8'),
    '- pierwszy blok z dysku: żółw\n- drugi blok — moje i dalej\n- trzeci z dysku\n',
  );
});

test('the very block typed into changed on disk: both texts are kept, and it is said', async () => {
  const app = await session.app();
  const file = await app.writeNote('Sporna.md', '- pierwszy blok\n- drugi blok\n  - dziecko drugiego\n- trzeci blok\n');
  await startTyping(app, 'Sporna', 'drugi blok');

  fs.writeFileSync(file, '- pierwszy blok\n- drugi blok z dysku: żółw\n  - dziecko drugiego\n- trzeci blok\n- czwarty z dysku\n');
  await app.waitFor({ text: 'czwarty z dysku', exact: true }, 20_000);
  // The block took the change, and its editor did not throw the typing away for it.
  assert.equal(await editedText(app), 'drugi blok — moje');

  await app.type(' i dalej');
  await app.key('Escape');
  await app.idle();
  await until(() => fs.readFileSync(file, 'utf8').includes('i dalej'), 'the typing reaches the file');
  // Neither is written over the other: the block as the other program left it, with its child,
  // and right below them what was typed.
  assert.equal(
    fs.readFileSync(file, 'utf8'),
    '- pierwszy blok\n- drugi blok z dysku: żółw\n  - dziecko drugiego\n- drugi blok — moje i dalej\n- trzeci blok\n- czwarty z dysku\n',
  );
  const said = (await app.state()).lastToasts.map((toast) => toast.text);
  assert.ok(said.some((text) => text.includes('zmienił się w pliku')), JSON.stringify(said));
});

test('the block typed into removed on disk: what was typed is kept as a new block, and it is said', async () => {
  const app = await session.app();
  const file = await app.writeNote('Znikająca.md', '- pierwszy blok\n- drugi blok\n- trzeci blok\n');
  await startTyping(app, 'Znikająca', 'drugi blok');

  fs.writeFileSync(file, '- pierwszy blok\n- trzeci blok\n- czwarty z dysku\n');
  await app.waitFor({ text: 'czwarty z dysku', exact: true }, 20_000);
  // Kept at once, where the block was — and the typing goes on in the block that holds it now.
  await until(() => fs.readFileSync(file, 'utf8').includes('— moje'), 'what was typed is kept in the file');
  assert.equal(
    fs.readFileSync(file, 'utf8'),
    '- pierwszy blok\n- drugi blok — moje\n- trzeci blok\n- czwarty z dysku\n',
  );
  await until(async () => (await editedText(app)) === 'drugi blok — moje', 'the block that holds the typing is edited');
  await app.type(' i dalej');
  await app.key('Escape');
  await app.idle();
  await until(() => fs.readFileSync(file, 'utf8').includes('i dalej'), 'the typing reaches the file');
  assert.equal(
    fs.readFileSync(file, 'utf8'),
    '- pierwszy blok\n- drugi blok — moje i dalej\n- trzeci blok\n- czwarty z dysku\n',
  );
  const said = (await app.state()).lastToasts.map((toast) => toast.text);
  assert.ok(said.some((text) => text.includes('zniknął z pliku')), JSON.stringify(said));
});
