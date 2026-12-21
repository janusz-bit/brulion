import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PointerDragGhost } from './PointerDragGhost';
import {
  findDropTargetAtPoint,
  POINTER_DRAG_THRESHOLD_PX,
  TOUCH_LONG_PRESS_MS,
  TOUCH_SCROLL_CANCEL_PX,
  usePointerDrag,
} from './pointerDnd';

function makePointerEvent(
  type: string,
  options: {
    pointerType?: 'mouse' | 'touch' | 'pen';
    pointerId?: number;
    button?: number;
    buttons?: number;
    clientX?: number;
    clientY?: number;
    isPrimary?: boolean;
  } = {},
): MouseEvent {
  const {
    pointerType = 'mouse',
    pointerId = 1,
    button = 0,
    buttons = type === 'pointerup' || type === 'pointercancel' ? 0 : 1,
    clientX = 0,
    clientY = 0,
    isPrimary = true,
  } = options;
  const ev = new MouseEvent(type, {
    bubbles: true,
    cancelable: true,
    button,
    buttons,
    clientX,
    clientY,
  });
  Object.defineProperty(ev, 'pointerType', { value: pointerType });
  Object.defineProperty(ev, 'pointerId', { value: pointerId });
  Object.defineProperty(ev, 'isPrimary', { value: isPrimary });
  return ev;
}

function mockRect(el: HTMLElement, rect: { left: number; top: number; width: number; height: number }) {
  vi.spyOn(el, 'getBoundingClientRect').mockReturnValue({
    x: rect.left,
    y: rect.top,
    left: rect.left,
    top: rect.top,
    width: rect.width,
    height: rect.height,
    right: rect.left + rect.width,
    bottom: rect.top + rect.height,
    toJSON: () => ({}),
  });
}

function TestBoard({
  onDrop,
  onCancel,
  onClickItem,
  onClickUndo,
}: {
  onDrop: (item: string, target: string) => void;
  onCancel?: (item: string) => void;
  onClickItem?: () => void;
  onClickUndo?: () => void;
}) {
  const dnd = usePointerDrag<string, string>({
    resolveDropTarget: (x, y) =>
      findDropTargetAtPoint(x, y, '[data-drop-zone]', (el) => el.dataset.dropZone ?? null),
    onDrop,
    onCancel,
  });

  return (
    <div>
      <div
        role="presentation"
        data-testid="source"
        data-dragging={dnd.activeDrag?.item === 'card-1' ? 'true' : 'false'}
        onPointerDown={(e) => dnd.startPointerDrag(e, 'card-1', { label: 'Karta źródłowa' })}
        onClick={onClickItem}
      >
        Karta źródłowa
      </div>
      <div
        data-testid="target-a"
        data-drop-zone="col-a"
        data-drop-target={dnd.overTarget === 'col-a' ? 'true' : 'false'}
      >
        Kolumna A
      </div>
      <div
        data-testid="target-b"
        data-drop-zone="col-b"
        data-drop-target={dnd.overTarget === 'col-b' ? 'true' : 'false'}
      >
        Kolumna B
      </div>
      <button type="button" data-testid="undo-toast-btn" onClick={onClickUndo}>
        Cofnij
      </button>
      <PointerDragGhost drag={dnd.activeDrag} targetHint={dnd.overTarget} />
    </div>
  );
}

