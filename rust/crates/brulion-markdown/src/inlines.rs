//! Inline syntax (`inline.h`, `inline_p.h`; docs/SYNTAX.md §2–3): wiki links, embeds, block
//! references, Markdown links and pictures, autolinks, bare URLs and tags.
//!
//! The lexer ([`lex_inline`]) is shared by `parse_note` (links and tags) and the renderer, so both
//! recognise exactly the same constructs. It is a single left-to-right pass over a *masked* string
//! (inline code and comments blanked, [`crate::lines::mask_inline_code`]) with values read from
//! the original string at the same positions. Constructs are matched with priority by position,
//! so a tag inside a link or a URL is never reported. Work per position is bounded (the limits
//! [`MAX_LINK_TEXT`] / [`MAX_DEST`] are counted in UTF-16 units, as in the C++), so the scan is
//! linear in practice; no regular expression is run.
//!
//! # Differences from the C++
//!
//! * Positions are byte offsets (the C++: UTF-16 units).
//! * The C++ refuses an e-mail autolink (`<jan@example.com>`) followed anywhere later in its
//!   paragraph by a lone surrogate (PCRE2 checked the UTF-16 from the `<` to the end). Lone
//!   surrogates cannot occur in a Rust string (a facade gives U+FFFD, after which the C++ links
//!   too), so the rule has nothing to act on: the e-mail regex is matched by hand, with the same
//!   result on every valid string.

use std::collections::HashSet;

use brulion_text::split_lines;
use brulion_util::paths::is_attachment_extension;
use brulion_util::unicode::{
    case_fold_char, is_digit, is_letter_or_number, is_mark, nfc, to_lower,
};

use crate::lines::{
    byte_at, is_ascii_digit, is_ascii_letter, is_ascii_punct, is_line_break, is_space_or_tab,
    mask_inline_code, safe_decode,
};
use crate::math::{MathSpan, find_math_spans};
use crate::types::{Link, LinkKind};

/// Longest link text / wiki link we try to match, in UTF-16 units (bounds work per `[`).
pub const MAX_LINK_TEXT: usize = 1000;
/// Longest link destination / title we try to match, in UTF-16 units.
pub const MAX_DEST: usize = 2048;

// ---- public API (inline.h) ------------------------------------------------------------------

/// Links and tags of a piece of inline Markdown.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InlineScan {
    /// In document order.
    pub links: Vec<Link>,
    /// Without '#', NFC, deduplicated case-insensitively (first spelling kept).
    pub tags: Vec<String>,
}

/// Extract links and tags from inline Markdown `text` (one or more lines). Inline code,
/// `%%comments%%` and HTML comments are skipped, and so is what starts inside a formula (`$…$`,
/// `$$…$$`: SYNTAX §11), as the editor shows it. `base_offset` / `line` position the text in its
/// document: `Link::from`/`to` are absolute byte offsets, `Link::line` is 0-based. Same-page
/// links (`[[#^id]]`) have an empty target. Linear time, never fails.
pub fn extract_inline(text: &str, base_offset: usize, line: usize) -> InlineScan {
    let masked = mask_inline_code(text);
    let res = scan_inline(
        text,
        &masked,
        &segments_for_text(text, base_offset, line),
        &find_math_spans(&masked),
    );
    let names: Vec<String> = res.tags.into_iter().map(|t| t.name).collect();
    InlineScan {
        links: res.links,
        tags: unique_tags(&names),
    }
}

/// The destination of one Markdown link or picture: its byte range in the link's source text
/// (without the angle brackets of `<…>`), as written — escapes and percent-encoding kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MarkdownDestination {
    pub from: usize,
    pub to: usize,
    /// Written as `<…>`.
    pub angle: bool,
}

/// Where the destination of the Markdown link `source` (`[text](dest "title")`, `![alt](<dest>)`
/// — exactly a link's source, `Link::from` to `Link::to` of [`extract_inline`]) is written, by the
/// rules the parser read it with: a title, a `](` in the title or the URL repeated in the text are
/// never taken for it. `None` when `source` is no complete Markdown link (the C++: {-1, -1}).
pub fn markdown_destination(source: &str) -> Option<MarkdownDestination> {
    let open = usize::from(source.starts_with('!'));
    if byte_at(source, open) != b'[' {
        return None;
    }
    // Parsed as the lexer parses it: on the masked text (a `]` or quote in a code span or comment
    // ends nothing; same length, so the offsets are the original's).
    let masked = mask_inline_code(source);
    let parts = parse_md_link(&masked, open)?;
    if parts.end != source.len() {
        return None;
    }
    Some(MarkdownDestination {
        from: parts.dest_from,
        to: parts.dest_to,
        angle: parts.angle,
    })
}

/// One `#tag` occurrence (see [`find_tags`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TagSpan {
    /// Without '#', NFC, as in [`InlineScan::tags`] (not deduplicated).
    pub name: String,
    /// Byte range in the text: from the '#' to the end of the tag (trailing '/' excluded, the
    /// `]]` of `#[[…]]` included).
    pub from: usize,
    pub to: usize,
}

/// Every tag occurrence of inline Markdown `text`, in order, by exactly the rules of
/// [`extract_inline`] (SYNTAX §3) — for renderers and exporters that need the positions.
pub fn find_tags(text: &str) -> Vec<TagSpan> {
    let masked = mask_inline_code(text);
    let mut out = Vec::new();
    lex_inline_outside_math(
        text,
        &masked,
        &find_math_spans(&masked),
        &mut |item: &InlineItem| {
            if item.kind == InlineKind::Tag {
                out.push(TagSpan {
                    name: item.target.clone(),
                    from: item.from,
                    to: item.to,
                });
            }
        },
        None,
    );
    out
}

