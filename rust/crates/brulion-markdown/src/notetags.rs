//! `find_note_tags` (`notetags.cpp`, `parse_p.h`): every tag occurrence of a note with its
//! document range (SYNTAX §3) — the inline and property tags the parser collects, plus the items
//! of the frontmatter's tag key located in the YAML source. Used to rename tags and by the index's
//! clients. Ranges are byte offsets.

use jiff::tz::TimeZone;
use std::sync::Arc;

use brulion_util::unicode::{nfc, to_lower};

use crate::frontmatter::{find_frontmatter, parse_yaml, yaml_comment_start};
use crate::lines::{Range, indent_of, is_line_break, is_space_or_tab, trim_end_blanks};
use crate::parse::{NoteTag, ParseOptions, TagForm, parse_note_with};
use crate::properties::{clean_name, names_from};
use crate::types::VaultConfig;
use crate::value::Value;

/// The ranges of `split_top_level_commas`: split on commas outside `[[…]]`, `((…))` and quotes.
fn top_level_comma_ranges(s: &str) -> Vec<Range> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut depth: isize = 0;
    let mut quoted = false;
    let mut start = 0;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if quoted {
            if c == b'"' {
                quoted = false;
            }
            i += 1;
            continue;
        }
        let next = b.get(i + 1).copied().unwrap_or(0);
        if c == b'"' {
            quoted = true;
        } else if (c == b'[' && next == b'[') || (c == b'(' && next == b'(') {
            depth += 1;
            i += 1;
        } else if ((c == b']' && next == b']') || (c == b')' && next == b')')) && depth > 0 {
            depth -= 1;
            i += 1;
        } else if c == b',' && depth == 0 {
            out.push((start, i));
            start = i + 1;
        }
        i += 1;
    }
    out.push((start, b.len()));
    out
}

/// `range` of `s` without surrounding whitespace.
fn trimmed(s: &str, (a, b): Range) -> Range {
    let t = &s[a..b];
    let start = a + (t.len() - t.trim_start().len());
    let end = b - (t.len() - t.trim_end().len());
    if start >= end {
        (start, start)
    } else {
        (start, end)
    }
}

fn is_quote(c: u8) -> bool {
    c == b'"' || c == b'\''
}

/// Inside matching quotes: the range between them; else `range` itself.
fn unquoted(s: &str, range: Range) -> Range {
    let (a, b) = range;
    let bytes = s.as_bytes();
    if b - a >= 2 && is_quote(bytes[a]) && bytes[b - 1] == bytes[a] {
        return trimmed(s, (a + 1, b - 1));
    }
    range
}

fn slice(s: &str, r: Range) -> &str {
    &s[r.0..r.1]
}

/// The tag `name` (NFC) at `range` of a text that starts at document offset `offset`.
fn note_tag(name: &str, range: Range, offset: usize, line: usize, form: TagForm) -> NoteTag {
    NoteTag {
        name: nfc(name).into_owned(),
        from: offset + range.0,
        to: offset + range.1,
        line,
        form,
    }
}

/// The first character of a YAML value of a form the scan does not place: a flow mapping, a
/// block scalar, an anchor, an alias or a tag.
fn is_unplaced_indicator(c: u8) -> bool {
    b"{|>&*!".contains(&c)
}

/// The items of the `tags::` / `tag::` property value `value` that are no `#tag` the inline scan
/// finds (`hash_at`: whether a '#' at that document offset starts one) and no `[[link]]`:
/// Property [`NoteTag`]s with document offsets (`value_offset`: offset of `value[0]`). Internal.
pub fn property_tag_items(
    value: &str,
    value_offset: usize,
    line: usize,
    hash_at: &dyn Fn(usize) -> bool,
) -> Vec<NoteTag> {
    let mut out = Vec::new();
    for part in top_level_comma_ranges(value) {
        let mut r = unquoted(value, trimmed(value, part));
        if r.0 >= r.1 {
            continue;
        }
        if value.as_bytes()[r.0] == b'#' {
            if hash_at(value_offset + r.0) {
                continue; // an inline #tag: reported by the inline scan
            }
            r = trimmed(value, (r.0 + 1, r.1));
        }
        if slice(value, r).starts_with("[[") {
            continue; // a [[link]]: renaming links rewrites it
        }
        let name = clean_name(slice(value, part));
        if !name.is_empty() && slice(value, r) == name {
            out.push(note_tag(&name, r, value_offset, line, TagForm::Property));
        }
    }
    out
}

