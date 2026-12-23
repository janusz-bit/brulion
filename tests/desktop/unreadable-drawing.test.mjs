// A drawing file that cannot be read, in the real app: a cut off SVG opened from its link in a note
// is named with the reason, a stroke drawn over it is saved as a new drawing, and typing the file's
// own name does not replace it. The file's bytes are the same after each step. In low windows the
// message leaves room to draw.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { until, useApp } from './lib/app.mjs';
import { drawStroke } from './lib/drawing.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const FIXTURE = fileURLToPath(
  new URL('../data/drawing/excalidraw_mixed.svg', import.meta.url),
);
/** Cut off inside its scene, as by a sync that stopped. */
const CUT_OFF = fs.readFileSync(FIXTURE).subarray(0, 900);
const DRAWING = 'assets/Żółw na łące.svg';
const NOTE = 'Szkice z łąki.md';

/** Waits for `condition`; `what` names the step in the error. */
const wait = (app, what, condition) => app.waitFor(condition, 15_000, what);

async function openFromNote(app, label) {
  await app.control.call('open', { ref: NOTE.replace(/\.md$/, '') });
  await wait(app, `${label}: the note is open`, { route: { view: 'page', path: NOTE } });
  await app.idle();
  await app.click({ text: 'rysunek żółwia', exact: true });
  await wait(app, `${label}: the board names the file`, { objectName: 'drawing-file-error' });
}

async function drawOne(app, label) {
  await app.click({ objectName: 'drawing-tool-freedraw' });
  await drawStroke(app, label);
  await wait(app, `${label}: the stroke counts`, { text: '1 elem.', exact: true });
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

  await openFromNote(app, 'first');
  assert.equal(await app.exists({ text: 'Plik jest uszkodzony albo urwany.' }), true);
  assert.equal(await app.exists({ text: '0 elem.', exact: true }), true);
  assert.equal(await app.exists({ objectName: 'drawing-file-reveal' }), true);

  // The stroke goes into a drawing of its own, and that one into the note.
  await drawOne(app, 'first');
  await app.click({ objectName: 'drawing-save-btn' });
  const embed = /!\[\[(assets\/drawing-\d+\.svg)\]\]/;
  const read = () => fs.readFileSync(path.join(vault, NOTE), 'utf8');
  await until(async () => embed.test(read()), 'the new drawing is in the note');
  const [, made] = embed.exec(read());
  assert.match(fs.readFileSync(path.join(vault, made), 'utf8'), /payload-end/);
  untouched('after the stroke was saved');
  await wait(app, 'first: the drawing is saved', { objectName: 'drawing-unsaved-badge', gone: true });
  await app.key('Escape');
  await wait(app, 'first: the board closed', { objectName: 'drawing-board-modal', gone: true });

  // Its own name typed by hand: refused, and the work stays on the board.
  await openFromNote(app, 'its own name');
  await drawOne(app, 'its own name');
  await app.click({ objectName: 'drawing-filename-input' });
  await app.key('Ctrl+A');
  await app.type(DRAWING);
  await app.click({ objectName: 'drawing-save-btn' });
  await wait(app, 'its own name: the refusal', { text: 'więc nie został zastąpiony' });
  assert.equal(await app.exists({ objectName: 'drawing-unsaved-badge' }), true);
  untouched('after its own name was refused');
  await app.click({ objectName: 'drawing-close-btn' });
  await app.click({ objectName: 'drawing-discard-btn' });
  await wait(app, 'its own name: the board closed', { objectName: 'drawing-board-modal', gone: true });

  // Low windows, a phone's width as on a CI Mac and a wide one, also with a Mac's title bar taken
  // from its height: the message leaves room to draw.
  for (const [size, phone] of [['412x656', true], ['1024x420', false], ['1024x392', false]]) {
    app = await session.restart(['--size', size]);
    if (phone) await wait(app, `${size}: the phone's shell`, { objectName: 'mobile-pill' });
    await openFromNote(app, size);
    const health = (await app.state()).layoutHealth;
    assert.equal(health.overflow, false, `${size}: ${JSON.stringify(health.overflowing)}`);
    if (phone) assert.deepEqual(health.findings.filter((f) => f.kind === 'target-size'), []);
    await drawOne(app, size);
    await app.key('Escape');
    await app.click({ objectName: 'drawing-discard-btn' });
    await wait(app, `${size}: the board closed`, { objectName: 'drawing-board-modal', gone: true });
  }
  untouched('at the end');
});
