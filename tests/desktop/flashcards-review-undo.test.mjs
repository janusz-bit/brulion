// SPDX-License-Identifier: MIT
//
// In the real desktop app: reviewing a flashcard via `fiszki.wasm` writes an inline
// `<!--SR:!fsrs,...-->` comment and a monthly review log entry to disk, and clicking Undo
// calls `flashcards.undo` to restore the note byte-for-byte and revert the counters.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

async function summary(app) {
  await app.control.call('navigate', { route: 'flashcards' });
  const [item] = await until(
    () => app.find({ objectName: 'flashcards-summary' }).then((items) => (items.length ? items : null)),
    'the flashcards summary',
    20_000,
  );
  const numbers = item.text.match(/\d+/g)?.map(Number) ?? [];
  assert.equal(numbers.length, 2, item.text);
  return { due: numbers[0], today: numbers[1] };
}

test('flashcards review persists inline SR comment + monthly log and undo restores bytes', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const notePath = path.join(vault, 'Słówka.md');
  const initialNote = ['#fiszki', '', 'żółw :: tortuga', 'łąka :: prado', ''].join('\n');
  await app.writeNote('Słówka.md', initialNote);

  await until(async () => (await summary(app)).due === 2, 'two cards due', 20_000);
  await app.click({ objectName: 'flashcards-tab-review' });
  await app.waitFor({ objectName: 'flashcard-stage' }, 20_000);
  await app.click({ text: 'Pokaż odpowiedź', type: 'button' });
  await app.waitFor({ objectName: 'flashcard-rate-4' });
  await app.click({ objectName: 'flashcard-rate-4' });

  await until(async () => {
    const now = await summary(app);
    return now.due === 1 && now.today === 1;
  }, 'one card reviewed today and one remaining');

  const afterReview = fs.readFileSync(notePath, 'utf8');
  assert.match(afterReview, /<!--SR:!fsrs,/);
  assert.notEqual(afterReview, initialNote);

  const logDir = path.join(vault, 'Fiszki');
  const enLogDir = path.join(vault, 'Flashcards');
  const plLogs = fs.existsSync(logDir)
    ? fs.readdirSync(logDir).filter((f) => /^Powtórki \d{4}-\d{2}\.md$/.test(f))
    : [];
  const enLogs = fs.existsSync(enLogDir)
    ? fs.readdirSync(enLogDir).filter((f) => /^Reviews \d{4}-\d{2}\.md$/.test(f))
    : [];
  assert.ok(plLogs.length > 0 || enLogs.length > 0, 'monthly review log created on disk');

  await app.waitFor({ objectName: 'flashcards-undo-btn' }, 10_000);
  await app.click({ objectName: 'flashcards-undo-btn' });

  await until(async () => {
    const now = await summary(app);
    return now.due === 2 && now.today === 0;
  }, 'undo restored due=2 and today=0');

  const afterUndo = fs.readFileSync(notePath, 'utf8');
  assert.equal(afterUndo, initialNote, 'note restored byte-for-byte after flashcards.undo');
  assert.equal(await app.exists({ objectName: 'flashcards-undo-btn' }), false);
});
