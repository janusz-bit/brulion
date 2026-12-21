// Rich-text paste in the outliner: a paste with `text/html` puts its plain text in at once and the
// shell's Markdown (`editor.pasteHtml`) in its place when it comes; Markdown with blocks is saved
// by `pasteMarkdown`; Ctrl+Shift+V, plain-only and image pastes behave as before. The shell's
// answer is held back by the test so what happens meanwhile can be checked.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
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
import { BlockItem } from './BlockItem';
import { BlockOutliner } from './BlockOutliner';
import { MAX_PASTE_HTML_BYTES } from './htmlPaste';

interface RecordedCall {
  method: string;
  params: unknown;
}

const PAGE = 'page-nocny2';

/** A transport over the mock that records calls and holds `editor.pasteHtml` until released. */
function createHoldingClient(options: { failPasteHtml?: string; failPasteMarkdown?: string } = {}) {
  const calls: RecordedCall[] = [];
  const held: Array<() => void> = [];
  const base = createMockTransport({ language: 'pl' });
  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });
      if (method === 'editor.pasteHtml') {
        await new Promise<void>((resolve) => held.push(resolve));
        if (options.failPasteHtml) throw new Error(options.failPasteHtml);
      }
      if (
        method === 'editor.command' &&
        options.failPasteMarkdown &&
        (params as RpcParams<'editor.command'>).command.type === 'pasteMarkdown'
      ) {
        throw new Error(options.failPasteMarkdown);
      }
      return base.call(method, params);
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
  return { client: new BrulionClient(transport), calls, held };
}

function StatefulOutliner({ initialBlocks }: { initialBlocks: EditorBlock[] }) {
  const blocks = useAppStore((s) => (s.activePage?.id === PAGE ? s.activePage.blocks : initialBlocks));
  return (
    <BlockOutliner
      pageId={PAGE}
      pageTitle="Nocny 2"
      blocks={blocks}
      enableCanvasSpacer
      resolveAssetUrl={(target) => `/${target}`}
    />
  );
}

/** A clipboard as a paste event carries it. */
function clipboard(data: Record<string, string>, files: File[] = []): DataTransfer {
  return {
    getData: (type: string) => data[type] ?? '',
    types: Object.keys(data),
    files: Object.assign([...files], { item: (i: number) => files[i] ?? null }),
    items: files.map((file) => ({ kind: 'file', type: file.type, getAsFile: () => file })),
  } as unknown as DataTransfer;
}

const LIST_HTML =
  '<ul><li><a href="https://example.pl">Zażółć</a></li><li>gęślą <b>jaźń</b></li></ul>';
const LIST_TEXT = 'Zażółć\ngęślą jaźń';

