// Opt-in device setting `autoLoadLinkPreviews` defaults to off and refuses private/loopback URLs
// (docs/PRIVACY.md, docs/THREAT_MODEL.md, docs/SYNTAX.md): a fresh profile keeps the Settings
// switch off, toggling it on via Settings UI or `brulion-cli app set` persists the setting, and a
// standalone `http://127.0.0.1:<port>/secret` bookmark never contacts the local HTTP server.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import http from 'node:http';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const cli = process.env.BRULION_CLI ?? '';
const cliAvailable = Boolean(cli) && process.env.BRULION_E2E_TRANSPORT !== 'tcp';
const session = useApp({ after, afterEach }, { setup: true, pooled: true });

function runCli(...args) {
  const done = spawnSync(cli, args, { env: session.profile().environment(), encoding: 'utf8' });
  let answer = null;
  try {
    answer = JSON.parse(done.stdout);
  } catch {
    // Raw stdout/stderr shown in assertion output.
  }
  return { status: done.status, answer, stdout: done.stdout, stderr: done.stderr };
}

async function openEditorSettings(app) {
  await app.control.call('navigate', { route: 'settings' });
  await app.waitFor({ route: 'settings' });
  await app.waitFor({ objectName: 'settings-nav-editor' });
  await app.click({ objectName: 'settings-nav-editor' });
  await app.waitFor({ objectName: 'settings-editor-autoLoadLinkPreviews' });
}

async function attrsOf(app, objectName) {
  const items = await app.find({ objectName });
  assert.equal(items.length, 1, `expected one ${objectName}, found ${items.length}`);
  const { root } = await app.control.call('inspect', {
    handle: items[0].handle,
    depth: 0,
    properties: true,
  });
  return root.properties.attributes ?? {};
}

test('autoLoadLinkPreviews defaults off and refuses loopback URLs even when enabled', async () => {
  let requestsReceived = 0;
  const server = http.createServer((_req, res) => {
    requestsReceived += 1;
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
    res.end('<html><head><title>LEAKED</title></head><body>secret</body></html>');
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const address = server.address();
  assert.ok(address && typeof address === 'object');
  const loopbackUrl = `http://127.0.0.1:${address.port}/secret`;

  try {
    const app = await session.app();
    await app.writeNote(
      'Bookmarks.md',
      ['# Zakładki — ąćęłńóśźż', '', loopbackUrl, '', 'https://example.org/article', ''].join('\n'),
    );

    // 1. Fresh profile defaults off.
    await openEditorSettings(app);
    assert.equal(
      (await attrsOf(app, 'settings-editor-autoLoadLinkPreviews'))['aria-checked'],
      'false',
    );

    // 2. Enable via Settings UI and verify via `brulion-cli app settings` when available.
    await app.click({ objectName: 'settings-editor-autoLoadLinkPreviews' });
    await until(
      async () =>
        (await attrsOf(app, 'settings-editor-autoLoadLinkPreviews'))['aria-checked'] === 'true',
      'autoLoadLinkPreviews switch turned on',
    );

    if (cliAvailable) {
      const listed = runCli('app', 'settings');
      assert.equal(listed.status, 0, listed.stdout + listed.stderr);
      const entries = listed.answer?.result?.settings ?? [];
      assert.equal(entries.find((e) => e.key === 'autoLoadLinkPreviews')?.value, true);
    }

    // 3. Open the note and verify the loopback bookmark is explicitly blocked and never hit.
    await app.control.call('open', { ref: 'Bookmarks' });
    await app.waitFor({ objectName: 'web-link-preview-card' }, 20_000);
    const cards = await app.find({ objectName: 'web-link-preview-card' });
    let foundBlockedLoopback = false;
    for (const card of cards) {
      const { root } = await app.control.call('inspect', {
        handle: card.handle,
        depth: 0,
        properties: true,
      });
      const attrs = root.properties.attributes ?? {};
      if (attrs['data-url'] === loopbackUrl) {
        assert.equal(attrs['data-status'], 'blocked');
        assert.equal(attrs['data-error'], 'private_host');
        foundBlockedLoopback = true;
      }
    }
    assert.ok(foundBlockedLoopback, `expected blocked card for ${loopbackUrl}`);
    assert.equal(requestsReceived, 0, 'loopback HTTP server must receive zero requests');

    // 4. Turn setting back off cleanly.
    if (cliAvailable) {
      const off = runCli('app', 'set', 'autoLoadLinkPreviews', 'false');
      assert.equal(off.status, 0, off.stdout + off.stderr);
    } else {
      await openEditorSettings(app);
      await app.click({ objectName: 'settings-editor-autoLoadLinkPreviews' });
      await until(
        async () =>
          (await attrsOf(app, 'settings-editor-autoLoadLinkPreviews'))['aria-checked'] === 'false',
        'autoLoadLinkPreviews switch turned off',
      );
    }
  } finally {
    await new Promise((resolve) => server.close(resolve));
  }
});
