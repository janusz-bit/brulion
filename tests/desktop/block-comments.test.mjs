// Comments on a block (docs/UI.md "Comments"): a comment's file names the page's block by its
// `^id`; the block then carries a badge that opens the Comments panel with that block's threads
// alone, and "Comment on selection" in a block writes a comment about that block — the block's
// `^id` reaching the note only when the comment is sent, the comment's file written whole.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const NOTE = 'Projekty/Dom nad jeziorem.md';
const PARTER = '- Parter: salon z kuchnią i wyjściem na taras ^k3f9ab\n';
// A block without an id; its text has what a comment's frontmatter must escape.
const PIETRO_TEXT = 'Piętro: "dwie" sypialnie \\ łazienka';
const OGROD = '- Ogród: żywopłot z grabu, ścieżka z żółtego żwiru\n';
const ORIGINAL = `${PARTER}- ${PIETRO_TEXT}\n${OGROD}`;

const COMMENTS = '.brulion/comments';
/** Comments as another device of the notebook wrote them (they come with the sync). */
const SYNCED = {
  '20261212-101200-ania-zolwinska-aaaa.md':
    '---\nnote: Projekty/Dom nad jeziorem.md\nblock: k3f9ab\nauthor: Ania Żółwińska\n' +
    'created: 2026-12-12T10:12:00\nquote: "salon z kuchnią"\n---\nCzy parter zostaje otwarty na taras?\n',
  '20261212-111500-jan-aaab.md':
    '---\nnote: Projekty/Dom nad jeziorem.md\nblock: k3f9ab\nauthor: Jan\n' +
    'created: 2026-12-12T11:15:00\nresolved: true\n---\nPróg sprawdzony.\n',
  '20261213-093000-zenon-aaac.md':
    '---\nnote: Projekty/Dom nad jeziorem.md\nauthor: Zenon\n' +
    'created: 2026-12-13T09:30:00\n---\nCałość wygląda dobrze — ąćęłńóśźż.\n',
};

/** The comment badge's name on a block: how many of its threads are open. */
const badge = (open, total) => `Komentarze do tego bloku — otwarte: ${open} z ${total}`;

function commentFiles(vault) {
  const folder = path.join(vault, COMMENTS);
  return fs.existsSync(folder) ? fs.readdirSync(folder).filter((name) => name.endsWith('.md')).sort() : [];
}

async function panel(app) {
  return app.handleOf('comments-panel');
}

test('a block named by a comment carries a badge, which opens that block\'s comments alone', async () => {
  const app = await session.app();
  const vault = await app.vault();
  fs.mkdirSync(path.join(vault, COMMENTS), { recursive: true });
  for (const [name, text] of Object.entries(SYNCED)) {
    fs.writeFileSync(path.join(vault, COMMENTS, name), text);
  }
  await app.writeNote(NOTE, ORIGINAL);
  await app.control.call('open', { ref: 'Projekty/Dom nad jeziorem' });
  await app.waitFor({ route: { view: 'page', path: NOTE } });
  await app.waitFor({ text: 'Ogród: żywopłot z grabu', exact: false }, 20_000);

  // Two threads name the block, one of them resolved; no other block has a badge.
  await app.waitFor({ text: badge(1, 2), exact: true }, 20_000);
  const [mark] = await app.find({ text: badge(1, 2), exact: true, type: 'button' });
  assert.ok(mark, 'the block\'s comment badge is a button');
  assert.equal((await app.find({ text: 'Komentarze do tego bloku', type: 'button' })).length, 1);

  await app.click({ handle: mark.handle });
  await app.waitFor({ objectName: 'comments-block-filter' });
  const within = await panel(app);
  // The filter names the block by its words, and lists its threads only.
  const [label] = await app.find({ objectName: 'comments-block-filter-label' });
  assert.match(label.text, /^Parter: salon z kuchnią/);
  assert.ok(await app.exists({ text: 'Czy parter zostaje otwarty na taras?', within }));
  assert.ok(await app.exists({ text: 'Próg sprawdzony.', within }));
  assert.equal(await app.exists({ text: 'Całość wygląda dobrze', within }), false);

  // "Show all": the page's own comment is back, and the block's threads say whose they are.
  await app.click({ objectName: 'comments-filter-clear' });
  await app.waitFor({ objectName: 'comments-block-filter', gone: true });
  assert.ok(await app.exists({ text: 'Całość wygląda dobrze', within: await panel(app) }));
  assert.ok(await app.exists({ text: 'Czy parter zostaje otwarty na taras?', within: await panel(app) }));
  await app.idle();
  // Looking at comments changes nothing in the notebook.
  assert.equal(await app.read(NOTE), ORIGINAL);
  assert.deepEqual(commentFiles(vault), Object.keys(SYNCED).sort());
});

