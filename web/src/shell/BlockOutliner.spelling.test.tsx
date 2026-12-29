import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ToastItem } from '@/components';
import { translate } from '@/i18n';
import type { EditorBlock, EditorCommand, EditorStateResult, RichInlineCalc } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BlockOutliner } from './BlockOutliner';

/**
 * The corrections of a misspelled word come a moment after its popover opened (`spell.suggest`).
 * The block's text can change in between (a sync, another window, an agent): the chosen correction
 * goes to the place of the misspelled word, or nowhere.
 */

const TYPO = 'bląd';
const RIGHT = 'błąd';
/** Comments and pictures, which `brulion-spell` leaves out. */
const HIDDEN = /%%.*?%%|<!--.*?-->|!\[.*?\]\(.*?\)/g;

describe('BlockOutliner: a correction chosen in the spelling popover', () => {
  const initialState = useAppStore.getState();
  let commands: EditorCommand[];
  let toasts: ToastItem[];
  let setText: (text: string) => void;
  /** What the checker marks outside comments and pictures: not every copy (capitals). */
  let misspelled: RegExp;

  beforeEach(() => {
    commands = [];
    toasts = [];
    misspelled = /bląd/gi;
    useAppStore.setState({
      spellEnabled: true,
      checkSpellingBatch: vi.fn(async (texts: string[]) => ({
        enabled: true,
        languages: ['pl'],
        dictionaryWords: [],
        results: texts.map((text) =>
          [...text.replace(HIDDEN, (c) => ' '.repeat(c.length)).matchAll(misspelled)].map(
            (found) => ({
              from: found.index,
              to: found.index + found[0].length,
              word: found[0],
            }),
          ),
        ),
      })),
      suggestSpelling: vi.fn(async () => [RIGHT]),
      pushToast: vi.fn((toast: ToastItem) => {
        toasts.push(toast);
      }),
      runEditorCommand: vi.fn(async (pageId: string, command: EditorCommand) => {
        commands.push(command);
        return { pageId, mode: 'outline', source: '', blocks: [] } as EditorStateResult;
      }),
    });
  });

  afterEach(() => {
    cleanup();
    useAppStore.setState(initialState, true);
    vi.restoreAllMocks();
  });

  /** Right-clicks the word drawn as misspelled (the first, or the `nth`) in a block with `text`. */
  async function rightClickWord(
    text: string,
    nth = 0,
    { block, inlineCalcs }: { block?: Partial<EditorBlock>; inlineCalcs?: RichInlineCalc[] } = {},
  ) {
    const blockWith = (next: string): EditorBlock => ({
      id: 'b1',
      indent: 0,
      text: next,
      hasChildren: false,
      ...block,
    });
    function Harness() {
      const [blocks, setBlocks] = useState<EditorBlock[]>([blockWith(text)]);
      setText = (next) => setBlocks([blockWith(next)]);
      return (
        <BlockOutliner pageId="page-1" pageTitle="Notatka" blocks={blocks} inlineCalcs={inlineCalcs} />
      );
    }
    render(<Harness />);
    fireEvent.contextMenu((await screen.findAllByTestId('spell-mark'))[nth]!);
  }

  async function openPopover(...clicked: Parameters<typeof rightClickWord>) {
    await rightClickWord(...clicked);
    return screen.findByTestId('spell-suggestion-0');
  }

  it('replaces the word it was opened on', async () => {
    const suggestion = await openPopover(`Wczoraj napisałem ${TYPO} w notatce 🦆`);
    await act(async () => fireEvent.click(suggestion));
    expect(commands).toEqual([
      { type: 'updateBlock', blockId: 'b1', text: `Wczoraj napisałem ${RIGHT} w notatce 🦆` },
    ]);
    expect(toasts).toEqual([]);
  });

  it.each([
    ['the first of three', 0, 'bląd, bląd i bląd', 'błąd, bląd i bląd'],
    ['the second of three', 1, 'bląd, bląd i bląd', 'bląd, błąd i bląd'],
    ['the last of three', 2, 'bląd, bląd i bląd', 'bląd, bląd i błąd'],
    [
      'one after formatting, a link and an emoji',
      1,
      '**bląd** 🦆 w [[Zażółć gęślą jaźń|jaźni]] to bląd, nie bląd',
      '**bląd** 🦆 w [[Zażółć gęślą jaźń|jaźni]] to błąd, nie bląd',
    ],
    [
      'one in a tag longer than the way to the copy before it',
      1,
      'bląd <mark style="background: #ffd000">bląd</mark>',
      'bląd <mark style="background: #ffd000">błąd</mark>',
    ],
    ['one in triple asterisks', 1, 'bląd ***bląd*** bląd', 'bląd ***błąd*** bląd'],
    ['one in a heading', 0, '## bląd za bląd', '## błąd za bląd'],
    ['one written with another case', 0, 'Bląd to bląd', 'błąd to bląd'],
  ])('replaces the word that was clicked: %s', async (_, nth, text, expected) => {
    const suggestion = await openPopover(text, nth);
    await act(async () => fireEvent.click(suggestion));
    expect(commands).toEqual([{ type: 'updateBlock', blockId: 'b1', text: expected }]);
  });

  it('replaces the word that was clicked in a task whose date and calculation are drawn otherwise', async () => {
    const text = '📅 2099-12-30 {=20+22} bląd #raport i bląd';
    const suggestion = await openPopover(text, 0, {
      block: { isTask: true, due: '2099-12-30' },
      inlineCalcs: [{ token: '{=20+22}', expression: '20+22', result: '42', line: 0 }],
    });
    expect(document.querySelector('.block-text')).toHaveTextContent(/^42 bląd #raport i bląd$/);
    await act(async () => fireEvent.click(suggestion));
    expect(commands).toEqual([
      { type: 'updateBlock', blockId: 'b1', text: '📅 2099-12-30 {=20+22} błąd #raport i bląd' },
    ]);
  });

  it.each([
    ['HTML comments', 1, '<!-- bląd --> bląd bląd <!-- x -->', '<!-- bląd --> bląd błąd <!-- x -->'],
    ['Obsidian comments', 1, '%% bląd %% bląd bląd ^id1', '%% bląd %% bląd błąd ^id1'],
    ['a picture and a block id', 0, '![bląd](x.png) bląd bląd ^id1', '![bląd](x.png) błąd bląd ^id1'],
  ])('replaces the word that was clicked beside %s with the same word', async (_, nth, text, expected) => {
    const suggestion = await openPopover(text, nth);
    expect(screen.getAllByTestId('spell-mark')).toHaveLength(2);
    await act(async () => fireEvent.click(suggestion));
    expect(commands).toEqual([{ type: 'updateBlock', blockId: 'b1', text: expected }]);
  });

  it('opens the block menu on a copy the checker did not mark, never the popover of another copy', async () => {
    misspelled = /bląd/g;
    await rightClickWord('BLĄD i bląd');
    expect(await screen.findByTestId('block-menu')).toBeInTheDocument();
    expect(screen.queryByTestId('spell-popover')).toBeNull();
  });

  it('changes nothing, and says so, when the word is no longer at its place', async () => {
    const suggestion = await openPopover(`Napisałem ${TYPO} w notatce o żółwiach`);
    act(() => setText(`Wczoraj wieczorem napisałem ${TYPO} w notatce o żółwiach`));
    await act(async () => fireEvent.click(suggestion));
    expect(commands).toEqual([]);
    expect(toasts.map((toast) => toast.message)).toEqual([
      translate(useAppStore.getState().language, 'spellNotReplacedChanged'),
    ]);
    expect(screen.queryByTestId('spell-popover')).toBeNull();
  });
});
