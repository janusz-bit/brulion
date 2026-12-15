import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { translate, type TranslationKey } from '@/i18n';
import { BrulionClient } from '@/rpc/client';
import type { SearchAttachment, SearchResult, UiLanguage } from '@/rpc';
import { createMockTransport } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';
import { attachmentFormatLabel, attachmentPlaceLabel, SearchView } from './SearchView';

function attachmentHit(
  attachment: SearchAttachment,
  more: Partial<SearchResult> = {},
): SearchResult {
  const name = attachment.path.split('/').pop() ?? attachment.path;
  return {
    id: `sr-attachment-${attachment.path}`,
    pageId: attachment.path,
    pageTitle: name,
    folderName: 'zasoby',
    kind: 'attachment',
    snippet: name,
    matchedTerms: ['żółw'],
    tags: [],
    extraMatches: 0,
    attachment,
    ...more,
  };
}

const NOTE_HIT: SearchResult = {
  id: 'sr-Gady.md',
  pageId: 'Gady.md',
  pageTitle: 'Gady',
  folderName: 'Strony',
  kind: 'block',
  snippet: 'Żółw błotny mieszka w stawie',
  matchedTerms: ['żółw'],
  tags: [],
  extraMatches: 0,
  line: 2,
};

const PDF_HIT = attachmentHit(
  { path: 'zasoby/wyklad.pdf', format: 'pdf', page: 3, pageCount: 12 },
  { snippet: 'Strona trzecia: żółw', extraMatches: 2 },
);
const DOCX_HIT = attachmentHit(
  { path: 'zasoby/Raport.docx', format: 'docx', page: 1, pageCount: 1 },
  { snippet: 'Na brzegu wygrzewał się żółw, a obok rosła trzcina.' },
);
const SLIDES_HIT = attachmentHit(
  { path: 'zasoby/Prezentacja.pptx', format: 'pptx', page: 3, pageCount: 3 },
  { snippet: 'Gady: żółw, wąż i jaszczurka' },
);
const PICTURE_HIT = attachmentHit({ path: 'zasoby/żółw na plaży.png', format: 'picture' });

async function bootSearch(language: UiLanguage, results: SearchResult[], pending = 0) {
  const client = new BrulionClient(createMockTransport({ language }));
  await act(async () => {
    await useAppStore.getState().bootstrap(client);
  });
  act(() => {
    useAppStore.setState({
      searchQuery: 'żółw',
      searchSemantic: false,
      searchResults: results,
      searchAttachmentsPending: pending,
    });
  });
  return client;
}

function row(result: SearchResult): HTMLElement {
  return screen.getByTestId(`search-result-${result.pageId}`);
}

