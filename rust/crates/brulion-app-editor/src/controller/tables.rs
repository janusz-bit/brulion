//! Tables in the editor (`pagecontroller.cpp` "Tables", "Tables: sorting, filters, CSV" and the
//! table cells' token menus): a cell typed in (one undo step per cell while typing, Esc undoing
//! exactly that typing), rows and columns added, moved and removed, a column's alignment, sorting,
//! the view's filters (nothing written), a rectangle of cells copied / cut / cleared / pasted into,
//! CSV out (clipboard, a file with a BOM, the browser's download) and in (text, a file, the
//! browser's picker), and the token chips of a cell (`📅` and friends in a cell's text).
//!
//! Every edit is one undo step through `edit_body` (the rest of the page byte for byte, the
//! note's line endings kept); a table is written anew by [`brulion_calc::serialize_table`].
//!
//! # Differences
//!
//! * Positions in a cell (a chip's `from`/`to`, [`PageController::apply_table_cell_token`]) are
//!   byte offsets of the cell's text (R5).
//! * Copies and the paste of the clipboard read and write the clipboard directly: the clipboard's
//!   text flavour only, where the C++'s `clipboardText()` converts another application's HTML to
//!   Markdown first (`copyText()` / `clipboardText()` are the selection's; once that is in Rust,
//!   these use them).
//! * Files are the host's (R7): [`EditorHost::write_user_file`] for "Save as CSV…" (the URL as
//!   given; the C++ opens `QFile` itself), [`EditorHost::read_user_file`] for a CSV file,
//!   [`EditorHost::download_file`] and [`EditorHost::pick_file`] for the browser (the C++: under
//!   `Q_OS_WASM` only; here whichever host offers them). A pick's answer is
//!   [`crate::host::HostEvent::FilesPicked`].
//!
//! [`EditorHost::write_user_file`]: crate::host::EditorHost::write_user_file
//! [`EditorHost::read_user_file`]: crate::host::EditorHost::read_user_file
//! [`EditorHost::download_file`]: crate::host::EditorHost::download_file
//! [`EditorHost::pick_file`]: crate::host::EditorHost::pick_file

use std::collections::HashMap;

use brulion_calc::{
    SortOrder, TableAlign, TableModel, TableSortOptions, parse_table, serialize_table,
};
use brulion_dates::UiLocale;
use brulion_markdown::{TokenEditContext, Value};

use super::{ControllerEvent, EditCommand, PageController};
use crate::blocktext::{self, TokenChip};
use crate::clipboard::{self, ClipboardMode};
use crate::host::PickedFile;
use crate::tableio::{self, PasteTarget, TableCells};

/// Larger CSV files are not read (bytes).
pub const MAX_CSV_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// The tables' own state of a controller: the browser's pickers open for a CSV table (the
/// picker's ticket → the tracked block it inserts after).
#[derive(Debug, Default)]
pub(crate) struct TablesState {
    picks: HashMap<u64, i32>,
}

/// What a copy did (`copyText()`'s map, `{ok, text, reason}`; a read-only refusal is
/// `readOnlyResult()`: not ok, reason "readingMode").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyResult {
    pub ok: bool,
    pub text: String,
    /// "" | "noClipboard" (no clipboard, or one that did not take the text) | "readingMode".
    pub reason: &'static str,
}

/// What a paste into a table's cells did (`pasteTableCells()`'s map).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PasteCellsResult {
    /// Something was written (one undo step).
    pub ok: bool,
    pub cells: usize,
    pub rows_added: usize,
    pub columns_cut: usize,
    pub rows: usize,
    pub columns: usize,
    /// The pasted text was cut to the bounds.
    pub truncated: bool,
    /// Refused: the page is in reading mode.
    pub read_only: bool,
}

/// Where a CSV table went (`insertCsvTable()`'s map `{row, truncated}`; a read-only refusal also
/// has reason "readingMode").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CsvInsertResult {
    /// The row that got the caret; -1 when nothing was inserted.
    pub row: isize,
    pub truncated: bool,
    pub reason: &'static str,
}

impl CsvInsertResult {
    fn none() -> Self {
        CsvInsertResult {
            row: -1,
            truncated: false,
            reason: "",
        }
    }

