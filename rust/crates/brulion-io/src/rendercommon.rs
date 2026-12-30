//! What the renderers of the exporters share (the HTML renderer and the Pandoc one) (`rendercommon_p.h`,
//! `rendercommon.cpp`): inline "atoms" (spans replaced by rendered output) with CommonMark-like
//! emphasis between them, code spans and comments, and block helpers (list markers, the nesting
//! limit, table cells, callout titles, list items that are one fenced block).

use std::collections::HashMap;
use std::sync::LazyLock;

use brulion_markdown::encrypted::{find_encrypted_fragments, may_contain_encrypted};
use brulion_markdown::highlight::{HighlightColor, find_mark_pairs};
use brulion_markdown::{Block, BlockKind, Link, LinkKind, ParsedNote};
use brulion_qurl::Url;
use brulion_util::paths;
use brulion_util::unicode::{is_digit, is_punct, is_space, to_lower};
use regex::Regex;

use crate::htmlutil::WS;

/// A span of inline text [from, to) replaced by `out` (already rendered; empty hides it).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InlineAtom {
    pub from: usize,
    pub to: usize,
    pub out: String,
    /// The two tags of a `<mark>` pair share a number (≥ 0): rendered only when both are kept, else
    /// as text.
    pub pair: i32,
}

impl InlineAtom {
    pub fn new(from: usize, to: usize, out: impl Into<String>) -> InlineAtom {
        InlineAtom {
            from,
            to,
            out: out.into(),
            pair: -1,
        }
    }
}

/// Opening and closing markup of an emphasis: `ch` is '*' or '_' (`count` 1 = emphasis, 2 =
/// strong), '~' (strikethrough) or '=' (highlight).
pub type EmphasisMarks<'a> = &'a dyn Fn(char, i32) -> (String, String);
/// Output of plain text between atoms (also unmatched delimiters).
pub type TextOutput<'a> = &'a dyn Fn(&str) -> String;

// --- emphasis (CommonMark-like delimiter runs, as in the editor's InlineRenderer) -----------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PieceType {
    Text,
    Atom,
    Delim,
}

#[derive(Debug, Clone)]
struct Piece {
    kind: PieceType,
    from: usize,
    to: usize,
    out: String,
    ch: char,
    remaining: i32,
    can_open: bool,
    can_close: bool,
    open_tags: String,
    close_tags: String,
}

impl Piece {
    fn text(from: usize, to: usize) -> Piece {
        Piece {
            kind: PieceType::Text,
            from,
            to,
            out: String::new(),
            ch: ' ',
            remaining: 0,
            can_open: false,
            can_close: false,
            open_tags: String::new(),
            close_tags: String::new(),
        }
    }
}

fn is_delim_char(c: u8) -> bool {
    matches!(c, b'*' | b'_' | b'~' | b'=')
}

fn is_punctuation(c: char) -> bool {
    is_punct(c) || is_symbol(c)
}

/// `QChar::isSymbol`: the S* categories.
fn is_symbol(c: char) -> bool {
    use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};
    matches!(
        c.general_category(),
        GeneralCategory::MathSymbol
            | GeneralCategory::CurrencySymbol
            | GeneralCategory::ModifierSymbol
            | GeneralCategory::OtherSymbol
    )
}

