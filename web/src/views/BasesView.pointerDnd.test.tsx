import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { RichBaseBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BaseBlockRenderer } from './BasesView';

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

interface SaveCall {
  rowPageId: string;
  property: string;
  value: string;
  valueType?: string;
}

const CARD_A = 'Projekty/Zażółć gęślą jaźń.md';
const CARD_B = 'Projekty/Łódź podwodna.md';

function makeBoardBlock(): RichBaseBlock {
  return {
    index: 0,
    startLine: 0,
    title: 'Tablica zadań',
    kind: 'board',
    activeView: 0,
    views: [
      { index: 0, name: 'Tablica', kind: 'board' },
      { index: 1, name: 'Kalendarz', kind: 'calendar' },
    ],
    columns: [
      { id: 'file.name', label: 'Nazwa', property: 'file.name', typeName: 'text', editable: false },
      { id: 'note.status', label: 'Status', property: 'status', typeName: 'text', editable: true },
      { id: 'note.termin', label: 'Termin', property: 'termin', typeName: 'datetime', editable: true },
    ],
    rows: [
      {
        path: CARD_A,
        title: 'Zażółć gęślą jaźń',
        date: '2026-12-09',
        cells: [
          { text: 'Zażółć gęślą jaźń', pageId: CARD_A, empty: false, markdown: 'Zażółć gęślą jaźń', error: false },
          { text: 'Do zrobienia', empty: false, markdown: 'Do zrobienia', error: false },
          { text: '2026-12-09 14:30', empty: false, markdown: '2026-12-09 14:30', error: false },
        ],
      },
      {
        path: CARD_B,
        title: 'Łódź podwodna',
        date: '2026-12-10',
        cells: [
          { text: 'Łódź podwodna', pageId: CARD_B, empty: false, markdown: 'Łódź podwodna', error: false },
          { text: 'W trakcie', empty: false, markdown: 'W trakcie', error: false },
          { text: '2026-12-10', empty: false, markdown: '2026-12-10', error: false },
        ],
      },
    ],
    groups: [
      { key: 'todo', label: 'Do zrobienia', value: 'Do zrobienia', droppable: true, rows: [0] },
      { key: 'doing', label: 'W trakcie', value: 'W trakcie', droppable: true, rows: [1] },
      { key: 'done', label: 'Ukończone', value: 'Ukończone', droppable: true, rows: [] },
    ],
    groupProperty: 'status',
    total: 2,
    limited: false,
  };
}

function applyBoardOrCalendarSave(block: RichBaseBlock, call: SaveCall): RichBaseBlock {
  const nextRows = block.rows.map((row) => {
    if (row.path !== call.rowPageId) return row;
    const nextCells = row.cells.map((cell, idx) =>
      block.columns[idx]?.property === call.property
        ? { ...cell, text: call.value, markdown: call.value, empty: call.value === '' }
        : cell,
    );
    const nextDate =
      call.property === 'termin' || call.property === 'date'
        ? call.value.slice(0, 10)
        : row.date;
    return { ...row, date: nextDate, cells: nextCells };
  });

  if (call.property === (block.groupProperty || 'status') && block.groups.length > 0) {
    const rowIdx = nextRows.findIndex((r) => r.path === call.rowPageId);
    const nextGroups = block.groups.map((grp) => {
      const without = grp.rows.filter((idx) => idx !== rowIdx);
      if (rowIdx >= 0 && grp.value === call.value) {
        return { ...grp, rows: [...without, rowIdx] };
      }
      return { ...grp, rows: without };
    });
    return { ...block, rows: nextRows, groups: nextGroups };
  }

  return { ...block, rows: nextRows };
}

function BoardHarness({
  initialBlock,
  saves,
  onOpenPage,
}: {
  initialBlock: RichBaseBlock;
  saves: SaveCall[];
  onOpenPage?: (pageId: string) => void;
}) {
  const [block, setBlock] = useState(initialBlock);
  return (
    <BaseBlockRenderer
      block={block}
      onOpenPage={onOpenPage}
      onCellSave={async (rowPageId, property, value, valueType) => {
        const call = { rowPageId, property, value, valueType };
        saves.push(call);
        setBlock((prev) => applyBoardOrCalendarSave(prev, call));
      }}
    />
  );
}

