import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type DrawingElementDto,
  type DrawingElementKind,
  type DrawingSceneDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { drawingFile } from '@/test/drawingFiles';
import { coverOf } from '@/views/m10a/ink/canvasView';
import { DrawingBoardModal } from './DrawingBoardModal';
import { resetOverlayStackForTests } from './overlayStack';
import { clearAllSessionDrafts, listDrawingDrafts } from './sessionDrafts';

/** A diamond and a picture had no case on the board: nothing told that the drawing has them. */

const FILE = 'Szkice/Łąka.excalidraw';
const PNG = 'data:image/png;base64,iVBORw0KGgo=';

const element = (
  id: string,
  kind: DrawingElementKind,
  more: Partial<DrawingElementDto> = {},
): DrawingElementDto => ({
  id,
  kind,
  x: 100,
  y: 200,
  width: 80,
  height: 40,
  strokeColor: '#1971c2',
  strokeWidth: 2,
  points: [],
  ...more,
});

let scene: DrawingSceneDto;
let saved: Array<{ elements: DrawingElementDto[] }>;

async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

async function open(
  elements: DrawingElementDto[],
  pictures?: Record<string, string>,
  more: Partial<DrawingSceneDto> = {},
) {
  scene = {
    ...drawingFile({ path: FILE, width: 800, height: 480, darkBacking: false, elements }),
    ...(pictures ? { pictures } : {}),
    ...more,
  };
  render(<Board />);
  act(() => useAppStore.getState().openDrawingBoard({ path: FILE }));
  await settle();
}

function Board() {
  return useAppStore((s) => s.drawingBoardOpen) ? <DrawingBoardModal /> : null;
}

type At = [clientX: number, clientY: number];
function pointer(type: string, [clientX, clientY]: At, pointerId = 1, on = 'drawing-svg-canvas') {
  const event = new MouseEvent(type, { bubbles: true, clientX, clientY });
  Object.defineProperty(event, 'pointerId', { value: pointerId });
  fireEvent(screen.getByTestId(on), event);
}

const shown = (id: string) =>
  screen.getByTestId('drawing-svg-canvas').querySelector(`[data-element-id="${id}"]`);

beforeEach(() => {
  clearAllSessionDrafts();
  resetOverlayStackForTests();
  saved = [];
  const client = new BrulionClient(createMockTransport({ language: 'pl' }));
  const call = client.call.bind(client) as (m: string, p: unknown) => Promise<unknown>;
  vi.spyOn(client, 'call').mockImplementation((async (method: string, params: unknown) => {
    if (method === 'drawing.read') return scene;
    if (method === 'drawing.save') {
      saved.push(params as (typeof saved)[number]);
      return { path: FILE, sizeBytes: 1, elementCount: 1, hash: 'nowy' };
    }
    return call(method, params);
  }) as typeof client.call);
  useAppStore.setState({ client, language: 'pl', ready: true, drawingBoardOpen: false });
});

afterEach(() => {
  cleanup();
  clearAllSessionDrafts();
  useAppStore.setState(useAppStore.getInitialState(), true);
  vi.restoreAllMocks();
});