/// The tag that names `name` as it is written (SYNTAX §3): "#name" when the name is a valid
/// simple tag body ("praca", "żółw", "Remont/Łazienka"), else `#[[name]]` ("Jan Kowalski",
/// "C++", "2026", "Dr. Nowak"). The name is trimmed and NFC-normalized; trailing '/' are dropped
/// ("a/" → "#a"). Empty for an empty name and for one no tag can hold (`[`, `]`, `|`, a line
/// break). Shared by completion, renaming and copying.
pub fn tag_syntax(name: &str) -> String {
    let mut n = name.trim();
    while let Some(chopped) = n.strip_suffix('/') {
        n = chopped.trim();
    }
    if n.is_empty()
        || n.bytes()
            .any(|c| c == b'[' || c == b']' || c == b'|' || is_line_break(c))
    {
        return String::new();
    }
    let normalized = nfc(n);
    // A simple tag reads back as exactly this name; anything else needs the bracket form.
    if tag_body_end(&normalized, 0) == normalized.len()
        && clean_tag_body(&normalized).as_deref() == Some(&*normalized)
    {
        return format!("#{normalized}");
    }
    format!("#[[{normalized}]]")
}

/// Deduplicate tag names case-insensitively (Qt's `toLower`), keeping the first spelling.
pub fn unique_tags(names: &[String]) -> Vec<String> {
    let mut seen = HashSet::with_capacity(names.len());
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        if seen.insert(to_lower(name)) {
            out.push(name.clone());
        }
    }
    out
}

/// One path part of a wiki-link target split at '/' (docs/SYNTAX.md §2 "Path parts"): the
/// part's text in the target, trimmed (byte range).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinkPathPart {
    pub from: usize,
    pub to: usize,
}

/// The most parts a target is split into; a longer path stays one link (render cost bounded).
pub const MAX_LINK_PATH_PARTS: usize = 16;

/// The path parts of the wiki-link target `target` (`WikiParts::target`: as written, trimmed)
/// when they are shown as separate links: 2 … [`MAX_LINK_PATH_PARTS`] parts. Empty, meaning one
/// link as before, for a single name; a target starting with '/', "./" or "../"; a '.' or '..'
/// part; an empty or blank part ("A//B", "A/ /B"); a trailing '/'; a backslash; a URL scheme or a
/// Windows drive ("https://…", "C:/…"); a last part with a real file extension (an attachment,
/// `paths::is_attachment_extension`: "assets/plan.png" — "Raporty/2026.10" and "Firma/Adam.md"
/// split); more than [`MAX_LINK_PATH_PARTS`] parts. The prefix named by part k (1-based,
/// 1 … n−1) is `&target[..parts[k - 1].to]`.
pub fn link_path_parts(target: &str) -> Vec<LinkPathPart> {
    // A single name, a backslash (a Windows path), a URL or a Windows drive: one link.
    if !target.contains('/')
        || target.contains('\\')
        || has_url_scheme(target)
        || (byte_at(target, 1) == b':' && is_ascii_letter(byte_at(target, 0)))
    {
        return Vec::new();
    }
    let mut parts: Vec<LinkPathPart> = Vec::new();
    let mut start = 0;
    while start <= target.len() {
        let end = target[start..]
            .find('/')
            .map_or(target.len(), |p| p + start);
        if parts.len() == MAX_LINK_PATH_PARTS {
            return Vec::new(); // more parts than are split
        }
        let raw = &target[start..end];
        let trimmed_start = raw.trim_start();
        let part = trimmed_start.trim_end();
        let from = start + (raw.len() - trimmed_start.len());
        // An empty or blank part ("/A", "A//B", "A/ /B", "A/"), "." or "..": one link.
        if part.is_empty() || part == "." || part == ".." {
            return Vec::new();
        }
        parts.push(LinkPathPart {
            from,
            to: from + part.len(),
        });
        start = end + 1;
    }
    // An attachment ("assets/plan.png") names a file, not a page in a namespace.
    let last_part = parts[parts.len() - 1];
    let last = &target[last_part.from..last_part.to];
    if let Some(dot) = last.rfind('.')
        && dot > 0
        && is_attachment_extension(&last[dot..])
    {
        return Vec::new();
    }
    parts
}

/// What a parent part of a page link opens (docs/SYNTAX.md §2 "Path parts";
/// `VaultIndex::resolveLinkPart()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkPartTargetKind {
    Page,
    Folder,
    #[default]
    New,
}

/// What a parent part of a page link opens (`LinkPartTarget`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LinkPartTarget {
    pub kind: LinkPartTargetKind,
    /// Page: the note's vault path; Folder: the folder's, as the index spells it; New: "".
    pub path: String,
    /// The part's target as written ("Firma", "Firma/Adam"): what New creates, like `[[prefix]]`.
    pub prefix: String,
}

// ---- internal (inline_p.h) ------------------------------------------------------------------

/// Parts of a wiki link's inner text `Target#Heading|Display` / `Target#^id` (internal).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WikiParts {
    pub target: String,
    pub display: String,
    pub heading: String,
    pub block_id: String,
}

