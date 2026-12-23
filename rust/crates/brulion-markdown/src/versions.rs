//! Two versions of one note in one note: "Keep both" of a sync conflict (docs/SYNTAX.md §4 "Two
//! versions of a note kept in one"). Pure text in, text out.
//!
//! [`merge_note_versions`] gives one note with one frontmatter — the properties of both versions —
//! and then both texts, this device's first, with a `---` rule between them. What the two
//! frontmatters say differently is never dropped:
//!
//! * a key only one version has stands in the frontmatter, with its lines and the comments right
//!   above it as they were written;
//! * a list (and `tags` / `aliases` in any form) gets the items of both, this version's first;
//! * an empty value gives way to one that is not;
//! * any other value that differs: this version's stays, and the other version's lines stand in a
//!   ` ```yaml ` block at the head of the other version's text — so do the other version's comments
//!   that found no place in the frontmatter.
//!
//! The result is parsed again before it is given back (the properties and the texts must be what
//! was meant). A frontmatter that is no plain YAML mapping — an unclosed quote or bracket, a key
//! twice, an anchor, `a: b: c`, text between two rules — is not taken apart: both versions then
//! stand whole, byte for byte, one after the other ([`join_versions`]).

use std::collections::BTreeSet;

use brulion_text::{Line, detect_eol, split_lines};
use brulion_util::unicode::{nfc, to_lower};

use crate::frontmatter::{
    BYTE_ORDER_MARK, FrontmatterBlock, FrontmatterEntry, block_scalar_header, find_frontmatter,
    frontmatter_entries, parse_frontmatter, rebuild_lines, split_yaml_key_line, yaml_comment_start,
};
use crate::lines::{is_blank, trim_end};
use crate::pageprops::{
    PropertyEditStatus, PropertySource, PropertyType, fixed_property_type, property_value_texts,
    set_page_property,
};
use crate::types::VariantMap;
use crate::value::Value;

/// The rule between two versions.
const RULE: &str = "---";

/// Two texts one after the other with a `---` rule between them, each byte for byte (a byte order
/// mark only at the very start). A text that is empty adds nothing, not even the rule.
///
/// The rule never makes a frontmatter of what was text: when `ours` starts with a `---` line of
/// its own that nothing closed, one empty line stands before it.
pub fn join_versions(ours: &str, theirs: &str) -> String {
    if without_bom(ours).is_empty() {
        return theirs.to_owned();
    }
    let theirs = without_bom(theirs);
    if theirs.is_empty() {
        return ours.to_owned();
    }
    let joined = with_rule(ours, theirs, eol_of(ours, theirs));
    let closed_at = |text: &str| find_frontmatter(text).map(|fm| fm.end_line);
    if closed_at(&joined) == closed_at(ours) {
        return joined;
    }
    let bom = joined.len() - without_bom(&joined).len();
    format!(
        "{}{}{}",
        &joined[..bom],
        eol_of(ours, theirs),
        &joined[bom..]
    )
}

/// Both versions of a note as one note: one frontmatter with the properties of both, then both
/// texts (see the module's comment for what happens to a property they have in two values).
/// `ours` is this device's version, whose text comes first and whose values stay.
pub fn merge_note_versions(ours: &str, theirs: &str) -> String {
    if without_bom(ours).is_empty() || without_bom(theirs).is_empty() {
        return join_versions(ours, theirs);
    }
    merged(ours, without_bom(theirs)).unwrap_or_else(|| join_versions(ours, theirs))
}

fn without_bom(text: &str) -> &str {
    text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(text)
}

/// The line ending for what is written between the versions: the first one used.
fn eol_of(ours: &str, theirs: &str) -> &'static str {
    let with_breaks = if ours.contains(['\n', '\r']) {
        ours
    } else {
        theirs
    };
    detect_eol(with_breaks).as_str()
}

fn starts_with_break(text: &str) -> bool {
    text.starts_with(['\n', '\r'])
}

