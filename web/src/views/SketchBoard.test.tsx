import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { translate } from '@/i18n';
import { BrulionClient, createMockTransport, RpcCallError, type DrawingSceneDto } from '@/rpc';
import { draftSavesOnTheirWay } from '@/shell/draftFlush';
import { DrawingBoardModal } from '@/shell/DrawingBoardModal';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { clearAllSessionDrafts, listDrawingDrafts, unsavedDrafts } from '@/shell/sessionDrafts';
import { useAppStore } from '@/store/appStore';
import { DrawingBoard } from './DrawingBoard';

/** The sketch board of the Canvas view: what it saves, and what is left of a sketch that is not. */

const HOME = '/home/jan/Zeszyt żółty';
const OTHER = '/home/jan/Drugi';

let client: BrulionClient;
/** What `drawing.save` was sent. */
let sent: Array<Record<string, unknown>>;
let heldSave: Promise<void> | null;
let failure: RpcCallError | null;

async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

function drag(tool: string, from: [number, number], to: [number, number], on = 'drawing-svg') {
  fireEvent.click(screen.getByTestId(`drawing-tool-${tool}`));
  const canvas = screen.getByTestId(on);
  for (const [type, [clientX, clientY]] of [
    ['pointerdown', from],
    ['pointermove', to],
    ['pointerup', to],
  ] as const) {
    const event = new MouseEvent(type, { bubbles: true, clientX, clientY });
    Object.defineProperty(event, 'pointerType', { value: 'mouse' });
    Object.defineProperty(event, 'pressure', { value: 0.5 });
    fireEvent(canvas, event);
  }
}

async function click(testId: string) {
  fireEvent.click(screen.getByTestId(testId));
  await settle();
}

const count = () => screen.getByTestId('drawing-stroke-count').textContent;
const ids = () =>
  [...screen.getByTestId('drawing-svg').querySelectorAll('[data-stroke-id]')].map((el) =>
    el.getAttribute('data-stroke-id'),
  );
const name = () => screen.getByTestId<HTMLInputElement>('drawing-sketch-path-input').value;
const asked = () => unsavedDrafts().map(({ kind, vaultPath, file }) => [kind, vaultPath, file]);
/** The Canvas view, left for another one and opened again. */
function leave() {
  cleanup();
}

beforeEach(() => {
  clearAllSessionDrafts();
  resetOverlayStackForTests();
  sent = [];
  heldSave = null;
  failure = null;
  client = new BrulionClient(createMockTransport({ language: 'en' }));
  const call = client.call.bind(client) as (m: string, p: unknown) => Promise<unknown>;
  vi.spyOn(client, 'call').mockImplementation((async (method: string, params: unknown) => {
    if (method === 'drawing.save') {
      sent.push(params as Record<string, unknown>);
      if (failure) throw failure;
      const answer = await call(method, params);
      await heldSave;
      return answer;
    }
    return call(method, params);
  }) as typeof client.call);
  useAppStore.setState({
    client,
    language: 'en',
    ready: true,
    vaultPath: HOME,
    drawingBoardOpen: false,
    toasts: [],
  });
});

afterEach(() => {
  cleanup();
  clearAllSessionDrafts();
  useAppStore.setState(useAppStore.getInitialState(), true);
  vi.restoreAllMocks();
});

describe('what a sketch saves', () => {
  it('is as opaque as it was drawn: a pen, a shape, a highlighter, one made fainter', async () => {
    render(<DrawingBoard />);
    drag('freedraw', [10, 10], [60, 40]);
    drag('rect', [80, 10], [140, 60]);
    drag('highlighter', [10, 90], [140, 90]);
    fireEvent.click(screen.getByTestId('drawing-style-panel-toggle'));
    fireEvent.change(screen.getByTestId('drawing-opacity-slider'), { target: { value: '55' } });
    drag('line', [10, 120], [140, 150]);
    drag('text', [20, 200], [20, 200]);
    await click('drawing-sketch-save-btn');

    const elements = sent[0]!.elements as DrawingSceneDto['elements'];
    expect(elements.map(({ kind, opacity }) => [kind, opacity])).toEqual([
      ['freedraw', 100],
      ['rect', 100],
      ['freedraw', 40],
      ['line', 55],
      ['text', 55],
    ]);

    // On the drawing board, which reads the file, it is what it was: the size of the text, too.
    const drawn = (of: string, id: string) =>
      [...screen.getByTestId(of).querySelectorAll(`[${id}]`)].map((el) => [
        el.getAttribute('opacity'),
        el.getAttribute('font-size'),
      ]);
    const sketch = drawn('drawing-svg', 'data-stroke-id');
    expect(sketch).toEqual([
      ['1', null],
      ['1', null],
      ['0.4', null],
      ['0.55', null],
      ['0.55', '18'],
    ]);
    const path = sent[0]!.path as string;
    leave();
    render(<DrawingBoardModal />);
    act(() => useAppStore.getState().openDrawingBoard({ path }));
    await settle();
    expect(drawn('drawing-svg-canvas', 'data-element-id')).toEqual(sketch);
  });
});

