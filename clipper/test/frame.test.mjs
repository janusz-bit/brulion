// A selection inside a frame (an embedded Gist, a docs iframe, a comment widget): the context menu
// fires in that frame, so the clip reads that frame (info.frameId), not the top page; when the frame
// cannot be read (cross-origin without access, a restricted frame) or gives no selection, the
// browser's own info.selectionText is the selection — never the top page's article instead.
// lib/clip.js and background.js run here against a fake `chrome`.
// Run: node --test clipper/test/*.test.mjs.
import { test, beforeEach } from 'node:test';
import assert from 'node:assert/strict';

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

const TOP = {
  url: 'https://przyroda.example/artykul.html',
  baseUrl: 'https://przyroda.example/artykul.html',
  title: 'Żółw stepowy w ogrodzie',
  author: 'Zofia Łęcka',
  articleHtml: '<p>Żółw stepowy to gad — ARTYKUŁ STRONY</p>',
  selectionHtml: '',
  selectionText: '',
};
const FRAME_TEXT = 'Zażółć gęślą jaźń — ąćęłńóśźż';
const FRAME = {
  url: 'https://przyroda.example/ramka.html',
  baseUrl: 'https://przyroda.example/ramka.html',
  title: 'Ramka',
  articleHtml: '',
  selectionHtml: `<p>${FRAME_TEXT}</p>`,
  selectionText: FRAME_TEXT,
};
const EMPTY_FRAME = { ...FRAME, selectionHtml: '', selectionText: '' };

/** Frame id → what content/extract.js gives there; a frame missing here refuses injection. */
const frames = new Map([
  [0, TOP],
  [5, FRAME],
  [6, EMPTY_FRAME],
]);
/** Every executeScript's target, and the clips sent to the host. */
let targets;
let clips;

const chrome = {
  runtime: {
    id: 'calcbkckojhmdfecpcohaangneahmkgg',
    getURL: (path) => `chrome-extension://calcbkckojhmdfecpcohaangneahmkgg/${path}`,
    sendMessage: async () => {},
    connectNative() {
      const onMessage = event();
      const onDisconnect = event();
      return {
        onMessage,
        onDisconnect,
        disconnect() {},
        postMessage(message) {
          clips.push(message.clip);
          queueMicrotask(() => onMessage.emit({ type: 'result', id: message.id, result: { path: 'journals/2026-12-16.md' } }));
        },
      };
    },
  },
  i18n: { getMessage: (key) => key, getUILanguage: () => 'pl' },
  contextMenus: { removeAll: async () => {}, create() {} },
  commands: {},
  tabs: { query: async () => [] },
  storage: {
    local: { get: async () => ({ settings: { place: 'journal' } }), set: async () => {} },
    session: { get: async () => ({}), set: async () => {}, remove: async () => {} },
  },
  notifications: { create() {}, clear: async () => true },
  scripting: {
    async executeScript({ target, files, func, args }) {
      targets.push(structuredClone(target));
      const frameId = target.frameIds?.[0] ?? 0;
      if (!frames.has(frameId)) throw new Error('Cannot access contents of the page. Extension manifest must request permission to access the respective host.');
      if (files) return [{ frameId, result: undefined }];
      assert.equal(typeof func, 'function');
      assert.equal(args.length, 1);
      return [{ frameId, result: structuredClone(frames.get(frameId)) }];
    },
  },
};
globalThis.chrome = chrome;
for (const [area, names] of [
  [chrome.runtime, ['onInstalled', 'onStartup', 'onConnect', 'onMessage']],
  [chrome.contextMenus, ['onClicked']],
  [chrome.commands, ['onCommand']],
  [chrome.notifications, ['onClicked', 'onButtonClicked', 'onClosed']],
])
  for (const name of names) area[name] = event();

const { extractFromTab } = await import('../lib/clip.js');
await import('../background.js');
const { quickClip } = globalThis.brulionClipper;

/** A click on the context menu; resolves once its clip reached the host (or after a second without one). */
async function click(info) {
  await chrome.contextMenus.onClicked.emit(info, TAB);
  for (let i = 0; i < 100 && clips.length === 0; i++) await new Promise((resolve) => setTimeout(resolve, 10));
}

