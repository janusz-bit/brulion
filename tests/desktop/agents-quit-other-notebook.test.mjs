// SPDX-License-Identifier: MIT
//
// Quitting Brulion while another notebook is open must still persist an agent thread's in-flight
// partial answer and waiting queued messages into that thread's own notebook (merged cleanly with
// any external sync edits, leaving sync conflict copies untouched, and never leaking into the
// other notebook). Verified in the real desktop app across a full quit and restart.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { App, appAfterEach, Profile, until } from './lib/app.mjs';

const IDENTIFIER = 'io.github.januszbit.brulion';
const ECHO_AGENT = path.resolve(
  fileURLToPath(new URL('.', import.meta.url)),
  './fixtures/echo-agent.mjs',
);

const FIRST_PROMPT = 'Pierwsze pytanie — zażółć gęślą jaźń';
const SLOW_PROMPT = 'czekaj na zamknięcie aplikacji';
const QUEUED_PROMPT = 'Wiadomość w kolejce — ąćęłńóśźż';
const SYNCED_REPLY = 'Wiadomość z synchronizacji — źdźbło';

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

function configDir(prof) {
  switch (process.platform) {
    case 'win32':
      return path.join(process.env.APPDATA ?? '', IDENTIFIER);
    case 'darwin':
      return path.join(prof.home, 'Library', 'Application Support', IDENTIFIER);
    default:
      return path.join(prof.home, '.config', IDENTIFIER);
  }
}

async function openSwitcher(runningApp) {
  if (await runningApp.exists({ objectName: 'vault-switcher-modal' })) return;
  await runningApp.click({ objectName: 'pagetree-vault-btn' });
  await runningApp.waitFor({ objectName: 'vault-switcher-modal' });
}

function samePath(a, b) {
  const left = path.resolve(a);
  const right = path.resolve(b);
  return process.platform === 'win32'
    ? left.toLowerCase() === right.toLowerCase()
    : left === right;
}

async function isOpen(runningApp, vault) {
  await until(async () => samePath(await runningApp.vault(), vault), `the notebook ${vault} is open`);
  await runningApp.idle();
}

async function switchTo(runningApp, vault) {
  await openSwitcher(runningApp);
  await runningApp.click({ objectName: `vault-row-${vault}` });
  await isOpen(runningApp, vault);
}

async function createNotebook(runningApp, baseDir, name) {
  // Put the second notebook under `profile.base` (not `dirname(firstVault)`): on Windows
  // `firstVault` lives in real `os.homedir()/Brulion`, so a sibling there would outlive
  // `profile.remove()` and collide with later suites (e.g. `canvas-saves.test.mjs`).
  const vault = path.posix.join(fs.realpathSync.native(baseDir).replaceAll('\\', '/'), name);
  await openSwitcher(runningApp);
  const form = await runningApp.handleOf('vault-create-form');
  const [nameField, folder] = await runningApp.find({ type: 'textbox', within: form });
  await runningApp.control.call('click', { handle: nameField.handle });
  await runningApp.type(name);
  await runningApp.control.call('click', { handle: folder.handle });
  await runningApp.key('Ctrl+a');
  await runningApp.type(vault);
  await runningApp.key('Return');
  await isOpen(runningApp, vault);
  return runningApp.vault();
}

function readChatThreads(vault) {
  const folder = path.join(vault, '.brulion', 'chats');
  if (!fs.existsSync(folder)) return [];
  return fs
    .readdirSync(folder)
    .filter((f) => f.endsWith('.json') && !f.includes('.conflict-') && !f.includes('.sync-conflict-'))
    .map((f) => ({
      file: f,
      thread: JSON.parse(fs.readFileSync(path.join(folder, f), 'utf8')),
    }));
}