    fn read_only() -> Self {
        CsvInsertResult {
            row: -1,
            truncated: false,
            reason: "readingMode",
        }
    }
}

/// A token chip of a table cell (`tableCellChip()`'s map): the chip of the cell's text (its range
/// in bytes of the cell) and, for a reminder, what the reminder dialog shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableCellChip {
    pub chip: TokenChip,
    /// A reminder's "YYYY-MM-DD HH:mm" (the default time when it has none).
    pub dialog_at: Option<String>,
    /// A reminder's context: the cell's text without tokens.
    pub context: Option<String>,
}

/// The text of a table cell (`table_row` -1 = the header); `None` when there is no such cell.
fn table_cell_text(body: &str, table_row: i32, column: i32) -> Option<String> {
    let model = parse_table(body)?;
    if column < 0 || column as usize >= model.header.len() {
        return None;
    }
    let c = column as usize;
    if table_row < 0 {
        return Some(model.header[c].clone());
    }
    let cells = model.rows.get(table_row as usize)?;
    Some(cells.get(c).cloned().unwrap_or_default())
}

/// Where the text of a table cell (`table_row` -1 = the header) is written in `body`: [from, to)
/// of its trimmed text between the pipes (`parse_table()`'s rows: the header, the delimiter row,
/// then the body rows); `None` when the row or the cell is not written.
fn table_cell_span(body: &str, table_row: i32, column: i32) -> Option<(usize, usize)> {
    let lines = brulion_text::split_lines(body);
    let header = lines
        .iter()
        .position(|l| !l.text.trim().is_empty())
        .unwrap_or(lines.len());
    let at = if table_row < 0 {
        header
    } else {
        header + 2 + table_row as usize
    };
    if column < 0 || at >= lines.len() {
        return None;
    }
    let line = lines[at].text;
    let begin = line.len() - line.trim_start().len();
    let end = line.trim_end().len().max(begin);
    // The cells between unescaped pipes (`\|` is text), without the empty ones outside outer pipes.
    let bytes = line.as_bytes();
    let mut cells = Vec::new();
    let mut start = begin;
    for i in begin..end {
        if bytes[i] == b'|' && (i == begin || bytes[i - 1] != b'\\') {
            cells.push((start, i));
            start = i + 1;
        }
    }
    cells.push((start, end));
    if cells.first().is_some_and(|(a, b)| a == b) {
        cells.remove(0);
    }
    if cells.last().is_some_and(|(a, b)| a == b) {
        cells.pop();
    }
    let &(from, to) = cells.get(column as usize)?;
    let cell = &line[from..to];
    let from = from + (cell.len() - cell.trim_start().len());
    let to = from + cell.trim().len();
    Some((lines[at].start + from, lines[at].start + to))
}

/// A new column's name: "Kolumna n" / "Column n" with the first n from the column count + 1 that
/// no column has yet (letter case aside: `[Kolumna 3]` names one column).
fn new_column_header(model: &TableModel, locale: UiLocale) -> String {
    let name = |n: usize| match locale {
        UiLocale::Polish => format!("Kolumna {n}"),
        _ => format!("Column {n}"),
    };
    let mut n = model.header.len() + 1;
    while model
        .header
        .iter()
        .any(|h| brulion_qt::eq_ignoring_case(h, &name(n)))
    {
        n += 1;
    }
    name(n)
}

/// `text` onto the clipboard (`copyText()`): not ok when there is nothing to copy, or no clipboard
/// took it (read back).
fn copy_to_clipboard(text: &str) -> CopyResult {
    let mut result = CopyResult {
        ok: !text.is_empty(),
        text: text.to_owned(),
        reason: "",
    };
    if text.is_empty() {
        return result;
    }
    let board = clipboard::clipboard();
    if let Some(b) = &board {
        b.set_text(text, ClipboardMode::Clipboard);
    }
    // Read back: a platform without a clipboard (or one that refused) must not be told "copied".
    if board.is_none_or(|b| b.text(ClipboardMode::Clipboard) != text) {
        result.ok = false;
        result.reason = "noClipboard";
    }
    result
}