describe('What the drawing board draws', () => {
  it('has something on it for every kind of element', async () => {
    const line = { points: [{ x: 100, y: 200 }, { x: 180, y: 240 }] };
    const elements: Record<DrawingElementKind, DrawingElementDto> = {
      freedraw: element('a', 'freedraw', line),
      rect: element('b', 'rect'),
      diamond: element('c', 'diamond'),
      ellipse: element('d', 'ellipse'),
      line: element('e', 'line', line),
      arrow: element('f', 'arrow', line),
      text: element('g', 'text', { text: 'Żółw' }),
      image: element('h', 'image', { fileId: 'f1' }),
    };
    await open(Object.values(elements), { f1: PNG });
    for (const { id, kind } of Object.values(elements)) expect(shown(id), kind).not.toBeNull();
  });

  it('draws a diamond as Excalidraw does, sharp or with round corners', async () => {
    await open([
      element('ostry', 'diamond', { fillColor: '#ffec99', strokeDash: 'dashed' }),
      element('okrągły', 'diamond', { roundness: 2, rotation: Math.PI / 2 }),
      element('kropka', 'diamond', { width: 0, height: 0, roundness: 2 }),
    ]);
    const sharp = shown('ostry')!;
    expect(sharp).toHaveAttribute('d', 'M 140.00 200.00 L 180.00 220.00 L 140.00 240.00 L 100.00 220.00 Z');
    expect(sharp).toHaveAttribute('fill', '#ffec99');
    expect(sharp).toHaveAttribute('stroke', '#1971c2');
    expect(sharp).toHaveAttribute('stroke-dasharray');
    const round = shown('okrągły')!;
    expect(round.getAttribute('d')).toMatch(/^M 135\.53 202\.24 Q 140 200 144\.47 202\.24 L .* Z$/);
    expect(round.getAttribute('transform')).toBe('rotate(90.0 140.0 220.0)');
    expect(shown('kropka')!.getAttribute('d')).not.toContain('NaN');
  });

  it('shows a picture in its box, mirrored when it is, and as faint as it is', async () => {
    await open(
      [
        element('zwykły', 'image', { fileId: 'f1', opacity: 40 }),
        element('lustro', 'image', { fileId: 'f1', flipX: true }),
      ],
      { f1: PNG },
    );
    const picture = shown('zwykły')!.querySelector('image')!;
    for (const [name, value] of Object.entries({
      href: PNG,
      x: '100',
      y: '200',
      width: '80',
      height: '40',
      preserveAspectRatio: 'none',
    })) {
      expect(picture).toHaveAttribute(name, value);
    }
    expect(picture).not.toHaveAttribute('transform');
    expect(shown('zwykły')).toHaveAttribute('opacity', '0.4');
    expect(shown('lustro')!.querySelector('image')).toHaveAttribute(
      'transform',
      'translate(140 220) scale(-1 1) translate(-140 -220)',
    );
  });

  it('says in its frame that a picture cannot be shown: one that is not there, one that is broken', async () => {
    await open(
      [
        element('brak', 'image', { fileId: 'nie ma' }),
        element('bez pliku', 'image'),
        element('zepsuty', 'image', { fileId: 'f1' }),
      ],
      { f1: PNG },
    );
    fireEvent.error(shown('zepsuty')!.querySelector('image')!);
    for (const id of ['brak', 'bez pliku', 'zepsuty']) {
      const frame = shown(id)!;
      expect(frame.querySelector('image')).toBeNull();
      expect(frame.querySelector('title')).toHaveTextContent('Nie można pokazać tego obrazu');
      expect(frame.querySelector('rect')).toHaveAttribute('width', '80');
      const lines = [...frame.querySelectorAll('tspan')].map((line) => line.textContent);
      expect(lines.join(' ')).toBe('Nie można pokazać tego obrazu');
    }
  });

  it('neither selects nor erases what is locked: the slide a drawing was made on', async () => {
    await open(
      [
        element('slajd', 'image', { fileId: 'f1', x: 0, y: 0, width: 800, height: 480, locked: true }),
        element('na nim', 'rect', { x: 100, y: 100 }),
      ],
      { f1: PNG },
    );
    const canvas = screen.getByTestId('drawing-svg-canvas');
    const drag = (...points: Array<[number, number]>) => {
      const types = ['pointerdown', ...points.slice(1).map(() => 'pointermove'), 'pointerup'];
      types.forEach((type, i) => {
        const [clientX, clientY] = points[Math.min(i, points.length - 1)]!;
        fireEvent(canvas, new MouseEvent(type, { bubbles: true, clientX, clientY }));
      });
    };
    fireEvent.click(screen.getByTestId('drawing-tool-select'));
    drag([600, 400], [600, 400]);
    expect(screen.queryByTestId('drawing-selection-bar')).toBeNull();
    drag([10, 10], [400, 300]);
    expect(screen.getByTestId('drawing-selection-count')).toHaveTextContent('1');
    fireEvent.click(screen.getByTestId('drawing-select-mode-lasso'));
    drag([10, 10], [790, 10], [790, 470], [10, 470]);
    expect(screen.getByTestId('drawing-selection-count')).toHaveTextContent('1');

    fireEvent.click(screen.getByTestId('drawing-tool-eraser'));
    fireEvent.click(shown('slajd')!);
    fireEvent.click(shown('na nim')!);
    expect(shown('slajd')).not.toBeNull();
    expect(shown('na nim')).toBeNull();
  });

  it('leaves what is locked in its place when the rest of its group is moved or deleted', async () => {
    const group = { groupId: 'g', groupIds: ['g'] };
    await open([
      element('kłódka', 'rect', { x: 300, y: 300, ...group, locked: true }),
      element('luzem', 'rect', { x: 100, y: 100, ...group }),
      element('też luzem', 'rect', { x: 100, y: 200, ...group }),
    ]);
    fireEvent.click(screen.getByTestId('drawing-tool-select'));
    pointer('pointerdown', [110, 110]);
    pointer('pointermove', [160, 130]);
    pointer('pointerup', [160, 130]);
    expect(screen.getByTestId('drawing-selection-count')).toHaveTextContent('2');
    expect(shown('kłódka')).toHaveAttribute('x', '300');
    expect(shown('luzem')).toHaveAttribute('x', '150');
    fireEvent.click(screen.getByTestId('drawing-delete-selection-btn'));
    expect([shown('kłódka'), shown('luzem'), shown('też luzem')].map(Boolean)).toEqual([
      true,
      false,
      false,
    ]);
  });

  it.each([
    ['a move', 'drawing-svg-canvas', [120, 110], [150, 130], { x: '130', y: '120', width: '80' }],
    ['a scaling', 'drawing-handle-e', [184, 120], [214, 120], { x: '100', y: '100', width: '110' }],
    ['a turn', 'drawing-handle-rotate', [140, 76], [190, 120], { transform: 'rotate(90.0 140.0 120.0)' }],
  ] as const)('ends %s as it stands when the system takes the pointer', async (_, on, from, to, is) => {
    await open([element('a', 'rect', { x: 100, y: 100 })]);
    fireEvent.click(screen.getByTestId('drawing-tool-select'));
    pointer('pointerdown', [110, 110]);
    pointer('pointerup', [110, 110]);
    pointer('pointerdown', [...from], 7, on);
    expect(screen.queryByTestId('drawing-selection-bar')).toBeNull();
    pointer('pointermove', [...to], 7);
    // A palm beside the pen ends nothing, and does not draw.
    pointer('pointerdown', [500, 400], 8);
    pointer('pointermove', [600, 400], 8);
    pointer('pointercancel', [600, 400], 8);
    expect(screen.queryByTestId('drawing-selection-bar')).toBeNull();

    pointer('pointercancel', [...to], 7);
    expect(screen.getByTestId('drawing-selection-bar')).toBeInTheDocument();
    for (const [name, value] of Object.entries(is)) expect(shown('a')).toHaveAttribute(name, value);
    // It is over: the pointer moves on alone, and the next one begins anew.
    pointer('pointermove', [700, 400], 7);
    for (const [name, value] of Object.entries(is)) expect(shown('a')).toHaveAttribute(name, value);
    fireEvent.click(screen.getByTestId('drawing-undo-btn'));
    expect(shown('a')).toHaveAttribute('x', '100');
    expect(shown('a')).not.toHaveAttribute('transform');
  });

  it('keeps the pictures while the drawing is put aside, and sends them back as they were', async () => {
    const image = element('obraz', 'image', { fileId: 'f1', flipY: true });
    await open([image, element('romb', 'diamond')], { f1: PNG });
    fireEvent.click(screen.getByTestId('drawing-tool-rect'));
    const canvas = screen.getByTestId('drawing-svg-canvas');
    for (const [type, at] of [['pointerdown', 30], ['pointermove', 90], ['pointerup', 90]] as const) {
      fireEvent(canvas, new MouseEvent(type, { bubbles: true, clientX: at, clientY: at }));
    }
    // Put aside by the palette, and the file is gone meanwhile.
    act(() => useAppStore.getState().setPaletteOpen(true));
    act(() => useAppStore.getState().setPaletteOpen(false));
    scene = { ...scene, pictures: undefined };
    act(() => useAppStore.getState().openDrawingBoard({ path: FILE }));
    await settle();
    expect(shown('obraz')!.querySelector('image')).toHaveAttribute('href', PNG);
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    await settle();
    expect(saved[0]!.elements.slice(0, 2)).toEqual([
      { ...image, opacity: 100 },
      { ...element('romb', 'diamond'), opacity: 100 },
    ]);
  });
});

