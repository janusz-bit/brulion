// A fake `acp serve` of another computer for tests/desktop/remote-threads.test.mjs (and its own
// unit test, tests/desktop/fake-publish-host.test.mjs): as far as publishing goes, it pairs the
// app, takes its publications, keeps its inbox and relays a phone.
import http from 'node:http';

export const HOST_TOKEN = 'bat_e2e_host_token';
/** The id the fake host gives the app when it pairs. */
export const APP_ID = 'dev_e2e_app';
export const PHONE_ID = 'dev_pixel';
export const PHONE_THREAD = 'AI/thread--zakupy.md';
/** A thread of the host's own app, which the fake host has once `state.hostThread` is set. */
export const HOST_THREAD = 'AI/thread--paragon.md';

/**
 * An `acp serve` of another computer, as far as publishing goes: pairs the app, takes its
 * publications, keeps its inbox (a long poll answered when something is asked of the app or
 * the threads others follow changed since the app was last told — also when they changed while
 * no poll waited, between a publication and the next poll, as the real host does), and relays a
 * phone — its threads from
 * `GET chats?device=`, what is asked of it recorded.
 */
export async function startFakeHost() {
  const state = {
    paired: null,
    published: [],
    done: [],
    reads: [],
    asked: [],
    watch: [],
    /** The watch list as the app was last told it (a publication's or an inbox poll's answer). */
    told: [],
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
  /** A watch list as compared with what the app was told: its paths in any order. */
  const watchKey = (watch) => JSON.stringify([...watch].sort());
  const toldAnother = () => watchKey(state.watch) !== watchKey(state.told);
  /** Answers an inbox poll with the requests waiting and the watch list, now told. */
  const answerInbox = (res) => {
    state.told = [...state.watch];
    answer(res, 200, { requests: state.queue.splice(0), watch: state.watch });
  };
  const flushInbox = () => {
    for (const poll of state.waiting.splice(0)) {
      clearTimeout(poll.timer);
      answerInbox(poll.res);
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
        state.told = [...state.watch];
        return answer(res, 200, { watch: state.watch });
      }
      if (req.method === 'GET' && endpoint === 'devices/inbox') {
        // At once when something is asked, or when the watch list changed since the app was told
        // it (a follow while no poll waited must not wait out this poll's 25 s).
        if (state.queue.length > 0 || toldAnother()) {
          return answerInbox(res);
        }
        const poll = { res };
        const letGo = () => {
          clearTimeout(poll.timer);
          state.waiting = state.waiting.filter((p) => p !== poll);
        };
        poll.timer = setTimeout(
          () => {
            letGo();
            answerInbox(res);
          },
          Math.min(Number(url.searchParams.get('wait')) || 0, 25) * 1000,
        );
        // A poll the app gave up on is no longer waiting: answering it would tell nobody.
        res.on('close', () => {
          if (!res.writableFinished) {
            letGo();
          }
        });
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
    /** Other devices follow (just) these threads of the app: a waiting poll hears of a change. */
    follow(paths) {
      state.watch = [...paths];
      if (toldAnother()) {
        flushInbox();
      }
    },
    close() {
      flushInbox();
      server.closeAllConnections();
      server.close();
    },
  };
}