fn build_pieces(text: &str, atoms: &[InlineAtom]) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    let bytes = text.as_bytes();
    let add_gap = |pieces: &mut Vec<Piece>, a: usize, b: usize, before: char, after: char| {
        let mut text_start = a;
        let mut i = a;
        while i < b {
            let c = bytes[i];
            if !is_delim_char(c) {
                i += 1;
                continue;
            }
            let mut j = i;
            while j < b && bytes[j] == c {
                j += 1;
            }
            let len = j - i;
            if (c == b'~' || c == b'=') && len != 2 {
                i = j;
                continue;
            }
            if i > text_start {
                pieces.push(Piece::text(text_start, i));
            }
            let prev = if i > a {
                text[..i].chars().next_back().unwrap_or(before)
            } else {
                before
            };
            let next = if j < b {
                text[j..].chars().next().unwrap_or(after)
            } else {
                after
            };
            let prev_space = is_space(prev);
            let next_space = is_space(next);
            let left = !next_space && (!is_punctuation(next) || prev_space || is_punctuation(prev));
            let right =
                !prev_space && (!is_punctuation(prev) || next_space || is_punctuation(next));
            // An '_' run inside a word (left- and right-flanking) opens only after punctuation and
            // closes only before it.
            let underscore = c == b'_';
            pieces.push(Piece {
                kind: PieceType::Delim,
                from: i,
                to: j,
                out: String::new(),
                ch: char::from(c),
                remaining: len as i32,
                can_open: left && (!underscore || !right || is_punctuation(prev)),
                can_close: right && (!underscore || !left || is_punctuation(next)),
                open_tags: String::new(),
                close_tags: String::new(),
            });
            i = j;
            text_start = j;
        }
        if b > text_start {
            pieces.push(Piece::text(text_start, b));
        }
    };
    // Next to a delimiter run, an atom that shows something is like a letter, a hidden one like a
    // space.
    let mut pos = 0;
    let mut before = ' ';
    for atom in atoms {
        let edge = if atom.out.is_empty() { ' ' } else { 'a' };
        add_gap(&mut pieces, pos, atom.from, before, edge);
        pieces.push(Piece {
            kind: PieceType::Atom,
            from: atom.from,
            to: atom.to,
            out: atom.out.clone(),
            ..Piece::text(atom.from, atom.to)
        });
        pos = atom.to;
        before = edge;
    }
    add_gap(&mut pieces, pos, text.len(), before, ' ');
    pieces
}

fn delim_slot(c: char) -> usize {
    match c {
        '*' => 0,
        '_' => 1,
        '~' => 2,
        _ => 3,
    }
}

fn process_emphasis(pieces: &mut [Piece], marks: EmphasisMarks<'_>) {
    let mut openers: Vec<usize> = Vec::new();
    let mut bottom = [0usize; 4];
    for k in 0..pieces.len() {
        if pieces[k].kind != PieceType::Delim {
            continue;
        }
        if pieces[k].can_close {
            let slot = delim_slot(pieces[k].ch);
            while pieces[k].remaining > 0 {
                let found = (bottom[slot]..openers.len())
                    .rev()
                    .find(|&s| pieces[openers[s]].ch == pieces[k].ch);
                let Some(found) = found else {
                    bottom[slot] = openers.len();
                    break;
                };
                let o = openers[found];
                let ch = pieces[k].ch;
                let emphasis = ch == '*' || ch == '_';
                let used = if emphasis {
                    if pieces[o].remaining >= 2 && pieces[k].remaining >= 2 {
                        2
                    } else {
                        1
                    }
                } else {
                    2
                };
                let (open, close) = marks(ch, used);
                pieces[o].open_tags.insert_str(0, &open);
                pieces[k].close_tags.push_str(&close);
                pieces[o].remaining -= used;
                pieces[k].remaining -= used;
                let size = found + usize::from(pieces[o].remaining > 0);
                openers.truncate(size);
                for b in &mut bottom {
                    *b = (*b).min(size);
                }
            }
        }
        if pieces[k].can_open && pieces[k].remaining > 0 {
            openers.push(k);
        }
    }
}

