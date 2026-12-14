// The notebook's index cache in the real app (docs/TAURI.md "The index cache"): a start that had
// to parse the notes writes `index-cache.bin` a few seconds later, from a thread of its own, into
// the notebook's device state folder — `<app data>/vaults/<id>`, the folder `brulion-cli` uses
// too (docs/TAURI.md "Device state"), not the notebook; the next start takes every note and the
// full-text index from it; after that only the notes another program changed meanwhile are
// parsed — and Search answers the same.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

// The cache is kept for notebooks of 200 notes or more.
const NOTES = 220;
const folder = 'Archiwum';
const noteFile = (vault, i) => path.join(vault, folder, `Notatka ${i} zażółć.md`);

/**
 * The app's data folder as the app and `brulion-cli` both compute it
 * (`brulion_ipc::profile::app_data_dir`): each notebook's device state is in its `vaults/<id>`.
 */
function appDataDir(profile) {
  const env = profile.environment();
  const base =
    env.XDG_DATA_HOME ||
    (process.platform === 'win32'
      ? env.LOCALAPPDATA || env.APPDATA
      : process.platform === 'darwin'
        ? path.join(env.HOME, 'Library', 'Application Support')
        : path.join(env.HOME, '.local', 'share'));
  return path.join(base, 'Brulion', 'Brulion');
}

/** Every index cache file of the profile: one per notebook that has one. */
function cacheFiles(profile) {
  const vaults = path.join(appDataDir(profile), 'vaults');
  if (!fs.existsSync(vaults)) {
    return [];
  }
  return fs
    .readdirSync(vaults)
    .map((id) => path.join(vaults, id, 'index-cache.bin'))
    .filter((file) => fs.existsSync(file));
}

/** The start's line about the index: how many notes came from the cache, how many were parsed. */
async function indexLine(app) {
  const log = await until(async () => {
    const out = app.log();
    return out.includes('startup: index: ') && out.includes('startup: first app.bootstrap answered')
      ? out
      : null;
  }, 'the startup lines in the output', 60_000);
  const line =
    /startup: index: (\d+) notes, (\d+) from the index cache, (\d+) parsed \(cache ([^;]+); full-text index ([^)]+)\)/.exec(
      log,
    );
  assert.ok(line, log);
  return {
    notes: Number(line[1]),
    fromCache: Number(line[2]),
    parsed: Number(line[3]),
    cache: line[4],
    fullText: line[5],
  };
}

/** The titles of the notes Search lists for `query`. */
async function searchFinds(app, query, title) {
  await app.control.call('navigate', { route: 'search' });
  await app.waitFor({ route: 'search' });
  await until(async () => (await app.state()).focusedItem, 'the search field has the keys');
  await app.type(query);
  const hit = await until(async () => {
    const found = await app.find({ text: query, within: await app.handleOf('search-view'), type: 'button' });
    return found[0];
  }, `"${query}" is found`, 20_000);
  assert.match(hit.text, title);
}

let notes = 0;

test('a start that parsed the notes writes the index cache a few seconds later', async () => {
  const first = await session.app();
  const vault = await first.vault();
  // Written while the app is closed: the next start meets them without a cache.
  await first.stop();
  fs.mkdirSync(path.join(vault, folder), { recursive: true });
  for (let i = 0; i < NOTES; i += 1) {
    fs.writeFileSync(
      noteFile(vault, i),
      `- TODO Wpis numer ${i} o gęślej jaźni #pilne\n- słowo-klucz-${i}-kaczeńce [[Notatka ${(i + 1) % NOTES} zażółć]]\n`,
    );
  }
  for (const file of cacheFiles(first.profile)) {
    fs.rmSync(file, { force: true });
  }

  const app = await session.restart();
  const index = await indexLine(app);
  assert.ok(index.notes >= NOTES, JSON.stringify(index));
  assert.deepEqual(
    { fromCache: index.fromCache, parsed: index.parsed, cache: index.cache },
    { fromCache: 0, parsed: index.notes, cache: 'absent' },
  );
  notes = index.notes;

  // Nobody asked for it: the keeper thread writes the file once the app has settled.
  await until(
    async () => (app.log().includes('startup: index cache saved: ') ? true : null),
    'the cache is written',
    60_000,
  );
  const caches = cacheFiles(app.profile);
  assert.equal(caches.length, 1, JSON.stringify(caches));
  assert.ok(fs.statSync(caches[0]).size > 0);
  // The device's state is not among the notes.
  assert.equal(fs.existsSync(path.join(vault, '.brulion', 'state', 'index-cache.bin')), false);
  // The app goes on as before: the notebook was not loaded again because of that file.
  assert.equal((await app.state()).ready, true);
});

test('the next start takes every note and the full-text index from the cache', async () => {
  const app = await session.restart();
  const index = await indexLine(app);
  assert.deepEqual(index, {
    notes,
    fromCache: notes,
    parsed: 0,
    cache: 'used',
    fullText: 'from the cache',
  });
  await searchFinds(app, 'słowo-klucz-137-kaczeńce', /^Notatka 137 zażółć /);
});

test('after changes by another program only the changed notes are parsed', async () => {
  const running = await session.app();
  const vault = await running.vault();
  await running.stop();
  fs.writeFileSync(noteFile(vault, 5), '- Zmieniona poza aplikacją: wspólny-znak-zmiany w piątej\n');
  fs.writeFileSync(noteFile(vault, NOTES), '- Zupełnie nowa: wspólny-znak-zmiany w nowej\n');
  fs.rmSync(noteFile(vault, 9));

  const app = await session.restart();
  const index = await indexLine(app);
  // One note more, one less; the changed and the new one are parsed, the rest comes from the
  // cache — the deleted note's record is simply not asked for.
  assert.deepEqual(
    { notes: index.notes, fromCache: index.fromCache, parsed: index.parsed, cache: index.cache },
    { notes, fromCache: notes - 2, parsed: 2, cache: 'used' },
  );

  // Search knows both notes' new text (their full-text documents were built, the others taken
  // from the cache).
  await app.control.call('navigate', { route: 'search' });
  await app.waitFor({ route: 'search' });
  await until(async () => (await app.state()).focusedItem, 'the search field has the keys');
  await app.type('wspólny-znak-zmiany');
  const titles = await until(async () => {
    const found = await app.find({
      text: 'wspólny-znak-zmiany',
      within: await app.handleOf('search-view'),
      type: 'button',
    });
    return found.length >= 2 ? found.map((item) => item.text) : null;
  }, 'both notes are results', 20_000);
  assert.ok(titles.some((text) => /^Notatka 5 zażółć /.test(text)), JSON.stringify(titles));
  assert.ok(
    titles.some((text) => new RegExp(`^Notatka ${NOTES} zażółć `).test(text)),
    JSON.stringify(titles),
  );
});
