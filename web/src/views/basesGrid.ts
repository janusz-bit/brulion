/**
 * The Bases table as a keyboard grid: where the cell cursor goes for a key, the rectangle a
 * selection covers, and the text a range is copied as and pasted from. Pure functions — the view
 * (`BasesView.tsx`) owns the state, the focus and the saves.
 */

/** A cell by its place in the grid as drawn: the row among the shown rows, the column among the
 * shown columns. */
export interface GridPos {
  row: number;
  col: number;
}

/** A rectangle of cells, both ends included. */
export interface GridRange {
  top: number;
  left: number;
  bottom: number;
  right: number;
}

/** The size of the grid as drawn. */
export interface GridSize {
  rows: number;
  cols: number;
}

export type GridMoveKey =
  | 'ArrowUp'
  | 'ArrowDown'
  | 'ArrowLeft'
  | 'ArrowRight'
  | 'Home'
  | 'End'
  | 'GridStart'
  | 'GridEnd';

/** The rectangle between the selection's anchor and the cursor. */
export function gridRange(anchor: GridPos, cursor: GridPos): GridRange {
  return {
    top: Math.min(anchor.row, cursor.row),
    left: Math.min(anchor.col, cursor.col),
    bottom: Math.max(anchor.row, cursor.row),
    right: Math.max(anchor.col, cursor.col),
  };
}

export function gridRangeContains(range: GridRange, pos: GridPos): boolean {
  return (
    pos.row >= range.top && pos.row <= range.bottom && pos.col >= range.left && pos.col <= range.right
  );
}

export function gridRangeCellCount(range: GridRange): number {
  return (range.bottom - range.top + 1) * (range.right - range.left + 1);
}

/** `pos` held inside the grid; `null` for a grid with nothing in it. */
export function clampGridPos(pos: GridPos, size: GridSize): GridPos | null {
  if (size.rows <= 0 || size.cols <= 0) return null;
  return {
    row: Math.min(Math.max(pos.row, 0), size.rows - 1),
    col: Math.min(Math.max(pos.col, 0), size.cols - 1),
  };
}

/** Where a movement key takes the cursor. It stops at the grid's edges. */
export function moveGridPos(pos: GridPos, key: GridMoveKey, size: GridSize): GridPos {
  const lastRow = Math.max(0, size.rows - 1);
  const lastCol = Math.max(0, size.cols - 1);
  switch (key) {
    case 'ArrowUp':
      return { row: Math.max(0, pos.row - 1), col: pos.col };
    case 'ArrowDown':
      return { row: Math.min(lastRow, pos.row + 1), col: pos.col };
    case 'ArrowLeft':
      return { row: pos.row, col: Math.max(0, pos.col - 1) };
    case 'ArrowRight':
      return { row: pos.row, col: Math.min(lastCol, pos.col + 1) };
    case 'Home':
      return { row: pos.row, col: 0 };
    case 'End':
      return { row: pos.row, col: lastCol };
    case 'GridStart':
      return { row: 0, col: 0 };
    case 'GridEnd':
      return { row: lastRow, col: lastCol };
  }
}

/**
 * Where Tab (`backwards`: Shift+Tab) takes the cursor: the next cell of the row, then the first
 * cell of the next row. `null` past the grid's last (first) cell — there the key is left to the
 * browser, so that it moves the focus out of the grid and the grid is no keyboard trap.
 */
export function tabGridPos(pos: GridPos, backwards: boolean, size: GridSize): GridPos | null {
  if (size.rows <= 0 || size.cols <= 0) return null;
  if (backwards) {
    if (pos.col > 0) return { row: pos.row, col: pos.col - 1 };
    if (pos.row > 0) return { row: pos.row - 1, col: size.cols - 1 };
    return null;
  }
  if (pos.col < size.cols - 1) return { row: pos.row, col: pos.col + 1 };
  if (pos.row < size.rows - 1) return { row: pos.row + 1, col: 0 };
  return null;
}

function encodeTsvField(value: string): string {
  // A field holding a tab or a line break — or opening with a quote, which a spreadsheet would
  // read as the start of a quoted field — is quoted the way spreadsheets write one.
  if (/[\t\r\n]/.test(value) || value.startsWith('"')) {
    return `"${value.replaceAll('"', '""')}"`;
  }
  return value;
}

/**
 * Rows of cells as tab-separated text: a tab between columns, a line feed between rows, no line
 * break after the last row (a single cell is copied as its bare text).
 */
export function encodeTsv(rows: readonly (readonly string[])[]): string {
  return rows.map((row) => row.map(encodeTsvField).join('\t')).join('\n');
}

