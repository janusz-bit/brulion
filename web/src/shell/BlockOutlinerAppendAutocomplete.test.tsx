import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type {
  EditorBlock,
  EditorBlockRefDto,
  EditorCommand,
  EditorHeadingRefDto,
  EditorStateResult,
  TreeListResult,
  TreePageRef,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BlockOutliner, type BlockOutlinerProps } from './BlockOutliner';

function makePage(id: string, title: string): TreePageRef {
  return {
    id,
    title,
    folderId: 'root',
    folderName: '',
    updatedAt: '2026-12-14',
    favorite: false,
    openTasks: 0,
    overdueTasks: 0,
  };
}

const SAMPLE_PAGES: TreePageRef[] = [
  makePage('Recipes.md', 'Recipes'),
  makePage('Notatka.md', 'Notatka'),
  makePage('Zolc.md', 'Żółć gęślą'),
];

const SAMPLE_TREE: TreeListResult = {
  favorites: [],
  folders: [{ id: 'root', name: '', pageCount: SAMPLE_PAGES.length, pages: SAMPLE_PAGES }],
  openTasks: 0,
  overdueTasks: 0,
  recent: [],
  totalPages: SAMPLE_PAGES.length,
};

const BLOCK_REFS: EditorBlockRefDto[] = [
  {
    pageId: 'Notatka.md',
    pageTitle: 'Notatka',
    blockId: 'blk-target',
    explicitId: 'ref42',
    text: 'Ważny blok żółwia',
    line: 3,
  },
];

const HEADINGS: EditorHeadingRefDto[] = [
  { pageId: 'Notatka.md', pageTitle: 'Notatka', heading: 'Sekcja', level: 2 },
];

function makeBlock(id: string, text: string): EditorBlock {
  return { id, indent: 0, text, hasChildren: false };
}

/**
 * Dispatches keydown + keyup in a single turn — matching real fast typing and `ipcDomInput`'s
 * `pressKey`, where `keyup` arrives before a `requestAnimationFrame` callback can run.
 */
function pressKeyDownAndUp(target: HTMLElement, init: KeyboardEventInit & { key: string }) {
  act(() => {
    target.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init }));
    target.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, cancelable: true, ...init }));
  });
}

/** Puts `text` into the append input with the caret at `caret` (as typing would). */
function typeInto(input: HTMLTextAreaElement, text: string, caret: number) {
  fireEvent.change(input, { target: { value: text, selectionStart: caret, selectionEnd: caret } });
  input.setSelectionRange(caret, caret);
}

