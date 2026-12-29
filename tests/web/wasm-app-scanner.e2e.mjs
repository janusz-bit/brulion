// SPDX-License-Identifier: MIT
// Browser WASM E2E tests for the document scanner stage, rotation, corner handles, camera
// preview framing, PDF export thumbnails, and unreadable image handling.
import { test, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { jpegFrame, jpegsInPdf } from '../desktop/lib/jpeg.mjs';
import { attachErrorCollectors, startWasmSiteServer } from './lib/wasm-app-helpers.mjs';

let siteServer;
let baseUrl;

test.beforeAll(async () => {
  siteServer = await startWasmSiteServer();
  baseUrl = siteServer.baseUrl;
});

test.afterAll(async () => {
  await siteServer?.close();
});

// ---- The scanner's stage -----------------------------------------------------------------------
//
// The corners are shares of the photo, and the outline and the handles are placed by shares of the
// frame around it: the frame has to be the photo as it is drawn, no less (the lower corners were cut
// off) and no more (every corner would be shifted).

/** Where the sheet lies on the drawn photo, in shares of the photo. */
const SHEET = { left: 0.2, right: 0.8, top: 0.3, bottom: 0.7 };
const SHEET_CORNERS = {
  tl: { x: SHEET.left, y: SHEET.top },
  tr: { x: SHEET.right, y: SHEET.top },
  br: { x: SHEET.right, y: SHEET.bottom },
  bl: { x: SHEET.left, y: SHEET.bottom },
};
/** A mark in each corner of the sheet, so that the saved page tells which way it was cut. */
const SHEET_MARKS = { tl: [224, 0, 0], tr: [0, 160, 0], br: [0, 0, 224], bl: [224, 176, 0] };

const SCAN_SHAPES = {
  upright: { width: 3000, height: 4000 },
  lying: { width: 4000, height: 3000 },
};

/** A sheet with a Polish word on a dark desk, drawn in the page: nothing real is photographed. */
async function drawnPhoto(page, { width, height }, marks = SHEET_MARKS) {
  const dataUrl = await page.evaluate(
    ({ width, height, sheet, marks }) => {
      const canvas = document.createElement('canvas');
      canvas.width = width;
      canvas.height = height;
      const ctx = canvas.getContext('2d');
      ctx.fillStyle = '#303030';
      ctx.fillRect(0, 0, width, height);
      const x = sheet.left * width;
      const y = sheet.top * height;
      const w = (sheet.right - sheet.left) * width;
      const h = (sheet.bottom - sheet.top) * height;
      ctx.fillStyle = '#ffffff';
      ctx.fillRect(x, y, w, h);
      const side = Math.min(w, h) * 0.12;
      const corners = { tl: [x, y], tr: [x + w - side, y], br: [x + w - side, y + h - side], bl: [x, y + h - side] };
      for (const [corner, [cx, cy]] of Object.entries(corners)) {
        if (!marks[corner]) continue;
        ctx.fillStyle = `rgb(${marks[corner].join(',')})`;
        ctx.fillRect(cx, cy, side, side);
      }
      ctx.fillStyle = '#000000';
      ctx.font = `bold ${Math.round(w / 8)}px sans-serif`;
      ctx.textAlign = 'center';
      ctx.fillText('ZAŻÓŁĆ', x + w / 2, y + h / 2);
      return canvas.toDataURL('image/png');
    },
    { width, height, sheet: SHEET, marks },
  );
  return {
    name: `zdjęcie-żółtej-kartki-${width}x${height}.png`,
    mimeType: 'image/png',
    buffer: Buffer.from(dataUrl.split(',')[1], 'base64'),
  };
}

async function openScanner(page) {
  await page.keyboard.press('Control+k');
  const input = page.locator('input.palette-input');
  await expect(input).toBeVisible();
  await input.fill('Zeskanuj dokument');
  await page.locator('.palette-list [role="option"]').filter({ hasText: 'Zeskanuj dokument' }).first().click();
  await expect(page.getByTestId('scan-view')).toBeVisible();
}

/** Where a point of the photo is drawn once the photo is turned clockwise by `turn` degrees. */
function turnedPoint({ x, y }, turn) {
  if (turn === 90) return { x: 1 - y, y: x };
  return { x, y };
}

/** The stage, the photo, its frame and the handles, as they are laid out. */
function scanStageLayout(page) {
  return page.evaluate(() => {
    const box = (el) => {
      const { left, top, right, bottom, width, height } = el.getBoundingClientRect();
      return { left, top, right, bottom, width, height };
    };
    const photo = document.querySelector('[data-testid="scan-photo"]');
    const stage = document.querySelector('[data-testid="scan-stage"]');
    const handles = {};
    for (const corner of ['tl', 'tr', 'br', 'bl']) {
      const handle = document.querySelector(`[data-testid="scan-handle-${corner}"]`);
      const rect = box(handle);
      const x = rect.left + rect.width / 2;
      const y = rect.top + rect.height / 2;
      handles[corner] = { ...rect, x, y, reachable: document.elementFromPoint(x, y) === handle };
    }
    return {
      stage: box(stage),
      frame: box(photo.parentElement),
      photo: box(photo),
      natural: { width: photo.naturalWidth, height: photo.naturalHeight },
      handles,
    };
  });
}

/** The whole photo is in the stage, the frame is exactly it, and the handles are inside. */
async function expectWholePhotoFramed(page, shape, turn, label) {
  const { width, height } = turn === 90 ? { width: shape.height, height: shape.width } : shape;
  let layout;
  await expect(async () => {
    layout = await scanStageLayout(page);
    const { stage, frame, photo, handles } = layout;
    for (const side of ['left', 'top', 'right', 'bottom']) {
      expect(Math.abs(photo[side] - frame[side]), `${label}: the frame's ${side} edge is the photo's`).toBeLessThanOrEqual(1);
    }
    expect(Math.abs(photo.width / photo.height / (width / height) - 1), `${label}: the drawn photo keeps its shape`).toBeLessThan(0.02);
    expect(Math.max(photo.width, photo.height), `${label}: the photo is large enough to work on`).toBeGreaterThan(120);
    for (const [corner, handle] of Object.entries(handles)) {
      for (const side of ['left', 'top']) {
        expect(handle[side], `${label}: handle ${corner} inside the stage's ${side} edge`).toBeGreaterThanOrEqual(stage[side]);
      }
      for (const side of ['right', 'bottom']) {
        expect(handle[side], `${label}: handle ${corner} inside the stage's ${side} edge`).toBeLessThanOrEqual(stage[side]);
      }
      expect(handle.reachable, `${label}: a press on handle ${corner} reaches it`).toBe(true);
    }
    expect(photo.left, `${label}: photo inside the stage`).toBeGreaterThanOrEqual(stage.left);
    expect(photo.top, `${label}: photo inside the stage`).toBeGreaterThanOrEqual(stage.top);
    expect(photo.right, `${label}: photo inside the stage`).toBeLessThanOrEqual(stage.right);
    expect(photo.bottom, `${label}: photo inside the stage`).toBeLessThanOrEqual(stage.bottom);
    // The photo itself, not a cut of it: the corners are shares of it.
    expect(layout.natural, `${label}: the picture in the stage is the photo`).toEqual(shape);
  }).toPass({ timeout: 5_000 });
  return layout;
}

/** While a handle is dragged the loupe is whole, and not under the finger. */
async function expectWholeLoupe(page, finger, label) {
  const loupe = page.getByTestId('scan-loupe');
  await expect(loupe).toBeVisible();
  const { box, stage, view } = await loupe.evaluate((el) => {
    const rect = (of) => {
      const { left, top, right, bottom } = of.getBoundingClientRect();
      return { left, top, right, bottom };
    };
    return {
      box: rect(el),
      stage: rect(document.querySelector('[data-testid="scan-stage"]')),
      view: { left: 0, top: 0, right: window.innerWidth, bottom: window.innerHeight },
    };
  });
  for (const around of [stage, view]) {
    expect(box.left >= around.left && box.top >= around.top && box.right <= around.right && box.bottom <= around.bottom, `${label}: the loupe ${JSON.stringify(box)} is whole in ${JSON.stringify(around)}`).toBe(true);
  }
  const under = finger.x >= box.left && finger.x <= box.right && finger.y >= box.top && finger.y <= box.bottom;
  expect(under, `${label}: the finger is not on the loupe`).toBe(false);
}

/** Drags every handle onto the sheet's corner as the stage draws it. */
async function dragCornersOntoSheet(page, turn, label) {
  for (const corner of ['tl', 'tr', 'br', 'bl']) {
    const { frame, handles } = await scanStageLayout(page);
    const at = turnedPoint(SHEET_CORNERS[corner], turn);
    const target = { x: frame.left + at.x * frame.width, y: frame.top + at.y * frame.height };
    await page.mouse.move(handles[corner].x, handles[corner].y);
    await page.mouse.down();
    await page.mouse.move(target.x, target.y, { steps: 5 });
    await expectWholeLoupe(page, target, `${label}, handle ${corner}`);
    await page.mouse.up();
    const after = (await scanStageLayout(page)).handles[corner];
    expect(Math.hypot(after.x - target.x, after.y - target.y), `${label}: handle ${corner} is where it was dragged`).toBeLessThanOrEqual(1.5);
  }
}

/** Saves the scan and gives the pictures the downloaded PDF holds: its pages, as they are. */
async function savedScanJpegs(page) {
  const [download] = await Promise.all([
    page.waitForEvent('download'),
    page.getByTestId('scan-save-btn').click(),
  ]);
  expect(download.suggestedFilename()).toMatch(/\.pdf$/);
  return jpegsInPdf(readFileSync(await download.path()));
}

/** Reads a page of the PDF back: its size and the colour just inside each of its corners. */
function scanPageColours(page, jpegBytes) {
  const jpeg = jpegBytes.toString('base64');
  return page.evaluate(async (data) => {
    const image = new Image();
    image.src = `data:image/jpeg;base64,${data}`;
    await image.decode();
    const canvas = document.createElement('canvas');
    canvas.width = image.naturalWidth;
    canvas.height = image.naturalHeight;
    const ctx = canvas.getContext('2d');
    ctx.drawImage(image, 0, 0);
    const inset = Math.round(Math.min(canvas.width, canvas.height) * 0.05);
    const at = (x, y) => [...ctx.getImageData(x, y, 1, 1).data].slice(0, 3);
    return {
      width: canvas.width,
      height: canvas.height,
      tl: at(inset, inset),
      tr: at(canvas.width - inset, inset),
      br: at(canvas.width - inset, canvas.height - inset),
      bl: at(inset, canvas.height - inset),
    };
  }, jpeg);
}

/** Nothing of the scanner lies over anything else, and each of its controls can be brought up. */
async function expectScannerPartsApart(page, label) {
  const overlaps = await page.evaluate(() => {
    const found = [];
    const parts = [
      '.scan-view__head',
      '.scan-stage',
      '.scan-toolrow, .scan-capturebar',
      '.scan-side',
      '.scan-filmstrip',
      '.scan-view__foot',
    ]
      .map((selector) => [selector, document.querySelector(selector)])
      .filter(([, el]) => el);
    for (let i = 0; i < parts.length; i += 1) {
      for (let j = i + 1; j < parts.length; j += 1) {
        const a = parts[i][1].getBoundingClientRect();
        const b = parts[j][1].getBoundingClientRect();
        const x = Math.min(a.right, b.right) - Math.max(a.left, b.left);
        const y = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
        if (x > 1 && y > 1) found.push(`${parts[i][0]} over ${parts[j][0]} by ${Math.round(x)}x${Math.round(y)}`);
      }
    }
    return found;
  });
  expect(overlaps, `${label}: parts that lie over each other`).toEqual([]);
  for (const testId of ['scan-close-btn', 'scan-keep-page-btn', 'scan-auto-detect-btn', 'scan-rotate-right-btn', 'scan-add-page-btn', 'scan-save-btn']) {
    const control = page.getByTestId(testId);
    await control.scrollIntoViewIfNeeded();
    const reached = await control.evaluate((el) => {
      const r = el.getBoundingClientRect();
      return el.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2));
    });
    expect(reached, `${label}: ${testId} can be reached`).toBe(true);
  }
  await page.getByTestId('scan-stage').scrollIntoViewIfNeeded();
}

