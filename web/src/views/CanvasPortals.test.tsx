import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type CanvasDocument,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { computePortalMiniLayout, projectPortalInnerNodeRect } from './CanvasPortalCard';
import { CanvasView } from './CanvasView';

const SUB_CANVAS_ID = 'Plany/Kuchnia.canvas';
const MAIN_CANVAS_ID = 'Projekt.canvas';

function buildPortalCanvases(): { main: CanvasDocument; sub: CanvasDocument } {
  const sub: CanvasDocument = {
    id: SUB_CANVAS_ID,
    title: 'Kuchnia',
    nodes: [
      {
        id: 'k1',
        kind: 'text',
        x: 0,
        y: 0,
        width: 220,
        height: 90,
        text: '# Blat dębowy\nOlejowanie',
        color: '4',
      },
      {
        id: 'k2',
        kind: 'text',
        x: 300,
        y: 20,
        width: 200,
        height: 90,
        text: 'Oświetlenie LED',
        color: '3',
      },
    ],
    edges: [{ id: 'ke1', fromNode: 'k1', toNode: 'k2' }],
  };

  const main: CanvasDocument = {
    id: MAIN_CANVAS_ID,
    title: 'Projekt',
    nodes: [
      {
        id: 'p-ok',
        kind: 'file',
        x: 40,
        y: 40,
        width: 440,
        height: 280,
        text: '',
        pageId: SUB_CANVAS_ID,
        portal: {
          targetPath: SUB_CANVAS_ID,
          portalId: 'p-ok',
          status: 'ok',
          closed: false,
          preview: {
            path: SUB_CANVAS_ID,
            title: 'Kuchnia — <script>evil()</script>',
            nodeCount: 2,
            edgeCount: 1,
            truncated: false,
            cycleDetected: false,
            nodes: [
              {
                id: 'k1',
                kind: 'text',
                x: 0,
                y: 0,
                width: 220,
                height: 90,
                label: 'Blat dębowy',
                color: '4',
                isPortal: false,
                portalCycle: false,
              },
              {
                id: 'k2',
                kind: 'text',
                x: 300,
                y: 20,
                width: 200,
                height: 90,
                label: '<img src=x onerror=alert(1)>',
                color: '3',
                isPortal: false,
                portalCycle: false,
              },
            ],
            edges: [{ id: 'ke1', fromNode: 'k1', toNode: 'k2' }],
          },
        },
      },
      {
        id: 'n1',
        kind: 'text',
        x: 560,
        y: 80,
        width: 220,
        height: 110,
        text: 'Lista zakupów',
      },
      {
        id: 'p-missing',
        kind: 'file',
        x: 40,
        y: 360,
        width: 260,
        height: 140,
        text: '',
        pageId: 'Plany/Brak.canvas',
        portal: {
          targetPath: 'Plany/Brak.canvas',
          portalId: 'p-missing',
          status: 'missing',
          closed: false,
        },
      },
      {
        id: 'p-cycle',
        kind: 'file',
        x: 340,
        y: 360,
        width: 260,
        height: 140,
        text: '',
        pageId: MAIN_CANVAS_ID,
        portal: {
          targetPath: MAIN_CANVAS_ID,
          portalId: 'p-cycle',
          status: 'cycle',
          closed: false,
        },
      },
      {
        id: 'p-invalid',
        kind: 'file',
        x: 640,
        y: 360,
        width: 260,
        height: 140,
        text: '',
        pageId: '../../etc/passwd.canvas',
        portal: {
          targetPath: '../../etc/passwd.canvas',
          portalId: 'p-invalid',
          status: 'invalidPath',
          closed: false,
        },
      },
      {
        id: 'p-closed',
        kind: 'file',
        x: 40,
        y: 540,
        width: 260,
        height: 120,
        text: '',
        pageId: SUB_CANVAS_ID,
        portal: {
          targetPath: SUB_CANVAS_ID,
          portalId: 'p-closed',
          status: 'ok',
          closed: true,
          preview: {
            path: SUB_CANVAS_ID,
            title: 'Kuchnia',
            nodeCount: 2,
            edgeCount: 1,
            truncated: false,
            cycleDetected: false,
            nodes: [],
            edges: [],
          },
        },
      },
    ],
    edges: [],
    interdimensionalEdges: [
      {
        id: 'ie1',
        fromNode: 'acportal||p-ok||k2',
        toNode: 'n1',
        fromPortalNodeId: 'p-ok',
        fromInnerNodeId: 'k2',
        fromSide: 'right',
        toSide: 'left',
        label: 'materiały — <b>żółć</b>',
      },
    ],
  };

  return { main, sub };
}

function createPortalClient() {
  const { main, sub } = buildPortalCanvases();
  const base = createMockTransport();
  const canvasReads: string[] = [];
  const pageReads: string[] = [];

  const transport: RpcTransport = {
    kind: base.kind,
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'canvas.list') {
        return {
          canvases: [
            { id: main.id, title: main.title, nodeCount: main.nodes.length, edgeCount: 0 },
            { id: sub.id, title: sub.title, nodeCount: sub.nodes.length, edgeCount: 1 },
          ],
        } as RpcResult<M>;
      }
      if (method === 'canvas.read') {
        const id = (params as RpcParams<'canvas.read'>).canvasId;
        canvasReads.push(id);
        return (id === sub.id ? sub : main) as RpcResult<M>;
      }
      if (method === 'page.read') {
        pageReads.push((params as RpcParams<'page.read'>).pageId);
      }
      return base.call(method, params);
    },
    subscribe: (listener) => base.subscribe(listener),
  };

  const client = new BrulionClient(transport);
  useAppStore.setState({
    client,
    language: 'pl',
    activeCanvas: main,
  });
  return { client, main, sub, canvasReads, pageReads };
}

