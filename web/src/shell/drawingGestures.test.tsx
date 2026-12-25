import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type DrawingElementDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { drawingFile } from '@/test/drawingFiles';
import { DrawingBoard } from '@/views/DrawingBoard';
import { DrawingBoardModal } from './DrawingBoardModal';
import { resetOverlayStackForTests } from './overlayStack';
import {
  clearAllSessionDrafts,
  listDrawingDrafts,
  unsavedDrafts,
} from './sessionDrafts';

/** A pointer at the drawing board and at the sketch of the Canvas view: how a gesture ends. */

const FILE = 'Szkice/Żółw.excalidraw';
const HOME = '/home/jan/Zeszyt żółty';

const rect = (id: string, x: number, more: Partial<DrawingElementDto> = {}): DrawingElementDto => ({
  id,
  kind: 'rect',
  x,
  y: 100,
  width: 80,
  height: 40,
  strokeColor: '#111111',
  strokeWidth: 2,
  points: [],
  ...more,
});

type Board = 'drawing board' | 'sketch';
const BOARDS: Board[] = ['drawing board', 'sketch'];
const CANVAS = { 'drawing board': 'drawing-svg-canvas', sketch: 'drawing-svg' };

let board: Board;
/** `drawing.read` answers once this is settled. */
let reading: Promise<void> | null;
let inFile: DrawingElementDto[];
let sheet: { width: number; height: number };
let saved: Array<{ elements: DrawingElementDto[] }>;

async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

function OpenBoard() {
  return useAppStore((s) => s.drawingBoardOpen) ? <DrawingBoardModal /> : null;
}

async function open(which: Board, elements: DrawingElementDto[] = []) {
  board = which;
  if (which === 'sketch') {
    render(<DrawingBoard />);
    await settle();
    return;
  }
  inFile = elements;
  render(<OpenBoard />);
  act(() => useAppStore.getState().openDrawingBoard({ path: FILE }));
  await settle();
}

const canvas = () => screen.getByTestId(CANVAS[board]);
interface Pointer {
  id?: number;
  type?: 'mouse' | 'pen' | 'touch';
  button?: number;
  /** When it is, in ms. */
  at?: number;
  /** How wide what touches is, in px, if the device says it. */
  wide?: number;
}
function pointer(
  event: string,
  [clientX, clientY]: [number, number],
  { id = 1, type = 'mouse', button = 0, at = 0, wide }: Pointer = {},
  on: EventTarget = canvas(),
) {
  const made = new MouseEvent(event, { bubbles: true, clientX, clientY, button });
  Object.defineProperty(made, 'pointerId', { value: id });
  Object.defineProperty(made, 'pointerType', { value: type });
  if (wide) Object.defineProperty(made, 'width', { value: wide });
  // (React takes the clock's time for a 0.)
  Object.defineProperty(made, 'timeStamp', { value: 1000 + at });
  fireEvent(on as Element, made);
}
function drag(from: [number, number], to: [number, number], who: Pointer = {}) {
  pointer('pointerdown', from, who);
  pointer('pointermove', to, who);
  pointer('pointerup', to, who);
}
const PALM: Pointer = { id: 5, type: 'touch' };
const PEN: Pointer = { id: 9, type: 'pen' };

const tool = (name: string) => fireEvent.click(screen.getByTestId(`drawing-tool-${name}`));
const drawn = () => [...canvas().querySelectorAll('[data-element-id], [data-stroke-id]')];
/** The numbers of the first stroke, without its id, which has some of its own. */
const whereDrawn = () => ['d', 'cx', 'cy'].map((name) => drawn()[0]!.getAttribute(name)).join(' ');
const undo = () =>
  board === 'sketch'
    ? screen.getByText<HTMLElement>('Undo').closest('button')!
    : screen.getByTestId<HTMLButtonElement>('drawing-undo-btn');
const redo = () =>
  board === 'sketch'
    ? screen.getByLabelText<HTMLButtonElement>('Redo')
    : screen.getByTestId<HTMLButtonElement>('drawing-redo-btn');
/** What part of the drawing is seen. */
const place = () =>
  board === 'sketch'
    ? canvas().querySelector('g')!.getAttribute('transform')
    : canvas().getAttribute('viewBox');

beforeEach(() => {
  clearAllSessionDrafts();
  resetOverlayStackForTests();
  reading = null;
  inFile = [];
  sheet = { width: 800, height: 480 };
  saved = [];
  const client = new BrulionClient(createMockTransport({ language: 'en' }));
  const call = client.call.bind(client) as (m: string, p: unknown) => Promise<unknown>;
  vi.spyOn(client, 'call').mockImplementation((async (method: string, params: unknown) => {
    if (method === 'drawing.read') {
      await reading;
      return drawingFile({ path: FILE, ...sheet, darkBacking: false, elements: inFile });
    }
    if (method === 'drawing.save') {
      saved.push(params as (typeof saved)[number]);
      return { path: FILE, sizeBytes: 1, elementCount: 1, hash: 'nowy' };
    }
    return call(method, params);
  }) as typeof client.call);
  useAppStore.setState({
    client,
    language: 'en',
    ready: true,
    vaultPath: HOME,
    drawingBoardOpen: false,
  });
});

afterEach(() => {
  cleanup();
  clearAllSessionDrafts();
  useAppStore.setState(useAppStore.getInitialState(), true);
  vi.restoreAllMocks();
});

