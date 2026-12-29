import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  browserImportTextFiles,
  browserSendAiMessage,
  browserTestCaldavConnection,
  browserTestGithubConnection,
  getBrowserAiConfig,
  getBrowserCaldavConfig,
  getBrowserGithubConfig,
  saveBrowserAiConfig,
  saveBrowserCaldavConfig,
  saveBrowserGithubConfig,
} from './browserParity';
import { BrulionClient } from './client';
import type {
  SaveAiConfigPayload,
  SaveCalDavAccountPayload,
  SaveCalDavConfigPayload,
  SaveGitHubConfigPayload,
} from './nativeBridge';
import { createCaseTwinTransport } from './testCaseTwins';

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('browser import never writes over a note already there', () => {
  it.each([
    ['Zakupy', 'zakupy'],
    ['Żółć', 'żółć'],
    ['Zakupy', 'Zakupy'],
  ])('keeps %s when the imported file is %s.md', async (existing, imported) => {
    const client = new BrulionClient(createCaseTwinTransport());
    const made = await client.call('page.create', { title: existing });
    await client.call('page.write', { pageId: made.id, content: '- jabłka\n' });

    const res = await browserImportTextFiles(
      [{ name: `${imported}.md`, content: '- z importu\n' }],
      client,
    );

    expect((await client.call('page.read', { pageId: made.id })).content).toBe('- jabłka\n');
    expect(res.importedPages).toBe(1);
    expect(res.samplePaths).toEqual([`${imported} 2.md`]);
    const tree = await client.call('tree.list', {});
    const added = tree.folders.flatMap((f) => f.pages).find((p) => p.title === `${imported} 2`);
    expect((await client.call('page.read', { pageId: added!.id })).content).toBe('- z importu\n');
  });

  it.each([
    ['Dom.mdenc', 'Dom.md', undefined, ''],
    ['DOM.mdenc', 'dom.md', undefined, ''],
    ['Dom.encrypted', 'Dom.md', undefined, ''],
    ['Dom.md.encrypted', 'Dom.md', undefined, ''],
    ['Z\u0307o\u0301\u0142w.mdenc', 'Żółw.md', undefined, ''],
    ['Żółw.mdenc', 'Z\u0307o\u0301\u0142w.md', undefined, ''],
    ['journals/2026-12-24.mdenc', '2026-12-24.md', 'journals', ''],
    ['Journals/2026_12_24.mdenc', '2026-12-24.md', 'journals', ''],
    ['journals/2026-12-24.mdenc', '2026-12-24.md', undefined, 'journals'],
    ['journals/2026-12-24.md.encrypted', '2026-12-24.md', undefined, 'journals'],
  ])(
    'skips %s when importing %s (targetFolder=%s, newPagesFolder=%s) and writes no plain sibling',
    async (encryptedId, importName, targetFolder, newPagesFolder) => {
      const createdCalls: unknown[] = [];
      const writeCalls: unknown[] = [];
      const folderOf = encryptedId.includes('/') ? encryptedId.slice(0, encryptedId.lastIndexOf('/')) : '';
      const client = new BrulionClient({
        kind: 'mock',
        subscribe: () => () => {},
        call: async (method, params) => {
          if (method === 'vault.getConfig') {
            return {
              journalsFolder: 'journals',
              newPagesFolder,
              templatesFolder: 'templates',
              attachmentsFolder: 'attachments',
              journalFileFormat: 'yyyy-MM-dd',
            } as never;
          }
          if (method === 'tree.list') {
            return {
              folders: [
                {
                  id: folderOf || 'root',
                  name: folderOf || 'Root',
                  pageCount: 1,
                  pages: [
                    {
                      id: encryptedId,
                      title: encryptedId.split('/').pop()!.replace(/\.(mdenc|encrypted)$/i, ''),
                      folderId: folderOf || 'root',
                      folderName: folderOf || 'Root',
                      updatedAt: 'now',
                      openTasks: 0,
                      overdueTasks: 0,
                      encrypted: true,
                    },
                  ],
                },
              ],
              favorites: [],
              recent: [],
              totalPages: 1,
              openTasks: 0,
              overdueTasks: 0,
            } as never;
          }
          if (method === 'page.create') {
            createdCalls.push(params);
            const p = params as { title?: string; folderId?: string };
            const title = p.title ?? 'Untitled';
            const id = p.folderId ? `${p.folderId}/${title}.md` : `${title}.md`;
            return { id, title, content: '' } as never;
          }
          if (method === 'page.write') {
            writeCalls.push(params);
            return { ok: true } as never;
          }
          throw new Error(`Unexpected RPC: ${method}`);
        },
      });

      for (const dryRun of [false, true]) {
        const res = await browserImportTextFiles(
          [{ name: importName, content: '- jawna treść\n' }],
          client,
          { ...(targetFolder ? { targetFolder } : {}), dryRun },
        );
        expect(res.importedPages, `dryRun=${dryRun}`).toBe(0);
        expect(res.skipped, `dryRun=${dryRun}`).toBe(1);
        expect(res.samplePaths, `dryRun=${dryRun}`).toEqual([]);
        expect(res.warnings.length, `dryRun=${dryRun}`).toBe(1);
        expect(res.warnings[0]).toContain(encryptedId);
      }
      expect(createdCalls).toEqual([]);
      expect(writeCalls).toEqual([]);
    },
  );
});

