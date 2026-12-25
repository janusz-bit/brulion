//! PageController: where a piece of the page's text is shown, and replacing pieces of it — the
//! find bar's side of the controller (`pagecontroller_find.cpp`; [`crate::notefind::NoteFind`],
//! docs/UI.md "Find and replace").
//!
//! Positions are byte offsets: of [`PageController::text`] for what is located or replaced, of
//! the row's edit text for where it is shown (R5).

use std::ops::Range;

use super::{Focus, PageController};
use crate::blocktext::BlockView;

/// Where a range of [`PageController::text`] is shown (`PageController::TextLocation`): its row
/// and range in that row's edit text; `editable` false when the block's inline editor cannot
/// select it (a list or task marker, a fence line, a table: the row alone is known).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextLocation {
    /// -1: nowhere (outside the text, or a line no block has).
    pub row: isize,
    /// Bytes of the row's edit text; -1 unless `editable`.
    pub from: isize,
    pub to: isize,
    pub editable: bool,
    /// A match in a table's cell: its row (-1 the header, 0… the body's rows as written) and
    /// column; `cell_row` -2 elsewhere (the find bar marks the cell, not the whole table).
    pub cell_row: isize,
    pub cell_column: isize,
}

impl Default for TextLocation {
    fn default() -> Self {
        TextLocation {
            row: -1,
            from: -1,
            to: -1,
            editable: false,
            cell_row: -2,
            cell_column: -1,
        }
    }
}

/// Offset of each line's first byte (a line ends with "\n", "\r\n" or a lone "\r").
fn line_starts(text: &str) -> Vec<usize> {
    let b = text.as_bytes();
    let mut starts = vec![0];
    for i in 0..b.len() {
        if b[i] == b'\n' || (b[i] == b'\r' && (i + 1 == b.len() || b[i + 1] != b'\n')) {
            starts.push(i + 1);
        }
    }
    starts
}

/// The end of the line starting at `start`, without its terminator.
fn line_end(text: &str, start: usize) -> usize {
    text[start..]
        .find(['\n', '\r'])
        .map_or(text.len(), |i| start + i)
}

impl PageController {
    /// Offset in [`PageController::text`] of the first line of `row` (0 for an invalid row).
    pub fn text_offset_of_row(&self, row: isize) -> usize {
        if !self.valid_row(row) {
            return 0;
        }
        let current = self.text();
        let starts = line_starts(&current);
        let line = self.model.document().at(row as usize).line;
        starts.get(line).copied().unwrap_or(current.len())
    }

    /// Where `[start, start + length)` of [`PageController::text`] is shown (see
    /// [`TextLocation`]).
    pub fn locate_text(&self, start: usize, length: usize) -> TextLocation {
        let current = self.text();
        if length > current.len() || start > current.len() - length {
            return TextLocation::default();
        }
        let starts = line_starts(&current);
        let line = starts.partition_point(|&s| s <= start) - 1;
        let doc = self.model.document();
        let Some(row) = doc.index_at_line(line) else {
            return TextLocation::default();
        };
        // The block's inline editor cannot select the text.
        let row_only = TextLocation {
            row: row as isize,
            ..TextLocation::default()
        };

        // A line of the file ends with the same line of the block's body: a list item's marker or
        // its continuation's indentation comes before it (BlockEntry::body).
        let entry = doc.at(row);
        let body_lines: Vec<&str> = entry.body.split('\n').collect();
        if line < entry.line || line - entry.line >= body_lines.len() {
            return row_only; // a blank line after the block
        }
        let in_block = line - entry.line;
        let line_start = starts[line];
        let file_line = &current[line_start..line_end(&current, line_start)];
        let body_line = body_lines[in_block];
        let text = body_line.trim_start_matches(' ');
        let Some(before) = file_line.strip_suffix(text) else {
            return row_only;
        };
        // (Code in a list item: blanks that stand for a part of a tab are not in the file.)
        let blanks = body_line.len() - text.len();
        let in_file = before.len() - before.trim_end_matches(' ').len();
        let only_shown = blanks.saturating_sub(in_file);
        let hidden_in_line = file_line.len() - (body_line.len() - only_shown);
        let Some(column) = (start - line_start).checked_sub(hidden_in_line) else {
            return row_only; // in the marker or the indentation
        };
        let column = only_shown + column;
        let body_at = column
            + body_lines[..in_block]
                .iter()
                .map(|l| l.len() + 1)
                .sum::<usize>();

        let shape = self.model.shape_at(row);
        if shape.view == BlockView::Table {
            // A table's cells have editors of their own: the match's cell, for the find bar to
            // mark — the header the first non-blank line, the delimiter row after it, then the
            // body's rows; the column the unescaped pipes before the match (a leading one opens
            // the row).
            let head = body_lines
                .iter()
                .take_while(|l| l.trim().is_empty())
                .count();
            let mut cell = row_only;
            if in_block == head || in_block >= head + 2 {
                let b = body_line.as_bytes();
                let mut pipes: isize = 0;
                let mut i = 0;
                while i < column && i < b.len() {
                    if b[i] == b'\\' {
                        i += 1;
                    } else if b[i] == b'|' {
                        pipes += 1;
                    }
                    i += 1;
                }
                cell.cell_row = if in_block == head {
                    -1
                } else {
                    (in_block - head - 2) as isize
                };
                cell.cell_column = (pipes - isize::from(body_line.trim().starts_with('|'))).max(0);
            }
            return cell;
        }
        let Some(from) = body_at.checked_sub(shape.edit_offset) else {
            return row_only; // a task marker, a fence line
        };
        if from + length > shape.edit_text.len() {
            return row_only;
        }
        TextLocation {
            row: row as isize,
            from: from as isize,
            to: (from + length) as isize,
            editable: true,
            ..TextLocation::default()
        }
    }

    /// `ranges` of [`PageController::text`] replaced by `replacement` as one undo step, in any
    /// block (also list markers: the text is read again, what changed is what the ranges cover).
    /// False in source mode (the source editor holds the text there) or when nothing changes.
    pub fn replace_text_ranges(&mut self, ranges: &[Range<usize>], replacement: &str) -> bool {
        if self.refuses_edit() || !self.loaded || self.source_mode || ranges.is_empty() {
            return false;
        }
        let current = self.text();
        let updated = brulion_text::replace_matches(&current, ranges, replacement);
        if updated == current {
            return false;
        }
        self.apply_text(&updated, &Focus::at(-1, -1));
        // The block being edited shows its new text; the caret stays where it can.
        self.emit_edit_text_reset();
        self.sync_model();
        true
    }
}
