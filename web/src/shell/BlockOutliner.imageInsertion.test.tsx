import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type EditorBlock,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BlockOutliner } from './BlockOutliner';

interface RecordedCall {
  method: string;
  params: unknown;
  result?: unknown;
}

function createRecordingClient(options?: {
  language?: 'en' | 'pl' | 'de';
  failSaveAttachment?: string;
}) {
  const calls: RecordedCall[] = [];
  const base = createMockTransport({ language: options?.language ?? 'pl' });
  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'page.saveAttachment' && options?.failSaveAttachment) {
        calls.push({ method, params });
        throw new Error(options.failSaveAttachment);
      }
      const result = await base.call(method, params);
      calls.push({ method, params, result });
      return result;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
  return { client: new BrulionClient(transport), calls };
}

function makeBlock(id: string, text: string): EditorBlock {
  return { id, indent: 0, text, hasChildren: false };
}

function StatefulOutliner({
  pageId = 'page-nocny2',
  pageTitle = 'Nocny 2',
  initialBlocks,
  resolveAssetUrl = (target: string) => `/${target}`,
}: {
  pageId?: string;
  pageTitle?: string;
  initialBlocks: EditorBlock[];
  resolveAssetUrl?: (target: string) => string | null;
}) {
  const blocks = useAppStore((s) =>
    s.activePage?.id === pageId ? s.activePage.blocks : initialBlocks,
  );
  return (
    <BlockOutliner
      pageId={pageId}
      pageTitle={pageTitle}
      blocks={blocks}
      enableCanvasSpacer
      resolveAssetUrl={resolveAssetUrl}
    />
  );
}

