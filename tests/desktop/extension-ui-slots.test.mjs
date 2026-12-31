// SPDX-License-Identifier: MIT
//
// The plugins' items of the UI in the real desktop app (docs/EXTENSIONS.md "Items of the UI",
// TODO.md "P2: extensions' items of the UI"): an ABI v2 WASM plugin (`e2e_smoke.wasm`) puts an item
// into the top bar, a tab's menu, the folder tree's menu and the `/` menu, and gives a command a
// suggested shortcut. Each item is used as a person uses it, and what its command wrote is read
// from the disk: the command learned the page it was used on (`ctx.page`). The suggested key runs
// its command and is listed in Settings → Keyboard shortcuts.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const FIXTURE_WASM = path.resolve(
  import.meta.dirname,
  '../../rust/crates/brulion-wasm-plugins/tests/fixtures/e2e_smoke.wasm',
);
const EXT_PAGE = 'Plugins/Sloty.md';
const EXT_ID = `wasm:${EXT_PAGE}`;

const EXT_NOTE = `---
tags: [plugin, wasm]
wasm: e2e_smoke.wasm
permissions: [write, app]
---

Miejsca rozszerzeń w interfejsie: test aplikacji (WASM ABI v2).
`;

async function approveExtension(app, id) {
  await app.waitFor({ objectName: `ext-approve-btn-${id}` }, 30_000);
  await app.click({ objectName: `ext-approve-btn-${id}` });
  await app.waitFor({ objectName: 'ext-approval-summary' }, 20_000);
  await app.click({ objectName: 'ext-approval-run' });
  await app.waitFor({ objectName: 'ext-approval', gone: true }, 30_000);
}

/** What the command run from `where` wrote, once it has. */
function written(app, where) {
  return until(async () => (await app.read(`Miejsce ${where}.md`)) || null, `Miejsce ${where}.md written`, 30_000);
}

let prepared = false;

async function setUp(app) {
  if (!prepared) {
    const vault = await app.vault();
    await app.writeNote('Dom.md', '# Dom\n\n- Żółw mieszka w stawie\n');
    const pluginsDir = path.join(vault, 'Plugins');
    fs.mkdirSync(pluginsDir, { recursive: true });
    fs.copyFileSync(FIXTURE_WASM, path.join(pluginsDir, 'e2e_smoke.wasm'));
    fs.writeFileSync(path.join(vault, ...EXT_PAGE.split('/')), EXT_NOTE);

    await app.control.call('navigate', { route: 'extensions' });
    await app.waitFor({ objectName: 'extensions-view' }, 30_000);
    await approveExtension(app, EXT_ID);
    // Restricted mode leaves only the built-ins' items.
    await app.waitFor({ objectName: 'extensions-restricted-hint' }, 20_000);
    await app.click({ objectName: 'extensions-restricted-mode-toggle' });
    await app.waitFor({ objectName: 'extensions-restricted-hint', gone: true }, 20_000);
    await until(
      async () => {
        const { items } = await app.control.call('contributions');
        return items.some((item) => item.extension === EXT_ID && item.id === 'smoke-toolbar') ? true : null;
      },
      'the plugin’s items are contributed',
      30_000,
    );
    prepared = true;
  }

  await app.control.call('open', { ref: 'Dom' });
  await app.waitFor({ route: 'page' }, 15_000);
  await app.waitFor({ text: 'Żółw mieszka w stawie' }, 20_000);
  await app.idle();
}

