//! Tools (`commands_tools.cpp`): `date parse` and `calc` (they need no notebook), `calc page`,
//! `block link` and `history list|show|restore`.

use std::collections::HashSet;
use std::sync::Arc;

use brulion_calc::{
    CalcLineResult, Scope, evaluate_calc, evaluate_inline, find_calc_blocks, page_scope,
};
use brulion_dates::{clock_time, format_human, iso_date, parse_natural_date, strip_natural_date};
use brulion_notebook::{
    ResolvedStatus, WriteOptions, block_links, content_hash, dialect_config, format_ref,
    looks_like_item_ref, page_link_target_in, resolve,
};
use brulion_qtjson::{Object, Value};
use brulion_text_offsets::utf16_offset;
use brulion_tr::tr;
use brulion_vault::History;
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::commands::common::{int, parts};
use crate::context::Call;
use crate::notes::trimmed;
use crate::types::{
    CommandResult, EXIT_CONFLICT, EXIT_NOT_FOUND, EXIT_PARSE, EXIT_UNAVAILABLE, EXIT_USAGE,
};

fn calc_line_json(r: &CalcLineResult, line_offset: i64) -> Value {
    let mut o = Object::new();
    o.insert("line", r.line as i64 + line_offset);
    o.insert("input", r.input.as_str());
    o.insert("value", r.value.as_str());
    if r.has_error() {
        o.insert("error", r.error.as_str());
    }
    if !r.assigned.is_empty() {
        o.insert("assigned", r.assigned.as_str());
    }
    if !r.label.is_empty() {
        o.insert("label", r.label.as_str());
    }
    if let Some(numeric) = r.numeric {
        o.insert("numeric", numeric);
    }
    Value::Object(o)
}

/// A calculation's non-empty lines appended to `lines` (JSON) and `text`; true when one has an
/// error.
pub(super) fn append_calc_lines(
    results: &[CalcLineResult],
    line_offset: i64,
    lines: &mut Vec<Value>,
    text: &mut String,
) -> bool {
    let mut errors = false;
    for r in results {
        if r.input.trim().is_empty() {
            continue;
        }
        lines.push(calc_line_json(r, line_offset));
        errors = errors || r.has_error();
        text.push_str(&r.input);
        text.push_str("  =  ");
        if r.has_error() {
            text.push_str(&tr!("brulion::cli", "error: %1", r.error));
        } else {
            text.push_str(&r.value);
        }
        text.push('\n');
    }
    errors
}

/// `date parse <phrase>`: understands a date phrase as Brulion does.
pub fn date_parse(call: &mut Call<'_>) -> CommandResult {
    let phrase = call.str("phrase");
    let now = call.ctx.now();
    let locale = call.ctx.locale();
    let Some(found) = parse_natural_date(&phrase, &now, call.ctx.week_start(), locale) else {
        let mut details = Object::new();
        details.insert("found", false);
        details.insert("phrase", phrase.as_str());
        return call.fail(
            EXIT_PARSE,
            "date_not_understood",
            &tr!("brulion::cli", "No date in: %1", phrase),
            details,
        );
    };
    let spec = found.spec;
    let date = iso_date(spec.date);
    let time = spec.time.map(clock_time).unwrap_or_default();
    // The positions the C++ gives are UTF-16 units (R5: Rust's are bytes; converted here, where
    // they leave the program).
    let start = utf16_offset(&phrase, found.start);
    let end = utf16_offset(&phrase, found.end());
    let matched_text = phrase.get(found.range()).unwrap_or_default();
    let mut matched = Object::new();
    matched.insert("start", start as i64);
    matched.insert("length", (end - start) as i64);
    matched.insert("text", matched_text);
    let past = match spec.time {
        Some(t) => DateTime::from_parts(spec.date, t) < now.datetime,
        None => spec.date < now.date(),
    };
    let mut o = Object::new();
    o.insert("found", true);
    o.insert("date", date.as_str());
    o.insert("time", time.as_str());
    o.insert("spec", spec.to_string());
    o.insert(
        "iso",
        if spec.time.is_some() {
            format!("{date}T{time}")
        } else {
            date.clone()
        },
    );
    o.insert("human", format_human(&spec, locale, Some(now.date())));
    o.insert("past", past);
    o.insert("matched", matched);
    o.insert(
        "rest",
        strip_natural_date(&phrase, &found).trim().to_owned(),
    );
    call.ok(o, &spec.to_string())
}

