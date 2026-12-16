//! Text slicing, paging, long-page excerpting, search-hit context, query rewriting,
//! reminder rewriting, and unmade-claim detection for the AI assistant.

use std::collections::{BTreeMap, HashSet};

use brulion_plugin_sdk::prelude::*;

use crate::chat::{Session, TaskChanged};
use crate::i18n::{
    Interface, MAX_CONTEXT_LINE, MAX_NAMED_PAGES, MAX_PREVIEW, MAX_PREVIEW_LINES, MAX_SCAN_BYTES,
    MAX_SCANNED, NEXT_LINES, OTHER_LINES, SHORT_PAGE_BYTES, SHORT_PAGE_LINES, field_str, fold,
    parse_number, val_to_str,
};

// ---- UTF-8 slicing, paging, preview, page text -----------------------------------------------

/// Returns the longest UTF-8 prefix of `s` with byte length `<= max_bytes`.
pub fn whole(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut stop = max_bytes;
    while stop > 0 && !s.is_char_boundary(stop) {
        stop -= 1;
    }
    &s[..stop]
}

pub fn cut(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    format!("{}\n…", whole(s, max_bytes))
}

/// Cuts a tool result for an on-device model, reporting remaining characters and how to continue.
pub fn cut_paged(s: &str, max_bytes: usize, tool: &str, input: &Value) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let kept = whole(s, max_bytes);
    let shown = kept.chars().count();
    let left = s.chars().count().saturating_sub(shown);
    if tool == "read_page" && input.is_object() {
        let from = input
            .get("from")
            .and_then(parse_number)
            .map(|n| n.floor().max(0.0) as usize)
            .unwrap_or(0);
        return format!(
            "{kept}\n[… {left} more characters: read_page with from = {} reads on.]",
            from.saturating_add(shown)
        );
    }
    format!(
        "{kept}\n[… {left} more characters not shown: ask for less — other words, a narrower query.]"
    )
}

/// Formats a write change preview for the user confirmation dialog.
pub fn preview(s: &str, t: &Interface) -> String {
    let mut seen = whole(s, MAX_PREVIEW);
    let mut lines = 0usize;
    for (idx, b) in seen.bytes().enumerate() {
        if b == b'\n' {
            lines += 1;
            if lines >= MAX_PREVIEW_LINES {
                seen = &seen[..idx];
                break;
            }
        }
    }
    if seen.len() == s.len() {
        return s.to_string();
    }
    format!(
        "{}\n\n{seen}\n…",
        t.format_partial(seen.chars().count(), s.chars().count())
    )
}

/// Reads `page` and cuts it to `max_bytes` if longer. Returns `(text, was_cut)`.
pub fn page_text(page: &str, max_bytes: usize) -> (String, bool) {
    if page.is_empty() {
        return (String::new(), false);
    }
    let text = brulion::read(page).ok().flatten().unwrap_or_default();
    if text.len() > max_bytes {
        (cut(&text, max_bytes), true)
    } else {
        (text, false)
    }
}

// ---- Long-page excerpting ---------------------------------------------------------------------

const EXCERPT_HEAD: f64 = 0.25;
const EXCERPT_TAIL: f64 = 0.15;
const EXCERPT_AFTER: usize = 600;
const EXCERPT_BEFORE: usize = 3;
const EXCERPT_COMMON: usize = 10;

fn is_asking_word(w: &str) -> bool {
    matches!(
        w,
        "jaki"
            | "jaka"
            | "jakie"
            | "jakim"
            | "jest"
            | "byl"
            | "byla"
            | "bylo"
            | "byly"
            | "kiedy"
            | "gdzie"
            | "ktory"
            | "ktora"
            | "ktore"
            | "czy"
            | "moim"
            | "moja"
            | "moje"
            | "moj"
            | "nasz"
            | "nasza"
            | "nasze"
            | "nam"
            | "nas"
            | "mnie"
            | "zaraz"
            | "potem"
            | "przed"
            | "tego"
            | "temu"
            | "what"
            | "when"
            | "where"
            | "which"
            | "with"
            | "that"
            | "this"
            | "have"
            | "were"
            | "they"
            | "their"
            | "there"
            | "from"
            | "after"
            | "before"
            | "right"
            | "about"
            | "does"
            | "did"
            | "tell"
            | "show"
    )
}

/// Yields non-empty runs of ASCII alphanumeric bytes (`[A-Za-z0-9]`), matching Luau `%w+`.
pub fn ascii_words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
}

/// True if `hay` has a word starting with `prefix` (matching Luau `%f[%w]<prefix>`).
pub fn has_word_start(hay: &str, prefix: &str) -> bool {
    let hb = hay.as_bytes();
    let mut start = 0;
    while let Some(pos) = hay[start..].find(prefix) {
        let abs = start + pos;
        if abs == 0 || !hb[abs - 1].is_ascii_alphanumeric() {
            return true;
        }
        start = abs + 1;
        while start < hay.len() && !hay.is_char_boundary(start) {
            start += 1;
        }
    }
    false
}

/// True if `hay` contains `word` bounded by non-alphanumeric chars (`%f[%w]<word>%f[%W]`).
pub fn has_whole_word(hay: &str, word: &str) -> bool {
    let hb = hay.as_bytes();
    let mut start = 0;
    while let Some(pos) = hay[start..].find(word) {
        let abs = start + pos;
        let end = abs + word.len();
        let before_ok = abs == 0 || !hb[abs - 1].is_ascii_alphanumeric();
        let after_ok = end == hb.len() || !hb[end].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = abs + 1;
        while start < hay.len() && !hay.is_char_boundary(start) {
            start += 1;
        }
    }
    false
}

fn stems_of(asked: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for word in ascii_words(asked) {
        if word.len() >= 4 && !is_asking_word(word) {
            let stem = &word[..word.len().min(5)];
            if seen.insert(stem.to_string()) {
                out.push(stem.to_string());
            }
        }
    }
    out
}

fn page_lines(s: &str) -> Vec<String> {
    let mut lines: Vec<String> = s.split('\n').map(|line| format!("{line}\n")).collect();
    if !s.ends_with('\n')
        && let Some(last) = lines.last_mut()
    {
        last.pop();
    }
    lines
}

struct ExcerptHit {
    at: usize,
    score: f64,
}

fn question_hits(lines: &[String], stems: &[String], keep: &[bool]) -> Vec<ExcerptHit> {
    if stems.is_empty() {
        return Vec::new();
    }
    let mut has: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut count = vec![0usize; stems.len()];
    for (k, line) in lines.iter().enumerate() {
        let folded = fold(line);
        let mut matched = Vec::new();
        for (si, stem) in stems.iter().enumerate() {
            if has_word_start(&folded, stem) {
                matched.push(si);
                count[si] += 1;
            }
        }
        if !matched.is_empty() {
            has.push((k, matched));
        }
    }
    let common = EXCERPT_COMMON.max(lines.len() / 20);
    let mut hits = Vec::new();
    for (k, found) in has {
        if keep[k] {
            continue;
        }
        let mut score = 0.0;
        for si in found {
            if count[si] <= common {
                score += 1.0 / (count[si] as f64);
            }
        }
        if score > 0.0 {
            hits.push(ExcerptHit { at: k, score });
        }
    }
    hits.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.at.cmp(&b.at)));
    hits
}

fn kept_lines(lines: &[String], keep: &[bool]) -> String {
    let mut out = String::new();
    let mut skipped = false;
    for (k, line) in lines.iter().enumerate() {
        if keep[k] {
            if skipped {
                out.push_str("[…]\n");
            }
            out.push_str(line);
        }
        skipped = !keep[k];
    }
    if skipped {
        out.push_str("[…]\n");
    }
    out
}

pub fn excerpt(s: &str, max_bytes: usize, asked: &str) -> String {
    let lines = page_lines(s);
    let mut keep = vec![false; lines.len()];
    let mut used = 0usize;

    let take = |i: usize, keep: &mut [bool], used: &mut usize| -> bool {
        if !keep[i] {
            if *used + lines[i].len() > max_bytes {
                return false;
            }
            keep[i] = true;
            *used += lines[i].len();
        }
        true
    };

    let stems = stems_of(asked);
    let head =
        ((max_bytes as f64) * if !stems.is_empty() { EXCERPT_HEAD } else { 0.7 }).floor() as usize;
    let tail =
        ((max_bytes as f64) * if !stems.is_empty() { EXCERPT_TAIL } else { 0.3 }).floor() as usize;

    let mut first = 0usize;
    while first < lines.len() && used + lines[first].len() <= head {
        take(first, &mut keep, &mut used);
        first += 1;
    }
    let mut from_end = 0usize;
    if !lines.is_empty() {
        let mut last = lines.len() - 1;
        while last > first && from_end + lines[last].len() <= tail {
            from_end += lines[last].len();
            take(last, &mut keep, &mut used);
            last -= 1;
        }
    }

    for hit in question_hits(&lines, &stems, &keep) {
        if !take(hit.at, &mut keep, &mut used) {
            break;
        }
        let low = hit.at.saturating_sub(EXCERPT_BEFORE);
        for k in (low..hit.at).rev() {
            if lines[k].starts_with('#') {
                for m in k..hit.at {
                    take(m, &mut keep, &mut used);
                }
                break;
            }
        }
        let mut after = 0usize;
        let mut k = hit.at + 1;
        while k < lines.len()
            && after + lines[k].len() <= EXCERPT_AFTER
            && take(k, &mut keep, &mut used)
        {
            after += lines[k].len();
            k += 1;
        }
    }

    if used == 0 {
        return format!("{}\n…", whole(s, max_bytes));
    }
    format!(
        "{}\n[The page has {} characters: shown are its beginning, its end and the parts with the question's words.]",
        kept_lines(&lines, &keep),
        s.chars().count()
    )
}

