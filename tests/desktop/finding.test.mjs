// Finding notes as a user does: the quick switcher (Ctrl+O) finds a page by a part of its name
// typed without Polish letters and opens it; Search, shown, takes the keys, finds text inside
// blocks and opens the page it is in.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

test('the quick switcher finds "Żółw" by "zolw" and opens it', async () => {
  const app = await session.app();
  await app.writeNote('Żółw.md', '- Gad z pancerzem\n');
  await app.writeNote('Zoologia.md', '- Nauka o zwierzętach\n');
  await app.writeNote('Wolna strona.md', '- nic\n');

  await app.key('Ctrl+O');
  const open = await until(async () => {
    const now = await app.state();
    return now.openPopups.some((popup) => popup.type === 'dialog') ? now : null;
  }, 'the switcher opens');
  assert.equal(open.focusedItem?.tag, 'input', JSON.stringify(open.focusedItem));
  await app.type('zolw');
  const options = await until(async () => {
    const found = await app.find({ type: 'option' });
    return found.length > 0 && found[0].text.startsWith('Żółw') ? found : null;
  }, 'the page is the first choice');
  assert.ok(!options.some((option) => option.text.startsWith('Zoologia')), JSON.stringify(options.map((o) => o.text)));

  await app.key('Return');
  await app.waitFor({ route: { view: 'page', path: 'Żółw.md' } });
  await app.waitFor({ text: 'Gad z pancerzem', exact: true });
  assert.deepEqual((await app.state()).openPopups, []);
});

test('Search takes the keys, finds text inside a block and opens its page', async () => {
  const app = await session.app();
  await app.writeNote('Staw.md', '# Staw\n\n- Na stawie pływa szara gęś i dwie kaczki\n- Brzeg porośnięty trzciną\n');
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });

  // As a user: the rail's Search, then typing at once.
  await app.click({ text: 'Szukaj', exact: true, type: 'button' });
  await app.waitFor({ route: 'search' });
  const focused = await until(async () => (await app.state()).focusedItem, 'the search field has the keys');
  assert.equal(focused.type, 'searchbox', JSON.stringify(focused));
  await app.type('szara gęś');

  const hit = await until(async () => {
    const found = await app.find({ text: 'pływa szara gęś', within: await app.handleOf('search-view'), type: 'button' });
    return found[0];
  }, 'the block\'s text is a result');
  assert.match(hit.text, /^Staw\b/);

  await app.click({ handle: hit.handle });
  await app.waitFor({ route: { view: 'page', path: 'Staw.md' } });
  await app.waitFor({ text: 'Na stawie pływa szara gęś i dwie kaczki', exact: true });
});

test('a search hit far down a page opens the page at that block', {
  todo: 'SearchView opens a result with openPage(pageId): the page at its top, the hit\'s `line` unused (docs/UI.md "Navigation", search)',
}, async () => {
  const app = await session.app();
  const lines = Array.from({ length: 150 }, (_, i) => `- Wiersz ${i + 1}`);
  lines[139] = '- Tutaj leży zakopany skarb';
  await app.writeNote('Mapa skarbu.md', `${lines.join('\n')}\n`);
  await app.control.call('navigate', { route: 'search' });
  await app.waitFor({ route: 'search' });
  await app.click({ type: 'searchbox' });
  await app.type('zakopany skarb');
  const hit = await until(
    async () => (await app.find({ text: 'zakopany skarb', within: await app.handleOf('search-view'), type: 'button' }))[0],
    'the hit is listed',
  );
  await app.click({ handle: hit.handle });
  await app.waitFor({ route: { view: 'page', path: 'Mapa skarbu.md' } });
  await until(async () => {
    const [block] = await app.find({ text: 'Tutaj leży zakopany skarb', exact: true, visibleOnly: false });
    return block?.onScreen;
  }, 'the hit\'s block is in view', 3_000);
});
