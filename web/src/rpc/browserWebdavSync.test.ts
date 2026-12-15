import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { FakeVault, FakeWebdavServer } from '@/test/fakeWebdav';
import { registerActiveBrowserClient, saveBrowserSyncConfig } from './browserParity';
import {
  runNativeSync,
  syncCancel,
  syncGetPendingDeletions,
  syncResolveDeletionGuard,
} from './nativeBridge';

/**
 * The browser WebDAV sync end to end against an in-memory WebDAV server and a notebook whose page
 * ids are vault paths, driven through `nativeBridge` exactly as the WASM app drives it.
 */

let server: FakeWebdavServer;
let vault: FakeVault;

function setup(initialLocal: Record<string, string> = {}) {
  vault = new FakeVault(initialLocal);
  registerActiveBrowserClient(vault.client);
}

/** A quiet run: nothing transferred, nothing written on either side. */
async function expectIdleRun() {
  server.clearLog();
  vault.clearLog();
  const res = await runNativeSync();
  expect(res.ok, res.message).toBe(true);
  expect(res).toMatchObject({ uploaded: 0, downloaded: 0, deleted: 0, merged: 0, conflicts: 0 });
  expect(res.needsConfirmation).toBe(false);
  expect(server.count('PUT') + server.count('DELETE') + server.count('MKCOL')).toBe(0);
  expect(vault.writes()).toEqual([]);
  return res;
}