/// `head`, a blank line, the rule, a blank line, `tail` — a blank line already there is not
/// written twice.
fn with_rule(head: &str, tail: &str, eol: &str) -> String {
    let mut out = String::with_capacity(head.len() + tail.len() + 16);
    out.push_str(head);
    if !out.ends_with(['\n', '\r']) {
        out.push_str(eol);
    }
    // Without a blank line above it `---` would make a heading of the text's last line.
    let lines = split_lines(&out);
    if lines.len() < 2 || !is_blank(lines[lines.len() - 2].text) {
        out.push_str(eol);
    }
    out.push_str(RULE);
    out.push_str(eol);
    if !starts_with_break(tail) {
        out.push_str(eol);
    }
    out.push_str(tail);
    out
}

/// A frontmatter that can be taken apart and put together without losing a byte's meaning.
struct Header<'a> {
    block: FrontmatterBlock,
    lines: Vec<Line<'a>>,
    entries: Vec<FrontmatterEntry>,
    data: VariantMap,
}

enum HeaderOf<'a> {
    Absent,
    Plain(Header<'a>),
    /// There, but not a mapping this can take apart.
    Other,
}

/// Keys are one property in any letter case (docs/SYNTAX.md "Editing page properties").
fn key_name(key: &str) -> String {
    to_lower(&nfc(key))
}

impl<'a> Header<'a> {
    fn of(content: &'a str) -> HeaderOf<'a> {
        let Some(block) = find_frontmatter(content) else {
            return HeaderOf::Absent;
        };
        let lines = split_lines(content);
        let entries = frontmatter_entries(&lines, block.end_line);
        let data = parse_frontmatter(content).data;
        let mut names = BTreeSet::new();
        // Every key once, and the parser found the same ones.
        let keys_ok = data.len() == entries.len()
            && entries
                .iter()
                .all(|e| data.contains_key(&e.key) && names.insert(key_name(&e.key)));
        // Every line belongs to a key, is a comment or blank.
        let mut covered = entries.iter().flat_map(|e| e.first..e.last).peekable();
        let lines_ok = (1..block.end_line).all(|i| {
            if covered.peek() == Some(&i) {
                covered.next();
                return true;
            }
            let text = lines[i].text;
            is_blank(text) || text.starts_with('#')
        });
        let header = Header {
            block,
            lines,
            entries,
            data,
        };
        if keys_ok && lines_ok && header.entries.iter().all(|e| header.is_plain(e)) {
            HeaderOf::Plain(header)
        } else {
            HeaderOf::Other
        }
    }

    fn texts(&self, entry: &FrontmatterEntry) -> Vec<&'a str> {
        self.lines[entry.first..entry.last]
            .iter()
            .map(|l| l.text)
            .collect()
    }

    fn entry(&self, key: &str) -> Option<&FrontmatterEntry> {
        let name = key_name(key);
        self.entries.iter().find(|e| key_name(&e.key) == name)
    }

    /// The entry reads the same for any YAML reader and in any other mapping: no quote or bracket
    /// left open, no anchor, alias or tag, no second `key: ` in a plain value.
    fn is_plain(&self, entry: &FrontmatterEntry) -> bool {
        let first = self.lines[entry.first].text;
        let Some(key) = split_yaml_key_line(first) else {
            return false;
        };
        let value = &first[key.rest..];
        let value = trim_end(&value[..yaml_comment_start(value, 0)]);
        if value.starts_with(['|', '>']) {
            // A block scalar, whose lines are text; `| &x` or `> word` is none.
            return block_scalar_header(value).is_some();
        }
        if value.starts_with(['[', '{']) {
            // It may go on over the next lines.
            let mut whole = value.to_owned();
            for line in &self.lines[entry.first + 1..entry.last] {
                let text = line.text.trim_start();
                whole.push(' ');
                whole.push_str(&text[..yaml_comment_start(text, 0)]);
            }
            let read = &self.data[&entry.key];
            return (read.is_list() || read.is_map()) && is_plain_flow(trim_end(&whole));
        }
        if !is_plain_scalar(value) {
            return false;
        }
        self.lines[entry.first + 1..entry.last].iter().all(|line| {
            let mut text = line.text.trim();
            if text.is_empty() || text.starts_with('#') {
                return true;
            }
            // More text of a value begun on the key's line, not a list or a mapping under it.
            if !value.is_empty() {
                return false;
            }
            while let Some(item) = text.strip_prefix("- ") {
                text = item.trim_start();
            }
            if text == "-" {
                return true;
            }
            let text = trim_end(&text[..yaml_comment_start(text, 0)]);
            match split_yaml_key_line(text) {
                Some(nested) => {
                    let value = &text[nested.rest..];
                    // A nested block scalar's lines cannot be told from a mapping's here.
                    !value.starts_with(['|', '>']) && is_plain_item(value)
                }
                None => is_plain_item(text),
            }
        })
    }

