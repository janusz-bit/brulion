// Finding notes as a user does: the quick switcher (Ctrl+O) finds a page by a part of its name
// typed without Polish letters and opens it; Search, shown, takes the keys, finds text inside
// blocks and opens the page it is in — and the text inside the notebook's attachments: a PDF
// opens in the viewer at the page the words are on, a document in Attachments.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

// The repository's own files: a lecture of three pages ("Wykład 3 — Zażółć gęślą jaźń", a red
// square, "Strona trzecia: żółw") and a Word 97 document ("… żółw przechodzi przez łąkę.").
const data = path.join(import.meta.dirname, '..', 'data');
const LECTURE_PDF = path.join(data, 'pdf', 'wyklad.pdf');
const OLD_REPORT_DOC = path.join(data, 'office', 'stary.doc');

test('the quick switcher finds "Żółw" by "zolw" and opens it', async () => {
  const app = await session.app();
  await app.writeNote('Żółw.md', '- Gad z pancerzem\n');
  await app.writeNote('Zoologia.md', '- Nauka o zwierzętach\n');
  await app.writeNote('Wolna strona.md', '- nic\n');

  await app.key('Ctrl+O');
  const open = await until(async () => {
    const now = await app.state();
    return now.openPopups.some((popup) => popup.type === 'dialog') ? now : null;
  }, 'the switcher opens');
  assert.equal(open.focusedItem?.tag, 'input', JSON.stringify(open.focusedItem));
  await app.type('zolw');
  const options = await until(async () => {
    const found = await app.find({ type: 'option' });
    return found.length > 0 && found[0].text.startsWith('Żółw') ? found : null;
  }, 'the page is the first choice');
  assert.ok(!options.some((option) => option.text.startsWith('Zoologia')), JSON.stringify(options.map((o) => o.text)));

  await app.key('Return');
  await app.waitFor({ route: { view: 'page', path: 'Żółw.md' } });
  await app.waitFor({ text: 'Gad z pancerzem', exact: true });
  assert.deepEqual((await app.state()).openPopups, []);
});

test('Search takes the keys, finds text inside a block and opens its page', async () => {
  const app = await session.app();
  await app.writeNote('Staw.md', '# Staw\n\n- Na stawie pływa szara gęś i dwie kaczki\n- Brzeg porośnięty trzciną\n');
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });

  // As a user: the rail's Search, then typing at once.
  await app.click({ text: 'Szukaj', exact: true, type: 'button' });
  await app.waitFor({ route: 'search' });
  const focused = await until(async () => (await app.state()).focusedItem, 'the search field has the keys');
  assert.equal(focused.type, 'searchbox', JSON.stringify(focused));
  await app.type('szara gęś');

  const hit = await until(async () => {
    const found = await app.find({ text: 'pływa szara gęś', within: await app.handleOf('search-view'), type: 'button' });
    return found[0];
  }, 'the block\'s text is a result');
  assert.match(hit.text, /^Staw\b/);

  await app.click({ handle: hit.handle });
  await app.waitFor({ route: { view: 'page', path: 'Staw.md' } });
  await app.waitFor({ text: 'Na stawie pływa szara gęś i dwie kaczki', exact: true });
});

test('a search hit far down a page opens the page at that block', async () => {
  const app = await session.app();
  const lines = Array.from({ length: 150 }, (_, i) => `- Wiersz ${i + 1}`);
  lines[139] = '- Tutaj leży zakopany skarb';
  await app.writeNote('Mapa skarbu.md', `${lines.join('\n')}\n`);
  await app.control.call('navigate', { route: 'search' });
  await app.waitFor({ route: 'search' });
  // The route is set at once; the view's code can still be on its way right after a start.
  await app.waitFor({ objectName: 'search-view' });
  await app.click({ type: 'searchbox' });
  await app.type('zakopany skarb');
  const hit = await until(
    async () => (await app.find({ text: 'zakopany skarb', within: await app.handleOf('search-view'), type: 'button' }))[0],
    'the hit is listed',
  );
  await app.click({ handle: hit.handle });
  await app.waitFor({ route: { view: 'page', path: 'Mapa skarbu.md' } });
  await until(async () => {
    const [block] = await app.find({ text: 'Tutaj leży zakopany skarb', exact: true, visibleOnly: false });
    return block?.onScreen;
  }, 'the hit\'s block is in view', 3_000);
});

/**
 * Types `query` into Search until a result with `text` is listed, and gives that result. The
 * app learns of a file another program wrote within a second or two, and reads an attachment's
 * text when it is first searched for: until then the query is asked again, as a user would.
 */
