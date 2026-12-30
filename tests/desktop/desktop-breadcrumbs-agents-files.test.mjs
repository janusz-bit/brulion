// SPDX-License-Identifier: MIT
//
// Desktop Files (P3) end-to-end checks in the running Tauri desktop app:
// 1. With the left PageTree sidebar collapsed, clickable folder breadcrumbs appear above the note
//    title (including Polish-named folders like "Praca/Książki") and let the user jump to a
//    sibling note via the shared Popover.
// 2. Switching to Agents reveals the left sidebar "Threads | Files" segmented toggle and opens
//    the notebook folder tree in place.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

test('Folder breadcrumbs navigate siblings with sidebar collapsed and Agents sidebar switches to Files tab', async () => {
  const app = await session.app();
  const vault = await app.vault();

  const booksDir = path.join(vault, 'Praca', 'Książki');
  fs.mkdirSync(booksDir, { recursive: true });
  fs.writeFileSync(path.join(booksDir, 'Lektury.md'), '# Lektury\n\nPierwsza notatka.\n', 'utf8');
  fs.writeFileSync(path.join(booksDir, 'Recenzje.md'), '# Recenzje\n\nDruga notatka.\n', 'utf8');

  // Wait for the watcher to index the nested folder notes, then open Lektury via `open`.
  await until(async () => {
    try {
      await app.control.call('open', { ref: 'Praca/Książki/Lektury' });
      await app.waitFor({ text: 'Pierwsza notatka.', exact: false }, 3_000);
      return true;
    } catch {
      return false;
    }
  }, 'Lektury note is indexed and open');

  await app.waitFor({ objectName: 'page-breadcrumbs' });
  await app.click({ objectName: 'rail-files-btn' });
  await app.waitFor({ objectName: 'page-tree', gone: true });

  // Breadcrumbs stay visible with sidebar collapsed and show Polish folder segments.
  const [segFolder] = await app.find({ objectName: 'page-breadcrumb-seg-1' });
  const [segSubfolder] = await app.find({ objectName: 'page-breadcrumb-seg-2' });
  assert.ok(segFolder?.text?.includes('Praca'), `expected Praca segment, got ${JSON.stringify(segFolder)}`);
  assert.ok(segSubfolder?.text?.includes('Książki'), `expected Książki segment, got ${JSON.stringify(segSubfolder)}`);

  // Jump to sibling note via the breadcrumb Popover (real backend TreePageRef.id includes `.md`).
  await app.click({ objectName: 'page-breadcrumb-seg-2' });
  await app.waitFor({ objectName: 'page-breadcrumb-popover' });
  await app.waitFor({ objectName: 'page-breadcrumb-note-Praca/Książki/Recenzje.md' });
  await app.click({ objectName: 'page-breadcrumb-note-Praca/Książki/Recenzje.md' });
  await app.waitFor({ text: 'Druga notatka.', exact: false });

  // Switch to Agents, unfold the sidebar we collapsed above, and verify Threads | Files toggle.
  await app.control.call('navigate', { route: 'agents' });
  await app.waitFor({ route: 'agents' }, 20_000);
  if (await app.exists({ objectName: 'agents-unfold-sidebar-btn' })) {
    await app.click({ objectName: 'agents-unfold-sidebar-btn' });
  }
  await app.waitFor({ objectName: 'agents-sidebar-tabs' });
  await app.click({ objectName: 'agents-sidebar-tab-files' });
  await app.waitFor({ objectName: 'agents-files-panel' });
  await app.waitFor({ objectName: 'agents-files-filter-input' });
  await app.click({ objectName: 'agents-sidebar-tab-threads' });
  await app.waitFor({ objectName: 'agents-files-panel', gone: true });
});
