// Picture occlusion cards and the recall fork's tracked_files.json in the real app's Flashcards
// view (docs/SYNTAX.md §15 "Picture occlusion cards", "The recall fork's `tracked_files.json`"):
// a deck picture's masks cover it until the answer is shown, a mask added in the editor is
// written into the note with its CRLF line endings kept, and a grade updates the store's item and
// nothing else of the file.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

/** A 240×160 RGB PNG, a gradient (so the picture is no blank box in a screenshot). */
function gradientPng(width = 240, height = 160) {
  const crcTable = Array.from({ length: 256 }, (_, n) => {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    return c >>> 0;
  });
  const crc = (buf) => {
    let c = 0xffffffff;
    for (const b of buf) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const chunk = (type, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type, 'ascii'), data]);
    const sum = Buffer.alloc(4);
    sum.writeUInt32BE(crc(body));
    return Buffer.concat([len, body, sum]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = 2;
  const raw = Buffer.alloc((width * 3 + 1) * height);
  for (let y = 0; y < height; y++) {
    const row = y * (width * 3 + 1);
    for (let x = 0; x < width; x++) {
      raw[row + 1 + x * 3] = (x * 255) / width;
      raw[row + 2 + x * 3] = (y * 255) / height;
      raw[row + 3 + x * 3] = 160;
    }
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', zlib.deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

const SERCE = [
  '#fiszki',
  '',
  'Serce — budowa',
  '![[Serce człowieka.png]]',
  '%%occlusion 1 10 10 20 10;;Aorta;;tętnica%%',
  '%%occlusion 2 50 50 10 10;;Lewa komora%%',
  '',
].join('\r\n');

test('a picture occlusion card hides its masks until the answer, and a mask added is saved into the note', async () => {
  const app = await session.app();
  const vault = await app.vault();
  fs.writeFileSync(path.join(vault, 'Serce człowieka.png'), gradientPng());
  const note = await app.writeNote('Anatomia serca.md', SERCE);

  await app.control.call('navigate', { route: 'flashcards' });
  await app.waitFor({ objectName: 'flashcard-stage' }, 20_000);
  await app.waitFor({ objectName: 'occlusion-stage' });
  assert.ok(await app.exists({ objectName: 'occlusion-mask-0' }), 'the first group’s mask');
  assert.ok(await app.exists({ objectName: 'occlusion-mask-1' }), 'the other group’s outline');
  assert.ok(await app.exists({ text: 'tętnica' }), 'the hint on the hidden mask');
  assert.equal(await app.exists({ text: 'Aorta', exact: true }), false, 'the label stays hidden');

  await app.key('Space');
  await app.waitFor({ objectName: 'flashcard-back' });
  await app.waitFor({ text: 'Aorta', exact: true });

  // The card's picture in the editor: one mask added, labelled and saved.
  await app.click({ objectName: 'occlusion-edit' });
  await app.waitFor({ objectName: 'occlusion-editor' });
  await app.click({ objectName: 'occlusion-add' });
  await app.click({ objectName: 'occlusion-label-2' });
  await app.type('Prawy przedsionek');
  await app.click({ objectName: 'occlusion-save' });
  await app.waitFor({ objectName: 'occlusion-pictures-list' }, 20_000);

  await until(
    () => fs.readFileSync(note, 'utf8').includes('Prawy przedsionek'),
    'the new mask in the note',
  );
  const text = fs.readFileSync(note, 'utf8');
  assert.equal(
    text,
    SERCE.replace(
      'Lewa komora%%\r\n',
      'Lewa komora%%\r\n%%occlusion 3 43 43 20 12;;Prawy przedsionek%%\r\n',
    ),
  );
  if (process.env.BRULION_E2E_SHOTS) {
    await app.screenshot(path.join(process.env.BRULION_E2E_SHOTS, 'occlusion-pictures.png'));
  }
});

const STORE = `{
  "items": [
    {"nextReview": 1700000000000, "ID": 7, "fileIndex": 0, "itemType": "card", "deckName": "fiszki", "timesReviewed": 3, "timesCorrect": 3, "errorStreak": 0,
     "data": {"dueAt": "2023-11-14T22:13:20.000Z", "stability": 5.5, "difficulty": 5, "state": 2, "scheduledDays": 5, "learningStep": 0, "reps": 3, "lapses": 0, "lastReviewAt": "2023-11-09T22:13:20.000Z", "własne": [1.50, "ą"]}}
  ],
  "trackedFiles": [{"path": "Hiszpański.md", "items": {}, "tags": ["#fiszki"], "cardItems": [{"lineNo": 2, "cardTextHash": "000000", "itemIds": [7]}]}],
  "mtime": 0
}
`;

test("a grade updates the recall fork's tracked_files.json item and keeps the rest of the file", async () => {
  const app = await session.app();
  const vault = await app.vault();
  const dir = path.join(vault, '.obsidian', 'plugins', 'obsidian-spaced-repetition-recall');
  fs.mkdirSync(dir, { recursive: true });
  const store = path.join(dir, 'tracked_files.json');
  fs.writeFileSync(store, STORE);
  await app.writeNote('Hiszpański.md', '#fiszki\n\nel perro::pies\n');

  await app.control.call('navigate', { route: 'flashcards' });
  // (The view keeps the tab the first test left open.)
  await app.waitFor({ objectName: 'flashcards-tab-review' }, 20_000);
  await app.click({ objectName: 'flashcards-tab-review' });
  // A review card due (the store's) comes before the new cards of the first test.
  await app.waitFor({ text: 'el perro', exact: true }, 20_000);
  // (Space on the tab just clicked would press the tab: the view's button instead.)
  await app.click({ text: 'Pokaż odpowiedź', type: 'button' });
  await app.waitFor({ objectName: 'flashcard-rate-3' });
  await app.click({ objectName: 'flashcard-rate-3' });

  await until(() => fs.readFileSync(store, 'utf8') !== STORE, 'the store written');
  const after = fs.readFileSync(store, 'utf8');
  assert.match(after, /"timesReviewed": 4, "timesCorrect": 4, "errorStreak": 0/);
  assert.match(after, /"reps": 4, "lapses": 0/);
  assert.ok(after.includes('"własne": [1.50, "ą"]'), after);
  assert.ok(!after.includes('"nextReview": 1700000000000'), after);
  assert.ok(after.endsWith('"mtime": 0\n}\n'), after);
  assert.equal(fs.existsSync(`${store}.brulion-tmp`), false);
});