/// `text` with `atoms` (any order, overlapping ones dropped: the earliest and longest wins)
/// replaced and emphasis delimiter runs (`*`, `_`, `~~`, `==`) between them paired.
pub fn render_atoms(
    text: &str,
    mut atoms: Vec<InlineAtom>,
    marks: EmphasisMarks<'_>,
    plain: TextOutput<'_>,
) -> String {
    atoms.sort_by(|a, b| a.from.cmp(&b.from).then(b.to.cmp(&a.to)));
    let mut kept: Vec<InlineAtom> = Vec::new();
    let mut end = 0;
    for a in atoms {
        if a.from >= end && a.to > a.from {
            end = a.to;
            kept.push(a);
        }
    }
    // A mark tag whose partner went with another construct is text.
    let mut mark_tags: HashMap<i32, i32> = HashMap::new();
    for a in &kept {
        if a.pair >= 0 {
            *mark_tags.entry(a.pair).or_insert(0) += 1;
        }
    }
    for a in &mut kept {
        if a.pair >= 0 && mark_tags.get(&a.pair) != Some(&2) {
            a.out = plain(&text[a.from..a.to]);
        }
    }
    let mut pieces = build_pieces(text, &kept);
    process_emphasis(&mut pieces, marks);
    let mut out = String::new();
    for p in &pieces {
        match p.kind {
            PieceType::Text => out.push_str(&plain(&text[p.from..p.to])),
            PieceType::Atom => out.push_str(&p.out),
            PieceType::Delim => {
                out.push_str(&p.close_tags);
                out.push_str(&plain(&p.ch.to_string().repeat(p.remaining as usize)));
                out.push_str(&p.open_tags);
            }
        }
    }
    out
}

/// The first position of `needle` in `hay` at or after `from`.
fn find_bytes(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from > hay.len() || hay.len() - from < needle.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| &hay[i..i + needle.len()] == needle)
}

/// Code spans and comments of `text` (blanked in `masked`, `mask_inline_code`): a code span becomes
/// `code(content)` (line breaks as spaces, one padding space stripped), `%%…%%` and `<!--…-->`
/// comments hidden atoms.
pub fn code_and_comment_atoms(
    text: &str,
    masked: &str,
    atoms: &mut Vec<InlineAtom>,
    code: &dyn Fn(&str) -> String,
) {
    let (t, m) = (text.as_bytes(), masked.as_bytes());
    let mut i = 0;
    while i < t.len() {
        if m[i] != b' ' || t[i] == b' ' {
            i += 1;
            continue;
        }
        if t[i] == b'`' {
            let mut n = 0;
            while i + n < t.len() && t[i + n] == b'`' {
                n += 1;
            }
            let mut j = i + n;
            let mut close: Option<usize> = None;
            while j < t.len() {
                if t[j] == b'`' {
                    let mut run = 0;
                    while j + run < t.len() && t[j + run] == b'`' {
                        run += 1;
                    }
                    if run == n && m[j] == b' ' {
                        close = Some(j);
                        break;
                    }
                    j += run;
                } else {
                    j += 1;
                }
            }
            let Some(close) = close else {
                i += n;
                continue;
            };
            let mut content = text[i + n..close]
                .replace("\r\n", " ")
                .replace(['\n', '\r'], " ");
            if content.len() >= 2
                && content.starts_with(' ')
                && content.ends_with(' ')
                && !content.trim().is_empty()
            {
                content = content[1..content.len() - 1].to_owned();
            }
            atoms.push(InlineAtom::new(i, close + n, code(&content)));
            i = close + n;
        } else if t[i..].starts_with(b"%%") {
            let close = find_bytes(t, b"%%", i + 2);
            let end = close.map_or(t.len(), |c| c + 2);
            atoms.push(InlineAtom::new(i, end, ""));
            i = end;
        } else if t[i..].starts_with(b"<!--") {
            let close = find_bytes(t, b"-->", i + 4);
            let end = close.map_or(t.len(), |c| c + 3);
            atoms.push(InlineAtom::new(i, end, ""));
            i = end;
        } else {
            i += 1;
        }
    }
    // Visible encrypted fragments (docs/SYNTAX.md §11 "Encrypted text"): a lock, never their
    // ciphertext (hidden ones are `%%` comments, above). What a hint holds is not rendered either.
    if may_contain_encrypted(masked) {
        for e in find_encrypted_fragments(masked) {
            atoms.push(InlineAtom::new(e.from, e.to, "\u{1F512}"));
        }
    }
}