beforeEach(() => {
  window.localStorage.clear();
  window.sessionStorage.clear();
  (window as unknown as Record<string, unknown>).__BRULION_WASM__ = { rpc: () => '{}' };
  server = new FakeWebdavServer();
  vi.stubGlobal('fetch', server.fetch);
  saveBrowserSyncConfig({
    provider: 'webdav',
    serverUrl: server.origin,
    remoteFolder: 'Brulion',
    username: 'jan',
    password: 'hasło',
    localFolder: '',
    e2eEnabled: false,
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
  delete (window as unknown as Record<string, unknown>).__BRULION_WASM__;
  registerActiveBrowserClient(null);
});

describe('browser WebDAV sync: exact paths', () => {
  it('keeps nested folders, journals, Polish names and encoded paths, and a second run transfers nothing', async () => {
    setup({ 'Lokalna/Ąę notatka.md': '# Lokalna\n' });
    server.putFile('Projekty/Plan.md', '# Plan\n- krok 1\n');
    server.putFile('Głęboki/Poziom 2/Ąć/Zażółć gęślą jaźń.md', '# Jaźń\n');
    server.putFile('journals/2026_12_14.md', '- dzień\n');
    server.putFile('Notatki ze spotkań/Spotkanie 100% #1.md', '# 100%\n');

    const first = await runNativeSync();
    expect(first.ok, first.message).toBe(true);
    expect(first.downloaded).toBe(3);
    expect(first.uploaded).toBe(1);

    expect(vault.pages.get('Projekty/Plan.md')).toBe('# Plan\n- krok 1\n');
    expect(vault.pages.get('Głęboki/Poziom 2/Ąć/Zażółć gęślą jaźń.md')).toBe('# Jaźń\n');
    expect(vault.pages.get('journals/2026_12_14.md')).toBe('- dzień\n');
    // Nothing lands in the vault root.
    expect(vault.pages.has('Plan.md')).toBe(false);
    expect(vault.pages.has('Zażółć gęślą jaźń.md')).toBe(false);
    // A name the notebook cannot store as-is ('#') is reported, never created elsewhere.
    expect(first.skippedPaths).toContain('Notatki ze spotkań/Spotkanie 100% #1.md');
    expect([...vault.pages.keys()].some((p) => p.includes('Spotkanie'))).toBe(false);

    // The local note went up with If-None-Match: * into its folder.
    expect(server.text('Lokalna/Ąę notatka.md')).toBe('# Lokalna\n');
    const put = server.requests.find((r) => r.method === 'PUT' && r.path === 'Lokalna/Ąę notatka.md');
    expect(put?.headers['if-none-match']).toBe('*');
    expect(server.files.size).toBe(5);

    await expectIdleRun();
    expect(vault.pages.size).toBe(4);
    expect(server.files.size).toBe(5);
  });

  it('sends If-Match with the known ETag when updating a file', async () => {
    setup({ 'Projekty/Plan.md': 'v1\n' });
    await runNativeSync();
    const etag = server.files.get('Projekty/Plan.md')!.etag;
    vault.pages.set('Projekty/Plan.md', 'v2\n');
    server.clearLog();
    const res = await runNativeSync();
    expect(res.uploaded).toBe(1);
    const put = server.requests.find((r) => r.method === 'PUT');
    expect(put?.headers['if-match']).toBe(etag);
    expect(put?.headers['if-none-match']).toBeUndefined();
    expect(server.text('Projekty/Plan.md')).toBe('v2\n');
    await expectIdleRun();
  });
});

describe('browser WebDAV sync: listing', () => {
  it('lists more than 64 folders completely', async () => {
    setup();
    for (let i = 1; i <= 40; i += 1) server.putFile(`Folder ${i}/Note ${i}.md`, `# ${i}\n`);
    let chain = 'Chain';
    for (let i = 1; i <= 35; i += 1) {
      chain = `${chain}/L${i}`;
      server.putFile(`${chain}/Deep ${i}.md`, `deep ${i}\n`);
    }
    const res = await runNativeSync();
    expect(res.ok, res.message).toBe(true);
    expect(res.downloaded).toBe(75);
    expect(server.count('PUT')).toBe(0);
    expect(vault.pages.get(`${chain}/Deep 35.md`)).toBe('deep 35\n');
    expect(vault.pages.get('Folder 40/Note 40.md')).toBe('# 40\n');
    await expectIdleRun();
  });

  it('fails without changing anything when a subfolder cannot be listed', async () => {
    setup();
    server.putFile('Projekty/Plan.md', 'plan\n');
    server.putFile('Inne/Notatka.md', 'inne\n');
    await runNativeSync();
    expect(vault.pages.has('Projekty/Plan.md')).toBe(true);

    server.failingDirs.add('Projekty');
    vault.pages.set('Inne/Notatka.md', 'zmiana lokalna\n');
    server.clearLog();
    vault.clearLog();
    const res = await runNativeSync();
    expect(res.ok).toBe(false);
    expect(res.error).toMatch(/Projekty/);
    expect(res.error).toMatch(/500/);
    // Neither the "missing" subtree is deleted locally nor anything uploaded.
    expect(vault.pages.get('Projekty/Plan.md')).toBe('plan\n');
    expect(vault.writes()).toEqual([]);
    expect(server.count('PUT') + server.count('DELETE')).toBe(0);
  });

  it('fails with an explicit error when the server folder never ends (safety bound)', async () => {
    setup({ 'Moja.md': 'moja\n' });
    server.dirs.add('loop');
    server.loopPrefix = 'loop';
    const res = await runNativeSync();
    expect(res.ok).toBe(false);
    expect(res.error).toMatch(/more than 10000 folders/);
    expect(server.count('PUT') + server.count('DELETE')).toBe(0);
    // 10 000 listings of the real bound: seconds, more on a busy machine.
  }, 60_000);
});

describe('browser WebDAV sync: deletions', () => {
  const three = { 'A.md': 'a\n', 'Folder/B.md': 'b\n', 'Folder/C.md': 'c\n' };

  it('deletes on the server what was deleted locally', async () => {
    setup(three);
    await runNativeSync();
    const etag = server.files.get('Folder/B.md')!.etag;
    vault.pages.delete('Folder/B.md');
    server.clearLog();
    const res = await runNativeSync();
    expect(res.ok, res.message).toBe(true);
    expect(res.deleted).toBe(1);
    expect(server.files.has('Folder/B.md')).toBe(false);
    const del = server.requests.find((r) => r.method === 'DELETE');
    expect(del?.headers['if-match']).toBe(etag);
    await expectIdleRun();
    expect(server.files.has('Folder/B.md')).toBe(false);
  });

  it('deletes locally what was deleted on the server', async () => {
    setup(three);
    await runNativeSync();
    server.files.delete('Folder/C.md');
    const res = await runNativeSync();
    expect(res.deleted).toBe(1);
    expect(vault.pages.has('Folder/C.md')).toBe(false);
    expect(vault.trash).toEqual(['Folder/C.md']);
    await expectIdleRun();
    expect(server.files.has('Folder/C.md')).toBe(false);
  });

  it('keeps a file edited on one side and deleted on the other', async () => {
    setup(three);
    await runNativeSync();
    server.files.delete('A.md');
    vault.pages.set('A.md', 'a edited\n');
    const res = await runNativeSync();
    expect(res.deleted).toBe(0);
    expect(res.uploaded).toBe(1);
    expect(server.text('A.md')).toBe('a edited\n');
  });

  function twelve(): Record<string, string> {
    const out: Record<string, string> = {};
    for (let i = 1; i <= 12; i += 1) out[`Notatki/N${i}.md`] = `n${i}\n`;
    return out;
  }

  it('holds a mass deletion back until it is confirmed', async () => {
    setup(twelve());
    await runNativeSync();
    for (let i = 1; i <= 11; i += 1) server.files.delete(`Notatki/N${i}.md`);

    const held = await runNativeSync();
    expect(held.ok).toBe(true);
    expect(held.needsConfirmation).toBe(true);
    expect(held.deleted).toBe(0);
    expect(held.pendingDeletions).toHaveLength(11);
    expect(held.pendingDeletions?.every((d) => d.direction === 'local')).toBe(true);
    expect(vault.pages.size).toBe(12);
    expect(await syncGetPendingDeletions()).toHaveLength(11);

    // "Cancel" leaves the sync paused.
    await syncResolveDeletionGuard('cancel');
    expect(vault.pages.size).toBe(12);
    expect(await syncGetPendingDeletions()).toHaveLength(11);

    const allowed = await syncResolveDeletionGuard('allow');
    expect(allowed.ok, allowed.message).toBe(true);
    expect(allowed.needsConfirmation).toBe(false);
    expect(allowed.deleted).toBe(11);
    expect([...vault.pages.keys()]).toEqual(['Notatki/N12.md']);
    expect(await syncGetPendingDeletions()).toEqual([]);
    await expectIdleRun();
  });

  it('puts the files back when the held deletion is rejected', async () => {
    setup(twelve());
    await runNativeSync();
    for (let i = 1; i <= 12; i += 1) vault.pages.delete(`Notatki/N${i}.md`);

    const held = await runNativeSync();
    expect(held.needsConfirmation).toBe(true);
    expect(held.pendingDeletions?.every((d) => d.direction === 'remote')).toBe(true);
    expect(server.files.size).toBe(12);
    expect(server.count('DELETE')).toBe(0);

    const kept = await syncResolveDeletionGuard('keep');
    expect(kept.ok, kept.message).toBe(true);
    expect(kept.deleted).toBe(0);
    expect(kept.downloaded).toBe(12);
    expect(vault.pages.size).toBe(12);
    expect(server.files.size).toBe(12);
    expect(await syncGetPendingDeletions()).toEqual([]);
    await expectIdleRun();
  });
});

describe('browser WebDAV sync: both sides changed', () => {
  const base = '# Plan\n\nline 1\nline 2\nline 3\nline 4\nline 5\n';

  it('merges edits of different lines', async () => {
    setup({ 'Projekty/Plan.md': base });
    await runNativeSync();
    vault.pages.set('Projekty/Plan.md', base.replace('line 1', 'line 1 lokalnie'));
    server.putFile('Projekty/Plan.md', base.replace('line 5', 'line 5 zdalnie'));
    const res = await runNativeSync();
    expect(res.ok, res.message).toBe(true);
    expect(res.merged).toBe(1);
    expect(res.conflicts).toBe(0);
    const merged = base.replace('line 1', 'line 1 lokalnie').replace('line 5', 'line 5 zdalnie');
    expect(vault.pages.get('Projekty/Plan.md')).toBe(merged);
    expect(server.text('Projekty/Plan.md')).toBe(merged);
    await expectIdleRun();
  });

  it('keeps both versions with a conflict copy when the same line changed, once', async () => {
    setup({ 'Projekty/Plan.md': base });
    await runNativeSync();
    vault.pages.set('Projekty/Plan.md', base.replace('line 3', 'line 3 tutaj'));
    server.putFile('Projekty/Plan.md', base.replace('line 3', 'line 3 tam'));
    const res = await runNativeSync();
    expect(res.ok, res.message).toBe(true);
    expect(res.conflicts).toBe(1);
    expect(res.state).toBe('conflict');
    const copies = [...vault.pages.keys()].filter((p) =>
      /^Projekty\/Plan\.conflict-web-\d{8}-\d{6}\.md$/.test(p),
    );
    expect(copies).toHaveLength(1);
    expect(vault.pages.get(copies[0]!)).toBe(base.replace('line 3', 'line 3 tam'));
    expect(vault.pages.get('Projekty/Plan.md')).toBe(base.replace('line 3', 'line 3 tutaj'));
    expect(server.text('Projekty/Plan.md')).toBe(base.replace('line 3', 'line 3 tutaj'));
    expect(server.text(copies[0]!)).toBe(base.replace('line 3', 'line 3 tam'));
    await expectIdleRun();
  });

  it('keeps both versions on a first sync with different contents', async () => {
    setup({ 'Plan.md': 'lokalny\n' });
    server.putFile('Plan.md', 'zdalny\n');
    const res = await runNativeSync();
    expect(res.conflicts).toBe(1);
    const copy = [...vault.pages.keys()].find((p) => p.startsWith('Plan.conflict-web-'));
    expect(copy && vault.pages.get(copy)).toBe('zdalny\n');
    expect(server.text('Plan.md')).toBe('lokalny\n');
    await expectIdleRun();
  });

  it('merges instead of overwriting when If-Match meets 412 Precondition Failed', async () => {
    setup({ 'Plan.md': base });
    await runNativeSync();
    vault.pages.set('Plan.md', base.replace('line 1', 'line 1 lokalnie'));
    let raced = false;
    server.beforePut = (path, headers) => {
      if (!raced && path === 'Plan.md' && headers['if-match']) {
        raced = true;
        server.putFile('Plan.md', base.replace('line 5', 'line 5 w międzyczasie'));
      }
    };
    const res = await runNativeSync();
    expect(raced).toBe(true);
    expect(res.ok, res.message).toBe(true);
    expect(res.merged).toBe(1);
    const merged = base.replace('line 1', 'line 1 lokalnie').replace('line 5', 'line 5 w międzyczasie');
    expect(server.text('Plan.md')).toBe(merged);
    expect(vault.pages.get('Plan.md')).toBe(merged);
    server.beforePut = null;
    await expectIdleRun();
  });

  it('keeps the server file when If-None-Match: * meets 412 Precondition Failed', async () => {
    setup({ 'Nowa.md': 'moja wersja\n' });
    server.beforePut = (path, headers) => {
      if (path === 'Nowa.md' && headers['if-none-match'] === '*' && !server.files.has('Nowa.md')) {
        server.putFile('Nowa.md', 'cudza wersja\n');
      }
    };
    const res = await runNativeSync();
    expect(res.ok, res.message).toBe(true);
    expect(res.conflicts).toBe(1);
    const copy = [...vault.pages.keys()].find((p) => p.startsWith('Nowa.conflict-web-'));
    expect(copy && vault.pages.get(copy)).toBe('cudza wersja\n');
    expect(copy && server.text(copy)).toBe('cudza wersja\n');
    expect(server.text('Nowa.md')).toBe('moja wersja\n');
    server.beforePut = null;
    await expectIdleRun();
  });
});

describe('browser WebDAV sync: attachments, cancel, encryption', () => {
  it('reports attachments it does not sync instead of ignoring them', async () => {
    setup({ 'Notatka.md': 'tekst\n' });
    vault.attachments.push('assets/skan.pdf');
    server.putFile('assets/zdjęcie.png', 'PNG');
    server.putFile('.brulion/config.json', '{}');
    const res = await runNativeSync();
    expect(res.ok, res.message).toBe(true);
    expect(res.skippedPaths).toEqual(['assets/skan.pdf', 'assets/zdjęcie.png']);
    expect(res.skipped).toBe(2);
    expect(res.message).toMatch(/2 not synced in the browser/);
    expect(server.requests.some((r) => r.method === 'GET' && r.path.endsWith('.png'))).toBe(false);
    await expectIdleRun();
  });

  it('stops a running sync on cancel', async () => {
    setup({ 'A.md': 'a\n', 'B.md': 'b\n', 'C.md': 'c\n' });
    server.onRequest = (req) => {
      if (req.method === 'PUT') void syncCancel();
    };
    const res = await runNativeSync();
    expect(res.ok).toBe(false);
    expect(res.message).toMatch(/cancel/i);
    // The request in flight finishes; nothing after it starts.
    expect(server.count('PUT')).toBeLessThan(3);
  });

  it('still refuses to upload plaintext when end-to-end encryption is on', async () => {
    setup({ 'A.md': 'tajne\n' });
    saveBrowserSyncConfig({
      provider: 'webdav',
      serverUrl: server.origin,
      remoteFolder: 'Brulion',
      username: 'jan',
      password: 'hasło',
      localFolder: '',
      e2eEnabled: true,
    });
    const res = await runNativeSync();
    expect(res.ok).toBe(false);
    expect(res.error).toMatch(/E2EE/);
    expect(server.requests).toEqual([]);
  });
});
