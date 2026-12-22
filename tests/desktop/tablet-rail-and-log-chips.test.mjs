// SPDX-License-Identifier: MIT
//
// Two layout promises, measured in the real desktop app (the WebKit build decides whether
// `hyphens: auto` has a dictionary, so only a real window can say):
//   1. The tablet rail (820 px) writes every one-word label on one line — no word is split in the
//      middle without a hyphen or cut off — in Polish, English and German.
//   2. The log window's category chips are all there, inside the window, at 1200×800, 820 and 412 px
//      (they used to scroll sideways behind a hidden scrollbar, so `io`, `system` and `app` could
//      not be found); on a low window (844×390) the filters are folded behind a button, at least
//      four log rows stay visible, and the chips are all there once it is pressed.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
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
  // As first-run.test.mjs: the width asked for, give or take what a platform's frame takes.
  assert.ok(Math.abs(win.width - 820) <= 2, `expected an 820 px window, got ${JSON.stringify(win)}`);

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

test('tablet rail at 820 px: the sync button\'s long text breaks at a hyphen when a sync is set up', async () => {
  const app = await session.restart(['--size', '820x900']);
  const target = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-rail-sync-'));
  try {
    await setLanguage(app, 'pl'); // an earlier test of this file may have left another language
    // Settings → Sync → Folder (Polish, as the setup chose), save, sync: the rail then says
    // "Zsynchronizowano" instead of "To urządzenie".
    await app.control.call('navigate', { route: 'settings' });
    await app.click({ objectName: 'settings-nav-sync' });
    await app.click({ text: 'Folder', type: 'button', exact: true });
    await app.waitFor({ objectName: 'sync-local-folder-input' });
    await app.click({ objectName: 'sync-local-folder-input' });
    await app.type(target);
    await app.click({ text: 'Zapisz konfigurację', type: 'button', exact: true });
    await app.waitFor({ text: 'Zapisano konfigurację synchronizacji' });
    await app.click({ text: 'Synchronizuj teraz', type: 'button', exact: true });
    await app.idle();
    await app.control.call('navigate', { route: 'journal' });
    await app.waitFor({ objectName: 'rail-sync-btn' });
    for (const [language, text] of [
      ['pl', 'Zsynchronizowano'],
      ['de', 'Synchronisiert'],
      ['en', 'Synced'],
    ]) {
      await setLanguage(app, language);
      // The first sync may still run when the journal is shown.
      await app.waitFor({ objectName: 'rail-sync-btn', text, exact: true });
      const [button] = await app.find({ objectName: 'rail-sync-btn' });
      // The button is at most two lines of 10.5 px text high and as wide as the rail, nothing wider.
      assert.ok(button.geometry.width <= RAIL_WIDTH, `${language}: ${JSON.stringify(button.geometry)}`);
      assert.ok(button.geometry.height <= 62, `${language}: ${JSON.stringify(button.geometry)}`);
      const st = await app.state();
      assert.equal(st.layoutHealth.overflow, false, `${language}: ${JSON.stringify(st.layoutHealth.overflowing)}`);
    }
  } finally {
    fs.rmSync(target, { recursive: true, force: true });
  }
});

/** The CSS folds the filters behind a button in a window this low (`@media (max-height: 520px)`). */
const LOW_WINDOW = 520;
/** What a landscape phone's log must keep: rows you can read, with the filters folded. */
const MIN_ROWS = 4;

test('log window: every category chip is inside the window at 1200×800, 820, 412, 844×390 and 1200×480', async () => {
  let app = await session.app();
  // A runner's display may be smaller than the size asked for (a CI Mac's is 1024 px wide): what is
  // measured is the window the app reports, never the number in the argument.
  for (const size of ['1200x800', '820x900', '412x915', '844x390', '1200x480']) {
    app = await session.restart(['--size', size]);
    const { window: win } = await app.state();
    const low = win.height <= LOW_WINDOW;
    for (const language of LANGUAGES) {
      await setLanguage(app, language);
      await app.control.call('command', { id: 'logs-open' });
      await app.waitFor({ objectName: 'logs-modal' });
      const where = `${size} (${win.width}×${win.height}) ${language}`;
      const [modal] = await app.find({ objectName: 'logs-modal' });
      assert.ok(
        modal.geometry.y >= 0 && modal.geometry.y + modal.geometry.height <= win.height,
        `${where}: the log (${JSON.stringify(modal.geometry)}) goes past the window`,
      );

      if (low) {
        // Folded: the log keeps its rows, and the button says where the filters went.
        await app.waitFor({ objectName: 'logs-row' });
        await app.idle();
        const [list] = await app.find({ objectName: 'logs-list' });
        const rows = (await app.find({ objectName: 'logs-row', limit: 60 })).filter(
          (r) =>
            r.geometry.y >= list.geometry.y - 1 &&
            r.geometry.y + r.geometry.height <= list.geometry.y + list.geometry.height + 1,
        );
        assert.ok(
          rows.length >= MIN_ROWS,
          `${where}: only ${rows.length} log rows are visible (list ${JSON.stringify(list.geometry)})`,
        );
        assert.equal(await app.exists({ objectName: 'logs-cat-io' }), false, `${where}: filters are folded`);
        await app.click({ objectName: 'logs-filters-toggle' });
        await app.waitFor({ objectName: 'logs-cat-io' });
      }

      const boxes = [];
      for (const category of CATEGORIES) {
        const [chip] = await app.find({ objectName: `logs-cat-${category}` });
        assert.ok(chip, `${where}: chip ${category} is missing`);
        const g = chip.geometry;
        assert.ok(
          g.x >= modal.geometry.x - 1.5 &&
            g.x + g.width <= modal.geometry.x + modal.geometry.width + 1.5 &&
            g.y >= modal.geometry.y - 1.5 &&
            g.y + g.height <= modal.geometry.y + modal.geometry.height + 1.5,
          `${where}: chip ${category} (${JSON.stringify(g)}) sticks out of the window (${JSON.stringify(modal.geometry)})`,
        );
        boxes.push([category, g]);
      }
      for (const [i, [a, ga]] of boxes.entries()) {
        for (const [b, gb] of boxes.slice(i + 1)) {
          const apart =
            ga.x + ga.width <= gb.x + 1 || gb.x + gb.width <= ga.x + 1 ||
            ga.y + ga.height <= gb.y + 1 || gb.y + gb.height <= ga.y + 1;
          assert.ok(apart, `${where}: chips ${a} and ${b} overlap`);
        }
      }
      await app.key('Escape');
      await app.waitFor({ objectName: 'logs-modal', gone: true });
    }
  }
});
