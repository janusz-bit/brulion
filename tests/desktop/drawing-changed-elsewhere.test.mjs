// A drawing that another program changes while the board is open on it, in the real app: saving is
// refused with the reason, the work goes under another name, and both drawings are whole: the
// file as the other program left it, the copy with the stroke drawn here and with the picture of
// the drawing it was made from, which the board does not show.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { inflateSync } from 'node:zlib';
import { useApp } from './lib/app.mjs';
import { drawStroke } from './lib/drawing.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const fixture = (name) =>
  fs.readFileSync(fileURLToPath(new URL(`../data/drawing/${name}`, import.meta.url)));
/** Sixteen elements, one of them a picture. */
const OPENED = fixture('excalidraw_shapes.svg');
/** Two strokes. */
const FROM_TABLET = fixture('excalidraw_freedraw.svg');
const DRAWING = 'assets/Żółw na łące.svg';
const COPY = 'assets/Żółw na łące, mój.svg';
const NOTE = 'Szkice z łąki.md';

/** The pictures in a drawing's file, by their ids. */
function picturesIn(svg) {
  const [, payload] = /<!-- payload-start -->([^]*?)<!-- payload-end -->/.exec(svg.toString('utf8'));
  const { encoded } = JSON.parse(Buffer.from(payload, 'base64').toString('latin1'));
  return JSON.parse(inflateSync(Buffer.from(encoded, 'latin1')).toString('utf8')).files;
}

/** Waits for `condition`; `what` names the step in the error. */
const wait = (app, what, condition) => app.waitFor(condition, 15_000, what);

async function openFromNote(app, label, elements) {
  await app.control.call('open', { ref: NOTE.replace(/\.md$/, '') });
  await wait(app, `${label}: the note is open`, { route: { view: 'page', path: NOTE } });
  await app.idle();
  await app.click({ text: label, exact: true });
  await wait(app, `${label}: the board shows it`, { text: `${elements} elem.`, exact: true });
}

/** The palette takes the board's place: unsaved work stays as a draft, without a question. */
async function putAside(app) {
  await app.key('Ctrl+K');
  await wait(app, 'the board closed', { objectName: 'drawing-board-modal', gone: true });
  await app.key('Escape');
}

test('a drawing changed by another program while the board is open is not replaced', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const file = path.join(vault, DRAWING);
  const copy = path.join(vault, COPY);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, OPENED);
  await app.writeNote(NOTE, `- [[${DRAWING}|rysunek żółwia]]\n- [[${COPY}|mój żółw]]\n`);

  await openFromNote(app, 'rysunek żółwia', 16);
  await drawStrokeOf(app, 'the stroke', 17);
  fs.writeFileSync(file, FROM_TABLET);

  await app.click({ objectName: 'drawing-save-btn' });
  await wait(app, 'the refusal', { text: 'Plik zmienił się, odkąd go otwarto' });
  assert.equal(await app.exists({ objectName: 'drawing-unsaved-badge' }), true);
  assert.equal(await app.exists({ text: '17 elem.', exact: true }), true);
  assert.ok(fs.readFileSync(file).equals(FROM_TABLET), 'the file is as the tablet left it');

  // Under another name both are kept.
  await app.click({ objectName: 'drawing-filename-input' });
  await app.key('Ctrl+A');
  await app.type(COPY);
  await app.click({ objectName: 'drawing-save-btn' });
  await wait(app, 'the copy is saved', { objectName: 'drawing-unsaved-badge', gone: true });
  assert.equal(Object.keys(picturesIn(OPENED)).length, 1);
  assert.deepEqual(picturesIn(fs.readFileSync(copy)), picturesIn(OPENED), 'the copy has the picture');
  assert.ok(fs.readFileSync(file).equals(FROM_TABLET), 'the file is still as the tablet left it');

  // One stroke more, unsaved: a draft of the copy. The old drawing opens as its file is.
  const saved = fs.readFileSync(copy);
  await drawStrokeOf(app, 'the stroke not saved', 18, { up: true });
  await putAside(app);
  await openFromNote(app, 'rysunek żółwia', 2);
  await putAside(app);
  await openFromNote(app, 'mój żółw', 18);
  assert.equal(await app.exists({ objectName: 'drawing-unsaved-badge' }), true);

  // Its own file, unchanged since: saved in place.
  await app.click({ objectName: 'drawing-save-btn' });
  await wait(app, 'the copy is saved again', { objectName: 'drawing-unsaved-badge', gone: true });
  assert.ok(!fs.readFileSync(copy).equals(saved), 'the copy holds the last stroke');
  assert.ok(fs.readFileSync(file).equals(FROM_TABLET), 'the file is as the tablet left it at the end');
});

async function drawStrokeOf(app, label, elements, how) {
  await app.click({ objectName: 'drawing-tool-freedraw' });
  await drawStroke(app, label, how);
  await wait(app, `${label}: it counts`, { text: `${elements} elem.`, exact: true });
}
