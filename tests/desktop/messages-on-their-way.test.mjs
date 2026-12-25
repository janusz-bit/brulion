// SPDX-License-Identifier: MIT
//
// A message to an agent takes as long to go as the agent needs to start. Once it had gone, the view
// used to jump back to its thread: the caret stayed in the field, and the rest of a message being
// written to another agent went to the first one. Here the agent starts only when the test lets it.
// The chat beside a page and the dialog that hands a task over keep what is typed there, too.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { App, appAfterEach, Profile, until } from './lib/app.mjs';

const IDENTIFIER = 'io.github.januszbit.brulion';
const AGENT = path.resolve(
  fileURLToPath(new URL('.', import.meta.url)),
  '../../scripts/ux-bench/fake-agent.mjs',
);
const GARDEN = 'Ogród';
const HOUSE = 'Dom';
const FOR_GARDEN = 'Zażółć gęślą jaźń: przytnij żywopłot';
const HALF = 'Nie ruszaj notatek z ogro';
const TASK = 'Źdźbło w oku ćmy — policz okna';

let profile;
let app;
let gate;
let log;

afterEach(appAfterEach(() => app));
after(async () => {
  try {
    fs.rmSync(gate, { force: true });
    await app?.stop();
  } finally {
    profile?.remove();
  }
});

function configDir() {
  switch (process.platform) {
    case 'win32':
      return path.join(process.env.APPDATA ?? '', IDENTIFIER);
    case 'darwin':
      return path.join(profile.home, 'Library', 'Application Support', IDENTIFIER);
    default:
      return path.join(profile.home, '.config', IDENTIFIER);
  }
}

/** The scripted agent behind a gate: while the file is there, its process starts and says nothing. */
function writeGatedAgent() {
  gate = path.join(profile.base, 'gate');
  log = path.join(profile.base, 'agent.log');
  const script = path.join(profile.base, 'gated-agent.mjs');
  fs.writeFileSync(
    script,
    [
      "import fs from 'node:fs';",
      `while (fs.existsSync(${JSON.stringify(gate)})) await new Promise((r) => setTimeout(r, 50));`,
      `process.env.UXB_AGENT_LOG = ${JSON.stringify(log)};`,
      `await import(${JSON.stringify(pathToFileURL(AGENT).href)});`,
      '',
    ].join('\n'),
  );
  return `"${process.execPath}" "${script}"`;
}

const fieldText = async (objectName) => (await app.find({ objectName }))[0]?.text;

async function openAgents() {
  await app.control.call('navigate', { route: 'agents' });
  await app.waitFor({ objectName: 'agents-unified-sidebar' }, 20_000);
}

async function openThread(title) {
  const within = await app.handleOf('agents-unified-sidebar');
  const row = await until(
    async () => (await app.find({ text: title, exact: true, within }))[0],
    `the thread “${title}” is in the sidebar`,
  );
  await app.control.call('click', { handle: row.handle });
  await app.waitFor({ objectName: 'chat-composer-input' });
  await app.idle();
}

async function conversation(title) {
  return until(async () => {
    const { conversations } = await app.control.call('chats', {});
    return conversations.find(({ name }) => name.endsWith(title));
  }, `the conversation “${title}” is listed`);
}

/** What the agent was told, one text a message. */
function prompts() {
  if (!fs.existsSync(log)) return [];
  return fs
    .readFileSync(log, 'utf8')
    .split('\n')
    .filter((line) => line.includes('"session/prompt"'))
    .map((line) => JSON.parse(line.slice(line.indexOf('{'))).params)
    .map(({ prompt }) => prompt.map(({ text = '' }) => text).join('\n'));
}