const SCAN_WINDOWS = [
  { project: 'desktop', width: 1200, height: 800 },
  { project: 'desktop', width: 1024, height: 656 },
  { project: 'mobile', width: 412, height: 915 },
  { project: 'mobile', width: 360, height: 800 },
  { project: 'mobile', width: 844, height: 390 },
];

for (const size of SCAN_WINDOWS) {
  for (const [shapeName, shape] of Object.entries(SCAN_SHAPES)) {
    for (const turn of [0, 90]) {
      const label = `${size.width}x${size.height}, ${shapeName}, turned ${turn}°`;
      test(`scanner: ${label}: the whole photo is in its frame and a dragged corner is that share of it`, async ({ page }, testInfo) => {
        test.skip(testInfo.project.name !== size.project, `a ${size.project} window`);
        const errors = attachErrorCollectors(page);
        await page.setViewportSize({ width: size.width, height: size.height });
        await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
        await expect(page.getByTestId('app-shell')).toBeVisible();
        await openScanner(page);
        await page.getByTestId('scan-file-input').setInputFiles(await drawnPhoto(page, shape));
        await expect(page.getByTestId('scan-handle-br')).toBeVisible();
        // Before anything is pressed: in a low window the parts lay over each other.
        await expectScannerPartsApart(page, label);
        // The page's own look changes no colour, so the saved page can be read back.
        await page.getByTestId('scan-look-original').click();
        if (turn === 90) await page.getByTestId('scan-rotate-right-btn').click();
        // The page's straightened preview is made a moment later: the stage keeps the photo.
        await page.waitForTimeout(600);
        await page.getByTestId('scan-stage').scrollIntoViewIfNeeded();
        await expectWholePhotoFramed(page, shape, turn, label);
        // A handle is named after the corner of the picture it stands on.
        await expect(page.getByTestId('scan-handle-tl')).toHaveAttribute(
          'aria-label',
          turn === 90 ? 'Prawy górny narożnik' : 'Lewy górny narożnik',
        );
        await dragCornersOntoSheet(page, turn, label);

        const [jpeg, ...more] = await savedScanJpegs(page);
        expect(more).toHaveLength(0);
        const saved = await scanPageColours(page, jpeg);
        const cut = {
          width: (SHEET.right - SHEET.left) * shape.width,
          height: (SHEET.bottom - SHEET.top) * shape.height,
        };
        const expected = turn === 90 ? { width: cut.height, height: cut.width } : cut;
        // Two pixels of the screen, in pixels of the photo.
        const slack = 0.03 * Math.max(shape.width, shape.height);
        expect(Math.abs(saved.width - expected.width), `${label}: the saved page is ${saved.width}x${saved.height}`).toBeLessThan(slack);
        expect(Math.abs(saved.height - expected.height), `${label}: the saved page is ${saved.width}x${saved.height}`).toBeLessThan(slack);
        const marksAt = turn === 90 ? { tl: 'bl', tr: 'tl', br: 'tr', bl: 'br' } : { tl: 'tl', tr: 'tr', br: 'br', bl: 'bl' };
        for (const [where, mark] of Object.entries(marksAt)) {
          SHEET_MARKS[mark].forEach((channel, i) => {
            expect(Math.abs(saved[where][i] - channel), `${label}: the ${where} corner of the saved page is ${saved[where]}`).toBeLessThan(48);
          });
        }
        errors.assertClean();
      });
    }
  }

  test(`scanner: ${size.width}x${size.height}: the camera's picture is inside the stage`, async ({ page }, testInfo) => {
    test.skip(testInfo.project.name !== size.project, `a ${size.project} window`);
    // A camera that gives an upright picture, drawn here: the browser of a test has none.
    await page.addInitScript(() => {
      const canvas = document.createElement('canvas');
      canvas.width = 1500;
      canvas.height = 2000;
      const ctx = canvas.getContext('2d');
      const draw = () => {
        ctx.fillStyle = '#808080';
        ctx.fillRect(0, 0, canvas.width, canvas.height);
        requestAnimationFrame(draw);
      };
      draw();
      Object.defineProperty(navigator.mediaDevices, 'getUserMedia', { value: async () => canvas.captureStream() });
    });
    await page.setViewportSize({ width: size.width, height: size.height });
    await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
    await expect(page.getByTestId('app-shell')).toBeVisible();
    await openScanner(page);
    await expect(page.getByTestId('scan-shutter-btn')).toBeEnabled();
    const video = page.getByTestId('scan-video');
    await expect.poll(() => video.evaluate((el) => el.videoWidth)).toBe(1500);
    await expect(async () => {
      const inside = await video.evaluate((el) => {
        const v = el.getBoundingClientRect();
        const s = el.closest('[data-testid="scan-stage"]').getBoundingClientRect();
        return v.left >= s.left - 1 && v.top >= s.top - 1 && v.right <= s.right + 1 && v.bottom <= s.bottom + 1;
      });
      expect(inside, 'the whole of the camera picture is in the stage').toBe(true);
    }).toPass({ timeout: 5_000 });
  });
}

