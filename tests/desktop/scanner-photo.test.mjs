// SPDX-License-Identifier: MIT
//
// The scanner's stage in the real app. A photo of 1500x2000 was drawn wider than its frame was high,
// cut off, with the lower corners far below it; and what lay under the corners was the straightened
// page, not the photo they are shares of. The whole photo is in the stage now, the corners the Rust
// core finds stand on the sheet, and a corner dragged to a place of the photo is saved as that place.
// What is saved is the page the thumbnail shows: straightened, in its look, all pages in order. (The
// PDF kept the box around the corners, desk and all, in the photo's colours.)
//
// Linux only: the picture comes through the system's file chooser, which is pressed and typed into
// with X11 input (the remote control's input stays inside the page).
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';
import { grayBlocks, jpegFrame, jpegsInPdf } from './lib/jpeg.mjs';
import { decodePng } from './lib/png.mjs';
import { encodePng, X11Client } from './lib/x11.mjs';

const session = useApp({ after, afterEach }, { setup: true });
const skip = process.platform === 'linux' ? false : 'the file chooser is driven with X11 input';
let activeApp = null;

/** Discards any open unsaved scan so subsequent tests start from an empty scanner. */
async function discardScanner(app) {
  if (!app) return;
  if (!(await app.exists({ objectName: 'scan-view' }))) return;
  if (!(await app.exists({ objectName: 'scan-discard-confirm' }))) {
    await app.click({ objectName: 'scan-close-btn' });
  }
  if (await app.exists({ objectName: 'scan-discard-confirm' })) {
    await app.click({ text: 'Odrzuć', exact: true });
  }
  await app.waitFor({ objectName: 'scan-view', gone: true });
}

afterEach(async () => {
  const app = activeApp;
  activeApp = null;
  try {
    await discardScanner(app);
  } catch {
    // The app may already have exited after a failed test.
  }
});

/** Where the sheet lies on the drawn photo, in shares of the photo. */
const SHEET = [
  ['tl', 0.2, 0.25],
  ['tr', 0.8, 0.25],
  ['br', 0.8, 0.75],
  ['bl', 0.2, 0.75],
];
/** Where the corners are dragged to: another rectangle than the sheet's. */
const DRAGGED = [
  ['tl', 0.1, 0.1],
  ['tr', 0.9, 0.1],
  ['br', 0.9, 0.6],
  ['bl', 0.1, 0.6],
];
const PHOTOS = { upright: { width: 1500, height: 2000 }, lying: { width: 2000, height: 1500 } };

/** A white sheet on a dark desk. */
function drawnPhoto({ width, height }) {
  const rgba = Buffer.alloc(width * height * 4, Buffer.from([48, 44, 40, 255]));
  for (let y = height * 0.25; y < height * 0.75; y += 1) {
    rgba.fill(Buffer.from([244, 242, 236, 255]), (y * width + width * 0.2) * 4, (y * width + width * 0.8) * 4);
  }
  return encodePng(width, height, rgba);
}

/** Chooses `file` for the scanner, as a person does: the button, then the path in the chooser. */
async function chooseFile(app, file) {
  await app.control.call('command', { id: 'scan-open' });
  await app.waitFor({ objectName: 'scan-stage' });
  const button = await app.restingBox({ objectName: 'scan-import-btn' });
  const { window } = await app.state();
  const x11 = await X11Client.connect();
  try {
    const origin = await x11.positionOfWindow(window.width, window.height);
    await x11.warpPointer(
      Math.round(origin.x + button.x + button.width / 2),
      Math.round(origin.y + button.y + button.height / 2),
    );
    await x11.watchSubstructure();
    const opened = () => x11.waitForMappedWindow({ minWidth: 300, minHeight: 200 });
    // A real click: the engine opens a chooser for a person's gesture alone.
    const [chooser] = await Promise.all([opened(), x11.click()]);
    let another = false;
    opened().then(
      () => (another = true),
      () => {},
    );
    // The keys go to the window under the pointer.
    await x11.warpPointer(Math.min(x11.width - 2, chooser.x + 200), Math.min(x11.height - 2, chooser.y + 200));
    await until(
      async () => {
        // Typed only while the chooser is there: keys that come once it has closed go to the app,
        // where "i" opens a chooser again.
        if (!(await x11.isShown(chooser.windowId))) return true;
        // Ctrl+L opens the chooser's field for a path, once it has drawn itself.
        await x11.pressKeys('Control+l');
        await sleep(300);
        await x11.typeText(file);
        await sleep(300);
        await x11.pressKeys('Enter');
        return until(async () => !(await x11.isShown(chooser.windowId)), 'the chooser closes', 3_000);
      },
      'the file chooser took the path',
      30_000,
    );
    await x11.warpPointer(x11.width - 1, 0);
    assert.equal(another, false, 'the path was typed into the chooser alone: no second chooser was opened');
  } finally {
    x11.close();
  }
}

