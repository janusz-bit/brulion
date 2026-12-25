import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AttachmentItem, DrawingElementDto, DrawingSceneDto, DrawingSummaryDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { drawingFile } from '@/test/drawingFiles';
import { DrawingBoardModal } from './DrawingBoardModal';

type Deferred<T> = { promise: Promise<T>; resolve: (v: T) => void };

function deferred<T>(): Deferred<T> {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}

function rect(id: string): DrawingElementDto {
  return {
    id,
    kind: 'rect',
    x: 10,
    y: 10,
    width: 50,
    height: 30,
    angle: 0,
    strokeColor: '#000000',
    strokeWidth: 2,
    opacity: 1,
    points: [],
  } as unknown as DrawingElementDto;
}

function scene(path: string, elements: DrawingElementDto[], extra: Partial<DrawingSceneDto> = {}): DrawingSceneDto {
  return drawingFile({
    path,
    width: 800,
    height: 480,
    darkBacking: false,
    elements,
    ...extra,
  });
}

function attachment(path: string, previewUrl?: string): AttachmentItem {
  return {
    id: path,
    kind: 'image',
    name: path.split('/').pop() ?? path,
    path,
    previewUrl,
    referencedBy: [],
    sizeBytes: 10,
    updatedAt: '2026-12-16T00:00:00Z',
  };
}

let attachmentItems: AttachmentItem[] = [];

function installStore(readDrawing: (path: string) => Promise<DrawingSceneDto | null>) {
  const client = {
    dispose: vi.fn(),
    subscribe: vi.fn(() => () => {}),
    call: vi.fn((method: string) => {
      if (method === 'attachments.list') return Promise.resolve({ items: attachmentItems });
      return Promise.resolve({});
    }),
  };
  useAppStore.setState({
    client: client as never,
    dark: false,
    vaultPath: '/vault',
    drawingBoardOpen: false,
    activeDrawingPath: null,
    drawingInsertTargetPageId: null,
    readDrawing: vi.fn(readDrawing) as never,
  });
}

function drawStroke() {
  fireEvent.click(screen.getByTestId('drawing-tool-freedraw'));
  const canvas = screen.getByTestId('drawing-svg-canvas');
  const ev = (type: string, x: number, y: number) => {
    const e = new MouseEvent(type, { bubbles: true, clientX: x, clientY: y });
    Object.defineProperty(e, 'pointerType', { value: 'mouse' });
    Object.defineProperty(e, 'pressure', { value: 0.5 });
    return e;
  };
  fireEvent(canvas, ev('pointerdown', 20, 20));
  fireEvent(canvas, ev('pointermove', 60, 40));
  fireEvent(canvas, ev('pointermove', 90, 50));
  fireEvent(canvas, ev('pointerup', 90, 50));
}

function elementCount(): number {
  return screen.getByTestId('drawing-svg-canvas').querySelectorAll('[data-element-id]').length;
}

function backdropHref(): string | null {
  const img = screen.getByTestId('drawing-svg-canvas').querySelector('image');
  return img ? img.getAttribute('href') : null;
}

