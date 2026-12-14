// A cold start with a notebook already full of notes: the notebook is opened beside the window
// (not before it), the start logs how long each part took, and Search finds text in any note at
// once although the full-text index is no longer built before the app shows (docs/PERFORMANCE.md
// "Cold start").
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const NOTES = 120;

test('a cold start logs its setup phases and when the first bootstrap was answered', async () => {
  const first = await session.app();
  const vault = await first.vault();
  fs.mkdirSync(path.join(vault, 'Archiwum'), { recursive: true });
  for (let i = 0; i < NOTES; i += 1) {
    fs.writeFileSync(
      path.join(vault, 'Archiwum', `Notatka ${i} zażółć.md`),
      `- Wpis numer ${i} o gęślej jaźni\n- słowo-klucz-${i}-kaczeńce\n`,
    );
  }

  const app = await session.restart();
  const log = await until(async () => {
    const out = app.log();
    return out.includes('startup: first app.bootstrap answered') && out.includes('startup: setup:')
      ? out
      : null;
  }, 'the startup lines in the output', 60_000);

  const setup = /startup: setup: (.*); total ([\d.]+) ms \(began ([\d.]+) ms after start\)/.exec(log);
  assert.ok(setup, log);
  const phases = setup[1].split(', ').map((part) => part.replace(/ [\d.]+ ms$/, ''));
  assert.deepEqual(phases, [
    'config',
    'runtimes',
    'backend',
    'reminders',
    'services',
    'queued-commands',
    'after-ready',
  ]);
  assert.match(
    log,
    /startup: first app.bootstrap answered [\d.]+ ms after start \(waited for setup [\d.]+ ms, dispatch [\d.]+ ms\)/,
  );
  const state = await app.state();
  assert.equal(state.ready, true);
  assert.equal(path.resolve(await app.vault()), path.resolve(vault), 'the same notebook reopens');
});

test('Search right after a cold start finds text in any note of the notebook', async () => {
  const app = await session.app();
  await app.control.call('navigate', { route: 'search' });
  await app.waitFor({ route: 'search' });
  await until(async () => (await app.state()).focusedItem, 'the search field has the keys');
  await app.type('słowo-klucz-97-kaczeńce');
  const hit = await until(async () => {
    const found = await app.find({
      text: 'słowo-klucz-97-kaczeńce',
      within: await app.handleOf('search-view'),
      type: 'button',
    });
    return found[0];
  }, 'the note is a result', 20_000);
  assert.match(hit.text, /^Notatka 97 zażółć /);
});