describe('A drawing made on a slide', () => {
  it('keeps the slide when it is cleared, at the bottom, and in its own colours', async () => {
    const slide = { fileId: 'f1', x: 0, y: 0, width: 800, height: 480, locked: true };
    await open([
      element('slajd', 'image', slide),
      element('a', 'rect', { x: 100, y: 100 }),
      element('b', 'rect', { x: 300, y: 300 }),
    ], undefined, { onSlide: true });
    const ids = () =>
      [...screen.getByTestId('drawing-svg-canvas').querySelectorAll('[data-element-id]')].map((el) =>
        el.getAttribute('data-element-id'),
      );
    // As the picture in a note: a dark sheet has no slide.
    fireEvent.click(screen.getByTestId('drawing-dark-backing-toggle'));
    expect(shown('a')).toHaveAttribute('stroke', '#1971c2');
    fireEvent.click(screen.getByTestId('drawing-tool-select'));
    for (const order of ['back', 'backward']) {
      pointer('pointerdown', [310, 310]);
      pointer('pointerup', [310, 310]);
      fireEvent.click(screen.getByTestId(`drawing-order-${order}`));
      expect(ids(), order).toEqual(['slajd', 'b', 'a']);
    }
    fireEvent.click(screen.getByTestId('drawing-clear-btn'));
    expect(ids()).toEqual(['slajd']);
    expect(screen.getByTestId('drawing-clear-btn')).toBeDisabled();
  });
});

