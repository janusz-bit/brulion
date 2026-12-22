// The settings that changed nothing. The switches of the flashcard settings stood at the right
// edge of the dialog's scrolling body, under its overlay scrollbar, which took the clicks. The
// gym's "Weight unit" and "Rest between sets" of "Settings of Gym" were stored but not read by the
// Gym view, which started in kg with 90 s, wrote "60 kg" into the journal and forgot its own unit
// at a restart.
import assert from 'node:assert/strict';
import { afterEach, test } from 'node:test';
import { App, Profile, appAfterEach, until } from './lib/app.mjs';

let profile;
let app;

/** A new notebook for each test: either one also runs alone. */
async function start() {
  profile = new Profile();
  app = await App.start(profile);
  await app.finishSetup();
}

async function openFlashcardSettings() {
  await app.control.call('navigate', { route: 'flashcards' });
  await app.waitFor({ objectName: 'flashcards-settings-btn' }, 20_000);
  await app.click({ objectName: 'flashcards-settings-btn' });
  await app.waitFor({ objectName: 'flashcards-setting-type-answer' }, 20_000);
  await app.idle();
}

async function checked(objectName) {
  const [item] = await app.find({ objectName });
  assert.ok(item, objectName);
  return item.checked;
}

async function flashcardsConfig() {
  return JSON.parse(await app.read('.brulion/config.json')).flashcards ?? {};
}

/** Logs a set of `exercise` through the Today tab's form and waits for its line in the journal. */
async function logSet(exercise) {
  await app.control.call('navigate', { route: 'gym' });
  await app.waitFor({ objectName: 'gym-view' }, 20_000);
  await app.idle();
  if (!(await app.exists({ objectName: 'gym-log-form' }))) {
    const open = (await app.exists({ objectName: 'gym-add-exercise-btn' }))
      ? 'gym-add-exercise-btn'
      : 'gym-start-workout-btn';
    await app.click({ objectName: open });
  }
  await app.waitFor({ objectName: 'gym-log-exercise' });
  await app.click({ objectName: 'gym-log-exercise' });
  await app.type(exercise);
  await app.click({ objectName: 'gym-log-submit' });
  const journal = await app.journalFile();
  return until(
    async () => {
      const line = (await app.read(journal)).split('\n').find((l) => l.includes(exercise));
      return line ?? null;
    },
    `the set of ${exercise} in the journal`,
    20_000,
  );
}

async function openGymSettings() {
  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ objectName: 'ext-settings-btn-silownia' }, 20_000);
  await app.idle();
  await app.click({ objectName: 'ext-settings-btn-silownia' });
  await app.waitFor({ objectName: 'ext-setting-unit-lb' }, 20_000);
}

async function unitShown(unit) {
  await app.control.call('navigate', { route: 'gym' });
  await until(
    async () => (await app.find({ objectName: `gym-unit-${unit}` }))[0]?.checked === true,
    `the gym view in ${unit}`,
    20_000,
  );
}

afterEach(appAfterEach(() => app));
afterEach(async () => {
  try {
    await app?.stop();
  } finally {
    profile?.remove();
    app = undefined;
    profile = undefined;
  }
});

test('a click on a flashcard switch is written to the notebook and kept', async () => {
  await start();
  await app.writeNote('Słówka.md', '#fiszki\n\nżółw :: tortuga\n');

  await openFlashcardSettings();
  assert.equal(await checked('flashcards-setting-type-answer'), false);
  assert.equal(await checked('flashcards-setting-folders-decks'), false);
  // On the switch itself, as a user clicks it: its label took the click before as well.
  await app.click({ objectName: 'flashcards-setting-type-answer' });
  await app.click({ objectName: 'flashcards-setting-folders-decks' });
  await until(async () => {
    const config = await flashcardsConfig();
    return config.clozesAsInputs === true && config.foldersAsDecks === true;
  }, 'both switches in .brulion/config.json');

  await app.stop();
  app = await App.start(profile);
  await openFlashcardSettings();
  assert.equal(await checked('flashcards-setting-type-answer'), true);
  assert.equal(await checked('flashcards-setting-folders-decks'), true);
  await app.key('Escape');
});

test('“Settings of Gym” and the Gym view set one unit and one rest time', async () => {
  await start();
  await openGymSettings();
  await app.click({ objectName: 'ext-setting-unit-lb' });
  await until(
    async () => (await app.find({ objectName: 'ext-setting-unit-lb' }))[0]?.checked === true,
    'lb chosen in the settings',
  );
  await app.key('Escape');

  await unitShown('lb');
  assert.match(await logSet('Przysiad'), /\[\[Przysiad\]\] 60 lb 3×8/);

  // The set just logged runs the rest timer: the settings' two minutes, not 90 s.
  await app.waitFor({ objectName: 'gym-rest-preset-120' });
  assert.equal(await checked('gym-rest-preset-120'), true);
  await app.click({ objectName: 'gym-rest-preset-180' });
  await until(async () => checked('gym-rest-preset-180'), '180 s chosen');

  await app.stop();
  app = await App.start(profile);
  await unitShown('lb');
  assert.match(await logSet('Martwy ciąg'), /\[\[Martwy ciąg\]\] 60 lb 3×8/);
  await app.waitFor({ objectName: 'gym-rest-preset-180' });
  assert.equal(await checked('gym-rest-preset-180'), true, 'the rest time is kept');
  // Three minutes counting down.
  const within = await app.handleOf('gym-rest-time');
  const times = (await app.find({ text: ':', within })).map((item) => item.text);
  assert.ok(
    times.some((text) => /^0(3:00|2:\d\d)$/.test(text)),
    `the timer runs it: ${JSON.stringify(times)}`,
  );

  // The unit chosen in the view is the settings' unit, and is kept too.
  await unitShown('lb');
  await app.click({ objectName: 'gym-unit-kg' });
  await unitShown('kg');
  await app.stop();
  app = await App.start(profile);
  await unitShown('kg');
  assert.match(await logSet('Żuraw'), /\[\[Żuraw\]\] 60 kg 3×8/);
  assert.match(
    await app.read(await app.journalFile()),
    /\[\[Przysiad\]\] 60 lb 3×8/,
    'the set written in lb stays as written',
  );
});
