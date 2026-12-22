// A click on a block's rendered text opens its editor with the caret where the click fell — in
// the Markdown source, which is not the text drawn (`**łączny**` draws "łączny") — and what is
// typed next goes in there. It used to open with the caret before the block's first character,
// so a click at the end of a sentence, then typing, wrote in front of it.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const PLAIN = 'Łączny budżet wynosi 100 zł';
// One letter twenty times: each is as wide as the next, so the place of every caret is known.
const ROW = 'ż'.repeat(20);
const FORMATTED = 'Budżet **łączny** `100 zł`.';
const LINKED = 'Zobacz [[Cel kursora|tamże]] i resztę zdania';
const NOTE = `- ${PLAIN}\n- ${ROW}\n- ${FORMATTED}\n- ${LINKED}\n`;

/** Opens a note with the four blocks of `NOTE` and answers its file. */
async function openNote(app, name) {
  const file = await app.writeNote(`${name}.md`, NOTE);
  await app.control.call('open', { ref: name });
  await app.waitFor({ route: { view: 'page', path: `${name}.md` } });
  await app.waitFor({ text: PLAIN, exact: true });
  // What is measured next is where it stays: the page's other parts have been drawn as well.
  await app.idle();
  return file;
}

/**
 * The rectangle of the rendered item of `type` that shows exactly `text`: an inline box, the
 * text's own. (The type keeps it to the note: the inspector lists the page's blocks as buttons.)
 */
async function boxOf(app, text, type = 'span') {
  const items = await app.find({ text, exact: true, type });
  assert.equal(items.length, 1, `one ${type} shows "${text}"`);
  return items[0].geometry;
}

async function editedText(app) {
  return (await app.state()).focusedItem?.text;
}

/** The block with `text` is edited: a click that lands beside it never makes it so. */
async function blockOpens(app, text, what) {
  try {
    await until(async () => (await editedText(app)) === text, what);
  } finally {
    assert.equal(await editedText(app), text, what);
  }
}

async function fileBecomes(file, expected, what) {
  try {
    await until(() => fs.readFileSync(file, 'utf8') === expected, what);
  } finally {
    assert.equal(fs.readFileSync(file, 'utf8'), expected, what);
  }
}

test('a click past the end of a block\'s text puts the caret at its end', async () => {
  const app = await session.app();
  const file = await openNote(app, 'Kursor na końcu');
  const box = await boxOf(app, PLAIN);

  await app.click({ x: box.x + box.width + 24, y: box.y + Math.round(box.height / 2) });
  await blockOpens(app, PLAIN, 'the click opened the block');
  await app.type(' — dopisane na końcu');
  assert.equal(await editedText(app), `${PLAIN} — dopisane na końcu`);

  await app.key('Escape');
  await fileBecomes(file, NOTE.replace(PLAIN, `${PLAIN} — dopisane na końcu`), 'the text was added at the end');
});

test('a click in the middle of a block\'s text puts the caret between the letters clicked', async () => {
  const app = await session.app();
  const file = await openNote(app, 'Kursor w środku');
  const box = await boxOf(app, ROW);

  // Between the 7th and the 8th letter.
  await app.click({ x: Math.round(box.x + (box.width * 7) / 20), y: box.y + Math.round(box.height / 2) });
  await blockOpens(app, ROW, 'the click opened the block');
  await app.type('X');
  const expected = `${'ż'.repeat(7)}X${'ż'.repeat(13)}`;
  assert.equal(await editedText(app), expected);

  await app.key('Escape');
  await fileBecomes(file, NOTE.replace(ROW, expected), 'the letter was put between the 7th and the 8th');
});

test('a click in formatted text counts the markers the source writes it with', async () => {
  const app = await session.app();
  const file = await openNote(app, 'Kursor w pogrubieniu');

  // Inside the bold word: the caret is between its letters, past the `**` before them.
  const bold = await boxOf(app, 'łączny', 'strong');
  await app.click({ x: bold.x + Math.round(bold.width / 2), y: bold.y + Math.round(bold.height / 2) });
  await blockOpens(app, FORMATTED, 'the click opened the block');
  await app.type('X');
  const typed = await editedText(app);
  assert.match(typed, /^Budżet \*\*ł[ączn]*X[ączn]*y\*\* `100 zł`\.$/);
  assert.equal(typed.replace('X', ''), FORMATTED);
  await app.key('Escape');
  await fileBecomes(file, NOTE.replace(FORMATTED, typed), 'the letter was put inside the bold word');

  // Past the end of the line: after everything, the code span's closing mark included.
  const line = await boxOf(app, typed.replaceAll('*', '').replaceAll('`', ''));
  await app.click({ x: line.x + line.width + 24, y: line.y + Math.round(line.height / 2) });
  await blockOpens(app, typed, 'the click opened the block again');
  await app.type('!');
  assert.equal(await editedText(app), `${typed}!`);
  await app.key('Escape');
  await fileBecomes(file, NOTE.replace(FORMATTED, `${typed}!`), 'the mark was put at the end');
});

test('a click on a link in a block still follows the link, and beside it edits the block', async () => {
  const app = await session.app();
  await app.writeNote('Cel kursora.md', '- tu prowadzi odnośnik\n');
  const file = await openNote(app, 'Kursor obok odnośnika');

  // In the plain text right after the link: the caret is past the whole link — its target and
  // its brackets, which are not drawn — beside the space that follows it.
  const link = await boxOf(app, 'tamże', 'button');
  await app.click({ x: link.x + link.width + 2, y: link.y + Math.round(link.height / 2) });
  assert.equal(await editedText(app), LINKED, 'the click beside the link opened the block');
  await app.type('X');
  const typed = await editedText(app);
  assert.match(typed, /^Zobacz \[\[Cel kursora\|tamże\]\](?:X | X)i resztę zdania$/);
  await app.key('Escape');
  await fileBecomes(file, NOTE.replace(LINKED, typed), 'the letter follows the link');

  // On the link itself: the page it names opens, no editor.
  await app.click({ text: 'tamże', exact: true, type: 'button' });
  await app.waitFor({ route: { view: 'page', path: 'Cel kursora.md' } });
  await app.waitFor({ text: 'tu prowadzi odnośnik', exact: true });
  assert.notEqual((await app.state()).focusedItem?.tag, 'textarea');
});