/// The clipboard's text ("" without one; see the module docs).
fn clipboard_text() -> String {
    clipboard::clipboard()
        .and_then(|b| b.mime_data(ClipboardMode::Clipboard))
        .and_then(|m| m.text)
        .unwrap_or_default()
}

impl PageController {
    // --- Cells and structure ------------------------------------------------------------------

    /// The cell (`table_row` -1 = the header, `column`) of the table in `row` is now `value`.
    /// `typing`: the cell is being typed in — each change reaches the page at once, one undo step
    /// per cell while the typing goes on; else one step of its own.
    pub fn set_table_cell(
        &mut self,
        row: isize,
        table_row: i32,
        column: i32,
        value: &str,
        typing: bool,
    ) {
        if self.refuses_edit() || !self.valid_row(row) || column < 0 {
            return;
        }
        let r = row as usize;
        let Some(mut model) = parse_table(&self.model.document().at(r).body) else {
            return;
        };
        let c = column as usize;
        if c >= model.header.len() {
            return;
        }
        let cell = value.replace("\r\n", "\n");
        if table_row < 0 {
            model.header[c] = cell;
        } else {
            let Some(cells) = model.rows.get_mut(table_row as usize) else {
                return;
            };
            if cells.len() <= c {
                cells.resize(c + 1, String::new());
            }
            cells[c] = cell;
        }
        let body = serialize_table(&model);
        if !typing {
            self.edit_body(row, &body, -2);
            self.sync_model();
            return;
        }
        if body == self.model.document().at(r).body {
            return;
        }
        // Typing in a cell: one undo step per cell, like typing in a block.
        let uid = self.uid_at(row);
        let cell_at = (column, table_row);
        let continue_typing = self.typing_open
            && self.typing_uid == uid
            && self.typing_cell == cell_at
            && self.can_undo()
            && !self.can_redo();
        let before = self.model.document().version();
        let focus = self.current_focus();
        if !self.apply_op(|d| d.set_body(r, &body)).changed() {
            return;
        }
        let mut cmd = EditCommand::new(
            self.model.document().diff_from(&before),
            focus.clone(),
            focus,
            uid,
        );
        cmd.mergeable = continue_typing;
        self.push_step(cmd);
        self.typing_open = true;
        self.typing_uid = uid;
        self.typing_cell = cell_at;
        self.mark_dirty(0, true);
        self.sync_model();
    }

    /// Esc in a cell: the typing of exactly this cell (the step on top of the stack) is undone.
    pub fn cancel_table_cell(&mut self, row: isize, table_row: i32, column: i32) {
        if !self.valid_row(row) {
            return;
        }
        if self.typing_open
            && self.typing_uid == self.uid_at(row)
            && self.typing_cell == (column, table_row)
            && self.can_undo()
            && !self.can_redo()
        {
            self.undo();
        }
    }

    /// `edit` on the table of block `row`, written back when it says it changed something
    /// (refused in reading mode).
    fn edit_table(&mut self, row: isize, edit: impl FnOnce(&mut TableModel) -> bool) {
        if self.refuses_edit() || !self.valid_row(row) {
            return;
        }
        if let Some(mut model) = parse_table(&self.model.document().at(row as usize).body)
            && edit(&mut model)
        {
            self.edit_body(row, &serialize_table(&model), -2);
            self.sync_model();
        }
    }

    pub fn add_table_row(&mut self, row: isize) {
        self.edit_table(row, |m| {
            brulion_calc::insert_table_row(m, m.rows.len() as i32)
        });
    }

    pub fn add_table_column(&mut self, row: isize) {
        let locale = self.locale;
        self.edit_table(row, |m| {
            let header = new_column_header(m, locale);
            brulion_calc::insert_table_column(m, m.header.len() as i32, &header)
        });
    }

    pub fn remove_table_row(&mut self, row: isize, table_row: i32) {
        self.edit_table(row, |m| brulion_calc::remove_table_row(m, table_row));
    }

    pub fn insert_table_row(&mut self, row: isize, at: i32) {
        self.edit_table(row, |m| brulion_calc::insert_table_row(m, at));
    }

