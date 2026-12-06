//! `ItemRef` — a stable address of a line or a block of a note, for tools that read a note now
//! and change it later (`itemref.h`; brulion-cli: `task done "Dom.md#L12@3f9a01bc"`).
//!
//! ```text
//! "Projekty/Dom.md#L12@3f9a01bc"   line 12 (1-based, as editors count) whose text hashes to
//!                                  3f9a01bc (line_hash(): 8 hex digits of FNV-1a over its UTF-8)
//! "Projekty/Dom.md#L12"            line 12, whatever it holds now
//! "Dom.md#^abc123", "Dom#^abc123"  the block with id abc123 in that page
//! "^abc123", "((abc123))"          the block with that id anywhere in the notebook
//! ```
//!
//! [`resolve`] finds the line again after other lines were inserted or removed: the hash first at
//! the line itself, then at the nearest line within ±50 lines holding the same text (Moved); the
//! line is Stale when its text changed (or it is too far away), so a tool never edits the wrong
//! task.

use brulion_markdown::{VaultConfig, parse_note};
use brulion_text::{fnv1a64_hex, split_lines};
use brulion_util::strings::utf16_len;
use jiff::tz::TimeZone;

use crate::support::trimmed;

const MAX_REF_LENGTH: usize = 4096;
const MAX_BLOCK_ID_LENGTH: usize = 128;
const LINE_HASH_LENGTH: usize = 8;
const SEARCH_RADIUS: i64 = 50;

/// A parsed reference.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ItemRef {
    /// The page part as written (a path or a page name; "" for "^id" / "((id))").
    pub page: String,
    /// 0-based line (written 1-based after "#L"); `None` where the C++ has -1.
    pub line: Option<usize>,
    /// 8 lower-case hex digits, "" when none.
    pub line_hash: String,
    /// Without '^', "" when none.
    pub block_id: String,
}

impl ItemRef {
    pub fn has_line(&self) -> bool {
        self.line.is_some()
    }

    pub fn has_block(&self) -> bool {
        !self.block_id.is_empty()
    }
}

fn is_hex(s: &str) -> bool {
    s.bytes()
        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// A block id: `^id` ids are [A-Za-z0-9_-]; Logseq ids are UUIDs (hex and dashes).
fn is_block_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_BLOCK_ID_LENGTH
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

/// A reference to the block `id` of `page` ("": anywhere); `None` for a malformed id.
fn block_ref(page: &str, id: &str) -> Option<ItemRef> {
    is_block_id(id).then(|| ItemRef {
        page: page.to_owned(),
        block_id: id.to_owned(),
        ..ItemRef::default()
    })
}

/// 8 hex digits of FNV-1a 64 over the UTF-8 of `line_text` (the line without its terminator).
pub fn line_hash(line_text: &str) -> String {
    fnv1a64_hex(line_text.as_bytes())[..LINE_HASH_LENGTH].to_owned()
}

/// "path#L13@hash" for 0-based `line` of `path` holding `line_text`.
pub fn format_line_ref(path: &str, line: usize, line_text: &str) -> String {
    format!("{path}#L{}@{}", line + 1, line_hash(line_text))
}

/// "path#^id" ("^id" without a page).
pub fn format_block_ref(path: &str, block_id: &str) -> String {
    if path.is_empty() {
        format!("^{block_id}")
    } else {
        format!("{path}#^{block_id}")
    }
}

/// The ref as written by the formatters above ("^id" without a page).
pub fn format_ref(r: &ItemRef) -> String {
    if r.has_block() {
        return format_block_ref(&r.page, &r.block_id);
    }
    let mut out = r.page.clone();
    if let Some(line) = r.line {
        out.push_str(&format!("#L{}", line + 1));
        if !r.line_hash.is_empty() {
            out.push('@');
            out.push_str(&r.line_hash);
        }
    }
    out
}

/// Does `text` look like an item reference (it has "#L<n>", "#^id", or is "^id" / "((id))")?
pub fn looks_like_item_ref(text: &str) -> bool {
    let t = trimmed(text);
    if t.starts_with('^') || (t.starts_with("((") && t.ends_with("))")) {
        return true;
    }
    // `#(L\d|\^)` (PCRE2's `\d` is ASCII).
    let b = t.as_bytes();
    b.iter().enumerate().any(|(i, &c)| {
        c == b'#'
            && match b.get(i + 1) {
                Some(b'^') => true,
                Some(b'L') => b.get(i + 2).is_some_and(u8::is_ascii_digit),
                _ => false,
            }
    })
}

/// Parse a reference; `None` for malformed input ("#L", "#L0", "#L-1", "@zz", a NUL character, an
/// id with characters ids never have, more than 4096 characters). A plain page name without
/// "#L" / "#^" parses as {page} only.
pub fn parse_item_ref(raw: &str) -> Option<ItemRef> {
    if utf16_len(raw) > MAX_REF_LENGTH || raw.contains('\0') {
        return None;
    }
    let t = trimmed(raw);
    if t.is_empty() {
        return None;
    }
    // ((id)) and ^id: a block anywhere ("((" and "))" cannot overlap: at least four characters).
    if t.starts_with("((") && t.ends_with("))") && t.len() >= 4 {
        return block_ref("", trimmed(&t[2..t.len() - 2]));
    }
    if let Some(id) = t.strip_prefix('^') {
        return block_ref("", id);
    }
    // page#^id, page#L12[@hash]; anything else is a page name / path.
    let Some(hash) = t.rfind('#') else {
        return Some(ItemRef {
            page: t.to_owned(),
            ..ItemRef::default()
        });
    };
    let page = trimmed(&t[..hash]);
    let fragment = &t[hash + 1..];
    if let Some(id) = fragment.strip_prefix('^') {
        return if page.is_empty() {
            None
        } else {
            block_ref(page, id)
        };
    }
    // "#L12": a line ("#L", "#L-1", "#L+1" are malformed line refs); "#Lato" is part of a name.
    let line_ref = fragment.strip_prefix('L').is_some_and(|after| {
        match after.chars().next() {
            None => true,
            // `QChar::isDigit` of one UTF-16 unit: a character above U+FFFF is no digit.
            Some(c) => {
                (c.len_utf16() == 1 && brulion_util::unicode::is_digit(c))
                    || matches!(c, '-' | '+' | '@')
            }
        }
    });
    if !line_ref {
        // "#" inside a name ("C# notes.md", "Plan#Lato"): a page name.
        return Some(ItemRef {
            page: t.to_owned(),
            ..ItemRef::default()
        });
    }
    let mut rest = &fragment[1..];
    let mut digest = "";
    if let Some(at) = rest.find('@') {
        digest = &rest[at + 1..];
        rest = &rest[..at];
        if digest.len() != LINE_HASH_LENGTH || !is_hex(digest) {
            return None;
        }
    }
    let number = brulion_qt::string_to_i32(rest)?;
    if number < 1 || rest.starts_with('+') || page.is_empty() {
        return None;
    }
    Some(ItemRef {
        page: page.to_owned(),
        line: Some(usize::try_from(number - 1).ok()?),
        line_hash: digest.to_owned(),
        block_id: String::new(),
    })
}

/// How [`resolve`] found the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResolvedStatus {
    /// The line is where the ref says (and holds the text it hashed).
    Ok,
    /// The text is at another line now (`line`).
    Moved,
    /// The line's text changed: nothing safe to edit.
    Stale,
    /// No such line or block.
    #[default]
    NotFound,
}

