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
    } else if (key === 'A') {
      column = lines[line]!.length;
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
    /** Calls that are not answered yet. */
    inFlight: 0,
  };
  const release = () => {
    gate.held = false;
    for (const go of gate.waiting.splice(0)) go();
  };
  const base = createMockTransport({ language: 'pl' });
  const vim = createFakeVim();
  const answerTo = async <M extends RpcMethodName>(
    method: M,
    params: RpcParams<M>,
  ): Promise<RpcResult<M>> => {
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
  };
  const transport: RpcTransport = {
    kind: 'mock',
    call(method, params) {
      gate.inFlight += 1;
      return answerTo(method, params).finally(() => {
        gate.inFlight -= 1;
      });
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

/** The page of the split pane, in an outliner of its own. */
function SplitOutliner() {
  const page = useAppStore((s) => s.splitPage)!;
  return (
    <BlockOutliner
      pageId={page.id}
      pageTitle={page.title}
      blocks={page.blocks}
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
    /** Everything asked so far is answered. */
    const answered = () => waitFor(() => expect(gate.inFlight).toBe(0));
    return { container: view.container, commands, feeds, gate, release, answered };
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

  // Each from the block `start` in Normal mode: the note (without its title) and the block that has
  // the keyboard afterwards.
  const TREE = '- Rodzic\n  - Dziecko\n- Drugi\n- Trzeci';
  it.each<[string, string, string, string[], number]>([
    ['O', '- A1\n- B2\n- C3', 'A1', ['', 'A1', 'B2', 'C3'], 0],
    ['O', '- A1\n- B2\n- C3', 'B2', ['A1', '', 'B2', 'C3'], 1],
    ['yyp', '- A1\n- B2', 'A1', ['A1', 'A1', 'B2'], 1],
    ['2yyp', '- A1\n- B2\n- C3', 'B2', ['A1', 'B2', 'B2', 'C3', 'C3'], 2],
    ['dd', '- A1\n- B2\n- C3', 'A1', ['B2', 'C3'], 0],
    ['dd', '- A1\n- B2\n- C3', 'B2', ['A1', 'C3'], 1],
    ['dd', '- A1\n- B2\n- C3', 'C3', ['A1', 'B2'], 1],
    ['dddd', '- A1\n- B2\n- C3', 'A1', ['C3'], 0],
    ['dd', '- Jedyny', 'Jedyny', [''], 0],
    ['dddd', '- Jedyny', 'Jedyny', [''], 0],
    ['ddkp', '- A1\n- B2\n- C3', 'C3', ['A1', 'C3', 'B2'], 1],
    ['dd', TREE, 'Rodzic', ['Dziecko', 'Drugi', 'Trzeci'], 0],
    ['2dd', TREE, 'Drugi', ['Rodzic', '  Dziecko'], 1],
    ['J', '- A1\n- B2\n- C3', 'A1', ['A1 B2', 'C3'], 0],
    ['cc', '- A1\n- B2\n- C3', 'B2', ['A1', '', 'C3'], 1],
  ])('`%s` in %j from %j', async (keys, source, start, expected, focused) => {
    const { container, commands } = await mount(`# ${TITLE}\n\n${source}`);
    await press(await edit(container, start), ['Escape', ...keys]);
    await waitFor(() => expect(shapes()).toEqual([`# ${TITLE}`, ...expected]));
    await waitFor(() => expect(focusedBlock(container).index).toBe(focused + 1));
    expect(useAppStore.getState().vimMode).toBe(/O|cc/.test(keys) ? 'insert' : 'normal');
    // A block is taken out, never emptied, and only when it goes.
    const kinds = commands.map((c) => c.type);
    expect(kinds.some((k) => k === 'deleteBlock' || k === 'removeRange')).toBe(
      /dd|J/.test(keys) && source !== '- Jedyny',
    );
  });

  it.each([true, false])('`O` on the first block is one command, one undo step, and leaves the block as it is (title hidden: %s)', async (hideTitle) => {
    const { container, commands } = await mount(hideTitle ? NOTE : '- Wiersz A\n- Wiersz B', hideTitle);
    const before = stored().map((b) => b.id);
    await press(await edit(container, 'Wiersz A'), ['Escape', 'O']);
    await waitFor(() => expect(stored()).toHaveLength(before.length + 1));
    expect(stored().map((b) => b.id).filter((id) => before.includes(id))).toEqual(before);
    expect(texts()[hideTitle ? 1 : 0]).toBe('');
    expect(commands.map((c) => c.type)).toEqual(['insertBlockBefore']);
    await useAppStore.getState().runEditorCommand(PAGE, { type: 'undo' });
    expect(stored().map((b) => b.id)).toEqual(before);
  });

  describe('keys pressed before the engine has answered', () => {
    it('read with the mode `o` left, never the mode before it: what is typed at once goes into the new block', async () => {
      const { container, feeds, gate, release, commands, answered } = await mount(NOTE);
      const b = await edit(container, 'Wiersz B');
      await press(b, ['Escape']);
      await answered();
      feeds.length = 0;
      gate.held = true;
      // `o` is on its way; the person types on: `dd` and `x` would be commands in Normal mode.
      act(() => {
        fireEvent.keyDown(b, { key: 'o' });
        for (const key of ['d', 'd', 'x', 'ż']) fireEvent.keyDown(b, { key });
      });
      await waitFor(() => expect(feeds.map((f) => f.key)).toEqual(['o']));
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

    const ALL = [`# ${TITLE}`, 'Wiersz A', 'Wiersz B', 'Wiersz C'];
    const mode = () => useAppStore.getState().vimMode;

    /** `o` on Wiersz B with its answer held back, then `keys` at once. */
    async function heldO(keys: Array<Partial<KeyboardEventInit>>) {
      const mounted = await mount(NOTE);
      const b = await edit(mounted.container, 'Wiersz B');
      await press(b, ['Escape']);
      await mounted.answered();
      mounted.feeds.length = 0;
      mounted.commands.length = 0;
      mounted.gate.held = true;
      act(() => {
        fireEvent.keyDown(b, { key: 'o' });
        for (const key of keys) fireEvent.keyDown(b, key);
      });
      await waitFor(() => expect(mounted.feeds.map((f) => f.key)).toEqual(['o']));
      const release = async () => {
        await act(async () => mounted.release());
        await mounted.answered();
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
      const { container, feeds, gate, answered } = await mount(NOTE);
      const b = await edit(container, 'Wiersz B');
      await press(b, ['Escape']);
      await answered();
      feeds.length = 0;
      gate.before = async (method) => {
        if (method === 'vim.feed') throw new Error('zerwane połączenie');
      };
      act(() => {
        for (const key of ['o', 'd', 'd']) fireEvent.keyDown(b, { key });
      });
      await waitFor(() => expect(document.activeElement).toBe(document.body));
      gate.before = null;
      await expectNowhere(container, feeds);
    });

    it('the engine never answers: the same after five seconds, and an answer that comes later changes nothing', async () => {
      const { container, feeds, gate, release, answered } = await mount(NOTE);
      const b = await edit(container, 'Wiersz B');
      vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
      try {
        fireEvent.keyDown(b, { key: 'Escape' });
        await act(() => vi.advanceTimersByTimeAsync(100));
        feeds.length = 0;
        gate.held = true;
        act(() => {
          for (const key of ['o', 'd', 'd']) fireEvent.keyDown(b, { key });
        });
        await act(() => vi.advanceTimersByTimeAsync(4_900));
        expect(b).toHaveFocus();
        await act(() => vi.advanceTimersByTimeAsync(200));
        expect(document.body).toHaveFocus();
      } finally {
        vi.useRealTimers();
      }
      await act(async () => release());
      await answered();
      expect(mode()).toBe('normal');
      await expectNowhere(container, feeds);
    });

    it('the block cannot be opened: nothing typed for it lands in the old one', async () => {
      const { container, feeds, gate, answered } = await mount(NOTE);
      const b = await edit(container, 'Wiersz B');
      await press(b, ['Escape']);
      await answered();
      feeds.length = 0;
      gate.before = async (_, command) => {
        if (command === 'insertBlockAfter') throw new Error('dysk pełny');
      };
      act(() => {
        for (const key of ['o', 'd', 'd']) fireEvent.keyDown(b, { key });
      });
      await waitFor(() => expect(document.activeElement).toBe(document.body));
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
      await waitFor(() => expect(c).toHaveValue('Wiersz Cdd'));
      expect(mode()).toBe('insert');
      expect(c).toHaveFocus();
      await userEvent.keyboard('x');
      expect(c).toHaveValue('Wiersz Cddx');
      expect(feeds.map((f) => f.key)).toEqual(['o']);
      expect(commands).toEqual([]);
      expect(texts()).toEqual(ALL);
    });

    it('typing that cannot be saved when the block gives the keyboard up is said', async () => {
      const { container, gate, answered } = await mount(NOTE);
      const b = await edit(container, 'Wiersz B');
      await press(b, ['Escape', 'i']);
      await waitFor(() => expect(mode()).toBe('insert'));
      await answered();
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
      await waitFor(() => expect(useAppStore.getState().vimCommandBuffer).toBe('d'));
      const row = container.querySelector<HTMLElement>(`[data-block-id="${stored()[3]!.id}"]`)!;
      await userEvent.click(row.querySelector<HTMLElement>('.block-content')!);
      await press(document.activeElement as HTMLElement, ['d']);
      await waitFor(() => expect(feeds.at(-1)).toMatchObject({ key: 'd', line: 2 }));
      await waitFor(() => expect(useAppStore.getState().vimCommandBuffer).toBe('d'));
      expect(texts()).toEqual(ALL);
      await press(document.activeElement as HTMLElement, ['d']);
      await waitFor(() => expect(texts()).toEqual(ALL.slice(0, 3)));
    });

    it('another outliner asks the same engine: `d` in one, a click, `d` in the other deletes nothing', async () => {
      const { gate, feeds, release, answered } = await mount(NOTE);
      await act(() => useAppStore.getState().openInSplitPane('page-tauri'));
      const split = render(<SplitOutliner />).container;
      const first = split.querySelector<HTMLElement>('[data-block-id]')!;
      const blocks = () => useAppStore.getState().splitPage!.blocks.map((block) => block.id);
      const before = blocks();
      gate.held = true;
      const b = await edit(document.body, 'Wiersz B');
      act(() => {
        fireEvent.keyDown(b, { key: 'd' });
      });
      await userEvent.click(first.querySelector<HTMLElement>('.block-content')!);
      const other = field(split, first.dataset.blockId!)!;
      await waitFor(() => expect(other).toHaveFocus());
      act(() => {
        fireEvent.keyDown(other, { key: 'd' });
      });
      // The answer to the first `d` is awaited, whoever asked for it.
      expect(feeds.map((f) => f.key)).toEqual(['d']);
      await act(async () => release());
      await waitFor(() => expect(feeds.map((f) => f.key)).toEqual(['d', 'd']));
      await answered();
      expect(useAppStore.getState().vimCommandBuffer).toBe('d');
      expect(blocks()).toEqual(before);
      expect(texts()).toEqual(ALL);
    });

    it.each<[string, () => Promise<unknown> | void]>([
      ['another page', () => act(() => useAppStore.getState().openPage('page-tauri'))],
      ['another notebook with a page of the same id', () => act(() => useAppStore.setState({ vaultPath: '/inny' }))],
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

    it('a composition ends it', async () => {
      const composed = await heldO(letters('d'));
      fireEvent.compositionStart(composed.b);
      await composed.release();
      expect(composed.commands).toEqual([]);
      expect(texts()).toEqual(ALL);
    });

    it('Enter after typing before `o` answers splits the block and types follow-up keys into the new block', async () => {
      const { container, feeds, commands, release } = await heldO([
        ...letters('ab'),
        { key: 'Enter' },
        ...letters('dd'),
      ]);
      await release();
      await waitFor(() => expect(focusedBlock(container).index).toBe(4));
      await waitFor(() => expect(document.activeElement).toHaveValue('dd'));
      expect(mode()).toBe('insert');
      expect(feeds.map((f) => f.key)).toEqual(['o']);
      expect(commands.some((c) => c.type === 'deleteBlock' || c.type === 'removeRange')).toBe(false);
      await press(document.activeElement as HTMLElement, ['Escape']);
      await waitFor(() =>
        expect(texts()).toEqual([`# ${TITLE}`, 'Wiersz A', 'Wiersz B', 'ab', 'dd', 'Wiersz C']),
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

    it('A, Enter, X pressed at once on "raz" with 80 ms late vim.feed yields "raz", "X" in Insert mode', async () => {
      const { container, feeds, gate, answered } = await mount(`# ${TITLE}\n\n- raz`);
      const raz = await edit(container, 'raz');
      await press(raz, ['Escape']);
      await answered();
      feeds.length = 0;
      gate.before = async (method) => {
        if (method === 'vim.feed') {
          await new Promise((resolve) => setTimeout(resolve, 80));
        }
      };
      act(() => {
        fireEvent.keyDown(raz, { key: 'A', shiftKey: true });
        fireEvent.keyDown(raz, { key: 'Enter' });
        fireEvent.keyDown(raz, { key: 'X', shiftKey: true });
      });
      await waitFor(() => expect(focusedBlock(container).index).toBe(2), { timeout: 3000 });
      await waitFor(() => expect(document.activeElement).toHaveValue('X'));
      expect((document.activeElement as HTMLTextAreaElement).selectionStart).toBe(1);
      expect(mode()).toBe('insert');
      expect(feeds.map((f) => f.key)).toEqual(['A']);
      await press(document.activeElement as HTMLElement, ['Escape']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'raz', 'X']));
    });

    it('cc, Enter, X pressed at once on "raz" with 80 ms late vim.feed yields "", "X" in Insert mode', async () => {
      const { container, feeds, gate, answered } = await mount(`# ${TITLE}\n\n- raz`);
      const raz = await edit(container, 'raz');
      await press(raz, ['Escape']);
      await answered();
      feeds.length = 0;
      gate.before = async (method) => {
        if (method === 'vim.feed') {
          await new Promise((resolve) => setTimeout(resolve, 80));
        }
      };
      act(() => {
        fireEvent.keyDown(raz, { key: 'c' });
        fireEvent.keyDown(raz, { key: 'c' });
        fireEvent.keyDown(raz, { key: 'Enter' });
        fireEvent.keyDown(raz, { key: 'X', shiftKey: true });
      });
      await waitFor(() => expect(focusedBlock(container).index).toBe(2), { timeout: 3000 });
      await waitFor(() => expect(document.activeElement).toHaveValue('X'));
      expect(mode()).toBe('insert');
      expect(feeds.map((f) => f.key)).toEqual(['c', 'c']);
      await press(document.activeElement as HTMLElement, ['Escape']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, '', 'X']));
    });

    it('A, Enter, dd pressed at once while vim.feed is held types "dd" in the new block, never runs dd', async () => {
      const { container, feeds, commands, gate, release, answered } = await mount(`# ${TITLE}\n\n- raz`);
      const raz = await edit(container, 'raz');
      await press(raz, ['Escape']);
      await answered();
      feeds.length = 0;
      commands.length = 0;
      gate.held = true;
      act(() => {
        fireEvent.keyDown(raz, { key: 'A', shiftKey: true });
        fireEvent.keyDown(raz, { key: 'Enter' });
        fireEvent.keyDown(raz, { key: 'd' });
        fireEvent.keyDown(raz, { key: 'd' });
      });
      await waitFor(() => expect(feeds.map((f) => f.key)).toEqual(['A']));
      await act(async () => release());
      await waitFor(() => expect(focusedBlock(container).index).toBe(2), { timeout: 3000 });
      await waitFor(() => expect(document.activeElement).toHaveValue('dd'));
      expect(mode()).toBe('insert');
      expect(feeds.map((f) => f.key)).toEqual(['A']);
      expect(commands.some((c) => c.type === 'deleteBlock' || c.type === 'removeRange')).toBe(false);
      await press(document.activeElement as HTMLElement, ['Escape']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'raz', 'dd']));
    });

    it('A, Enter, X, Escape pressed at once while vim.feed is held saves "X" and returns to Normal mode', async () => {
      const { container, feeds, gate, release, answered } = await mount(`# ${TITLE}\n\n- raz`);
      const raz = await edit(container, 'raz');
      await press(raz, ['Escape']);
      await answered();
      feeds.length = 0;
      gate.held = true;
      act(() => {
        fireEvent.keyDown(raz, { key: 'A', shiftKey: true });
        fireEvent.keyDown(raz, { key: 'Enter' });
        fireEvent.keyDown(raz, { key: 'X', shiftKey: true });
        fireEvent.keyDown(raz, { key: 'Escape' });
      });
      await waitFor(() => expect(feeds.map((f) => f.key)).toEqual(['A']));
      await act(async () => release());
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'raz', 'X']), { timeout: 3000 });
      await waitFor(() => expect(mode()).toBe('normal'));
      await waitFor(() => expect(focusedBlock(container).index).toBe(2));
      expect(feeds.map((f) => f.key)).toEqual(['A', 'Escape']);
    });

    it('A, Enter, Enter, X pressed at once while vim.feed is held yields "raz", "", "X"', async () => {
      const { container, gate, release, answered } = await mount(`# ${TITLE}\n\n- raz`);
      const raz = await edit(container, 'raz');
      await press(raz, ['Escape']);
      await answered();
      gate.held = true;
      act(() => {
        fireEvent.keyDown(raz, { key: 'A', shiftKey: true });
        fireEvent.keyDown(raz, { key: 'Enter' });
        fireEvent.keyDown(raz, { key: 'Enter' });
        fireEvent.keyDown(raz, { key: 'X', shiftKey: true });
      });
      await act(async () => release());
      await waitFor(() => expect(focusedBlock(container).index).toBe(3), { timeout: 3000 });
      await waitFor(() => expect(document.activeElement).toHaveValue('X'));
      expect(mode()).toBe('insert');
      await press(document.activeElement as HTMLElement, ['Escape']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'raz', '', 'X']));
    });

    it('A, Enter, X with splitBlock delayed keeps Y typed during the split after X', async () => {
      const { container, gate, answered } = await mount(`# ${TITLE}\n\n- raz`);
      const raz = await edit(container, 'raz');
      await press(raz, ['Escape']);
      await answered();
      let releaseSplit: (() => void) | null = null;
      const splitStarted = new Promise<void>((resolve) => {
        gate.before = async (method, command) => {
          if (method === 'vim.feed') {
            await new Promise((r) => setTimeout(r, 40));
          } else if (method === 'editor.command' && command === 'splitBlock') {
            resolve();
            await new Promise<void>((r) => {
              releaseSplit = r;
            });
          }
        };
      });
      act(() => {
        fireEvent.keyDown(raz, { key: 'A', shiftKey: true });
        fireEvent.keyDown(raz, { key: 'Enter' });
        fireEvent.keyDown(raz, { key: 'X', shiftKey: true });
      });
      await splitStarted;
      act(() => {
        fireEvent.keyDown(raz, { key: 'Y', shiftKey: true });
      });
      await act(async () => releaseSplit?.());
      await waitFor(() => expect(focusedBlock(container).index).toBe(2), { timeout: 3000 });
      await waitFor(() => expect(document.activeElement).toHaveValue('XY'));
      expect(mode()).toBe('insert');
      gate.before = null;
      await press(document.activeElement as HTMLElement, ['Escape']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'raz', 'XY']));
    });

    it('A, Shift+Enter, X pressed at once while vim.feed is held inserts a newline instead of splitting', async () => {
      const { container, gate, release, answered } = await mount(`# ${TITLE}\n\n- raz`);
      const raz = await edit(container, 'raz');
      await press(raz, ['Escape']);
      await answered();
      gate.held = true;
      act(() => {
        fireEvent.keyDown(raz, { key: 'A', shiftKey: true });
        fireEvent.keyDown(raz, { key: 'Enter', shiftKey: true });
        fireEvent.keyDown(raz, { key: 'X', shiftKey: true });
      });
      await act(async () => release());
      await waitFor(() => expect(raz.value).toBe('raz\nX'));
      expect(texts()).toEqual([`# ${TITLE}`, 'raz']);
      expect(mode()).toBe('insert');
    });

    it('sequential A, Enter, X on "raz" yields "raz", "X" in Insert mode', async () => {
      const { container, answered } = await mount(`# ${TITLE}\n\n- raz`);
      const raz = await edit(container, 'raz');
      await press(raz, ['Escape', 'A']);
      await answered();
      await waitFor(() => expect(mode()).toBe('insert'));
      expect(raz.selectionStart).toBe(3);
      act(() => {
        fireEvent.keyDown(raz, { key: 'Enter' });
      });
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'raz', '']));
      await waitFor(() => expect(focusedBlock(container).index).toBe(2));
      const next = focusedBlock(container).el as HTMLTextAreaElement;
      fireEvent.change(next, { target: { value: 'X', selectionStart: 1 } });
      await waitFor(() => expect(next).toHaveValue('X'));
      expect(mode()).toBe('insert');
      await press(next, ['Escape']);
      await waitFor(() => expect(texts()).toEqual([`# ${TITLE}`, 'raz', 'X']));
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
      const { container, commands, answered } = await mount(NOTE);
      const b = await edit(container, 'Wiersz B');
      await press(b, ['Escape', 'i']);
      await waitFor(() => expect(useAppStore.getState().vimMode).toBe('insert'));
      await answered();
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

  describe('zoomed into a block', () => {
    const ZOOMED = `# ${TITLE}\n\n- Rodzic\n  - Dziecko A\n  - Dziecko B\n- Inny`;

    async function zoomInto(container: HTMLElement) {
      const parent = stored().find((b) => b.text === 'Rodzic')!;
      fireEvent.click(within(container).getByTestId(`block-handle-${parent.id}`));
      await waitFor(() => expect(container.querySelectorAll('[data-block-id]').length).toBe(3));
    }

    it('`o` on the zoomed block opens its first child, shown and focused', async () => {
      const { container } = await mount(ZOOMED);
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
      const { container } = await mount(ZOOMED);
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
      const { container } = await mount(ZOOMED);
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

    /** Until nothing is on its way: no call in some turns (React draws at the end of each). */
    async function settled(gate: { before: unknown }, calls: () => number, turns = 12) {
      gate.before = null;
      for (let quiet = 0, seen = calls(); quiet < turns; quiet += 1) {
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
          if (!fast) await settled(gate, () => feeds.length + commands.length, 3);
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
        if (rows.length > 0) {
          await act(() => user.click(pick(next, rows)));
          return;
        }
        // (A walk over its time limit goes on after its page is gone: it ends here, or `look` would
        // ask for ever and let nothing else run.)
        expect(container.isConnected, 'the page of this walk is gone').toBe(true);
        await turn();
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
