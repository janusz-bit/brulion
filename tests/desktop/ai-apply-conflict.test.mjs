// An AI proposal applied after its note changed (docs/TAURI.md, "Writing a whole note"): the
// real desktop app refuses to write it over the newer text, shows the conflict in the proposal's
// card with a diff against the note as it is now, and writes only when asked to apply to the
// current note.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const BEFORE = '- jabłka\n- chleb\n';
const PROPOSED = '- jabłka\n- chleb\n- gruszki (od AI)\n';
const TYPED = '- jabłka\n- chleb\n- żółty ser, źdźbło (dopisane ręcznie)\n';

test('Apply of a proposal whose note changed since shows a conflict and keeps the note', async () => {
  const app = await session.app();
  const vault = await app.vault();
  await app.writeNote('Zakupy AI.md', BEFORE);

  // A thread with a pending proposal made from the note as it was (as a synced chat delivers it).
  const chatsDir = path.join(vault, '.brulion', 'chats');
  fs.mkdirSync(chatsDir, { recursive: true });
  const thread = {
    id: 'ai-conflict-thread',
    title: 'Lista zakupów od AI',
    project: 'Notatki',
    model: 'Claude Sonnet',
    mode: 'notes',
    state: 'idle',
    updatedAgo: '12:00',
    unread: false,
    changedFilesCount: 1,
    updatedAtMs: Date.now() + 60_000,
    messages: [
      { id: 'm-user', role: 'user', text: 'Dopisz gruszki', timestamp: '12:00' },
      {
        id: 'm-ai',
        role: 'assistant',
        text: 'Proponuję dopisać gruszki.',
        timestamp: '12:00',
        proposedChanges: [
          {
            id: 'chg-gruszki',
            pageId: 'Zakupy AI.md',
            title: 'Zakupy AI',
            action: 'edit',
            before: BEFORE,
            after: PROPOSED,
            addedLines: 1,
            removedLines: 0,
            summary: 'Dopisz gruszki',
            status: 'pending',
          },
        ],
      },
    ],
  };
  fs.writeFileSync(
    path.join(chatsDir, `${thread.id}.json`),
    `${JSON.stringify(thread, null, 2)}\n`,
    'utf8',
  );

  // The user types into the note after the proposal was made (here: another program).
  const note = path.join(vault, 'Zakupy AI.md');
  fs.writeFileSync(note, TYPED);
  await app.control.call('open', { ref: 'Zakupy AI' });
  await app.waitFor({ text: 'żółty ser, źdźbło (dopisane ręcznie)' }, 20_000);

  await app.control.call('navigate', { route: 'agents' });
  await app.waitFor({ objectName: 'agents-view' }, 15_000);
  await until(
    async () => ((await app.find({ text: 'Lista zakupów od AI' })).length > 0 ? true : null),
    'the synced thread is listed',
    20_000,
  );
  await app.click({ objectName: `agents-thread-row-${thread.id}` });
  await app.waitFor({ objectName: 'chat-change-0-apply' }, 15_000);

  await app.click({ objectName: 'chat-change-0-apply' });
  await app.waitFor({ objectName: 'chat-change-0-conflict' }, 15_000);
  await app.idle();

  // Nothing was written over the newer text...
  assert.equal(fs.readFileSync(note, 'utf8'), TYPED);
  // ...and the card diffs against the note as it is now: the newer line shows as removed.
  const [line] = await app.find({ text: '- żółty ser, źdźbło (dopisane ręcznie)', exact: true });
  assert.ok(line, 'the re-diff shows the newer line');
  assert.equal(await app.exists({ objectName: 'chat-change-0-apply' }), false);
  if (process.env.BRULION_E2E_SHOTS) {
    await app.screenshot(path.join(process.env.BRULION_E2E_SHOTS, 'ai-apply-conflict.png'));
  }

  // Applied explicitly to the current note, the proposal is written.
  await app.click({ objectName: 'chat-change-0-apply-current' });
  await until(
    () => (fs.readFileSync(note, 'utf8') === PROPOSED ? true : null),
    'the proposal is written after "Apply to current note"',
    15_000,
  );
});
