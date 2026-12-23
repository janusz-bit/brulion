// SPDX-License-Identifier: MIT
//
// Smaller phone defects, in the real desktop app at phone sizes:
//  1. 412×915: the keyboard bar leaves with its field (another view), "Select blocks" is released
//     by Escape, and a wiki link's menu offers no side panel and no split view.
//  2. 360×800: a long title of an agenda row stays clear of its badge.
//  3. 844×390: every language of the introduction can be scrolled clear of its footer and chosen.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { App, Profile, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

async function atSize(size, width) {
  const app = await session.restart(['--size', size]);
  const { window: win } = await app.state();
  assert.ok(Math.abs(win.width - width) <= 2, `expected ~${width} px width, got ${JSON.stringify(win)}`);
  // The start's own navigation to the journal is over before the test goes elsewhere.
  await app.waitFor({ objectName: 'journal-view' });
  await app.idle();
  return app;
}

async function selectButton(app, pressed) {
  return until(async () => {
    const [button] = await app.find({ objectName: 'mkb-select' });
    return button && Boolean(button.checked) === pressed ? button : null;
  }, `"Select blocks" is ${pressed ? 'pressed' : 'released'}`);
}

// First, before the shared profile below starts: a profile of its own.
test('844×390: the introduction scrolls every language clear of its footer', async () => {
  const profile = new Profile();
  let app;
  try {
    app = await App.start(profile, ['--size', '844x390']);
    await app.waitFor({ objectName: 'intro-lang-en' }, 30_000);
    await app.idle();
    await app.control.call('scroll', { x: 422, y: 200, dy: 99_000 });
    await app.idle();
    const [english] = await app.find({ objectName: 'intro-lang-en' });
    const [next] = await app.find({ objectName: 'intro-next-btn' });
    assert.ok(english && !english.obscured, `"English" is uncovered: ${JSON.stringify(english)}`);
    assert.ok(
      english.geometry.y + english.geometry.height <= next.geometry.y,
      `"English" ${JSON.stringify(english.geometry)} is above the footer ${JSON.stringify(next.geometry)}`,
    );
    await app.click({ objectName: 'intro-lang-en' });
    await app.waitFor({ text: 'Welcome to Brulion', exact: true });
    await app.assertNoJsErrors();
  } catch (error) {
    if (app) console.error(app.log());
    throw error;
  } finally {
    await app?.stop();
    profile.remove();
  }
});

test('412×915: the keyboard bar follows the edited field and the selection; no split or side panel entries', async () => {
  // Written while the window is wide: `writeNote` waits for the page tree to show the note.
  const wide = await session.app();
  await wide.writeNote('Notatka docelowa.md', '# Notatka docelowa\n\n- Drugi wiersz\n');
  await wide.writeNote(
    'Żółw.md',
    '# Żółw\n\n- Zażółć gęślą jaźń\n- Zobacz [[Notatka docelowa]]\n',
  );
  const app = await atSize('412x915', 412);
  await app.control.call('open', { ref: 'Żółw' });
  await app.waitFor({ text: 'Zażółć gęślą jaźń' });
  await app.idle();

  // "Select blocks" is the outliner's state: Escape (in the field, then on the list) releases it.
  await app.click({ text: 'Zażółć gęślą jaźń' });
  await app.waitFor({ objectName: 'mobile-keyboard-bar' });
  await app.click({ objectName: 'mkb-select' });
  await selectButton(app, true);
  await app.key('Escape');
  await app.waitFor({ objectName: 'mobile-keyboard-bar', gone: true });
  await app.key('Escape');
  await app.waitFor({ objectName: 'mobile-keyboard-bar' });
  await selectButton(app, false);

  // Another view takes the field off the page: the bar goes and the navigation pill is back.
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ objectName: 'mobile-keyboard-bar', gone: true });
  await app.waitFor({ objectName: 'mobile-pill' });

  // A narrow window draws no side panel and no split view, so a link's menu offers neither.
  await app.control.call('open', { ref: 'Żółw' });
  await app.waitFor({ text: 'Notatka docelowa', exact: true });
  await app.idle();
  await app.click({ text: 'Notatka docelowa', exact: true }, { button: 'right' });
  await app.waitFor({ objectName: 'link-context-menu' });
  assert.equal(await app.exists({ objectName: 'link-ctx-copy-link' }), true);
  assert.equal(await app.exists({ objectName: 'link-ctx-side-panel' }), false);
  assert.equal(await app.exists({ objectName: 'link-ctx-split' }), false);
  await app.key('Escape');
  await app.waitFor({ objectName: 'link-context-menu', gone: true });
});

test('360×800: the title of an agenda row does not run over its badge', async () => {
  const titles = [
    'Spotkanie zespołu o jedenastej',
    'Konstantynopolitańczykowianeczkatysiącletnia',
  ];
  const app = await atSize('360x800', 360);
  const today = await app.today();
  // (Not `writeNote`: that waits for the page tree, which a phone's window does not draw.)
  fs.writeFileSync(
    path.join(await app.vault(), 'Terminy.md'),
    `# Terminy\n\n${titles.map((title, i) => `- ${title} ⏰ ${today} 1${i}:00`).join('\n')}\n`,
  );
  await until(async () => {
    await app.control.call('open', { ref: 'Terminy' });
    return true;
  }, 'the watcher indexes the note');
  await app.control.call('navigate', { route: 'calendar' });
  await app.waitFor({ text: 'Agenda', exact: true });
  await app.click({ text: 'Agenda', exact: true });
  await app.waitFor({ objectName: 'calendar-agenda-list' });
  for (const title of titles) {
    await app.waitFor({ text: title, exact: true });
  }
  await app.idle();

  const rows = await app.find({ objectName: 'calendar-agenda-entry' });
  let checked = 0;
  for (const row of rows) {
    for (const title of titles) {
      const [name] = await app.find({ text: title, exact: true, within: row.handle });
      if (!name) continue;
      const [badge] = await app.find({ text: 'Przypomnienie', exact: true, within: row.handle });
      assert.ok(badge, `the row of "${title}" has its badge`);
      const a = name.geometry;
      const b = badge.geometry;
      const apart =
        a.x + a.width <= b.x + 0.5 ||
        b.x + b.width <= a.x + 0.5 ||
        a.y + a.height <= b.y + 0.5 ||
        b.y + b.height <= a.y + 0.5;
      assert.ok(apart, `"${title}" ${JSON.stringify(a)} runs over its badge ${JSON.stringify(b)}`);
      assert.ok(a.width >= 100, `"${title}" keeps a readable width: ${a.width}`);
      checked += 1;
    }
  }
  assert.equal(checked, titles.length, 'both rows were looked at');
  assert.equal((await app.state()).layoutHealth.overflow, false);
});