describe('BlockOutliner append row (outliner-append-input) autocomplete and Alt+Enter', () => {
  let saved: Partial<ReturnType<typeof useAppStore.getState>>;
  let commands: EditorCommand[];

  beforeEach(() => {
    const s = useAppStore.getState();
    saved = {
      runEditorCommand: s.runEditorCommand,
      tree: s.tree,
      listBlockRefs: s.listBlockRefs,
      listPageHeadings: s.listPageHeadings,
      openPage: s.openPage,
    };
    commands = [];
    let blocks: EditorBlock[] = [makeBlock('b1', 'Pierwszy blok')];
    useAppStore.setState({
      tree: SAMPLE_TREE,
      listBlockRefs: vi.fn(async () => BLOCK_REFS),
      listPageHeadings: vi.fn(async () => HEADINGS),
      runEditorCommand: vi.fn(async (pageId: string, command: EditorCommand) => {
        commands.push(command);
        if (command.type === 'appendBlock') {
          blocks = [...blocks, makeBlock(`b${blocks.length + 1}`, command.text)];
        }
        return {
          pageId,
          mode: 'outline',
          source: blocks.map((b) => `- ${b.text}`).join('\n'),
          blocks,
        } as EditorStateResult;
      }),
    });
  });

  afterEach(() => {
    cleanup();
    useAppStore.setState(saved);
    vi.restoreAllMocks();
  });

  /** Opens the append row and lets its activation frame (focus, caret at end) run first. */
  async function openAppendRow(
    props: Partial<BlockOutlinerProps> = {},
  ): Promise<HTMLTextAreaElement> {
    render(
      <BlockOutliner
        pageId="page-1"
        pageTitle="Test"
        blocks={[makeBlock('b1', 'Pierwszy blok')]}
        {...props}
      />,
    );
    fireEvent.click(screen.getByTestId('outliner-append-trigger'));
    await act(async () => {
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    });
    return screen.getByTestId('outliner-append-input') as HTMLTextAreaElement;
  }

  it('Enter and Tab complete a mid-line [[Rec]] and the trailing keyup does not reopen the listbox', async () => {
    for (const acceptKey of ['Enter', 'Tab'] as const) {
      commands.length = 0;
      const input = await openAppendRow();
      typeInto(input, 'See [[Rec]] tomorrow', 9);
      expect(screen.getByTestId('editor-autocomplete')).toHaveAttribute('data-kind', 'wikilink');

      pressKeyDownAndUp(input, { key: acceptKey });

      const expectedCaret = 'See [[Recipes]]'.length;
      expect(input.value, acceptKey).toBe('See [[Recipes]] tomorrow');
      expect(input.selectionStart, acceptKey).toBe(expectedCaret);
      expect(input.selectionEnd, acceptKey).toBe(expectedCaret);
      expect(screen.queryByTestId('editor-autocomplete'), acceptKey).toBeNull();
      // A late `select` event from the browser must not resurrect the stale query either.
      fireEvent.select(input);
      expect(screen.queryByTestId('editor-autocomplete'), acceptKey).toBeNull();
      expect(commands.some((c) => c.type === 'appendBlock'), acceptKey).toBe(false);
      cleanup();
    }
  });

  it('click / mouseDown on an option completes [[Rec]] and closes the listbox for good', async () => {
    for (const mode of ['click', 'mouseDown'] as const) {
      const input = await openAppendRow();
      typeInto(input, 'Plan [[Rec]] jutro', 10);
      const option = within(screen.getByTestId('editor-autocomplete')).getByRole('option', {
        name: /Recipes/,
      });
      act(() => {
        if (mode === 'click') {
          fireEvent.click(option);
        } else {
          fireEvent.mouseDown(option);
          // keyup/select arriving before React commits (stale DOM caret) must be ignored
          fireEvent.keyUp(input, { key: 'Shift' });
          fireEvent.mouseUp(option);
          fireEvent.click(option);
        }
      });

      const expectedCaret = 'Plan [[Recipes]]'.length;
      expect(input.value, mode).toBe('Plan [[Recipes]] jutro');
      expect(input.selectionStart, mode).toBe(expectedCaret);
      expect(screen.queryByTestId('editor-autocomplete'), mode).toBeNull();
      cleanup();
    }
  });

  it('strips the auto-paired closing delimiter for [[Page#Heading]], ((block)) and {{macro}}', async () => {
    const input = await openAppendRow();

    // [[Page#Heading]] with auto-paired ]]
    typeInto(input, 'Zobacz [[Notatka#Sek]] dalej', 20);
    expect(screen.getByTestId('editor-autocomplete')).toHaveAttribute('data-kind', 'heading');
    await waitFor(() => {
      expect(
        within(screen.getByTestId('editor-autocomplete')).getByRole('option', { name: /Sekcja/ }),
      ).toBeInTheDocument();
    });
    pressKeyDownAndUp(input, { key: 'Enter' });
    expect(input.value).toBe('Zobacz [[Notatka#Sekcja]] dalej');
    expect(input.selectionStart).toBe('Zobacz [[Notatka#Sekcja]]'.length);
    expect(screen.queryByTestId('editor-autocomplete')).toBeNull();

    // ((block)) with auto-paired ))
    typeInto(input, 'Patrz ((ref)) też', 11);
    await waitFor(() => {
      expect(
        within(screen.getByTestId('editor-autocomplete')).getByRole('option', { name: /Notatka/ }),
      ).toBeInTheDocument();
    });
    pressKeyDownAndUp(input, { key: 'Enter' });
    expect(input.value).toBe('Patrz ((ref42)) też');
    expect(input.selectionStart).toBe('Patrz ((ref42))'.length);
    expect(screen.queryByTestId('editor-autocomplete')).toBeNull();

    // {{macro}} with auto-paired }}
    typeInto(input, 'Wstaw {{embed}} tutaj', 13);
    const listbox = screen.getByTestId('editor-autocomplete');
    expect(listbox).toHaveAttribute('data-kind', 'macro');
    const embedPage = within(listbox).getByTestId('editor-autocomplete-option-macro-embed-page');
    act(() => {
      fireEvent.mouseDown(embedPage);
      fireEvent.mouseUp(embedPage);
      fireEvent.click(embedPage);
    });
    expect(input.value).toBe('Wstaw {{embed [[]]}} tutaj');
    expect(input.value).not.toContain('}}}}');
    expect(commands.some((c) => c.type === 'appendBlock')).toBe(false);
  });

  it('Alt+Enter on [[Żółć gęślą]] commits the row first and then follows the link', async () => {
    const order: string[] = [];
    const onOpenLink = vi.fn((title: string) => order.push(`open:${title}`));
    const run = useAppStore.getState().runEditorCommand;
    useAppStore.setState({
      runEditorCommand: vi.fn(async (pageId: string, command: EditorCommand) => {
        order.push(`cmd:${command.type}`);
        return run(pageId, command);
      }),
    });
    const input = await openAppendRow({ onOpenLink });
    const text = 'Idź do [[Żółć gęślą]] teraz';
    // Caret inside the link: the wiki-link listbox is open, Alt+Enter must not pick an option.
    typeInto(input, text, 'Idź do [[Żółć'.length);
    expect(screen.getByTestId('editor-autocomplete')).toHaveAttribute('data-kind', 'wikilink');

    pressKeyDownAndUp(input, { key: 'Enter', altKey: true });

    await waitFor(() => expect(onOpenLink).toHaveBeenCalledWith('Żółć gęślą'));
    expect(onOpenLink).toHaveBeenCalledTimes(1);
    expect(commands).toContainEqual(
      expect.objectContaining({ type: 'appendBlock', text, isTask: false }),
    );
    expect(commands.filter((c) => c.type === 'appendBlock')).toHaveLength(1);
    expect(order).toEqual(['cmd:appendBlock', 'open:Żółć gęślą']);
    expect(screen.queryByTestId('outliner-append-input')).toBeNull();
  });

  it('Alt+Enter on [[Żółć gęślą|alias]] without onOpenLink resolves the page and opens it', async () => {
    const onOpenPage = vi.fn();
    const input = await openAppendRow({ onOpenPage });
    const text = 'Zobacz [[Żółć gęślą|tamże]]';
    typeInto(input, text, text.length);

    pressKeyDownAndUp(input, { key: 'Enter', altKey: true });

    await waitFor(() => expect(onOpenPage).toHaveBeenCalledWith('Zolc.md'));
    expect(commands).toContainEqual(expect.objectContaining({ type: 'appendBlock', text }));
  });

  it('Alt+Enter outside a wiki-link is not hijacked as link following', async () => {
    const onOpenLink = vi.fn();
    const input = await openAppendRow({ onOpenLink });
    const text = 'Zwykły tekst [[Recipes]] i dalej';
    typeInto(input, text, text.length);

    pressKeyDownAndUp(input, { key: 'Enter', altKey: true });
    await act(async () => {
      await Promise.resolve();
    });

    expect(onOpenLink).not.toHaveBeenCalled();
  });
});
