// Vim in the outliner: `o`, `O`, `p`, `dd`, `2dd`, `J` and `cc` turn into block commands. The
// outliner shows what `PageView` hands it — the blocks WITHOUT the note's title heading — while
// every answer of the shell lists all of them, the heading included: the block a command added
// is found against the store's whole list, never against the shown one.
//
// The Vim engine is a faithful stand-in for the line-wise keys (its answers are the ones the real
// engine gives: `tests/desktop/vim-blocks.test.mjs` and `vim_feed_line_keys_change_the_lines_as_
// the_outliner_expects` in the shell's tests check the real one).
import { act, cleanup, fireEvent, render, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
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
  const reset = (to?: string) => {
    mode = to ?? 'normal';
    pending = '';
    count = '';
  };
  let mode = 'normal';
  let pending = '';
  let count = '';
  let register: string[] = [];
  let previousText: string | null = null;
  const feed = (p: VimFeedParams): VimFeedResult => {
    // As the real engine: the mode the caller says is the mode the engine is put into.
    if (p.mode === 'normal' && mode === 'insert') mode = 'normal';
    else if (p.mode === 'insert' && mode === 'normal') mode = 'insert';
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
        previousText = p.text;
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
    } else if (key === 'x') {
      lines[line] = `${lines[line]!.slice(0, column)}${lines[line]!.slice(column + 1)}`;
      column = Math.max(0, Math.min(column, lines[line]!.length - 1));
      settle();
    } else if (key === 'u') {
      // The engine's own history: the line is brought back as text.
      if (previousText !== null) {
        lines.splice(0, lines.length, ...previousText.split('\n'));
        previousText = null;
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
  return { feed, reset };
}

function createClient() {
  const commands: Array<Record<string, unknown>> = [];
  const feeds: VimFeedParams[] = [];
  /**
   * While `held` is set the engine's answers wait: `release()` lets them go, in order. `before`
   * runs before the answer of any call (a delay, or a throw: the call fails).
   */
  const gate = {
    held: false,
    waiting: [] as Array<() => void>,
    before: null as null | ((method: string, command?: string) => Promise<void> | void),
  };
  const release = () => {
    gate.held = false;
    for (const go of gate.waiting.splice(0)) go();
  };
  const base = createMockTransport({ language: 'pl' });
  const vim = createFakeVim();
  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'vim.feed') {
        feeds.push(params as VimFeedParams);
        const answer = vim.feed(params as VimFeedParams) as RpcResult<M>;
        await gate.before?.(method);
        if (gate.held) await new Promise<void>((go) => gate.waiting.push(go));
        return answer;
      }
      if (method === 'vim.reset') vim.reset((params as RpcParams<'vim.reset'>).mode);
      if (method === 'editor.command') {
        const { command } = params as RpcParams<'editor.command'>;
        commands.push(command as Record<string, unknown>);
        await gate.before?.(method, command.type);
      }
      return base.call(method, params);
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  return { client: new BrulionClient(transport), commands, feeds, gate, release };
}

/** What `PageView` does: the outliner shows the blocks without the title heading. */
function TitledOutliner({ hideTitle }: { hideTitle: boolean }) {
  const page = useAppStore((s) => s.activePage);
  const all = page?.blocks ?? [];
  const blocks = hideTitle ? withoutTitleHeading(all, TITLE) : all;
  return (
    <BlockOutliner
      pageId={page?.id ?? PAGE}
      pageTitle={TITLE}
      blocks={blocks}
      resolveAssetUrl={(target) => `/${target}`}
    />
  );
}

const stored = () => useAppStore.getState().activePage!.blocks;
const texts = () => stored().map((b) => b.text);
const shapes = () => stored().map((b) => `${'  '.repeat(b.indent)}${b.text}`);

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
    const { client, commands, feeds, gate, release } = createClient();
    await useAppStore.getState().bootstrap(client);
    // (Not a command of the editor: `u` cannot take the note itself back.)
    await client.call('page.write', { pageId: PAGE, content: source });
    await useAppStore.getState().openPage(PAGE);
    useAppStore.setState({ vimModeEnabled: true, vimMode: 'normal' });
    const view = render(<TitledOutliner hideTitle={hideTitle} />);
    commands.length = 0;
    return { container: view.container, commands, feeds, gate, release };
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

  /** Time for the last key to be done (its answer, the caret in its block). */
  const wait = (ms: number) => act(() => new Promise<void>((done) => setTimeout(done, ms)));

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

  describe('keys pressed before the engine has answered', () => {
    it('read with the mode `o` left, never the mode before it: what is typed at once goes into the new block', async () => {
      const { container, feeds, gate, release, commands } = await mount(NOTE);
      const b = await edit(container, 'Wiersz B');
      await press(b, ['Escape']);
      await wait(30);
      feeds.length = 0;
      gate.held = true;
      // `o` is on its way; the person types on: `dd` and `x` would be commands in Normal mode.
      act(() => {
        fireEvent.keyDown(b, { key: 'o' });
        for (const key of ['d', 'd', 'x', 'ż']) fireEvent.keyDown(b, { key });
      });
      expect(feeds.map((f) => f.key)).toEqual(['o']);
      // Nothing was typed into the old block either.
      expect(b.value).toBe('Wiersz B');
      await act(async () => {
        release();
        await new Promise((resolve) => setTimeout(resolve, 0));
      });
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz B', '', 'Wiersz C']));
      await waitFor(() => expect(focusedBlock(container).index).toBe(3));
      await waitFor(() => expect((document.activeElement as HTMLTextAreaElement).value).toBe('ddxż'));
      // The typed keys were never fed to the engine as Normal-mode commands.
      expect(feeds.map((f) => f.key)).toEqual(['o']);
      expect(commands.some((c) => c.type === 'deleteBlock' || c.type === 'removeRange')).toBe(false);

      // Esc is the engine's, with the mode the engine is in, and the typing is saved.
      await press(document.activeElement as HTMLElement, ['Escape']);
      expect(feeds.at(-1)).toMatchObject({ key: 'Escape', mode: 'insert' });
      await waitFor(() =>
        expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz B', 'ddxż', 'Wiersz C']),
      );
    });

    it('handles keys one at a time: a second command waits for the first one’s answer, and Esc after `o` is read in Insert mode', async () => {
      const { container, feeds, gate, release } = await mount(NOTE);
      const a = await edit(container, 'Wiersz A');
      await press(a, ['Escape']);
      await wait(30);
      feeds.length = 0;
      gate.held = true;
      act(() => {
        fireEvent.keyDown(a, { key: 'o' });
        fireEvent.keyDown(a, { key: 'Escape' });
      });
      expect(feeds.map((f) => f.key)).toEqual(['o']);
      await act(async () => {
        release();
        await new Promise((resolve) => setTimeout(resolve, 0));
      });
      await waitFor(() => expect(feeds.map((f) => f.key)).toEqual(['o', 'Escape']));
      expect(feeds[1]).toMatchObject({ mode: 'insert' });
      await waitFor(() => expect(useAppStore.getState().vimMode).toBe('normal'));
      expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', '', 'Wiersz B', 'Wiersz C']);
    });

    const ALL = [`# ${TITLE}`, 'Wiersz A', 'Wiersz B', 'Wiersz C'];
    const mode = () => useAppStore.getState().vimMode;

    /** `o` on Wiersz B with its answer held back, then `keys` at once. */
    async function heldO(keys: Array<Partial<KeyboardEventInit>>) {
      const mounted = await mount(NOTE);
      const b = await edit(mounted.container, 'Wiersz B');
      await press(b, ['Escape']);
      await wait(30);
      mounted.feeds.length = 0;
      mounted.commands.length = 0;
      mounted.gate.held = true;
      act(() => {
        fireEvent.keyDown(b, { key: 'o' });
        for (const key of keys) fireEvent.keyDown(b, key);
      });
      const release = async () => {
        await act(async () => mounted.release());
        await wait(30);
      };
      return { ...mounted, b, release };
    }
    const letters = (text: string) => Array.from(text, (key) => ({ key }));

    /** The keyboard is in no field, and the next click starts in Normal mode. */
    async function expectNowhere(container: HTMLElement, feeds: VimFeedParams[]) {
      await waitFor(() => expect(document.activeElement).toBe(document.body));
      expect(mode()).toBe('normal');
      expect(feeds.map((f) => f.key)).toEqual(['o']);
      expect(texts()).toEqual(ALL);
      await userEvent.keyboard('dd');
      expect(texts()).toEqual(ALL);
      expect(useAppStore.getState().toasts.length).toBeGreaterThan(0);
      const c = await edit(container, 'Wiersz C');
      await press(c, ['d', 'd']);
      await waitFor(() => expect(texts()).toEqual(ALL.slice(0, 3)));
    }

    it('the engine fails: the keys after it are dropped, and the block gives the keyboard up', async () => {
      const { container, feeds, gate } = await mount(NOTE);
      const b = await edit(container, 'Wiersz B');
      await press(b, ['Escape']);
      await wait(30);
      feeds.length = 0;
      gate.before = async (method) => {
        if (method === 'vim.feed') throw new Error('zerwane połączenie');
      };
      act(() => {
        for (const key of ['o', 'd', 'd']) fireEvent.keyDown(b, { key });
      });
      await wait(30);
      gate.before = null;
      await expectNowhere(container, feeds);
    });

    it('the engine never answers: the same after a second, and an answer that comes later changes nothing', async () => {
      const { container, feeds, release } = await heldO(letters('dd'));
      await waitFor(() => expect(document.activeElement).toBe(document.body), { timeout: 2500 });
      await release();
      expect(mode()).toBe('normal');
      await expectNowhere(container, feeds);
    });

    it('the block cannot be opened: nothing typed for it lands in the old one', async () => {
      const { container, feeds, gate } = await mount(NOTE);
      const b = await edit(container, 'Wiersz B');
      await press(b, ['Escape']);
      await wait(30);
      feeds.length = 0;
      gate.before = async (_, command) => {
        if (command === 'insertBlockAfter') throw new Error('dysk pełny');
      };
      act(() => {
        for (const key of ['o', 'd', 'd']) fireEvent.keyDown(b, { key });
      });
      await wait(30);
      gate.before = null;
      expect(useAppStore.getState().toasts.map((t) => t.message)).toContain('dysk pełny');
      await expectNowhere(container, feeds);
    });

    it('a click on another block ends it: no block opens, and the keys after the click wait until the engine says its mode', async () => {
      const { container, feeds, commands, release } = await heldO(letters('dd'));
      const row = container.querySelector<HTMLElement>(`[data-block-id="${stored()[3]!.id}"]`)!;
      await userEvent.click(row.querySelector<HTMLElement>('.block-content')!);
      const c = field(container, stored()[3]!.id)!;
      await waitFor(() => expect(c).toHaveFocus());
      c.setSelectionRange(8, 8);
      // The mode is not known yet: neither typing nor a command.
      await userEvent.keyboard('dd');
      expect(c).toHaveValue('Wiersz C');
      await release();
      expect(mode()).toBe('insert');
      expect(c).toHaveFocus();
      expect(c).toHaveValue('Wiersz Cdd');
      await userEvent.keyboard('x');
      expect(c).toHaveValue('Wiersz Cddx');
      expect(feeds.map((f) => f.key)).toEqual(['o']);
      expect(commands).toEqual([]);
      expect(texts()).toEqual(ALL);
    });

    it('typing that cannot be saved when the block gives the keyboard up is said', async () => {
      const { container, gate } = await mount(NOTE);
      const b = await edit(container, 'Wiersz B');
      await press(b, ['Escape', 'i']);
      await wait(30);
      fireEvent.change(b, { target: { value: 'Wiersz B i dalej', selectionStart: 16 } });
      gate.before = async (_, command) => {
        if (command === 'updateBlock') throw new Error('dysk pełny');
      };
      act(() => b.blur());
      await waitFor(() =>
        expect(useAppStore.getState().toasts.map((t) => t.message)).toContain('dysk pełny'),
      );
    });

    it('half a command does not wait for its rest in the block clicked next', async () => {
      const { container, feeds } = await mount(NOTE);
      const b = await edit(container, 'Wiersz B');
      await press(b, ['Escape', 'd']);
      await wait(30);
      expect(useAppStore.getState().vimCommandBuffer).toBe('d');
      const row = container.querySelector<HTMLElement>(`[data-block-id="${stored()[3]!.id}"]`)!;
      await userEvent.click(row.querySelector<HTMLElement>('.block-content')!);
      await press(document.activeElement as HTMLElement, ['d']);
      await wait(30);
      expect(feeds.at(-1)).toMatchObject({ key: 'd', line: 2 });
      expect(texts()).toEqual(ALL);
      await press(document.activeElement as HTMLElement, ['d']);
      await waitFor(() => expect(texts()).toEqual(ALL.slice(0, 3)));
    });

    it.each<[string, () => Promise<unknown> | void]>([
      ['another page', () => act(() => useAppStore.getState().openPage('page-tauri'))],
      [
        'the lock',
        () =>
          act(() =>
            useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, locked: true } })),
          ),
      ],
      [
        'a field elsewhere',
        () => {
          const search = document.createElement('input');
          search.setAttribute('data-test-search', '');
          document.body.append(search);
          act(() => search.focus());
        },
      ],
    ])('%s ends it: no block opens, and the keyboard stays where it is', async (_, leave) => {
      const { commands, feeds, release } = await heldO(letters('dd'));
      await leave();
      const active = document.activeElement;
      await release();
      expect(commands).toEqual([]);
      expect(feeds.map((f) => f.key)).toEqual(['o']);
      expect(document.activeElement).toBe(active);
      await act(() => useAppStore.getState().openPage(PAGE));
      expect(texts()).toEqual(ALL);
      document.querySelector('[data-test-search]')?.remove();
    });

    it('a composition ends it, and Enter ends it after what was typed before', async () => {
      const composed = await heldO(letters('d'));
      fireEvent.compositionStart(composed.b);
      await composed.release();
      expect(composed.commands).toEqual([]);
      expect(texts()).toEqual(ALL);
      cleanup();
      useAppStore.getState().dispose();

      // What follows Enter would go where it did not lead: it goes nowhere.
      const { release } = await heldO([...letters('ab'), { key: 'Enter' }, ...letters('dd')]);
      await release();
      await waitFor(() => expect(document.activeElement).toBe(document.body));
      await userEvent.keyboard('dd');
      await waitFor(() =>
        expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz B', 'ab', 'Wiersz C']),
      );
    });

    it('types what AltGr and Option give, and leaves modifiers and shortcuts out', async () => {
      const altGr = { ctrlKey: true, altKey: true, modifierAltGraph: true };
      const { release } = await heldO([
        { key: 'Control', ctrlKey: true },
        { key: 'AltGraph', ...altGr },
        { key: '@', ...altGr },
        { key: '{', ...altGr },
        { key: 'ą', ctrlKey: true, altKey: true },
        { key: 'ł', altKey: true },
        { key: 'Process' },
        { key: 'ż' },
        { key: 'Backspace' },
      ]);
      await release();
      await waitFor(() => expect(document.activeElement).toHaveValue('@{ął'));
    });
  });

  describe('a sync changes the block while it is edited', () => {
    /** Another device writes `text` into the block, past the editor. */
    const sync = (id: string, text: string) =>
      useAppStore.getState().runEditorCommand(PAGE, { type: 'updateBlock', blockId: id, text });

    it.each([
      ['Esc after typing', ['Escape']],
      ['`x` with typing not saved yet', ['x']],
    ])('%s: the block shows the synced text, the typing is beside it, the caret goes there', async (_, keys) => {
      const { container, commands } = await mount(NOTE);
      const b = await edit(container, 'Wiersz B');
      await press(b, ['Escape', 'i']);
      await wait(30);
      fireEvent.change(b, { target: { value: 'Moje pisanie', selectionStart: 12 } });
      const id = stored()[2]!.id;
      await act(() => sync(id, 'Z synchronizacji'));
      expect(b).toHaveValue('Moje pisanie');
      if (keys[0] === 'x') act(() => useAppStore.setState({ vimMode: 'normal' }));
      commands.length = 0;
      await press(b, keys);
      await waitFor(() => expect(stored()).toHaveLength(5));
      const kept = stored()[3]!;
      expect(kept.text).toMatch(/^Moje pisani/);
      expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Z synchronizacji', kept.text, 'Wiersz C']);
      await waitFor(() => expect(focusedBlock(container).id).toBe(kept.id));
      // Nothing else is written to the block, now or when the editor goes on.
      await press(focusedBlock(container).el!, ['Escape', 'x', 'o', 'Escape']);
      await waitFor(() => expect(stored()).toHaveLength(6));
      expect(stored()[2]!.text).toBe('Z synchronizacji');
      expect(commands.filter((c) => c.type === 'updateBlock' && c.blockId === id)).toHaveLength(1);
      expect(
        commands.filter((c) => c.type === 'updateBlock').every((c) => typeof c.baseText === 'string'),
      ).toBe(true);
    });
  });

  it('`O` on the first block is one command and one undo step', async () => {
    const { container, commands } = await mount(NOTE);
    const a = await edit(container, 'Wiersz A');
    await press(a, ['Escape', 'O']);
    await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, '', 'Wiersz A', 'Wiersz B', 'Wiersz C']));
    expect(commands.map((c) => c.type).filter((t) => t !== 'updateBlock')).toEqual(['insertBlockBefore']);
    await useAppStore.getState().runEditorCommand(PAGE, { type: 'undo' });
    expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz B', 'Wiersz C']);
  });

  describe('zoomed into a block', () => {
    const TREE = `# ${TITLE}\n\n- Rodzic\n  - Dziecko A\n  - Dziecko B\n- Inny`;

    async function zoomInto(container: HTMLElement) {
      const parent = stored().find((b) => b.text === 'Rodzic')!;
      fireEvent.click(within(container).getByTestId(`block-handle-${parent.id}`));
      await waitFor(() => expect(container.querySelectorAll('[data-block-id]').length).toBe(3));
    }

    it('`o` on the zoomed block opens its first child, shown and focused', async () => {
      const { container } = await mount(TREE);
      await zoomInto(container);
      const root = await edit(container, 'Rodzic');
      await press(root, ['Escape', 'o']);
      await waitFor(() =>
        expect(shapes()).toEqual([`# ${TITLE}`, 'Rodzic', '  ', '  Dziecko A', '  Dziecko B', 'Inny']),
      );
      await waitFor(() => expect(focusedBlock(container).index).toBe(2));
      expect(container.contains(document.activeElement)).toBe(true);
    });

    it.each(['o', 'O'])('`%s` on a folded zoomed block unfolds it, and the typing is in its new child', async (key) => {
      const { container } = await mount(TREE);
      await zoomInto(container);
      const id = stored().find((b) => b.text === 'Rodzic')!.id;
      await act(() =>
        useAppStore.getState().runEditorCommand(PAGE, { type: 'toggleBlockFold', blockId: id }),
      );
      await waitFor(() => expect(container.querySelectorAll('[data-block-id]').length).toBe(1));
      const root = await edit(container, 'Rodzic');
      await press(root, ['Escape', key]);
      act(() => {
        fireEvent.keyDown(document.activeElement!, { key: 'd' });
      });
      await waitFor(() => expect(focusedBlock(container).index).toBe(2));
      expect(stored()[1]!.collapsed ?? false).toBe(false);
      expect(shapes()).toEqual([`# ${TITLE}`, 'Rodzic', '  ', '  Dziecko A', '  Dziecko B', 'Inny']);
    });

    it('`O` on the zoomed block also opens a first child (nothing is opened above what is shown); `O` on its first child opens one above it', async () => {
      const { container } = await mount(TREE);
      await zoomInto(container);
      const root = await edit(container, 'Rodzic');
      await press(root, ['Escape', 'O']);
      await waitFor(() =>
        expect(shapes()).toEqual([`# ${TITLE}`, 'Rodzic', '  ', '  Dziecko A', '  Dziecko B', 'Inny']),
      );
      const first = await edit(container, 'Dziecko A');
      await press(first, ['Escape', 'O']);
      await waitFor(() =>
        expect(shapes()).toEqual([`# ${TITLE}`, 'Rodzic', '  ', '  ', '  Dziecko A', '  Dziecko B', 'Inny']),
      );
    });
  });

  it('`u` after `dd` undoes the command: the same blocks come back, none is made anew', async () => {
    const { container, commands } = await mount(NOTE);
    const ids = stored().map((b) => b.id);
    const b = await edit(container, 'Wiersz B');
    await press(b, ['Escape', 'd', 'd']);
    await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz C']));
    await press(document.activeElement as HTMLElement, ['u']);
    await waitFor(() =>
      expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz B', 'Wiersz C']),
    );
    expect(stored().map((x) => x.id)).toEqual(ids);
    expect(commands.filter((c) => c.type === 'undo')).toHaveLength(1);
    expect(commands.some((c) => c.type === 'insertBlockAfter')).toBe(false);
  });

  it('saves the typing of Insert mode with the text the block was typed from, so a synced change is not overwritten', async () => {
    const { container, commands } = await mount(NOTE);
    const b = await edit(container, 'Wiersz B');
    await press(b, ['Escape', 'i']);
    const field = document.activeElement as HTMLTextAreaElement;
    fireEvent.change(field, { target: { value: 'Wiersz B żółw', selectionStart: 13 } });
    commands.length = 0;
    await press(field, ['Escape']);
    await waitFor(() => expect(commands.some((c) => c.type === 'updateBlock')).toBe(true));
    expect(commands.find((c) => c.type === 'updateBlock')).toMatchObject({
      text: 'Wiersz B żółw',
      baseText: 'Wiersz B',
    });
  });

  // Random sequences of keys, seeded. What is typed in Insert mode is a Greek letter, used once in
  // a sequence and no command of Vim's; the blocks hold no letter that is a command.
  describe('random keys, answers late or failing', () => {
    const RANDOM_NOTE = `# ${TITLE}\n\n- ĄĄ 1\n- ĘĘ 2\n- ŻŻ 3`;
    const GREEK = 'αβγδεζηθικλμνξοπρστυφχψωΓΔΘΛΞΠΣΦΨΩ';
    const COMMANDS = /[oOpdxcui]/;
    const seeds = (from: number) =>
      Array.from({ length: Number(import.meta.env.VITE_VIM_SEEDS ?? 6) }, (_, i) => from + i);

    /** A small seeded generator (mulberry32). */
    function random(seed: number) {
      let state = seed;
      return () => {
        state = (state + 0x6d2b79f5) | 0;
        let t = Math.imul(state ^ (state >>> 15), 1 | state);
        t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
        return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
      };
    }
    const pick = <T,>(next: () => number, list: readonly T[]): T => list[Math.floor(next() * list.length)]!;
    const turn = (ms = 0) => act(() => new Promise<void>((done) => setTimeout(done, ms)));

    /** Types one key as a keyboard does: into whatever has the focus, or nowhere. */
    async function strike(key: string) {
      const target = document.activeElement ?? document.body;
      await act(async () => {
        const goesOn = fireEvent.keyDown(target, { key });
        if (goesOn && key.length === 1 && target instanceof HTMLTextAreaElement && !target.readOnly) {
          const at = target.selectionStart;
          const value = `${target.value.slice(0, at)}${key}${target.value.slice(target.selectionEnd)}`;
          fireEvent.input(target, { target: { value } });
          target.setSelectionRange(at + 1, at + 1);
        }
      });
    }

    /** The keys a person presses who knows Vim: `insert` is the mode they have to be in. */
    function keysOf(next: () => number, count: number): string[] {
      const keys: string[] = [];
      let insert = false;
      let letter = 0;
      while (keys.length < count) {
        if (insert) {
          if (next() < 0.35) {
            keys.push('Escape');
            insert = false;
          } else {
            keys.push(GREEK[letter++ % GREEK.length]!);
          }
        } else {
          const command = pick(next, ['o', 'O', 'p', 'dd', 'x', 'cc', 'i', 'u', 'k', 'j']);
          keys.push(...command);
          insert = ['o', 'O', 'cc', 'i'].includes(command);
        }
      }
      if (insert) keys.push('Escape');
      return keys;
    }

    /** Until nothing is on its way: no call in twelve turns (React draws at the end of each). */
    async function settled(gate: { before: unknown }, calls: () => number) {
      gate.before = null;
      for (let quiet = 0, seen = calls(); quiet < 12; quiet += 1) {
        await turn(10);
        if (seen !== calls()) quiet = 0;
        seen = calls();
      }
    }

    it.each(seeds(1000))('typed at once or slowly, seed %i: the same note', async (seed) => {
      const keys = keysOf(random(seed), 14);
      const run = async (fast: boolean) => {
        const next = random(seed + 1);
        const { container, gate, feeds, commands } = await mount(RANDOM_NOTE);
        const start = await edit(container, 'ĘĘ 2');
        await press(start, ['Escape']);
        feeds.length = 0;
        if (fast) gate.before = () => new Promise((done) => setTimeout(done, next() * 12));
        for (const key of keys) {
          await strike(key);
          if (!fast) await turn(20);
        }
        await settled(gate, () => feeds.length + commands.length);
        const result = { note: shapes(), mode: useAppStore.getState().vimMode };
        cleanup();
        useAppStore.getState().dispose();
        return result;
      };
      const slow = await run(false);
      expect(await run(true), keys.join(' ')).toEqual(slow);
      expect(slow.note.slice(1).join('')).not.toMatch(COMMANDS);
    });

    it.each(seeds(2000))('clicks, other pages, answers that fail, seed %i: no key in the wrong place, no typing run as a command', async (seed) => {
      const next = random(seed);
      const { container, gate, feeds, commands } = await mount(RANDOM_NOTE);
      const calls = () => feeds.length + commands.length;
      const trace: string[] = [];
      const user = userEvent.setup({ delay: null });
      const trouble = () => {
        gate.before = async () => {
          await new Promise((done) => setTimeout(done, next() * 12));
          if (next() < 0.12) throw new Error('nie teraz');
        };
      };
      const clickSome = async () => {
        const rows = Array.from(container.querySelectorAll<HTMLElement>('.block-content'));
        if (rows.length > 0) await act(() => user.click(pick(next, rows)));
      };
      /** The person looks at the screen: everything is answered, a block has the keyboard. */
      const look = async () => {
        await settled(gate, calls);
        await clickSome();
        // (A click beside the text of the block that is open takes the caret out of it.)
        while (!(document.activeElement instanceof HTMLTextAreaElement)) await clickSome();
        if (useAppStore.getState().vimMode === 'insert') await strike('Escape');
        await settled(gate, calls);
        expect(useAppStore.getState().vimMode, trace.join(' ')).toBe('normal');
        trouble();
      };
      let letter = 0;
      for (let round = 0; round < 6; round += 1) {
        await look();
        // Blind from here: keys at once, then something else, then keys nobody can know the
        // effect of (neither a command nor a letter counted below).
        for (const key of keysOf(next, 5)) {
          const typed = GREEK.includes(key) ? GREEK[letter++ % GREEK.length]! : key;
          trace.push(typed);
          await strike(typed);
          if (next() < 0.3) await turn(next() * 15);
        }
        const away = pick(next, ['click', 'page', 'nothing'] as const);
        trace.push(`<${away}>`);
        if (away === 'click') {
          await clickSome();
        } else if (away === 'page') {
          await act(() => useAppStore.getState().openPage('page-tauri'));
          await turn(next() * 10);
          await settled(gate, calls);
          expect(stored().some((b) => /[α-ωΓ-Ω]/.test(b.text)), trace.join(' ')).toBe(false);
          await act(() => useAppStore.getState().openPage(PAGE));
        }
      }
      await look();
      gate.before = null;
      const story = `${trace.join(' ')}\n${shapes().join('\n')}`;
      // Every letter typed in Insert mode is text or gone, never a key of a Normal-mode command …
      expect(feeds.filter((f) => f.mode !== 'insert' && GREEK.includes(f.key)), story).toEqual([]);
      // … no command key became text, the title was never touched …
      expect(texts()[0]).toBe(`# ${TITLE}`);
      expect(texts().slice(1).join(''), story).not.toMatch(COMMANDS);
      // … and every block is one of the three, less what `x` and `cc` took, or was made here;
      // letters stand in it in the order they were typed.
      for (const text of texts().slice(1)) {
        expect(text, story).toMatch(/^[α-ωΓ-Ω]*(Ą{0,2} ?1?|Ę{0,2} ?2?|Ż{0,2} ?3?)?[α-ωΓ-Ω]*$/u);
      }
    });
  });
});
