// The context menus of the items that have actions: a right-click (or the ContextMenu key) on a tab,
// a search result, a `[[wiki link]]`, an external link and a table's column header opens the menu of
// what that item can already do; Escape closes it and gives the focus back to the item
// (web/src/shell/itemContextMenu.tsx, docs/TAURI.md "Desktop end-to-end tests").
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const PAGE = '# Strony QA\r\n\r\n- Zobacz [[Zażółć gęślą jaźń]] oraz [[Nie ma takiej strony]].\r\n- Strona: [Żółwik](https://example.org/zażółć) i https://example.com/a.\r\n- | Pozycja | Koszt żółwia |\r\n  |---|---|\r\n  | Serwer | 100 |\r\n';
const TARGET = '# Zażółć gęślą jaźń\r\n\r\n- Żółw błotny mieszka w stawie\r\n';

async function popups(app) {
  return (await app.state()).openPopups.map((popup) => popup.objectName);
}

async function closeMenu(app, objectName) {
  await app.key('Escape');
  await until(async () => !(await popups(app)).includes(objectName), `${objectName} closes`);
}

async function openPage(app) {
  await app.writeNote('Zażółć gęślą jaźń.md', TARGET);
  await app.writeNote('Strony QA.md', PAGE);
  await until(async () => {
    try {
      await app.control.call('open', { ref: 'Strony QA' });
      return true;
    } catch {
      return false;
    }
  }, 'the watcher shows the new pages');
  await app.waitFor({ text: 'Strona:' }, 20_000);
  await app.idle();
}

test('a right-click on a tab opens its menu, Escape closes it, and the tab stays as it was', async () => {
  const app = await session.app();
  await openPage(app);
  const strip = await app.handleOf('tab-strip');
  const [tab] = await app.find({ type: 'tab', within: strip });
  assert.ok(tab, 'a tab is shown');
  const selectedBefore = (await app.state()).currentRoute;

  await app.click({ handle: tab.handle }, { button: 'right' });
  await app.waitFor({ objectName: 'tab-context-menu' });
  assert.ok((await app.find({ objectName: 'tab-ctx-pin' })).length === 1, 'Pin tab is offered');
  assert.deepEqual((await app.state()).currentRoute, selectedBefore);

  await closeMenu(app, 'tab-context-menu');
  await app.assertNoJsErrors();
});

test('a right-click on a link opens the link\'s own menu, not the block\'s', async () => {
  const app = await session.app();
  await openPage(app);

  const [external] = await app.find({ text: 'Żółwik', exact: true, type: 'link' });
  await app.click({ handle: external.handle }, { button: 'right' });
  await app.waitFor({ objectName: 'external-link-context-menu' });
  assert.deepEqual(await popups(app), ['external-link-context-menu']);
  assert.equal((await app.find({ objectName: 'ext-link-ctx-copy-address' })).length, 1);
  await closeMenu(app, 'external-link-context-menu');

  const [wiki] = await app.find({ text: 'Zażółć gęślą jaźń', exact: true, type: 'button', within: await app.handleOf('page-view') });
  assert.ok(wiki, 'the wiki link is shown');
  await app.click({ handle: wiki.handle }, { button: 'right' });
  await app.waitFor({ objectName: 'link-context-menu' });
  assert.deepEqual(await popups(app), ['link-context-menu']);
  assert.equal((await app.find({ objectName: 'link-ctx-side-panel' })).length, 1);
  await closeMenu(app, 'link-context-menu');
  await app.assertNoJsErrors();
});

test('a right-click on a table\'s column header opens the same popover as its more button', async () => {
  const app = await session.app();
  await openPage(app);

  await app.click({ objectName: 'itable-header-1' }, { button: 'right' });
  await app.waitFor({ objectName: 'itable-sort-filter-popover' });
  await app.key('Escape');
  await until(async () => !(await popups(app)).includes('itable-sort-filter-popover'), 'the popover closes');
  await app.assertNoJsErrors();
});

test('a right-click on a search result opens the page actions of that page', async () => {
  const app = await session.app();
  await openPage(app);
  await app.control.call('navigate', { route: 'search' });
  await app.waitFor({ route: { view: 'search' } });
  // The route is set at once; the view's code can still be on its way right after a start.
  await app.waitFor({ objectName: 'search-view' });
  await app.click({ type: 'searchbox' });
  await app.type('żółw');
  const hit = await until(async () => {
    const found = await app.find({ objectName: 'search-result-Zażółć gęślą jaźń.md' });
    return found[0] ?? null;
  }, 'the search finds the page');

  await app.click({ handle: hit.handle }, { button: 'right' });
  await app.waitFor({ objectName: 'search-result-context-menu' });
  const items = await app.find({ type: 'menuitem' });
  assert.deepEqual(
    items.map((item) => item.objectName),
    ['search-ctx-open', 'search-ctx-side-panel', 'search-ctx-split', 'search-ctx-copy-link'],
  );
  await closeMenu(app, 'search-result-context-menu');
  await app.assertNoJsErrors();
});
