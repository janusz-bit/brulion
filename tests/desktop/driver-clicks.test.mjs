// SPDX-License-Identifier: MIT
//
// The driver itself (lib/app.mjs): how it clicks. A view is drawn in steps, on a slow machine with
// time to see them, and two tests clicked into the middle of that: one a button that came with a
// later answer of the backend ("No shown item matches"), one the place where a block had stood
// before the page moved down, and what it typed next went nowhere. No app here: a stand-in answers
// as the remote control does, and draws late what the test tells it to.
import assert from 'node:assert/strict';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { App, clickWhenShown, sleep } from './lib/app.mjs';
import { ControlError } from './lib/control.mjs';
import { wrapControlAsApp } from './lib/sweep.mjs';

const refusal = (method, code, details = {}) =>
  new ControlError(method, { code, message: 'as the app says it', details });

/**
 * A window for `App`: `items` (`{ objectName, text, geometry, shownAt, movesTo, onClick }`), shown
 * from `shownAt` ms on, and at rest from `restsAt` on, when they are at `movesTo`. `calls` is all it
 * was asked for.
 */
function standIn({ items = [], restsAt = 0, focusedItem = null } = {}) {
  const began = Date.now();
  const now = () => Date.now() - began;
  const rests = () => now() >= restsAt;
  const shown = ({ objectName, text }) =>
    items.filter(
      (item) =>
        now() >= (item.shownAt ?? 0) &&
        (objectName === undefined || item.objectName === objectName) &&
        (text === undefined || item.text === text),
    );
  const control = {
    calls: [],
    focusedItem,
    async call(method, params = {}) {
      control.calls.push({ method, params });
      await sleep(1);
      switch (method) {
        case 'click': {
          if (params.handle !== undefined) throw refusal('click', 'stale_handle');
          if (params.x !== undefined) return { x: params.x, y: params.y };
          const [item] = shown(params);
          if (!item) throw refusal('click', 'not_found', { selector: params });
          item.onClick?.(control);
          return { item };
        }
        case 'waitFor': {
          const { ms, idle, ...selector } = params;
          const until = Date.now() + ms;
          while (idle ? !rests() : shown(selector).length === 0) {
            if (Date.now() >= until) throw refusal('waitFor', 'timeout');
            await sleep(5);
          }
          return { waitedMs: 0 };
        }
        case 'find': {
          const found = shown(params).map((item) => ({
            objectName: item.objectName,
            geometry: rests() ? (item.movesTo ?? item.geometry) : item.geometry,
          }));
          return { items: found, total: found.length };
        }
        case 'state':
          return { focusedItem: control.focusedItem };
        default:
          throw refusal(method, 'unknown_method');
      }
    },
    methods: () => control.calls.map((call) => call.method),
  };
  return control;
}

const appOf = (control) => new App(null, null, control, []);
const editorOf = (text) => ({ type: 'textbox', tag: 'textarea', objectName: '', text });

test('a click on an item named by a selector waits until the window shows it', async () => {
  const control = standIn({ items: [{ objectName: 'code-clone-btn', shownAt: 250 }] });
  const { item } = await appOf(control).click({ objectName: 'code-clone-btn' }, { button: 'right' });
  assert.equal(item.objectName, 'code-clone-btn');
  // Refused, waited for by its name alone, and clicked as asked.
  assert.deepEqual(control.methods(), ['click', 'waitFor', 'click']);
  const [first, wait, second] = control.calls.map((call) => call.params);
  assert.deepEqual(first, { objectName: 'code-clone-btn', button: 'right' });
  assert.deepEqual(Object.keys(wait).sort(), ['ms', 'objectName']);
  assert.ok(wait.ms > 10_000 && wait.ms <= 15_000, `${wait.ms}`);
  assert.deepEqual(second, first);
});

test('the desktop QA sweep, which drives a socket of its own, clicks the same way', async () => {
  const control = standIn({ items: [{ text: 'Zażółć gęślą jaźń', shownAt: 100 }] });
  await wrapControlAsApp(control).click({ text: 'Zażółć gęślą jaźń', exact: true });
  assert.deepEqual(control.methods(), ['click', 'waitFor', 'click']);
  assert.deepEqual(Object.keys(control.calls[1].params).sort(), ['exact', 'ms', 'text']);
});

test('an item that is there is clicked at once, with one request', async () => {
  const control = standIn({ items: [{ text: 'żółw' }] });
  await appOf(control).click({ text: 'żółw' });
  assert.deepEqual(control.methods(), ['click']);
});

