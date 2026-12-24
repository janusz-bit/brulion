import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type RichBaseBlock,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { flushActiveEdits, unsavedTexts } from '@/shell/draftFlush';
import { useAppStore } from '@/store/appStore';
import { BaseBlockRenderer, BasesView } from './BasesView';
import {
  checkboxValueFromText,
  encodeTsv,
  gridRange,
  isPrintableGridKey,
  moveGridPos,
  parseTsv,
  planGridPaste,
  tabGridPos,
} from './basesGrid';

const ROW_A = 'Projekty/Remont łazienki.md';
const ROW_B = 'Projekty/Zażółć gęślą jaźń.md';
const ROW_C = 'Projekty/Ogród.md';

function cellOf(text: string, pageId?: string) {
  return { text, empty: text === '', markdown: text, error: false, ...(pageId ? { pageId } : {}) };
}

/** Name (a link, not editable) · Status · Priority · Budget (number) · Sum (a formula, not
 * editable) · Done (checkbox). */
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

interface SaveCall {
  rowPageId: string;
  property: string;
  value: string;
  valueType?: string;
}

/** The block with one saved value put into its cell, as a re-evaluation would return it. */
function applySave(block: RichBaseBlock, call: SaveCall): RichBaseBlock {
  return {
    ...block,
    rows: block.rows.map((row) =>
      row.path !== call.rowPageId
        ? row
        : {
            ...row,
            cells: row.cells.map((cell, idx) =>
              block.columns[idx]?.property === call.property
                ? { ...cell, text: call.value, markdown: call.value, empty: call.value === '' }
                : cell,
            ),
          },
    ),
  };
}

/** The renderer over a block that takes each saved cell, like the views that host it. */
function Harness({
  saves,
  refuse,
  onOpenPage,
}: {
  saves: SaveCall[];
  refuse?: (call: SaveCall) => boolean;
  onOpenPage?: (pageId: string) => void;
}) {
  const [block, setBlock] = useState(makeBlock);
  return (
    <BaseBlockRenderer
      block={block}
      onOpenPage={onOpenPage}
      onCellSave={async (rowPageId, property, value, valueType) => {
        const call = { rowPageId, property, value, valueType };
        saves.push(call);
        if (refuse?.(call)) throw new Error('refused');
        setBlock((prev) => applySave(prev, call));
      }}
    />
  );
}

function cell(rowPath: string, colId: string): HTMLElement {
  return screen.getByTestId(`base-cell-${rowPath}-${colId}`);
}

function cursorCell(): HTMLElement | null {
  return document.querySelector<HTMLElement>('.base-table [data-cursor="true"]');
}

function selectedCells(): string[] {
  return Array.from(
    document.querySelectorAll<HTMLElement>('.base-table [role="gridcell"][aria-selected="true"]'),
  ).map((el) => el.getAttribute('data-testid') ?? '');
}

/** Presses a key on the focused element; `false` when a handler took it (`preventDefault`). */
function press(key: string, init: KeyboardEventInit = {}): boolean {
  const target = document.activeElement ?? document.body;
  return fireEvent.keyDown(target, { key, ...init });
}

function focusCell(rowPath: string, colId: string): HTMLElement {
  const el = cell(rowPath, colId);
  act(() => el.focus());
  return el;
}

function copyFromFocus(): string | undefined {
  const data = new Map<string, string>();
  fireEvent.copy(document.activeElement ?? document.body, {
    clipboardData: {
      setData: (type: string, value: string) => data.set(type, value),
      getData: (type: string) => data.get(type) ?? '',
    },
  });
  return data.get('text/plain');
}

function pasteIntoFocus(text: string): void {
  fireEvent.paste(document.activeElement ?? document.body, {
    clipboardData: {
      getData: (type: string) => (type === 'text/plain' || type === 'text' ? text : ''),
      setData: () => {},
    },
  });
}