    pub fn move_table_row(&mut self, row: isize, from: i32, to: i32) {
        self.edit_table(row, |m| brulion_calc::move_table_row(m, from, to));
    }

    pub fn insert_table_column(&mut self, row: isize, at: i32) {
        let locale = self.locale;
        self.edit_table(row, |m| {
            let header = new_column_header(m, locale);
            brulion_calc::insert_table_column(m, at, &header)
        });
    }

    pub fn remove_table_column(&mut self, row: isize, column: i32) {
        self.edit_table(row, |m| brulion_calc::remove_table_column(m, column));
    }

    pub fn move_table_column(&mut self, row: isize, from: i32, to: i32) {
        self.edit_table(row, |m| brulion_calc::move_table_column(m, from, to));
    }

    /// A column's alignment: "left", "center", "right", anything else none. Nothing written when
    /// the column has it already.
    pub fn set_table_column_align(&mut self, row: isize, column: i32, align: &str) {
        self.edit_table(row, |m| {
            if column < 0 || column as usize >= m.aligns.len() {
                return false;
            }
            let chosen = match align {
                "left" => TableAlign::Left,
                "center" => TableAlign::Center,
                "right" => TableAlign::Right,
                _ => TableAlign::None,
            };
            if m.aligns[column as usize] == chosen {
                return false; // not even the table's layout changes
            }
            m.aligns[column as usize] = chosen;
            true
        });
    }

    // --- Sorting, filters, CSV ----------------------------------------------------------------

    /// The table's rows sorted by `column` (one undo step); false when nothing changed (no
    /// table, no such column, the rows in that order already).
    pub fn sort_table(&mut self, row: isize, column: i32, descending: bool) -> bool {
        if self.refuses_edit() || !self.valid_row(row) || column < 0 {
            return false;
        }
        let locale = self.locale;
        let options = TableSortOptions {
            locale,
            today: Some(self.today()),
        };
        let e = self.model.document().at(row as usize);
        let scope = brulion_calc::page_scope(&self.text(), Some(e.line), locale);
        let order = if descending {
            SortOrder::Descending
        } else {
            SortOrder::Ascending
        };
        let Some(sorted) =
            brulion_calc::sort_table_text(&e.body, column as usize, order, options, &scope)
        else {
            return false;
        };
        self.edit_body(row, &sorted, -2);
        self.sync_model();
        true
    }

    /// The filter of a column of the table in `row` (the view's state: nothing written).
    pub fn set_table_filter(&mut self, row: isize, column: i32, text: &str) {
        if self.valid_row(row) && column >= 0 {
            self.model
                .set_table_filter(row as usize, column as usize, text);
            self.sync_model();
        }
    }

    /// Show or hide the table's filter row (hiding clears the filters).
    pub fn set_table_filter_open(&mut self, row: isize, open: bool) {
        if self.valid_row(row) {
            self.model.set_table_filter_open(row as usize, open);
            self.sync_model();
        }
    }

    /// The table of `row` with its formulas evaluated in the page's scope.
    fn table_and_eval(&self, row: isize) -> Option<(TableModel, brulion_calc::TableEval)> {
        if !self.valid_row(row) {
            return None;
        }
        let e = self.model.document().at(row as usize);
        let model = parse_table(&e.body)?;
        let locale = self.locale;
        let eval = brulion_calc::evaluate_table(
            &model,
            locale,
            &brulion_calc::page_scope(&self.text(), Some(e.line), locale),
        );
        Some((model, eval))
    }

    /// The table of `row` as CSV ("" for no table).
    pub fn table_csv(&self, row: isize) -> String {
        self.table_and_eval(row)
            .map_or_else(String::new, |(m, eval)| {
                tableio::table_to_csv(&m, &eval, ',')
            })
    }

    /// The table's CSV onto the clipboard; whether the clipboard took it.
    pub fn copy_table_csv(&mut self, row: isize) -> bool {
        copy_to_clipboard(&self.table_csv(row)).ok
    }