/**
 * Tab-separated text as rows of cells. Rows end with LF, CR LF or CR; one line break at the very
 * end closes the last row instead of opening an empty one (spreadsheets write it). A field that
 * opens with a quote runs to its closing quote and may hold tabs, line breaks and doubled quotes;
 * without a closing quote it is taken as written.
 */
export function parseTsv(text: string): string[][] {
  if (text === '') return [];
  const rows: string[][] = [];
  let row: string[] = [];
  let i = 0;
  const n = text.length;
  for (;;) {
    let field = '';
    let quoted = false;
    if (text[i] === '"') {
      let j = i + 1;
      let buf = '';
      let closed = false;
      while (j < n) {
        const ch = text[j]!;
        if (ch === '"') {
          if (text[j + 1] === '"') {
            buf += '"';
            j += 2;
            continue;
          }
          closed = true;
          j += 1;
          break;
        }
        buf += ch;
        j += 1;
      }
      const next = text[j];
      if (closed && (j >= n || next === '\t' || next === '\n' || next === '\r')) {
        field = buf;
        i = j;
        quoted = true;
      }
    }
    if (!quoted) {
      const start = i;
      while (i < n) {
        const ch = text[i]!;
        if (ch === '\t' || ch === '\n' || ch === '\r') break;
        i += 1;
      }
      field = text.slice(start, i);
    }
    row.push(field);
    if (i >= n) {
      rows.push(row);
      break;
    }
    const sep = text[i]!;
    if (sep === '\t') {
      i += 1;
      continue;
    }
    i += sep === '\r' && text[i + 1] === '\n' ? 2 : 1;
    rows.push(row);
    row = [];
    if (i >= n) break;
  }
  return rows;
}

/** One cell a paste writes: its place in the grid and the text it gets. */
export interface GridPasteCell extends GridPos {
  value: string;
}

/**
 * The cells a paste of `matrix` covers. It starts at the selection's top-left cell and runs as far
 * as the pasted block and the grid go — nothing is written past the grid's edge. A single pasted
 * value fills the whole selection; a block that the selection is a whole multiple of is repeated
 * over it, as spreadsheets do.
 */
export function planGridPaste(
  matrix: readonly (readonly string[])[],
  selection: GridRange,
  size: GridSize,
): GridPasteCell[] {
  const srcRows = matrix.length;
  const srcCols = matrix.reduce((max, r) => Math.max(max, r.length), 0);
  if (srcRows === 0 || srcCols === 0) return [];
  const selRows = selection.bottom - selection.top + 1;
  const selCols = selection.right - selection.left + 1;
  const tiles = selRows % srcRows === 0 && selCols % srcCols === 0;
  const outRows = tiles ? selRows : srcRows;
  const outCols = tiles ? selCols : srcCols;
  const cells: GridPasteCell[] = [];
  for (let r = 0; r < outRows; r += 1) {
    const row = selection.top + r;
    if (row >= size.rows) break;
    const srcRow = matrix[r % srcRows]!;
    for (let c = 0; c < outCols; c += 1) {
      const col = selection.left + c;
      if (col >= size.cols) break;
      const srcCol = c % srcCols;
      // A short row of a ragged block leaves the cells past its end alone.
      if (srcCol >= srcRow.length) continue;
      cells.push({ row, col, value: srcRow[srcCol]! });
    }
  }
  return cells;
}

/**
 * What a checkbox cell takes from pasted text: `'true'`, `'false'`, or `null` for text that is
 * neither (the cell is then left alone).
 */
export function checkboxValueFromText(text: string): 'true' | 'false' | null {
  const v = text.trim().toLowerCase();
  if (v === 'true' || v === '1' || v === 'yes' || v === 'x' || v === '✓' || v === '☑') return 'true';
  if (v === '' || v === 'false' || v === '0' || v === 'no' || v === '☐') return 'false';
  return null;
}

/** The modifier and key state a key press is judged by (a DOM or a React keyboard event). */
export interface GridKeyLike {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
}

/**
 * Whether a key press types a character — the press that starts editing a cell with it. A
 * shortcut (Ctrl or Cmd with a letter, Alt with a letter) does not; AltGr does, which Windows
 * reports as Ctrl+Alt (`ą` on a Polish keyboard), and so does Option on macOS when it gives a
 * letter of its own (`ą` there too).
 */
export function isPrintableGridKey(event: GridKeyLike): boolean {
  if (Array.from(event.key).length !== 1 || event.metaKey) return false;
  if (event.ctrlKey !== event.altKey) {
    return event.altKey && !event.ctrlKey && event.key.charCodeAt(0) > 127;
  }
  return true;
}