describe('browser AI: the stored API key stays with its provider and server', () => {
  const anthropic: SaveAiConfigPayload = {
    provider: 'anthropic',
    baseUrl: '',
    model: 'claude-sonnet-4-5',
    apiKey: 'sk-ant-secret',
    systemPrompt: '',
  };

  /** The key headers of the requests sent by one message. */
  async function sentKeys(override?: SaveAiConfigPayload): Promise<string> {
    const fetchSpy = vi
      .spyOn(globalThis, 'fetch')
      .mockImplementation(async () => new Response('{}', { status: 200 }));
    await browserSendAiMessage({ messages: [{ role: 'user', text: 'Zażółć' }] }, override);
    const headers = JSON.stringify(fetchSpy.mock.calls.map(([, init]) => init?.headers));
    fetchSpy.mockRestore();
    return headers;
  }

  it.each(['', 'https://api.anthropic.com', 'https://API.anthropic.com:443/v1'])(
    'keeps it when only the model, prompt or path change (%s)',
    async (baseUrl) => {
      saveBrowserAiConfig(anthropic);
      const next = saveBrowserAiConfig({
        ...anthropic,
        baseUrl,
        model: 'inny-model',
        systemPrompt: 'Po polsku.',
        apiKey: null,
      });
      expect(next.hasApiKey).toBe(true);
      expect(await sentKeys()).toContain('sk-ant-secret');
    },
  );

  const moves: [SaveAiConfigPayload['provider'], string][] = [
    ['openai', ''],
    ['openai', 'http://localhost:11434/v1'],
    ['none', ''],
    ['anthropic', 'http://api.anthropic.com'],
    ['anthropic', 'https://api.anthropic.com:8443'],
    ['anthropic', 'https://api.anthropic.com.żółć.pl'],
    ['anthropic', 'nie adres'],
  ];

  it.each(moves)('drops it on a change to %s %s', async (provider, baseUrl) => {
    for (const apiKey of [null, '  ']) {
      saveBrowserAiConfig(anthropic);
      const next = saveBrowserAiConfig({ ...anthropic, provider, baseUrl, apiKey });
      expect(next.hasApiKey).toBe(false);
      expect(getBrowserAiConfig().hasApiKey).toBe(false);
      expect(await sentKeys()).not.toContain('sk-ant-secret');
    }
    // Going back does not bring it back.
    expect(saveBrowserAiConfig({ ...anthropic, apiKey: null }).hasApiKey).toBe(false);
  });

  it('takes a new key given with the new server', async () => {
    saveBrowserAiConfig(anthropic);
    const next = saveBrowserAiConfig({
      ...anthropic,
      provider: 'openai',
      baseUrl: 'http://localhost:11434/v1',
      apiKey: ' sk-nowy ',
    });
    expect(next.hasApiKey).toBe(true);
    expect(await sentKeys()).toContain('Bearer sk-nowy"');
  });

  it('does not send it to the server of an unsaved config under test', async () => {
    saveBrowserAiConfig(anthropic);
    const unsaved: SaveAiConfigPayload = {
      ...anthropic,
      provider: 'openai',
      baseUrl: 'http://zly.example/v1',
      apiKey: null,
    };
    expect(await sentKeys(unsaved)).not.toContain('sk-ant-secret');
    expect(await sentKeys({ ...anthropic, apiKey: null })).toContain('sk-ant-secret');
  });

  it('does not send it after another tab moved the config to another server', async () => {
    saveBrowserAiConfig(anthropic);
    // The config is shared by all tabs, the key is this tab's session.
    localStorage.setItem(
      'brulion:browser-ai-cfg',
      JSON.stringify({ provider: 'openai', baseUrl: 'http://inny.example/v1', model: 'm' }),
    );
    expect(getBrowserAiConfig().hasApiKey).toBe(false);
    expect(await sentKeys()).not.toContain('sk-ant-secret');
  });
});

