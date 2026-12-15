// Exercise photos and videos in the Gym view (docs/guide "Gym" → "Exercise photos and videos"): an
// exercise note's `video::` / `media::` and embedded pictures show behind the workout row's photo
// button and in the catalog's details beside the catalog's start and end frames; a file the note
// names but the notebook lacks is listed as missing, and targets outside the notebook or with
// another scheme never show.
import assert from 'node:assert/strict';
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const OFFLINE_ENV = {
  HTTPS_PROXY: 'http://127.0.0.1:1',
  https_proxy: 'http://127.0.0.1:1',
  HTTP_PROXY: 'http://127.0.0.1:1',
  http_proxy: 'http://127.0.0.1:1',
  ALL_PROXY: 'http://127.0.0.1:1',
  all_proxy: 'http://127.0.0.1:1',
  NO_PROXY: '',
  no_proxy: '',
};

const session = useApp({ after, afterEach }, { setup: true, env: OFFLINE_ENV });

const PINNED_BASE =
  'https://raw.githubusercontent.com/yuhonas/free-exercise-db/f00c92c7dcf1216a928a52c3706c7ce8e2f71ed5/exercises/';

function sha256Hex(text) {
  return crypto.createHash('sha256').update(text).digest('hex');
}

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

// A 1×1 PNG.
const PNG = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
  'base64',
);

const NOTE = [
  'katalog:: back-squat',
  'video:: [[przysiad-bok.mp4]]',
  'media:: ../poza-notatnikiem.mp4, javascript:alert(1), brak-pliku.webm',
  '',
  '- Technika: plecy proste, kolana na zewnątrz — ąćęłńóśźż ![[przysiad-technika.png]]',
  '',
].join('\n');

async function seesNoCrash(app) {
  const toasts = (await app.state()).lastToasts ?? [];
  assert.ok(
    !toasts.some((t) => /przestał działać|stopped working/i.test(t.text)),
    `the view did not crash: ${JSON.stringify(toasts)}`,
  );
}

