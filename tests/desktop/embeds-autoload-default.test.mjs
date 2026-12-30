// Opt-in device settings for auto-loading embedded X posts and YouTube videos default to off
// (docs/PRIVACY.md, docs/SYNTAX.md): a fresh profile keeps both cards offline with zero <iframe>,
// toggling via Settings UI or `brulion-cli app settings` / `app set` lazily mounts the cards,
// per-card collapse returns a card to offline mode, and turning the setting off unmounts iframes.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const cli = process.env.BRULION_CLI ?? '';
const cliAvailable = Boolean(cli) && process.env.BRULION_E2E_TRANSPORT !== 'tcp';
const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const NOTE_NAME = 'Embeds.md';
const NOTE_BODY = [
  '# Osadzone treści — ąćęłńóśźż',
  '',
  '![Wpis o Brulionie](https://x.com/mhelcig/status/2134274180698808668)',
  '',
  '![Wykład — ąćęłńóśźż](https://youtu.be/dQw4w9WgXcQ?t=1m23s)',
  '',
].join('\n');

function runCli(...args) {
  const done = spawnSync(cli, args, { env: session.profile().environment(), encoding: 'utf8' });
  let answer = null;
  try {
    answer = JSON.parse(done.stdout);
  } catch {
    // Raw stdout/stderr is shown in assertion message below.
  }
  return { status: done.status, answer, stdout: done.stdout, stderr: done.stderr };
}

async function openEditorSettings(app) {
  await app.control.call('navigate', { route: 'settings' });
  await app.waitFor({ route: 'settings' });
  await app.waitFor({ objectName: 'settings-nav-editor' });
  await app.click({ objectName: 'settings-nav-editor' });
  await app.waitFor({ objectName: 'settings-editor-webPicturesShown' });
  await app.waitFor({ objectName: 'settings-editor-autoLoadXEmbeds' });
  await app.waitFor({ objectName: 'settings-editor-autoLoadYouTubeEmbeds' });
}

async function cardAttrs(app, objectName) {
  const items = await app.find({ objectName });
  assert.equal(items.length, 1, `expected one ${objectName}, found ${items.length}`);
  const { root } = await app.control.call('inspect', {
    handle: items[0].handle,
    depth: 0,
    properties: true,
  });
  return root.properties.attributes ?? {};
}

async function switchChecked(app, objectName) {
  const items = await app.find({ objectName });
  assert.equal(items.length, 1, `expected one ${objectName}, found ${items.length}`);
  const { root } = await app.control.call('inspect', {
    handle: items[0].handle,
    depth: 0,
    properties: true,
  });
  return root.properties.attributes?.['aria-checked'];
}

test('X and YouTube embed auto-load switches default off and toggle live cards cleanly', async () => {
  const app = await session.app();
  await app.writeNote(NOTE_NAME, NOTE_BODY);

  // 1. Fresh profile: both Settings switches are off.
  await openEditorSettings(app);
  assert.equal(await switchChecked(app, 'settings-editor-autoLoadXEmbeds'), 'false');
  assert.equal(await switchChecked(app, 'settings-editor-autoLoadYouTubeEmbeds'), 'false');

  // 2. Opening the note keeps both cards offline with zero <iframe>.
  await app.control.call('open', { ref: 'Embeds' });
  await app.waitFor({ objectName: 'x-embed-card' }, 20_000);
  await app.waitFor({ objectName: 'youtube-embed-card' }, 20_000);
  assert.equal((await cardAttrs(app, 'x-embed-card'))['data-live'], 'false');
  assert.equal((await cardAttrs(app, 'youtube-embed-card'))['data-live'], 'false');
  assert.equal(await app.exists({ objectName: 'x-embed-iframe' }), false);
  assert.equal(await app.exists({ objectName: 'youtube-embed-iframe' }), false);

  // 3. Turn both on via Settings UI (or verify via `brulion-cli app settings` when available).
  await openEditorSettings(app);
  await app.click({ objectName: 'settings-editor-autoLoadXEmbeds' });
  await app.click({ objectName: 'settings-editor-autoLoadYouTubeEmbeds' });
  await until(
    async () =>
      (await switchChecked(app, 'settings-editor-autoLoadXEmbeds')) === 'true' &&
      (await switchChecked(app, 'settings-editor-autoLoadYouTubeEmbeds')) === 'true',
    'both auto-load switches turned on',
  );

  if (cliAvailable) {
    const listed = runCli('app', 'settings');
    assert.equal(listed.status, 0, listed.stdout + listed.stderr);
    const entries = listed.answer?.result?.settings ?? [];
    assert.equal(entries.find((e) => e.key === 'autoLoadXEmbeds')?.value, true);
    assert.equal(entries.find((e) => e.key === 'autoLoadYouTubeEmbeds')?.value, true);
  }

  // 4. Cards lazily go live when visible in the note, with sandboxed iframes.
  await app.control.call('open', { ref: 'Embeds' });
  await until(
    async () =>
      (await cardAttrs(app, 'x-embed-card'))['data-live'] === 'true' &&
      (await cardAttrs(app, 'youtube-embed-card'))['data-live'] === 'true',
    'both embed cards auto-loaded',
    20_000,
  );
  assert.equal(await app.exists({ objectName: 'x-embed-iframe' }), true);
  assert.equal(await app.exists({ objectName: 'youtube-embed-iframe' }), true);

  // 5. Per-card collapse back to Offline card still works.
  await app.click({ objectName: 'youtube-embed-toggle-player' });
  await until(
    async () => (await cardAttrs(app, 'youtube-embed-card'))['data-live'] === 'false',
    'YouTube card collapsed back offline',
  );
  assert.equal(await app.exists({ objectName: 'youtube-embed-iframe' }), false);

  // 6. Turning settings back off via `brulion-cli app set` (or Settings UI) unmounts auto-loaded iframes.
  if (cliAvailable) {
    const offX = runCli('app', 'set', 'autoLoadXEmbeds', 'false');
    assert.equal(offX.status, 0, offX.stdout + offX.stderr);
    const offYt = runCli('app', 'set', 'autoLoadYouTubeEmbeds', 'false');
    assert.equal(offYt.status, 0, offYt.stdout + offYt.stderr);
  } else {
    await openEditorSettings(app);
    await app.click({ objectName: 'settings-editor-autoLoadXEmbeds' });
    await app.click({ objectName: 'settings-editor-autoLoadYouTubeEmbeds' });
    await app.control.call('open', { ref: 'Embeds' });
  }

  await until(
    async () =>
      (await cardAttrs(app, 'x-embed-card'))['data-live'] === 'false' &&
      (await cardAttrs(app, 'youtube-embed-card'))['data-live'] === 'false',
    'both cards returned offline after disabling auto-load',
  );
  assert.equal(await app.exists({ objectName: 'x-embed-iframe' }), false);
  assert.equal(await app.exists({ objectName: 'youtube-embed-iframe' }), false);
});