test('a quit while another notebook is open saves the partial answer and waiting message into their own notebook', async () => {
  profile = new Profile();
  const heardFile = path.join(profile.base, 'echo-heard.jsonl');
  const cfgDir = configDir(profile);
  fs.mkdirSync(cfgDir, { recursive: true });
  fs.writeFileSync(
    path.join(cfgDir, 'shell-state.json'),
    JSON.stringify(
      {
        acpAgents: [
          {
            id: 'probny',
            name: 'Próbny',
            command: process.execPath,
            args: [ECHO_AGENT, heardFile],
          },
        ],
      },
      null,
      2,
    ),
    'utf8',
  );

  app = await App.start(profile);
  await app.finishSetup();
  const firstVault = await app.vault();

  // Start a conversation in the first notebook and wait for the initial turn to finish.
  const started = await app.control.call(
    'chatStart',
    { text: FIRST_PROMPT, partner: 'acp:probny' },
    30_000,
  );
  const threadPath = started.threadPath ?? started.path;
  assert.ok(threadPath, `expected threadPath from chatStart, got ${JSON.stringify(started)}`);
  await app.control.call('chatWait', { path: threadPath }, 30_000);

  // Start a slow turn that streams a partial reply ("Zaczynam. ") and stays in flight.
  await app.control.call('chatSend', { path: threadPath, text: SLOW_PROMPT, mode: 'now' }, 30_000);
  await until(async () => {
    const live = await app.control.call('chatLive', { path: threadPath });
    return typeof live.detail?.partial === 'string' && live.detail.partial.includes('Zaczynam.');
  }, 'partial answer is streaming');

  // Queue a waiting message behind the in-flight turn.
  await app.control.call(
    'chatSend',
    { path: threadPath, text: QUEUED_PROMPT, mode: 'queue' },
    30_000,
  );
  await until(async () => {
    const live = await app.control.call('chatLive', { path: threadPath });
    return Array.isArray(live.detail?.waiting) && live.detail.waiting.includes(QUEUED_PROMPT);
  }, 'waiting prompt is queued');

  // Add a sync conflict copy beside the thread file in the first notebook.
  const chatsDirFirst = path.join(firstVault, '.brulion', 'chats');
  const [beforeEntry] = readChatThreads(firstVault);
  assert.ok(beforeEntry, 'expected persisted thread JSON in first notebook');
  const conflictName = beforeEntry.file.replace('.json', '.conflict-phone-20261225.json');
  const conflictBytes = JSON.stringify({ id: 'conflict-copy', marker: 'żółw' });
  fs.writeFileSync(path.join(chatsDirFirst, conflictName), conflictBytes, 'utf8');

  // Switch to a second notebook while the first notebook's agent is still mid-turn with a queue.
  const secondVault = await createNotebook(app, profile.base, 'Drugi');

  // Simulate a sync edit arriving on the first notebook's thread file while the second is open.
  const syncedThread = JSON.parse(fs.readFileSync(path.join(chatsDirFirst, beforeEntry.file), 'utf8'));
  syncedThread.messages.push({
    id: 'sync-msg-e2e',
    role: 'assistant',
    text: SYNCED_REPLY,
    timestamp: '12:05',
  });
  syncedThread.updatedAtMs = (syncedThread.updatedAtMs ?? 0) + 5_000;
  fs.writeFileSync(
    path.join(chatsDirFirst, beforeEntry.file),
    JSON.stringify(syncedThread, null, 2),
    'utf8',
  );

  // Quit the app cleanly while the second notebook is active.
  await app.stop();

  // Verify on disk: second notebook has zero chats, conflict copy is untouched, and first notebook
  // contains synced edit + partial reply + waiting queued message.
  assert.deepEqual(readChatThreads(secondVault), [], 'second notebook must have no leaked threads');
  assert.equal(
    fs.readFileSync(path.join(chatsDirFirst, conflictName), 'utf8'),
    conflictBytes,
    'sync conflict copy must stay untouched',
  );
  const [afterDisk] = readChatThreads(firstVault);
  assert.ok(afterDisk, 'thread file must exist in first notebook after quit');
  const diskTexts = afterDisk.thread.messages.map((m) => m.text);
  assert.ok(diskTexts.includes(SYNCED_REPLY), `expected synced reply in ${JSON.stringify(diskTexts)}`);
  assert.ok(
    diskTexts.some((t) => t.includes('Zaczynam.')),
    `expected partial reply in ${JSON.stringify(diskTexts)}`,
  );
  assert.ok(diskTexts.includes(QUEUED_PROMPT), `expected queued prompt in ${JSON.stringify(diskTexts)}`);

  // Restart the real app, switch back to the first notebook, and read the thread through IPC.
  app = await App.start(profile);
  await isOpen(app, secondVault);
  await switchTo(app, firstVault);

  const listed = await app.control.call('chats', {});
  assert.equal(listed.conversations.length, 1);
  const read = await app.control.call('chatRead', { path: listed.conversations[0].path });
  const content = JSON.stringify(read);
  assert.ok(content.includes(FIRST_PROMPT), `missing first prompt after restart: ${content}`);
  assert.ok(content.includes(SYNCED_REPLY), `missing synced reply after restart: ${content}`);
  assert.ok(content.includes('Zaczynam.'), `missing partial answer after restart: ${content}`);
  assert.ok(content.includes(QUEUED_PROMPT), `missing queued prompt after restart: ${content}`);
});
