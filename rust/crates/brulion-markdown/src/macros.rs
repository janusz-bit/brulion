//! Macros of extensions in a note's text (`macros.h`, SYNTAX §13 "Macros", docs/EXTENSIONS.md
//! "Macros"): `{{ext:<extension>/<macro> <arguments>}}` — a value an extension computes, shown in
//! the text where the macro stands (the note keeps the macro as written).
//!
//! ```text
//! {{ext:silownia/rekord Przysiad}}         the gym's record of the squat: "120 kg × 3"
//! {{ext:nawyki/seria Czytanie}}            a habit's streak
//! {{ ext:licznik-slow/dzis }}              blanks inside the braces are allowed
//! ```
//!
//! `{{…}}` is a macro in Logseq too and Brulion's templates use it for their variables; the
//! `ext:` prefix and the `/` are none of theirs, so a Logseq macro and a template variable stay
//! text. Also ```` ```view ```` blocks ([`parse_view_block`]) and what a macro shows
//! ([`MacroView`]).
//!
//! Positions are byte offsets (R5); the limits (2000 characters of a macro, 500 of an argument,
//! 64 of a name) count UTF-16 units, as the C++ does. Name characters are looked at as the C++'s
//! `QChar`s: a letter outside the BMP (two UTF-16 units) is no name character.
//!
//! # Differences from the C++
//!
//! * An argument cut at 500 UTF-16 units never ends in half a surrogate pair: a character across
//!   the limit is left out (the C++ keeps its high surrogate, which a facade shows as U+FFFD).
//! * [`ViewBlock::params`] is ordered by UTF-8 bytes (the crate-wide `QMap` difference).

use std::collections::BTreeMap;

use brulion_util::strings::utf16_len;
use brulion_util::unicode::{eq_ignore_case, is_letter_or_number};

use crate::lines::mask_inline_code;
use crate::value::Value;

/// A macro found in a text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MacroSpan {
    /// The `{{` (byte offset).
    pub from: usize,
    /// After the `}}`.
    pub to: usize,
    /// The extension's id, lower case ("silownia").
    pub extension: String,
    /// The macro's name as written ("rekord").
    pub name: String,
    /// What follows the name, trimmed ("Przysiad"); "" for none.
    pub arguments: String,
}

/// The longest macro, `{{` to `}}`, in UTF-16 units: a longer one is text.
pub const MAX_MACRO_LENGTH: usize = 2000;

const MAX_ARGUMENTS: usize = 32;
const MAX_ARGUMENT_LENGTH: usize = 500;

fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

fn is_id_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-' || c == b'_'
}

/// `QChar::isLetterOrNumber` of one UTF-16 unit: false for a character outside the BMP.
fn is_bmp_letter_or_number(c: char) -> bool {
    (c as u32) <= 0xFFFF && is_letter_or_number(c)
}

fn is_name_char(c: char) -> bool {
    is_bmp_letter_or_number(c) || c == '-' || c == '_' || c == '.'
}

/// UTF-16 units of the byte `c` begins (0 for a continuation byte).
fn utf16_units_of_byte(c: u8) -> usize {
    match c {
        0x80..=0xBF => 0,
        0xF0..=0xFF => 2,
        _ => 1,
    }
}

/// `s` without `prefix`, letter case aside (`QStringView::startsWith(…, Qt::CaseInsensitive)`:
/// as many characters as `prefix` has, compared by simple case folding); `None` when it does not
/// start with it.
pub(crate) fn strip_prefix_ignore_case<'s>(s: &'s str, prefix: &str) -> Option<&'s str> {
    let count = prefix.chars().count();
    let mut ends = s
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(s.len()));
    let end = ends.nth(count)?;
    eq_ignore_case(&s[..end], prefix).then(|| &s[end..])
}