/// Split a wiki link's inner text (internal). `None` when both the target and the fragment are
/// empty.
pub fn parse_wiki_inner(inner: &str) -> Option<WikiParts> {
    let mut left = inner;
    let mut display = String::new();
    if let Some(pipe) = inner.find('|') {
        left = &inner[..pipe];
        // `[[Page\|Alias]]` inside tables escapes the pipe.
        if let Some(l) = left.strip_suffix('\\') {
            left = l;
        }
        display = inner[pipe + 1..].trim().to_string();
    }
    let hash = left.find('#');
    let target = hash.map_or(left, |h| &left[..h]).trim();
    let frag = hash.map_or("", |h| left[h + 1..].trim());
    if target.is_empty() && frag.is_empty() {
        return None;
    }
    let mut out = WikiParts {
        target: target.to_string(),
        display,
        ..WikiParts::default()
    };
    if let Some(id) = frag.strip_prefix('^') {
        out.block_id = id.trim().to_string();
    } else {
        out.heading = frag.to_string();
    }
    Some(out)
}

/// Explicit pixel dimensions parsed from an Obsidian embed or Markdown image alias such as
/// `![[pic.png|300]]`, `![[pic.png|300x200]]`, `![[pic.png|Alt text|300x200]]`, or
/// `![Alt text|300](pic.png)`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EmbedDimensions {
    pub alt: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

fn parse_positive_px(raw: &str) -> Option<u32> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 5 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let val: u32 = s.parse().ok()?;
    (1..=16_384).contains(&val).then_some(val)
}

fn parse_dim_token(token: &str) -> Option<(u32, Option<u32>)> {
    let trimmed = token.trim();
    if let Some(w) = parse_positive_px(trimmed) {
        return Some((w, None));
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some((w_str, h_str)) = lower.split_once('x').or_else(|| trimmed.split_once('×')) {
        let w = parse_positive_px(w_str)?;
        let h = parse_positive_px(h_str)?;
        return Some((w, Some(h)));
    }
    None
}

/// Split an Obsidian embed/image display string into alt text and optional `width` / `height`
/// pixel dimensions.
pub fn parse_embed_size(display: &str) -> EmbedDimensions {
    let trimmed = display.trim();
    if trimmed.is_empty() {
        return EmbedDimensions::default();
    }
    if let Some((w, h)) = parse_dim_token(trimmed) {
        return EmbedDimensions {
            alt: String::new(),
            width: Some(w),
            height: h,
        };
    }
    if let Some((left, right)) = trimmed.rsplit_once('|')
        && let Some((w, h)) = parse_dim_token(right)
    {
        return EmbedDimensions {
            alt: left.trim().to_owned(),
            width: Some(w),
            height: h,
        };
    }
    EmbedDimensions {
        alt: trimmed.to_owned(),
        width: None,
        height: None,
    }
}

/// Parsed Obsidian PDF fragment (`#page=3`, `#page=3&height=600`, `#height=500`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PdfFragment {
    pub page: Option<u32>,
    pub height: Option<u32>,
}

/// Parse `#page=N` and `#height=H` parameters from a PDF embed/link fragment.
pub fn parse_pdf_fragment(fragment: &str) -> PdfFragment {
    let mut out = PdfFragment::default();
    let trimmed = fragment.trim().trim_start_matches('#');
    for part in trimmed.split('&') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        if key == "page" {
            out.page = parse_positive_px(v);
        } else if key == "height" {
            out.height = parse_positive_px(v);
        }
    }
    out
}

/// Parts of a Markdown inline link `[text](dest "title")` (byte positions in the scanned
/// string; internal).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MdLinkParts {
    pub text_from: usize,
    pub text_to: usize,
    pub dest_from: usize,
    pub dest_to: usize,
    /// Destination written as `<…>`.
    pub angle: bool,
    /// Position after the closing `)`.
    pub end: usize,
}

/// UTF-16 units of the character whose UTF-8 encoding starts with `lead`; 0 for a continuation
/// byte.
#[inline]
fn units_of_lead(lead: u8) -> usize {
    if lead & 0xC0 == 0x80 {
        0
    } else if lead >= 0xF0 {
        2
    } else {
        1
    }
}

/// Byte length of the character starting with `lead`.
#[inline]
fn utf8_len(lead: u8) -> usize {
    match lead {
        0..0x80 => 1,
        0xE0..0xF0 => 3,
        0xF0.. => 4,
        _ => 2,
    }
}

/// Whether `s[from..to]` is longer than `max` UTF-16 units; looks at no more than about
/// `4 * max` bytes.
fn utf16_longer_than(s: &str, from: usize, to: usize, max: usize) -> bool {
    if to - from <= max {
        return false;
    }
    let mut units = 0;
    for &c in &s.as_bytes()[from..to] {
        units += units_of_lead(c);
        if units > max {
            return true;
        }
    }
    false
}

fn skip_blanks(b: &[u8], mut j: usize) -> usize {
    while j < b.len() && is_space_or_tab(b[j]) {
        j += 1;
    }
    j
}