describe.each(BOARDS)('A gesture on the %s', (which) => {
  it('of the hand ends with the eraser chosen too, and the next stroke is drawn', async () => {
    await open(which);
    tool('eraser');
    drag([10, 10], [30, 10], { button: 1 });
    const before = place();
    pointer('pointermove', [300, 300]);
    expect(place()).toBe(before);
    expect(canvas().closest('.ink-stage')).not.toHaveAttribute('data-panning');
    tool('freedraw');
    drag([10, 10], [60, 40]);
    expect(drawn()).toHaveLength(1);
  });

  it('is of the pen, though the palm was down before it', async () => {
    await open(which);
    tool('rect');
    pointer('pointerdown', [400, 400], PALM);
    pointer('pointermove', [430, 430], PALM);
    drag([10, 10], [60, 40], PEN);
    pointer('pointercancel', [400, 400], PALM);
    expect(drawn().map((el) => el.getAttribute('width'))).toEqual(['50']);
    // A second finger is no pen, and a pen gives way to nobody.
    pointer('pointerdown', [200, 200], PEN);
    drag([300, 300], [350, 350], PALM);
    drag([300, 300], [350, 350], { id: 6, type: 'pen' });
    pointer('pointermove', [230, 230], PEN);
    pointer('pointerup', [230, 230], PEN);
    expect(drawn().map((el) => el.getAttribute('width'))).toEqual(['50', '30']);
  });

  it('gives back what a palm moved, when the pen comes', async () => {
    await open(which);
    tool('rect');
    drag([100, 100], [180, 140]);
    tool('select');
    pointer('pointerdown', [110, 110], PALM);
    pointer('pointermove', [160, 110], PALM);
    drag([110, 110], [120, 110], PEN);
    expect(drawn()[0]).toHaveAttribute('x', '110');
    fireEvent.click(undo());
    expect(drawn()[0]).toHaveAttribute('x', '100');
    // Also when the pen is at something else.
    pointer('pointerdown', [110, 110], PALM);
    pointer('pointermove', [160, 110], PALM);
    drag([400, 300], [410, 310], PEN);
    expect(drawn()[0]).toHaveAttribute('x', '100');
  });

  it.each(['pen', 'touch'] as const)('is of the %s that comes while a thumb rests, and trembles', async (type) => {
    await open(which);
    const thumb: Pointer = { id: 5, type: 'touch' };
    const finger: Pointer = { id: 6, type };
    const beside = (gesture: () => void) => {
      pointer('pointerdown', [700, 400], thumb);
      pointer('pointermove', [705, 405], thumb);
      gesture();
      pointer('pointermove', [702, 401], thumb);
      pointer('pointerup', [702, 401], thumb);
    };
    tool('rect');
    beside(() => drag([10, 10], [60, 40], finger));
    tool('freedraw');
    beside(() => drag([10, 90], [60, 120], finger));
    expect(drawn().map((el) => el.getAttribute('width') ?? el.getAttribute('d'))).toEqual([
      '50',
      'M 10.0 90.0 L 60.0 120.0',
    ]);
    tool('select');
    beside(() => drag([20, 20], [30, 20], finger));
    expect(drawn()[0]).toHaveAttribute('x', '20');
    tool('hand');
    const before = place();
    beside(() => drag([10, 10], [30, 10], finger));
    expect(place()).not.toBe(before);
  });

  const FINGER: Pointer = { id: 6, type: 'touch' };

  it('goes on after the palm of the same hand tapped, which leaves nothing', async () => {
    await open(which);
    tool('rect');
    pointer('pointerdown', [10, 10], FINGER);
    pointer('pointermove', [13, 10], FINGER);
    pointer('pointerdown', [400, 400], PALM);
    pointer('pointerup', [400, 400], PALM);
    pointer('pointermove', [60, 40], FINGER);
    pointer('pointerup', [60, 40], FINGER);
    expect(drawn().map((el) => [el.getAttribute('x'), el.getAttribute('width')])).toEqual([['10', '50']]);
    fireEvent.click(undo());
    expect(undo()).toBeDisabled();
  });

  it.each(['pointerup', 'pointercancel', 'first', 'first, cancelled'])(
    'of a finger that lifts a dot leaves it, whatever the palm of that hand does (%s)',
    async (palm) => {
      await open(which);
      tool('freedraw');
      pointer('pointerdown', [10, 10], { ...FINGER, wide: 20 });
      pointer('pointermove', [13, 10], FINGER);
      pointer('pointerdown', [400, 400], { ...PALM, wide: 90 });
      if (palm.startsWith('first')) pointer(palm === 'first' ? 'pointerup' : 'pointercancel', [400, 400], PALM);
      pointer('pointerup', [13, 10], FINGER);
      // The palm slides, too, once the finger is up.
      pointer('pointermove', [440, 440], PALM);
      if (!palm.startsWith('first')) pointer(palm, [440, 440], PALM);
      expect(drawn()).toHaveLength(1);
      expect(whereDrawn()).not.toMatch(/4[04]0/);
    },
  );

  it('goes on after the palm tapped, though a thumb holds the phone, too', async () => {
    await open(which);
    tool('rect');
    pointer('pointerdown', [700, 400], { id: 7, type: 'touch' });
    pointer('pointerdown', [10, 10], { ...FINGER, at: 1000 });
    pointer('pointerdown', [400, 400], { ...PALM, at: 1100 });
    pointer('pointerup', [400, 400], PALM);
    pointer('pointermove', [60, 40], FINGER);
    pointer('pointerup', [60, 40], FINGER);
    expect(drawn().map((el) => [el.getAttribute('x'), el.getAttribute('width')])).toEqual([['10', '50']]);
  });

  it('is of a finger that comes right after its palm, also once the palm is up', async () => {
    await open(which);
    tool('freedraw');
    const fingerAfterPalm = (palm: number | undefined, finger: number | undefined) => {
      pointer('pointerdown', [400, 400], { ...PALM, wide: palm });
      pointer('pointerdown', [10, 90], { ...FINGER, at: 100, wide: finger });
    };
    const last = () => drawn().at(-1)!.getAttribute('d');
    fingerAfterPalm(undefined, undefined);
    pointer('pointerup', [400, 400], PALM);
    pointer('pointermove', [60, 120], FINGER);
    pointer('pointerup', [60, 120], FINGER);
    expect(last()).toBe('M 10.0 90.0 L 60.0 120.0');
    // By their sizes: the palm leaves nothing, and the finger its dot.
    const before = drawn().length;
    fingerAfterPalm(90, 20);
    pointer('pointerup', [400, 400], PALM);
    pointer('pointermove', [60, 120], FINGER);
    pointer('pointerup', [60, 120], FINGER);
    expect(drawn()).toHaveLength(before + 1);
    expect(last()).toBe('M 10.0 90.0 L 60.0 120.0');
    fingerAfterPalm(90, 20);
    pointer('pointerup', [10, 90], FINGER);
    pointer('pointerup', [400, 400], PALM);
    expect(drawn()).toHaveLength(before + 2);
    expect(last()).toMatch(/^M 10\.0 90\.0/);
  });

  it.each([
    ['first', 100],
    ['second', 100],
  ])('is of the finger, though the palm, which is larger, comes %s and slides before it', async (order, at) => {
    await open(which);
    tool('freedraw');
    const finger: Pointer = { ...FINGER, wide: 20 };
    const palm: Pointer = { ...PALM, wide: 90 };
    const both = (palmAt: number, fingerAt: number) => {
      const downs = [
        () => pointer('pointerdown', [400, 400], { ...palm, at: palmAt }),
        () => pointer('pointerdown', [10, 90], { ...finger, at: fingerAt }),
      ];
      (order === 'first' ? downs : downs.reverse()).forEach((down) => down());
      pointer('pointermove', [430, 400], palm);
    };
    const times = (): [number, number] => (order === 'first' ? [0, 100] : [at, 0]);
    both(...times());
    pointer('pointermove', [60, 120], finger);
    pointer('pointerup', [60, 120], finger);
    pointer('pointerup', [430, 400], palm);
    expect(drawn().map((el) => el.getAttribute('d'))).toEqual(['M 10.0 90.0 L 60.0 120.0']);
    // And when the palm is up before the finger goes on.
    both(...times());
    pointer('pointerup', [430, 400], palm);
    pointer('pointermove', [60, 120], finger);
    pointer('pointerup', [60, 120], finger);
    expect(drawn()).toHaveLength(2);
    expect(drawn()[1]).toHaveAttribute('d', 'M 10.0 90.0 L 60.0 120.0');
  });

  it('of a finger that taps leaves its dot after the palm slid and lifted', async () => {
    await open(which);
    tool('freedraw');
    pointer('pointerdown', [10, 90], { ...FINGER, wide: 20 });
    pointer('pointerdown', [400, 400], { ...PALM, wide: 90, at: 100 });
    pointer('pointermove', [430, 400], PALM);
    pointer('pointerup', [430, 400], PALM);
    pointer('pointerup', [10, 90], FINGER);
    expect(drawn()).toHaveLength(1);
    expect(drawn()[0]!.getAttribute('d')).toMatch(/^M 10\.0 90\.0/);
  });

  it.each([
    [14, 24, 1000],
    [14, 24, 100],
    [30, 48, 1000],
    [90, 90, 1000],
    [30, 90, 1000],
  ])('is of a touch that has drawn, though the other is smaller (%i, %i px, %i ms)', async (thumb, finger, at) => {
    await open(which);
    tool('freedraw');
    pointer('pointerdown', [400, 400], { ...PALM, wide: thumb });
    const drawing: Pointer = { ...FINGER, wide: finger, at };
    pointer('pointerdown', [10, 90], drawing);
    pointer('pointermove', [60, 120], drawing);
    // The thumb rolls, and a third touch lands.
    pointer('pointermove', [409, 400], PALM);
    pointer('pointerdown', [600, 300], { id: 8, type: 'touch', wide: 30, at: at + 400 });
    pointer('pointermove', [90, 150], drawing);
    pointer('pointerup', [90, 150], drawing);
    expect(drawn().map((el) => el.getAttribute('d'))).toEqual(['M 10.0 90.0 L 60.0 120.0 L 90.0 150.0']);
  });

  it('is of a large touch that was there long before a small one', async () => {
    await open(which);
    tool('freedraw');
    pointer('pointerdown', [10, 90], { ...FINGER, wide: 90 });
    pointer('pointerdown', [400, 400], { ...PALM, wide: 20, at: 1000 });
    pointer('pointermove', [60, 120], FINGER);
    pointer('pointerup', [60, 120], FINGER);
    pointer('pointercancel', [400, 400], PALM);
    expect(drawn().map((el) => el.getAttribute('d'))).toEqual(['M 10.0 90.0 L 60.0 120.0']);
  });

  it.each([
    [50, 20, 'palm'],
    [49, 20, 'finger'],
    [75, 50, 'finger'],
    [76, 50, 'palm'],
  ])('beside another touch of the hand: %i px are, next to %i, a %s', async (wide, other, what) => {
    await open(which);
    tool('freedraw');
    pointer('pointerdown', [10, 90], { ...FINGER, wide: other });
    drag([400, 400], [450, 400], { ...PALM, wide, at: 100 });
    pointer('pointerup', [10, 90], FINGER);
    expect(drawn()).toHaveLength(1);
    expect(drawn()[0]!.getAttribute('d')!.startsWith('M 10.0')).toBe(what === 'palm');
  });

  it('goes on after a palm that slid and was taken back', async () => {
    await open(which);
    tool('freedraw');
    pointer('pointerdown', [10, 90], FINGER);
    pointer('pointerdown', [400, 400], PALM);
    pointer('pointermove', [430, 400], PALM);
    pointer('pointercancel', [430, 400], PALM);
    pointer('pointermove', [60, 120], FINGER);
    pointer('pointerup', [60, 120], FINGER);
    expect(drawn().map((el) => el.getAttribute('d'))).toEqual(['M 10.0 90.0 L 60.0 120.0']);
  });

  it('of a finger that taps leaves its dot after the palm slid and was taken back', async () => {
    await open(which);
    tool('freedraw');
    pointer('pointerdown', [10, 10], FINGER);
    pointer('pointerdown', [400, 400], PALM);
    pointer('pointermove', [410, 400], PALM);
    pointer('pointercancel', [410, 400], PALM);
    pointer('pointerup', [10, 10], FINGER);
    expect(drawn()).toHaveLength(1);
    expect(whereDrawn()).not.toMatch(/4[01]0/);
  });

  it('of a finger beside a thumb that has long been there leaves its dot, and the thumb nothing', async () => {
    await open(which);
    tool('freedraw');
    pointer('pointerdown', [400, 400], PALM);
    pointer('pointerdown', [10, 10], { ...FINGER, at: 300 });
    pointer('pointerup', [10, 10], FINGER);
    pointer('pointermove', [440, 440], PALM);
    pointer('pointerup', [440, 440], PALM);
    expect(drawn()).toHaveLength(1);
    expect(whereDrawn()).not.toMatch(/4[04]0/);
    // The thumb that lets go first takes nothing from the finger either.
    pointer('pointerdown', [400, 400], PALM);
    pointer('pointerdown', [10, 90], { ...FINGER, at: 300 });
    pointer('pointerup', [400, 400], PALM);
    pointer('pointermove', [60, 120], FINGER);
    pointer('pointerup', [60, 120], FINGER);
    expect(drawn()).toHaveLength(2);
    expect(drawn()[1]).toHaveAttribute('d', 'M 10.0 90.0 L 60.0 120.0');
  });

  it('that begins late moves what is on the board by then', async () => {
    await open(which);
    tool('rect');
    drag([100, 100], [180, 140]);
    drag([300, 100], [380, 140]);
    tool('select');
    pointer('pointerdown', [310, 110], FINGER);
    pointer('pointerdown', [500, 400], PALM);
    pointer('pointercancel', [500, 400], PALM);
    fireEvent.click(undo());
    fireEvent.click(undo());
    pointer('pointermove', [340, 110], FINGER);
    pointer('pointerup', [340, 110], FINGER);
    expect(drawn()).toHaveLength(0);
  });

  it('is of the first finger once that one has drawn', async () => {
    await open(which);
    tool('rect');
    pointer('pointerdown', [100, 100], PALM);
    pointer('pointermove', [140, 130], PALM);
    drag([300, 300], [380, 380], { id: 6, type: 'touch' });
    // (Also back where it began: it does not rest any more.)
    pointer('pointermove', [100, 100], PALM);
    drag([300, 300], [380, 380], { id: 6, type: 'touch' });
    pointer('pointermove', [150, 130], PALM);
    pointer('pointerup', [150, 130], PALM);
    expect(drawn().map((el) => el.getAttribute('width'))).toEqual(['50']);
  });

  it('is of the finger that was first, though a palm comes down before it goes anywhere', async () => {
    await open(which);
    const finger: Pointer = { id: 6, type: 'touch' };
    const both = (last: Pointer) => {
      pointer('pointerdown', [10, 10], finger);
      pointer('pointerdown', [400, 400], PALM);
      pointer('pointermove', [401, 400], PALM);
      pointer('pointermove', [30, 30], finger);
      pointer('pointermove', [430, 430], PALM);
      pointer('pointermove', [60, 40], finger);
      pointer('pointerup', [60, 40], last === finger ? PALM : finger);
      pointer('pointerup', [60, 40], last);
    };
    tool('rect');
    both(PALM);
    tool('freedraw');
    both(finger);
    expect(drawn().map((el) => el.getAttribute('width') ?? el.getAttribute('d'))).toEqual([
      '50',
      'M 10.0 10.0 L 30.0 30.0 L 60.0 40.0',
    ]);
  });

  it.each(['is taken back by the system', 'has two places', 'has two places and is lifted'])(
    'is of the finger that was first, though the palm after it %s',
    async (how) => {
      await open(which);
      const finger: Pointer = { id: 6, type: 'touch' };
      tool('rect');
      pointer('pointerdown', [10, 10], finger);
      pointer('pointerdown', [400, 400], PALM);
      if (how === 'is taken back by the system') pointer('pointercancel', [400, 400], PALM);
      else pointer('pointerdown', [450, 400], { id: 7, type: 'touch' });
      if (how === 'has two places and is lifted') pointer('pointerup', [400, 400], PALM);
      pointer('pointermove', [30, 30], finger);
      pointer('pointermove', [60, 40], finger);
      pointer('pointerup', [60, 40], finger);
      pointer('pointermove', [480, 440], { id: 7, type: 'touch' });
      pointer('pointerup', [480, 440], { id: 7, type: 'touch' });
      expect(drawn().map((el) => el.getAttribute('width'))).toEqual(['50']);
    },
  );

  it('that selects with a tap presses no button of the bar that comes up under it', async () => {
    await open(which);
    tool('rect');
    drag([100, 100], [180, 140]);
    tool('select');
    const button = (name: string) => screen.getByTestId(`drawing-${name}`);
    const tap = () => {
      pointer('pointerdown', [110, 110], PALM);
      pointer('pointerup', [110, 110], PALM);
    };
    for (const name of ['delete-selection-btn', 'duplicate-btn']) {
      tap();
      fireEvent.click(button(name), { detail: 1 });
      expect(drawn(), name).toHaveLength(1);
    }
    // A press that begins on the bar counts at once, and so does a key.
    tap();
    fireEvent.pointerDown(button('duplicate-btn'));
    fireEvent.click(button('duplicate-btn'), { detail: 1 });
    expect(drawn()).toHaveLength(2);
    tap();
    fireEvent.click(button('duplicate-btn'), { detail: 0 });
    expect(drawn()).toHaveLength(3);
    // And a click without a press (a screen reader's) once the tap is over.
    tap();
    await act(() => new Promise((resolve) => setTimeout(resolve, 520)));
    fireEvent.click(button('delete-selection-btn'), { detail: 1 });
    expect(drawn()).toHaveLength(2);
  });

  it('that selects brings the bar over the zoom, where it may have its place', async () => {
    await open(which);
    tool('rect');
    drag([100, 100], [180, 140]);
    tool('select');
    // (A pen brings its badge.)
    drag([110, 110], [110, 110], PEN);
    const bar = screen.getByTestId('drawing-selection-bar');
    // (All on one level: the later one lies over the others.)
    for (const under of ['.ink-dock', '.ink-zoom', '.ink-status']) {
      const other = document.querySelector(under)!;
      expect(other.compareDocumentPosition(bar), under).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    }
  });

  it('that selects with a tap presses no button after a press on the bar that came to nothing', async () => {
    await open(which);
    tool('rect');
    drag([100, 100], [180, 140]);
    tool('select');
    const tap = () => {
      pointer('pointerdown', [110, 110], PALM);
      pointer('pointerup', [110, 110], PALM);
    };
    tap();
    // (There is nothing to group: the press has no click.)
    expect(screen.getByTestId('drawing-group-btn')).toBeDisabled();
    pointer('pointerdown', [0, 0], PALM, screen.getByTestId('drawing-group-btn'));
    tool('select');
    tap();
    fireEvent.click(screen.getByTestId('drawing-delete-selection-btn'), { detail: 1 });
    expect(drawn()).toHaveLength(1);
  });

  it('with a slider begins at the opacity of what is selected', async () => {
    await open(which);
    tool('rect');
    drag([100, 100], [180, 140]);
    tool('select');
    drag([110, 110], [110, 110]);
    if (which === 'sketch') fireEvent.click(screen.getByTestId('drawing-style-panel-toggle'));
    const slider = () => screen.getByTestId<HTMLInputElement>('drawing-opacity-slider');
    const to = (value: string) => fireEvent.change(slider(), { target: { value } });
    to('5');
    // With nothing selected it is the next stroke's own.
    drag([400, 400], [401, 401]);
    to('100');
    drag([110, 110], [110, 110]);
    expect(slider().value).toBe('5');
    to('100');
    expect(drawn()[0]).toHaveAttribute('opacity', '1');
    expect(slider().value).toBe('100');
  });

  it.each([1, 30])('gives back what a palm did over %i px, when the system takes it back', async (far) => {
    await open(which);
    tool('rect');
    drag([100, 100], [180, 140]);
    const palm = () => {
      pointer('pointerdown', [110, 110], PALM);
      pointer('pointermove', [110 + far, 110], PALM);
      pointer('pointercancel', [110 + far, 110], PALM);
      pointer('lostpointercapture', [110 + far, 110], PALM);
    };
    tool('freedraw');
    palm();
    drag([10, 10], [60, 40], PEN);
    tool('select');
    palm();
    const shapes = drawn();
    expect(shapes).toHaveLength(2);
    expect(shapes[0]).toHaveAttribute('x', '100');
    expect(shapes[1]).toHaveAttribute('d', 'M 10.0 10.0 L 60.0 40.0');
    // A pen or a mouse that is taken away leaves what it drew.
    tool('rect');
    pointer('pointerdown', [300, 300], PEN);
    pointer('pointermove', [350, 350], PEN);
    pointer('pointercancel', [350, 350], PEN);
    expect(drawn()).toHaveLength(3);
  });

  it('leaves a dot where a pen taps', async () => {
    await open(which);
    pointer('pointerdown', [50, 50], PEN);
    pointer('pointermove', [51, 50], PEN);
    pointer('pointerup', [51, 50], PEN);
    pointer('pointerdown', [70, 50], PEN);
    pointer('pointerup', [70, 50], PEN);
    expect(drawn()).toHaveLength(2);
  });

  it('with a slider is one step, and each key and each new hold another', async () => {
    await open(which);
    tool('rect');
    drag([100, 100], [180, 140]);
    tool('select');
    drag([110, 110], [110, 110]);
    if (which === 'sketch') fireEvent.click(screen.getByTestId('drawing-style-panel-toggle'));
    const slider = screen.getByTestId('drawing-opacity-slider');
    const to = (...values: number[]) =>
      values.forEach((value) => fireEvent.change(slider, { target: { value: String(value) } }));
    const hold = (...values: number[]) => {
      fireEvent.pointerDown(slider);
      to(...values);
      fireEvent.pointerUp(slider);
    };
    const shown = () => drawn()[0]!.getAttribute('opacity');
    hold(95, 90, 80, 50);
    hold(45, 40);
    to(35);
    to(30);
    expect(shown()).toBe('0.3');
    for (const step of ['0.35', '0.4', '0.5', '1']) {
      fireEvent.click(undo());
      expect(shown()).toBe(step);
    }
    // The step before is not taken for the slider's own, when a palm kept the first change out.
    fireEvent.pointerDown(slider);
    pointer('pointerdown', [400, 400], PALM);
    to(90);
    expect(shown()).toBe('1');
    pointer('pointercancel', [400, 400], PALM);
    if (screen.queryByTestId('drawing-selection-bar') === null) drag([110, 110], [110, 110]);
    to(80, 70);
    fireEvent.pointerUp(slider);
    expect(shown()).toBe('0.7');
    fireEvent.click(undo());
    expect(shown()).toBe('1');
  });

  it('leaves nothing of a press that the system took back', async () => {
    await open(which);
    for (const name of ['rect', 'line', 'freedraw']) {
      tool(name);
      pointer('pointerdown', [400, 400], PALM);
      pointer('pointercancel', [400, 400], PALM);
    }
    expect(drawn()).toHaveLength(0);
    // A click draws a shape of its own size.
    tool('rect');
    pointer('pointerdown', [40, 40]);
    pointer('pointerup', [40, 40]);
    expect(drawn()).toHaveLength(1);
  });

  it('that moves nothing is no step to undo, and keeps what can be done again', async () => {
    await open(which);
    tool('rect');
    drag([100, 100], [180, 140]);
    drag([300, 300], [350, 350]);
    fireEvent.click(undo());
    tool('select');
    pointer('pointerdown', [110, 110]);
    // (A finger that rests sends moves to where it is.)
    pointer('pointermove', [110, 110]);
    pointer('pointerup', [110, 110]);
    expect(redo()).toBeEnabled();
    fireEvent.click(redo());
    expect(drawn()).toHaveLength(2);
  });

  it('holds what it moves: nothing is undone under it', async () => {
    await open(which);
    tool('rect');
    drag([100, 100], [180, 140]);
    drag([300, 300], [350, 350]);
    tool('select');
    pointer('pointerdown', [110, 110]);
    pointer('pointermove', [120, 110]);
    fireEvent.click(undo());
    fireEvent.click(screen.getByText('Clear'));
    fireEvent.keyDown(canvas(), { key: 'z', ctrlKey: true });
    pointer('pointermove', [130, 110]);
    pointer('pointerup', [130, 110]);
    expect(drawn().map((el) => el.getAttribute('x'))).toEqual(['120', '300']);
    expect(screen.getByTestId('drawing-selection-bar')).toBeInTheDocument();
    for (const left of [2, 1, 0]) {
      fireEvent.click(undo());
      expect(drawn()).toHaveLength(left);
    }
  });

  it('stays in the draft when the board goes away under it', async () => {
    await open(which);
    tool('freedraw');
    pointer('pointerdown', [10, 10]);
    pointer('pointermove', [60, 40]);
    cleanup();
    expect(unsavedDrafts()).toHaveLength(1);
    await open(which);
    expect(drawn()).toHaveLength(1);
    // A move, with the step before it.
    tool('select');
    pointer('pointerdown', [30, 25]);
    pointer('pointermove', [40, 25]);
    cleanup();
    await open(which);
    expect(drawn()[0]).toHaveAttribute('d', 'M 20.0 10.0 L 70.0 40.0');
    fireEvent.click(undo());
    expect(drawn()[0]).toHaveAttribute('d', 'M 10.0 10.0 L 60.0 40.0');
    // A press alone is nothing to keep.
    fireEvent.click(undo());
    tool('freedraw');
    pointer('pointerdown', [10, 10]);
    cleanup();
    expect(unsavedDrafts()).toHaveLength(0);
  });
});

