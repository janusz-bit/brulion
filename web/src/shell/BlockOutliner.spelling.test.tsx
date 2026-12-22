import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ToastItem } from '@/components';
import { translate } from '@/i18n';
import type { EditorBlock, EditorCommand, EditorStateResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BlockOutliner } from './BlockOutliner';

/**
 * The corrections of a misspelled word come a moment after its popover opened (`spell.suggest`).
 * The block's text can change in between (a sync, another window, an agent): the chosen correction
 * goes to the place of the misspelled word, or nowhere.
 */

const TYPO = 'bląd';
const RIGHT = 'błąd';

describe('BlockOutliner: a correction chosen in the spelling popover', () => {
  const initialState = useAppStore.getState();
  let commands: EditorCommand[];
  let toasts: ToastItem[];
  let setText: (text: string) => void;

  beforeEach(() => {
    commands = [];
    toasts = [];
    useAppStore.setState({
      spellEnabled: true,
      checkSpelling: vi.fn(async (text: string) => ({
        enabled: true,
        languages: ['pl'],
        dictionaryWords: [],
        marks: [...text.matchAll(new RegExp(TYPO, 'gi'))].map((found) => ({
          from: found.index,
          to: found.index + TYPO.length,
          word: found[0],
        })),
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

  /** Opens the popover on a misspelled word (the first, or the `nth`) of a block that says `text`. */
  async function openPopover(text: string, nth = 0) {
    function Harness() {
      const [blocks, setBlocks] = useState<EditorBlock[]>([
        { id: 'b1', indent: 0, text, hasChildren: false },
      ]);
      setText = (next) => setBlocks([{ id: 'b1', indent: 0, text: next, hasChildren: false }]);
      return <BlockOutliner pageId="page-1" pageTitle="Notatka" blocks={blocks} />;
    }
    render(<Harness />);
    fireEvent.contextMenu((await screen.findAllByTestId('spell-mark'))[nth]!);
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
      'one in a task, after its dates and a calculation',
      0,
      '- [ ] 📅 2099-12-30 2+2= bląd #raport i bląd',
      '- [ ] 📅 2099-12-30 2+2= błąd #raport i bląd',
    ],
    ['one in a heading', 0, '## bląd za bląd', '## błąd za bląd'],
    ['one written with another case', 0, 'Bląd to bląd', 'błąd to bląd'],
  ])('replaces the word that was clicked: %s', async (_, nth, text, expected) => {
    const suggestion = await openPopover(text, nth);
    await act(async () => fireEvent.click(suggestion));
    expect(commands).toEqual([{ type: 'updateBlock', blockId: 'b1', text: expected }]);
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
