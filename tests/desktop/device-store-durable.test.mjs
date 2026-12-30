// What the app keeps of a notebook on this device only — the flashcards' schedule, the saved task
// queries, the favourites (the notebook's device store, `store.json` in its device state folder,
// docs/TAURI.md "Device state") — is on the disk as soon as the request that changed it is
// answered. It used to be written only when the shell was dropped, which a killed app and an
// Android app the system ends never do, and a quit one not reliably: after a restart the rated
// cards were due again ("3 do powtórki · 0 dziś") and the query was gone.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { App, Profile, appAfterEach, sleep, until } from './lib/app.mjs';

const QUERY = 'Zażółć gęślą jaźń';
const SECOND_QUERY = 'Żółw ąćęłńóśźż';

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

/** The numbers of the flashcards' summary ("3 do powtórki · 0 dziś"): `{ due, today }`. */
async function summary() {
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

/** Rates `count` cards "Easy" (graduating immediately under FSRS-6) through the view. */
async function rate(count) {
  // (The notes were just written: the view counts their cards once the notebook has read them.)
  const start = await until(async () => {
    const now = await summary();
    return now.due >= count ? now : null;
  }, `${count} cards due`, 20_000);
  await app.waitFor({ objectName: 'flashcards-tab-review' }, 20_000);
  await app.click({ objectName: 'flashcards-tab-review' });
  for (let i = 1; i <= count; i += 1) {
    await app.waitFor({ objectName: 'flashcard-stage' }, 20_000);
    await app.click({ text: 'Pokaż odpowiedź', type: 'button' });
    await app.waitFor({ objectName: 'flashcard-rate-4' });
    await app.click({ objectName: 'flashcard-rate-4' });
    await until(
      async () => (await summary()).today === start.today + i,
      `${start.today + i} cards rated today`,
    );
  }
}

async function favourite(page) {
  await app.control.call('open', { ref: page });
  await app.waitFor({ text: page, exact: true }, 20_000);
  await app.click({ text: 'Dodaj do ulubionych', type: 'button' });
  await app.waitFor({ text: 'Usuń z ulubionych', type: 'button' });
}

async function isFavourite(page) {
  await app.control.call('open', { ref: page });
  await app.waitFor({ text: page, exact: true }, 20_000);
  await app.idle();
  return app.exists({ text: 'Usuń z ulubionych', type: 'button' });
}

async function saveQuery(name) {
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ route: 'tasks' });
  await app.click({ objectName: 'tasks-query-btn' });
  await app.waitFor({ objectName: 'tasks-query-dialog' });
  await app.click({ objectName: 'tasks-query-save-input' });
  await app.type(name);
  await app.click({ objectName: 'tasks-query-save-btn' });
  await app.waitFor({ text: name, exact: true });
  if (await app.exists({ objectName: 'tasks-query-dialog' })) {
    await app.click({ objectName: 'tasks-query-close' });
    await app.waitFor({ objectName: 'tasks-query-dialog', gone: true });
  }
}

/** Whether the Tasks view shows a saved query named `name`. */
async function hasSavedQuery(name) {
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ route: 'tasks' });
  await app.idle();
  if (!(await app.exists({ objectName: 'tasks-saved-queries' }))) {
    return false;
  }
  const within = await app.handleOf('tasks-saved-queries');
  return (await app.find({ text: name, exact: true, within })).length > 0;
}

test('rated cards, a saved query and a favourite are kept after the app quits', async () => {
  profile = new Profile();
  app = await App.start(profile);
  await app.finishSetup();
  await app.writeNote(
    'Słówka.md',
    ['#fiszki', '', `${QUERY} :: pierwsza`, 'żółw :: tortuga', 'łąka :: prado', ''].join('\n'),
  );
  await app.writeNote('Łąka.md', '- TODO Kaczeńce ąćęłńóśźż #pilne\n');

  await rate(3);
  assert.deepEqual(await summary(), { due: 0, today: 3 });
  await saveQuery(QUERY);
  await favourite('Łąka');

  // `app quit`. Whether the shell is dropped on the way out (and its `Drop` saves the store)
  // cannot be relied on either way: it was on this harness's Linux build, it was not in a
  // tester's run of the same build. Either way the store must already be on the disk.
  await app.stop();
  app = await App.start(profile);

  assert.deepEqual(await summary(), { due: 0, today: 3 }, 'the rated cards are not due again');
  assert.ok(await hasSavedQuery(QUERY), 'the saved query is there');
  assert.ok(await isFavourite('Łąka'), 'the page is still a favourite');
});

test('they are kept when the app is killed a moment after the change', async () => {
  await app.writeNote('Zwierzęta.md', ['#fiszki', '', 'gęś :: ganso', 'jaźń :: yo', ''].join('\n'));
  await app.writeNote('Żółw.md', '- TODO Nakarmić żółwia #dom\n');
  await rate(2);
  await saveQuery(SECOND_QUERY);
  await favourite('Żółw');

  // No quit, no time to save on the way out: the process is gone 1.5 s after the last answer.
  await sleep(1_500);
  await app.kill();
  app = await App.start(profile);

  assert.deepEqual(await summary(), { due: 0, today: 5 }, 'all five rated cards are kept');
  assert.ok(await hasSavedQuery(QUERY), 'the first saved query');
  assert.ok(await hasSavedQuery(SECOND_QUERY), 'the second saved query');
  assert.ok(await isFavourite('Żółw'), 'the new favourite is kept');
  assert.ok(await isFavourite('Łąka'), 'and the earlier one');
});