describe('Bases grid helpers', () => {
  it('moves the cursor inside the grid and stops at its edges', () => {
    const size = { rows: 3, cols: 4 };
    expect(moveGridPos({ row: 0, col: 0 }, 'ArrowUp', size)).toEqual({ row: 0, col: 0 });
    expect(moveGridPos({ row: 0, col: 0 }, 'ArrowLeft', size)).toEqual({ row: 0, col: 0 });
    expect(moveGridPos({ row: 2, col: 3 }, 'ArrowDown', size)).toEqual({ row: 2, col: 3 });
    expect(moveGridPos({ row: 2, col: 3 }, 'ArrowRight', size)).toEqual({ row: 2, col: 3 });
    expect(moveGridPos({ row: 1, col: 2 }, 'Home', size)).toEqual({ row: 1, col: 0 });
    expect(moveGridPos({ row: 1, col: 2 }, 'End', size)).toEqual({ row: 1, col: 3 });
    expect(moveGridPos({ row: 1, col: 2 }, 'GridStart', size)).toEqual({ row: 0, col: 0 });
    expect(moveGridPos({ row: 1, col: 2 }, 'GridEnd', size)).toEqual({ row: 2, col: 3 });
  });

  it('wraps Tab across rows and gives the key back at the grid ends', () => {
    const size = { rows: 2, cols: 3 };
    expect(tabGridPos({ row: 0, col: 2 }, false, size)).toEqual({ row: 1, col: 0 });
    expect(tabGridPos({ row: 1, col: 0 }, true, size)).toEqual({ row: 0, col: 2 });
    expect(tabGridPos({ row: 1, col: 2 }, false, size)).toBeNull();
    expect(tabGridPos({ row: 0, col: 0 }, true, size)).toBeNull();
    expect(tabGridPos({ row: 0, col: 0 }, false, { rows: 0, cols: 0 })).toBeNull();
  });

  it('writes and reads tab-separated text, Polish letters and awkward fields included', () => {
    expect(encodeTsv([['Zażółć gęślą jaźń', 'ĄĆĘŁŃÓŚŹŻ'], ['ąćęłńóśźż', '']])).toBe(
      'Zażółć gęślą jaźń\tĄĆĘŁŃÓŚŹŻ\nąćęłńóśźż\t',
    );
    expect(encodeTsv([['sam']])).toBe('sam');
    // A tab, a line break or an opening quote would break the grid apart: such a field is quoted.
    const awkward = [['a\tb', 'wiersz 1\nwiersz 2'], ['"cytat"', 'w środku "cudzysłów"']];
    const text = encodeTsv(awkward);
    expect(text).toBe('"a\tb"\t"wiersz 1\nwiersz 2"\n"""cytat"""\tw środku "cudzysłów"');
    expect(parseTsv(text)).toEqual(awkward);

    expect(parseTsv('')).toEqual([]);
    expect(parseTsv('ą\tć\r\nę\tł\r\n')).toEqual([['ą', 'ć'], ['ę', 'ł']]);
    expect(parseTsv('ń\ró')).toEqual([['ń'], ['ó']]);
    expect(parseTsv('a\t\n\tb\n')).toEqual([['a', ''], ['', 'b']]);
    // A blank line in the middle is a row; only the last line break is a terminator.
    expect(parseTsv('a\n\nb')).toEqual([['a'], [''], ['b']]);
    // A quote that never closes, or one followed by more text, is taken as written.
    expect(parseTsv('"otwarty\tb')).toEqual([['"otwarty', 'b']]);
    expect(parseTsv('"a"b\tc')).toEqual([['"a"b', 'c']]);
  });

  it('plans a paste from the top-left of the selection and never past the grid', () => {
    const size = { rows: 3, cols: 3 };
    const at = (row: number, col: number) => gridRange({ row, col }, { row, col });
    expect(planGridPaste([['a', 'b'], ['c', 'd']], at(1, 1), size)).toEqual([
      { row: 1, col: 1, value: 'a' },
      { row: 1, col: 2, value: 'b' },
      { row: 2, col: 1, value: 'c' },
      { row: 2, col: 2, value: 'd' },
    ]);
    // Cut off at the right and bottom edges.
    expect(planGridPaste([['a', 'b'], ['c', 'd']], at(2, 2), size)).toEqual([
      { row: 2, col: 2, value: 'a' },
    ]);
    // One value fills the selection.
    expect(
      planGridPaste([['x']], gridRange({ row: 0, col: 0 }, { row: 1, col: 1 }), size).map(
        (c) => `${c.row}:${c.col}=${c.value}`,
      ),
    ).toEqual(['0:0=x', '0:1=x', '1:0=x', '1:1=x']);
    // A ragged block leaves the cells past a short row alone.
    expect(planGridPaste([['a', 'b'], ['c']], at(0, 0), size)).toEqual([
      { row: 0, col: 0, value: 'a' },
      { row: 0, col: 1, value: 'b' },
      { row: 1, col: 0, value: 'c' },
    ]);
    expect(planGridPaste([], at(0, 0), size)).toEqual([]);
  });

  it('reads checkbox values and printable keys', () => {
    expect(checkboxValueFromText(' TRUE ')).toBe('true');
    expect(checkboxValueFromText('false')).toBe('false');
    expect(checkboxValueFromText('')).toBe('false');
    expect(checkboxValueFromText('może')).toBeNull();

    const key = (k: string, mods: Partial<Record<'ctrlKey' | 'metaKey' | 'altKey', boolean>> = {}) =>
      isPrintableGridKey({ key: k, ctrlKey: false, metaKey: false, altKey: false, ...mods });
    expect(key('a')).toBe(true);
    expect(key('ż')).toBe(true);
    expect(key('Enter')).toBe(false);
    expect(key('c', { ctrlKey: true })).toBe(false);
    expect(key('v', { metaKey: true })).toBe(false);
    // AltGr on Windows is Ctrl+Alt; Option on macOS types the Polish letters.
    expect(key('ą', { ctrlKey: true, altKey: true })).toBe(true);
    expect(key('ą', { altKey: true })).toBe(true);
    expect(key('a', { altKey: true })).toBe(false);
  });
});

