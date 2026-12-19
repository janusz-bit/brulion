import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { useState } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type EditorBlock,
  type PageRichBlocksResult,
  type RichBaseBlock,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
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

  it('batches inline embedded base multi-cell paste and undo into one bases.saveCells RPC and one reload', async () => {
    const ROW_A = 'Projekty/Żółć.md';
    const ROW_B = 'Projekty/Ćma.md';
    const cellOf = (text: string, pageId?: string) => ({
      text,
      empty: text === '',
      markdown: text,
      error: false,
      ...(pageId ? { pageId } : {}),
    });
    let currentBase: RichBaseBlock = {
      index: 0,
      startLine: 0,
      title: 'Projekty',
      kind: 'table',
      activeView: 0,
      views: [{ index: 0, name: 'Table', kind: 'table' }],
      columns: [
        { id: 'file.name', label: 'Projekt', property: 'file.name', typeName: 'text', editable: false },
        { id: 'note.status', label: 'Status', property: 'status', typeName: 'text', editable: true },
        { id: 'note.priority', label: 'Priorytet', property: 'priority', typeName: 'text', editable: true },
      ],
      rows: [
        {
          path: ROW_A,
          title: 'Żółć',
          cells: [cellOf('Żółć', ROW_A), cellOf('W trakcie'), cellOf('Wysoki')],
        },
        {
          path: ROW_B,
          title: 'Ćma',
          cells: [cellOf('Ćma', ROW_B), cellOf('Gotowe'), cellOf('Średni')],
        },
      ],
      groups: [],
      total: 2,
      limited: false,
    };

    const applyCell = (rowPageId: string, property: string, value: string) => {
      currentBase = {
        ...currentBase,
        rows: currentBase.rows.map((row) =>
          row.path !== rowPageId
            ? row
            : {
                ...row,
                cells: row.cells.map((c, idx) =>
                  currentBase.columns[idx]?.property === property
                    ? { ...c, text: value, markdown: value, empty: value === '' }
                    : c,
                ),
              },
        ),
      };
    };

    const baseTransport = createMockTransport({ language: 'pl' });
    const calls: Array<{ method: string; params: unknown }> = [];
    const transport: RpcTransport = {
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        calls.push({ method, params });
        if (method === 'bases.saveCells') {
          const p = params as RpcParams<'bases.saveCells'>;
          const modified = new Set<string>();
          const results = p.cells.map((c, index) => {
            if (c.value === 'odmowa') {
              return { index, rowPageId: c.rowPageId, property: c.property, ok: false, error: 'refused' };
            }
            applyCell(c.rowPageId, c.property, c.value ?? '');
            modified.add(c.rowPageId);
            return { index, rowPageId: c.rowPageId, property: c.property, ok: true };
          });
          const savedCount = results.filter((r) => r.ok).length;
          return {
            ok: savedCount === results.length,
            results,
            savedCount,
            refusedCount: results.length - savedCount,
            modifiedPages: modified.size,
          } as unknown as RpcResult<M>;
        }
        if (method === 'bases.save') {
          const p = params as RpcParams<'bases.save'>;
          if (p.rowPageId && p.property) {
            if (p.value === 'odmowa') throw new Error('refused');
            applyCell(p.rowPageId, p.property, p.value ?? '');
          }
          return { ok: true } as unknown as RpcResult<M>;
        }
        return baseTransport.call(method, params);
      },
      subscribe: baseTransport.subscribe.bind(baseTransport),
    };

    const client = new BrulionClient(transport);
    useAppStore.setState({ client, language: 'pl' });

    const blockText = '```base\nviews:\n  - type: table\n    name: Table\n```';
    const reloadSpy = vi.fn();
    function Host() {
      const [rich, setRich] = useState<PageRichBlocksResult>(() => ({
        ...makeRichBlocks([]),
        bases: [currentBase],
      }));
      const detected = detectInlineRichBlock(blockText, rich)!;
      return (
        <InlineRichBlock
          block={makeBlock('blk-base', blockText)}
          detected={detected}
          pageId="Panel.md"
          onEditSource={vi.fn()}
          onRichBlocksReload={async () => {
            reloadSpy();
            setRich({ ...makeRichBlocks([]), bases: [currentBase] });
          }}
        />
      );
    }

    render(<Host />);
    const startCell = await screen.findByTestId(`base-cell-${ROW_A}-note.status`);
    act(() => startCell.focus());

    // Paste 2x2 TSV (3 accepted + 1 refused): must issue 1 bases.saveCells, 0 bases.save, 1 reload.
    calls.length = 0;
    reloadSpy.mockClear();
    fireEvent.paste(document.activeElement ?? document.body, {
      clipboardData: {
        getData: (type: string) =>
          type === 'text/plain' || type === 'text' ? 'Nowy żółć\tŁoś\nodmowa\tŹrebię' : '',
        setData: () => {},
      },
    });

    await waitFor(() =>
      expect(screen.getByTestId(`base-cell-${ROW_B}-note.priority`)).toHaveTextContent('Źrebię'),
    );
    expect(calls.filter((c) => c.method === 'bases.save')).toHaveLength(0);
    expect(calls.filter((c) => c.method === 'bases.saveCells')).toHaveLength(1);
    expect(reloadSpy).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId(`base-cell-${ROW_A}-note.status`)).toHaveTextContent('Nowy żółć');
    expect(screen.getByTestId(`base-cell-${ROW_B}-note.status`)).toHaveTextContent('Gotowe');
    expect(screen.getByTestId(`base-cell-${ROW_B}-note.status`)).toHaveClass('bv-cell--error');

    // Undo (3 cells): 1 bases.saveCells, 0 bases.save, 1 reload.
    calls.length = 0;
    reloadSpy.mockClear();
    await waitFor(() => expect(document.activeElement).toBe(screen.getByTestId(`base-cell-${ROW_A}-note.status`)));
    fireEvent.keyDown(document.activeElement ?? document.body, { key: 'z', ctrlKey: true });
    await waitFor(() =>
      expect(screen.getByTestId(`base-cell-${ROW_A}-note.status`)).toHaveTextContent('W trakcie'),
    );
    expect(calls.filter((c) => c.method === 'bases.save')).toHaveLength(0);
    expect(calls.filter((c) => c.method === 'bases.saveCells')).toHaveLength(1);
    expect(reloadSpy).toHaveBeenCalledTimes(1);
  });

  it('uses backend richBlocks.xEmbeds even when TS parseXEmbedFallback returns null, without falsely matching unrelated blocks', () => {
    // Source that Rust backend recognized into richBlocks.xEmbeds, but that TS parseXEmbedFallback
    // returns null on (simulating any future or edge-case Rust-only embed form).
    const backendOnlySource = '<!-- rust-parsed-x-embed --> https://x.com/lukasz/status/2134274180698808668';
    const unrelatedText = 'Zwykły akapit z polskimi znakami ąćęłńóśźż';
    const richBlocks: PageRichBlocksResult = {
      ...makeRichBlocks([]),
      xEmbeds: [
        {
          index: 0,
          startLine: 3,
          source: backendOnlySource,
          sourceKind: 'html',
          statusId: '2134274180698808668',
          url: 'https://x.com/lukasz/status/2134274180698808668',
          authorName: 'Łukasz Żółć',
          authorHandle: 'lukasz',
          dateLabel: '19 grudnia 2026',
          paragraphs: [[{ kind: 'text', text: 'Treść z backendu Rust ąćęłńóśźż' }]],
        },
      ],
    };

    // Unrelated plain text block MUST NOT be misclassified as the X embed
    expect(detectInlineRichBlock(unrelatedText, richBlocks, 0)).toBeNull();

    // Backend-matched block MUST be detected and rendered as xEmbed without TS fallback gating
    const detected = detectInlineRichBlock(backendOnlySource, richBlocks, 0);
    expect(detected?.kind).toBe('xEmbed');
    expect(detected?.richKey).toBe('xEmbed:0');
    expect(detected?.xEmbedBlock?.authorName).toBe('Łukasz Żółć');

    // collectInlineRichKeys MUST also register xEmbed:0 so RichPageBlocks does not duplicate it
    const keys = collectInlineRichKeys(
      [makeBlock('blk-plain', unrelatedText), makeBlock('blk-x', backendOnlySource)],
      richBlocks,
    );
    expect(keys.has('xEmbed:0')).toBe(true);

    render(
      <InlineRichBlock
        block={makeBlock('blk-x', backendOnlySource)}
        detected={detected!}
        onEditSource={vi.fn()}
      />,
    );
    const card = screen.getByTestId('x-embed-card');
    expect(card).toHaveTextContent('Łukasz Żółć');
    expect(card).toHaveTextContent('Treść z backendu Rust ąćęłńóśźż');
  });
});
