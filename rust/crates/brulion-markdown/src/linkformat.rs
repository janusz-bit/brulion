//! Links to pages, headings and blocks as Brulion writes them (`linkformat.h`; docs/SYNTAX.md §2
//! "Copied links"): the fragment that names a heading in `[[Page#Heading]]`, the one matcher of
//! such fragments (link navigation, `![[Page#Heading]]` embeds and copying all use
//! [`find_heading`]), the text of each kind of reference and the page of a PDF fragment. Pure
//! functions.
//!
//! # Differences from the C++
//!
//! * Heading indices are `usize` and "none" is `None` (the C++'s -1); [`unique_heading_fragment`]
//!   takes a `usize` (an index past the end gives "", as a negative one does in the C++).
//! * [`pdf_fragment_page`] returns a `u32` (0: no page).
//! * Lengths the C++ limits (a fragment of at most 300 characters) count UTF-16 units, as there.

use brulion_text::fold_key;
use brulion_util::strings::utf16_len;
use brulion_util::unicode::{eq_ignore_case, nfc};

use crate::inlines::{InlineItem, InlineKind, lex_inline};
use crate::lines::{MaskOptions, is_line_break, mask_inline};
use crate::tokens::block_id_at_end;
use crate::types::Heading;

/// Longest fragment [`unique_heading_fragment`] gives, in UTF-16 units (a wiki link holds at most
/// 1000 characters).
const MAX_FRAGMENT: usize = 300;

/// The largest page [`pdf_fragment_page`] takes.
pub const MAX_PDF_FRAGMENT_PAGE: u32 = 1_000_000;

fn first_line_of(s: &str) -> &str {
    let end = s.bytes().position(is_line_break).unwrap_or(s.len());
    &s[..end]
}

/// The heading's text with links, Markdown links and tags as they are shown: a wiki link by its
/// alias (else its target and heading), a Markdown link by its label, a tag by its name.
fn shown_text(line: &str) -> String {
    let masked = mask_inline(line, MaskOptions::default());
    let mut out = String::with_capacity(line.len());
    let mut pos = 0;
    lex_inline(line, &masked, &mut |item: &InlineItem| {
        if item.from < pos {
            return;
        }
        let shown: String = match item.kind {
            InlineKind::Wiki | InlineKind::Embed => {
                if !item.wiki.display.is_empty() {
                    item.wiki.display.clone()
                } else if item.wiki.heading.is_empty() {
                    item.wiki.target.clone()
                } else {
                    format!("{} {}", item.wiki.target, item.wiki.heading)
                }
            }
            InlineKind::Markdown | InlineKind::Image => {
                line[item.md.text_from..item.md.text_to].to_string()
            }
            InlineKind::Tag => item.target.clone(),
            // Block references, URLs: as written.
            _ => return,
        };
        out.push_str(&line[pos..item.from]);
        out.push_str(&shown);
        pos = item.to;
    });
    out.push_str(&line[pos..]);
    out
}

/// Characters a heading fragment never holds: they split or end a wiki link (`#`, `|`, `^`, `[`,
/// `]`) or Obsidian drops them from heading links (`:`, `\`).
fn is_breaking(c: char) -> bool {
    matches!(c, '#' | '|' | '^' | ':' | '[' | ']' | '\\') || c.is_whitespace()
}

/// `QString::simplified`: trimmed, every run of white space one space.
fn simplified(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// The fragment `[[Page#…]]` names a heading by (SYNTAX §2): the heading's text as shown —
/// inline markup removed (`**`, `*`, `~~`, `==`, backticks; a link shows its alias, else its
/// target; a Markdown link its label; `#tag` and `#[[tag]]` their name) — without a trailing
/// block id (` ^abc123`), with the characters that split or end a wiki link or that Obsidian
/// drops from heading links replaced by a space (`#`, `|`, `^`, `:`, `[`, `]`, `\`, `%%`),
/// whitespace (tabs, no-break spaces) collapsed, trimmed and NFC-normalized. Letters (Polish
/// ones too), digits, emoji and other punctuation stay as written. ATX markers (`## `, a closing
/// `##`) may be included: they go with the `#`. Only the first line of `heading_text` counts.
/// "Zażółć **gęślą** jaźń" → "Zażółć gęślą jaźń", "Plan #praca" → "Plan praca",
/// "Q&A: test" → "Q&A test", "C# i C++" → "C i C++". Linear time; "" when nothing is left.
pub fn heading_fragment(heading_text: &str) -> String {
    let mut line = first_line_of(heading_text);
    if let Some(id) = block_id_at_end(line) {
        line = &line[..id.from];
    }
    let normalized = nfc(line);
    let shown = shown_text(&normalized);
    let mut out = String::with_capacity(shown.len());
    let mut chars = shown.chars().peekable();
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        if c == '*' || c == '`' {
            continue; // emphasis, code spans
        }
        if (c == '~' || c == '=') && next == Some(c) {
            chars.next(); // ~~strike~~, ==highlight==
            continue;
        }
        if c == '%' && next == Some('%') {
            chars.next(); // %%comment%%: its text stays (Obsidian keeps it in heading links too)
            out.push(' ');
            continue;
        }
        out.push(if is_breaking(c) { ' ' } else { c });
    }
    nfc(&simplified(&out)).into_owned()
}

