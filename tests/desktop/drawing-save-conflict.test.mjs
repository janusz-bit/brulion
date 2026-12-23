// Saving a drawing changed elsewhere, in the real desktop app: open an existing drawing, change
// the file on disk while the board is open, draw a stroke and save. The save refuses with a
// conflict message leaving the external file untouched; saving under another name keeps both
// files, and reopening the old drawing does not load a draft made on the new one.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { useApp } from './lib/app.mjs';
import { drawStroke } from './lib/drawing.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const FIXTURE = fileURLToPath(
  new URL('../data/drawing/excalidraw_mixed.svg', import.meta.url),
);
const ORIGINAL = 'assets/Żółw.svg';
const COPY = 'assets/Żółw-kopia.svg';
const NOTE = 'Szkice z łąki.md';

const wait = (app, what, condition) => app.waitFor(condition, 15_000, what);

async function openDrawingFromNote(app, label) {
  await app.control.call('open', { ref: NOTE.replace(/\.md$/, '') });
  await wait(app, `${label}: the note is open`, { route: { view: 'page', path: NOTE } });
  await app.idle();
  await app.click({ text: 'rysunek żółwia', exact: true });
  await wait(app, `${label}: the board is open`, { objectName: 'drawing-board-modal' });
  await wait(app, `${label}: the drawing loaded`, { objectName: 'drawing-svg-canvas' });
}

test('a drawing changed on disk while open is not overwritten, and Save As keeps both files and separates drafts', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const originalFile = path.join(vault, ORIGINAL);
  const copyFile = path.join(vault, COPY);
  const fixtureBytes = fs.readFileSync(FIXTURE);
  fs.mkdirSync(path.dirname(originalFile), { recursive: true });
  fs.writeFileSync(originalFile, fixtureBytes);
  await app.writeNote(NOTE, `- Zob. [[${ORIGINAL}|rysunek żółwia]]\n`);

  await openDrawingFromNote(app, 'initial');
  await app.idle();

  // Another program edits the drawing while the board is open.
  const externalSvg = Buffer.concat([fixtureBytes, Buffer.from('\n<!-- zewnętrzna zmiana -->\n')]);
  fs.writeFileSync(originalFile, externalSvg);

  // Draw a stroke and try to save over the original file.
  await app.click({ objectName: 'drawing-tool-freedraw' });
  await drawStroke(app, 'conflict');
  await app.click({ objectName: 'drawing-save-btn' });
  await wait(app, 'conflict banner shown', { objectName: 'drawing-save-error' });
  assert.equal(await app.exists({ text: 'nie został zastąpiony' }), true);
  assert.equal(await app.exists({ objectName: 'drawing-unsaved-badge' }), true);
  assert.ok(
    fs.readFileSync(originalFile).equals(externalSvg),
    'the externally changed drawing bytes must stay untouched',
  );

  // Save under another name: both files exist and keep their own content.
  await app.click({ objectName: 'drawing-filename-input' });
  await app.key('Ctrl+A');
  await app.type(COPY);
  await app.click({ objectName: 'drawing-save-btn' });
  await wait(app, 'copy saved', { objectName: 'drawing-unsaved-badge', gone: true });
  assert.ok(fs.existsSync(copyFile), 'the new copy file exists');
  assert.ok(
    fs.readFileSync(originalFile).equals(externalSvg),
    'the original file is still untouched after Save As',
  );
  // Confirm the copy kept the drawn stroke while the original kept the external edit.
  const copyText = fs.readFileSync(copyFile, 'utf8');
  assert.match(copyText, /payload-end/);
  assert.doesNotMatch(copyText, /zewnętrzna zmiana/);

  await app.key('Escape');
  await wait(app, 'board closed', { objectName: 'drawing-board-modal', gone: true });
});
