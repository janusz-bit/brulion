// Links between pages as a user makes and follows them: `[[Page]]` typed into a block is a link,
// a click opens the page — a new, empty one when there is none —, the page's side panel lists the
// block that links to it, and a rename in the title renames the file and rewrites the links in
// other files, nothing else in them (docs/SYNTAX.md §2 "Rewriting on rename and move").
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const OTHER = '# Inny plik\r\n\r\n- Zob. [[nowa strona żółwia|żółw]] oraz [[Nowa strona żółwia#Sekcja]]\r\n- bez zmian: [[Nowa strona]] ąę\r\n';

test('[[a link]] typed into a block opens its page, made empty, with the block among its links', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const journal = await app.journalFile();
  await app.click({ objectName: 'outliner-append-trigger' });
  await app.type('Spotkanie o [[Nowa strona żółwia]] jutro');
  await app.key('Escape');
  await app.idle();
  await until(
    async () => (await app.read(journal)).includes('\n- Spotkanie o [[Nowa strona żółwia]] jutro\n'),
    'the block reaches the journal file',
  );

  // Shown, the block's link is something to click, not the brackets typed.
  assert.equal(await app.exists({ text: '[[Nowa strona żółwia]]' }), false);
  const [link] = await app.find({ text: 'Nowa strona żółwia', exact: true });
  assert.equal(link?.type, 'button', JSON.stringify(link));
  assert.equal(fs.existsSync(path.join(vault, 'Nowa strona żółwia.md')), false);

  await app.click({ handle: link.handle });
  await app.waitFor({ route: { view: 'page', path: 'Nowa strona żółwia.md' } });
  await until(() => fs.existsSync(path.join(vault, 'Nowa strona żółwia.md')), 'the page\'s file is made');
  assert.equal(fs.readFileSync(path.join(vault, 'Nowa strona żółwia.md'), 'utf8'), '');

  // The side panel's Links tab names the block that links here.
  const [tab] = await app.find({ text: 'Linki', exact: true, type: 'tab', within: await app.handleOf('inspector') });
  await app.click({ handle: tab.handle });
  await until(
    async () => (await app.find({ text: 'Spotkanie o', within: await app.handleOf('inspector') })).length > 0,
    'the linking block is among the page\'s links',
  );
});

test('a page renamed in its title renames the file and rewrites the links elsewhere', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const journal = await app.journalFile();
  const other = await app.writeNote('Inny plik.md', OTHER);
  await app.control.call('open', { ref: 'Nowa strona żółwia' });
  await app.waitFor({ route: { view: 'page', path: 'Nowa strona żółwia.md' } });
  const journalBefore = await app.read(journal);

  await app.click({ type: 'textbox', text: 'Nowa strona żółwia', exact: true });
  await app.key('Ctrl+A');
  await app.type('Żółw morski');
  await app.key('Return');
  await app.waitFor({ route: { view: 'page', path: 'Żółw morski.md' } });
  await app.idle();

  assert.equal(fs.existsSync(path.join(vault, 'Nowa strona żółwia.md')), false);
  assert.equal(fs.readFileSync(path.join(vault, 'Żółw morski.md'), 'utf8'), '');
  // The links name the new page; their aliases, headings and every other byte stay.
  await until(() => fs.readFileSync(other, 'utf8') !== OTHER, 'the other file\'s links are rewritten');
  assert.equal(
    fs.readFileSync(other, 'utf8'),
    '# Inny plik\r\n\r\n- Zob. [[Żółw morski|żółw]] oraz [[Żółw morski#Sekcja]]\r\n- bez zmian: [[Nowa strona]] ąę\r\n',
  );
  assert.equal(
    await app.read(journal),
    journalBefore.replace('[[Nowa strona żółwia]]', '[[Żółw morski]]'),
  );
  // The journal shows the link by its new name.
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
  await app.waitFor({ text: 'Żółw morski', exact: true });
});