/// One item of the frontmatter's tag key ([`frontmatter_tag_items`]). Internal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FrontmatterTagItem {
    /// Form Frontmatter; for a link item the range of its text.
    pub tag: NoteTag,
    /// The item is a `[[link]]` (renaming links rewrites it).
    pub link: bool,
}

/// The frontmatter's tag key as found in the YAML source. Internal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FrontmatterTags {
    /// The key as written ("tags", "Tag"); empty when none.
    pub key: String,
    /// In document order.
    pub items: Vec<FrontmatterTagItem>,
    /// The items are exactly the names `parse_note` reads from the key, in order; false when the
    /// value has a form the scan does not place (nested lists, escapes, …).
    pub complete: bool,
}

/// A line of the YAML source with its offset in the document.
struct YamlLine<'s> {
    /// Document offset of text[0].
    offset: usize,
    /// Without the line break.
    text: &'s str,
    /// Document line.
    line: usize,
}

fn yaml_lines(yaml: &str, base: usize, first_line: usize) -> Vec<YamlLine<'_>> {
    let b = yaml.as_bytes();
    let mut out = Vec::new();
    let mut pos = 0;
    let mut line = first_line;
    while pos < b.len() {
        let mut end = pos;
        while end < b.len() && !is_line_break(b[end]) {
            end += 1;
        }
        out.push(YamlLine {
            offset: base + pos,
            text: &yaml[pos..end],
            line,
        });
        line += 1;
        pos = if end < b.len() && b[end] == b'\r' && b.get(end + 1) == Some(&b'\n') {
            end + 2
        } else {
            end + 1
        };
    }
    out
}

/// `^#\S+(\s+#\S+)+$` (PCRE's ASCII `\s`).
fn is_several_tags(s: &str) -> bool {
    let is_ws = |c: u8| matches!(c, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r');
    let b = s.as_bytes();
    let mut i = 0;
    let mut words = 0;
    while i < b.len() {
        if b[i] != b'#' {
            return false;
        }
        let w = i + 1;
        i += 1;
        while i < b.len() && !is_ws(b[i]) {
            i += 1;
        }
        if i == w {
            return false;
        }
        words += 1;
        if i == b.len() {
            break;
        }
        let ws = i;
        while i < b.len() && is_ws(b[i]) {
            i += 1;
        }
        if i == ws || i == b.len() {
            return false;
        }
    }
    words >= 2
}

/// Collects the items of the tag key (`names_from`'s rules) with their document ranges.
struct FrontmatterScan<'o> {
    out: &'o mut FrontmatterTags,
    names: Vec<String>,
}

