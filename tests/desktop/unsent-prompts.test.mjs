// SPDX-License-Identifier: MIT
//
// What is written to an agent and not sent, and a new task not added yet, are in the window's memory
// alone. They used to go with their view (and one field served every thread). Here the real app keeps
// each thread's own text while other views are open, and names it all before it quits. The agent is
// the scripted one.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { App, appAfterEach, Profile, until } from './lib/app.mjs';

const IDENTIFIER = 'io.github.januszbit.brulion';
const AGENT = path.resolve(
  fileURLToPath(new URL('.', import.meta.url)),
  '../../scripts/ux-bench/fake-agent.mjs',
);
const GARDEN = 'Ogród';
const HOUSE = 'Dom';
const FOR_GARDEN = 'Zażółć gęślą jaźń: przytnij żywopłot';
const FOR_HOUSE = 'Źdźbło w oku ćmy — policz okna';
const TASK = 'Kupić żarówki do łazienki';

let profile;
let app;

afterEach(appAfterEach(() => app));
after(async () => {
  try {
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

async function start() {
  profile = new Profile({ env: { UXB_AGENT_DELAY_MS: '20' } });
  fs.mkdirSync(configDir(), { recursive: true });
  const command = `"${process.execPath}" "${AGENT}"`;
  fs.writeFileSync(
    path.join(configDir(), 'shell-state.json'),
    JSON.stringify({ acpAgents: [{ id: 'bench', name: 'Bench Agent', command, args: [] }] }),
  );
  app = await App.start(profile);
  await app.finishSetup();
}

const fieldText = async (objectName) => (await app.find({ objectName }))[0]?.text;

async function openAgents() {
  await app.control.call('navigate', { route: 'agents' });
  await app.waitFor({ objectName: 'agents-unified-sidebar' }, 20_000);
}

/** Opens the thread that began with `title`, and waits until its composer is the one on screen. */
async function openThread(title) {
  const within = await app.handleOf('agents-unified-sidebar');
  const [row] = await app.find({ text: title, exact: true, within });
  assert.ok(row, `the thread “${title}” is in the sidebar`);
  await app.control.call('click', { handle: row.handle });
  await app.waitFor({ objectName: 'chat-composer-input' });
  await app.idle();
}

async function writePrompt(text) {
  await app.click({ objectName: 'chat-composer-input' });
  await app.type(text);
}

test('each thread keeps its unsent prompt over other views, and a quit names them', async () => {
  await start();
  await app.writeNote('Żółw.md', '- liście\n');
  for (const text of [GARDEN, HOUSE]) {
    await app.control.call('chatStart', { text, partner: 'acp:bench' }, 30_000);
    await app.control.call('chatWait', { path: (await conversation(text)).path }, 30_000);
  }
  await openAgents();
  await openThread(GARDEN);
  const empty = await fieldText('chat-composer-input');
  await writePrompt(FOR_GARDEN);

  // A note, and back.
  await app.control.call('open', { ref: 'Żółw' });
  await app.waitFor({ objectName: 'chat-composer-input', gone: true });
  await openAgents();
  assert.equal(await fieldText('chat-composer-input'), FOR_GARDEN, 'the prompt is still there');

  await openThread(HOUSE);
  assert.equal(await fieldText('chat-composer-input'), empty, 'the other thread has a field of its own');
  await writePrompt(FOR_HOUSE);
  await openThread(GARDEN);
  assert.equal(await fieldText('chat-composer-input'), FOR_GARDEN);
  await openThread(HOUSE);
  assert.equal(await fieldText('chat-composer-input'), FOR_HOUSE);

  await app.control.call('navigate', { route: 'tasks' });
  const taskField = { type: 'textbox', text: 'Dodaj zadanie…' };
  await app.click(taskField);
  await app.type(TASK);
  await openAgents();
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ text: TASK, exact: true }, undefined, 'the new task is still being written');

  await app.control.call('quit');
  await app.waitFor({ objectName: 'unsaved-source' }, undefined, 'the app asks before it quits');
  const lines = (await app.find({ objectName: 'unsaved-draft' })).map(({ text }) => text).sort();
  assert.deepEqual(
    lines,
    [
      `Twoja wiadomość w wątku „${GARDEN}” nie jest wysłana.`,
      `Twoja wiadomość w wątku „${HOUSE}” nie jest wysłana.`,
      'Twoje nowe zadanie nie jest dodane.',
    ].sort(),
  );
  await app.click({ objectName: 'unsaved-source-keep' });
  await app.waitFor({ objectName: 'unsaved-source', gone: true });
  await app.waitFor({ text: TASK, exact: true });

  await app.control.call('quit');
  await app.waitFor({ objectName: 'unsaved-source' });
  // The app may be gone before it has answered the click.
  await app.click({ objectName: 'unsaved-source-discard' }).catch((err) => {
    assert.match(err.message, /^click: the app closed the connection/);
  });
  await until(() => !app.running, 'the app has quit');
  assert.equal(app.child.exitCode, 0);
});

/** The conversation that began with `text`, as the app lists it. */
async function conversation(text) {
  return until(async () => {
    const { conversations } = await app.control.call('chats', {});
    return conversations.find(({ name }) => name.endsWith(text));
  }, `the conversation “${text}” is listed`);
}