describe('DrawingBoardModal — theme flips, racing reads and image backdrops', () => {
  beforeEach(() => {
    attachmentItems = [];
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it('keeps unsaved strokes and the dirty marker when dark mode flips while open', async () => {
    installStore(() => Promise.resolve(null));
    render(<DrawingBoardModal />);
    act(() => useAppStore.setState({ drawingBoardOpen: true }));
    drawStroke();
    expect(elementCount()).toBe(1);
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeTruthy();

    act(() => useAppStore.setState({ dark: true }));
    expect(elementCount()).toBe(1);
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeTruthy();

    act(() => useAppStore.setState({ dark: false }));
    expect(elementCount()).toBe(1);
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeTruthy();
  });

  it('does not re-read a saved drawing (dropping edits) when dark mode flips', async () => {
    const read = vi.fn(() => Promise.resolve(scene('assets/szkic.svg', [rect('a')])));
    installStore(read);
    render(<DrawingBoardModal />);
    act(() => useAppStore.setState({ drawingBoardOpen: true, activeDrawingPath: 'assets/szkic.svg' }));
    await waitFor(() => expect(elementCount()).toBe(1));
    drawStroke();
    expect(elementCount()).toBe(2);

    act(() => useAppStore.setState({ dark: true }));
    await act(async () => {
      await Promise.resolve();
    });
    expect(read).toHaveBeenCalledTimes(1);
    expect(elementCount()).toBe(2);
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeTruthy();
  });

  it('a blank, untouched board follows the theme for its backing', () => {
    installStore(() => Promise.resolve(null));
    render(<DrawingBoardModal />);
    act(() => useAppStore.setState({ drawingBoardOpen: true }));
    const canvas = () => screen.getByTestId('drawing-svg-canvas');
    expect(canvas().getAttribute('data-dark-backing')).toBe('false');
    act(() => useAppStore.setState({ dark: true }));
    expect(canvas().getAttribute('data-dark-backing')).toBe('true');
  });

  it('ignores a late read of a previous path (A resolves after B)', async () => {
    const a = deferred<DrawingSceneDto | null>();
    const b = deferred<DrawingSceneDto | null>();
    installStore((path) => (path.includes('A') ? a.promise : b.promise));
    render(<DrawingBoardModal />);
    act(() => useAppStore.setState({ drawingBoardOpen: true, activeDrawingPath: 'assets/A-łódź.svg' }));
    act(() => useAppStore.setState({ activeDrawingPath: 'assets/B-żółw.svg' }));
    await act(async () => {
      b.resolve(scene('assets/B-żółw.svg', [rect('b1')]));
      await b.promise;
    });
    expect(elementCount()).toBe(1);
    await act(async () => {
      a.resolve(scene('assets/A-łódź.svg', [rect('a1'), rect('a2'), rect('a3')], { backdropPath: 'assets/a.png' }));
      await a.promise;
    });
    expect(elementCount()).toBe(1);
    expect(screen.getByTestId('drawing-svg-canvas').querySelector('[data-element-id="b1"]')).toBeTruthy();
    expect(backdropHref()).toBeNull();
  });

  it('ignores a read that resolves after the modal closed and reopens blank', async () => {
    const a = deferred<DrawingSceneDto | null>();
    installStore(() => a.promise);
    render(<DrawingBoardModal />);
    act(() => useAppStore.setState({ drawingBoardOpen: true, activeDrawingPath: 'assets/A.svg' }));
    act(() => useAppStore.getState().closeDrawingBoard());
    act(() => useAppStore.setState({ drawingBoardOpen: true }));
    await act(async () => {
      a.resolve(scene('assets/A.svg', [rect('a1'), rect('a2')]));
      await a.promise;
    });
    expect(elementCount()).toBe(0);
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
  });

  it('switching from a saved drawing to a new blank one clears its strokes', async () => {
    installStore(() => Promise.resolve(scene('assets/A.svg', [rect('a1')])));
    render(<DrawingBoardModal />);
    act(() => useAppStore.setState({ drawingBoardOpen: true, activeDrawingPath: 'assets/A.svg' }));
    await waitFor(() => expect(elementCount()).toBe(1));
    act(() => useAppStore.setState({ activeDrawingPath: null }));
    expect(elementCount()).toBe(0);
  });

  it('resolves a reopened image backdrop with a Polish filename into <image href>', async () => {
    const path = 'assets/zażółć gęślą jaźń.png';
    attachmentItems = [attachment(path, 'data:image/png;base64,AAAA')];
    installStore(() =>
      Promise.resolve(scene('assets/szkic.svg', [rect('a1')], { backdropPath: path, backdropOpacity: 0.4 })),
    );
    render(<DrawingBoardModal />);
    act(() => useAppStore.setState({ drawingBoardOpen: true, activeDrawingPath: 'assets/szkic.svg' }));
    await waitFor(() => expect(backdropHref()).toBe('data:image/png;base64,AAAA'));
    expect(screen.getByTestId('drawing-svg-canvas').querySelector('image')?.getAttribute('opacity')).toBe('0.4');
  });

  it('keeps the backdrop of the current path when switching between drawings', async () => {
    attachmentItems = [
      attachment('assets/a.png', 'data:image/png;base64,AAAA'),
      attachment('assets/b.png', 'data:image/png;base64,BBBB'),
    ];
    const a = deferred<DrawingSceneDto | null>();
    installStore((p) =>
      p.includes('A')
        ? a.promise
        : Promise.resolve(scene('assets/B.svg', [], { backdropPath: 'assets/b.png' })),
    );
    render(<DrawingBoardModal />);
    act(() => useAppStore.setState({ drawingBoardOpen: true, activeDrawingPath: 'assets/A.svg' }));
    act(() => useAppStore.setState({ activeDrawingPath: 'assets/B.svg' }));
    await waitFor(() => expect(backdropHref()).toBe('data:image/png;base64,BBBB'));
    await act(async () => {
      a.resolve(scene('assets/A.svg', [], { backdropPath: 'assets/a.png' }));
      await a.promise;
    });
    expect(backdropHref()).toBe('data:image/png;base64,BBBB');
  });

  it('a missing or malformed image backdrop renders no image and does not crash', async () => {
    attachmentItems = [];
    installStore(() =>
      Promise.resolve(scene('assets/szkic.svg', [rect('a1')], { backdropPath: '   ' })),
    );
    render(<DrawingBoardModal />);
    act(() => useAppStore.setState({ drawingBoardOpen: true, activeDrawingPath: 'assets/szkic.svg' }));
    await waitFor(() => expect(elementCount()).toBe(1));
    expect(backdropHref()).toBeNull();

    cleanup();
    installStore(() =>
      Promise.resolve(scene('assets/inny.svg', [rect('a1')], { backdropPath: 'assets/brak.png' })),
    );
    render(<DrawingBoardModal />);
    act(() => useAppStore.setState({ drawingBoardOpen: true, activeDrawingPath: 'assets/inny.svg' }));
    await waitFor(() => expect(elementCount()).toBe(1));
    expect(backdropHref()).toBeNull();
  });
});

describe('DrawingBoardModal — a gesture let go outside the canvas', () => {
  /** What captured the pointer: a browser sends it everything until the pointer goes up. */
  let captor: Element | null = null;
  const capture = (el: Element) => {
    captor = el;
  };

  beforeEach(() => {
    attachmentItems = [];
    captor = null;
    // jsdom has no pointer capture.
    Object.defineProperty(Element.prototype, 'setPointerCapture', {
      configurable: true,
      value(this: Element) {
        capture(this);
      },
    });
    installStore(() => Promise.resolve(null));
    render(<DrawingBoardModal />);
    act(() => useAppStore.setState({ drawingBoardOpen: true }));
  });

  afterEach(() => {
    cleanup();
    Reflect.deleteProperty(Element.prototype, 'setPointerCapture');
  });

  /** Sends the event to the item under the pointer, or to the one that captured it. */
  function pointer(type: string, under: Element, x: number, y: number) {
    const e = new MouseEvent(type, { bubbles: true, clientX: x, clientY: y });
    Object.defineProperty(e, 'pointerType', { value: 'mouse' });
    Object.defineProperty(e, 'pointerId', { value: 1 });
    Object.defineProperty(e, 'pressure', { value: 0.5 });
    fireEvent(captor ?? under, e);
    if (type === 'pointerup') captor = null;
  }

  it('finishes a stroke that ends over the floating tools, and marks the board unsaved', () => {
    fireEvent.click(screen.getByTestId('drawing-tool-freedraw'));
    const canvas = screen.getByTestId('drawing-svg-canvas');
    const tools = screen.getByTestId('drawing-tool-rect');
    pointer('pointerdown', canvas, 20, 120);
    pointer('pointermove', canvas, 60, 80);
    pointer('pointermove', tools, 90, 20);
    pointer('pointerup', tools, 90, 20);

    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();
    expect(elementCount()).toBe(1);

    // The gesture is over: a pointer that only passes by draws nothing.
    const line = canvas.querySelector('[data-element-id]')!.outerHTML;
    pointer('pointermove', canvas, 200, 200);
    expect(canvas.querySelector('[data-element-id]')!.outerHTML).toBe(line);
  });

  it('leaves the click on an element to the eraser', () => {
    fireEvent.click(screen.getByTestId('drawing-tool-freedraw'));
    const canvas = screen.getByTestId('drawing-svg-canvas');
    pointer('pointerdown', canvas, 20, 20);
    pointer('pointermove', canvas, 60, 40);
    pointer('pointerup', canvas, 60, 40);
    expect(elementCount()).toBe(1);

    fireEvent.click(screen.getByTestId('drawing-tool-eraser'));
    const stroke = canvas.querySelector('[data-element-id]')!;
    pointer('pointerdown', stroke, 30, 25);
    expect(captor).toBeNull();
    pointer('pointerup', stroke, 30, 25);
    fireEvent.click(stroke);
    expect(elementCount()).toBe(0);
  });
});

describe('DrawingBoardModal — “Close” and “Save” over what scrolls, on a phone', () => {
  const place = (el: Element, left: number, top: number, width: number, height: number) => {
    el.getBoundingClientRect = () => new DOMRect(left, top, width, height);
  };
  const board = () => screen.getByTestId('drawing-board-modal');
  const actions = () => screen.getByTestId('drawing-close-btn').parentElement!;
  const focusWith = (modality: 'keyboard' | 'pointer', el: HTMLElement) => {
    document.documentElement.dataset.inputModality = modality;
    act(() => el.focus());
  };

  beforeEach(async () => {
    attachmentItems = [];
    installStore(() => Promise.resolve(null));
    render(<DrawingBoardModal />);
    await act(async () =>
      useAppStore.setState({
        drawingBoardOpen: true,
        drawingsList: [
          { path: 'assets/żółw.svg', name: 'żółw.svg', isExcalidraw: false } as DrawingSummaryDto,
        ],
      }),
    );
    place(actions(), 12, 570, 336, 60);
    board().scrollTop = 40;
  });

  afterEach(() => {
    cleanup();
    delete document.documentElement.dataset.inputModality;
  });

  it.each(['drawing-load-svg-0', 'drawing-filename-input', 'drawing-format-svg', 'drawing-zoom-in'])(
    '%s scrolls out from under them when the keyboard comes to it',
    (id) => {
      const control = screen.getByTestId(id);
      place(control, 12, 541.5, 200, 44);
      focusWith('keyboard', control);
      expect(board().scrollTop).toBe(56);
    },
  );

  it('nothing scrolls for what is above them, or beside them on a wider board', () => {
    const zoom = screen.getByTestId('drawing-zoom-in');
    place(zoom, 12, 300, 44, 44);
    focusWith('keyboard', zoom);
    const chip = screen.getByTestId('drawing-load-svg-0');
    place(chip, 12, 526, 200, 44);
    focusWith('keyboard', chip);
    expect(board().scrollTop).toBe(40);
    place(actions(), 900, 570, 200, 36);
    const name = screen.getByTestId('drawing-filename-input');
    place(name, 12, 570, 300, 36);
    focusWith('keyboard', name);
    expect(document.activeElement).toBe(name);
    expect(board().scrollTop).toBe(40);
  });

  it('nothing scrolls under a sheet or the “Style” panel, which lie over them', () => {
    fireEvent.click(screen.getByTestId('drawing-paper-btn'));
    const close = within(screen.getByTestId('drawing-paper-dialog')).getByRole('button');
    for (const control of [close, screen.getByTestId('drawing-palm-toggle')]) {
      place(control, 12, 572, 200, 44);
      focusWith('keyboard', control);
      expect(document.activeElement).toBe(control);
    }
    expect(board().scrollTop).toBe(40);
  });

  it('nothing scrolls under a pointer that presses, for the canvas, or for the two themselves', () => {
    const name = screen.getByTestId('drawing-filename-input');
    place(name, 12, 542, 200, 44);
    focusWith('pointer', name);
    const stage = screen.getByTestId('drawing-ink-stage');
    place(stage, 12, 200, 336, 380);
    focusWith('keyboard', stage);
    const save = screen.getByTestId('drawing-save-btn');
    place(save, 200, 578, 120, 44);
    focusWith('keyboard', save);
    expect(document.activeElement).toBe(save);
    expect(board().scrollTop).toBe(40);
  });
});