/// A Markdown inline link at `p` (the `[`) in `s` (internal).
pub fn parse_md_link(s: &str, p: usize) -> Option<MdLinkParts> {
    let b = s.as_bytes();
    let n = b.len();
    // The link text: up to the matching ']' within MAX_LINK_TEXT units after the '['.
    let mut depth = 1;
    let mut j = p + 1;
    let mut units = 0;
    let mut found = false;
    while j < n && units < MAX_LINK_TEXT {
        let c = b[j];
        if c == b'\\' {
            // The backslash and the escaped character (no syntax).
            units += 1;
            j += 1;
            if j < n {
                units += units_of_lead(b[j]);
                j += utf8_len(b[j]);
            }
            continue;
        }
        if c == b'[' {
            depth += 1;
        } else if c == b']' {
            depth -= 1;
            if depth == 0 {
                found = true;
                break;
            }
        }
        units += units_of_lead(c);
        j += utf8_len(c);
    }
    if !found || byte_at(s, j + 1) != b'(' {
        return None;
    }
    let mut out = MdLinkParts {
        text_from: p + 1,
        text_to: j,
        ..MdLinkParts::default()
    };
    j = skip_blanks(b, j + 2);
    if byte_at(s, j) == b'<' {
        out.dest_from = j + 1;
        let mut k = out.dest_from;
        let mut units = 0;
        let mut closed = false;
        while k < n {
            let c = b[k];
            if units >= MAX_DEST {
                // The C++ looks at the unit at the limit too: a '>' there closes.
                closed = units == MAX_DEST && c == b'>';
                break;
            }
            if c == b'>' {
                closed = true;
                break;
            }
            if c == b'\n' || c == b'<' {
                break;
            }
            units += units_of_lead(c);
            k += utf8_len(c);
        }
        if !closed {
            return None;
        }
        out.dest_to = k;
        out.angle = true;
        j = k + 1;
    } else {
        out.dest_from = j;
        let mut parens = 0usize;
        let mut units = 0;
        while j < n && units < MAX_DEST {
            let c = b[j];
            if c == b' ' || c == b'\t' || is_line_break(c) {
                break;
            }
            if c == b'\\' {
                // The backslash and the next unit; an astral character after it would be split
                // at the limit, where the C++ fails (it then reads a low surrogate).
                j += 1;
                units += 1;
                if j < n {
                    let lead = b[j];
                    if units_of_lead(lead) == 2 && units + 1 >= MAX_DEST {
                        return None;
                    }
                    j += utf8_len(lead);
                    units += units_of_lead(lead);
                } else {
                    units += 1;
                }
                continue;
            }
            if c == b'(' {
                parens += 1;
            } else if c == b')' {
                if parens == 0 {
                    break;
                }
                parens -= 1;
            }
            let u = units_of_lead(c);
            if u == 2 && units + 1 >= MAX_DEST {
                return None; // the limit splits a surrogate pair in the C++: no link
            }
            units += u;
            j += utf8_len(c);
        }
        j = j.min(n);
        out.dest_to = j;
    }
    j = skip_blanks(b, j);
    let q = byte_at(s, j);
    if q == b'"' || q == b'\'' || (q == b'(' && j > out.dest_to) {
        // Bounded search: an unclosed title must not make every '[' scan to the end of the text.
        let close = if q == b'(' { b')' } else { q };
        let mut k = j + 1;
        let mut units = 0;
        let mut found = None;
        while k < n && units < MAX_DEST {
            let c = b[k];
            if c == close {
                found = Some(k);
                break;
            }
            units += units_of_lead(c);
            k += utf8_len(c);
        }
        j = skip_blanks(b, found? + 1);
    }
    if byte_at(s, j) != b')' {
        return None;
    }
    out.end = j + 1;
    Some(out)
}

/// A Markdown link destination split into target / heading / block id (escapes removed,
/// percent-decoded for relative paths; URLs with a scheme are kept as written; internal).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MdDestination {
    pub target: String,
    pub heading: String,
    pub block_id: String,
    pub has_fragment: bool,
}

/// Split a raw Markdown link destination (internal).
pub fn parse_md_destination(raw_dest: &str) -> MdDestination {
    let mut unescaped = String::with_capacity(raw_dest.len());
    let b = raw_dest.as_bytes();
    let mut plain = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() && is_ascii_punct(b[i + 1]) {
            unescaped.push_str(&raw_dest[plain..i]);
            plain = i + 1;
            i += 2;
            continue;
        }
        i += 1;
    }
    unescaped.push_str(&raw_dest[plain..]);
    let raw = unescaped.trim();
    let mut out = MdDestination::default();
    if has_url_scheme(raw) {
        out.target = raw.to_string();
        return out;
    }
    let hash = raw.find('#');
    out.target = safe_decode(hash.map_or(raw, |h| &raw[..h]));
    if let Some(h) = hash {
        out.has_fragment = true;
        let frag = safe_decode(&raw[h + 1..]);
        if let Some(id) = frag.strip_prefix('^') {
            out.block_id = id.to_string();
        } else {
            out.heading = frag;
        }
    }
    out
}

/// True when `s` starts with a URL scheme ("https:", "mailto:") that is not a Windows drive
/// (internal).
pub fn has_url_scheme(s: &str) -> bool {
    // ^[A-Za-z][A-Za-z0-9+.-]*:  but not a Windows drive (^[A-Za-z]:[\\/])
    let b = s.as_bytes();
    if b.is_empty() || !is_ascii_letter(b[0]) {
        return false;
    }
    let mut i = 1;
    while i < b.len()
        && (is_ascii_letter(b[i]) || is_ascii_digit(b[i]) || matches!(b[i], b'+' | b'.' | b'-'))
    {
        i += 1;
    }
    if byte_at(s, i) != b':' {
        return false;
    }
    !(i == 1 && matches!(byte_at(s, 2), b'\\' | b'/'))
}