test("an exercise note's photos and videos show in the workout and the catalog", async () => {
  const app = await session.app();
  const today = await app.today();
  const vault = await app.vault();
  fs.mkdirSync(path.join(vault, 'assets'), { recursive: true });
  fs.writeFileSync(path.join(vault, 'assets', 'przysiad-technika.png'), PNG);
  fs.writeFileSync(path.join(vault, 'assets', 'przysiad-bok.mp4'), Buffer.from('not a real video'));
  await app.writeNote('Przysiad.md', NOTE);
  await app.writeNote(
    `journals/${today}.md`,
    '- Trening A #trening\n  - [ ] [[Przysiad]] 100 kg 3×5\n  - [ ] [[Rzut beretem]] 3×5\n',
  );

  await app.control.call('navigate', { route: 'gym' });
  await app.waitFor({ objectName: 'gym-view' }, 20_000);
  const id = `journals/${today}.md#L1`;
  const toggle = `gym-exercise-media-toggle-${id}`;
  await app.waitFor({ objectName: toggle }, 20_000);
  // An exercise with no photos and no note has no button.
  assert.equal(await app.exists({ objectName: `gym-exercise-media-toggle-journals/${today}.md#L2` }), false);

  await app.click({ objectName: toggle });
  const gallery = `gym-exercise-media-${id}-gallery`;
  await app.waitFor({ objectName: gallery });
  const within = await app.handleOf(gallery);
  assert.ok(await app.exists({ objectName: `${gallery}-video-0`, within }), 'the note video');
  assert.ok(await app.exists({ objectName: `${gallery}-image-2`, within }), 'the note photo');
  assert.ok(await app.exists({ text: 'Brak pliku: brak-pliku.webm', within }));
  assert.equal(await app.exists({ text: 'poza-notatnikiem', within }), false);
  assert.equal(await app.exists({ text: 'javascript', within }), false);
  // On a fresh profile (webPicturesShown defaults to false), remote catalog frames wait behind
  // explicit consent while notebook media shows immediately.
  assert.ok(await app.exists({ objectName: `${gallery}-web-off`, within }), 'web pictures consent gate');
  assert.equal(await app.exists({ objectName: `${gallery}-frames`, within }), false);
  await app.click({ objectName: `${gallery}-web-load` });
  await app.waitFor({ objectName: `${gallery}-frames` });
  await until(
    async () =>
      (await app.exists({ objectName: `${gallery}-frame-img`, within })) ||
      (await app.exists({ objectName: `${gallery}-fallback`, within })),
    'the start frame or its fallback',
  );
  await seesNoCrash(app);

  // The note photo opens in the lightbox; Esc closes it.
  await app.click({ objectName: `${gallery}-image-2` });
  await app.waitFor({ objectName: `${gallery}-lightbox` });
  await app.key('Escape');
  await app.waitFor({ objectName: `${gallery}-lightbox`, gone: true });

  // The same in the catalog's details of the exercise the note names (`katalog::`).
  await app.click({ objectName: 'gym-tab-catalog' });
  await app.waitFor({ objectName: 'gym-catalog' });
  await app.click({ objectName: 'gym-catalog-search' });
  await app.type('przysiad ze sztangą');
  await app.waitFor({ objectName: 'gym-catalog-row-btn-back-squat' }, 20_000);
  await app.click({ objectName: 'gym-catalog-row-btn-back-squat' });
  await app.waitFor({ objectName: 'gym-catalog-media-back-squat' });
  const detail = await app.handleOf('gym-catalog-media-back-squat');
  assert.ok(
    await app.exists({ objectName: 'gym-catalog-media-back-squat-web-off', within: detail }),
    'catalog web pictures wait for consent on a fresh profile',
  );
  assert.equal(
    await app.exists({ objectName: 'gym-catalog-media-back-squat-frames', within: detail }),
    false,
  );
  await app.click({ objectName: 'gym-catalog-media-back-squat-web-load' });
  await app.waitFor({ objectName: 'gym-catalog-media-back-squat-frames' });
  assert.ok(await app.exists({ objectName: 'gym-catalog-media-back-squat-video-0', within: detail }));
  if (await app.exists({ objectName: 'gym-catalog-media-back-squat-frame-1', within: detail })) {
    await app.click({ objectName: 'gym-catalog-media-back-squat-frame-1' });
    // If the second frame also fails (offline / no WebView TLS), allFramesFailed hides the
    // frame bar and leaves the fallback tile cleanly.
    if (await app.exists({ objectName: 'gym-catalog-media-back-squat-animate', within: detail })) {
      await app.click({ objectName: 'gym-catalog-media-back-squat-animate' });
      if (await app.exists({ objectName: 'gym-catalog-media-back-squat-animate', within: detail })) {
        await app.click({ objectName: 'gym-catalog-media-back-squat-animate' });
      }
    } else {
      assert.ok(
        await app.exists({ objectName: 'gym-catalog-media-back-squat-fallback', within: detail }),
        'when all frames fail, the unavailable tile stays shown',
      );
    }
  }
  await seesNoCrash(app);
  // Nothing of it was written into the notes.
  assert.equal(await app.read('Przysiad.md'), NOTE);
});

