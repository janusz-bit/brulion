// The fake host of tests/desktop/remote-threads.test.mjs on its own (no app is started): its inbox
// long poll hands a device the watch list as soon as it changed since the device was last told
// it, even when it changed while no poll waited — the publish → follow → inbox race that made
// "the followed thread's details published" time out after 20 s while the poll waited 25 s.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { HOST_TOKEN, startFakeHost } from './lib/fake-publish-host.mjs';

const POLISH_THREAD = 'AI/Żółć — wątek ąćęłńóśźż.md';

/** A fake host, closed when the test ends; `call(method, endpoint, body?)` asks it as the app. */
async function hostFor(t) {
  const host = await startFakeHost();
  t.after(() => host.close());
  const call = async (method, endpoint, { body, timeoutMs = 3_000 } = {}) => {
    const started = Date.now();
    const res = await fetch(`http://127.0.0.1:${host.port}/acp/v1/${endpoint}`, {
      method,
      headers: { Authorization: `Bearer ${HOST_TOKEN}`, 'Content-Type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(timeoutMs),
    });
    return { status: res.status, json: await res.json(), ms: Date.now() - started };
  };
  const publish = () =>
    call('POST', 'devices/publish', { body: { revision: 1, chats: [], kind: 'computer' } });
  /** An inbox poll that should be answered at once (well under its `wait`). */
  const inboxNow = (wait = 25) => call('GET', `devices/inbox?wait=${wait}`);
  /** An inbox poll that should wait; `null` when it is still waiting after `ms`. */
  const inboxWaits = async (wait, ms) => {
    try {
      return await call('GET', `devices/inbox?wait=${wait}`, { timeoutMs: ms });
    } catch (e) {
      if (e.name === 'TimeoutError') {
        return null;
      }
      throw e;
    }
  };
  return { host, publish, inboxNow, inboxWaits };
}

test('a follow that comes between a publication and the next inbox poll is handed over at once', async (t) => {
  const { host, publish, inboxNow } = await hostFor(t);
  const published = await publish();
  assert.deepEqual(published.json, { watch: [] });

  // No poll waits yet (the app is between its publication and its first poll, or between two).
  host.follow([POLISH_THREAD]);
  const answer = await inboxNow();
  assert.equal(answer.status, 200);
  assert.deepEqual(answer.json, { requests: [], watch: [POLISH_THREAD] });
});

test('the watch list is handed over once: polls after it wait, the same follow again wakes nobody', async (t) => {
  const { host, publish, inboxNow, inboxWaits } = await hostFor(t);
  await publish();
  host.follow([POLISH_THREAD]);
  assert.deepEqual((await inboxNow()).json.watch, [POLISH_THREAD]);

  // Nothing new: a poll waits to its deadline (no answer at once, so no busy loop).
  const waited = await inboxWaits(1, 3_000);
  assert.ok(waited, 'answered at its deadline');
  assert.ok(waited.ms >= 900, `answered after ${waited.ms} ms, not at once`);
  assert.deepEqual(waited.json, { requests: [], watch: [POLISH_THREAD] });

  // The same list followed again (a new array, same paths) wakes no waiting poll.
  const pending = inboxWaits(25, 1_500);
  await new Promise((resolve) => setTimeout(resolve, 200));
  host.follow([POLISH_THREAD]);
  assert.equal(await pending, null, 'the same watch list woke the poll');
});

test('a watch list a publication answered with counts as told; a changed or emptied one wakes a waiting poll', async (t) => {
  const { host, publish, inboxNow, inboxWaits } = await hostFor(t);
  host.follow([POLISH_THREAD]);
  // The publication's own answer says it: the next poll waits.
  assert.deepEqual((await publish()).json, { watch: [POLISH_THREAD] });
  assert.equal(await inboxWaits(25, 1_000), null, 'told again at once');

  // A waiting poll is woken by a change …
  const woken = inboxWaits(25, 3_000);
  await new Promise((resolve) => setTimeout(resolve, 200));
  host.follow([POLISH_THREAD, 'AI/thread--zakupy.md']);
  assert.deepEqual((await woken)?.json.watch, [POLISH_THREAD, 'AI/thread--zakupy.md']);

  // … and an emptied list between two polls is handed over by the next one at once.
  host.follow([]);
  assert.deepEqual((await inboxNow()).json, { requests: [], watch: [] });
  assert.equal(await inboxWaits(25, 1_000), null, 'the empty list told again at once');
});

test('a request asked of the app is handed over at once, with the watch list', async (t) => {
  const { host, publish, inboxNow } = await hostFor(t);
  await publish();
  host.ask({ id: 'req_1', endpoint: 'chats/send', body: { path: POLISH_THREAD, text: 'Dopisz mąkę' } });
  assert.deepEqual((await inboxNow()).json, {
    requests: [{ id: 'req_1', endpoint: 'chats/send', body: { path: POLISH_THREAD, text: 'Dopisz mąkę' } }],
    watch: [],
  });
});
