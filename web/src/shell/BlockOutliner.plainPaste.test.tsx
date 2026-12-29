// A paste of plain text only (a terminal, an editor, Source mode, Ctrl+Shift+V) that has block
// structure goes through the editor's block rules (`pasteMarkdown`) as a converted HTML paste
// does: a Markdown list lands as list items and not as "- - a" inside one block, which the file
// would then read back as another list. Ordinary one-line text, code blocks and pictures stay
// the browser's.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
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
import { withoutTitleHeading } from '@/views/PageView';
import { BlockItem } from './BlockItem';
import { BlockOutliner } from './BlockOutliner';
import { flushActiveEdits, saveOpenFields } from './draftFlush';

const PAGE = 'page-nocny2';
const TITLE = 'Nocny 2';

const QA_LIST = '- Element pierwszy\n  - Element zagnieżdżony żółw\n- Element trzeci';
const QA_LIST_LF = QA_LIST;

interface ClientOptions {
  /** Every paste is refused with this message; */
  failPasteMarkdown?: string;
  /** and every other command of the editor with this one. */
  failOthers?: string;
}

function createRecordingClient(options: ClientOptions = {}) {
  const calls: Array<{ method: string; params: unknown }> = [];
  /** While `held` is set the answers to a paste wait for `release()`. */
  const gate = { held: false, waiting: [] as Array<() => void> };
  const release = () => {
    gate.held = false;
    for (const go of gate.waiting.splice(0)) go();
  };
  const base = createMockTransport({ language: 'pl' });
  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });
      if (method === 'editor.command') {
        const { command } = params as RpcParams<'editor.command'>;
        const isPaste = command.type === 'pasteMarkdown' || 'paste' in command;
        const failure = isPaste ? options.failPasteMarkdown : options.failOthers;
        if (failure) {
          if (gate.held) await new Promise<void>((go) => gate.waiting.push(go));
          throw new Error(failure);
        }
      }
      const answer = await base.call(method, params);
      if (
        gate.held &&
        method === 'editor.command' &&
        ['pasteMarkdown', 'appendBlock'].includes(
          (params as RpcParams<'editor.command'>).command.type,
        )
      ) {
        await new Promise<void>((go) => gate.waiting.push(go));
      }
      return answer;
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  return { client: new BrulionClient(transport), calls, gate, release };
}

/** What `PageView` does: the outliner is given the blocks without the title heading. */
function PageLikeOutliner({ pageId = PAGE }: { pageId?: string }) {
  const page = useAppStore((s) => (s.activePage?.id === pageId ? s.activePage : null));
  const blocks: EditorBlock[] = page ? withoutTitleHeading(page.blocks, TITLE) : [];
  return (
    <BlockOutliner
      pageId={pageId}
      pageTitle={TITLE}
      blocks={blocks}
      resolveAssetUrl={(target) => `/${target}`}
    />
  );
}

function clipboard(data: Record<string, string>, files: File[] = []): DataTransfer {
  return {
    getData: (type: string) => data[type] ?? '',
    types: Object.keys(data),
    files: Object.assign([...files], { item: (i: number) => files[i] ?? null }),
    items: files.map((file) => ({ kind: 'file', type: file.type, getAsFile: () => file })),
  } as unknown as DataTransfer;
}

const plain = (text: string) => clipboard({ 'text/plain': text });

