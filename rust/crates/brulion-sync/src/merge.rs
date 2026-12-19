//! Line-based three-way merge (`merge.h`): diff3 of text notes, with a "union" rule for pure
//! additions — when both sides inserted lines at the same place (typical: two devices appending
//! to the same journal page) both insertions are kept instead of reporting a conflict. Also a
//! key-level three-way merge for JSON objects (the vault config) and the set merge of the
//! personal dictionary.

use std::collections::{BTreeMap, BTreeSet};

use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json, value_eq};
use brulion_vault::config::{parse_dictionary, serialize_dictionary};

use crate::cardmerge::{CardSide, is_card_property, later_card_side, merge_card_state};
use crate::diff::{DIFF_BUDGET, Diff3Region, diff_comm, diff3_regions};

/// One region of a merge result: merged lines, or an unresolved conflict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeHunk {
    Ok(Vec<String>),
    Conflict {
        base: Vec<String>,
        local: Vec<String>,
        remote: Vec<String>,
    },
}

/// A merge's outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeResult {
    /// Merged text; unresolved regions contain the local side.
    pub text: String,
    /// Every region merged automatically.
    pub clean: bool,
    /// Regions in document order (adjacent Ok regions joined).
    pub hunks: Vec<MergeHunk>,
}

/// A text split into lines (line endings removed) plus its line-ending style.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SplitText {
    pub lines: Vec<String>,
    /// Dominant line ending "\n" or "\r\n"; empty without line breaks.
    pub eol: &'static str,
    /// The text ends with a line break.
    pub final_newline: bool,
}

/// Lines one side only added around the region: `side` is `before` + base + `after`.
struct AddedLines {
    before: Vec<String>,
    after: Vec<String>,
}

/// `side` is `base` (not empty) with lines added only right before it and / or right after it:
/// those lines. Where base occurs in `side` more than once with lines on both sides, the
/// placement is ambiguous: `None`.
fn added_around(base: &[String], side: &[String]) -> Option<AddedLines> {
    if base.is_empty() || side.len() <= base.len() {
        return None;
    }
    let extra = side.len() - base.len();
    if side[..base.len()] == *base {
        return Some(AddedLines {
            before: Vec::new(),
            after: side[base.len()..].to_vec(),
        });
    }
    if side[extra..] == *base {
        return Some(AddedLines {
            before: side[..extra].to_vec(),
            after: Vec::new(),
        });
    }
    let mut found = None;
    for at in 1..extra {
        if side[at..at + base.len()] != *base {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(AddedLines {
            before: side[..at].to_vec(),
            after: side[at + base.len()..].to_vec(),
        });
    }
    found
}

/// `changed` (the lines one side made of the region `base`) with the lines the other side only
/// added around the region, or `None` when they cannot be placed for sure (merge.cpp's
/// `besideChange`).
fn beside_change(base: &[String], changed: &[String], added: &AddedLines) -> Option<Vec<String>> {
    if changed.is_empty() {
        return None;
    }
    let n = base.len();
    if added.before.is_empty() {
        let na = added.after.len();
        if changed.len() >= na && changed[changed.len() - na..] == *added.after {
            return Some(changed.to_vec());
        }
        let core = n.min(changed.len());
        let mut out = changed[..core].to_vec();
        out.extend(union_lines(&changed[core..], &added.after));
        return Some(out);
    }
    if added.after.is_empty() {
        let nb = added.before.len();
        if changed.len() >= nb && changed[..nb] == *added.before {
            return Some(changed.to_vec());
        }
        let head = changed.len().saturating_sub(n);
        let mut out = union_lines(&added.before, &changed[..head]);
        out.extend_from_slice(&changed[head..]);
        return Some(out);
    }
    if changed.len() != n {
        return None; // where the changed side's own additions belong is not known
    }
    let mut out = added.before.clone();
    out.extend_from_slice(changed);
    out.extend_from_slice(&added.after);
    Some(out)
}

/// One diff3 conflict region resolved, or `None` when it is a real conflict.
fn resolve_region(
    base: &[String],
    local: &[String],
    remote: &[String],
    card_side: CardSide,
) -> Option<Vec<String>> {
    if local == remote {
        return Some(local.to_vec());
    }
    if local == base {
        return Some(remote.to_vec());
    }
    if remote == base {
        return Some(local.to_vec());
    }
    // Flashcards both devices reviewed: line by line, the later review — before the union of
    // two additions.
    if let Some(cards) = merge_card_state(base, local, remote, card_side) {
        return Some(cards);
    }
    if base.is_empty() {
        return Some(union_lines(local, remote));
    }
    // One side only added lines next to lines the other side changed — diff3 calls adjacent
    // changes a conflict, but both apply.
    if let Some(added) = added_around(base, remote)
        && let Some(merged) = beside_change(base, local, &added)
    {
        return Some(merged);
    }
    if let Some(added) = added_around(base, local)
        && let Some(merged) = beside_change(base, remote, &added)
    {
        return Some(merged);
    }
    None
}

fn append_ok(hunks: &mut Vec<MergeHunk>, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    if let Some(MergeHunk::Ok(last)) = hunks.last_mut() {
        last.extend_from_slice(lines);
    } else {
        hunks.push(MergeHunk::Ok(lines.to_vec()));
    }
}

fn ok_hunks(text: &str) -> Vec<MergeHunk> {
    let split = split_text(text);
    if split.lines.is_empty() {
        Vec::new()
    } else {
        vec![MergeHunk::Ok(split.lines)]
    }
}

/// Three-way merge of the "ends with a line break" flag; an empty side has no opinion.
fn merge_final_newline(o: &SplitText, a: &SplitText, b: &SplitText) -> bool {
    if a.lines.is_empty() {
        return b.final_newline;
    }
    if b.lines.is_empty() {
        return a.final_newline;
    }
    if a.final_newline == o.final_newline {
        b.final_newline
    } else {
        a.final_newline
    }
}

/// Split on "\n" (a "\r" before it belongs to the line ending; CRLF is dominant when at least
/// half of the line breaks are CRLF). "" has no lines.
pub fn split_text(text: &str) -> SplitText {
    let mut out = SplitText::default();
    if text.is_empty() {
        return out;
    }
    let lf = text.matches('\n').count();
    let crlf = text.matches("\r\n").count();
    if lf > 0 {
        out.eol = if crlf * 2 >= lf { "\r\n" } else { "\n" };
    }
    let normalized = text.replace("\r\n", "\n");
    let mut body = normalized.as_str();
    out.final_newline = body.ends_with('\n');
    if out.final_newline {
        body = &body[..body.len() - 1];
    }
    out.lines = body.split('\n').map(str::to_owned).collect();
    out
}

/// Lines joined by `eol`, plus `eol` when `final_newline`. No lines → "".
pub fn join_lines<S: AsRef<str>>(lines: &[S], eol: &str, final_newline: bool) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut out = lines
        .iter()
        .map(AsRef::as_ref)
        .collect::<Vec<_>>()
        .join(eol);
    if final_newline {
        out.push_str(eol);
    }
    out
}

