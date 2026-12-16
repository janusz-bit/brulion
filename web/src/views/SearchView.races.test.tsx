import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient } from '@/rpc/client';
import type {
  SearchResult,
  SemanticHitDto,
  SemanticReindexResultDto,
  SemanticSearchResultDto,
} from '@/rpc';
import { createMockTransport } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';
import { SearchView } from './SearchView';

// The semantic RPCs and the runtime check are replaced so a test can hold each answer back
// (a reindex takes long on a real notebook) and see what lands on screen when it arrives late.
const rpcMocks = vi.hoisted(() => ({
  isTauriRuntime: vi.fn(() => false),
  semanticReindex: vi.fn(),
  semanticSearch: vi.fn(),
  semanticStatus: vi.fn(),
}));

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc')>();
  return {
    ...actual,
    isTauriRuntime: rpcMocks.isTauriRuntime,
    semanticReindex: rpcMocks.semanticReindex,
    semanticSearch: rpcMocks.semanticSearch,
    semanticStatus: rpcMocks.semanticStatus,
  };
});

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (err: unknown) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (err: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const QUERY_A = 'żółw';
const QUERY_B = 'łąka — ąćęłńóśźż';

function hit(pageId: string, snippet: string): SemanticHitDto {
  return {
    pageId,
    path: pageId,
    title: pageId.replace(/\.md$/, ''),
    snippet,
    score: 0.9,
    semanticScore: 0.8,
    lexicalScore: 0.7,
  };
}

const HITS: Record<string, SemanticHitDto[]> = {
  [QUERY_A]: [hit('Gady.md', 'Żółw błotny mieszka w stawie')],
  [QUERY_B]: [hit('Łąki.md', 'Łąka kwitnie — ąćęłńóśźż')],
};

function searchAnswer(query: string): SemanticSearchResultDto {
  return { query, hits: HITS[query] ?? [], indexedChunks: 4 };
}

const REINDEX_OK: SemanticReindexResultDto = {
  ok: true,
  indexedNotes: 2,
  indexedChunks: 4,
  elapsedMs: 12,
};

async function flush() {
  await act(async () => {
    for (let i = 0; i < 5; i += 1) await Promise.resolve();
  });
}

async function boot(state: Partial<ReturnType<typeof useAppStore.getState>>) {
  const client = new BrulionClient(createMockTransport({ language: 'en' }));
  await act(async () => {
    await useAppStore.getState().bootstrap(client);
  });
  act(() => {
    // The search itself is the store's: here only the view's own requests are under test.
    useAppStore.setState({ runSearch: vi.fn(async () => {}), searchAttachmentsPending: 0, ...state });
  });
  return client;
}

function setQuery(searchQuery: string) {
  act(() => {
    useAppStore.setState({ searchQuery });
  });
}

describe('SearchView — a late reindex never overwrites a newer query', () => {
  beforeEach(() => {
    window.localStorage.clear();
    Object.defineProperty(window, 'innerWidth', { value: 1280, configurable: true });
    Object.defineProperty(window, 'innerHeight', { value: 900, configurable: true });
    rpcMocks.isTauriRuntime.mockReturnValue(false);
    rpcMocks.semanticStatus.mockResolvedValue({
      indexedNotes: 2,
      indexedChunks: 4,
      vectorDim: 384,
      available: true,
    });
    rpcMocks.semanticSearch.mockImplementation(async (query: string) => searchAnswer(query));
  });

  afterEach(() => {
    cleanup();
    rpcMocks.isTauriRuntime.mockReset();
    rpcMocks.semanticReindex.mockReset();
    rpcMocks.semanticSearch.mockReset();
    rpcMocks.semanticStatus.mockReset();
  });

  async function bootHybrid() {
    await boot({ searchQuery: QUERY_A, searchSemantic: true, searchResults: [] });
    rpcMocks.isTauriRuntime.mockReturnValue(true);
    render(<SearchView />);
    await screen.findByTestId('semantic-hit-Gady.md');
  }

  const searchesFor = (query: string) =>
    rpcMocks.semanticSearch.mock.calls.filter(([q]) => q === query).length;

  it('keeps the hits of the query typed while the reindex ran', async () => {
    const reindex = deferred<SemanticReindexResultDto>();
    rpcMocks.semanticReindex.mockReturnValue(reindex.promise);
    await bootHybrid();

    fireEvent.click(screen.getByTestId('search-semantic-reindex-btn'));
    setQuery(QUERY_B);
    await screen.findByTestId('semantic-hit-Łąki.md');
    const staleSearchesBefore = searchesFor(QUERY_A);

    await act(async () => {
      reindex.resolve(REINDEX_OK);
    });
    await flush();

    expect(screen.getByTestId('semantic-hit-Łąki.md')).toBeInTheDocument();
    expect(screen.queryByTestId('semantic-hit-Gady.md')).not.toBeInTheDocument();
    // The old query is not asked again once the index is rebuilt.
    expect(searchesFor(QUERY_A)).toBe(staleSearchesBefore);
    expect(screen.getByTestId('search-semantic-reindex-feedback')).toHaveTextContent('2');
  });

  it('drops the refreshed hits when the query changes while they are asked for', async () => {
    rpcMocks.semanticReindex.mockResolvedValue(REINDEX_OK);
    await bootHybrid();
    const refresh = deferred<SemanticSearchResultDto>();
    rpcMocks.semanticSearch.mockImplementation((query: string) =>
      query === QUERY_A ? refresh.promise : Promise.resolve(searchAnswer(query)),
    );

    fireEvent.click(screen.getByTestId('search-semantic-reindex-btn'));
    await waitFor(() => expect(searchesFor(QUERY_A)).toBe(2));
    setQuery(QUERY_B);
    await screen.findByTestId('semantic-hit-Łąki.md');

    await act(async () => {
      refresh.resolve(searchAnswer(QUERY_A));
    });
    await flush();

    expect(screen.getByTestId('semantic-hit-Łąki.md')).toBeInTheDocument();
    expect(screen.queryByTestId('semantic-hit-Gady.md')).not.toBeInTheDocument();
  });

  it('applies no hits once the query is cleared or the mode left hybrid', async () => {
    for (const leave of [
      () => setQuery(''),
      () =>
        act(() => {
          useAppStore.setState({ searchSemantic: false });
        }),
    ]) {
      const reindex = deferred<SemanticReindexResultDto>();
      rpcMocks.semanticReindex.mockReturnValue(reindex.promise);
      await bootHybrid();
      fireEvent.click(screen.getByTestId('search-semantic-reindex-btn'));
      const before = searchesFor(QUERY_A);
      leave();
      await act(async () => {
        reindex.resolve(REINDEX_OK);
      });
      await flush();
      expect(searchesFor(QUERY_A)).toBe(before);
      expect(screen.queryByTestId('semantic-hit-Gady.md')).not.toBeInTheDocument();

      // Back on the same query in hybrid, the view shows that query's own fresh hits.
      act(() => {
        useAppStore.setState({ searchQuery: QUERY_B, searchSemantic: true });
      });
      await screen.findByTestId('semantic-hit-Łąki.md');
      expect(screen.queryByTestId('semantic-hit-Gady.md')).not.toBeInTheDocument();
      cleanup();
    }
  });

  it('leaks nothing when the view closes during the reindex', async () => {
    const reindex = deferred<SemanticReindexResultDto>();
    rpcMocks.semanticReindex.mockReturnValue(reindex.promise);
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
    await bootHybrid();
    fireEvent.click(screen.getByTestId('search-semantic-reindex-btn'));
    const before = searchesFor(QUERY_A);
    cleanup();
    await act(async () => {
      reindex.resolve(REINDEX_OK);
    });
    await flush();
    expect(searchesFor(QUERY_A)).toBe(before);
    expect(rpcMocks.semanticStatus).toHaveBeenCalledTimes(1);
    expect(consoleError).not.toHaveBeenCalled();
    consoleError.mockRestore();
  });
});

const NOTE: SearchResult = {
  id: 'sr-Gady.md',
  pageId: 'Gady.md',
  pageTitle: 'Gady',
  folderName: 'Strony',
  kind: 'block',
  snippet: 'Żółw błotny mieszka w stawie',
  matchedTerms: ['żółw'],
  tags: [],
  extraMatches: 3,
  line: 1,
};

function pageOf(texts: string[]) {
  return {
    blocks: texts.map((text, i) => ({ id: `b${i}`, text, tags: [] as string[] })),
  };
}

const PAGE = pageOf([
  'Żółw błotny mieszka w stawie',
  'Żółw grecki',
  'mały żółw',
  'MAŁY ŻÓŁW w ogrodzie',
  'Łąka — ąćęłńóśźż kwitnie',
]);

describe('SearchView — "+K more" follows the current query and options', () => {
  let pageReads: Array<Deferred<unknown>>;
  let client: BrulionClient;

  beforeEach(async () => {
    window.localStorage.clear();
    Object.defineProperty(window, 'innerWidth', { value: 1280, configurable: true });
    Object.defineProperty(window, 'innerHeight', { value: 900, configurable: true });
    rpcMocks.isTauriRuntime.mockReturnValue(false);
    pageReads = [];
    client = await boot({ searchQuery: QUERY_A, searchSemantic: false, searchResults: [NOTE] });
    const original = client.call.bind(client);
    vi.spyOn(client, 'call').mockImplementation(((method: string, params: unknown) => {
      if (method === 'page.read') {
        const d = deferred<unknown>();
        pageReads.push(d);
        return d.promise;
      }
      return original(method as never, params as never);
    }) as typeof client.call);
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  const toggle = () => screen.getByTestId(`search-more-toggle-${NOTE.pageId}`);
  const extraLines = () =>
    within(screen.getByTestId(`search-extra-matches-${NOTE.pageId}`))
      .queryAllByRole('button')
      .map((b) => b.textContent);

  async function expandWith(page: unknown) {
    fireEvent.click(toggle());
    expect(pageReads.length).toBeGreaterThan(0);
    await act(async () => {
      pageReads[pageReads.length - 1]!.resolve(page);
    });
    await flush();
  }

  it('drops the lines read for the old query', async () => {
    render(<SearchView />);
    fireEvent.click(toggle());
    expect(pageReads).toHaveLength(1);
    setQuery('łąka');
    await act(async () => {
      pageReads[0]!.resolve(PAGE);
    });
    await flush();

    expect(toggle()).toHaveAttribute('aria-expanded', 'false');
    await expandWith(PAGE);
    expect(pageReads).toHaveLength(2);
    expect(extraLines()).toEqual(['Łąka — ąćęłńóśźż kwitnie']);
  });

  it('drops the lines read before the case or regex option changed', async () => {
    for (const option of ['Match case', 'Regex']) {
      render(<SearchView />);
      fireEvent.click(toggle());
      const reads = pageReads.length;
      fireEvent.click(screen.getByRole('button', { name: new RegExp(option) }));
      await act(async () => {
        pageReads[reads - 1]!.resolve(PAGE);
      });
      await flush();
      expect(toggle()).toHaveAttribute('aria-expanded', 'false');
      cleanup();
    }
  });

  it('matches the extra lines with the case and regex options', async () => {
    render(<SearchView />);
    // Case-insensitive, diacritics folded: every other turtle line.
    await expandWith(PAGE);
    expect(extraLines()).toEqual(['Żółw grecki', 'mały żółw', 'MAŁY ŻÓŁW w ogrodzie']);

    // Match case: "żółw" is not "Żółw" nor "ŻÓŁW".
    fireEvent.click(screen.getByRole('button', { name: /Match case/ }));
    await expandWith(PAGE);
    expect(extraLines()).toEqual(['mały żółw']);

    // Regex + match case.
    fireEvent.click(screen.getByRole('button', { name: /Regex/ }));
    setQuery('^mały');
    await expandWith(PAGE);
    expect(extraLines()).toEqual(['mały żółw']);

    // Regex, any case.
    fireEvent.click(screen.getByRole('button', { name: /Match case/ }));
    await expandWith(PAGE);
    expect(extraLines()).toEqual(['mały żółw', 'MAŁY ŻÓŁW w ogrodzie']);

    // A regex with a character class (not a `[prop]` filter in regex mode).
    setQuery('^Ż[oó]łw\\s+g');
    await expandWith(PAGE);
    expect(extraLines()).toEqual(['Żółw grecki']);

    // A malformed regex: no lines, no crash.
    setQuery('ż(ółw');
    await expandWith(PAGE);
    expect(extraLines()).toEqual([]);
    expect(toggle()).toHaveAttribute('aria-expanded', 'true');
  });

  it('keeps the newest read when the note is opened, closed and opened again quickly', async () => {
    render(<SearchView />);
    fireEvent.click(toggle());
    fireEvent.click(toggle());
    fireEvent.click(toggle());
    expect(pageReads).toHaveLength(2);
    await act(async () => {
      pageReads[1]!.resolve(pageOf(['Żółw błotny mieszka w stawie', 'nowy żółw']));
    });
    await flush();
    await act(async () => {
      pageReads[0]!.resolve(pageOf(['Żółw błotny mieszka w stawie', 'stary żółw']));
    });
    await flush();
    expect(extraLines()).toEqual(['nowy żółw']);
  });

  it('leaks nothing when the view closes during the read', async () => {
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
    render(<SearchView />);
    fireEvent.click(toggle());
    cleanup();
    await act(async () => {
      pageReads[0]!.reject(new Error('gone'));
    });
    await flush();
    expect(consoleError).not.toHaveBeenCalled();
  });
});