    /// A rectangle of the table's cells as text: "markdown" a table of its own, else TSV.
    pub fn table_cells_text(
        &self,
        row: isize,
        rows: &[i32],
        first_column: i32,
        last_column: i32,
        format: &str,
    ) -> String {
        let Some((model, eval)) = self.table_and_eval(row) else {
            return String::new();
        };
        let cells = TableCells {
            rows: rows.to_vec(),
            first_column,
            last_column,
        };
        if format == "markdown" {
            tableio::table_cells_to_markdown(&model, &eval, &cells)
        } else {
            tableio::table_cells_to_tsv(&model, &eval, &cells)
        }
    }

    /// A rectangle of cells onto the clipboard ([`PageController::table_cells_text`]); `cut`
    /// empties them once copied (refused in reading mode).
    pub fn copy_table_cells(
        &mut self,
        row: isize,
        rows: &[i32],
        first_column: i32,
        last_column: i32,
        format: &str,
        cut: bool,
    ) -> CopyResult {
        if cut && self.refuses_edit() {
            return CopyResult {
                ok: false,
                text: String::new(),
                reason: "readingMode",
            };
        }
        let result =
            copy_to_clipboard(&self.table_cells_text(row, rows, first_column, last_column, format));
        if cut && result.ok {
            self.clear_table_cells(row, rows, first_column, last_column);
        }
        result
    }

    /// The rectangle's cells emptied (one undo step); how many had text.
    pub fn clear_table_cells(
        &mut self,
        row: isize,
        rows: &[i32],
        first_column: i32,
        last_column: i32,
    ) -> usize {
        if self.refuses_edit() || !self.valid_row(row) {
            return 0;
        }
        let Some(mut model) = parse_table(&self.model.document().at(row as usize).body) else {
            return 0;
        };
        let cleared = tableio::clear_table_cells(
            &mut model,
            &TableCells {
                rows: rows.to_vec(),
                first_column,
                last_column,
            },
        );
        if cleared > 0 {
            self.edit_body(row, &serialize_table(&model), -2);
            self.sync_model();
        }
        cleared
    }

    /// The cells a paste of `text` would fill (the grid's).
    pub fn pasted_cell_count(&self, text: &str) -> usize {
        tableio::parse_pasted_cells(text)
            .grid
            .iter()
            .map(Vec::len)
            .sum()
    }

    /// [`PageController::pasted_cell_count`] of the clipboard's text.
    pub fn clipboard_cell_count(&self) -> usize {
        self.pasted_cell_count(&clipboard_text())
    }

    /// [`PageController::paste_table_cells`] of the clipboard's text.
    pub fn paste_clipboard_cells(
        &mut self,
        row: isize,
        rows: &[i32],
        column: i32,
        selected_rows: i32,
        selected_columns: i32,
    ) -> PasteCellsResult {
        self.paste_table_cells(
            row,
            rows,
            column,
            selected_rows,
            selected_columns,
            &clipboard_text(),
        )
    }

    /// `text` (TSV, CSV, a Markdown table, a value) pasted into the table of `row` from the cell
    /// (`rows[0]`, `column`) on (one undo step; rows added below for the rest).
    pub fn paste_table_cells(
        &mut self,
        row: isize,
        rows: &[i32],
        column: i32,
        selected_rows: i32,
        selected_columns: i32,
        text: &str,
    ) -> PasteCellsResult {
        let mut result = PasteCellsResult::default();
        if self.refuses_edit() {
            result.read_only = true;
            return result;
        }
        if !self.valid_row(row) {
            return result;
        }
        let model = parse_table(&self.model.document().at(row as usize).body);
        let pasted = tableio::parse_pasted_cells(text);
        let Some(mut model) = model else {
            return result;
        };
        if pasted.grid.is_empty() {
            return result;
        }
        let target = PasteTarget {
            rows: rows.to_vec(),
            column,
            selected_rows,
            selected_columns,
        };
        let done = tableio::paste_table_cells(&mut model, &target, &pasted.grid);
        result.cells = done.cells;
        result.rows_added = done.rows_added;
        result.columns_cut = done.columns_cut;
        result.rows = done.rows;
        result.columns = done.columns;
        result.truncated = pasted.truncated;
        if !done.changed() {
            return result;
        }
        self.edit_body(row, &serialize_table(&model), -2);
        self.sync_model();
        result.ok = true;
        result
    }