/// [`resolve`]'s answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ResolvedLine {
    pub status: ResolvedStatus,
    /// 0-based; `None` where the C++ has -1.
    pub line: Option<usize>,
}

/// Find `r`'s line in `content`: by block id (the block's first line: `^id` or Logseq `id::`),
/// else by line and hash (see the module's comment); a ref without a hash takes the line as it
/// is. `time_zone` is the zone clocks in the note are measured in (the parse needs one, R7).
pub fn resolve(
    content: &str,
    r: &ItemRef,
    config: &VaultConfig,
    time_zone: &TimeZone,
) -> ResolvedLine {
    if r.has_block() {
        let note = parse_note("", content, config, time_zone);
        return match note
            .block_ids
            .get(&r.block_id)
            .and_then(|&i| note.blocks.get(i))
        {
            Some(block) => ResolvedLine {
                status: ResolvedStatus::Ok,
                line: Some(block.line),
            },
            None => ResolvedLine::default(),
        };
    }
    let Some(ref_line) = r.line else {
        return ResolvedLine::default();
    };
    let lines = split_lines(content);
    // The final empty "line" after a trailing terminator is no line of the note.
    let mut count = lines.len();
    if count > 1 && lines[count - 1].text.is_empty() && lines[count - 1].eol.is_none() {
        count -= 1;
    }
    let ref_line = i64::try_from(ref_line).unwrap_or(i64::MAX - SEARCH_RADIUS - 1);
    // (i64: the lines near a ref's line, which may be huge, cannot overflow.)
    let holds_text = |line: i64| {
        usize::try_from(line).is_ok_and(|l| {
            l < count && (r.line_hash.is_empty() || line_hash(lines[l].text) == r.line_hash)
        })
    };
    let found = |status: ResolvedStatus, line: i64| ResolvedLine {
        status,
        line: usize::try_from(line).ok(),
    };
    if holds_text(ref_line) {
        return found(ResolvedStatus::Ok, ref_line);
    }
    if r.line_hash.is_empty() {
        return ResolvedLine::default(); // no such line
    }
    // Lines inserted or removed above: the same text nearby (the nearest wins, above first).
    for d in 1..=SEARCH_RADIUS {
        for candidate in [ref_line - d, ref_line + d] {
            if holds_text(candidate) {
                return found(ResolvedStatus::Moved, candidate);
            }
        }
    }
    // The ref was taken from another text (the line changed, or the note got shorter).
    ResolvedLine {
        status: ResolvedStatus::Stale,
        line: usize::try_from(ref_line).ok().filter(|&l| l < count),
    }
}
