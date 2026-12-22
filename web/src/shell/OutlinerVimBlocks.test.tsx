// Vim in the outliner: `o`, `O`, `p`, `dd`, `2dd`, `J` and `cc` turn into block commands. The
// outliner shows what `PageView` hands it — the blocks WITHOUT the note's title heading — while
// every answer of the shell lists all of them, the heading included: the block a command added
// is found against the store's whole list, never against the shown one.
//
// The Vim engine is a faithful stand-in for the line-wise keys (its answers are the ones the real
// engine gives: `tests/desktop/vim-blocks.test.mjs` and `vim_feed_line_keys_change_the_lines_as_
// the_outliner_expects` in the shell's tests check the real one).
import { act, cleanup, fireEvent, render, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type VimFeedParams,
  type VimFeedResult,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { withoutTitleHeading } from '@/views/PageView';
import { BlockOutliner } from './BlockOutliner';

const PAGE = 'page-nocny2';
const TITLE = 'Nocny 2';

/** The line-wise keys of Vim, as the real engine answers them (see the file's comment). */
function createFakeVim() {
  let mode = 'normal';
  let pending = '';
  let count = '';
  let register: string[] = [];
  return (p: VimFeedParams): VimFeedResult => {
    const lines = p.text.split('\n');
    let line = Math.max(0, Math.min(lines.length - 1, p.line));
    let column = p.column;
    let handled = true;
    const times = () => Math.max(1, Number(count || '1'));
    const settle = () => {
      pending = '';
      count = '';
    };
    const { key } = p;
    if (mode === 'insert') {
      if (key === 'Escape') {
        mode = 'normal';
        column = Math.max(0, column - 1);
      } else {
        handled = false;
      }
    } else if (/^[1-9]$/.test(key) || (key === '0' && count !== '')) {
      count += key;
    } else if (pending === 'd') {
      if (key === 'd') {
        register = lines.splice(line, times());
        if (lines.length === 0) lines.push('');
        line = Math.min(line, lines.length - 1);
        column = 0;
      }
      settle();
    } else if (pending === 'y') {
      if (key === 'y') register = lines.slice(line, line + times());
      settle();
    } else if (pending === 'c') {
      if (key === 'c') {
        lines[line] = '';
        mode = 'insert';
        column = 0;
      }
      settle();
    } else if (key === 'd' || key === 'y' || key === 'c') {
      pending = key;
    } else if (key === 'o') {
      lines.splice(line + 1, 0, '');
      line += 1;
      column = 0;
      mode = 'insert';
      settle();
    } else if (key === 'O') {
      lines.splice(line, 0, '');
      column = 0;
      mode = 'insert';
      settle();
    } else if (key === 'p') {
      lines.splice(line + 1, 0, ...register);
      line += 1;
      column = 0;
      settle();
    } else if (key === 'J') {
      if (line + 1 < lines.length) {
        lines[line] = `${lines[line]} ${lines[line + 1]}`;
        lines.splice(line + 1, 1);
      }
      settle();
    } else if (key === 'k' || key === 'j') {
      line = Math.max(0, Math.min(lines.length - 1, line + (key === 'k' ? -1 : 1)));
      settle();
    } else if (key === 'i') {
      mode = 'insert';
      settle();
    } else {
      settle();
    }
    return {
      text: lines.join('\n'),
      line,
      column,
      mode,
      statusText: mode === 'insert' ? '-- INSERT --' : 'NORMAL',
      commandBuffer: `${count}${pending}`,
      handled,
    };
  };
}

function createClient() {
  const commands: Array<Record<string, unknown>> = [];
  const base = createMockTransport({ language: 'pl' });
  const vim = createFakeVim();
  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'vim.feed') {
        return vim(params as VimFeedParams) as RpcResult<M>;
      }
      if (method === 'editor.command') {
        commands.push((params as RpcParams<'editor.command'>).command as Record<string, unknown>);
      }
      return base.call(method, params);
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  return { client: new BrulionClient(transport), commands };
}

/** What `PageView` does: the outliner shows the blocks without the title heading. */
function TitledOutliner({ hideTitle }: { hideTitle: boolean }) {
  const page = useAppStore((s) => (s.activePage?.id === PAGE ? s.activePage : null));
  const all = page?.blocks ?? [];
  const blocks = hideTitle ? withoutTitleHeading(all, TITLE) : all;
  return (
    <BlockOutliner
      pageId={PAGE}
      pageTitle={TITLE}
      blocks={blocks}
      resolveAssetUrl={(target) => `/${target}`}
    />
  );
}

const stored = () => useAppStore.getState().activePage!.blocks;
const texts = () => stored().map((b) => b.text);