test('cached exercise photos render offline from device state, ignore corrupt files, and clear from Settings', async () => {
  await session.app();
  const cacheDir = path.join(appDataDir(session.profile()), 'vaults', 'gym-photos');
  fs.mkdirSync(cacheDir, { recursive: true });

  const squat0 = `${PINNED_BASE}Barbell_Squat/0.jpg`;
  const squat1 = `${PINNED_BASE}Barbell_Squat/1.jpg`;
  const bench0 = `${PINNED_BASE}Barbell_Bench_Press_-_Medium_Grip/0.jpg`;

  // Two valid cached frames for back-squat and one corrupt file for bench-press.
  fs.writeFileSync(path.join(cacheDir, `${sha256Hex(squat0)}.png`), PNG);
  fs.writeFileSync(path.join(cacheDir, `${sha256Hex(squat1)}.png`), PNG);
  const corruptBenchFile = path.join(cacheDir, `${sha256Hex(bench0)}.jpg`);
  fs.writeFileSync(corruptBenchFile, Buffer.from('not a valid image'));

  // Restart cleanly so the new WebView session starts fresh with the pre-populated cache.
  const app = await session.restart();
  const vault = await app.vault();

  // Cached exercise photos never live inside the notebook.
  assert.equal(fs.existsSync(path.join(vault, '.brulion', 'state', 'gym-photos')), false);
  assert.equal(fs.existsSync(path.join(vault, 'assets', 'gym-photos')), false);

  // Offline: back-squat frames load from the device-state cache via the asset protocol.
  await app.control.call('navigate', { route: 'gym' });
  await app.waitFor({ objectName: 'gym-view' }, 20_000);
  await app.click({ objectName: 'gym-tab-catalog' });
  await app.waitFor({ objectName: 'gym-catalog' });
  await app.click({ objectName: 'gym-catalog-search' });
  await app.type('przysiad ze sztangą');
  await app.waitFor({ objectName: 'gym-catalog-row-btn-back-squat' }, 20_000);
  await app.click({ objectName: 'gym-catalog-row-btn-back-squat' });
  await app.waitFor({ objectName: 'gym-catalog-media-back-squat' });
  await app.click({ objectName: 'gym-catalog-media-back-squat-web-load' });
  await app.waitFor({ objectName: 'gym-catalog-media-back-squat-frames' });
  const detail = await app.handleOf('gym-catalog-media-back-squat');
  await app.waitFor({ objectName: 'gym-catalog-media-back-squat-frame-img' }, 20_000);
  assert.equal(
    await app.exists({ objectName: 'gym-catalog-media-back-squat-fallback', within: detail }),
    false,
    'cached start frame renders offline without falling back',
  );
  // Switch to the second cached frame and verify it also renders offline.
  await app.click({ objectName: 'gym-catalog-media-back-squat-frame-1' });
  await app.waitFor({ objectName: 'gym-catalog-media-back-squat-frame-img' }, 20_000);
  assert.equal(
    await app.exists({ objectName: 'gym-catalog-media-back-squat-fallback', within: detail }),
    false,
    'cached end frame renders offline without falling back',
  );

  // Lightbox renders the cached photo cleanly too.
  await app.click({ objectName: 'gym-catalog-media-back-squat-frame-open' });
  await app.waitFor({ objectName: 'gym-catalog-media-back-squat-lightbox-img' }, 20_000);
  await app.key('Escape');
  await app.waitFor({ objectName: 'gym-catalog-media-back-squat-lightbox', gone: true });

  // Corrupt cached file is ignored and removed; offline it shows the unavailable tile cleanly.
  await app.click({ objectName: 'gym-catalog-search' });
  await app.key('Control+a');
  await app.type('wyciskanie sztangi leżąc');
  await app.waitFor({ objectName: 'gym-catalog-row-btn-bench-press' }, 20_000);
  await app.click({ objectName: 'gym-catalog-row-btn-bench-press' });
  await app.waitFor({ objectName: 'gym-catalog-media-bench-press' });
  await app.click({ objectName: 'gym-catalog-media-bench-press-web-load' });
  await app.waitFor({ objectName: 'gym-catalog-media-bench-press-fallback' }, 20_000);
  assert.equal(fs.existsSync(corruptBenchFile), false, 'corrupt cached photo was removed');

  // Settings → Editor shows the cached photo count and clears the device-state cache.
  await app.control.call('navigate', { route: 'settings' });
  await app.waitFor({ objectName: 'settings-nav-editor' }, 20_000);
  await app.click({ objectName: 'settings-nav-editor' });
  await app.waitFor({ objectName: 'settings-gym-photo-cache-status' }, 20_000);
  await until(async () => {
    const [item] = await app.find({ objectName: 'settings-gym-photo-cache-status' });
    return item && /\b2\b/.test(item.text) ? item : null;
  }, 'Settings reports 2 cached exercise photos');
  await app.click({ objectName: 'settings-gym-photo-cache-clear' });
  await until(async () => {
    const [btn] = await app.find({ objectName: 'settings-gym-photo-cache-clear' });
    return btn && btn.enabled === false ? btn : null;
  }, 'Clear button disables once cache is empty');
  const remaining = fs.existsSync(cacheDir) ? fs.readdirSync(cacheDir) : [];
  assert.deepEqual(remaining, [], 'all cached photo files removed from device state');

  // Back in Gym while still offline: back-squat now shows the unavailable tile because cache is empty.
  await app.control.call('navigate', { route: 'gym' });
  await app.waitFor({ objectName: 'gym-view' }, 20_000);
  await app.click({ objectName: 'gym-tab-catalog' });
  await app.waitFor({ objectName: 'gym-catalog' });
  await app.click({ objectName: 'gym-catalog-search' });
  await app.key('Control+a');
  await app.type('przysiad ze sztangą');
  await app.waitFor({ objectName: 'gym-catalog-row-btn-back-squat' }, 20_000);
  await app.click({ objectName: 'gym-catalog-row-btn-back-squat' });
  await app.waitFor({ objectName: 'gym-catalog-media-back-squat' });
  await app.click({ objectName: 'gym-catalog-media-back-squat-web-load' });
  await app.waitFor({ objectName: 'gym-catalog-media-back-squat-fallback' }, 20_000);
  await seesNoCrash(app);
});
