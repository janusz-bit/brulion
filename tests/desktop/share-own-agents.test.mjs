// "Share this computer" in the real app, which runs the real `brulion-cli acp serve`: an agent the
// user added themselves is served to a paired device as the built-in ones are, and answers it.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { App, appAfterEach, Profile, until } from './lib/app.mjs';

const IDENTIFIER = 'io.github.januszbit.brulion';
const AGENT = fileURLToPath(new URL('./fixtures/echo-agent.mjs', import.meta.url));
const cli = process.env.BRULION_CLI ?? '';
const skip =
  (process.platform === 'win32' && 'the app finds brulion-cli here through a link on the PATH') ||
  (!cli && 'no brulion-cli (BRULION_CLI, or scripts/desktop-test.sh --cli)');

let app;
let profile;
afterEach(appAfterEach(() => app));
after(async () => {
  try {
    await app?.stop();
  } finally {
    profile?.remove();
  }
});

async function freePort() {
  const server = net.createServer();
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const { port } = server.address();
  await new Promise((resolve) => server.close(resolve));
  return port;
}

const configFolder = () =>
  process.platform === 'darwin'
    ? path.join(profile.home, 'Library', 'Application Support', IDENTIFIER)
    : path.join(profile.home, '.config', IDENTIFIER);

const agentsFile = () => path.join(configFolder(), 'agent-share', 'agents.json');

const isFree = (port) =>
  new Promise((resolve) => {
    const socket = net.connect(port, '127.0.0.1');
    socket.once('connect', () => {
      socket.destroy();
      resolve(false);
    });
    socket.once('error', () => resolve(true));
  });

async function startSharing(port) {
  await app.control.call('navigate', { route: 'agents' });
  await app.waitFor({ objectName: 'agents-view' });
  await app.click({ objectName: 'agents-manage-devices-btn' });
  await app.waitFor({ objectName: 'acp-share-toggle' });
  await app.click({ objectName: 'acp-share-toggle' });
  await until(async () => {
    const [button] = await app.find({ objectName: 'acp-share-pair-generate' });
    return button?.enabled;
  }, 'sharing has started');
  await until(async () => !(await isFree(port)), 'the server listens');
}

test('an agent the user added is shared, and answers a paired device', { skip }, async () => {
  profile = new Profile();
  const bin = path.join(profile.base, 'bin');
  fs.mkdirSync(bin);
  fs.symlinkSync(cli, path.join(bin, 'brulion-cli'));
  profile.extraEnv = { PATH: `${bin}${path.delimiter}${process.env.PATH}` };
  const config = configFolder();
  const port = await freePort();
  const heard = path.join(profile.base, 'słyszane tu.jsonl');
  fs.mkdirSync(config, { recursive: true });
  fs.writeFileSync(
    path.join(config, 'shell-state.json'),
    JSON.stringify({
      acpAgents: [
        { id: 'moj', name: 'Mój: a=b', command: process.execPath, args: [AGENT, heard] },
      ],
      acpShare: { port, useTailscale: false, trustTailnet: false },
    }),
  );
  app = await App.start(profile);
  await app.finishSetup();
  await startSharing(port);
  await app.click({ objectName: 'acp-share-pair-generate' });
  await app.waitFor({ objectName: 'acp-share-pair-code' });
  const [{ text: code }] = await app.find({ objectName: 'acp-share-pair-code' });
  const [{ text: address }] = await app.find({ objectName: 'acp-share-address' });
  const { host } = new URL(/http:\/\/[^\s]+/.exec(address)[0]);

  let token = '';
  const ask = (method, endpoint, body) =>
    new Promise((resolve, reject) => {
      const headers = { Host: host, 'Content-Type': 'application/json' };
      if (token) headers.Authorization = `Bearer ${token}`;
      const request = http.request(
        { host: '127.0.0.1', port, method, path: `/acp/v1/${endpoint}`, headers },
        (response) => {
          let text = '';
          response.setEncoding('utf8').on('data', (part) => {
            text += part;
          });
          response.on('end', () => resolve({ status: response.statusCode, ...JSON.parse(text) }));
        },
      );
      request.on('error', reject);
      request.end(body && JSON.stringify(body));
    });
  await until(() => ask('GET', 'info'), 'the server answers');
  const paired = await ask('POST', 'pair', { code: code.trim(), device: 'Telefon' });
  assert.equal(paired.status, 200, JSON.stringify(paired));
  token = paired.token;

  const info = await ask('GET', 'info');
  const own = info.agents.find((agent) => agent.id === 'moj');
  // (The program alone: its arguments may hold a key.)
  assert.deepEqual(own, { id: 'moj', name: 'Mój: a=b', command: path.basename(process.execPath) });
  const opened = await ask('POST', 'streams', { agent: 'moj' });
  assert.equal(opened.status, 201, JSON.stringify(opened));
  await ask('POST', `streams/${opened.stream}/send`, {
    from: 0,
    messages: [{ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: 1 } }],
  });
  const { messages } = await ask('GET', `streams/${opened.stream}/receive?after=0&wait=20`);
  assert.equal(messages[0]?.message.result.agentInfo.name, 'Próbny');
  assert.match(fs.readFileSync(heard, 'utf8'), /initialize/);

  // The app quits, and later it is killed: nobody serves the user's agents without it.
  const listed = agentsFile();
  assert.ok(fs.existsSync(listed), listed);
  await app.stop();
  await until(() => isFree(port), 'the server is gone with the app', 5_000);
  assert.ok(!fs.existsSync(listed), 'the commands are gone with it');
  app = await App.start(profile);
  await startSharing(port);
  await app.kill();
  await until(() => isFree(port), 'the server is gone with the killed app', 5_000);
  // … and it can be turned on again.
  app = await App.start(profile);
  await startSharing(port);
});