    /// The comments of an entry's own lines (after its value and between its items).
    fn comments(&self, entry: &FrontmatterEntry) -> Vec<&'a str> {
        let mut out = Vec::new();
        for (i, text) in self.texts(entry).into_iter().enumerate() {
            let from = if i == 0 {
                split_yaml_key_line(text).map_or(0, |k| k.rest)
            } else {
                text.len() - text.trim_start().len()
            };
            let at = yaml_comment_start(text, from);
            if at < text.len() {
                out.push(trim_end(&text[at..]));
            }
            if i == 0 && text[from..].starts_with(['|', '>']) {
                break; // the lines of a block scalar are text, `#` too
            }
        }
        out
    }
}

/// A flow list or mapping, or a scalar, on one line of a nested value.
fn is_plain_item(value: &str) -> bool {
    match value.as_bytes().first() {
        Some(b'[' | b'{') => is_plain_flow(value),
        _ => is_plain_scalar(value),
    }
}

/// The bracket a flow list or mapping starts with is closed by its last character — in
/// `[[A]] i [[B]]` it is not — and no anchor or alias is in it.
fn is_plain_flow(value: &str) -> bool {
    let bytes = value.as_bytes();
    let mut open = Vec::new();
    // A quote starts a quoted text only where a value or a key starts (not in `it's`).
    let mut starts = true;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match c {
            b'[' | b'{' => open.push(c),
            b']' | b'}' => {
                let opened = if c == b']' { b'[' } else { b'{' };
                if open.pop() != Some(opened) {
                    return false;
                }
                if open.is_empty() {
                    return i + 1 == bytes.len();
                }
            }
            b'"' | b'\'' if starts => {
                let Some(end) = quote_end(value, i, c) else {
                    return false;
                };
                i = end;
            }
            b'&' | b'*' => return false,
            _ => {}
        }
        starts = matches!(c, b'[' | b'{' | b',' | b':') || (starts && c == b' ');
        i += 1;
    }
    false
}

fn is_plain_scalar(value: &str) -> bool {
    if value == "-" || value.starts_with("- ") || value.starts_with("? ") {
        return false; // a list or a key where a scalar stands
    }
    match value.as_bytes().first() {
        None => true,
        // What no plain scalar starts with.
        Some(b'&' | b'*' | b'!' | b'%' | b'@' | b'`' | b'|' | b'>' | b',' | b']' | b'}') => false,
        Some(&quote @ (b'"' | b'\'')) => quote_closes_at_end(value, quote),
        Some(_) => !value.contains(": ") && !value.contains(":\t") && !value.ends_with(':'),
    }
}

/// The quote `value` starts with is closed by its last character: nothing stands after it.
fn quote_closes_at_end(value: &str, quote: u8) -> bool {
    quote_end(value, 0, quote).is_some_and(|end| end + 1 == value.len())
}

/// Where the quoted text that starts at `from` ends (its closing quote).
fn quote_end(value: &str, from: usize, quote: u8) -> Option<usize> {
    let bytes = value.as_bytes();
    let mut i = from + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if quote == b'"' => i += 2,
            c if c != quote => i += 1,
            // Two single quotes inside single quotes are one of them as text.
            _ if quote == b'\'' && bytes.get(i + 1) == Some(&quote) => i += 2,
            _ => return Some(i),
        }
    }
    None
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::List(items) => items.is_empty(),
        Value::StringList(items) => items.is_empty(),
        Value::Map(map) => map.is_empty(),
        _ => false,
    }
}