describe('A backdrop', () => {
  it('is a file of the notebook: an address is never asked for', async () => {
    vi.stubGlobal('__TAURI_INTERNALS__', { convertFileSrc: (path: string) => `asset://${path}` });
    const backdrop = () => screen.getByTestId('drawing-svg-canvas').querySelector('image');
    const show = async (backdropPath: string) => {
      await open([], undefined, { backdropPath });
      const href = backdrop()?.getAttribute('href');
      cleanup();
      act(() => useAppStore.getState().closeDrawingBoard());
      return href;
    };
    expect(await show('assets/mapa.png')).toContain('mapa.png');
    for (const address of ['https://example.org/a.png', '\u00a0 https://example.org/a.png', '//example.org/a.png', 'data:image/png;base64,AA']) {
      expect(await show(address), address).toBeUndefined();
    }
    vi.unstubAllGlobals();
  });
});

describe('A locked picture that is no slide', () => {
  it('is on a dark sheet as the drawing is', async () => {
    const photo = { fileId: 'f1', locked: true };
    await open([element('foto', 'image', photo), element('a', 'rect', { strokeColor: '#1e1e1e' })]);
    fireEvent.click(screen.getByTestId('drawing-dark-backing-toggle'));
    expect(shown('a')).toHaveAttribute('stroke', '#d3d3d3');
  });
});