/** Writes `bytes` beside the profile and gives them to the scanner of a fresh window. */
async function importInto(size, name, bytes) {
  const app = await session.restart(['--size', size]);
  activeApp = app;
  const file = path.join(app.profile.base, name);
  fs.writeFileSync(file, bytes);
  await chooseFile(app, file);
  return app;
}

const boxOf = (app, objectName) => app.restingBox({ objectName });

/** Where each handle's middle is, in shares of the photo as it is drawn. */
async function handleShares(app) {
  const photo = await boxOf(app, 'scan-photo');
  const shares = {};
  for (const [corner] of SHEET) {
    const handle = await boxOf(app, `scan-handle-${corner}`);
    shares[corner] = [
      (handle.x + handle.width / 2 - photo.x) / photo.width,
      (handle.y + handle.height / 2 - photo.y) / photo.height,
    ];
  }
  return { photo, shares };
}

function assertShares(shares, expected, slack, label) {
  for (const [corner, x, y] of expected) {
    const [atX, atY] = shares[corner];
    assert.ok(
      Math.abs(atX - x) <= slack && Math.abs(atY - y) <= slack,
      `${label}: handle ${corner} stands at ${atX.toFixed(3)},${atY.toFixed(3)} of the photo, not ${x},${y}`,
    );
  }
}

/** The whole photo is drawn inside the stage, in its own shape, with the handles inside, too. */
async function assertFramed(app, ratio, label) {
  const stage = await boxOf(app, 'scan-stage');
  const boxes = [['photo', await boxOf(app, 'scan-photo')]];
  for (const [corner] of SHEET) boxes.push([`handle ${corner}`, await boxOf(app, `scan-handle-${corner}`)]);
  for (const [name, box] of boxes) {
    assert.ok(
      box.x >= stage.x - 1 &&
        box.y >= stage.y - 1 &&
        box.x + box.width <= stage.x + stage.width + 1 &&
        box.y + box.height <= stage.y + stage.height + 1,
      `${label}: the ${name} is inside the stage: ${JSON.stringify(box)} in ${JSON.stringify(stage)}`,
    );
  }
  const [, photo] = boxes[0];
  assert.ok(
    Math.abs(photo.width / photo.height / ratio - 1) < 0.02,
    `${label}: the photo keeps its shape: ${photo.width}x${photo.height} for ${ratio}`,
  );
}

/**
 * What is drawn under each handle is the photo's sheet: the desk just outside the corner the handle
 * stands on, the sheet just inside it.
 */
async function assertSheetUnderHandles(app, label) {
  const picture = path.join(app.profile.base, 'stage.png');
  await app.screenshot(picture);
  const { width, channels, data } = decodePng(fs.readFileSync(picture));
  const lightness = (x, y) => {
    const at = (Math.round(y) * width + Math.round(x)) * channels;
    return (data[at] + data[at + 1] + data[at + 2]) / 3;
  };
  const outward = { tl: [-1, -1], tr: [1, -1], br: [1, 1], bl: [-1, 1] };
  for (const [corner, [dx, dy]] of Object.entries(outward)) {
    const handle = await boxOf(app, `scan-handle-${corner}`);
    const [x, y] = [handle.x + handle.width / 2, handle.y + handle.height / 2];
    const [outside, inside] = [lightness(x + 22 * dx, y + 22 * dy), lightness(x - 22 * dx, y - 22 * dy)];
    assert.ok(outside < 100 && inside > 180, `${label}: handle ${corner} is on a corner of the sheet (${outside} outside, ${inside} inside)`);
  }
}