/// `calc <expression>`: Brulion's calculator.
pub fn calc_eval(call: &mut Call<'_>) -> CommandResult {
    let source = call.text("expression");
    if source.trim().is_empty() {
        return call.fail(
            EXIT_USAGE,
            "text_required",
            &tr!("brulion::cli", "What to calculate?"),
            Object::new(),
        );
    }
    let mut scope = Scope::default();
    let mut lines: Vec<Value> = Vec::new();
    let mut text = String::new();
    let results = evaluate_calc(&source, &mut scope, call.ctx.locale());
    let errors = append_calc_lines(&results, 0, &mut lines, &mut text);
    let last = lines
        .last()
        .map(|l| l.get("value").clone())
        .unwrap_or(Value::Null);
    let mut o = Object::new();
    o.insert("lines", lines);
    o.insert("value", last);
    if errors {
        return call.fail(
            EXIT_PARSE,
            "calc_error",
            &tr!("brulion::cli", "The calculation has errors"),
            o,
        );
    }
    call.ok(o, &text)
}

/// The positions of the `` `=expression` `` code spans of `line` (`` `=([^`\n]+)` ``): each
/// expression, in order, without the marks.
fn inline_calculations(line: &str) -> Vec<&str> {
    let bytes = line.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at + 1 < bytes.len() {
        if bytes[at] == b'`' && bytes[at + 1] == b'=' {
            let start = at + 2;
            let mut end = start;
            while end < bytes.len() && bytes[end] != b'`' && bytes[end] != b'\n' {
                end += 1;
            }
            if end > start && end < bytes.len() && bytes[end] == b'`' {
                found.push(&line[start..end]);
                at = end + 1;
                continue;
            }
        }
        at += 1;
    }
    found
}

/// `calc page <ref>`: the results of a page's calc blocks and inline `= …` calculations.
pub fn calc_page(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("ref");
    let Some(page) = call.page(&raw, true) else {
        return call.failed();
    };
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let content = nb.read(&page.path).text;
    let locale = call.ctx.locale();
    let mut blocks: Vec<Value> = Vec::new();
    let mut text = String::new();
    for b in find_calc_blocks(&content) {
        // What is defined above the block.
        let mut scope = page_scope(&content, Some(b.start_line), locale);
        let mut lines: Vec<Value> = Vec::new();
        let results = evaluate_calc(&b.source, &mut scope, locale);
        append_calc_lines(&results, int(b.content_start_line), &mut lines, &mut text);
        let mut o = Object::new();
        o.insert("startLine", int(b.start_line));
        o.insert("endLine", int(b.end_line));
        o.insert("lines", lines);
        blocks.push(Value::Object(o));
    }
    // Inline calculations: `= expression` code spans.
    let mut inlines: Vec<Value> = Vec::new();
    let unified = content.replace("\r\n", "\n");
    for (i, line) in unified.split('\n').enumerate() {
        for expression in inline_calculations(line) {
            let r = evaluate_inline(expression, &page_scope(&content, Some(i), locale), locale);
            let mut o = Object::new();
            o.insert("line", int(i));
            o.insert("expression", expression.trim());
            o.insert("value", r.value.as_str());
            if r.has_error() {
                o.insert("error", r.error.as_str());
            }
            inlines.push(Value::Object(o));
        }
    }
    let mut o = Object::new();
    o.insert("path", page.path.as_str());
    o.insert("blocks", blocks);
    o.insert("inline", inlines);
    call.ok(o, &text)
}