describe('Text and lines', () => {
  it('has its text in its box, line under line', async () => {
    await open([element('t', 'text', { text: 'Żółw\nna łące', fontSize: 20 })]);
    const lines = [...shown('t')!.querySelectorAll('tspan')];
    expect(lines.map((line) => line.textContent)).toEqual(['Żółw', 'na łące']);
    expect(lines.map((line) => Number(line.getAttribute('y')))).toEqual([219.5, 244.5]);
  });

  it('goes through every bend of a line, and has the head of an arrow at its end', async () => {
    const points = [
      { x: 100, y: 200 },
      { x: 150, y: 100 },
      { x: 200, y: 100 },
    ];
    const closed = [...points, points[0]!];
    await open([
      element('l', 'line', { points: closed, fillColor: '#ffec99' }),
      element('s', 'arrow', { points }),
    ]);
    const line = shown('l')!.querySelector('polyline')!;
    expect(line).toHaveAttribute('points', '100,200 150,100 200,100 100,200');
    expect(line).toHaveAttribute('fill', '#ffec99');
    expect(shown('s')!.querySelector('polyline')).toHaveAttribute('fill', 'none');
    // (Level, as its last part.)
    expect(shown('s')!.querySelector('polygon')!.getAttribute('points')).toMatch(
      /^200\.0,100\.0 189\.6,106\.0 189\.6,94\.0$/,
    );
  });
});

describe('The ink of a file', () => {
  const colours = { strokeColor: '#1e1e1e', fillColor: '#ffffff' };

  it('is seen on a dark sheet as in the picture, and goes back as it was', async () => {
    await open([element('a', 'rect', colours), element('b', 'rect', { x: 300, y: 300 })]);
    expect(shown('a')).toHaveAttribute('stroke', '#1e1e1e');
    fireEvent.click(screen.getByTestId('drawing-dark-backing-toggle'));
    expect(shown('a')).toHaveAttribute('stroke', '#d3d3d3');
    expect(shown('a')).toHaveAttribute('fill', '#121212');
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    await settle();
    expect(saved[0]!.elements[0]).toMatchObject(colours);
  });

  it('has the outline of the file, moved with the stroke, until it is as thick no more', async () => {
    const points = [
      { x: 100, y: 200 },
      { x: 180, y: 240 },
    ];
    const svgPath = 'M100,200 Q180,240 100.5,-3.25 Z';
    await open([element('p', 'freedraw', { points, svgPath, strokeWidth: 0.5 })]);
    expect(shown('p')).toHaveAttribute('d', svgPath);
    fireEvent.click(screen.getByTestId('drawing-tool-select'));
    pointer('pointerdown', [110, 210]);
    pointer('pointermove', [120, 205]);
    pointer('pointerup', [120, 205]);
    expect(shown('p')).toHaveAttribute('d', 'M110,195 Q190,235 110.5,-8.25 Z');
    fireEvent.click(screen.getByTestId('drawing-width-8'));
    expect(shown('p')).toHaveAttribute('d', 'M 110.0 195.0 L 190.0 235.0');
    expect(Number(shown('p')!.getAttribute('stroke-width'))).toBeCloseTo(8, 1);
  });
});