describe.each(BOARDS)('A pointer at the %s that the canvas could not capture', (which) => {
  it('is lifted wherever that is', async () => {
    await open(which);
    tool('rect');
    pointer('pointerdown', [100, 100]);
    pointer('pointermove', [180, 140]);
    pointer('pointerup', [180, 0], {}, document.body);
    fireEvent.click(undo());
    expect(drawn()).toHaveLength(0);
  });

  it('begins anew when nobody heard that it was lifted', async () => {
    await open(which);
    tool('rect');
    drag([100, 100], [180, 140]);
    tool('select');
    pointer('pointerdown', [110, 110]);
    pointer('pointermove', [150, 110]);
    tool('rect');
    drag([300, 300], [350, 350]);
    const places = drawn().map((el) => [el.getAttribute('x'), el.getAttribute('width')]);
    expect(places).toEqual([['100', '80'], ['300', '50']]);
  });
});

describe.each(BOARDS)('A shape on the %s that is where it was', (which) => {
  it('is nothing unsaved when the board goes away under the pointer', async () => {
    await open(which, [rect('a', 100)]);
    if (which === 'sketch') {
      tool('rect');
      drag([100, 100], [180, 140]);
      fireEvent.click(screen.getByTestId('drawing-sketch-save-btn'));
      await settle();
    }
    tool('select');
    pointer('pointerdown', [110, 110]);
    pointer('pointermove', [150, 110]);
    pointer('pointermove', [110, 110]);
    cleanup();
    expect(unsavedDrafts()).toHaveLength(0);
  });
});

