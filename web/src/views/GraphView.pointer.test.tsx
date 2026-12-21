import { act, cleanup, fireEvent as rtlFireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { GraphView } from './GraphView';

const NODES = [
  { id: 'n1', title: 'Zażółć gęślą jaźń', x: 120, y: 120, connections: 1, isToday: false },
  { id: 'n2', title: 'Łąka — ąćęłńóśźż', x: 320, y: 220, connections: 1, isToday: false },
];

async function renderGraph() {
  const client = new BrulionClient(createMockTransport({ language: 'pl' }));
  await act(async () => {
    await useAppStore.getState().bootstrap(client);
  });
  await act(async () => {
    useAppStore.setState({
      graph: { nodes: NODES, edges: [{ source: 'n1', target: 'n2' }] },
    });
  });
  return render(<GraphView />);
}

type PointerInit = { pointerId: number; button?: number; clientX?: number; clientY?: number };

/** jsdom has no PointerEvent: a MouseEvent carrying a pointerId stands in for one. */
function pointer(type: string, target: Element, init: PointerInit) {
  const event = new MouseEvent(type, {
    bubbles: true,
    cancelable: true,
    button: init.button ?? 0,
    clientX: init.clientX ?? 0,
    clientY: init.clientY ?? 0,
  });
  Object.defineProperty(event, 'pointerId', { value: init.pointerId });
  Object.defineProperty(event, 'pointerType', { value: 'touch' });
  rtlFireEvent(target, event);
}

const fireEvent = {
  pointerDown: (t: Element, i: PointerInit) => pointer('pointerdown', t, i),
  pointerMove: (t: Element, i: PointerInit) => pointer('pointermove', t, i),
  pointerUp: (t: Element, i: PointerInit) => pointer('pointerup', t, i),
  pointerCancel: (t: Element, i: PointerInit) => pointer('pointercancel', t, i),
  keyDown: rtlFireEvent.keyDown,
};

function transform() {
  return screen.getByTestId('graph-transform-group').getAttribute('transform') ?? '';
}

/** The translate part of the canvas transform, i.e. the current pan offset. */
function panOf(): [number, number] {
  const match = /^translate\(([-\d.]+) ([-\d.]+)\)/.exec(transform());
  if (!match) throw new Error(`unexpected transform: ${transform()}`);
  return [Number(match[1]), Number(match[2])];
}

describe('GraphView pointer, wheel and accessibility', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it('pans with the first pointer only and ignores a second pointer', async () => {
    await renderGraph();
    const svg = screen.getByTestId('graph-svg');
    const [startX, startY] = panOf();

    fireEvent.pointerDown(svg, { pointerId: 1, button: 0, clientX: 10, clientY: 10 });
    fireEvent.pointerMove(svg, { pointerId: 1, clientX: 30, clientY: 20 });
    expect(panOf()).toEqual([startX + 20, startY + 10]);

    // A second finger lands and moves: the canvas must not jump to it.
    fireEvent.pointerDown(svg, { pointerId: 2, button: 0, clientX: 400, clientY: 400 });
    fireEvent.pointerMove(svg, { pointerId: 2, clientX: 500, clientY: 500 });
    expect(panOf()).toEqual([startX + 20, startY + 10]);

    // Lifting the second finger does not end the first finger's drag.
    fireEvent.pointerUp(svg, { pointerId: 2, clientX: 500, clientY: 500 });
    expect(svg).toHaveClass('graph-canvas--panning');
    fireEvent.pointerMove(svg, { pointerId: 1, clientX: 40, clientY: 40 });
    expect(panOf()).toEqual([startX + 30, startY + 30]);

    // A cancel of another pointer is ignored too.
    fireEvent.pointerCancel(svg, { pointerId: 2 });
    expect(svg).toHaveClass('graph-canvas--panning');
    fireEvent.pointerMove(svg, { pointerId: 1, clientX: 50, clientY: 40 });
    expect(panOf()).toEqual([startX + 40, startY + 30]);

    // Releasing pointer 1 ends the drag cleanly.
    fireEvent.pointerUp(svg, { pointerId: 1, clientX: 50, clientY: 40 });
    expect(svg).not.toHaveClass('graph-canvas--panning');
    fireEvent.pointerMove(svg, { pointerId: 1, clientX: 90, clientY: 90 });
    expect(panOf()).toEqual([startX + 40, startY + 30]);
  });

  it('a pointercancel of the dragging pointer ends the drag', async () => {
    await renderGraph();
    const svg = screen.getByTestId('graph-svg');
    const [startX, startY] = panOf();
    fireEvent.pointerDown(svg, { pointerId: 7, button: 0, clientX: 0, clientY: 0 });
    fireEvent.pointerMove(svg, { pointerId: 7, clientX: 5, clientY: 5 });
    fireEvent.pointerCancel(svg, { pointerId: 7 });
    expect(svg).not.toHaveClass('graph-canvas--panning');
    fireEvent.pointerMove(svg, { pointerId: 7, clientX: 50, clientY: 50 });
    expect(panOf()).toEqual([startX + 5, startY + 5]);
  });

  it('drags a node with its own pointer while another pointer moves elsewhere', async () => {
    await renderGraph();
    const svg = screen.getByTestId('graph-svg');
    const node = screen.getByTestId('graph-node-n1');
    const circleX = () => Number(node.querySelector('circle')?.getAttribute('cx'));
    const before = circleX();

    fireEvent.pointerDown(node, { pointerId: 1, button: 0, clientX: 100, clientY: 100 });
    fireEvent.pointerMove(svg, { pointerId: 1, clientX: 120, clientY: 100 });
    const afterFirst = circleX();
    expect(afterFirst).not.toBe(before);

    fireEvent.pointerMove(svg, { pointerId: 2, clientX: 600, clientY: 100 });
    expect(circleX()).toBe(afterFirst);

    fireEvent.pointerUp(svg, { pointerId: 2 });
    fireEvent.pointerMove(svg, { pointerId: 1, clientX: 130, clientY: 100 });
    expect(circleX()).toBe(afterFirst + 10);
    fireEvent.pointerUp(svg, { pointerId: 1 });
  });

  it('zooms with a non-passive wheel listener that prevents scrolling', async () => {
    const addSpy = vi.spyOn(SVGSVGElement.prototype, 'addEventListener');
    const removeSpy = vi.spyOn(SVGSVGElement.prototype, 'removeEventListener');
    const { unmount } = await renderGraph();
    const svg = screen.getByTestId('graph-svg');

    const wheelAdd = addSpy.mock.calls.find(([type]) => type === 'wheel');
    expect(wheelAdd).toBeDefined();
    expect(wheelAdd?.[2]).toMatchObject({ passive: false });

    expect(svg.getAttribute('data-zoom')).toBe('100');
    const event = new WheelEvent('wheel', { deltaY: -100, cancelable: true, bubbles: true });
    act(() => {
      svg.dispatchEvent(event);
    });
    expect(event.defaultPrevented).toBe(true);
    expect(svg.getAttribute('data-zoom')).toBe('115');

    unmount();
    expect(removeSpy.mock.calls.some(([type, fn]) => type === 'wheel' && fn === wheelAdd?.[1])).toBe(
      true,
    );
  });

  it('renders visible node dots above the transparent hit-target layer so dense neighbors never steal direct dot taps', async () => {
    await renderGraph();
    const svg = screen.getByTestId('graph-svg');
    const hitLayer = svg.querySelector('.graph-nodes-hit-layer');
    const visualLayer = svg.querySelector('.graph-nodes-visual-layer');
    expect(hitLayer).not.toBeNull();
    expect(visualLayer).not.toBeNull();
    // Visual dots layer follows hit layer in SVG paint order (so dots sit above hit circles).
    expect(hitLayer!.compareDocumentPosition(visualLayer!) & Node.DOCUMENT_POSITION_FOLLOWING).toBe(
      Node.DOCUMENT_POSITION_FOLLOWING,
    );

    const dot2 = screen.getByTestId('graph-node-dot-n2');
    fireEvent.pointerDown(dot2, { pointerId: 3, button: 0, clientX: 320, clientY: 220 });
    fireEvent.pointerUp(svg, { pointerId: 3, clientX: 320, clientY: 220 });
    expect(screen.getByTestId('graph-node-n2')).toHaveAttribute('data-selected', 'true');

    // Focusing the role="button" node shows a visible focus ring in the visual layer.
    const node1 = screen.getByTestId('graph-node-n1');
    act(() => {
      node1.focus();
    });
    expect(screen.getByTestId('graph-node-focus-ring-n1')).toBeInTheDocument();
  });

  it('exposes the nodes to screen readers as named buttons inside a labelled group', async () => {
    await renderGraph();
    const svg = screen.getByTestId('graph-svg');
    expect(svg.getAttribute('role')).toBe('group');
    expect(svg.getAttribute('aria-label')).toBeTruthy();
    expect(screen.getByRole('group', { name: svg.getAttribute('aria-label')! })).toBe(svg);

    const first = screen.getByRole('button', { name: 'Zażółć gęślą jaźń' });
    const second = screen.getByRole('button', { name: 'Łąka — ąćęłńóśźż' });
    expect(first).toBe(screen.getByTestId('graph-node-n1'));

    fireEvent.keyDown(first, { key: 'Enter' });
    expect(first).toHaveAttribute('data-selected', 'true');
    fireEvent.keyDown(second, { key: ' ' });
    expect(second).toHaveAttribute('data-selected', 'true');
    expect(first).toHaveAttribute('data-selected', 'false');
  });
});