describe('a sketch that is not saved', () => {
  it('is there as it was when the view is opened again, and goes on', () => {
    render(<DrawingBoard />);
    expect(asked()).toEqual([]);
    drag('freedraw', [10, 10], [60, 40]);
    drag('rect', [80, 10], [140, 60]);
    fireEvent.change(screen.getByTestId('drawing-sketch-path-input'), {
      target: { value: 'assets/Żółw na łące.svg' },
    });
    const was = screen.getByTestId('drawing-svg').innerHTML;
    leave();
    expect(asked()).toEqual([['sketch', HOME, null]]);

    render(<DrawingBoard />);
    expect(screen.getByTestId('drawing-svg').innerHTML).toBe(was);
    expect(name()).toBe('assets/Żółw na łące.svg');
    // Every stroke has an id of its own, also one drawn since: the eraser takes one alone.
    drag('ellipse', [10, 90], [60, 140]);
    expect(new Set(ids()).size).toBe(3);
    fireEvent.click(screen.getByText(translate('en', 'drawingUndo')));
    fireEvent.click(screen.getByText(translate('en', 'drawingUndo')));
    expect(count()).toBe('1 stroke');
  });

  it('is of its notebook alone, and on no other board', () => {
    render(<DrawingBoard />);
    drag('freedraw', [10, 10], [60, 40]);
    act(() => useAppStore.setState({ vaultPath: OTHER }));
    expect(ids()).toEqual([]);
    drag('rect', [80, 10], [140, 60]);
    drag('rect', [80, 90], [140, 140]);
    expect(asked()).toEqual([
      ['sketch', HOME, null],
      ['sketch', OTHER, null],
    ]);
    act(() => useAppStore.setState({ vaultPath: HOME }));
    expect(ids()).toHaveLength(1);
    // The drawing board offers its own drafts.
    expect(listDrawingDrafts(HOME)).toEqual([]);
  });

  it('is none once it is cleared or saved, and one again with the next stroke', async () => {
    render(<DrawingBoard />);
    drag('freedraw', [10, 10], [60, 40]);
    fireEvent.click(screen.getByText(translate('en', 'drawingClear')));
    expect(asked()).toEqual([]);

    drag('freedraw', [10, 10], [60, 40]);
    await click('drawing-sketch-save-btn');
    expect(asked()).toEqual([]);
    const path = sent[0]!.path as string;

    drag('rect', [80, 10], [140, 60]);
    expect(asked()).toEqual([['sketch', HOME, path]]);
    // Opened again, it goes on in its file.
    leave();
    render(<DrawingBoard />);
    await click('drawing-sketch-save-btn');
    expect(sent[1]).toMatchObject({ path, expectedHash: expect.any(String) });
    expect(sent[1]).not.toHaveProperty('onlyNew');
    expect(asked()).toEqual([]);
    leave();
    render(<DrawingBoard />);
    expect(ids()).toEqual([]);
  });

  it('whose save is on its way is done with the answer, wherever the user is by then', async () => {
    let arrive = () => {};
    heldSave = new Promise((resolve) => {
      arrive = resolve;
    });
    render(<DrawingBoard />);
    drag('freedraw', [10, 10], [60, 40]);
    fireEvent.click(screen.getByTestId('drawing-sketch-save-btn'));
    // Whoever quits waits for it.
    expect(draftSavesOnTheirWay()).toHaveLength(1);
    leave();
    render(<DrawingBoard />);
    // Not twice into the same file.
    fireEvent.click(screen.getByTestId('drawing-sketch-save-btn'));
    expect(sent).toHaveLength(1);
    drag('rect', [80, 10], [140, 60]);
    arrive();
    await settle();
    expect(draftSavesOnTheirWay()).toEqual([]);
    expect(asked()).toEqual([['sketch', HOME, sent[0]!.path]]);
    await click('drawing-sketch-save-btn');
    expect(sent[1]).toMatchObject({ path: sent[0]!.path, expectedHash: expect.any(String) });
    expect(asked()).toEqual([]);
  });

  it('stays unsaved when its save fails, and says why', async () => {
    failure = new RpcCallError('No space left on device', 'io_error');
    render(<DrawingBoard />);
    drag('freedraw', [10, 10], [60, 40]);
    await click('drawing-sketch-save-btn');
    expect(useAppStore.getState().toasts.at(-1)?.message).toContain('No space left on device');
    leave();
    expect(asked()).toEqual([['sketch', HOME, null]]);
  });
});