test('an item that never comes fails the click once the time is up, naming it and the test\'s line', async () => {
  const control = standIn();
  const began = Date.now();
  const error = await clickWhenShown(control, { text: 'nie ma żółwia', exact: true }, {}, 300).then(
    () => assert.fail('the click was reported as good'),
    (err) => err,
  );
  const took = Date.now() - began;
  assert.ok(took >= 290 && took < 5_000, `${took} ms`);
  assert.ok(error instanceof ControlError);
  assert.equal(error.code, 'not_found');
  assert.match(error.message, /^click: not_found: \{"text":"nie ma żółwia","exact":true\} was not shown within 300 ms$/);
  assert.deepEqual(error.details.selector, { text: 'nie ma żółwia', exact: true });
  assert.ok(error.stack.includes(path.basename(fileURLToPath(import.meta.url))), error.stack);
});

test('an item that shows itself and goes each time is not waited for without end', async () => {
  const control = standIn();
  const call = control.call;
  control.call = (method, params) => (method === 'waitFor' ? sleep(20) : call(method, params));
  await assert.rejects(clickWhenShown(control, { text: 'miga' }, {}, 200), { code: 'not_found' });
});

test('a handle and a point are not waited for, nor is any other refusal', async () => {
  const control = standIn();
  await assert.rejects(appOf(control).click({ handle: 'h7' }), { code: 'stale_handle' });
  // A handle the app never gave out is `not_found` too.
  control.call = async (method) => {
    control.calls.push({ method });
    throw refusal(method, 'not_found');
  };
  await assert.rejects(appOf(control).click({ handle: 'h99999999' }), { code: 'not_found' });
  await assert.rejects(appOf(control).click({ x: 10, y: 20 }), { code: 'not_found' });
  control.call = async (method) => {
    control.calls.push({ method });
    throw refusal(method, 'off_screen');
  };
  await assert.rejects(appOf(control).click({ text: 'poza oknem' }), { code: 'off_screen' });
  assert.deepEqual(control.methods(), ['click', 'click', 'click', 'click']);
});

test('an app that goes away while an item is waited for is what the click reports', async () => {
  const control = standIn();
  const call = control.call;
  control.call = async (method, params) => {
    if (method === 'waitFor') throw new Error('waitFor: the app closed the connection');
    return call(method, params);
  };
  await assert.rejects(appOf(control).click({ text: 'żółw' }), /the app closed the connection/);
});

test('a block is opened by what it shows, and its editor waited for', async () => {
  const source = 'Zobacz [[Cel kursora|tamże]] oraz tekst';
  const control = standIn({
    // The keyboard is in the row that adds a block, then in another block, then in this one.
    focusedItem: { ...editorOf(source), objectName: 'outliner-append-input' },
    items: [
      {
        text: 'Zobacz',
        onClick(window) {
          setTimeout(() => { window.focusedItem = editorOf('inny blok'); }, 50);
          setTimeout(() => { window.focusedItem = editorOf(source); }, 250);
        },
      },
    ],
  });
  assert.deepEqual(await appOf(control).openBlock({ text: 'Zobacz' }, source), editorOf(source));
  // Never at a place: it could be another item's by the time of the click.
  assert.deepEqual(control.calls[0], { method: 'click', params: { text: 'Zobacz' } });
});

test('a click that opens no block fails there, and says where the keyboard is', async () => {
  const control = standIn({ items: [{ text: 'żółw' }] });
  const app = appOf(control);
  await assert.rejects(app.blockEditor('żółw', 250), /the block "żółw" is open for typing: not within 250 ms \(the keyboard is in no item\)/);
  control.focusedItem = { type: 'searchbox', tag: 'input', objectName: 'search', text: 'żółw' };
  await assert.rejects(app.blockEditor('żółw', 250), /\(the keyboard is in \{"type":"searchbox","objectName":"search","text":"żółw"\}\)/);
});

test('the place of an item is read once the page is at rest', async () => {
  const before = { x: 384, y: 247, width: 63, height: 24 };
  const after = { ...before, y: 288 };
  const control = standIn({
    restsAt: 250,
    items: [
      { text: 'Zakupy:', shownAt: 60, geometry: before, movesTo: after },
      { text: 'dwa razy', geometry: before },
      { text: 'dwa razy', geometry: after },
    ],
  });
  const app = appOf(control);
  assert.deepEqual(await app.restingBox({ text: 'Zakupy:' }), after);
  await assert.rejects(app.restingBox({ text: 'dwa razy' }), /2 shown items match \{"text":"dwa razy"\}, not one/);
});
