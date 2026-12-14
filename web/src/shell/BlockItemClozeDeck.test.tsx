import { act, cleanup, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import type { EditorBlock, FlashcardsSettingsDto, PageDetail } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BlockItem } from './BlockItem';

function makeBlock(id: string, text: string, overrides: Partial<EditorBlock> = {}): EditorBlock {
  return {
    id,
    indent: 0,
    text,
    hasChildren: false,
    ...overrides,
  };
}

function makePage(overrides: Partial<PageDetail> = {}): PageDetail {
  return {
    id: 'Fiszki/Geografia.md',
    title: 'Geografia',
    folderId: 'Fiszki',
    folderName: 'Fiszki',
    mode: 'outline',
    favorite: false,
    updatedAt: '2026-12-14',
    properties: [],
    tags: ['fiszki'],
    blocks: [],
    content: '',
    ...overrides,
  };
}

function makeSettings(
  overrides: Partial<FlashcardsSettingsDto> = {},
): FlashcardsSettingsDto {
  return {
    baseEase: 250,
    clozeBold: false,
    clozeCurly: false,
    clozeHighlights: true,
    clozePatterns: [],
    desiredRetention: 0.9,
    easyBonus: 1.3,
    foldersAsDecks: false,
    foldersToIgnore: [],
    fsrsWeights: [],
    lapsesIntervalChange: 0.5,
    loadBalance: true,
    maxNoteInterval: 36525,
    multilineEndMarker: '',
    multilineReversedSeparator: '??',
    multilineSeparator: '?',
    newPerDay: 20,
    noteTagsToIgnore: [],
    openRandomNote: false,
    reviewTags: ['review'],
    singleLineReversedSeparator: ':::',
    singleLineSeparator: '::',
    tags: ['fiszki', 'flashcards'],
    tagsToIgnore: [],
    typeAnswer: false,
    usingCustomWeights: false,
    ...overrides,
  };
}

function clozeAnswers(container: HTMLElement): string[] {
  return Array.from(container.querySelectorAll<HTMLElement>('[data-testid="inline-cloze"]')).map(
    (el) => el.querySelector('.inline-cloze__answer')?.textContent ?? '',
  );
}

function clozeHints(container: HTMLElement): string[] {
  return Array.from(container.querySelectorAll<HTMLElement>('[data-testid="inline-cloze"]'))
    .map((el) => el.querySelector('.inline-cloze__hint')?.textContent ?? '')
    .filter(Boolean);
}

afterEach(() => {
  cleanup();
  act(() => {
    useAppStore.setState({
      activePage: null,
      flashcardsSettings: null,
    });
  });
});

