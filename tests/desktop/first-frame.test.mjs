// Desktop first-frame regression test: verifies the main window never maps with an
// unpainted (blank white / default WebView) or wrong-theme frame on startup in either
// dark (Nocny 2) or light (Papier 2) theme.
//
// On Linux/Xvfb this attaches directly to the X11 server before spawning Brulion, listens
// for the top-level MapNotify event, and captures the on-screen pixels immediately on map
// (and shortly after) via X11 GetImage — catching flashes that happen long before remote
// control IPC answers. On macOS and Windows it verifies clean visible startup in both themes.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, test } from 'node:test';
import { App, Profile, appBinary, endProcess, sleep, until, usesPort } from './lib/app.mjs';
import { Control } from './lib/control.mjs';
import { X11Client, analyzeRgbaFrame, encodePng } from './lib/x11.mjs';

const isLinuxX11 = process.platform === 'linux' && Boolean(process.env.DISPLAY);

// Nocny 2 dark surfaces (tokens.css / palette.rs):
// bg (#000000), bg-rail (#08080a), bg-pane (#0e0e11), bg-sunken (#141417), bg-elevated (#1c1c20)
const DARK_SURFACES = [
  [0x00, 0x00, 0x00],
  [0x08, 0x08, 0x0a],
  [0x0e, 0x0e, 0x11],
  [0x14, 0x14, 0x17],
  [0x1c, 0x1c, 0x20],
];

// Papier 2 light surfaces (tokens.css / palette.rs):
// bg (#fbfcfd), bg-rail (#e9ecf0), bg-pane / bg-sunken (#f0f2f5), bg-elevated (#ffffff)
const LIGHT_SURFACES = [
  [0xfb, 0xfc, 0xfd],
  [0xe9, 0xec, 0xf0],
  [0xf0, 0xf2, 0xf5],
  [0xff, 0xff, 0xff],
];

function savePngIfRequested(tag, width, height, rgba) {
  const dir = process.env.BRULION_FIRST_FRAME_SAVE_DIR;
  if (!dir) return null;
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, `${tag}.png`);
  fs.writeFileSync(file, encodePng(width, height, rgba));
  return file;
}

function saveFailureArtifact(tag, width, height, rgba) {
  const dir = process.env.BRULION_E2E_ARTIFACTS;
  if (!dir) return;
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, `first-frame-${tag}.png`), encodePng(width, height, rgba));
}

/**
 * Spawns Brulion while watching X11 for the top-level window's MapNotify, captures pixels
 * at map time (t=0 ms, +25 ms, +80 ms), then connects to remote control and returns both
 * the captured early frames and the connected App instance.
 */