/// The arguments read from `masked[from..to]`; with `original` (the unmasked text), each masked
/// character becomes as many spaces as it has UTF-16 units (as in the C++'s masked text).
fn arguments_of(masked: &str, original: Option<&str>, from: usize, to: usize) -> String {
    let Some(original) = original else {
        return masked[from..to].trim().to_string();
    };
    let mb = masked.as_bytes();
    let mut out = String::with_capacity(to - from);
    for (k, c) in original[from..to].char_indices() {
        let p = from + k;
        if c != ' ' && mb[p] == b' ' {
            for _ in 0..c.len_utf16() {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
    }
    out.trim().to_string()
}

fn find_macros_impl(text: &str, original: Option<&str>) -> Vec<MacroSpan> {
    let b = text.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let mut search_from = 0;
    while let Some(found) = text[search_from..].find("{{") {
        let open = search_from + found;
        search_from = open + 1;
        if open > 0 && b[open - 1] == b'\\' {
            continue; // \{{ext:…}}: text
        }
        let mut i = open + 2;
        while i < n && is_blank(b[i]) {
            i += 1;
        }
        // No other character folds to `e`, `x`, `t` or `:`: an ASCII comparison is the C++'s.
        if n - i < 4 || !b[i..i + 4].eq_ignore_ascii_case(b"ext:") {
            continue;
        }
        i += 4;
        let id_start = i;
        while i < n && is_id_byte(b[i]) {
            i += 1;
        }
        if i == id_start || i >= n || b[i] != b'/' {
            continue;
        }
        let extension = text[id_start..i].to_ascii_lowercase();
        i += 1;
        let name_start = i;
        for c in text[i..].chars() {
            if !is_name_char(c) {
                break;
            }
            i += c.len_utf8();
        }
        if i == name_start {
            continue;
        }
        let name_end = i;
        while i < n && is_blank(b[i]) {
            i += 1;
        }
        let mut close = None;
        let mut arguments = String::new();
        // UTF-16 units from `open` to `i` (all ASCII but the name).
        let mut units = utf16_len(&text[open..i]);
        if b[i..].starts_with(b"}}") {
            close = Some(i);
        } else if i > name_end {
            // The arguments: up to the first `}}` of the line, with no `{{` before it.
            let mut k = i;
            while k + 1 < n && units <= MAX_MACRO_LENGTH {
                let c = b[k];
                if c == b'\n' || c == b'\r' {
                    break;
                }
                if c == b'{' && b[k + 1] == b'{' {
                    break;
                }
                if c == b'}' && b[k + 1] == b'}' {
                    close = Some(k);
                    break;
                }
                units += utf16_units_of_byte(c);
                k += 1;
            }
            if let Some(close) = close {
                arguments = arguments_of(text, original, i, close);
            }
        }
        let Some(close) = close else {
            continue;
        };
        if utf16_len(&text[open..close]) + 2 > MAX_MACRO_LENGTH {
            continue;
        }
        out.push(MacroSpan {
            from: open,
            to: close + 2,
            extension,
            name: text[name_start..name_end].to_string(),
            arguments,
        });
        search_from = close + 2;
    }
    out
}

/// Every macro of `text`, in order, never overlapping: `{{`, blanks, `ext:` (any case), an id
/// (ASCII letters, digits, `-`, `_`), `/`, a name (letters of any script, digits, `-`, `_`, `.`),
/// then `}}` — or blanks and the arguments up to the first `}}` of the same line. Arguments may
/// not hold `{{` (the inner one may start a macro). Code spans, comments and formulas are not
/// looked into: pass the text with them blanked when that matters. A backslash before the first
/// `{` (`\{{ext:a/b}}`) makes it text. Linear time.
pub fn find_macros(text: &str) -> Vec<MacroSpan> {
    find_macros_impl(text, None)
}

/// The arguments of a macro as a list: split at commas outside double quotes, each trimmed, the
/// quotes of a quoted one taken away (`Wyciskanie leżąc` → one, `a, "b, c"` → `a` and `b, c`,
/// `""` → an empty one). At most 32 arguments (the rest are the last one's) and 500 UTF-16 units
/// each.
pub fn macro_arguments(arguments: &str) -> Vec<String> {
    let mut out = Vec::new();
    if arguments.trim().is_empty() {
        return out;
    }
    let mut current = String::new();
    let mut current_units = 0;
    let mut quoted = false;
    let finish = |current: &mut String, out: &mut Vec<String>| {
        let mut arg = current.trim();
        if arg.len() >= 2 && arg.starts_with('"') && arg.ends_with('"') {
            arg = &arg[1..arg.len() - 1];
        }
        // At most 500 UTF-16 units, never half a character.
        let mut units = 0;
        let mut end = arg.len();
        for (k, c) in arg.char_indices() {
            units += c.len_utf16();
            if units > MAX_ARGUMENT_LENGTH {
                end = k;
                break;
            }
        }
        out.push(arg[..end].to_string());
        current.clear();
    };
    for c in arguments.chars() {
        if c == '"' {
            quoted = !quoted;
        }
        if c == ',' && !quoted && out.len() < MAX_ARGUMENTS - 1 {
            finish(&mut current, &mut out);
            current_units = 0;
            continue;
        }
        if current_units <= MAX_ARGUMENT_LENGTH + 2 {
            current.push(c);
            current_units += c.len_utf16();
        }
    }
    finish(&mut current, &mut out);
    out
}

/// A macro as written: `{{ext:silownia/rekord Przysiad}}` (`{{ext:a/b}}` without arguments).
pub fn macro_source(extension: &str, name: &str, arguments: &str) -> String {
    if arguments.is_empty() {
        format!("{{{{ext:{extension}/{name}}}}}")
    } else {
        format!("{{{{ext:{extension}/{name} {arguments}}}}}")
    }
}

/// True for a name `brulion.macro` (and `brulion.variable`) accepts: 1 … 64 letters, digits, `-`,
/// `_`, `.`, the first a letter or a digit.
pub fn is_macro_name(name: &str) -> bool {
    let Some(first) = name.chars().next() else {
        return false;
    };
    utf16_len(name) <= 64 && is_bmp_letter_or_number(first) && name.chars().all(is_name_char)
}

/// One piece of what a macro shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MacroPieceKind {
    #[default]
    Text,
    Link,
    Code,
}

/// What a macro shows (`RenderContext::macro`): text, a link or code (always escaped, never HTML).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MacroPiece {
    pub kind: MacroPieceKind,
    /// What it shows (a link's label).
    pub text: String,
    /// Link: the page it opens (as a `[[link]]` names it).
    pub page: String,
    /// "", "muted", "success", "danger", "accent".
    pub tone: String,
    pub bold: bool,
}