// ---- Item formatting & refs -------------------------------------------------------------------

pub fn task_word(box_str: &str) -> String {
    match box_str {
        " " => "open task".into(),
        "x" | "X" => "done task".into(),
        "/" => "task in progress".into(),
        "-" => "cancelled task".into(),
        other => format!("task [{other}]"),
    }
}

pub fn item_lines(items: &[Value]) -> String {
    let mut lines = Vec::with_capacity(items.len());
    for item in items {
        let mut parts = vec![format!("[[{}]]", field_str(item, "page"))];
        if let Some(line_v) = item.get("line")
            && !line_v.is_null()
        {
            parts.push(format!("line {}", val_to_str(line_v)));
        }
        if let Some(task_v) = item.get("task")
            && !task_v.is_null()
        {
            let ts = val_to_str(task_v);
            if !ts.is_empty() {
                parts.push(task_word(&ts));
            }
        }
        for key in ["due", "scheduled", "start", "reminder"] {
            if let Some(v) = item.get(key)
                && !v.is_null()
            {
                let s = val_to_str(v);
                if !s.is_empty() {
                    parts.push(format!("{key} {s}"));
                }
            }
        }
        let mut text = field_str(item, "text");
        if text.is_empty() {
            text = field_str(item, "excerpt");
        }
        let mut line = format!("{}: {}", parts.join(", "), text.trim());
        if let Some(ref_v) = item.get("ref")
            && !ref_v.is_null()
        {
            let rs = val_to_str(ref_v);
            if !rs.is_empty() {
                line.push_str(" (ref ");
                line.push_str(&rs);
                line.push(')');
            }
        }
        lines.push(format!("- {line}"));
    }
    lines.join("\n")
}

/// Extracts the file path prefix before `#L<digits>` if present.
pub fn ref_file_path(reference: &str) -> Option<&str> {
    let mut start = 0;
    while let Some(pos) = reference[start..].find("#L") {
        let abs = start + pos;
        let after = &reference[abs + 2..];
        if after.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
            return Some(&reference[..abs]);
        }
        start = abs + 2;
    }
    None
}

/// Extracts the page title from a block ref (`"Dziennik/2026-11-11.md#L3@…"` -> `"2026-11-11"`).
pub fn page_of_ref(reference: &str) -> String {
    let path = ref_file_path(reference).unwrap_or(reference);
    let base = path.rsplit('/').next().unwrap_or(path);
    base.strip_suffix(".md").unwrap_or(base).to_string()
}

// ---- Obsidian Tasks fields & line normalization -----------------------------------------------

const FIELDS: &[&str] = &["📅", "⏳", "🛫", "✅", "❌", "➕"];

fn is_iso_date_prefix(b: &[u8]) -> bool {
    b.len() >= 10
        && b[0].is_ascii_digit()
        && b[1].is_ascii_digit()
        && b[2].is_ascii_digit()
        && b[3].is_ascii_digit()
        && b[4] == b'-'
        && b[5].is_ascii_digit()
        && b[6].is_ascii_digit()
        && b[7] == b'-'
        && b[8].is_ascii_digit()
        && b[9].is_ascii_digit()
}

fn match_hm_time(b: &[u8]) -> Option<usize> {
    if b.len() >= 5
        && b[0].is_ascii_digit()
        && b[1].is_ascii_digit()
        && b[2] == b':'
        && b[3].is_ascii_digit()
        && b[4].is_ascii_digit()
    {
        return Some(5);
    }
    if b.len() >= 4
        && b[0].is_ascii_digit()
        && b[1] == b':'
        && b[2].is_ascii_digit()
        && b[3].is_ascii_digit()
    {
        return Some(4);
    }
    None
}

/// Finds trailing block ID `%s+%^[%w%-]+%s*$` and returns the byte index where the leading space starts.
fn trailing_block_id_start(s: &str) -> Option<usize> {
    let trimmed = s.trim_end_matches(|c: char| c.is_ascii_whitespace());
    let b = trimmed.as_bytes();
    let mut i = b.len();
    while i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'-') {
        i -= 1;
    }
    if i == b.len() || i == 0 || b[i - 1] != b'^' {
        return None;
    }
    let caret = i - 1;
    if caret == 0 || !b[caret - 1].is_ascii_whitespace() {
        return None;
    }
    let mut ws = caret - 1;
    while ws > 0 && b[ws - 1].is_ascii_whitespace() {
        ws -= 1;
    }
    Some(ws)
}

pub fn has_fields(s: &str) -> bool {
    for mark in FIELDS {
        if s.contains(mark) {
            return true;
        }
    }
    trailing_block_id_start(s).is_some()
}

fn strip_field_mark(s: &str, mark: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut cursor = 0usize;
    let bytes = s.as_bytes();
    while let Some(rel) = s[cursor..].find(mark) {
        let mark_start = cursor + rel;
        let mark_end = mark_start + mark.len();
        let mut p = mark_end;
        while p < bytes.len() && bytes[p].is_ascii_whitespace() {
            p += 1;
        }
        if is_iso_date_prefix(&bytes[p..]) {
            let mut end = p + 10;
            let mut tp = end;
            while tp < bytes.len() && bytes[tp].is_ascii_whitespace() {
                tp += 1;
            }
            if tp > end
                && let Some(tlen) = match_hm_time(&bytes[tp..])
            {
                end = tp + tlen;
            }
            let mut lead = mark_start;
            while lead > cursor && bytes[lead - 1].is_ascii_whitespace() {
                lead -= 1;
            }
            out.push_str(&s[cursor..lead]);
            cursor = end;
        } else {
            out.push_str(&s[cursor..mark_end]);
            cursor = mark_end;
        }
    }
    out.push_str(&s[cursor..]);
    out
}

pub fn without_fields(s: &str) -> String {
    let mut res = s.to_string();
    for mark in FIELDS {
        if res.contains(mark) {
            res = strip_field_mark(&res, mark);
        }
    }
    if let Some(ws) = trailing_block_id_start(&res) {
        res.truncate(ws);
    }
    res
}

