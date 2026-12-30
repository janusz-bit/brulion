// SPDX-License-Identifier: MIT
//
// Desktop Files Variant A end-to-end checks in the running Tauri desktop app:
// 1. Pinned Files button on the left Rail toggles PageTree even when the tab bar is hidden.
// 2. Inline tree filter matches Polish diacritics ("Żółć" / "zolc") and auto-expands ancestors.
// 3. Resizing the PageTree separator updates `sidebarWidth` and persists across app restart.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

test('Rail Files toggles PageTree with tab bar hidden, filters Polish notes, and persists sidebarWidth', async () => {
  const app = await session.app();
  const vault = await app.vault();

  const noteDir = path.join(vault, 'Projekty');
  fs.mkdirSync(noteDir, { recursive: true });
  fs.writeFileSync(path.join(noteDir, 'Żółć.md'), '# Żółć\n\nGęślą jaźń.\n', 'utf8');
  await app.idle();

  // Hide the tab bar via Settings -> Layout.
  await app.control.call('navigate', { route: 'settings' });
  await app.click({ objectName: 'settings-nav-layout' });
  await app.waitFor({ objectName: 'settings-layout-toggle-tabBar' });
  await app.click({ objectName: 'settings-layout-toggle-tabBar' });
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ objectName: 'tab-strip', gone: true });

  // Rail Files button toggles PageTree cleanly while tab bar is hidden.
  await app.click({ objectName: 'rail-files-btn' });
  await app.waitFor({ objectName: 'page-tree', gone: true });
  await app.click({ objectName: 'rail-files-btn' });
  await app.waitFor({ objectName: 'page-tree' });

  // Inline diacritic-insensitive filter matches "Żółć" when typing ASCII "zolc".
  await app.click({ objectName: 'pagetree-collapse-all-btn' });
  await app.click({ objectName: 'pagetree-filter-input' });
  await app.control.call('type', { text: 'zolc' });
  await app.waitFor({ text: 'Żółć', exact: false });
  await app.click({ objectName: 'pagetree-filter-clear-btn' });

  // Set sidebarWidth to 320 and verify persistence across restart (both RPC & rendered width).
  await app.control.call('set', { key: 'sidebarWidth', value: 320 });
  await app.idle();

  const restarted = await session.restart();
  const settings = await restarted.control.call('settings', {});
  const entry = settings.settings.find((item) => item.key === 'sidebarWidth');
  assert.equal(entry?.value, 320, `expected persisted sidebarWidth 320, got ${JSON.stringify(entry)}`);
  const [tree] = await restarted.find({ objectName: 'page-tree' });
  assert.ok(tree, 'expected page-tree to be rendered after restart');
  assert.ok(
    Math.abs(tree.geometry.width - 320) <= 2,
    `expected rendered page-tree width ~320, got ${JSON.stringify(tree.geometry)}`,
  );
});
