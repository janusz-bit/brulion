// P2 desktop files wave 2: show all vault file types in PageTree, open .canvas/.base/.pdf in their
// native views, and rename/move/delete folders with Polish names through the real context menu and
// modals while rewriting wikilinks, .canvas, and .base references on disk.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

// Valid multi-page PDF fixture bundled in the repo (avoids synthetic truncated-PDF parse errors).
const LECTURE_PDF = path.join(import.meta.dirname, '..', 'data', 'pdf', 'wyklad.pdf');

/** Wait until a button matching `label` (text or title) is shown inside `pagetree-files`. */
async function waitForTreeButton(app, label, what, ms = 20_000) {
  return until(
    async () => {
      const filesTree = await app.handleOf('pagetree-files');
      const [btn] = await app.find({ text: label, exact: true, type: 'button', within: filesTree });
      return btn ?? null;
    },
    what,
    ms,
  );
}

/** Collect every relative file path under `dir` (POSIX slashes). */
function listFilesRecursive(dir, base = dir) {
  if (!fs.existsSync(dir)) return [];
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push(...listFilesRecursive(full, base));
    } else {
      out.push(path.relative(base, full).split(path.sep).join('/'));
    }
  }
  return out;
}

test('all-file-types toggle opens .canvas/.base/.pdf from PageTree and folder rename/move/delete updates disk', async () => {
  const app = await session.app();
  const vaultRoot = await app.vault();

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
  fs.copyFileSync(LECTURE_PDF, path.join(vaultRoot, 'Projekty', 'Spec.pdf'));
  await app.writeNote('Index.md', '# Index\n\nZobacz [[Projekty/Żółw/Plan]].\n');

  await app.waitFor({ objectName: 'pagetree-files' });
  await waitForTreeButton(app, 'Projekty/Żółw', 'Projekty/Żółw folder appeared in PageTree');
  await waitForTreeButton(app, 'Archiwum', 'Archiwum folder appeared in PageTree');

  // 1. Enable "Show all file types" toggle in PageTree and verify typed entries appear.
  await app.waitFor({ objectName: 'pagetree-all-files-toggle' });
  await app.click({ objectName: 'pagetree-all-files-toggle' });
  const canvasBtn = await waitForTreeButton(app, 'Tablica.canvas', '.canvas file appeared in PageTree');
  await waitForTreeButton(app, 'Baza.base', '.base file appeared in PageTree');
  await waitForTreeButton(app, 'Spec.pdf', '.pdf file appeared in PageTree');

  // 2. Open .canvas, .base, and .pdf directly from PageTree in their native views.
  await app.click({ handle: canvasBtn.handle });
  await app.waitFor({ route: { view: 'canvas' } });

  const baseBtn = await waitForTreeButton(app, 'Baza.base', '.base file clickable in PageTree');
  await app.click({ handle: baseBtn.handle });
  await app.waitFor({ route: { view: 'bases' } });

  const pdfBtn = await waitForTreeButton(app, 'Spec.pdf', '.pdf file clickable in PageTree');
  await app.click({ handle: pdfBtn.handle });
  await app.waitFor({ route: { view: 'pdf' } });
  await app.waitFor({ objectName: 'pdf-page-1' }, 30_000);

  // 3. Rename Projekty/Żółw -> Projekty/Łódź via context menu + modal and verify rewritten links on disk.
  const zolwFolder = await waitForTreeButton(
    app,
    'Projekty/Żółw',
    'Projekty/Żółw folder visible before rename',
  );
  await app.click({ handle: zolwFolder.handle }, { button: 'right' });
  await app.waitFor({ objectName: 'pagetree-context-menu' });
  await app.click({ objectName: 'pagetree-ctx-rename-folder' });
  await app.waitFor({ objectName: 'folder-rename-modal' });
  await app.click({ objectName: 'folder-rename-input' });
  await app.key('Control+a');
  await app.key('Backspace');
  await app.type('Łódź');
  await until(async () => {
    const [input] = await app.find({ objectName: 'folder-rename-input' });
    return input?.text === 'Łódź';
  }, 'rename input holds Łódź');
  await app.click({ objectName: 'folder-modal-submit' });
  await app.waitFor({ objectName: 'folder-rename-modal', gone: true });

  await until(
    async () =>
      fs.existsSync(path.join(vaultRoot, 'Projekty', 'Łódź', 'Plan.md')) &&
      !fs.existsSync(path.join(vaultRoot, 'Projekty', 'Żółw')) &&
      fs.readFileSync(path.join(vaultRoot, 'Index.md'), 'utf8').includes('Projekty/Łódź/Plan'),
    'wikilink in Index.md updated after folder rename',
  );
  assert.ok(
    fs
      .readFileSync(path.join(vaultRoot, 'Projekty', 'Tablica.canvas'), 'utf8')
      .includes('Projekty/Łódź/Plan.md'),
    '.canvas file reference updated after folder rename',
  );
  assert.ok(
    fs
      .readFileSync(path.join(vaultRoot, 'Projekty', 'Baza.base'), 'utf8')
      .includes('Projekty/Łódź'),
    '.base filter updated after folder rename',
  );

  // 4. Move Projekty/Łódź -> Archiwum/Łódź via context menu + modal and verify updated links on disk.
  const lodzFolder = await waitForTreeButton(
    app,
    'Projekty/Łódź',
    'Projekty/Łódź folder visible before move',
  );
  await app.click({ handle: lodzFolder.handle }, { button: 'right' });
  await app.waitFor({ objectName: 'pagetree-context-menu' });
  await app.click({ objectName: 'pagetree-ctx-move-folder' });
  await app.waitFor({ objectName: 'folder-move-modal' });
  await app.click({ objectName: 'page-move-target-Archiwum' });
  await app.click({ objectName: 'folder-modal-submit' });
  await app.waitFor({ objectName: 'folder-move-modal', gone: true });

  await until(
    async () =>
      fs.existsSync(path.join(vaultRoot, 'Archiwum', 'Łódź', 'Plan.md')) &&
      !fs.existsSync(path.join(vaultRoot, 'Projekty', 'Łódź')) &&
      fs.readFileSync(path.join(vaultRoot, 'Index.md'), 'utf8').includes('Archiwum/Łódź/Plan'),
    'wikilink in Index.md updated after folder move',
  );
  assert.ok(
    fs
      .readFileSync(path.join(vaultRoot, 'Projekty', 'Tablica.canvas'), 'utf8')
      .includes('Archiwum/Łódź/Plan.md'),
    '.canvas file reference updated after folder move',
  );
  assert.ok(
    fs
      .readFileSync(path.join(vaultRoot, 'Projekty', 'Baza.base'), 'utf8')
      .includes('Archiwum/Łódź'),
    '.base filter updated after folder move',
  );

  // 5. Delete Archiwum/Łódź via armed context-menu confirmation -> .trash/ (never permanent wipe).
  const movedLodzFolder = await waitForTreeButton(
    app,
    'Archiwum/Łódź',
    'Archiwum/Łódź folder visible before delete',
  );
  await app.click({ handle: movedLodzFolder.handle }, { button: 'right' });
  await app.waitFor({ objectName: 'pagetree-context-menu' });
  await app.click({ objectName: 'pagetree-ctx-delete-folder' });
  await app.waitFor({
    objectName: 'pagetree-ctx-delete-folder',
    text: 'Przenieść folder do kosza?',
    exact: true,
  });
  await app.click({ objectName: 'pagetree-ctx-delete-folder' });
  await app.waitFor({ objectName: 'pagetree-context-menu', gone: true });

  await until(
    async () => !fs.existsSync(path.join(vaultRoot, 'Archiwum', 'Łódź')),
    'Archiwum/Łódź removed from live folder after delete',
  );
  const trashedFiles = listFilesRecursive(path.join(vaultRoot, '.trash'));
  assert.ok(
    trashedFiles.some((rel) => rel.includes('Łódź') && rel.endsWith('Plan.md')),
    `expected deleted folder contents inside .trash/, got ${JSON.stringify(trashedFiles)}`,
  );
});
