// The remote control itself, against the real window: what `brulion-cli app …` and the MCP tools
// of an AI agent rely on (docs/CLI.md "Remote control").
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { canScreenshot, until, useApp, usesPort } from './lib/app.mjs';
import { ControlError } from './lib/control.mjs';
import { assertJsErrorsShape } from './lib/js-errors.mjs';
import { readPng } from './lib/png.mjs';

const session = useApp({ after, afterEach }, { setup: true });

/** brulion-cli, where it reaches the app (its socket; scripts/desktop-test.sh --cli). */
const cli = usesPort ? '' : (process.env.BRULION_CLI ?? '');

/**
 * Types `text` in one command and gives the command's answer: `brulion-cli app type` where there
 * is a command line for it, the same request without it elsewhere.
 */
async function typeAtOnce(app, text) {
  if (!cli) {
    return app.type(text);
  }
  const done = spawnSync(cli, ['app', 'type', text], {
    env: session.profile().environment(),
    encoding: 'utf8',
  });
  assert.equal(done.status, 0, done.stdout + done.stderr);
  return JSON.parse(done.stdout).result;
}

/** Escape until no block is being edited (the first one closes a list that typing opened). */
async function leaveBlock(app) {
  await until(async () => {
    if ((await app.state()).focusedItem?.tag !== 'textarea') {
      return true;
    }
    await app.key('Escape');
    return false;
  }, 'the block is left');
}

/** The error a request is expected to fail with. */
async function failure(promise) {
  try {
    await promise;
  } catch (err) {
    assert.ok(err instanceof ControlError, String(err));
    return err;
  }
  return assert.fail('the request did not fail');
}

test('state tells what the window shows', async () => {
  const app = await session.app();
  const state = await app.state();
  assert.equal(state.status, 'ready');
  assert.match(state.version, /^\d+\.\d+\.\d+/);
  assert.equal(state.vault.name, 'Brulion');
  assert.equal(state.currentRoute.view, 'journal');
  assert.ok(state.window.width >= 360 && state.window.height >= 480, JSON.stringify(state.window));
  assert.equal(state.window.visible, true);
  assert.deepEqual(state.openPopups, []);

  // The command palette is a popup with the keyboard in its field.
  const pressed = await app.key('Ctrl+K');
  assert.deepEqual(pressed.handled, [true]);
  const open = await until(async () => {
    const now = await app.state();
    return now.openPopups.some((popup) => popup.type === 'dialog') ? now : null;
  }, 'the palette opens');
  assert.equal(open.focusedItem.type, 'textbox');
  await app.key('Escape');
  await until(async () => (await app.state()).openPopups.length === 0, 'the palette closes');
});

test('state carries the page\'s uncaught errors, and there are none', async () => {
  const app = await session.app();
  const state = await app.state();
  const readAt = Date.now();
  assertJsErrorsShape(state.jsErrors);
  assert.equal(state.jsErrors.count, 0, JSON.stringify(state.jsErrors.entries));
  assert.deepEqual(state.jsErrors.entries, [], JSON.stringify(state.jsErrors.entries));
  assert.equal(typeof state.jsErrors.since, 'string', 'main.tsx must install jsErrorLog');
  const sinceMs = Date.parse(state.jsErrors.since);
  // Allow 1 s of floor slack around performance.timeOrigin for clock granularity across platforms.
  assert.ok(
    sinceMs >= Math.floor(performance.timeOrigin) - 1_000 && sinceMs <= readAt + 1_000,
    `jsErrors.since (${state.jsErrors.since}) outside [${new Date(performance.timeOrigin).toISOString()}, ${new Date(readAt).toISOString()}]`,
  );
});

test('the palette runs a command typed with the keyboard', async () => {
  const app = await session.app();
  await app.key('Ctrl+K');
  await app.type('kalendarz');
  const first = (await app.find({ type: 'option' }))[0];
  assert.equal(first.text, 'Przejdź do Kalendarza');
  await app.key('Return');
  const reached = await app.waitFor({ route: 'calendar' });
  assert.equal(reached.route.view, 'calendar');
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
});

