// Cross-device thread visibility & steering against the real desktop app:
// 1. Desktop IPC `chatStart` / `chatLive` / `chatRead` / `chatSend` / `chatPartners` return the
//    live `RemoteChats` & Markdown conversation payloads `brulion-cli acp serve` relays to phones.
// 2. A synced `.brulion/chats/*.json` file written on disk (as Syncthing/Nextcloud delivers from
//    another device) reloads automatically into the running app's Agents view.
// 3. The other direction (docs/CODE.md "Threads a phone publishes"): an app that publishes — a
//    phone always, this computer with `BRULION_DEVICE_PUBLISH=1` — sends its own threads to the
//    host it is paired with (`POST devices/publish`), takes what other devices ask of it from its
//    inbox there (`GET devices/inbox?wait=`) and answers each request (`POST devices/done`); and
//    the Agents view lists a phone that host relays, follows its thread live and steers it.
// 4. Pictures (docs/CODE.md "Pictures in a remote thread"): a message that comes with pictures
//    (`chatSend`'s `pictures`, as `acp serve` hands them over) keeps them among the notebook's
//    attachments and names them in the conversation; what is no picture is refused whole; the
//    thread shows them in the app that runs it, and in a remote thread's transcript, where each
//    is read from the thread's host (`GET chats/picture`).
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import zlib from 'node:zlib';
import { until, useApp } from './lib/app.mjs';

const session = useApp(
  { after, afterEach },
  // The app of this file publishes its threads as a phone does (a computer serves instead).
  { setup: true, env: { BRULION_DEVICE_PUBLISH: '1' } },
);

const HOST_TOKEN = 'bat_e2e_host_token';
/** The id the fake host gives the app when it pairs. */
const APP_ID = 'dev_e2e_app';
const PHONE_ID = 'dev_pixel';
const PHONE_THREAD = 'AI/thread--zakupy.md';
/** A thread of the host's own app, which the fake host has once `state.hostThread` is set. */
const HOST_THREAD = 'AI/thread--paragon.md';