pub fn squashed(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn same_line(new: &str, old: &str) -> bool {
    let wanted = squashed(new);
    wanted == squashed(old) || (!has_fields(&wanted) && wanted == squashed(&without_fields(old)))
}

fn strip_list_marker_and_box(s: &str) -> &str {
    let rest = s.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let after_marker = if let Some(first) = rest.bytes().next()
        && matches!(first, b'-' | b'*' | b'+')
    {
        let after = &rest[1..];
        let trimmed = after.trim_start_matches(|c: char| c.is_ascii_whitespace());
        if trimmed.len() < after.len() {
            trimmed
        } else {
            s
        }
    } else {
        s
    };
    let mut chars = after_marker.chars();
    if chars.next() == Some('[') && chars.next().is_some() && chars.next() == Some(']') {
        chars
            .as_str()
            .trim_start_matches(|c: char| c.is_ascii_whitespace())
    } else {
        after_marker
    }
}

pub fn line_words(s: &str) -> String {
    let stripped = strip_list_marker_and_box(s);
    let text = without_fields(stripped);
    let folded = fold(&text);
    // Replace `#\S+` tags with space before extracting ASCII words.
    let mut no_tags = String::with_capacity(folded.len());
    let mut skip_tag = false;
    for ch in folded.chars() {
        if skip_tag {
            if ch.is_ascii_whitespace() {
                skip_tag = false;
                no_tags.push(ch);
            }
        } else if ch == '#' {
            skip_tag = true;
            no_tags.push(' ');
        } else {
            no_tags.push(ch);
        }
    }
    let words: Vec<&str> = ascii_words(&no_tags).collect();
    words.join(" ")
}

// ---- Conversation & page helpers --------------------------------------------------------------

pub fn is_conversation(session: &Session, name: &str) -> bool {
    if session.conversation.is_empty() || name.is_empty() {
        return false;
    }
    let own = fold(&session.conversation);
    let without_hash = name.split('#').next().unwrap_or(name);
    let without_md = without_hash.strip_suffix(".md").unwrap_or(without_hash);
    let page = fold(without_md);
    if page.contains('/') {
        page == own
    } else {
        page == own.rsplit('/').next().unwrap_or(&own)
    }
}

pub fn links_to_conversation(session: &Session, item: &Value) -> bool {
    if session.conversation.is_empty() {
        return false;
    }
    let combined = format!("{} {}", field_str(item, "text"), field_str(item, "excerpt"));
    let needle = format!("[[{}]]", fold(&session.conversation));
    fold(&combined).contains(&needle)
}

pub fn without_conversation(session: &Session, items: &[Value]) -> Vec<Value> {
    items
        .iter()
        .filter(|item| {
            let ref_s = field_str(item, "ref");
            let has_ref = item.get("ref").is_some_and(|v| !v.is_null());
            let page_s = field_str(item, "page");
            !(is_conversation(session, &ref_s)
                || (!has_ref && is_conversation(session, &page_s))
                || links_to_conversation(session, item))
        })
        .cloned()
        .collect()
}

pub fn find_block<F>(blocks: &[Value], wanted: &F) -> Option<Value>
where
    F: Fn(&Value) -> bool,
{
    for block in blocks {
        if wanted(block) {
            return Some(block.clone());
        }
        if let Some(children) = block.get("children").and_then(Value::as_array)
            && let Some(inner) = find_block(children, wanted)
        {
            return Some(inner);
        }
    }
    None
}

pub fn block_of(reference: &str) -> Option<Value> {
    let path = ref_file_path(reference)?;
    let page = path.strip_suffix(".md").unwrap_or(path);
    let blocks = brulion::blocks(json!({ "page": page })).ok()?;
    find_block(&blocks, &|b| field_str(b, "ref") == reference)
}

pub fn page_name(name: &str) -> String {
    let s = name.trim();
    let s = s.strip_prefix("[[").unwrap_or(s);
    let s = s.strip_suffix("]]").unwrap_or(s);
    let s = s.strip_suffix(".md").unwrap_or(s);
    s.trim().to_string()
}

pub fn is_day(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 10 && is_iso_date_prefix(b)
}

pub fn conversation_titles() -> HashSet<String> {
    let mut titles = HashSet::new();
    if let Ok(result) = brulion::query("type:pages path:AI/", Some(1000), None)
        && let Some(items) = result.get("items").and_then(Value::as_array)
    {
        for item in items {
            titles.insert(fold(&field_str(item, "page")));
        }
    }
    titles
}

pub fn is_a_conversation(session: &Session, name: &str) -> bool {
    let page = page_name(name);
    if is_conversation(session, &page) || fold(&page).starts_with("ai/") {
        return true;
    }
    if let Ok(Some(info)) = brulion::page(&page) {
        return conversation_titles().contains(&fold(&field_str(&info, "name")));
    }
    false
}

fn share_a_word(a: &str, other: &str) -> bool {
    for x in ascii_words(a) {
        if x.len() >= 4 && x[..4].bytes().any(|b| b.is_ascii_alphabetic()) {
            let prefix = &x[..4];
            for y in ascii_words(other) {
                if y.len() >= 4 && &y[..4] == prefix {
                    return true;
                }
            }
        }
    }
    false
}

pub fn pages_for(session: &Session, name: &str) -> String {
    let conversations = conversation_titles();
    let wanted = fold(name);
    let mut close = Vec::new();
    let mut some = Vec::new();
    let mut more = false;
    let pages = brulion::pages(None).unwrap_or_default();
    for page in pages {
        let folded = fold(&page);
        if !is_day(&page) && !conversations.contains(&folded) && !is_conversation(session, &page) {
            if !wanted.is_empty()
                && close.len() < 5
                && ((folded.len() >= 3 && wanted.contains(&folded))
                    || folded.contains(&wanted)
                    || share_a_word(&folded, &wanted))
            {
                close.push(page.clone());
            }
            if some.len() < MAX_NAMED_PAGES {
                some.push(page);
            } else {
                more = true;
            }
        }
    }
    if !close.is_empty() {
        format!(" (pages with a close name: {})", close.join(", "))
    } else if !some.is_empty() {
        format!(
            " (pages: {}{})",
            some.join(", "),
            if more { ", …" } else { "" }
        )
    } else {
        String::new()
    }
}

pub fn no_page(session: &Session, name: &str) -> String {
    let said = format!("No page named \"{name}\"");
    if is_day(name) {
        return format!("{said} (the journal has no note of that day).");
    }
    format!("{said}{}.", pages_for(session, name))
}

// ---- Query rewriting --------------------------------------------------------------------------

fn is_page_key(k: &str) -> bool {
    matches!(k, "page" | "strona")
}

fn is_this_page(k: &str) -> bool {
    matches!(k, "this" | "current" | "ta" | "ten" | "biezaca" | "tutaj")
}

fn is_tag_key(k: &str) -> bool {
    matches!(k, "tag" | "tags" | "tagi")
}

fn is_word_key(k: &str) -> bool {
    matches!(
        k,
        "task"
            | "tasks"
            | "word"
            | "words"
            | "query"
            | "keyword"
            | "keywords"
            | "phrase"
            | "search"
            | "title"
            | "name"
            | "zadanie"
            | "zadania"
            | "slowo"
            | "slowa"
            | "fraza"
            | "nazwa"
            | "tytul"
            | "szukaj"
    )
}

fn is_join(k: &str) -> bool {
    matches!(k, "or" | "and" | "lub" | "albo")
}

fn tag_in_use(tag: &str) -> bool {
    brulion::query(&format!("tag:{tag}"), Some(1), None)
        .ok()
        .and_then(|r| r.get("total").and_then(parse_number))
        .unwrap_or(0.0)
        > 0.0
}

pub fn query_tokens(query: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = query.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            out.push(query[start..i].to_string());
        } else {
            let start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                if bytes[i] == b'"' {
                    if let Some(rel) = query[i + 1..].find('"') {
                        i = i + 1 + rel + 1;
                    } else {
                        i = bytes.len();
                    }
                } else {
                    i += 1;
                }
            }
            out.push(query[start..i].to_string());
        }
    }
    out
}

fn parse_alpha_filter(token: &str) -> Option<(&str, &str, &str)> {
    let (neg, rest) = if let Some(r) = token.strip_prefix('-') {
        ("-", r)
    } else {
        ("", token)
    };
    let colon = rest.find(':')?;
    let key = &rest[..colon];
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let after = &rest[colon + 1..];
    if let Some(inner) = after.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
        && !inner.contains('"')
    {
        return Some((neg, key, inner));
    }
    if !after.is_empty() && !after.contains('"') {
        return Some((neg, key, after));
    }
    None
}

pub fn read_query(query: &str) -> (String, Vec<String>, Vec<String>) {
    let mut notes = Vec::new();
    let mut missing = Vec::new();
    let mut parts = query_tokens(query);

    for token in &mut parts {
        let Some((neg, key, value)) = parse_alpha_filter(token) else {
            continue;
        };
        let written = &token[neg.len()..];
        let key_lower = key.to_ascii_lowercase();
        let replacement = if is_tag_key(&key_lower) {
            let trimmed = value.trim();
            if let Some(after_hash) = trimmed.strip_prefix('#') {
                let tag = after_hash.trim();
                if tag.is_empty() {
                    None
                } else {
                    let read = if tag.chars().any(|c| c.is_ascii_whitespace() || c == '"') {
                        format!("{key}:\"{tag}\"")
                    } else {
                        format!("{key}:{tag}")
                    };
                    notes.push(format!("{written} read as {read}"));
                    Some(format!("{neg}{read}"))
                }
            } else {
                None
            }
        } else if is_page_key(&key_lower) {
            let name = value.trim();
            let bare = name.trim_end_matches(['.', ',', ';', ':', '!', '?']).trim();
            if name.starts_with('#') {
                let tag = bare.strip_prefix('#').unwrap_or("").trim();
                if tag.is_empty() || tag.chars().any(|c| c.is_ascii_whitespace()) {
                    None
                } else {
                    notes.push(format!("{written} read as tag:{tag}, a tag"));
                    Some(format!("{neg}tag:{tag}"))
                }
            } else if name.is_empty()
                || name.contains('*')
                || is_this_page(&fold(name))
                || brulion::page(name).ok().flatten().is_some()
            {
                None
            } else if !bare.is_empty()
                && bare != name
                && brulion::page(bare).ok().flatten().is_some()
            {
                notes.push(format!("{written} read as {key}:\"{bare}\""));
                Some(format!("{neg}{key}:\"{bare}\""))
            } else if !bare.is_empty()
                && !bare.chars().any(|c| c.is_ascii_whitespace() || c == '"')
                && tag_in_use(bare)
            {
                notes.push(format!(
                    "{written} read as tag:{bare}: no page has that name, a tag has"
                ));
                Some(format!("{neg}tag:{bare}"))
            } else {
                if neg.is_empty() {
                    missing.push(if !bare.is_empty() { bare } else { name }.to_string());
                }
                None
            }
        } else {
            None
        };

        if let Some(rep) = replacement {
            *token = rep;
        }
    }

    (parts.concat(), notes, missing)
}

fn is_type_prefix(folded: &str) -> bool {
    folded.starts_with("ty:")
        || folded.starts_with("typ:")
        || folded.starts_with("tye:")
        || folded.starts_with("type:")
}

