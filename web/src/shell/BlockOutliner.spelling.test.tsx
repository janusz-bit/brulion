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
        marks: text.includes(TYPO)
          ? [{ from: text.indexOf(TYPO), to: text.indexOf(TYPO) + TYPO.length, word: TYPO }]
          : [],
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

  /** Opens the popover on the misspelled word of a block that says `text`. */
  async function openPopover(text: string) {
    function Harness() {
      const [blocks, setBlocks] = useState<EditorBlock[]>([
        { id: 'b1', indent: 0, text, hasChildren: false },
      ]);
      setText = (next) => setBlocks([{ id: 'b1', indent: 0, text: next, hasChildren: false }]);
      return <BlockOutliner pageId="page-1" pageTitle="Notatka" blocks={blocks} />;
    }
    render(<Harness />);
    fireEvent.contextMenu(await screen.findByTestId('spell-mark'));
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