async function searchUntilFound(app, query, text) {
  await app.waitFor({ objectName: 'search-view' });
  const view = await app.handleOf('search-view');
  let asked = false;
  return until(
    async () => {
      if (asked) {
        const [found] = await app.find({ text, within: view, type: 'button' });
        if (found) return found;
      }
      await ask(app, query);
      asked = true;
      await app.idle();
      return null;
    },
    `"${text}" is a result of "${query}"`,
    45_000,
  );
}

/** Empties the search field (it keeps the last query) and types `query` into it. */
async function ask(app, query) {
  if (await app.exists({ objectName: 'search-clear-btn' })) {
    await app.click({ objectName: 'search-clear-btn' });
  }
  await app.click({ type: 'searchbox' });
  await app.type(query);
}

test('Search finds text inside a PDF and opens it at the page the words are on', async () => {
  const app = await session.app();
  const vault = await app.vault();
  fs.mkdirSync(path.join(vault, 'zasoby'), { recursive: true });
  fs.copyFileSync(LECTURE_PDF, path.join(vault, 'zasoby', 'Wykład 3.pdf'));
  fs.copyFileSync(OLD_REPORT_DOC, path.join(vault, 'zasoby', 'Sprawozdanie.doc'));
  await app.writeNote('Gady.md', '# Gady\n\n- Żółw błotny mieszka w stawie\n');
  await app.control.call('navigate', { route: 'search' });
  await app.waitFor({ route: 'search' });

  // Without Polish letters, as the notes are found: the note, the lecture's third page and the
  // old document all say "żółw".
  const pdfHit = await searchUntilFound(app, 'zolw', 'Strona trzecia: żółw');
  assert.match(pdfHit.text, /^Wykład 3\.pdf\b/);
  assert.match(pdfHit.text, /\bPDF\b/);
  assert.match(pdfHit.text, /strona 3 z 3/);
  const view = await app.handleOf('search-view');
  const [noteHit] = await app.find({ text: 'Żółw błotny mieszka w stawie', within: view, type: 'button' });
  assert.match(noteHit?.text ?? '', /^Gady\b/, 'the note is found as before');
  const [docHit] = await app.find({ text: 'żółw przechodzi przez łąkę', within: view, type: 'button' });
  assert.match(docHit?.text ?? '', /^Sprawozdanie\.doc\b.*\bDOC\b/);
  // The words are marked in the file's text too.
  const marks = await app.find({ text: 'żółw', exact: true, within: pdfHit.handle });
  assert.ok(marks.some((mark) => mark.tag === 'mark'), JSON.stringify(marks));

  // The filter leaves the PDF alone.
  await ask(app, 'in:pdf zolw');
  await until(
    async () => (await app.find({ text: 'żółw przechodzi przez łąkę', within: view, type: 'button' })).length === 0,
    'the document is filtered out',
  );
  const [onlyPdf] = await app.find({ text: 'Strona trzecia: żółw', within: view, type: 'button' });
  assert.ok(onlyPdf, 'the PDF stays');
  assert.deepEqual(await app.find({ text: 'Żółw błotny mieszka w stawie', within: view, type: 'button' }), []);

  // The hit opens the PDF viewer at page 3 of 3.
  await app.click({ handle: onlyPdf.handle });
  await app.waitFor({ route: { view: 'pdf' } });
  const page = await until(async () => {
    const [input] = await app.find({ objectName: 'pdf-page-jump-input' });
    return input?.text === '3' ? input : null;
  }, 'the viewer shows page 3');
  assert.equal(page.type, 'spinbutton');
  const [total] = await app.find({ objectName: 'pdf-page-total' });
  assert.equal(total?.text, '/ 3');
  await app.waitFor({ text: 'Wykład 3.pdf' });
  assert.deepEqual((await app.state()).openPopups, []);
});

test('a document found by its text opens in Attachments, the list narrowed to it', async () => {
  const app = await session.app();
  const vault = await app.vault();
  fs.mkdirSync(path.join(vault, 'zasoby'), { recursive: true });
  fs.copyFileSync(OLD_REPORT_DOC, path.join(vault, 'zasoby', 'Sprawozdanie.doc'));
  fs.copyFileSync(LECTURE_PDF, path.join(vault, 'zasoby', 'Wykład 3.pdf'));
  await app.control.call('navigate', { route: 'search' });
  await app.waitFor({ route: 'search' });

  const hit = await searchUntilFound(app, 'in:documents przypisu', 'przypisu o wężu');
  assert.match(hit.text, /^Sprawozdanie\.doc\b/);
  assert.match(hit.text, /część 1 z 1/);

  await app.click({ handle: hit.handle });
  await app.waitFor({ route: 'attachments' });
  await app.waitFor({ text: 'Sprawozdanie.doc', exact: true });
  // The other attachment is not in the narrowed list.
  assert.deepEqual(await app.find({ text: 'Wykład 3.pdf', exact: true }), []);
});
