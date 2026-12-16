//! Block properties (`blockprops.h`; docs/SYNTAX.md §4 "Block properties"): the `key:: value`
//! lines of one block, read as written and set by a pure edit (content in → content out).
//!
//! The C++'s `^([ \t]*)([^\s:][^:]*?)::(?:[ \t](.*)|$)` (PCRE without Unicode properties: `\s` is
//! ASCII white space) is a hand-written scanner here.
//!
//! # Differences from the C++
//!
//! * Line numbers are `usize` (the C++'s `int`; a negative line gave nullopt, a negative
//!   `own_end_line` was clamped up to `line`, as a smaller one still is).
//! * A removed property line between a lone "\r" ending and an empty line ending in "\n" gives
//!   its ending to the line before (`remove_line`); the C++ wrote the lone "\r" before the
//!   empty line's "\n", which reads back as one "\r\n" ending (two lines joined).
//!   When the line before is itself an empty line after a lone "\r" (a run of them), their lone
//!   "\r" endings turn to "\n" as well, so no two lines are joined further up either.

use std::borrow::Cow;

use brulion_text::{Eol, Line, preferred_eol, split_lines};
use brulion_util::unicode::{case_fold, is_letter_or_number};

use crate::lines::{is_drawer_end, is_drawer_start};
use crate::structure::{StructureOptions, parse_structure};

/// A `key:: value` line: the indentation, the key (group 2) and where it ends (the value, group
/// 3, follows the "::" after it).
struct PropertyLine<'a> {
    indent: &'a str,
    key: &'a str,
    key_end: usize,
}

/// PCRE's `\s` without Unicode properties.
fn is_pcre_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r')
}

/// `^([ \t]*)([^\s:][^:]*?)::(?:[ \t](.*)|$)` on one line (no line breaks inside).
fn match_property(line: &str) -> Option<PropertyLine<'_>> {
    let b = line.as_bytes();
    let indent_len = b.iter().take_while(|&&c| c == b' ' || c == b'\t').count();
    let first = line[indent_len..].chars().next()?;
    if is_pcre_space(first) || first == ':' {
        return None;
    }
    // [^:]*? stops at the first ':' after the key's first character, which must start "::".
    let key_from = indent_len;
    let colon = key_from + first.len_utf8() + line[key_from + first.len_utf8()..].find(':')?;
    if b.get(colon + 1) != Some(&b':') {
        return None;
    }
    let after = colon + 2;
    if !matches!(b.get(after), None | Some(b' ' | b'\t')) {
        return None;
    }
    Some(PropertyLine {
        indent: &line[..indent_len],
        key: &line[key_from..colon],
        key_end: colon,
    })
}

/// A property name of setBlockProperty(): letters, digits (`QChar::isLetterOrNumber`, one UTF-16
/// unit: a character outside the BMP is neither), "-" and "_".
fn is_property_name(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| ((c as u32) < 0x10000 && is_letter_or_number(c)) || c == '-' || c == '_')
}

/// Leading spaces and tabs of a line, after a BOM.
fn leading_space(line: &str) -> &str {
    let s = line.strip_prefix('\u{feff}').unwrap_or(line);
    &s[..s.len() - s.trim_start_matches([' ', '\t']).len()]
}

/// `^([ \t]*)([-*+]|\d{1,9}[.)])[ \t]`: the indentation and the marker.
fn list_marker(line: &str) -> Option<(&str, &str)> {
    let b = line.as_bytes();
    let indent = b.iter().take_while(|&&c| c == b' ' || c == b'\t').count();
    let marker_end = match b.get(indent) {
        Some(b'-' | b'*' | b'+') => indent + 1,
        Some(c) if c.is_ascii_digit() => {
            let digits = b[indent..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            if digits > 9 || !matches!(b.get(indent + digits), Some(b'.' | b')')) {
                return None;
            }
            indent + digits + 1
        }
        _ => return None,
    };
    matches!(b.get(marker_end), Some(b' ' | b'\t'))
        .then(|| (&line[..indent], &line[indent..marker_end]))
}

/// The lines `first..=last` of the block starting at `first` where the parser may read a
/// property: lines it reads as text (`texts`: [`crate::structure::Structure::text_lines`], so
/// never fenced code, a fence or raw HTML), masked (`%%comments%%` blanked: same byte
/// positions), outside a `:DRAWER:` … `:END:` after the first line.
fn text_lines_of_block<'s>(
    texts: &[Option<&'s str>],
    first: usize,
    last: usize,
) -> Vec<(usize, &'s str)> {
    let mut out = Vec::new();
    let mut in_drawer = false;
    for (i, t) in texts.iter().enumerate().take(last + 1).skip(first) {
        let Some(t) = *t else {
            continue;
        };
        if i > first {
            if in_drawer {
                in_drawer = !is_drawer_end(t);
                continue;
            }
            if is_drawer_start(t) && !is_drawer_end(t) {
                in_drawer = true;
                continue;
            }
        }
        out.push((i, t));
    }
    out
}

#[derive(Clone)]
struct EditLine<'a> {
    text: Cow<'a, str>,
    eol: Eol,
}

