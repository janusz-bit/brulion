import { fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { EditorBlock, PageRichBlocksResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  collectInlineRichKeys,
  detectInlineRichBlock,
  InlineRichBlock,
} from './InlineRichBlock';

function makeBlock(id: string, text: string): EditorBlock {
  return {
    id,
    text,
    indent: 0,
    isTask: false,
    done: false,
    tags: [],
    hasChildren: false,
  };
}

function makeRichBlocks(dataviews: PageRichBlocksResult['dataviews']): PageRichBlocksResult {
  return {
    pageId: 'Panel.md',
    calcBlocks: [],
    inlineCalcs: [],
    tables: [],
    dataviews,
    diagrams: [],
    charts: [],
    transclusions: [],
  };
}

describe('InlineRichBlock — embedded ```query blocks', () => {
  beforeEach(() => {
    useAppStore.setState({ language: 'en' });
  });

  it('renders a ```query block with task results, Polish diacritics, and clickable page navigation', () => {
    const onOpenPage = vi.fn();
    const blockText = '```query\ntype:tasks status:open\n```';
    const richBlocks = makeRichBlocks([
      {
        index: 0,
        startLine: 2,
        source: 'type:tasks status:open',
        kind: 'task',
        columns: [],
        rows: [],
        items: [
          {
            text: 'Zażółć gęślą jaźń — ąćęłńóśźż',
            pageId: 'Zadania/Zażółć.md',
            groupLabel: 'Zażółć',
            date: '2026-12-09',
            done: false,
          },
        ],
        total: 1,
      },
    ]);

    const detected = detectInlineRichBlock(blockText, richBlocks);
    expect(detected?.kind).toBe('query');
    expect(detected?.lang).toBe('query');
    expect(detected?.dataviewBlock).toBeDefined();
    expect(detected?.richKey).toBe('dataview:0');

    render(
      <InlineRichBlock
        block={makeBlock('blk-q-open', blockText)}
        detected={detected!}
        onEditSource={vi.fn()}
        onOpenPage={onOpenPage}
      />,
    );

    const container = screen.getByTestId('inline-query-blk-q-open');
    expect(container).not.toHaveTextContent('Rendering…');
    expect(container).toHaveTextContent('Zażółć gęślą jaźń — ąćęłńóśźż');
    expect(container).toHaveTextContent('2026-12-09');
    expect(container).toHaveTextContent('Zażółć');

    fireEvent.click(container.querySelector('button.inline-link')!);
    expect(onOpenPage).toHaveBeenCalledWith('Zadania/Zażółć.md');
  });

  it('matches ```query blocks despite CRLF line endings or leading indentation', () => {
    const blockText = '```query\r\n  type:tasks status:open\r\n  sort:due\r\n  ```';
    const richBlocks = makeRichBlocks([
      {
        index: 0,
        startLine: 0,
        source: 'type:tasks status:open\nsort:due',
        kind: 'task',
        columns: [],
        rows: [],
        items: [{ text: 'Zadanie z CRLF', pageId: 'a.md', done: false }],
        total: 1,
      },
    ]);

    const detected = detectInlineRichBlock(blockText, richBlocks);
    expect(detected?.dataviewBlock?.items[0]?.text).toBe('Zadanie z CRLF');
    expect(detected?.richKey).toBe('dataview:0');
  });

  it('renders clean empty state (never stuck on Rendering…) when query returns 0 results', () => {
    const blockText = '```query\ntype:tasks tag:nonexistent\n```';
    const richBlocks = makeRichBlocks([
      {
        index: 0,
        startLine: 0,
        source: 'type:tasks tag:nonexistent',
        kind: 'task',
        columns: [],
        rows: [],
        items: [],
        total: 0,
      },
    ]);

    const detected = detectInlineRichBlock(blockText, richBlocks);
    expect(detected?.dataviewBlock).toBeDefined();

    render(
      <InlineRichBlock
        block={makeBlock('blk-q-empty', blockText)}
        detected={detected!}
        onEditSource={vi.fn()}
      />,
    );

    const container = screen.getByTestId('inline-query-blk-q-empty');
    expect(container).not.toHaveTextContent('Rendering…');
    expect(container).toHaveTextContent('No matching results');
    expect(container).toHaveTextContent('0 results');
  });

  it('renders error banner (never stuck on Rendering…) when query is invalid', () => {
    const blockText = '```query\nbadkey:foo\n```';
    const richBlocks = makeRichBlocks([
      {
        index: 0,
        startLine: 0,
        source: 'badkey:foo',
        kind: 'error',
        columns: [],
        rows: [],
        items: [],
        total: 0,
        error: 'Unknown filter “badkey:”.',
      },
    ]);

    const detected = detectInlineRichBlock(blockText, richBlocks);
    expect(detected?.dataviewBlock?.kind).toBe('error');

    render(
      <InlineRichBlock
        block={makeBlock('blk-q-err', blockText)}
        detected={detected!}
        onEditSource={vi.fn()}
      />,
    );

    const card = screen.getByTestId('inline-rich-block-blk-q-err');
    expect(card).toHaveClass('irb--error');
    expect(card).not.toHaveTextContent('Rendering…');
    expect(card).toHaveTextContent('Unknown filter “badkey:”.');
    expect(card).toHaveTextContent('ERR');
  });

  it('shows empty state instead of hanging on Rendering… when richBlocks loaded without a matching entry', () => {
    const blockText = '```query\ntype:tasks status:open\n```';
    const loadedEmptyRich = makeRichBlocks([]);

    const detectedLoaded = detectInlineRichBlock(blockText, loadedEmptyRich);
    expect(detectedLoaded?.dataviewBlock).toBeUndefined();
    expect(detectedLoaded?.richBlocksLoaded).toBe(true);

    const { rerender } = render(
      <InlineRichBlock
        block={makeBlock('blk-q-unmatched', blockText)}
        detected={detectedLoaded!}
        onEditSource={vi.fn()}
      />,
    );

    expect(screen.getByTestId('inline-query-empty-blk-q-unmatched')).toHaveTextContent(
      'No matching results',
    );
    expect(screen.getByTestId('inline-query-blk-q-unmatched')).not.toHaveTextContent('Rendering…');

    // When richBlocks has not loaded yet (null), showing Rendering… is expected.
    const detectedLoading = detectInlineRichBlock(blockText, null);
    expect(detectedLoading?.richBlocksLoaded).toBe(false);
    rerender(
      <InlineRichBlock
        block={makeBlock('blk-q-unmatched', blockText)}
        detected={detectedLoading!}
        onEditSource={vi.fn()}
      />,
    );
    expect(screen.getByTestId('inline-query-blk-q-unmatched')).toHaveTextContent('Rendering…');
  });

  it('matches coexisting ```dataview and ```query blocks independently via collectInlineRichKeys', () => {
    const dvText = '```dataview\nLIST FROM #projekt\n```';
    const qText = '```query\ntype:tasks status:open\n```';
    const richBlocks = makeRichBlocks([
      {
        index: 0,
        startLine: 0,
        source: 'LIST FROM #projekt',
        kind: 'list',
        columns: [],
        rows: [],
        items: [{ text: 'Alfa', pageId: 'Alfa.md' }],
        total: 1,
      },
      {
        index: 1,
        startLine: 5,
        source: 'type:tasks status:open',
        kind: 'task',
        columns: [],
        rows: [],
        items: [{ text: 'Zrobić testy', pageId: 'Alfa.md', done: false }],
        total: 1,
      },
    ]);

    const keys = collectInlineRichKeys(
      [makeBlock('b1', dvText), makeBlock('b2', qText)],
      richBlocks,
    );
    expect(keys.has('dataview:0')).toBe(true);
    expect(keys.has('dataview:1')).toBe(true);
    expect(detectInlineRichBlock(qText, richBlocks)?.dataviewBlock?.index).toBe(1);
    expect(detectInlineRichBlock(dvText, richBlocks)?.dataviewBlock?.index).toBe(0);
  });

  it('renders single-card formatted Markdown transclusion (headings, bullets, bold/code, clickable links & tags) without double headers', () => {
    const onOpenPage = vi.fn();
    const onClickTag = vi.fn();
    const onEditSource = vi.fn();
    const blockText = '![[Żółw]]';
    const richBlocks: PageRichBlocksResult = {
      ...makeRichBlocks([]),
      transclusions: [
        {
          kind: 'page',
          token: '![[Żółw]]',
          targetTitle: 'Żółw',
          targetPageId: 'Notatki/Żółw.md',
          found: true,
          snippet: [
            '## Opieka nad żółwiem',
            '- Karmić **świeżymi** ziołami i *mleczem*',
            '  - Zobacz też [[Remont domu]] oraz `temp: 28C`',
            '- [x] Sprawdzić lampę UVB #zwierzęta',
          ].join('\n'),
        },
      ],
    };

    const detected = detectInlineRichBlock(blockText, richBlocks);
    expect(detected?.kind).toBe('transclusion');
    expect(detected?.transclusion?.item.targetTitle).toBe('Żółw');

    render(
      <InlineRichBlock
        block={makeBlock('blk-tr-zolw', blockText)}
        detected={detected!}
        onEditSource={onEditSource}
        onOpenPage={onOpenPage}
        onClickTag={onClickTag}
      />,
    );

    const card = screen.getByTestId('inline-rich-block-blk-tr-zolw');
    expect(card).toHaveClass('irb--transclusion');
    // Single clean embed card — no double-nested outer/inner "Embedded note" + "Page transclusion" headers
    expect(card).not.toHaveTextContent('Embedded note');
    expect(card).not.toHaveTextContent('Page transclusion');
    expect(card.querySelectorAll('.rich-card__head')).toHaveLength(0);

    // Structured Markdown elements rendered cleanly
    expect(card.querySelector('h2')).toHaveTextContent('Opieka nad żółwiem');
    expect(card.querySelectorAll('ul li').length).toBeGreaterThanOrEqual(3);
    expect(card.querySelector('strong')).toHaveTextContent('świeżymi');
    expect(card.querySelector('em')).toHaveTextContent('mleczem');
    expect(card.querySelector('code')).toHaveTextContent('temp: 28C');

    // Clickable [[wiki-link]] inside transclusion calls onOpenPage
    const wikiBtn = within(card).getByRole('button', { name: 'Remont domu' });
    fireEvent.click(wikiBtn);
    expect(onOpenPage).toHaveBeenCalledWith('Remont domu');

    // Clickable #tag pill inside transclusion
    const tagBtn = card.querySelector<HTMLButtonElement>('button.inline-tag');
    expect(tagBtn).toHaveTextContent('#zwierzęta');
    fireEvent.click(tagBtn!);
    expect(onClickTag).toHaveBeenCalledWith('zwierzęta');

    // Subtle ↗ open button navigates to embedded page
    fireEvent.click(screen.getByTestId('inline-rich-open-blk-tr-zolw'));
    expect(onOpenPage).toHaveBeenCalledWith('Notatki/Żółw.md');
  });

  it('avoids duplicate headers on inline calc, diagram, and chart blocks', () => {
    const richBlocks: PageRichBlocksResult = {
      ...makeRichBlocks([]),
      calcBlocks: [
        {
          index: 0,
          startLine: 0,
          source: '2 + 2',
          lines: [{ line: 0, expression: '2 + 2', result: '4' }],
        },
      ],
      charts: [
        {
          index: 0,
          startLine: 4,
          source: 'type: bar\ntitle: Koszty materiałów',
          title: 'Koszty materiałów',
          svg: '<svg viewBox="0 0 10 10"><rect width="10" height="10"/></svg>',
        },
      ],
    };

    const calcDetected = detectInlineRichBlock('```calc\n2 + 2\n```', richBlocks)!;
    const chartDetected = detectInlineRichBlock(
      '```chart\ntype: bar\ntitle: Koszty materiałów\n```',
      richBlocks,
    )!;

    render(
      <div>
        <InlineRichBlock
          block={makeBlock('blk-calc', '```calc\n2 + 2\n```')}
          detected={calcDetected}
          onEditSource={vi.fn()}
        />
        <InlineRichBlock
          block={makeBlock('blk-chart', '```chart\ntype: bar\ntitle: Koszty materiałów\n```')}
          detected={chartDetected}
          onEditSource={vi.fn()}
        />
      </div>,
    );

    const calcCard = screen.getByTestId('inline-rich-block-blk-calc');
    expect(calcCard.querySelectorAll('.rich-card__head')).toHaveLength(0);
    expect(calcCard).toHaveTextContent('4');

    const chartCard = screen.getByTestId('inline-rich-block-blk-chart');
    expect(chartCard.querySelectorAll('.rich-card__head')).toHaveLength(0);
    expect(chartCard).toHaveTextContent('Koszty materiałów');
  });
});
