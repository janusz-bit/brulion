// A PDF page keeps its proportions in the real app: a portrait page is taller than wide (CSS
// `aspect-ratio` is width / height; the viewer once handed it height / width and squashed every
// portrait page into a landscape box) — in the PDF tab and in the Attachments preview drawer. The
// drawer says the page's chapter and annotations once, opens the PDF in its own tab and closes on
// Escape. (A landscape page is covered by `PdfViewer.test.tsx`: `pdf_render_page` reports every
// page as A4 portrait unless the page is a scan, so the real app has no landscape page to show.)
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

// The repository's own lecture of three pages (the first one A4 portrait).
const LECTURE_PDF = path.join(import.meta.dirname, '..', 'data', 'pdf', 'wyklad.pdf');
const NAME = 'Wykład żółwia.pdf';

async function seedLecture(app) {
  const vault = await app.vault();
  fs.mkdirSync(path.join(vault, 'zasoby'), { recursive: true });
  fs.copyFileSync(LECTURE_PDF, path.join(vault, 'zasoby', NAME));
  await app.writeNote('Gady.md', `# Gady\n\n- Slajdy: ![[zasoby/${NAME}]]\n`);
}

/**
 * The geometry of the page card `n` and of its canvas once the page is drawn (until then the card has
 * the proportions of A4, whatever the page's own are): both of one moment, for the card takes its width
 * in steps as the pane is laid out.
 */
async function pageBox(app, n) {
  await app.waitFor({ objectName: `pdf-page-${n}` }, 30_000);
  await app.idle();
  return until(async () => {
    const [shown] = await app.find({ objectName: `pdf-page-${n}` });
    if (!shown) return null;
    const { root: card } = await app.control.call('inspect', { handle: shown.handle, depth: 1 });
    const canvas = card.children?.find(({ objectName }) => objectName === `pdf-page-canvas-${n}`);
    if (!canvas || card.geometry.width < 50 || card.geometry.height < 50) return null;
    return { card: card.geometry, canvas: canvas.geometry };
  }, `page ${n} of the PDF has its size`, 30_000);
}

function assertPortrait(box, label) {
  const { width, height } = box.card;
  assert.ok(height > width, `${label}: a portrait page is taller than wide (${width}×${height})`);
  // A4 is 1 : 1.414.
  assert.ok(Math.abs(height / width - 1.414) < 0.05, `${label}: A4 proportions (${width}×${height})`);
  // The bitmap is never stretched: the canvas fills the page card.
  assert.ok(
    Math.abs(box.canvas.height - box.card.height) <= 3 && Math.abs(box.canvas.width - box.card.width) <= 3,
    `${label}: the canvas fills its card (${JSON.stringify(box)})`,
  );
}

test('the PDF tab draws a portrait page taller than wide', async () => {
  const app = await session.app();
  await seedLecture(app);
  await app.control.call('navigate', { route: { view: 'pdf', filePath: `zasoby/${NAME}` } });
  await app.waitFor({ route: { view: 'pdf' } });

  assertPortrait(await pageBox(app, 1), 'page 1');
  assert.equal((await app.state()).layoutHealth.overflow, false);
});

test('app open on a PDF opens the PDF viewer instead of editable page bytes', async () => {
  const app = await session.app();
  await seedLecture(app);
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });

  const opened = await app.control.call('open', { ref: NAME });
  assert.deepEqual(opened.route, { view: 'pdf', path: `zasoby/${NAME}` });
  await app.waitFor({ route: { view: 'pdf' } });
  assertPortrait(await pageBox(app, 1), 'app open page 1');
  assert.equal(await app.exists({ text: '%PDF-' }), false);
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

  assertPortrait(await pageBox(app, 1), 'drawer page 1');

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
  assertPortrait(await pageBox(app, 1), 'tab page 1');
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
