import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type EditorBlock,
  type FlashcardsSettingsDto,
  type PageDetail,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
  window.dispatchEvent(new Event('resize'));
}

function makeBlock(id: string, text: string, extra: Partial<EditorBlock> = {}): EditorBlock {
  return {
    id,
    indent: 0,
    text,
    ...extra,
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

async function openReadingView(
  pagePatch: Partial<PageDetail>,
  settings: FlashcardsSettingsDto = makeSettings(),
) {
  setDesktopViewport();
  const client = new BrulionClient(createMockTransport({ language: 'en' }));
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  await act(async () => {
    await useAppStore.getState().openPage('page-nocny2');
  });
  const pageView = await screen.findByTestId('page-view');
  await act(async () => {
    const state = useAppStore.getState();
    useAppStore.setState({
      activePage: {
        ...state.activePage!,
        ...pagePatch,
      },
      flashcardsSettings: settings,
    });
  });
  fireEvent.click(within(pageView).getByRole('tab', { name: 'Reading' }));
  return within(pageView).findByTestId('page-reading-view');
}

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  window.localStorage.clear();
});

describe('PageView reading-mode cloze rendering in flashcard deck notes', () => {
  it('renders cloze answers in headings, callout titles, and footnote definitions in a #fiszki deck note', async () => {
    const blocks = [
      makeBlock('h1', '## Zażółć {{c1::gęślą::ptak}} i ==1;;Wisła;;rzeka== jaźń'),
      makeBlock('c1', '> [!note] Zażółć {{c1::gęślą::ptak}} jaźń\n> Nad ==2;;Łódź;;miasto=='),
      makeBlock('p1', 'Akapit z przypisem[^1] i {{c1::żółw::zwierzę}}.'),
      makeBlock('f1', '[^1]: Zażółć {{c1::gęślą::ptak}} i ==1;;jaźń;;umysł=='),
    ];
    const content = blocks.map((b) => b.text).join('\n\n');

    const reading = await openReadingView({
      folderId: 'Fiszki',
      tags: ['fiszki'],
      blocks,
      content,
    });

    const heading = reading.querySelector('h2.reading-heading--h2') as HTMLElement;
    expect(heading).not.toBeNull();
    expect(clozeAnswers(heading)).toEqual(['gęślą', 'Wisła']);
    expect(heading.textContent).not.toContain('{{c1::');
    expect(heading.textContent).not.toContain('==1;;');

    const callout = within(reading).getByTestId('ofm-callout');
    expect(clozeAnswers(callout)).toEqual(['gęślą', 'Łódź']);
    expect(callout.textContent).not.toContain('{{c1::');
    expect(callout.textContent).not.toContain('==2;;');

    const footnotes = within(reading).getByTestId('reading-footnotes');
    expect(clozeAnswers(footnotes)).toEqual(['gęślą', 'jaźń']);
    expect(footnotes.textContent).not.toContain('{{c1::');
    expect(footnotes.textContent).not.toContain('==1;;');
  });

  it('keeps raw cloze syntax unchanged in non-deck reading view except on deck-tagged headings', async () => {
    const blocks = [
      makeBlock('h1', '## Zażółć {{c1::gęślą::ptak}} jaźń'),
      makeBlock('h2', '## Gady #fiszki {{c1::żółw::zwierzę}}'),
      makeBlock('c1', '> [!note] Zażółć {{c1::gęślą::ptak}} jaźń\n> Zwykła treść'),
      makeBlock('p1', 'Akapit z przypisem[^1].'),
      makeBlock('f1', '[^1]: Zażółć {{c1::gęślą::ptak}} jaźń'),
    ];
    const content = blocks.map((b) => b.text).join('\n\n');

    const reading = await openReadingView(
      {
        folderId: 'Notatki',
        tags: ['dom'],
        blocks,
        content,
      },
      makeSettings({ foldersAsDecks: false }),
    );

    const headings = Array.from(reading.querySelectorAll<HTMLElement>('h2.reading-heading--h2'));
    expect(headings).toHaveLength(2);
    expect(clozeAnswers(headings[0]!)).toEqual([]);
    expect(headings[0]!.textContent).toContain('c1::gęślą::ptak');
    expect(clozeAnswers(headings[1]!)).toEqual(['żółw']);

    const callout = within(reading).getByTestId('ofm-callout');
    expect(clozeAnswers(callout)).toEqual([]);
    expect(callout.textContent).toContain('c1::gęślą::ptak');

    const footnotes = within(reading).getByTestId('reading-footnotes');
    expect(clozeAnswers(footnotes)).toEqual([]);
    expect(footnotes.textContent).toContain('c1::gęślą::ptak');
  });

  it('respects foldersAsDecks in reading view for folder notes and excludes root notes', async () => {
    const blocks = [
      makeBlock('h1', '## Zażółć {{c1::gęślą::ptak}} jaźń'),
      makeBlock('c1', '> [!tip] {{c1::żółw::zwierzę}}\n> Opis'),
      makeBlock('p1', 'Akapit[^1].'),
      makeBlock('f1', '[^1]: ==1;;Wisła;;rzeka=='),
    ];
    const content = blocks.map((b) => b.text).join('\n\n');

    const readingFolder = await openReadingView(
      {
        folderId: 'Nauka',
        tags: [],
        blocks,
        content,
      },
      makeSettings({ foldersAsDecks: true }),
    );

    expect(clozeAnswers(readingFolder.querySelector('h2.reading-heading--h2')!)).toEqual(['gęślą']);
    expect(clozeAnswers(within(readingFolder).getByTestId('ofm-callout'))).toEqual(['żółw']);
    expect(clozeAnswers(within(readingFolder).getByTestId('reading-footnotes'))).toEqual(['Wisła']);

    cleanup();
    useAppStore.getState().dispose();
    window.localStorage.clear();

    const readingRoot = await openReadingView(
      {
        folderId: 'pages',
        tags: [],
        blocks,
        content,
      },
      makeSettings({ foldersAsDecks: true }),
    );

    expect(clozeAnswers(readingRoot)).toEqual([]);
  });
});
