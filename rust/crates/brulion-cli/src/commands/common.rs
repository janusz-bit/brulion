//! Helpers the command implementations share (`commands_common.cpp`).

use std::rc::Rc;

use brulion_dates::iso_date;
use brulion_extensions::host::VariantMap;
use brulion_extensions::notebookhost::{DryWrite, Options as HostOptions};
use brulion_index::VaultIndex;
use brulion_markdown::{
    BlockDocument, BlockKind, Heading, Value as Variant, find_heading, journal_date_from_path,
};
use brulion_notebook::{
    Notebook, PathProblem, PathProblemKind, WriteOptions, dialect_config, new_journal_text,
    new_periodic_text, parse_item_ref,
};
use brulion_periodic::periodic_note_from_path;
use brulion_qtjson::{Object, Value};
use brulion_text::split_lines;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_vault::Vault;

use crate::context::Call;
use crate::notes::{is_file_on_disk, line_ref, trimmed};
use crate::types::{
    CliError, CommandResult, EXIT_CONFLICT, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_USAGE,
};

/// A page or folder operation's problem as an error (codes: `not_found`, `name_required`,
/// `into_itself`, `hidden_name`, `not_a_folder`, `target_exists`, `io_error`).
pub(crate) fn problem_error(p: &PathProblem) -> CliError {
    let details = if p.name.is_empty() {
        Object::new()
    } else {
        let mut o = Object::new();
        o.insert("name", p.name.as_str());
        o
    };
    let name = p.name.as_str();
    let (exit, code, message) = match p.kind {
        PathProblemKind::None => (
            EXIT_INTERNAL,
            "internal",
            tr!("brulion::cli", "Something went wrong"),
        ),
        PathProblemKind::Missing => (
            EXIT_NOT_FOUND,
            "not_found",
            tr!("brulion::cli", "%1 does not exist", name),
        ),
        PathProblemKind::NoName => (
            EXIT_USAGE,
            "name_required",
            tr!("brulion::cli", "Give a usable name"),
        ),
        PathProblemKind::IntoItself => (
            EXIT_USAGE,
            "into_itself",
            tr!("brulion::cli", "A folder cannot be moved into itself"),
        ),
        PathProblemKind::HiddenPath | PathProblemKind::HiddenFolder => (
            EXIT_USAGE,
            "hidden_name",
            tr!(
                "brulion::cli",
                "%1 would be hidden: choose another name",
                name
            ),
        ),
        PathProblemKind::NotAFolder => (
            EXIT_USAGE,
            "not_a_folder",
            tr!("brulion::cli", "%1 is a file, not a folder", name),
        ),
        PathProblemKind::FolderExists
        | PathProblemKind::PageExists
        | PathProblemKind::FileExists => (
            EXIT_CONFLICT,
            "target_exists",
            tr!("brulion::cli", "%1 already exists there", name),
        ),
        PathProblemKind::Failed => (EXIT_INTERNAL, "io_error", p.detail.clone()),
    };
    CliError::new(exit, code, message).with_details(details)
}

/// `QJsonValue::fromVariant` of a frontmatter or extension value.
pub(crate) fn variant_json(v: &Variant) -> Value {
    match v {
        Variant::Null => Value::Null,
        Variant::Bool(b) => Value::Bool(*b),
        Variant::Int(n) => Value::Integer(*n),
        Variant::Double(d) => Value::Double(*d),
        Variant::String(s) => Value::from(s.as_str()),
        Variant::StringList(list) => {
            Value::Array(list.iter().map(|s| Value::from(s.as_str())).collect())
        }
        Variant::List(list) => Value::Array(list.iter().map(variant_json).collect()),
        Variant::Map(map) => Value::Object(variant_map_json(map)),
        Variant::Date(d) => Value::from(iso_date(*d)),
        Variant::DateTime(_) => Value::from(v.to_qstring()),
    }
}

/// `QJsonObject::fromVariantMap`.
pub(crate) fn variant_map_json(map: &VariantMap) -> Object {
    let mut o = Object::new();
    for (key, value) in map {
        o.insert(key.as_str(), variant_json(value));
    }
    o
}

