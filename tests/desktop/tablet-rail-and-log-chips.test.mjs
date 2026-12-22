// SPDX-License-Identifier: MIT
//
// Two layout promises, measured in the real desktop app (the WebKit build decides whether
// `hyphens: auto` has a dictionary, so only a real window can say):
//   1. The tablet rail (820 px) writes every one-word label on one line — no word is split in the
//      middle without a hyphen or cut off — in Polish, English and German.
//   2. The log window's category chips are all there, inside the window, at 1200×800, 820 and 412 px
//      (they used to scroll sideways behind a hidden scrollbar, so `io`, `system` and `app` could
//      not be found).
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { sleep, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const LANGUAGES = ['pl', 'en', 'de'];
const CATEGORIES = ['all', 'sync', 'net', 'vault', 'index', 'reminders', 'io', 'app', 'system'];
/** The rail item's height with a one-line label (`min-height` of `.shell-rail--tablet .shell-rail__item`). */
const ONE_LINE_ITEM = 54;
const RAIL_WIDTH = 90;

async function setLanguage(app, language) {
  await app.control.call('set', { key: 'language', value: language });
  await sleep(250);
  await app.idle();
}

test('tablet rail at 820 px: no one-word label is split or cut off in pl, en and de', async () => {
  const app = await session.restart(['--size', '820x900']);
  const { window: win } = await app.state();
  assert.equal(win.width, 820, `expected an 820 px window, got ${JSON.stringify(win)}`);

  for (const language of LANGUAGES) {
    await setLanguage(app, language);
    const buttons = await app.find({ type: 'button', limit: 80 });
    const rail = buttons.filter((b) => b.geometry.x < RAIL_WIDTH && b.geometry.width <= RAIL_WIDTH);
    // Dziennik / Journal / Tagebuch … Ustawienia: the rail's destinations are all there.
    assert.ok(rail.length >= 10, `${language}: expected the rail's items, found ${rail.length}`);
    const oneWord = rail.filter((b) => /^\p{L}+$/u.test((b.text ?? '').trim()));
    assert.ok(oneWord.length >= 8, `${language}: expected one-word labels, found ${oneWord.length}`);
    const wrapped = oneWord.filter((b) => b.geometry.height > ONE_LINE_ITEM);
    assert.deepEqual(
      wrapped.map((b) => `${b.text} (${b.geometry.height} px)`),
      [],
      `${language}: a one-word label was split over two lines`,
    );
    const st = await app.state();
    assert.equal(st.layoutHealth.overflow, false, `${language}: ${JSON.stringify(st.layoutHealth.overflowing)}`);
  }
});

test('log window: every category chip is inside the window at 1200×800, 820 and 412 px', async () => {
  let app = await session.app();
  for (const size of ['1200x800', '820x900', '412x915']) {
    app = await session.restart(['--size', size]);
    for (const language of LANGUAGES) {
      await setLanguage(app, language);
      await app.control.call('command', { id: 'logs-open' });
      await app.waitFor({ objectName: 'logs-modal' });
      const [modal] = await app.find({ objectName: 'logs-modal' });
      const boxes = [];
      for (const category of CATEGORIES) {
        const [chip] = await app.find({ objectName: `logs-cat-${category}` });
        assert.ok(chip, `${size} ${language}: chip ${category} is missing`);
        const g = chip.geometry;
        assert.ok(
          g.x >= modal.geometry.x - 1.5 &&
            g.x + g.width <= modal.geometry.x + modal.geometry.width + 1.5,
          `${size} ${language}: chip ${category} (${JSON.stringify(g)}) sticks out of the window (${JSON.stringify(modal.geometry)})`,
        );
        boxes.push([category, g]);
      }
      for (const [i, [a, ga]] of boxes.entries()) {
        for (const [b, gb] of boxes.slice(i + 1)) {
          const apart =
            ga.x + ga.width <= gb.x + 1 || gb.x + gb.width <= ga.x + 1 ||
            ga.y + ga.height <= gb.y + 1 || gb.y + gb.height <= ga.y + 1;
          assert.ok(apart, `${size} ${language}: chips ${a} and ${b} overlap`);
        }
      }
      await app.key('Escape');
      await app.waitFor({ objectName: 'logs-modal', gone: true });
    }
  }
});