/// `block link <ref>`: the links to a block, adding its id when it has none.
pub fn block_link(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("ref");
    let Some(page) = call.page(&raw, true) else {
        return call.failed();
    };
    let Some(mut item) = page.item else {
        return call.fail(
            EXIT_USAGE,
            "item_ref_required",
            &tr!(
                "brulion::cli",
                "Point at a block: Dom.md#L12@hash (from page read --blocks) or ^id"
            ),
            Object::new(),
        );
    };
    item.page = page.path.clone();
    // Any block of the notebook with that id counts: a new id avoids them all.
    let (config, page_target, taken) = {
        let Some((vault, index)) = parts(call) else {
            return call.failed();
        };
        let config = dialect_config(vault.config());
        let page_target = page_link_target_in(&page.path, &config, Some(&*index));
        let mut taken: HashSet<String> = HashSet::new();
        for path in index.paths().iter() {
            if let Some(note) = index.note(path) {
                taken.extend(note.block_ids.keys().cloned());
            }
        }
        (config, page_target, taken)
    };
    let zone = TimeZone::system();
    let mut ref_details = Object::new();
    ref_details.insert("ref", format_ref(&item));
    let mut links = None;
    let written = call.edit(
        &page.path,
        WriteOptions::default(),
        &mut |content, _exists, diag| {
            let line = resolve(content, &item, &config, &zone);
            let found = match (line.status, line.line) {
                (ResolvedStatus::Stale, _) => {
                    diag.set_error(
                        EXIT_CONFLICT,
                        "stale_ref",
                        &tr!(
                            "brulion::cli",
                            "The line changed since the ref was taken: read the page again"
                        ),
                        ref_details.clone(),
                    );
                    return None;
                }
                (ResolvedStatus::Ok | ResolvedStatus::Moved, Some(line)) => line,
                _ => {
                    diag.set_error(
                        EXIT_NOT_FOUND,
                        "line_not_found",
                        &tr!("brulion::cli", "No such line or block"),
                        ref_details.clone(),
                    );
                    return None;
                }
            };
            let is_taken = |id: &str| taken.contains(id);
            let Some(made) = block_links(content, found, &page_target, Some(&is_taken)) else {
                diag.set_error(
                    EXIT_CONFLICT,
                    "no_block",
                    &tr!("brulion::cli", "That line is no block that can carry an id"),
                    ref_details.clone(),
                );
                return None;
            };
            let next = made.content.clone();
            links = Some(made);
            Some(next)
        },
    );
    let (Some(written), Some(links)) = (written, links) else {
        return call.failed();
    };
    let mut o = call.write_json(&written);
    o.insert("id", links.id.as_str());
    o.insert("added", links.added);
    o.insert("line", int(links.line));
    o.insert("ref", links.ref_text.as_str());
    o.insert("wikiLink", links.wiki_link.as_str());
    o.insert("embed", links.embed.as_str());
    if !links.heading_link.is_empty() {
        o.insert("headingLink", links.heading_link.as_str());
    }
    call.ok(o, &format!("{}\n{}\n", links.ref_text, links.wiki_link))
}

/// The version history of this device, or the error that there is none.
fn history(call: &mut Call<'_>) -> Option<Arc<History>> {
    let found = call.nb()?.vault().history().cloned();
    if found.is_none() {
        call.set_error(
            EXIT_UNAVAILABLE,
            "no_history",
            &tr!(
                "brulion::cli",
                "No version history here (--no-history, or no device state folder)"
            ),
            Object::new(),
        );
    }
    found
}

/// The page whose versions are meant: a path ending in ".md" as it is (also a deleted page), else
/// a page ref.
fn history_target(call: &mut Call<'_>, raw: &str) -> Option<String> {
    let t = trimmed(raw);
    let bytes = t.as_bytes();
    let markdown = bytes.len() >= 3 && bytes[bytes.len() - 3..].eq_ignore_ascii_case(b".md");
    if markdown && !looks_like_item_ref(t) {
        let path = call.vault_path(t)?;
        return Some(call.nb()?.vault().existing_case(&path));
    }
    Some(call.page(t, false)?.path)
}