describe('the bar over a selection', () => {
  it('is not there while the selection is moved, and is there again after it', () => {
    render(<DrawingBoard />);
    drag('rect', [80, 10], [140, 60]);
    fireEvent.click(screen.getByTestId('drawing-tool-select'));
    const canvas = screen.getByTestId('drawing-svg');
    const at = { bubbles: true, clientX: 100, clientY: 30 };
    fireEvent(canvas, new MouseEvent('pointerdown', at));
    expect(screen.queryByTestId('drawing-selection-bar')).toBeNull();
    fireEvent(canvas, new MouseEvent('pointerup', at));
    expect(screen.getByTestId('drawing-selection-bar')).toBeInTheDocument();
  });

  it('is there again, and the shape where it stands, when the system takes the pointer', () => {
    render(<DrawingBoard />);
    drag('rect', [80, 10], [140, 60]);
    fireEvent.click(screen.getByTestId('drawing-tool-select'));
    const canvas = screen.getByTestId('drawing-svg');
    const pointer = (type: string, clientX: number, pointerId: number) => {
      const event = new MouseEvent(type, { bubbles: true, clientX, clientY: 30 });
      Object.defineProperty(event, 'pointerId', { value: pointerId });
      fireEvent(canvas, event);
    };
    const x = () => canvas.querySelector('rect[data-stroke-id]')?.getAttribute('x');
    pointer('pointerdown', 100, 3);
    pointer('pointermove', 125, 3);
    // (A palm beside it.)
    pointer('pointerdown', 400, 4);
    pointer('pointercancel', 400, 4);
    expect(screen.queryByTestId('drawing-selection-bar')).toBeNull();
    pointer('pointercancel', 125, 3);
    expect(screen.getByTestId('drawing-selection-bar')).toBeInTheDocument();
    pointer('pointermove', 300, 3);
    expect(x()).toBe('105');
    fireEvent.click(screen.getByText(translate('en', 'drawingUndo')));
    expect(x()).toBe('80');
  });
});

describe('where a stroke of a sketch lands', () => {
  it('is under the pointer as it begins, zoomed and moved', () => {
    const canvas = { x: 16, y: 262, width: 380, height: 443 };
    vi.spyOn(SVGElement.prototype, 'getBoundingClientRect').mockReturnValue(
      new DOMRect(canvas.x, canvas.y, canvas.width, canvas.height),
    );
    render(<DrawingBoard />);
    const svg = () => screen.getByTestId('drawing-svg');
    /** Where the last line is in the window, as the SVG shows it: whole and centred. */
    const seen = () => {
      const line = [...svg().querySelectorAll('line')].at(-1)!;
      const [x1, y1, x2, y2] = ['x1', 'y1', 'x2', 'y2'].map((n) => Number(line.getAttribute(n)));
      const box = svg().getAttribute('viewBox')?.split(' ').map(Number);
      if (!box) return [x1! + canvas.x, y1! + canvas.y, x2! + canvas.x, y2! + canvas.y];
      const [x, y, w, h] = box as [number, number, number, number];
      const unit = Math.min(canvas.width / w, canvas.height / h);
      const left = canvas.x + (canvas.width - w * unit) / 2;
      const top = canvas.y + (canvas.height - h * unit) / 2;
      return [x1!, x2!, y1!, y2!].flatMap((v, i) => (i < 2 ? [left + (v - x) * unit] : [])).concat(
        [y1!, y2!].map((v) => top + (v - y) * unit),
      );
    };
    const lands = () => {
      drag('line', [40, 300], [360, 680]);
      return seen().map(Math.round).sort((a, b) => a - b);
    };
    expect(lands()).toEqual([40, 300, 360, 680]);
    fireEvent.click(screen.getByTestId('drawing-zoom-in'));
    expect(lands()).toEqual([40, 300, 360, 680]);
    // What the hand holds goes with it.
    drag('hand', [100, 400], [180, 370]);
    expect(seen().map(Math.round).sort((a, b) => a - b)).toEqual([120, 270, 440, 650]);
    expect(lands()).toEqual([40, 300, 360, 680]);
  });
  it('ends at the last move, also when React has drawn none of them yet', () => {
    render(<DrawingBoard />);
    const canvas = screen.getByTestId('drawing-svg');
    /** Two moves and the release at once: a flick, or a slow computer. */
    const flick = (...points: Array<[number, number]>) => {
      const send = (type: string, [clientX, clientY]: [number, number]) =>
        fireEvent(canvas, new MouseEvent(type, { bubbles: true, clientX, clientY }));
      send('pointerdown', points[0]!);
      act(() => {
        for (const point of points.slice(1)) send('pointermove', point);
        send('pointerup', points.at(-1)!);
      });
    };
    const choose = (id: string) => fireEvent.click(screen.getByTestId(id));
    choose('drawing-tool-freedraw');
    flick([300, 10], [320, 20], [340, 50]);
    expect(canvas.querySelector('path[data-stroke-id]')).toHaveAttribute(
      'd',
      'M 300.0 10.0 L 320.0 20.0 L 340.0 50.0',
    );
    choose('drawing-tool-rect');
    flick([80, 10], [90, 20], [140, 60]);
    const shape = canvas.querySelector('rect[data-stroke-id]')!;
    expect(shape).toHaveAttribute('width', '60');

    choose('drawing-tool-select');
    const selected = () => screen.queryByTestId('drawing-selection-count')?.textContent;
    flick([10, 5], [20, 6], [200, 100]);
    expect(selected()).toBe('1');
    choose('drawing-select-mode-lasso');
    flick([10, 5], [390, 5], [10, 200]);
    expect(selected()).toBe('2');
    flick([100, 30], [105, 35], [130, 50]);
    expect(shape).toHaveAttribute('x', '110');
  });
});
