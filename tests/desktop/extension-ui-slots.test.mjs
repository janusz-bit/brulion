// SPDX-License-Identifier: MIT
//
// The extensions' items of the UI in the real desktop app (docs/EXTENSIONS.md "Items of the UI",
// TODO.md "P2: extensions' items of the UI"): a notebook extension puts an item into the top bar,
// a tab's menu, the folder tree's menu and the `/` menu, and gives a command a suggested shortcut.
// Each item is used as a person uses it, and what its command wrote is read from the disk: the
// command learned the page it was used on (`ctx.page`). The suggested key runs its command and is
// listed in Settings → Keyboard shortcuts. (The phone's places — the bottom navigation, the
// keyboard's toolbar — and the share dialogs are covered by Vitest: `web/src/shell/
// extensionContributionSlots.test.tsx`.)
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const EXT_PAGE = 'Rozszerzenia/Sloty.md';
const EXT_ID = `page:${EXT_PAGE}`;

const EXT_SOURCE = `---
tags: [extension]
permissions: [write, app]
---

Miejsca rozszerzeń w interfejsie: test aplikacji.

\`\`\`luau
local function record(where, ctx)
    brulion.write("Miejsce " .. where, "strona:" .. (ctx.page or "") .. "\\n")
    return "zapisano " .. where
end

brulion.command("pasek", function(ctx) return record("pasek", ctx) end, { label = "Pasek żółwia" })
brulion.command("karta", function(ctx) return record("karta", ctx) end, { label = "Karta żółwia" })
brulion.command("drzewo", function(ctx) return record("drzewo", ctx) end, { label = "Drzewo żółwia" })
brulion.command("skrot", function(ctx) return record("skrot", ctx) end, {
    label = "Skrót żółwia",
    key = "Ctrl+Alt+Shift+K",
})

brulion.app.contribute("toolbar", { id = "s-pasek", label = "Pasek żółwia", icon = "calendar-check", command = "pasek" })
brulion.app.contribute("tabMenu", { id = "s-karta", label = "Karta żółwia", icon = "calendar-range", command = "karta" })
brulion.app.contribute("folderMenu", { id = "s-drzewo", label = "Drzewo żółwia", icon = "folder", command = "drzewo" })
brulion.app.contribute("slash", { id = "s-wstaw", label = "Wstawka żółwia", insert = "Wstawione przez żółwia" })
\`\`\`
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
    const extPath = path.join(vault, ...EXT_PAGE.split('/'));
    fs.mkdirSync(path.dirname(extPath), { recursive: true });
    fs.writeFileSync(extPath, EXT_SOURCE);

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
        return items.some((item) => item.extension === EXT_ID && item.id === 's-pasek') ? true : null;
      },
      'the extension’s items are contributed',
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
  await app.waitFor({ objectName: 'ext-contrib-toolbar-s-pasek' }, 20_000);
  const [button] = await app.find({ objectName: 'ext-contrib-toolbar-s-pasek' });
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
  await app.click({ objectName: 'ext-contrib-toolbar-s-pasek' });
  assert.equal(await written(app, 'pasek'), 'strona:Dom\n');

  // A tab's menu: its command gets the tab's page.
  const strip = await app.handleOf('tab-strip');
  const tabs = await app.find({ type: 'tab', within: strip });
  const domTab = tabs.find((tab) => tab.text?.includes('Dom'));
  assert.ok(domTab, JSON.stringify(tabs.map((tab) => tab.text)));
  await app.click({ handle: domTab.handle }, { button: 'right' });
  await app.waitFor({ objectName: 'tab-context-menu' });
  await app.click({ objectName: `tab-ctx-ext-${EXT_ID}-s-karta` });
  assert.equal(await written(app, 'karta'), 'strona:Dom\n');

  // The folder tree's menu: its command gets the row (a page's row: that page).
  const tree = await app.handleOf('page-tree');
  const rows = await app.find({ text: 'Dom', exact: true, within: tree });
  assert.ok(rows.length > 0, 'the page’s row is in the tree');
  await app.click({ handle: rows[rows.length - 1].handle }, { button: 'right' });
  await app.waitFor({ objectName: 'pagetree-context-menu' });
  await app.click({ objectName: `pagetree-ctx-ext-${EXT_ID}-s-drzewo` });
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
  const row = `settings-shortcut-row-ext.${EXT_ID}.skrot`;
  await app.waitFor({ objectName: row }, 20_000);
  const [listed] = await app.find({ objectName: row });
  assert.ok(listed.text?.includes('Skrót żółwia'), listed.text);
  assert.ok(listed.text?.includes('K'), listed.text);
  await app.assertNoJsErrors();
});