describe('BasesView Pointer Events drag-and-drop (Board & Calendar)', () => {
  beforeEach(() => {
    useAppStore.setState({ language: 'pl', toasts: [] });
  });

  afterEach(() => {
    vi.useRealTimers();
    cleanup();
    useAppStore.setState({ toasts: [] });
    vi.restoreAllMocks();
  });

  it('replaces HTML5 draggable with Pointer Events mouse drag across board columns and supports Undo', async () => {
    const saves: SaveCall[] = [];
    const opened: string[] = [];
    render(<BoardHarness initialBlock={makeBoardBlock()} saves={saves} onOpenPage={(id) => opened.push(id)} />);

    const card = screen.getByTestId(`base-board-card-${CARD_A}`);
    const colTodo = screen.getByTestId('base-board-col-Do zrobienia');
    const colDone = screen.getByTestId('base-board-col-Ukończone');

    // No HTML5 draggable attribute — Pointer Events drive drag-and-drop.
    expect(card).not.toHaveAttribute('draggable', 'true');

    mockRect(colTodo, { left: 0, top: 0, width: 220, height: 400 });
    mockRect(colDone, { left: 460, top: 0, width: 220, height: 400 });
    mockRect(card, { left: 10, top: 40, width: 200, height: 80 });

    // Start mouse pointer down and move past 6px threshold onto "Ukończone".
    fireEvent(card, makePointerEvent('pointerdown', { pointerType: 'mouse', pointerId: 1, clientX: 50, clientY: 70 }));
    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'mouse', pointerId: 1, clientX: 52, clientY: 71 }));
    // Below 6px threshold: not dragging yet.
    expect(card).toHaveAttribute('data-dragging', 'false');
    expect(screen.queryByTestId('pointer-drag-ghost')).toBeNull();

    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'mouse', pointerId: 1, clientX: 520, clientY: 120 }));
    expect(card).toHaveAttribute('data-dragging', 'true');
    expect(colDone).toHaveAttribute('data-drop-target', 'true');
    expect(screen.getByTestId('pointer-drag-ghost')).toHaveTextContent('Zażółć gęślą jaźń');

    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'mouse', pointerId: 1, clientX: 520, clientY: 120 }));

    await waitFor(() => {
      expect(saves).toEqual([
        expect.objectContaining({
          rowPageId: CARD_A,
          property: 'status',
          value: 'Ukończone',
        }),
      ]);
    });
    expect(screen.queryByTestId('pointer-drag-ghost')).toBeNull();
    expect(colDone).toHaveAttribute('data-drop-target', 'false');
    expect(screen.getByTestId('base-board-live')).toHaveTextContent('Ukończone');
    expect(opened).toEqual([]);

    // Undo via toast restores the card back to "Do zrobienia".
    const toast = useAppStore.getState().toasts.at(-1);
    expect(toast?.actionLabel).toBe('Cofnij');
    saves.length = 0;
    act(() => {
      toast?.onAction?.();
    });

    await waitFor(() => {
      expect(saves).toEqual([
        expect.objectContaining({
          rowPageId: CARD_A,
          property: 'status',
          value: 'Do zrobienia',
        }),
      ]);
    });
    expect(useAppStore.getState().toasts.some((item) => item.id === toast?.id)).toBe(false);
  });

  it('activates board drag on touch long-press (~350ms) and cancels cleanly on touch scroll > 8px', async () => {
    vi.useFakeTimers();
    const saves: SaveCall[] = [];
    render(<BoardHarness initialBlock={makeBoardBlock()} saves={saves} />);

    const card = screen.getByTestId(`base-board-card-${CARD_A}`);
    const colDone = screen.getByTestId('base-board-col-Ukończone');
    mockRect(card, { left: 10, top: 40, width: 200, height: 80 });
    mockRect(colDone, { left: 460, top: 0, width: 220, height: 400 });

    // Case 1: finger moves > 8px before 350ms (scrolling) -> drag NEVER activates.
    fireEvent(card, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 10, clientX: 60, clientY: 80 }));
    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'touch', pointerId: 10, clientX: 60, clientY: 94 }));
    act(() => {
      vi.advanceTimersByTime(450);
    });
    expect(card).toHaveAttribute('data-dragging', 'false');
    expect(screen.queryByTestId('pointer-drag-ghost')).toBeNull();
    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'touch', pointerId: 10, clientX: 520, clientY: 120 }));
    expect(saves).toEqual([]);

    // Case 2: stationary touch hold >= 350ms activates drag and drops onto "Ukończone".
    fireEvent(card, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 11, clientX: 60, clientY: 80 }));
    act(() => {
      vi.advanceTimersByTime(250);
    });
    expect(card).toHaveAttribute('data-dragging', 'false');

    act(() => {
      vi.advanceTimersByTime(120);
    });
    expect(card).toHaveAttribute('data-dragging', 'true');
    expect(screen.getByTestId('pointer-drag-ghost')).toHaveTextContent('Zażółć gęślą jaźń');

    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'touch', pointerId: 11, clientX: 520, clientY: 120 }));
    expect(colDone).toHaveAttribute('data-drop-target', 'true');

    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'touch', pointerId: 11, clientX: 520, clientY: 120 }));
    await act(async () => {
      await Promise.resolve();
    });
    expect(saves).toEqual([
      expect.objectContaining({
        rowPageId: CARD_A,
        property: 'status',
        value: 'Ukończone',
      }),
    ]);
  });

  it('cancels active board drag on Escape and pointercancel without saving, and keeps keyboard move controls intact', async () => {
    const saves: SaveCall[] = [];
    render(<BoardHarness initialBlock={makeBoardBlock()} saves={saves} />);

    const card = screen.getByTestId(`base-board-card-${CARD_A}`);
    const colDone = screen.getByTestId('base-board-col-Ukończone');
    mockRect(card, { left: 10, top: 40, width: 200, height: 80 });
    mockRect(colDone, { left: 460, top: 0, width: 220, height: 400 });

    // Cancel with Escape
    fireEvent(card, makePointerEvent('pointerdown', { pointerType: 'mouse', pointerId: 2, clientX: 50, clientY: 70 }));
    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'mouse', pointerId: 2, clientX: 520, clientY: 120 }));
    expect(card).toHaveAttribute('data-dragging', 'true');
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(card).toHaveAttribute('data-dragging', 'false');
    expect(colDone).toHaveAttribute('data-drop-target', 'false');
    expect(screen.queryByTestId('pointer-drag-ghost')).toBeNull();
    expect(saves).toEqual([]);

    // Cancel with pointercancel
    fireEvent(card, makePointerEvent('pointerdown', { pointerType: 'mouse', pointerId: 3, clientX: 50, clientY: 70 }));
    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'mouse', pointerId: 3, clientX: 520, clientY: 120 }));
    expect(card).toHaveAttribute('data-dragging', 'true');
    fireEvent(window, makePointerEvent('pointercancel', { pointerType: 'mouse', pointerId: 3 }));
    expect(card).toHaveAttribute('data-dragging', 'false');
    expect(saves).toEqual([]);

    // Existing keyboard move controls (Space + ArrowRight) remain intact
    card.focus();
    fireEvent.keyDown(card, { key: ' ' });
    expect(card).toHaveAttribute('aria-grabbed', 'true');
    fireEvent.keyDown(card, { key: 'ArrowRight' });
    await waitFor(() => {
      expect(saves).toEqual([
        expect.objectContaining({
          rowPageId: CARD_A,
          property: 'status',
          value: 'W trakcie',
        }),
      ]);
    });
  });

  it('supports Bases calendar mouse drag, touch long-press drag, time preservation, Undo, and keyboard reschedule', async () => {
    vi.useFakeTimers();
    const saves: SaveCall[] = [];
    const calBlock: RichBaseBlock = {
      ...makeBoardBlock(),
      kind: 'calendar',
      activeView: 1,
      groupProperty: 'termin',
    };
    render(<BoardHarness initialBlock={calBlock} saves={saves} />);

    const itemA = screen.getByTestId(`base-cal-item-${CARD_A}`);
    const day12 = screen.getByTestId('base-cal-day-2026-12-12');
    const day14 = screen.getByTestId('base-cal-day-2026-12-14');
    mockRect(itemA, { left: 100, top: 100, width: 90, height: 22 });
    mockRect(day12, { left: 320, top: 100, width: 100, height: 90 });
    mockRect(day14, { left: 520, top: 100, width: 100, height: 90 });

    // Mouse drag itemA (2026-12-09 14:30) onto 2026-12-12 -> preserves time component!
    fireEvent(itemA, makePointerEvent('pointerdown', { pointerType: 'mouse', pointerId: 20, clientX: 120, clientY: 110 }));
    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'mouse', pointerId: 20, clientX: 360, clientY: 130 }));
    expect(day12).toHaveAttribute('data-drop-target', 'true');
    expect(screen.getByTestId('pointer-drag-ghost')).toHaveTextContent('Zażółć gęślą jaźń');
    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'mouse', pointerId: 20, clientX: 360, clientY: 130 }));

    await act(async () => {
      await Promise.resolve();
    });
    expect(saves).toEqual([
      {
        rowPageId: CARD_A,
        property: 'termin',
        value: '2026-12-12 14:30',
        valueType: 'datetime',
      },
    ]);

    // Undo restores the original date and time!
    const toast = useAppStore.getState().toasts.at(-1);
    expect(toast?.actionLabel).toBe('Cofnij');
    saves.length = 0;
    act(() => {
      toast?.onAction?.();
    });
    await act(async () => {
      await Promise.resolve();
    });
    expect(saves).toEqual([
      {
        rowPageId: CARD_A,
        property: 'termin',
        value: '2026-12-09 14:30',
        valueType: 'datetime',
      },
    ]);
    expect(useAppStore.getState().toasts.some((item) => item.id === toast?.id)).toBe(false);

    // Touch long-press drag itemB (date-only 2026-12-10) onto 2026-12-14
    const itemB = screen.getByTestId(`base-cal-item-${CARD_B}`);
    mockRect(itemB, { left: 200, top: 100, width: 90, height: 22 });
    saves.length = 0;
    fireEvent(itemB, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 21, clientX: 220, clientY: 110 }));
    act(() => {
      vi.advanceTimersByTime(360);
    });
    expect(itemB).toHaveAttribute('data-dragging', 'true');
    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'touch', pointerId: 21, clientX: 550, clientY: 130 }));
    expect(day14).toHaveAttribute('data-drop-target', 'true');
    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'touch', pointerId: 21, clientX: 550, clientY: 130 }));

    await act(async () => {
      await Promise.resolve();
    });
    expect(saves).toEqual([
      {
        rowPageId: CARD_B,
        property: 'termin',
        value: '2026-12-14',
        valueType: 'date',
      },
    ]);

    // Keyboard reschedule parity: Space grabs, ArrowRight steps +1 day, Enter commits
    const itemBAfter = screen.getByTestId(`base-cal-item-${CARD_B}`);
    saves.length = 0;
    itemBAfter.focus();
    fireEvent.keyDown(itemBAfter, { key: ' ' });
    expect(itemBAfter).toHaveAttribute('aria-grabbed', 'true');
    fireEvent.keyDown(itemBAfter, { key: 'ArrowRight' });
    fireEvent.keyDown(itemBAfter, { key: 'Enter' });
    await act(async () => {
      await Promise.resolve();
    });
    expect(saves).toEqual([
      {
        rowPageId: CARD_B,
        property: 'termin',
        value: '2026-12-15',
        valueType: 'date',
      },
    ]);

    // Ctrl+Z inside Bases calendar restores CARD_B back to 2026-12-14.
    saves.length = 0;
    fireEvent.keyDown(screen.getByTestId('base-calendar-view'), { key: 'z', ctrlKey: true });
    await act(async () => {
      await Promise.resolve();
    });
    expect(saves).toEqual([
      {
        rowPageId: CARD_B,
        property: 'termin',
        value: '2026-12-14',
        valueType: 'date',
      },
    ]);

    // Escape cancels keyboard grab without saving.
    const itemBCancel = screen.getByTestId(`base-cal-item-${CARD_B}`);
    saves.length = 0;
    itemBCancel.focus();
    fireEvent.keyDown(itemBCancel, { key: ' ' });
    fireEvent.keyDown(itemBCancel, { key: 'ArrowRight' });
    fireEvent.keyDown(itemBCancel, { key: 'Escape' });
    expect(itemBCancel).not.toHaveAttribute('aria-grabbed', 'true');
    expect(saves).toEqual([]);
  });
});
