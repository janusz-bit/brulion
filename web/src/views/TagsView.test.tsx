import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import type { TagBlockPreviewDto, TagEntry } from '@/rpc';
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
  beforeEach(async () => {
    window.localStorage.clear();
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
  });

  afterEach(() => {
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
});