async function launchAndCaptureFirstFrames(profile, themeLabel) {
  if (process.platform === 'linux' && process.env.BRULION_E2E_DISPLAY !== process.env.DISPLAY) {
    throw new Error('Run these tests through scripts/desktop-test.sh (a display of their own)');
  }
  const binary = appBinary();
  if (!fs.existsSync(binary)) {
    throw new Error(`No app at ${binary} (build it, or set BRULION_APP)`);
  }

  let x11 = null;
  let mapPromise = null;
  if (isLinuxX11) {
    x11 = await X11Client.connect(process.env.DISPLAY);
    try {
      const ptr = await x11.queryPointer();
      assert.ok(
        ptr.rootX >= 1200 || ptr.rootY >= 800,
        `Expected Xvfb pointer parked outside the 1200x800 window, got (${ptr.rootX}, ${ptr.rootY})`,
      );
      await x11.watchSubstructure();
      mapPromise = x11.waitForMappedWindow({ minWidth: 360, minHeight: 480, timeoutMs: 30_000 });
    } catch (err) {
      x11.close();
      throw err;
    }
  }

  const output = [];
  const child = spawn(binary, ['--remote-control'], {
    env: profile.environment(),
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  const endWithTests = () => child.kill();
  process.once('exit', endWithTests);
  child.once('exit', () => process.removeListener('exit', endWithTests));
  child.stdout.on('data', (chunk) => output.push(chunk.toString()));
  child.stderr.on('data', (chunk) => output.push(chunk.toString()));
  let control = null;
  let exited = null;
  child.once('exit', (code, signal) => {
    exited = { code, signal };
  });

  const frames = [];
  try {
    if (x11 && mapPromise) {
      // Sample Xvfb's untouched root framebuffer before the window maps so we can tell
      // when GTK's first Expose draw actually lands on screen (MapNotify fires before Expose).
      const preMapSample = await x11.captureRootRect(0, 0, Math.min(64, x11.width), Math.min(64, x11.height));
      const rootPixel = [preMapSample.rgba[0], preMapSample.rgba[1], preMapSample.rgba[2]];

      const mapped = await mapPromise;
      const mapStart = Date.now();
      let firstShot = null;
      let firstOffsetMs = 0;
      for (let attempt = 0; attempt < 12; attempt += 1) {
        const shot = await x11.captureRootRect(mapped.x, mapped.y, mapped.width, mapped.height);
        const stats = analyzeRgbaFrame(shot.width, shot.height, shot.rgba);
        const unchangedRoot =
          stats.uniqueColors === 1 &&
          stats.dominantRgb[0] === rootPixel[0] &&
          stats.dominantRgb[1] === rootPixel[1] &&
          stats.dominantRgb[2] === rootPixel[2];
        firstShot = { shot, stats };
        firstOffsetMs = Date.now() - mapStart;
        if (!unchangedRoot) {
          break;
        }
        await sleep(5);
      }
      savePngIfRequested(`${themeLabel}-first`, firstShot.shot.width, firstShot.shot.height, firstShot.shot.rgba);
      frames.push({ offsetMs: firstOffsetMs, shot: firstShot.shot, stats: firstShot.stats });

      for (const extraMs of [25, 80]) {
        await sleep(extraMs);
        const shot = await x11.captureRootRect(mapped.x, mapped.y, mapped.width, mapped.height);
        const stats = analyzeRgbaFrame(shot.width, shot.height, shot.rgba);
        const offsetMs = Date.now() - mapStart;
        savePngIfRequested(
          `${themeLabel}-plus${extraMs}ms`,
          shot.width,
          shot.height,
          shot.rgba,
        );
        frames.push({ offsetMs, shot, stats });
      }
      x11.close();
      x11 = null;
    }

    control = await until(
      async () => {
        if (exited) {
          throw new Error(`the app exited (${JSON.stringify(exited)})`);
        }
        if (usesPort) {
          if (!fs.existsSync(profile.portFile)) return null;
          const { port, token } = JSON.parse(fs.readFileSync(profile.portFile, 'utf8'));
          return Control.connect({ port, token });
        }
        return fs.existsSync(profile.socket) ? Control.connect({ path: profile.socket }) : null;
      },
      'the app listens for control requests',
      90_000,
    );

    const app = new App(profile, child, control, output);
    await until(async () => (await app.state()).window, 'the window answers', 60_000);
    await app.idle(60_000);
    return { app, frames };
  } catch (err) {
    x11?.close();
    control?.close();
    await endProcess(child);
    throw new Error(`${err.message}\n--- the app's output ---\n${output.join('')}`);
  }
}

function assertDarkFirstFrames(frames) {
  assert.ok(frames.length >= 1, 'expected at least one captured first frame');
  for (const { offsetMs, shot, stats } of frames) {
    const summary =
      `dark t+${offsetMs}ms: dominant=${stats.dominantHex} ` +
      `meanLuma=${stats.meanLuma.toFixed(1)} white=${(stats.whiteFraction * 100).toFixed(1)}% ` +
      `dark=${(stats.darkFraction * 100).toFixed(1)}% colors=${stats.uniqueColors}`;
    const darkPalette = stats.matchesPaletteFraction(DARK_SURFACES, 10);
    const ok =
      stats.whiteFraction < 0.05 &&
      stats.meanLuma < 80 &&
      stats.darkFraction >= 0.7 &&
      darkPalette >= 0.55;
    if (!ok) {
      saveFailureArtifact(`dark-t${offsetMs}ms`, shot.width, shot.height, shot.rgba);
    }
    assert.ok(
      ok,
      `Unpainted or non-dark first frame detected (${summary}, darkPalette=${(darkPalette * 100).toFixed(1)}%)`,
    );
  }
}

function assertLightFirstFrames(frames) {
  assert.ok(frames.length >= 1, 'expected at least one captured first frame');
  for (const { offsetMs, shot, stats } of frames) {
    const summary =
      `light t+${offsetMs}ms: dominant=${stats.dominantHex} ` +
      `meanLuma=${stats.meanLuma.toFixed(1)} white=${(stats.whiteFraction * 100).toFixed(1)}% ` +
      `dark=${(stats.darkFraction * 100).toFixed(1)}% colors=${stats.uniqueColors}`;
    const lightPalette = stats.matchesPaletteFraction(LIGHT_SURFACES, 10);
    const isBlankPureWhite = stats.uniqueColors <= 1 && stats.dominantHex === '#ffffff';
    const ok =
      !isBlankPureWhite &&
      stats.darkFraction < 0.15 &&
      stats.meanLuma >= 185 &&
      lightPalette >= 0.55;
    if (!ok) {
      saveFailureArtifact(`light-t${offsetMs}ms`, shot.width, shot.height, shot.rgba);
    }
    assert.ok(
      ok,
      `Unpainted or wrong-theme light first frame detected (${summary}, lightPalette=${(lightPalette * 100).toFixed(1)}%)`,
    );
  }
}

const profile = new Profile();
let initialized = false;

async function ensureInitialized() {
  if (initialized) return;
  const app = await App.start(profile);
  try {
    await app.finishSetup();
    initialized = true;
  } finally {
    await app.stop();
  }
}

async function setPersistedThemeMode(mode) {
  const app = await App.start(profile);
  try {
    await app.control.call('set', { key: 'themeMode', value: mode });
    const wantDark = mode === 'dark';
    await until(
      async () => (await app.state()).theme.dark === wantDark,
      `${mode} theme is active`,
    );
    await app.idle();
  } finally {
    await app.stop();
  }
}

after(() => {
  profile.remove();
});

test('first mapped frame on desktop start matches dark theme (Nocny 2)', async () => {
  await ensureInitialized();
  await setPersistedThemeMode('dark');

  const darkRun = await launchAndCaptureFirstFrames(profile, 'dark');
  try {
    if (isLinuxX11) {
      assertDarkFirstFrames(darkRun.frames);
    }
    const state = await darkRun.app.state();
    assert.equal(state.window.visible, true, 'window must be visible after dark startup');
    assert.equal(state.theme.dark, true, 'dark theme must remain active after restart');
    await darkRun.app.assertNoJsErrors();
  } finally {
    await darkRun.app.stop();
  }
});

test('first mapped frame on desktop start matches light theme (Papier 2)', async () => {
  await ensureInitialized();
  await setPersistedThemeMode('light');

  const lightRun = await launchAndCaptureFirstFrames(profile, 'light');
  try {
    if (isLinuxX11) {
      assertLightFirstFrames(lightRun.frames);
    }
    const state = await lightRun.app.state();
    assert.equal(state.window.visible, true, 'window must be visible after light startup');
    assert.equal(state.theme.dark, false, 'light theme must remain active after restart');
    await lightRun.app.assertNoJsErrors();
  } finally {
    await lightRun.app.stop();
  }
});