/// The opening and closing output of a coloured highlight (docs/SYNTAX.md §11).
pub type HighlightMarks<'a> = &'a dyn Fn(HighlightColor) -> (String, String);

/// The `<mark>` pairs of `masked` (`find_mark_pairs`) as atom pairs: the tags replaced by
/// `marks(color)` — the palette colour, never the note's CSS.
pub fn mark_atoms(masked: &str, atoms: &mut Vec<InlineAtom>, marks: HighlightMarks<'_>) {
    for (pair, p) in find_mark_pairs(masked).iter().enumerate() {
        let (open, close) = marks(p.open.color);
        atoms.push(InlineAtom {
            from: p.open.from,
            to: p.open.to,
            out: open,
            pair: pair as i32,
        });
        atoms.push(InlineAtom {
            from: p.close.from,
            to: p.close.to,
            out: close,
            pair: pair as i32,
        });
    }
}

/// ASCII punctuation (what a backslash can escape).
pub fn is_ascii_punct(c: char) -> bool {
    matches!(c, '!'..='/' | ':'..='@' | '['..='`' | '{'..='~')
}

static SCHEME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9+.-]{1,31}:").expect("valid pattern"));

/// "scheme:" at the start of a link target.
pub fn has_scheme(target: &str) -> bool {
    SCHEME.is_match(target)
}

/// http, https and mailto URLs — the only external links exports make clickable.
pub fn safe_external(url: &str) -> bool {
    let Some(colon) = url.find(':').filter(|&c| c > 0) else {
        return false;
    };
    matches!(
        to_lower(&url[..colon]).as_str(),
        "http" | "https" | "mailto"
    )
}

/// An http: or https: URL with a host — a picture from the internet when a picture (`![](…)`,
/// `![[…]]`) names it (docs/SYNTAX.md §2; the app's `webpicture::isWebUrl`, without the network).
pub fn is_web_picture_target(target: &str) -> bool {
    let text = target.trim();
    if brulion_markdown::is_x_post_url(text)
        || brulion_markdown::is_youtube_url(text)
        || brulion_markdown::is_media_embed_url(text)
        || brulion_markdown::is_social_embed_url(text)
    {
        return false;
    }
    let lower = to_lower(text);
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return false;
    }
    let url = Url::new(text);
    url.is_valid() && !url.host().is_empty()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Audio,
    Video,
    Other,
}

/// The kind of an attachment by its file name (pictures as the app shows them).
pub fn media_kind(path: &str) -> MediaKind {
    if paths::is_picture_path(path) {
        MediaKind::Image
    } else if paths::is_audio_path(path) {
        MediaKind::Audio
    } else if paths::is_video_path(path) {
        MediaKind::Video
    } else {
        MediaKind::Other
    }
}

/// A link target with a non-Markdown extension.
pub fn is_attachment_target(target: &str) -> bool {
    let ext = paths::extension(target);
    !ext.is_empty() && ext != ".md" && ext != ".markdown"
}

/// What a link shows when it cannot be one (inside another link): its label, else its target.
pub fn visible_text(link: &Link, source: &str) -> String {
    match link.kind {
        LinkKind::Wiki | LinkKind::Embed | LinkKind::Markdown => {
            if !link.display.is_empty() {
                link.display.clone()
            } else if link.target.is_empty() {
                source.to_owned()
            } else {
                link.target.clone()
            }
        }
        LinkKind::BlockRef | LinkKind::BlockEmbed | LinkKind::Url => source.to_owned(),
    }
}

/// A numbered list item ("1." / "1)").
pub fn is_ordered_item(b: &Block) -> bool {
    let first = b.raw.trim();
    let digits: usize = first
        .chars()
        .take_while(|&c| is_digit(c))
        .map(char::len_utf8)
        .sum();
    digits > 0
        && first[digits..]
            .chars()
            .next()
            .is_some_and(|c| c == '.' || c == ')')
        && digits < first.len()
}

