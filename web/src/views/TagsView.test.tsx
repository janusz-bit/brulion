import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import type { RpcMethodName, RpcParams, RpcResult, RpcTransport, TagBlockPreviewDto, TagEntry } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { buildTagTree, findTagMatch, formatTagSnippet, TagsView } from './TagsView';

const TAGS: TagEntry[] = [
  { name: 'brulion/wasm', count: 5, parent: 'brulion', pageIds: ['p1', 'p2', 'p3'] },
  { name: 'rust', count: 2, pageIds: ['p1', 'p2'] },
  { name: 'rust/wasm', count: 4, parent: 'rust', pageIds: ['p1', 'p2'] },
  { name: 'notatki/żółw', count: 3, parent: 'notatki', pageIds: ['p4'] },
  { name: 'notatki/ćma', count: 2, parent: 'notatki', pageIds: ['p4'] },
];

describe('buildTagTree counts', () => {
  const tree = buildTagTree(TAGS);
  const node = (path: string) => {
    const [root, child] = path.split('/');
    const top = tree.find((n) => n.segment === root)!;
    return child ? top.children.find((n) => n.segment === child)! : top;
  };

  it('gives a parent without own occurrences the sum of its children, not its page count', () => {
    expect(node('brulion/wasm').totalCount).toBe(5);
    expect(node('brulion').totalCount).toBe(5);
  });

  it('adds the own occurrences of a parent tag to those of its children', () => {
    expect(node('rust/wasm').totalCount).toBe(4);
    expect(node('rust').totalCount).toBe(6);
  });

  it('aggregates tags with Polish diacritics', () => {
    expect(node('notatki/żółw').totalCount).toBe(3);
    expect(node('notatki/ćma').totalCount).toBe(2);
    expect(node('notatki').totalCount).toBe(5);
  });

  it('falls back to the page count when the index reports no occurrences', () => {
    const [only] = buildTagTree([{ name: 'pusty', count: 0, pageIds: ['a', 'b'] }]);
    expect(only!.totalCount).toBe(2);
  });
});

describe('findTagMatch', () => {
  it('matches on tag boundaries only', () => {
    expect(findTagMatch('zobacz #rustacean i #rust.', 'rust')).toEqual({ start: 20, end: 25 });
    expect(findTagMatch('tylko #rustacean', 'rust')).toBeNull();
    expect(findTagMatch('adres example.com/a#rust', 'rust')).toBeNull();
  });

  it('matches a descendant tag when its parent is selected', () => {
    const text = 'Plan: #brulion/wasm dziś';
    const m = findTagMatch(text, 'brulion')!;
    expect(text.slice(m.start, m.end)).toBe('#brulion/wasm');
  });

  it('is case-insensitive, handles diacritics and regex characters in the tag', () => {
    const text = 'Żółw: #Notatki/Żółw, koniec';
    const m = findTagMatch(text, 'notatki/żółw')!;
    expect(text.slice(m.start, m.end)).toBe('#Notatki/Żółw');
    expect(findTagMatch('a #c++ b', 'c++')).toEqual({ start: 2, end: 6 });
    expect(findTagMatch('nic', '')).toBeNull();
  });
});

describe('formatTagSnippet', () => {
  it('leaves a short block alone', () => {
    const s = formatTagSnippet('Krótka notatka #rust tutaj', 'rust');
    expect(s.text).toBe('Krótka notatka #rust tutaj');
    expect(s.text.slice(s.match!.start, s.match!.end)).toBe('#rust');
  });

  it('windows a 200-character block around a tag at its end', () => {
    const filler = 'zażółć gęślą jaźń i jeszcze trochę słów dla wypełnienia ';
    const text = `${filler.repeat(4).slice(0, 185)}ą #brulion/wasm`;
    expect(text.length).toBe(200);

    const s = formatTagSnippet(text, 'brulion');
    expect(s.text.startsWith('… ')).toBe(true);
    expect(s.text.endsWith('#brulion/wasm')).toBe(true);
    expect(s.text.length).toBeLessThanOrEqual(144);
    expect(s.text.slice(s.match!.start, s.match!.end)).toBe('#brulion/wasm');
    // The tag sits within the first two lines of the preview.
    expect(s.match!.end).toBeLessThanOrEqual(80);
    // The excerpt starts on a word boundary.
    expect(text).toContain(` ${s.text.slice(2)}`);
  });

  it('trims both sides of a tag in the middle of a long block', () => {
    const text = `${'początek '.repeat(15)}#rust ${'koniec '.repeat(30)}`;
    const s = formatTagSnippet(text, 'rust');
    expect(s.text.startsWith('… ')).toBe(true);
    expect(s.text.endsWith(' …')).toBe(true);
    expect(s.text.slice(s.match!.start, s.match!.end)).toBe('#rust');
    expect(s.match!.end).toBeLessThanOrEqual(80);
  });

  it('returns the text without a match when the tag is absent', () => {
    expect(formatTagSnippet('bez  tagu\nw ogóle', 'rust')).toEqual({
      text: 'bez tagu w ogóle',
      match: null,
    });
  });

  it('survives a long block with no spaces', () => {
    const text = `${'x'.repeat(190)} #rust`;
    const s = formatTagSnippet(text, 'rust');
    expect(s.text).toBe('… #rust');
  });
});