describe('A gesture on the drawing board', () => {
  it('goes on when a key would take another tool', async () => {
    await open('drawing board');
    pointer('pointerdown', [10, 10]);
    pointer('pointermove', [60, 40]);
    fireEvent.keyDown(screen.getByTestId('drawing-ink-stage'), { key: 'v' });
    pointer('pointermove', [90, 90]);
    pointer('pointerup', [90, 90]);
    expect(drawn().map((el) => el.getAttribute('d'))).toEqual(['M 10.0 10.0 L 60.0 40.0 L 90.0 90.0']);
  });

  it('holds what it moves: no key deletes it, or lets go of it', async () => {
    await open('drawing board', [rect('a', 100)]);
    tool('select');
    pointer('pointerdown', [110, 110]);
    pointer('pointermove', [150, 110]);
    fireEvent.keyDown(screen.getByTestId('drawing-ink-stage'), { key: 'Delete' });
    pointer('pointerup', [150, 110]);
    expect(drawn()[0]).toHaveAttribute('x', '140');
    expect(screen.getByTestId('drawing-selection-bar')).toBeInTheDocument();
  });

  it('is ended by Esc, and the next Esc asks about what was drawn', async () => {
    await open('drawing board');
    pointer('pointerdown', [10, 10]);
    pointer('pointermove', [60, 40]);
    const esc = () => fireEvent.keyDown(screen.getByTestId('drawing-ink-stage'), { key: 'Escape' });
    esc();
    expect(drawn()).toHaveLength(1);
    expect(screen.queryByTestId('drawing-discard-btn')).toBeNull();
    esc();
    expect(screen.getByTestId('drawing-discard-btn')).toBeInTheDocument();
  });

  it('is not kept once its drawing is discarded', async () => {
    await open('drawing board', [rect('a', 100)]);
    drag([10, 10], [60, 40]);
    const close = () => fireEvent.click(screen.getByTestId('drawing-close-btn'));
    close();
    // (A finger on the canvas, beside the question.)
    pointer('pointerdown', [10, 60]);
    pointer('pointermove', [60, 90]);
    fireEvent.click(screen.getByTestId('drawing-discard-btn'));
    await settle();
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    expect(unsavedDrafts()).toHaveLength(0);
  });

  it('at a handle of a text scales its letters with its box, as far as a file keeps them', async () => {
    const text: Partial<DrawingElementDto> = { kind: 'text', text: 'Żółw', fontSize: 20, height: 25 };
    await open('drawing board', [{ ...rect('a', 100), ...text }]);
    tool('select');
    drag([110, 110], [110, 110]);
    const pull = (from: [number, number], to: [number, number], handle: string) => {
      pointer('pointerdown', from, {}, screen.getByTestId(`drawing-handle-${handle}`));
      pointer('pointermove', to);
      pointer('pointerup', to);
    };
    const size = () => Number(drawn()[0]!.getAttribute('font-size'));
    pull([184, 129], [184, 154], 'se');
    expect(size()).toBeCloseTo(40, 5);
    const boxWidth = () =>
      Number(screen.getByTestId('drawing-selection-box').querySelector('rect')!.getAttribute('width'));
    const wide = boxWidth();
    // By a corner the pointer says how wide, also where it goes straight down.
    for (const x of [183, 184, 185]) {
      pull([184, 154], [x, 164], 'se');
      expect(Math.abs(boxWidth() - wide)).toBeLessThanOrEqual(1);
      fireEvent.click(undo());
      drag([110, 110], [110, 110]);
    }
    // Pulled down alone, they take their box with them; wider alone, they stay.
    pull([140, 154], [140, 204], 's');
    expect(size()).toBeCloseTo(80, 5);
    expect(boxWidth() - 8).toBeCloseTo(2 * (wide - 8), 5);
    fireEvent.click(undo());
    drag([110, 110], [110, 110]);
    pull([184, 129], [284, 129], 'e');
    expect(size()).toBeCloseTo(40, 5);
    pull([284, 154], [284, 5000], 'se');
    expect(size()).toBe(256);
    // The box is as high as they are (320), so they come back with it.
    pull([284, 424], [284, 129], 'se');
    expect(size()).toBeCloseTo(20, 5);
  });

  it('at a handle keeps the selection, though a palm came down before it went anywhere', async () => {
    await open('drawing board', [rect('a', 100)]);
    tool('select');
    drag([110, 110], [110, 110]);
    const finger: Pointer = { id: 6, type: 'touch' };
    pointer('pointerdown', [184, 144], finger, screen.getByTestId('drawing-handle-se'));
    pointer('pointerdown', [400, 400], PALM);
    pointer('pointermove', [204, 144], finger);
    pointer('pointerup', [204, 144], finger);
    expect(drawn()[0]).toHaveAttribute('width', '100');
    expect(screen.getByTestId('drawing-selection-bar')).toBeInTheDocument();
  });

  it('moves all that is selected, though a palm came down beside it', async () => {
    await open('drawing board', [rect('a', 100), rect('b', 300)]);
    tool('select');
    drag([50, 50], [600, 300]);
    const finger: Pointer = { id: 6, type: 'touch' };
    pointer('pointerdown', [110, 110], finger);
    pointer('pointerdown', [700, 400], PALM);
    pointer('pointermove', [130, 110], finger);
    pointer('pointerup', [130, 110], finger);
    expect(drawn().map((el) => el.getAttribute('x'))).toEqual(['120', '320']);
    expect(screen.getByTestId('drawing-selection-count')).toHaveTextContent('2');
  });

  it('of the pen at a handle begins without what the palm moved', async () => {
    await open('drawing board', [rect('a', 100)]);
    tool('select');
    drag([110, 110], [110, 110]);
    pointer('pointerdown', [110, 110], PALM);
    pointer('pointermove', [160, 110], PALM);
    pointer('pointerdown', [234, 144], PEN, screen.getByTestId('drawing-handle-se'));
    pointer('pointermove', [244, 154], PEN);
    pointer('pointerup', [244, 154], PEN);
    expect(drawn()[0]).toHaveAttribute('x', '100');
    expect(drawn()[0]).toHaveAttribute('width', '90');
    fireEvent.click(undo());
    expect(drawn()[0]).toHaveAttribute('width', '80');
    expect(undo()).toBeDisabled();
    // Nor is the selection any more where the palm had it.
    drag([110, 110], [110, 110]);
    pointer('pointerdown', [110, 110], PALM);
    pointer('pointermove', [410, 110], PALM);
    drag([450, 110], [460, 110], PEN);
    expect(drawn()[0]).toHaveAttribute('x', '100');
  });

  it.each([
    ['right after the press', []],
    ['in the middle of it', [[60, 40]]],
  ] as Array<[string, Array<[number, number]>]>)(
    'goes on when the file it waited for is there %s',
    async (_when, before) => {
      let answer = () => {};
      reading = new Promise((resolve) => {
        answer = resolve;
      });
      // (Of another size, and with something beside its sheet: it is shown in another place.)
      sheet = { width: 1600, height: 960 };
      await open('drawing board', [rect('a', -500)]);
      canvas().getBoundingClientRect = () => new DOMRect(0, 0, 800, 480);
      pointer('pointerdown', [10, 10]);
      for (const at of before) pointer('pointermove', at);
      answer();
      await settle();
      pointer('pointermove', [90, 90]);
      pointer('pointerup', [90, 90]);
      expect(drawn()).toHaveLength(2);
      const way = [[10, 10], ...before, [90, 90]].map(([x, y]) => `${x}.0 ${y}.0`);
      expect(drawn()[1]).toHaveAttribute('d', `M ${way.join(' L ')}`);
      expect(place()).toMatch(/^-532 -32 /);
    },
  );

  it('that moves a shape is a step in the draft when another drawing is opened', async () => {
    await open('drawing board', [rect('a', 100)]);
    tool('select');
    pointer('pointerdown', [110, 110]);
    pointer('pointermove', [150, 110]);
    act(() => useAppStore.getState().openDrawingBoard({ path: 'Szkice/Inny.excalidraw' }));
    await settle();
    const [draft] = listDrawingDrafts(HOME);
    expect(draft!.history.map((step) => step[0]!.x)).toEqual([100, 140]);
  });

  it('goes on moving a shape when the file is there, and the file keeps all it had', async () => {
    let answer = () => {};
    reading = new Promise((resolve) => {
      answer = resolve;
    });
    await open('drawing board', [rect('a', -500)]);
    tool('rect');
    drag([300, 300], [350, 350]);
    tool('select');
    pointer('pointerdown', [320, 320]);
    pointer('pointermove', [330, 320]);
    answer();
    await settle();
    pointer('pointermove', [400, 320]);
    pointer('pointerup', [400, 320]);
    expect(drawn().map((el) => el.getAttribute('x'))).toEqual(['-500', '380']);
    fireEvent.click(undo());
    expect(drawn().map((el) => el.getAttribute('x'))).toEqual(['-500', '300']);
    fireEvent.click(redo());
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    await settle();
    expect(saved[0]!.elements).toHaveLength(2);
  });

  it('that zoomed before the file was there is not taken back by it', async () => {
    let answer = () => {};
    reading = new Promise((resolve) => {
      answer = resolve;
    });
    await open('drawing board', [rect('a', -500)]);
    tool('hand');
    drag([10, 10], [30, 10]);
    const before = place();
    answer();
    await settle();
    expect(place()).toBe(before);
  });
});

describe('The first view of a drawing', () => {
  const first = async (...elements: DrawingElementDto[]) => {
    await open('drawing board', elements);
    return place()!.split(' ').map(Number) as [number, number, number, number];
  };

  it('has the whole sheet in it, with what is beside it', async () => {
    const [x, y, width, height] = await first(rect('a', 900));
    expect(x).toBeLessThanOrEqual(0);
    expect(y).toBeLessThanOrEqual(0);
    expect(x + width).toBeGreaterThanOrEqual(980);
    expect(y + height).toBeGreaterThanOrEqual(480);
  });

  it('is the sheet as it is with a flat line at its edge', async () => {
    const points = [
      { x: 100, y: 476 },
      { x: 300, y: 476 },
    ];
    expect(await first(rect('a', 100, { kind: 'line', points }))).toEqual([0, 0, 800, 480]);
  });

  it('is the sheet when something is too far away to be shown with it', async () => {
    expect(await first(rect('a', 10), rect('zgubiony', -50_000))).toEqual([0, 0, 800, 480]);
  });
});