describe('Where a stroke lands', () => {
  const PHONE = [21, 123, 370, 611] as const;
  const WIDE = [10, 20, 1600, 480] as const;

  function layOut(canvas: readonly [number, number, number, number]) {
    vi.spyOn(SVGElement.prototype, 'getBoundingClientRect').mockReturnValue(new DOMRect(...canvas));
  }
  const line = (id = 'el') => {
    const path = shown(id) ?? screen.getByTestId('drawing-svg-canvas').querySelector('line')!;
    return ['x1', 'y1', 'x2', 'y2'].map((name) => Number(path.getAttribute(name)));
  };
  const drawLine = (from: At, to: At) => {
    fireEvent.click(screen.getByTestId('drawing-tool-line'));
    pointer('pointerdown', from);
    pointer('pointermove', to);
    pointer('pointerup', to);
  };

  it.each([
    // The sheet is 800x480: at 412x915 its unit is 0.4625 px, and it is 222 px high.
    ['higher than the sheet', PHONE, [40, 260], [370, 660]],
    ['wider than the sheet', WIDE, [40, 60], [340, 360]],
  ] as const)('is under the pointer on a canvas %s', async (_, canvas, from, to) => {
    layOut(canvas);
    render(<Board />);
    act(() => useAppStore.getState().openDrawingBoard());
    await settle();
    drawLine([...from], [...to]);
    const [x1, y1, x2, y2] = line() as [number, number, number, number];
    const unit = Math.min(canvas[2] / 800, canvas[3] / 480);
    // As long, and as steep, as the way of the pointer.
    expect((x2 - x1) * unit).toBeCloseTo(to[0] - from[0], 0);
    expect((y2 - y1) * unit).toBeCloseTo(to[1] - from[1], 0);
    // From the middle of the canvas, which is the middle of the sheet.
    expect((x1 - 400) * unit).toBeCloseTo(from[0] - (canvas[0] + canvas[2] / 2), 0);
    expect((y1 - 240) * unit).toBeCloseTo(from[1] - (canvas[1] + canvas[3] / 2), 0);

    // The hand takes the sheet by the place it holds, and a stroke is under the pointer again.
    fireEvent.click(screen.getByTestId('drawing-tool-hand'));
    pointer('pointerdown', [100, 300]);
    pointer('pointermove', [160, 340]);
    pointer('pointerup', [160, 340]);
    fireEvent.click(screen.getByTestId('drawing-undo-btn'));
    drawLine([from[0] + 60, from[1] + 40], [to[0] + 60, to[1] + 40]);
    line().forEach((value, i) => expect(Math.abs(value - [x1, y1, x2, y2][i]!)).toBeLessThan(0.2));
  });

  it('is under the pointer when a selection is moved and scaled', async () => {
    layOut(PHONE);
    await open([element('a', 'rect', { x: 300, y: 200, width: 200, height: 80 })]);
    fireEvent.click(screen.getByTestId('drawing-tool-select'));
    // The middle of the canvas is on the shape.
    pointer('pointerdown', [206, 428]);
    pointer('pointermove', [206 + 37, 428 + 74]);
    pointer('pointerup', [206 + 37, 428 + 74]);
    expect(Number(shown('a')!.getAttribute('x'))).toBeCloseTo(380);
    expect(Number(shown('a')!.getAttribute('y'))).toBeCloseTo(360);
    const right = [300, 520] as At;
    pointer('pointerdown', right, 1, 'drawing-handle-e');
    pointer('pointermove', [right[0] + 37, right[1]]);
    pointer('pointerup', [right[0] + 37, right[1]]);
    expect(Number(shown('a')!.getAttribute('width'))).toBeCloseTo(280);
  });

  it('ends at the last move, also when React has drawn none of them yet', async () => {
    await open([element('a', 'rect', { x: 100, y: 100 }), element('b', 'rect', { x: 300, y: 300 })]);
    const canvas = screen.getByTestId('drawing-svg-canvas');
    /** Two moves and the release at once: a flick, or a slow computer. */
    const flick = (...[from, over, to]: [At, At, At]) => {
      pointer('pointerdown', from);
      act(() => {
        pointer('pointermove', over);
        pointer('pointermove', to);
        pointer('pointerup', to);
      });
    };
    fireEvent.click(screen.getByTestId('drawing-tool-freedraw'));
    flick([500, 50], [520, 60], [540, 90]);
    expect([...canvas.querySelectorAll('path[data-element-id]')].at(-1)).toHaveAttribute(
      'd',
      'M 500.0 50.0 L 520.0 60.0 L 540.0 90.0',
    );
    fireEvent.click(screen.getByTestId('drawing-tool-ellipse'));
    flick([600, 100], [610, 110], [700, 160]);
    expect(canvas.querySelector('ellipse')).toHaveAttribute('rx', '50');

    fireEvent.click(screen.getByTestId('drawing-tool-select'));
    const selected = () => screen.queryByTestId('drawing-selection-count')?.textContent;
    flick([10, 10], [20, 20], [450, 450]);
    expect(selected()).toBe('2');
    fireEvent.click(screen.getByTestId('drawing-select-mode-lasso'));
    flick([10, 10], [300, 10], [10, 300]);
    expect(selected()).toBe('1');
    // (On the shape that is selected.)
    flick([110, 110], [120, 120], [150, 160]);
    expect(shown('a')).toHaveAttribute('x', '140');
    fireEvent.click(screen.getByTestId('drawing-undo-btn'));
    expect(shown('a')).toHaveAttribute('x', '100');
  });

  it('shows all of a drawing at first when some of it is beside the sheet', async () => {
    const sheet = () => screen.getByTestId('drawing-svg-canvas').getAttribute('viewBox');
    await open([element('a', 'rect'), element('b', 'rect', { x: 700, y: 440, width: 100 })]);
    expect(sheet()).toBe('0 0 800 480');
    act(() => useAppStore.getState().closeDrawingBoard());
    cleanup();

    // Drawn on a phone, up to the edges of its canvas.
    await open([
      element('u góry', 'rect', { x: 10, y: -400 }),
      element('na dole', 'rect', { x: 700, y: 800 }),
    ]);
    const [x, y, w, h] = sheet()!.split(' ').map(Number) as [number, number, number, number];
    expect(x).toBeLessThanOrEqual(10);
    expect(y).toBeLessThanOrEqual(-400);
    expect(x + w).toBeGreaterThanOrEqual(780);
    expect(y + h).toBeGreaterThanOrEqual(840);
    // The sheet's colour and its lines go on as far as any canvas shows them (`coverOf`).
    const cover = coverOf({ x, y, width: w, height: h });
    const [backing] = screen.getByTestId('drawing-svg-canvas').querySelectorAll('rect');
    const covered = ['x', 'y', 'width', 'height'].map((n) => Number(backing!.getAttribute(n)));
    expect(covered).toEqual([cover.x, cover.y, cover.width, cover.height]);
    fireEvent.click(screen.getByTestId('drawing-paper-btn'));
    fireEvent.click(screen.getByTestId('drawing-paper-grid'));
    expect(document.querySelector('.ink-paper-layer > path')).toHaveAttribute(
      'd',
      expect.stringContaining(`M ${cover.x} ${cover.y} H ${cover.x + cover.width} `),
    );
    fireEvent.click(screen.getByTestId('drawing-paper-blank'));
    // It is a look alone: nothing is there to save.
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
  });
  it('moves a shape that was not selected yet with a flick', async () => {
    await open([element('a', 'rect', { x: 100, y: 100 }), element('b', 'rect', { x: 300, y: 300 })]);
    fireEvent.click(screen.getByTestId('drawing-tool-select'));
    act(() => {
      pointer('pointerdown', [310, 310]);
      pointer('pointermove', [340, 330]);
      pointer('pointerup', [340, 330]);
    });
    expect(shown('b')).toHaveAttribute('x', '330');
    expect(shown('a')).toHaveAttribute('x', '100');
  });

  it('fits a turned shape whole', async () => {
    await open([element('deska', 'rect', { x: 0, y: 230, width: 800, height: 20, rotation: Math.PI / 2 })]);
    fireEvent.click(screen.getByTestId('drawing-zoom-fit'));
    const sheet = screen.getByTestId('drawing-svg-canvas').getAttribute('viewBox')!;
    const [, y, , h] = sheet.split(' ').map(Number) as [number, number, number, number];
    // Upright it is from -160 to 640.
    expect(y).toBeLessThanOrEqual(-160);
    expect(y + h).toBeGreaterThanOrEqual(640);
  });
});