test('the top bar, a tab’s menu, the folder tree’s menu and the / menu show and run the items', async () => {
  const app = await session.app();
  await setUp(app);

  // The top bar: an icon-only button whose label is its accessible name and tooltip.
  await app.waitFor({ objectName: 'ext-contrib-toolbar-smoke-toolbar' }, 20_000);
  const [button] = await app.find({ objectName: 'ext-contrib-toolbar-smoke-toolbar' });
  assert.ok(button.text?.includes('Pasek żółwia'), `expected accessible name, got ${JSON.stringify(button.text)}`);
  const inspected = await app.control.call('inspect', {
    handle: button.handle,
    depth: 1,
    properties: true,
  });
  const attrs = inspected.root?.properties?.attributes ?? {};
  assert.equal(attrs.title, 'Pasek żółwia', 'tooltip carries the item label');
  assert.ok(attrs['aria-label']?.includes('Pasek żółwia'), `aria-label: ${attrs['aria-label']}`);
  assert.ok(attrs.class?.includes('b-btn--icon'), `icon-only button class: ${attrs.class}`);
  assert.equal(inspected.root?.children?.length, 1, 'icon-only: a single SVG child');
  assert.equal(inspected.root?.children?.[0]?.tag, 'svg', 'icon-only: child is the icon SVG');
  assert.equal(inspected.root?.children?.[0]?.text ?? '', '', 'icon-only: SVG carries no label text');
  assert.ok(button.geometry.width <= 44, `icon-only width: ${button.geometry.width}`);
  await app.click({ objectName: 'ext-contrib-toolbar-smoke-toolbar' });
  assert.equal(await written(app, 'pasek'), 'strona:Dom\n');

  // A tab's menu: its command gets the tab's page.
  const strip = await app.handleOf('tab-strip');
  const tabs = await app.find({ type: 'tab', within: strip });
  const domTab = tabs.find((tab) => tab.text?.includes('Dom'));
  assert.ok(domTab, JSON.stringify(tabs.map((tab) => tab.text)));
  await app.click({ handle: domTab.handle }, { button: 'right' });
  await app.waitFor({ objectName: 'tab-context-menu' });
  await app.click({ objectName: `tab-ctx-ext-${EXT_ID}-smoke-tab` });
  assert.equal(await written(app, 'karta'), 'strona:Dom\n');

  // The folder tree's menu: its command gets the row (a page's row: that page).
  const tree = await app.handleOf('page-tree');
  const rows = await app.find({ text: 'Dom', exact: true, within: tree });
  assert.ok(rows.length > 0, 'the page’s row is in the tree');
  await app.click({ handle: rows[rows.length - 1].handle }, { button: 'right' });
  await app.waitFor({ objectName: 'pagetree-context-menu' });
  await app.click({ objectName: `pagetree-ctx-ext-${EXT_ID}-smoke-folder` });
  assert.equal(await written(app, 'drzewo'), 'strona:Dom\n');

  // The / menu: an entry found by its label writes its Markdown in place of the typed `/…`.
  await app.openBlock({ text: 'Żółw mieszka w stawie' });
  await app.key('End');
  await app.type(' /Wstawka');
  await app.click({ text: 'Wstawka żółwia' });
  await app.key('Escape');
  await until(
    async () => ((await app.read('Dom.md')).includes('Wstawione przez żółwia') ? true : null),
    'the / entry wrote its Markdown into the note',
    30_000,
  );
  assert.ok(!(await app.read('Dom.md')).includes('/Wstawka'), 'the typed /… is replaced');
  await app.assertNoJsErrors();
});

test('a suggested shortcut runs its command and is listed in Settings', async () => {
  const app = await session.app();
  await setUp(app);

  await app.key('Ctrl+Alt+Shift+K');
  assert.equal(await written(app, 'skrot'), 'strona:Dom\n');

  await app.control.call('navigate', { route: 'settings' });
  await app.waitFor({ objectName: 'settings-nav-shortcuts' });
  await app.click({ objectName: 'settings-nav-shortcuts' });
  const row = `settings-shortcut-row-ext.${EXT_ID}.slot-skrot`;
  await app.waitFor({ objectName: row }, 20_000);
  const [listed] = await app.find({ objectName: row });
  assert.ok(listed.text?.includes('Skrót żółwia'), listed.text);
  assert.ok(listed.text?.includes('K'), listed.text);
  await app.assertNoJsErrors();
});