/// The state of a [`MacroView`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MacroViewState {
    /// `pieces`.
    #[default]
    Ok,
    /// Being computed (nothing yet to show).
    Pending,
    /// Its extension waits for approval on this device: a placeholder to approve.
    Unapproved,
    /// Its extension is switched off on this device (or not running).
    Off,
    /// No such extension or macro.
    Unknown,
    /// It failed: `message`.
    Error,
    /// The page has more macros than are computed (`message` says how many).
    TooMany,
}

/// What a macro shows, or a placeholder.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MacroView {
    pub state: MacroViewState,
    pub pieces: Vec<MacroPiece>,
    pub message: String,
}

/// A link `[[page|label]]` (`[[page]]` when the label is empty or the page).
fn link_text(page: &str, label: &str) -> String {
    if label.is_empty() || label == page {
        format!("[[{page}]]")
    } else {
        format!("[[{page}|{label}]]")
    }
}

/// A view as one line of text (a test's, a log's): the pieces' texts, a link as `[[page|label]]`,
/// code in backticks; a placeholder as "`<state>: message`".
pub fn macro_view_text(view: &MacroView) -> String {
    match view.state {
        MacroViewState::Ok => {}
        MacroViewState::Pending => return "pending".to_string(),
        MacroViewState::Unapproved => return "unapproved".to_string(),
        MacroViewState::Off => return "off".to_string(),
        MacroViewState::Unknown => return "unknown".to_string(),
        MacroViewState::Error => return format!("error: {}", view.message),
        MacroViewState::TooMany => return format!("too many: {}", view.message),
    }
    let mut out = String::new();
    for p in &view.pieces {
        match p.kind {
            MacroPieceKind::Text => out.push_str(&p.text),
            MacroPieceKind::Link => out.push_str(&link_text(&p.page, &p.text)),
            MacroPieceKind::Code => {
                out.push('`');
                out.push_str(&p.text);
                out.push('`');
            }
        }
    }
    out
}

/// A ```` ```view ```` block (SYNTAX §13 "View blocks"): an extension's view drawn in the page —
/// its first line names it, `<extension>/<view>` (`view:` before it may be written), the lines
/// after it are the view's params, `key: value` (keys of letters, digits, `-`, `_`; values as
/// written, trimmed; a key again replaces it); blank lines and `#` / `//` comments are skipped.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ViewBlock {
    /// Lower case ("silownia"); "" when the block names no view.
    pub extension: String,
    /// As written ("dzis").
    pub view: String,
    /// key → text ([`Value::String`]).
    pub params: BTreeMap<String, Value>,
    /// Why it names no view, or a line it could not read ("line 3: not key: value"); "" fine.
    pub problem: String,
}

/// The fence language of view blocks: "view".
pub const VIEW_BLOCK_LANGUAGE: &str = "view";