/// The kind of an [`InlineItem`] (internal).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InlineKind {
    /// `[[Page#h|alias]]`
    #[default]
    Wiki,
    /// `![[Page]]`
    Embed,
    /// `[text](dest)`
    Markdown,
    /// `![alt](dest)`
    Image,
    /// `((id))`
    BlockRef,
    /// `!((id))`
    BlockEmbed,
    /// A bare `https://…` URL.
    Url,
    /// `<https://…>` or `<mail@example.com>` (the target gets "mailto:").
    Autolink,
    /// `#tag` / `#[[multi word]]`
    Tag,
}

/// One recognised construct; byte positions are in the scanned string (internal).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InlineItem {
    pub kind: InlineKind,
    pub from: usize,
    pub to: usize,
    /// Wiki / Embed.
    pub wiki: WikiParts,
    /// Markdown / Image.
    pub md: MdLinkParts,
    /// Markdown / Image.
    pub dest: MdDestination,
    /// Url / Autolink: the URL; BlockRef / BlockEmbed: the id; Tag: the name (NFC).
    pub target: String,
}

/// White space as the lexer sees it: ASCII blanks and line breaks, and any Unicode space.
#[inline]
fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r') || (!c.is_ascii() && c.is_whitespace())
}

#[inline]
fn is_url_preceder(c: char) -> bool {
    matches!(c, '(' | '*' | '_' | '~' | '"' | '\'' | '[' | '>')
}

#[inline]
fn is_url_trailing_punct(c: u8) -> bool {
    matches!(
        c,
        b'?' | b'!' | b'.' | b',' | b':' | b';' | b'*' | b'_' | b'~' | b'\'' | b'"'
    )
}

/// The character ending right before byte `i`.
#[inline]
fn char_before(s: &str, i: usize) -> Option<char> {
    s[..i].chars().next_back()
}

/// `[\p{L}\p{N}\p{M}_\-/]+` at `p`: end position (== p when none).
fn tag_body_end(s: &str, p: usize) -> usize {
    let mut i = p;
    for c in s[p..].chars() {
        if c == '_' || c == '-' || c == '/' || is_letter_or_number(c) || is_mark(c) {
            i += c.len_utf8();
        } else {
            break;
        }
    }
    i
}

/// Validate a `#tag` body; the cleaned name (NFC) or `None`.
fn clean_tag_body(body: &str) -> Option<String> {
    let name = body.trim_end_matches('/');
    if name.is_empty() {
        return None;
    }
    // "#1" is no tag (SYNTAX §3) — in any script: "#٣", "#１２" are numbers too.
    let all_digits = name.chars().all(is_digit);
    let letter_or_digit = name.chars().any(is_letter_or_number);
    if all_digits || !letter_or_digit {
        return None;
    }
    Some(nfc(name).into_owned())
}

/// The byte length of the prefix of `s` that equals the ASCII `pattern` letter case aside, as
/// `QStringView::startsWith(…, Qt::CaseInsensitive)` compares (simple case folding: "httpſ://"
/// starts with "https://").
pub fn starts_with_ignore_case(s: &str, pattern: &str) -> Option<usize> {
    if s.len() >= pattern.len()
        && s.as_bytes()[..pattern.len()].eq_ignore_ascii_case(pattern.as_bytes())
    {
        return Some(pattern.len());
    }
    let mut len = 0;
    let mut chars = s.chars();
    for p in pattern.chars() {
        let c = chars.next()?;
        if case_fold_char(c) != case_fold_char(p) {
            return None;
        }
        len += c.len_utf8();
    }
    Some(len)
}

/// End of a bare URL starting at `p` (GFM autolink extension rules), or `None`. Linear.
fn bare_url_end(s: &str, p: usize) -> Option<usize> {
    let scheme_len = starts_with_ignore_case(&s[p..], "http://")
        .or_else(|| starts_with_ignore_case(&s[p..], "https://"))?;
    let mut j = p + scheme_len;
    let mut parens = 0i64;
    let mut brackets = 0i64;
    for c in s[j..].chars() {
        if c == '<' || c == '>' || c == '"' || c == '`' || is_ws(c) {
            break;
        }
        match c {
            '(' => parens += 1,
            ')' => parens -= 1,
            '[' => brackets += 1,
            ']' => brackets -= 1,
            _ => {}
        }
        j += c.len_utf8();
    }
    let b = s.as_bytes();
    while j > p + scheme_len {
        let last = b[j - 1];
        if is_url_trailing_punct(last) {
            j -= 1;
        } else if last == b')' && parens < 0 {
            parens += 1;
            j -= 1;
        } else if last == b']' && brackets < 0 {
            brackets += 1;
            j -= 1;
        } else {
            break;
        }
    }
    (j > p + scheme_len).then_some(j)
}

/// `<scheme:…>` autolink at `i`: its end or `None`.
fn autolink_end(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut j = i + 1;
    if !is_ascii_letter(byte_at(s, j)) {
        return None;
    }
    j += 1;
    while j - (i + 1) < 32 {
        let c = byte_at(s, j);
        if is_ascii_letter(c) || is_ascii_digit(c) || matches!(c, b'+' | b'.' | b'-') {
            j += 1;
        } else {
            break;
        }
    }
    let scheme_len = j - (i + 1);
    if !(2..=32).contains(&scheme_len) || byte_at(s, j) != b':' {
        return None;
    }
    j += 1;
    for c in s[j..].chars() {
        if is_ws(c) || c == '<' || c == '>' {
            break;
        }
        j += c.len_utf8();
    }
    (j < b.len() && b[j] == b'>').then_some(j + 1)
}

