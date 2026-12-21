// A note's embedded recordings in the real window (docs/TAURI.md "Embedded audio and video on
// Linux"): `![[klip.webm]]` and `![[klip.mp4]]` are read through the asset protocol, play when
// asked to, and never take the page's process down — neither when they play nor when the
// WebView has nothing to play them with. On Linux the WebView (WebKitGTK) plays through
// GStreamer, and without GStreamer's plugins the first player that loaded a file used to end the
// page's process: the tile now asks first and says "this file cannot be played".
//
// The clips (fixtures/, 4 and 6 kB): one second of a test pattern with a tone — a picture, so the
// `.webm` stays the video its name says it is (one without a picture becomes a sound once it is
// read). No sound card is needed: GStreamer plays into nothing where there is none. Made with:
//   ffmpeg -f lavfi -i testsrc2=size=64x64:rate=5 -f lavfi -i sine=frequency=440:sample_rate=48000 \
//     -t 1 -pix_fmt yuv420p -c:v libvpx-vp9 -b:v 0 -crf 50 -c:a libopus -b:a 12k -ac 1 clip.webm
//   ffmpeg -f lavfi -i testsrc2=size=64x64:rate=5 -f lavfi -i sine=frequency=440:sample_rate=48000 \
//     -t 1 -pix_fmt yuv420p -c:v libx264 -profile:v baseline -crf 40 -c:a aac -b:a 16k -ac 1 \
//     -movflags +faststart clip.mp4
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { App, Profile, sleep, until } from './lib/app.mjs';

const linux = process.platform === 'linux';
const fixtures = path.join(import.meta.dirname, 'fixtures');

// (Both embed as a video: `embeddedMediaKind` in web/src/shell/MediaEmbedTiles.tsx.)
const CLIPS = [
  { file: 'klip-żółw.webm', fixture: 'clip.webm', kind: 'video' },
  { file: 'klip-łąka.mp4', fixture: 'clip.mp4', kind: 'video' },
];
// The timestamp after an embed is its play button: it seeks the recording before it and plays.
// (The files' full paths in the notebook: a file another program has just put there is not in
// the app's list of attachments yet, by which a bare name is looked up.)
const NOTE = CLIPS.map(({ file }) => `- Nagranie ${file}: ![[assets/${file}]] [00:00]\n`).join('');

/**
 * Runs `body` with an app of its own (`env` on top of the profile's environment). One app at a
 * time: the two tests need different environments. A failed body leaves the window's picture and
 * the app's output in `BRULION_E2E_ARTIFACTS`.
 */
async function withApp(name, env, body) {
  const profile = new Profile({ env });
  let app;
  let firstErr = null;
  try {
    app = await App.start(profile);
    await app.finishSetup();
    await body(app);
  } catch (err) {
    firstErr = err;
    const folder = process.env.BRULION_E2E_ARTIFACTS;
    if (folder && app) {
      fs.mkdirSync(folder, { recursive: true });
      fs.writeFileSync(path.join(folder, `video-embed-${name}.log`), app.log());
      try {
        await app.screenshot(path.join(path.resolve(folder), `video-embed-${name}.png`));
      } catch {
        // The app is gone or stuck: its output is what there is.
      }
    }
  } finally {
    try {
      await app?.stop();
    } catch (stopErr) {
      if (!firstErr) {
        firstErr = stopErr;
      }
    } finally {
      profile.remove();
    }
  }
  if (firstErr) {
    throw firstErr;
  }
}

/** Puts the clips and the note that embeds them into the notebook and opens the note. */
async function openNote(app) {
  const vault = await app.vault();
  fs.mkdirSync(path.join(vault, 'assets'), { recursive: true });
  for (const { file, fixture } of CLIPS) {
    fs.copyFileSync(path.join(fixtures, fixture), path.join(vault, 'assets', file));
  }
  await app.writeNote('Nagrania.md', NOTE);
  await app.control.call('open', { ref: 'Nagrania' });
  await until(async () => (await tiles(app)).length === CLIPS.length, 'both recordings have their tile', 30_000);
}

/** The recordings' tiles in the note's order: `{ handle, kind, state }`. */
async function tiles(app) {
  const found = [];
  // (Each block counts its embeds from 0.)
  for (const { handle } of await app.find({ objectName: 'media-embed-0' })) {
    const { root } = await app.control.call('inspect', { handle, depth: 0, properties: true });
    const attributes = root.properties.attributes;
    found.push({ handle, kind: attributes['data-kind'], state: attributes['data-state'] });
  }
  return found;
}

/** Waits until every tile's state is one of `states`; the states. */
function settled(app, states, what, ms = 30_000) {
  return until(
    async () => {
      const now = (await tiles(app)).map((tile) => tile.state);
      return now.length === CLIPS.length && now.every((state) => states.includes(state)) ? now : null;
    },
    what,
    ms,
  );
}