test('scanner: each thumbnail is the page’s result, however soon the page was left', async ({ page }, testInfo) => {
  test.skip(testInfo.project.name !== 'desktop', 'one window is enough');
  const errors = attachErrorCollectors(page);
  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await expect(page.getByTestId('app-shell')).toBeVisible();
  await openScanner(page);
  const input = page.getByTestId('scan-file-input');
  // One light mark: the core takes a dark one at the sheet's corner for the desk.
  const photo = (shape) => drawnPhoto(page, shape, { tl: SHEET_MARKS.bl });
  const thumbSizes = () =>
    page.locator('.scan-thumb__img').evaluateAll((images) => images.map((i) => `${i.naturalWidth}x${i.naturalHeight}`));
  // The sheet the core finds is 1800×1600 and 2400×1200 of the photos; a preview's longer side is 1024.
  await input.setInputFiles([await photo(SCAN_SHAPES.upright), await photo(SCAN_SHAPES.lying)]);
  const near = ([width, height], at) => async () => {
    const [w, h] = ((await thumbSizes())[at] ?? '0x0').split('x').map(Number);
    return Math.max(Math.abs(w - width), Math.abs(h - height));
  };
  await expect.poll(near([1024, 910], 0)).toBeLessThan(16);
  await expect.poll(near([1024, 512], 1)).toBeLessThan(16);

  await page.getByTestId('scan-add-page-btn').click();
  await input.setInputFiles(await photo(SCAN_SHAPES.upright));
  await page.getByTestId('scan-rotate-right-btn').click();
  await page.getByTestId('scan-keep-page-btn').click();
  await expect.poll(near([910, 1024], 2)).toBeLessThan(16);

  // All three are in the PDF, in their order, as their thumbnails show them.
  await expect(page.getByTestId('scan-browser-note')).toHaveText('Przeglądarka pobierze PDF. Nie trafi on do notatnika.');
  const jpegs = await savedScanJpegs(page);
  expect(jpegs).toHaveLength(3);
  const shapes = jpegs.map((jpeg) => jpegFrame(jpeg)).map(({ width, height }) => width / height);
  [1800 / 1600, 2400 / 1200, 1600 / 1800].forEach((ratio, i) => expect(Math.abs(shapes[i] / ratio - 1), `page ${i + 1}`).toBeLessThan(0.03));
  const turned = await scanPageColours(page, jpegs[2]);
  // Turned to the right, the sheet's yellow corner is at the top right.
  expect(turned.tr[0] - turned.tr[2], `the top right corner is ${turned.tr}`).toBeGreaterThan(120);
  expect(turned.tl[0] - turned.tl[2], `the top left corner is ${turned.tl}`).toBeLessThan(30);
  errors.assertClean();
});

test('scanner: a picture the browser cannot read is said so by name and leaves no page', async ({ page }, testInfo) => {
  test.skip(testInfo.project.name !== 'desktop', 'one window is enough');
  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await expect(page.getByTestId('app-shell')).toBeVisible();
  await openScanner(page);
  const broken = { name: 'zdjęcie z telefonu.heic', mimeType: 'image/heic', buffer: Buffer.from('to nie jest obraz') };
  const said = page.getByText('Pominięto zdjęcie z telefonu.heic: nie udało się odczytać obrazu');
  const input = page.getByTestId('scan-file-input');
  await input.setInputFiles(broken);
  await expect(said).toBeVisible();
  await expect(page.getByTestId('scan-page-count')).toHaveText('Strony: 0');
  await expect(page.getByTestId('scan-photo')).toHaveCount(0);

  // Beside a good one, the good one stays.
  await input.setInputFiles([await drawnPhoto(page, SCAN_SHAPES.upright), broken]);
  await expect(page.getByTestId('scan-page-count')).toHaveText('Strony: 1');
  await expect(page.getByTestId('scan-handle-br')).toBeVisible();
});
