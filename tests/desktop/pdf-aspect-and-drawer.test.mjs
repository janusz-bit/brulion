// A PDF page keeps its proportions in the real app: a portrait page is taller than wide (CSS
// `aspect-ratio` is width / height; the viewer once handed it height / width and squashed every
// portrait page into a landscape box), a landscape page stays wider than tall — in the PDF tab and
// in the Attachments preview drawer. The drawer is a modal layer on <body> that says the page's
// chapter and annotations once, closes on Escape and opens the PDF in its own tab.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

// The repository's own lecture of three pages: A4 portrait, A4 landscape, A4 portrait.
const LECTURE_PDF = path.join(import.meta.dirname, '..', 'data', 'pdf', 'wyklad.pdf');
const NAME = 'Wykład żółwia.pdf';

async function seedLecture(app) {
  const vault = await app.vault();
  fs.mkdirSync(path.join(vault, 'zasoby'), { recursive: true });
  fs.copyFileSync(LECTURE_PDF, path.join(vault, 'zasoby', NAME));
  await app.writeNote('Gady.md', `# Gady\n\n- Slajdy: ![[zasoby/${NAME}]]\n`);
}

/** The geometry of the page card `n`, once the viewer has drawn it (a canvas with real size). */
async function pageBox(app, n) {
  return until(async () => {
    const [card] = await app.find({ objectName: `pdf-page-${n}` });
    const [canvas] = await app.find({ objectName: `pdf-page-canvas-${n}` });
    if (!card || !canvas || card.geometry.width < 50 || card.geometry.height < 50) return null;
    return { card: card.geometry, canvas: canvas.geometry };
  }, `page ${n} of the PDF is drawn`, 30_000);
}

function assertProportions(box, orientation, label) {
  const { width, height } = box.card;
  if (orientation === 'portrait') {
    assert.ok(height > width, `${label}: a portrait page is taller than wide (${width}×${height})`);
    // A4 is 1 : 1.414.
    assert.ok(Math.abs(height / width - 1.414) < 0.05, `${label}: A4 proportions (${width}×${height})`);
  } else {
    assert.ok(width > height, `${label}: a landscape page is wider than tall (${width}×${height})`);
    assert.ok(Math.abs(width / height - 1.414) < 0.05, `${label}: A4 proportions (${width}×${height})`);
  }
  // The bitmap is never stretched: the canvas fills the page card.
  assert.ok(
    Math.abs(box.canvas.height - box.card.height) <= 3 && Math.abs(box.canvas.width - box.card.width) <= 3,
    `${label}: the canvas fills its card (${JSON.stringify(box)})`,
  );
}

test('the PDF tab draws a portrait page taller than wide and a landscape page wider than tall', async () => {
  const app = await session.app();
  await seedLecture(app);
  await app.control.call('navigate', { route: { view: 'pdf', filePath: `zasoby/${NAME}` } });
  await app.waitFor({ route: { view: 'pdf' } });

  assertProportions(await pageBox(app, 1), 'portrait', 'page 1');
  // The scroller draws the pages it needs: page 2 of the lecture is the landscape one.
  assertProportions(await pageBox(app, 2), 'landscape', 'page 2');
  assert.equal((await app.state()).layoutHealth.overflow, false);
});

test('the Attachments preview drawer draws the page in proportion, says its footer once and opens the PDF in a tab', async () => {
  const app = await session.app();
  await seedLecture(app);
  await app.control.call('navigate', { route: 'attachments' });
  await app.waitFor({ objectName: 'attachments-view' });
  const [opener] = await until(
    async () => {
      const found = await app.find({ text: NAME, exact: true, type: 'button' });
      return found.length > 0 ? found : null;
    },
    'the attachment card is listed',
    30_000,
  );
  await app.click({ handle: opener.handle });
  await app.waitFor({ objectName: 'attachment-preview-drawer' });

  assertProportions(await pageBox(app, 1), 'portrait', 'drawer page 1');

  // The canvas viewer's status line says the page's chapter and annotations; the preview adds no
  // second one under it.
  assert.equal((await app.find({ objectName: 'pdf-status' })).length, 1);
  assert.equal(await app.exists({ objectName: 'pdf-preview-meta' }), false);
  const state = await app.state();
  assert.equal(state.layoutHealth.overflow, false, JSON.stringify(state.layoutHealth.findings));

  // "Show in system" stays; "Open PDF" opens the viewer's own tab and closes the drawer.
  assert.equal(await app.exists({ objectName: 'pdf-open-external' }), true);
  await app.click({ objectName: 'pdf-open-in-tab' });
  await app.waitFor({ route: { view: 'pdf' } });
  await app.waitFor({ objectName: 'attachment-preview-drawer', gone: true });
  assertProportions(await pageBox(app, 1), 'portrait', 'tab page 1');
  assert.deepEqual((await app.state()).openPopups, []);
});

test('Escape closes the Attachments preview drawer', async () => {
  const app = await session.app();
  await seedLecture(app);
  await app.control.call('navigate', { route: 'attachments' });
  await app.waitFor({ objectName: 'attachments-view' });
  const [opener] = await until(
    async () => {
      const found = await app.find({ text: NAME, exact: true, type: 'button' });
      return found.length > 0 ? found : null;
    },
    'the attachment card is listed',
    30_000,
  );
  await app.click({ handle: opener.handle });
  await app.waitFor({ objectName: 'attachment-preview-drawer' });
  await app.key('Escape');
  await app.waitFor({ objectName: 'attachment-preview-drawer', gone: true });
});
