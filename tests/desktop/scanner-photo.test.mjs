// SPDX-License-Identifier: MIT
//
// The scanner's stage in the real app. A photo of 1500x2000 was drawn wider than its frame was high,
// cut off, with the lower corners far below it; and what lay under the corners was the straightened
// page, not the photo they are shares of. The whole photo is in the stage now, the corners the Rust
// core finds stand on the sheet, and a corner dragged to a place of the photo is saved as that place.
//
// Linux only: the picture comes through the system's file chooser, which is pressed and typed into
// with X11 input (the remote control's input stays inside the page).
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';
import { decodePng } from './lib/png.mjs';
import { encodePng, X11Client } from './lib/x11.mjs';

const session = useApp({ after, afterEach }, { setup: true });
const skip = process.platform === 'linux' ? false : 'the file chooser is driven with X11 input';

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

/** The width and height of the first JPEG inside `bytes` (a PDF keeps its pages' as they are). */
function jpegSize(bytes) {
  let at = bytes.indexOf(Buffer.from([0xff, 0xd8, 0xff]));
  assert.ok(at >= 0, 'the PDF holds a JPEG');
  at += 2;
  while (bytes[at] === 0xff) {
    const marker = bytes[at + 1];
    if (marker >= 0xc0 && marker <= 0xc3) {
      return { height: bytes.readUInt16BE(at + 5), width: bytes.readUInt16BE(at + 7) };
    }
    at += 2 + bytes.readUInt16BE(at + 2);
  }
  throw new Error('no size in the JPEG');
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

      const pdfs = () =>
        fs.readdirSync(app.profile.vault, { recursive: true }).filter((entry) => entry.endsWith('.pdf'));
      const before = new Set(pdfs());
      await app.click({ objectName: 'scan-save-btn' });
      await app.waitFor({ objectName: 'scan-view', gone: true });
      const name = await until(async () => pdfs().find((entry) => !before.has(entry)), 'the scan is saved in the notebook');
      const pdf = fs.readFileSync(path.join(app.profile.vault, name));
      // The corners span 0.8 of the photo's width and half its height.
      const saved = jpegSize(pdf);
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