/** A real picture: `width`×`height` pixels of one colour, as a PNG file's bytes. */
function pngOf(width, height, rgb) {
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type, 'latin1'), data]);
    const length = Buffer.alloc(4);
    length.writeUInt32BE(data.length);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(zlib.crc32(body));
    return Buffer.concat([length, body, crc]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8; // bits a channel
  header[9] = 2; // RGB
  const row = Buffer.alloc(1 + width * 3);
  for (let x = 0; x < width; x += 1) {
    row.set(rgb, 1 + x * 3);
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', header),
    chunk('IDAT', zlib.deflateSync(Buffer.concat(Array.from({ length: height }, () => row)))),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

/**
 * An `acp serve` of another computer, as far as publishing goes: pairs the app, takes its
 * publications, keeps its inbox (a long poll answered when something is asked of the app or
 * someone starts following one of its threads), and relays a phone — its threads from
 * `GET chats?device=`, what is asked of it recorded.
 */
async function startFakeHost() {
  const state = {
    paired: null,
    published: [],
    done: [],
    reads: [],
    asked: [],
    watch: [],
    queue: [],
    waiting: [],
    phone: { revision: 21, state: 'running' },
    /** `{ text, pictures: { <name in the notebook>: <bytes> } }` of the host's own thread. */
    hostThread: null,
    pictureReads: [],
  };
  const answer = (res, status, body) => {
    const text = JSON.stringify(body);
    res.writeHead(status, {
      'Content-Type': 'application/json',
      'Content-Length': Buffer.byteLength(text),
    });
    res.end(text);
  };
  const refuse = (res, status, code, message) => answer(res, status, { error: { code, message } });
  const flushInbox = () => {
    for (const poll of state.waiting.splice(0)) {
      clearTimeout(poll.timer);
      answer(poll.res, 200, { requests: state.queue.splice(0), watch: state.watch });
    }
  };
  const phoneChats = (watched) => {
    const asking = state.phone.state === 'asking';
    const chats = {
      revision: state.phone.revision,
      chats: [
        {
          path: PHONE_THREAD,
          name: 'Zakupy na święta — żółć',
          partner: '',
          partnerName: 'Assistant',
          state: state.phone.state,
          status: asking ? '' : 'Pisze listę',
          question: asking ? 'Dopisać masło?' : '',
          messages: 3,
        },
      ],
      agents: [{ id: '', name: 'Assistant', running: asking ? 0 : 1 }],
    };
    if (watched === PHONE_THREAD) {
      chats.detail = {
        path: PHONE_THREAD,
        state: state.phone.state,
        partial: 'Mąka, jajka, masło i drożdże',
        messages: 3,
        ...(asking ? { question: { text: 'Dopisać masło?', options: ['Tak', 'Nie'] } } : {}),
      };
    }
    return chats;
  };

  const server = http.createServer((req, res) => {
    const url = new URL(req.url, 'http://host');
    const endpoint = url.pathname.replace(/^\/acp\/v1\//, '');
    let raw = '';
    req.setEncoding('utf8');
    req.on('data', (chunk) => {
      raw += chunk;
    });
    req.on('end', () => {
      let body = {};
      try {
        body = raw ? JSON.parse(raw) : {};
      } catch {
        return refuse(res, 400, 'bad_request', 'A JSON object is needed');
      }
      if (req.method === 'POST' && endpoint === 'pair') {
        state.paired = body;
        return answer(res, 200, { token: HOST_TOKEN, device: { id: APP_ID, name: body.device } });
      }
      if (req.headers.authorization !== `Bearer ${HOST_TOKEN}`) {
        return refuse(res, 401, 'unauthorized', 'This device is not paired (any more)');
      }
      const device = req.method === 'GET' ? url.searchParams.get('device') : body.device;
      if (req.method === 'GET' && endpoint === 'info') {
        return answer(res, 200, {
          protocol: 1,
          version: '0.49.0',
          host: 'nixos',
          features: ['chats', 'devices'],
          agents: [],
        });
      }
      if (req.method === 'GET' && endpoint === 'projects') {
        return answer(res, 200, { projects: [] });
      }
      if (req.method === 'GET' && endpoint === 'devices') {
        const now = new Date().toISOString();
        return answer(res, 200, {
          you: APP_ID,
          devices: [
            { id: 'host', name: 'nixos', kind: 'computer', scopes: ['see', 'steer', 'start'] },
            { id: APP_ID, name: 'Ten komputer', kind: 'computer', lastSeen: now },
            {
              id: PHONE_ID,
              name: 'Pixel Żanety',
              kind: 'phone',
              active: true,
              lastSeen: now,
              features: ['chats'],
              scopes: ['see', 'steer'],
            },
          ],
        });
      }
      if (req.method === 'GET' && endpoint === 'chats') {
        if (!device && state.hostThread) {
          const chat = {
            path: HOST_THREAD,
            name: 'Paragon z Żabki',
            partner: '',
            partnerName: 'Assistant',
            state: 'idle',
            status: '',
            messages: 2,
          };
          return answer(res, 200, {
            revision: 2,
            chats: [chat],
            agents: [{ id: '', name: 'Assistant', running: 0 }],
            ...(url.searchParams.get('path') === HOST_THREAD
              ? { detail: { path: HOST_THREAD, state: 'idle', messages: 2 } }
              : {}),
          });
        }
        if (!device) {
          return answer(res, 200, { revision: 1, chats: [], agents: [] });
        }
        if (device !== PHONE_ID) {
          return refuse(res, 404, 'no_device', 'No such device publishes here');
        }
        const query = Object.fromEntries(url.searchParams);
        state.reads.push(query);
        const reply = () => answer(res, 200, phoneChats(query.path));
        // A long poll from the revision last seen is held for a moment, as the host holds it.
        if (Number(query.wait) > 0 && Number(query.since) >= state.phone.revision) {
          return setTimeout(reply, 500);
        }
        return reply();
      }
      if (req.method === 'GET' && endpoint === 'chats/page') {
        if (!device && state.hostThread && url.searchParams.get('path') === HOST_THREAD) {
          return answer(res, 200, { path: HOST_THREAD, text: state.hostThread.text });
        }
        return refuse(res, 404, 'not_found', "A device's page comes with the notebook's sync");
      }
      if (req.method === 'GET' && endpoint === 'chats/picture') {
        const name = url.searchParams.get('name');
        state.pictureReads.push({ name, device });
        const bytes = device ? undefined : state.hostThread?.pictures[name];
        if (!bytes) {
          return refuse(res, 404, 'not_found', 'No such picture of a conversation here');
        }
        res.writeHead(200, {
          'Content-Type': 'image/png',
          'X-Content-Type-Options': 'nosniff',
          'Content-Length': bytes.length,
        });
        return res.end(bytes);
      }
      if (req.method === 'POST' && endpoint === 'devices/publish') {
        state.published.push({ auth: req.headers.authorization, body });
        return answer(res, 200, { watch: state.watch });
      }
      if (req.method === 'GET' && endpoint === 'devices/inbox') {
        if (state.queue.length > 0) {
          return answer(res, 200, { requests: state.queue.splice(0), watch: state.watch });
        }
        const poll = { res };
        poll.timer = setTimeout(
          () => {
            state.waiting = state.waiting.filter((p) => p !== poll);
            answer(res, 200, { requests: [], watch: state.watch });
          },
          Math.min(Number(url.searchParams.get('wait')) || 0, 25) * 1000,
        );
        state.waiting.push(poll);
        return undefined;
      }
      if (req.method === 'POST' && endpoint === 'devices/done') {
        state.done.push(body);
        return answer(res, 200, {});
      }
      if (req.method === 'POST' && endpoint.startsWith('chats/') && device === PHONE_ID) {
        state.asked.push({ endpoint, body });
        return answer(res, 200, { done: true, path: body.path });
      }
      return refuse(res, 404, 'not_found', 'Not found');
    });
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  return {
    state,
    port: server.address().port,
    /** Another device asks something of the app: its inbox poll is answered at once. */
    ask(request) {
      state.queue.push(request);
      flushInbox();
    },
    /** Another device opens (follows) these threads of the app. */
    follow(paths) {
      state.watch = paths;
      flushInbox();
    },
    close() {
      flushInbox();
      server.closeAllConnections();
      server.close();
    },
  };
}

test('desktop app exposes live threads over chatLive/chatRead/chatSend and reloads synced .brulion/chats/*.json', async () => {
  const app = await session.app();

  // 1. Start a conversation via desktop control IPC (same path `acp serve` uses).
  const started = await app.control.call('chatStart', {
    text: 'Zażółć gęślą jaźń — wątek z telefonu',
  });
  assert.ok(typeof started.path === 'string' && started.path.startsWith('AI/'), JSON.stringify(started));
  assert.ok(started.path.endsWith('.md'), JSON.stringify(started));

  // 2. `chatLive` lists the thread with a positive revision, detail, and partners.
  const live = await app.control.call('chatLive', {
    since: -1,
    timeout: 0,
    path: started.path,
  });
  assert.ok(live.revision >= 1, JSON.stringify(live));
  assert.ok(
    Array.isArray(live.chats) && live.chats.some((c) => c.path === started.path),
    JSON.stringify(live.chats),
  );
  assert.equal(live.detail?.path, started.path);
  assert.ok(Array.isArray(live.agents) && live.agents.length >= 1, JSON.stringify(live.agents));

  // 3. `chatRead` returns a Markdown transcript containing the Polish user message.
  const read = await app.control.call('chatRead', { path: started.path });
  assert.equal(read.path, started.path);
  assert.ok(
    typeof read.text === 'string' && read.text.includes('Zażółć gęślą jaźń'),
    JSON.stringify(read),
  );

  // 4. `chatSend` appends a follow-up and advances `chatLive` revision.
  await app.control.call('chatSend', {
    path: started.path,
    text: 'Druga wiadomość zdalna',
  });
  const liveAfter = await app.control.call('chatLive', {
    since: live.revision,
    timeout: 0,
    path: started.path,
  });
  assert.ok(liveAfter.revision > live.revision, `${liveAfter.revision} > ${live.revision}`);
  const readAfter = await app.control.call('chatRead', { path: started.path });
  assert.ok(readAfter.text.includes('Druga wiadomość zdalna'), readAfter.text);

  // 5. Simulate another device syncing `.brulion/chats/<id>.json` onto disk and verify it appears in Agents.
  const vault = await app.vault();
  const chatsDir = path.join(vault, '.brulion', 'chats');
  fs.mkdirSync(chatsDir, { recursive: true });
  const syncedThread = {
    id: 'synced-phone-thread',
    title: 'Wątek zsynchronizowany z telefonu',
    project: 'Notatki',
    model: 'Claude Sonnet',
    mode: 'notes',
    state: 'idle',
    updatedAgo: '12:34',
    unread: false,
    changedFilesCount: 0,
    updatedAtMs: Date.now() + 60_000,
    messages: [
      {
        id: 'sync-msg-1',
        role: 'user',
        text: 'Sprawdź notatki z projektu',
        timestamp: '12:34',
      },
    ],
  };
  fs.writeFileSync(
    path.join(chatsDir, 'synced-phone-thread.json'),
    `${JSON.stringify(syncedThread, null, 2)}\n`,
    'utf8',
  );

  await app.control.call('navigate', { route: 'agents' });
  await app.waitFor({ objectName: 'agents-view' }, 15_000);
  await until(async () => {
    const items = await app.find({ text: 'Wątek zsynchronizowany z telefonu' });
    return items.length > 0 ? items : null;
  }, 'synced thread appears in Agents view', 20_000);
});

test('an app that publishes sends its threads to a paired host and answers its inbox; the Agents view lists a phone that host relays, follows its thread and steers it; pictures sent with a message are kept, refused when they are none, and shown in the thread here and in a remote one', async (t) => {
  const host = await startFakeHost();
  t.after(() => host.close());
  const app = await session.app();

  // A thread of this app's own, before any host knows of it.
  const own = await app.control.call('chatStart', { text: 'Lista zakupów na święta — żółć' });
  assert.ok(own.path.startsWith('AI/thread--'), JSON.stringify(own));

  // Pair with the host as a user does: Agents → manage devices → the offer → Pair.
  await app.control.call('navigate', { route: 'agents' });
  await app.waitFor({ objectName: 'agents-view' }, 15_000);
  await app.click({ objectName: 'agents-manage-devices-btn' });
  await app.waitFor({ objectName: 'acp-offer-input' }, 15_000);
  await app.click({ objectName: 'acp-offer-input' });
  const address = encodeURIComponent(`http://127.0.0.1:${host.port}`);
  await app.type(`brulion://pair?url=${address}&code=ABCD-EFGH&name=nixos`);
  await until(
    async () => {
      const [button] = await app.find({ objectName: 'acp-pair-device-btn' });
      return button?.enabled && !button.obscured ? button : null;
    },
    'the Pair button is ready',
  );
  await app.click({ objectName: 'acp-pair-device-btn' });
  await until(() => host.state.paired, 'the app paired with the host', 20_000);

  // 1. The app publishes its threads there, with the token of its pairing.
  const withThread = (p) => p.body.chats?.some((c) => c.path === own.path);
  const first = await until(
    () => host.state.published.find(withThread),
    'a publication with the app\'s own thread',
    30_000,
  );
  assert.equal(first.auth, `Bearer ${HOST_TOKEN}`);
  assert.equal(first.body.kind, 'computer');
  assert.equal(first.body.active, true);
  assert.ok(first.body.revision >= 0, JSON.stringify(first.body.revision));
  assert.deepEqual(first.body.allow, { '*': ['see', 'steer', 'start'] });
  assert.equal(first.body.details, undefined, 'nobody follows a thread yet');

  // 2. Another device opens the thread: the host says so, and the thread's details follow.
  host.follow([own.path]);
  const detailed = await until(
    () => host.state.published.find((p) => p.body.details?.some((d) => d.path === own.path)),
    'the followed thread\'s details published',
    20_000,
  );
  assert.ok(withThread(detailed));

  // 3. Another device writes into the thread: it comes through the inbox, runs here as the
  //    user's own message would, and the host hears what came of it.
  const messagesOf = (p) => p.body.chats?.find((c) => c.path === own.path)?.messages ?? 0;
  const messagesBefore = messagesOf(host.state.published.at(-1));
  host.ask({
    id: 'req_1',
    endpoint: 'chats/send',
    body: { path: own.path, text: 'Dopisz mąkę i jajka (z komputera)', from: 'dev_other' },
  });
  const done = await until(
    () => host.state.done.find((d) => d.id === 'req_1'),
    'the request answered',
    30_000,
  );
  assert.deepEqual(done, { id: 'req_1', ok: true, result: { path: own.path } });
  const read = await app.control.call('chatRead', { path: own.path });
  assert.ok(read.text.includes('Dopisz mąkę i jajka (z komputera)'), read.text);
  // What it cannot do is refused in the handler's words, not left to time out.
  host.ask({
    id: 'req_2',
    endpoint: 'chats/answer',
    body: { path: own.path, option: 'Tak', from: 'dev_other' },
  });
  const refused = await until(
    () => host.state.done.find((d) => d.id === 'req_2'),
    'the second request answered',
    30_000,
  );
  assert.equal(refused.ok, false);
  assert.equal(refused.code, 'no_question');
  assert.equal(refused.result, undefined);
  // The message it took shows in what the app publishes next.
  await until(
    () => host.state.published.some((p) => messagesOf(p) > messagesBefore),
    'the thread\'s new message published',
    20_000,
  );

  // 4. The paired computer's card says that this device's threads are published there.
  const status = await until(
    async () => (await app.find({ objectName: `acp-device-publish-${APP_ID}` }))[0],
    'the publishing status under the paired computer',
    20_000,
  );
  assert.match(status.text, /Wątki tego urządzenia są tam publikowane/);

  // 5. The phone that host relays is a device of its own in Agents → Devices, with its thread.
  const phone = `${APP_ID}~${PHONE_ID}`;
  await app.waitFor({ objectName: `agents-device-${phone}` }, 30_000);
  const sidebar = await app.handleOf('agents-unified-sidebar');
  const inSidebar = (text) => app.find({ text, within: sidebar });
  await until(async () => (await inSidebar('Pixel Żanety')).length > 0, 'the phone is listed');
  await until(
    async () => (await inSidebar('Zakupy na święta — żółć')).length > 0,
    'the phone\'s thread is listed',
  );
  assert.ok((await inSidebar('Publikuje swoje wątki przez nixos')).length > 0);
  assert.equal((await inSidebar('Czeka na Ciebie')).length, 0, 'the thread runs: nothing asked yet');
  assert.equal(
    await app.exists({ objectName: `agents-remote-new-${phone}` }),
    false,
    'the phone lets this device see and steer, not start threads',
  );

  // 6. Its agent asks something on the phone: the list follows without a reload.
  host.state.phone = { revision: 22, state: 'asking' };
  await until(
    async () => (await inSidebar('Czeka na Ciebie')).length > 0,
    'the list shows that the phone\'s thread asks',
    30_000,
  );

  // 7. Opened, the thread is followed through the host with the phone named, and shows what the
  //    phone published of it: the answer so far, the question with its options.
  await app.click({ objectName: `agents-remote-thread-${phone}-0` });
  await app.waitFor({ objectName: 'remote-thread-canvas' }, 15_000);
  await app.waitFor({ text: 'Mąka, jajka, masło i drożdże' }, 20_000);
  await app.waitFor({ objectName: 'remote-answer-btn-0' }, 20_000);
  await until(
    () =>
      host.state.reads.find(
        (r) =>
          r.device === PHONE_ID &&
          r.path === PHONE_THREAD &&
          Number(r.wait) > 0 &&
          Number(r.since) >= 22,
      ),
    'a long poll of the phone\'s thread from the revision last seen',
    20_000,
  );

  // 8. Answered from here: the host is asked to hand the answer to the phone.
  await until(
    async () => {
      const [button] = await app.find({ objectName: 'remote-answer-btn-0' });
      return button && !button.obscured ? button : null;
    },
    'the answer button is clear',
  );
  await app.click({ objectName: 'remote-answer-btn-0' });
  const answered = await until(
    () => host.state.asked.find((a) => a.endpoint === 'chats/answer'),
    'the answer relayed to the phone',
    20_000,
  );
  assert.deepEqual(answered.body, { path: PHONE_THREAD, option: 'Tak', device: PHONE_ID });

  // 9. A message with a picture comes to a thread of this app, as `acp serve` hands over what a
  //    paired device sent (`POST chats/send` with `pictures`): the picture is kept among the
  //    notebook's attachments under a name of its own, and the conversation names it.
  const picture = pngOf(48, 32, [255, 122, 102]);
  await app.control.call('chatSend', {
    path: own.path,
    text: 'Co tu widać? Zażółć gęślą jaźń',
    pictures: [{ name: 'Paragon żabki.png', data: picture.toString('base64') }],
  });
  const withPicture = await app.control.call('chatRead', { path: own.path });
  const named = /!\[\[([^\]\n]*chat-[0-9a-f]{16}-Paragon żabki\.png)\]\]/.exec(withPicture.text);
  assert.ok(named, withPicture.text);
  const vault = await app.vault();
  const kept = path.join(vault, ...named[1].split('/'));
  assert.deepEqual(fs.readFileSync(kept), picture);
  const keptPictures = () =>
    fs.readdirSync(path.dirname(kept)).filter((name) => /^chat-[0-9a-f]{16}-/.test(name));
  assert.equal(keptPictures().length, 1);

  // 10. What is no picture is refused whole, whatever it is called: no message, nothing kept.
  const drawing = Buffer.from(
    '<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>',
  );
  for (const [name, bytes] of [
    ['rysunek.png', drawing],
    ['rysunek.svg', drawing],
    ['strona.jpg', Buffer.from('<!DOCTYPE html><html><script>alert(1)</script></html>')],
  ]) {
    await assert.rejects(
      app.control.call('chatSend', {
        path: own.path,
        text: 'A to?',
        pictures: [
          { name: 'dobry.png', data: picture.toString('base64') },
          { name, data: bytes.toString('base64') },
        ],
      }),
      (err) => err.code === 'bad_pictures',
      name,
    );
  }
  assert.equal((await app.control.call('chatRead', { path: own.path })).text, withPicture.text);
  assert.equal(keptPictures().length, 1);

  // 11. That page on another computer: its thread's transcript here shows the picture — read
  //     from the host by the name the page gives it — and the message's own words, not the line
  //     that names the picture. The composer offers pictures for a host's own thread.
  host.state.hostThread = { text: withPicture.text, pictures: { [named[1]]: picture } };
  await app.waitFor({ objectName: `agents-remote-thread-${APP_ID}-0` }, 30_000);
  await app.click({ objectName: `agents-remote-thread-${APP_ID}-0` });
  await app.waitFor({ text: 'Co tu widać? Zażółć gęślą jaźń' }, 20_000);
  const canvas = await app.handleOf('remote-thread-canvas');
  const shown = await until(
    async () => (await app.find({ objectName: 'chat-picture', within: canvas }))[0],
    'the picture of the remote thread\'s message is shown',
    20_000,
  );
  // (Drawn as the picture it is: 48×32 pixels, named for who cannot see it.)
  assert.deepEqual(
    { width: shown.geometry.width, height: shown.geometry.height, text: shown.text },
    { width: 48, height: 32, text: 'Obraz: Paragon żabki.png' },
    JSON.stringify(shown),
  );
  assert.deepEqual(host.state.pictureReads, [{ name: named[1], device: null }]);
  assert.equal((await app.find({ text: '![[', within: canvas })).length, 0);
  assert.equal(await app.exists({ objectName: 'chat-picture-failed', within: canvas }), false);
  assert.ok(await app.exists({ objectName: 'remote-attach-btn', within: canvas }));
});