/** The addresses and headers of the requests made by `run`. */
async function requestsOf(run: () => Promise<unknown>): Promise<string> {
  const fetchSpy = vi
    .spyOn(globalThis, 'fetch')
    .mockImplementation(async () => new Response('{}', { status: 200 }));
  await run();
  const sent = JSON.stringify(fetchSpy.mock.calls.map(([url, init]) => [url, init?.headers]));
  fetchSpy.mockRestore();
  return sent;
}

describe.each([
  {
    hostKind: 'github',
    server: 'https://api.github.com',
    samePlace: ['', 'https://API.github.com:443/'],
  },
  {
    hostKind: 'gitlab',
    server: 'https://gitlab.com',
    samePlace: ['', 'https://GitLab.com:443/api/v4', 'https://api.github.com'],
  },
  {
    hostKind: 'forgejo',
    server: 'https://codeberg.org',
    samePlace: ['', 'https://Codeberg.org:443/api/v1', 'https://api.github.com'],
  },
] as const)('browser $hostKind: the stored token stays with its host', (host) => {
  const given: SaveGitHubConfigPayload = {
    hostKind: host.hostKind,
    apiBaseUrl: host.server,
    owner: 'jan',
    repo: 'notatki',
    branch: 'main',
    subdir: '',
    token: 'ghp-secret',
  };
  const kept = { ...given, token: null };
  const test = (payload?: SaveGitHubConfigPayload) =>
    requestsOf(() => browserTestGithubConnection(payload));

  it.each(host.samePlace)('keeps it when the server stays (%s)', async (apiBaseUrl) => {
    saveBrowserGithubConfig(given);
    const next = saveBrowserGithubConfig({
      ...kept,
      apiBaseUrl,
      repo: 'zażółć',
      branch: 'gęśla',
      subdir: 'jaźń',
      autoPullOnOpen: true,
      commitAuthorName: 'Łukasz',
    });
    expect(next.hasToken).toBe(true);
    expect(getBrowserGithubConfig().hasToken).toBe(true);
    const sent = await test();
    expect(sent).toContain('ghp-secret');
    expect(new URL(JSON.parse(sent)[0][0]).origin).toBe(host.server);
  });

  const moves: Partial<SaveGitHubConfigPayload>[] = [
    { apiBaseUrl: host.server.replace('https:', 'http:') },
    { apiBaseUrl: `${host.server}:8443` },
    { apiBaseUrl: `${host.server}.żółć.pl` },
    { apiBaseUrl: 'https://zly.example' },
    { apiBaseUrl: 'nie adres' },
    { apiBaseUrl: 'https://' },
    { hostKind: host.hostKind === 'gitlab' ? 'forgejo' : 'gitlab' },
  ];

  it.each(moves)('drops it on a change to %o', async (change) => {
    for (const token of [null, '  ']) {
      saveBrowserGithubConfig(given);
      const next = saveBrowserGithubConfig({ ...given, ...change, token });
      expect(next.hasToken).toBe(false);
      expect(getBrowserGithubConfig().hasToken).toBe(false);
      expect(await test()).not.toContain('ghp-secret');
    }
    // Going back does not bring it back.
    expect(saveBrowserGithubConfig(kept).hasToken).toBe(false);
  });

  it.each(moves)('does not send it to an unsaved %o under test', async (change) => {
    saveBrowserGithubConfig(given);
    expect(await test({ ...kept, ...change })).not.toContain('ghp-secret');
    // The test stored nothing.
    expect(await test(kept)).toContain('ghp-secret');
  });

  it('takes a new token given with the new server', async () => {
    saveBrowserGithubConfig(given);
    const moved = { ...given, apiBaseUrl: 'https://git.łąka.example', token: 'ghp-nowy' };
    expect(await test(moved)).toContain('ghp-nowy');
    expect(saveBrowserGithubConfig(moved).hasToken).toBe(true);
    expect(await test()).toContain('ghp-nowy');
  });

  it('forgets it when asked to', async () => {
    saveBrowserGithubConfig(given);
    expect(await test({ ...kept, clearToken: true })).not.toContain('ghp-secret');
    expect(saveBrowserGithubConfig({ ...kept, clearToken: true }).hasToken).toBe(false);
  });

  it('keeps a token stored before its host was with the saved server', async () => {
    saveBrowserGithubConfig(given);
    localStorage.clear();
    sessionStorage.clear();
    localStorage.setItem('brulion:browser-gh-cfg', JSON.stringify(given));
    localStorage.setItem('brulion:browser-gh-secret', 'ghp-dawny');
    expect(await test({ ...kept, apiBaseUrl: 'https://zly.example' })).not.toContain('ghp-dawny');
    expect(getBrowserGithubConfig().hasToken).toBe(true);
    expect(saveBrowserGithubConfig({ ...kept, branch: 'inna' }).hasToken).toBe(true);
    expect(await test()).toContain('ghp-dawny');
  });

  it('does not send it after another tab moved the config to another server', async () => {
    saveBrowserGithubConfig(given);
    for (const stored of ['as saved now', 'as saved before the host was']) {
      // The config is shared by all tabs, the token is this tab's session.
      localStorage.clear();
      localStorage.setItem(
        'brulion:browser-gh-cfg',
        JSON.stringify({ ...given, apiBaseUrl: 'https://inny.example' }),
      );
      if (stored === 'as saved before the host was') {
        sessionStorage.clear();
        sessionStorage.setItem('brulion:browser-gh-secret', 'ghp-secret');
      }
      expect(getBrowserGithubConfig().hasToken, stored).toBe(false);
      expect(await test(), stored).not.toContain('ghp-secret');
    }
  });
});

