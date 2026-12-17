import { waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  BrulionClient,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { createNewPage } from '@/rpc/createNewPage';
import { createCaseTwinTransport } from '@/rpc/testCaseTwins';
import { useAppStore } from '@/store/appStore';
import { dispatchBrulionDeepLinkUrl, forgetHandledDeepLinks } from './useNativeAppEvents';

const OLD_NOTE = '---\ntags:\n  - archiwum\n---\n# żółć\r\n\r\nOryginalna treść: zażółć gęślą jaźń\n';

function createRecordingCaseTwinClient() {
  const base = createCaseTwinTransport();
  const calls: Array<{ method: RpcMethodName; params: unknown }> = [];
  const transport: RpcTransport = {
    kind: base.kind,
    call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });
      return base.call(method, params);
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  return { client: new BrulionClient(transport), calls };
}

async function pageTitled(client: BrulionClient, title: string) {
  const tree = await client.call('tree.list', {});
  const found = tree.folders.flatMap((f) => f.pages).find((p) => p.title === title);
  return found ? client.call('page.read', { pageId: found.id }) : null;
}

describe('brulion://new deep links never overwrite a case-twin note', () => {
  let client: BrulionClient;
  let calls: Array<{ method: RpcMethodName; params: unknown }>;

  beforeEach(async () => {
    window.localStorage.clear();
    useAppStore.getState().dispose();
    forgetHandledDeepLinks();
    const setup = createRecordingCaseTwinClient();
    client = setup.client;
    calls = setup.calls;
    await useAppStore.getState().bootstrap(client);
    await useAppStore.getState().navigate({ destination: 'journal' });
  });

  afterEach(() => {
    useAppStore.getState().dispose();
    forgetHandledDeepLinks();
    window.localStorage.clear();
  });

  it('keeps "żółć" byte-identical, writes content to "Żółć 2", and navigates to it', async () => {
    const existing = await client.call('page.create', { title: 'żółć' });
    await client.call('page.write', { pageId: existing.id, content: OLD_NOTE });
    const before = await client.call('page.read', { pageId: existing.id });

    const handled = dispatchBrulionDeepLinkUrl(
      `brulion://new?title=${encodeURIComponent('Żółć')}&content=${encodeURIComponent('nowe: ąćęłńóśźż')}`,
    );
    expect(handled).toBe(true);

    await waitFor(async () => {
      const created = await pageTitled(client, 'Żółć 2');
      expect(created?.content).toBe('nowe: ąćęłńóśźż');
    });

    const created = await pageTitled(client, 'Żółć 2');
    expect(created).not.toBeNull();
    expect(created?.id).not.toBe(existing.id);
    expect(created?.title).toBe('Żółć 2');
    expect(useAppStore.getState().activePage?.id).toBe(created?.id);
    expect(await client.call('page.read', { pageId: existing.id })).toEqual(before);
  });

  it('respects optional folder across case-twin retries and leaves existing note untouched', async () => {
    const existing = await client.call('page.create', {
      title: 'żółć',
      folderId: 'folder-projects',
    });
    await client.call('page.write', { pageId: existing.id, content: OLD_NOTE });
    const before = await client.call('page.read', { pageId: existing.id });
    calls.length = 0;

    const handled = dispatchBrulionDeepLinkUrl(
      `brulion://new?title=${encodeURIComponent('Żółć')}&folder=${encodeURIComponent('folder-projects')}&content=${encodeURIComponent('w folderze: gęślą jaźń')}`,
    );
    expect(handled).toBe(true);

    await waitFor(async () => {
      const created = await pageTitled(client, 'Żółć 2');
      expect(created?.content).toBe('w folderze: gęślą jaźń');
    });

    const created = await pageTitled(client, 'Żółć 2');
    expect(created?.folderId).toBe('folder-projects');
    expect(useAppStore.getState().activePage?.id).toBe(created?.id);
    expect(await client.call('page.read', { pageId: existing.id })).toEqual(before);

    const createCalls = calls
      .filter((call) => call.method === 'page.create')
      .map((call) => call.params as RpcParams<'page.create'>);
    expect(createCalls.length).toBeGreaterThanOrEqual(2);
    for (const params of createCalls) {
      expect(params.folderId).toBe('folder-projects');
    }
  });

  it('still creates a new numbered note when content is omitted on brulion://new', async () => {
    const existing = await client.call('page.create', { title: 'żółć' });
    await client.call('page.write', { pageId: existing.id, content: OLD_NOTE });
    const before = await client.call('page.read', { pageId: existing.id });

    const handled = dispatchBrulionDeepLinkUrl(
      `brulion://new?title=${encodeURIComponent('Żółć')}`,
    );
    expect(handled).toBe(true);

    await waitFor(async () => {
      const created = await pageTitled(client, 'Żółć 2');
      expect(created).not.toBeNull();
    });

    const created = await pageTitled(client, 'Żółć 2');
    expect(created?.id).not.toBe(existing.id);
    expect(useAppStore.getState().activePage?.id).toBe(created?.id);
    expect(await client.call('page.read', { pageId: existing.id })).toEqual(before);
  });

  it('surfaces a danger toast without unhandled rejection when 2..=100 are exhausted', async () => {
    const base = createCaseTwinTransport();
    const existing = await base.call('page.create', { title: 'żółć' });
    await base.call('page.write', { pageId: existing.id, content: OLD_NOTE });
    const before = await base.call('page.read', { pageId: existing.id });
    const writeCalls: unknown[] = [];

    const exhaustedTransport: RpcTransport = {
      kind: base.kind,
      subscribe: (listener) => base.subscribe(listener),
      call: async <M extends RpcMethodName>(
        method: M,
        params: RpcParams<M>,
      ): Promise<RpcResult<M>> => {
        if (method === 'page.create') {
          const read = await base.call('page.read', { pageId: existing.id });
          return { ...read, existing: true } as RpcResult<M>;
        }
        if (method === 'page.write') {
          writeCalls.push(params);
        }
        return base.call(method, params);
      },
    };

    const exhaustedClient = new BrulionClient(exhaustedTransport);
    await useAppStore.getState().bootstrap(exhaustedClient);
    await useAppStore.getState().navigate({ destination: 'journal' });

    const unhandled: unknown[] = [];
    const onUnhandled = (reason: unknown) => {
      unhandled.push(reason);
    };
    process.on('unhandledRejection', onUnhandled);
    try {
      const handled = dispatchBrulionDeepLinkUrl(
        `brulion://new?title=${encodeURIComponent('Żółć')}&content=${encodeURIComponent('nie powinno się zapisać')}`,
      );
      expect(handled).toBe(true);

      await waitFor(() => {
        expect(
          useAppStore
            .getState()
            .toasts.some((toast) => toast.tone === 'danger' && toast.message.includes('already exists')),
        ).toBe(true);
      });
    } finally {
      process.off('unhandledRejection', onUnhandled);
    }

    expect(unhandled).toEqual([]);
    expect(writeCalls).toEqual([]);
    expect(await base.call('page.read', { pageId: existing.id })).toEqual(before);
  });

  it('creates "Żółć" directly in the happy path when no case-twin exists', async () => {
    const handled = dispatchBrulionDeepLinkUrl(
      `brulion://new?title=${encodeURIComponent('Żółć')}&folder=${encodeURIComponent('folder-projects')}&content=${encodeURIComponent('świeża treść: ąćęłńóśźż')}`,
    );
    expect(handled).toBe(true);

    await waitFor(async () => {
      const created = await pageTitled(client, 'Żółć');
      expect(created?.content).toBe('świeża treść: ąćęłńóśźż');
    });

    const created = await pageTitled(client, 'Żółć');
    expect(created?.folderId).toBe('folder-projects');
    expect(useAppStore.getState().activePage?.id).toBe(created?.id);
    expect(await pageTitled(client, 'Żółć 2')).toBeNull();
  });

  it('createNewPage passes folderId on every retry across 2..=100', async () => {
    const existing1 = await client.call('page.create', {
      title: 'żółć',
      folderId: 'folder-projects',
    });
    const existing2 = await client.call('page.create', {
      title: 'żółć 2',
      folderId: 'folder-projects',
    });
    await client.call('page.write', { pageId: existing1.id, content: OLD_NOTE });
    await client.call('page.write', { pageId: existing2.id, content: OLD_NOTE });
    calls.length = 0;

    const created = await createNewPage(client, 'Żółć', 'folder-projects');

    expect(created.title).toBe('Żółć 3');
    expect(created.folderId).toBe('folder-projects');

    const createCalls = calls
      .filter((call) => call.method === 'page.create')
      .map((call) => call.params as RpcParams<'page.create'>);
    expect(createCalls).toEqual([
      { title: 'Żółć', folderId: 'folder-projects' },
      { title: 'Żółć 2', folderId: 'folder-projects' },
      { title: 'Żółć 3', folderId: 'folder-projects' },
    ]);
  });

  it('numbers fallback title cleanly when brulion://new omits title and a lowercase twin exists', async () => {
    const existing = await client.call('page.create', { title: 'bez tytułu' });
    await client.call('page.write', { pageId: existing.id, content: OLD_NOTE });
    const before = await client.call('page.read', { pageId: existing.id });

    const handled = dispatchBrulionDeepLinkUrl(
      `brulion://new?content=${encodeURIComponent('bez tytułu treść: ąćęłńóśźż')}`,
    );
    expect(handled).toBe(true);

    await waitFor(async () => {
      const created = await pageTitled(client, 'bez tytułu 2');
      expect(created?.content).toBe('bez tytułu treść: ąćęłńóśźż');
    });

    expect(await client.call('page.read', { pageId: existing.id })).toEqual(before);
  });
});
