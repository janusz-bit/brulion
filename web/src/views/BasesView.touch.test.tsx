import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { RichBaseBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { TOUCH_LONG_PRESS_MS } from '@/utils/pointerDnd';
import { BaseBlockRenderer, type BaseCellChange } from './BasesView';

const ROW_A = 'Projekty/Remont łazienki.md';
const ROW_B = 'Projekty/Zażółć gęślą jaźń.md';
const ROW_C = 'Projekty/Ogród.md';

function cellOf(text: string, pageId?: string) {
  return { text, empty: text === '', markdown: text, error: false, ...(pageId ? { pageId } : {}) };
}

/** Name (a link) · Status · Priority · Budget (number) · Sum (a formula) · Done (checkbox). */
function makeBlock(): RichBaseBlock {
  return {
    index: 0,
    startLine: 0,
    title: 'Projekty',
    kind: 'table',
    activeView: 0,
    views: [{ index: 0, name: 'Table', kind: 'table' }],
    columns: [
      { id: 'file.name', label: 'Projekt', property: 'file.name', typeName: 'text', editable: false },
      { id: 'note.status', label: 'Status', property: 'status', typeName: 'text', editable: true },
      { id: 'note.priority', label: 'Priorytet', property: 'priority', typeName: 'text', editable: true },
      { id: 'note.budget', label: 'Budżet', property: 'budget', typeName: 'number', editable: true },
      { id: 'formula.sum', label: 'Suma', property: 'formula.sum', typeName: 'number', editable: false },
      { id: 'note.done', label: 'Gotowe', property: 'done', typeName: 'checkbox', editable: true },
    ],
    rows: [
      {
        path: ROW_A,
        title: 'Remont łazienki',
        cells: [
          cellOf('Remont łazienki', ROW_A),
          cellOf('W trakcie'),
          cellOf('Wysoki'),
          cellOf('12000'),
          cellOf('12100'),
          cellOf('false'),
        ],
      },
      {
        path: ROW_B,
        title: 'Zażółć gęślą jaźń',
        cells: [
          cellOf('Zażółć gęślą jaźń', ROW_B),
          cellOf('Gotowe'),
          cellOf('Średni'),
          cellOf('400'),
          cellOf('500'),
          cellOf('true'),
        ],
      },
      {
        path: ROW_C,
        title: 'Ogród',
        cells: [
          cellOf('Ogród', ROW_C),
          cellOf('Wstrzymane'),
          cellOf('Niski'),
          cellOf('3500'),
          cellOf('3600'),
          cellOf(''),
        ],
      },
    ],
    groups: [],
    total: 3,
    limited: false,
  };
}

function applyChanges(block: RichBaseBlock, changes: BaseCellChange[]): RichBaseBlock {
  return {
    ...block,
    rows: block.rows.map((row) => ({
      ...row,
      cells: row.cells.map((cell, idx) => {
        const change = changes.find(
          (c) => c.rowPageId === row.path && block.columns[idx]?.property === c.property,
        );
        return change
          ? { ...cell, text: change.value, markdown: change.value, empty: change.value === '' }
          : cell;
      }),
    })),
  };
}

/** The renderer over a block that takes each batch of saved cells (`bases.saveCells`). */
function Harness({ batches }: { batches: BaseCellChange[][] }) {
  const [block, setBlock] = useState(makeBlock);
  return (
    <BaseBlockRenderer
      block={block}
      onCellsSave={async (changes) => {
        batches.push(changes);
        setBlock((prev) => applyChanges(prev, changes));
        return changes.map(() => true);
      }}
    />
  );
}

function makePointerEvent(
  type: string,
  options: {
    pointerType?: 'mouse' | 'touch' | 'pen';
    pointerId?: number;
    buttons?: number;
    clientX?: number;
    clientY?: number;
    shiftKey?: boolean;
  } = {},
): MouseEvent {
  const {
    pointerType = 'touch',
    pointerId = 1,
    buttons = type === 'pointerup' || type === 'pointercancel' ? 0 : 1,
    clientX = 0,
    clientY = 0,
    shiftKey = false,
  } = options;
  const ev = new MouseEvent(type, {
    bubbles: true,
    cancelable: true,
    button: 0,
    buttons,
    clientX,
    clientY,
    shiftKey,
  });
  Object.defineProperty(ev, 'pointerType', { value: pointerType });
  Object.defineProperty(ev, 'pointerId', { value: pointerId });
  Object.defineProperty(ev, 'isPrimary', { value: true });
  return ev;
}

/** Gives every grid cell a box: row r at 100 + 40·r, column c at 100·c, 100 × 40 each. */
function layoutGrid(): void {
  for (const td of document.querySelectorAll<HTMLElement>('.base-table [data-grid-row]')) {
    const left = Number(td.dataset.gridCol) * 100;
    const top = 100 + Number(td.dataset.gridRow) * 40;
    vi.spyOn(td, 'getBoundingClientRect').mockReturnValue({
      x: left,
      y: top,
      left,
      top,
      width: 100,
      height: 40,
      right: left + 100,
      bottom: top + 40,
      toJSON: () => ({}),
    });
  }
}

function at(row: number, col: number) {
  return { clientX: col * 100 + 50, clientY: 100 + row * 40 + 20 };
}

function cell(rowPath: string, colId: string): HTMLElement {
  return screen.getByTestId(`base-cell-${rowPath}-${colId}`);
}

function selectedCells(): string[] {
  return Array.from(
    document.querySelectorAll<HTMLElement>('.base-table [role="gridcell"][aria-selected="true"]'),
  ).map((el) => el.getAttribute('data-testid') ?? '');
}

const wait = (ms: number) => act(() => new Promise<void>((resolve) => setTimeout(resolve, ms)));

/** Holds a finger on the cell's content until the long press selects it. */
async function longPress(target: Element, row: number, col: number, pointerId = 1) {
  fireEvent(target, makePointerEvent('pointerdown', { pointerId, ...at(row, col) }));
  await wait(TOUCH_LONG_PRESS_MS + 60);
}

function moveTo(row: number, col: number, pointerId = 1, pointerType: 'touch' | 'mouse' = 'touch') {
  fireEvent(window, makePointerEvent('pointermove', { pointerId, pointerType, ...at(row, col) }));
}

function lift(row: number, col: number, pointerId = 1, pointerType: 'touch' | 'mouse' = 'touch') {
  fireEvent(window, makePointerEvent('pointerup', { pointerId, pointerType, ...at(row, col) }));
}

/** Drags a selection handle (no long press: a handle answers the finger at once). */
async function dragHandle(which: 'start' | 'end', row: number, col: number, pointerId: number) {
  const handle = screen.getByTestId(`base-grid-handle-${which}`);
  fireEvent(handle, makePointerEvent('pointerdown', { pointerId, ...at(0, 0) }));
  await wait(20);
  moveTo(row, col, pointerId);
  lift(row, col, pointerId);
  await wait(0);
}

function bar(): HTMLElement | null {
  return screen.queryByTestId('base-grid-bar');
}

function stubClipboard(clipboard: Partial<Clipboard> | undefined) {
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: clipboard });
}