describe.each(['primary', 'extra'] as const)(
  'browser CalDAV (%s account): the stored password stays with its server',
  (which) => {
    const account: SaveCalDavAccountPayload = {
      id: 'praca-łódź',
      label: 'Praca — Łódź',
      serverUrl: 'https://cal.example.com/dav/',
      username: 'żaneta',
      password: 'hasło-tajne',
      calendarUrl: '',
      taskListUrl: '',
      syncTasksBidirectional: false,
    };
    const wire = `Basic ${Buffer.from('żaneta:hasło-tajne').toString('base64')}`;
    const primary = which === 'primary';
    const nothing: SaveCalDavConfigPayload = {
      enabled: true,
      serverUrl: '',
      username: '',
      calendarUrl: '',
      taskListUrl: '',
      icsFeedUrls: [],
      syncTasksBidirectional: false,
    };
    const save = (change: Partial<SaveCalDavAccountPayload> = {}) => {
      const next = { ...account, ...change };
      return saveBrowserCaldavConfig(
        primary ? { ...nothing, ...next } : { ...nothing, extraAccounts: [next] },
      );
    };
    const stored = () =>
      primary
        ? getBrowserCaldavConfig().hasPassword
        : getBrowserCaldavConfig().extraAccounts[0]!.hasPassword;
    /** The requests of a connection test of this account, as the settings card asks for it. */
    const test = (change: Partial<SaveCalDavAccountPayload> = {}) => {
      const next = { ...account, password: null, ...change };
      return requestsOf(() =>
        browserTestCaldavConnection({
          ...nothing,
          ...next,
          ...(primary ? {} : { accountId: account.id }),
        }),
      );
    };

    it.each(['https://cal.example.com/dav/', 'https://CAL.example.com:443/inne/ścieżki'])(
      'keeps it when the server stays (%s)',
      async (serverUrl) => {
        save();
        save({
          password: null,
          serverUrl,
          label: 'Dom — Gdańsk',
          calendarName: 'Święta',
          syncTasksBidirectional: true,
        });
        expect(stored()).toBe(true);
        expect(await test({ serverUrl })).toContain(wire);
      },
    );

    const moves = [
      'http://cal.example.com/dav/',
      'https://cal.example.com:8443/dav/',
      'https://cal.example.com.żółć.pl/dav/',
      'https://zly.example',
      'nie adres',
      'https://',
      '',
    ];

    it.each(moves)('drops it on a change of server to "%s"', async (serverUrl) => {
      for (const password of [null, '']) {
        save();
        save({ serverUrl, password, calendarUrl: 'x' });
        expect(stored()).toBe(false);
        expect(await test({ serverUrl })).not.toContain(wire);
      }
      // Going back does not bring it back.
      save({ password: null });
      expect(stored()).toBe(false);
    });

    it.each(moves)('does not send it to an unsaved "%s" under test', async (serverUrl) => {
      save();
      expect(await test({ serverUrl })).not.toContain(wire);
      expect(await test()).toContain(wire);
    });

    it('takes a new password given with the new server', async () => {
      save();
      const moved = { serverUrl: 'https://dav.łąka.example', password: 'nowe' };
      const nowe = Buffer.from('żaneta:nowe').toString('base64');
      expect(await test(moved)).toContain(nowe);
      save(moved);
      expect(stored()).toBe(true);
      expect(await test({ serverUrl: moved.serverUrl })).toContain(nowe);
    });

    it('forgets it when asked to', async () => {
      save();
      expect(await test({ clearPassword: true })).not.toContain(wire);
      save({ password: null, clearPassword: true });
      expect(stored()).toBe(false);
    });

    it('keeps a password stored before its server was with the saved server', async () => {
      save();
      const config = localStorage.getItem('brulion:browser-caldav-cfg')!;
      localStorage.clear();
      sessionStorage.clear();
      localStorage.setItem('brulion:browser-caldav-cfg', config);
      localStorage.setItem(
        primary
          ? 'brulion:browser-caldav-secret'
          : `brulion:browser-caldav-extra-secret:${account.id}`,
        'hasło-tajne',
      );
      expect(await test({ serverUrl: 'https://zly.example' })).not.toContain(wire);
      save({ password: null, label: 'Dom' });
      expect(stored()).toBe(true);
      expect(await test()).toContain(wire);
    });
  },
);

describe('browser CalDAV: each account has its own password', () => {
  it('does not send the primary password to the server of an extra account', async () => {
    saveBrowserCaldavConfig({
      enabled: true,
      serverUrl: 'https://cal.example.com/dav/',
      username: 'żaneta',
      password: 'hasło-główne',
      calendarUrl: '',
      taskListUrl: '',
      icsFeedUrls: [],
      syncTasksBidirectional: false,
    });
    const sent = await requestsOf(() =>
      browserTestCaldavConnection({
        enabled: true,
        serverUrl: 'https://inny.example/dav/',
        username: 'żaneta',
        password: null,
        calendarUrl: '',
        taskListUrl: '',
        icsFeedUrls: [],
        syncTasksBidirectional: false,
        accountId: 'a-nowe',
      }),
    );
    expect(sent).toContain('inny.example');
    expect(sent).not.toContain('Basic');
  });
});