/** Saves the scan and gives the pictures its PDF holds. */
async function savedPages(app) {
  const pdfs = () => fs.readdirSync(app.profile.vault, { recursive: true }).filter((entry) => entry.endsWith('.pdf'));
  const before = new Set(pdfs());
  await app.click({ objectName: 'scan-save-btn' });
  await app.waitFor({ objectName: 'scan-view', gone: true }, 60_000);
  const name = await until(async () => pdfs().find((entry) => !before.has(entry)), 'the scan is saved in the notebook');
  return jpegsInPdf(fs.readFileSync(path.join(app.profile.vault, name)));
}

/**
 * A gray page is paper up to its four corners, with nothing dark on it but the mark around `mark`:
 * no desk was kept, and none of the page was cut off. (Gray looks make a dark place as large as the
 * desk white, but not where it meets the paper.)
 */
function assertPaperWithMark(page, [markX, markY], radius, label) {
  for (const [x, y] of [[0.02, 0.02], [0.98, 0.02], [0.98, 0.98], [0.02, 0.98]]) {
    assert.ok(page.at(x, y) > 200, `${label}: the page's corner at ${x},${y} is ${page.at(x, y)}`);
  }
  assert.ok(page.at(markX, markY) < 100, `${label}: the mark at ${markX},${markY} is ${page.at(markX, markY)}`);
  const columns = Math.ceil(page.width / 8);
  const stray = page.means.flatMap((mean, i) => {
    const x = ((i % columns) * 8 + 4) / page.width;
    const y = (Math.floor(i / columns) * 8 + 4) / page.height;
    const inside = Math.min(x, y, 1 - x, 1 - y) > 0.02;
    return mean < 150 && inside && Math.hypot(x - markX, y - markY) > radius ? [`${x.toFixed(2)},${y.toFixed(2)}`] : [];
  });
  assert.deepEqual(stray, [], `${label}: nothing dark is anywhere else`);
}

for (const size of ['1200x800', '412x915']) {
  for (const [shape, { width, height }] of Object.entries(PHOTOS)) {
    test(`${size}, a photo ${shape}: the whole photo, its corners on the sheet, dragged and saved`, { skip }, async () => {
      const app = await importInto(size, `photo-${shape}.png`, drawnPhoto({ width, height }));
      await app.waitFor({ objectName: 'scan-handle-br' }, 30_000);
      const label = `${size}, ${shape}`;

      // The corners the core found, on the photo they are shares of.
      await until(
        async () => assertShares((await handleShares(app)).shares, SHEET, 0.03, label) ?? true,
        `${label}: the found corners stand on the sheet`,
      );
      await assertFramed(app, width / height, label);
      await assertSheetUnderHandles(app, label);

      // Turned by a quarter, the photo is still whole and the handles go with it.
      await app.click({ objectName: 'scan-rotate-right-btn' });
      const turned = SHEET.map(([corner, x, y]) => [corner, 1 - y, x]);
      await until(
        async () => assertShares((await handleShares(app)).shares, turned, 0.03, `${label}, turned`) ?? true,
        `${label}: the handles turned with the photo`,
      );
      await assertFramed(app, height / width, `${label}, turned`);
      await app.click({ objectName: 'scan-rotate-left-btn' });

      for (const [corner, x, y] of DRAGGED) {
        const { photo } = await handleShares(app);
        await app.control.call('drag', {
          from: { objectName: `scan-handle-${corner}` },
          to: { x: Math.round(photo.x + x * photo.width), y: Math.round(photo.y + y * photo.height) },
        });
      }
      assertShares((await handleShares(app)).shares, DRAGGED, 0.01, `${label}, dragged`);

      // The corners span 0.8 of the photo's width and half its height.
      const [page, ...more] = await savedPages(app);
      assert.equal(more.length, 0);
      const saved = jpegFrame(page);
      assert.ok(
        Math.abs(saved.width - 0.8 * width) <= 0.03 * width && Math.abs(saved.height - 0.5 * height) <= 0.03 * height,
        `${label}: the saved page is ${saved.width}x${saved.height} of a photo of ${width}x${height}`,
      );
    });
  }
}

