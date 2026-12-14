import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { EditorBlock, EditorBlockRefDto, EditorHeadingRefDto, TagEntry, TreePageRef } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BlockItem, findWikiLinkAtCaret } from './BlockItem';
import { detectAutocompleteTrigger } from './EditorAutocomplete';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function makePage(id: string, title: string, folderName = ''): TreePageRef {
  return {
    id,
    title,
    folderId: 'root',
    folderName,
    updatedAt: '2026-12-14',
    favorite: false,
    openTasks: 0,
    overdueTasks: 0,
  };
}

function makeBlock(text: string, overrides: Partial<EditorBlock> = {}): EditorBlock {
  return {
    id: 'blk-1',
    indent: 0,
    text,
    hasChildren: false,
    ...overrides,
  };
}

const SAMPLE_PAGES: TreePageRef[] = [
  makePage('Recipes.md', 'Recipes'),
  makePage('Zolw.md', 'Żółw'),
  makePage('Przepisy.md', 'Przepisy śniadaniowe'),
  makePage('Cel.md', 'Cel kursora'),
  makePage('Notatka.md', 'Notatka'),
];

const SAMPLE_TAGS: TagEntry[] = [
  { name: 'rust', count: 4, pageIds: ['Notatka.md'] },
  { name: 'żółw', count: 2, pageIds: ['Zolw.md'] },
];

/**
 * Dispatches keydown + keyup in a single turn — matching real fast typing and `ipcDomInput`'s
 * `pressKey`, where `keyup` arrives before a `requestAnimationFrame` callback can run.
 */
function pressKeyDownAndUp(
  target: HTMLElement,
  init: KeyboardEventInit & { key: string },
) {
  act(() => {
    target.dispatchEvent(
      new KeyboardEvent('keydown', {
        bubbles: true,
        cancelable: true,
        ...init,
      }),
    );
    target.dispatchEvent(
      new KeyboardEvent('keyup', {
        bubbles: true,
        cancelable: true,
        ...init,
      }),
    );
  });
}