/// Union of two insertions at the same place: common lines (LCS) once, local-only lines
/// first, then remote-only lines that are not already among the local-only ones (multiset).
pub fn union_lines(local: &[String], remote: &[String]) -> Vec<String> {
    let parts = diff_comm(local, remote, DIFF_BUDGET);
    // Local lines outside the common subsequence: a remote line equal to one of them is a duplicate.
    let mut local_only: BTreeMap<&str, usize> = BTreeMap::new();
    for part in parts.iter().filter(|p| !p.common) {
        for line in &part.a {
            *local_only.entry(line.as_str()).or_default() += 1;
        }
    }
    let mut out = Vec::new();
    for part in &parts {
        if part.common {
            out.extend_from_slice(&part.common_lines);
            continue;
        }
        out.extend_from_slice(&part.a);
        for line in &part.b {
            match local_only.get_mut(line.as_str()) {
                Some(count) if *count > 0 => *count -= 1,
                _ => out.push(line.clone()),
            }
        }
    }
    out
}

/// Three-way merge of `local` and `remote`, both derived from `base`, line by line (merge.h's
/// rules: one side's changes taken, identical changes once, two insertions at one place
/// unioned, additions beside a change kept with it, flashcard state merged by review, anything
/// else a conflict holding the local side). CRLF/LF differences never conflict; the result uses
/// local's line ending style (else remote's, else base's, else LF). The final newline is merged
/// three-way. An empty base (first sync) makes every difference a union of both versions.
pub fn merge3(base: &str, local: &str, remote: &str) -> MergeResult {
    if local == remote || base == remote {
        return MergeResult {
            text: local.to_owned(),
            clean: true,
            hunks: ok_hunks(local),
        };
    }
    if base == local {
        return MergeResult {
            text: remote.to_owned(),
            clean: true,
            hunks: ok_hunks(remote),
        };
    }
    let o = split_text(base);
    let a = split_text(local);
    let b = split_text(remote);
    let regions = diff3_regions(&a.lines, &o.lines, &b.lines, DIFF_BUDGET);
    // A Logseq card's properties changed on both sides may fall into several regions (an
    // unchanged card-repeats:: between them): each side's whole run of card-* lines says which
    // review is the later.
    let all_card_properties =
        |lines: &[String]| !lines.is_empty() && lines.iter().all(|l| is_card_property(l));
    let in_run = |r: &Diff3Region| {
        if r.conflict {
            all_card_properties(&r.a) && all_card_properties(&r.b)
        } else {
            all_card_properties(&r.ok)
        }
    };
    let mut card_sides = vec![CardSide::Unknown; regions.len()];
    for i in 0..regions.len() {
        if !regions[i].conflict || !in_run(&regions[i]) {
            continue;
        }
        let (mut first, mut last) = (i, i);
        while first > 0 && in_run(&regions[first - 1]) {
            first -= 1;
        }
        while last + 1 < regions.len() && in_run(&regions[last + 1]) {
            last += 1;
        }
        let (mut local_run, mut remote_run): (Vec<&String>, Vec<&String>) =
            (Vec::new(), Vec::new());
        for r in &regions[first..=last] {
            local_run.extend(if r.conflict { &r.a } else { &r.ok });
            remote_run.extend(if r.conflict { &r.b } else { &r.ok });
        }
        card_sides[i] = later_card_side(&local_run, &remote_run);
    }
    let mut hunks = Vec::new();
    let mut clean = true;
    for (region, &side) in regions.iter().zip(&card_sides) {
        if !region.conflict {
            append_ok(&mut hunks, &region.ok);
            continue;
        }
        if let Some(resolved) = resolve_region(&region.o, &region.a, &region.b, side) {
            append_ok(&mut hunks, &resolved);
        } else {
            clean = false;
            hunks.push(MergeHunk::Conflict {
                base: region.o.clone(),
                local: region.a.clone(),
                remote: region.b.clone(),
            });
        }
    }
    let lines: Vec<&String> = hunks
        .iter()
        .flat_map(|h| match h {
            MergeHunk::Ok(lines) => lines.iter(),
            MergeHunk::Conflict { local, .. } => local.iter(),
        })
        .collect();
    let eol = [a.eol, b.eol, o.eol]
        .into_iter()
        .find(|e| !e.is_empty())
        .unwrap_or("\n");
    MergeResult {
        text: join_lines(&lines, eol, merge_final_newline(&o, &a, &b)),
        clean,
        hunks,
    }
}