describe('SearchView — attachments found by their text', () => {
  beforeEach(() => {
    window.localStorage.clear();
    Object.defineProperty(window, 'innerWidth', { value: 1280, configurable: true });
    Object.defineProperty(window, 'innerHeight', { value: 900, configurable: true });
  });

  afterEach(() => {
    vi.useRealTimers();
    cleanup();
  });

  it('shows a file found with its type, the page the text is on and the text around it', async () => {
    await bootSearch('en', [NOTE_HIT, PDF_HIT, DOCX_HIT, SLIDES_HIT, PICTURE_HIT]);
    render(<SearchView />);

    const pdf = row(PDF_HIT);
    expect(pdf).toHaveAttribute('data-kind', 'attachment');
    expect(within(pdf).getByText('wyklad.pdf')).toBeInTheDocument();
    expect(within(pdf).getByTestId('search-attachment-format')).toHaveTextContent('PDF');
    expect(within(pdf).getByTestId('search-attachment-place')).toHaveTextContent('page 3 of 12');
    // The words of the query are marked in the snippet, diacritics and all.
    const mark = pdf.querySelector('mark.search-mark');
    expect(mark).toHaveTextContent('żółw');
    expect(pdf).toHaveTextContent('Strona trzecia: żółw');
    expect(within(pdf).getByTestId('search-attachment-more')).toHaveTextContent(
      'Other places in this file that match: 2',
    );
    // An attachment has no "+N more in this note" (that reads a note's blocks).
    expect(screen.queryByTestId(`search-more-toggle-${PDF_HIT.pageId}`)).not.toBeInTheDocument();

    expect(within(row(DOCX_HIT)).getByTestId('search-attachment-format')).toHaveTextContent('DOCX');
    expect(within(row(DOCX_HIT)).getByTestId('search-attachment-place')).toHaveTextContent(
      'part 1 of 1',
    );
    expect(within(row(SLIDES_HIT)).getByTestId('search-attachment-place')).toHaveTextContent(
      'slide 3 of 3',
    );
    expect(within(row(DOCX_HIT)).queryByTestId('search-attachment-more')).not.toBeInTheDocument();

    // A file found by its name: said so, its name marked, no snippet repeating the name.
    const picture = row(PICTURE_HIT);
    expect(within(picture).getByTestId('search-attachment-format')).toHaveTextContent('Picture');
    expect(within(picture).getByTestId('search-attachment-place')).toHaveTextContent(
      'found by its file name',
    );
    expect(picture.querySelector('.voice-reading')).toBeNull();
    expect(picture.querySelector('mark.search-mark')).toHaveTextContent('żółw');

    // The note is a note still, and the counts tell the two apart.
    expect(row(NOTE_HIT)).not.toHaveAttribute('data-kind');
    expect(screen.getByTestId('search-results-count')).toHaveTextContent('1 note · 1 match');
    expect(screen.getByTestId('search-attachments-count')).toHaveTextContent('Attachments: 4');
  });

  it('names the place in Polish and German too', async () => {
    const t = (language: UiLanguage) => (key: TranslationKey, params?: Record<string, string | number>) =>
      translate(language, key, params);
    await bootSearch('pl', [PDF_HIT]);
    const { unmount } = render(<SearchView />);
    expect(within(row(PDF_HIT)).getByTestId('search-attachment-place')).toHaveTextContent(
      'strona 3 z 12',
    );
    expect(screen.getByTestId('search-attachments-count')).toHaveTextContent('Załączniki: 1');
    unmount();

    await bootSearch('de', [SLIDES_HIT]);
    render(<SearchView />);
    expect(within(row(SLIDES_HIT)).getByTestId('search-attachment-place')).toHaveTextContent(
      'Folie 3 von 3',
    );

    const place = (language: UiLanguage, attachment: SearchAttachment) =>
      attachmentPlaceLabel(t(language), attachment);
    expect(place('pl', { path: 'a.xlsx', format: 'xlsx', page: 2, pageCount: 5 })).toBe(
      'arkusz 2 z 5',
    );
    expect(place('pl', { path: 'a.epub', format: 'epub', page: 4, pageCount: 9 })).toBe(
      'część 4 z 9',
    );
    expect(place('pl', { path: 'a.ppt', format: 'ppt', page: 1, pageCount: 3 })).toBe('slajd 1 z 3');
    // The count is left out when it is unknown (or less than the page: a file cut short).
    expect(place('en', { path: 'a.pdf', format: 'pdf', page: 7 })).toBe('page 7');
    expect(place('en', { path: 'a.pdf', format: 'pdf', page: 7, pageCount: 2 })).toBe('page 7');
    expect(place('de', { path: 'a.pdf', format: 'pdf' })).toBe('über den Dateinamen gefunden');
    expect(attachmentFormatLabel(t('pl'), { path: 'a.png', format: 'picture' })).toBe('Obraz');
    expect(attachmentFormatLabel(t('pl'), { path: 'a.odt', format: 'odt' })).toBe('ODT');
  });

  it('opens a PDF hit in the PDF viewer at the page the text is on', async () => {
    await bootSearch('en', [NOTE_HIT, PDF_HIT]);
    render(<SearchView />);

    fireEvent.click(within(row(PDF_HIT)).getByRole('button'));

    await waitFor(() => {
      const state = useAppStore.getState();
      const active = state.tabs.find((tab) => tab.id === state.activeTabId);
      expect(active?.target).toMatchObject({
        destination: 'pdf',
        filePath: 'zasoby/wyklad.pdf#page=3',
      });
    });
  });

  it('opens a PDF found by its name at its start, and another file in Attachments', async () => {
    const navigate = vi.fn().mockResolvedValue(undefined);
    const loadAttachments = vi.fn().mockResolvedValue(undefined);
    const byName = attachmentHit({ path: 'zasoby/zaszyfrowany.pdf', format: 'pdf' });
    await bootSearch('en', [byName, DOCX_HIT]);
    act(() => {
      useAppStore.setState({ navigate, loadAttachments });
    });
    render(<SearchView />);

    fireEvent.click(within(row(byName)).getByRole('button'));
    await waitFor(() => {
      expect(navigate).toHaveBeenCalledWith({
        destination: 'pdf',
        filePath: 'zasoby/zaszyfrowany.pdf',
      });
    });
    expect(loadAttachments).not.toHaveBeenCalled();

    // A document: Attachments, its list narrowed to the file.
    navigate.mockClear();
    fireEvent.click(within(row(DOCX_HIT)).getByRole('button'));
    await waitFor(() => {
      expect(navigate).toHaveBeenCalledWith({ destination: 'attachments' });
    });
    expect(loadAttachments).toHaveBeenCalledWith('all', 'Raport.docx');
    expect(loadAttachments.mock.invocationCallOrder[0]).toBeLessThan(
      navigate.mock.invocationCallOrder[0]!,
    );
  });

  it('asks again while attachments are still being read, and stops when none is left', async () => {
    await bootSearch('en', [PDF_HIT], 3);
    vi.useFakeTimers();
    const runSearch = vi.fn().mockResolvedValue(undefined);
    act(() => {
      useAppStore.setState({ runSearch });
    });
    render(<SearchView />);

    expect(screen.getByTestId('search-attachments-indexing')).toHaveTextContent(
      'Reading attachments… 3 left',
    );
    expect(runSearch).not.toHaveBeenCalled();
    act(() => {
      vi.advanceTimersByTime(200);
    });
    expect(runSearch).toHaveBeenCalledTimes(1);
    expect(runSearch).toHaveBeenLastCalledWith('żółw', false, {
      caseSensitive: false,
      regex: false,
      sort: 'relevance',
    });

    // The next answer: more found, fewer left — asked once more.
    act(() => {
      useAppStore.setState({ searchResults: [PDF_HIT, DOCX_HIT], searchAttachmentsPending: 1 });
    });
    expect(screen.getByTestId('search-attachments-indexing')).toHaveTextContent('1 left');
    act(() => {
      vi.advanceTimersByTime(200);
    });
    expect(runSearch).toHaveBeenCalledTimes(2);

    // Nothing left: the notice goes and nothing more is asked.
    act(() => {
      useAppStore.setState({ searchResults: [PDF_HIT, DOCX_HIT], searchAttachmentsPending: 0 });
    });
    expect(screen.queryByTestId('search-attachments-indexing')).not.toBeInTheDocument();
    act(() => {
      vi.advanceTimersByTime(2_000);
    });
    expect(runSearch).toHaveBeenCalledTimes(2);
  });

  it('says that files are still being read instead of "no results"', async () => {
    await bootSearch('en', [], 5);
    act(() => {
      useAppStore.setState({ runSearch: vi.fn().mockResolvedValue(undefined) });
    });
    render(<SearchView />);
    expect(screen.getByText('Reading attachments… 5 left')).toBeInTheDocument();
    expect(screen.queryByText(/No results/)).not.toBeInTheDocument();

    act(() => {
      useAppStore.setState({ searchAttachmentsPending: 0 });
    });
    expect(screen.getByText(/No results for “żółw”/)).toBeInTheDocument();
  });

  it('offers the in: filters among the operators', async () => {
    await bootSearch('en', []);
    const runSearch = vi.fn().mockResolvedValue(undefined);
    act(() => {
      useAppStore.setState({ runSearch });
    });
    render(<SearchView />);
    const chips = screen.getAllByTestId('search-op-chip').map((chip) => chip.textContent);
    expect(chips).toContain('in:pdf');
    expect(chips).toContain('in:attachments');
    fireEvent.click(screen.getByText('in:pdf'));
    expect(runSearch).toHaveBeenCalledWith('żółw in:pdf', false, expect.anything());
  });
});
