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
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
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
        return refuse(res, 404, 'not_found', "A device's page comes with the notebook's sync");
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

test('an app that publishes sends its threads to a paired host and answers its inbox; the Agents view lists a phone that host relays, follows its thread and steers it', async (t) => {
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
});
