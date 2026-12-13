import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type CanvasDocument,
  type PageDetail,
  type RichBaseBlock,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BaseBlockRenderer } from './BasesView';
import { CanvasView, computeEdgeBezier, resolveCanvasEdgeColor } from './CanvasView';
import { computeRelaxedGraphLayout, GraphView } from './GraphView';

describe('Wave 2 Visual & Obsidian/Logseq Parity Upgrades', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it('BasesView honors custom file.name displayName ("Projekt") instead of overwriting with Nazwa/Name', () => {
    useAppStore.setState({ language: 'pl' });

    const block: RichBaseBlock = {
      index: 0,
      startLine: 0,
      title: 'Projekty',
      kind: 'table',
      activeView: 0,
      views: [{ index: 0, name: 'Tabela', kind: 'table' }],
      columns: [
        { id: 'file.name', label: 'Projekt', property: 'file.name', typeName: 'text', editable: false },
        { id: 'file.folder', label: 'Folder', property: 'file.folder', typeName: 'text', editable: false },
        { id: 'file.tags', label: 'Etykiety', property: 'file.tags', typeName: 'text', editable: false },
        {
          id: 'note.budget',
          label: 'Budżet (PLN)',
          property: 'budget',
          typeName: 'number',
          editable: true,
          summaryLabel: 'Sum',
          summaryText: '16470',
        },
      ],
      rows: [
        {
          path: 'Projekty/Remont domu.md',
          title: 'Remont domu',
          cells: [
            { text: 'Remont domu', pageId: 'Projekty/Remont domu.md', empty: false, markdown: '[[Remont domu]]', error: false },
            { text: 'Projekty', empty: false, markdown: 'Projekty', error: false },
            { text: '#remont', empty: false, markdown: '#remont', error: false },
            { text: '16470', empty: false, markdown: '16470', error: false },
          ],
        },
      ],
      groups: [],
      total: 1,
      limited: false,
    };

    render(<BaseBlockRenderer block={block} />);

    const headers = Array.from(document.querySelectorAll('.base-table thead th')).map((th) =>
      th.textContent?.trim(),
    );
    // Custom displayName "Projekt" and "Etykiety" preserved; default "Folder" localized in Polish
    expect(headers).toEqual(['Projekt', 'Folder', 'Etykiety', 'Budżet (PLN)']);
    expect(headers).not.toContain('Nazwa');

    // Summary cell aligns directly under its numeric column
    const summaryCell = screen.getByTestId('base-summary-note.budget');
    expect(summaryCell).toHaveClass('base-table__col--num');
    expect(summaryCell).toHaveTextContent('Sum:');
    expect(summaryCell).toHaveTextContent('16470');
  });

  it('BasesView falls back to localized Name when file.name has default/empty label', () => {
    useAppStore.setState({ language: 'pl' });

    const block: RichBaseBlock = {
      index: 0,
      startLine: 0,
      title: 'All Notes',
      kind: 'table',
      activeView: 0,
      views: [{ index: 0, name: 'Table', kind: 'table' }],
      columns: [
        { id: 'file.name', label: 'Name', property: 'file.name', typeName: 'text', editable: false },
      ],
      rows: [
        {
          path: 'Notatka.md',
          title: 'Notatka',
          cells: [
            { text: 'Notatka', pageId: 'Notatka.md', empty: false, markdown: 'Notatka', error: false },
          ],
        },
      ],
      groups: [],
      total: 1,
      limited: false,
    };

    render(<BaseBlockRenderer block={block} />);
    const headers = Array.from(document.querySelectorAll('.base-table thead th')).map((th) =>
      th.textContent?.trim(),
    );
    expect(headers).toEqual(['Nazwa']);
  });

  it('CanvasView renders cubic Bezier paths with edge colors, pill edge labels, group header pill, and file node Markdown preview', async () => {
    const baseTransport = createMockTransport({ language: 'pl' });
    const mockPage: PageDetail = {
      id: 'Projekty/Remont domu.md',
      title: 'Remont domu',
      folderId: 'Projekty',
      folderName: 'Projekty',
      mode: 'document',
      favorite: false,
      updatedAt: '2026-12-13',
      tags: ['remont', 'dom'],
      properties: [{ key: 'status', value: 'w trakcie' }],
      content: '# Remont domu\n## Harmonogram\n- Wybór farby **lateksowej**\n- [ ] Zamówić płytki',
      blocks: [
        { id: 'b0', text: '# Remont domu', indent: 0, isTask: false, done: false, tags: [], hasChildren: false },
        { id: 'b1', text: '## Harmonogram', indent: 0, isTask: false, done: false, tags: [], hasChildren: false },
        { id: 'b2', text: 'Wybór farby **lateksowej**', indent: 0, kind: 'listItem', isTask: false, done: false, tags: [], hasChildren: false },
        { id: 'b3', text: 'Zamówić płytki', indent: 0, isTask: true, done: false, tags: [], hasChildren: false },
      ],
    };

    const canvasDoc: CanvasDocument = {
      id: 'Mapa.canvas',
      title: 'Mapa projektu',
      nodes: [
        {
          id: 'grp-1',
          kind: 'group',
          x: 20,
          y: 20,
          width: 720,
          height: 360,
          text: 'Mapa projektu — Remont 2026/2027',
          label: 'Mapa projektu — Remont 2026/2027',
          color: '4',
        },
        {
          id: 'file-1',
          kind: 'file',
          x: 50,
          y: 80,
          width: 280,
          height: 220,
          text: 'Projekty/Remont domu.md',
          pageId: 'Projekty/Remont domu.md',
          color: '5',
        },
        {
          id: 'txt-2',
          kind: 'text',
          x: 440,
          y: 120,
          width: 240,
          height: 140,
          text: '### Budżet\n- Farba i wałki',
          color: '2',
        },
      ],
      edges: [
        {
          id: 'edge-1',
          fromNode: 'file-1',
          toNode: 'txt-2',
          fromSide: 'right',
          toSide: 'left',
          toEnd: 'arrow',
          color: '4',
          label: 'kosztorys i plan',
        },
        {
          id: 'edge-custom',
          fromNode: 'txt-2',
          toNode: 'file-1',
          color: '#38bdf8',
          label: 'zwrotna',
        },
      ],
    };

    const transport: RpcTransport = {
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'canvas.list') {
          return {
            canvases: [{ id: 'Mapa.canvas', path: 'Mapa.canvas', title: 'Mapa projektu', nodeCount: 3, edgeCount: 2 }],
          } as unknown as RpcResult<M>;
        }
        if (method === 'canvas.read') {
          return canvasDoc as unknown as RpcResult<M>;
        }
        if (method === 'page.read' && (params as { pageId?: string }).pageId === 'Projekty/Remont domu.md') {
          return mockPage as unknown as RpcResult<M>;
        }
        return baseTransport.call(method, params);
      },
      subscribe: (l) => baseTransport.subscribe(l),
    };

    const client = new BrulionClient(transport);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
      useAppStore.setState({ activeCanvas: canvasDoc });
    });

    render(<CanvasView />);

    // Cubic Bezier <path> with colored stroke & matching arrowhead polygon
    const edgeGroup = screen.getByTestId('canvas-edge-edge-1');
    const edgePath = edgeGroup.querySelector('path.canvas-edge-line');
    expect(edgePath).not.toBeNull();
    expect(edgePath!.getAttribute('d')).toMatch(/^M .+ C .+, .+, .+$/);
    expect(edgePath!.getAttribute('stroke')).toBe('var(--brulion-success)');
    const arrow = screen.getByTestId('canvas-edge-arrow-edge-1');
    expect(arrow.getAttribute('fill')).toBe('var(--brulion-success)');

    // Custom #hex edge color is preserved cleanly
    expect(resolveCanvasEdgeColor('#38bdf8')).toBe('#38bdf8');
    const customPath = screen.getByTestId('canvas-edge-edge-custom').querySelector('path.canvas-edge-line');
    expect(customPath?.getAttribute('stroke')).toBe('#38bdf8');

    // Pure geometry auto-picks facing sides when omitted
    const autoGeom = computeEdgeBezier(canvasDoc.nodes[1]!, canvasDoc.nodes[2]!, {});
    expect(autoGeom.fromSide).toBe('right');
    expect(autoGeom.toSide).toBe('left');
    expect(autoGeom.pathD).toContain(' C ');

    // High-contrast floating pill edge label rendered above edges
    const pillLabel = screen.getByTestId('canvas-edge-label-edge-1');
    expect(pillLabel).toHaveClass('canvas-edge-label-pill');
    expect(pillLabel).toHaveTextContent('kosztorys i plan');
    fireEvent.click(pillLabel);
    expect(screen.getByDisplayValue('kosztorys i plan')).toBeInTheDocument();

    // Vibrant group header pill
    const groupPill = screen.getByTestId('canvas-group-pill-grp-1');
    expect(groupPill).toHaveTextContent('Mapa projektu — Remont 2026/2027');

    // Live rendered Markdown preview inside `file` node
    const filePreview = await screen.findByTestId('canvas-file-preview-file-1');
    expect(filePreview).toHaveTextContent('Remont domu');
    expect(filePreview).toHaveTextContent('#remont');
    expect(filePreview).toHaveTextContent('status: w trakcie');
    expect(filePreview).toHaveTextContent('Harmonogram');
    expect(filePreview.querySelector('strong')).toHaveTextContent('lateksowej');
    expect(filePreview).toHaveTextContent('Zamówić płytki');
  });

  it('GraphView renders crisp SVG label halos and relaxes ring layouts deterministically', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    const ringNodes = [
      { id: 'n1', title: 'Żółw', x: 220, y: 60 },
      { id: 'n2', title: 'Hiszpański', x: 320, y: 120 },
      { id: 'n3', title: '2026-12-13', x: 320, y: 220 },
      { id: 'n4', title: 'Remont domu', x: 220, y: 260 },
      { id: 'n5', title: 'Projekt', x: 120, y: 220 },
      { id: 'n6', title: 'Notatki', x: 120, y: 120 },
    ];
    const edges = [
      { source: 'n1', target: 'n4' },
      { source: 'n2', target: 'n4' },
      { source: 'n3', target: 'n4' },
      { source: 'n5', target: 'n4' },
      { source: 'n5', target: 'n6' },
    ];

    const layout1 = computeRelaxedGraphLayout(ringNodes, edges);
    const layout2 = computeRelaxedGraphLayout(ringNodes, edges);
    expect(Array.from(layout1.entries())).toEqual(Array.from(layout2.entries()));
    // High-degree hub `n4` relaxes toward the center rather than staying pinned on the bottom edge
    expect(Math.hypot(layout1.get('n4')!.x - 220, layout1.get('n4')!.y - 160)).toBeLessThan(85);

    await act(async () => {
      useAppStore.setState({
        graph: {
          nodes: ringNodes.map((n) => ({ ...n, connections: 1, isToday: n.id === 'n3' })),
          edges,
        },
      });
    });

    render(<GraphView />);
    const label = screen.getByTestId('graph-node-label-n1');
    expect(label).toHaveTextContent('Żółw');
    expect(label).toHaveClass('graph-node-label');
    expect(label.getAttribute('stroke')).toBe('var(--brulion-bg-canvas)');
    expect(label.getAttribute('stroke-width')).toBe('4');
    expect(label.getAttribute('stroke-linejoin')).toBe('round');
    expect(label.getAttribute('paint-order')).toBe('stroke');
  });

  it('CalendarView month cell CSS disables mid-word breaking with clean ellipsis', () => {
    const css = readFileSync(resolve(process.cwd(), 'src/styles/rich-blocks-views.css'), 'utf8');
    const rule = /\.calendar-pill\s*\{([^}]*)\}/.exec(css)?.[1] ?? '';
    expect(rule).toContain('word-break: normal');
    expect(rule).toContain('overflow-wrap: normal');
    expect(rule).toContain('white-space: nowrap');
    expect(rule).toContain('text-overflow: ellipsis');
  });
});