/// Removes line `i`. Its text and its line ending go, except where that would join its
/// neighbours: a lone "\r" ending before it met by an empty line ending in "\n" after it reads
/// back as one "\r\n" ending (one line fewer). There, and for the last line, the line before it
/// takes over the removed line's ending instead — no ending is made that was not there.
///
/// A "\n" taken over that way can meet a lone "\r" one line further up when the line before is
/// itself empty (`"- a\r\r  k:: 1\n\n"`): the lone "\r" endings of that run of empty lines, and
/// of the line above it, turn to "\n" too, up to the first non-empty line, so every line stays
/// one. The lines below are never touched (they may be lines after the block). Called for the
/// matching lines from the last to the first, each call keeps the rule that no lone "\r" ending
/// is followed by an empty line ending in "\n", so the next call starts from lines that read
/// back as they are.
fn remove_line(lines: &mut Vec<EditLine<'_>>, i: usize) {
    let joins_neighbours = |lines: &[EditLine<'_>]| {
        i > 0
            && lines[i - 1].eol == Eol::Cr
            && lines
                .get(i + 1)
                .is_some_and(|next| next.text.is_empty() && next.eol == Eol::Lf)
    };
    if i > 0 && (i == lines.len() - 1 || joins_neighbours(lines)) {
        let eol = lines[i].eol;
        lines[i - 1].eol = eol;
        // Only a "\n" taken over can join an empty line to a lone "\r" above it (the last line's
        // ending is none).
        let mut k = i - 1;
        while eol == Eol::Lf && k > 0 && lines[k].text.is_empty() && lines[k - 1].eol == Eol::Cr {
            lines[k - 1].eol = Eol::Lf;
            k -= 1;
        }
    }
    lines.remove(i);
}

fn join(lines: &[EditLine<'_>]) -> String {
    let mut out = String::new();
    for l in lines {
        out.push_str(&l.text);
        out.push_str(l.eol.as_str());
    }
    out
}

/// Puts a line `text` after line `after`, ending as that line did (which, when it had no ending,
/// gets the text's usual one).
fn insert_line(lines: &mut Vec<EditLine<'_>>, split: &[Line<'_>], after: usize, text: &str) {
    let eol = lines[after].eol;
    if eol.is_none() {
        lines[after].eol = preferred_eol(split, after);
    }
    lines.insert(
        after + 1,
        EditLine {
            text: Cow::Owned(text.to_string()),
            eol,
        },
    );
}

