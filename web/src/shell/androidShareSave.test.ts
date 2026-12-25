import { describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type RpcTransport,
} from '@/rpc';
import { createCaseTwinTransport } from '@/rpc/testCaseTwins';
import type { AndroidShareSaveRequest } from './AndroidShareSheet';
import { saveShareToVault, ShareEmptyError, undoShareSave } from './androidShareSave';

const SHARED = 'Udostępnione: zażółć gęślą jaźń';

function request(target: AndroidShareSaveRequest['target'], text = SHARED): AndroidShareSaveRequest {
  return { target, title: 'Udostępniona notatka', text, files: [] };
}

/** A mock transport that records every call and can fail chosen methods. */
function recordingClient(fail: Partial<Record<string, RpcCallError>> = {}) {
  const inner = createMockTransport();
  const calls: { method: string; params: unknown }[] = [];
  const transport: RpcTransport = {
    kind: 'mock',
    call: async (method, params) => {
      calls.push({ method, params });
      const err = fail[method];
      if (err) throw err;
      return inner.call(method, params);
    },
    subscribe: (listener) => inner.subscribe(listener),
  };
  return { client: new BrulionClient(transport), calls };
}

const deps = (currentPage: { id: string; title: string } | null = null) => ({
  currentPage,
  formatBody: async () => SHARED,
  fallbackTitle: 'Bez tytułu',
  lockedMessage: (page: string) => `Zablokowana: ${page}`,
  today: '2026-12-07',
});

describe('Android share: saving through the backend, never over newer text', () => {
  it('appends to the current note as it is now, not as the store last read it', async () => {
    const { client } = recordingClient();
    const stale = await client.call('page.read', { pageId: 'page-nocny2' });
    // Typed after the store read the note (the page view was not showing).
    const typed = `${stale.content.trimEnd()}\n- Dopisane później: źdźbło\n`;
    await client.call('page.write', { pageId: 'page-nocny2', content: typed });

    const saved = await saveShareToVault(
      client,
      request('currentPage'),
      deps({ id: stale.id, title: stale.title }),
    );
    const now = await client.call('page.read', { pageId: 'page-nocny2' });
    expect(now.content).toBe(`${typed.trimEnd()}\n\n${SHARED}\n`);
    expect(saved.pageId).toBe('page-nocny2');
  });

  it('appends a bullet to an existing journal day', async () => {
    const { client } = recordingClient();
    const before = await client.call('page.read', { pageId: 'journal-2026-12-07' });
    await saveShareToVault(client, request('journal'), deps());
    const now = await client.call('page.read', { pageId: 'journal-2026-12-07' });
    expect(now.content).toBe(`${before.content.trimEnd()}\n- ${SHARED}\n`);
  });

  it('never writes the journal day when its note cannot be read', async () => {
    const readFails = new RpcCallError('Cannot read the note', 'io_error');
    const { client, calls } = recordingClient({ 'page.read': readFails, 'page.append': readFails });
    const before = await createMockTransport().call('page.read', { pageId: 'journal-2026-12-07' });

    await expect(saveShareToVault(client, request('journal'), deps())).rejects.toThrow(
      'Cannot read the note',
    );
    expect(calls.map((c) => c.method)).not.toContain('page.write');
    // The day keeps what it had (the inner mock was never written).
    expect(before.content.length).toBeGreaterThan(0);
  });

  it('Undo takes out only the shared text and keeps what was typed since', async () => {
    const { client } = recordingClient();
    const before = await client.call('page.read', { pageId: 'page-nocny2' });
    const saved = await saveShareToVault(
      client,
      request('currentPage'),
      deps({ id: 'page-nocny2', title: before.title }),
    );
    const afterShare = await client.call('page.read', { pageId: 'page-nocny2' });
    await client.call('page.write', {
      pageId: 'page-nocny2',
      content: `${afterShare.content}\nWpisane po udostępnieniu\n`,
    });

    expect(await undoShareSave(client, saved)).toBe('undone');
    const now = await client.call('page.read', { pageId: 'page-nocny2' });
    expect(now.content).not.toContain(SHARED);
    expect(now.content).toContain('Wpisane po udostępnieniu');
    expect(now.content.startsWith(before.content.trimEnd())).toBe(true);
  });

  it('Undo refuses when the shared text itself was edited, and writes nothing', async () => {
    const { client } = recordingClient();
    const saved = await saveShareToVault(
      client,
      request('currentPage'),
      deps({ id: 'page-nocny2', title: 'Nocny 2' }),
    );
    const afterShare = await client.call('page.read', { pageId: 'page-nocny2' });
    const edited = afterShare.content.replace('gęślą', 'GĘŚLĄ');
    await client.call('page.write', { pageId: 'page-nocny2', content: edited });

    expect(await undoShareSave(client, saved)).toBe('changed');
    const now = await client.call('page.read', { pageId: 'page-nocny2' });
    expect(now.content).toBe(edited);
  });

  it('a journal day started by the share is deleted again by Undo', async () => {
    const { client } = recordingClient();
    const saved = await saveShareToVault(client, request('journal'), {
      ...deps(),
      today: '2026-12-08',
    });
    expect(saved.undo.deleteIfRestoredTo).toBe('');
    const day = await client.call('page.read', { pageId: 'journal-2026-12-08' });
    expect(day.unwritten).toBeUndefined();
    expect(day.content).toBe(`- ${SHARED}\n`);

    expect(await undoShareSave(client, saved)).toBe('undone');
    const after = await client.call('page.read', { pageId: 'journal-2026-12-08' });
    expect(after.unwritten).toBe(true);
  });

  it('a new note keeps what was typed into it when the share is undone', async () => {
    const { client } = recordingClient();
    const saved = await saveShareToVault(client, request('newPage'), deps());
    const page = await client.call('page.read', { pageId: saved.pageId });
    expect(page.content).toBe(SHARED);
    await client.call('page.write', {
      pageId: saved.pageId,
      content: `${SHARED}\nMoja notatka\n`,
    });
    expect(await undoShareSave(client, saved)).toBe('undone');
    const after = await client.call('page.read', { pageId: saved.pageId });
    expect(after.content).toBe('Moja notatka\n');
  });

  it('an untouched new note is deleted by Undo', async () => {
    const { client } = recordingClient();
    const saved = await saveShareToVault(client, request('newPage'), deps());
    expect(await undoShareSave(client, saved)).toBe('undone');
    await expect(client.call('page.read', { pageId: saved.pageId })).rejects.toThrow();
  });

  it('copies no file for a current page that is encrypted and locked', async () => {
    const { client } = recordingClient();
    const formatBody = vi.fn(async () => SHARED);
    const page = { id: 'page-secret.mdenc', title: 'Sejf żółty' };
    await expect(
      saveShareToVault(client, request('currentPage'), { ...deps(page), formatBody }),
    ).rejects.toThrow('Zablokowana: Sejf żółty');
    expect(formatBody).not.toHaveBeenCalled();
  });

  it('asks for the files with the current page that takes their links', async () => {
    const { client } = recordingClient();
    const formatBody = vi.fn(async () => SHARED);
    const page = { id: 'page-nocny2', title: 'Nocny 2' };
    await saveShareToVault(client, request('currentPage'), { ...deps(page), formatBody });
    expect(formatBody).toHaveBeenCalledWith(page.id);
  });

  it('refuses an empty share without writing', async () => {
    const { client, calls } = recordingClient();
    await expect(
      saveShareToVault(client, request('currentPage', ''), {
        ...deps({ id: 'page-nocny2', title: 'Nocny 2' }),
        formatBody: async () => '',
      }),
    ).rejects.toBeInstanceOf(ShareEmptyError);
    expect(calls.map((c) => c.method)).not.toContain('page.append');
  });
});

