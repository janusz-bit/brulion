// SPDX-License-Identifier: MIT

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { PageSession, pickPage } from '../lib/cdp.mjs';

function target(id, state, extra = {}) {
  return {
    id,
    type: 'page',
    url: 'http://tauri.localhost/',
    webSocketDebuggerUrl: `ws://localhost/devtools/page/${id}`,
    ...(state ? { description: JSON.stringify({ empty: false, width: 1080, height: 2400, ...state }) } : {}),
    ...extra,
  };
}

const ON_SCREEN = { attached: true, visible: true };
// What the WebView of a destroyed activity says: it is on no window, and yet "visible".
const LEFT_BEHIND = { attached: false, visible: true };

test('the page is the one attached and visible, wherever /json lists it', () => {
  const old = target('old', LEFT_BEHIND);
  const now = target('new', ON_SCREEN);
  assert.equal(pickPage([old, now]).id, 'new');
  assert.equal(pickPage([now, old]).id, 'new');
});

test('no page is picked while none is known to be on the screen', () => {
  assert.equal(pickPage([]), undefined);
  assert.equal(pickPage([target('old', LEFT_BEHIND)]), undefined);
  assert.equal(pickPage([target('hidden', { attached: true, visible: false })]), undefined);
  assert.equal(pickPage([target('undescribed', null)]), undefined);
  assert.equal(pickPage([target('broken', null, { description: '{' })]), undefined);
});

test('targets which are not the app’s page are passed over', () => {
  const others = [
    target('worker', ON_SCREEN, { type: 'service_worker' }),
    target('elsewhere', ON_SCREEN, { url: 'https://example.com/' }),
    target('busy', ON_SCREEN, { webSocketDebuggerUrl: undefined }),
  ];
  assert.equal(pickPage(others), undefined);
  assert.equal(pickPage([...others, target('app', ON_SCREEN)]).id, 'app');
});

/** DevTools with pages the test puts on and takes off the screen. */
function fakeDevTools() {
  const sessions = new Map();
  const io = {
    targets: [],
    listTargets: async () => io.targets,
    connect: async (url) => {
      const id = url.split('/').at(-1);
      const session = {
        closed: false,
        sent: [],
        listeners: new Set(),
        async send(method) {
          this.sent.push(method);
          return { result: { value: true }, page: id };
        },
        on(_method, listener) {
          this.listeners.add(listener);
        },
        off(_method, listener) {
          this.listeners.delete(listener);
        },
        close() {
          this.closed = true;
        },
      };
      sessions.set(id, session);
      return session;
    },
  };
  return { io, sessions };
}

test('a session follows the app to the page of its new window, listeners included', async () => {
  const { io, sessions } = fakeDevTools();
  const page = new PageSession(9300, io);
  assert.equal(await page.follow(), false);
  assert.equal(page.closed, true);

  io.targets = [target('first', ON_SCREEN)];
  assert.equal(await page.follow(), true);
  const onError = () => {};
  const off = page.on('Runtime.exceptionThrown', onError);
  assert.equal((await page.send('Runtime.evaluate')).page, 'first');

  io.targets = [target('first', LEFT_BEHIND), target('second', ON_SCREEN)];
  assert.equal((await page.send('Runtime.evaluate')).page, 'second');
  assert.equal(sessions.get('first').closed, true);
  assert.equal(page.closed, false);
  assert.deepEqual(sessions.get('second').sent.slice(0, 2), ['Runtime.enable', 'Page.enable']);
  assert.ok(sessions.get('second').listeners.has(onError));

  off();
  assert.equal(sessions.get('second').listeners.size, 0);
});

test('commands sent at once open the new page once', async () => {
  const { io, sessions } = fakeDevTools();
  let opened = 0;
  const { connect } = io;
  io.connect = (url) => {
    opened += 1;
    return connect(url);
  };
  io.targets = [target('only', ON_SCREEN)];
  const page = new PageSession(9300, io);
  await Promise.all([page.send('A'), page.send('B'), page.send('C')]);
  assert.equal(opened, 1);
  assert.deepEqual(sessions.get('only').sent.slice(-3), ['A', 'B', 'C']);
});

test('the session stays with its page while the app is in the background', async () => {
  const { io } = fakeDevTools();
  io.targets = [target('app', ON_SCREEN)];
  const page = new PageSession(9300, io);
  await page.follow();
  io.targets = [target('app', { attached: true, visible: false })];
  assert.equal((await page.send('Runtime.evaluate')).page, 'app');
  io.listTargets = () => Promise.reject(new Error('the process ended'));
  assert.equal((await page.send('Runtime.evaluate')).page, 'app');
});

test('a page whose connection was lost is connected to again', async () => {
  const { io, sessions } = fakeDevTools();
  io.targets = [target('app', ON_SCREEN)];
  const page = new PageSession(9300, io);
  await page.follow();
  const lost = sessions.get('app');
  lost.close();
  assert.equal((await page.send('Runtime.evaluate')).page, 'app');
  assert.notEqual(sessions.get('app'), lost);
  assert.equal(page.closed, false);
});

test('a session that was ended stays ended', async () => {
  const { io } = fakeDevTools();
  io.targets = [target('app', ON_SCREEN)];
  const page = new PageSession(9300, io);
  await page.follow();
  page.close();
  await assert.rejects(page.send('Runtime.evaluate'));
  assert.equal(page.closed, true);
});

test('a session that is ended while it connects to a page keeps no connection', async () => {
  const { io, sessions } = fakeDevTools();
  io.targets = [target('app', ON_SCREEN)];
  const { connect } = io;
  let answer = () => {};
  const held = new Promise((resolve) => {
    answer = resolve;
  });
  io.connect = async (url) => {
    await held;
    return connect(url);
  };
  const page = new PageSession(9300, io);
  const sent = page.send('Runtime.evaluate');
  page.close();
  answer();
  await assert.rejects(sent, /the session was ended/);
  assert.equal(sessions.get('app').closed, true);
  assert.equal(page.closed, true);
});