/// `content` with the property `key` of the block at `line` (its own lines up to `own_end_line`)
/// set to `value`: an existing `key:: …` line (any letter case) gets the new value, else a line
/// `key:: value` is added after the block's last property line — or right after its first line —
/// indented as its other property lines, else under its text ("- " → two spaces); never inside a
/// multiline `%%comment%%` (past its close where the line reads back as the block's property,
/// else before the comment). Only lines the parser reads as properties are looked at or changed:
/// a `key:: value` line in fenced code, in a `%%comment%%` or in a drawer stays byte for byte
/// (and its indentation is not taken). An empty
/// `value` removes the property's lines. Every other byte stays (line endings too, but for a lone
/// "\r" that would join two lines once a line is removed: `remove_line`). `None` when
/// the line does not exist, the key is no property name (letters, digits, "-", "_") or `value`
/// has a line break. (The parser reads only `[A-Za-z0-9_-]+` keys: [`is_block_property_key`].)
pub fn set_block_property(
    content: &str,
    line: usize,
    own_end_line: usize,
    key: &str,
    value: &str,
) -> Option<String> {
    if !is_property_name(key) || value.contains(['\n', '\r']) {
        return None;
    }
    let split: Vec<Line<'_>> = split_lines(content);
    if line >= split.len() {
        return None;
    }
    let own_end_line = own_end_line.clamp(line, split.len() - 1);
    let wanted = case_fold(key);
    let new_value = value.trim();
    let mut matching: Vec<usize> = Vec::new();
    let mut last_property: Option<usize> = None;
    let mut property_indent = String::new();
    // Only lines the parser reads as text: a `key:: value` in code or a comment is no property.
    let st = parse_structure(content, StructureOptions::default());
    let texts = st.text_lines();
    let scanned = text_lines_of_block(&texts, line, own_end_line);
    for &(i, text) in scanned.iter().filter(|&&(i, _)| i > line) {
        let Some(m) = match_property(text) else {
            continue;
        };
        last_property = Some(i);
        if property_indent.is_empty() {
            property_indent = m.indent.to_string();
        }
        if case_fold(m.key.trim()) == wanted {
            matching.push(i);
        }
    }
    let mut lines: Vec<EditLine<'_>> = split
        .iter()
        .map(|l| EditLine {
            text: Cow::Borrowed(l.text),
            eol: l.eol,
        })
        .collect();
    if new_value.is_empty() {
        for &i in matching.iter().rev() {
            remove_line(&mut lines, i);
        }
        return Some(join(&lines));
    }
    if let Some(&i) = matching.first() {
        let m = match_property(scanned.iter().find(|&&(k, _)| k == i)?.1)?;
        lines[i].text = Cow::Owned(format!("{}:: {new_value}", &split[i].text[..m.key_end]));
        for &k in matching[1..].iter().rev() {
            remove_line(&mut lines, k); // a key given twice: one value now
        }
        return Some(join(&lines));
    }
    if property_indent.is_empty() && last_property.is_none() {
        let first = split[line].text;
        let first = first.strip_prefix('\u{feff}').unwrap_or(first);
        property_indent = match list_marker(first) {
            Some((indent, marker)) => format!("{indent}{}", " ".repeat(marker.len() + 1)),
            None => leading_space(first).to_string(),
        };
    }
    let added = format!("{property_indent}{key}:: {new_value}");
    let wanted_after = last_property.unwrap_or(line);
    // A line put where a multiline `%%comment%%` runs on is part of the comment, no property.
    let in_comment = |i: usize| {
        let at = split[i].start + split[i].text.len();
        st.comments.iter().any(|&(from, to)| from <= at && at < to)
    };
    let after = if in_comment(wanted_after) {
        // The first place, past the comment's close, where the line reads back as the block's
        // property; else the last one before; else (a comment from the first line runs past the
        // block) after the block, the note's end at the latest (no comment runs on after it).
        let reads_back = |i: usize| {
            let mut tried: Vec<EditLine<'_>> = lines.clone();
            insert_line(&mut tried, &split, i, &added);
            let end = own_end_line.max(i) + 1;
            block_property_text(&join(&tried), line, end, key).as_deref() == Some(new_value)
        };
        let fits = |i: &usize| !in_comment(*i) && reads_back(*i);
        (wanted_after + 1..=own_end_line)
            .find(fits)
            .or_else(|| (line..wanted_after).rev().find(fits))
            .or_else(|| (own_end_line + 1..split.len()).find(fits))
            .unwrap_or(split.len() - 1)
    } else {
        wanted_after
    };
    insert_line(&mut lines, &split, after, &added);
    Some(join(&lines))
}

/// The value of `key` (case-insensitive) as written on the block's own `key:: value` lines (lines
/// `line` + 1 … `own_end_line`; the first line too for a paragraph block), trimmed; `None` when
/// the block has no such line. Of several such lines the last counts, as in [`crate::parse_note`];
/// lines the parser does not read as properties — in fenced code, in a `%%comment%%`, in a
/// `:LOGBOOK:` drawer — are no property lines.
pub fn block_property_text(
    content: &str,
    line: usize,
    own_end_line: usize,
    key: &str,
) -> Option<String> {
    let lines = split_lines(content);
    if line >= lines.len() {
        return None;
    }
    let own_end_line = own_end_line.clamp(line, lines.len() - 1);
    let wanted = case_fold(key);
    let st = parse_structure(content, StructureOptions::default());
    let texts = st.text_lines();
    // The last line of the key counts, as in the parser (a later line overrides an earlier one).
    text_lines_of_block(&texts, line, own_end_line)
        .into_iter()
        .rev()
        .find_map(|(i, masked)| {
            let m = match_property(masked)?;
            (case_fold(m.key.trim()) == wanted).then(|| {
                // The value as written (the masked text blanks comments inside it).
                let raw = lines[i].text;
                let value_start = m.key_end + 2;
                raw.get(value_start..).unwrap_or("").trim().to_string()
            })
        })
}

/// A key `parse_note` reads as a block property: `[A-Za-z0-9_-]+`.
pub fn is_block_property_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}