test('items are found by text, name and type, and a handle lasts as long as its item', async () => {
  const app = await session.app();
  const [trigger] = await app.find({ objectName: 'outliner-append-trigger' });
  assert.equal(trigger.type, 'button');
  assert.equal(trigger.text, 'Dodaj blok…');
  assert.equal(trigger.visible && trigger.onScreen && trigger.enabled, true);
  assert.ok(trigger.geometry.width > 0 && trigger.geometry.height > 0);
  // The same item by its text, any letter case, has the same handle.
  const byText = await app.find({ text: 'dodaj blok' });
  assert.deepEqual(byText.map((item) => item.handle), [trigger.handle]);
  assert.equal((await app.find({ text: 'Dodaj', exact: true })).length, 0);
  const tabs = await app.find({ type: 'tab' });
  assert.ok(tabs.some((tab) => tab.text === 'Dzień'), JSON.stringify(tabs.map((t) => t.text)));

  // Clicking it replaces the button with a field: the handle is of an item that is gone.
  const clicked = await app.click({ handle: trigger.handle });
  assert.equal(clicked.device, 'mouse');
  assert.ok(Math.abs(clicked.x - (trigger.geometry.x + trigger.geometry.width / 2)) <= 1);
  await app.waitFor({ objectName: 'outliner-append-input' });
  const stale = await failure(app.click({ handle: trigger.handle }));
  assert.equal(stale.code, 'stale_handle');
  assert.equal((await failure(app.click({ handle: 'h99999999' }))).code, 'not_found');
  await app.key('Escape');
});

test('a target that is not there, or cannot be, is an error that says why', async () => {
  const app = await session.app();
  // (Asked of the app itself: the driver's `click` waits for what is not there yet.)
  const missing = await failure(app.control.call('click', { text: 'Nie ma takiego napisu nigdzie' }));
  assert.equal(missing.code, 'not_found');
  assert.deepEqual(missing.details.selector, { text: 'Nie ma takiego napisu nigdzie' });

  const outside = await failure(app.click({ x: 100_000, y: 5 }));
  assert.equal(outside.code, 'bad_params');

  const started = Date.now();
  const late = await failure(app.waitFor({ text: 'To się nigdy nie pojawi' }, 700));
  assert.equal(late.code, 'timeout');
  assert.equal(late.details.route.view, 'journal');
  assert.ok(Date.now() - started >= 650);

  // The protocol refuses what it does not know before the window hears of it.
  assert.equal((await failure(app.control.call('find', { selector: '#root' }))).code, 'bad_params');
  assert.equal((await failure(app.control.call('noSuchMethod'))).code, 'unknown_method');
});

test('an item far down a long page is scrolled to before it is clicked', async () => {
  const app = await session.app();
  const lines = Array.from({ length: 160 }, (_, i) => `- Wiersz numer ${i + 1}`);
  fs.writeFileSync(path.join(await app.vault(), 'Długa strona.md'), `${lines.join('\n')}\n`);
  await app.waitFor({ text: 'Długa strona', exact: true }, 20_000);
  await app.control.call('open', { ref: 'Długa strona' });
  await app.waitFor({ text: 'Wiersz numer 1', exact: true });

  const [last] = await app.find({ text: 'Wiersz numer 160', exact: true, visibleOnly: false });
  assert.equal(last.onScreen, false);
  const clicked = await app.click({ handle: last.handle });
  const size = (await app.state()).window;
  assert.ok(clicked.y >= 0 && clicked.y < size.height, `clicked at y=${clicked.y}`);
  // The click opened that block for editing, so it reached it and no other.
  await app.blockEditor('Wiersz numer 160');
  await app.key('Escape');

  // The wheel moves what is under the pointer and says how far.
  const up = await app.control.call('scroll', { text: 'Wiersz numer 150', exact: true, dy: -400 });
  assert.equal(up.scrolled.dy, -400);
});

