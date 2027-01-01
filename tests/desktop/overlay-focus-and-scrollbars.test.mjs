// SPDX-License-Identifier: MIT
//
// What opens over the page, in the real app: Escape gives the focus back after each menu and popover
// opened with the right button and after the start screen (`layoutHealth` has no `focus-lost`
// finding), a link's preview stays inside the window and leaves when a menu opens, and on Linux no
// scrollbar of the page is painted over what is open (WebKitGTK paints overlay scrollbars after the
// whole page, whatever the z-index), which only the display's own pixels show.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';
import { X11Client } from './lib/x11.mjs';

const session = useApp({ after, afterEach }, { setup: true, env: { BRULION_SPELL_BUNDLED_ONLY: '1' } });

const PAGE = [
  '# Strony QA',
  '',
  '- Tekst przed odnośnikiem w wierszu [[Zażółć gęślą jaźń]]',
  '- Zwykły wiersz notatki',
  '- Wczoraj napisałem bląd w notatce',
  '- ## Nagłówek w bloku',
  ...Array.from({ length: 60 }, (_, i) => `- Wiersz numer ${i} z dłuższym tekstem, który wypełnia stronę`),
  '',
].join('\n');

/** Writes the pages and opens the one the tests are about. */
async function openPage(app) {
  await app.writeNote('Zażółć gęślą jaźń.md', '# Zażółć gęślą jaźń\n\n- Żółw błotny mieszka w stawie\n');
  await app.writeNote('Strony QA.md', PAGE);
  await showPage(app);
}

async function showPage(app) {
  // An `open` that comes too early (the watcher has not seen the page, the window has just started)
  // fails or is dropped.
  await until(async () => {
    try {
      await app.control.call('open', { ref: 'Strony QA' });
      await app.waitFor({ text: 'Zwykły wiersz notatki' }, 3_000);
      return true;
    } catch {
      return false;
    }
  }, 'the page opens', 60_000);
  await app.idle();
}

const openPopups = async (app) => (await app.state()).openPopups.map((popup) => popup.objectName);

/** Runs `open`, closes what it opened with Escape and says where the focus went. */
async function focusAfterEscape(app, objectName, open) {
  const before = (await app.state()).layoutHealth.checks.focusReturn;
  await open();
  await app.waitFor({ objectName });
  // The tracker looks at the page a moment after it changes: an overlay closed at once is not seen.
  await app.idle();
  await app.key('Escape');
  await app.waitFor({ objectName, gone: true });
  const state = await until(async () => {
    const now = await app.state();
    return now.layoutHealth.checks.focusReturn.closes > before.closes ? now : null;
  }, `the focus tracker judged the close of ${objectName}`);
  const lost = state.layoutHealth.findings.filter((finding) => finding.kind === 'focus-lost');
  assert.deepEqual(lost, [], `the focus did not come back after ${objectName}`);
  assert.ok(state.focusedItem, `something has the focus after ${objectName}`);
  return state.focusedItem;
}

/** The tracker judges a close only when it knows what had the focus before. */
async function focusThePage(app) {
  await app.openBlock({ text: 'Zwykły wiersz notatki', exact: true });
}

test('Escape gives the focus back after the menus opened with the right button', async () => {
  const app = await session.app();
  await openPage(app);

  for (const text of ['Zwykły wiersz notatki', 'Nagłówek w bloku']) {
    await focusThePage(app);
    await focusAfterEscape(app, 'block-menu', async () => {
      const [block] = await app.find({ text, exact: text !== 'Zwykły wiersz notatki', visibleOnly: true });
      assert.ok(block, `${text} is on the page`);
      await app.click({ handle: block.handle }, { button: 'right' });
    });
  }

  await focusThePage(app);
  const [mark] = await until(async () => {
    const marks = await app.find({ objectName: 'spell-mark' });
    return marks.length > 0 ? marks : null;
  }, 'the misspelled word is underlined');
  await focusAfterEscape(app, 'spell-popover', () => app.click({ handle: mark.handle }, { button: 'right' }));
  await app.assertNoJsErrors();
});

test('Escape gives the focus back after the start screen', async () => {
  const app = await session.app();
  await openPage(app);
  await focusThePage(app);
  await app.click({ objectName: 'rail-vault-btn' });
  await app.waitFor({ objectName: 'vault-open-start-screen-btn' });
  await app.idle();
  const focused = await focusAfterEscape(app, 'start-view', () =>
    app.click({ objectName: 'vault-open-start-screen-btn' }),
  );
  assert.equal(focused.objectName, 'rail-vault-btn');
  await app.assertNoJsErrors();
});

/** The window of the app on the display nobody else uses. */
async function windowOnScreen(app, x11) {
  const { width, height } = (await app.state()).window;
  return x11.positionOfWindow(width, height);
}

