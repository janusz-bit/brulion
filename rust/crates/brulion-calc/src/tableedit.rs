//! Rows and columns added, deleted and moved, with the formulas' references following their cells
//! (`tableedit.cpp`, docs/SYNTAX.md §9). References are found by the formula parser itself: a
//! [Header] named like a cell, a string or a function like LOG10 is never mistaken for one.

use std::ops::Range;

use crate::CalcLocale;
use crate::evaluator::MAX_EXPRESSION_LENGTH;
use crate::parser::{RefKind, TableRef};
use crate::table::{TableAlign, TableModel, cell_name, column_name, table_column_count};
use crate::tableeval::{normalized_headers, parse_table_formula};
use crate::util::{is_table_formula, to_nfc, utf16_len};

/// What one edit does to positions along its axis (rows or columns).
#[derive(Clone, Copy)]
enum AxisEdit<'a> {
    Insert(i32),
    Remove(i32),
    /// `at` goes to `to`.
    Move(i32, i32),
    /// The new position of each old one (positions past its end stay).
    Permute(&'a [i32]),
}

impl AxisEdit<'_> {
    /// Where position `v` goes; None when it is deleted.
    fn point(&self, v: i32) -> Option<i32> {
        match *self {
            AxisEdit::Insert(at) => Some(if v >= at { v + 1 } else { v }),
            AxisEdit::Remove(at) if v == at => None,
            AxisEdit::Remove(at) => Some(if v > at { v - 1 } else { v }),
            AxisEdit::Move(at, to) => Some(if v == at {
                to
            } else if at < v && v <= to {
                v - 1
            } else if to <= v && v < at {
                v + 1
            } else {
                v
            }),
            AxisEdit::Permute(positions) => Some(
                usize::try_from(v)
                    .ok()
                    .and_then(|i| positions.get(i))
                    .copied()
                    .unwrap_or(v),
            ),
        }
    }

    /// Where the positions a..b (a ≤ b) go; None when all of them are deleted.
    fn span(&self, a: i32, b: i32) -> Option<(i32, i32)> {
        if a == b {
            return self.point(a).map(|p| (p, p));
        }
        Some(match *self {
            AxisEdit::Insert(at) => (
                if a >= at { a + 1 } else { a },
                if b >= at { b + 1 } else { b },
            ),
            AxisEdit::Remove(at) => (
                if a > at { a - 1 } else { a },
                if b >= at { b - 1 } else { b },
            ),
            // A range over several keeps its place.
            AxisEdit::Move(..) | AxisEdit::Permute(_) => (a, b),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Axis {
    Rows,
    Columns,
}

/// `reference` after the edit; None when the edit does not change it.
fn rewritten_ref(reference: &TableRef, edit: AxisEdit<'_>, axis: Axis) -> Option<String> {
    let cell = reference.kind == RefKind::Cell; // a range of one
    if !cell && reference.kind != RefKind::Range {
        return None;
    }
    let whole_columns = !cell && reference.row2 == i32::MAX;
    if whole_columns && axis == Axis::Rows {
        return None; // B:B holds whatever rows there are
    }
    let mut r1 = reference.row1.min(reference.row2);
    let mut r2 = reference.row1.max(reference.row2);
    let mut c1 = reference.col1.min(reference.col2);
    let mut c2 = reference.col1.max(reference.col2);
    let (first, last) = if axis == Axis::Rows {
        (&mut r1, &mut r2)
    } else {
        (&mut c1, &mut c2)
    };
    let Some(moved) = edit.span(*first, *last) else {
        return Some("REF!".to_string());
    };
    if moved == (*first, *last) {
        return None;
    }
    (*first, *last) = moved;
    let name = |r: i32, c: i32| cell_name(i64::from(r), i64::from(c));
    Some(if cell {
        name(r1, c1)
    } else if whole_columns {
        format!(
            "{}:{}",
            column_name(i64::from(c1)),
            column_name(i64::from(c2))
        )
    } else {
        format!("{}:{}", name(r1, c1), name(r2, c2))
    })
}

/// A text cut before every ASCII character, each piece with its NFC form. NFC never joins or
/// reorders across such a cut (an ASCII character is a starter that composes with nothing before
/// it), so the pieces' NFC forms joined are the NFC of the whole text.
struct NfcPieces {
    /// The NFC of the whole text.
    nfc: String,
    /// Each piece's byte range in the text and in `nfc`.
    pieces: Vec<(Range<usize>, Range<usize>)>,
}

impl NfcPieces {
    fn new(text: &str) -> NfcPieces {
        let mut cuts: Vec<usize> = text
            .char_indices()
            .filter(|&(i, c)| i == 0 || c.is_ascii())
            .map(|(i, _)| i)
            .collect();
        cuts.push(text.len());
        let mut nfc = String::with_capacity(text.len());
        let pieces = cuts
            .windows(2)
            .map(|w| {
                let from = nfc.len();
                nfc.push_str(&to_nfc(&text[w[0]..w[1]]));
                (w[0]..w[1], from..nfc.len())
            })
            .collect();
        NfcPieces { nfc, pieces }
    }

    /// The piece holding the NFC byte `at`.
    fn piece_at(&self, at: usize) -> &(Range<usize>, Range<usize>) {
        let i = self.pieces.partition_point(|(_, nfc)| nfc.start <= at);
        &self.pieces[i.saturating_sub(1)]
    }

    /// The text's bytes `from..to` standing for the NFC bytes `nfc_from..nfc_to`, and what of
    /// the NFC text has to go before and after a replacement put in their place. Only the pieces
    /// the span cuts through are taken in NFC; a piece NFC leaves alone maps byte for byte.
    fn span(&self, text: &str, nfc_from: usize, nfc_to: usize) -> (Range<usize>, &str, &str) {
        let unchanged = |(original, nfc): &(Range<usize>, Range<usize>)| {
            text[original.clone()] == self.nfc[nfc.clone()]
        };
        let first = self.piece_at(nfc_from);
        let (from, before) = if nfc_from == first.1.start {
            (first.0.start, "")
        } else if unchanged(first) {
            (first.0.start + (nfc_from - first.1.start), "")
        } else {
            (first.0.start, &self.nfc[first.1.start..nfc_from])
        };
        let last = self.piece_at(nfc_to.saturating_sub(1).max(nfc_from));
        let (to, after) = if nfc_to == last.1.end {
            (last.0.end, "")
        } else if unchanged(last) {
            (last.0.start + (nfc_to - last.1.start), "")
        } else {
            (last.0.end, &self.nfc[nfc_to..last.1.end])
        };
        (from..to, before, after)
    }
}

/// The formula `text` (a cell starting with `=`) after the edit; `text` itself when no reference
/// of it changes. Only the references change: every other byte stays as written (decomposed
/// letters are not recomposed, docs/SYNTAX.md §9).
fn rewritten_formula(text: &str, headers: &[String], edit: AxisEdit<'_>, axis: Axis) -> String {
    let expression = &text.trim()[1..];
    if utf16_len(expression) > MAX_EXPRESSION_LENGTH {
        return text.to_string();
    }
    let pieces = NfcPieces::new(expression);
    // The references are no numbers: any locale reads them alike.
    let program = parse_table_formula(&pieces.nfc, headers, CalcLocale::Polish);
    let mut out = expression.to_string();
    let mut changed = false;
    let mut limit = expression.len();
    let mut refs: Vec<&TableRef> = program.refs.iter().collect();
    refs.sort_by_key(|r| r.pos);
    for reference in refs.into_iter().rev() {
        // From the end: offsets stay right.
        let Some(replacement) = rewritten_ref(reference, edit, axis) else {
            continue;
        };
        let (span, before, after) =
            pieces.span(expression, reference.pos, reference.pos + reference.length);
        if span.end > limit {
            // Two references in one piece of text (never seen): the NFC text as a whole.
            return rewritten_nfc(&pieces.nfc, &program.refs, edit, axis);
        }
        limit = span.start;
        out.replace_range(span, &format!("{before}{replacement}{after}"));
        changed = true;
    }
    if changed {
        format!("={out}")
    } else {
        text.to_string()
    }
}

/// The formula with its references rewritten in its NFC text `source`.
fn rewritten_nfc(source: &str, refs: &[TableRef], edit: AxisEdit<'_>, axis: Axis) -> String {
    let mut out = source.to_string();
    for reference in refs.iter().rev() {
        if let Some(replacement) = rewritten_ref(reference, edit, axis) {
            out.replace_range(
                reference.pos..reference.pos + reference.length,
                &replacement,
            );
        }
    }
    format!("={out}")
}

/// Every row and alignment as wide as the header, the header as wide as the widest row.
fn squared(model: &mut TableModel) {
    let columns = table_column_count(model);
    if model.header.len() < columns {
        model.header.resize(columns, String::new());
    }
    if model.aligns.len() < columns {
        model.aligns.resize(columns, TableAlign::None);
    }
    for row in &mut model.rows {
        if row.len() < columns {
            row.resize(columns, String::new());
        }
    }
}

fn follow_references(model: &mut TableModel, edit: AxisEdit<'_>, axis: Axis) {
    let headers = normalized_headers(&model.header);
    for row in &mut model.rows {
        for cell in row.iter_mut() {
            if is_table_formula(cell.trim()) {
                *cell = rewritten_formula(cell, &headers, edit, axis);
            }
        }
    }
}

fn to_index(v: i32, len: usize) -> Option<usize> {
    usize::try_from(v).ok().filter(|&i| i < len)
}

/// A new empty row at `at` (0..=rows). False when out of range.
pub fn insert_table_row(model: &mut TableModel, at: i32) -> bool {
    let Some(at_index) = usize::try_from(at).ok().filter(|&i| i <= model.rows.len()) else {
        return false;
    };
    squared(model);
    follow_references(model, AxisEdit::Insert(at), Axis::Rows);
    let width = model.header.len();
    model.rows.insert(at_index, vec![String::new(); width]);
    true
}

pub fn remove_table_row(model: &mut TableModel, row: i32) -> bool {
    let Some(index) = to_index(row, model.rows.len()) else {
        return false;
    };
    squared(model);
    model.rows.remove(index);
    follow_references(model, AxisEdit::Remove(row), Axis::Rows);
    true
}

pub fn move_table_row(model: &mut TableModel, from: i32, to: i32) -> bool {
    let (Some(f), Some(t)) = (
        to_index(from, model.rows.len()),
        to_index(to, model.rows.len()),
    ) else {
        return false;
    };
    if f == t {
        return false;
    }
    squared(model);
    follow_references(model, AxisEdit::Move(from, to), Axis::Rows);
    let row = model.rows.remove(f);
    model.rows.insert(t, row);
    true
}

/// Rows reordered (a sort): `order[i]` is the old index of the row that goes to position i. A
/// reference follows the row it names; a range over several rows keeps its place. False when
/// `order` is no permutation of the rows or leaves every row where it is.
pub fn permute_table_rows(model: &mut TableModel, order: &[i32]) -> bool {
    let n = model.rows.len();
    if order.len() != n {
        return false;
    }
    let mut new_positions = vec![-1i32; n];
    let mut changed = false;
    for (i, &old) in order.iter().enumerate() {
        let Some(o) = to_index(old, n) else {
            return false;
        };
        if new_positions[o] >= 0 {
            return false;
        }
        new_positions[o] = i as i32;
        changed = changed || o != i;
    }
    if !changed {
        return false;
    }
    squared(model);
    follow_references(model, AxisEdit::Permute(&new_positions), Axis::Rows);
    let mut old_rows: Vec<Option<Vec<String>>> = std::mem::take(&mut model.rows)
        .into_iter()
        .map(Some)
        .collect();
    model.rows = order
        .iter()
        .map(|&old| old_rows[old as usize].take().unwrap_or_default())
        .collect();
    true
}

/// A new empty column called `header` at `at` (0..=columns).
pub fn insert_table_column(model: &mut TableModel, at: i32, header: &str) -> bool {
    let Some(at_index) = usize::try_from(at)
        .ok()
        .filter(|&i| i <= table_column_count(model))
    else {
        return false;
    };
    squared(model);
    follow_references(model, AxisEdit::Insert(at), Axis::Columns);
    model.header.insert(at_index, header.to_string());
    model.aligns.insert(at_index, TableAlign::None);
    for row in &mut model.rows {
        row.insert(at_index, String::new());
    }
    true
}

/// False for the only column: a table without columns is no table.
pub fn remove_table_column(model: &mut TableModel, column: i32) -> bool {
    let columns = table_column_count(model);
    let Some(index) = to_index(column, columns) else {
        return false;
    };
    if columns < 2 {
        return false;
    }
    squared(model);
    // The headers of before: a formula's [Header] is read before its column goes.
    follow_references(model, AxisEdit::Remove(column), Axis::Columns);
    model.header.remove(index);
    model.aligns.remove(index);
    for row in &mut model.rows {
        row.remove(index);
    }
    true
}

pub fn move_table_column(model: &mut TableModel, from: i32, to: i32) -> bool {
    let columns = table_column_count(model);
    let (Some(f), Some(t)) = (to_index(from, columns), to_index(to, columns)) else {
        return false;
    };
    if f == t {
        return false;
    }
    squared(model);
    follow_references(model, AxisEdit::Move(from, to), Axis::Columns);
    let h = model.header.remove(f);
    model.header.insert(t, h);
    let a = model.aligns.remove(f);
    model.aligns.insert(t, a);
    for row in &mut model.rows {
        let cell = row.remove(f);
        row.insert(t, cell);
    }
    true
}