describe('BlockOutliner rich-text (text/html) paste', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  async function mount(
    texts: string[],
    options: { failPasteHtml?: string; failPasteMarkdown?: string } = {},
  ) {
    const { client, calls, held } = createHoldingClient(options);
    await useAppStore.getState().bootstrap(client);
    await useAppStore.getState().openPage(PAGE);
    await useAppStore.getState().runEditorCommand(PAGE, {
      type: 'replaceSource',
      source: texts.map((text) => `- ${text}`).join('\n'),
    });
    const blocks = useAppStore.getState().activePage!.blocks;
    const view = render(<StatefulOutliner initialBlocks={blocks} />);
    calls.length = 0;
    return { calls, held, blocks, container: view.container };
  }

  function edit(container: HTMLElement, blockId: string, caret?: number): HTMLTextAreaElement {
    const row = container.querySelector<HTMLElement>(`[data-block-id="${blockId}"]`);
    if (!row) throw new Error(`No row for ${blockId}`);
    fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
    const input = row.querySelector<HTMLTextAreaElement>(`textarea[data-block-input="${blockId}"]`);
    if (!input) throw new Error(`No editor for ${blockId}`);
    const at = caret ?? input.value.length;
    input.setSelectionRange(at, at);
    fireEvent.select(input);
    return input;
  }

  function paste(input: HTMLTextAreaElement, data: DataTransfer): boolean {
    let notPrevented = true;
    act(() => {
      notPrevented = fireEvent.paste(input, { clipboardData: data });
    });
    return notPrevented;
  }

  async function release(held: Array<() => void>) {
    const waiting = held.splice(0);
    await act(async () => {
      for (const go of waiting) go();
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
  }

  function type(input: HTMLTextAreaElement, text: string) {
    for (const ch of text) {
      const start = input.selectionStart;
      const value = `${input.value.slice(0, start)}${ch}${input.value.slice(input.selectionEnd)}`;
      fireEvent.change(input, {
        target: { value, selectionStart: start + ch.length, selectionEnd: start + ch.length },
      });
    }
  }

  const pasteHtmlCalls = (calls: RecordedCall[]) =>
    calls.filter((c) => c.method === 'editor.pasteHtml');
  const commands = (calls: RecordedCall[]) =>
    calls
      .filter((c) => c.method === 'editor.command')
      .map((c) => (c.params as RpcParams<'editor.command'>).command);
  const toastMessages = () => useAppStore.getState().toasts.map((t) => t.message);

  it('pastes the plain text at once and the Markdown in its place when it comes', async () => {
    const { calls, held, blocks, container } = await mount(['Notatka:']);
    const input = edit(container, blocks[0]!.id);

    const notPrevented = paste(
      input,
      clipboard({ 'text/html': '<b>Zażółć</b> <i>gęślą</i>', 'text/plain': 'Zażółć gęślą' }),
    );

    expect(notPrevented).toBe(false);
    expect(input.value).toBe('Notatka:Zażółć gęślą');
    expect(pasteHtmlCalls(calls)).toEqual([
      {
        method: 'editor.pasteHtml',
        params: { html: '<b>Zażółć</b> <i>gęślą</i>', text: 'Zażółć gęślą' },
      },
    ]);

    await release(held);
    expect(input.value).toBe('Notatka:**Zażółć** *gęślą*');
    expect(input.selectionStart).toBe('Notatka:**Zażółć** *gęślą*'.length);

    fireEvent.blur(input);
    await waitFor(() =>
      expect(useAppStore.getState().activePage?.blocks[0]?.text).toBe('Notatka:**Zażółć** *gęślą*'),
    );
  });

  it('keeps the spaces at the plain text’s edges, which HTML drops', async () => {
    const { held, blocks, container } = await mount(['Link:']);
    const input = edit(container, blocks[0]!.id);
    paste(input, clipboard({ 'text/html': ' <b>tutaj</b> ', 'text/plain': ' tutaj ' }));
    expect(input.value).toBe('Link: tutaj ');
    await release(held);
    expect(input.value).toBe('Link: **tutaj** ');
    expect(input.selectionStart).toBe('Link: **tutaj** '.length);
  });

  it('saves Markdown with blocks by one pasteMarkdown: items, not "- - a"', async () => {
    const { calls, held, blocks, container } = await mount(['Plan:', 'Dalej']);
    const input = edit(container, blocks[0]!.id);

    expect(paste(input, clipboard({ 'text/html': LIST_HTML, 'text/plain': LIST_TEXT }))).toBe(
      false,
    );
    expect(input.value).toBe(`Plan:${LIST_TEXT}`);
    await release(held);

    await waitFor(() =>
      expect(useAppStore.getState().activePage?.blocks.map((b) => b.text)).toEqual([
        'Plan:[Zażółć](https://example.pl)',
        'gęślą **jaźń**',
        'Dalej',
      ]),
    );
    expect(commands(calls).filter((c) => c.type === 'pasteMarkdown')).toEqual([
      {
        type: 'pasteMarkdown',
        blockId: blocks[0]!.id,
        text: 'Plan:',
        from: 5,
        to: 5,
        markdown: '- [Zażółć](https://example.pl)\n- gęślą **jaźń**',
        baseText: 'Plan:',
      },
    ]);
    // The caret goes to the end of the last pasted block, and the first block's draft is what was
    // saved (a blur saves nothing over it).
    const last = useAppStore.getState().activePage!.blocks[1]!;
    await waitFor(() => {
      const active = document.activeElement as HTMLTextAreaElement;
      expect(active.getAttribute('data-block-input')).toBe(last.id);
      expect(active.selectionStart).toBe('gęślą **jaźń**'.length);
    });
    expect(commands(calls).filter((c) => c.type === 'updateBlock')).toEqual([]);
  });

  it('keeps the plain text when it was edited before the answer, and applies it when typing went on after it', async () => {
    const { held, blocks, container } = await mount(['A']);
    let input = edit(container, blocks[0]!.id);
    paste(input, clipboard({ 'text/html': '<b>Zażółć</b> gęślą', 'text/plain': 'Zażółć gęślą' }));
    input.setSelectionRange(3, 3);
    type(input, 'x');
    await release(held);
    expect(input.value).toBe('AZaxżółć gęślą');

    fireEvent.change(input, { target: { value: 'A', selectionStart: 1, selectionEnd: 1 } });
    input = edit(container, blocks[0]!.id, 1);
    paste(input, clipboard({ 'text/html': '<b>Zażółć</b> gęślą', 'text/plain': 'Zażółć gęślą' }));
    type(input, '!');
    await release(held);
    expect(input.value).toBe('A**Zażółć** gęślą!');
  });

  it('Ctrl+Shift+V pastes plain text: the browser pastes, the shell is not asked', async () => {
    const { calls, blocks, container } = await mount(['A']);
    const input = edit(container, blocks[0]!.id);
    fireEvent.keyDown(input, { key: 'V', code: 'KeyV', ctrlKey: true, shiftKey: true });
    const notPrevented = paste(
      input,
      clipboard({ 'text/html': '<b>Zażółć</b>', 'text/plain': 'Zażółć' }),
    );
    expect(notPrevented).toBe(true);
    expect(pasteHtmlCalls(calls)).toEqual([]);

    // The arm is used up: the next paste converts again.
    expect(paste(input, clipboard({ 'text/html': '<b>ą</b>', 'text/plain': 'ą' }))).toBe(false);
    expect(pasteHtmlCalls(calls)).toHaveLength(1);
  });

  it('Ctrl+Shift+V that the engine does not paste reads the clipboard’s text itself', async () => {
    const readText = vi.fn().mockResolvedValue('gęślą\r\njaźń');
    vi.stubGlobal('navigator', { ...navigator, clipboard: { readText } });
    const { calls, blocks, container } = await mount(['Notatka:']);
    const input = edit(container, blocks[0]!.id);
    await act(async () => {
      fireEvent.keyDown(input, { key: 'V', code: 'KeyV', ctrlKey: true, shiftKey: true });
      await new Promise((resolve) => setTimeout(resolve, 0));
      await Promise.resolve();
    });
    expect(readText).toHaveBeenCalledTimes(1);
    expect(input.value).toBe('Notatka:gęślą\njaźń');
    expect(pasteHtmlCalls(calls)).toEqual([]);
  });

  it('says so when plain paste is not available', async () => {
    vi.stubGlobal('navigator', { ...navigator, clipboard: undefined });
    const { blocks, container } = await mount(['A']);
    const input = edit(container, blocks[0]!.id);
    await act(async () => {
      fireEvent.keyDown(input, { key: 'V', code: 'KeyV', ctrlKey: true, shiftKey: true });
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(toastMessages()).toContain(
      'Ten system nie wkleja zwykłego tekstu tym skrótem — użyj zwykłego wklejania.',
    );
  });

  it('leaves an image paste to the picture path and a plain-only paste to the browser', async () => {
    const { calls, blocks, container } = await mount(['Zdjęcie:']);
    const input = edit(container, blocks[0]!.id);
    const png = new File(['png'], 'żółw.png', { type: 'image/png' });
    expect(
      paste(input, clipboard({ 'text/html': '<img src="https://example.pl/z.png">' }, [png])),
    ).toBe(false);
    await waitFor(() =>
      expect(calls.filter((c) => c.method === 'page.saveAttachment')).toHaveLength(1),
    );
    expect(pasteHtmlCalls(calls)).toEqual([]);

    const notPrevented = paste(input, clipboard({ 'text/plain': 'zwykły tekst' }));
    expect(notPrevented).toBe(true);
    expect(pasteHtmlCalls(calls)).toEqual([]);
  });

  it('keeps the plain text and says so when the shell fails', async () => {
    const { held, blocks, container } = await mount(['A'], { failPasteHtml: 'Brak połączenia' });
    const input = edit(container, blocks[0]!.id);
    paste(input, clipboard({ 'text/html': '<b>Zażółć</b>', 'text/plain': 'Zażółć' }));
    await release(held);
    expect(input.value).toBe('AZażółć');
    expect(toastMessages()).toContain(
      'Nie udało się przekształcić wklejonego tekstu — wklejono zwykły tekst.',
    );
  });

  it('does not ask about a clipboard over 4 MiB: plain text and a toast', async () => {
    const { calls, blocks, container } = await mount(['A']);
    const input = edit(container, blocks[0]!.id);
    const huge = `<p>${'a'.repeat(MAX_PASTE_HTML_BYTES)}</p>`;
    paste(input, clipboard({ 'text/html': huge, 'text/plain': 'aaa' }));
    await act(async () => {
      await Promise.resolve();
    });
    expect(input.value).toBe('Aaaa');
    expect(pasteHtmlCalls(calls)).toEqual([]);
    expect(toastMessages()).toContain(
      'Schowek jest za duży do przekształcenia (ponad 4 MB) — wklejono zwykły tekst.',
    );
  });

  describe('the add-a-block row', () => {
    async function openAppendRow(): Promise<HTMLTextAreaElement> {
      fireEvent.click(screen.getByTestId('outliner-append-trigger'));
      return screen.findByTestId<HTMLTextAreaElement>('outliner-append-input');
    }

    it('converts inline Markdown in the row', async () => {
      const { held } = await mount(['Pierwszy']);
      const row = await openAppendRow();
      expect(paste(row, clipboard({ 'text/html': '<i>gęś</i>', 'text/plain': 'gęś' }))).toBe(
        false,
      );
      expect(row.value).toBe('gęś');
      await release(held);
      expect(row.value).toBe('*gęś*');
    });

    it('makes blocks of a pasted list: the row becomes a block and the list goes into it', async () => {
      const { calls, held } = await mount(['Pierwszy']);
      const row = await openAppendRow();
      paste(row, clipboard({ 'text/html': LIST_HTML, 'text/plain': LIST_TEXT }));
      await release(held);
      await waitFor(() =>
        expect(useAppStore.getState().activePage?.blocks.map((b) => b.text)).toEqual([
          'Pierwszy',
          '[Zażółć](https://example.pl)',
          'gęślą **jaźń**',
        ]),
      );
      const types = commands(calls).map((c) => c.type);
      expect(types).toEqual(['appendBlock', 'pasteMarkdown']);
      expect(screen.queryByTestId('outliner-append-input')).toBeNull();
    });

    it('puts the plain text into the new block when pasteMarkdown fails', async () => {
      const { calls, held } = await mount(['Pierwszy'], { failPasteMarkdown: 'Dysk pełny' });
      const row = await openAppendRow();
      paste(row, clipboard({ 'text/html': LIST_HTML, 'text/plain': LIST_TEXT }));
      await release(held);
      await waitFor(() =>
        expect(useAppStore.getState().activePage?.blocks.map((b) => b.text)).toEqual([
          'Pierwszy',
          LIST_TEXT,
        ]),
      );
      expect(commands(calls).map((c) => c.type)).toEqual([
        'appendBlock',
        'pasteMarkdown',
        'updateBlock',
      ]);
      expect(toastMessages()).toContain('Dysk pełny');
      expect(screen.queryByTestId('outliner-append-input')).toBeNull();
    });

    it('Ctrl+Shift+V pastes plain text in the row too', async () => {
      const { calls } = await mount(['Pierwszy']);
      const row = await openAppendRow();
      fireEvent.keyDown(row, { key: 'v', code: 'KeyV', metaKey: true, shiftKey: true });
      expect(paste(row, clipboard({ 'text/html': '<b>ą</b>', 'text/plain': 'ą' }))).toBe(true);
      expect(pasteHtmlCalls(calls)).toEqual([]);
    });
  });

  it('leaves a paste into a code block to the browser: its text is source', async () => {
    const { calls } = await mount(['A']);
    cleanup();
    render(
      <BlockItem
        block={{ id: 'blk-code', indent: 0, text: '```js\nlet a = 1;\n```', kind: 'code' }}
        editable
        isFocused
      />,
    );
    const input = document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;
    expect(paste(input, clipboard({ 'text/html': '<b>żółw</b>', 'text/plain': 'żółw' }))).toBe(
      true,
    );
    expect(pasteHtmlCalls(calls)).toEqual([]);
  });
});