test('"Comment on selection" in a block writes the block\'s id into the note and one whole comment file', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const noteFile = path.join(vault, ...NOTE.split('/'));

  // The whole text of the block without an id is selected and commented.
  await app.click({ text: PIETRO_TEXT, exact: true });
  await until(async () => (await app.state()).focusedItem?.text === PIETRO_TEXT, 'the block is being written');
  await app.key('Ctrl+A');
  await app.waitFor({ objectName: 'selection-toolbar-comment' });
  await app.click({ objectName: 'selection-toolbar-comment' });
  await app.waitFor({ objectName: 'comment-target-block' });
  const [target] = await app.find({ objectName: 'comment-target-block-label' });
  assert.match(target.text, /^Piętro:/);
  const [quote] = await app.find({ objectName: 'comment-quote-input' });
  assert.equal(quote.text, PIETRO_TEXT);
  await app.idle();
  // Not sent yet: the note has no new id, the notebook no new comment.
  assert.equal(fs.readFileSync(noteFile, 'utf8'), ORIGINAL);
  assert.deepEqual(commentFiles(vault), Object.keys(SYNCED).sort());

  const said = 'Czy zmieści się garderoba? Zażółć gęślą jaźń — ĄĆĘŁŃÓŚŹŻ';
  await app.click({ objectName: 'comment-body-input' });
  await app.type(said);
  await app.click({ objectName: 'comment-submit-btn' });

  // The note: the block got its `^id` at its line's end, every other byte as it was.
  const id = await until(() => {
    const line = fs.readFileSync(noteFile, 'utf8').split('\n')[1];
    const found = /^- Piętro: "dwie" sypialnie \\ łazienka \^([A-Za-z0-9-]+)$/.exec(line);
    return found ? found[1] : null;
  }, 'the block has an id in the note');
  assert.equal(fs.readFileSync(noteFile, 'utf8'), `${PARTER}- ${PIETRO_TEXT} ^${id}\n${OGROD}`);

  // The comment: one new file, naming the page and the block, the quote escaped, the text whole.
  const [made] = await until(() => {
    const added = commentFiles(vault).filter((name) => !(name in SYNCED));
    return added.length > 0 ? added : null;
  }, 'the comment has a file');
  const text = fs.readFileSync(path.join(vault, COMMENTS, made), 'utf8');
  const lines = text.split('\n');
  assert.equal(lines[0], '---');
  assert.equal(lines[1], 'note: Projekty/Dom nad jeziorem.md');
  assert.equal(lines[2], `block: ${id}`);
  assert.match(lines[3], /^author: \S/);
  assert.match(lines[4], /^created: \d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}$/);
  assert.equal(lines[5], 'quote: "Piętro: \\"dwie\\" sypialnie \\\\ łazienka"');
  assert.equal(lines[6], '---');
  assert.equal(lines.slice(7).join('\n'), `${said}\n`);
  assert.deepEqual(commentFiles(vault), [...Object.keys(SYNCED), made].sort());

  // The block shows its badge; the panel lists the thread under the block's words.
  await app.waitFor({ text: badge(1, 1), exact: true }, 20_000);
  assert.ok(await app.exists({ text: said, within: await panel(app) }));
  await app.click({ text: badge(1, 1), exact: true, type: 'button' });
  await app.waitFor({ objectName: 'comments-block-filter' });
  const [label] = await app.find({ objectName: 'comments-block-filter-label' });
  assert.match(label.text, /^Piętro:/);
  assert.ok(await app.exists({ text: said, within: await panel(app) }));
  assert.equal(await app.exists({ text: 'Czy parter zostaje otwarty na taras?', within: await panel(app) }), false);
  // The quote came back from the file as it was selected.
  assert.ok(await app.exists({ text: PIETRO_TEXT, exact: true, within: await panel(app) }));
});

test('after a restart the badges and the block\'s comments are read from the files', async () => {
  const app = await session.restart();
  await app.control.call('open', { ref: 'Projekty/Dom nad jeziorem' });
  await app.waitFor({ route: { view: 'page', path: NOTE } });
  await app.waitFor({ text: badge(1, 2), exact: true }, 20_000);
  await app.waitFor({ text: badge(1, 1), exact: true }, 20_000);
  assert.equal((await app.find({ text: 'Komentarze do tego bloku', type: 'button' })).length, 2);
});