/// The list levels the renderers nest, far more than any outline has. On the deepest one each item
/// is followed by its descendants, in document order, at that level: the renderers recurse once
/// per level, and a hostile note's outline of thousands of levels must not overflow a thread's
/// stack (1 MB on Android). Nothing is left out.
pub const MAX_LIST_LEVELS: usize = 100;

/// `indices` (siblings on list level `level`, 0 = a top-level list) as a renderer lists them: those
/// blocks, or on the deepest level (`MAX_LIST_LEVELS - 1`) each one followed by its descendants
/// (the children of list items, any depth; found without recursion).
pub fn listed_items(note: &ParsedNote, indices: &[usize], level: usize) -> Vec<usize> {
    if level + 1 < MAX_LIST_LEVELS {
        return indices.to_vec();
    }
    let mut out = Vec::new();
    let mut todo: Vec<usize> = indices.iter().rev().copied().collect();
    while let Some(i) = todo.pop() {
        out.push(i);
        if note.blocks[i].kind == BlockKind::ListItem {
            todo.extend(note.blocks[i].children.iter().rev());
        }
    }
    out
}

/// Split a GFM table row into cells (`\|` is not a separator).
pub fn table_cells(row: &str) -> Vec<String> {
    let mut r = row.trim();
    if let Some(rest) = r.strip_prefix('|') {
        r = rest;
    }
    if r.ends_with('|') && !r.ends_with("\\|") {
        r = &r[..r.len() - 1];
    }
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut chars = r.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'|') {
            cell.push('|');
            chars.next();
        } else if c == '|' {
            cells.push(cell.trim().to_owned());
            cell.clear();
        } else {
            cell.push(c);
        }
    }
    cells.push(cell.trim().to_owned());
    cells
}

static CALLOUT_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"^{WS}*>?{WS}*\[![^\]]*\][+-]?{WS}*")).expect("valid pattern")
});

/// The callout title: the first text line without `[!type]±`, else the type capitalised.
pub fn callout_title(b: &Block) -> String {
    let first_line = b.text.split('\n').next().unwrap_or("");
    let first = CALLOUT_HEADER.replace(first_line, "").trim().to_owned();
    if !first.is_empty() {
        return first;
    }
    let kind = b
        .properties
        .get("callouttype")
        .map(|v| v.to_qstring())
        .unwrap_or_default();
    let mut chars = kind.chars();
    match chars.next() {
        None => String::new(),
        Some(c) => format!(
            "{}{}",
            brulion_util::unicode::to_upper(&c.to_string()),
            chars.as_str()
        ),
    }
}

/// A list item's text that is one fenced block, as the editor shows it (a code, calc, query or math
/// block): the language (lower case) and the lines between.
pub fn item_fence(text: &str) -> Option<(String, String)> {
    // The opening fence (``` or ~~~, 3 or more, any indentation, no backtick in a backtick fence's
    // info), and the last line a closing fence of the same character at least as long — or more
    // lines after an unclosed one.
    let lines: Vec<&str> = text.split('\n').collect();
    let first = lines[0].trim();
    let marker = first.chars().next()?;
    if marker != '`' && marker != '~' {
        return None;
    }
    let length = first.chars().take_while(|&c| c == marker).count();
    let info = first[length..].trim();
    if length < 3 || (marker == '`' && info.contains('`')) {
        return None;
    }
    let last = lines[lines.len() - 1].trim();
    let closing = last.chars().take_while(|&c| c == marker).count();
    let closed = lines.len() >= 2 && closing >= length && closing == last.chars().count();
    if !closed && lines.len() < 2 {
        return None; // a lone opening fence is text
    }
    let mut lang = to_lower(info.split(' ').find(|s| !s.is_empty()).unwrap_or(""));
    if lang.starts_with('{') {
        lang.clear();
    }
    let body_end = lines.len() - usize::from(closed);
    Some((lang, lines[1..body_end].join("\n")))
}

/// Fenced math (```math, latex, tex — docs/SYNTAX.md §11).
pub fn is_math_fence(lang: &str) -> bool {
    matches!(lang, "math" | "latex" | "tex")
}