describe('BlockItem wiki-link autocomplete listbox closing and caret placement', () => {
  it('auto-paired [[Rec]] + Enter inserts [[Recipes]] without ]]]], places caret after ]], and closes listbox immediately', () => {
    const onCommitText = vi.fn();
    render(
      <BlockItem
        block={makeBlock('')}
        editable
        isFocused
        pages={SAMPLE_PAGES}
        tags={SAMPLE_TAGS}
        onCommitText={onCommitText}
      />,
    );

    const input = screen.getByRole('textbox') as HTMLTextAreaElement;
    // Simulate auto-paired `Shopping for [[Rec]]` with caret right before `]]` (offset 18).
    const paired = 'Shopping for [[Rec]]';
    fireEvent.change(input, { target: { value: paired, selectionStart: 18, selectionEnd: 18 } });
    input.setSelectionRange(18, 18);

    const listbox = screen.getByTestId('editor-autocomplete');
    expect(listbox).toHaveAttribute('data-kind', 'wikilink');
    expect(within(listbox).getByRole('option', { name: /Recipes/ })).toBeInTheDocument();

    pressKeyDownAndUp(input, { key: 'Enter' });

    expect(input.value).toBe('Shopping for [[Recipes]]');
    expect(input.selectionStart).toBe('Shopping for [[Recipes]]'.length);
    expect(input.selectionEnd).toBe('Shopping for [[Recipes]]'.length);
    expect(screen.queryByTestId('editor-autocomplete')).toBeNull();
    expect(onCommitText).toHaveBeenCalledWith('blk-1', 'Shopping for [[Recipes]]');
  });

  it('plain [[Rec (without auto-pair) + Enter and Tab inserts [[Recipes]], places caret after ]], and closes listbox immediately', () => {
    for (const acceptKey of ['Enter', 'Tab'] as const) {
      render(
        <BlockItem
          block={makeBlock('')}
          editable
          isFocused
          pages={SAMPLE_PAGES}
          tags={SAMPLE_TAGS}
        />,
      );

      const input = screen.getByRole('textbox') as HTMLTextAreaElement;
      const plain = 'Shopping for [[Rec';
      fireEvent.change(input, { target: { value: plain, selectionStart: plain.length, selectionEnd: plain.length } });
      input.setSelectionRange(plain.length, plain.length);

      expect(screen.getByTestId('editor-autocomplete')).toHaveAttribute('data-kind', 'wikilink');

      pressKeyDownAndUp(input, { key: acceptKey });

      expect(input.value).toBe('Shopping for [[Recipes]]');
      expect(input.selectionStart).toBe('Shopping for [[Recipes]]'.length);
      expect(input.selectionEnd).toBe('Shopping for [[Recipes]]'.length);
      expect(screen.queryByTestId('editor-autocomplete')).toBeNull();
      cleanup();
    }
  });

  it('mid-line auto-paired [[Rec]] + Enter places caret right after ]] (not at end of block) and closes listbox', () => {
    render(
      <BlockItem
        block={makeBlock('')}
        editable
        isFocused
        pages={SAMPLE_PAGES}
        tags={SAMPLE_TAGS}
      />,
    );

    const input = screen.getByRole('textbox') as HTMLTextAreaElement;
    const text = 'See [[Rec]] tomorrow';
    fireEvent.change(input, { target: { value: text, selectionStart: 9, selectionEnd: 9 } });
    input.setSelectionRange(9, 9);

    expect(screen.getByTestId('editor-autocomplete')).toHaveAttribute('data-kind', 'wikilink');

    pressKeyDownAndUp(input, { key: 'Enter' });

    const expected = 'See [[Recipes]] tomorrow';
    const expectedCaret = 'See [[Recipes]]'.length;
    expect(input.value).toBe(expected);
    expect(input.selectionStart).toBe(expectedCaret);
    expect(input.selectionEnd).toBe(expectedCaret);
    expect(screen.queryByTestId('editor-autocomplete')).toBeNull();
  });

  it('selecting a wiki-link suggestion via click (and mouseDown) inserts [[Recipes]], places caret after ]], and closes listbox', () => {
    for (const mode of ['click', 'mouseDown'] as const) {
      render(
        <BlockItem
          block={makeBlock('')}
          editable
          isFocused
          pages={SAMPLE_PAGES}
          tags={SAMPLE_TAGS}
        />,
      );

      const input = screen.getByRole('textbox') as HTMLTextAreaElement;
      const paired = 'Plan [[Rec]]';
      fireEvent.change(input, { target: { value: paired, selectionStart: 10, selectionEnd: 10 } });
      input.setSelectionRange(10, 10);

      const listbox = screen.getByTestId('editor-autocomplete');
      const option = within(listbox).getByRole('option', { name: /Recipes/ });
      if (mode === 'click') {
        fireEvent.click(option);
      } else {
        fireEvent.mouseDown(option);
        fireEvent.mouseUp(option);
        fireEvent.click(option);
      }

      expect(input.value).toBe('Plan [[Recipes]]');
      expect(input.selectionStart).toBe('Plan [[Recipes]]'.length);
      expect(input.selectionEnd).toBe('Plan [[Recipes]]'.length);
      expect(screen.queryByTestId('editor-autocomplete')).toBeNull();
      cleanup();
    }
  });

  it('completes Polish page names with diacritics ([[Żół -> [[Żółw]]) and closes listbox immediately', () => {
    render(
      <BlockItem
        block={makeBlock('')}
        editable
        isFocused
        pages={SAMPLE_PAGES}
        tags={SAMPLE_TAGS}
      />,
    );

    const input = screen.getByRole('textbox') as HTMLTextAreaElement;
    const paired = 'Notatka o [[Żół]]';
    fireEvent.change(input, { target: { value: paired, selectionStart: 15, selectionEnd: 15 } });
    input.setSelectionRange(15, 15);

    const listbox = screen.getByTestId('editor-autocomplete');
    expect(within(listbox).getByRole('option', { name: /Żółw/ })).toBeInTheDocument();

    pressKeyDownAndUp(input, { key: 'Enter' });

    expect(input.value).toBe('Notatka o [[Żółw]]');
    expect(input.selectionStart).toBe('Notatka o [[Żółw]]'.length);
    expect(screen.queryByTestId('editor-autocomplete')).toBeNull();
  });

  it('typing [ twice with auto-closing pairs keeps caret inside [[]] synchronously', () => {
    render(
      <BlockItem
        block={makeBlock('')}
        editable
        isFocused
        pages={SAMPLE_PAGES}
      />,
    );

    const input = screen.getByRole('textbox') as HTMLTextAreaElement;
    pressKeyDownAndUp(input, { key: '[' });
    expect(input.value).toBe('[]');
    expect(input.selectionStart).toBe(1);

    pressKeyDownAndUp(input, { key: '[' });
    expect(input.value).toBe('[[]]');
    expect(input.selectionStart).toBe(2);
    expect(screen.getByTestId('editor-autocomplete')).toHaveAttribute('data-kind', 'wikilink');
  });

  it('closes suggestion listbox immediately for #tag and @date completions on Enter', () => {
    render(
      <BlockItem
        block={makeBlock('')}
        editable
        isFocused
        pages={SAMPLE_PAGES}
        tags={SAMPLE_TAGS}
        todayDate="2026-12-14"
      />,
    );

    const input = screen.getByRole('textbox') as HTMLTextAreaElement;

    // #tag completion mid-line
    const tagText = 'Sprawdź #rus później';
    fireEvent.change(input, { target: { value: tagText, selectionStart: 12, selectionEnd: 12 } });
    input.setSelectionRange(12, 12);
    expect(screen.getByTestId('editor-autocomplete')).toHaveAttribute('data-kind', 'tag');
    pressKeyDownAndUp(input, { key: 'Enter' });
    expect(input.value).toBe('Sprawdź #rust  później');
    expect(input.selectionStart).toBe('Sprawdź #rust '.length);
    expect(screen.queryByTestId('editor-autocomplete')).toBeNull();

    // @date completion
    const mentionText = 'Spotkanie @2026-12-14';
    fireEvent.change(input, {
      target: { value: mentionText, selectionStart: mentionText.length, selectionEnd: mentionText.length },
    });
    input.setSelectionRange(mentionText.length, mentionText.length);
    expect(screen.getByTestId('editor-autocomplete')).toHaveAttribute('data-kind', 'mention');
    pressKeyDownAndUp(input, { key: 'Enter' });
    expect(input.value).toBe('Spotkanie [[2026-12-14]] ');
    expect(input.selectionStart).toBe('Spotkanie [[2026-12-14]] '.length);
    expect(screen.queryByTestId('editor-autocomplete')).toBeNull();
  });

  it('does not trigger wikilink autocomplete after typing | alias separator', () => {
    expect(detectAutocompleteTrigger('[[Cel kursora|tam', 17)).toBeNull();
    expect(detectAutocompleteTrigger('[[Notatka#Sekcja|ety', 20)).toBeNull();
  });

  it('closes suggestion listbox immediately for ((block)), [[Page#Heading]], [[Page|Alias]], and inline 📅 date', async () => {
    const prevBlockRefs = useAppStore.getState().listBlockRefs;
    const prevHeadings = useAppStore.getState().listPageHeadings;
    const blockRefItems: EditorBlockRefDto[] = [
      {
        pageId: 'Notatka.md',
        pageTitle: 'Notatka',
        blockId: 'blk-target',
        explicitId: 'ref42',
        text: 'Ważny blok żółwia',
        line: 3,
      },
    ];
    const headingItems: EditorHeadingRefDto[] = [
      {
        pageId: 'Notatka.md',
        pageTitle: 'Notatka',
        heading: 'Sekcja',
        level: 2,
        alias: 'żółwia',
      },
    ];
    useAppStore.setState({
      listBlockRefs: vi.fn(async () => blockRefItems),
      listPageHeadings: vi.fn(async () => headingItems),
    });

    try {
      render(
        <BlockItem
          block={makeBlock('')}
          editable
          isFocused
          pages={SAMPLE_PAGES}
          tags={SAMPLE_TAGS}
          todayDate="2026-12-14"
        />,
      );

      const input = screen.getByRole('textbox') as HTMLTextAreaElement;

      // 1. ((block)) with auto-paired ))
      const blockRefText = 'Patrz ((ref))';
      fireEvent.change(input, { target: { value: blockRefText, selectionStart: 11, selectionEnd: 11 } });
      input.setSelectionRange(11, 11);
      await waitFor(() => {
        expect(within(screen.getByTestId('editor-autocomplete')).getByRole('option', { name: /Notatka/ })).toBeInTheDocument();
      });
      pressKeyDownAndUp(input, { key: 'Enter' });
      expect(input.value).toBe('Patrz ((ref42))');
      expect(input.selectionStart).toBe('Patrz ((ref42))'.length);
      expect(screen.queryByTestId('editor-autocomplete')).toBeNull();

      // 2. [[Page#Heading]] with auto-paired ]]
      const headingText = 'Zobacz [[Notatka#Sek]]';
      fireEvent.change(input, { target: { value: headingText, selectionStart: 20, selectionEnd: 20 } });
      input.setSelectionRange(20, 20);
      await waitFor(() => {
        expect(within(screen.getByTestId('editor-autocomplete')).getByRole('option', { name: /Sekcja/ })).toBeInTheDocument();
      });
      pressKeyDownAndUp(input, { key: 'Enter' });
      expect(input.value).toBe('Zobacz [[Notatka#Sekcja]]');
      expect(input.selectionStart).toBe('Zobacz [[Notatka#Sekcja]]'.length);
      expect(screen.queryByTestId('editor-autocomplete')).toBeNull();

      // 3. [[Page|Alias]] suggestion with auto-paired ]]
      const aliasText = 'Link [[żółwia]]';
      fireEvent.change(input, { target: { value: aliasText, selectionStart: 13, selectionEnd: 13 } });
      input.setSelectionRange(13, 13);
      await waitFor(() => {
        expect(
          within(screen.getByTestId('editor-autocomplete')).getByTestId(
            'editor-autocomplete-option-wiki-alias-Notatka.md-żółwia',
          ),
        ).toBeInTheDocument();
      });
      pressKeyDownAndUp(input, { key: 'Enter' });
      expect(input.value).toBe('Link [[Notatka|żółwia]]');
      expect(input.selectionStart).toBe('Link [[Notatka|żółwia]]'.length);
      expect(screen.queryByTestId('editor-autocomplete')).toBeNull();

      // 4. Inline 📅 date completion
      const dateText = 'Termin 📅 ';
      fireEvent.change(input, { target: { value: dateText, selectionStart: dateText.length, selectionEnd: dateText.length } });
      input.setSelectionRange(dateText.length, dateText.length);
      expect(screen.getByTestId('editor-autocomplete')).toHaveAttribute('data-kind', 'date');
      pressKeyDownAndUp(input, { key: 'Enter' });
      expect(input.value).toBe('Termin 📅 2026-12-14 ');
      expect(input.selectionStart).toBe('Termin 📅 2026-12-14 '.length);
      expect(screen.queryByTestId('editor-autocomplete')).toBeNull();
    } finally {
      useAppStore.setState({
        listBlockRefs: prevBlockRefs,
        listPageHeadings: prevHeadings,
      });
    }
  });
});

