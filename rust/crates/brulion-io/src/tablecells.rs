//! A rectangle of cells of one Markdown table — copied as TSV or as a Markdown table, cleared, and
//! filled from pasted text (docs/UI.md "Tables": the cell selection, Ctrl+C / Ctrl+X / Ctrl+V /
//! Delete). Pure functions over [`TableModel`]: the editor writes the model back with
//! `replace_table` / `serialize_table`, so line endings and untouched text are kept
//! (`tablecells.h`).
//!
//! Copy: a formula cell is its result ([`TableEval`]), as in the CSV export; other cells their text
//! as written (Markdown kept), `<br>` a line break. TSV: one record per line, fields joined by
//! tabs, a field with a tab, a quote or a line break quoted (`"` doubled) as spreadsheets do; one
//! cell is just its text. The Markdown copy is a table of its own: the header of the columns and
//! the rows (a selection that starts at the header row has it, one that does not still names its
//! columns), with the alignments of the columns.
//! Paste: the text is a Markdown table (its delimiter row left out), TSV (tabs), CSV (detected
//! separator, several records) or lines/one value; read as RFC 4180 with the bounds of
//! `tablecsv`; cells are trimmed, and in TSV/CSV a value starting with `=` is escaped (`\=`) so it
//! stays text, as the CSV import does (a single value and a Markdown table are written as they
//! are).

use brulion_calc::{TableAlign, TableEval, TableModel, parse_table, serialize_table};
use brulion_util::strings::{cut_length, utf16_len};

use crate::csv::parse_csv;
use crate::tablecsv::{
    MAX_CSV_CELL_LENGTH, MAX_CSV_COLUMNS, MAX_CSV_ROWS, MAX_CSV_TEXT_LENGTH, detect_csv_separator,
    plain_cell,
};

/// A rectangle of a table as it is shown: `rows` are the body rows (indexes into
/// [`TableModel::rows`], -1 the header row) in display order — hidden (filtered) rows are left out
/// by the caller —, `first_column`..=`last_column` the columns.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableCells {
    pub rows: Vec<i32>,
    pub first_column: i32,
    pub last_column: i32,
}

/// Pasted text as a grid of cells (the records, each with its fields); empty when the text is
/// empty. Bounded by [`MAX_CSV_ROWS`] (+1), [`MAX_CSV_COLUMNS`] and [`MAX_CSV_CELL_LENGTH`];
/// `truncated` says that something was cut.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PastedCells {
    pub grid: Vec<Vec<String>>,
    pub truncated: bool,
}

/// Where a paste goes: the top-left cell is (`rows[0]`, `column`); `rows` are the rows from there
/// down, in display order (-1, the header, only first). `selected_rows` × `selected_columns` is
/// the selection the paste was made over (1 × 1 for a single cell).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteTarget {
    pub rows: Vec<i32>,
    pub column: i32,
    pub selected_rows: i32,
    pub selected_columns: i32,
}