impl FrontmatterScan<'_> {
    /// One list item (`- x`, a flow item): `range` of `line` (quotes included). False when its
    /// form is not one the scan can place.
    fn list_item(&mut self, line: &YamlLine<'_>, range: Range) -> bool {
        let range = trimmed(line.text, range);
        if range.0 == range.1 {
            return true; // null item: names_from skips it
        }
        let first = line.text.as_bytes()[range.0];
        if is_unplaced_indicator(first) {
            return false;
        }
        if first == b'[' {
            // A nested list: `[[Dom]]` is the link [[Dom]] (names_from reads "Dom").
            return self.link_item(line, range);
        }
        if !quoted_ok(line.text, range) {
            return false;
        }
        let inner = unquoted(line.text, range);
        if is_several_tags(slice(line.text, inner)) {
            return self.words(line, inner);
        }
        self.name(line, inner)
    }

    /// A scalar value (`tags: a, b c`, `tags: "a b"`): split on commas, then words.
    fn scalar(&mut self, line: &YamlLine<'_>, range: Range) -> bool {
        let range = trimmed(line.text, range);
        if range.0 == range.1 {
            return true;
        }
        if !quoted_ok(line.text, range) {
            return false;
        }
        let inner = unquoted(line.text, range);
        let value = slice(line.text, inner);
        for part in top_level_comma_ranges(value) {
            let r = trimmed(value, part);
            let abs = (inner.0 + r.0, inner.0 + r.1);
            let t = slice(line.text, abs);
            if t.starts_with("[[") || t.starts_with("#[[") {
                self.name(line, abs);
            } else if !self.words(line, abs) {
                return false;
            }
        }
        true
    }

    /// Whitespace-separated words of `range`, each a name.
    fn words(&mut self, line: &YamlLine<'_>, range: Range) -> bool {
        let t = line.text;
        let mut i = range.0;
        while i < range.1 {
            while i < range.1 {
                let c = t[i..].chars().next().unwrap_or(' ');
                if !c.is_whitespace() {
                    break;
                }
                i += c.len_utf8();
            }
            let start = i;
            while i < range.1 {
                let c = t[i..].chars().next().unwrap_or(' ');
                if c.is_whitespace() {
                    break;
                }
                i += c.len_utf8();
            }
            if i > start {
                self.name(line, (start, i));
            }
        }
        true
    }

    /// One name: clean_name of the text, its range without '#', quotes and brackets.
    fn name(&mut self, line: &YamlLine<'_>, range: Range) -> bool {
        let t = line.text;
        let cleaned = clean_name(slice(t, range));
        if cleaned.is_empty() {
            return true;
        }
        let mut r = unquoted(t, range);
        if r.0 < r.1 && t.as_bytes()[r.0] == b'#' {
            r = trimmed(t, (r.0 + 1, r.1));
        }
        let link = slice(t, r).starts_with("[[");
        if link {
            let mut end = (r.0 + 2).max(r.1.saturating_sub(2));
            while !t.is_char_boundary(end) {
                end -= 1;
            }
            r = trimmed(t, (r.0 + 2, end.max(r.0 + 2)));
        }
        if slice(t, r) != cleaned {
            return false;
        }
        self.add(line, r, cleaned, link);
        true
    }

    /// A nested flow list item: `[Page]` (names_from reads "Page"; right after the outer list's
    /// `[` it is the source of the link `[[Page]]`). Deeper nesting is skipped, as names_from
    /// skips it.
    fn link_item(&mut self, line: &YamlLine<'_>, range: Range) -> bool {
        let t = line.text;
        let text = slice(t, range);
        if text.starts_with("[[") && text.ends_with("]]") {
            return true;
        }
        if !text.ends_with(']') || text.len() < 3 {
            return false;
        }
        let r = trimmed(t, (range.0 + 1, range.1 - 1));
        let inner = slice(t, r);
        if inner.is_empty()
            || inner.contains('[')
            || inner.contains(']')
            || inner.contains(',')
            || is_quote(inner.as_bytes()[0])
        {
            return false;
        }
        let cleaned = clean_name(inner);
        if cleaned.is_empty() || inner != cleaned {
            return false;
        }
        let link = range.0 > 0 && t.as_bytes()[range.0 - 1] == b'[';
        self.add(line, r, cleaned, link);
        true
    }

    fn add(&mut self, line: &YamlLine<'_>, r: Range, cleaned: String, link: bool) {
        let tag = note_tag(&cleaned, r, line.offset, line.line, TagForm::Frontmatter);
        self.out.items.push(FrontmatterTagItem { tag, link });
        self.names.push(cleaned);
    }
}

/// A quoted item must be closed and free of escapes (their offsets would not map).
fn quoted_ok(s: &str, (a, b): Range) -> bool {
    let bytes = s.as_bytes();
    let q = bytes[a];
    if !is_quote(q) {
        return true;
    }
    if b - a < 2 || bytes[b - 1] != q {
        return false;
    }
    let inner = &bytes[a + 1..b - 1];
    !inner.contains(&q) && (q != b'"' || !inner.contains(&b'\\'))
}

/// A flow list `[a, "b", [[c]]]` starting at `open` of line `k`, possibly over several lines.
fn scan_flow(
    lines: &[YamlLine<'_>],
    mut k: usize,
    mut open: usize,
    scan: &mut FrontmatterScan<'_>,
) -> bool {
    let mut depth: isize = 0;
    let mut quote = 0u8;
    while k < lines.len() {
        let line = &lines[k];
        let b = line.text.as_bytes();
        // An item may start on a continuation line.
        let mut start: Option<usize> = if depth == 1 { Some(open) } else { None };
        let mut i = open;
        while i < b.len() {
            let c = b[i];
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
                i += 1;
                continue;
            }
            if is_quote(c) {
                quote = c;
            } else if c == b'[' {
                depth += 1;
                if depth == 1 {
                    start = Some(i + 1);
                }
            } else if c == b']' {
                depth -= 1;
                if depth == 0 {
                    return start.is_none_or(|s| scan.list_item(line, (s, i)));
                }
            } else if c == b',' && depth == 1 {
                match start {
                    Some(s) if scan.list_item(line, (s, i)) => start = Some(i + 1),
                    _ => return false,
                }
            } else if c == b'#' && (i == 0 || is_space_or_tab(b[i - 1])) {
                return false; // a comment inside the list
            }
            i += 1;
        }
        if quote != 0 {
            return false; // a quoted item over two lines
        }
        // The item continues on the next line: only an item ending here is placed.
        if let Some(s) = start {
            let r = trimmed(line.text, (s.min(b.len()), b.len()));
            if r.0 < r.1 {
                return false;
            }
        }
        k += 1;
        open = 0;
    }
    false
}

