// Shift+Tab in a note another program wrote with both tabs and spaces (the real app): a block keeps
// its children in the file. Outdenting took the whole tab of the child below, which then read back
// as the block's sibling. (Both rows come out by the two columns the block had.)
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

test('Shift+Tab on a block indented by spaces keeps the child indented by a tab', async () => {
  let app = await session.app();
  const file = 'Mieszane wcięcia.md';
  const before = '# Mieszane wcięcia\n\n- Zakupy\n  - Żółw i gęś\n\t- Karma dla żółwia\n- Koniec\n';
  await app.writeNote(file, before);
  await app.control.call('open', { ref: 'Mieszane wcięcia' });
  await app.waitFor({ route: { view: 'page', path: file } });
  await app.click({ text: 'Żółw i gęś', exact: true });
  await app.key('Shift+Tab');
  await until(async () => (await app.read(file)) !== before, 'the block is outdented');
  await app.idle();
  const outdented =
    '# Mieszane wcięcia\n\n- Zakupy\n- Żółw i gęś\n  - Karma dla żółwia\n- Koniec\n';
  assert.equal(await app.read(file), outdented);

  app = await session.restart();
  assert.equal(await app.read(file), outdented, 'the note is as it was after a restart');
  await app.assertNoJsErrors();
});