describe('BlockItem cloze rendering in flashcard deck notes', () => {
  it('renders cloze answers in headings, single-line callout titles, and footnote definitions in a #fiszki deck note', () => {
    const page = makePage({ id: 'Fiszki/Zazolc.md', tags: ['fiszki'] });
    act(() => {
      useAppStore.setState({
        activePage: page,
        flashcardsSettings: makeSettings(),
      });
    });

    const headingBlock = makeBlock(
      'blk-h',
      '## Zażółć {{c1::gęślą::ptak}} i ==1;;Wisła;;rzeka== jaźń',
    );
    const calloutBlock = makeBlock(
      'blk-c',
      '> [!NOTE] Zażółć {{c1::gęślą::ptak}} i ==2;;Łódź;;miasto== jaźń',
    );
    const lowerCalloutBlock = makeBlock(
      'blk-c2',
      '> [!tip] {{c1::żółw::zwierzę}} w skorupie',
    );
    const footnoteBlock = makeBlock(
      'blk-f',
      '[^1]: Zażółć {{c1::gęślą::ptak}} i ==1;;jaźń;;umysł==',
    );

    const { container } = render(
      <>
        <BlockItem block={headingBlock} activePageId={page.id} editable />
        <BlockItem block={calloutBlock} activePageId={page.id} editable />
        <BlockItem block={lowerCalloutBlock} activePageId={page.id} editable />
        <BlockItem block={footnoteBlock} activePageId={page.id} editable />
      </>,
    );

    const heading = container.querySelector('h3.block-heading') as HTMLElement;
    expect(heading).not.toBeNull();
    expect(clozeAnswers(heading)).toEqual(['gęślą', 'Wisła']);
    expect(clozeHints(heading)).toEqual(['ptak', 'rzeka']);
    expect(heading.textContent).not.toContain('{{c1::');
    expect(heading.textContent).not.toContain('==1;;');

    const callouts = Array.from(container.querySelectorAll<HTMLElement>('.block-callout'));
    expect(callouts).toHaveLength(2);
    expect(clozeAnswers(callouts[0]!)).toEqual(['gęślą', 'Łódź']);
    expect(clozeHints(callouts[0]!)).toEqual(['ptak', 'miasto']);
    expect(callouts[0]!.textContent).not.toContain('{{c1::');
    expect(callouts[0]!.textContent).not.toContain('==2;;');

    expect(clozeAnswers(callouts[1]!)).toEqual(['żółw']);
    expect(clozeHints(callouts[1]!)).toEqual(['zwierzę']);
    expect(callouts[1]!.textContent).not.toContain('{{c1::');

    const footnote = screen.getByTestId('footnote-def-1');
    expect(clozeAnswers(footnote)).toEqual(['gęślą', 'jaźń']);
    expect(clozeHints(footnote)).toEqual(['ptak', 'umysł']);
    expect(footnote.textContent).not.toContain('{{c1::');
    expect(footnote.textContent).not.toContain('==1;;');
  });

  it('keeps raw cloze syntax unchanged in non-deck notes, except on blocks carrying their own #fiszki tag', () => {
    const page = makePage({
      id: 'Notatki/Zwykla.md',
      folderId: 'Notatki',
      tags: ['dom'],
    });
    act(() => {
      useAppStore.setState({
        activePage: page,
        flashcardsSettings: makeSettings({ foldersAsDecks: false }),
      });
    });

    const { container } = render(
      <>
        <BlockItem
          block={makeBlock('blk-h', '## Zażółć {{c1::gęślą::ptak}} jaźń')}
          activePageId={page.id}
          editable
        />
        <BlockItem
          block={makeBlock('blk-c', '> [!NOTE] Zażółć {{c1::gęślą::ptak}} jaźń')}
          activePageId={page.id}
          editable
        />
        <BlockItem
          block={makeBlock('blk-f', '[^1]: Zażółć {{c1::gęślą::ptak}} jaźń')}
          activePageId={page.id}
          editable
        />
        <BlockItem
          block={makeBlock('blk-tagged', '## Gady #fiszki {{c1::żółw::zwierzę}}')}
          activePageId={page.id}
          editable
        />
      </>,
    );

    const headings = Array.from(container.querySelectorAll<HTMLElement>('h3.block-heading'));
    expect(headings).toHaveLength(2);
    expect(clozeAnswers(headings[0]!)).toEqual([]);
    expect(headings[0]!.textContent).toContain('c1::gęślą::ptak');

    const callout = container.querySelector('.block-callout') as HTMLElement;
    expect(callout).not.toBeNull();
    expect(clozeAnswers(callout)).toEqual([]);
    expect(callout.textContent).toContain('c1::gęślą::ptak');

    const footnote = screen.getByTestId('footnote-def-1');
    expect(clozeAnswers(footnote)).toEqual([]);
    expect(footnote.textContent).toContain('c1::gęślą::ptak');

    // Heading tagged directly with #fiszki still renders cloze answers in any note.
    expect(clozeAnswers(headings[1]!)).toEqual(['żółw']);
    expect(within(headings[1]!).queryByText(/\{\{c1::/)).toBeNull();
  });

  it('respects foldersAsDecks for notes in folders while excluding root notes and review logs', () => {
    const folderPage = makePage({
      id: 'Nauka/Biologia.md',
      folderId: 'Nauka',
      tags: [],
    });
    act(() => {
      useAppStore.setState({
        activePage: folderPage,
        flashcardsSettings: makeSettings({
          foldersAsDecks: true,
          clozeBold: true,
          clozeCurly: true,
        }),
      });
    });

    const { container, rerender } = render(
      <>
        <BlockItem
          block={makeBlock('blk-h', '## Zażółć **1;;gęślą;;ptak** i {{2;;jaźń}}')}
          activePageId={folderPage.id}
          editable
        />
        <BlockItem
          block={makeBlock('blk-c', '> [!NOTE] {{c1::żółw::zwierzę}}')}
          activePageId={folderPage.id}
          editable
        />
        <BlockItem
          block={makeBlock('blk-f', '[^1]: ==1;;Wisła;;rzeka==')}
          activePageId={folderPage.id}
          editable
        />
      </>,
    );

    expect(clozeAnswers(container.querySelector('h3.block-heading')!)).toEqual(['gęślą', 'jaźń']);
    expect(clozeAnswers(container.querySelector('.block-callout')!)).toEqual(['żółw']);
    expect(clozeAnswers(screen.getByTestId('footnote-def-1'))).toEqual(['Wisła']);

    // Root note (no folder): not a folder deck even when foldersAsDecks is enabled.
    const rootPage = makePage({
      id: 'Notatka.md',
      folderId: 'pages',
      tags: [],
    });
    act(() => {
      useAppStore.setState({ activePage: rootPage });
    });
    rerender(
      <>
        <BlockItem
          block={makeBlock('blk-h', '## Zażółć {{c1::gęślą::ptak}}')}
          activePageId={rootPage.id}
          editable
        />
        <BlockItem
          block={makeBlock('blk-c', '> [!NOTE] {{c1::żółw::zwierzę}}')}
          activePageId={rootPage.id}
          editable
        />
        <BlockItem
          block={makeBlock('blk-f', '[^1]: {{c1::Wisła::rzeka}}')}
          activePageId={rootPage.id}
          editable
        />
      </>,
    );

    expect(clozeAnswers(container)).toEqual([]);

    // Review log note in Fiszki/: never treated as a folder deck (docs/SYNTAX.md §15).
    const reviewLogPage = makePage({
      id: 'Fiszki/Powtórki 2026-12.md',
      folderId: 'Fiszki',
      tags: [],
    });
    act(() => {
      useAppStore.setState({ activePage: reviewLogPage });
    });
    rerender(
      <BlockItem
        block={makeBlock('blk-h', '## Zażółć {{c1::gęślą::ptak}}')}
        activePageId={reviewLogPage.id}
        editable
      />,
    );
    expect(clozeAnswers(container)).toEqual([]);
  });
});