fn parse_object(text: &str) -> Option<Object> {
    let json = text.strip_prefix('\u{feff}').unwrap_or(text);
    if json.trim().is_empty() {
        return Some(Object::new());
    }
    match parse(json.as_bytes()) {
        Ok(Value::Object(o)) => Some(o),
        _ => None,
    }
}

/// Key-level three-way merge of JSON objects: a key changed on one side only takes that change
/// (including deletion); a key changed on both sides keeps the local value. An invalid or empty
/// base counts as {}. `None` when local or remote is not a JSON object (empty text counts as
/// {}). Output: indented JSON (keys sorted) ending with "\n".
pub fn merge_json3(base: &str, local: &str, remote: &str) -> Option<String> {
    let l = parse_object(local)?;
    let r = parse_object(remote)?;
    let o = parse_object(base).unwrap_or_default();
    let mut out = Object::new();
    for key in l.keys().chain(r.keys()) {
        let (in_l, in_r, in_o) = (
            l.contains_key(key),
            r.contains_key(key),
            o.contains_key(key),
        );
        let local_unchanged = in_l == in_o && (!in_l || value_eq(l.value(key), o.value(key)));
        let present = if local_unchanged { in_r } else { in_l };
        if present {
            let value = if local_unchanged {
                r.value(key)
            } else {
                l.value(key)
            };
            out.insert(key, value.clone());
        }
    }
    let mut json = to_json(&Value::Object(out), JsonFormat::Indented);
    if !json.ends_with('\n') {
        json.push('\n');
    }
    Some(json)
}

/// A list of words, one per line (the notebook's personal dictionary), merged as a set against
/// its base: a word either side added is in, a word either side removed is out — nothing is
/// ever a conflict. No base (a first sync): the union. The result is serialize_dictionary()'s.
pub fn merge_word_set3(base: &str, local: &str, remote: &str) -> String {
    let words = |text: &str| {
        parse_dictionary(text)
            .into_iter()
            .collect::<BTreeSet<String>>()
    };
    let (was, here, there) = (words(base), words(local), words(remote));
    // Kept by both, or new on either side (a word one side removed is in neither part).
    let merged: Vec<&String> = here
        .iter()
        .filter(|w| there.contains(*w) || !was.contains(*w))
        .chain(there.iter().filter(|w| !was.contains(*w)))
        .collect();
    serialize_dictionary(&merged)
}
