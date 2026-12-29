import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport } from './index';
import {
  browserPublishPreview,
  browserPublishStaticSite,
  browserRunExport,
  browserRunWebdavSync,
  getBrowserSyncConfig,
  saveBrowserSyncConfig,
} from './browserParity';
import {
  codeGitStatus,
  codePtySpawn,
  codeRepoSearch,
  docscanDetectCorners,
  pdfRenderPage,
  pickAndroidRingtone,
} from './nativeBridge';
import {
  __resetPwaRuntimeForTests,
  formatLocalIsoDate,
  startWebReminderWatcher,
} from './pwaRuntime';

function readBlobText(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(typeof reader.result === 'string' ? reader.result : '');
    reader.onerror = () => reject(new Error('Failed to read blob'));
    reader.readAsText(blob);
  });
}

describe('Deep Audit RPC & Browser Parity Regressions', () => {
  const origCreateObjectUrl = URL.createObjectURL;
  const origRevokeObjectUrl = URL.revokeObjectURL;

  beforeEach(() => {
    window.localStorage.clear();
    window.sessionStorage.clear();
  });

  afterEach(() => {
    URL.createObjectURL = origCreateObjectUrl;
    URL.revokeObjectURL = origRevokeObjectUrl;
    vi.restoreAllMocks();
    __resetPwaRuntimeForTests();
  });

  it('browserRunWebdavSync refuses to upload plaintext when e2eEnabled is true', async () => {
    const fetchSpy = vi.fn();
    vi.stubGlobal('fetch', fetchSpy);

    saveBrowserSyncConfig({
      provider: 'webdav',
      serverUrl: 'https://dav.example.org/notes',
      remoteFolder: '/brulion',
      username: 'jan',
      password: 'secret-password',
      localFolder: '',
      e2eEnabled: true,
    });

    const client = new BrulionClient(createMockTransport());
    const result = await browserRunWebdavSync(client);

    expect(result.ok).toBe(false);
    expect(result.encrypted).toBe(false);
    expect(result.error).toMatch(/E2E|encrypt|native/i);
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it('getBrowserSyncConfig reports hasPassword=false once session secret expires', () => {
    saveBrowserSyncConfig({
      provider: 'webdav',
      serverUrl: 'https://dav.example.org/notes',
      remoteFolder: '/brulion',
      username: 'jan',
      password: 'secret-password',
      localFolder: '',
    });
    expect(getBrowserSyncConfig().hasPassword).toBe(true);

    // Simulate new browser tab / restarted session where sessionStorage is cleared
    window.sessionStorage.clear();
    expect(getBrowserSyncConfig().hasPassword).toBe(false);
  });

  it('browserRunExport and browserPublishPreview honor pageIds, scope=page, and scope=tag', async () => {
    const client = new BrulionClient(createMockTransport());
    const tree = await client.call('tree.list', {});
    const allPages = tree.folders.flatMap((f) => f.pages);
    expect(allPages.length).toBeGreaterThan(2);

    let lastBlob: Blob | null = null;
    URL.createObjectURL = vi.fn((obj: Blob | MediaSource) => {
      lastBlob = obj as Blob;
      return 'blob:test-export';
    });
    URL.revokeObjectURL = vi.fn();
    const clickSpy = vi
      .spyOn(HTMLAnchorElement.prototype, 'click')
      .mockImplementation(() => {});

    const targetPage = allPages[0]!;
    const singleExport = await browserRunExport(
      {
        exporterId: 'html-single',
        destinationPath: 'out.html',
        pageIds: [targetPage.id],
      },
      client,
    );
    expect(singleExport.filesWritten).toBe(1);
    expect(clickSpy).toHaveBeenCalledTimes(1);
    expect(lastBlob).not.toBeNull();
    const html = await readBlobText(lastBlob!);
    expect(html).toContain(targetPage.title);
    const otherPage = allPages.find((p) => p.id !== targetPage.id && p.title !== targetPage.title);
    if (otherPage) {
      expect(html).not.toContain(`<h1>${otherPage.title}</h1>`);
    }

    const previewSingle = await browserPublishPreview(
      {
        scope: 'page',
        siteTitle: 'Single Page',
        includeAttachments: false,
        pageId: targetPage.id,
      },
      client,
    );
    expect(previewSingle.pageCount).toBe(1);
    expect(previewSingle.excludedCount).toBe(allPages.length - 1);

    const previewMissingTag = await browserPublishPreview(
      {
        scope: 'tag',
        siteTitle: 'Tag Filter',
        includeAttachments: false,
        tag: 'definitely-nonexistent-tag-xyz',
      },
      client,
    );
    expect(previewMissingTag.pageCount).toBe(0);
    expect(previewMissingTag.excludedCount).toBe(allPages.length);
  });

  it('browserPublishStaticSite embeds a working WebCrypto PBKDF2/AES-GCM unlock form for password-protected sites', async () => {
    const client = new BrulionClient(createMockTransport());
    const tree = await client.call('tree.list', {});
    const targetPage = tree.folders.flatMap((f) => f.pages)[0]!;

    let lastBlob: Blob | null = null;
    URL.createObjectURL = vi.fn((obj: Blob | MediaSource) => {
      lastBlob = obj as Blob;
      return 'blob:test-publish';
    });
    URL.revokeObjectURL = vi.fn();
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {});

    const res = await browserPublishStaticSite(
      {
        destinationDir: 'dist',
        scope: 'page',
        siteTitle: 'Locked Site',
        includeAttachments: false,
        pageId: targetPage.id,
        password: 'strong-passphrase-123',
        passwordHint: 'Test hint',
      },
      client,
    );

    expect(res.protected).toBe(true);
    expect(res.filesWritten).toBe(1);
    expect(lastBlob).not.toBeNull();
    const html = await readBlobText(lastBlob!);
    expect(html).toContain('PBKDF2');
    expect(html).toContain('AES-GCM');
    expect(html).toContain('<form');
    expect(html).not.toContain(targetPage.title);
  });

  it('pwaRuntime uses local YYYY-MM-DD instead of UTC toISOString near midnight', async () => {
    const fakeDate = {
      getFullYear: () => 2026,
      getMonth: () => 11,
      getDate: () => 13,
      getHours: () => 0,
      getMinutes: () => 30,
      toISOString: () => '2026-12-12T23:30:00.000Z',
    } as unknown as Date;

    expect(formatLocalIsoDate(fakeDate)).toBe('2026-12-13');
    expect(fakeDate.toISOString().slice(0, 10)).toBe('2026-12-12');

    const origUa = navigator.userAgent;
    Object.defineProperty(navigator, 'userAgent', {
      value: 'Mozilla/5.0 Chrome/120.0.0.0',
      configurable: true,
    });
    const origNotification = window.Notification;
    const notifSpy = vi.fn();
    class MockNotification {
      static permission: NotificationPermission = 'granted';
      constructor(title: string, opts?: NotificationOptions) {
        notifSpy(title, opts);
      }
    }
    vi.stubGlobal('Notification', MockNotification);

    const RealDate = Date;
    class LocalMidnightDate extends RealDate {
      constructor() {
        super('2026-12-12T23:30:00.000Z');
      }
      override getFullYear() {
        return 2026;
      }
      override getMonth() {
        return 11;
      }
      override getDate() {
        return 13;
      }
      override getHours() {
        return 0;
      }
      override getMinutes() {
        return 30;
      }
    }
    vi.stubGlobal('Date', LocalMidnightDate);

    const rangeCalls: Array<{ start: string; end: string }> = [];
    const client = {
      call: vi.fn(async (method: string, params: { start: string; end: string }) => {
        if (method === 'calendar.range') {
          rangeCalls.push(params);
          return {
            items: [
              {
                id: 'rem-midnight',
                kind: 'reminder',
                date: '2026-12-13',
                time: '00:15',
                title: 'Midnight local reminder',
                done: false,
              },
            ],
          };
        }
        return {};
      }),
    } as unknown as BrulionClient;

    __resetPwaRuntimeForTests({ notificationsEnabled: true });
    const stop = startWebReminderWatcher(client, 60_000);
    await new Promise((r) => setTimeout(r, 20));
    stop();

    Object.defineProperty(navigator, 'userAgent', { value: origUa, configurable: true });
    vi.stubGlobal('Notification', origNotification);
    vi.stubGlobal('Date', RealDate);

    expect(rangeCalls[0]).toEqual({ start: '2026-12-13', end: '2026-12-13' });
    expect(notifSpy).toHaveBeenCalledWith(
      'Midnight local reminder',
      expect.objectContaining({ body: '2026-12-13 00:15' }),
    );
  });

  it('startWebReminderWatcher redacts reminder title and time while App Lock is engaged', async () => {
    const notifSpy = vi.fn();
    const origNotification = globalThis.Notification;
    const origUa = navigator.userAgent;
    Object.defineProperty(navigator, 'userAgent', { value: 'Mozilla/5.0', configurable: true });
    vi.stubGlobal(
      'Notification',
      class FakeNotification {
        static permission: NotificationPermission = 'granted';
        onclick: (() => void) | null = null;
        constructor(title: string, opts?: NotificationOptions) {
          notifSpy(title, opts);
        }
        close() {}
      },
    );

    const RealDate = Date;
    class FixedLocalDate extends RealDate {
      override getFullYear() {
        return 2026;
      }
      override getMonth() {
        return 11;
      }
      override getDate() {
        return 13;
      }
      override getHours() {
        return 9;
      }
      override getMinutes() {
        return 30;
      }
    }
    vi.stubGlobal('Date', FixedLocalDate);

    const client = {
      call: vi.fn(async (method: string) => {
        if (method === 'lock.status') {
          return { locked: true, pinConfigured: true };
        }
        if (method === 'calendar.range') {
          return {
            items: [
              {
                id: 'rem-secret',
                kind: 'reminder',
                date: '2026-12-13',
                time: '09:15',
                title: 'Tajne spotkanie ąćęłńóśźż',
                done: false,
              },
            ],
          };
        }
        return {};
      }),
    } as unknown as BrulionClient;

    __resetPwaRuntimeForTests({ notificationsEnabled: true });
    const stop = startWebReminderWatcher(client, 60_000);
    await new Promise((r) => setTimeout(r, 20));
    stop();

    Object.defineProperty(navigator, 'userAgent', { value: origUa, configurable: true });
    vi.stubGlobal('Notification', origNotification);
    vi.stubGlobal('Date', RealDate);

    for (const [title, opts] of notifSpy.mock.calls) {
      expect(String(title)).not.toContain('Tajne spotkanie');
      expect(String(title)).not.toContain('ąćęłńóśźż');
      expect(String((opts as NotificationOptions | undefined)?.body ?? '')).not.toContain(
        'Tajne spotkanie',
      );
      expect(String((opts as NotificationOptions | undefined)?.body ?? '')).not.toContain('09:15');
    }
  });

  it('nativeBridge M10A exports return safe browser fallbacks without throwing in non-Tauri runtime', async () => {
    await expect(codePtySpawn({ projectId: 'p1' })).resolves.toMatchObject({
      running: false,
      sessionId: '',
      usesPty: false,
    });
    await expect(codeGitStatus('p1')).resolves.toMatchObject({ isGitRepo: false });
    await expect(codeRepoSearch({ projectId: 'p1', query: 'foo' })).resolves.toMatchObject({
      matches: [],
    });
    await expect(docscanDetectCorners('data:image/jpeg;base64,AAAA')).resolves.toMatchObject({
      detected: false,
    });
    await expect(pdfRenderPage('assets/a.pdf', 1)).resolves.toMatchObject({
      path: 'assets/a.pdf',
      page: 1,
      imageDataUrl: null,
      totalPages: 0,
    });
    await expect(pickAndroidRingtone('alarm')).resolves.toMatchObject({
      cancelled: true,
    });
    await expect(pickAndroidRingtone('alarm', undefined, { reset: true })).resolves.toMatchObject({
      mode: 'default',
      uri: '',
      cancelled: false,
    });
  });

  it('mock transport agents.send and agents.recordTurn persist and update all 10 PR #910 AgentThread fields', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));

    // 1. agents.send creates a thread persisting all send-supported ACP metadata fields
    const sent = await client.call('agents.send', {
      project: 'Projekt Żółć',
      model: 'Claude Code',
      mode: 'build',
      message: 'Sprawdź testy ąćęłńóśźż',
      acpAgentId: 'claude',
      acpSessionId: 'acp_sess_send_1',
      branch: 'brulion/zolc',
      envMode: 'worktree',
      notesAccess: true,
      targetDeviceId: 'dev-biuro',
      worktreePath: '/tmp/wt/projekt-zolc',
    });

    expect(sent.thread).toMatchObject({
      project: 'Projekt Żółć',
      model: 'Claude Code',
      mode: 'build',
      acpAgentId: 'claude',
      acpSessionId: 'acp_sess_send_1',
      branch: 'brulion/zolc',
      envMode: 'worktree',
      notesAccess: true,
      targetDeviceId: 'dev-biuro',
      worktreePath: '/tmp/wt/projekt-zolc',
    });

    // Updating an existing thread via agents.send updates/clears optional fields
    const sentUpdated = await client.call('agents.send', {
      threadId: sent.thread.id,
      acpAgentId: 'codex',
      acpSessionId: 'acp_sess_send_2',
      notesAccess: false,
      targetDeviceId: '',
    });
    expect(sentUpdated.thread.acpAgentId).toBe('codex');
    expect(sentUpdated.thread.acpSessionId).toBe('acp_sess_send_2');
    expect(sentUpdated.thread.notesAccess).toBe(false);
    expect(sentUpdated.thread.targetDeviceId).toBeUndefined();

    // 2. agents.recordTurn creates a delegated child thread persisting ALL 10 fields
    const recorded = await client.call('agents.recordTurn', {
      title: 'Podwątek żółć',
      project: 'Projekt Żółć',
      model: 'Codex',
      mode: 'build',
      userMessage: 'Przeanalizuj ąćęłńóśźż',
      assistantMessage: 'Gotowe',
      acpAgentId: 'codex',
      acpSessionId: 'acp_sess_child_1',
      branch: 'brulion/podwatek-zolc',
      branchLabel: 'Delegated → Codex',
      envMode: 'worktree',
      forkFromMessageId: 'msg-parent-7',
      notesAccess: true,
      parentThreadId: sent.thread.id,
      targetDeviceId: 'dev-dom',
      worktreePath: '/tmp/wt/podwatek-zolc',
    });

    expect(recorded.thread).toMatchObject({
      acpAgentId: 'codex',
      acpSessionId: 'acp_sess_child_1',
      branch: 'brulion/podwatek-zolc',
      branchLabel: 'Delegated → Codex',
      envMode: 'worktree',
      forkFromMessageId: 'msg-parent-7',
      notesAccess: true,
      parentThreadId: sent.thread.id,
      targetDeviceId: 'dev-dom',
      worktreePath: '/tmp/wt/podwatek-zolc',
    });

    // Updating existing thread via agents.recordTurn updates metadata & clears empty string
    const recUpdated = await client.call('agents.recordTurn', {
      threadId: recorded.thread.id,
      notesAccess: false,
      acpSessionId: 'acp_sess_child_2',
      branchLabel: 'Zaktualizowana etykieta żółć',
      worktreePath: '',
    });
    expect(recUpdated.thread.notesAccess).toBe(false);
    expect(recUpdated.thread.acpSessionId).toBe('acp_sess_child_2');
    expect(recUpdated.thread.branchLabel).toBe('Zaktualizowana etykieta żółć');
    expect(recUpdated.thread.worktreePath).toBeUndefined();

    // agents.list returns the persisted fields intact
    const listed = await client.call('agents.list', {});
    const foundChild = listed.threads.find((th) => th.id === recorded.thread.id);
    expect(foundChild).toMatchObject({
      acpAgentId: 'codex',
      acpSessionId: 'acp_sess_child_2',
      branch: 'brulion/podwatek-zolc',
      branchLabel: 'Zaktualizowana etykieta żółć',
      envMode: 'worktree',
      forkFromMessageId: 'msg-parent-7',
      notesAccess: false,
      parentThreadId: sent.thread.id,
      targetDeviceId: 'dev-dom',
    });
  });
});