/// A character between `<` and `>` of an e-mail autolink: the local part, '@' or the domain.
#[inline]
fn is_email_autolink_char(c: u8) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            b'.' | b'!'
                | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'/'
                | b'='
                | b'?'
                | b'^'
                | b'_'
                | b'`'
                | b'{'
                | b'|'
                | b'}'
                | b'~'
                | b'-'
                | b'@'
        )
}

/// Whether `domain` matches CommonMark's
/// `[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)*`.
fn is_email_domain(domain: &[u8]) -> bool {
    domain.split(|&c| c == b'.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && label[0].is_ascii_alphanumeric()
            && label[label.len() - 1].is_ascii_alphanumeric()
            && label
                .iter()
                .all(|&c| c.is_ascii_alphanumeric() || c == b'-')
    })
}

/// `<local@domain>` autolink at `i` (CommonMark's e-mail autolink): its end or `None`.
fn email_autolink_end(s: &str, i: usize) -> Option<usize> {
    // A match consists of characters of is_email_autolink_char() up to the first other
    // character, which must be '>'.
    let b = s.as_bytes();
    let mut j = i + 1;
    while j < b.len() && is_email_autolink_char(b[j]) {
        j += 1;
    }
    if j >= b.len() || b[j] != b'>' {
        return None;
    }
    let inner = &b[i + 1..j];
    let at = inner.iter().position(|&c| c == b'@')?;
    // The local part: one or more of the class without '@'; the domain: labels to the '>'.
    (at > 0 && is_email_domain(&inner[at + 1..])).then_some(j + 1)
}

/// `((id))` at `i`: its end or `None` (id = `[A-Za-z0-9_-]+`).
fn block_ref_end(s: &str, i: usize) -> Option<usize> {
    if byte_at(s, i) != b'(' || byte_at(s, i + 1) != b'(' {
        return None;
    }
    let b = s.as_bytes();
    let mut j = i + 2;
    while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] == b'-') {
        j += 1;
    }
    if j == i + 2 || byte_at(s, j) != b')' || byte_at(s, j + 1) != b')' {
        return None;
    }
    Some(j + 2)
}

/// A cached forward search: the position of the next `needle` at or after `from`.
#[derive(Debug, Clone, Copy)]
enum Cached {
    Unknown,
    None,
    At(usize),
}

fn next_cached(s: &str, from: usize, needle: &str, cached: &mut Cached) -> Option<usize> {
    match *cached {
        Cached::None => return None,
        Cached::At(at) if at >= from => return Some(at),
        _ => {}
    }
    let found = s.get(from..).and_then(|r| r.find(needle)).map(|p| p + from);
    *cached = found.map_or(Cached::None, Cached::At);
    found
}

/// The lexer's state: the texts and the cached positions of the next `]]` / `]` (the scan only
/// moves forward).
struct Lexer<'a> {
    orig: &'a str,
    s: &'a str,
    wiki_close: Cached,
    bracket_close: Cached,
}

impl Lexer<'_> {
    /// The `]]` closing a wiki link opened at `p` (first '['), on the same line.
    fn wiki_close_at(&mut self, p: usize) -> Option<usize> {
        let close = next_cached(self.s, p + 2, "]]", &mut self.wiki_close)?;
        if utf16_longer_than(self.s, p, close, MAX_LINK_TEXT)
            || self.s.as_bytes()[p + 2..close]
                .iter()
                .any(|&c| is_line_break(c))
        {
            return None;
        }
        Some(close)
    }

    fn wiki(
        &mut self,
        p: usize,
        start: usize,
        kind: InlineKind,
        visit: &mut dyn FnMut(&InlineItem),
    ) -> Option<usize> {
        let close = self.wiki_close_at(p)?;
        let inner = &self.orig[p + 2..close];
        if inner.contains("[[") {
            return None;
        }
        let parts = parse_wiki_inner(inner)?;
        visit(&InlineItem {
            kind,
            from: start,
            to: close + 2,
            wiki: parts,
            ..InlineItem::default()
        });
        Some(close + 2)
    }

    fn md_link(
        &mut self,
        p: usize,
        start: usize,
        visit: &mut dyn FnMut(&InlineItem),
    ) -> Option<usize> {
        if byte_at(self.s, p + 1) == b'^' {
            return None; // footnote reference
        }
        let rb = next_cached(self.s, p + 1, "]", &mut self.bracket_close)?;
        if utf16_longer_than(self.s, p, rb, MAX_LINK_TEXT) {
            return None;
        }
        let parts = parse_md_link(self.s, p)?;
        let dest = parse_md_destination(&self.orig[parts.dest_from..parts.dest_to]);
        if dest.target.is_empty() && dest.heading.is_empty() && dest.block_id.is_empty() {
            return Some(parts.end);
        }
        visit(&InlineItem {
            kind: if start < p {
                InlineKind::Image
            } else {
                InlineKind::Markdown
            },
            from: start,
            to: parts.end,
            md: parts,
            dest,
            ..InlineItem::default()
        });
        Some(parts.end)
    }
}

/// Reports a construct with a `target` (all but wiki and Markdown links); returns its end.
fn report(
    visit: &mut dyn FnMut(&InlineItem),
    kind: InlineKind,
    from: usize,
    to: usize,
    target: String,
) -> usize {
    visit(&InlineItem {
        kind,
        from,
        to,
        target,
        ..InlineItem::default()
    });
    to
}

