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

test('picking a wiki-link suggestion closes the listbox immediately and Alt+Enter follows links at caret', async () => {
  const app = await session.app();
  await app.writeNote('Przepisy śniadaniowe.md', '- Owsianka z borówkami\n');
  await app.writeNote('Cel kursora.md', '- Tu prowadzi Alt+Enter\n');
  const noteFile = await app.writeNote(
    'Edycja linków.md',
    '- Zakupy: \n- Zobacz [[Cel kursora|tamże]] oraz tekst\n',
  );
  await app.control.call('open', { ref: 'Edycja linków' });
  await app.waitFor({ route: { view: 'page', path: 'Edycja linków.md' } });
  await app.waitFor({ text: 'Zakupy:' });

  // Open the first block for editing and type `[[Przep` one character at a time so `[` auto-pairs.
  const [firstBlock] = await app.find({ text: 'Zakupy:', type: 'span' });
  assert.ok(firstBlock, 'first block is visible');
  await app.click({
    x: firstBlock.geometry.x + firstBlock.geometry.width + 24,
    y: firstBlock.geometry.y + Math.round(firstBlock.geometry.height / 2),
  });
  await app.key('End');
  for (const ch of '[[Przep') {
    await app.type(ch);
  }

  await app.waitFor({ objectName: 'editor-autocomplete' });
  const acHandle = await app.handleOf('editor-autocomplete');
  await until(
    async () => (await app.find({ text: 'Przepisy śniadaniowe', within: acHandle })).length > 0,
    'Przepisy śniadaniowe suggestion appears in listbox',
  );

  // Press Enter: inserts [[Przepisy śniadaniowe]] cleanly and closes the listbox immediately.
  await app.key('Return');
  assert.equal(
    await app.exists({ objectName: 'editor-autocomplete' }),
    false,
    'suggestion listbox closes immediately after Enter selection',
  );
  assert.equal(
    (await app.state()).openPopups.some((p) => p.type === 'listbox'),
    false,
    'no open listbox popup remains after Enter selection',
  );
  assert.equal((await app.state()).focusedItem?.text, 'Zakupy: [[Przepisy śniadaniowe]]');

  // Press Alt+Enter right after `]]` (boundary): follows the link without splitting the block.
  await app.key('Alt+Return');
  await app.waitFor({ route: { view: 'page', path: 'Przepisy śniadaniowe.md' } });
  await app.waitFor({ text: 'Owsianka z borówkami', exact: true });
  await until(
    () => fs.readFileSync(noteFile, 'utf8').includes('- Zakupy: [[Przepisy śniadaniowe]]\n'),
    'the edited block was saved intact without splitting',
  );

  // Return to the note and press Alt+Enter with the caret inside an aliased link.
  await app.control.call('open', { ref: 'Edycja linków' });
  await app.waitFor({ route: { view: 'page', path: 'Edycja linków.md' } });
  await app.waitFor({ text: 'tamże', exact: true });

  const [prefix] = await app.find({ text: 'Zobacz', type: 'span' });
  assert.ok(prefix, 'second block is visible');
  await app.click({
    x: prefix.geometry.x + 8,
    y: prefix.geometry.y + Math.round(prefix.geometry.height / 2),
  });
  await app.key('Home');
  await app.key('Right', 12); // Inside `[[Cel kursora|tamże]]`
  await app.key('Alt+Return');

  await app.waitFor({ route: { view: 'page', path: 'Cel kursora.md' } });
  await app.waitFor({ text: 'Tu prowadzi Alt+Enter', exact: true });
  assert.equal(
    fs.readFileSync(noteFile, 'utf8').includes('- Zobacz [[Cel kursora|tamże]] oraz tekst\n'),
    true,
    'the aliased link block was not split by Alt+Enter',
  );

  // Return again and verify clicking a suggestion option also inserts cleanly and closes listbox.
  await app.control.call('open', { ref: 'Edycja linków' });
  await app.waitFor({ route: { view: 'page', path: 'Edycja linków.md' } });
  await app.waitFor({ text: 'Przepisy śniadaniowe', exact: true });

  const pageHandle = await app.handleOf('page-view');
  const [linkBtn] = await app.find({
    text: 'Przepisy śniadaniowe',
    exact: true,
    type: 'button',
    within: pageHandle,
  });
  assert.ok(linkBtn, 'inserted link is rendered in page-view');
  await app.click({
    x: linkBtn.geometry.x + linkBtn.geometry.width + 20,
    y: linkBtn.geometry.y + Math.round(linkBtn.geometry.height / 2),
  });
  assert.equal((await app.state()).focusedItem?.text, 'Zakupy: [[Przepisy śniadaniowe]]');
  await app.key('End');
  await app.type(' i ');
  for (const ch of '[[Cel') {
    await app.type(ch);
  }
  await app.waitFor({ objectName: 'editor-autocomplete' });
  const acHandle2 = await app.handleOf('editor-autocomplete');
  const [celOption] = await until(
    async () => {
      const hits = await app.find({ text: 'Cel kursora', type: 'option', within: acHandle2 });
      return hits.length > 0 ? hits : null;
    },
    'Cel kursora option appears in listbox',
  );
  await app.click({ handle: celOption.handle });
  assert.equal(
    await app.exists({ objectName: 'editor-autocomplete' }),
    false,
    'suggestion listbox closes immediately after clicking an option',
  );
  assert.equal(
    (await app.state()).focusedItem?.text,
    'Zakupy: [[Przepisy śniadaniowe]] i [[Cel kursora]]',
  );
});