fn has_word_dash_word(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_alphanumeric() {
            let mut j = i + 1;
            if j < b.len() && matches!(b[j], b'-' | b'_') {
                while j < b.len() && matches!(b[j], b'-' | b'_') {
                    j += 1;
                }
                if j < b.len() && b[j].is_ascii_alphanumeric() {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

fn parse_loose_filter(token: &str) -> Option<(&str, &str, &str)> {
    let (neg, rest) = if let Some(r) = token.strip_prefix('-') {
        ("-", r)
    } else {
        ("", token)
    };
    let colon = rest.find(':')?;
    let key = &rest[..colon];
    if key.is_empty()
        || key
            .chars()
            .any(|c| c.is_ascii_whitespace() || c == ':' || c == '"')
    {
        return None;
    }
    Some((neg, key, &rest[colon + 1..]))
}

pub fn loose_query(query: &str) -> (Option<String>, Vec<String>) {
    let tokens: Vec<String> = query_tokens(query)
        .into_iter()
        .filter(|t| t.chars().any(|c| !c.is_ascii_whitespace()))
        .collect();
    let mut notes: Vec<String> = Vec::new();
    let mut add_note = |said: String| {
        if !notes.contains(&said) {
            notes.push(said);
        }
    };

    let mut has_type = tokens.iter().any(|t| is_type_prefix(&fold(t)));

    // Strip an example label before the query ("in progress: type:tasks ...").
    let mut first = 0usize;
    for (k, token) in tokens.iter().enumerate() {
        if !token.contains('"')
            && !token.contains(':')
            && !token.contains('#')
            && !token.starts_with('-')
        {
            continue;
        }
        if k + 1 < tokens.len()
            && let Some(stem) = token.strip_suffix(':')
            && !stem.is_empty()
            && !stem.starts_with(['"', ':', '#', '-'])
            && !stem.contains(['"', ':'])
            && !is_word_key(&fold(stem))
        {
            let label = tokens[..=k].join(" ");
            add_note(format!("{label} left out, a label"));
            first = k + 1;
        }
        break;
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for k in first..tokens.len() {
        let orig = &tokens[k];
        let mut token = orig.clone();
        if !token.contains('"') {
            let mut bare = token
                .trim_start_matches('(')
                .trim_end_matches([')', '?', ',', ';'])
                .to_string();
            if bare.len() >= 2 && bare.ends_with('.') && !bare.ends_with("..") {
                bare.pop();
            }
            if bare != token && !bare.is_empty() {
                add_note(format!("{token} read as {bare}"));
                token = bare;
            }
        }

        let parsed = parse_loose_filter(&token)
            .map(|(n, k, v)| (n.to_string(), k.to_string(), v.to_string()));
        let folded_key = parsed
            .as_ref()
            .map(|(_, key, _)| fold(key))
            .unwrap_or_default();

        if is_join(&fold(&token)) && k > first && k + 1 < tokens.len() {
            add_note(format!("{token} left out: every filter and word must hold"));
            token.clear();
        } else if let Some((neg, _, value)) = &parsed
            && is_word_key(&folded_key)
        {
            let words = value.trim();
            if words.is_empty() {
                add_note(format!("{token} left out"));
                token.clear();
            } else if neg.is_empty() && matches!(fold(words).as_str(), "tasks" | "task" | "zadania")
            {
                if has_type {
                    token.clear();
                    add_note(format!("{orig} left out"));
                } else {
                    token = "type:tasks".into();
                    add_note(format!("{orig} read as type:tasks"));
                    has_type = true;
                }
            } else {
                token = format!("{neg}{words}");
                add_note(format!("{orig} read as {token}"));
            }
        } else if let Some((neg, _, value)) = &parsed
            && is_tag_key(&folded_key)
            && neg.is_empty()
        {
            let mut tag = value.as_str();
            if let Some(s) = tag.strip_prefix('"') {
                tag = s;
            }
            if let Some(s) = tag.strip_suffix('"') {
                tag = s;
            }
            if let Some(s) = tag.strip_prefix('#') {
                tag = s;
            }
            let tag = tag.trim();
            let ftag = fold(tag);
            if ftag == "name" && !tag_in_use(tag) {
                add_note(format!("{orig} left out: no tag has that name"));
                token.clear();
            } else if has_word_dash_word(&ftag) && !tag_in_use(tag) {
                let mut words = String::with_capacity(tag.len());
                let mut in_sep = false;
                for ch in tag.chars() {
                    if ch == '-' || ch == '_' {
                        if !in_sep {
                            words.push(' ');
                            in_sep = true;
                        }
                    } else {
                        words.push(ch);
                        in_sep = false;
                    }
                }
                let words = words.trim();
                token = format!("\"{words}\"");
                add_note(format!("{orig} read as {token}: no tag has that name"));
            }
        }

        if !token.is_empty() {
            if seen.contains(&token) {
                if token.contains(':') {
                    add_note(format!("{token} given once"));
                }
            } else {
                seen.insert(token.clone());
                out.push(token);
            }
        }
    }

    if notes.is_empty() || out.is_empty() {
        (None, notes)
    } else {
        (Some(out.join(" ")), notes)
    }
}

// ---- Search hit context -----------------------------------------------------------------------

pub struct Stem {
    pub text: String,
    pub prefix: bool,
}

fn is_stop_word(w: &str) -> bool {
    matches!(
        w,
        "the"
            | "and"
            | "for"
            | "are"
            | "was"
            | "has"
            | "have"
            | "had"
            | "does"
            | "did"
            | "what"
            | "when"
            | "where"
            | "which"
            | "who"
            | "how"
            | "why"
            | "with"
            | "from"
            | "that"
            | "this"
            | "your"
            | "you"
            | "not"
            | "jak"
            | "jaki"
            | "jaka"
            | "jakie"
            | "gdzie"
            | "kiedy"
            | "czy"
            | "nie"
            | "sie"
            | "jest"
            | "mam"
            | "moj"
            | "moja"
            | "moje"
            | "mojego"
            | "dla"
            | "oraz"
            | "albo"
            | "lub"
            | "ten"
            | "tego"
            | "ile"
            | "kto"
            | "ktory"
            | "ktora"
            | "przy"
            | "pod"
            | "nad"
            | "jeszcze"
    )
}

pub fn stems(query: &str) -> Vec<Stem> {
    let folded = fold(query);
    let mut out = Vec::new();
    for word in ascii_words(&folded) {
        if word.len() <= 2 || is_stop_word(word) {
            continue;
        }
        if word.len() > 4 {
            let take_len = 4usize.max(word.len() - 2);
            out.push(Stem {
                text: word[..take_len].to_string(),
                prefix: true,
            });
        } else {
            out.push(Stem {
                text: word.to_string(),
                prefix: false,
            });
        }
    }
    out
}

pub fn words_in(line: &str, words: &[Stem]) -> usize {
    let folded = fold(line);
    let tokens: Vec<&str> = ascii_words(&folded).collect();
    let mut n = 0;
    for word in words {
        for token in &tokens {
            if *token == word.text || (word.prefix && token.starts_with(&word.text)) {
                n += 1;
                break;
            }
        }
    }
    n
}

/// Returns up to `count` lines of `text` starting from 1-based line `first`, within `MAX_SCAN_BYTES`.
pub fn some_lines(text: &str, first: usize, count: usize) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut at = 0usize;
    if first > 1 {
        let mut need = first - 1;
        let mut found = false;
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'\n' {
                need -= 1;
                if need == 0 {
                    at = i + 1;
                    found = true;
                    break;
                }
            }
        }
        if !found {
            return Vec::new();
        }
    }
    let mut out = Vec::new();
    let limit = at.saturating_add(MAX_SCAN_BYTES);
    while out.len() < count && at < bytes.len() && at < limit {
        let (stop, next_at) = match text[at..].find('\n') {
            Some(rel) => (at + rel, at + rel + 1),
            None => (bytes.len(), bytes.len()),
        };
        let line = text[at..stop].strip_suffix('\r').unwrap_or(&text[at..stop]);
        out.push(line.to_string());
        if next_at <= at {
            break;
        }
        at = next_at;
    }
    out
}

/// Returns 1-based closing line of YAML frontmatter, or 0 if none.
pub fn frontmatter_end(lines: &[String]) -> usize {
    if lines.first().map(|l| l.trim()) != Some("---") {
        return 0;
    }
    for (idx, line) in lines.iter().enumerate().skip(1) {
        if line.trim() == "---" {
            return idx + 1;
        }
    }
    0
}

pub fn shown_line(line: &str) -> String {
    let trimmed_start = line.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let indent_len = line.len() - trimmed_start.len();
    let indent = &line[..indent_len];
    if let Some(first) = trimmed_start.bytes().next()
        && matches!(first, b'-' | b'*' | b'+')
    {
        let marker = &trimmed_start[..1];
        let after_m = &trimmed_start[1..];
        let after_ws = after_m.trim_start_matches(|c: char| c.is_ascii_whitespace());
        if after_ws.len() < after_m.len() {
            let mut chars = after_ws.chars();
            if chars.next() == Some('[')
                && let Some(box_ch) = chars.next()
                && chars.next() == Some(']')
            {
                let rest = chars
                    .as_str()
                    .trim_start_matches(|c: char| c.is_ascii_whitespace())
                    .trim_end_matches(|c: char| c.is_ascii_whitespace());
                let mut box_buf = [0u8; 4];
                let box_str = box_ch.encode_utf8(&mut box_buf);
                return format!("{indent}{marker} {}: {rest}", task_word(box_str));
            }
        }
    }
    line.trim_end_matches(|c: char| c.is_ascii_whitespace())
        .to_string()
}

pub fn hit_page(item: &Value) -> (Option<String>, Option<String>) {
    let ref_s = field_str(item, "ref");
    let file = ref_file_path(&ref_s).map(str::to_string);
    let text = file
        .as_deref()
        .and_then(|f| {
            brulion::read(f.strip_suffix(".md").unwrap_or(f))
                .ok()
                .flatten()
        })
        .or_else(|| brulion::read(&field_str(item, "page")).ok().flatten());
    (text, file)
}

fn is_heading_line(line: &str) -> bool {
    let trimmed = line.trim_start_matches('#');
    trimmed.len() < line.len()
        && trimmed
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_whitespace())
}

fn worth_showing(session: &Session, line: &str, title: &str) -> bool {
    if !line.chars().any(|c| !c.is_ascii_whitespace()) {
        return false;
    }
    if let Some(after) = line.strip_prefix('#') {
        let rest = after.trim_start_matches(|c: char| c.is_ascii_whitespace());
        if rest.len() < after.len() && fold(rest.trim_end()) == title {
            return false;
        }
    }
    if session.conversation.is_empty() || !line.contains("[[") {
        return true;
    }
    !fold(line).contains(&format!("[[{}]]", fold(&session.conversation)))
}

pub fn other_hit(session: &Session, item: &Value, words: &[Stem]) -> Option<Value> {
    let (text, file) = hit_page(item);
    let text = text?;
    if words.is_empty() {
        return None;
    }
    let lines = some_lines(&text, 1, MAX_SCANNED);
    let title = fold(&field_str(item, "page"));
    let start = frontmatter_end(&lines) + 1;
    let mut best: Option<usize> = None;
    let mut most = 0usize;
    for k in start..=lines.len() {
        let line = &lines[k - 1];
        if worth_showing(session, line, &title) {
            let n = words_in(line, words);
            if n > most {
                best = Some(k);
                most = n;
            }
        }
    }
    let best = best?;
    let mut found = Map::new();
    if let Some(p) = item.get("page") {
        found.insert("page".into(), p.clone());
    }
    if let Some(d) = item.get("date") {
        found.insert("date".into(), d.clone());
    }
    found.insert("line".into(), json!(best));
    found.insert("excerpt".into(), json!(lines[best - 1].trim()));
    if let Some(f) = file {
        let prefix = format!("{f}#L{best}@");
        let page = f.strip_suffix(".md").unwrap_or(&f);
        if let Ok(blocks) = brulion::blocks(json!({ "page": page }))
            && let Some(block) = find_block(&blocks, &|b| field_str(b, "ref").starts_with(&prefix))
        {
            if let Some(v) = block.get("ref") {
                found.insert("ref".into(), v.clone());
            }
            if let Some(v) = block.get("text") {
                found.insert("text".into(), v.clone());
            }
            if let Some(v) = block.get("task") {
                found.insert("task".into(), v.clone());
            }
        }
    }
    Some(Value::Object(found))
}

pub fn hit_context(session: &Session, item: &Value, words: &[Stem]) -> Option<String> {
    let (text, _) = hit_page(item);
    let text = text?;
    let title = fold(&field_str(item, "page"));
    if text.len() <= SHORT_PAGE_BYTES {
        let lines = some_lines(&text, 1, SHORT_PAGE_BYTES);
        let mut out = Vec::new();
        let mut filled = 0usize;
        for line in lines.iter().skip(frontmatter_end(&lines)) {
            if line.chars().any(|c| !c.is_ascii_whitespace()) {
                filled += 1;
            }
            if worth_showing(session, line, &title) {
                out.push(format!("    {}", shown_line(line)));
            }
        }
        if filled <= SHORT_PAGE_LINES {
            if out.len() <= 1 {
                return None;
            }
            return Some(format!("  The whole page:\n{}", out.join("\n")));
        }
    }

    let head = some_lines(&text, 1, MAX_SCANNED);
    let body = frontmatter_end(&head) + 1;
    let at = item.get("line").and_then(parse_number).map(|n| n as usize);
    let mut picked: BTreeMap<usize, String> = BTreeMap::new();

    if let Some(at_line) = at
        && at_line >= body
    {
        let after = some_lines(&text, at_line, NEXT_LINES + 20);
        let mut k = 1usize; // 0-based index into `after`; index 0 is the hit's line
        if after.first().is_some_and(|l| is_heading_line(l)) {
            while k < after.len() && !after[k].chars().any(|c| !c.is_ascii_whitespace()) {
                k += 1;
            }
        }
        let mut count = 0usize;
        while count < NEXT_LINES
            && k < after.len()
            && after[k].chars().any(|c| !c.is_ascii_whitespace())
            && !is_heading_line(&after[k])
        {
            if worth_showing(session, &after[k], &title) {
                picked.insert(at_line + k, after[k].clone());
                count += 1;
            }
            k += 1;
        }
    }

    let mut others: Vec<(usize, usize)> = Vec::new();
    if !words.is_empty() {
        for k in body..=head.len() {
            if Some(k) != at
                && !picked.contains_key(&k)
                && worth_showing(session, &head[k - 1], &title)
            {
                let n = words_in(&head[k - 1], words);
                if n > 0 {
                    others.push((k, n));
                }
            }
        }
    }
    others.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    for &(k, _) in others.iter().take(OTHER_LINES) {
        picked.insert(k, head[k - 1].clone());
        let indent = head[k - 1].len()
            - head[k - 1]
                .trim_start_matches(|c: char| c.is_ascii_whitespace())
                .len();
        if indent > 0 && k > body {
            let mut p = k - 1;
            while p >= body {
                let pline = &head[p - 1];
                if pline.chars().any(|c| !c.is_ascii_whitespace()) {
                    let p_indent = pline.len()
                        - pline
                            .trim_start_matches(|c: char| c.is_ascii_whitespace())
                            .len();
                    if p_indent < indent {
                        if Some(p) != at
                            && !picked.contains_key(&p)
                            && worth_showing(session, pline, &title)
                        {
                            picked.insert(p, pline.clone());
                        }
                        break;
                    }
                }
                if p == body {
                    break;
                }
                p -= 1;
            }
        }
    }

    if picked.is_empty() {
        return None;
    }

    let mut out = Vec::with_capacity(picked.len());
    for (k, raw_line) in picked {
        let line = shown_line(&raw_line);
        let shortened = whole(&line, MAX_CONTEXT_LINE);
        let ellipsis = if shortened.len() < line.len() {
            "…"
        } else {
            ""
        };
        out.push(format!("    line {k}: {shortened}{ellipsis}"));
    }
    Some(format!("  More of the page:\n{}", out.join("\n")))
}

// ---- Repeated task & reminder rewriting -------------------------------------------------------

fn asks_for_journal(asked: &str) -> bool {
    if has_word_start(asked, "dzienni")
        || asked.contains("journal")
        || asked.contains("diary")
        || asked.contains("daily note")
        || asked.contains("day's note")
        || asked.contains("day’s note")
    {
        return true;
    }
    // Pattern `notatk%a* dnia`
    let mut start = 0;
    while let Some(rel) = asked[start..].find("notatk") {
        let mut p = start + rel + 6;
        let b = asked.as_bytes();
        while p < b.len() && b[p].is_ascii_alphabetic() {
            p += 1;
        }
        if asked[p..].starts_with(" dnia") {
            return true;
        }
        start = start + rel + 6;
    }
    false
}

pub fn repeated_task<'a>(session: &'a Session, markdown: &str) -> Option<&'a TaskChanged> {
    if asks_for_journal(&session.asked) {
        return None;
    }
    for line in markdown.split('\n') {
        let words = line_words(line);
        for task in &session.tasks {
            if words == task.words
                || (words.starts_with(&task.words)
                    && words.as_bytes().get(task.words.len()) == Some(&b' '))
            {
                return Some(task);
            }
        }
    }
    None
}