/// A list from a Luau extension (an empty Luau table crosses as an empty map, which becomes `[]`).
pub(crate) fn variant_array_json(value: &Variant) -> Vec<Value> {
    match value {
        Variant::List(items) => items.iter().map(variant_json).collect(),
        Variant::StringList(items) => items.iter().map(|s| Value::from(s.as_str())).collect(),
        _ => Vec::new(),
    }
}

/// `QJsonValue::toVariant`.
pub(crate) fn json_to_variant(value: &Value) -> Variant {
    match value {
        Value::Null | Value::Undefined => Variant::Null,
        Value::Bool(b) => Variant::Bool(*b),
        Value::Integer(i) => Variant::Int(*i),
        Value::Double(d) => Variant::Double(*d),
        Value::String(s) => Variant::String(s.as_str().to_owned()),
        Value::Array(items) => Variant::List(items.iter().map(json_to_variant).collect()),
        Value::Object(object) => Variant::Map(json_object_to_variant_map(object)),
    }
}

/// `QJsonObject::toVariantMap`.
pub(crate) fn json_object_to_variant_map(object: &Object) -> VariantMap {
    object
        .iter()
        .map(|(k, v)| (k.as_str().to_owned(), json_to_variant(v)))
        .collect()
}

/// Turns a [`CliError`] directly into a failed [`CommandResult`].
pub(crate) fn fail_with(error: CliError) -> CommandResult {
    CommandResult::failure(error)
}

/// Dry-run [`HostOptions`] for running an extension over a notebook with the run's clock and
/// language.
pub(crate) fn extension_host_options(call: &Call<'_>) -> HostOptions {
    let now = call.ctx.now().datetime;
    let language = call.ctx.language();
    HostOptions {
        now: Some(Rc::new(move || now)),
        language: language.clone(),
        ui_language: language,
        dry_run: true,
        ..HostOptions::default()
    }
}

/// Writes every dry-run change through [`Call::edit`] (lock, `--dry-run`, `--diff`, concurrent
/// change check); `None` with `call.error` when one failed.
pub(crate) fn write_dry_changes(call: &mut Call<'_>, writes: &[DryWrite]) -> Option<Vec<Value>> {
    if call.nb().is_none() {
        return None;
    }
    let mut out = Vec::new();
    for w in writes {
        let options = WriteOptions {
            may_create: !w.existed,
            ..WriteOptions::default()
        };
        let written = call.edit(&w.path, options, &mut |content, _exists, diag| {
            if w.existed && content != w.before {
                let mut details = Object::new();
                details.insert("path", w.path.as_str());
                diag.set_error(
                    EXIT_CONFLICT,
                    "concurrent_change",
                    &tr!(
                        "brulion::cli",
                        "%1 kept changing while it was written (another program writes it): try again",
                        w.path
                    ),
                    details,
                );
                return None;
            }
            Some(w.after.clone())
        })?;
        out.push(Value::Object(call.write_json(&written)));
    }
    Some(out)
}

/// A block's text as the body of a new list item: no marker, continuation lines unindented.
fn item_body(block: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for (i, line) in block.split('\n').enumerate() {
        if i == 0 {
            out.push(strip_list_marker(line));
        } else if let Some(rest) = line.strip_prefix("  ") {
            out.push(rest);
        } else {
            out.push(line);
        }
    }
    out.join("\n")
}

/// `^([-*+]|\d+[.)])[ \t]+` removed from the start of `line`.
fn strip_list_marker(line: &str) -> &str {
    let bytes = line.as_bytes();
    let marker = match bytes.first() {
        Some(b'-' | b'*' | b'+') => 1,
        _ => {
            let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
            if digits > 0 && matches!(bytes.get(digits), Some(b'.' | b')')) {
                digits + 1
            } else {
                return line;
            }
        }
    };
    let rest = &line[marker..];
    let blank = rest.trim_start_matches([' ', '\t']);
    if blank.len() == rest.len() {
        return line;
    }
    blank
}