/** What takes the pointer away without `pointerup` or `pointercancel`. */
const LOST = {
  'the window loses the focus': () => fireEvent(window, new Event('blur')),
  'the canvas loses the pointer': () => pointer('lostpointercapture', [150, 130], 7),
};

describe.each(Object.entries(LOST))('A pointer that is lost: %s', (_, lose) => {
  const count = () => document.querySelector('.drawing-board__title-row .b-badge')!.textContent;
  const lost = () => act(() => void lose());

  it('leaves the stroke in the drawing, and the next finger draws', async () => {
    await open([element('a', 'rect', { x: 100, y: 100 })]);
    fireEvent.click(screen.getByTestId('drawing-tool-freedraw'));
    pointer('pointerdown', [10, 10], 7);
    pointer('pointermove', [60, 40], 7);
    lost();
    expect(count()).toBe('2 elem.');
    // A mouse that comes back without its button draws nothing.
    pointer('pointermove', [400, 400], 7);
    expect(screen.getByTestId('drawing-svg-canvas').innerHTML).not.toContain('400.0 400.0');
    pointer('pointerdown', [10, 60], 8);
    pointer('pointermove', [60, 90], 8);
    pointer('pointerup', [60, 90], 8);
    expect(count()).toBe('3 elem.');
  });

  it('leaves what was moved where it is, the hand empty, and the frame closed', async () => {
    await open([element('a', 'rect', { x: 100, y: 100 })]);
    fireEvent.click(screen.getByTestId('drawing-tool-select'));
    pointer('pointerdown', [110, 110], 7);
    pointer('pointermove', [150, 130], 7);
    lost();
    expect(screen.getByTestId('drawing-selection-bar')).toBeInTheDocument();
    pointer('pointermove', [400, 400], 7);
    expect(shown('a')).toHaveAttribute('x', '140');

    pointer('pointerdown', [10, 10], 7);
    pointer('pointermove', [30, 30], 7);
    lost();
    expect(document.querySelector('.ink-marquee')).toBeNull();

    fireEvent.click(screen.getByTestId('drawing-tool-hand'));
    pointer('pointerdown', [10, 10], 7);
    pointer('pointermove', [30, 10], 7);
    lost();
    expect(screen.getByTestId('drawing-ink-stage')).not.toHaveAttribute('data-panning');
    pointer('pointermove', [300, 300], 7);
    expect(screen.getByTestId('drawing-svg-canvas').getAttribute('viewBox')).toMatch(/^-20 0 /);
  });
});

