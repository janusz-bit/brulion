//! The text of the screen and its scrollback as the user reads it: rows joined where the
//! program's text wrapped at the right margin ([`Line::wrapped`]), with the way back from a
//! position in that text to its cell — what searching the scrollback (the panel's find bar) and
//! recognising links in the output (links.rs) work on.
//!
//! Lines are counted as [`Screen::line_at`] counts them: -history_size() … -1 the scrollback, 0 …
//! rows() - 1 the screen. A right half of a wide character adds no text; a cell with combining
//! marks adds its whole cluster (each of its bytes maps to that cell). Positions in the text are
//! byte offsets (UTF-8).

use crate::cell::{Line, attr};
use crate::screen::Screen;

/// A cell: `line` as Screen::line_at() counts, its column.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CellPos {
    pub line: isize,
    pub column: usize,
}

impl CellPos {
    pub const fn new(line: isize, column: usize) -> Self {
        CellPos { line, column }
    }
}

/// A span of text: from `start` to `end` (exclusive), possibly over several rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextRange {
    pub start: CellPos,
    pub end: CellPos,
}

/// Rows of one line of text: the row `first` and those it wrapped into, up to `last`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogicalLine {
    pub first: isize,
    pub last: isize,
    /// Their text; the last row's trailing spaces dropped.
    pub text: String,
    /// The cell of each byte of `text`, and its width in columns (filled only when asked for).
    pub cells: Vec<CellPos>,
    pub widths: Vec<u8>,
}

impl LogicalLine {
    /// Where a range whose last byte is `index` ends: the column after that byte's cell.
    pub fn end_of(&self, index: usize) -> CellPos {
        let c = self.cells[index];
        CellPos::new(c.line, c.column + usize::from(self.widths[index]))
    }

    /// The bytes `[from, to)` of `text` as cells (cells filled, from < to).
    pub fn range_of(&self, from: usize, to: usize) -> TextRange {
        TextRange {
            start: self.cells[from],
            end: self.end_of(to - 1),
        }
    }

    /// The byte of `text` at `cell` (`None`: none — a blank after the text, another line).
    pub fn index_at(&self, cell: CellPos) -> Option<usize> {
        // Bytes are in cell order: the first byte at or after the cell, if it is that cell (or
        // the wide character the cell is the right half of).
        let at = self.cells.partition_point(|c| *c < cell);
        if self.cells.get(at) == Some(&cell) {
            return Some(at);
        }
        if at > 0 {
            let mut before = at - 1;
            let end = self.end_of(before);
            if self.cells[before].line == cell.line && cell.column < end.column {
                // (The first byte of that cell's text: where its character starts.)
                while before > 0 && self.cells[before - 1] == self.cells[before] {
                    before -= 1;
                }
                return Some(before);
            }
        }
        None
    }
}

/// Row `index`'s text appended to `out` (to `cells` / `widths` too when given); `trim`: without
/// its trailing spaces; `drop_last`: without its last cell (the blank a wide character left at the
/// margin when it wrapped).
fn append_row(
    line: &Line,
    index: isize,
    trim: bool,
    drop_last: bool,
    out: &mut LogicalLine,
    with_cells: bool,
) {
    let mut end = line.cells.len();
    if drop_last && end > 0 {
        end -= 1;
    }
    if trim {
        while end > 0 && line.cells[end - 1].ch == ' ' {
            end -= 1;
        }
    }
    for column in 0..end {
        let cell = &line.cells[column];
        if cell.is_wide_tail() {
            continue;
        }
        let before = out.text.len();
        if cell.attrs & attr::CLUSTER != 0 {
            out.text.push_str(&line.cell_text(column));
        } else {
            out.text.push(cell.ch);
        }
        if with_cells {
            let width = if cell.is_wide() { 2 } else { 1 };
            for _ in before..out.text.len() {
                out.cells.push(CellPos::new(index, column));
                out.widths.push(width);
            }
        }
    }
}

/// The line of text that holds `line` (rows before it that wrapped into it included).
/// `with_cells`: LogicalLine::cells too. `line` out of range: an empty line at it.
pub fn logical_line(screen: &Screen, line: isize, with_cells: bool) -> LogicalLine {
    let mut out = LogicalLine {
        first: line,
        last: line,
        ..LogicalLine::default()
    };
    let top = -(screen.history_size() as isize);
    let bottom = screen.rows() as isize - 1;
    if line < top || line > bottom {
        return out;
    }
    let mut first = line;
    while first > top && screen.line_at(first - 1).wrapped {
        first -= 1;
    }
    let mut last = line;
    while last < bottom && screen.line_at(last).wrapped {
        last += 1;
    }
    out.first = first;
    out.last = last;
    for index in first..=last {
        let row = screen.line_at(index);
        let mut drop_last = false;
        if index < last && row.cells.last().is_some_and(|c| c.is_plain_blank()) {
            let next = screen.line_at(index + 1);
            drop_last = next.cells.first().is_some_and(|c| c.is_wide());
        }
        append_row(row, index, index == last, drop_last, &mut out, with_cells);
    }
    out
}

/// The simple case folding of `c` (σ and ς, Ó and ó fold together).
fn folded(c: char) -> char {
    let single =
        |mut it: std::iter::Peekable<std::vec::IntoIter<char>>| match (it.next(), it.peek()) {
            (Some(x), None) => Some(x),
            _ => None,
        };
    let upper = single(c.to_uppercase().collect::<Vec<_>>().into_iter().peekable()).unwrap_or(c);
    single(
        upper
            .to_lowercase()
            .collect::<Vec<_>>()
            .into_iter()
            .peekable(),
    )
    .unwrap_or(upper)
}

/// The first occurrence of `needle` in `text` at or after byte `from`: its start and end.
fn find_in(text: &str, needle: &str, case_sensitive: bool, from: usize) -> Option<(usize, usize)> {
    if case_sensitive {
        return text
            .get(from..)?
            .find(needle)
            .map(|at| (from + at, from + at + needle.len()));
    }
    let wanted: Vec<char> = needle.chars().map(folded).collect();
    let hay = text.get(from..)?;
    'start: for (at, _) in hay.char_indices() {
        let mut chars = hay[at..].char_indices();
        for &w in &wanted {
            match chars.next() {
                Some((_, c)) if folded(c) == w => {}
                _ => continue 'start,
            }
        }
        let end = chars.next().map_or(hay.len(), |(i, _)| at + i);
        return Some((from + at, from + end));
    }
    None
}

/// Every occurrence of `needle` in the scrollback and the screen, oldest first, at most `limit`
/// (more are not looked for). Matches do not overlap; one may span wrapped rows, never two lines
/// of text. An empty needle finds nothing.
pub fn find_text(
    screen: &Screen,
    needle: &str,
    case_sensitive: bool,
    limit: usize,
) -> Vec<TextRange> {
    let mut out = Vec::new();
    if needle.is_empty() || limit == 0 {
        return out;
    }
    let bottom = screen.rows() as isize - 1;
    let mut line = -(screen.history_size() as isize);
    while line <= bottom && out.len() < limit {
        // The text alone first: the map of cells only for the lines that hold a match.
        let text = logical_line(screen, line, false);
        let next = text.last + 1;
        if let Some(mut found) = find_in(&text.text, needle, case_sensitive, 0) {
            let mapped = logical_line(screen, line, true);
            loop {
                out.push(mapped.range_of(found.0, found.1));
                if out.len() >= limit {
                    break;
                }
                match find_in(&mapped.text, needle, case_sensitive, found.1) {
                    Some(f) => found = f,
                    None => break,
                }
            }
        }
        line = next;
    }
    out
}