const TAB = { id: 42, windowId: 1, url: TOP.url, title: 'Żółw stepowy w ogrodzie — Przyroda Dziś' };

beforeEach(() => {
  targets = [];
  clips = [];
});

test('extractFromTab reads the frame it is given', async () => {
  const result = await extractFromTab(42, { frameId: 5 });
  assert.equal(result.selectionText, FRAME_TEXT);
  assert.deepEqual(targets, [
    { tabId: 42, frameIds: [5] },
    { tabId: 42, frameIds: [5] },
  ]);
});

test('extractFromTab without a valid frame id reads the top frame', async () => {
  for (const frameId of [undefined, null, -1, 1.5, '5', Number.NaN]) {
    targets = [];
    const result = await extractFromTab(42, { frameId });
    assert.equal(result.articleHtml, TOP.articleHtml, String(frameId));
    assert.deepEqual(targets, [{ tabId: 42 }, { tabId: 42 }], String(frameId));
  }
});

test('extractFromTab gives null for a frame it may not read', async () => {
  assert.equal(await extractFromTab(42, { frameId: 9 }), null);
});

test('"Clip selection" in a frame clips the frame\'s selection with the page\'s address', async () => {
  await click({ menuItemId: 'clip-selection', frameId: 5, selectionText: FRAME_TEXT, pageUrl: TOP.url, frameUrl: FRAME.url });
  assert.equal(clips.length, 1);
  const [clip] = clips;
  assert.equal(clip.kind, 'selection');
  assert.equal(clip.selectionHtml, `<p>${FRAME_TEXT}</p>`);
  assert.equal(clip.selectionText, FRAME_TEXT);
  assert.equal(clip.url, TOP.url, 'the source is the page the user is on');
  assert.equal(clip.title, TOP.title);
  assert.equal(clip.html, undefined, 'no article goes with a selection');
  assert.ok(!JSON.stringify(clip).includes('ARTYKUŁ STRONY'), 'the top page\'s article is not clipped');
  assert.ok(targets.some((t) => t.frameIds?.[0] === 5), 'the frame was read');
});

for (const [name, frameId] of [
  ['a cross-origin frame the clipper may not read', 9],
  ['a frame that gives no selection', 6],
]) {
  test(`"Clip selection" in ${name} clips the browser's selection text`, async () => {
    await click({ menuItemId: 'clip-selection', frameId, selectionText: FRAME_TEXT, pageUrl: TOP.url });
    assert.equal(clips.length, 1);
    const [clip] = clips;
    assert.equal(clip.kind, 'selection');
    assert.equal(clip.selectionText, FRAME_TEXT);
    assert.equal(clip.selectionHtml, undefined);
    assert.equal(clip.url, TOP.url);
    assert.equal(clip.title, TOP.title);
    assert.ok(!JSON.stringify(clip).includes('ARTYKUŁ STRONY'), 'the top page\'s article is not clipped');
  });
}

test('a frame that cannot be read and a top page that cannot be read still clip the selection text', async () => {
  frames.delete(0);
  try {
    await click({ menuItemId: 'clip-selection', frameId: 9, selectionText: FRAME_TEXT });
    assert.equal(clips.length, 1);
    assert.equal(clips[0].kind, 'selection');
    assert.equal(clips[0].selectionText, FRAME_TEXT);
    assert.equal(clips[0].url, TAB.url);
    assert.equal(clips[0].title, TAB.title);
  } finally {
    frames.set(0, TOP);
  }
});

test('"Clip selection" in the top frame reads the top frame as before', async () => {
  frames.set(0, { ...TOP, selectionHtml: '<p>Żółw</p>', selectionText: 'Żółw' });
  try {
    await click({ menuItemId: 'clip-selection', frameId: 0, selectionText: 'Żółw' });
    assert.equal(clips[0].kind, 'selection');
    assert.equal(clips[0].selectionHtml, '<p>Żółw</p>');
    assert.ok(targets.every((t) => t.tabId === 42 && (t.frameIds === undefined || t.frameIds[0] === 0)));
  } finally {
    frames.set(0, TOP);
  }
});