/// The block `block` (`block_from_text`) placed under a heading ("## Zakupy", "Zakupy") or a
/// block ("^id", "((id))") of `content`: as the last item of the heading's section, or the last
/// child of the block. Returns the new text and the new block's first line; the error when the
/// heading or block is not there.
pub(crate) fn insert_under(
    content: &str,
    raw_under: &str,
    block: &str,
) -> Result<(String, i64), CliError> {
    let mut doc = BlockDocument::new(content);
    let under = trimmed(raw_under);
    let mut target: Option<usize> = None;
    if under.starts_with('^') || under.starts_with("((") {
        // A malformed ref ("((id" without its "))" reads as a page name) has no block id: it must
        // not match the blocks without one.
        if let Some(item) = parse_item_ref(under)
            && item.has_block()
        {
            for i in 0..doc.count() {
                if doc.at(i).block_id == item.block_id {
                    target = Some(i);
                }
            }
        }
    } else {
        let mut headings: Vec<Heading> = Vec::new();
        let mut rows: Vec<usize> = Vec::new();
        for i in 0..doc.count() {
            let e = doc.at(i);
            if e.heading_level > 0 {
                headings.push(Heading {
                    level: e.heading_level,
                    text: e.body.split('\n').next().unwrap_or("").to_owned(),
                    line: e.line,
                });
                rows.push(i);
            }
        }
        let fragment = trimmed(under.trim_start_matches('#'));
        target = find_heading(&headings, fragment).map(|h| rows[h]);
    }
    let Some(target) = target else {
        let mut details = Object::new();
        details.insert("under", under);
        return Err(CliError::new(
            EXIT_NOT_FOUND,
            "under_not_found",
            tr!("brulion::cli", "No heading or block %1 in the page", under),
        )
        .with_details(details));
    };
    let (heading_level, no_prefix, kind, depth_of) = {
        let entry = doc.at(target);
        (
            entry.heading_level,
            entry.prefix.is_empty(),
            entry.kind,
            entry.depth,
        )
    };
    let mut after = target;
    let mut depth = 0;
    if heading_level > 0 && no_prefix {
        // A heading: the end of its section (before the next heading of its level or higher).
        after = doc.count() - 1;
        for i in target + 1..doc.count() {
            let e = doc.at(i);
            if e.heading_level > 0 && e.prefix.is_empty() && e.heading_level <= heading_level {
                after = i - 1;
                break;
            }
        }
    } else if kind == BlockKind::ListItem {
        after = doc.subtree_range(target).map_or(target, |r| r.last()); // the block's last child
        depth = depth_of + 1;
    }
    let edit = doc.insert_after(Some(after), &item_body(block), depth, true);
    let inserted = edit
        .focus
        .map_or(-1, |f| i64::try_from(doc.at(f).line).unwrap_or(-1));
    Ok((doc.to_string(), inserted))
}

/// Write options for an edit of `path` that may create it: a missing daily note starts from the
/// journal template filled in for its day — as `ensure_journal`, and so the app, creates it — in
/// a real run and a dry run alike (the dry run's diff is what gets written); a missing weekly or
/// monthly note from its period's template likewise. Other pages must exist.
pub(crate) fn creating_journal(call: &mut Call<'_>, path: &str) -> WriteOptions {
    let mut options = WriteOptions::default();
    let now = call.ctx.now();
    let locale = call.ctx.locale();
    let Some(nb) = call.nb() else {
        return options;
    };
    let vault = nb.vault();
    let day = journal_date_from_path(path, &dialect_config(vault.config()));
    // A weekly or monthly note is created from its own template (periodicnotes).
    let period = if day.is_none() {
        periodic_note_from_path(path, &vault.config().periodic())
    } else {
        None
    };
    if day.is_none() && period.is_none() {
        return options;
    }
    options.may_create = true;
    if !is_file_on_disk(vault, path) {
        options.initial_text = match (day, period) {
            (Some(day), _) => new_journal_text(vault, day, &now, locale),
            (None, Some(p)) => new_periodic_text(vault, p.period, p.start, &now, locale),
            (None, None) => String::new(),
        };
    }
    options
}

/// The first line of `block` appended at the end of `after` (`append_block`).
pub(crate) fn appended_line(after: &str, block: &str) -> i64 {
    let lines = split_lines(after);
    let mut last = i64::try_from(lines.len()).unwrap_or(0) - 1;
    if last > 0
        && let Some(final_line) = lines.last()
        && final_line.text.is_empty()
        && final_line.eol.is_none()
    {
        last -= 1;
    }
    last - i64::try_from(block.matches('\n').count()).unwrap_or(0)
}

