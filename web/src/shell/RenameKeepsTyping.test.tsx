import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

// A page's id is its path, so a new title gives the page a new id. Enter in the title puts the
// caret into the page's text while that rename is still on its way: the page is the same page
// when its new id arrives, and what is typed into it meanwhile stays.

const PAGE = 'page-nocny2';
const RENAMED = 'Projekty/Nocny 2 — nowa nazwa.md';
const TYPED = 'Pisane w trakcie zmiany nazwy: zażółć gęślą jaźń';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.dispatchEvent(new Event('resize'));
}

/**
 * The mock notebook behaving as the real one does on a rename: `page.rename` answers only when
 * the test lets it, and from then on the page is known by `RENAMED` (the mock keeps one id for
 * a page's whole life). `emptyPage` shows the page without blocks, as a page just made is.
 * `nameTakenBy`: the page of the mock that is known by the name the renamed one had, from then on.
 */
interface ServerOptions {
  emptyPage?: boolean;
  nameTakenBy?: string;
}
function renamingTransport(options: ServerOptions = {}) {
  const base = createMockTransport();
  const appended: Array<{ pageId: string; text: string }> = [];
  let renamed = false;
  let release: (() => void) | null = null;
  const swap = <T,>(value: T, from: string, to: string): T =>
    value === undefined
      ? value
      : (JSON.parse(
          JSON.stringify(value).split(JSON.stringify(from)).join(JSON.stringify(to)),
        ) as T);
  const taker = options.nameTakenBy ?? PAGE;
  const toMock = <T,>(value: T): T =>
    renamed ? swap(swap(value, PAGE, taker), RENAMED, PAGE) : value;
  const toShown = <T,>(value: T): T =>
    renamed ? swap(swap(value, PAGE, RENAMED), taker, PAGE) : value;
  const withoutBlocks = <T,>(method: string, value: T): T => {
    if (!options.emptyPage || (method !== 'page.read' && method !== 'page.rename')) return value;
    const page = value as { id?: string; blocks?: unknown[]; content?: string };
    return page.id === PAGE || page.id === RENAMED
      ? ({ ...page, blocks: [], content: '' } as T)
      : value;
  };
  const transport: RpcTransport = {
    kind: base.kind,
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'editor.command') {
        const { pageId, command } = params as RpcParams<'editor.command'>;
        if (command.type === 'appendBlock') appended.push({ pageId, text: command.text });
      }
      if (method === 'page.rename') {
        const result = await base.call(method, toMock(params));
        await new Promise<void>((resolve) => {
          release = resolve;
        });
        renamed = true;
        return withoutBlocks(method, toShown(result));
      }
      return withoutBlocks(method, toShown(await base.call(method, toMock(params))));
    },
    subscribe: (listener) => base.subscribe((event) => listener(toShown(event))),
  };
  return {
    transport,
    /** What was asked to be added to a page, and to which. */
    appended: () => appended,
    renameWaits: () => release !== null,
    letRenameArrive: () => release?.(),
  };
}

async function openPage(options: ServerOptions = {}) {
  setDesktopViewport();
  const server = renamingTransport(options);
  render(<App client={new BrulionClient(server.transport)} />);
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('tab-strip')).getByRole('button', { name: 'Nocny 2 — założenia' }),
  );
  await screen.findByTestId('page-view');
  return server;
}

function renameWithEnter(title: string) {
  const input = screen
    .getByTestId('page-view')
    .querySelector<HTMLInputElement>('input.page-title-input');
  if (!input) throw new Error('the page has no title field');
  fireEvent.change(input, { target: { value: title } });
  fireEvent.keyDown(input, { key: 'Enter' });
}

beforeEach(() => {
  window.localStorage.clear();
  useAppStore.getState().dispose();
});

afterEach(() => {
  useAppStore.getState().dispose();
});

describe('a page renamed from its title keeps what is typed into it', () => {
  it('keeps the first block open with its typed text when the new id arrives', async () => {
    const server = await openPage();
    renameWithEnter('Nocny 2 — nowa nazwa');

    const firstBlock = await waitFor(() => {
      const input = screen
        .getByTestId('page-view')
        .querySelector<HTMLTextAreaElement>('textarea[data-block-input="p-n2-1"]');
      expect(input).not.toBeNull();
      return input!;
    });
    fireEvent.change(firstBlock, { target: { value: TYPED } });

    await waitFor(() => expect(server.renameWaits()).toBe(true));
    await act(async () => {
      server.letRenameArrive();
    });
    await waitFor(() => expect(useAppStore.getState().activePageId).toBe(RENAMED));
    expect(useAppStore.getState().lastPageRename).toEqual({ from: PAGE, to: RENAMED });

    const stillEdited = screen
      .getByTestId('page-view')
      .querySelector<HTMLTextAreaElement>('textarea[data-block-input="p-n2-1"]');
    expect(stillEdited).not.toBeNull();
    expect(stillEdited!.value).toBe(TYPED);
  }, 20_000); // The whole app is rendered and a rename waited for: slow on a loaded runner.

  it('keeps the new block of an empty page open with its typed text', async () => {
    const server = await openPage({ emptyPage: true });
    renameWithEnter('Nocny 2 — nowa nazwa');

    const newBlock = await screen.findByTestId<HTMLTextAreaElement>('outliner-append-input');
    fireEvent.change(newBlock, { target: { value: TYPED } });

    await waitFor(() => expect(server.renameWaits()).toBe(true));
    await act(async () => {
      server.letRenameArrive();
    });
    await waitFor(() => expect(useAppStore.getState().activePageId).toBe(RENAMED));

    const stillThere = screen.queryByTestId<HTMLTextAreaElement>('outliner-append-input');
    expect(stillThere).not.toBeNull();
    expect(stillThere!.value).toBe(TYPED);

    // It is added once, to the page as it is called now.
    fireEvent.blur(stillThere!);
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'journal' });
    });
    expect(server.appended()).toEqual([{ pageId: RENAMED, text: TYPED }]);
  }, 20_000);

  it('takes no text of another page that got the old name', async () => {
    const server = await openPage({ nameTakenBy: 'page-tauri' });
    const store = () => useAppStore.getState();
    let renaming: Promise<void> | undefined;
    await act(async () => {
      renaming = store().renamePage(PAGE, 'Nocny 2 — nowa nazwa');
    });
    await waitFor(() => expect(server.renameWaits()).toBe(true));
    await act(async () => {
      server.letRenameArrive();
      await renaming;
    });
    expect(store().activePageId).toBe(RENAMED);

    await act(() => store().openPage(PAGE));
    fireEvent.click(await screen.findByTestId('outliner-append-trigger'));
    fireEvent.change(await screen.findByTestId('outliner-append-input'), {
      target: { value: TYPED },
    });
    await act(() => store().openPage(RENAMED));
    expect(store().activePageId).toBe(RENAMED);

    await waitFor(() => expect(server.appended()).toEqual([{ pageId: PAGE, text: TYPED }]));
    expect(screen.queryByTestId<HTMLTextAreaElement>('outliner-append-input')?.value ?? '').toBe('');
  }, 20_000);

  it('still starts clean on another page', async () => {
    await openPage();
    const pageView = screen.getByTestId('page-view');
    fireEvent.click(pageView.querySelector<HTMLElement>('[data-block-id="p-n2-1"] .block-content')!);
    expect(pageView.querySelector('textarea[data-block-input="p-n2-1"]')).not.toBeNull();

    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'journal' });
    });
    await screen.findByTestId('journal-view');
    expect(document.querySelector('textarea[data-block-input="p-n2-1"]')).toBeNull();
  }, 20_000);
});
