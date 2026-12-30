// SPDX-License-Identifier: MIT
//
// In the real desktop app: (1) the consecutive `Q :: A` / `Q ::: A` lines of a deck note's block
// are drawn as distinct cards (docs/SYNTAX.md §15: a card is one line), the property lines and the
// plain text around them stay text; (2) the image lightbox opened from the image toolbar closes
// with ONE Escape and leaves no popup of the toolbar behind it in `layoutHealth.clippedPopups`.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { deflateSync } from 'node:zlib';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

/** A valid solid-colour RGBA8 PNG, built without dependencies. */
function makePng(width, height, rgba) {
  const table = Array.from({ length: 256 }, (_, n) => {
    let c = n;
    for (let k = 0; k < 8; k += 1) c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    return c >>> 0;
  });
  const crc32 = (buf) => {
    let c = 0xffffffff;
    for (const byte of buf) c = table[(c ^ byte) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const chunk = (type, data) => {
    const head = Buffer.alloc(4);
    head.writeUInt32BE(data.length, 0);
    const typed = Buffer.concat([Buffer.from(type, 'ascii'), data]);
    const tail = Buffer.alloc(4);
    tail.writeUInt32BE(crc32(typed), 0);
    return Buffer.concat([head, typed, tail]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const stride = 1 + width * 4;
  const raw = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) raw.set(rgba, y * stride + 1 + x * 4);
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

test('consecutive `::` and `:::` lines of a deck block are drawn as distinct cards', async () => {
  const app = await session.app();
  await app.writeNote(
    'Hiszpański.md',
    [
      '# Hiszpański',
      '',
      '#flashcards',
      '',
      'Stolica Peru :: Lima',
      'żółw ::: turtle',
      'Gdańsk :: Pomorze ąćęłńóśźż',
      '',
      'id:: 64a1',
      'Zwykły tekst o żółwiu',
      '',
    ].join('\n'),
  );
  await app.control.call('open', { ref: 'Hiszpański' });
  await until(
    async () => (await app.find({ objectName: 'inline-flashcard' })).length === 3,
    'three cards are drawn: one per line',
    20_000,
  );
  const cards = await app.find({ objectName: 'inline-flashcard' });
  for (const answer of ['Lima', 'turtle', 'Pomorze ąćęłńóśźż']) {
    assert.equal((await app.find({ text: answer })).length > 0, true, `the answer ${answer} is drawn`);
  }
  // Each card is a line of its own: below the one before it, not run together beside it.
  const rows = cards.map((card) => card.geometry.y);
  assert.ok(rows[0] < rows[1] && rows[1] < rows[2], `cards on separate lines: ${rows}`);
  assert.equal((await app.find({ text: 'Zwykły tekst o żółwiu' })).length > 0, true);
  // The property line is text, not a card.
  assert.equal((await app.find({ text: 'id:: 64a1' })).length > 0, true);
});

test('the image lightbox opened from the toolbar closes with one Escape, no popup left behind', async () => {
  const app = await session.app();
  const vault = await app.vault();
  fs.mkdirSync(path.join(vault, 'assets'), { recursive: true });
  fs.writeFileSync(path.join(vault, 'assets', 'zdjęcie-żółw.png'), makePng(240, 160, [255, 122, 102, 255]));
  await app.writeNote('Galeria.md', '# Galeria\n\n![[assets/zdjęcie-żółw.png]]\n');
  await app.control.call('open', { ref: 'Galeria' });
  await app.waitFor({ objectName: 'image-embed-0' }, 20_000);
  await app.state(); // starts the focus tracker

  // Wait until either the toggle button (normal desktop state) or the toolbar's Open button
  // (when a CI runner's idle OS cursor happens to hover `.met-img`, hiding `.met-img__bar-toggle`
  // via `:hover`) is shown, then ensure the toolbar is explicitly toggled open (`barOpen = true`)
  // so its window-capture Escape listener and `data-bar-open="true"` state are active.
  await until(
    async () =>
      (await app.exists({ objectName: 'image-toolbar-toggle-0' })) ||
      (await app.exists({ objectName: 'image-open-0' })),
    'image toolbar toggle or hovered image toolbar is shown',
    15_000,
  );
  if (await app.exists({ objectName: 'image-toolbar-toggle-0' })) {
    await app.click({ objectName: 'image-toolbar-toggle-0' });
  } else {
    let focused = (await app.state()).focusedItem?.objectName ?? null;
    for (let step = 0; step < 80 && focused !== 'image-embed-0'; step += 1) {
      const res = await app.key('Shift+Tab');
      focused = res.focusedItem?.objectName ?? null;
    }
    assert.equal(focused, 'image-embed-0', 'Shift+Tab reached the embedded image figure');
    await app.key('Enter');
  }
  await until(
    async () =>
      (await app.state()).layoutHealth.popups.some((p) => p.objectName === 'image-toolbar-0'),
    'image toolbar is explicitly open (data-bar-open=true) before opening the lightbox',
    15_000,
  );
  await app.waitFor({ objectName: 'image-open-0' }, 15_000);
  await app.click({ objectName: 'image-open-0' });
  await app.waitFor({ objectName: 'ofm-image-lightbox' }, 15_000);

  await until(async () => {
    const health = (await app.state()).layoutHealth;
    return health && health.clippedPopups.length === 0;
  }, 'no popup is clipped or obscured while the viewer is open');

  await app.key('Escape');
  await app.waitFor({ objectName: 'ofm-image-lightbox', gone: true }, 15_000);
  await new Promise((resolve) => setTimeout(resolve, 600));
  const health = (await app.state()).layoutHealth;
  assert.deepEqual(health.clippedPopups, []);
  assert.deepEqual(
    health.findings.filter((f) => f.kind === 'focus-lost'),
    [],
    'the focus came back when the viewer closed',
  );
});
