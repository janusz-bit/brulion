// Talking to the native host (clipper/lib/host.js): a clip over a port against a fake browser port —
// the host's errors without an id, a port that ends before or after the host answered, a clip larger
// than the host reads (counted in UTF-8 bytes), and a normal round trip with Polish text.
// Run: node --test clipper/test/*.test.mjs.
import { test } from 'node:test';
import assert from 'node:assert/strict';

/** A fake `runtime.Port`; `script(port, message)` answers what the extension posts. */
function fakePort(script) {
  const messageListeners = [];
  const disconnectListeners = [];
  const port = {
    posted: [],
    disconnected: false,
    onMessage: { addListener: (f) => messageListeners.push(f) },
    onDisconnect: { addListener: (f) => disconnectListeners.push(f) },
    postMessage(message) {
      if (port.failPost) throw new Error(port.failPost);
      port.posted.push(message);
      queueMicrotask(() => script?.(port, message));
    },
    disconnect() {
      port.disconnected = true;
    },
    // What the host does:
    send(message) {
      for (const f of messageListeners) f(message);
    },
    end(errorText) {
      port.error = errorText === undefined ? undefined : { message: errorText };
      for (const f of disconnectListeners) f(port);
    },
  };
  return port;
}

let nextPort = null;
globalThis.chrome = {
  runtime: {
    connectNative(name) {
      if (nextPort instanceof Error) throw nextPort;
      nextPort.name = name;
      return nextPort;
    },
  },
};
const { clip, HostError, HOST_NAME, MAX_MESSAGE_BYTES, utf8Length } = await import('../lib/host.js');

const POLISH = 'Zażółć gęślą jaźń — ąćęłńóśźż';
const message = (html = `<p>${POLISH}</p>`) => ({ vault: 'Notatki', clip: { kind: 'article', title: POLISH, html } });

/** `promise`'s rejection, or a failure when it does not settle within `ms`. */
async function rejection(promise, ms = 500) {
  let timer;
  const timeout = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(`did not settle within ${ms} ms`)), ms);
  });
  try {
    await Promise.race([promise, timeout]);
  } catch (error) {
    return error;
  } finally {
    clearTimeout(timer);
  }
  assert.fail('the clip was saved');
}

test('a clip round trip with Polish text resolves with the host result and its progress', async () => {
  const progress = [];
  nextPort = fakePort((port, m) => {
    port.send({ type: 'progress', id: 'someone-else', done: 9, total: 9 });
    port.send({ type: 'progress', id: m.id, done: 1, total: 2 });
    port.send({ type: 'result', id: m.id, result: { path: `Clips/${POLISH}.md`, title: POLISH }, warnings: ['ż'] });
  });
  const port = nextPort;
  const result = await clip(message(), (done, total) => progress.push([done, total]));
  assert.equal(port.name, HOST_NAME);
  assert.equal(port.posted.length, 1);
  assert.equal(port.posted[0].type, 'clip');
  assert.equal(port.posted[0].clip.title, POLISH);
  assert.deepEqual(result, { path: `Clips/${POLISH}.md`, title: POLISH, warnings: ['ż'] });
  assert.deepEqual(progress, [[1, 2]]);
  assert.ok(port.disconnected, 'the port is closed after the answer');
});

test('too_large without an id, then the host exits: the clip fails with too_large, not not_connected', async () => {
  nextPort = fakePort((port) => {
    port.send({ type: 'error', id: null, code: 'too_large', message: 'A message of 70000000 bytes is larger than the host reads' });
    port.end('Native host has exited.');
  });
  const error = await rejection(clip(message()));
  assert.ok(error instanceof HostError);
  assert.equal(error.code, 'too_large');
  assert.match(error.message, /larger than the host reads/);
});

test('invalid_json without an id while the port stays open: the clip fails at once', async () => {
  for (const code of ['invalid_json', 'not_object']) {
    nextPort = fakePort((port) => {
      port.send({ type: 'error', code, message: 'The message is no JSON object' }); // no id at all
    });
    const port = nextPort;
    const error = await rejection(clip(message()));
    assert.ok(error instanceof HostError);
    assert.equal(error.code, code);
    assert.equal(error.message, 'The message is no JSON object');
    assert.ok(port.disconnected, 'the port is closed');
  }
});

test('a port that ends after the host answered is disconnected, with the browser text', async () => {
  nextPort = fakePort((port, m) => {
    port.send({ type: 'progress', id: m.id, done: 1, total: 3 });
    port.end('Native host has exited.');
  });
  const error = await rejection(clip(message()));
  assert.equal(error.code, 'disconnected');
  assert.equal(error.message, 'Native host has exited.');
});

test('a port that ends with no answer and a non-connect error is disconnected', async () => {
  nextPort = fakePort((port) => port.end('Error when communicating with the native messaging host.'));
  const error = await rejection(clip(message()));
  assert.equal(error.code, 'disconnected');
  assert.equal(error.message, 'Error when communicating with the native messaging host.');
});

test('postMessage failing on the port is disconnected, with the browser text', async () => {
  nextPort = fakePort();
  nextPort.failPost = 'Message exceeds maximum allowed size of 64 MiB.';
  const error = await rejection(clip(message()));
  assert.equal(error.code, 'disconnected');
  assert.equal(error.message, 'Message exceeds maximum allowed size of 64 MiB.');
});

test('a host that is not installed is still not_connected', async () => {
  for (const text of [
    'Specified native messaging host not found.',
    'Access to the specified native messaging host is forbidden.',
    'No such native application io.github.januszbit.brulion',
  ]) {
    nextPort = fakePort((port) => port.end(text));
    const error = await rejection(clip(message()));
    assert.equal(error.code, 'not_connected', text);
    assert.equal(error.message, text);
  }
  nextPort = new Error('connectNative is not available');
  const error = await rejection(clip(message()));
  assert.equal(error.code, 'not_connected');
  nextPort = null;
});

test('utf8Length counts UTF-8 bytes, not UTF-16 units', () => {
  assert.equal(utf8Length(''), 0);
  assert.equal(utf8Length('abc'), 3);
  assert.equal(utf8Length('ąćęłńóśźż'), 18);
  assert.equal(utf8Length('—'), 3);
  assert.equal(utf8Length('😀'), 4);
  assert.equal(utf8Length('\ud800'), 3, 'a lone surrogate is sent as U+FFFD');
  assert.equal(utf8Length(POLISH), new TextEncoder().encode(POLISH).length);
});

test('a clip larger than the host reads in UTF-8 bytes is refused before it is posted', async () => {
  assert.equal(MAX_MESSAGE_BYTES, 64 * 1024 * 1024, "the host's MAX_INCOMING_BYTES");
  const limit = 4096;
  // Fewer characters than the limit, more bytes: Polish letters are two bytes each.
  const html = 'ąćęłńóśźż'.repeat(300);
  assert.ok(JSON.stringify(message(html)).length < limit);
  nextPort = fakePort();
  const port = nextPort;
  const error = await rejection(clip(message(html), undefined, { maxBytes: limit }));
  assert.equal(error.code, 'too_large');
  assert.equal(port.posted.length, 0, 'nothing was posted');
  // Just under the limit it goes.
  nextPort = fakePort((p, m) => p.send({ type: 'result', id: m.id, result: { path: 'a.md' } }));
  const result = await clip(message('ąćęłńóśźż'.repeat(10)), undefined, { maxBytes: limit });
  assert.equal(result.path, 'a.md');
});