test('the preview of a link stays inside the window and leaves when a menu opens', async (t) => {
  if (process.platform !== 'linux') {
    t.skip('the pointer that hovers is the X display\'s');
    return;
  }
  const app = await session.app();
  await openPage(app);
  const x11 = await X11Client.connect(process.env.DISPLAY);
  try {
    const origin = await windowOnScreen(app, x11);
    // The link near the right edge of the text column: 300 px of preview do not fit beside it
    // there.
    const [link] = await app.find({ text: 'Zażółć gęślą jaźń', exact: true, type: 'button', within: await app.handleOf('page-view') });
    const { x, y, width, height } = link.geometry;
    const at = { x: Math.round(x + width / 2), y: Math.round(y + height / 2) };
    await x11.warpPointer(origin.x + at.x, origin.y + at.y);
    await app.waitFor({ objectName: 'link-hover-preview' });
    await app.waitFor({ text: 'Żółw błotny mieszka w stawie' });
    const { layoutHealth, window } = await app.state();
    assert.deepEqual(layoutHealth.clippedPopups, [], 'the preview is not cut');
    const [preview] = await app.find({ objectName: 'link-hover-preview' });
    assert.ok(preview.geometry.x >= 0 && preview.geometry.x + preview.geometry.width <= window.width);

    await app.click({ handle: link.handle }, { button: 'right' });
    await app.waitFor({ objectName: 'link-context-menu' });
    await app.waitFor({ objectName: 'link-hover-preview', gone: true });
    // Longer than the hover's delay: none opens under the open menu either.
    await new Promise((resolve) => setTimeout(resolve, 600));
    assert.deepEqual(await openPopups(app), ['link-context-menu']);
    assert.equal(await app.exists({ objectName: 'link-hover-preview' }), false);
    await app.key('Escape');
    await app.waitFor({ objectName: 'link-context-menu', gone: true });
  } finally {
    await x11.warpPointer(x11.width - 1, x11.height - 1);
    x11.close();
  }
  await app.assertNoJsErrors();
});

/**
 * The longest unbroken vertical line, in pixels, that is not of the background (the colour of the
 * picture's most pixels): text and icons break within a row, a scrollbar goes on across rows.
 */
function longestVerticalLine({ width, height, rgba }) {
  const at = (x, y) => rgba.readUInt32LE((y * width + x) * 4);
  const counts = new Map();
  for (let i = 0; i < width * height; i += 1) {
    const colour = rgba.readUInt32LE(i * 4);
    counts.set(colour, (counts.get(colour) ?? 0) + 1);
  }
  const background = [...counts].sort((a, b) => b[1] - a[1])[0][0];
  let longest = 0;
  for (let x = 0; x < width; x += 1) {
    let run = 0;
    for (let y = 0; y < height; y += 1) {
      run = at(x, y) === background ? 0 : run + 1;
      longest = Math.max(longest, run);
    }
  }
  return longest;
}

test('no scrollbar of the page is painted over an open menu', async (t) => {
  if (process.platform !== 'linux') {
    t.skip('only WebKitGTK paints the page\'s overlay scrollbars over everything');
    return;
  }
  const app = await session.app();
  await openPage(app);
  const x11 = await X11Client.connect(process.env.DISPLAY);
  try {
    const origin = await windowOnScreen(app, x11);
    const [page] = await app.find({ objectName: 'page-view' });
    const right = page.geometry.x + page.geometry.width;
    // The menu is pushed back from the window's edge: only with the inspector beside the page does it
    // lie over the page's scrollbar.
    assert.ok(right + 24 < (await app.state()).window.width, 'the inspector is open');
    await x11.warpPointer(origin.x + right - 200, origin.y + 500);
    // The strip at the sheet's right edge, where its scrollbar is.
    const strip = () => x11.captureRootRect(origin.x + right - 16, origin.y + 60, 14, 400);
    // The page may still glide after the wheel, and a scroll closes a menu: then once more without
    // restarting the wheel glide while the overlay scrollbar is already visible.
    await until(async () => {
      if (longestVerticalLine(await strip()) < 60) {
        await x11.wheelDown(1);
        await app.idle();
        if (longestVerticalLine(await strip()) < 60) return false;
      }
      await app.click({ x: Math.round(right - 150), y: 500 }, { button: 'right' });
      await app.idle();
      return app.exists({ objectName: 'block-menu' });
    }, 'a menu opens over the scrollbar that is shown');
    const [menu] = await app.find({ objectName: 'block-menu' });
    const { x, y, width, height } = menu.geometry;
    assert.ok(x < right - 16 && x + width > right, 'the menu lies over the scrollbar');
    // Without the menu's own rounded border.
    const shot = await x11.captureRootRect(
      Math.round(origin.x + x) + 8, Math.round(origin.y + y) + 8, Math.round(width) - 16, Math.round(height) - 16,
    );
    const line = longestVerticalLine(shot);
    assert.ok(line < 60, `a line of ${line} px goes through the menu's rows`);
    await app.key('Escape');
    await app.waitFor({ objectName: 'block-menu', gone: true });
  } finally {
    await x11.warpPointer(x11.width - 1, x11.height - 1);
    x11.close();
  }
  await app.assertNoJsErrors();
});

test('at phone width a heading, which has no control, takes the focus itself', async () => {
  // Written at the desktop's width: `writeNote` waits for the page in the tree, which a phone hides.
  await openPage(await session.app());
  const app = await session.restart(['--size', '412x915']);
  await showPage(app);
  await focusThePage(app);
  const [heading] = await app.find({ text: 'Nagłówek w bloku', exact: true });
  const focused = await focusAfterEscape(app, 'block-menu', () =>
    app.click({ handle: heading.handle }, { button: 'right' }),
  );
  // The row is a plain element without a name of its own: it is known by where it stands.
  const [row, text] = [focused.geometry, heading.geometry];
  assert.equal(focused.type, 'div');
  assert.ok(row.y <= text.y && row.y + row.height >= text.y + text.height, JSON.stringify([row, text]));
  await app.assertNoJsErrors();
});