async function seesNoCrash(app) {
  // (A page whose process ended answers nothing: `state` then has no `window`.)
  const state = await app.state();
  assert.ok(state.window, 'the page answers');
  const toasts = state.lastToasts ?? [];
  assert.ok(
    !toasts.some((toast) => /przestał działać|stopped working/i.test(toast.text)),
    `no "the view stopped working" toast: ${JSON.stringify(toasts)}`,
  );
  assert.doesNotMatch(app.log(), /the page's process ended/, "the page's process was not started again");
  assert.equal(state.currentRoute?.path, 'Nagrania.md', 'the note is still the one shown');
}

test('embedded WebM and MP4 recordings load and play without ending the page', async () => {
  await withApp('plays', {}, async (app) => {
    await openNote(app);
    const shown = await tiles(app);
    assert.deepEqual(
      shown.map((tile) => tile.kind),
      CLIPS.map((clip) => clip.kind),
    );
    // Every system's WebView has something to play with: each tile got its player.
    assert.ok(
      shown.every((tile) => tile.state !== 'unsupported'),
      `the WebView plays media: ${JSON.stringify(shown)}`,
    );

    // Each file is read (its length is known) — on Linux, where the dev shell and CI install
    // GStreamer's plugins for both formats. Another system's WebView may refuse a format, or
    // play only what a person started: there the page only has to stay up.
    const elsewhere = (err) => {
      if (linux) {
        throw err;
      }
      return null;
    };
    const loaded =
      (await settled(app, linux ? ['ready'] : ['ready', 'error'], 'the recordings are read').catch(elsewhere)) ?? [];
    await seesNoCrash(app);
    // A `.webm` whose player found a picture in it is still a video: only one without a picture
    // becomes a sound.
    if (loaded.every((state) => state === 'ready')) {
      assert.deepEqual(
        (await tiles(app)).map((tile) => tile.kind),
        CLIPS.map((clip) => clip.kind),
        'both recordings are still videos once read',
      );
    }

    // Play: each recording's timestamp, one after the other.
    const pills = await app.find({ objectName: 'media-timestamp-inline-0' });
    assert.equal(pills.length, CLIPS.length, 'a timestamp after each recording');
    for (const [index, pill] of pills.entries()) {
      if (loaded[index] !== 'ready') {
        continue;
      }
      await app.click({ handle: pill.handle });
      // One second long: it plays, then it is over.
      await until(
        async () => {
          const { state } = (await tiles(app))[index];
          return ['playing', 'ended'].includes(state) ? state : null;
        },
        `${CLIPS[index].file} plays`,
        linux ? 30_000 : 10_000,
      ).catch(elsewhere);
    }
    if (linux) {
      await settled(app, ['ended'], 'both recordings played to their end');
    }
    // (A page that ends does so at once; a moment more for one that ends late.)
    await sleep(1_000);
    await seesNoCrash(app);
  });
});

test(
  'without GStreamer plugins the recordings say they cannot be played, and the page stays',
  { skip: !linux && 'only WebKitGTK plays through GStreamer' },
  async (t) => {
    // GStreamer looks for plugins here only: an empty folder is a system without any.
    const nothing = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-gst-'));
    const env = {
      GST_PLUGIN_SYSTEM_PATH_1_0: nothing,
      GST_PLUGIN_SYSTEM_PATH: nothing,
      GST_PLUGIN_PATH_1_0: '',
      GST_PLUGIN_PATH: '',
    };
    try {
      await withApp('no-plugins', env, async (app) => {
        await openNote(app);
        const states = await settled(app, ['unsupported', 'ready'], 'no recording gets a player');
        if (states.includes('ready') && !process.env.CI) {
          // A launcher that lists plugin folders itself (the Nix package's wrapper) puts them
          // before the empty one: there is no taking its plugins away from outside.
          t.skip('this build brings its own GStreamer plugin path');
          return;
        }
        assert.deepEqual(states, ['unsupported', 'unsupported']);
        assert.equal((await app.find({ objectName: 'media-embed-error-0' })).length, CLIPS.length);
        assert.ok(await app.exists({ text: 'Nie można odtworzyć tego pliku.' }), 'the tiles say so');
        // Play does nothing where there is no player.
        for (const pill of await app.find({ objectName: 'media-timestamp-inline-0' })) {
          await app.click({ handle: pill.handle });
        }
        await sleep(2_000);
        await settled(app, ['unsupported'], 'still no player');
        await seesNoCrash(app);
      });
    } finally {
      fs.rmSync(nothing, { recursive: true, force: true });
    }
  },
);
