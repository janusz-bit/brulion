import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { useState } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type PageRichBlocksResult,
  type RichBaseBlock,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { hasRichBlocks, RichPageBlocks } from './RichPageBlocks';

const SAMPLE_SVG =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 80" width="200" height="80" role="img"><title>Flow</title><rect x="8" y="12" width="184" height="56" rx="6" fill="currentColor" stroke="currentColor" stroke-width="1"/><text x="100" y="40" font-size="14" text-anchor="middle" dominant-baseline="central">Rust Shell</text></svg>';

const FULL_RICH_BLOCKS: PageRichBlocksResult = {
  pageId: 'panel.md',
  calcBlocks: [
    {
      index: 0,
      startLine: 2,
      source: '100 PLN + 23%\n2 km to m',
      lines: [
        { line: 0, expression: '100 PLN + 23%', result: '123 PLN' },
        { line: 1, expression: '2 km to m', result: '2000 m' },
        { line: 2, expression: '1 / 0', error: 'Division by zero' },
      ],
    },
  ],
  inlineCalcs: [
    { line: 8, token: '{= 25 * 4}', expression: '25 * 4', result: '100' },
  ],
  tables: [
    {
      index: 0,
      startLine: 10,
      headers: ['Item', 'Cost'],
      alignments: ['left', 'right'],
      rows: [
        ['Hosting', '100'],
        ['Domain', '250'],
        ['Total', '=SUM(B1:B2)'],
      ],
      evaluatedCells: [
        [
          { value: 'Hosting', isFormula: false },
          { value: '100', isFormula: false },
        ],
        [
          { value: 'Domain', isFormula: false },
          { value: '250', isFormula: false },
        ],
        [
          { value: 'Total', isFormula: false },
          { value: '350', isFormula: true },
        ],
      ],
      hasFormulas: true,
    },
  ],
  dataviews: [
    {
      index: 0,
      startLine: 18,
      source: 'TABLE status FROM #project',
      kind: 'table',
      columns: ['File', 'status'],
      rows: [[{ text: 'Nocny 2', pageId: 'page-nocny2' }, { text: 'active' }]],
      items: [],
      total: 1,
    },
    {
      index: 1,
      startLine: 24,
      source: 'TASK FROM #project',
      kind: 'task',
      columns: [],
      rows: [],
      items: [
        {
          text: 'Ship rich note blocks',
          pageId: 'page-tauri',
          groupLabel: 'Architektura Tauri',
          date: '2026-12-08',
          done: false,
        },
      ],
      total: 1,
    },
  ],
  diagrams: [
    {
      index: 0,
      startLine: 30,
      source: 'flowchart TD\nA --> B',
      svg: SAMPLE_SVG,
    },
  ],
  charts: [
    {
      index: 0,
      startLine: 36,
      source: 'type: bar\ntable: above',
      title: 'Project Costs',
      description: 'Bar chart Project Costs',
      svg: SAMPLE_SVG,
    },
  ],
  transclusions: [
    {
      kind: 'page',
      token: '![[Nocny 2]]',
      targetPageId: 'page-nocny2',
      targetTitle: 'Nocny 2',
      snippet: 'Pure Nocny 2 token architecture.',
      found: true,
    },
    {
      kind: 'block',
      token: '((missing-ref))',
      targetTitle: 'missing-ref',
      snippet: '',
      found: false,
    },
  ],
};