test('a page kept at once: its thumbnail is the straightened page, not the photo', { skip }, async () => {
  const app = await importInto('1200x800', 'photo-kept.png', drawnPhoto(PHOTOS.upright));
  await app.waitFor({ objectName: 'scan-keep-page-btn' }, 30_000);
  // At once: the corners may still be searched for, and no preview is made yet.
  await app.click({ objectName: 'scan-keep-page-btn' });
  const picture = path.join(app.profile.base, 'thumb.png');
  await until(async () => {
    const thumb = await boxOf(app, 'scan-thumb-btn-0');
    await app.screenshot(picture);
    const { width, channels, data } = decodePng(fs.readFileSync(picture));
    // Near the thumbnail's left edge the photo shows the dark desk, the straightened page its paper.
    const at = (Math.round(thumb.y + thumb.height / 2) * width + Math.round(thumb.x + thumb.width * 0.08)) * channels;
    assert.ok((data[at] + data[at + 1] + data[at + 2]) / 3 > 180, `the thumbnail's edge is ${data[at]},${data[at + 1]},${data[at + 2]}`);
    return true;
  }, 'the thumbnail shows the page');
});

test('a picture that cannot be read is said so by name and leaves no page', { skip }, async () => {
  const app = await importInto('1200x800', 'broken.png', Buffer.from('not a picture'));
  await app.waitFor({ text: 'Pominięto broken.png: nie udało się odczytać obrazu' });
  await app.waitFor({ objectName: 'scan-photo', gone: true });
  assert.equal(await app.exists({ objectName: 'scan-thumb-btn-0' }), false, 'no page is left');
});

test('a coloured sheet lying askew is saved straightened, in black and white, beside a page turned', { skip }, async () => {
  const [width, height] = [1000, 1400];
  // Clockwise from the top left: a sheet whose sides are not the photo's.
  const corners = [[260, 170], [860, 290], [740, 1210], [120, 1080]];
  const inside = (x, y, inset) =>
    corners.every(([ax, ay], i) => {
      const [bx, by] = corners[(i + 1) % 4];
      return ((bx - ax) * (y - ay) - (by - ay) * (x - ax)) / Math.hypot(bx - ax, by - ay) > inset;
    });
  const rgba = Buffer.alloc(width * height * 4, Buffer.from([70, 40, 25, 255]));
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      if (!inside(x, y, 0)) continue;
      // Yellow paper with a dark red mark near its top left corner.
      const mark = Math.hypot(x - 340, y - 290) < 28; // (under a percent of the sheet)
      rgba.set(mark ? [120, 10, 10] : [238, 214, 120], (y * width + x) * 4);
    }
  }
  const photo = encodePng(width, height, rgba);
  const app = await importInto('1200x800', 'zolta-kartka.png', photo);
  await app.waitFor({ objectName: 'scan-handle-br' }, 30_000);
  const found = corners.map(([x, y], i) => [SHEET[i][0], x / width, y / height]);
  await until(async () => assertShares((await handleShares(app)).shares, found, 0.03, 'askew') ?? true, 'the corners are on the sheet');
  await app.click({ objectName: 'scan-look-bw' });
  await app.click({ objectName: 'scan-keep-page-btn' });

  // The same photo again, gray and turned; it is not kept by hand.
  const second = path.join(app.profile.base, 'druga.png');
  fs.writeFileSync(second, photo);
  await chooseFile(app, second);
  await app.waitFor({ objectName: 'scan-handle-br' }, 30_000);
  await until(async () => assertShares((await handleShares(app)).shares, found, 0.03, 'askew') ?? true, 'the corners are on the sheet');
  await app.click({ objectName: 'scan-look-gray' });
  await app.click({ objectName: 'scan-rotate-right-btn' });

  const pages = (await savedPages(app)).map(grayBlocks);
  assert.equal(pages.length, 2, 'both pages are in the PDF');
  const [ink, turned] = pages;
  assertPaperWithMark(ink, [0.17, 0.1], 0.15, 'black and white');
  assertPaperWithMark(turned, [0.9, 0.17], 0.15, 'gray, turned');
  // Ink and paper only; the blocks at the round mark's edge hold both.
  const between = ink.means.filter((v) => v > 30 && v < 225).length;
  assert.ok(between < ink.means.length * 0.02, `${between} of ${ink.means.length} blocks are neither ink nor paper`);
  assert.ok(ink.width < ink.height && turned.width > turned.height, 'the second page alone was turned');
});