    /// The name "Save as CSV…" suggests: the page's title as a file name, ".csv".
    pub fn table_csv_file_name(&self, _row: isize) -> String {
        let mut name =
            brulion_util::paths::sanitize_file_name(brulion_util::paths::page_title(self.path()));
        if name.is_empty() {
            name = if self.locale == UiLocale::Polish {
                "Tabela"
            } else {
                "Table"
            }
            .to_owned();
        }
        name + ".csv"
    }

    /// The table's CSV written to the file at `url` with a UTF-8 BOM (spreadsheets read UTF-8
    /// with it); whether it was written whole.
    pub fn save_table_csv(&self, row: isize, url: &str) -> bool {
        let csv = self.table_csv(row);
        if csv.is_empty() || url.is_empty() || !brulion_qurl::Url::new(url).is_valid() {
            return false;
        }
        let Some(host) = &self.host else { return false };
        let mut data = b"\xEF\xBB\xBF".to_vec();
        data.extend_from_slice(csv.as_bytes());
        host.write_user_file(url, &data)
    }

    /// The browser: the table's CSV (with a BOM) handed to the user as a download named
    /// [`PageController::table_csv_file_name`]. False elsewhere.
    pub fn download_table_csv(&self, row: isize) -> bool {
        let csv = self.table_csv(row);
        if csv.is_empty() {
            return false;
        }
        let Some(host) = &self.host else { return false };
        let mut data = b"\xEF\xBB\xBF".to_vec();
        data.extend_from_slice(csv.as_bytes());
        host.download_file(&data, &self.table_csv_file_name(row))
    }

    /// A table read from CSV text inserted after the top-level block of `row` (or in place of an
    /// empty `row`; the page's end for no row): the row that got the caret, -1 when the text held
    /// no table.
    pub fn insert_csv_table(&mut self, row: isize, text: &str) -> CsvInsertResult {
        if self.refuses_edit() {
            return CsvInsertResult::read_only();
        }
        let Some(table) = tableio::table_from_csv(text) else {
            return CsvInsertResult::none();
        };
        let at = if self.valid_row(row) {
            row
        } else {
            self.model.count() as isize - 1
        };
        let inserted = self.insert_markdown(at, &serialize_table(&table.model));
        CsvInsertResult {
            row: inserted,
            truncated: table.truncated,
            reason: "",
        }
    }

    /// [`PageController::insert_csv_table`] of the file at `url` (UTF-8, UTF-16 with a BOM, or
    /// windows-1250/1252); -1 when it cannot be read or is larger than [`MAX_CSV_FILE_BYTES`].
    pub fn insert_csv_file(&mut self, row: isize, url: &str) -> CsvInsertResult {
        if self.refuses_edit() {
            return CsvInsertResult::read_only();
        }
        let data = if url.is_empty() {
            None
        } else {
            self.host
                .as_ref()
                .and_then(|h| h.read_user_file(url, MAX_CSV_FILE_BYTES))
        };
        let Some(data) = data.filter(|d| d.len() as u64 <= MAX_CSV_FILE_BYTES) else {
            return CsvInsertResult::none();
        };
        self.insert_csv_table(row, &brulion_text::decode_text(&data))
    }

    /// The browser: its file picker for a CSV file, inserted after the block of `row` once picked
    /// ([`ControllerEvent::CsvTableInserted`] / [`ControllerEvent::CsvTableFailed`]). False
    /// elsewhere (no picker) and in reading mode.
    pub fn pick_csv_in_browser(&mut self, row: isize) -> bool {
        if self.refuses_edit() {
            return false;
        }
        let Some(host) = self.host.clone() else {
            return false;
        };
        let Some(ticket) = host.pick_file("CSV files (*.csv *.tsv *.txt)", MAX_CSV_FILE_BYTES)
        else {
            return false;
        };
        let handle = self.track_block(row); // the block may move or go while the picker is open
        self.tables.picks.insert(ticket, handle);
        true
    }

