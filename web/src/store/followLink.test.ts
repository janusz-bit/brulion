import { afterEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';

async function bootstrapped() {
  const client = new BrulionClient(createMockTransport({ language: 'pl' }));
  await useAppStore.getState().bootstrap(client);
  const call = vi.spyOn(client, 'call');
  return { client, call };
}

const treePages = () => useAppStore.getState().tree?.folders.flatMap((f) => f.pages) ?? [];
const followLinkCalls = (call: { mock: { calls: readonly (readonly unknown[])[] } }) =>
  call.mock.calls.filter(([method]) => method === 'page.followLink');

describe('appStore.followLink: a clicked [[link]] opens its page or a new empty one', () => {
  afterEach(() => {
    useAppStore.getState().dispose();
  });

  it('opens a page the tree knows without asking the backend', async () => {
    const { call } = await bootstrapped();

    await useAppStore.getState().followLink('NOCNY 2 — ZAŁOŻENIA#Kolory|zasady');

    expect(useAppStore.getState().activePageId).toBe('page-nocny2');
    expect(followLinkCalls(call)).toHaveLength(0);
  });

  it('creates an empty page for a link to a page that does not exist, then reuses it', async () => {
    const { call } = await bootstrapped();
    const pagesBefore = treePages().length;

    await useAppStore.getState().followLink('Żółw zielony ąćęłńóśźż#Plan|żółw', {
      fromPageId: 'page-nocny2',
      origin: {
        title: 'Nocny 2 — założenia',
        target: { destination: 'page', pageId: 'page-nocny2' },
        fromLink: true,
      },
    });

    // The backend gets the page part only, with the note the link is written in.
    expect(followLinkCalls(call)).toEqual([
      ['page.followLink', { target: 'Żółw zielony ąćęłńóśźż', fromPageId: 'page-nocny2' }],
    ]);
    const created = useAppStore.getState().activePage;
    expect(created?.title).toBe('Żółw zielony ąćęłńóśźż');
    expect(created?.blocks.every((block) => block.text.trim() === '')).toBe(true);
    expect(treePages().some((p) => p.id === created?.id)).toBe(true);
    expect(treePages()).toHaveLength(pagesBefore + 1);

    // Following the same link again (other letter case) opens that page: no duplicate.
    await useAppStore.getState().openPage('page-nocny2');
    await useAppStore.getState().followLink('żółw ZIELONY ĄĆĘŁŃÓŚŹŻ');
    expect(useAppStore.getState().activePageId).toBe(created?.id);
    expect(treePages()).toHaveLength(pagesBefore + 1);
    expect(followLinkCalls(call)).toHaveLength(1);
  });

  it('leaves same-page headings, blank targets and attachments alone', async () => {
    const { call } = await bootstrapped();
    await useAppStore.getState().openPage('page-nocny2');
    const pagesBefore = treePages().length;

    for (const target of ['#Nagłówek', '  ', '|tylko alias', 'skan.pdf', 'zdjęcie.png#page=2']) {
      await useAppStore.getState().followLink(target);
    }

    expect(followLinkCalls(call)).toHaveLength(0);
    expect(useAppStore.getState().activePageId).toBe('page-nocny2');
    expect(treePages()).toHaveLength(pagesBefore);
  });

  it.each([
    ['Szkice/Łąka.excalidraw|plan ogrodu', 'Szkice/Łąka.excalidraw.md'],
    ['Łąka.excalidraw', 'Szkice/Łąka.excalidraw.md'],
    ['szkice/łąka.excalidraw.md', 'Szkice/Łąka.excalidraw.md'],
    ['Szkice/Laka.excalidraw', 'Szkice/Laka.excalidraw.md'],
    // The bare file is there as well: the link means that one.
    ['Szkice/Staw.excalidraw', 'Szkice/Staw.excalidraw'],
    ['Szkice/Nowy.excalidraw', 'Szkice/Nowy.excalidraw'],
  ])('a link to a drawing of the Excalidraw plugin, as Obsidian writes it, opens that file: [[%s]]', async (link, path) => {
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    const realCall = client.call.bind(client);
    vi.spyOn(client, 'call').mockImplementation((async (method: string, params: unknown) =>
      method === 'attachments.list'
        ? { items: [{ path: 'Szkice/Staw.excalidraw', name: 'Staw.excalidraw' }] }
        : realCall(method as never, params as never)) as typeof client.call);
    await useAppStore.getState().bootstrap(client);
    const pages = ['Łąka.excalidraw', 'Laka.excalidraw', 'Staw.excalidraw', 'Nowy'].map((title) => ({
      ...treePages()[0]!,
      id: `Szkice/${title}.md`,
      title,
    }));
    useAppStore.setState({
      attachments: [],
      tree: { folders: [{ id: 'Szkice', name: 'Szkice', pages }] } as never,
    });

    await useAppStore.getState().followLink(link, { fromPageId: 'page-nocny2' });

    expect(useAppStore.getState()).toMatchObject({
      drawingBoardOpen: true,
      activeDrawingPath: path,
      drawingInsertTargetPageId: 'page-nocny2',
    });
  });

  it('shows the error when the page cannot be created and stays on the current page', async () => {
    const { client } = await bootstrapped();
    await useAppStore.getState().openPage('page-nocny2');
    const realCall = client.call.bind(client);
    vi.spyOn(client, 'call').mockImplementation(((method: string, params: unknown) =>
      method === 'page.followLink'
        ? Promise.reject(new Error('Cannot create pages in the documentation notebook'))
        : realCall(method as never, params as never)) as typeof client.call);

    await useAppStore.getState().followLink('Strona w dokumentacji');

    expect(useAppStore.getState().activePageId).toBe('page-nocny2');
    expect(
      useAppStore
        .getState()
        .toasts.some(
          (toast) =>
            toast.tone === 'danger' &&
            toast.message.includes('Cannot create pages in the documentation notebook'),
        ),
    ).toBe(true);
  });
});

describe('the search for the heading a page is opened at', () => {
  afterEach(() => {
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  async function openAt(heading: string) {
    await useAppStore.getState().openPage('page-nocny2', { heading });
  }

  async function lookedForWithin(ms: number) {
    const looked = vi.spyOn(document, 'getElementById');
    await new Promise((resolve) => setTimeout(resolve, ms));
    const ids = looked.mock.calls.map(([id]) => id).filter((id) => id.startsWith('heading-'));
    looked.mockRestore();
    return new Set(ids);
  }

  it('gives way to the next one and ends with the store', async () => {
    await useAppStore
      .getState()
      .bootstrap(new BrulionClient(createMockTransport({ language: 'pl' })));

    await openAt('Plan zniknął');
    expect(await lookedForWithin(120)).toEqual(new Set(['heading-plan-zniknal']));

    await openAt('Cel żółwia');
    expect(await lookedForWithin(120)).toEqual(new Set(['heading-cel-zolwia']));

    useAppStore.getState().dispose();
    expect(await lookedForWithin(200)).toEqual(new Set());
  });

  it('ends when the page is left', async () => {
    await useAppStore
      .getState()
      .bootstrap(new BrulionClient(createMockTransport({ language: 'pl' })));

    await openAt('Plan zniknął');
    await useAppStore.getState().navigate({ destination: 'journal' });
    expect(await lookedForWithin(200)).toEqual(new Set());
  });

  it('is not ended by a link followed earlier whose page comes later', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    await useAppStore.getState().bootstrap(client);
    const [slow, fast] = useAppStore.getState().tree!.folders.flatMap((folder) => folder.pages);
    const call = client.call.bind(client) as (method: string, params: unknown) => Promise<unknown>;
    let release = () => {};
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    vi.spyOn(client, 'call').mockImplementation((async (method: string, params: unknown) => {
      if ((params as { pageId?: string }).pageId === slow!.id) await held;
      return call(method, params);
    }) as typeof client.call);

    const { followLink } = useAppStore.getState();
    const first = followLink(`${slow!.title}#Stary żółw`);
    await followLink(`${fast!.title}#Nowa jaźń`);
    release();
    await first;

    expect(useAppStore.getState().activePageId).toBe(fast!.id);
    expect(await lookedForWithin(120)).toEqual(new Set(['heading-nowa-jazn']));
  });
});