/// The text of `content`'s 0-based line `line` ("" when out of range).
pub(crate) fn line_text(content: &str, line: i64) -> String {
    let lines = split_lines(content);
    match usize::try_from(line) {
        Ok(l) if l < lines.len() => lines[l].text.to_owned(),
        _ => String::new(),
    }
}

/// A note's current text by path: the index's, else the vault's.
pub(crate) fn note_text(vault: &mut Vault, index: &VaultIndex, path: &str) -> String {
    if let Some(indexed) = index.content(path) {
        return indexed.to_string();
    }
    vault.read_text(path).unwrap_or_default()
}

/// Links and tags naming `path` (the merged backlinks of the app's "Backlinks"): `[{kind: "link" |
/// "tag", path, title, line, text, blockId?, journal, tag?, ref?}]`.
pub(crate) fn backlinks_json(vault: &mut Vault, index: &VaultIndex, path: &str) -> Vec<Value> {
    let config = index.config();
    // {kind, path, title, journal, text, blockId?} of a mention in the note at `p`, with the block
    // `block_index` of that note it is in: the object and the block's line.
    let mention = |kind: &str, p: &str, block_index: Option<usize>| -> (Object, Option<usize>) {
        let note = index.note(p);
        let block = note.and_then(|n| block_index.and_then(|b| n.blocks.get(b)));
        let day = journal_date_from_path(p, config);
        let mut o = Object::new();
        o.insert("kind", kind);
        o.insert("path", p);
        o.insert(
            "title",
            note.map_or_else(|| paths::page_title(p).to_owned(), |n| n.title.clone()),
        );
        o.insert("journal", day.map(iso_date).unwrap_or_default());
        o.insert(
            "text",
            block.map_or_else(String::new, |b| brulion_qt::simplified(&b.text)),
        );
        if let Some(b) = block
            && !b.id.is_empty()
        {
            o.insert("blockId", b.id.as_str());
        }
        (o, block.map(|b| b.line))
    };
    let mut out = Vec::new();
    for b in index.backlinks(path) {
        let (mut o, _) = mention("link", &b.path, b.block);
        let line = i64::try_from(b.link.line).unwrap_or(-1);
        o.insert("line", line);
        let text = note_text(vault, index, &b.path);
        o.insert("ref", line_ref(&b.path, &text, line));
        out.push(Value::Object(o));
    }
    for t in index.tag_references(path) {
        let (mut o, block_line) = mention("tag", &t.path, t.block);
        o.insert("tag", t.tag.as_str());
        o.insert(
            "line",
            block_line.map_or(-1, |l| i64::try_from(l).unwrap_or(-1)),
        );
        if let Some(l) = block_line {
            let text = note_text(vault, index, &t.path);
            o.insert(
                "ref",
                line_ref(&t.path, &text, i64::try_from(l).unwrap_or(-1)),
            );
        }
        out.push(Value::Object(o));
    }
    out
}

/// "ref" (line ref) added to every item of a query result's items/groups that has a path and
/// line.
pub(crate) fn add_refs(vault: &mut Vault, index: &VaultIndex, result: &mut Object) {
    let mut with_refs = |items: &Value| -> Vec<Value> {
        let mut out = Vec::new();
        for item in items.as_array().map(Vec::as_slice).unwrap_or_default() {
            let mut o = item.as_object().cloned().unwrap_or_else(Object::new);
            let path = o.value("path").to_qstring();
            let line = i64::from(o.value("line").to_int_or(-1));
            if !path.is_empty() && line >= 0 && !o.value("raw").to_qstring().is_empty() {
                let text = note_text(vault, index, &path);
                o.insert("ref", line_ref(&path, &text, line));
            }
            out.push(Value::Object(o));
        }
        out
    };
    let items = with_refs(result.value("items"));
    result.insert("items", items);
    let mut groups = Vec::new();
    for group in result
        .value("groups")
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let mut g = group.as_object().cloned().unwrap_or_else(Object::new);
        let items = with_refs(g.value("items"));
        g.insert("items", items);
        groups.push(Value::Object(g));
    }
    result.insert("groups", groups);
}

