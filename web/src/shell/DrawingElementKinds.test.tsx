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
import { DrawingBoardModal } from './DrawingBoardModal';
import { resetOverlayStackForTests } from './overlayStack';
import { clearAllSessionDrafts } from './sessionDrafts';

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

async function open(elements: DrawingElementDto[], pictures?: Record<string, string>) {
  scene = {
    ...drawingFile({ path: FILE, width: 800, height: 480, darkBacking: false, elements }),
    ...(pictures ? { pictures } : {}),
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
