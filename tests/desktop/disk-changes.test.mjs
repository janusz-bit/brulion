// A page's file changed by another program (an editor, Syncthing) while one of its blocks is
// open for editing. The app merges unsaved edits with the change and never drops either without
// a word (docs/ARCHITECTURE.md "Data safety": "unsaved edits are merged three-way with external
// changes; an unresolved conflict is saved as a conflict copy").
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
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

test('the very block typed into changed on disk: the typing is not lost without a word', {
  todo: 'The edited block gets a new id when its text changes on disk: BlockItem unmounts with its draft, nothing is saved and nothing is said (no merge, no conflict copy, no toast)',
}, async () => {
  const app = await session.app();
  const file = await app.writeNote('Sporna.md', '- pierwszy blok\n- drugi blok\n');
  await startTyping(app, 'Sporna', 'drugi blok');

  fs.writeFileSync(file, '- pierwszy blok\n- drugi blok z dysku\n');
  await app.waitFor({ text: 'drugi blok z dysku', exact: true }, 20_000);
  await app.key('Escape');
  await app.idle();

  // Kept somewhere the user can see it: the block, a conflict copy, or a word about it.
  const vault = await app.vault();
  const copies = fs.readdirSync(vault).filter((name) => name.startsWith('Sporna') && name !== 'Sporna.md');
  const kept =
    fs.readFileSync(file, 'utf8').includes('drugi blok — moje') ||
    copies.some((name) => fs.readFileSync(path.join(vault, name), 'utf8').includes('— moje')) ||
    (await app.state()).lastToasts.length > 0;
  assert.ok(kept, `file: ${JSON.stringify(fs.readFileSync(file, 'utf8'))}, copies: ${JSON.stringify(copies)}`);
});
