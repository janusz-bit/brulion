//! Exercise entry & set parser/formatter and body weight line parser/formatter.
//!
//! Linear-time parsers matching `silownia.luau` so hostile lines cannot cause quadratic behavior.

use std::borrow::Cow;

use crate::i18n::Written;
use crate::util::{format_number, is_ascii_ws, lower_text, trim_ascii};

pub const MAX_LINE: usize = 2000;

const TASK_FIELDS: [&str; 6] = ["✅", "❌", "➕", "📅", "⏳", "🛫"];

#[derive(Debug, Clone)]
pub struct Set {
    pub reps: Option<i64>,
    pub weight: Option<f64>,
    pub unit: Option<String>,
    pub bodyweight: bool,
    pub seconds: Option<f64>,
    pub meters: Option<f64>,
    pub rpe: Option<f64>,
}

impl Set {
    pub fn empty(load: Option<&Set>) -> Self {
        Self {
            reps: None,
            weight: load.and_then(|l| l.weight),
            unit: load.and_then(|l| l.unit.clone()),
            bodyweight: load.is_some_and(|l| l.bodyweight),
            seconds: None,
            meters: None,
            rpe: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub exercise: String,
    pub label: Option<String>,
    pub linked: bool,
    pub sets: Vec<Set>,
    pub notes: String,
}

#[derive(Debug, Clone)]
pub struct ParsedWeighing {
    pub weight: f64,
    pub unit: String,
    pub fat: Option<f64>,
    pub notes: String,
}

fn eq_ascii_ci(bytes: &[u8], lower_lit: &[u8]) -> bool {
    bytes.len() == lower_lit.len()
        && bytes
            .iter()
            .zip(lower_lit)
            .all(|(&a, &b)| a.to_ascii_lowercase() == b)
}

fn weight_unit(bytes: &[u8]) -> Option<&'static str> {
    if eq_ascii_ci(bytes, b"kg") {
        Some("kg")
    } else if eq_ascii_ci(bytes, b"lb") || eq_ascii_ci(bytes, b"lbs") {
        Some("lb")
    } else {
        None
    }
}

fn duration_unit(bytes: &[u8]) -> Option<f64> {
    if eq_ascii_ci(bytes, b"s") || eq_ascii_ci(bytes, b"sek") || eq_ascii_ci(bytes, b"sec") {
        Some(1.0)
    } else if eq_ascii_ci(bytes, b"min") {
        Some(60.0)
    } else if eq_ascii_ci(bytes, b"h") {
        Some(3600.0)
    } else {
        None
    }
}

fn distance_unit(bytes: &[u8]) -> Option<f64> {
    if eq_ascii_ci(bytes, b"km") {
        Some(1000.0)
    } else if eq_ascii_ci(bytes, b"m") {
        Some(1.0)
    } else {
        None
    }
}

fn is_bodyweight_word(bytes: &[u8]) -> bool {
    eq_ascii_ci(bytes, b"mc") || eq_ascii_ci(bytes, b"bw")
}

/// Fast decimal parser avoiding `core::num::dec2flt` overhead for normal gym numbers.
fn to_number(text: &str) -> f64 {
    let b = text.as_bytes();
    if b.len() <= 15 {
        let mut int_part: u64 = 0;
        let mut frac_part: u64 = 0;
        let mut frac_div: f64 = 1.0;
        let mut in_frac = false;
        let mut ok = !b.is_empty();
        for &c in b {
            if c.is_ascii_digit() {
                let d = u64::from(c - b'0');
                if in_frac {
                    frac_part = frac_part * 10 + d;
                    frac_div *= 10.0;
                } else {
                    int_part = int_part * 10 + d;
                }
            } else if (c == b'.' || c == b',') && !in_frac {
                in_frac = true;
            } else {
                ok = false;
                break;
            }
        }
        if ok {
            return (int_part as f64) + (frac_part as f64) / frac_div;
        }
    }
    if text.contains(',') {
        text.replace(',', ".").parse::<f64>().unwrap_or(0.0)
    } else {
        text.parse::<f64>().unwrap_or(0.0)
    }
}

fn skip_ws(bytes: &[u8], mut pos: usize) -> usize {
    while pos < bytes.len() && is_ascii_ws(bytes[pos]) {
        pos += 1;
    }
    pos
}

fn read_alpha(bytes: &[u8], mut pos: usize) -> usize {
    while pos < bytes.len() && bytes[pos].is_ascii_alphabetic() {
        pos += 1;
    }
    pos
}

/// Anchored number reader (`^\d+([,.]\d+)?`) returning `(end_byte, slice)`.
fn read_number(low: &str, pos: usize) -> Option<(usize, &str)> {
    let bytes = low.as_bytes();
    let n = bytes.len();
    let mut e = pos;
    while e < n && bytes[e].is_ascii_digit() {
        e += 1;
    }
    if e == pos {
        return None;
    }
    let mut last = e;
    if e + 1 < n && (bytes[e] == b',' || bytes[e] == b'.') && bytes[e + 1].is_ascii_digit() {
        let mut f = e + 2;
        while f < n && bytes[f].is_ascii_digit() {
            f += 1;
        }
        last = f;
    }
    Some((last, &low[pos..last]))
}

fn is_integer(text: &str) -> bool {
    !text.contains(',') && !text.contains('.')
}

/// Strips trailing block id (` ^ab12-cd`) and Obsidian Tasks dates (` ✅ 2026-11-04`), returning
/// cleaned string and extracted `#tags`. Zero allocations on the common path.
fn strip_meta_and_tags(text: &str) -> (Cow<'_, str>, Vec<String>) {
    let has_caret = text.contains('^');
    let has_hash = text.contains('#');
    let has_task_field = !text.is_ascii() && TASK_FIELDS.iter().any(|f| text.contains(f));
    if !has_caret && !has_hash && !has_task_field {
        return (Cow::Borrowed(text), Vec::new());
    }

    let mut t = format!(" {text}");

    // 1. Strip trailing block id: %s%^[%w%-]+%s*$
    if has_caret {
        let trimmed_end = t.trim_end_matches(|c: char| c.is_ascii() && is_ascii_ws(c as u8));
        let b = trimmed_end.as_bytes();
        let mut i = b.len();
        while i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'-') {
            i -= 1;
        }
        if i < b.len() && i >= 2 && b[i - 1] == b'^' && is_ascii_ws(b[i - 2]) {
            t.truncate(i - 2);
        }
    }