/// Scan `masked` (with `orig` of the same length for values) and call `visit` for each construct
/// in order (internal). Markdown links with an empty destination are skipped (not reported).
pub fn lex_inline(orig: &str, masked: &str, visit: &mut dyn FnMut(&InlineItem)) {
    debug_assert_eq!(orig.len(), masked.len());
    let s = masked;
    let b = s.as_bytes();
    let n = b.len();
    if !b
        .iter()
        .any(|&c| matches!(c, b'[' | b'(' | b'<' | b'#' | b'h' | b'H'))
    {
        return;
    }
    let mut lx = Lexer {
        orig,
        s,
        wiki_close: Cached::Unknown,
        bracket_close: Cached::Unknown,
    };
    let mut i = 0;
    while i < n {
        let end = match b[i] {
            b'\\' => {
                i += 2;
                continue;
            }
            b'!' => {
                if byte_at(s, i + 1) == b'[' {
                    if byte_at(s, i + 2) == b'[' {
                        lx.wiki(i + 1, i, InlineKind::Embed, visit)
                    } else {
                        lx.md_link(i + 1, i, visit)
                    }
                } else {
                    block_ref_end(s, i + 1).map(|e| {
                        report(
                            visit,
                            InlineKind::BlockEmbed,
                            i,
                            e,
                            s[i + 3..e - 2].to_string(),
                        )
                    })
                }
            }
            b'[' => {
                if byte_at(s, i + 1) == b'[' {
                    lx.wiki(i, i, InlineKind::Wiki, visit)
                } else {
                    lx.md_link(i, i, visit)
                }
            }
            b'(' => block_ref_end(s, i).map(|e| {
                report(
                    visit,
                    InlineKind::BlockRef,
                    i,
                    e,
                    s[i + 2..e - 2].to_string(),
                )
            }),
            b'<' => {
                if let Some(e) = autolink_end(s, i) {
                    Some(report(
                        visit,
                        InlineKind::Autolink,
                        i,
                        e,
                        orig[i + 1..e - 1].to_string(),
                    ))
                } else {
                    email_autolink_end(s, i).map(|m| {
                        report(
                            visit,
                            InlineKind::Autolink,
                            i,
                            m,
                            format!("mailto:{}", &orig[i + 1..m - 1]),
                        )
                    })
                }
            }
            b'h' | b'H' => {
                if char_before(s, i).is_none_or(|c| is_ws(c) || is_url_preceder(c)) {
                    bare_url_end(s, i)
                        .map(|e| report(visit, InlineKind::Url, i, e, orig[i..e].to_string()))
                } else {
                    None
                }
            }
            b'#' => lex_tag(&mut lx, i, visit),
            _ => None,
        };
        i = end.map_or(i + 1, |e| e.max(i + 1));
    }
}

/// A tag at the '#' at `i`: the end of what it consumed, or `None`.
fn lex_tag(lx: &mut Lexer<'_>, i: usize, visit: &mut dyn FnMut(&InlineItem)) -> Option<usize> {
    let s = lx.s;
    if let Some(c) = char_before(s, i)
        && c != '('
        && !is_ws(c)
    {
        return None;
    }
    if byte_at(s, i + 1) == b'[' && byte_at(s, i + 2) == b'[' {
        let close = lx.wiki_close_at(i + 1)?;
        let name = lx.orig[i + 3..close].trim();
        if !name.is_empty() && !name.contains(['[', ']', '|']) {
            return Some(report(
                visit,
                InlineKind::Tag,
                i,
                close + 2,
                nfc(name).into_owned(),
            ));
        }
        return None;
    }
    let body_end = tag_body_end(s, i + 1);
    if body_end == i + 1 {
        return None;
    }
    let Some(name) = clean_tag_body(&lx.orig[i + 1..body_end]) else {
        return Some(body_end);
    };
    // The range covers the written characters (NFC may change the name's length).
    let mut tag_end = body_end;
    while tag_end > i + 1 && s.as_bytes()[tag_end - 1] == b'/' {
        tag_end -= 1;
    }
    Some(report(visit, InlineKind::Tag, i, tag_end, name))
}

/// [`lex_inline`] with the formulas `formulas` of `masked` ([`find_math_spans`], SYNTAX §11)
/// taken into account as the renderer does: the construct that starts first wins, so a link, tag
/// or URL starting inside a formula is part of the formula and not reported, and a formula
/// starting inside a link (its label) leaves the link alone. The formulas that won are appended
/// to `kept` (when given). Internal.
pub fn lex_inline_outside_math(
    orig: &str,
    masked: &str,
    formulas: &[MathSpan],
    visit: &mut dyn FnMut(&InlineItem),
    mut kept: Option<&mut Vec<MathSpan>>,
) {
    if formulas.is_empty() {
        lex_inline(orig, masked, visit);
        return;
    }
    let mut items = Vec::new();
    lex_inline(orig, masked, &mut |item: &InlineItem| {
        items.push(item.clone())
    });
    // Items and formulas each come in order without overlaps: merged by position, whatever starts
    // inside the one kept before it is dropped (the renderer's "earliest atom wins").
    let mut end = 0;
    let mut k = 0;
    let mut formulas_before = |pos: usize, end: &mut usize| {
        while k < formulas.len() && formulas[k].from < pos {
            if formulas[k].from >= *end {
                *end = formulas[k].to;
                if let Some(kept) = kept.as_deref_mut() {
                    kept.push(formulas[k]);
                }
            }
            k += 1;
        }
    };
    for item in &items {
        formulas_before(item.from, &mut end);
        if item.from < end {
            continue;
        }
        end = item.to;
        visit(item);
    }
    formulas_before(masked.len() + 1, &mut end);
}