fn asks_for_a_reminder(session: &Session) -> bool {
    let a = &session.asked;
    let asked = has_word_start(a, "przypomnij")
        || has_word_start(a, "przypomnie")
        || has_word_start(a, "przypominaj")
        || has_word_start(a, "remind");
    if !asked {
        return false;
    }
    if has_word_start(a, "nie przypomin")
        || has_word_start(a, "nie przypomn")
        || has_word_start(a, "bez przypomn")
        || a.contains("don't remind")
        || a.contains("don’t remind")
        || has_word_start(a, "dont remind")
        || a.contains("do not remind")
        || has_word_start(a, "no reminder")
        || a.contains("without a reminder")
    {
        return false;
    }
    if has_word_start(a, "termin")
        || has_word_start(a, "deadline")
        || has_whole_word(a, "due")
        || a.contains('📅')
    {
        return false;
    }
    true
}

fn rewrite_due_times(text: &str, validate_time: bool) -> (String, Vec<String>) {
    let mut written = Vec::new();
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    let mark = "📅";
    let bytes = text.as_bytes();

    while let Some(rel) = text[cursor..].find(mark) {
        let mstart = cursor + rel;
        let mend = mstart + mark.len();
        let mut p = mend;
        while p < bytes.len() && bytes[p].is_ascii_whitespace() {
            p += 1;
        }
        let mut replaced = None;
        if is_iso_date_prefix(&bytes[p..]) {
            let date = &text[p..p + 10];
            let mut tp = p + 10;
            while tp < bytes.len() && bytes[tp].is_ascii_whitespace() {
                tp += 1;
            }
            if tp > p + 10
                && let Some(tlen) = match_hm_time(&bytes[tp..])
            {
                let end = tp + tlen;
                let next_is_digit = bytes.get(end).is_some_and(|b| b.is_ascii_digit());
                if !next_is_digit {
                    let colon = tp + tlen - 3;
                    let hour_s = &text[tp..colon];
                    let min_s = &text[colon + 1..end];
                    let h: u32 = hour_s.parse().unwrap_or(99);
                    let m: u32 = min_s.parse().unwrap_or(99);
                    if !validate_time || (h <= 23 && m <= 59) {
                        let rem = format!("⏰ {date} {h:02}:{min_s}");
                        written.push(rem.clone());
                        replaced = Some((end, rem));
                    }
                }
            }
        }
        if let Some((end, rem)) = replaced {
            out.push_str(&text[cursor..mstart]);
            out.push_str(&rem);
            cursor = end;
        } else {
            out.push_str(&text[cursor..mend]);
            cursor = mend;
        }
    }
    out.push_str(&text[cursor..]);
    (out, written)
}

pub fn as_reminders(session: &Session, text: &str) -> (String, Vec<String>) {
    if text.contains('⏰') || !text.contains('📅') || !asks_for_a_reminder(session) {
        return (text.to_string(), Vec::new());
    }
    rewrite_due_times(text, true)
}

pub fn reminders_note(written: &[String]) -> String {
    if written.is_empty() {
        return String::new();
    }
    format!(
        " The time went in as a reminder, {}: 📅 is a due date and rings no alarm.",
        written.join(", ")
    )
}

pub fn same_times(s: &str) -> String {
    if !s.contains('📅') {
        return s.to_string();
    }
    rewrite_due_times(s, false).0
}

// ---- Call / change normalization --------------------------------------------------------------

pub fn status_char(name: &str) -> Option<&'static str> {
    match name {
        "todo" => Some(" "),
        "doing" => Some("/"),
        "done" => Some("x"),
        "cancelled" => Some("-"),
        _ => None,
    }
}