    /// The browser's picker of [`PageController::pick_csv_in_browser`] closed.
    pub(crate) fn on_files_picked(&mut self, ticket: u64, files: &[PickedFile]) {
        let Some(handle) = self.tables.picks.remove(&ticket) else {
            return;
        };
        let current = self.tracked_row(handle);
        self.untrack(handle);
        let Some(file) = files.first() else { return }; // cancelled
        let r = match &file.data {
            Some(data) => self.insert_csv_table(current, &brulion_text::decode_text(data)),
            None => CsvInsertResult::none(),
        };
        if r.row < 0 {
            self.emit(ControllerEvent::CsvTableFailed(file.name.clone()));
        } else {
            self.emit(ControllerEvent::CsvTableInserted {
                row: r.row,
                truncated: r.truncated,
            });
        }
    }

    // --- Token menus of cells -------------------------------------------------------------------

    /// What the token edits need besides the text (`tokenEditContext()`).
    fn cell_token_context(&self) -> TokenEditContext {
        let config = self.host_vault_config();
        TokenEditContext {
            today: self.today(),
            default_reminder_time: config.default_reminder_time,
            config,
        }
    }

    /// The chip of the token link `url` of a table cell's rendered text (`table_row` -1 = the
    /// header): `None` when it names no token there, and for a day link (a page link in a cell).
    pub fn table_cell_chip(
        &self,
        row: isize,
        table_row: i32,
        column: i32,
        url: &str,
    ) -> Option<TableCellChip> {
        if !self.valid_row(row) || url.starts_with("day:") {
            return None;
        }
        let cell = table_cell_text(
            &self.model.document().at(row as usize).body,
            table_row,
            column,
        )?;
        let config = self.host_vault_config();
        let chip = blocktext::token_chip(&cell, url, 0, false, &config)?;
        let mut out = TableCellChip {
            chip,
            dialog_at: None,
            context: None,
        };
        // What the reminder dialog shows (`addReminderDialogData()`).
        if out.chip.kind == "reminder" {
            let mut at = out.chip.at.clone().unwrap_or_default();
            if out.chip.time.as_deref().unwrap_or("").is_empty() {
                at.push(' ');
                at.push_str(&brulion_dates::clock_time(config.default_reminder_time));
            }
            out.dialog_at = Some(at);
            out.context = Some(brulion_qt::simplified(&brulion_markdown::strip_tokens(
                &cell,
            )));
        }
        Some(out)
    }

    /// A token menu's `action` on the token at [`from`, `to`) (bytes) of a table cell's text
    /// (`brulion_markdown::apply_token_action`). Like a hand edit: only the cell's text changes in
    /// the row as written when the row still reads the same with it; else the table is written
    /// anew. False when nothing changed.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_table_cell_token(
        &mut self,
        row: isize,
        table_row: i32,
        column: i32,
        from: usize,
        to: usize,
        action: &str,
        a: &Value,
        b: &Value,
    ) -> bool {
        if self.refuses_edit() || !self.valid_row(row) {
            return false;
        }
        let body = self.model.document().at(row as usize).body.clone();
        let Some(cell) = table_cell_text(&body, table_row, column) else {
            return false;
        };
        let edited = brulion_markdown::apply_token_action(
            &cell,
            from,
            to,
            action,
            a,
            b,
            &self.cell_token_context(),
        );
        if edited == cell {
            return false;
        }
        let escaped = |text: &str| text.replace('|', "\\|");
        if let Some((from, to)) = table_cell_span(&body, table_row, column)
            && body[from..to] == escaped(&cell)
        {
            let spliced = format!("{}{}{}", &body[..from], escaped(&edited), &body[to..]);
            let mut expected = parse_table(&body);
            if let Some(m) = &mut expected {
                let c = column as usize;
                let slot = if table_row < 0 {
                    m.header.get_mut(c)
                } else {
                    m.rows
                        .get_mut(table_row as usize)
                        .and_then(|r| r.get_mut(c))
                };
                if let Some(slot) = slot {
                    *slot = edited.trim().to_owned();
                }
            }
            if expected.is_some() && parse_table(&spliced) == expected {
                self.edit_body(row, &spliced, -2);
                self.sync_model();
                return true;
            }
        }
        self.set_table_cell(row, table_row, column, &edited, false);
        true
    }
}