impl Default for PasteTarget {
    fn default() -> Self {
        PasteTarget {
            rows: Vec::new(),
            column: 0,
            selected_rows: 1,
            selected_columns: 1,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PasteResult {
    /// Cells whose text changed.
    pub cells: i32,
    /// Rows appended below the last one for the rest of the grid.
    pub rows_added: i32,
    /// Columns of the grid that did not fit (tables get no columns from a paste).
    pub columns_cut: i32,
    /// The rectangle the paste filled: rows (those appended included) …
    pub rows: i32,
    /// … and columns, from the top-left cell.
    pub columns: i32,
}

impl PasteResult {
    pub fn changed(&self) -> bool {
        self.cells > 0 || self.rows_added > 0
    }
}

/// Cell (r, c) of the model to write (r -1 the header); a short row grows to it.
fn cell_ref(model: &mut TableModel, r: i32, c: usize) -> &mut String {
    if r < 0 {
        return &mut model.header[c];
    }
    let row = &mut model.rows[r as usize];
    while row.len() <= c {
        row.push(String::new());
    }
    &mut row[c]
}

fn valid_column(model: &TableModel, c: i32) -> bool {
    c >= 0 && (c as usize) < model.header.len()
}

/// The text of cell (r, c) (r -1 the header): a formula's result, else the text as written ("" past
/// the end of a short row).
fn shown_cell(model: &TableModel, eval: &TableEval, r: i32, c: usize) -> String {
    if r < 0 {
        return model.header.get(c).cloned().unwrap_or_default();
    }
    let Some(row) = model.rows.get(r as usize) else {
        return String::new();
    };
    let text = row.get(c).cloned().unwrap_or_default();
    let trimmed = text.trim();
    if trimmed.starts_with('=')
        && !trimmed[1..].trim().is_empty()
        && let Some(Some(value)) = eval.values.get(r as usize).and_then(|values| values.get(c))
    {
        return value.clone();
    }
    text
}

/// The valid part of a rectangle: its rows that exist and its columns clamped; `None` when empty.
fn clamp(model: &TableModel, cells: &TableCells) -> Option<(Vec<i32>, usize, usize)> {
    let first = cells.first_column.max(0);
    let last = cells.last_column.min(model.header.len() as i32 - 1);
    let rows: Vec<i32> = cells
        .rows
        .iter()
        .copied()
        .filter(|r| (-1..model.rows.len() as i32).contains(r))
        .collect();
    if rows.is_empty() || first > last {
        return None;
    }
    Some((rows, first as usize, last as usize))
}

fn tsv_field(text: &str) -> String {
    if !text.contains(['\t', '\n', '\r', '"']) {
        return text.to_owned();
    }
    format!("\"{}\"", text.replace('"', "\"\""))
}

fn cut(value: &str, truncated: &mut bool) -> String {
    let mut value = value.trim().replace("\r\n", "\n").replace('\r', "\n");
    if utf16_len(&value) > MAX_CSV_CELL_LENGTH {
        value.truncate(cut_length(&value, MAX_CSV_CELL_LENGTH - 1));
        value.push('…');
        *truncated = true;
    }
    value
}

/// The rectangle's cells as TSV (see above). Empty when the rectangle names no cell.
pub fn table_cells_to_tsv(model: &TableModel, eval: &TableEval, cells: &TableCells) -> String {
    let Some((rows, first, last)) = clamp(model, cells) else {
        return String::new();
    };
    let records: Vec<Vec<String>> = rows
        .iter()
        .map(|&r| {
            (first..=last)
                .map(|c| plain_cell(&shown_cell(model, eval, r, c)))
                .collect()
        })
        .collect();
    records_to_tsv(&records)
}

/// Records of fields (each a cell's plain text) as TSV, quoted as above; one cell is its text.
pub fn records_to_tsv<S: AsRef<str>>(records: &[Vec<S>]) -> String {
    if let [record] = records
        && let [field] = record.as_slice()
    {
        return field.as_ref().to_owned(); // one cell: its text
    }
    records
        .iter()
        .map(|record| {
            record
                .iter()
                .map(|f| tsv_field(f.as_ref()))
                .collect::<Vec<_>>()
                .join("\t")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The rectangle as a Markdown table (`serialize_table`). Empty when it names no cell.
pub fn table_cells_to_markdown(model: &TableModel, eval: &TableEval, cells: &TableCells) -> String {
    let Some((rows, first, last)) = clamp(model, cells) else {
        return String::new();
    };
    let mut out = TableModel::default();
    for (c, name) in model.header.iter().enumerate().take(last + 1).skip(first) {
        out.header.push(name.clone());
        out.aligns
            .push(model.aligns.get(c).copied().unwrap_or(TableAlign::None));
    }
    for &r in &rows {
        if r < 0 {
            continue; // the header is the table's own
        }
        out.rows.push(
            (first..=last)
                .map(|c| shown_cell(model, eval, r, c))
                .collect(),
        );
    }
    serialize_table(&out)
}

/// Pasted text as a grid of cells.
pub fn parse_pasted_cells(text: &str) -> PastedCells {
    let mut out = PastedCells::default();
    if utf16_len(text) > MAX_CSV_TEXT_LENGTH {
        out.truncated = true;
        return out;
    }
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    if text.is_empty() {
        return out;
    }
    let mut escape_formulas = true;
    let as_table = if text.contains('|') {
        parse_table(text)
    } else {
        None
    };
    let mut records: Vec<Vec<String>> = if let Some(table) = as_table {
        escape_formulas = false;
        let mut records = vec![table.header];
        records.extend(table.rows);
        records
    } else if text.contains('\t') {
        parse_csv(text, '\t')
    } else if text.contains('\n') || text.contains('\r') {
        parse_csv(text, detect_csv_separator(text))
    } else {
        escape_formulas = false;
        vec![vec![text.to_owned()]]
    };
    if records.len() > MAX_CSV_ROWS + 1 {
        records.truncate(MAX_CSV_ROWS + 1);
        out.truncated = true;
    }
    for record in &mut records {
        if record.len() > MAX_CSV_COLUMNS {
            record.truncate(MAX_CSV_COLUMNS);
            out.truncated = true;
        }
        for field in record.iter_mut() {
            *field = cut(field, &mut out.truncated);
            if escape_formulas && field.starts_with('=') {
                field.insert(0, '\\');
            }
        }
    }
    out.grid = records;
    out
}

/// Write `grid` into `model` from the target's top-left cell on. One value over a bigger
/// selection fills all of it. Rows the grid needs below the last row are appended (at most
/// [`MAX_CSV_ROWS`] of them); columns past the table's last one are left out.
pub fn paste_table_cells(
    model: &mut TableModel,
    target: &PasteTarget,
    grid: &[Vec<String>],
) -> PasteResult {
    let mut result = PasteResult::default();
    let columns = model.header.len() as i32;
    if grid.is_empty() || target.rows.is_empty() || !valid_column(model, target.column) {
        return result;
    }
    let grid_columns = grid.iter().map(Vec::len).max().unwrap_or(0) as i32;
    if grid_columns == 0 {
        return result;
    }
    let target_rows = target.rows.len() as i32;
    let fill = grid.len() == 1
        && grid_columns == 1
        && (target.selected_rows > 1 || target.selected_columns > 1);
    let row_count = if fill {
        target.selected_rows.max(1).min(target_rows)
    } else {
        grid.len() as i32
    };
    let available = columns - target.column;
    let column_count = if fill {
        target.selected_columns.max(1).min(available)
    } else {
        grid_columns.min(available)
    };
    result.columns_cut = if fill {
        0
    } else {
        (grid_columns - available).max(0)
    };
    // The rows the paste writes: those of the target, then new ones below the table's last.
    let added = (row_count - target_rows).clamp(0, MAX_CSV_ROWS as i32);
    let mut rows: Vec<i32> = target
        .rows
        .iter()
        .take(row_count as usize)
        .copied()
        .collect();
    for _ in 0..added {
        model.rows.push(vec![String::new(); columns as usize]);
        rows.push(model.rows.len() as i32 - 1);
    }
    result.rows_added = added;
    result.rows = rows.len() as i32;
    result.columns = column_count;
    for (i, &r) in rows.iter().enumerate() {
        if r < -1 || r >= model.rows.len() as i32 || (r == -1 && i > 0) {
            continue;
        }
        for j in 0..column_count {
            let c = (target.column + j) as usize;
            let value: String = if fill {
                grid[0][0].clone()
            } else {
                grid[i].get(j as usize).cloned().unwrap_or_default()
            };
            let cell = cell_ref(model, r, c);
            if *cell != value {
                *cell = value;
                result.cells += 1;
            }
        }
    }
    result
}

/// Empty the rectangle's cells; how many had text.
pub fn clear_table_cells(model: &mut TableModel, cells: &TableCells) -> i32 {
    let Some((rows, first, last)) = clamp(model, cells) else {
        return 0;
    };
    let mut changed = 0;
    for r in rows {
        for c in first..=last {
            let cell = cell_ref(model, r, c);
            if !cell.is_empty() {
                cell.clear();
                changed += 1;
            }
        }
    }
    changed
}
