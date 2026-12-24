// The size of the app's text in the real WebView: every size is in rem, and the root font size is
// the user's "UI & editor zoom" times the interface scale times the system's font size. On Android
// the plugin writes the last one (`--brulion-font-scale`); here a CSS snippet does, at the end.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const SNIPPET_FILE = '.brulion/snippets/większa-czcionka.css';

/** The root font size in px, from that of `body` (`--brulion-text-body`, 0.875rem). */
async function rootSize(app) {
  const { root } = await app.control.call('inspect', { depth: 0, properties: true });
  return Number.parseFloat(root.properties.style['font-size']) / 0.875;
}

/** Waits for a root font size of `px`; fails with the size it has. */
async function expectRoot(app, px, when) {
  let size;
  await until(async () => {
    size = await rootSize(app);
    return Math.abs(size - px) < 0.01;
  }, `${when}: a root font size of ${px} px`, 5_000).catch((err) => {
    throw new Error(`${err.message}; it is ${size} px`);
  });
}

async function openAppearance(app) {
  await app.control.call('navigate', { route: 'settings' });
  await app.click({ objectName: 'settings-nav-appearance' });
  await app.waitFor({ objectName: 'settings-font-scale-slider' });
}

async function setZoom(app, zoom) {
  const handle = await app.handleOf('settings-font-scale-slider');
  await app.control.call('setProperty', { handle, name: 'value', value: String(zoom) });
}

async function clickIn(app, objectName, text) {
  const [item] = await app.find({ text, exact: true, within: await app.handleOf(objectName) });
  assert.ok(item, `"${text}" in ${objectName}`);
  await app.click({ handle: item.handle });
}

test('every zoom multiplies every interface scale', async () => {
  const app = await session.app();
  await expectRoot(app, 16, 'a new profile');
  await openAppearance(app);
  for (const scale of [85, 100, 110, 125]) {
    await app.control.call('set', { key: 'interfaceScale', value: scale });
    for (const zoom of [0.85, 1, 1.1, 1.25]) {
      await setZoom(app, zoom);
      await expectRoot(app, (16 * zoom * scale) / 100, `the zoom ${zoom} at the interface scale ${scale}`);
    }
  }
});

test('the zoom is there after a change of theme and a restart', async () => {
  let app = await session.app();
  await openAppearance(app);
  await app.control.call('set', { key: 'interfaceScale', value: 100 });
  await setZoom(app, 1.1);
  await expectRoot(app, 17.6, 'the zoom 1.1');
  await app.control.call('set', { key: 'themeMode', value: 'light' });
  await app.idle();
  await expectRoot(app, 17.6, 'the light theme');

  app = await session.restart();
  await app.waitFor({ objectName: 'journal-view' }, 30_000);
  await expectRoot(app, 17.6, 'after the restart');
  await openAppearance(app);
  await app.waitFor({ text: '(110%)' });
});

test('"Przywróć wygląd" ends the zoom at once', async () => {
  const app = await session.app();
  await openAppearance(app);
  await setZoom(app, 1.25);
  await expectRoot(app, 20, 'the zoom 1.25');
  await app.click({ objectName: 'settings-reset-look-btn' });
  await app.waitFor({ objectName: 'settings-reset-look-confirm' });
  await clickIn(app, 'settings-reset-look-confirm', 'Przywróć');
  await expectRoot(app, 16, 'the look reset');
  await app.waitFor({ text: '(100%)' });
});

test("the system's font size is a factor of its own", async () => {
  const app = await session.app();
  await openAppearance(app);
  await setZoom(app, 1);
  await app.click({ objectName: 'snippets-new-btn' });
  await app.click({ objectName: 'snippets-name-input' });
  await app.type('większa-czcionka.css');
  await app.click({ objectName: 'snippets-css-input' });
  // (macOS makes "—" of "--" and curly quotes of straight ones, unless the app says no.)
  const css = `:root[data-theme] { --brulion-font-scale: 1.15; } /* "ą" 'ę' -- ł */`;
  await app.type(css);
  await clickIn(app, 'settings-snippets-panel', 'Zapisz');
  await until(async () => (await app.read(SNIPPET_FILE)) !== '', 'the snippet is saved');
  assert.equal(await app.read(SNIPPET_FILE), css, 'the CSS is saved as it was typed');
  await expectRoot(app, 18.4, "the system's size 1.15 without a zoom");
  await setZoom(app, 1.1);
  await expectRoot(app, 20.24, "the system's size 1.15 and the zoom 1.1");
});
