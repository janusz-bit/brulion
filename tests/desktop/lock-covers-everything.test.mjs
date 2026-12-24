// SPDX-License-Identifier: MIT
//
// A presentation and the image viewer fill the window. The lock screen has to cover them: they stood
// above it (z-index 900 and 1000 against its 120), and an app that was locked went on showing the
// slide or the picture. A locked app answers no question of a script about what it shows, so the
// pixels of the display are looked at: a colour that nothing else in the app has.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';
import { encodePng } from './lib/png.mjs';
import { X11Client } from './lib/x11.mjs';

const session = useApp({ after, afterEach }, { setup: true });
const isLinux = process.platform === 'linux';

const PIN = ['4', '8', '2', '9'];
const SLIDES = 'Tajna prezentacja';
const PICTURE = 'Tajny obraz żółwia';
const COLOUR = [214, 41, 255];

/** How many points of the app's window have the picture's colour on the display. */
async function secretPoints(app, x11) {
  const { width, height } = (await app.state()).window;
  const { x, y } = await x11.positionOfWindow(width, height);
  const { rgba } = await x11.captureRootRect(x, y, width, height);
  let points = 0;
  for (let i = 0; i < rgba.length; i += 4) {
    if (COLOUR.every((part, channel) => Math.abs(rgba[i + channel] - part) <= 6)) points += 1;
  }
  return points;
}

async function openNote(app, name) {
  await until(async () => {
    await app.control.call('open', { ref: name }).catch(() => {});
    return (await app.state()).pageTitle === name;
  }, `the note ${name} is open`);
  await app.idle();
}

async function setPin(app) {
  await app.control.call('command', { id: 'open-applock' });
  await app.waitFor({ objectName: 'applock-modal' });
  for (const field of ['applock-new-input', 'applock-confirm-input']) {
    await app.click({ objectName: field });
    await app.type(PIN.join(''));
  }
  await app.click({ objectName: 'applock-save-btn' });
  await app.waitFor({ objectName: 'applock-remove-btn' });
  await app.key('Escape');
  await app.waitFor({ objectName: 'applock-modal', gone: true });
}

async function unlock(app, x11) {
  await until(async () => {
    await x11.warpPointer(5, 5);
    await x11.pressKeys('Control+a', ...PIN, 'Enter');
    return until(async () => !(await app.state()).locked, 'the lock screen goes', 12_000);
  }, 'the PIN opens the app', 60_000);
  await app.waitFor({ objectName: 'lock-screen-overlay', gone: true });
}

/** `what` is on the display, and once the app is locked not one point of it is. */
async function lockCovers(app, x11, what) {
  await until(async () => (await secretPoints(app, x11)) > 5_000, `${what} is on the display`);
  await app.control.call('command', { id: 'lock-vault' });
  await until(async () => {
    const { locked, openPopups } = await app.state();
    return locked && openPopups?.some(({ objectName }) => objectName === 'lock-screen-overlay');
  }, 'the app is locked');
  await until(async () => {
    assert.equal(await secretPoints(app, x11), 0, 'points of it are seen');
    return true;
  }, `the lock screen covers ${what}`);
}

test('the lock screen covers a presentation and the image viewer', async (t) => {
  if (!isLinux) {
    t.skip('what is on the display is read from the X display');
    return;
  }
  const app = await session.app();
  const [width, height] = [600, 400];
  const data = Buffer.alloc(width * height * 4);
  for (let i = 0; i < data.length; i += 4) data.set([...COLOUR, 255], i);
  const assets = path.join(await app.vault(), 'assets');
  fs.mkdirSync(assets, { recursive: true });
  fs.writeFileSync(path.join(assets, 'tajne.png'), encodePng({ width, height, channels: 4, data }));
  await app.writeNote(`${SLIDES}.md`, '# Zażółć gęślą jaźń\n\n![tajne](assets/tajne.png)\n\n---\n\n# Drugi\n');
  await app.writeNote(`${PICTURE}.md`, '- ![tajne](assets/tajne.png)\n');
  await setPin(app);

  const x11 = await X11Client.connect(process.env.DISPLAY);
  try {
    await openNote(app, SLIDES);
    await app.click({ objectName: 'page-desktop-more-btn' });
    await app.click({ objectName: 'page-slides-btn' });
    await app.waitFor({ objectName: 'slides-modal' });
    await lockCovers(app, x11, 'the presentation');
    await unlock(app, x11);
    assert.equal(await app.exists({ objectName: 'slides-modal' }), true, 'it goes on after the unlock');
    await app.key('Escape');
    await app.waitFor({ objectName: 'slides-modal', gone: true });

    await openNote(app, PICTURE);
    if (await app.exists({ objectName: 'image-toolbar-toggle-0' })) {
      await app.click({ objectName: 'image-toolbar-toggle-0' });
    }
    await app.click({ objectName: 'image-open-0' });
    await app.waitFor({ objectName: 'ofm-image-lightbox' });
    await lockCovers(app, x11, 'the image viewer');
  } finally {
    await x11.warpPointer(x11.width - 1, x11.height - 1);
    x11.close();
  }
});
