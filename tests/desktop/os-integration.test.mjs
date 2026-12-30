// Desktop OS integration: reveal/copy/open context menu entries (PageTree, PageView, AllPagesView),
// Command Palette entries, and IPC vault-jail rejection for `vault-reveal-path` and
// `vault-open-external-file` (never spawns an external file manager/app during headless CI).
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const NOTE_REL = 'Projekty/Żółw.md';
const NOTE_TEXT = '# Żółw\r\n\r\n- Test integracji z systemem\r\n';

async function seedAndOpen(app) {
  await app.writeNote(NOTE_REL, NOTE_TEXT);
  await until(async () => {
    try {
      await app.control.call('open', { ref: 'Żółw' });
      return true;
    } catch {
      return false;
    }
  }, 'the watcher shows Projekty/Żółw.md');
  await app.waitFor({ text: 'Test integracji z systemem' }, 20_000);
  await app.idle();
}

test('PageView, PageTree, AllPagesView, and Command Palette expose desktop OS actions', async () => {
  const app = await session.app();
  await seedAndOpen(app);

  // PageView desktop more menu exposes Copy path, Show in folder, and Open in default app.
  await app.click({ objectName: 'page-desktop-more-btn' });
  await app.waitFor({ objectName: 'page-desktop-more-menu' });
  assert.equal((await app.find({ objectName: 'page-copy-path-btn' })).length, 1);
  assert.equal((await app.find({ objectName: 'page-reveal-in-folder-btn' })).length, 1);
  assert.equal((await app.find({ objectName: 'page-open-external-btn' })).length, 1);
  await app.key('Escape');
  await until(
    async () => !(await app.state()).openPopups.some((p) => p.objectName === 'page-desktop-more-menu'),
    'page-desktop-more-menu closes',
  );

  // PageTree page row right-click exposes copy-path, reveal-in-folder, and open-external.
  const pageTree = await app.handleOf('page-tree');
  const [treeRow] = await app.find({ text: 'Żółw', exact: true, type: 'button', within: pageTree });
  assert.ok(treeRow, 'Projekty/Żółw.md row is visible in PageTree');
  await app.click({ handle: treeRow.handle }, { button: 'right' });
  await app.waitFor({ objectName: 'pagetree-context-menu' });
  assert.equal((await app.find({ objectName: 'pagetree-ctx-copy-path' })).length, 1);
  assert.equal((await app.find({ objectName: 'pagetree-ctx-reveal-in-folder' })).length, 1);
  assert.equal((await app.find({ objectName: 'pagetree-ctx-open-external' })).length, 1);
  await app.key('Escape');
  await until(
    async () => !(await app.state()).openPopups.some((p) => p.objectName === 'pagetree-context-menu'),
    'pagetree-context-menu closes',
  );

  // Command Palette lists all four UI actions.
  const commands = await app.control.call('commands');
  const ids = new Set((commands.commands ?? []).map((cmd) => cmd.id));
  for (const expected of [
    'vault-open-folder',
    'page-reveal-in-folder',
    'page-open-external',
    'page-copy-path',
    'vault-reveal-path',
    'vault-open-external-file',
  ]) {
    assert.ok(ids.has(expected), `expected command ${expected}`);
  }

  // AllPagesView row right-click opens shared context menu with copy/reveal/open items.
  await app.control.call('navigate', { route: 'allPages' });
  await app.waitFor({ route: { view: 'allPages' } });
  await app.waitFor({ objectName: 'all-pages-view' });
  const row = await until(async () => {
    const found = await app.find({ objectName: `allpages-row-${NOTE_REL}` });
    return found[0] ?? null;
  }, 'AllPages row appears');
  await app.click({ handle: row.handle }, { button: 'right' });
  await app.waitFor({ objectName: 'allpages-context-menu' });
  assert.equal((await app.find({ objectName: 'allpages-ctx-copy-path' })).length, 1);
  assert.equal((await app.find({ objectName: 'allpages-ctx-reveal-in-folder' })).length, 1);
  assert.equal((await app.find({ objectName: 'allpages-ctx-open-external' })).length, 1);
  await app.key('Escape');
  await until(
    async () => !(await app.state()).openPopups.some((p) => p.objectName === 'allpages-context-menu'),
    'allpages-context-menu closes',
  );
  await app.assertNoJsErrors();
});

test('IPC vault-reveal-path and vault-open-external-file reject traversal, hidden paths, and directories', async () => {
  const app = await session.app();
  await seedAndOpen(app);

  for (const cmd of ['vault-reveal-path', 'vault-open-external-file']) {
    for (const badArg of [
      '../outside.md',
      '..\\outside.md',
      '%2e%2e/outside.md',
      '/etc/passwd',
      '.brulion/config.json',
      '.git/config',
      '.trash/deleted.md',
    ]) {
      await assert.rejects(
        () => app.control.call('command', { id: cmd, arg: badArg }),
        /bad_params|EINVAL/i,
        `${cmd} must reject ${badArg}`,
      );
    }
  }

  // Opening a folder via vault-open-external-file must be refused.
  await assert.rejects(
    () => app.control.call('command', { id: 'vault-open-external-file', arg: 'Projekty' }),
    /bad_params|EISDIR|regular file/i,
    'vault-open-external-file must reject directories',
  );

  await app.assertNoJsErrors();
});
