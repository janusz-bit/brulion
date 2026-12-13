// Cross-device thread visibility & steering against the real desktop app:
// 1. Desktop IPC `chatStart` / `chatLive` / `chatRead` / `chatSend` / `chatPartners` return the
//    live `RemoteChats` & Markdown conversation payloads `brulion-cli acp serve` relays to phones.
// 2. A synced `.brulion/chats/*.json` file written on disk (as Syncthing/Nextcloud delivers from
//    another device) reloads automatically into the running app's Agents view.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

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