/// Maps positions of a scanned string back to the document (internal): segment k starts at
/// `pos[k]` in the scanned string, at document offset `offset[k]` and on document line `line[k]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Segments {
    pub pos: Vec<usize>,
    pub offset: Vec<usize>,
    pub line: Vec<usize>,
}

/// One segment per line of `text`, the first at document offset `base` on line `line`
/// (internal).
pub fn segments_for_text(text: &str, base: usize, line: usize) -> Segments {
    let lines = split_lines(text);
    let mut seg = Segments {
        pos: Vec::with_capacity(lines.len()),
        offset: Vec::with_capacity(lines.len()),
        line: Vec::with_capacity(lines.len()),
    };
    for (k, l) in lines.iter().enumerate() {
        seg.pos.push(l.start);
        seg.offset.push(base + l.start);
        seg.line.push(line + k);
    }
    seg
}

/// A tag occurrence (name without '#', NFC) with document offsets (internal).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TagHit {
    pub name: String,
    pub from: usize,
    pub to: usize,
    pub line: usize,
}

/// What [`scan_inline`] finds (internal).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScanResult {
    pub links: Vec<Link>,
    pub tags: Vec<TagHit>,
    /// The formulas that hide what starts inside them (scanned string).
    pub formulas: Vec<MathSpan>,
}

/// Position mapper with a moving cursor (queries are mostly increasing).
struct PosMap<'a> {
    seg: &'a Segments,
    k: usize,
}

impl PosMap<'_> {
    fn seek(&mut self, p: usize) -> usize {
        let pos = &self.seg.pos;
        if self.k >= pos.len() || pos[self.k] > p {
            self.k = 0;
        }
        while self.k + 1 < pos.len() && pos[self.k + 1] <= p {
            self.k += 1;
        }
        self.k
    }

    fn offset(&mut self, p: usize) -> usize {
        let k = self.seek(p);
        if k < self.seg.offset.len() {
            self.seg.offset[k] + (p - self.seg.pos[k])
        } else {
            p
        }
    }

    fn line(&mut self, p: usize) -> usize {
        let k = self.seek(p);
        self.seg.line.get(k).copied().unwrap_or(0)
    }
}

/// Links and tags of `masked` mapped to document positions through `seg`; none that starts
/// inside one of the formulas `formulas` of `masked` ([`lex_inline_outside_math`]). Internal.
pub fn scan_inline(orig: &str, masked: &str, seg: &Segments, formulas: &[MathSpan]) -> ScanResult {
    let mut out = ScanResult::default();
    let mut map = PosMap { seg, k: 0 };
    let mut formulas_kept = Vec::new();
    lex_inline_outside_math(
        orig,
        masked,
        formulas,
        &mut |item: &InlineItem| {
            if item.kind == InlineKind::Tag {
                let (from, to, line) = (
                    map.offset(item.from),
                    map.offset(item.to),
                    map.line(item.from),
                );
                out.tags.push(TagHit {
                    name: item.target.clone(),
                    from,
                    to,
                    line,
                });
                return;
            }
            let mut link = Link {
                line: map.line(item.from),
                from: map.offset(item.from),
                to: map.offset(item.to),
                ..Link::default()
            };
            match item.kind {
                InlineKind::Wiki | InlineKind::Embed => {
                    link.kind = if item.kind == InlineKind::Wiki {
                        LinkKind::Wiki
                    } else {
                        LinkKind::Embed
                    };
                    link.target = item.wiki.target.clone();
                    link.display = item.wiki.display.clone();
                    link.heading = item.wiki.heading.clone();
                    link.block_id = item.wiki.block_id.clone();
                }
                InlineKind::Markdown | InlineKind::Image => {
                    link.kind = LinkKind::Markdown;
                    link.target = item.dest.target.clone();
                    link.heading = item.dest.heading.clone();
                    link.block_id = item.dest.block_id.clone();
                    link.display = orig[item.md.text_from..item.md.text_to].trim().to_string();
                }
                InlineKind::BlockRef | InlineKind::BlockEmbed => {
                    link.kind = if item.kind == InlineKind::BlockRef {
                        LinkKind::BlockRef
                    } else {
                        LinkKind::BlockEmbed
                    };
                    link.target = item.target.clone();
                    link.block_id = item.target.clone();
                }
                InlineKind::Url | InlineKind::Autolink => {
                    link.kind = LinkKind::Url;
                    link.target = item.target.clone();
                }
                InlineKind::Tag => {}
            }
            out.links.push(link);
        },
        Some(&mut formulas_kept),
    );
    out.formulas = formulas_kept;
    out
}

/// Lower-cased NFC tag key (internal).
pub fn tag_key(tag: &str) -> String {
    to_lower(&nfc(tag))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_limits() {
        assert!(!utf16_longer_than("ąąą", 0, 6, 3));
        assert!(utf16_longer_than("ąąąą", 0, 8, 3));
        assert!(utf16_longer_than("😀😀", 0, 8, 3));
        assert!(!utf16_longer_than("😀a", 0, 5, 3));
    }
}