describe('Bases table keyboard grid', () => {
  beforeEach(() => {
    useAppStore.setState({ language: 'pl', toasts: [] });
  });

  afterEach(() => {
    cleanup();
    useAppStore.setState({ toasts: [] });
    vi.restoreAllMocks();
  });

  it('is an ARIA grid with one tab stop', () => {
    render(<Harness saves={[]} />);
    const grid = screen.getByRole('grid');
    expect(grid).toHaveClass('base-table');
    expect(grid).toHaveAttribute('aria-multiselectable', 'true');
    expect(screen.getAllByRole('columnheader')).toHaveLength(6);
    // The header row and the three rows of data.
    expect(screen.getAllByRole('row')).toHaveLength(4);
    const cells = screen.getAllByRole('gridcell');
    expect(cells).toHaveLength(18);
    // Roving tabindex: the first cell is the grid's one tab stop until the cursor moves.
    expect(cells.filter((el) => el.tabIndex === 0)).toEqual([cell(ROW_A, 'file.name')]);
    expect(cells.every((el) => el.tabIndex === 0 || el.tabIndex === -1)).toBe(true);
    // Nothing inside a cell is a tab stop of its own.
    expect(grid.querySelectorAll('tbody button:not([tabindex="-1"])')).toHaveLength(0);
    expect(grid.querySelectorAll('tbody input:not([tabindex="-1"])')).toHaveLength(0);
    expect(selectedCells()).toEqual([]);
    expect(cell(ROW_A, 'formula.sum')).toHaveAttribute('aria-readonly', 'true');
    expect(cell(ROW_A, 'note.status')).not.toHaveAttribute('aria-readonly', 'true');

    fireEvent.click(screen.getAllByRole('columnheader')[1]!.querySelector('button')!);
    expect(screen.getAllByRole('columnheader')[1]).toHaveAttribute('aria-sort', 'ascending');
    expect(screen.getAllByRole('columnheader')[0]).toHaveAttribute('aria-sort', 'none');
  });

  it('moves the cell cursor with the arrows, Home, End and Tab', () => {
    render(<Harness saves={[]} />);
    focusCell(ROW_A, 'file.name');
    expect(cursorCell()).toBe(cell(ROW_A, 'file.name'));
    expect(selectedCells()).toEqual([`base-cell-${ROW_A}-file.name`]);

    expect(press('ArrowRight')).toBe(false);
    expect(cursorCell()).toBe(cell(ROW_A, 'note.status'));
    expect(document.activeElement).toBe(cell(ROW_A, 'note.status'));
    expect(cell(ROW_A, 'note.status').tabIndex).toBe(0);
    expect(cell(ROW_A, 'file.name').tabIndex).toBe(-1);

    press('ArrowDown');
    expect(document.activeElement).toBe(cell(ROW_B, 'note.status'));
    press('ArrowLeft');
    expect(document.activeElement).toBe(cell(ROW_B, 'file.name'));
    // The left edge holds the cursor.
    press('ArrowLeft');
    expect(document.activeElement).toBe(cell(ROW_B, 'file.name'));
    press('ArrowUp');
    press('ArrowUp');
    expect(document.activeElement).toBe(cell(ROW_A, 'file.name'));

    press('End');
    expect(document.activeElement).toBe(cell(ROW_A, 'note.done'));
    press('Home');
    expect(document.activeElement).toBe(cell(ROW_A, 'file.name'));
    press('End', { ctrlKey: true });
    expect(document.activeElement).toBe(cell(ROW_C, 'note.done'));
    press('ArrowDown');
    press('ArrowRight');
    expect(document.activeElement).toBe(cell(ROW_C, 'note.done'));
    press('Home', { ctrlKey: true });
    expect(document.activeElement).toBe(cell(ROW_A, 'file.name'));

    // Tab walks the row and wraps to the next one; Shift+Tab walks back.
    press('End');
    expect(press('Tab')).toBe(false);
    expect(document.activeElement).toBe(cell(ROW_B, 'file.name'));
    expect(press('Tab', { shiftKey: true })).toBe(false);
    expect(document.activeElement).toBe(cell(ROW_A, 'note.done'));

    // At the grid's two ends Tab is the browser's again: the grid is no keyboard trap.
    press('Home', { ctrlKey: true });
    expect(press('Tab', { shiftKey: true })).toBe(true);
    press('End', { ctrlKey: true });
    expect(press('Tab')).toBe(true);
    expect(selectedCells()).toEqual([`base-cell-${ROW_C}-note.done`]);
  });

  it('selects a rectangle with Shift+Arrow and Shift+click, and Escape drops it', () => {
    render(<Harness saves={[]} />);
    focusCell(ROW_A, 'note.status');
    press('ArrowRight', { shiftKey: true });
    press('ArrowDown', { shiftKey: true });
    expect(document.activeElement).toBe(cell(ROW_B, 'note.priority'));
    expect(selectedCells()).toEqual([
      `base-cell-${ROW_A}-note.status`,
      `base-cell-${ROW_A}-note.priority`,
      `base-cell-${ROW_B}-note.status`,
      `base-cell-${ROW_B}-note.priority`,
    ]);
    for (const id of selectedCells()) {
      expect(screen.getByTestId(id)).toHaveClass('bv-grid-cell--selected');
    }
    expect(cell(ROW_C, 'note.status')).not.toHaveClass('bv-grid-cell--selected');
    expect(cell(ROW_C, 'note.status')).toHaveAttribute('aria-selected', 'false');

    // Shrinking works from the same anchor.
    press('ArrowUp', { shiftKey: true });
    expect(selectedCells()).toEqual([
      `base-cell-${ROW_A}-note.status`,
      `base-cell-${ROW_A}-note.priority`,
    ]);

    // Escape keeps the cursor and drops the rest; a second Escape is not the grid's.
    expect(press('Escape')).toBe(false);
    expect(selectedCells()).toEqual([`base-cell-${ROW_A}-note.priority`]);
    expect(cell(ROW_A, 'note.priority')).not.toHaveClass('bv-grid-cell--selected');
    expect(press('Escape')).toBe(true);

    // A plain arrow starts over from the cursor.
    press('ArrowDown', { shiftKey: true });
    press('ArrowLeft');
    expect(selectedCells()).toEqual([`base-cell-${ROW_B}-note.status`]);

    // Shift+click stretches the selection from the cursor to the clicked cell, without editing.
    const far = cell(ROW_C, 'note.budget');
    fireEvent.mouseDown(far.querySelector('button')!, { shiftKey: true, button: 0 });
    fireEvent.click(far.querySelector('button')!, { shiftKey: true });
    expect(screen.queryByTestId('base-cell-input')).toBeNull();
    expect(selectedCells()).toHaveLength(6);
    expect(document.activeElement).toBe(far);

    // Ctrl+A takes the whole grid.
    press('a', { ctrlKey: true });
    expect(selectedCells()).toHaveLength(18);
  });

  it('edits with Enter, F2 and a typed character; Escape cancels and the cursor stays', async () => {
    const saves: SaveCall[] = [];
    const opened: string[] = [];
    render(<Harness saves={saves} onOpenPage={(id) => opened.push(id)} />);

    focusCell(ROW_A, 'note.status');
    expect(press('Enter')).toBe(false);
    let input = screen.getByTestId('base-cell-input') as HTMLInputElement;
    expect(input.value).toBe('W trakcie');
    expect(document.activeElement).toBe(input);
    fireEvent.change(input, { target: { value: 'Porzucone' } });
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(screen.queryByTestId('base-cell-input')).toBeNull();
    expect(document.activeElement).toBe(cell(ROW_A, 'note.status'));
    expect(cell(ROW_A, 'note.status')).toHaveTextContent('W trakcie');
    expect(saves).toEqual([]);

    // F2 opens the same cell again; Enter saves and gives the focus back to the cell.
    press('F2');
    input = screen.getByTestId('base-cell-input') as HTMLInputElement;
    fireEvent.change(input, { target: { value: 'Zakończone — źdźbło' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(cell(ROW_A, 'note.status')).toHaveTextContent('Zakończone — źdźbło'));
    expect(saves).toEqual([
      { rowPageId: ROW_A, property: 'status', value: 'Zakończone — źdźbło', valueType: 'text' },
    ]);
    await waitFor(() => expect(document.activeElement).toBe(cell(ROW_A, 'note.status')));

    // Arrow keys inside the editor are the text field's own.
    press('Enter');
    input = screen.getByTestId('base-cell-input') as HTMLInputElement;
    fireEvent.keyDown(input, { key: 'ArrowRight' });
    fireEvent.keyDown(input, { key: 'Delete' });
    expect(screen.getByTestId('base-cell-input')).toBe(input);
    // An edit that changes nothing writes nothing.
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(screen.queryByTestId('base-cell-input')).toBeNull();
    expect(saves).toHaveLength(1);

    // A typed character replaces the value and opens the editor with it.
    press('ArrowRight');
    expect(press('ż')).toBe(false);
    input = screen.getByTestId('base-cell-input') as HTMLInputElement;
    expect(input.value).toBe('ż');
    // Tab saves and goes on to the next cell.
    fireEvent.change(input, { target: { value: 'żółty' } });
    expect(fireEvent.keyDown(input, { key: 'Tab' })).toBe(false);
    await waitFor(() => expect(cell(ROW_A, 'note.priority')).toHaveTextContent('żółty'));
    await waitFor(() => expect(document.activeElement).toBe(cell(ROW_A, 'note.budget')));
    expect(saves[1]).toEqual({
      rowPageId: ROW_A,
      property: 'priority',
      value: 'żółty',
      valueType: 'text',
    });

    // Cells that are not editable stay closed: the formula ignores Enter, F2 and typing.
    focusCell(ROW_A, 'formula.sum');
    press('Enter');
    press('F2');
    press('7');
    expect(screen.queryByTestId('base-cell-input')).toBeNull();
    // Enter on the name opens its note; Space and Enter tick a checkbox.
    focusCell(ROW_B, 'file.name');
    press('Enter');
    expect(opened).toEqual([ROW_B]);
    focusCell(ROW_A, 'note.done');
    press(' ');
    await waitFor(() =>
      expect(cell(ROW_A, 'note.done').querySelector<HTMLInputElement>('input')!.checked).toBe(true),
    );
    expect(saves[2]).toEqual({
      rowPageId: ROW_A,
      property: 'done',
      value: 'true',
      valueType: 'checkbox',
    });
    expect(saves).toHaveLength(3);
  });

  it('saves the open cell when the window asks for what is typed, and leaves it open', async () => {
    const saves: SaveCall[] = [];
    let isRefused = true;
    render(<Harness saves={saves} refuse={() => isRefused} />);
    expect(flushActiveEdits()).toEqual([]);
    focusCell(ROW_A, 'note.status');
    press('Enter');
    const input = screen.getByTestId<HTMLInputElement>('base-cell-input');
    expect(unsavedTexts()).toEqual([]);
    fireEvent.change(input, { target: { value: 'Zakończone — źdźbło' } });
    expect(unsavedTexts()).toEqual(['Zakończone — źdźbło']);

    // Refused, it is still what is typed there.
    await act(async () => void (await Promise.all(flushActiveEdits())));
    expect(saves).toHaveLength(1);
    expect(unsavedTexts()).toEqual(['Zakończone — źdźbło']);

    isRefused = false;
    await act(async () => void (await Promise.all(flushActiveEdits())));
    expect(saves[1]).toEqual({
      rowPageId: ROW_A,
      property: 'status',
      value: 'Zakończone — źdźbło',
      valueType: 'text',
    });
    expect(unsavedTexts()).toEqual([]);
    expect(flushActiveEdits()).toEqual([]);
    expect(screen.getByTestId('base-cell-input')).toBe(input);
    expect(input).toHaveValue('Zakończone — źdźbło');
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(cell(ROW_A, 'note.status')).toHaveTextContent('Zakończone — źdźbło'));
    expect(saves).toHaveLength(2);
  });

  it('keeps the open cell while the notebook of its window is not open', async () => {
    const saves: SaveCall[] = [];
    render(<Harness saves={saves} />);
    focusCell(ROW_A, 'note.status');
    press('Enter');
    const input = screen.getByTestId<HTMLInputElement>('base-cell-input');
    fireEvent.change(input, { target: { value: 'żółty' } });
    act(() => useAppStore.setState({ notebookIsAway: true }));
    fireEvent.blur(input);
    await act(async () => void (await Promise.all(flushActiveEdits())));
    expect(saves).toEqual([]);
    expect(unsavedTexts()).toEqual(['żółty']);

    act(() => useAppStore.setState({ notebookIsAway: false }));
    await act(async () => void (await Promise.all(flushActiveEdits())));
    expect(saves).toHaveLength(1);
    expect(unsavedTexts()).toEqual([]);
  });

  it('copies the cell or the selected rectangle as tab-separated text', () => {
    render(<Harness saves={[]} />);
    focusCell(ROW_B, 'file.name');
    expect(copyFromFocus()).toBe('Zażółć gęślą jaźń');

    press('ArrowRight', { shiftKey: true });
    press('ArrowRight', { shiftKey: true });
    press('ArrowDown', { shiftKey: true });
    expect(copyFromFocus()).toBe('Zażółć gęślą jaźń\tGotowe\tŚredni\nOgród\tWstrzymane\tNiski');
    expect(screen.getByTestId('base-grid-live')).toHaveTextContent('6');

    // Inside the cell editor, copying is the text field's own.
    focusCell(ROW_A, 'note.status');
    press('Enter');
    const data = { setData: vi.fn(), getData: () => '' };
    const notTaken = fireEvent.copy(screen.getByTestId('base-cell-input'), { clipboardData: data });
    expect(notTaken).toBe(true);
    expect(data.setData).not.toHaveBeenCalled();
  });

  it('pastes a block over the editable cells and undoes it in one step', async () => {
    const saves: SaveCall[] = [];
    render(<Harness saves={saves} />);
    focusCell(ROW_A, 'note.status');

    // Status · Priority · Budget · Sum (a formula: skipped) · Done, over two rows.
    pasteIntoFocus('Nowy\tPilny\t77\t999\ttrue\r\nŚwieży\tŻaden\t88\t999\tfalse\r\n');
    await waitFor(() => expect(saves).toHaveLength(8));
    expect(saves.map((s) => `${s.rowPageId}|${s.property}=${s.value}`)).toEqual([
      `${ROW_A}|status=Nowy`,
      `${ROW_A}|priority=Pilny`,
      `${ROW_A}|budget=77`,
      `${ROW_A}|done=true`,
      `${ROW_B}|status=Świeży`,
      `${ROW_B}|priority=Żaden`,
      `${ROW_B}|budget=88`,
      `${ROW_B}|done=false`,
    ]);
    expect(saves[2]!.valueType).toBe('number');
    expect(saves[3]!.valueType).toBe('checkbox');
    expect(cell(ROW_A, 'note.status')).toHaveTextContent('Nowy');
    expect(cell(ROW_B, 'note.priority')).toHaveTextContent('Żaden');
    expect(cell(ROW_A, 'formula.sum')).toHaveTextContent('12100');
    expect(cell(ROW_C, 'note.status')).toHaveTextContent('Wstrzymane');
    // The pasted rectangle is the selection, and the grid still has the focus.
    expect(selectedCells()).toHaveLength(10);
    await waitFor(() => expect(document.activeElement).toBe(cell(ROW_A, 'note.status')));
    // The paste says how much it changed and offers its undo.
    const toast = useAppStore.getState().toasts.at(-1);
    expect(toast?.message).toContain('8');
    expect(toast?.actionLabel).toBe('Cofnij');

    // One Ctrl+Z puts every pasted cell back.
    saves.length = 0;
    expect(press('z', { ctrlKey: true })).toBe(false);
    await waitFor(() => expect(saves).toHaveLength(8));
    expect(cell(ROW_A, 'note.status')).toHaveTextContent('W trakcie');
    expect(cell(ROW_A, 'note.priority')).toHaveTextContent('Wysoki');
    expect(cell(ROW_A, 'note.budget')).toHaveTextContent('12000');
    expect(cell(ROW_B, 'note.status')).toHaveTextContent('Gotowe');
    expect(cell(ROW_B, 'note.priority')).toHaveTextContent('Średni');
    expect(cell(ROW_B, 'note.budget')).toHaveTextContent('400');
    expect(cell(ROW_A, 'note.done').querySelector<HTMLInputElement>('input')!.checked).toBe(false);
    expect(cell(ROW_B, 'note.done').querySelector<HTMLInputElement>('input')!.checked).toBe(true);
    await waitFor(() => expect(document.activeElement).toBe(cell(ROW_A, 'note.status')));

    // Nothing is left to undo; redo brings the paste back in one step as well.
    saves.length = 0;
    press('z', { ctrlKey: true });
    await act(async () => {
      await Promise.resolve();
    });
    expect(saves).toEqual([]);
    press('z', { ctrlKey: true, shiftKey: true });
    await waitFor(() => expect(saves).toHaveLength(8));
    expect(cell(ROW_B, 'note.status')).toHaveTextContent('Świeży');
    expect(cell(ROW_A, 'note.budget')).toHaveTextContent('77');

    // The toast's action is the same undo.
    saves.length = 0;
    act(() => toast?.onAction?.());
    await waitFor(() => expect(saves).toHaveLength(8));
    expect(cell(ROW_B, 'note.status')).toHaveTextContent('Gotowe');
  });

  it('fills the selection with a single pasted value and keeps what a cell refuses out of the undo', async () => {
    const saves: SaveCall[] = [];
    render(<Harness saves={saves} refuse={(c) => c.property === 'budget' && c.value === 'ósemka'} />);
    focusCell(ROW_A, 'note.priority');
    press('ArrowRight', { shiftKey: true });
    press('ArrowDown', { shiftKey: true });
    pasteIntoFocus('ósemka');
    await waitFor(() => expect(saves).toHaveLength(4));
    expect(cell(ROW_A, 'note.priority')).toHaveTextContent('ósemka');
    expect(cell(ROW_B, 'note.priority')).toHaveTextContent('ósemka');
    // The number column refused the text: those cells keep their values and are marked.
    expect(cell(ROW_A, 'note.budget')).toHaveTextContent('12000');
    expect(cell(ROW_A, 'note.budget')).toHaveClass('bv-cell--error');
    expect(cell(ROW_B, 'note.budget')).toHaveClass('bv-cell--error');
    expect(useAppStore.getState().toasts.some((toast) => toast.tone === 'danger')).toBe(true);

    saves.length = 0;
    press('z', { ctrlKey: true });
    await waitFor(() => expect(saves).toHaveLength(2));
    expect(saves.map((s) => s.property)).toEqual(['priority', 'priority']);
    expect(cell(ROW_A, 'note.priority')).toHaveTextContent('Wysoki');
    expect(cell(ROW_B, 'note.priority')).toHaveTextContent('Średni');
  });

  it('clears the selected editable cells with Delete and restores them with one undo', async () => {
    const saves: SaveCall[] = [];
    render(<Harness saves={saves} />);
    // Name (not editable) · Status · Priority, over all three rows.
    focusCell(ROW_A, 'file.name');
    press('ArrowRight', { shiftKey: true });
    press('ArrowRight', { shiftKey: true });
    press('ArrowDown', { shiftKey: true });
    press('ArrowDown', { shiftKey: true });
    expect(press('Delete')).toBe(false);
    await waitFor(() => expect(saves).toHaveLength(6));
    expect(saves.every((s) => s.value === '')).toBe(true);
    expect(saves.some((s) => s.property === 'file.name')).toBe(false);
    expect(cell(ROW_A, 'file.name')).toHaveTextContent('Remont łazienki');
    expect(cell(ROW_C, 'note.status')).not.toHaveTextContent('Wstrzymane');
    expect(cell(ROW_C, 'note.budget')).toHaveTextContent('3500');

    // Clearing what is already empty writes nothing.
    saves.length = 0;
    press('Backspace');
    await act(async () => {
      await Promise.resolve();
    });
    expect(saves).toEqual([]);

    press('z', { ctrlKey: true });
    await waitFor(() => expect(saves).toHaveLength(6));
    expect(cell(ROW_A, 'note.status')).toHaveTextContent('W trakcie');
    expect(cell(ROW_B, 'note.priority')).toHaveTextContent('Średni');
    expect(cell(ROW_C, 'note.status')).toHaveTextContent('Wstrzymane');
    expect(cell(ROW_C, 'note.priority')).toHaveTextContent('Niski');

    // Cut is a copy and a clear, undone the same way.
    saves.length = 0;
    focusCell(ROW_B, 'note.status');
    const data = new Map<string, string>();
    fireEvent.cut(document.activeElement!, {
      clipboardData: { setData: (type: string, v: string) => data.set(type, v), getData: () => '' },
    });
    expect(data.get('text/plain')).toBe('Gotowe');
    await waitFor(() => expect(saves).toEqual([
      { rowPageId: ROW_B, property: 'status', value: '', valueType: 'text' },
    ]));
    press('y', { ctrlKey: true });
    await act(async () => {
      await Promise.resolve();
    });
    expect(saves).toHaveLength(1);
    press('z', { metaKey: true });
    await waitFor(() => expect(cell(ROW_B, 'note.status')).toHaveTextContent('Gotowe'));
  });

  it('keeps the cursor on its row when the rows are sorted, and inside the grid when rows go', () => {
    render(<Harness saves={[]} />);
    focusCell(ROW_C, 'note.budget');
    expect(cursorCell()).toBe(cell(ROW_C, 'note.budget'));
    // Sorting by budget moves the row; the cursor goes with it.
    fireEvent.change(screen.getByTestId('base-sort-select'), { target: { value: '3' } });
    expect(cursorCell()).toBe(cell(ROW_C, 'note.budget'));
    expect(cell(ROW_C, 'note.budget').tabIndex).toBe(0);
    // Filtering the row away leaves the cursor on a cell that is still there.
    fireEvent.change(screen.getByTestId('base-quick-search'), { target: { value: 'remont' } });
    expect(cursorCell()).toBe(cell(ROW_A, 'note.budget'));
    expect(screen.getAllByRole('gridcell').filter((el) => el.tabIndex === 0)).toHaveLength(1);
  });

  it('BasesView writes paste, cut, clear, and undo as one bases.saveCells RPC and one bases.evaluate', async () => {
    const baseTransport = createMockTransport({ language: 'pl' });
    const calls: Array<{ method: string; params: unknown }> = [];
    let block = makeBlock();
    const transport: RpcTransport = {
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        calls.push({ method, params });
        if (method === 'bases.list') {
          return {
            bases: [{ path: 'Projekty.base', name: 'Projekty', viewCount: 1, updatedAt: 'teraz' }],
          } as unknown as RpcResult<M>;
        }
        if (method === 'bases.evaluate') {
          return { path: 'Projekty.base', yaml: 'views:\n  - type: table\n', result: block } as unknown as RpcResult<M>;
        }
        if (method === 'bases.saveCells') {
          const p = params as RpcParams<'bases.saveCells'>;
          const modified = new Set<string>();
          const results = p.cells.map((c, index) => {
            if (c.value === 'odmowa') {
              return {
                index,
                rowPageId: c.rowPageId,
                property: c.property,
                ok: false,
                error: 'refused',
              };
            }
            block = applySave(block, {
              rowPageId: c.rowPageId,
              property: c.property,
              value: c.value ?? '',
            });
            modified.add(c.rowPageId);
            return { index, rowPageId: c.rowPageId, property: c.property, ok: true };
          });
          const savedCount = results.filter((r) => r.ok).length;
          return {
            ok: savedCount === results.length,
            results,
            savedCount,
            refusedCount: results.length - savedCount,
            modifiedPages: modified.size,
          } as unknown as RpcResult<M>;
        }
        if (method === 'bases.save') {
          const p = params as RpcParams<'bases.save'>;
          if (p.rowPageId && p.property) {
            if (p.value === 'odmowa') throw new Error('refused');
            block = applySave(block, {
              rowPageId: p.rowPageId,
              property: p.property,
              value: p.value ?? '',
            });
          }
          return { ok: true } as unknown as RpcResult<M>;
        }
        return baseTransport.call(method, params);
      },
      subscribe: baseTransport.subscribe.bind(baseTransport),
    };
    const client = new BrulionClient(transport);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    render(<BasesView />);
    await screen.findByRole('grid');

    // 1. Multi-cell paste (4 cells, 1 refused): 1 bases.saveCells RPC, 0 bases.save RPCs, 1 evaluate.
    focusCell(ROW_A, 'note.status');
    calls.length = 0;
    pasteIntoFocus('Ćma\tŁoś\nodmowa\tŹrebię');
    await waitFor(() => expect(cell(ROW_B, 'note.priority')).toHaveTextContent('Źrebię'));
    expect(calls.filter((c) => c.method === 'bases.save')).toHaveLength(0);
    const pasteBatch = calls.filter((c) => c.method === 'bases.saveCells');
    expect(pasteBatch).toHaveLength(1);
    expect(
      (pasteBatch[0]?.params as RpcParams<'bases.saveCells'> | undefined)?.cells.map((c) => c.value),
    ).toEqual(['Ćma', 'Łoś', 'odmowa', 'Źrebię']);
    expect(calls.filter((c) => c.method === 'bases.evaluate')).toHaveLength(1);
    expect(cell(ROW_A, 'note.status')).toHaveTextContent('Ćma');
    // The refused cell keeps its value, is marked, and stays out of the undo.
    expect(cell(ROW_B, 'note.status')).toHaveTextContent('Gotowe');
    expect(cell(ROW_B, 'note.status')).toHaveClass('bv-cell--error');

    // 2. Undo (3 cells): 1 bases.saveCells RPC, 0 bases.save RPCs, 1 evaluate.
    calls.length = 0;
    await waitFor(() => expect(document.activeElement).toBe(cell(ROW_A, 'note.status')));
    press('z', { ctrlKey: true });
    await waitFor(() => expect(cell(ROW_A, 'note.status')).toHaveTextContent('W trakcie'));
    expect(calls.filter((c) => c.method === 'bases.save')).toHaveLength(0);
    const undoBatch = calls.filter((c) => c.method === 'bases.saveCells');
    expect(undoBatch).toHaveLength(1);
    expect((undoBatch[0]?.params as RpcParams<'bases.saveCells'> | undefined)?.cells).toHaveLength(3);
    expect(calls.filter((c) => c.method === 'bases.evaluate')).toHaveLength(1);
    expect(cell(ROW_A, 'note.priority')).toHaveTextContent('Wysoki');
    expect(cell(ROW_B, 'note.priority')).toHaveTextContent('Średni');

    // 3. Multi-cell clear (Delete over 2x2 selection): 1 bases.saveCells RPC, 0 bases.save RPCs.
    focusCell(ROW_A, 'note.status');
    press('Escape');
    press('ArrowRight', { shiftKey: true });
    press('ArrowDown', { shiftKey: true });
    calls.length = 0;
    press('Delete');
    await waitFor(() => expect(cell(ROW_B, 'note.priority')).toHaveTextContent('—'));
    expect(calls.filter((c) => c.method === 'bases.save')).toHaveLength(0);
    const clearBatch = calls.filter((c) => c.method === 'bases.saveCells');
    expect(clearBatch).toHaveLength(1);
    expect((clearBatch[0]?.params as RpcParams<'bases.saveCells'> | undefined)?.cells).toHaveLength(4);
    expect(calls.filter((c) => c.method === 'bases.evaluate')).toHaveLength(1);

    // 4. Undo clear, then multi-cell cut (Ctrl+X / cut event): 1 bases.saveCells RPC, 0 bases.save RPCs.
    press('z', { ctrlKey: true });
    await waitFor(() => expect(cell(ROW_A, 'note.status')).toHaveTextContent('W trakcie'));
    focusCell(ROW_A, 'note.status');
    press('Escape');
    press('ArrowRight', { shiftKey: true });
    press('ArrowDown', { shiftKey: true });
    calls.length = 0;
    fireEvent.cut(document.activeElement ?? document.body, {
      clipboardData: {
        setData: () => {},
        getData: () => '',
      },
    });
    await waitFor(() => expect(cell(ROW_A, 'note.status')).toHaveTextContent('—'));
    expect(calls.filter((c) => c.method === 'bases.save')).toHaveLength(0);
    const cutBatch = calls.filter((c) => c.method === 'bases.saveCells');
    expect(cutBatch).toHaveLength(1);
    expect((cutBatch[0]?.params as RpcParams<'bases.saveCells'> | undefined)?.cells).toHaveLength(4);
    expect(calls.filter((c) => c.method === 'bases.evaluate')).toHaveLength(1);
  });
});