describe('Android share: "new note" never lands in a note already there', () => {
  async function withNote(title: string, content: string) {
    const client = new BrulionClient(createCaseTwinTransport());
    const made = await client.call('page.create', { title });
    await client.call('page.write', { pageId: made.id, content });
    return { client, id: made.id };
  }
  const share = (client: BrulionClient, title: string) =>
    saveShareToVault(client, { target: 'newPage', title, text: SHARED, files: [] }, deps());

  it.each([
    ['Zakupy', 'zakupy'],
    ['Żółć', 'żółć'],
    ['Zakupy', 'Zakupy'],
  ])('keeps %s when the share is named %s', async (existing, asked) => {
    const { client, id } = await withNote(existing, '- jabłka\n');

    const saved = await share(client, asked);
    expect(saved.pageId).not.toBe(id);
    expect((await client.call('page.read', { pageId: id })).content).toBe('- jabłka\n');
    const made = await client.call('page.read', { pageId: saved.pageId });
    expect(made.content).toBe(SHARED);
    expect(made.title).toBe(`${asked} 2`);

    expect(await undoShareSave(client, saved)).toBe('undone');
    expect((await client.call('page.read', { pageId: id })).content).toBe('- jabłka\n');
  });

  it('passes over a numbered twin as well', async () => {
    const { client } = await withNote('Zakupy', '- jabłka\n');
    const second = await client.call('page.create', { title: 'Zakupy 2' });
    await client.call('page.write', { pageId: second.id, content: '- gruszki\n' });

    const saved = await share(client, 'zakupy.md');
    expect(saved.title).toBe('zakupy 3');
    expect((await client.call('page.read', { pageId: second.id })).content).toBe('- gruszki\n');
  });

  it('writes nothing when every name it tries is taken', async () => {
    const { client: inner, id } = await withNote('Zakupy', '- jabłka\n');
    const existing = { ...(await inner.call('page.read', { pageId: id })), existing: true };
    const methods: string[] = [];
    const client = new BrulionClient({
      kind: 'mock',
      subscribe: () => () => {},
      call: async (method) => {
        methods.push(method);
        return existing as never;
      },
    });

    await expect(share(client, 'zakupy')).rejects.toThrow('Nothing was written');
    expect(methods).not.toContain('page.write');
  });
});
