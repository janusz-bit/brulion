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
  '![Vimeo demo](https://vimeo.com/76979871#t=1m30s)',
  '',
  '![[https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC|Spotify track]]',
  '',
  '![SoundCloud set](https://soundcloud.com/janusz-bit/sets/ulubione)',
  '',
  '{{video https://www.loom.com/share/0123456789abcdef0123456789abcdef}}',
  '',
  '![Bluesky post](https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l)',
  '',
  '![[https://www.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/|Dyskusja Rust 2024]]',
  '',
  '![CodePen demo](https://codepen.io/janusz/pen/AbCdEf12)',
  '',
  '![Figma mockup](https://www.figma.com/design/LKQ4FJ4bTnCSjedbRpk931/Brulion?node-id=1-2)',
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
  await app.waitFor({ objectName: 'settings-editor-autoLoadMediaEmbeds' });
  await app.waitFor({ objectName: 'settings-editor-autoLoadSocialEmbeds' });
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

async function groupedCardLiveStates(app, objectName) {
  const items = await app.find({ objectName });
  const states = [];
  for (const item of items) {
    const { root } = await app.control.call('inspect', {
      handle: item.handle,
      depth: 0,
      properties: true,
    });
    const attrs = root.properties.attributes ?? {};
    states.push({ provider: attrs['data-provider'], live: attrs['data-live'] });
  }
  return states;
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

test('X, YouTube, media, and social/developer embed auto-load switches default off and toggle live cards cleanly', async () => {
  const app = await session.app();
  await app.writeNote(NOTE_NAME, NOTE_BODY);

  // 1. Fresh profile: all embed Settings switches are off.
  await openEditorSettings(app);
  assert.equal(await switchChecked(app, 'settings-editor-autoLoadXEmbeds'), 'false');
  assert.equal(await switchChecked(app, 'settings-editor-autoLoadYouTubeEmbeds'), 'false');
  assert.equal(await switchChecked(app, 'settings-editor-autoLoadMediaEmbeds'), 'false');
  assert.equal(await switchChecked(app, 'settings-editor-autoLoadSocialEmbeds'), 'false');

  // 2. Opening the note keeps all cards offline with zero <iframe>.
  await app.control.call('open', { ref: 'Embeds' });
  await app.waitFor({ objectName: 'x-embed-card' }, 20_000);
  await app.waitFor({ objectName: 'youtube-embed-card' }, 20_000);
  await app.waitFor({ objectName: 'media-embed-card' }, 20_000);
  await app.waitFor({ objectName: 'social-embed-card' }, 20_000);
  assert.equal((await cardAttrs(app, 'x-embed-card'))['data-live'], 'false');
  assert.equal((await cardAttrs(app, 'youtube-embed-card'))['data-live'], 'false');
  const initialMedia = await groupedCardLiveStates(app, 'media-embed-card');
  assert.equal(initialMedia.length, 4, `expected 4 media cards, got ${JSON.stringify(initialMedia)}`);
  assert.ok(initialMedia.every((s) => s.live === 'false'));
  const initialSocial = await groupedCardLiveStates(app, 'social-embed-card');
  assert.equal(initialSocial.length, 4, `expected 4 social cards, got ${JSON.stringify(initialSocial)}`);
  assert.ok(initialSocial.every((s) => s.live === 'false'));
  assert.equal(await app.exists({ objectName: 'x-embed-iframe' }), false);
  assert.equal(await app.exists({ objectName: 'youtube-embed-iframe' }), false);
  assert.equal(await app.exists({ objectName: 'media-embed-iframe' }), false);
  assert.equal(await app.exists({ objectName: 'social-embed-iframe' }), false);

  // 3. Turn all on via Settings UI (and verify via `brulion-cli app settings` when available).
  await openEditorSettings(app);
  await app.click({ objectName: 'settings-editor-autoLoadXEmbeds' });
  await app.click({ objectName: 'settings-editor-autoLoadYouTubeEmbeds' });
  await app.click({ objectName: 'settings-editor-autoLoadMediaEmbeds' });
  await app.click({ objectName: 'settings-editor-autoLoadSocialEmbeds' });
  await until(
    async () =>
      (await switchChecked(app, 'settings-editor-autoLoadXEmbeds')) === 'true' &&
      (await switchChecked(app, 'settings-editor-autoLoadYouTubeEmbeds')) === 'true' &&
      (await switchChecked(app, 'settings-editor-autoLoadMediaEmbeds')) === 'true' &&
      (await switchChecked(app, 'settings-editor-autoLoadSocialEmbeds')) === 'true',
    'all auto-load switches turned on',
  );

  if (cliAvailable) {
    const listed = runCli('app', 'settings');
    assert.equal(listed.status, 0, listed.stdout + listed.stderr);
    const entries = listed.answer?.result?.settings ?? [];
    assert.equal(entries.find((e) => e.key === 'autoLoadXEmbeds')?.value, true);
    assert.equal(entries.find((e) => e.key === 'autoLoadYouTubeEmbeds')?.value, true);
    assert.equal(entries.find((e) => e.key === 'autoLoadMediaEmbeds')?.value, true);
    assert.equal(entries.find((e) => e.key === 'autoLoadSocialEmbeds')?.value, true);
  }

  // 4. Cards lazily go live when visible in the note, with sandboxed iframes.
  await app.control.call('open', { ref: 'Embeds' });
  await app.waitFor({ objectName: 'x-embed-card' }, 20_000);
  await app.waitFor({ objectName: 'youtube-embed-card' }, 20_000);
  await app.waitFor({ objectName: 'media-embed-card' }, 20_000);
  await app.waitFor({ objectName: 'social-embed-card' }, 20_000);

  // X post is visible above the fold and auto-loads without scrolling.
  await until(
    async () => (await cardAttrs(app, 'x-embed-card'))['data-live'] === 'true',
    'X embed card auto-loaded',
    20_000,
  );
  assert.equal(await app.exists({ objectName: 'x-embed-iframe' }), true);

  // Below-the-fold cards stay lazy until scrolled into the viewport.
  const preScrollSocial = await groupedCardLiveStates(app, 'social-embed-card');
  const figmaBeforeScroll = preScrollSocial.find((s) => s.provider === 'figma');
  assert.equal(figmaBeforeScroll?.live, 'false', 'off-screen Figma card must stay lazy before scroll');

  // Scroll YouTube into view (the live X widget pushes it below the 800 px fold).
  await until(
    async () => {
      const ytItems = await app.find({ objectName: 'youtube-embed-card' });
      assert.equal(ytItems.length, 1);
      await app.control.call('scroll', { handle: ytItems[0].handle, dy: 1 });
      return (await cardAttrs(app, 'youtube-embed-card'))['data-live'] === 'true';
    },
    'YouTube embed card auto-loaded after scrolling into view',
    20_000,
  );
  assert.equal(await app.exists({ objectName: 'youtube-embed-iframe' }), true);

  // Scroll each media and social/developer embed card into view and verify all auto-load lazily.
  for (const [objectName, providers] of [
    ['media-embed-card', ['vimeo', 'spotify', 'soundcloud', 'loom']],
    ['social-embed-card', ['bluesky', 'reddit', 'codepen', 'figma']],
  ]) {
    for (const provider of providers) {
      await until(
        async () => {
          const items = await app.find({ objectName });
          for (const item of items) {
            const { root } = await app.control.call('inspect', {
              handle: item.handle,
              depth: 0,
              properties: true,
            });
            const attrs = root.properties.attributes ?? {};
            if (attrs['data-provider'] === provider) {
              if (attrs['data-live'] === 'true') return true;
              await app.control.call('scroll', { handle: item.handle, dy: 1 });
              return false;
            }
          }
          return false;
        },
        `${provider} ${objectName} auto-loaded after scrolling into view`,
        20_000,
      );
    }
  }
  assert.equal(await app.exists({ objectName: 'media-embed-iframe' }), true);
  assert.equal(await app.exists({ objectName: 'social-embed-iframe' }), true);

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
    const offMedia = runCli('app', 'set', 'autoLoadMediaEmbeds', 'false');
    assert.equal(offMedia.status, 0, offMedia.stdout + offMedia.stderr);
    const offSocial = runCli('app', 'set', 'autoLoadSocialEmbeds', 'false');
    assert.equal(offSocial.status, 0, offSocial.stdout + offSocial.stderr);
  } else {
    await openEditorSettings(app);
    await app.click({ objectName: 'settings-editor-autoLoadXEmbeds' });
    await app.click({ objectName: 'settings-editor-autoLoadYouTubeEmbeds' });
    await app.click({ objectName: 'settings-editor-autoLoadMediaEmbeds' });
    await app.click({ objectName: 'settings-editor-autoLoadSocialEmbeds' });
    await app.control.call('open', { ref: 'Embeds' });
  }

  await until(
    async () =>
      (await cardAttrs(app, 'x-embed-card'))['data-live'] === 'false' &&
      (await cardAttrs(app, 'youtube-embed-card'))['data-live'] === 'false' &&
      (await groupedCardLiveStates(app, 'media-embed-card')).every((s) => s.live === 'false') &&
      (await groupedCardLiveStates(app, 'social-embed-card')).every((s) => s.live === 'false'),
    'all cards returned offline after disabling auto-load',
  );
  assert.equal(await app.exists({ objectName: 'x-embed-iframe' }), false);
  assert.equal(await app.exists({ objectName: 'youtube-embed-iframe' }), false);
  assert.equal(await app.exists({ objectName: 'media-embed-iframe' }), false);
  assert.equal(await app.exists({ objectName: 'social-embed-iframe' }), false);
});
