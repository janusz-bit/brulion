// P2 desktop files wave 2: show all vault file types in PageTree, open .canvas/.base/.pdf in their
// native views, and rename/move folders with Polish names while rewriting wikilinks on disk.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

test('all-file-types toggle opens .canvas/.base/.pdf from PageTree and folder rename/move rewrites links', async () => {
  const app = await session.app();
  const vaultRoot = session.profile().vaultDir;

  fs.mkdirSync(path.join(vaultRoot, 'Projekty', 'Żółw'), { recursive: true });
  fs.mkdirSync(path.join(vaultRoot, 'Archiwum'), { recursive: true });
  fs.writeFileSync(
    path.join(vaultRoot, 'Projekty', 'Żółw', 'Plan.md'),
    '# Plan\n\nSzczegóły projektu.\n',
    'utf8',
  );
  fs.writeFileSync(
    path.join(vaultRoot, 'Projekty', 'Tablica.canvas'),
    JSON.stringify({
      nodes: [
        {
          id: 'n1',
          type: 'file',
          file: 'Projekty/Żółw/Plan.md',
          x: 0,
          y: 0,
          width: 240,
          height: 120,
        },
      ],
      edges: [],
    }),
    'utf8',
  );
  fs.writeFileSync(
    path.join(vaultRoot, 'Projekty', 'Baza.base'),
    'filters:\n  and:\n    - file.inFolder("Projekty/Żółw")\n',
    'utf8',
  );
  fs.writeFileSync(
    path.join(vaultRoot, 'Projekty', 'Spec.pdf'),
    '%PDF-1.4\n1 0 obj<<>>endobj\ntrailer<<>>\n%%EOF\n',
    'utf8',
  );
  fs.writeFileSync(
    path.join(vaultRoot, 'Index.md'),
    '# Index\n\nZobacz [[Projekty/Żółw/Plan]].\n',
    'utf8',
  );
  await app.control.call('refresh', {});

  // 1. Enable "Show all file types" toggle in PageTree and verify typed entries appear.
  await app.waitFor({ objectName: 'pagetree-all-files-toggle' });
  await app.click({ objectName: 'pagetree-all-files-toggle' });
  await until(async () => {
    const items = await app.find({ css: '[data-page-id="Projekty/Tablica.canvas"]' });
    return items.length === 1;
  }, '.canvas file appeared in PageTree');

  // 2. Open .canvas, .base, and .pdf directly from PageTree in their native views.
  await app.click({ css: '[data-page-id="Projekty/Tablica.canvas"]' });
  await app.waitFor({ route: 'canvas' });

  await app.click({ css: '[data-page-id="Projekty/Baza.base"]' });
  await app.waitFor({ route: 'bases' });

  await app.click({ css: '[data-page-id="Projekty/Spec.pdf"]' });
  await app.waitFor({ route: 'pdf' });

  // 3. Rename Projekty/Żółw -> Projekty/Łódź via RPC and verify rewritten links on disk.
  const renamed = await app.control.call('rpc', {
    method: 'folder.rename',
    params: { folderId: 'Projekty/Żółw', name: 'Łódź' },
  });
  assert.equal(renamed.path, 'Projekty/Łódź');
  await until(
    async () =>
      fs.readFileSync(path.join(vaultRoot, 'Index.md'), 'utf8').includes('Projekty/Łódź/Plan'),
    'wikilink in Index.md updated after folder.rename',
  );
  assert.ok(
    fs
      .readFileSync(path.join(vaultRoot, 'Projekty', 'Tablica.canvas'), 'utf8')
      .includes('Projekty/Łódź/Plan.md'),
    '.canvas file reference updated after folder.rename',
  );
  assert.ok(
    fs
      .readFileSync(path.join(vaultRoot, 'Projekty', 'Baza.base'), 'utf8')
      .includes('Projekty/Łódź'),
    '.base filter updated after folder.rename',
  );

  // 4. Move Projekty/Łódź -> Archiwum/Łódź and verify updated links on disk.
  const moved = await app.control.call('rpc', {
    method: 'folder.move',
    params: { folderId: 'Projekty/Łódź', targetFolderId: 'Archiwum' },
  });
  assert.equal(moved.path, 'Archiwum/Łódź');
  await until(
    async () =>
      fs.readFileSync(path.join(vaultRoot, 'Index.md'), 'utf8').includes('Archiwum/Łódź/Plan'),
    'wikilink in Index.md updated after folder.move',
  );

  // 5. Delete Archiwum/Łódź moves to .trash/ (never permanent wipe).
  const deleted = await app.control.call('rpc', {
    method: 'folder.delete',
    params: { folderId: 'Archiwum/Łódź' },
  });
  assert.equal(deleted.deleted, true);
  assert.ok(deleted.trashPath.startsWith('.trash/'));
  assert.equal(fs.existsSync(path.join(vaultRoot, 'Archiwum', 'Łódź')), false);
  const trashEntries = fs.readdirSync(path.join(vaultRoot, '.trash'));
  assert.ok(trashEntries.some((entry) => entry.includes('Archiwum') || entry.includes('Łódź')));
});