describe('Vim keys in the outliner when the title heading is hidden', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  async function mount(source: string, hideTitle = true) {
    const { client, commands } = createClient();
    await useAppStore.getState().bootstrap(client);
    await useAppStore.getState().openPage(PAGE);
    await useAppStore.getState().runEditorCommand(PAGE, { type: 'replaceSource', source });
    useAppStore.setState({ vimModeEnabled: true, vimMode: 'normal' });
    const view = render(<TitledOutliner hideTitle={hideTitle} />);
    commands.length = 0;
    return { container: view.container, commands };
  }

  const field = (container: HTMLElement, blockId: string) =>
    container.querySelector<HTMLTextAreaElement>(`textarea[data-block-input="${blockId}"]`);

  async function edit(container: HTMLElement, text: string) {
    const block = stored().find((b) => b.text === text);
    if (!block) throw new Error(`no block "${text}" in ${JSON.stringify(texts())}`);
    const row = container.querySelector<HTMLElement>(`[data-block-id="${block.id}"]`)!;
    fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
    await waitFor(() => expect(document.activeElement).toBe(field(container, block.id)));
    return field(container, block.id)!;
  }

  /** Presses keys one after another, each into the field that has the keyboard by then. */
  async function press(el: HTMLElement, keys: string[]) {
    for (const [i, key] of keys.entries()) {
      const target = i === 0 ? el : (document.activeElement as HTMLElement);
      await act(async () => {
        fireEvent.keyDown(target, { key });
        await new Promise((resolve) => setTimeout(resolve, 0));
      });
    }
  }

  /** The block that has the keyboard now, as its text and place among all blocks. */
  function focusedBlock(container: HTMLElement) {
    const el = document.activeElement as HTMLElement | null;
    const id = el?.getAttribute('data-block-input') ?? null;
    return { id, el, index: stored().findIndex((b) => b.id === id), inContainer: !!el && container.contains(el) };
  }

  const NOTE = `# ${TITLE}\n\n- Wiersz A\n- Wiersz B\n- Wiersz C`;

  it('has the title heading as a block the outliner does not show', async () => {
    const { container } = await mount(NOTE);
    expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz B', 'Wiersz C']);
    expect(container.querySelectorAll('[data-block-id]').length).toBe(3);
  });

  it('`o` opens a block below, gives it the keyboard in Insert mode and keeps what is typed at once', async () => {
    const { container } = await mount(NOTE);
    const a = await edit(container, 'Wiersz B');
    await press(a, ['Escape', 'o']);

    await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz B', '', 'Wiersz C']));
    await waitFor(() => expect(focusedBlock(container).index).toBe(3));
    expect(useAppStore.getState().vimMode).toBe('insert');

    const typed = 'Nowy żółw ąęćńśź';
    const created = focusedBlock(container).el as HTMLTextAreaElement;
    fireEvent.change(created, { target: { value: typed, selectionStart: typed.length } });
    await press(created, ['Escape']);
    await waitFor(() =>
      expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz B', typed, 'Wiersz C']),
    );
    expect(focusedBlock(container).index).toBe(3);
  });

  it('`O` on the first shown block opens the new one above it, under the title, and focuses it', async () => {
    const { container } = await mount(NOTE);
    const firstId = stored()[1]!.id;
    const a = await edit(container, 'Wiersz A');
    await press(a, ['Escape', 'O']);

    await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, '', 'Wiersz A', 'Wiersz B', 'Wiersz C']));
    // The first block is the same block.
    expect(stored()[2]!.id).toBe(firstId);
    await waitFor(() => expect(focusedBlock(container).index).toBe(1));
    expect(focusedBlock(container).inContainer).toBe(true);
  });

  it('`O` on a middle block opens the new one right above it', async () => {
    const { container } = await mount(NOTE);
    const b = await edit(container, 'Wiersz B');
    await press(b, ['Escape', 'O']);
    await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', '', 'Wiersz B', 'Wiersz C']));
    await waitFor(() => expect(focusedBlock(container).index).toBe(2));
  });

  it('`O` on the first block of a note with no title heading moves the new block over it and keeps the first block', async () => {
    const { container } = await mount('- Wiersz A\n- Wiersz B', false);
    const firstId = stored()[0]!.id;
    const a = await edit(container, 'Wiersz A');
    await press(a, ['Escape', 'O']);
    await waitFor(() => expect(texts()).toEqual(['', 'Wiersz A', 'Wiersz B']));
    expect(stored()[1]!.id).toBe(firstId);
    await waitFor(() => expect(focusedBlock(container).index).toBe(0));
  });

  it('`yy` then `p` puts a copy below and focuses it; `2yy` then `p` puts two', async () => {
    const { container } = await mount(NOTE);
    const a = await edit(container, 'Wiersz A');
    await press(a, ['Escape', 'y', 'y', 'p']);
    await waitFor(() =>
      expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz A', 'Wiersz B', 'Wiersz C']),
    );
    await waitFor(() => expect(focusedBlock(container).index).toBe(2));

    const c = await edit(container, 'Wiersz C');
    await press(c, ['Escape', '2', 'y', 'y']);
    // `2yy` on the last line takes the last line only; on B it takes B and C.
    const b = await edit(container, 'Wiersz B');
    await press(b, ['Escape', '2', 'y', 'y', 'p']);
    await waitFor(() =>
      expect(texts()).toEqual([
        `# ${TITLE}`,
        'Wiersz A',
        'Wiersz A',
        'Wiersz B',
        'Wiersz B',
        'Wiersz C',
        'Wiersz C',
      ]),
    );
    await waitFor(() => expect(focusedBlock(container).index).toBe(4));
  });

  describe('dd', () => {
    it('deletes the first, a middle and the last block and focuses the neighbour in Normal mode', async () => {
      const { container, commands } = await mount(NOTE);
      const a = await edit(container, 'Wiersz A');
      await press(a, ['Escape', 'd', 'd']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz B', 'Wiersz C']));
      expect(commands.filter((c) => c.type === 'deleteBlock')).toHaveLength(1);
      expect(commands.some((c) => c.type === 'updateBlock' && c.text === '')).toBe(false);
      await waitFor(() => expect(focusedBlock(container).index).toBe(1));
      expect(stored()[focusedBlock(container).index]!.text).toBe('Wiersz B');
      expect(useAppStore.getState().vimMode).toBe('normal');

      // A second `dd` deletes the next one: nothing is left behind to be emptied.
      await press(focusedBlock(container).el!, ['d', 'd']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz C']));
      await waitFor(() => expect(stored()[focusedBlock(container).index]?.text).toBe('Wiersz C'));

      // The last block: the focus goes to the one before it.
      await press(focusedBlock(container).el!, ['d', 'd']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, '']));
    });

    it('deletes the last of several blocks and focuses the one before it', async () => {
      const { container } = await mount(NOTE);
      const c = await edit(container, 'Wiersz C');
      await press(c, ['Escape', 'd', 'd']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz B']));
      await waitFor(() => expect(stored()[focusedBlock(container).index]?.text).toBe('Wiersz B'));
    });

    it('deletes a middle block and focuses the one that took its place', async () => {
      const { container } = await mount(NOTE);
      const b = await edit(container, 'Wiersz B');
      await press(b, ['Escape', 'd', 'd']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz C']));
      await waitFor(() => expect(stored()[focusedBlock(container).index]?.text).toBe('Wiersz C'));
    });

    it('leaves one empty block when the only block is deleted', async () => {
      const { container } = await mount(`# ${TITLE}\n\n- Jedyny`);
      const only = await edit(container, 'Jedyny');
      await press(only, ['Escape', 'd', 'd']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, '']));
      // The empty block is the page's last: another `dd` does not multiply it.
      await press(focusedBlock(container).el!, ['d', 'd']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, '']));
    });

    it('is one undo step, and the text of `dd` comes back with `p`', async () => {
      const { container } = await mount(NOTE);
      const b = await edit(container, 'Wiersz B');
      await press(b, ['Escape', 'd', 'd']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz C']));
      await useAppStore.getState().runEditorCommand(PAGE, { type: 'undo' });
      expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz B', 'Wiersz C']);

      const again = await edit(container, 'Wiersz B');
      await press(again, ['Escape', 'd', 'd']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz C']));
      await press(focusedBlock(container).el!, ['k', 'p']);
      await waitFor(() =>
        expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz B', 'Wiersz C']),
      );
    });

    it('takes out a parent alone and lifts its children; a count takes whole lines', async () => {
      const { container } = await mount(`# ${TITLE}\n\n- Rodzic\n  - Dziecko\n- Drugi\n- Trzeci`);
      const parent = await edit(container, 'Rodzic');
      await press(parent, ['Escape', 'd', 'd']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'Dziecko', 'Drugi', 'Trzeci']));
      expect(stored()[1]!.indent).toBe(0);

      const second = await edit(container, 'Drugi');
      await press(second, ['Escape', '2', 'd', 'd']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'Dziecko']));
      await waitFor(() => expect(stored()[focusedBlock(container).index]?.text).toBe('Dziecko'));
    });
  });

  it('`J` joins the next line into this block and deletes the next block', async () => {
    const { container } = await mount(NOTE);
    const a = await edit(container, 'Wiersz A');
    await press(a, ['Escape', 'J']);
    await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A Wiersz B', 'Wiersz C']));
  });

  it('`cc` empties the block and keeps it, in Insert mode', async () => {
    const { container, commands } = await mount(NOTE);
    const b = await edit(container, 'Wiersz B');
    await press(b, ['Escape', 'c', 'c']);
    await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', '', 'Wiersz C']));
    expect(commands.some((c) => c.type === 'deleteBlock' || c.type === 'removeRange')).toBe(false);
    expect(useAppStore.getState().vimMode).toBe('insert');
  });
});