describe('BlockItem Alt+Enter to follow wiki-link at caret', () => {
  it('follows [[Recipes]], [[Cel kursora|tamże]], [[Notatka#Sekcja]], and [[Żółw]] without splitting the block', () => {
    const cases: Array<{
      name: string;
      text: string;
      caret: number;
      expectedTarget: string;
    }> = [
      {
        name: 'inside [[Recipes]]',
        text: 'Shopping for [[Recipes]] today',
        caret: 18, // Shopping for [[Rec|ipes]] today
        expectedTarget: 'Recipes',
      },
      {
        name: 'right boundary after ]] of [[Recipes]]',
        text: 'Shopping for [[Recipes]]',
        caret: 'Shopping for [[Recipes]]'.length,
        expectedTarget: 'Recipes',
      },
      {
        name: 'left boundary before [[ of [[Recipes]]',
        text: 'Shopping for [[Recipes]]',
        caret: 'Shopping for '.length,
        expectedTarget: 'Recipes',
      },
      {
        name: 'inside alias of [[Cel kursora|tamże]]',
        text: 'Zobacz [[Cel kursora|tamże]] proszę',
        caret: 24, // inside `tamże`
        expectedTarget: 'Cel kursora',
      },
      {
        name: 'inside heading link [[Notatka#Sekcja]]',
        text: 'Przejdź do [[Notatka#Sekcja]]',
        caret: 23, // inside `Sekcja`
        expectedTarget: 'Notatka#Sekcja',
      },
      {
        name: 'Polish diacritics [[Żółw]] and [[Żółw|żółwia]]',
        text: 'Otwórz [[Żółw|żółwia]] teraz',
        caret: 11, // inside `Żółw`
        expectedTarget: 'Żółw',
      },
      {
        name: 'Polish multi-word page [[Przepisy śniadaniowe]]',
        text: 'Menu: [[Przepisy śniadaniowe]]',
        caret: 20,
        expectedTarget: 'Przepisy śniadaniowe',
      },
    ];

    for (const tc of cases) {
      const onOpenLink = vi.fn();
      const onSplitBlock = vi.fn();
      render(
        <BlockItem
          block={makeBlock(tc.text)}
          editable
          isFocused
          pages={SAMPLE_PAGES}
          onOpenLink={onOpenLink}
          onSplitBlock={onSplitBlock}
        />,
      );

      const input = screen.getByRole('textbox') as HTMLTextAreaElement;
      input.setSelectionRange(tc.caret, tc.caret);
      fireEvent.select(input);

      fireEvent.keyDown(input, { key: 'Enter', altKey: true });

      expect(onOpenLink, tc.name).toHaveBeenCalledTimes(1);
      expect(onOpenLink, tc.name).toHaveBeenCalledWith(tc.expectedTarget);
      expect(onSplitBlock, tc.name).not.toHaveBeenCalled();
      cleanup();
    }
  });

  it('flushes dirty draft before opening the target page on Alt+Enter', async () => {
    const events: string[] = [];
    let resolveCommit: (() => void) | null = null;
    const onCommitText = vi.fn(
      (_id: string, text: string) =>
        new Promise<void>((resolve) => {
          events.push(`commit:${text}`);
          resolveCommit = resolve;
        }),
    );
    const onOpenLink = vi.fn((title: string) => {
      events.push(`open:${title}`);
    });
    const onSplitBlock = vi.fn();

    render(
      <BlockItem
        block={makeBlock('Stary tekst')}
        editable
        isFocused
        pages={SAMPLE_PAGES}
        onCommitText={onCommitText}
        onOpenLink={onOpenLink}
        onSplitBlock={onSplitBlock}
      />,
    );

    const input = screen.getByRole('textbox') as HTMLTextAreaElement;
    const edited = 'Nowy [[Żółw]]';
    fireEvent.change(input, { target: { value: edited, selectionStart: edited.length, selectionEnd: edited.length } });
    input.setSelectionRange(edited.length, edited.length);

    fireEvent.keyDown(input, { key: 'Enter', altKey: true });

    expect(onSplitBlock).not.toHaveBeenCalled();
    expect(onCommitText).toHaveBeenCalledWith('blk-1', edited);
    expect(onOpenLink).not.toHaveBeenCalled();

    await act(async () => {
      resolveCommit?.();
    });

    expect(events).toEqual(['commit:Nowy [[Żółw]]', 'open:Żółw']);
  });

  it('preserves Alt+Enter task status menu outside a wiki-link and plain Enter block splitting', () => {
    const onOpenLink = vi.fn();
    const onOpenTaskStatusMenu = vi.fn();
    const onSplitBlock = vi.fn();

    render(
      <BlockItem
        block={makeBlock('Kupić chleb z [[Recipes]]', { isTask: true, done: false })}
        editable
        isFocused
        pages={SAMPLE_PAGES}
        onOpenLink={onOpenLink}
        onOpenTaskStatusMenu={onOpenTaskStatusMenu}
        onSplitBlock={onSplitBlock}
      />,
    );

    const input = screen.getByRole('textbox') as HTMLTextAreaElement;
    // Caret outside the wiki-link (on "Kupić")
    input.setSelectionRange(3, 3);
    fireEvent.select(input);

    fireEvent.keyDown(input, { key: 'Enter', altKey: true });
    expect(onOpenTaskStatusMenu).toHaveBeenCalledTimes(1);
    expect(onOpenLink).not.toHaveBeenCalled();
    expect(onSplitBlock).not.toHaveBeenCalled();

    // Plain Enter still splits the block normally
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onSplitBlock).toHaveBeenCalledTimes(1);
    expect(onSplitBlock).toHaveBeenCalledWith('blk-1', 3, 'Kupić chleb z [[Recipes]]');
  });

  it('does not follow inline code `[[Recipes]]` or embed ![[Recipes]] on Alt+Enter', () => {
    const onOpenLink = vi.fn();
    const onSplitBlock = vi.fn();
    render(
      <BlockItem
        block={makeBlock('Kod `[[Recipes]]` i ![[Recipes]]')}
        editable
        isFocused
        pages={SAMPLE_PAGES}
        onOpenLink={onOpenLink}
        onSplitBlock={onSplitBlock}
      />,
    );

    const input = screen.getByRole('textbox') as HTMLTextAreaElement;
    input.setSelectionRange(9, 9); // inside `[[Recipes]]`
    fireEvent.keyDown(input, { key: 'Enter', altKey: true });
    expect(onOpenLink).not.toHaveBeenCalled();

    input.setSelectionRange(25, 25); // inside ![[Recipes]]
    fireEvent.keyDown(input, { key: 'Enter', altKey: true });
    expect(onOpenLink).not.toHaveBeenCalled();
  });

  it('supports keyboard-only flow: autocomplete Enter closes listbox, then immediate Alt+Enter opens target', () => {
    const onOpenLink = vi.fn();
    const onSplitBlock = vi.fn();
    render(
      <BlockItem
        block={makeBlock('')}
        editable
        isFocused
        pages={SAMPLE_PAGES}
        onOpenLink={onOpenLink}
        onSplitBlock={onSplitBlock}
      />,
    );

    const input = screen.getByRole('textbox') as HTMLTextAreaElement;
    fireEvent.change(input, { target: { value: 'Shopping for [[Rec]]', selectionStart: 18, selectionEnd: 18 } });
    input.setSelectionRange(18, 18);

    pressKeyDownAndUp(input, { key: 'Enter' });
    expect(input.value).toBe('Shopping for [[Recipes]]');
    expect(screen.queryByTestId('editor-autocomplete')).toBeNull();

    // Immediately press Alt+Enter with caret right after `]]`
    pressKeyDownAndUp(input, { key: 'Enter', altKey: true });
    expect(onOpenLink).toHaveBeenCalledTimes(1);
    expect(onOpenLink).toHaveBeenCalledWith('Recipes');
    expect(onSplitBlock).not.toHaveBeenCalled();
  });

  it('Alt+Enter inside [[Rec|ipes]] follows link even when autocomplete listbox is open', () => {
    const onOpenLink = vi.fn();
    const onSplitBlock = vi.fn();
    render(
      <BlockItem
        block={makeBlock('See [[Recipes]]')}
        editable
        isFocused
        pages={SAMPLE_PAGES}
        onOpenLink={onOpenLink}
        onSplitBlock={onSplitBlock}
      />,
    );

    const input = screen.getByRole('textbox') as HTMLTextAreaElement;
    input.setSelectionRange(9, 9); // See [[Rec|ipes]]
    fireEvent.select(input);
    expect(screen.getByTestId('editor-autocomplete')).toHaveAttribute('data-kind', 'wikilink');

    fireEvent.keyDown(input, { key: 'Enter', altKey: true });
    expect(onOpenLink).toHaveBeenCalledTimes(1);
    expect(onOpenLink).toHaveBeenCalledWith('Recipes');
    expect(onSplitBlock).not.toHaveBeenCalled();
    expect(input.value).toBe('See [[Recipes]]');
  });

  it('Alt+Enter on a task block follows wiki-link when caret is inside link, opens task menu outside', () => {
    const onOpenLink = vi.fn();
    const onOpenTaskStatusMenu = vi.fn();
    render(
      <BlockItem
        block={makeBlock('Kupić [[Przepisy śniadaniowe]]', { isTask: true, done: false })}
        editable
        isFocused
        pages={SAMPLE_PAGES}
        onOpenLink={onOpenLink}
        onOpenTaskStatusMenu={onOpenTaskStatusMenu}
      />,
    );

    const input = screen.getByRole('textbox') as HTMLTextAreaElement;
    input.setSelectionRange(14, 14); // inside [[Przepisy śniadaniowe]]
    fireEvent.select(input);
    fireEvent.keyDown(input, { key: 'Enter', altKey: true });
    expect(onOpenLink).toHaveBeenCalledWith('Przepisy śniadaniowe');
    expect(onOpenTaskStatusMenu).not.toHaveBeenCalled();

    input.setSelectionRange(2, 2); // on "Kupić"
    fireEvent.select(input);
    fireEvent.keyDown(input, { key: 'Enter', altKey: true });
    expect(onOpenTaskStatusMenu).toHaveBeenCalledTimes(1);
  });

  it('findWikiLinkAtCaret handles edge cases (escaped pipe, adjacent links, unclosed prefix, $ currency)', () => {
    expect(findWikiLinkAtCaret('[[Notatka\\|alias]]', 4)?.target).toBe('Notatka');
    expect(findWikiLinkAtCaret('[[A]][[B]]', 5)?.target).toBe('A');
    expect(findWikiLinkAtCaret('[[unclosed [[Real]]', 15)?.target).toBe('Real');
    expect(findWikiLinkAtCaret('Cost $5 for [[Recipes]]', 18)?.target).toBe('Recipes');
    expect(findWikiLinkAtCaret('[[   ]]', 3)).toBeNull();
    expect(findWikiLinkAtCaret('\\[[Escaped]]', 5)).toBeNull();
    expect(findWikiLinkAtCaret('#[[TagLink]]', 5)).toBeNull();
    expect(findWikiLinkAtCaret('See [[Recipes]] here', 16)).toBeNull();
  });
});