    // 2. Strip Obsidian Tasks fields: %s<emoji>%s*%d%d%d%d-%d%d-%d%d
    if has_task_field {
        for field in TASK_FIELDS {
            if !t.contains(field) {
                continue;
            }
            let flen = field.len();
            let mut out = String::with_capacity(t.len());
            let bytes = t.as_bytes();
            let n = bytes.len();
            let mut i = 0;
            while i < n {
                if is_ascii_ws(bytes[i])
                    && i + 1 + flen <= n
                    && &bytes[i + 1..i + 1 + flen] == field.as_bytes()
                {
                    let d_start = skip_ws(bytes, i + 1 + flen);
                    if d_start + 10 <= n && is_iso_date_bytes(&bytes[d_start..d_start + 10]) {
                        i = d_start + 10;
                        continue;
                    }
                }
                let ch = t[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
            t = out;
        }
    }

    // 3. Extract and strip tags: %s(#[^%s#]+)
    let mut tags = Vec::new();
    if has_hash {
        let mut out = String::with_capacity(t.len());
        let bytes = t.as_bytes();
        let n = bytes.len();
        let mut i = 0;
        while i < n {
            if is_ascii_ws(bytes[i]) && i + 1 < n && bytes[i + 1] == b'#' {
                let mut j = i + 2;
                while j < n && !is_ascii_ws(bytes[j]) && bytes[j] != b'#' {
                    j += 1;
                }
                if j > i + 2 {
                    tags.push(t[i + 1..j].to_string());
                    i = j;
                    continue;
                }
            }
            let ch = t[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
        t = out;
    }

    (Cow::Owned(t), tags)
}

fn is_iso_date_bytes(b: &[u8]) -> bool {
    b.len() == 10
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

/// Parses the sets portion after the exercise name.
pub fn parse_sets(rest: &str) -> (Vec<Set>, String) {
    let src: Cow<'_, str> = if rest.contains('×') {
        Cow::Owned(rest.replace('×', "x"))
    } else {
        Cow::Borrowed(rest)
    };
    let bytes = src.as_bytes();
    let n = bytes.len();

    let mut sets: Vec<Set> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut load: Option<Set> = None;
    let mut group: Vec<usize> = Vec::new();
    let mut unloaded_group = false;
    let mut pos = 0usize;

    let add = |set: Set, sets: &mut Vec<Set>, group: &mut Vec<usize>| {
        let idx = sets.len();
        sets.push(set);
        group.push(idx);
    };

    let set_load = |new_load: Set,
                    sets: &mut Vec<Set>,
                    group: &mut Vec<usize>,
                    unloaded_group: &mut bool,
                    load: &mut Option<Set>| {
        if *unloaded_group && !group.is_empty() {
            for &idx in group.iter() {
                sets[idx].weight = new_load.weight;
                sets[idx].unit = new_load.unit.clone();
                sets[idx].bodyweight = new_load.bodyweight;
            }
        } else {
            group.clear();
        }
        *unloaded_group = false;
        *load = Some(new_load);
    };

    while pos < n {
        if is_ascii_ws(bytes[pos]) || matches!(bytes[pos], b',' | b';' | b':') {
            pos += 1;
            continue;
        }

        // MC / BW (bodyweight), optionally "+10 kg" / "-15 kg"
        if bytes[pos].is_ascii_alphabetic() {
            let word_end = read_alpha(bytes, pos);
            let word = &bytes[pos..word_end];
            if is_bodyweight_word(word) {
                let mut bw = Set::empty(None);
                bw.bodyweight = true;
                pos = word_end;
                let p_sign = skip_ws(bytes, pos);
                if p_sign < n && (bytes[p_sign] == b'+' || bytes[p_sign] == b'-') {
                    let sign = bytes[p_sign];
                    let p_num = skip_ws(bytes, p_sign + 1);
                    if let Some((num_end, num_text)) = read_number(&src, p_num) {
                        let p_u = skip_ws(bytes, num_end);
                        let u_end = read_alpha(bytes, p_u);
                        if u_end > p_u
                            && let Some(wu) = weight_unit(&bytes[p_u..u_end])
                        {
                            bw.weight =
                                Some(to_number(num_text) * if sign == b'-' { -1.0 } else { 1.0 });
                            bw.unit = Some(wu.to_string());
                            pos = u_end;
                        }
                    }
                }
                set_load(bw, &mut sets, &mut group, &mut unloaded_group, &mut load);
                continue;
            }
            // "× 5, 5, 4": standalone x before reps
            if eq_ascii_ci(word, b"x") {
                pos = word_end;
                continue;
            }
        }

        // RPE of the sets since the last load
        if bytes[pos] == b'@' {
            let p_rpe = skip_ws(bytes, pos + 1);
            if let Some((rpe_end, rpe_text)) = read_number(&src, p_rpe) {
                let rpe_val = to_number(rpe_text);
                for &idx in &group {
                    sets[idx].rpe = Some(rpe_val);
                }
                group.clear();
                pos = rpe_end;
                continue;
            }
        }

        if let Some((num_end, num_text)) = read_number(&src, pos) {
            let after = num_end;
            let value = to_number(num_text);
            if is_integer(num_text) {
                // Clock: 27:30 or 1:05:00
                if after + 3 <= n
                    && bytes[after] == b':'
                    && bytes[after + 1].is_ascii_digit()
                    && bytes[after + 2].is_ascii_digit()
                    && (after + 3 == n || !bytes[after + 3].is_ascii_digit())
                {
                    let m1 = after + 3;
                    let mm = to_number(&src[after + 1..m1]);
                    let secs = if m1 + 3 <= n
                        && bytes[m1] == b':'
                        && bytes[m1 + 1].is_ascii_digit()
                        && bytes[m1 + 2].is_ascii_digit()
                        && (m1 + 3 == n || !bytes[m1 + 3].is_ascii_digit())
                    {
                        let s1 = m1 + 3;
                        let ss = to_number(&src[m1 + 1..s1]);
                        pos = s1;
                        value * 3600.0 + mm * 60.0 + ss
                    } else {
                        pos = m1;
                        value * 60.0 + mm
                    };
                    if let Some(last) = sets.last_mut()
                        && last.meters.is_some()
                        && last.seconds.is_none()
                    {
                        last.seconds = Some(secs);
                    } else {
                        let mut set = Set::empty(load.as_ref());
                        set.seconds = Some(secs);
                        add(set, &mut sets, &mut group);
                    }
                    continue;
                }

                // N × duration ("3×60 s") or N × reps ("5×5")
                let p_x = skip_ws(bytes, after);
                if p_x < n && (bytes[p_x] == b'x' || bytes[p_x] == b'X') {
                    let x_end = skip_ws(bytes, p_x + 1);
                    if let Some((q_end, q_text)) = read_number(&src, x_end) {
                        let p_u = skip_ws(bytes, q_end);
                        let u_end = read_alpha(bytes, p_u);
                        if u_end > p_u
                            && let Some(mult) = duration_unit(&bytes[p_u..u_end])
                        {
                            let count = if value >= 1.0 {
                                value.min(100.0) as usize
                            } else {
                                0
                            };
                            let secs = to_number(q_text) * mult;
                            for _ in 0..count {
                                let mut set = Set::empty(load.as_ref());
                                set.seconds = Some(secs);
                                add(set, &mut sets, &mut group);
                            }
                            pos = u_end;
                            continue;
                        } else if is_integer(q_text) {
                            if load.is_none() {
                                group.clear();
                                unloaded_group = true;
                            }
                            let count = if value >= 1.0 {
                                value.min(100.0) as usize
                            } else {
                                0
                            };
                            let reps = to_number(q_text) as i64;
                            for _ in 0..count {
                                let mut set = Set::empty(load.as_ref());
                                set.reps = Some(reps);
                                add(set, &mut sets, &mut group);
                            }
                            pos = q_end;
                            continue;
                        }
                    }
                }
            }

            // Quantity: weight (new load), duration, or distance
            let p_u = skip_ws(bytes, after);
            let u_end = read_alpha(bytes, p_u);
            if u_end > p_u {
                let unit_bytes = &bytes[p_u..u_end];
                if let Some(wu) = weight_unit(unit_bytes) {
                    let mut new_load = Set::empty(None);
                    new_load.weight = Some(value);
                    new_load.unit = Some(wu.to_string());
                    set_load(
                        new_load,
                        &mut sets,
                        &mut group,
                        &mut unloaded_group,
                        &mut load,
                    );
                    pos = u_end;
                    continue;
                } else if let Some(mult) = duration_unit(unit_bytes) {
                    let secs = value * mult;
                    if let Some(last) = sets.last_mut()
                        && last.meters.is_some()
                        && last.seconds.is_none()
                    {
                        last.seconds = Some(secs);
                    } else {
                        let mut set = Set::empty(load.as_ref());
                        set.seconds = Some(secs);
                        add(set, &mut sets, &mut group);
                    }
                    pos = u_end;
                    continue;
                } else if let Some(mult) = distance_unit(unit_bytes) {
                    let mut set = Set::empty(load.as_ref());
                    set.meters = Some(value * mult);
                    add(set, &mut sets, &mut group);
                    pos = u_end;
                    continue;
                }
            }

            // Bare number: one set of that many reps ("5,5,4" -> 5, 5, 4)
            let mut int_end = pos;
            while int_end < n && bytes[int_end].is_ascii_digit() {
                int_end += 1;
            }
            let reps = to_number(&src[pos..int_end]) as i64;
            let mut set = Set::empty(load.as_ref());
            set.reps = Some(reps);
            add(set, &mut sets, &mut group);
            pos = int_end;
            continue;
        }

        // Anything else is a note token, kept as written
        let mut stop = pos;
        while stop < n && !is_ascii_ws(bytes[stop]) {
            stop += 1;
        }
        notes.push(src[pos..stop].to_string());
        pos = stop;
    }

    (sets, notes.join(" "))
}

fn starts_sets(word: &str) -> bool {
    let b = word.as_bytes();
    if b.is_empty() {
        return false;
    }
    if b[0].is_ascii_digit() || b[0] == b'@' || is_bodyweight_word(b) {
        return true;
    }
    if b.len() >= 3 && (b[2] == b'+' || b[2] == b'-') {
        let b0 = b[0].to_ascii_lowercase();
        let b1 = b[1].to_ascii_lowercase();
        return (b0 == b'm' || b0 == b'b') && (b1 == b'c' || b1 == b'w');
    }
    false
}

/// Parses one exercise line (e.g. `"[[Przysiad]] 100 kg 5×5"`). Returns `None` for non-exercise lines.
pub fn parse_entry(text: &str) -> Option<Entry> {
    if text.len() > MAX_LINE {
        return None;
    }
    let (cleaned, tags) = strip_meta_and_tags(text);
    let t = trim_ascii(&cleaned);

    let exercise: String;
    let label: Option<String>;
    let rest: &str;
    let linked: bool;

    if let Some(after_open) = t.strip_prefix("[[")
        && let Some(first_close) = after_open.find(']')
        && after_open.as_bytes().get(first_close + 1) == Some(&b']')
    {
        let inner = &after_open[..first_close];
        rest = &after_open[first_close + 2..];
        if let Some((target, alias)) = inner.split_once('|') {
            exercise = trim_ascii(target).to_string();
            let a = trim_ascii(alias);
            label = if a.is_empty() {
                None
            } else {
                Some(a.to_string())
            };
        } else {
            exercise = trim_ascii(inner).to_string();
            label = None;
        }
        linked = true;
    } else {
        let words: Vec<&str> = t.split(' ').collect();
        let mut name_parts: Vec<&str> = Vec::new();
        let mut i = 0;
        while i < words.len() && !starts_sets(words[i]) {
            if !words[i].is_empty() {
                name_parts.push(words[i]);
            }
            i += 1;
        }
        let joined = name_parts.join(" ");
        exercise = joined.strip_suffix(':').unwrap_or(&joined).to_string();
        label = None;
        // Slice `rest` directly from `t` starting at word `i`
        let rest_joined = words[i..].join(" ");
        let (comment, rest_body) = split_comment(&rest_joined);
        if exercise.is_empty() {
            return None;
        }
        let (sets, note_words) = parse_sets(rest_body);
        if sets.is_empty() {
            return None;
        }
        let raw_notes = format!("{note_words} {comment} {}", tags.join(" "));
        let notes = trim_ascii(&raw_notes).to_string();
        return Some(Entry {
            exercise,
            label,
            linked: false,
            sets,
            notes,
        });
    }

    if exercise.is_empty() {
        return None;
    }

    let (comment, rest_body) = split_comment(rest);
    let (sets, note_words) = parse_sets(rest_body);
    if sets.is_empty() {
        return None;
    }
    let raw_notes = format!("{note_words} {comment} {}", tags.join(" "));
    let notes = trim_ascii(&raw_notes).to_string();
    Some(Entry {
        exercise,
        label,
        linked,
        sets,
        notes,
    })
}

fn split_comment(rest: &str) -> (&str, &str) {
    let mut cut = rest.len();
    for needle in ["(", "—", "//"] {
        if let Some(idx) = rest.find(needle)
            && idx < cut
        {
            cut = idx;
        }
    }
    if cut < rest.len() {
        (trim_ascii(&rest[cut..]), &rest[..cut])
    } else {
        ("", rest)
    }
}

// ---- Formatting -------------------------------------------------------------------------------

pub fn format_duration(seconds: f64, comma: bool) -> String {
    if seconds >= 120.0 && (seconds % 60.0) == 0.0 {
        format!("{} min", format_number(seconds / 60.0, None, comma))
    } else {
        format!("{} s", format_number(seconds, None, comma))
    }
}

pub fn format_clock(seconds: f64) -> String {
    let s = (seconds + 0.5).floor() as i64;
    let h = s / 3600;
    let m = (s / 60) % 60;
    let sec = s % 60;
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

pub fn format_distance(meters: f64, comma: bool) -> String {
    if meters >= 1000.0 {
        format!("{} km", format_number(meters / 1000.0, Some(2), comma))
    } else {
        format!("{} m", format_number(meters, None, comma))
    }
}

pub fn format_load(set: &Set, w: &Written, default_unit: &str, comma: bool) -> String {
    if set.bodyweight {
        if let Some(wt) = set.weight
            && wt != 0.0
        {
            let sign = if wt > 0.0 { "+" } else { "-" };
            let u = set.unit.as_deref().unwrap_or(default_unit);
            return format!(
                "{}{sign}{} {u}",
                w.bodyweight,
                format_number(wt.abs(), None, comma)
            );
        }
        return w.bodyweight.to_string();
    }
    if let Some(wt) = set.weight {
        let u = set.unit.as_deref().unwrap_or(default_unit);
        return format!("{} {u}", format_number(wt, None, comma));
    }
    String::new()
}

fn same_group(x: &Set, y: &Set) -> bool {
    x.weight == y.weight
        && x.unit == y.unit
        && x.bodyweight == y.bodyweight
        && x.rpe == y.rpe
        && x.reps.is_some() == y.reps.is_some()
        && x.seconds == y.seconds
        && x.meters.is_none()
        && y.meters.is_none()
}

fn format_group(group: &[Set], w: &Written, default_unit: &str, comma: bool) -> String {
    let first = &group[0];
    let mut parts: Vec<String> = Vec::new();
    let load_text = format_load(first, w, default_unit, comma);
    if let Some(meters) = first.meters {
        let mut s = format_distance(meters, comma);
        if let Some(secs) = first.seconds {
            s.push(' ');
            s.push_str(&format_clock(secs));
        }
        parts.push(s);
    } else if let Some(first_reps) = first.reps {
        let mut all_same = true;
        let mut reps_strs: Vec<String> = Vec::with_capacity(group.len());
        for set in group {
            let r = set.reps.unwrap_or(0);
            reps_strs.push(r.to_string());
            if set.reps != Some(first_reps) {
                all_same = false;
            }
        }
        if !load_text.is_empty() {
            parts.push(load_text);
        }
        if all_same && group.len() > 1 {
            parts.push(format!("{}×{first_reps}", group.len()));
        } else {
            parts.push(format!("× {}", reps_strs.join(", ")));
        }
    } else if let Some(secs) = first.seconds {
        if !load_text.is_empty() && !first.bodyweight {
            parts.push(load_text);
        }
        let d = format_duration(secs, comma);
        if group.len() > 1 {
            parts.push(format!("{}×{d}", group.len()));
        } else {
            parts.push(d);
        }
    }
    if let Some(rpe) = first.rpe {
        parts.push(format!("@{}", format_number(rpe, None, comma)));
    }
    parts.join(" ")
}

/// Formats an entry back into Brulion's canonical spelling.
pub fn format_entry(entry: &Entry, w: &Written, default_unit: &str, comma: bool) -> String {
    let name = if !entry.linked {
        entry.exercise.clone()
    } else if let Some(label) = &entry.label {
        format!("[[{}|{label}]]", entry.exercise)
    } else {
        format!("[[{}]]", entry.exercise)
    };
    let mut groups: Vec<String> = Vec::new();
    let mut start = 0usize;
    while start < entry.sets.len() {
        let mut end = start + 1;
        while end < entry.sets.len() && same_group(&entry.sets[start], &entry.sets[end]) {
            end += 1;
        }
        groups.push(format_group(
            &entry.sets[start..end],
            w,
            default_unit,
            comma,
        ));
        start = end;
    }
    let mut line = format!("{name} {}", groups.join("; "));
    if !entry.notes.is_empty() {
        line.push(' ');
        line.push_str(&entry.notes);
    }
    line
}

// ---- Weigh-in parsing & formatting ------------------------------------------------------------

/// Parses a weigh-in line (`"82,5 kg 18 % rano #waga"`, `"181 lb #weight"`, `"82,5"`).
pub fn parse_weighing(text: &str, default_unit: &str) -> Option<ParsedWeighing> {
    if text.len() > MAX_LINE {
        return None;
    }
    let (cleaned, all_tags) = strip_meta_and_tags(text);
    let mut weight_tag = String::new();
    let mut extra_tags = Vec::new();
    for tag in all_tags {
        let low_name = lower_text(&tag[1..]).unwrap_or_else(|_| tag[1..].to_ascii_lowercase());
        if weight_tag.is_empty() && (low_name == "waga" || low_name == "weight") {
            weight_tag = tag;
        } else {
            extra_tags.push(tag);
        }
    }
    let t = trim_ascii(&cleaned);
    let low = t.to_ascii_lowercase();
    let bytes = low.as_bytes();
    let n = bytes.len();

    let mut weight: Option<f64> = None;
    let mut written: Option<&'static str> = None;
    let mut fat: Option<f64> = None;
    let mut notes: Vec<String> = Vec::new();
    let mut pos = 0usize;

    while pos < n {
        if is_ascii_ws(bytes[pos]) {
            pos += 1;
            continue;
        }
        if let Some((num_end, num_text)) = read_number(&low, pos) {
            let p_pct = skip_ws(bytes, num_end);
            let has_pct = p_pct < n && bytes[p_pct] == b'%';
            if has_pct && fat.is_none() {
                fat = Some(to_number(num_text));
                pos = p_pct + 1;
                continue;
            }
            if weight.is_none() && !has_pct {
                weight = Some(to_number(num_text));
                let p_u = skip_ws(bytes, num_end);
                let u_end = read_alpha(bytes, p_u);
                if u_end > p_u
                    && let Some(wu) = weight_unit(&bytes[p_u..u_end])
                {
                    written = Some(wu);
                    pos = u_end;
                } else {
                    pos = num_end;
                }
                continue;
            }
        }
        let mut stop = pos;
        while stop < n && !is_ascii_ws(bytes[stop]) {
            stop += 1;
        }
        notes.push(t[pos..stop].to_string());
        pos = stop;
    }

    notes.extend(extra_tags);
    let w_val = weight?;
    if w_val <= 0.0 {
        return None;
    }
    Some(ParsedWeighing {
        weight: w_val,
        unit: written.unwrap_or(default_unit).to_string(),
        fat,
        notes: notes.join(" "),
    })
}

pub fn format_weighing(
    weight: f64,
    weight_unit: &str,
    fat: Option<f64>,
    notes: &str,
    tag: Option<&str>,
    w: &Written,
    comma: bool,
) -> String {
    let mut parts = vec![format!(
        "{} {weight_unit}",
        format_number(weight, None, comma)
    )];
    if let Some(f) = fat {
        parts.push(format!("{}{}", format_number(f, Some(1), comma), w.percent));
    }
    if !notes.is_empty() {
        parts.push(notes.to_string());
    }
    let tag_str = match tag {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => format!("#{}", w.weight_tag),
    };
    parts.push(tag_str);
    parts.join(" ")
}

/// Parses a progression step such as `"+2,5 kg"`, `"+5 lb"`, `"2.5"`.
pub fn parse_step(text: Option<&str>) -> Option<f64> {
    let s = text?;
    let bytes = s.as_bytes();
    let mut pos = skip_ws(bytes, 0);
    if pos < bytes.len() && bytes[pos] == b'+' {
        pos = skip_ws(bytes, pos + 1);
    }
    let mut end = pos;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end == pos {
        return None;
    }
    if end < bytes.len() && (bytes[end] == b',' || bytes[end] == b'.') {
        end += 1;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
    }
    Some(to_number(&s[pos..end]))
}