/// The comparison key of a heading as written: [`heading_fragment`] folded (case, diacritics:
/// `fold_key`) — "Zażółć Gęślą" and "zazolc gesla" have the same key.
pub fn heading_key(heading_text: &str) -> String {
    fold_key(&heading_fragment(heading_text))
}

/// Does the link fragment `fragment` (`Heading`, an Obsidian heading path `Parent#Heading`, or
/// one written by hand with a `#` inside the heading's own text) name the heading `heading_text`?
/// Its last `#` segment or the whole fragment has the heading's key ([`heading_key`]). Heading
/// paths are checked against the parents by [`find_heading`]; this compares one heading only.
pub fn heading_matches(fragment: &str, heading_text: &str) -> bool {
    let key = heading_key(heading_text);
    if key.is_empty() {
        return false;
    }
    if heading_key(fragment) == key {
        return true;
    }
    fragment
        .rfind('#')
        .is_some_and(|hash| heading_key(&fragment[hash + 1..]) == key)
}

/// Keys of every heading ([`heading_key`]), computed once per lookup.
fn keys_of(headings: &[Heading]) -> Vec<String> {
    headings.iter().map(|h| heading_key(&h.text)).collect()
}

/// The headings enclosing `headings[index]` (each an earlier heading of a lower level than the
/// one after it), outermost first.
fn enclosing_headings(headings: &[Heading], index: usize) -> Vec<usize> {
    let mut chain = Vec::new();
    let mut level = headings[index].level;
    for j in (0..index).rev() {
        if level <= 1 {
            break;
        }
        if headings[j].level < level {
            chain.push(j);
            level = headings[j].level;
        }
    }
    chain.reverse();
    chain
}

/// The keys `parents` appear in this order among the keys of the headings enclosing `index`.
fn enclosed_by(headings: &[Heading], keys: &[String], index: usize, parents: &[String]) -> bool {
    let mut next = 0;
    for j in enclosing_headings(headings, index) {
        if next < parents.len() && keys[j] == parents[next] {
            next += 1;
        }
    }
    next == parents.len()
}

/// The non-empty segment keys of a heading path ("A#B#C" → keys of A, B, C).
fn segment_keys(fragment: &str) -> Vec<String> {
    fragment
        .split('#')
        .map(heading_key)
        .filter(|k| !k.is_empty())
        .collect()
}

fn find_heading_with_keys(headings: &[Heading], keys: &[String], fragment: &str) -> Option<usize> {
    if fragment.trim().is_empty() {
        return None;
    }
    let whole = heading_key(fragment);
    if !whole.is_empty()
        && let Some(at) = keys.iter().position(|k| *k == whole)
    {
        return Some(at);
    }
    let mut parents = segment_keys(fragment);
    let last = parents.pop()?;
    let mut first = None;
    for (i, key) in keys.iter().enumerate() {
        if *key != last {
            continue;
        }
        if parents.is_empty() {
            return Some(i);
        }
        if first.is_none() {
            first = Some(i);
        }
        if enclosed_by(headings, keys, i, &parents) {
            return Some(i);
        }
    }
    first
}

/// The heading of `headings` (in document order, `Heading::text` as written, `Heading::level`
/// 1–6) that the link fragment `fragment` names, or `None`:
///   1. the first heading whose key is the whole fragment's (`[[P#C# i C++]]`, written by hand);
///   2. else, for an Obsidian heading path `A#B#C`, the first heading matching `C` whose
///      enclosing headings (each an earlier heading of a lower level) include `A` and `B` in that
///      order (levels may be skipped);
///   3. else the first heading matching the last segment.
///
/// Case- and diacritic-insensitive, markup and tag hashes ignored ([`heading_key`]).
pub fn find_heading(headings: &[Heading], fragment: &str) -> Option<usize> {
    find_heading_with_keys(headings, &keys_of(headings), fragment)
}