test('a photo turned by its EXIF data is saved as it was shown, whatever the turn', { skip }, async () => {
  // The sheet lies off the middle of the photo, its mark near the corner that is at the top left in
  // the file. Where that corner is when the photo is shown:
  const shown = { 2: 'tr', 3: 'br', 4: 'bl', 5: 'tl', 6: 'tr', 7: 'br', 8: 'bl' };
  const jpeg = fs.readFileSync(new URL('./fixtures/sheet-exif.jpg', import.meta.url));
  const tag = jpeg.indexOf(Buffer.from([0x01, 0x12, 0x00, 0x03]));
  assert.ok(tag > 0, 'the photo says how it is turned');
  let app;
  for (const orientation of Object.keys(shown)) {
    jpeg.writeUInt16BE(Number(orientation), tag + 8);
    const name = `exif-${orientation}.jpg`;
    if (!app) app = await importInto('1200x800', name, jpeg);
    else {
      fs.writeFileSync(path.join(app.profile.base, name), jpeg);
      await chooseFile(app, path.join(app.profile.base, name));
    }
    await app.waitFor({ objectName: 'scan-handle-br' }, 30_000);
    await app.click({ objectName: 'scan-look-gray' });
    // The corners are found before the page is left: it would find them later just as well.
    await until(async () => (await handleShares(app)).shares.tl[0] > 0.1, `${orientation}: the corners are found`);
    await app.click({ objectName: 'scan-keep-page-btn' });
  }
  const pages = (await savedPages(app)).map(grayBlocks);
  assert.equal(pages.length, 7);
  const places = { tl: [0.2, 0.2], tr: [0.8, 0.2], br: [0.8, 0.8], bl: [0.2, 0.8] };
  Object.entries(shown).forEach(([orientation, corner], i) => {
    const page = pages[i];
    const label = `orientation ${orientation}`;
    assertPaperWithMark(page, places[corner], 0.08, label);
    assert.equal(page.width < page.height, Number(orientation) >= 5, `${label}: ${page.width}x${page.height}`);
  });
});

test('an unsaved scan page is restored across an app restart until saved or discarded', { skip }, async () => {
  const first = await importInto('1200x800', 'photo-draft.png', drawnPhoto(PHOTOS.upright));
  await first.waitFor({ objectName: 'scan-handle-br' }, 30_000);
  await until(
    async () => assertShares((await handleShares(first)).shares, SHEET, 0.03, 'draft before restart') ?? true,
    'draft before restart: the found corners stand on the sheet',
  );
  await first.click({ objectName: 'scan-look-bw' });
  await first.click({ objectName: 'scan-keep-page-btn' });
  await first.waitFor({ objectName: 'scan-thumb-btn-0' });

  // Restart without saving or discarding: the unsaved page is restored from IndexedDB.
  const restored = await session.restart(['--size', '1200x800']);
  activeApp = restored;
  await restored.control.call('command', { id: 'scan-open' });
  await restored.waitFor({ objectName: 'scan-stage' });
  await restored.waitFor({ text: 'Przywrócono niezapisany skan' });
  await restored.waitFor({ objectName: 'scan-thumb-btn-0' });
  await restored.waitFor({ objectName: 'scan-import-btn' });

  const [page, ...more] = await savedPages(restored);
  assert.equal(more.length, 0, 'the restored page alone was saved');
  const saved = jpegFrame(page);
  assert.ok(
    Math.abs(saved.width - 0.6 * PHOTOS.upright.width) <= 0.05 * PHOTOS.upright.width &&
      Math.abs(saved.height - 0.5 * PHOTOS.upright.height) <= 0.05 * PHOTOS.upright.height,
    `restored page kept its detected sheet corners: ${saved.width}x${saved.height}`,
  );

  // After saving, a subsequent restart opens an empty scanner.
  const fresh = await session.restart(['--size', '1200x800']);
  activeApp = fresh;
  await fresh.control.call('command', { id: 'scan-open' });
  await fresh.waitFor({ objectName: 'scan-stage' });
  await fresh.waitFor({ objectName: 'scan-import-btn' });
  await sleep(300);
  assert.equal(await fresh.exists({ objectName: 'scan-thumb-btn-0' }), false, 'saved scan is not restored again');
  assert.equal(await fresh.exists({ objectName: 'scan-photo' }), false, 'fresh scanner opens in capture mode');
});