describe('RichPageBlocks & PageView Reading Mode', () => {
  it('renders calc blocks, inline calcs, formula tables, clickable dataview results, SVG diagrams/charts, and transclusions', () => {
    const onOpenPage = vi.fn();
    expect(hasRichBlocks(FULL_RICH_BLOCKS)).toBe(true);
    expect(hasRichBlocks(null)).toBe(false);

    const { container } = render(
      <RichPageBlocks richBlocks={FULL_RICH_BLOCKS} onOpenPage={onOpenPage} />,
    );

    expect(screen.getByTestId('rich-page-blocks')).toBeInTheDocument();
    expect(screen.getByTestId('rich-inline-calcs')).toHaveTextContent('25 * 4');
    expect(screen.getByTestId('rich-inline-calcs')).toHaveTextContent('100');

    expect(screen.getByTestId('rich-calc-block-0')).toHaveTextContent('123 PLN');
    expect(screen.getByTestId('rich-calc-block-0')).toHaveTextContent('2000 m');
    expect(screen.getByTestId('rich-calc-block-0')).toHaveTextContent('Division by zero');

    expect(screen.getByTestId('rich-table-block-0')).toHaveTextContent('350');

    // Clickable Dataview TABLE row link
    const dvTable = screen.getByTestId('rich-dataview-block-0');
    fireEvent.click(dvTable.querySelector('button.inline-link')!);
    expect(onOpenPage).toHaveBeenCalledWith('page-nocny2');

    // Clickable Dataview TASK item link
    const dvTask = screen.getByTestId('rich-dataview-block-1');
    expect(dvTask).toHaveTextContent('Ship rich note blocks');
    fireEvent.click(dvTask.querySelector('button.inline-link')!);
    expect(onOpenPage).toHaveBeenCalledWith('page-tauri');

    // Mermaid & Chart SVGs rendered safely as inline SVG elements
    const svgs = container.querySelectorAll('.rich-svg-frame svg');
    expect(svgs).toHaveLength(2);
    expect(screen.getByTestId('rich-diagram-block-0')).toHaveTextContent('Rust Shell');
    expect(screen.getByTestId('rich-chart-block-0')).toHaveTextContent('Project Costs');

    // Transclusion card links to target page
    const transclusion = screen.getByTestId('rich-transclusion-0');
    expect(transclusion).toHaveTextContent('Pure Nocny 2 token architecture.');
    fireEvent.click(transclusion.querySelector('button.inline-link')!);
    expect(onOpenPage).toHaveBeenCalledWith('page-nocny2');
  });

  it('strips disallowed script elements and event handlers from SVG defensively', () => {
    const hostile: PageRichBlocksResult = {
      pageId: 'hostile.md',
      calcBlocks: [],
      inlineCalcs: [],
      tables: [],
      dataviews: [],
      diagrams: [
        {
          index: 0,
          startLine: 0,
          source: 'flowchart TD',
          svg: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 40" onclick="alert(1)"><script>alert(1)</script><rect x="0" y="0" width="100" height="40" onmouseover="alert(2)"/></svg>',
        },
      ],
      charts: [],
      transclusions: [],
    };

    const { container } = render(<RichPageBlocks richBlocks={hostile} />);
    expect(container.querySelector('script')).toBeNull();
    const svg = container.querySelector('.rich-svg-frame svg');
    expect(svg).not.toBeNull();
    expect(svg?.getAttribute('onclick')).toBeNull();
    expect(container.querySelector('.rich-svg-frame rect')?.getAttribute('onmouseover')).toBeNull();
  });

  it('toggles Reading Mode in PageView and updates live rich blocks on Markdown save', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    await act(async () => {
      await useAppStore.getState().openPage('page-nocny2');
    });
    const pageView = await screen.findByTestId('page-view');

    // Switch to Source mode, write rich Markdown with calc + mermaid + table + transclusion, and save.
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Source' }));
    const editor = await within(pageView).findByLabelText('Page Markdown source');
    fireEvent.change(editor, {
      target: {
        value: [
          '## Quarterly Budget',
          'Inline check: {= 100 PLN + 23%}',
          '```calc',
          '100 PLN + 23%',
          '```',
          '| Item | Cost |',
          '| --- | ---: |',
          '| Server | 100 |',
          '| Storage | 250 |',
          '| Total | =SUM(B1:B2) |',
          '```mermaid',
          'flowchart TD',
          '  A[Note] --> B[SVG]',
          '```',
          '![[Architektura Tauri]]',
        ].join('\n'),
      },
    });
    fireEvent.click(within(pageView).getByRole('button', { name: 'Save' }));

    await waitFor(() => {
      expect(within(pageView).getByTestId('rich-page-blocks')).toBeInTheDocument();
    });
    expect(within(pageView).getByTestId('rich-calc-block-0')).toHaveTextContent('123 PLN');
    expect(within(pageView).getByTestId('rich-table-block-0')).toHaveTextContent('350');
    expect(
      within(pageView).getByTestId('rich-diagram-block-0').querySelector('.rich-svg-frame svg'),
    ).not.toBeNull();
    expect(within(pageView).getByTestId('rich-transclusion-0')).toHaveTextContent(
      'Architektura Tauri',
    );

    // Switch to Reading Mode and verify clean distraction-free reading view + live rich blocks.
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Reading' }));
    const readingView = await within(pageView).findByTestId('page-reading-view');
    expect(readingView).toBeInTheDocument();
    expect(readingView).toHaveTextContent('Quarterly Budget');
    expect(readingView).toHaveTextContent('123 PLN');
    expect(within(pageView).queryByLabelText('Page Markdown source')).not.toBeInTheDocument();

    // Switch back to Outline mode seamlessly.
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Outline' }));
    await waitFor(() => {
      expect(within(pageView).queryByTestId('page-reading-view')).not.toBeInTheDocument();
    });
  });

  it('batches embedded base multi-cell paste and undo into one bases.saveCells RPC and one reload', async () => {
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

    const makeRich = (base: RichBaseBlock): PageRichBlocksResult => ({
      pageId: 'panel.md',
      calcBlocks: [],
      inlineCalcs: [],
      tables: [],
      dataviews: [],
      bases: [base],
      diagrams: [],
      charts: [],
      transclusions: [],
    });

    const reloadSpy = vi.fn();
    function Host() {
      const [rich, setRich] = useState<PageRichBlocksResult>(() => makeRich(currentBase));
      return (
        <RichPageBlocks
          richBlocks={rich}
          pageId="panel.md"
          onRichBlocksReload={async () => {
            reloadSpy();
            setRich(makeRich(currentBase));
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
});
