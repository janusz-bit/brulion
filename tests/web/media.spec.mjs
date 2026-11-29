// Audio in the web build, in Chromium and Firefox (docs/UI.md "Audio and video" → In the browser):
// the app's own players over the page's media element (mediaengine_wasm.cpp, platform's
// wasm/wasmmedia.h). With `?selftest=media` (src/app/diag/webselftest.h MediaSelfTest) the app writes
// a second of a tone as a WAV file, probes its length in a hidden element and plays it muted to its
// end; the report is window.brulionMediaSelfTest. The recorder (MediaRecorder over getUserMedia):
// the page offers a recording type the app picks (htmlmedia.h recordingTypeOf()).
import { expect, test } from './lib/fixtures.mjs';
import { openApp, requireWebGl2, waitGlobal } from './lib/brulion.mjs';

test.describe('Dźwięk w przeglądarce', () => {
  test('sekunda tonu: długość odczytana, odegrana do końca', async ({ page, servers, browserName }) => {
    const { page: site } = servers;
    await requireWebGl2(page, site.origin, browserName);
    await openApp(page, site.origin, { selftest: 'media' });
    const report = await waitGlobal(page, 'brulionMediaSelfTest', '(v) => !!v.played', 60_000);
    expect(report.probed.error, 'what the probe said').toBe('');
    expect(report.probed.ok).toBe(true);
    expect(Math.abs(report.probed.durationMs - 1000)).toBeLessThanOrEqual(50);
    expect(report.probed.hasVideo).toBe(false);
    expect(report.played.error, 'what the player said').toBe('');
    expect(report.played.ended).toBe(true);
    expect(Math.abs(report.played.durationMs - 1000)).toBeLessThanOrEqual(50);
    expect(report.played.reachedMs).toBeGreaterThan(500);
    expect(report.ok).toBe(true);
    // (No element left over the canvas: the engine's video element is hidden without a surface.)
    const shown = await page.evaluate(() => [...document.querySelectorAll('body > video, body > audio')]
      .filter((el) => el.style.display !== 'none').length);
    expect(shown).toBe(0);
  });

  test('nagrywanie: przeglądarka przyjmuje jeden z typów aplikacji', async ({ page, servers, browserName }) => {
    const { page: site } = servers;
    await requireWebGl2(page, site.origin, browserName);
    await openApp(page, site.origin, {});
    // (The same order as recordingTypeOf(): MP4, WebM with Opus, Ogg with Opus.)
    const taken = await page.evaluate(() => ['audio/mp4', 'audio/webm;codecs=opus', 'audio/ogg;codecs=opus']
      .filter((mime) => typeof MediaRecorder !== 'undefined' && MediaRecorder.isTypeSupported(mime)));
    expect(taken.length, 'a type of the app MediaRecorder takes').toBeGreaterThan(0);
  });
});