describe('usePointerDrag & PointerDragGhost', () => {
  afterEach(() => {
    vi.useRealTimers();
    cleanup();
    delete document.documentElement.dataset.dndActive;
    vi.restoreAllMocks();
  });

  it('activates mouse/pen drag after threshold, suppresses trailing click on source, never blocks immediate Undo clicks, and preserves short clicks', () => {
    const onDrop = vi.fn();
    const onClickItem = vi.fn();
    const onClickUndo = vi.fn();
    render(<TestBoard onDrop={onDrop} onClickItem={onClickItem} onClickUndo={onClickUndo} />);

    const source = screen.getByTestId('source');
    const targetB = screen.getByTestId('target-b');
    mockRect(source, { left: 10, top: 10, width: 120, height: 40 });
    mockRect(targetB, { left: 300, top: 10, width: 120, height: 200 });

    // Short click (< 6px) does not activate drag and preserves normal click.
    fireEvent(source, makePointerEvent('pointerdown', { pointerType: 'mouse', pointerId: 1, clientX: 20, clientY: 20 }));
    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'mouse', pointerId: 1, clientX: 20 + POINTER_DRAG_THRESHOLD_PX - 2, clientY: 20 }));
    expect(source).toHaveAttribute('data-dragging', 'false');
    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'mouse', pointerId: 1, clientX: 22, clientY: 20 }));
    fireEvent.click(source);
    expect(onClickItem).toHaveBeenCalledTimes(1);
    expect(onDrop).not.toHaveBeenCalled();

    // Drag past threshold activates, captures pointer, drops on col-b, and suppresses trailing click.
    const setCap = vi.fn();
    const relCap = vi.fn();
    source.setPointerCapture = setCap;
    source.releasePointerCapture = relCap;

    fireEvent(source, makePointerEvent('pointerdown', { pointerType: 'pen', pointerId: 2, clientX: 20, clientY: 20 }));
    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'pen', pointerId: 2, clientX: 350, clientY: 60 }));
    expect(setCap).toHaveBeenCalledWith(2);
    expect(source).toHaveAttribute('data-dragging', 'true');
    expect(targetB).toHaveAttribute('data-drop-target', 'true');
    expect(document.documentElement.dataset.dndActive).toBe('true');

    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'pen', pointerId: 2, clientX: 350, clientY: 60 }));
    expect(relCap).toHaveBeenCalledWith(2);
    expect(onDrop).toHaveBeenCalledWith('card-1', 'col-b');
    expect(document.documentElement.dataset.dndActive).toBeUndefined();

    // Trailing synthetic click right after drag release on the source element is suppressed.
    onClickItem.mockClear();
    fireEvent.click(source);
    expect(onClickItem).not.toHaveBeenCalled();

    // Immediately clicking an unrelated Undo button right after drag release is NEVER suppressed.
    fireEvent(source, makePointerEvent('pointerdown', { pointerType: 'mouse', pointerId: 3, clientX: 20, clientY: 20 }));
    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'mouse', pointerId: 3, clientX: 350, clientY: 60 }));
    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'mouse', pointerId: 3, clientX: 350, clientY: 60 }));
    const undoBtn = screen.getByTestId('undo-toast-btn');
    fireEvent(undoBtn, makePointerEvent('pointerdown', { pointerType: 'mouse', pointerId: 4, clientX: 5, clientY: 5 }));
    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'mouse', pointerId: 4, clientX: 5, clientY: 5 }));
    fireEvent.click(undoBtn);
    expect(onClickUndo).toHaveBeenCalledTimes(1);
  });

  it('activates touch drag on long-press and cancels cleanly on touch slop, scroll, or multi-touch', () => {
    vi.useFakeTimers();
    const onDrop = vi.fn();
    const onCancel = vi.fn();
    render(<TestBoard onDrop={onDrop} onCancel={onCancel} />);

    const source = screen.getByTestId('source');
    const targetB = screen.getByTestId('target-b');
    mockRect(source, { left: 10, top: 10, width: 120, height: 40 });
    mockRect(targetB, { left: 300, top: 10, width: 120, height: 200 });

    // Touch move > slop before long-press cancels silently.
    fireEvent(source, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 10, clientX: 40, clientY: 20 }));
    fireEvent(
      window,
      makePointerEvent('pointermove', {
        pointerType: 'touch',
        pointerId: 10,
        clientX: 40,
        clientY: 20 + TOUCH_SCROLL_CANCEL_PX + 2,
      }),
    );
    act(() => {
      vi.advanceTimersByTime(TOUCH_LONG_PRESS_MS + 100);
    });
    expect(source).toHaveAttribute('data-dragging', 'false');
    expect(onCancel).not.toHaveBeenCalled();

    // Container scroll cancels pending touch long-press.
    fireEvent(source, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 11, clientX: 40, clientY: 20 }));
    fireEvent.scroll(window);
    act(() => {
      vi.advanceTimersByTime(TOUCH_LONG_PRESS_MS + 100);
    });
    expect(source).toHaveAttribute('data-dragging', 'false');

    // Stationary hold activates, second finger cancels active drag.
    fireEvent(source, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 12, clientX: 40, clientY: 20 }));
    act(() => {
      vi.advanceTimersByTime(TOUCH_LONG_PRESS_MS + 10);
    });
    expect(source).toHaveAttribute('data-dragging', 'true');
    fireEvent(window, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 13, clientX: 90, clientY: 50 }));
    expect(source).toHaveAttribute('data-dragging', 'false');
    expect(onCancel).toHaveBeenCalledWith('card-1');
    expect(onDrop).not.toHaveBeenCalled();
  });

  it('leaks zero window listeners or pending timers when unmounted mid-drag or during pending long-press', () => {
    vi.useFakeTimers();
    const addSpy = vi.spyOn(window, 'addEventListener');
    const removeSpy = vi.spyOn(window, 'removeEventListener');
    const onDrop = vi.fn();

    const { unmount } = render(<TestBoard onDrop={onDrop} />);
    const source = screen.getByTestId('source');
    mockRect(source, { left: 10, top: 10, width: 120, height: 40 });

    // Start a pending touch long-press, then unmount before timer fires.
    fireEvent(source, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 40, clientX: 20, clientY: 20 }));
    expect(vi.getTimerCount()).toBe(1);

    const addedTypes = addSpy.mock.calls.map((c) => c[0]);
    unmount();

    // Pending timer must be cleared and every window listener removed.
    expect(vi.getTimerCount()).toBe(0);
    const removedTypes = removeSpy.mock.calls.map((c) => c[0]);
    for (const type of addedTypes) {
      expect(removedTypes).toContain(type);
    }
    expect(document.documentElement.dataset.dndActive).toBeUndefined();
    expect(onDrop).not.toHaveBeenCalled();
  });
});