/// One line of a task as given: line breaks become one space, a list marker and a checkbox in
/// front go (`cleanItemText`).
pub(crate) fn clean_item_text(text: &str) -> String {
    // `\s*[\r\n]+\s*` → " " (PCRE's `\s` without Unicode: ASCII white space).
    let ascii_space = |c: char| matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r');
    let mut joined = String::with_capacity(text.len());
    let mut run = String::new();
    for c in text.chars() {
        if ascii_space(c) {
            run.push(c);
            continue;
        }
        flush_space(&mut joined, &mut run);
        joined.push(c);
    }
    flush_space(&mut joined, &mut run);
    let t = trimmed(&joined);
    // `^\s*(?:[-*+]|\d+[.)])\s+`
    let bytes = t.as_bytes();
    let marker = match bytes.first() {
        Some(b'-' | b'*' | b'+') => 1,
        _ => {
            let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
            if digits > 0 && matches!(bytes.get(digits), Some(b'.' | b')')) {
                digits + 1
            } else {
                0
            }
        }
    };
    let mut rest = t;
    if marker > 0 {
        let after = &t[marker..];
        let blank = after.trim_start_matches(ascii_space);
        if blank.len() < after.len() {
            rest = blank;
        }
    }
    // `^\[[ xX/>\-]\]\s*`
    let b = rest.as_bytes();
    if b.len() >= 3
        && b[0] == b'['
        && matches!(b[1], b' ' | b'x' | b'X' | b'/' | b'>' | b'-')
        && b[2] == b']'
    {
        rest = rest[3..].trim_start_matches(ascii_space);
    }
    trimmed(rest).to_owned()
}

/// A run of white space inside a text: a run with a line break is one space, another stays.
fn flush_space(out: &mut String, run: &mut String) {
    if run.contains(['\r', '\n']) {
        out.push(' ');
    } else {
        out.push_str(run);
    }
    run.clear();
}

/// The vault and the index of the opened notebook, or the error recorded in the call.
pub(crate) fn parts<'a>(call: &'a mut Call<'_>) -> Option<(&'a mut Vault, &'a mut VaultIndex)> {
    call.nb().map(Notebook::vault_and_index)
}