/// The shortest fragment that names `headings[index]` and no other heading of `headings` (by
/// [`find_heading`]'s rules): its own [`heading_fragment`] when no other heading has its key,
/// else an Obsidian heading path through its enclosing headings ("Rodzic#Nagłówek",
/// "Projekt#Rodzic#Nagłówek"). "" when none is unique (the same path twice), the heading has no
/// text, `index` is out of range, or the fragment would be longer than 300 characters (UTF-16
/// units) — use a block id then.
pub fn unique_heading_fragment(headings: &[Heading], index: usize) -> String {
    if index >= headings.len() {
        return String::new();
    }
    let own = heading_fragment(&headings[index].text);
    if own.is_empty() || utf16_len(&own) > MAX_FRAGMENT {
        return String::new();
    }
    let keys = keys_of(headings);
    let own_key = &keys[index];
    if keys.iter().filter(|k| *k == own_key).count() == 1 {
        return if find_heading_with_keys(headings, &keys, &own) == Some(index) {
            own
        } else {
            String::new()
        };
    }
    // A heading path through the enclosing headings, the nearest first: the shortest one that
    // names this heading and no other with its name.
    let chain = enclosing_headings(headings, index);
    let mut path = own;
    let mut parents: Vec<String> = Vec::new();
    for &parent in chain.iter().rev() {
        let part = heading_fragment(&headings[parent].text);
        if part.is_empty() {
            continue;
        }
        path = format!("{part}#{path}");
        if utf16_len(&path) > MAX_FRAGMENT {
            return String::new();
        }
        parents.insert(0, keys[parent].clone());
        let mut named = 0;
        for (i, key) in keys.iter().enumerate() {
            if named >= 2 {
                break;
            }
            if key == own_key && enclosed_by(headings, &keys, i, &parents) {
                named += 1;
            }
        }
        if named == 1 && find_heading_with_keys(headings, &keys, &path) == Some(index) {
            return path;
        }
    }
    String::new()
}

/// What a copied reference points at and how (SYNTAX §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReferenceKind {
    /// `[[Page]]`
    PageLink,
    /// `![[Page]]`
    PageEmbed,
    /// `[[Page#Heading]]`
    HeadingLink,
    /// `![[Page#Heading]]` (the section)
    HeadingEmbed,
    /// `[[Page#^id]]` (Obsidian)
    BlockLink,
    /// `![[Page#^id]]`
    BlockLinkEmbed,
    /// `((id))` (Logseq; resolved in the whole notebook)
    BlockRef,
    /// `!((id))`
    BlockEmbed,
}

/// The text of a reference: `page_target` as a link names the page ("Dom", "Projekty/Dom",
/// "2026-10-22"; written as given), `fragment` a heading fragment ([`heading_fragment`],
/// [`unique_heading_fragment`]; written as given), `block_id` a block id without `^` (a generated
/// one or a Logseq UUID). A heading kind without a fragment, or a block kind without an id, falls
/// back to the page link / embed (a block embed `!((…))` to the page embed). An empty page target
/// gives the same-page forms `[[#Heading]]`, `[[#^id]]`; a page link or embed needs one ("").
pub fn format_reference(
    kind: ReferenceKind,
    page_target: &str,
    fragment: &str,
    block_id: &str,
) -> String {
    let wiki = |fragment_with_hash: &str, embed: bool| {
        format!(
            "{}{page_target}{fragment_with_hash}]]",
            if embed { "![[" } else { "[[" }
        )
    };
    let page_only = |embed: bool| {
        if page_target.is_empty() {
            String::new()
        } else {
            wiki("", embed)
        }
    };
    match kind {
        ReferenceKind::PageLink => page_only(false),
        ReferenceKind::PageEmbed => page_only(true),
        ReferenceKind::HeadingLink | ReferenceKind::HeadingEmbed => {
            let embed = kind == ReferenceKind::HeadingEmbed;
            if fragment.is_empty() {
                page_only(embed)
            } else {
                wiki(&format!("#{fragment}"), embed)
            }
        }
        ReferenceKind::BlockLink | ReferenceKind::BlockLinkEmbed => {
            let embed = kind == ReferenceKind::BlockLinkEmbed;
            if block_id.is_empty() {
                page_only(embed)
            } else {
                wiki(&format!("#^{block_id}"), embed)
            }
        }
        ReferenceKind::BlockRef => {
            if block_id.is_empty() {
                page_only(false)
            } else {
                format!("(({block_id}))")
            }
        }
        ReferenceKind::BlockEmbed => {
            if block_id.is_empty() {
                page_only(true)
            } else {
                format!("!(({block_id}))")
            }
        }
    }
}

/// The page a PDF link's or embed's fragment names (Obsidian: `![[doc.pdf#page=3]]`,
/// `[[doc.pdf#page=3]]`, `![](doc.pdf#page=3)`): `fragment` is the text after '#', '&'-separated
/// key=value pairs, keys case-insensitive, keys and values trimmed; "height=400" (Obsidian's embed
/// height) and other keys are accepted and ignored. 0 when no valid page: missing, ≤ 0, not ASCII
/// digits only ("3abc", "２"), or more than [`MAX_PDF_FRAGMENT_PAGE`]. The last valid `page=`
/// counts.
pub fn pdf_fragment_page(fragment: &str) -> u32 {
    let mut page = 0;
    for pair in fragment.split('&') {
        let Some(eq) = pair.find('=') else {
            continue;
        };
        if !eq_ignore_case(pair[..eq].trim(), "page") {
            continue;
        }
        let value = pair[eq + 1..].trim();
        // ASCII digits only (QString::toInt would take "+3" and full-width digits), at most 7.
        if value.is_empty() || value.len() > 7 || !value.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let n = value
            .bytes()
            .fold(0u32, |n, b| n * 10 + u32::from(b - b'0'));
        if (1..=MAX_PDF_FRAGMENT_PAGE).contains(&n) {
            page = n;
        }
    }
    page
}
