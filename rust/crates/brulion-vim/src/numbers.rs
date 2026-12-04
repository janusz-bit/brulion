//! Ctrl+A / Ctrl+X: add to or subtract from the number under or after the caret, as Vim does with
//! nrformats=bin,hex — a decimal number (a leading '-' is its sign unless a letter, digit or '_'
//! stands before it, so the day in 2026-11-23 is 11, not -11), a hexadecimal 0x1F and a binary
//! 0b101 one (their width and the case of their digits kept; they wrap around at 64 bits). A
//! decimal number with leading zeros keeps its width (009 → 010).

use crate::chars::{char_before, is_letter_or_number};
use crate::engine::{Ctx, mid};
use crate::{Message, Position};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Decimal,
    Hex,
    Binary,
}

#[derive(Debug, Clone, Copy)]
struct NumberSpan {
    kind: Kind,
    /// Including the sign or the 0x prefix.
    start: usize,
    /// After the last digit.
    end: usize,
    /// Where the digits start.
    digits: usize,
    negative: bool,
}

/// The first number of `s` that ends after `from_column`.
fn find_number(s: &str, from_column: usize) -> Option<NumberSpan> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let mut n = NumberSpan {
            kind: Kind::Decimal,
            start: i,
            end: i,
            digits: i,
            negative: false,
        };
        if b[i] == b'0'
            && i + 2 < b.len()
            && (b[i + 1] == b'x' || b[i + 1] == b'X')
            && b[i + 2].is_ascii_hexdigit()
        {
            n.kind = Kind::Hex;
            n.digits = i + 2;
            n.end = n.digits;
            while n.end < b.len() && b[n.end].is_ascii_hexdigit() {
                n.end += 1;
            }
        } else if b[i] == b'0'
            && i + 2 < b.len()
            && (b[i + 1] == b'b' || b[i + 1] == b'B')
            && (b[i + 2] == b'0' || b[i + 2] == b'1')
        {
            n.kind = Kind::Binary;
            n.digits = i + 2;
            n.end = n.digits;
            while n.end < b.len() && (b[n.end] == b'0' || b[n.end] == b'1') {
                n.end += 1;
            }
        } else {
            while n.end < b.len() && b[n.end].is_ascii_digit() {
                n.end += 1;
            }
            let word_before = |c: char| is_letter_or_number(c) || c == '_';
            if i > 0 && b[i - 1] == b'-' && !char_before(s, i - 1).is_some_and(word_before) {
                n.negative = true;
                n.start = i - 1;
            }
        }
        i = n.end;
        if n.end > from_column {
            return Some(n);
        }
    }
    None
}

fn parse_decimal(digits: &str) -> i64 {
    let mut v: i64 = 0;
    for c in digits.bytes() {
        match v
            .checked_mul(10)
            .and_then(|v| v.checked_add(i64::from(c - b'0')))
        {
            Some(n) => v = n,
            None => return i64::MAX,
        }
    }
    v
}

fn parse_radix(digits: &str, radix: u32) -> u64 {
    digits.chars().fold(0u64, |v, c| {
        v.wrapping_mul(u64::from(radix))
            .wrapping_add(u64::from(c.to_digit(16).unwrap_or(0)))
    })
}

/// A decimal number's text with `delta` added: its sign, its leading zeros' width; it stops at the
/// 64-bit limits.
fn decimal_added(s: &str, n: &NumberSpan, delta: i64) -> String {
    let digits = &s[n.digits..n.end];
    let mut value = parse_decimal(digits);
    if n.negative {
        value = -value;
    }
    let sum = value
        .checked_add(delta)
        .unwrap_or(if delta > 0 { i64::MAX } else { -i64::MAX });
    let mut magnitude = sum.unsigned_abs().to_string();
    if digits.len() > 1 && digits.starts_with('0') && magnitude.len() < digits.len() {
        magnitude = format!("{}{magnitude}", "0".repeat(digits.len() - magnitude.len()));
    }
    format!("{}{magnitude}", if sum < 0 { "-" } else { "" })
}

