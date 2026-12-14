// Exercise photos and videos in the Gym view (docs/guide "Gym" → "Exercise photos and videos"): an
// exercise note's `video::` / `media::` and embedded pictures show behind the workout row's photo
// button and in the catalog's details beside the catalog's start and end frames; a file the note
// names but the notebook lacks is listed as missing, and targets outside the notebook or with
// another scheme never show.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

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
  await app.click({ objectName: `${gallery}-web-load`, within });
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
  await app.click({ objectName: 'gym-catalog-media-back-squat-web-load', within: detail });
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
