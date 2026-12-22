// A drawing file that cannot be read, in the real app: a cut off SVG opened from its link in a note
// is named with the reason, a stroke drawn over it is saved as a new drawing, and typing the file's
// own name does not replace it. The file's bytes are the same after each step. The link is followed
// at the desktop size and, for the look of the message, at the phone's width.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const FIXTURE = fileURLToPath(
  new URL('../data/drawing/excalidraw_mixed.svg', import.meta.url),
);
/** Cut off inside its scene, as by a sync that stopped. */
const CUT_OFF = fs.readFileSync(FIXTURE).subarray(0, 900);
const DRAWING = 'assets/Żółw na łące.svg';
const NOTE = 'Szkice z łąki.md';

async function openFromNote(app) {
  await app.control.call('open', { ref: NOTE.replace(/\.md$/, '') });
  await app.waitFor({ route: { view: 'page', path: NOTE } });
  await app.idle();
  await app.click({ text: 'rysunek żółwia', exact: true });
  await app.waitFor({ objectName: 'drawing-file-error' });
}

async function drawStroke(app) {
  await app.click({ objectName: 'drawing-tool-freedraw' });
  const [canvas] = await app.find({ objectName: 'drawing-svg-canvas' });
  const { x, y, width, height } = canvas.geometry;
  await app.control.call('drag', {
    from: { x: Math.round(x + width * 0.25), y: Math.round(y + height * 0.35) },
    to: { x: Math.round(x + width * 0.7), y: Math.round(y + height * 0.65) },
  });
  await app.waitFor({ text: '1 elem.', exact: true });
}

test('a cut off drawing opened from a note is named, and neither a stroke nor its own name replaces it', async () => {
  let app = await session.app();
  const vault = await app.vault();
  const file = path.join(vault, DRAWING);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, CUT_OFF);
  await app.writeNote(NOTE, `- Zob. [[${DRAWING}|rysunek żółwia]]\n`);
  const untouched = (when) =>
    assert.ok(fs.readFileSync(file).equals(CUT_OFF), `the cut off file is as it was ${when}`);

  await openFromNote(app);
  assert.equal(await app.exists({ text: 'Plik jest uszkodzony albo urwany.' }), true);
  assert.equal(await app.exists({ text: '0 elem.', exact: true }), true);
  assert.equal(await app.exists({ objectName: 'drawing-file-reveal' }), true);

  // The stroke goes into a drawing of its own, and that one into the note.
  await drawStroke(app);
  await app.click({ objectName: 'drawing-save-btn' });
  const embed = /!\[\[(assets\/drawing-\d+\.svg)\]\]/;
  const read = () => fs.readFileSync(path.join(vault, NOTE), 'utf8');
  await until(async () => embed.test(read()), 'the new drawing is in the note');
  const [, made] = embed.exec(read());
  assert.match(fs.readFileSync(path.join(vault, made), 'utf8'), /payload-end/);
  untouched('after the stroke was saved');
  await app.waitFor({ objectName: 'drawing-unsaved-badge', gone: true });
  await app.key('Escape');
  await app.waitFor({ objectName: 'drawing-board-modal', gone: true });

  // Its own name typed by hand: refused, and the work stays on the board.
  await openFromNote(app);
  await drawStroke(app);
  await app.click({ objectName: 'drawing-filename-input' });
  await app.key('Ctrl+A');
  await app.type(DRAWING);
  await app.click({ objectName: 'drawing-save-btn' });
  await app.waitFor({ text: 'więc nie został zastąpiony' });
  assert.equal(await app.exists({ objectName: 'drawing-unsaved-badge' }), true);
  untouched('after its own name was refused');
  await app.click({ objectName: 'drawing-close-btn' });
  await app.click({ objectName: 'drawing-discard-btn' });
  await app.waitFor({ objectName: 'drawing-board-modal', gone: true });

  app = await session.restart(['--size', '412x915']);
  await app.waitFor({ objectName: 'mobile-pill' });
  await openFromNote(app);
  const health = (await app.state()).layoutHealth;
  assert.equal(health.overflow, false, JSON.stringify(health.overflowing));
  assert.deepEqual(health.findings.filter((f) => f.kind === 'target-size'), []);
  await app.key('Escape');
  await app.waitFor({ objectName: 'drawing-board-modal', gone: true });
  untouched('at the end');
});