/// The frontmatter being put together from `ours`, and what goes into the other version's text.
struct Merge<'a> {
    /// The text from the start to the end of the closing delimiter's line.
    header: String,
    /// The properties it must read as.
    expected: VariantMap,
    /// Lines to add before the closing delimiter.
    added: Vec<&'a str>,
    /// Lines of the other frontmatter for the ` ```yaml ` block.
    set_aside: Vec<&'a str>,
}

impl<'a> Merge<'a> {
    fn new(ours: &Header<'_>, content: &str) -> Self {
        Merge {
            header: content[..ours.block.body_start].to_owned(),
            expected: ours.data.clone(),
            added: Vec::new(),
            set_aside: Vec::new(),
        }
    }

    /// One key of the other version, with the comment lines right above it.
    fn take(
        &mut self,
        ours: &Header<'_>,
        theirs: &Header<'a>,
        entry: &FrontmatterEntry,
        above: Vec<&'a str>,
    ) {
        let value = &theirs.data[&entry.key];
        let lines = theirs.texts(entry);
        let Some(mine) = ours.entry(&entry.key) else {
            self.expected.insert(entry.key.clone(), value.clone());
            self.added.extend(above);
            self.added.extend(lines);
            return;
        };
        let my_comments = ours.comments(mine);
        let my_value = &ours.data[&mine.key];
        if is_empty(my_value) && !is_empty(value) && my_comments.is_empty() {
            let lines: Vec<&str> = above.iter().chain(&lines).copied().collect();
            if self.replace(mine, &lines) {
                self.expected.remove(&mine.key);
                self.expected.insert(entry.key.clone(), value.clone());
                return;
            }
        }
        let said =
            my_value == value || is_empty(value) || self.unite(mine, my_value, value, &my_comments);
        let new_comment = theirs
            .comments(entry)
            .iter()
            .any(|c| !my_comments.contains(c));
        self.set_aside.extend(above);
        if !said || new_comment {
            self.set_aside.extend(lines);
        }
    }

    /// The lines of `mine` replaced by `lines` in the header.
    fn replace(&mut self, mine: &FrontmatterEntry, lines: &[&str]) -> bool {
        let content = self.header.clone();
        let doc = split_lines(&content);
        let Some(entry) = find_frontmatter(&content).and_then(|fm| {
            frontmatter_entries(&doc, fm.end_line)
                .into_iter()
                .find(|e| e.key == mine.key)
        }) else {
            return false;
        };
        let eol = doc[entry.last - 1].eol.as_str();
        let text: String = lines.iter().map(|l| format!("{l}{eol}")).collect();
        self.header = rebuild_lines(&doc, std::slice::from_ref(&entry), Some(entry.first), &text);
        true
    }

    /// A list with the items of both, this version's as they are written; `false` when the values
    /// are no lists of plain items (nothing changed then).
    fn unite(
        &mut self,
        mine: &FrontmatterEntry,
        my_value: &Value,
        value: &Value,
        my_comments: &[&str],
    ) -> bool {
        let names = matches!(
            fixed_property_type(&mine.key),
            Some(PropertyType::Tags | PropertyType::Aliases)
        );
        if !names && !(my_value.is_list() && value.is_list()) {
            return false;
        }
        let texts = |v: &Value| property_value_texts(&mine.key, v, PropertySource::Yaml);
        let (my_items, items) = (texts(my_value), texts(value));
        if !says_all(my_value, &my_items) || !says_all(value, &items) {
            return false;
        }
        // `#Dom` and `#dom` are one tag; the items of any other list are what they are.
        let same = |a: &str, b: &str| {
            if names {
                key_name(a) == key_name(b)
            } else {
                a == b
            }
        };
        let mut all = my_items.clone();
        for item in &items {
            if !all.iter().any(|a| same(a, item)) {
                all.push(item.clone());
            }
        }
        if all.len() == my_items.len() {
            return true;
        }
        let list = Value::List(all.iter().cloned().map(Value::String).collect());
        let edit = set_page_property(
            &self.header,
            PropertySource::Yaml,
            &mine.key,
            &list,
            PropertyType::List,
        );
        if edit.status != PropertyEditStatus::Changed
            || !my_comments.iter().all(|c| edit.content.contains(c))
        {
            return false;
        }
        let read = parse_frontmatter(&edit.content).data;
        let Some(united) = read.get(&mine.key).filter(|v| texts(v) == all) else {
            return false;
        };
        // Items keep their type (a number stays one, `2027` never becomes a text).
        if let (false, Value::List(mine), Value::List(new), Value::List(both)) =
            (names, my_value, value, united)
            && !(both.starts_with(mine) && new.iter().all(|item| both.contains(item)))
        {
            return false;
        }
        self.expected.insert(mine.key.clone(), united.clone());
        self.header = edit.content;
        true
    }

