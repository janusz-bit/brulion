// Opt-in device setting `autoSaveLinksOffline` defaults to off and refuses private/loopback URLs
// (docs/PRIVACY.md, docs/THREAT_MODEL.md, docs/SYNTAX.md): a fresh profile keeps the Settings
// switch off, toggling it on via Settings UI or `brulion-cli app set` persists the setting,
// embed/link cards expose the Save offline button, and a loopback `http://127.0.0.1:<port>/secret`
// URL never contacts the local HTTP server.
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
  await app.waitFor({ objectName: 'settings-editor-autoSaveLinksOffline' });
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

test('autoSaveLinksOffline defaults off, persists, shows Save offline button, and refuses loopback URLs', async () => {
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
      'OfflineArchive.md',
      [
        '# Archiwum offline — ąćęłńóśźż',
        '',
        '![](https://x.com/rustlang/status/1234567890)',
        '',
        'https://example.org/article',
        '',
        loopbackUrl,
        '',
      ].join('\n'),
    );

    // 1. Fresh profile keeps autoSaveLinksOffline off.
    await openEditorSettings(app);
    assert.equal(
      (await attrsOf(app, 'settings-editor-autoSaveLinksOffline'))['aria-checked'],
      'false',
    );

    // 2. Toggle via Settings UI and verify via `brulion-cli app settings` when available.
    await app.click({ objectName: 'settings-editor-autoSaveLinksOffline' });
    await until(
      async () =>
        (await attrsOf(app, 'settings-editor-autoSaveLinksOffline'))['aria-checked'] === 'true',
      'autoSaveLinksOffline switch turned on',
    );

    if (cliAvailable) {
      const listed = runCli('app', 'settings');
      assert.equal(listed.status, 0, listed.stdout + listed.stderr);
      const entries = listed.answer?.result?.settings ?? [];
      assert.equal(entries.find((e) => e.key === 'autoSaveLinksOffline')?.value, true);
    }

    // 3. Open the note and verify Save offline button appears on X and web link cards,
    //    and loopback card never offers Save offline or contacts the local server.
    await app.control.call('open', { ref: 'OfflineArchive' });
    await app.waitFor({ objectName: 'x-embed-save-offline' }, 20_000);
    await app.waitFor({ objectName: 'web-link-preview-save-offline' }, 20_000);

    // Only the public link preview card should have Save offline (not loopback).
    const previewSaveButtons = await app.find({ objectName: 'web-link-preview-save-offline' });
    assert.equal(previewSaveButtons.length, 1);

    // 4. Verify pasting the loopback URL into a new block with autoSaveLinksOffline=true hits 0 requests.
    await app.click({ objectName: 'outliner-append-trigger' });
    await app.control.call('paste', { text: loopbackUrl });
    await app.key('Return');
    await app.waitFor({ idle: true });
    assert.equal(requestsReceived, 0, 'loopback HTTP server must receive zero requests');

    // 5. Turn setting back off via CLI (or UI fallback).
    if (cliAvailable) {
      const off = runCli('app', 'set', 'autoSaveLinksOffline', 'false');
      assert.equal(off.status, 0, off.stdout + off.stderr);
    } else {
      await openEditorSettings(app);
      await app.click({ objectName: 'settings-editor-autoSaveLinksOffline' });
      await until(
        async () =>
          (await attrsOf(app, 'settings-editor-autoSaveLinksOffline'))['aria-checked'] === 'false',
        'autoSaveLinksOffline switch turned off',
      );
    }
  } finally {
    await new Promise((resolve) => server.close(resolve));
  }
});