/// Locate the items of the frontmatter key `parse_note` takes the page's tags from (`tags`, else
/// `tag`, any letter case). Internal.
pub fn frontmatter_tag_items(content: &str) -> FrontmatterTags {
    let mut out = FrontmatterTags::default();
    let Some(fm) = find_frontmatter(content) else {
        out.complete = true;
        return out;
    };
    let data = parse_yaml(&fm.yaml);
    for want in ["tags", "tag"] {
        if let Some(key) = data.keys().find(|k| to_lower(k) == want) {
            out.key = key.clone();
            break;
        }
    }
    if out.key.is_empty() {
        out.complete = true;
        return out;
    }
    let expected = names_from(data.get(&out.key).unwrap_or(&Value::Null), true);
    let lines = yaml_lines(&fm.yaml, fm.yaml_start, 1);
    // The key's (last) line at the top level: `key:` then a blank or the end.
    let key = out.key.clone();
    let mut key_line: Option<usize> = None;
    for (k, l) in lines.iter().enumerate() {
        let t = l.text.as_bytes();
        if l.text.starts_with(&key)
            && t.get(key.len()) == Some(&b':')
            && (key.len() + 1 == t.len() || is_space_or_tab(t[key.len() + 1]))
        {
            key_line = Some(k);
        }
    }
    let Some(key_line) = key_line else {
        return out;
    };
    let mut scan = FrontmatterScan {
        out: &mut out,
        names: Vec::new(),
    };
    let line = &lines[key_line];
    let mut v = key.len() + 1;
    while v < line.text.len() && is_space_or_tab(line.text.as_bytes()[v]) {
        v += 1;
    }
    let value_end = yaml_comment_start(line.text, v);
    let value = trim_end_blanks(&line.text[v..value_end]);
    let mut ok = true;
    if value.is_empty() {
        // A block list on the following lines (`- a`, also at the key's indentation).
        for l in &lines[key_line + 1..] {
            let t = l.text;
            let indent = indent_of(t).chars;
            let rest = &t[indent..];
            if rest.trim().is_empty() || rest.starts_with('#') {
                continue;
            }
            let item = rest == "-" || rest.starts_with("- ") || rest.starts_with("-\t");
            if !item {
                ok = indent == 0; // the next key; anything else is a form not handled here
                break;
            }
            let from = indent + 1;
            ok = scan.list_item(l, (from, yaml_comment_start(t, from)));
            if !ok {
                break;
            }
        }
    } else if value.starts_with('[') {
        ok = scan_flow(&lines, key_line, v, &mut scan);
    } else if is_unplaced_indicator(value.as_bytes()[0]) {
        ok = false;
    } else {
        ok = scan.scalar(line, (v, v + value.len()));
        // A plain scalar continued on the next (indented) line is not placed.
        if ok
            && let Some(next) = lines.get(key_line + 1)
            && indent_of(next.text).chars > 0
            && !next.text.trim().is_empty()
        {
            ok = false;
        }
    }
    let names_match = scan.names == expected;
    out.complete = ok && names_match;
    if !out.complete {
        out.items.clear();
    }
    out
}

/// Every tag occurrence of a whole note, in document order, by exactly the rules `parse_note`
/// tags blocks and pages with (SYNTAX §3): inline `#tag` / `#[[…]]` outside code, fences, HTML
/// blocks, comments and formulas, the items of `tags::` / `tag::` properties, and the items of
/// the frontmatter's `tags:` / `tag:` key that can be placed in the YAML source (plain or quoted
/// scalars, flow and block lists; an item that is a `[[link]]` is left to the links). Tags that
/// are only the text of a `[[link]]` (`tags:: [[Dom]]`) are links.
pub fn find_note_tags(content: &str) -> Vec<NoteTag> {
    let mut tags = Vec::new();
    parse_note_with(
        "",
        &Arc::from(content),
        &VaultConfig::default(),
        &ParseOptions::in_zone(TimeZone::UTC),
        Some(&mut tags),
    );
    let fm = frontmatter_tag_items(content);
    tags.extend(fm.items.into_iter().filter(|i| !i.link).map(|i| i.tag));
    tags.sort_by_key(|t| t.from);
    tags
}