    /// The header with the added lines in it.
    fn finish_header(&mut self) {
        if self.added.is_empty() {
            return;
        }
        let content = std::mem::take(&mut self.header);
        let lines = split_lines(&content);
        let end = find_frontmatter(&content).map_or(0, |fm| fm.end_line);
        let eol = lines[end.saturating_sub(1)].eol.as_str();
        let text: String = self.added.iter().map(|l| format!("{l}{eol}")).collect();
        self.header = rebuild_lines(&lines, &[], Some(end), &text);
    }
}

/// `items` are all that `value` says: a mapping or a longer list among a list's items has no text,
/// and neither has `true` as the page's tags.
fn says_all(value: &Value, items: &[String]) -> bool {
    match value {
        Value::Null => true,
        Value::List(list) => list.iter().filter(|i| !i.is_null()).count() == items.len(),
        Value::StringList(list) => list.len() == items.len(),
        // Names in one text: `dom, #ogród`.
        Value::String(text) => {
            let names = |s: &str| -> String {
                s.chars()
                    .filter(|c| !c.is_whitespace() && !matches!(c, ',' | '#'))
                    .collect()
            };
            !text.contains(['\n', '\r']) && names(text) == names(&items.concat())
        }
        _ => false,
    }
}

/// ` ```yaml ` with `lines`, its fence longer than any run of backticks in them.
fn yaml_block(lines: &[&str], eol: &str) -> String {
    let longest = lines
        .iter()
        .flat_map(|l| l.split(|c| c != '`'))
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    let mut out = format!("{fence}yaml{eol}");
    for line in lines {
        out.push_str(line);
        out.push_str(eol);
    }
    out.push_str(&fence);
    out.push_str(eol);
    out
}

/// The texts say the same, blank lines around them and line endings aside.
fn same_text(a: &str, b: &str) -> bool {
    let lines = |s: &str| -> Vec<String> {
        let all: Vec<String> = split_lines(s).iter().map(|l| l.text.to_owned()).collect();
        let first = all.iter().position(|l| !is_blank(l)).unwrap_or(all.len());
        let last = all
            .iter()
            .rposition(|l| !is_blank(l))
            .map_or(first, |i| i + 1);
        all[first..last].to_vec()
    };
    lines(a) == lines(b)
}

