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

beforeEach(async () => {
  clearAllSessionDrafts();
  resetOverlayStackForTests();
  sent = [];
  heldSave = null;
  failure = null;
  client = new BrulionClient(createMockTransport({ language: 'en' }));
  await client.call('vault.open', { path: HOME });
  const call = client.call.bind(client) as (m: string, p: unknown) => Promise<unknown>;
  vi.spyOn(client, 'call').mockImplementation((async (method: string, params: unknown) => {
    if (method === 'drawing.save') {
      sent.push(params as Record<string, unknown>);
      if (failure) {
        const why = failure;
        await heldSave;
        throw why;
      }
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
    // (A dark sheet shows a highlighter stronger than it is: `sheetInk.ts`.)
    useAppStore.setState({ dark: false });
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

  it('names its notebook and stays unsaved when another notebook opens while saving', async () => {
    let arrive = () => {};
    heldSave = new Promise((resolve) => {
      arrive = resolve;
    });
    failure = new RpcCallError(
      'The notebook this note is in is not open: nothing was written',
      'other_vault',
    );
    render(<DrawingBoard />);
    drag('freedraw', [10, 10], [60, 40]);
    fireEvent.click(screen.getByTestId('drawing-sketch-save-btn'));
    expect(sent[0]).toMatchObject({ vaultPath: HOME });

    act(() => useAppStore.setState({ vaultPath: OTHER }));
    arrive();
    await settle();

    expect(useAppStore.getState().toasts.map((toast) => [toast.tone, toast.message])).toEqual([
      [
        'danger',
        'Could not save the drawing: The notebook it belongs to is not open, so nothing was written.',
      ],
    ]);
    expect(asked()).toEqual([['sketch', HOME, null]]);
  });
});

describe('a sketch after "Clear"', () => {
  const clear = () => fireEvent.click(screen.getByText('Clear'));
  const save = () => click('drawing-sketch-save-btn');
  /** Holds the answer of the next save back. */
  const hold = () => {
    let answer = () => {};
    heldSave = new Promise((resolve) => {
      answer = resolve;
    });
    return async () => {
      answer();
      heldSave = null;
      await settle();
    };
  };
  const isNew = (of: Record<string, unknown> | undefined, than: unknown) => {
    expect(of).toMatchObject({ onlyNew: true });
    expect(of).not.toHaveProperty('expectedHash');
    expect(of!.path).not.toBe(than);
  };

  it('is another one: it does not go over the file of the one before', async () => {
    render(<DrawingBoard />);
    drag('rect', [80, 10], [140, 60]);
    const first = name();
    await save();
    // (Saved again it goes into its own file.)
    drag('rect', [80, 90], [140, 120]);
    await save();
    expect(sent[1]).toMatchObject({ path: first, expectedHash: expect.any(String) });
    clear();
    drag('ellipse', [80, 10], [140, 60]);
    expect(name()).not.toBe(first);
    await save();
    isNew(sent[2], first);
    drag('line', [10, 120], [140, 150]);
    await save();
    expect(sent[3]).toMatchObject({ path: sent[2]!.path, expectedHash: expect.any(String) });
  });

  it('is the one before again after "Undo", with its file', async () => {
    render(<DrawingBoard />);
    drag('rect', [80, 10], [140, 60]);
    await save();
    clear();
    fireEvent.click(screen.getByText('Undo'));
    expect(asked()).toEqual([]);
    drag('line', [10, 120], [140, 150]);
    await save();
    expect(sent[1]).toMatchObject({ path: sent[0]!.path, expectedHash: expect.any(String) });
  });

  it('keeps its own file and name through "Undo" and "Redo", with the ones before and after', async () => {
    const step = (label: string) => fireEvent.click(label === 'Redo' ? screen.getByLabelText(label) : screen.getByText(label));
    const typed = (value: string) =>
      fireEvent.change(screen.getByTestId('drawing-sketch-path-input'), { target: { value } });
    render(<DrawingBoard />);
    drag('rect', [80, 10], [140, 60]);
    typed('assets/Łąka.svg');
    await save();
    clear();
    typed('assets/Żółw.svg');
    drag('ellipse', [80, 10], [140, 60]);
    expect(name()).toBe('assets/Żółw.svg');
    await save();
    isNew(sent[1], 'assets/Łąka.svg');
    // The first stroke drawn again is of the same sketch.
    step('Undo');
    drag('line', [10, 120], [140, 150]);
    await save();
    expect(sent[2]).toMatchObject({ path: 'assets/Żółw.svg', expectedHash: expect.any(String) });
    // The first sketch goes into its own file, and is not unsaved as it is.
    step('Undo');
    step('Undo');
    expect([name(), asked()]).toEqual(['assets/Łąka.svg', []]);
    fireEvent.click(screen.getByTestId('drawing-tool-select'));
    drag('select', [100, 30], [110, 30]);
    await save();
    expect(sent[3]).toMatchObject({ path: 'assets/Łąka.svg', expectedHash: expect.any(String) });
  });

  it('has the paper it was drawn on again', async () => {
    render(<DrawingBoard />);
    drag('rect', [80, 10], [140, 60]);
    await save();
    clear();
    fireEvent.click(screen.getByTestId('drawing-paper-btn'));
    fireEvent.click(screen.getByTestId('drawing-paper-grid'));
    drag('line', [10, 20], [140, 50]);
    await save();
    fireEvent.click(screen.getByText('Undo'));
    fireEvent.click(screen.getByText('Undo'));
    expect(asked()).toEqual([]);
    drag('line', [10, 20], [140, 50]);
    await save();
    expect(sent.map(({ path, paperPattern }) => [path === sent[0]!.path, paperPattern])).toEqual([
      [true, 'blank'],
      [false, 'grid'],
      [true, 'blank'],
    ]);
  });

  it('knows its file when the one before was dropped from a long history', async () => {
    render(<DrawingBoard />);
    drag('rect', [80, 10], [140, 60]);
    await save();
    clear();
    for (let i = 0; i < 105; i += 1) drag('line', [10, i], [140, i]);
    await save();
    isNew(sent[1], sent[0]!.path);
    drag('line', [10, 200], [140, 200]);
    await save();
    expect(sent[2]).toMatchObject({ path: sent[1]!.path, expectedHash: expect.any(String) });
  });

  it.each(['open', 'left', 'left and opened again'])(
    'is another one also when the save of the one before ends later, the view %s',
    async (view) => {
      render(<DrawingBoard />);
      drag('rect', [80, 10], [140, 60]);
      const answer = hold();
      await save();
      clear();
      drag('line', [10, 20], [140, 50]);
      if (view !== 'open') leave();
      if (view === 'left and opened again') render(<DrawingBoard />);
      await answer();
      if (view === 'left') render(<DrawingBoard />);
      expect(asked()).toHaveLength(1);
      await save();
      isNew(sent[1], sent[0]!.path);
      expect(asked()).toEqual([]);
      // And the one before has the file it was saved to.
      fireEvent.click(screen.getByText('Undo'));
      fireEvent.click(screen.getByText('Undo'));
      expect([name(), asked()]).toEqual([sent[0]!.path, []]);
    },
  );

  it('is another one when it is begun as the view is left', async () => {
    render(<DrawingBoard />);
    drag('rect', [80, 10], [140, 60]);
    await save();
    clear();
    const canvas = screen.getByTestId('drawing-svg');
    fireEvent.click(screen.getByTestId('drawing-tool-line'));
    for (const [type, clientX] of [['pointerdown', 10], ['pointermove', 90]] as const) {
      fireEvent(canvas, new MouseEvent(type, { bubbles: true, clientX, clientY: 20 }));
    }
    leave();
    render(<DrawingBoard />);
    expect(count()).toBe('1 stroke');
    await save();
    isNew(sent[1], sent[0]!.path);
  });

  it('is another one when the view is left under the stroke that makes the history too long', async () => {
    render(<DrawingBoard />);
    drag('rect', [80, 10], [140, 60]);
    await save();
    clear();
    for (let i = 0; i < 99; i += 1) drag('line', [10, 10 + i], [140, 10 + i]);
    const canvas = screen.getByTestId('drawing-svg');
    for (const [type, clientX] of [['pointerdown', 10], ['pointermove', 90]] as const) {
      fireEvent(canvas, new MouseEvent(type, { bubbles: true, clientX, clientY: 300 }));
    }
    leave();
    render(<DrawingBoard />);
    expect(count()).toBe('100 strokes');
    await save();
    isNew(sent[1], sent[0]!.path);
  });

  it('leaves the one before the name it was given while its save was on its way', async () => {
    render(<DrawingBoard />);
    drag('rect', [80, 10], [140, 60]);
    const answer = hold();
    await save();
    fireEvent.change(screen.getByTestId('drawing-sketch-path-input'), {
      target: { value: 'assets/Łąka.svg' },
    });
    clear();
    await answer();
    fireEvent.click(screen.getByText('Undo'));
    expect(name()).toBe('assets/Łąka.svg');
  });

  it('lets the one before make a file when its own is not known any more', async () => {
    render(<DrawingBoard />);
    drag('rect', [80, 10], [140, 60]);
    await save();
    drag('line', [10, 20], [140, 50]);
    const answer = hold();
    failure = new RpcCallError('gone', 'drawing_base_unknown');
    await save();
    clear();
    await answer();
    failure = null;
    fireEvent.click(screen.getByText('Undo'));
    await save();
    expect(sent[2]).toMatchObject({ onlyNew: true });
    expect(sent[2]).not.toHaveProperty('expectedHash');
  });

  it('has its own file though the save of the one before failed', async () => {
    render(<DrawingBoard />);
    drag('rect', [80, 10], [140, 60]);
    failure = new RpcCallError('The disk is full', 'io_error');
    await save();
    clear();
    failure = null;
    drag('line', [10, 20], [140, 50]);
    await save();
    expect(asked()).toEqual([]);
    drag('line', [10, 60], [140, 90]);
    await save();
    expect(sent[2]).toMatchObject({ path: sent[1]!.path, expectedHash: expect.any(String) });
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
  const canvas = { x: 16, y: 262, width: 380, height: 443 };
  const svg = () => screen.getByTestId('drawing-svg');
  /** Where the last line is in the window, as the SVG shows it, and how long it is there. */
  const seen = () => {
    const line = [...svg().querySelectorAll('line')].at(-1)!;
    const [x1, y1, x2, y2] = ['x1', 'y1', 'x2', 'y2'].map((n) => Number(line.getAttribute(n))) as [
      number,
      number,
      number,
      number,
    ];
    // Nothing else is between the sketch and the window: its size does not depend on the canvas's.
    expect(svg()).not.toHaveAttribute('viewBox');
    const shown = /^scale\((.+)\) translate\((.+) (.+)\)$/.exec(
      line.parentElement!.getAttribute('transform')!,
    )!;
    const [unit, dx, dy] = shown.slice(1).map(Number) as [number, number, number];
    const at = (x: number, y: number) => [
      Math.round(canvas.x + (x + dx) * unit),
      Math.round(canvas.y + (y + dy) * unit),
    ];
    return { from: at(x1, y1), to: at(x2, y2), length: Math.hypot(x2 - x1, y2 - y1) * unit };
  };
  const line = (from: [number, number], to: [number, number]) => {
    drag('line', from, to);
    expect(seen()).toMatchObject({ from, to });
  };

  beforeEach(() => {
    vi.spyOn(SVGElement.prototype, 'getBoundingClientRect').mockReturnValue(
      new DOMRect(canvas.x, canvas.y, canvas.width, canvas.height),
    );
    render(<DrawingBoard />);
  });

  it('is under the pointer as it begins, moved and zoomed', () => {
    line([40, 300], [360, 680]);
    drag('hand', [100, 400], [110, 400]);
    line([40, 300], [360, 680]);
    for (let i = 0; i < 3; i += 1) fireEvent.click(screen.getByTestId('drawing-zoom-in'));
    line([40, 300], [360, 680]);
    drag('hand', [100, 400], [180, 370]);
    line([40, 300], [360, 680]);
    for (let i = 0; i < 9; i += 1) fireEvent.click(screen.getByTestId('drawing-zoom-out'));
    line([40, 300], [360, 680]);
  });

  it('stays as large as it is with the first touch of the hand, and what is held goes along', () => {
    line([100, 362], [200, 362]);
    drag('hand', [100, 362], [110, 362]);
    expect(seen()).toEqual({ from: [110, 362], to: [210, 362], length: 100 });
    drag('hand', [150, 362], [90, 300]);
    expect(seen()).toEqual({ from: [50, 300], to: [150, 300], length: 100 });
  });

  it('is larger with every "zoom in", from the first on, and smaller with "zoom out"', () => {
    line([100, 362], [200, 362]);
    const lengths = ['in', 'in', 'out', 'out', 'out'].map((way) => {
      fireEvent.click(screen.getByTestId(`drawing-zoom-${way}`));
      return Math.round(seen().length);
    });
    expect(lengths).toEqual([125, 156, 125, 100, 80]);
  });

  it('is on lined paper as far as the canvas goes', () => {
    drag('hand', [100, 400], [180, 370]);
    fireEvent.click(screen.getByTestId('drawing-paper-btn'));
    fireEvent.click(screen.getByTestId('drawing-paper-ruled'));
    expect(document.querySelector('.ink-paper-layer > path')).toHaveAttribute(
      'd',
      'M -80 30 H 9920 V 10030 H -80 Z',
    );
  });
});

describe('a gesture on a sketch', () => {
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
  it('moves a shape that was not selected yet with a flick', () => {
    render(<DrawingBoard />);
    drag('rect', [80, 10], [140, 60]);
    fireEvent.click(screen.getByTestId('drawing-tool-select'));
    act(() => {
      for (const [type, x] of [['pointerdown', 100], ['pointermove', 125], ['pointerup', 125]] as const) {
        const event = new MouseEvent(type, { bubbles: true, clientX: x, clientY: 30 });
        fireEvent(screen.getByTestId('drawing-svg'), event);
      }
    });
    expect(screen.getByTestId('drawing-svg').querySelector('rect[data-stroke-id]')).toHaveAttribute(
      'x',
      '105',
    );
  });

  it.each(['the window loses the focus', 'the app is locked', 'the canvas loses the pointer'])(
    'ends as it stands when %s, and the next finger draws',
    (how) => {
      render(<DrawingBoard />);
      const canvas = screen.getByTestId('drawing-svg');
      const pointer = (type: string, clientX: number, clientY: number, pointerId: number) => {
        const event = new MouseEvent(type, { bubbles: true, clientX, clientY });
        Object.defineProperty(event, 'pointerId', { value: pointerId });
        fireEvent(canvas, event);
      };
      const lose = () => {
        if (how === 'the window loses the focus') fireEvent(window, new Event('blur'));
        else if (how === 'the canvas loses the pointer') pointer('lostpointercapture', 0, 0, 7);
        else {
          for (const locked of [true, false]) {
            act(() =>
              useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, locked } })),
            );
          }
        }
      };
      fireEvent.click(screen.getByTestId('drawing-tool-rect'));
      pointer('pointerdown', 80, 10, 7);
      pointer('pointermove', 140, 60, 7);
      lose();
      expect(count()).toBe('1 stroke');
      expect(asked()).toEqual([['sketch', HOME, null]]);
      pointer('pointermove', 300, 300, 7);
      const shape = canvas.querySelector('rect[data-stroke-id]')!;
      expect(shape).toHaveAttribute('width', '60');

      fireEvent.click(screen.getByTestId('drawing-tool-select'));
      pointer('pointerdown', 100, 30, 8);
      pointer('pointermove', 120, 30, 8);
      lose();
      if (how === 'the canvas loses the pointer') pointer('lostpointercapture', 0, 0, 8);
      expect(screen.getByTestId('drawing-selection-bar')).toBeInTheDocument();
      pointer('pointermove', 300, 300, 8);
      expect(shape).toHaveAttribute('x', '100');

      fireEvent.click(screen.getByTestId('drawing-tool-hand'));
      pointer('pointerdown', 10, 10, 7);
      pointer('pointermove', 30, 10, 7);
      lose();
      expect(canvas.closest('.ink-stage')).not.toHaveAttribute('data-panning');
      fireEvent.click(screen.getByTestId('drawing-tool-line'));
      pointer('pointerdown', 10, 90, 9);
      pointer('pointermove', 60, 90, 9);
      pointer('pointerup', 60, 90, 9);
      expect(count()).toBe('2 strokes');
    },
  );
});