/// A count for the JSON (`int`).
pub(crate) fn int(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// A message of a core crate (`Tr`: its source text and arguments) as the interface's language
/// has it.
pub(crate) fn message_text(message: &brulion_index::Tr) -> String {
    let args: Vec<&dyn std::fmt::Display> = message
        .args
        .iter()
        .map(|a| a as &dyn std::fmt::Display)
        .collect();
    brulion_tr::arg(
        &brulion_tr::translate(message.context, message.source, ""),
        &args,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_text_is_one_clean_line() {
        let rows = [
            ("- [ ] Kupić mleko", "Kupić mleko"),
            ("  1. zadanie  ", "zadanie"),
            ("a\n  b", "a b"),
            ("[x] zrobione", "zrobione"),
            ("- [/] w toku", "w toku"),
            ("-x", "-x"),
            ("* żółw\r\nzażółć", "żółw zażółć"),
            ("2) drugie\n\n\ntrzecie", "drugie trzecie"),
            ("", ""),
            ("   ", ""),
        ];
        for (input, want) in rows {
            assert_eq!(clean_item_text(input), want, "{input:?}");
        }
    }

    #[test]
    fn list_markers_are_stripped_from_the_first_line_only() {
        let rows = [
            ("- a", "a"),
            ("*   b", "b"),
            ("+\tc", "c"),
            ("12. d", "d"),
            ("3) e", "e"),
            ("-f", "-f"),
            ("1.g", "1.g"),
            ("plain", "plain"),
            ("  - nested", "  - nested"),
        ];
        for (input, want) in rows {
            assert_eq!(strip_list_marker(input), want, "{input:?}");
        }
        assert_eq!(item_body("- a\n  b\n  c"), "a\nb\nc");
        assert_eq!(item_body("zażółć\n  gęślą\n jaźń"), "zażółć\ngęślą\n jaźń");
    }

    #[test]
    fn a_block_goes_under_a_heading_or_a_block() {
        let page = "# Dom\n## Zakupy\n- farba\n## Plan\n- [ ] malowanie\n";
        let (text, line) = insert_under(page, "## Zakupy", "pędzel").expect("a heading");
        assert_eq!(
            text,
            "# Dom\n## Zakupy\n- farba\n- pędzel\n\n## Plan\n- [ ] malowanie\n"
        );
        assert_eq!(line, 3);
        // The heading as plain words, and the last section runs to the end.
        let (text, _) = insert_under(page, "plan", "x").expect("a heading");
        assert!(text.ends_with("x\n"), "{text:?}");
        let error = insert_under(page, "## Brak", "x").expect_err("no such heading");
        assert_eq!((error.exit, error.code.as_str()), (3, "under_not_found"));
        let list = "- rodzic ^p1\n  - dziecko\n- inny\n";
        let (text, line) = insert_under(list, "^p1", "nowe").expect("a block");
        assert_eq!(text, "- rodzic ^p1\n  - dziecko\n  - nowe\n- inny\n");
        assert_eq!(line, 2);
        // A malformed ref is no block.
        assert!(insert_under(list, "((p1", "x").is_err());
        assert!(insert_under(list, "^nie-ma", "x").is_err());
    }

    #[test]
    fn lines_of_a_page() {
        assert_eq!(appended_line("- a\n- b\n", "- b"), 1);
        assert_eq!(appended_line("- a\n- x\n  y\n", "- x\n  y"), 1);
        assert_eq!(appended_line("- a", "- a"), 0);
        assert_eq!(line_text("a\nżółw\n", 1), "żółw");
        assert_eq!(line_text("a\nb\n", 5), "");
        assert_eq!(line_text("a\nb\n", -1), "");
    }

    #[test]
    fn frontmatter_values_as_json() {
        use std::collections::BTreeMap;
        let mut map = BTreeMap::new();
        map.insert("a".to_owned(), Variant::Int(1));
        map.insert(
            "b".to_owned(),
            Variant::StringList(vec!["x".into(), "ż".into()]),
        );
        let rows: Vec<(Variant, Value)> = vec![
            (Variant::Null, Value::Null),
            (Variant::Bool(true), Value::Bool(true)),
            (Variant::Int(5), Value::Integer(5)),
            (Variant::Double(1.5), Value::Double(1.5)),
            (Variant::String("żółw".into()), Value::from("żółw")),
            (
                Variant::StringList(vec!["a".into(), "b".into()]),
                Value::Array(vec![Value::from("a"), Value::from("b")]),
            ),
            (
                Variant::List(vec![Variant::Int(1), Variant::Null]),
                Value::Array(vec![Value::Integer(1), Value::Null]),
            ),
        ];
        for (variant, want) in rows {
            assert_eq!(variant_json(&variant), want, "{variant:?}");
        }
        let json = variant_json(&Variant::Map(map));
        assert_eq!(json.get("a"), &Value::Integer(1));
        assert_eq!(json.get("b").as_array().map(Vec::len), Some(2));
    }

    #[test]
    fn problems_become_errors() {
        let rows = [
            (PathProblemKind::Missing, 3, "not_found"),
            (PathProblemKind::NoName, 2, "name_required"),
            (PathProblemKind::IntoItself, 2, "into_itself"),
            (PathProblemKind::HiddenPath, 2, "hidden_name"),
            (PathProblemKind::HiddenFolder, 2, "hidden_name"),
            (PathProblemKind::NotAFolder, 2, "not_a_folder"),
            (PathProblemKind::FolderExists, 4, "target_exists"),
            (PathProblemKind::PageExists, 4, "target_exists"),
            (PathProblemKind::FileExists, 4, "target_exists"),
            (PathProblemKind::Failed, 1, "io_error"),
        ];
        for (kind, exit, code) in rows {
            let error = problem_error(&PathProblem {
                kind,
                name: "Żółw".to_owned(),
                detail: "disk".to_owned(),
            });
            assert_eq!((error.exit, error.code.as_str()), (exit, code), "{kind:?}");
            assert_eq!(error.details.value("name").to_qstring(), "Żółw");
        }
        let missing = problem_error(&PathProblem {
            kind: PathProblemKind::Missing,
            name: "Dom".to_owned(),
            detail: String::new(),
        });
        assert_eq!(missing.message, "Dom does not exist");
    }
}