/// Whether a hexadecimal number's digits are written in capitals (its 0X when it has no letters).
fn upper_hex(s: &str, n: &NumberSpan, digits: &str) -> bool {
    let upper = digits.bytes().any(|c| (b'A'..=b'F').contains(&c));
    let lower = digits.bytes().any(|c| (b'a'..=b'f').contains(&c));
    upper || (!lower && s.as_bytes()[n.start + 1] == b'X')
}

/// A hexadecimal or binary number's text with `delta` added: its width and its digits' case; it
/// wraps around at 64 bits.
fn radix_added(s: &str, n: &NumberSpan, delta: i64) -> String {
    let digits = &s[n.digits..n.end];
    let value =
        parse_radix(digits, if n.kind == Kind::Hex { 16 } else { 2 }).wrapping_add(delta as u64);
    let mut body = if n.kind == Kind::Hex {
        format!("{value:x}")
    } else {
        format!("{value:b}")
    };
    if n.kind == Kind::Hex && upper_hex(s, n, digits) {
        body = body.to_uppercase();
    }
    if body.len() < digits.len() {
        body = format!("{}{body}", "0".repeat(digits.len() - body.len()));
    }
    format!("{}{body}", &s[n.start..n.start + 2])
}

impl Ctx<'_> {
    /// Adds `delta` to the first number of `line` that ends after `from_column` (and starts before
    /// `to_column`); the caret is its last character afterwards. `within`: of the characters
    /// `[from_column, to_column)` only — a visual selection's (Vim's: a selection of the 1 of "10"
    /// is 1, a "-" before it no sign).
    pub(crate) fn add_to_number_on_line(
        &mut self,
        line: usize,
        from_column: usize,
        to_column: usize,
        delta: i64,
        within: bool,
    ) -> Option<Position> {
        let offset = if within { from_column } else { 0 };
        let text = self.line_text(line);
        let s = if within {
            mid(&text, from_column, to_column)
        } else {
            text.as_str()
        };
        let n = find_number(s, from_column - offset)?;
        let added = if n.kind == Kind::Decimal {
            decimal_added(s, &n, delta)
        } else {
            radix_added(s, &n, delta)
        };
        if !self.b.replace(
            Position::new(line, n.start + offset),
            Position::new(line, n.end + offset),
            &added,
        ) {
            self.msg(Message::ReadOnly);
            return None;
        }
        Some(Position::new(line, n.start + offset + added.len() - 1))
    }

    pub(crate) fn add_to_number(&mut self, delta: i64) {
        let cur = self.b.cursor();
        self.begin_change();
        let len = self.line_length(cur.line);
        let caret = self.add_to_number_on_line(cur.line, cur.column, len + 1, delta, false);
        self.end_change();
        match caret {
            Some(c) => self.move_to(c, false),
            None => self.e.failed = true,
        }
    }

    pub(crate) fn add_to_numbers_in_selection(
        &mut self,
        from: Position,
        to: Position,
        lines: bool,
        delta: i64,
        progressive: bool,
    ) {
        let last = self.last_line().min(to.line); // (a last line up to its line break: no characters)
        let mut step = delta;
        let mut any = false;
        self.begin_change();
        for l in from.line..=last {
            let (from_column, to_column) = if lines {
                (0, self.line_length(l))
            } else {
                (
                    if l == from.line { from.column } else { 0 },
                    if l == to.line {
                        to.column
                    } else {
                        self.line_length(l)
                    },
                )
            };
            if self
                .add_to_number_on_line(l, from_column, to_column, step, true)
                .is_some()
            {
                any = true;
                if progressive {
                    step = step.wrapping_add(delta);
                }
            }
        }
        self.end_change();
        self.e.failed = self.failed || !any;
    }
}