describe('Bases table touch range selection', () => {
  beforeEach(() => {
    useAppStore.setState({ language: 'pl', toasts: [] });
  });

  afterEach(() => {
    cleanup();
    useAppStore.setState({ toasts: [] });
    stubClipboard(undefined);
    vi.restoreAllMocks();
  });

  it('selects a cell with a long press, stretches a rectangle by dragging, and opens no editor', async () => {
    const batches: BaseCellChange[][] = [];
    render(<Harness batches={batches} />);
    layoutGrid();
    expect(bar()).toBeNull();

    const start = cell(ROW_A, 'note.status').querySelector('button')!;
    await longPress(start, 0, 1);
    expect(selectedCells()).toEqual([`base-cell-${ROW_A}-note.status`]);
    // A selection made by touch has a handle at each corner and the action bar.
    expect(cell(ROW_A, 'note.status').querySelector('[data-testid="base-grid-handle-start"]')).not.toBeNull();
    expect(cell(ROW_A, 'note.status').querySelector('[data-testid="base-grid-handle-end"]')).not.toBeNull();
    expect(bar()).not.toBeNull();
    expect(bar()).toHaveAttribute('role', 'toolbar');
    expect(screen.getByTestId('base-grid-bar-count')).toHaveTextContent('1');

    moveTo(1, 3);
    lift(1, 3);
    expect(selectedCells()).toEqual([
      `base-cell-${ROW_A}-note.status`,
      `base-cell-${ROW_A}-note.priority`,
      `base-cell-${ROW_A}-note.budget`,
      `base-cell-${ROW_B}-note.status`,
      `base-cell-${ROW_B}-note.priority`,
      `base-cell-${ROW_B}-note.budget`,
    ]);
    expect(cell(ROW_A, 'note.status').querySelector('[data-testid="base-grid-handle-start"]')).not.toBeNull();
    expect(cell(ROW_B, 'note.budget').querySelector('[data-testid="base-grid-handle-end"]')).not.toBeNull();
    expect(screen.getByTestId('base-grid-bar-count')).toHaveTextContent('6');

    // The click the released finger sends is not a tap: it edits nothing.
    fireEvent.click(cell(ROW_B, 'note.budget').querySelector('button')!);
    fireEvent.click(start);
    expect(screen.queryByTestId('base-cell-input')).toBeNull();
    expect(selectedCells()).toHaveLength(6);
    expect(batches).toEqual([]);

    // A new tap right after it is a tap again: it edits its cell.
    const next = cell(ROW_C, 'note.status').querySelector('button')!;
    fireEvent(next, makePointerEvent('pointerdown', { pointerId: 2, ...at(2, 1) }));
    fireEvent(window, makePointerEvent('pointerup', { pointerId: 2, ...at(2, 1) }));
    fireEvent.mouseDown(next, { button: 0 });
    fireEvent.click(next);
    expect(screen.getByTestId('base-cell-input')).toHaveValue('Wstrzymane');
    expect(bar()).toBeNull();
  });

  it('keeps a quick tap an edit, and a finger that moves first a scroll', async () => {
    render(<Harness batches={[]} />);
    layoutGrid();
    const target = cell(ROW_B, 'note.status').querySelector('button')!;
    fireEvent(target, makePointerEvent('pointerdown', at(1, 1)));
    fireEvent(window, makePointerEvent('pointerup', at(1, 1)));
    fireEvent.mouseDown(target, { button: 0 });
    fireEvent.click(target);
    expect(screen.getByTestId('base-cell-input')).toHaveValue('Gotowe');
    expect(bar()).toBeNull();
    fireEvent.keyDown(screen.getByTestId('base-cell-input'), { key: 'Escape' });
    expect(screen.queryByTestId('base-cell-input')).toBeNull();

    // A finger that travels before the long press is up scrolls the page: nothing is selected.
    const other = cell(ROW_C, 'note.priority').querySelector('button')!;
    fireEvent(other, makePointerEvent('pointerdown', { pointerId: 2, ...at(2, 2) }));
    fireEvent(window, makePointerEvent('pointermove', { pointerId: 2, clientX: 250, clientY: 220 }));
    await wait(TOUCH_LONG_PRESS_MS + 60);
    expect(screen.queryByTestId('base-grid-handle-start')).toBeNull();
    expect(bar()).toBeNull();
    fireEvent(window, makePointerEvent('pointerup', { pointerId: 2, clientX: 250, clientY: 220 }));
    expect(selectedCells().length).toBeLessThanOrEqual(1);
  });

  it('moves either corner of the range by dragging its handle', async () => {
    render(<Harness batches={[]} />);
    layoutGrid();
    await longPress(cell(ROW_A, 'note.status').querySelector('button')!, 0, 1);
    lift(0, 1);

    await dragHandle('end', 2, 3, 5);
    expect(selectedCells()).toHaveLength(9);
    expect(cell(ROW_C, 'note.budget').querySelector('[data-testid="base-grid-handle-end"]')).not.toBeNull();

    // The start handle moves the top-left corner; the bottom-right one stays where it was.
    await dragHandle('start', 1, 2, 6);
    expect(selectedCells()).toEqual([
      `base-cell-${ROW_B}-note.priority`,
      `base-cell-${ROW_B}-note.budget`,
      `base-cell-${ROW_C}-note.priority`,
      `base-cell-${ROW_C}-note.budget`,
    ]);
    expect(cell(ROW_B, 'note.priority').querySelector('[data-testid="base-grid-handle-start"]')).not.toBeNull();
    expect(screen.queryByTestId('base-cell-input')).toBeNull();
  });

  it('copies, clears and pastes the range from the bar, each as one undoable bases.saveCells step', async () => {
    const writeText = vi.fn(async (_text: string) => {});
    const readText = vi.fn(async () => 'Nowy\tPilny\r\nŚwieży\tŻaden\r\n');
    stubClipboard({ writeText, readText });
    const batches: BaseCellChange[][] = [];
    render(<Harness batches={batches} />);
    layoutGrid();
    await longPress(cell(ROW_A, 'note.status').querySelector('button')!, 0, 1);
    moveTo(1, 2);
    lift(1, 2);
    expect(selectedCells()).toHaveLength(4);

    fireEvent.click(screen.getByTestId('base-grid-bar-copy'));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith('W trakcie\tWysoki\nGotowe\tŚredni'));
    await waitFor(() => expect(screen.getByTestId('base-grid-live')).toHaveTextContent('4'));

    fireEvent.click(screen.getByTestId('base-grid-bar-clear'));
    await waitFor(() => expect(batches).toHaveLength(1));
    expect(batches[0]!.map((c) => `${c.rowPageId}|${c.property}=${c.value}`)).toEqual([
      `${ROW_A}|status=`,
      `${ROW_A}|priority=`,
      `${ROW_B}|status=`,
      `${ROW_B}|priority=`,
    ]);
    // The bar's clear is the grid's own: one toast offers to take back all four cells.
    const toast = useAppStore.getState().toasts.at(-1);
    expect(toast?.actionLabel).toBe('Cofnij');
    act(() => toast?.onAction?.());
    await waitFor(() => expect(batches).toHaveLength(2));
    expect(cell(ROW_B, 'note.priority')).toHaveTextContent('Średni');

    fireEvent.click(screen.getByTestId('base-grid-bar-paste'));
    await waitFor(() => expect(batches).toHaveLength(3));
    expect(readText).toHaveBeenCalled();
    expect(batches[2]!.map((c) => `${c.rowPageId}|${c.property}=${c.value}`)).toEqual([
      `${ROW_A}|status=Nowy`,
      `${ROW_A}|priority=Pilny`,
      `${ROW_B}|status=Świeży`,
      `${ROW_B}|priority=Żaden`,
    ]);
    expect(cell(ROW_B, 'note.status')).toHaveTextContent('Świeży');
    // The bar stays for the next action on the same range.
    expect(bar()).not.toBeNull();
    expect(selectedCells()).toHaveLength(4);
  });

  it('pastes the cells copied in this table when the system clipboard cannot be read', async () => {
    const batches: BaseCellChange[][] = [];
    render(<Harness batches={batches} />);
    layoutGrid();

    // Nothing copied yet and no clipboard: the bar says so and writes nothing.
    await longPress(cell(ROW_C, 'note.status').querySelector('button')!, 2, 1);
    lift(2, 1);
    fireEvent.click(screen.getByTestId('base-grid-bar-paste'));
    await waitFor(() =>
      expect(useAppStore.getState().toasts.some((t) => t.message.includes('schowka'))).toBe(true),
    );
    expect(batches).toEqual([]);

    stubClipboard({
      writeText: vi.fn(async () => {
        throw new Error('denied');
      }),
      readText: vi.fn(async () => {
        throw new Error('denied');
      }),
    });
    await longPress(cell(ROW_A, 'note.status').querySelector('button')!, 0, 1, 3);
    moveTo(0, 2, 3);
    lift(0, 2, 3);
    fireEvent.click(screen.getByTestId('base-grid-bar-copy'));
    await wait(0);

    await longPress(cell(ROW_C, 'note.status').querySelector('button')!, 2, 1, 4);
    lift(2, 1, 4);
    fireEvent.click(screen.getByTestId('base-grid-bar-paste'));
    await waitFor(() => expect(batches).toHaveLength(1));
    expect(batches[0]!.map((c) => `${c.rowPageId}|${c.property}=${c.value}`)).toEqual([
      `${ROW_C}|status=W trakcie`,
      `${ROW_C}|priority=Wysoki`,
    ]);
  });

  it('shows the bar for a mouse range without handles; keyboard ranges, Escape, Done and a tap outside leave it out', async () => {
    render(<Harness batches={[]} />);
    layoutGrid();

    // A keyboard range is the keyboard's: no bar.
    act(() => cell(ROW_A, 'note.status').focus());
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowRight', shiftKey: true });
    expect(selectedCells()).toHaveLength(2);
    expect(bar()).toBeNull();

    // Shift+click stretches it with the pointer: the bar comes, the handles are touch's only.
    const far = cell(ROW_C, 'note.budget').querySelector('button')!;
    fireEvent.mouseDown(far, { shiftKey: true, button: 0 });
    fireEvent.click(far, { shiftKey: true });
    expect(selectedCells()).toHaveLength(9);
    expect(bar()).not.toBeNull();
    expect(screen.queryByTestId('base-grid-handle-start')).toBeNull();
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    expect(bar()).toBeNull();

    // A mouse drag across cells selects their rectangle.
    const from = cell(ROW_A, 'note.status').querySelector('button')!;
    fireEvent(from, makePointerEvent('pointerdown', { pointerType: 'mouse', ...at(0, 1) }));
    fireEvent.mouseDown(from, { button: 0 });
    moveTo(1, 2, 1, 'mouse');
    lift(1, 2, 1, 'mouse');
    expect(selectedCells()).toHaveLength(4);
    expect(bar()).not.toBeNull();
    // A press outside the table and its bar dismisses the bar.
    fireEvent(document.body, makePointerEvent('pointerdown', { pointerType: 'mouse', pointerId: 9 }));
    expect(bar()).toBeNull();

    // Done ends a touch selection: the handles go, the cursor stays.
    await longPress(cell(ROW_B, 'note.priority').querySelector('button')!, 1, 2, 7);
    moveTo(2, 3, 7);
    lift(2, 3, 7);
    expect(selectedCells()).toHaveLength(4);
    fireEvent.click(screen.getByTestId('base-grid-bar-done'));
    expect(bar()).toBeNull();
    expect(screen.queryByTestId('base-grid-handle-end')).toBeNull();
    expect(selectedCells()).toEqual([`base-cell-${ROW_C}-note.budget`]);
  });
});