describe('BlockOutliner desktop image insertion', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  async function mountWithBlocks(
    blocks: EditorBlock[],
    options?: { language?: 'en' | 'pl' | 'de'; failSaveAttachment?: string },
  ) {
    const { client, calls } = createRecordingClient(options);
    await useAppStore.getState().bootstrap(client);
    await useAppStore.getState().openPage('page-nocny2');
    const source = blocks.map((b) => `- ${b.text}`).join('\n');
    await useAppStore.getState().runEditorCommand('page-nocny2', {
      type: 'replaceSource',
      source,
    });
    const currentBlocks = useAppStore.getState().activePage!.blocks;
    const view = render(<StatefulOutliner initialBlocks={currentBlocks} />);
    return { client, calls, view, blocks: currentBlocks };
  }

  it('BlockMenu insert-image opens file picker, saves via page.saveAttachment with Polish filename, never inserts hardcoded ![[image.png]], and renders preview', async () => {
    const clickSpy = vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(() => {});
    const { calls, blocks } = await mountWithBlocks([makeBlock('b1', 'Notatka o żółwiu')]);
    const targetBlock = blocks[0]!;

    fireEvent.click(screen.getByTestId(`block-actions-${targetBlock.id}`));
    const menuItem = await screen.findByTestId('block-menu-insert-image');
    fireEvent.click(menuItem);

    // Must NOT insert literal placeholder `![[image.png]]`
    expect(useAppStore.getState().activePage?.blocks[0]?.text).toBe('Notatka o żółwiu');
    expect(clickSpy).toHaveBeenCalledTimes(1);

    const picker = screen.getByTestId('outliner-image-file-input') as HTMLInputElement;
    expect(picker).toHaveAttribute('accept', 'image/*');
    expect(picker).toHaveAttribute('multiple');

    const file = new File(['png-bytes'], 'zdjęcie-żółć.png', { type: 'image/png' });
    fireEvent.change(picker, { target: { files: [file] } });

    await waitFor(() => {
      expect(useAppStore.getState().activePage?.blocks[0]?.text).toBe(
        'Notatka o żółwiu ![[assets/zdjęcie-żółć.png]]',
      );
    });

    const saveCalls = calls.filter((c) => c.method === 'page.saveAttachment');
    expect(saveCalls).toHaveLength(1);
    const params = saveCalls[0]!.params as RpcParams<'page.saveAttachment'>;
    expect(params.filename).toBe('zdjęcie-żółć.png');
    expect(params.base64Data).toBe(Buffer.from('png-bytes').toString('base64'));
    expect(params.pageId).toBeUndefined();

    // Unfocused block immediately renders the image preview
    await waitFor(() => {
      const img = document.querySelector<HTMLImageElement>('img.met-img__el');
      expect(img).not.toBeNull();
      expect(img?.getAttribute('src')).toBe('/assets/zdjęcie-żółć.png');
    });
  });

  it('BlockMenu insert-image shows danger toast on RPC failure and never inserts broken ![[image.png]]', async () => {
    vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(() => {});
    const { blocks } = await mountWithBlocks([makeBlock('b1', 'Ważna notatka')], {
      failSaveAttachment: 'Disk full',
    });
    const targetBlock = blocks[0]!;

    fireEvent.click(screen.getByTestId(`block-actions-${targetBlock.id}`));
    fireEvent.click(await screen.findByTestId('block-menu-insert-image'));

    const picker = screen.getByTestId('outliner-image-file-input');
    const file = new File(['png-bytes'], 'zdjęcie-żółć.png', { type: 'image/png' });
    fireEvent.change(picker, { target: { files: [file] } });

    await waitFor(() => {
      expect(
        useAppStore.getState().toasts.some((toast) => toast.tone === 'danger' && /Disk full/.test(toast.message)),
      ).toBe(true);
    });
    expect(useAppStore.getState().activePage?.blocks[0]?.text).toBe('Ważna notatka');
    expect(useAppStore.getState().activePage?.content).not.toContain('![[image.png]]');
  });

  it('SlashMenu /obraz and /image trigger file picker and insert saved embed at caret', async () => {
    const clickSpy = vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(() => {});
    const { calls } = await mountWithBlocks([makeBlock('b1', 'Początek')]);

    fireEvent.click(document.querySelector<HTMLElement>('.block-content--clickable')!);
    const textarea = (await waitFor(() =>
      document.querySelector<HTMLTextAreaElement>('textarea.block-input:not(.block-input--append)'),
    ))!;

    const typed = 'Początek /obraz koniec';
    const caretAfterSlash = 'Początek /obraz'.length;
    fireEvent.change(textarea, {
      target: { value: typed, selectionStart: caretAfterSlash, selectionEnd: caretAfterSlash },
    });
    textarea.setSelectionRange(caretAfterSlash, caretAfterSlash);

    const slashMenu = await screen.findByTestId('editor-autocomplete');
    expect(slashMenu).toHaveAttribute('data-kind', 'slash');
    const imageOption = within(slashMenu).getByRole('option', { name: /Obraz|Image|Bild/i });
    fireEvent.click(imageOption);

    expect(clickSpy).toHaveBeenCalledTimes(1);
    const picker = screen.getByTestId('outliner-image-file-input');
    const file = new File(['webp-data'], 'wykres-łąka.webp', { type: 'image/webp' });
    fireEvent.change(picker, { target: { files: [file] } });

    await waitFor(() => {
      expect(useAppStore.getState().activePage?.blocks[0]?.text).toBe(
        'Początek ![[assets/wykres-łąka.webp]] koniec',
      );
    });
    expect(calls.filter((c) => c.method === 'page.saveAttachment')).toHaveLength(1);
  });

  it('onPaste saves clipboard image at caret (including nameless screenshot) without breaking plain-text paste', async () => {
    const { calls } = await mountWithBlocks([makeBlock('b1', 'Ala ma kota')]);

    fireEvent.click(document.querySelector<HTMLElement>('.block-content--clickable')!);
    const textarea = (await waitFor(() =>
      document.querySelector<HTMLTextAreaElement>('textarea.block-input:not(.block-input--append)'),
    ))!;

    // Plain-text paste must NOT be prevented or call page.saveAttachment
    const plainEvent = new Event('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(plainEvent, 'clipboardData', {
      value: {
        files: [],
        items: [{ kind: 'string', type: 'text/plain', getAsFile: () => null }],
        types: ['text/plain'],
      },
    });
    act(() => {
      textarea.dispatchEvent(plainEvent);
    });
    expect(plainEvent.defaultPrevented).toBe(false);
    expect(calls.filter((c) => c.method === 'page.saveAttachment')).toHaveLength(0);

    // Image paste mid-block with nameless screenshot file
    textarea.setSelectionRange(4, 4);
    const screenshot = new File(['screenshot-bytes'], '', { type: 'image/png' });
    const imgPaste = new Event('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(imgPaste, 'clipboardData', {
      value: {
        files: [screenshot],
        items: [],
        types: ['Files'],
      },
    });
    act(() => {
      textarea.dispatchEvent(imgPaste);
    });

    expect(imgPaste.defaultPrevented).toBe(true);
    await waitFor(() => {
      expect(useAppStore.getState().activePage?.blocks[0]?.text).toMatch(
        /^Ala !\[\[assets\/pasted-image-\d{8}-\d{6}\.png\]\] ma kota$/,
      );
    });
    expect(calls.filter((c) => c.method === 'page.saveAttachment')).toHaveLength(1);
  });

  it('onDrop saves dropped image(s) into target block, preserves block order, and toasts unsupported files', async () => {
    const { calls, blocks } = await mountWithBlocks([
      makeBlock('b1', 'Pierwszy blok'),
      makeBlock('b2', 'Drugi blok'),
    ]);
    const secondBlock = blocks[1]!;
    const secondRow = document.querySelector<HTMLElement>(`[data-block-id="${secondBlock.id}"]`)!;

    const validImg = new File(['img-bytes'], 'zdjęcie-żółć.png', { type: 'image/png' });
    const badFile = new File(['hello'], 'notatka.txt', { type: 'text/plain' });

    fireEvent.dragOver(secondRow, {
      dataTransfer: { types: ['Files'], files: [validImg, badFile], dropEffect: 'none' },
    });
    fireEvent.drop(secondRow, {
      dataTransfer: { types: ['Files'], files: [validImg, badFile] },
    });

    await waitFor(() => {
      const updated = useAppStore.getState().activePage!.blocks;
      expect(updated[0]?.text).toBe('Pierwszy blok');
      expect(updated[1]?.text).toBe('Drugi blok ![[assets/zdjęcie-żółć.png]]');
    });

    expect(calls.filter((c) => c.method === 'page.saveAttachment')).toHaveLength(1);
    await waitFor(() => {
      expect(
        useAppStore
          .getState()
          .toasts.some((toast) => toast.tone === 'danger' && toast.message.includes('notatka.txt')),
      ).toBe(true);
    });
  });

  it('supports multi-file picker selection, rejects oversized (>32 MiB) images with toast, and handles picker cancel cleanly', async () => {
    vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(() => {});
    const { calls, blocks } = await mountWithBlocks([makeBlock('b1', 'Galeria')]);
    const targetBlock = blocks[0]!;

    // Open picker and cancel via native cancel event
    fireEvent.click(screen.getByTestId(`block-actions-${targetBlock.id}`));
    fireEvent.click(await screen.findByTestId('block-menu-insert-image'));
    const picker = screen.getByTestId('outliner-image-file-input');
    act(() => {
      picker.dispatchEvent(new Event('cancel'));
    });
    expect(useAppStore.getState().activePage?.blocks[0]?.text).toBe('Galeria');
    expect(calls.filter((c) => c.method === 'page.saveAttachment')).toHaveLength(0);

    // Pick 2 valid images + 1 oversized image (>32 MiB)
    fireEvent.click(screen.getByTestId(`block-actions-${targetBlock.id}`));
    fireEvent.click(await screen.findByTestId('block-menu-insert-image'));
    const img1 = new File(['one'], 'obraz-1-żółć.png', { type: 'image/png' });
    const img2 = new File(['two'], 'obraz-2-łąka.avif', { type: 'image/avif' });
    const huge = new File(['x'], 'ogromny-żółw.png', { type: 'image/png' });
    Object.defineProperty(huge, 'size', { value: 33 * 1024 * 1024 });

    fireEvent.change(picker, { target: { files: [img1, huge, img2] } });

    await waitFor(() => {
      expect(useAppStore.getState().activePage?.blocks[0]?.text).toBe(
        'Galeria ![[assets/obraz-1-żółć.png]] ![[assets/obraz-2-łąka.avif]]',
      );
    });
    expect(calls.filter((c) => c.method === 'page.saveAttachment')).toHaveLength(2);
    await waitFor(() => {
      expect(
        useAppStore
          .getState()
          .toasts.some(
            (toast) =>
              toast.tone === 'danger' &&
              toast.message.includes('ogromny-żółw.png') &&
              toast.message.includes('32 MiB'),
          ),
      ).toBe(true);
    });
  });

  it('preserves unsaved dirty draft text on clipboard image paste and supports SlashMenu /zdjęcie + image paste in append row', async () => {
    vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(() => {});
    const { calls } = await mountWithBlocks([makeBlock('b1', 'Stary tekst')]);

    // Dirty draft + paste mid-sentence
    fireEvent.click(document.querySelector<HTMLElement>('.block-content--clickable')!);
    const textarea = (await waitFor(() =>
      document.querySelector<HTMLTextAreaElement>('textarea.block-input:not(.block-input--append)'),
    ))!;
    const dirty = 'Stary tekst żółwia i więcej';
    fireEvent.change(textarea, { target: { value: dirty } });
    const caretPos = 'Stary tekst żółwia'.length;
    textarea.setSelectionRange(caretPos, caretPos);

    const img = new File(['dirty-paste'], 'zdjęcie-żółć.jpg', { type: 'image/jpeg' });
    const pasteEv = new Event('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(pasteEv, 'clipboardData', {
      value: { files: [img], items: [], types: ['Files'] },
    });
    act(() => {
      textarea.dispatchEvent(pasteEv);
    });

    await waitFor(() => {
      expect(useAppStore.getState().activePage?.blocks[0]?.text).toBe(
        'Stary tekst żółwia ![[assets/zdjęcie-żółć.jpg]] i więcej',
      );
    });

    // Append row: SlashMenu /zdjęcie + paste image
    fireEvent.click(screen.getByTestId('outliner-append-trigger'));
    const appendInput = (await screen.findByTestId('outliner-append-input')) as HTMLTextAreaElement;
    fireEvent.change(appendInput, {
      target: { value: 'Nowy /zdjęcie', selectionStart: 13, selectionEnd: 13 },
    });
    appendInput.setSelectionRange(13, 13);

    const slashMenu = await screen.findByTestId('editor-autocomplete');
    fireEvent.click(within(slashMenu).getByRole('option', { name: /Obraz|Image|Bild/i }));
    const picker = screen.getByTestId('outliner-image-file-input');
    fireEvent.change(picker, {
      target: { files: [new File(['append-img'], 'załącznik-ąćę.png', { type: 'image/png' })] },
    });

    await waitFor(() => {
      expect(appendInput.value).toBe('Nowy ![[assets/załącznik-ąćę.png]]');
    });
    expect(calls.filter((c) => c.method === 'page.saveAttachment')).toHaveLength(2);
  });
});