pub fn block_change(input: &Value) -> (String, Option<&'static str>) {
    let text = field_str(input, "text");
    let status = input
        .get("status")
        .filter(|v| !v.is_null())
        .and_then(|v| status_char(&val_to_str(v)));

    // Match `^%s*[-*+]?%s*%[([ xX/%-])%]%s*(.*)$`
    let mut s = text.trim_start_matches(|c: char| c.is_ascii_whitespace());
    if let Some(first) = s.bytes().next()
        && matches!(first, b'-' | b'*' | b'+')
    {
        s = s[1..].trim_start_matches(|c: char| c.is_ascii_whitespace());
    }
    let sb = s.as_bytes();
    if sb.len() >= 3 && sb[0] == b'[' && sb[2] == b']' {
        let box_opt = match sb[1] {
            b' ' => Some(" "),
            b'x' | b'X' => Some("x"),
            b'/' => Some("/"),
            b'-' => Some("-"),
            _ => None,
        };
        if let Some(box_s) = box_opt {
            let rest = s[3..].trim_start_matches(|c: char| c.is_ascii_whitespace());
            return (rest.to_string(), status.or(Some(box_s)));
        }
    }

    // Else strip `^%s*[-*+]%s+`
    let t = text.trim_start_matches(|c: char| c.is_ascii_whitespace());
    if let Some(first) = t.bytes().next()
        && matches!(first, b'-' | b'*' | b'+')
    {
        let after = &t[1..];
        let trimmed = after.trim_start_matches(|c: char| c.is_ascii_whitespace());
        if trimmed.len() < after.len() {
            return (trimmed.to_string(), status);
        }
    }
    (text, status)
}

pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out.trim().to_string()
}

pub fn call_key(name: &str, input: &Value) -> String {
    let mut parts = vec![name.to_string()];
    if let Some(obj) = input.as_object() {
        let mut keys: Vec<&String> = obj.keys().collect();
        keys.sort();
        for k in keys {
            let v = &obj[k];
            if !v.is_null() {
                parts.push(format!("{k}={}", val_to_str(v)));
            }
        }
    }
    parts.join("\0")
}

pub fn change_key(name: &str, input: &Value) -> String {
    let resolved_page = || {
        let named = page_name(&field_str(input, "name"));
        let info = brulion::page(&named).ok().flatten();
        match info {
            Some(ref m) => fold(&field_str(m, "name")),
            None => fold(&named),
        }
    };

    let parts: Vec<String> = match name {
        "append_to_journal" => {
            let date_raw = field_str(input, "date");
            let date = date_raw.trim();
            let date_str = if date.is_empty() {
                brulion::today().unwrap_or_default()
            } else {
                date.to_string()
            };
            vec![
                name.to_string(),
                date_str,
                same_times(&plain(&field_str(input, "markdown"))),
            ]
        }
        "append_to_page" => vec![
            name.to_string(),
            resolved_page(),
            same_times(&plain(&field_str(input, "markdown"))),
        ],
        "write_page" | "write_extension" => vec![
            name.to_string(),
            resolved_page(),
            plain(&field_str(input, "content")),
        ],
        "update_block" => {
            let (text, status) = block_change(input);
            vec![
                name.to_string(),
                field_str(input, "ref").trim().to_string(),
                same_times(&squashed(&text)),
                status.unwrap_or("").to_string(),
            ]
        }
        _ => return call_key(name, input),
    };
    parts.join("\0")
}

// ---- Unmade change claim detection ------------------------------------------------------------

const LEAD_SIGNS: &[&str] = &["✅", "✔️", "✔", "☑️", "👍", "👌", "📝", "✏️", "⏰", "🎉"];

fn is_claim(w: &str) -> bool {
    if matches!(
        w,
        "przesunelam" | "przesunalem" | "przenioslam" | "przenioslem" | "added"
    ) {
        return true;
    }
    let stem = if let Some(s) = w.strip_suffix("am") {
        s
    } else if let Some(s) = w.strip_suffix("em") {
        s
    } else {
        return false;
    };
    matches!(
        stem,
        "dodal"
            | "dopisal"
            | "odhaczyl"
            | "oznaczyl"
            | "zaznaczyl"
            | "zapisal"
            | "zanotowal"
            | "przelozyl"
            | "ustawil"
            | "zmienil"
            | "utworzyl"
            | "stworzyl"
            | "wpisal"
            | "uzupelnil"
            | "zaktualizowal"
    )
}

fn is_claim_en(w: &str) -> bool {
    matches!(
        w,
        "added"
            | "marked"
            | "noted"
            | "saved"
            | "ticked"
            | "crossed"
            | "moved"
            | "set"
            | "created"
            | "updated"
            | "changed"
            | "put"
            | "scheduled"
            | "rescheduled"
            | "logged"
            | "recorded"
            | "appended"
    )
}

fn is_claim_filler(w: &str) -> bool {
    matches!(
        w,
        "ok" | "okej"
            | "okay"
            | "dobrze"
            | "jasne"
            | "gotowe"
            | "juz"
            | "wlasnie"
            | "super"
            | "swietnie"
            | "oczywiscie"
            | "sure"
            | "done"
            | "great"
            | "alright"
            | "certainly"
    )
}

fn is_before_en(w: &str) -> bool {
    matches!(w, "ve" | "have" | "also" | "just" | "now" | "already")
}

fn is_question_word(w: &str) -> bool {
    matches!(
        w,
        "co" | "czy"
            | "jaki"
            | "jaka"
            | "jakie"
            | "jakich"
            | "jakiej"
            | "jakim"
            | "ile"
            | "kiedy"
            | "gdzie"
            | "kto"
            | "komu"
            | "ktory"
            | "ktora"
            | "ktore"
            | "ktorych"
            | "jak"
            | "dlaczego"
            | "czemu"
            | "what"
            | "which"
            | "when"
            | "where"
            | "who"
            | "whom"
            | "whose"
            | "how"
            | "why"
            | "did"
            | "do"
            | "does"
            | "is"
            | "are"
            | "was"
            | "were"
            | "have"
            | "has"
            | "had"
    )
}

fn is_asks_to_do(w: &str) -> bool {
    matches!(
        w,
        "mozesz" | "moglabys" | "moglbys" | "mozna" | "dasz" | "dalabys" | "dalbys"
    )
}

pub fn claims_a_change(answer: &str) -> bool {
    let mut s = answer;
    loop {
        let before = s;
        s = s.trim_start_matches(|c: char| c.is_ascii_whitespace() || matches!(c, '*' | '_' | '#'));
        for sign in LEAD_SIGNS {
            if let Some(rest) = s.strip_prefix(sign) {
                s = rest;
            }
        }
        if s == before {
            break;
        }
    }
    if !s.chars().next().is_some_and(char::is_alphabetic) {
        return false;
    }
    let folded = fold(whole(s, 200));
    let words: Vec<&str> = ascii_words(&folded).take(6).collect();
    let mut k = if words.first().is_some_and(|w| is_claim_filler(w)) {
        1
    } else {
        0
    };
    let first = words.get(k).copied().unwrap_or("");
    if is_claim(first) {
        return true;
    }
    if first != "i" {
        return false;
    }
    k += 1;
    while words.get(k).is_some_and(|w| is_before_en(w)) {
        k += 1;
    }
    words.get(k).is_some_and(|w| is_claim_en(w))
}

pub fn asks_only(session: &Session) -> bool {
    let b = session.asked.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_alphanumeric() {
        i += 1;
    }
    if i == 0 {
        return false;
    }
    let first = &session.asked[..i];
    if !is_question_word(first) {
        return false;
    }
    while i < b.len() && !b[i].is_ascii_alphanumeric() {
        i += 1;
    }
    let s2_start = i;
    while i < b.len() && b[i].is_ascii_alphanumeric() {
        i += 1;
    }
    let second = &session.asked[s2_start..i];
    !(first == "czy" && is_asks_to_do(second))
}

pub fn changed_before(history: &[Value]) -> bool {
    if history.len() < 2 {
        return false;
    }
    for m in history[..history.len() - 1].iter().rev() {
        if field_str(m, "role") == "assistant" {
            return field_str(m, "content").contains("✏️");
        }
    }
    false
}

pub fn claims_unmade(session: &Session, history: &[Value], said: &str) -> bool {
    if session.nudged || session.writes > 0 || session.declined || session.already {
        return false;
    }
    claims_a_change(said) && !asks_only(session) && !changed_before(history)
}

