//! Where the recorded answers of the retired C++ are not the right ones, for the differential
//! tests: edits after which the note read back as another outline than the one shown, or that put a
//! list item where only the outline still showed it as it was. Everything else is compared byte for
//! byte.
#![allow(dead_code)] // (each test uses its part)

use brulion_markdown::structure::match_list_marker;
use brulion_markdown::{BlockDocument, BlockKind, VaultConfig, parse_note};
use jiff::tz::TimeZone;

/// Recorded answers that are wrong for one reason.
pub struct WrongAnswers {
    /// What became of the note in the C++.
    pub why: &'static str,
    /// The scripts, each with the step it differs at (its later steps go on from there).
    pub at: &'static [(usize, usize)],
}

/// What a note reads as: how deep each block is, and its text.
pub fn outline(text: &str) -> Vec<(usize, String)> {
    let doc = BlockDocument::new(text);
    (0..doc.count())
        .map(|i| (doc.at(i).depth, doc.at(i).body.clone()))
        .collect()
}

/// How many list items of a note are not read as the outline shows them. Other Markdown readers see
/// a child only at its parent's text or up to three columns behind it (further in it is code), and
/// the notebook's index gives a line to the innermost item whose marker it stands behind.
pub fn misread_items(text: &str) -> usize {
    let doc = BlockDocument::new(text);
    let note = parse_note("Notatka.md", text, &VaultConfig::default(), &TimeZone::UTC);
    let lines = |text: &str| -> Vec<String> {
        text.trim_end()
            .lines()
            .map(|l| l.trim_end_matches('\r').to_owned())
            .collect()
    };
    // Where the text begins of the items the row is in, outermost first.
    let mut text_cols: Vec<usize> = Vec::new();
    let mut misread = 0;
    for i in 0..doc.count() {
        let (row, source) = (doc.at(i), lines(doc.block_source(i)));
        let marker = source.first().and_then(|line| match_list_marker(line));
        let (BlockKind::ListItem, Some(marker)) = (row.kind, marker) else {
            text_cols.clear();
            continue;
        };
        text_cols.truncate(row.depth);
        let is_child = |col: &usize| (*col..col + 4).contains(&marker.indent.col);
        let has_its_lines =
            (note.blocks.iter()).any(|block| block.line == row.line && lines(&block.raw) == source);
        misread += usize::from(!text_cols.last().is_none_or(is_child) || !has_its_lines);
        text_cols.push(marker.content_col);
    }
    misread
}

/// Why the C++ is wrong where a list item leaves code open: the Rust closes it in the note.
pub const LEFT_OPEN: &str = "code that an item left open took in the items that came after it";

/// Why the C++ is wrong where it refused a Tab: the Rust made the first block a list item.
pub const REFUSED_TAB: &str = "Tab on a heading and the list after it was refused: the heading had \
                               taken the deeper indented list as its children";

/// Whether the Rust's note is the C++'s with nothing but the lines that close its open code.
fn only_closes_code(cpp: &str, rust: &str) -> bool {
    let closes = |line: &str| {
        let line = line.trim();
        line.len() >= 3 && (line.bytes().all(|c| c == b'`') || line.bytes().all(|c| c == b'~'))
    };
    let mut cpp = cpp.split_inclusive('\n').peekable();
    let known = |line: &str| cpp.next_if_eq(&line).is_some() || closes(line);
    rust.split_inclusive('\n').all(known) && cpp.next().is_none()
}

/// A note's lines without their indentation.
pub fn unindented(text: &str) -> Vec<&str> {
    let lines = text.split('\n');
    lines.map(|l| l.trim_start_matches([' ', '\t'])).collect()
}

/// A note's lines without what an edit of the outline may change: their indentation, and the
/// numbers of ordered lists.
fn lines_as_typed(text: &str) -> Vec<String> {
    let as_typed = |line: &str| {
        let behind = line.trim_start_matches(|c: char| c.is_ascii_digit());
        if behind.len() < line.len() && behind.starts_with(['.', ')']) {
            format!("1{behind}")
        } else {
            line.to_string()
        }
    };
    unindented(text).into_iter().map(as_typed).collect()
}

/// [`lines_as_typed`], a "- " item's as its text alone.
fn without_bullets(text: &str) -> Vec<String> {
    let text_of = |line: String| line.strip_prefix("- ").map(str::to_string).unwrap_or(line);
    lines_as_typed(text).into_iter().map(text_of).collect()
}

/// Whether two notes have the same lines, blank ones too, but for their order: other moves on the
/// way put blocks elsewhere.
pub fn has_same_lines(cpp: &str, rust: &str) -> bool {
    let lines = |note| {
        let mut lines = lines_as_typed(note);
        lines.sort_unstable();
        lines
    };
    lines(cpp) == lines(rust) && cpp.ends_with('\n') == rust.ends_with('\n')
}

/// Whether the difference `at` a step of a script is a listed one, and what it is listed as:
/// another outline of the same lines (for code left open: with the lines that close it, which let
/// blocks out of it), or the same one, indented otherwise, with fewer items that are misread. Any
/// other is a fault.
pub fn is_listed(
    outlines: &[WrongAnswers],
    places: &[WrongAnswers],
    at: (usize, usize),
    cpp: &str,
    rust: &str,
) -> bool {
    let listed = |known: &[WrongAnswers]| {
        (known.iter())
            .find(|w| w.at.contains(&at))
            .map(|known| known.why)
    };
    if outline(cpp) != outline(rust) {
        listed(outlines).is_some_and(|why| match why {
            LEFT_OPEN => only_closes_code(cpp, rust) && outline(rust).len() > outline(cpp).len(),
            REFUSED_TAB => without_bullets(cpp) == without_bullets(rust),
            _ => lines_as_typed(cpp) == lines_as_typed(rust),
        })
    } else {
        let is_indented_otherwise = unindented(cpp) == unindented(rust);
        listed(places).is_some()
            && is_indented_otherwise
            && misread_items(rust) < misread_items(cpp)
    }
}

/// Every listed difference was met.
pub fn assert_all_met(known: &[WrongAnswers], met: &[(usize, usize)]) {
    for w in known {
        for at in w.at {
            assert!(met.contains(at), "{at:?} no longer differs ({})", w.why);
        }
    }
}