describe('TagsView snippets', () => {
  const realLoadTagBlocks = useAppStore.getState().loadTagBlocks;

  beforeEach(async () => {
    window.localStorage.clear();
    useAppStore.setState({ loadTagBlocks: realLoadTagBlocks });
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
  });

  afterEach(() => {
    useAppStore.setState({ loadTagBlocks: realLoadTagBlocks });
    useAppStore.getState().dispose();
  });

  it('highlights a descendant tag that sits at the end of a long block', async () => {
    const pageId = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!.id;
    const longText = `${'Długi akapit o żółwiach i gęsiach. '.repeat(6)}#brulion/wasm`;
    const blocks: TagBlockPreviewDto[] = [
      { pageId, pageTitle: 'Strona', blockId: 'b1', line: 1, text: longText, tags: ['brulion/wasm'] },
    ];
    useAppStore.setState({
      tags: [{ name: 'brulion/wasm', count: 5, parent: 'brulion', pageIds: [pageId] }],
      activeTag: 'brulion',
      loadTagBlocks: async () => ({ items: blocks, total: blocks.length }),
    });

    render(<TagsView />);

    expect(screen.getByTestId('tags-node-count-brulion')).toHaveTextContent('5');
    expect(screen.getByTestId('tags-node-count-brulion__wasm')).toHaveTextContent('5');

    const snippet = await screen.findByTestId(`tags-snippet-${pageId}-0`);
    await waitFor(() => {
      expect(snippet.querySelector('mark.tg-snippet__tag')).toHaveTextContent('#brulion/wasm');
    });
    expect(snippet.textContent!.startsWith('… ')).toBe(true);
    expect(snippet.textContent!.length).toBeLessThan(longText.length);
  });

  it('shows "60 of 164" and loads the rest until every block of the tag is shown', async () => {
    const pages = useAppStore.getState().tree!.folders.flatMap((f) => f.pages);
    const pageA = pages[0]!.id;
    const pageB = pages[1]?.id ?? pageA;
    const allBlocks: TagBlockPreviewDto[] = Array.from({ length: 164 }, (_, i) => ({
      pageId: i < 100 ? pageA : pageB,
      pageTitle: i < 100 ? 'Strona A' : 'Strona B',
      blockId: `blk-${i + 1}`,
      line: i + 1,
      text: `Blok ${i + 1} o żółwiu na łące #żółw`,
      tags: ['żółw'],
    }));

    const calls: Array<{ tag: string; limit?: number; offset?: number }> = [];
    const loadTagBlocks = vi.fn(async (tag: string, limit = 60, offset = 0) => {
      calls.push({ tag, limit, offset });
      return {
        items: allBlocks.slice(offset, offset + limit),
        total: allBlocks.length,
      };
    });

    useAppStore.setState({
      language: 'en',
      tags: [{ name: 'żółw', count: 164, pageIds: pageB === pageA ? [pageA] : [pageA, pageB] }],
      activeTag: 'żółw',
      loadTagBlocks,
    });

    render(<TagsView />);

    const countEl = await screen.findByTestId('tags-blocks-count');
    expect(countEl).toHaveTextContent('Showing 60 of 164 blocks');
    const moreBtn = screen.getByTestId('tags-blocks-load-more');
    expect(moreBtn).toHaveTextContent('Show more');

    fireEvent.click(moreBtn);
    await waitFor(() => {
      expect(screen.getByTestId('tags-blocks-count')).toHaveTextContent('Showing 120 of 164 blocks');
    });

    fireEvent.click(screen.getByTestId('tags-blocks-load-more'));
    await waitFor(() => {
      expect(screen.queryByTestId('tags-blocks-load-more')).toBeNull();
    });
    expect(calls).toEqual([
      { tag: 'żółw', limit: 60, offset: 0 },
      { tag: 'żółw', limit: 60, offset: 60 },
      { tag: 'żółw', limit: 60, offset: 120 },
    ]);
    if (pageB !== pageA) {
      // Blocks 101..164 belong to pageB; once loaded, pageB's snippets appear too.
      expect(screen.getByTestId(`tags-snippet-${pageB}-0`)).toHaveTextContent('Blok 101');
    }
  });

  it('empties blocks on tag switch so Show more never skips blocks 60..119', async () => {
    const pageA = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!.id;
    const makeBlocks = (tag: string, count: number): TagBlockPreviewDto[] =>
      Array.from({ length: count }, (_, i) => ({
        pageId: pageA,
        pageTitle: 'Strona A',
        blockId: `${tag}-${i + 1}`,
        line: i + 1,
        text: `Blok ${i + 1} #${tag}`,
        tags: [tag],
      }));

    const alphaBlocks = makeBlocks('alfa', 164);
    const betaBlocks = makeBlocks('beta', 164);
    let resolveBetaPage0: ((value: { items: TagBlockPreviewDto[]; total: number }) => void) | null =
      null;
    const betaOffsets: number[] = [];

    const loadTagBlocks = vi.fn(async (tag: string, limit = 60, offset = 0) => {
      if (tag === 'alfa') {
        return { items: alphaBlocks.slice(offset, offset + limit), total: alphaBlocks.length };
      }
      betaOffsets.push(offset);
      if (offset === 0) {
        return await new Promise<{ items: TagBlockPreviewDto[]; total: number }>((resolve) => {
          resolveBetaPage0 = resolve;
        });
      }
      return { items: betaBlocks.slice(offset, offset + limit), total: betaBlocks.length };
    });

    useAppStore.setState({
      language: 'en',
      tags: [
        { name: 'alfa', count: 164, pageIds: [pageA] },
        { name: 'beta', count: 164, pageIds: [pageA] },
      ],
      activeTag: 'alfa',
      loadTagBlocks,
    });

    render(<TagsView />);
    await screen.findByTestId('tags-blocks-load-more');
    fireEvent.click(screen.getByTestId('tags-blocks-load-more'));
    await waitFor(() => {
      expect(screen.getByTestId('tags-blocks-count')).toHaveTextContent('Showing 120 of 164 blocks');
    });

    // Switch to `beta` while its page 0 is still in flight: old blocks and Show more disappear.
    fireEvent.click(screen.getByTestId('tags-node-beta').querySelector('.tg-node__row')!);
    await waitFor(() => {
      expect(screen.queryByTestId('tags-blocks-load-more')).toBeNull();
      expect(screen.queryByTestId(`tags-snippet-${pageA}-0`)).toBeNull();
    });

    // Resolve page 0 of `beta`: Show more appears and asks for offset 60 (never 120).
    await act(async () => {
      resolveBetaPage0!({ items: betaBlocks.slice(0, 60), total: betaBlocks.length });
    });
    await waitFor(() => {
      expect(screen.getByTestId('tags-blocks-count')).toHaveTextContent('Showing 60 of 164 blocks');
    });
    fireEvent.click(screen.getByTestId('tags-blocks-load-more'));
    await waitFor(() => {
      expect(screen.getByTestId('tags-blocks-count')).toHaveTextContent('Showing 120 of 164 blocks');
    });
    expect(betaOffsets).toEqual([0, 60]);
  });

  it('keeps the loaded count across tags refreshes by reloading in pages <= 200', async () => {
    const pageA = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!.id;
    const allBlocks: TagBlockPreviewDto[] = Array.from({ length: 164 }, (_, i) => ({
      pageId: pageA,
      pageTitle: 'Strona A',
      blockId: `blk-${i + 1}`,
      line: i + 1,
      text: `Blok ${i + 1} #żółw`,
      tags: ['żółw'],
    }));
    const calls: Array<{ limit: number; offset: number }> = [];
    const loadTagBlocks = vi.fn(async (_tag: string, limit = 60, offset = 0) => {
      calls.push({ limit, offset });
      return { items: allBlocks.slice(offset, offset + limit), total: allBlocks.length };
    });

    useAppStore.setState({
      language: 'en',
      tags: [{ name: 'żółw', count: 164, pageIds: [pageA] }],
      activeTag: 'żółw',
      loadTagBlocks,
    });

    render(<TagsView />);
    await screen.findByTestId('tags-blocks-load-more');
    fireEvent.click(screen.getByTestId('tags-blocks-load-more'));
    await waitFor(() => {
      expect(screen.getByTestId('tags-blocks-count')).toHaveTextContent('Showing 120 of 164 blocks');
    });

    calls.length = 0;
    // Simulate a background refresh of `tags` while the user is reading 120 blocks.
    act(() => {
      useAppStore.setState({
        tags: [{ name: 'żółw', count: 164, pageIds: [pageA] }],
      });
    });

    await waitFor(() => {
      expect(calls.length).toBeGreaterThanOrEqual(2);
    });
    expect(calls.every((c) => c.limit <= 200)).toBe(true);
    expect(calls).toEqual([
      { limit: 60, offset: 0 },
      { limit: 60, offset: 60 },
    ]);
    expect(screen.getByTestId('tags-blocks-count')).toHaveTextContent('Showing 120 of 164 blocks');
  });

  it('propagates tags.blocks errors and shows an alert without dropping loaded blocks', async () => {
    const base = createMockTransport();
    const failingTransport: RpcTransport = {
      kind: base.kind,
      subscribe: (l) => base.subscribe(l),
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'tags.blocks') {
          throw new Error('Tag index unavailable');
        }
        return base.call(method, params);
      },
    };
    await useAppStore.getState().bootstrap(new BrulionClient(failingTransport));
    await expect(useAppStore.getState().loadTagBlocks('żółw', 60, 0)).rejects.toThrow(
      'Tag index unavailable',
    );

    const pageA = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!.id;
    const firstPage: TagBlockPreviewDto[] = Array.from({ length: 60 }, (_, i) => ({
      pageId: pageA,
      pageTitle: 'Strona A',
      blockId: `blk-${i + 1}`,
      line: i + 1,
      text: `Blok ${i + 1} #żółw`,
      tags: ['żółw'],
    }));
    const loadTagBlocks = vi.fn(async (_tag: string, _limit = 60, offset = 0) => {
      if (offset === 0) return { items: firstPage, total: 120 };
      throw new Error('Disk read failed');
    });

    useAppStore.setState({
      language: 'en',
      tags: [{ name: 'żółw', count: 120, pageIds: [pageA] }],
      activeTag: 'żółw',
      loadTagBlocks,
    });

    render(<TagsView />);
    await screen.findByTestId('tags-blocks-load-more');
    fireEvent.click(screen.getByTestId('tags-blocks-load-more'));

    const alert = await screen.findByTestId('tags-blocks-error');
    expect(alert).toHaveAttribute('role', 'alert');
    expect(alert).toHaveTextContent('Disk read failed');
    // Already-loaded blocks stay visible.
    expect(screen.getByTestId('tags-blocks-count')).toHaveTextContent('Showing 60 of 120 blocks');
  });

  it('does not drop a Show more click when tags refreshes while the next page is in flight', async () => {
    const pageA = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!.id;
    const allBlocks: TagBlockPreviewDto[] = Array.from({ length: 164 }, (_, i) => ({
      pageId: pageA,
      pageTitle: 'Strona A',
      blockId: `blk-${i + 1}`,
      line: i + 1,
      text: `Blok ${i + 1} #żółw`,
      tags: ['żółw'],
    }));
    let resolveInFlightMore:
      | ((value: { items: TagBlockPreviewDto[]; total: number }) => void)
      | null = null;
    let firstMoreIntercepted = false;

    const loadTagBlocks = vi.fn(async (_tag: string, limit = 60, offset = 0) => {
      if (offset === 60 && !firstMoreIntercepted) {
        firstMoreIntercepted = true;
        return await new Promise<{ items: TagBlockPreviewDto[]; total: number }>((resolve) => {
          resolveInFlightMore = resolve;
        });
      }
      return { items: allBlocks.slice(offset, offset + limit), total: allBlocks.length };
    });

    useAppStore.setState({
      language: 'en',
      tags: [{ name: 'żółw', count: 164, pageIds: [pageA] }],
      activeTag: 'żółw',
      loadTagBlocks,
    });

    render(<TagsView />);
    await screen.findByTestId('tags-blocks-load-more');
    fireEvent.click(screen.getByTestId('tags-blocks-load-more'));
    await waitFor(() => expect(resolveInFlightMore).not.toBeNull());

    // A background refresh of `tags` arrives while Show more is waiting.
    act(() => {
      useAppStore.setState({
        tags: [{ name: 'żółw', count: 164, pageIds: [pageA] }],
      });
    });

    await act(async () => {
      resolveInFlightMore!({ items: allBlocks.slice(60, 120), total: allBlocks.length });
    });

    await waitFor(() => {
      expect(screen.getByTestId('tags-blocks-count')).toHaveTextContent('Showing 120 of 164 blocks');
    });
  });

  it('keeps a Show more click made while a tags refresh is still reading', async () => {
    const pageA = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!.id;
    const allBlocks: TagBlockPreviewDto[] = Array.from({ length: 164 }, (_, i) => ({
      pageId: pageA,
      pageTitle: 'Strona A',
      blockId: `blk-${i + 1}`,
      line: i + 1,
      text: `Blok ${i + 1} #żółw`,
      tags: ['żółw'],
    }));
    let holdNext = false;
    let resolveRefresh: (() => void) | null = null;
    const loadTagBlocks = vi.fn(async (_tag: string, limit = 60, offset = 0) => {
      if (holdNext) {
        holdNext = false;
        await new Promise<void>((resolve) => {
          resolveRefresh = resolve;
        });
      }
      return { items: allBlocks.slice(offset, offset + limit), total: allBlocks.length };
    });

    useAppStore.setState({
      language: 'en',
      tags: [{ name: 'żółw', count: 164, pageIds: [pageA] }],
      activeTag: 'żółw',
      loadTagBlocks,
    });

    render(<TagsView />);
    await screen.findByTestId('tags-blocks-load-more');

    holdNext = true;
    act(() => {
      useAppStore.setState({
        tags: [{ name: 'żółw', count: 164, pageIds: [pageA] }],
      });
    });
    await waitFor(() => expect(resolveRefresh).not.toBeNull());

    fireEvent.click(screen.getByTestId('tags-blocks-load-more'));
    await waitFor(() => {
      expect(screen.getByTestId('tags-blocks-count')).toHaveTextContent('Showing 120 of 164 blocks');
    });
    const callsBefore = loadTagBlocks.mock.calls.length;
    await act(async () => {
      resolveRefresh!();
    });
    // The refresh goes on to the page asked for meanwhile, so nothing shown is taken away.
    await waitFor(() => expect(loadTagBlocks.mock.calls.length).toBe(callsBefore + 1));
    expect(screen.getByTestId('tags-blocks-count')).toHaveTextContent('Showing 120 of 164 blocks');
  });

  it('keeps what a refresh read when the Show more clicked during it fails', async () => {
    const pageA = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!.id;
    const allBlocks: TagBlockPreviewDto[] = Array.from({ length: 164 }, (_, i) => ({
      pageId: pageA,
      pageTitle: 'Strona A',
      blockId: `blk-${i + 1}`,
      line: i + 1,
      text: `Blok ${i + 1} #żółw`,
      tags: ['żółw'],
    }));
    const held: Array<{ answer: () => void; fail: (err: Error) => void }> = [];
    let holding = false;
    const loadTagBlocks = vi.fn(async (_tag: string, limit = 60, offset = 0) => {
      if (holding) {
        await new Promise<void>((answer, fail) => {
          held.push({ answer, fail });
        });
      }
      return { items: allBlocks.slice(offset, offset + limit), total: allBlocks.length };
    });
    const refreshTags = () =>
      act(() => {
        useAppStore.setState({ tags: [{ name: 'żółw', count: 164, pageIds: [pageA] }] });
      });

    useAppStore.setState({
      language: 'en',
      tags: [{ name: 'żółw', count: 164, pageIds: [pageA] }],
      activeTag: 'żółw',
      loadTagBlocks,
    });

    render(<TagsView />);
    await screen.findByTestId('tags-blocks-load-more');

    holding = true;
    refreshTags();
    await waitFor(() => expect(held).toHaveLength(1));
    fireEvent.click(screen.getByTestId('tags-blocks-load-more'));
    await waitFor(() => expect(held).toHaveLength(2));
    holding = false;
    await act(async () => {
      held[0]!.answer();
    });
    await waitFor(() => {
      expect(screen.getByTestId('tags-blocks-count')).toHaveTextContent('Showing 120 of 164 blocks');
    });
    await act(async () => {
      held[1]!.fail(new Error('Brak połączenia'));
    });
    expect(await screen.findByRole('alert')).toHaveTextContent('Brak połączenia');

    loadTagBlocks.mockClear();
    refreshTags();
    await waitFor(() => expect(loadTagBlocks).toHaveBeenCalledTimes(2));
    await waitFor(() => {
      expect(screen.getByTestId('tags-blocks-count')).toHaveTextContent('Showing 120 of 164 blocks');
    });
  });
});
