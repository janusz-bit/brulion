// The clips' notifications (clipper/background.js): "Open in Brulion" on a notification opens the
// clip's page even after the browser stopped the background (a Manifest V3 service worker ends after
// ~30 s without events, a Firefox event page unloads, while the notification stays on screen), a
// closed notification forgets its page, and a notification whose page is not known any more is
// cleared rather than left on screen doing nothing. background.js runs here against a fake `chrome`;
// a "restart" loads it anew (its memory is gone) with the same storage.session, as the browser keeps it.
// Run: node --test clipper/test/*.test.mjs.
import { test, beforeEach } from 'node:test';
import assert from 'node:assert/strict';

/** An event with addListener whose listeners a test calls. */
function event() {
  const listeners = [];
  return {
    listeners,
    addListener: (f) => listeners.push(f),
    async emit(...args) {
      return Promise.all(listeners.map((f) => f(...args)));
    },
  };
}

/** A fake storage area (get/set/remove with a key, keys or null), kept across restarts. */
function storageArea() {
  const data = new Map();
  return {
    data,
    async get(keys) {
      const wanted = keys === null || keys === undefined ? [...data.keys()] : [keys].flat();
      const out = {};
      for (const key of wanted) if (data.has(key)) out[key] = structuredClone(data.get(key));
      return out;
    },
    async set(items) {
      for (const [key, value] of Object.entries(items)) data.set(key, structuredClone(value));
    },
    async remove(keys) {
      for (const key of [keys].flat()) data.delete(key);
    },
  };
}

const session = storageArea();
const local = storageArea();
/** What the host was sent (sendNativeMessage), notifications shown and cleared. */
let sent;
let shown;
let cleared;
/** The answer of the next clip (connectNative's port). */
let clipResult;

const chrome = {
  runtime: {
    id: 'calcbkckojhmdfecpcohaangneahmkgg',
    getURL: (path) => `chrome-extension://calcbkckojhmdfecpcohaangneahmkgg/${path}`,
    sendMessage: async () => {},
    async sendNativeMessage(_host, message) {
      sent.push(message);
      return { type: 'error', id: message.id, code: 'no_app', message: 'Brulion is not installed' };
    },
    connectNative() {
      const onMessage = event();
      const onDisconnect = event();
      return {
        onMessage,
        onDisconnect,
        disconnect() {},
        postMessage(message) {
          queueMicrotask(() => onMessage.emit({ type: 'result', id: message.id, result: clipResult }));
        },
      };
    },
  },
  i18n: { getMessage: (key) => key, getUILanguage: () => 'pl' },
  contextMenus: { removeAll: async () => {}, create() {} },
  commands: {},
  tabs: { query: async () => [] },
  storage: { local, session },
  notifications: {
    create(id, options) {
      shown.push({ id, ...options });
    },
    async clear(id) {
      cleared.push(id);
      await chrome.notifications.onClosed.emit(id, false);
      return true;
    },
  },
};
globalThis.chrome = chrome;

let starts = 0;
/** Start the background (again): fresh listeners and module memory, the same storage. */
async function startBackground() {
  for (const [area, names] of [
    [chrome.runtime, ['onInstalled', 'onStartup', 'onConnect', 'onMessage']],
    [chrome.contextMenus, ['onClicked']],
    [chrome.commands, ['onCommand']],
    [chrome.notifications, ['onClicked', 'onButtonClicked', 'onClosed']],
  ])
    for (const name of names) area[name] = event();
  delete globalThis.brulionClipper;
  await import(`../background.js?start=${++starts}`);
  return globalThis.brulionClipper;
}

const POLISH_PATH = 'Notatki/Zażółć gęślą jaźń — ąćęłńóśźż.md';
const VAULT = '/home/użytkownik/Notatnik ąę';