/// The block's inner text (between its fences) read: at most 64 params, 64 KB (UTF-16 units) of
/// text.
pub fn parse_view_block(source: &str) -> ViewBlock {
    const MAX_SOURCE: usize = 64 * 1024;
    const MAX_PARAMS: usize = 64;
    let mut out = ViewBlock::default();
    if utf16_len(source) > MAX_SOURCE {
        out.problem = "the block is longer than 64 KB".to_string();
        return out;
    }
    for (index, raw) in source.split('\n').enumerate() {
        let number = index + 1;
        let mut line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        if out.extension.is_empty() {
            if let Some(rest) = strip_prefix_ignore_case(line, "view:") {
                line = rest.trim();
            }
            let slash = line.find('/').filter(|&s| s > 0);
            let id = slash.map_or("", |s| &line[..s]);
            let view = slash.map_or("", |s| line[s + 1..].trim());
            let id_ok = !id.is_empty()
                && utf16_len(id) <= 64
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            if !id_ok || !is_macro_name(view) {
                out.problem =
                    format!("line {number}: the first line names the view, <extension>/<view>");
                return out;
            }
            out.extension = id.to_ascii_lowercase();
            out.view = view.to_string();
            continue;
        }
        let colon = line.find(':').filter(|&c| c > 0);
        let key = colon.map_or("", |c| line[..c].trim());
        let key_ok = !key.is_empty()
            && utf16_len(key) <= 64
            && key
                .chars()
                .all(|c| is_bmp_letter_or_number(c) || c == '-' || c == '_');
        let Some(colon) = colon.filter(|_| key_ok) else {
            if out.problem.is_empty() {
                out.problem = format!("line {number}: not key: value");
            }
            continue;
        };
        if out.params.len() >= MAX_PARAMS && !out.params.contains_key(key) {
            if out.problem.is_empty() {
                out.problem = format!("more than {MAX_PARAMS} params");
            }
            continue;
        }
        out.params.insert(
            key.to_string(),
            Value::String(line[colon + 1..].trim().to_string()),
        );
    }
    if out.extension.is_empty() && out.problem.is_empty() {
        out.problem = "the first line names the view, <extension>/<view>".to_string();
    }
    out
}

/// The macros of a whole note's text, outside fenced code, code spans and `%%comments%%` (a macro
/// there is text): positions in `content`.
pub fn find_macros_in_note(content: &str) -> Vec<MacroSpan> {
    let mut out = Vec::new();
    let mut fence = '\0';
    let mut fence_length = 0;
    let mut start = 0;
    loop {
        let end = content[start..]
            .find('\n')
            .map_or(content.len(), |e| start + e);
        let line = &content[start..end];
        // Fenced code: from a line of three or more backticks or tildes to one of the same
        // character at least as long (a list item's indented fence too).
        let trimmed = line.trim();
        let marker = if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
            trimmed[2..].trim()
        } else {
            trimmed
        };
        let first = marker.chars().next().unwrap_or('\0');
        let run = if first == '`' || first == '~' {
            marker.bytes().take_while(|&c| c == first as u8).count()
        } else {
            0
        };
        if fence_length > 0 {
            if first == fence && run >= fence_length && marker[run..].trim().is_empty() {
                fence_length = 0;
            }
        } else if run >= 3 {
            fence = first;
            fence_length = run;
        } else if line.contains("{{") {
            let masked = mask_inline_code(line);
            for mut m in find_macros_impl(&masked, Some(line)) {
                m.from += start;
                m.to += start;
                out.push(m);
            }
        }
        if end >= content.len() {
            break;
        }
        start = end + 1;
    }
    out
}

/// `content` with every macro [`find_macros_in_note`] finds replaced by `value(macro)` — or kept
/// as written when it gives `None`. Everything else stays byte for byte (the rendered exports:
/// SYNTAX §13 "Macros").
pub fn replace_macros<F>(content: &str, mut value: F) -> String
where
    F: FnMut(&MacroSpan) -> Option<String>,
{
    let mut out = String::with_capacity(content.len());
    let mut last = 0;
    for m in find_macros_in_note(content) {
        let Some(text) = value(&m) else {
            continue;
        };
        out.push_str(&content[last..m.from]);
        out.push_str(&text);
        last = m.to;
    }
    out.push_str(&content[last..]);
    out
}

/// A macro's view as Markdown text, for a document made from the note (an export): text escaped
/// (`\*`, `\[` …), bold `**…**`, a link `[[page|label]]`, code in backticks; "" for a placeholder.
pub fn macro_markdown(view: &MacroView) -> String {
    if view.state != MacroViewState::Ok {
        return String::new();
    }
    let escaped = |text: &str| {
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            if "\\`*_[]#<>~=|$!{}".contains(c) {
                out.push('\\');
            }
            out.push(if c == '\n' || c == '\r' { ' ' } else { c });
        }
        out
    };
    let unbracketed = |s: &str| s.replace(['[', ']', '|'], "");
    let mut out = String::new();
    for p in &view.pieces {
        let piece = match p.kind {
            MacroPieceKind::Text => escaped(&p.text),
            MacroPieceKind::Link => link_text(&unbracketed(&p.page), &unbracketed(&p.text)),
            MacroPieceKind::Code => format!("`{}`", p.text.replace('`', "'")),
        };
        if p.bold && p.kind != MacroPieceKind::Link {
            out.push_str("**");
            out.push_str(&piece);
            out.push_str("**");
        } else {
            out.push_str(&piece);
        }
    }
    out
}