/// Checks whether all whitespace-separated words of `words` occur in `text` (case/diacritic folded).
pub fn has_words(text: &str, words: &str) -> bool {
    let hay = fold(text);
    let needle = fold(words);
    for word in needle.split_whitespace() {
        if !hay.contains(word) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::INTERFACE_EN;

    const SHORT_PL: &str = "zażółć gęślą jaźń 🦀";
    const LONG_PL: &str = "Źródło: łąka pełna ćmy.\n\
        Gęś żółta przelatuje nad łąką, a źrebię śpi.\n\
        ## Zakupy\n\
        - [ ] kupić śledzie i żurek 🦀\n\
        - [x] zapłacić za prąd\n\
        Ćwiczenia: przysiady, pompki, wiosłowanie.\n\
        Spotkanie z Łucją w środę o 15:00 przy Żabce.\n";

    fn samples() -> Vec<String> {
        vec![
            String::new(),
            "   \t \n  ".to_string(),
            "plain ascii text".to_string(),
            SHORT_PL.to_string(),
            LONG_PL.to_string(),
            LONG_PL.repeat(5),
            "ąćęłńóśźż".to_string(),
            "🦀🦀🦀".to_string(),
        ]
    }

    // ---- whole / cut ----------------------------------------------------------------------

    #[test]
    fn whole_is_the_longest_valid_prefix_at_every_limit() {
        for s in samples() {
            for max in 0..=s.len() + 5 {
                let got = whole(&s, max);
                assert!(got.len() <= max, "{s:?} at {max}: {got:?} is too long");
                assert!(
                    s.starts_with(got),
                    "{s:?} at {max}: {got:?} is not a prefix"
                );
                if max >= s.len() {
                    assert_eq!(got, s, "{s:?} at {max}: the whole text fits");
                } else {
                    // One more character would not fit, so the prefix is the longest one.
                    let next = s[got.len()..].chars().next().expect("a character is left");
                    assert!(
                        got.len() + next.len_utf8() > max,
                        "{s:?} at {max}: {got:?} could keep {next:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn whole_of_multibyte_text_never_splits_a_character() {
        assert_eq!(whole(SHORT_PL, 0), "");
        assert_eq!(whole(SHORT_PL, 1), "z");
        assert_eq!(whole(SHORT_PL, 2), "za");
        // "ż" takes bytes 2..4: at 3 bytes it does not fit yet, at 4 it does.
        assert_eq!(whole(SHORT_PL, 3), "za");
        assert_eq!(whole(SHORT_PL, 4), "zaż");
        assert_eq!(whole(SHORT_PL, 5), "zaż");
        assert_eq!(whole(SHORT_PL, 6), "zażó");
        // The crab takes four bytes and comes last.
        let crab = SHORT_PL.len() - 4;
        for max in crab..SHORT_PL.len() {
            assert_eq!(whole(SHORT_PL, max), &SHORT_PL[..crab]);
        }
        assert_eq!(whole(SHORT_PL, SHORT_PL.len()), SHORT_PL);
    }

    #[test]
    fn cut_keeps_short_text_and_marks_the_cut_at_every_limit() {
        for s in samples() {
            for max in 0..=s.len() + 5 {
                let got = cut(&s, max);
                if s.len() <= max {
                    assert_eq!(got, s, "{s:?} at {max}: fits, so it stays");
                } else {
                    assert_eq!(got, format!("{}\n…", whole(&s, max)), "{s:?} at {max}");
                    assert!(got.ends_with("\n…"));
                }
            }
        }
    }

    // ---- cut_paged ------------------------------------------------------------------------

    #[test]
    fn cut_paged_reports_characters_left_and_the_next_from_at_every_limit() {
        let read = json!({ "name": "Zakupy", "from": 7 });
        for s in samples() {
            let total = s.chars().count();
            for max in 0..=s.len() + 5 {
                let got = cut_paged(&s, max, "read_page", &read);
                if s.len() <= max {
                    assert_eq!(got, s);
                    continue;
                }
                let kept = whole(&s, max);
                let shown = kept.chars().count();
                assert_eq!(
                    got,
                    format!(
                        "{kept}\n[… {} more characters: read_page with from = {} reads on.]",
                        total - shown,
                        7 + shown
                    ),
                    "{s:?} at {max}"
                );
                let other = cut_paged(&s, max, "search_notes", &read);
                assert_eq!(
                    other,
                    format!(
                        "{kept}\n[… {} more characters not shown: ask for less — other words, a narrower query.]",
                        total - shown
                    )
                );
            }
        }
    }

    #[test]
    fn cut_paged_reads_from_as_a_number_or_a_numeric_string() {
        let text = "ąćęłńóśźż";
        // Four bytes keep "ąć": two characters shown, seven left.
        let at = |from: Value| cut_paged(text, 4, "read_page", &json!({ "from": from }));
        assert!(
            at(json!(10)).ends_with("[… 7 more characters: read_page with from = 12 reads on.]")
        );
        assert!(at(json!(" 10 ")).ends_with("from = 12 reads on.]"));
        assert!(at(json!(10.9)).ends_with("from = 12 reads on.]"), "floored");
        assert!(
            at(json!(-5)).ends_with("from = 2 reads on.]"),
            "negative is 0"
        );
        assert!(at(json!("-1e9")).ends_with("from = 2 reads on.]"));
        assert!(
            at(json!("NaN")).ends_with("from = 2 reads on.]"),
            "not a number is 0"
        );
        assert!(at(json!("dziesięć")).ends_with("from = 2 reads on.]"));
        assert!(at(json!(null)).ends_with("from = 2 reads on.]"));
        assert!(at(json!([3])).ends_with("from = 2 reads on.]"));
        // Input that is not an object is not read_page's paging.
        let plain = cut_paged(text, 4, "read_page", &json!("from"));
        assert!(plain.ends_with("ask for less — other words, a narrower query.]"));
    }

    #[test]
    fn cut_paged_with_a_huge_from_does_not_overflow() {
        let text = "ąćęłńóśźż";
        // Two characters are shown, so the next read starts two characters on, at most at the
        // largest offset there is.
        for (from, next) in [
            (json!(1e300), usize::MAX),
            (json!(f64::MAX), usize::MAX),
            (json!(u64::MAX), usize::MAX),
            (json!("18446744073709551614"), usize::MAX),
            (json!(1e19), 10_000_000_000_000_000_002),
            (json!(i64::MAX), 9_223_372_036_854_775_810),
        ] {
            let got = cut_paged(text, 4, "read_page", &json!({ "from": from }));
            assert!(
                got.ends_with(&format!("from = {next} reads on.]")),
                "{from}: {got}"
            );
        }
    }

    // ---- preview --------------------------------------------------------------------------

    #[test]
    fn preview_keeps_short_text_whole() {
        assert_eq!(preview("", &INTERFACE_EN), "");
        assert_eq!(preview(SHORT_PL, &INTERFACE_EN), SHORT_PL);
        let lines = "linia\n".repeat(MAX_PREVIEW_LINES - 1);
        assert_eq!(preview(&lines, &INTERFACE_EN), lines);
    }

    #[test]
    fn preview_cuts_long_multibyte_text_on_a_character() {
        let long = "żółw ".repeat(200); // 8 bytes, 5 characters each
        let got = preview(&long, &INTERFACE_EN);
        let seen = whole(&long, MAX_PREVIEW);
        assert_eq!(
            got,
            format!(
                "(Below is the beginning: {} of {} characters. The rest is not shown here.)\n\n{seen}\n…",
                seen.chars().count(),
                long.chars().count()
            )
        );
    }

    #[test]
    fn preview_stops_at_the_line_limit() {
        let long = "ą\n".repeat(MAX_PREVIEW_LINES + 10);
        let got = preview(&long, &INTERFACE_EN);
        let seen = "ą\n".repeat(MAX_PREVIEW_LINES - 1) + "ą";
        assert!(got.ends_with(&format!("\n\n{seen}\n…")), "{got}");
        assert!(got.starts_with(&format!(
            "(Below is the beginning: {} of {} characters.",
            seen.chars().count(),
            long.chars().count()
        )));
        // Exactly MAX_PREVIEW_LINES breaks with nothing after the last still counts as cut.
        let exact = "x\n".repeat(MAX_PREVIEW_LINES);
        assert!(preview(&exact, &INTERFACE_EN).starts_with("(Below is the beginning"));
    }

    // ---- words ----------------------------------------------------------------------------

    #[test]
    fn ascii_words_split_on_everything_else() {
        let got: Vec<&str> = ascii_words("Zażółć gęślą-jaźń 42x 🦀 ok").collect();
        assert_eq!(got, ["Za", "g", "l", "ja", "42x", "ok"]);
        assert_eq!(ascii_words("").count(), 0);
        assert_eq!(ascii_words("  ąę 🦀 ").count(), 0);
    }

    #[test]
    fn word_start_and_whole_word_respect_boundaries() {
        assert!(has_word_start("kupic sledzie", "sled"));
        assert!(has_word_start("sledzie", "sled"));
        assert!(!has_word_start("posledzie", "sled"));
        assert!(
            has_word_start("posledzie sledz", "sled"),
            "a later match counts"
        );
        // A multibyte character before the match is not alphanumeric ASCII.
        assert!(has_word_start("żsled", "sled"));
        assert!(has_word_start("🦀🦀sled", "sled"));
        assert!(!has_word_start("ąę", "sled"));
        assert!(!has_word_start("", "sled"));

        assert!(has_whole_word("kup sledz teraz", "sledz"));
        assert!(has_whole_word("sledz", "sledz"));
        assert!(!has_whole_word("sledzie", "sledz"));
        assert!(!has_whole_word("osledz", "sledz"));
        assert!(has_whole_word("osledz sledzie sledz.", "sledz"));
        assert!(has_whole_word("ż sledz 🦀", "sledz"));
        assert!(has_whole_word("żsledzż", "sledz"));
        assert!(!has_whole_word("", "sledz"));
    }

    #[test]
    fn word_search_steps_over_multibyte_characters_after_a_miss() {
        // Each miss restarts one byte later; that byte sits inside "ż" or the crab.
        assert!(has_word_start("xż ż", "ż"));
        assert!(!has_whole_word("xż xż", "ż"));
        assert!(has_whole_word("x🦀 🦀", "🦀"));
    }

    #[test]
    fn stems_skip_short_and_asking_words_and_repeat_once() {
        assert_eq!(
            stems_of("kiedy jest spotkanie z lucja spotkanie spotkaniami"),
            ["spotk", "lucja"]
        );
        assert_eq!(stems_of("what is the date"), ["date"]);
        assert!(stems_of("").is_empty());
        assert!(stems_of("ąę ćź").is_empty());
    }

    // ---- excerpt --------------------------------------------------------------------------

    #[test]
    fn page_lines_keep_their_breaks() {
        assert_eq!(page_lines(""), [""]);
        assert_eq!(page_lines("a"), ["a"]);
        assert_eq!(page_lines("ą\nę"), ["ą\n", "ę"]);
        assert_eq!(page_lines("ą\r\nę"), ["ą\r\n", "ę"]);
        // Like the Luau `pageLines` it was ported from, a closing break yields one more
        // line holding a single break.
        assert_eq!(page_lines("a\n"), ["a\n", "\n"]);
        assert_eq!(page_lines("\n"), ["\n", "\n"]);
        let unclosed = LONG_PL.trim_end_matches('\n');
        assert_eq!(page_lines(unclosed).concat(), unclosed);
    }

    #[test]
    fn kept_lines_mark_every_gap_once() {
        let lines = page_lines("a\nb\nc\nd\ne");
        assert_eq!(
            kept_lines(&lines, &[true, false, false, true, false]),
            "a\n[…]\nd\n[…]\n"
        );
        assert_eq!(lines.len(), 5);
        assert_eq!(
            kept_lines(&lines, &[false, true, true, false, true]),
            "[…]\nb\nc\n[…]\ne"
        );
        assert_eq!(kept_lines(&lines, &[true; 5]), "a\nb\nc\nd\ne");
        assert_eq!(kept_lines(&lines, &[false; 5]), "[…]\n");
    }

    fn excerpt_body(got: &str) -> &str {
        got.rsplit_once("\n[The page has ")
            .map_or(got, |(body, _)| body)
    }

    #[test]
    fn excerpt_stays_within_the_limit_at_every_limit() {
        let page = LONG_PL.repeat(4);
        for asked in ["", "kiedy jest spotkanie z Łucją?", "ćwiczenia pompki"] {
            for max in 0..=page.len() + 5 {
                let got = excerpt(&page, max, &fold(asked));
                if let Some(body) = got.strip_suffix("\n…") {
                    assert_eq!(body, whole(&page, max), "{asked:?} at {max}");
                    continue;
                }
                let body = excerpt_body(&got);
                let kept: usize = body
                    .split_inclusive('\n')
                    .filter(|l| *l != "[…]\n")
                    .map(str::len)
                    .sum();
                assert!(kept <= max, "{asked:?} at {max}: kept {kept} bytes");
                assert!(got.ends_with(&format!(
                    "[The page has {} characters: shown are its beginning, its end and the parts with the question's words.]",
                    page.chars().count()
                )));
                for line in body.split_inclusive('\n') {
                    assert!(
                        line == "[…]\n" || page.contains(line),
                        "{asked:?} at {max}: {line:?} is not from the page"
                    );
                }
            }
        }
    }

    #[test]
    fn excerpt_without_a_line_that_fits_falls_back_to_a_cut() {
        let one_line = "ż".repeat(100);
        assert_eq!(excerpt(&one_line, 11, ""), format!("{}\n…", "ż".repeat(5)));
        assert_eq!(excerpt("", 0, ""), "\n…");
    }

    #[test]
    fn excerpt_shows_the_lines_with_the_question_words() {
        let mut page = String::from("# Notatki\n");
        for i in 0..200 {
            if i == 100 {
                page.push_str("## Spotkanie\nŁucja przyjdzie w środę.\n");
            }
            page.push_str(&format!("Wypełniacz numer {i} bez znaczenia.\n"));
        }
        let got = excerpt(&page, 1200, &fold("kiedy przyjdzie Łucja"));
        assert!(got.starts_with("# Notatki\n"), "the beginning is shown");
        assert!(got.contains("Łucja przyjdzie w środę."), "{got}");
        assert!(
            got.contains("## Spotkanie\n"),
            "the heading above the hit comes along"
        );
        assert!(got.contains("[…]\n"));
        // Without the question the same budget shows no hit from the middle.
        let blind = excerpt(&page, 1200, "");
        assert!(!blind.contains("Łucja"));
    }

    #[test]
    fn question_hits_score_rare_words_higher() {
        let lines = page_lines("alfa beta\nalfa\nbeta gamma\ngamma\nalfa\n");
        let stems = vec!["alfa".to_string(), "gamma".to_string()];
        let hits = question_hits(&lines, &stems, &[false; 6]);
        let order: Vec<usize> = hits.iter().map(|h| h.at).collect();
        // gamma is in two lines (1/2 each), alfa in three (1/3 each).
        assert_eq!(order, [2, 3, 0, 1, 4]);
        assert!(question_hits(&lines, &[], &[false; 6]).is_empty());
        let kept = question_hits(&lines, &stems, &[true, true, true, true, true, true]);
        assert!(kept.is_empty(), "lines already kept are no hits");
    }

    #[test]
    fn question_hits_ignore_words_on_too_many_lines() {
        let page = "wspolne\n".repeat(EXCERPT_COMMON + 1);
        let lines = page_lines(&page);
        let keep = vec![false; lines.len()];
        assert!(question_hits(&lines, &["wspol".into()], &keep).is_empty());
        let page = "wspolne\n".repeat(EXCERPT_COMMON);
        let lines = page_lines(&page);
        let keep = vec![false; lines.len()];
        assert_eq!(
            question_hits(&lines, &["wspol".into()], &keep).len(),
            EXCERPT_COMMON
        );
    }

    // ---- refs, fields and lines -----------------------------------------------------------

    #[test]
    fn refs_name_their_page() {
        assert_eq!(
            ref_file_path("Dziennik/2026-11-11.md#L3@abc"),
            Some("Dziennik/2026-11-11.md")
        );
        assert_eq!(
            ref_file_path("Zażółć#Lx/Ąę.md#L12"),
            Some("Zażółć#Lx/Ąę.md")
        );
        assert_eq!(ref_file_path("Strona.md#L"), None);
        assert_eq!(ref_file_path(""), None);
        assert_eq!(page_of_ref("Dziennik/2026-11-11.md#L3@abc"), "2026-11-11");
        assert_eq!(page_of_ref("Gęślą jaźń.md"), "Gęślą jaźń");
        assert_eq!(page_of_ref("a/b/Żółw 🦀"), "Żółw 🦀");
    }

    #[test]
    fn task_words_name_each_box() {
        assert_eq!(task_word(" "), "open task");
        assert_eq!(task_word("x"), "done task");
        assert_eq!(task_word("X"), "done task");
        assert_eq!(task_word("/"), "task in progress");
        assert_eq!(task_word("-"), "cancelled task");
        assert_eq!(task_word("ż"), "task [ż]");
    }

    #[test]
    fn item_lines_list_the_known_fields() {
        let items = [
            json!({ "page": "Zakupy", "line": 4, "task": " ", "due": "2026-12-01",
                    "text": "  kupić śledzie ", "ref": "Zakupy.md#L4" }),
            json!({ "page": "Ąę", "line": null, "task": "", "excerpt": "żółw", "ref": "" }),
        ];
        assert_eq!(
            item_lines(&items),
            "- [[Zakupy]], line 4, open task, due 2026-12-01: kupić śledzie (ref Zakupy.md#L4)\n- [[Ąę]]: żółw"
        );
        assert_eq!(item_lines(&[]), "");
    }

    #[test]
    fn task_fields_and_block_ids_come_off() {
        let line = "- [ ] Zapłacić za prąd 📅 2026-12-01 ⏳ 2026-11-30 10:30 ^abc-1";
        assert!(has_fields(line));
        assert_eq!(without_fields(line), "- [ ] Zapłacić za prąd");
        assert_eq!(
            without_fields("ąę 📅 jutro"),
            "ąę 📅 jutro",
            "no date: the mark stays"
        );
        assert_eq!(without_fields("ż ^id  "), "ż");
        assert_eq!(
            without_fields("ż^id"),
            "ż^id",
            "a block id needs a space before it"
        );
        assert!(!has_fields("zwykła linia 🦀"));
        assert!(!has_fields("^"));
        assert_eq!(without_fields(""), "");
        assert!(same_line(
            "Zapłacić  za prąd",
            "Zapłacić za prąd 📅 2026-12-01"
        ));
        assert!(!same_line(
            "Zapłacić za prąd 📅 2026-12-02",
            "Zapłacić za prąd 📅 2026-12-01"
        ));
    }

    #[test]
    fn line_words_drop_markers_boxes_and_tags() {
        assert_eq!(
            line_words("- [x] Kupić #zakupy śledzie 📅 2026-12-01"),
            "kupic sledzie"
        );
        assert_eq!(line_words("  * [ ] Zażółć gęślą jaźń"), "zazolc gesla jazn");
        assert_eq!(line_words(""), "");
    }

    #[test]
    fn some_lines_count_from_one_and_drop_cr() {
        let text = "a\r\nż\r\nc\n";
        assert_eq!(some_lines(text, 1, 10), ["a", "ż", "c"]);
        assert_eq!(some_lines(text, 0, 10), ["a", "ż", "c"]);
        assert_eq!(some_lines(text, 2, 1), ["ż"]);
        assert!(some_lines(text, 5, 10).is_empty());
        assert!(some_lines(text, 1, 0).is_empty());
        assert!(some_lines("", 1, 3).is_empty());
    }

    #[test]
    fn frontmatter_ends_at_its_closing_line() {
        let lines = |s: &str| s.lines().map(String::from).collect::<Vec<_>>();
        assert_eq!(frontmatter_end(&lines("---\ntytuł: Ą\n---\ntreść")), 3);
        assert_eq!(frontmatter_end(&lines("---\nniezamknięte")), 0);
        assert_eq!(frontmatter_end(&lines("treść\n---")), 0);
        assert_eq!(frontmatter_end(&[]), 0);
    }

    #[test]
    fn plain_unifies_line_breaks_and_trims() {
        assert_eq!(plain("  ą\r\nę\rż\n "), "ą\nę\nż");
        assert_eq!(plain(""), "");
    }

    #[test]
    fn call_keys_sort_arguments_and_skip_nulls() {
        let a = call_key(
            "search_notes",
            &json!({ "query": "żółw", "limit": 5, "x": null }),
        );
        let b = call_key("search_notes", &json!({ "limit": 5.0, "query": "żółw" }));
        assert_eq!(a, b);
        assert_eq!(a, "search_notes\0limit=5\0query=żółw");
        assert_eq!(
            call_key("list_pages", &json!("not an object")),
            "list_pages"
        );
        assert_ne!(
            call_key("read_page", &json!({ "name": "a", "from": 1 })),
            call_key("read_page", &json!({ "name": "a" }))
        );
    }
}