/// `QDateTime::toLocalTime().toString("yyyy-MM-dd HH:mm:ss")` of milliseconds since the epoch.
fn local_stamp(ms: i64) -> String {
    let Ok(at) = Timestamp::from_millisecond(ms) else {
        return String::new();
    };
    let t = at.to_zoned_datetime(TimeZone::system()).datetime();
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.year(),
        t.month(),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

/// `history list <ref>`: the versions of a page kept on this device.
pub fn history_list(call: &mut Call<'_>) -> CommandResult {
    let Some(h) = history(call) else {
        return call.failed();
    };
    let raw = call.str("ref");
    let Some(target) = history_target(call, &raw) else {
        return call.failed();
    };
    let mut versions: Vec<Value> = Vec::new();
    let mut text = String::new();
    for e in h.list(&target) {
        let time = local_stamp(e.time_ms);
        let mut o = Object::new();
        o.insert("id", e.id.as_str());
        o.insert("time", time.as_str());
        o.insert("size", e.size);
        o.insert("reason", e.reason.as_str());
        versions.push(Value::Object(o));
        text.push_str(&format!("{}  {}  {}\n", e.id, time, e.reason));
    }
    let mut o = Object::new();
    o.insert("path", target.as_str());
    o.insert("versions", versions);
    call.ok(o, &text)
}

/// The error of a version that is not there.
fn version_not_found(call: &Call<'_>, id: &str) -> CommandResult {
    let mut details = Object::new();
    details.insert("id", id);
    call.fail(
        EXIT_NOT_FOUND,
        "version_not_found",
        &tr!("brulion::cli", "No version %1", id),
        details,
    )
}

/// `history show <id>`: the text of a version.
pub fn history_show(call: &mut Call<'_>) -> CommandResult {
    let Some(h) = history(call) else {
        return call.failed();
    };
    let id = trimmed(&call.str("id")).to_owned();
    let Some(bytes) = h.read_bytes(&id) else {
        return version_not_found(call, &id);
    };
    let content = h.read(&id).unwrap_or_default();
    let mut o = Object::new();
    o.insert("id", id.as_str());
    o.insert("size", int(bytes.len()));
    o.insert("hash", content_hash(&bytes));
    o.insert("content", content.as_str());
    call.ok(o, &content)
}

/// `history restore <ref> <id>`: a version written back (the current text is kept as a version
/// first).
pub fn history_restore(call: &mut Call<'_>) -> CommandResult {
    let Some(h) = history(call) else {
        return call.failed();
    };
    let raw = call.str("ref");
    let Some(target) = history_target(call, &raw) else {
        return call.failed();
    };
    let id = trimmed(&call.str("id")).to_owned();
    let Some(text) = h.read(&id) else {
        return version_not_found(call, &id);
    };
    // The version must belong to the page (ids are unique, so this is cheap to check).
    if !h.list(&target).iter().any(|e| e.id == id) {
        return call.fail(
            EXIT_CONFLICT,
            "version_of_another_page",
            &tr!(
                "brulion::cli",
                "Version %1 is not one of %2 (history list shows them)",
                id,
                target
            ),
            Object::new(),
        );
    }
    let options = WriteOptions {
        may_create: true, // a deleted page comes back
        ..WriteOptions::default()
    };
    let written = call.edit(&target, options, &mut |_current, _exists, _diag| {
        Some(text.clone())
    });
    let Some(written) = written else {
        return call.failed();
    };
    let mut o = call.write_json(&written);
    o.insert("restored", id.as_str());
    call.ok(o, "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_calculations_are_code_spans_that_start_with_an_equals_sign() {
        let rows: [(&str, Vec<&str>); 10] = [
            ("`=1+2`", vec!["1+2"]),
            ("a `=x` b `=y z`", vec!["x", "y z"]),
            ("`=`", vec![]),
            ("``=1``", vec!["1"]),
            ("`=a", vec![]),
            ("`= ż`", vec![" ż"]),
            ("`=1` `=2`", vec!["1", "2"]),
            ("`=1`=2`", vec!["1"]),
            ("`x=1`", vec![]),
            ("zażółć `=2 zł * 3` gęślą", vec!["2 zł * 3"]),
        ];
        for (line, want) in rows {
            assert_eq!(inline_calculations(line), want, "{line:?}");
        }
    }

    #[test]
    fn a_version_time_is_the_local_wall_clock() {
        // The stamp has the shape the C++'s "yyyy-MM-dd HH:mm:ss" has, whatever the zone.
        let stamp = local_stamp(1_760_437_800_000);
        assert_eq!(stamp.len(), 19, "{stamp}");
        assert_eq!(&stamp[4..5], "-");
        assert_eq!(&stamp[10..11], " ");
        assert_eq!(&stamp[13..14], ":");
    }
}