/** Clip into `POLISH_PATH` (line 7) from the context menu; the notification's id. */
async function clipWithNotification(background, token) {
  clipResult = { path: POLISH_PATH, title: 'Zażółć gęślą jaźń', open: { path: POLISH_PATH, line: 7 } };
  const answer = await background.runClip({ vault: VAULT, clip: { kind: 'article' }, notifyAlways: true, token });
  assert.equal(answer.ok, true);
  const id = `clip-${token}`;
  assert.ok(shown.some((n) => n.id === id), 'the clip showed its notification');
  return id;
}

/** Let the listeners' promises (storage writes) settle. */
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

beforeEach(() => {
  sent = [];
  shown = [];
  cleared = [];
  session.data.clear();
});

test('"Open in Brulion" opens the clip after the background restarted', async () => {
  const id = await clipWithNotification(await startBackground(), 'żółw1');
  await settle();
  await startBackground(); // the browser stopped the worker: its memory is gone
  await chrome.notifications.onButtonClicked.emit(id, 0);
  await settle();
  const opens = sent.filter((m) => m.type === 'open');
  assert.equal(opens.length, 1, 'the host was asked to open the page');
  assert.deepEqual({ vault: opens[0].vault, path: opens[0].path, line: opens[0].line }, { vault: VAULT, path: POLISH_PATH, line: 7 });
  assert.ok(cleared.includes(id), 'the notification is cleared');
  // The host's error (no app) is a notification of its own, not silence.
  assert.ok(shown.some((n) => n.id === `${id}-open` && n.title === 'failedTitle' && n.message === 'Brulion is not installed'));
  assert.deepEqual(await session.get(null), {}, 'nothing stays remembered once it was opened');
});

test('a click on the notification itself also opens it after a restart', async () => {
  const id = await clipWithNotification(await startBackground(), 'żółw2');
  await settle();
  await startBackground();
  await chrome.notifications.onClicked.emit(id);
  await settle();
  assert.deepEqual(sent.filter((m) => m.type === 'open').map((m) => m.path), [POLISH_PATH]);
  assert.ok(cleared.includes(id));
});

test('without storage.session the clip opens from memory while the background lives', async () => {
  const kept = chrome.storage.session;
  delete chrome.storage.session;
  try {
    const background = await startBackground();
    const id = await clipWithNotification(background, 'bez-sesji');
    await chrome.notifications.onButtonClicked.emit(id, 0);
    await settle();
    assert.deepEqual(sent.filter((m) => m.type === 'open').map((m) => [m.path, m.line]), [[POLISH_PATH, 7]]);
    assert.ok(cleared.includes(id));
  } finally {
    chrome.storage.session = kept;
  }
});

test('a closed notification forgets its page', async () => {
  const id = await clipWithNotification(await startBackground(), 'zamknięte');
  await settle();
  assert.equal(Object.keys(await session.get(null)).length, 1, 'the page is remembered while the notification is shown');
  await startBackground();
  await chrome.notifications.onClosed.emit(id, true); // the user dismissed it
  await settle();
  assert.deepEqual(await session.get(null), {}, 'the page is forgotten');
  await chrome.notifications.onClicked.emit(id); // a late click opens nothing
  await settle();
  assert.deepEqual(sent.filter((m) => m.type === 'open'), []);
});

test('a notification whose page is unknown is cleared, not left on screen', async () => {
  await startBackground();
  await chrome.notifications.onButtonClicked.emit('clip-nieznany', 0);
  await chrome.notifications.onClicked.emit('clip-nieznany-open');
  await settle();
  assert.deepEqual(sent, [], 'the host is not asked to open anything');
  assert.deepEqual(cleared, ['clip-nieznany', 'clip-nieznany-open']);
});

test('the remembered pages stay few even when notifications are never closed', async () => {
  const background = await startBackground();
  for (let i = 0; i < 80; i++) await clipWithNotification(background, `wiele-${i}`);
  await settle();
  const keys = Object.keys(await session.get(null));
  assert.ok(keys.length <= 50, `${keys.length} pages remembered`);
  await startBackground();
  await chrome.notifications.onClicked.emit('clip-wiele-79'); // the newest one still opens
  await settle();
  assert.deepEqual(sent.filter((m) => m.type === 'open').map((m) => m.path), [POLISH_PATH]);
});