describe('plain-text paste with block structure', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  async function mount(source: string, refusals: ClientOptions = {}) {
    const options: ClientOptions = {};
    const { client, calls, gate, release } = createRecordingClient(options);
    await useAppStore.getState().bootstrap(client);
    await useAppStore.getState().openPage(PAGE);
    await useAppStore.getState().runEditorCommand(PAGE, { type: 'replaceSource', source });
    // The mock reads an empty "- " as a dash: the empty block is made by emptying a block.
    const empty = stored().find((b) => b.text === 'Pusty');
    if (empty) {
      await useAppStore
        .getState()
        .runEditorCommand(PAGE, { type: 'updateBlock', blockId: empty.id, text: '' });
    }
    const view = render(<PageLikeOutliner />);
    calls.length = 0;
    Object.assign(options, refusals);
    const { container, unmount, rerender } = view;
    return { calls, container, unmount, rerender, gate, release };
  }

  const stored = () => useAppStore.getState().activePage!.blocks;
  const texts = () => stored().map((b) => b.text);
  const shapes = () => stored().map((b) => `${'  '.repeat(b.indent)}${b.text}`);
  const commands = (calls: Array<{ method: string; params: unknown }>) =>
    calls
      .filter((c) => c.method === 'editor.command')
      .map((c) => (c.params as RpcParams<'editor.command'>).command);

  function edit(container: HTMLElement, text: string, caret?: number, end?: number) {
    const block = stored().find((b) => b.text === text);
    if (!block) throw new Error(`no block "${text}" in ${JSON.stringify(texts())}`);
    const row = container.querySelector<HTMLElement>(`[data-block-id="${block.id}"]`)!;
    fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
    const input = row.querySelector<HTMLTextAreaElement>(
      `textarea[data-block-input="${block.id}"]`,
    )!;
    const at = caret ?? input.value.length;
    input.setSelectionRange(at, end ?? at);
    fireEvent.select(input);
    return { input, block };
  }

  function paste(input: HTMLElement, data: DataTransfer): boolean {
    let notPrevented = true;
    act(() => {
      notPrevented = fireEvent.paste(input, { clipboardData: data });
    });
    return notPrevented;
  }

  const PAGE_SOURCE = `# ${TITLE}\n\n- Pierwszy\n- Pusty\n- Tekst wokół`;

  describe('into a block', () => {
    it('makes list items of a nested list (Polish letters), never "- - ", and says it in one command', async () => {
      const { calls, container } = await mount(PAGE_SOURCE);
      const { input, block } = edit(container, '');

      expect(paste(input, plain(QA_LIST))).toBe(false);

      await waitFor(() =>
        expect(shapes()).toEqual([
          `# ${TITLE}`,
          'Pierwszy',
          'Element pierwszy',
          '  Element zagnieżdżony żółw',
          'Element trzeci',
          'Tekst wokół',
        ]),
      );
      expect(useAppStore.getState().activePage!.content).not.toContain('- - ');
      const sent = commands(calls);
      expect(sent.filter((c) => c.type === 'pasteMarkdown')).toEqual([
        expect.objectContaining({
          type: 'pasteMarkdown',
          blockId: block.id,
          text: '',
          from: 0,
          to: 0,
          markdown: QA_LIST,
        }),
      ]);
      // The paste is saved by that one command: nothing wrote the raw text into the block first.
      expect(sent.filter((c) => c.type === 'updateBlock')).toEqual([]);
      expect(calls.filter((c) => c.method === 'editor.pasteHtml')).toEqual([]);
      // The caret goes to the last pasted block.
      await waitFor(() => {
        const active = document.activeElement as HTMLTextAreaElement;
        expect(active.value).toBe('Element trzeci');
      });
    });

    it('is one undo step', async () => {
      const { container } = await mount(PAGE_SOURCE);
      const before = texts();
      const { input } = edit(container, '');
      paste(input, plain(QA_LIST));
      await waitFor(() => expect(texts()).toContain('Element trzeci'));
      await useAppStore.getState().runEditorCommand(PAGE, { type: 'undo' });
      expect(texts()).toEqual(before);
    });

    it.each([
      ['bullets', '- a\n- b', ['a', 'b']],
      ['tabs', '- a\n\t- b\n- c', ['a', '  b', 'c']],
      ['CRLF', '- a\r\n  - b\r\n- c\r\n', ['a', '  b', 'c']],
      ['numbers', '1. a\n2. b', ['a', 'b']],
    ])('splits a %s list into blocks', async (_name, clip, expected) => {
      const { calls, container } = await mount(PAGE_SOURCE);
      const { input } = edit(container, '');
      expect(paste(input, plain(clip))).toBe(false);
      await waitFor(() => expect(shapes().slice(2, 2 + expected.length)).toEqual(expected));
      const sent = commands(calls).filter((c) => c.type === 'pasteMarkdown');
      expect(sent).toHaveLength(1);
      expect((sent[0] as { markdown: string }).markdown).toBe(clip.replace(/\r\n/g, '\n'));
    });

    it('sends several paragraphs, a poem, a fence and one line that starts with "- " through the block rules', async () => {
      for (const clip of [
        'Akapit pierwszy.\n\nAkapit drugi.',
        'Raz, dwa\ntrzy, cztery',
        '```rust\nfn main() {}\n```',
        '- Wiersz',
        '## Nagłówek',
      ]) {
        const { calls, container } = await mount(PAGE_SOURCE);
        const { input } = edit(container, '');
        expect(paste(input, plain(clip))).toBe(false);
        await waitFor(() =>
          expect(commands(calls).filter((c) => c.type === 'pasteMarkdown')).toHaveLength(1),
        );
        cleanup();
        useAppStore.getState().dispose();
      }
    });

    it('leaves one line of ordinary text to the browser', async () => {
      const { calls, container } = await mount(PAGE_SOURCE);
      const { input } = edit(container, '');
      expect(paste(input, plain('Zażółć gęślą jaźń'))).toBe(true);
      expect(commands(calls)).toEqual([]);
    });

    it('pastes into the middle of a block, and over a selection, at the right place', async () => {
      const { calls, container } = await mount(PAGE_SOURCE);
      const { input, block } = edit(container, 'Tekst wokół', 5);
      paste(input, plain('- ą\n- ę'));
      await waitFor(() =>
        expect(commands(calls).filter((c) => c.type === 'pasteMarkdown')).toHaveLength(1),
      );
      expect(commands(calls).find((c) => c.type === 'pasteMarkdown')).toEqual(
        expect.objectContaining({ blockId: block.id, text: 'Tekst wokół', from: 5, to: 5 }),
      );

      // Over a selection: the draft goes without it and the paste takes its place.
      cleanup();
      useAppStore.getState().dispose();
      const second = await mount(PAGE_SOURCE);
      const sel = edit(second.container, 'Tekst wokół', 0, 5);
      paste(sel.input, plain('- ą\n- ę'));
      await waitFor(() =>
        expect(commands(second.calls).filter((c) => c.type === 'pasteMarkdown')).toHaveLength(1),
      );
      expect(commands(second.calls).find((c) => c.type === 'pasteMarkdown')).toEqual(
        expect.objectContaining({ text: ' wokół', from: 0, to: 0 }),
      );
    });

    it('nests a list pasted into a nested item under it', async () => {
      const { container } = await mount(`# ${TITLE}\n\n- Rodzic\n  - Dziecko`);
      const { input } = edit(container, 'Dziecko');
      paste(input, plain('- ą\n  - ę\n- ł'));
      await waitFor(() =>
        expect(shapes()).toEqual([
          `# ${TITLE}`,
          'Rodzic',
          '  Dzieckoą',
          '    ę',
          '  ł',
        ]),
      );
    });

    it('puts the text in as the browser would when the shell cannot place it, and says why', async () => {
      const { container } = await mount(PAGE_SOURCE, { failPasteMarkdown: 'Dysk pełny' });
      const { input } = edit(container, '');
      expect(paste(input, plain(QA_LIST))).toBe(false);
      await waitFor(() => expect(input.value).toBe(QA_LIST));
      expect(useAppStore.getState().toasts.map((t) => t.message)).toContain('Dysk pełny');
    });

    it('Ctrl+Shift+V: a paste with HTML takes its plain text, through the block rules, never the HTML', async () => {
      const { calls, container } = await mount(PAGE_SOURCE);
      const { input } = edit(container, '');
      fireEvent.keyDown(input, { key: 'V', code: 'KeyV', ctrlKey: true, shiftKey: true });
      expect(
        paste(
          input,
          clipboard({
            'text/html': '<ul><li><b>a</b></li><li>b</li></ul>',
            'text/plain': '- a\n- b',
          }),
        ),
      ).toBe(false);
      await waitFor(() => expect(shapes().slice(2, 4)).toEqual(['a', 'b']));
      expect(calls.filter((c) => c.method === 'editor.pasteHtml')).toEqual([]);

      // One line stays the browser's plain paste.
      fireEvent.keyDown(input, { key: 'V', code: 'KeyV', ctrlKey: true, shiftKey: true });
      expect(
        paste(input, clipboard({ 'text/html': '<b>ą</b>', 'text/plain': 'ą' })),
      ).toBe(true);
    });

    it('leaves a paste with HTML to the rich-text paste, and pictures to the picture paste', async () => {
      const { calls, container } = await mount(PAGE_SOURCE);
      const { input } = edit(container, '');
      const notPrevented = paste(
        input,
        clipboard({ 'text/html': '<ul><li>a</li></ul>', 'text/plain': 'a\nb' }),
      );
      expect(notPrevented).toBe(false);
      expect(calls.filter((c) => c.method === 'editor.pasteHtml')).toHaveLength(1);
      expect(commands(calls).filter((c) => c.type === 'pasteMarkdown')).toEqual([]);
    });

    it('leaves a paste into a code block to the browser: its text is source', async () => {
      const { calls } = await mount(PAGE_SOURCE);
      cleanup();
      render(
        <BlockItem
          block={{ id: 'blk-code', indent: 0, text: '```js\nlet a = 1;\n```', kind: 'code' }}
          editable
          isFocused
          onPasteMarkdown={async () => 'x'}
        />,
      );
      const input = document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;
      expect(paste(input, plain('- a\n- b'))).toBe(true);
      expect(commands(calls)).toEqual([]);
    });

    it('leaves a paste into a table block to the browser: its text is source', async () => {
      render(
        <BlockItem
          block={{ id: 'blk-table', indent: 0, text: '| a | b |\n|---|---|', kind: 'table' }}
          editable
          isFocused
          onPasteMarkdown={async () => 'x'}
        />,
      );
      const input = document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;
      expect(paste(input, plain('| c | d |\n| e | f |'))).toBe(true);
    });
  });

  describe('the clipboard fallback of Ctrl+Shift+V', () => {
    const CRLF_LIST = '- Element pierwszy\r\n  - Element zagnieżdżony żółw\r\n- Element trzeci';

    it('goes through the block rules in a block, never "- - a"', async () => {
      const readText = vi.fn().mockResolvedValue(CRLF_LIST);
      vi.stubGlobal('navigator', { ...navigator, clipboard: { readText } });
      const { calls, container } = await mount(PAGE_SOURCE);
      const { input } = edit(container, '');
      await act(async () => {
        fireEvent.keyDown(input, { key: 'V', code: 'KeyV', ctrlKey: true, shiftKey: true });
        await new Promise((resolve) => setTimeout(resolve, 0));
        await Promise.resolve();
      });
      await waitFor(() =>
        expect(shapes()).toEqual([
          `# ${TITLE}`,
          'Pierwszy',
          'Element pierwszy',
          '  Element zagnieżdżony żółw',
          'Element trzeci',
          'Tekst wokół',
        ]),
      );
      expect(commands(calls).filter((c) => c.type === 'pasteMarkdown')).toEqual([
        expect.objectContaining({ markdown: QA_LIST_LF, plain: true }),
      ]);
      expect(useAppStore.getState().activePage!.content).not.toContain('- - ');
    });

    it('goes through the block rules in the add-a-block row, in one command', async () => {
      const readText = vi.fn().mockResolvedValue(CRLF_LIST);
      vi.stubGlobal('navigator', { ...navigator, clipboard: { readText } });
      const { calls } = await mount(PAGE_SOURCE);
      fireEvent.click(screen.getByTestId('outliner-append-trigger'));
      const row = await screen.findByTestId<HTMLTextAreaElement>('outliner-append-input');
      await act(async () => {
        fireEvent.keyDown(row, { key: 'V', code: 'KeyV', ctrlKey: true, shiftKey: true });
        await new Promise((resolve) => setTimeout(resolve, 0));
        await Promise.resolve();
      });
      await waitFor(() => expect(texts()).toContain('Element trzeci'));
      expect(commands(calls).map((c) => c.type)).toEqual(['appendBlock']);
      expect(useAppStore.getState().activePage!.content).not.toContain('- - ');
    });
  });

  it('Ctrl+Shift+V from the clipboard API: more than 4 MiB goes in as plain text, and the person is told', async () => {
    const huge = `- ${'żółw '.repeat(1024 * 1024)}\n- b`;
    vi.stubGlobal('navigator', { ...navigator, clipboard: { readText: async () => huge } });
    const { calls, container } = await mount(PAGE_SOURCE);
    const { input } = edit(container, '');
    fireEvent.keyDown(input, { key: 'V', code: 'KeyV', ctrlKey: true, shiftKey: true });
    await waitFor(() =>
      expect(useAppStore.getState().toasts.map((t) => t.message)).toContain(
        'Schowek jest za duży do przekształcenia (ponad 4 MB) — wklejono zwykły tekst.',
      ),
    );
    expect(commands(calls)).toEqual([]);
  });

  describe('typing while the paste is on its way', () => {
    it('the field takes no key until the answer, and the caret is behind the paste then', async () => {
      const { calls, container, gate, release } = await mount(PAGE_SOURCE);
      const { input } = edit(container, 'Tekst wokół', 5);
      gate.held = true;
      paste(input, plain('- raz\n- dwa'));
      await userEvent.keyboard('żół{Backspace}{Enter}');
      expect(input).toHaveAttribute('readonly');
      expect(input.value).toBe('Tekst wokół');
      // A second paste is not taken either.
      paste(input, plain('- trzy\n- cztery'));
      await act(async () => release());
      await waitFor(() => expect(texts()).toContain('dwa wokół'));
      expect(texts()).toContain('Tekstraz');
      await waitFor(() => expect(document.activeElement).toHaveValue('dwa wokół'));
      expect(document.activeElement).not.toHaveAttribute('readonly');
      await userEvent.keyboard('!');
      expect(document.activeElement).toHaveValue('dwa! wokół');
      expect(commands(calls).map((c) => c.type)).toEqual(['pasteMarkdown']);
    });

    it('a paste that stays in the block leaves the field writable, the caret behind it', async () => {
      const { container, gate, release } = await mount(PAGE_SOURCE);
      const { input } = edit(container, '');
      gate.held = true;
      paste(input, plain('- Wiersz ze strzałką'));
      await userEvent.keyboard('ąę');
      await act(async () => release());
      await waitFor(() => expect(input).not.toHaveAttribute('readonly'));
      await userEvent.keyboard('!');
      expect(input.value).toBe('Wiersz ze strzałką!');
    });

    it('a field left meanwhile: nothing is saved over the answer, and the caret stays where the person went', async () => {
      const { calls, container, gate, release } = await mount(PAGE_SOURCE);
      const { input } = edit(container, '');
      gate.held = true;
      paste(input, plain(QA_LIST));
      const { input: other } = edit(container, 'Pierwszy');
      await act(async () => release());
      await waitFor(() => expect(texts()).toContain('Element trzeci'));
      await waitFor(() => expect(container.querySelector('[aria-busy]')).toBeNull());
      expect(other).toHaveFocus();
      expect(commands(calls).map((c) => c.type)).toEqual(['pasteMarkdown']);
    });

    it('a paste that fails leaves the pasted text in the field, writable', async () => {
      const { container } = await mount(PAGE_SOURCE, { failPasteMarkdown: 'Dysk pełny' });
      const { input } = edit(container, '');
      paste(input, plain(QA_LIST));
      await waitFor(() => expect(input.value).toBe(QA_LIST));
      expect(input).not.toHaveAttribute('readonly');
      await userEvent.keyboard('!');
      expect(input.value).toBe(`${QA_LIST}!`);
    });

    it('in the add-a-block row: no key changes the row, and the paste is never saved twice', async () => {
      const { calls, gate, release } = await mount(PAGE_SOURCE);
      const before = shapes();
      fireEvent.click(screen.getByTestId('outliner-append-trigger'));
      const row = await screen.findByTestId<HTMLTextAreaElement>('outliner-append-input');
      gate.held = true;
      paste(row, plain('- raz\n- dwa'));
      await userEvent.keyboard('xyz{Enter}');
      expect(row).toHaveAttribute('readonly');
      expect(row.value).toBe('- raz\n- dwa');
      act(() => row.blur());
      await act(async () => release());
      expect(document.body).toHaveFocus();
      await waitFor(() => expect(shapes()).toEqual([...before, 'raz', 'dwa']));
      await waitFor(() => expect(screen.queryByTestId('outliner-append-input')).toBeNull());
      expect(shapes()).toEqual([...before, 'raz', 'dwa']);
      expect(commands(calls).map((c) => c.type)).toEqual(['appendBlock']);
    });
  });

  /** A lock, a quit or a replace in the notebook asks for what is typed (`flushActiveEdits`). */
  describe('what is typed is asked for while the paste is on its way', () => {
    const LIST = '- żółw\n- gęś';
    /** Asks, and says whether what it waits for is there. */
    const ask = (request = flushActiveEdits) => {
      const asked = { count: 0, done: false };
      act(() => {
        const saves = request();
        asked.count = saves.length;
        void Promise.allSettled(saves).then(() => {
          asked.done = true;
        });
      });
      return asked;
    };
    const settle = () => act(async () => new Promise<void>((resolve) => setTimeout(resolve, 0)));

    async function pasteIntoRow(refusals: ClientOptions = {}) {
      const app = await mount(PAGE_SOURCE, refusals);
      fireEvent.click(screen.getByTestId('outliner-append-trigger'));
      const row = await screen.findByTestId<HTMLTextAreaElement>('outliner-append-input');
      app.gate.held = true;
      paste(row, plain(LIST));
      return { ...app, row, sent: () => commands(app.calls).map((c) => c.type) };
    }

    /** Into a block with something typed in front of it that is not saved yet. */
    async function pasteIntoTypedBlock(refusals: ClientOptions = {}) {
      const app = await mount(PAGE_SOURCE, refusals);
      const { input, block } = edit(app.container, 'Pierwszy');
      fireEvent.change(input, { target: { value: 'Pierwszy ąę ' } });
      input.setSelectionRange(12, 12);
      app.gate.held = true;
      paste(input, plain(LIST));
      return { ...app, input, block, sent: () => commands(app.calls).map((c) => c.type) };
    }

    it('the row: it waits for the paste, which adds the text once', async () => {
      const { release, sent } = await pasteIntoRow();
      const before = texts().length;
      const asked = [ask(), ask()];
      await settle();
      expect(asked).toEqual([
        { count: 1, done: false },
        { count: 1, done: false },
      ]);
      expect(sent()).toEqual(['appendBlock']);
      await act(async () => release());
      await settle();
      expect(asked.map(({ done }) => done)).toEqual([true, true]);
      expect(sent()).toEqual(['appendBlock']);
      expect(texts().slice(-2)).toEqual(['żółw', 'gęś']);
      expect(texts()).toHaveLength(before + 2);
      // Nothing of it is left to be saved by the next one.
      expect(ask().count).toBe(0);
    });

    it('the row: a paste that fails is saved as the text it is, once', async () => {
      const { calls, release, sent } = await pasteIntoRow({ failPasteMarkdown: 'Dysk pełny' });
      const asked = [ask(), ask()];
      await act(async () => release());
      await settle();
      expect(asked.map(({ done }) => done)).toEqual([true, true]);
      expect(sent()).toEqual(['appendBlock', 'appendBlock']);
      expect(commands(calls)[1]).toEqual({
        type: 'appendBlock',
        text: LIST,
        indent: 0,
        isTask: false,
      });
      expect(screen.getByTestId('outliner-append-input')).toHaveValue('');
    });

    // (Home on Android: `androidHome.test.tsx`.)
    it('the row of an app left with Home: the paste adds the text, once', async () => {
      const { release, sent } = await pasteIntoRow();
      const asked = ask(saveOpenFields);
      await act(async () => release());
      await settle();
      expect(asked).toEqual({ count: 1, done: true });
      expect(sent()).toEqual(['appendBlock']);
      expect(ask().count).toBe(0);
    });

    it('the row of an app left with Home: a paste that fails is saved, and stays in the row', async () => {
      const { row, release, sent } = await pasteIntoRow({ failPasteMarkdown: 'Dysk pełny' });
      const asked = ask(saveOpenFields);
      await act(async () => release());
      await settle();
      expect(asked).toEqual({ count: 1, done: true });
      expect(sent()).toEqual(['appendBlock', 'appendBlock']);
      expect(row).toHaveValue(LIST);
      expect(row).not.toHaveAttribute('readonly');
      // The row stands for its block: whoever asks next, or leaves it, writes nothing.
      expect(ask(saveOpenFields).count).toBe(0);
      act(() => row.blur());
      await settle();
      expect(sent()).toHaveLength(2);
    });

    it('the row: it keeps the text when that is refused too', async () => {
      const { row, release, sent } = await pasteIntoRow({
        failPasteMarkdown: 'Dysk pełny',
        failOthers: 'Dysk pełny',
      });
      const asked = ask();
      await act(async () => release());
      await settle();
      expect(asked.done).toBe(true);
      expect(sent()).toEqual(['appendBlock', 'appendBlock']);
      expect(row).toHaveValue(LIST);
      expect(row).not.toHaveAttribute('readonly');
      expect(ask().count).toBe(1);
    });

    it.each([
      ['works', {}, 1],
      ['fails', { failPasteMarkdown: 'Dysk pełny' }, 2],
    ])('the row of a view that is closed meanwhile, and the paste %s', async (_, refusals, count) => {
      const { calls, unmount, release, sent } = await pasteIntoRow(refusals);
      unmount();
      await act(async () => release());
      await settle();
      expect(sent()).toHaveLength(count);
      // (The mock's paste is already in the page when its answer is held.)
      if (count === 2) expect(commands(calls)[1]).toMatchObject({ text: LIST });
      expect(texts().join('\n')).toContain('gęś');
    });

    describe('the row of a page that is left meanwhile', () => {
      const OTHER = 'page-tauri';
      const TYPED = 'na drugiej: łoś';
      async function typeOnTheNextPage(refusals: ClientOptions) {
        const app = await pasteIntoRow(refusals);
        await act(async () => useAppStore.getState().openPage(OTHER));
        app.rerender(<PageLikeOutliner pageId={OTHER} />);
        fireEvent.click(screen.getByTestId('outliner-append-trigger'));
        const row = await screen.findByTestId<HTMLTextAreaElement>('outliner-append-input');
        fireEvent.change(row, { target: { value: TYPED } });
        /** What went out after the paste. */
        const added = () =>
          app.calls
            .filter((c) => c.method === 'editor.command')
            .slice(1)
            .map((c) => c.params);
        return { ...app, added };
      }
      const asText = (pageId: string, text: string) => ({
        pageId,
        command: { type: 'appendBlock', text, indent: 0, isTask: false },
      });

      const FAILS = { failPasteMarkdown: 'Dysk pełny' };

      it.each([
        ['works', {}, []],
        ['fails', FAILS, [asText(PAGE, LIST)]],
      ])('is saved into its page when the paste %s, and the next one keeps its own', async (_, refusals, saved) => {
        const { release, added } = await typeOnTheNextPage(refusals);
        await act(async () => release());
        await settle();
        expect(screen.getByTestId('outliner-append-input')).toHaveValue(TYPED);
        expect(added()).toEqual(saved);
      });

      it('does not keep the next one waiting', async () => {
        const { release, added } = await typeOnTheNextPage(FAILS);
        ask();
        expect(added()).toEqual([asText(OTHER, TYPED)]);
        await act(async () => release());
        await settle();
        expect(added()).toEqual([asText(OTHER, TYPED), asText(PAGE, LIST)]);
      });
    });

    it('a block: what is typed in front of the paste goes with it, once', async () => {
      const { release, sent } = await pasteIntoTypedBlock();
      const asked = ask();
      await settle();
      expect(asked).toEqual({ count: 1, done: false });
      await act(async () => release());
      await settle();
      expect(asked.done).toBe(true);
      expect(sent()).toEqual(['pasteMarkdown']);
      expect(texts().filter((text) => text.includes('ąę'))).toHaveLength(1);
      expect(ask().count).toBe(0);
    });

    it('a block: a paste that fails is saved with what is typed, as the text it is', async () => {
      const { calls, release, sent, block } = await pasteIntoTypedBlock({
        failPasteMarkdown: 'Dysk pełny',
      });
      const asked = ask();
      await act(async () => release());
      await settle();
      expect(asked.done).toBe(true);
      expect(sent()).toEqual(['pasteMarkdown', 'updateBlock']);
      expect(commands(calls)[1]).toMatchObject({
        blockId: block.id,
        text: `Pierwszy ąę ${LIST}`,
        baseText: 'Pierwszy',
      });
    });

    it('a block of an app left with Home: a paste that fails is saved, and stays in the field', async () => {
      const { input, release, sent } = await pasteIntoTypedBlock({ failPasteMarkdown: 'Dysk pełny' });
      const asked = ask(saveOpenFields);
      await act(async () => release());
      await settle();
      expect(asked).toEqual({ count: 1, done: true });
      expect(sent()).toEqual(['pasteMarkdown', 'updateBlock']);
      expect(input).toHaveValue(`Pierwszy ąę ${LIST}`);
      expect(ask(saveOpenFields).count).toBe(0);
      act(() => input.blur());
      await settle();
      expect(sent()).toHaveLength(2);
    });

    it.each([
      ['works', {}, ['pasteMarkdown']],
      ['fails', { failPasteMarkdown: 'Dysk pełny' }, ['pasteMarkdown', 'updateBlock']],
    ])('a block of a view that is closed meanwhile, and the paste %s', async (_, refusals, all) => {
      const { calls, unmount, release, sent } = await pasteIntoTypedBlock(refusals);
      unmount();
      await act(async () => release());
      await settle();
      expect(sent()).toEqual(all);
      if (all.length === 2) {
        expect(commands(calls)[1]).toMatchObject({ text: `Pierwszy ąę ${LIST}` });
      }
    });
  });

  describe('a paste over 4 MiB', () => {
    it('is the browser’s, and the person is told', async () => {
      const { calls, container } = await mount(PAGE_SOURCE);
      const { input } = edit(container, '');
      const huge = `${'wiersz żółw\n'.repeat(Math.ceil((4 * 1024 * 1024) / 12) + 10)}`;
      expect(paste(input, plain(huge))).toBe(true);
      expect(commands(calls)).toEqual([]);
      expect(useAppStore.getState().toasts.map((t) => t.message)).toContain(
        'Schowek jest za duży do przekształcenia (ponad 4 MB) — wklejono zwykły tekst.',
      );
    });
  });

  describe('into the add-a-block row', () => {
    async function openAppendRow(): Promise<HTMLTextAreaElement> {
      fireEvent.click(screen.getByTestId('outliner-append-trigger'));
      return screen.findByTestId<HTMLTextAreaElement>('outliner-append-input');
    }

    it('makes blocks of a pasted list — on a page with a title heading too — and leaves the title alone', async () => {
      const { calls } = await mount(PAGE_SOURCE);
      const before = shapes();
      const row = await openAppendRow();
      expect(paste(row, plain(QA_LIST))).toBe(false);
      await waitFor(() =>
        expect(shapes()).toEqual([
          ...before,
          'Element pierwszy',
          '  Element zagnieżdżony żółw',
          'Element trzeci',
        ]),
      );
      expect(texts()[0]).toBe(`# ${TITLE}`);
      expect(useAppStore.getState().activePage!.content).not.toContain('- - ');
      // One command, so one undo step (as the guide says).
      expect(commands(calls).map((c) => c.type)).toEqual(['appendBlock']);
      await useAppStore.getState().runEditorCommand(PAGE, { type: 'undo' });
      expect(shapes()).toEqual(before);
      await waitFor(() => expect(screen.queryByTestId('outliner-append-input')).toBeNull());
    });

    it('keeps the text in the row, and says why, when the block cannot take it', async () => {
      const { calls } = await mount(PAGE_SOURCE, { failPasteMarkdown: 'Dysk pełny' });
      const row = await openAppendRow();
      paste(row, plain(QA_LIST));
      await waitFor(() => expect(useAppStore.getState().toasts.map((t) => t.message)).toContain('Dysk pełny'));
      expect(row.value).toBe(QA_LIST);
      expect(texts()).not.toContain(QA_LIST);
      expect(commands(calls).map((c) => c.type)).toEqual(['appendBlock']);
    });

    it('leaves one line of ordinary text to the browser', async () => {
      const { calls } = await mount(PAGE_SOURCE);
      const row = await openAppendRow();
      expect(paste(row, plain('Zażółć gęślą jaźń'))).toBe(true);
      expect(commands(calls)).toEqual([]);
    });

    it('does not duplicate a Home-saved append row when a pasted list fails after leaving the page', async () => {
      const { calls, gate, release, rerender } = await mount(PAGE_SOURCE, {
        failPasteMarkdown: 'Dysk pełny',
      });
      const before = texts();
      const row = await openAppendRow();

      // 1. User types into the add-a-block row and Home saves it as a block in the note.
      fireEvent.change(row, { target: { value: 'Zażółć gęślą' } });
      await act(async () => {
        await Promise.all(saveOpenFields());
      });
      expect(texts()).toEqual([...before, 'Zażółć gęślą']);

      // 2. User pastes a multi-line list while the paste command is held in flight and will fail.
      gate.held = true;
      row.setSelectionRange(row.value.length, row.value.length);
      fireEvent.select(row);
      expect(paste(row, plain('- żółw\n- gęś'))).toBe(false);

      // 3. Before the paste fails, user leaves the page for another page.
      rerender(<PageLikeOutliner pageId="page-tauri" />);

      // 4. Now the paste fails; flushPendingAppend saves the row text into the existing block once.
      await act(async () => {
        release();
        for (let i = 0; i < 6; i += 1) await new Promise((resolve) => setTimeout(resolve, 10));
      });

      const pageAfter = await useAppStore.getState().client!.call('page.read', { pageId: PAGE });
      const blocksAfter = pageAfter.blocks.map((b) => b.text);
      const matching = blocksAfter.filter((text) => text.includes('Zażółć gęślą'));
      expect(matching).toEqual(['Zażółć gęślą- żółw\n- gęś']);
      expect(blocksAfter).toEqual([...before, 'Zażółć gęślą- żółw\n- gęś']);
      // The fallback save updated the Home-saved block rather than appending a second copy.
      expect(commands(calls).filter((c) => c.type === 'updateBlock')).toHaveLength(1);
    });
  });
});
