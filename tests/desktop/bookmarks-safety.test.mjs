// SPDX-License-Identifier: MIT
//
// Bookmarks safety in the running desktop app:
// 1. When `.brulion/bookmarks.json` is truncated on disk, triggering "New group" refuses to
//    overwrite it, leaves the truncated bytes untouched on disk, and surfaces the error message.
// 2. When another program adds a bookmark ("Źdźbło") to `.brulion/bookmarks.json` while the
//    notebook is open, adding a new group keeps "Źdźbło" instead of overwriting it.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const bookmarksFile = (vault) => path.join(vault, '.brulion', 'bookmarks.json');

function writeBookmarksRaw(vault, bytes) {
  const file = bookmarksFile(vault);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, bytes);
}

test('truncated bookmarks.json stays byte-for-byte intact and shows the error on New group', async () => {
  const app = await session.app();
  const vault = await app.vault();

  const validBytes = Buffer.from(
    JSON.stringify(
      {
        items: [
          {
            id: 'bm-1',
            type: 'file',
            title: 'Źdźbło',
            path: 'Źdźbło.md',
          },
        ],
      },
      null,
      2,
    ),
    'utf8',
  );
  writeBookmarksRaw(vault, validBytes);
  await app.waitFor({ text: 'Źdźbło' });

  // Write only the first half of `.brulion/bookmarks.json` (simulating a half-synced or cut file).
  const truncated = validBytes.subarray(0, Math.floor(validBytes.length / 2));
  writeBookmarksRaw(vault, truncated);

  // Trigger "New group": either the click reaches `bookmarks.save` before the file watcher fires
  // (refused by the backend with `store_unreadable`), or the watcher already reloaded and disabled
  // the button while showing the inline problem banner.
  await app.control.call('click', { objectName: 'bookmarks-add-group-btn' }).catch(() => {});

  const problem = await app.waitFor({ objectName: 'bookmarks-file-problem' });
  assert.match(
    problem.text ?? '',
    /bookmarks\.json/i,
    `expected bookmarks.json error banner, got: ${problem.text}`,
  );
  assert.deepEqual(
    fs.readFileSync(bookmarksFile(vault)),
    truncated,
    'truncated .brulion/bookmarks.json must remain byte-for-byte unchanged',
  );

  // Repairing the file and retrying recovers bookmarks cleanly.
  writeBookmarksRaw(vault, validBytes);
  if (await app.exists({ objectName: 'bookmarks-file-retry-btn' })) {
    await app.click({ objectName: 'bookmarks-file-retry-btn' });
  }
  await app.waitFor({ objectName: 'bookmarks-file-problem', gone: true });
  await app.waitFor({ text: 'Źdźbło' });
});

test('externally added bookmark "Źdźbło" is kept when adding a new group', async () => {
  const app = await session.app();
  const vault = await app.vault();

  const initial = [
    { id: 'bm-start', type: 'file', title: 'Start', path: 'Start.md' },
  ];
  writeBookmarksRaw(vault, Buffer.from(JSON.stringify({ items: initial }, null, 2), 'utf8'));
  await app.waitFor({ text: 'Start' });

  // Another program adds "Źdźbło" to `.brulion/bookmarks.json` while the notebook is open.
  const external = [
    ...initial,
    { id: 'bm-zdzblo', type: 'file', title: 'Źdźbło', path: 'Źdźbło.md' },
  ];
  writeBookmarksRaw(vault, Buffer.from(JSON.stringify({ items: external }, null, 2), 'utf8'));

  await app.click({ objectName: 'bookmarks-add-group-btn' });

  const savedItems = () => JSON.parse(fs.readFileSync(bookmarksFile(vault), 'utf8')).items;
  await until(
    () => {
      const items = savedItems();
      return items.length === 3 && items.some((i) => i.type === 'group' || i.kind === 'group');
    },
    'the new group is saved alongside the externally added bookmark',
  );
  const titles = savedItems().map((i) => i.title);
  assert.ok(titles.includes('Start'), `expected Start in ${JSON.stringify(titles)}`);
  assert.ok(titles.includes('Źdźbło'), `expected Źdźbło in ${JSON.stringify(titles)}`);
});