afterEach(() => {
  cleanup();
});

describe('Advanced Canvas portals and interdimensionalEdges', () => {
  it('computes mini-layout bounds and projects inner portal node rectangles into host canvas coords', () => {
    const { main } = buildPortalCanvases();
    const portalNode = main.nodes.find((n) => n.id === 'p-ok')!;
    const preview = portalNode.portal!.preview!;

    const layout = computePortalMiniLayout(preview);
    expect(layout).not.toBeNull();
    expect(layout!.spanW).toBeGreaterThan(500);

    const k1Rect = projectPortalInnerNodeRect(portalNode, 'k1');
    const k2Rect = projectPortalInnerNodeRect(portalNode, 'k2');
    // Both projected inner cards sit inside the host portal card, and k2 is to the right of k1.
    expect(k1Rect.x).toBeGreaterThan(portalNode.x);
    expect(k2Rect.x).toBeGreaterThan(k1Rect.x);
    expect(k2Rect.x + k2Rect.width).toBeLessThanOrEqual(portalNode.x + portalNode.width);
    expect(k1Rect.y).toBeGreaterThan(portalNode.y);
    expect(k1Rect.y + k1Rect.height).toBeLessThanOrEqual(portalNode.y + portalNode.height);

    // Unknown inner node falls back cleanly to the host portal card box.
    const fallbackRect = projectPortalInnerNodeRect(portalNode, 'unknown-id');
    expect(fallbackRect).toEqual({
      x: portalNode.x,
      y: portalNode.y,
      width: portalNode.width,
      height: portalNode.height,
    });
  });

  it('renders live read-only portal mini-previews, fallback states, interdimensionalEdges, and escapes HTML', async () => {
    const { pageReads } = createPortalClient();
    render(<CanvasView />);

    const view = await screen.findByTestId('canvas-view');
    const okPortal = await within(view).findByTestId('canvas-portal-p-ok');
    expect(okPortal).toHaveAttribute('data-portal-status', 'ok');

    // Mini-preview SVG renders target nodes & edges with escaped text (never raw HTML/script).
    const previewEl = within(okPortal).getByTestId('canvas-portal-preview-p-ok');
    expect(previewEl.querySelector('svg.canvas-portal-mini')).not.toBeNull();
    expect(within(previewEl).getByText('Blat dębowy')).toBeInTheDocument();
    expect(within(previewEl).getByText(/^<img src=x onerror/)).toBeInTheDocument();
    expect(view.querySelector('script')).toBeNull();
    expect(view.querySelector('img[src="x"]')).toBeNull();

    // Missing, cycle, invalidPath, and closed portal fallbacks render distinctly.
    const missingFallback = within(view).getByTestId('canvas-portal-fallback-p-missing');
    expect(missingFallback).toHaveAttribute('data-portal-status', 'missing');
    expect(within(missingFallback).getByText('Nie znaleziono docelowej tablicy')).toBeInTheDocument();

    const cycleFallback = within(view).getByTestId('canvas-portal-fallback-p-cycle');
    expect(cycleFallback).toHaveAttribute('data-portal-status', 'cycle');
    expect(
      within(cycleFallback).getByText('Pominięto cykliczne odwołanie portalu'),
    ).toBeInTheDocument();

    const invalidFallback = within(view).getByTestId('canvas-portal-fallback-p-invalid');
    expect(invalidFallback).toHaveAttribute('data-portal-status', 'invalidPath');
    expect(
      within(invalidFallback).getByText('Zablokowano ścieżkę portalu spoza notatnika'),
    ).toBeInTheDocument();

    const closedPortal = within(view).getByTestId('canvas-portal-closed-p-closed');
    expect(within(closedPortal).getByText('Portal zwinięty')).toBeInTheDocument();

    // Interdimensional edge renders SVG curve and escaped label pill.
    const ieGroup = within(view).getByTestId('canvas-interdimensional-edge-ie1');
    expect(ieGroup.querySelector('path.canvas-edge-line--interdimensional')).not.toBeNull();
    const ieLabel = within(view).getByTestId('canvas-interdimensional-edge-label-ie1');
    expect(ieLabel).toHaveTextContent('materiały — <b>żółć</b>');
    expect(ieLabel.querySelector('b')).toBeNull();

    // Portal `.canvas` nodes must never trigger `page.read` (which would read raw JSON as markdown).
    expect(pageReads).toEqual([]);
  });

  it('opens the referenced target canvas when clicking the portal header button', async () => {
    const { canvasReads } = createPortalClient();
    render(<CanvasView />);

    const openBtn = await screen.findByTestId('canvas-portal-open-p-ok');
    fireEvent.click(openBtn);

    await waitFor(() => {
      expect(canvasReads).toContain(SUB_CANVAS_ID);
    });
    await waitFor(() => {
      expect(useAppStore.getState().activeCanvas?.id).toBe(SUB_CANVAS_ID);
    });
  });
});