describe('Another drawing opened under the pointer', () => {
  const show = async (path: string) => {
    act(() => useAppStore.getState().openDrawingBoard({ path }));
    await settle();
  };

  it('leaves the stroke with the drawing it was begun on', async () => {
    await open([element('a', 'rect', { x: 100, y: 100 })]);
    fireEvent.click(screen.getByTestId('drawing-tool-freedraw'));
    pointer('pointerdown', [10, 10], 7);
    pointer('pointermove', [60, 40], 7);
    await show('Szkice/Inny.excalidraw');
    expect(screen.getByTestId('drawing-svg-canvas').querySelector('path[data-element-id]')).toBeNull();
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
    const [left] = listDrawingDrafts(useAppStore.getState().vaultPath);
    expect(left).toMatchObject({ activeDrawingPath: FILE, historyIndex: 1 });
    expect(left!.history[1]!.map(({ kind }) => kind)).toEqual(['rect', 'freedraw']);
    // And the next finger draws here.
    pointer('pointerdown', [10, 60], 8);
    pointer('pointermove', [60, 90], 8);
    pointer('pointerup', [60, 90], 8);
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();
  });

  it('has its own selection to move, with the bar', async () => {
    await open([element('a', 'rect', { x: 100, y: 100 })]);
    fireEvent.click(screen.getByTestId('drawing-tool-select'));
    pointer('pointerdown', [110, 110], 7);
    pointer('pointermove', [150, 130], 7);
    await show('Szkice/Inny.excalidraw');
    pointer('pointermove', [300, 300], 7);
    expect(shown('a')).toHaveAttribute('x', '100');
    pointer('pointerdown', [110, 110], 8);
    pointer('pointerup', [110, 110], 8);
    expect(screen.getByTestId('drawing-selection-bar')).toBeInTheDocument();
  });
});