test('the view stays with the thread being written to while another one’s agent starts', async () => {
  profile = new Profile({ env: { UXB_AGENT_DELAY_MS: '20' } });
  const command = writeGatedAgent();
  fs.mkdirSync(configDir(), { recursive: true });
  fs.writeFileSync(
    path.join(configDir(), 'shell-state.json'),
    JSON.stringify({ acpAgents: [{ id: 'bench', name: 'Bench Agent', command, args: [] }] }),
  );
  app = await App.start(profile);
  await app.finishSetup();
  for (const text of [GARDEN, HOUSE]) {
    await app.control.call('chatStart', { text, partner: 'acp:bench' }, 30_000);
    await app.control.call('chatWait', { path: (await conversation(text)).path }, 30_000);
  }
  // The next day: no agent is running.
  await app.stop();
  fs.rmSync(log, { force: true });
  fs.writeFileSync(gate, '');
  app = await App.start(profile);

  await openAgents();
  await openThread(GARDEN);
  await app.click({ objectName: 'chat-composer-input' });
  await app.type(FOR_GARDEN);
  await app.click({ objectName: 'chat-send' });
  await openThread(HOUSE);
  await app.click({ objectName: 'chat-composer-input' });
  await app.type(HALF);

  fs.rmSync(gate);
  await until(() => prompts().some((text) => text.includes(FOR_GARDEN)), 'the agent has the message');
  // The view hears of it a moment later: the answer stands in the thread by then.
  await app.control.call('chatWait', { path: (await conversation(GARDEN)).path }, 30_000);
  await app.idle();
  assert.equal(await fieldText('chat-composer-input'), HALF, 'the field is still that of the house');
  await app.type('du');
  assert.equal(await fieldText('chat-composer-input'), `${HALF}du`);
  await app.click({ objectName: 'chat-send' });
  await until(() => prompts().length === 2, 'the second message went');
  assert.ok(prompts()[1].includes(`${HALF}du`), 'it went whole');
  await app.control.call('chatWait', { path: (await conversation(HOUSE)).path }, 30_000);
  const house = await app.control.call('chatRead', { path: (await conversation(HOUSE)).path });
  assert.ok(JSON.stringify(house).includes(`${HALF}du`), 'and to the house');
});

test('the chat beside a page keeps an unsent message, which is that of Agents', async () => {
  await app.control.call('navigate', { route: 'journal' });
  await app.writeNote('Żółw.md', '- liście\n');
  await app.control.call('open', { ref: 'Żółw' });
  await app.key('ctrl+alt+c');
  await app.waitFor({ objectName: 'chat-pane-input' });
  await app.click({ objectName: 'chat-pane-input' });
  await app.type(FOR_GARDEN);
  await app.key('Escape');
  await app.waitFor({ objectName: 'chat-pane-input', gone: true });
  await app.key('ctrl+alt+c');
  await app.waitFor({ objectName: 'chat-pane-input' });
  assert.equal(await fieldText('chat-pane-input'), FOR_GARDEN);

  await app.click({ objectName: 'chat-pane-close' });
  await openAgents();
  await app.waitFor({ objectName: 'chat-composer-input' });
  assert.equal(await fieldText('chat-composer-input'), FOR_GARDEN);
  await app.click({ objectName: 'chat-composer-input' });
  await app.key('ctrl+a');
  await app.key('Delete');
});

test('the dialog of “/delegate” asks before the task goes', async () => {
  await app.click({ objectName: 'chat-composer-input' });
  await app.type(`/delegate ${TASK}`);
  await app.click({ objectName: 'chat-send' });
  await app.waitFor({ objectName: 'acp-delegate-prompt-input' });
  assert.equal(await fieldText('acp-delegate-prompt-input'), TASK);
  await app.key('Escape');
  await app.waitFor({ objectName: 'acp-delegate-discard' }, undefined, 'the dialog asks');
  await app.click({ objectName: 'acp-delegate-discard-keep' });
  assert.equal(await fieldText('acp-delegate-prompt-input'), TASK, 'the task is still there');
  await app.key('Escape');
  await app.click({ objectName: 'acp-delegate-discard-confirm' });
  await app.waitFor({ objectName: 'acp-delegate-modal', gone: true });
});