/// The merged note, or `None` when a frontmatter cannot be taken apart (or there is none to go
/// above two different texts).
fn merged(ours: &str, theirs: &str) -> Option<String> {
    let eol = eol_of(ours, theirs);
    let (mut header, expected, my_text, their_text, set_aside) =
        match (Header::of(ours), Header::of(theirs)) {
            (HeaderOf::Other, _) | (_, HeaderOf::Other) => return None,
            (HeaderOf::Absent, HeaderOf::Absent) => {
                return same_text(without_bom(ours), theirs).then(|| ours.to_owned());
            }
            (HeaderOf::Plain(mine), HeaderOf::Absent) => {
                let (header, my_text) = ours.split_at(mine.block.body_start);
                (header.to_owned(), mine.data, my_text, theirs, Vec::new())
            }
            (HeaderOf::Absent, HeaderOf::Plain(other)) => {
                let my_text = without_bom(ours);
                let bom = &ours[..ours.len() - my_text.len()];
                let (header, their_text) = theirs.split_at(other.block.body_start);
                (
                    format!("{bom}{header}"),
                    other.data,
                    my_text,
                    their_text,
                    Vec::new(),
                )
            }
            (HeaderOf::Plain(mine), HeaderOf::Plain(other)) => {
                let mut merge = Merge::new(&mine, ours);
                let my_lines: BTreeSet<&str> = mine.lines[..mine.block.end_line]
                    .iter()
                    .map(|l| trim_end(l.text))
                    .collect();
                let mut above = Vec::new();
                let mut at = 1;
                for entry in &other.entries {
                    above.extend(new_comments(&other, at..entry.first, &my_lines));
                    merge.take(&mine, &other, entry, std::mem::take(&mut above));
                    at = entry.last;
                }
                merge
                    .set_aside
                    .extend(new_comments(&other, at..other.block.end_line, &my_lines));
                merge.finish_header();
                (
                    merge.header,
                    merge.expected,
                    &ours[mine.block.body_start..],
                    &theirs[other.block.body_start..],
                    merge.set_aside,
                )
            }
        };
    if !header.ends_with(['\n', '\r']) {
        header.push_str(eol); // the closing delimiter was the file's last line
    }

    let mut tail = String::new();
    if !set_aside.is_empty() {
        tail.push_str(&yaml_block(&set_aside, eol));
    }
    if !is_blank_text(their_text) && !same_text(my_text, their_text) {
        if !tail.is_empty() && !starts_with_break(their_text) {
            tail.push_str(eol);
        }
        tail.push_str(their_text);
    }
    let body = if tail.is_empty() {
        my_text.to_owned()
    } else if is_blank_text(my_text) {
        let ended = my_text.is_empty() || my_text.ends_with(['\n', '\r']);
        format!("{my_text}{}{tail}", if ended { "" } else { eol })
    } else {
        with_rule(my_text, &tail, eol)
    };

    let out = format!("{header}{body}");
    // What was meant is what is read: one frontmatter with these properties, then the texts.
    let read = parse_frontmatter(&out);
    (read.body_start == header.len() && read.data == expected).then_some(out)
}

fn is_blank_text(text: &str) -> bool {
    text.trim().is_empty()
}

/// The comment lines in `range` of the other frontmatter that this one does not have.
fn new_comments<'a>(
    header: &Header<'a>,
    range: std::ops::Range<usize>,
    mine: &BTreeSet<&str>,
) -> Vec<&'a str> {
    header.lines[range]
        .iter()
        .map(|l| l.text)
        .filter(|t| !is_blank(t) && !mine.contains(trim_end(t)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_scalar_is_told_from_what_other_readers_refuse() {
        for (value, plain) in [
            ("", true),
            ("w toku", true),
            ("2027-01-10", true),
            ("09:30", true),
            ("\"żółty: tak\"", true),
            ("'a'", true),
            ("https://example.com/ą", true),
            ("\"otwarty", false),
            ("'", false),
            ("\"a\" b", false),
            ("\"a\" \"b\"", false),
            ("\"a \\\" b\"", true),
            ("\"a\\\"", false),
            ("'nie ''tu'''", true),
            ("'a' 'b'", false),
            ("a: b", false),
            ("a:", false),
            ("&kotwica x", false),
            ("*kotwica", false),
            ("!tag x", false),
            ("- a", false),
            ("-5", true),
            ("] a", false),
        ] {
            assert_eq!(is_plain_scalar(value), plain, "{value:?}");
        }
    }

    #[test]
    fn a_flow_collection_ends_where_its_first_bracket_closes() {
        for (value, plain) in [
            ("[]", true),
            ("[dom, \"łąka, ]staw\"]", true),
            ("[[Strona]]", true),
            ("[it's, 'a, ]b']", true),
            ("{a: 1, b: [2, 3]}", true),
            ("[[A]] i [[B]]", false),
            ("[a, b", false),
            ("[a, b] c", false),
            ("[a, b}", false),
            ("[\"a]", false),
            ("[&x a, *x]", false),
        ] {
            assert_eq!(is_plain_flow(value), plain, "{value:?}");
        }
    }

    #[test]
    fn the_fence_is_longer_than_the_backticks_in_it() {
        assert_eq!(yaml_block(&["a: 1"], "\n"), "```yaml\na: 1\n```\n");
        assert_eq!(
            yaml_block(&["a: '````'"], "\r\n"),
            "`````yaml\r\na: '````'\r\n`````\r\n"
        );
    }
}