test('text typed in one command is what the same keys give by hand, closed brackets and all', async () => {
  const app = await session.app();
  const file = await app.writeNote('Pary.md', '- pierwszy\n- drugi\n- trzeci\n- czwarty\n- ostatni\n');
  await app.control.call('open', { ref: 'Pary' });
  await app.waitFor({ route: { view: 'page', path: 'Pary.md' } });
  await app.waitFor({ text: 'pierwszy', exact: true });

  // The block editor takes `(`, `[`, `"` and a backtick for itself: it writes the closing one
  // too and puts the caret between them, and steps over a closing one typed where it stands.
  // Each row: the block, the keys, and what a keyboard gives for them (pressed for real with
  // xdotool when this was written). Typed in one go the brackets used to be lost altogether:
  // "Shopping for Rec".
  const typed = [
    ['pierwszy', 'Shopping for [[Rec', 'Shopping for [[Rec]]'],
    [
      'drugi',
      'Zażółć (gęślą) jaźń: "ąćęłńóśźż" i `kod` [[Żółw',
      'Zażółć (gęślą) jaźń: "ąćęłńóśźż" i `kod` [[Żółw]]',
    ],
    [
      'trzeci',
      'x (a) [b] "c" [[d]] ((e)) **koniec** 12" Blok ((odno',
      'x (a) [b] "c" [[d]] ((e)) **koniec** 12" Blok ((odno))',
    ],
  ];
  for (const [block, text, expected] of typed) {
    await app.openBlock({ text: block, exact: true });
    await app.key('Ctrl+A');
    const answer = await typeAtOnce(app, text);
    assert.equal(answer.focusedItem.text, expected);
    assert.equal(answer.keys, Array.from(text).length);
    await leaveBlock(app);
  }

  // A line break is Enter: the editor makes the next block, and the rest is typed there.
  await app.openBlock({ text: 'czwarty', exact: true });
  await app.key('Ctrl+A');
  const second = await typeAtOnce(app, 'źdźbło\ngęś [[żuraw');
  assert.equal(second.focusedItem.text, 'gęś [[żuraw]]');
  await leaveBlock(app);
  await app.idle();

  const expected = `${[...typed.map((row) => `- ${row[2]}`), '- źdźbło', '- gęś [[żuraw]]', '- ostatni'].join('\n')}\n`;
  try {
    await until(() => fs.readFileSync(file, 'utf8') === expected, 'the file holds what was typed');
  } finally {
    assert.equal(fs.readFileSync(file, 'utf8'), expected);
  }
});

test('a long wait does not hold up other requests', async () => {
  const app = await session.app();
  const waiting = app.waitFor({ text: 'Pojawi się za chwilę', exact: true }, 20_000);
  const started = Date.now();
  await app.state();
  await app.find({ type: 'heading' });
  assert.ok(Date.now() - started < 3_000, `state and find took ${Date.now() - started} ms`);

  fs.writeFileSync(path.join(await app.vault(), 'Pojawi się za chwilę.md'), '- gotowe\n');
  const seen = await waiting;
  assert.equal(seen.item.text, 'Pojawi się za chwilę');
});

test('a screenshot is the window\'s own picture', { skip: !canScreenshot && 'Linux only for now' }, async () => {
  const app = await session.app();
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-shot-'));
  try {
    await app.control.call('navigate', { route: 'journal' });
    await app.waitFor({ route: 'journal' });
    const file = path.join(folder, 'dziennik żółw.png');
    const shot = await app.control.call('screenshot', { path: file });
    assert.equal(shot.path, file);
    const journal = readPng(fs.readFileSync(file));
    assert.deepEqual([journal.width, journal.height], [shot.width, shot.height]);
    const state = await app.state();
    // The picture's pixels are the window's CSS pixels times the device pixel ratio.
    assert.ok(Math.abs(shot.width - state.window.width * shot.devicePixelRatio) <= 2, JSON.stringify(shot));
    assert.ok(journal.colors > 8, `a blank picture? ${journal.colors} colours`);

    // Another view gives another picture; a path that will not do gives none.
    await app.control.call('navigate', { route: 'calendar' });
    await app.waitFor({ route: 'calendar' });
    const other = path.join(folder, 'kalendarz.png');
    await app.control.call('screenshot', { path: other });
    assert.notDeepEqual(fs.readFileSync(other), fs.readFileSync(file));
    const refused = await failure(app.control.call('screenshot', { path: path.join(folder, 'nie-ma', 'x.png') }));
    assert.equal(refused.code, 'bad_params');
    assert.equal(refused.details.param, 'path');
  } finally {
    fs.rmSync(folder, { recursive: true, force: true });
  }
});

test('a setting changed through the control is the app\'s, and quit ends the app', async () => {
  const app = await session.app();
  const before = (await app.control.call('settings')).settings.find((s) => s.key === 'density');
  assert.ok(before, 'density is a setting');
  const target = before.value === 'compact' ? 'spacious' : 'compact';
  const set = await app.control.call('set', { key: 'density', value: target });
  assert.equal(set.value, target);
  const now = (await app.control.call('settings')).settings.find((s) => s.key === 'density');
  assert.equal(now.value, target);
  assert.equal((await failure(app.control.call('set', { key: 'density', value: 'no-such-density' }))).code, 'bad_params');

  const quit = await app.control.call('quit');
  assert.equal(quit.quitting, true);
  await until(() => !app.running, 'the app\'s process ends', 15_000);
});
