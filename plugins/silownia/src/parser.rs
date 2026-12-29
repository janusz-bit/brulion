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
                let Some(ch) = t[i..].chars().next() else {
                    break;
                };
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
            let Some(ch) = t[i..].chars().next() else {
                break;
            };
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

fn has_following_unit(bytes: &[u8], after_num: usize) -> bool {
    let p_u = skip_ws(bytes, after_num);
    let u_end = read_alpha(bytes, p_u);
    if u_end <= p_u {
        return false;
    }
    let u = &bytes[p_u..u_end];
    weight_unit(u).is_some() || duration_unit(u).is_some() || distance_unit(u).is_some()
}

fn is_bare_rep_after(src: &str, bytes: &[u8], pos: usize) -> bool {
    let n = bytes.len();
    let p = skip_ws(bytes, pos);
    let Some((end, text)) = read_number(src, p) else {
        return false;
    };
    if !is_integer(text) {
        return false;
    }
    if end < n && (bytes[end] == b':' || bytes[end] == b'x' || bytes[end] == b'X') {
        return false;
    }
    let after_ws = skip_ws(bytes, end);
    if after_ws < n && (bytes[after_ws] == b'x' || bytes[after_ws] == b'X') {
        return false;
    }
    !has_following_unit(bytes, end)
}

/// The largest of the bare integer reps `a, b, c…` from `pos` on; `None` when absent or followed by a unit.
fn largest_listed_rep(src: &str, bytes: &[u8], mut pos: usize) -> Option<f64> {
    let mut top = 0.0_f64;
    let mut count = 0usize;
    loop {
        let p = skip_ws(bytes, pos);
        let mut end = p;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end == p {
            return None;
        }
        if end < bytes.len() && matches!(bytes[end], b':' | b'x' | b'X') {
            return None;
        }
        if has_following_unit(bytes, end) {
            return None;
        }
        top = top.max(to_number(&src[p..end]));
        count += 1;
        let sep = skip_ws(bytes, end);
        if sep >= bytes.len() || bytes[sep] != b',' {
            return (count >= 2).then_some(top);
        }
        pos = sep + 1;
    }
}

/// Whether sets follow a load that ends at `pos` (`60 kg × 5`), as opposed to its RPE, a note,
/// a time/percent/date, or the end of its group (`5×5, 60 kg 3 min przerwy`).
fn has_own_sets(src: &str, bytes: &[u8], pos: usize) -> bool {
    let n = bytes.len();
    let mut p = skip_ws(bytes, pos);
    let saw_x = p < n && matches!(bytes[p], b'x' | b'X');
    if saw_x {
        p = skip_ws(bytes, p + 1);
    }
    let Some((num_end, num_text)) = read_number(src, p) else {
        return false;
    };
    if !is_integer(num_text) {
        return false;
    }
    if num_end < n && matches!(bytes[num_end], b':' | b'%' | b'/' | b'-' | b'.') {
        return false;
    }
    if has_following_unit(bytes, num_end) {
        return false;
    }
    let after_num = skip_ws(bytes, num_end);
    if after_num < n && matches!(bytes[after_num], b'x' | b'X') {
        let m_start = skip_ws(bytes, after_num + 1);
        if let Some((m_end, m_text)) = read_number(src, m_start)
            && is_integer(m_text)
        {
            return !(has_following_unit(bytes, m_end)
                || (m_end < n && matches!(bytes[m_end], b':' | b'%' | b'/' | b'-')));
        }
        return false;
    }
    saw_x
        || after_num == n
        || matches!(bytes[after_num], b',' | b';' | b'@')
        || bytes[after_num].is_ascii_digit()
}

/// Whether a load with an explicit unit (or `MC`/`BW`) without sets of its own follows `pos`,
/// scanning only over numbers, `x`, `,`, `@` RPE, and spaces (stopping at any other word or `;`).
fn has_trailing_load_without_sets(src: &str, bytes: &[u8], mut pos: usize) -> bool {
    let n = bytes.len();
    while pos < n {
        if is_ascii_ws(bytes[pos]) || bytes[pos] == b',' {
            pos += 1;
            continue;
        }
        if bytes[pos] == b'@' {
            let p_rpe = skip_ws(bytes, pos + 1);
            if let Some((rpe_end, _)) = read_number(src, p_rpe) {
                pos = rpe_end;
                continue;
            }
            return false;
        }
        if bytes[pos].is_ascii_alphabetic() {
            let word_end = read_alpha(bytes, pos);
            let word = &bytes[pos..word_end];
            if is_bodyweight_word(word) {
                let mut end = word_end;
                let p_sign = skip_ws(bytes, end);
                if p_sign < n && matches!(bytes[p_sign], b'+' | b'-') {
                    let p_num = skip_ws(bytes, p_sign + 1);
                    if let Some((num_end, _)) = read_number(src, p_num) {
                        let p_u = skip_ws(bytes, num_end);
                        let u_end = read_alpha(bytes, p_u);
                        if u_end > p_u && weight_unit(&bytes[p_u..u_end]).is_some() {
                            end = u_end;
                        } else if p_num == p_sign + 1
                            && (num_end == n
                                || is_ascii_ws(bytes[num_end])
                                || matches!(bytes[num_end], b',' | b';' | b'@' | b'x' | b'X'))
                        {
                            end = num_end;
                        }
                    }
                }
                return !has_own_sets(src, bytes, end);
            }
            if eq_ascii_ci(word, b"x") {
                pos = word_end;
                continue;
            }
            return false;
        }
        if let Some((num_end, _)) = read_number(src, pos) {
            let p_u = skip_ws(bytes, num_end);
            let u_end = read_alpha(bytes, p_u);
            if u_end > p_u {
                let unit_bytes = &bytes[p_u..u_end];
                if weight_unit(unit_bytes).is_some() {
                    return !has_own_sets(src, bytes, u_end);
                }
                if duration_unit(unit_bytes).is_some() || distance_unit(unit_bytes).is_some() {
                    return false;
                }
            }
            if num_end < n && bytes[num_end] == b':' {
                return false;
            }
            pos = num_end;
            continue;
        }
        return false;
    }
    false
}

/// Whether an integer `a` in a new `;` group `a × b` should be read as a weight because a
/// non-bodyweight load `prev_w` is already in force on the line (e.g. `72,5 × 5; 75 × 5`).
fn is_pyramid_weight(prev_w: f64, a: f64, b: f64) -> bool {
    prev_w > 0.0 && (a >= prev_w || (a >= prev_w * 0.5 && a > b && a >= 20.0))
}

fn starts_sets_x_reps(src: &str, bytes: &[u8], pos: usize) -> bool {
    let n = bytes.len();
    let Some((a_end, a_text)) = read_number(src, pos) else {
        return false;
    };
    if !is_integer(a_text) {
        return false;
    }
    let p_x = skip_ws(bytes, a_end);
    if p_x >= n || (bytes[p_x] != b'x' && bytes[p_x] != b'X') {
        return false;
    }
    let b_start = skip_ws(bytes, p_x + 1);
    let Some((b_end, b_text)) = read_number(src, b_start) else {
        return false;
    };
    if !is_integer(b_text) {
        return false;
    }
    let p_u = skip_ws(bytes, b_end);
    let u_end = read_alpha(bytes, p_u);
    !(u_end > p_u && duration_unit(&bytes[p_u..u_end]).is_some())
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
    // After a `,` or `;` a load with sets of its own starts a group; `;` ends the one before.
    let mut after_sep = true;
    let mut new_group = true;
    // Only what follows the waiting sets at once is their bare weight, no number in the notes.
    let mut noted = false;
    // Largest bare/set rep count emitted at the current load (prevents `100 kg 5, 5, 4 3×8` splitting).
    let mut max_rep_at_load = 0.0_f64;
    // The sets at the load in force were written with their count (`4 kg 3×12`): a small number
    // before the next `×` is a count again (`; 4×10`), not a weight.
    let mut counted = false;
    let mut pos = 0usize;

    let add = |set: Set, sets: &mut Vec<Set>, group: &mut Vec<usize>, max_rep: &mut f64| {
        if let Some(r) = set.reps {
            *max_rep = max_rep.max(r as f64);
        }
        let idx = sets.len();
        sets.push(set);
        group.push(idx);
    };

    let set_load = |new_load: Set,
                    sets: &mut Vec<Set>,
                    group: &mut Vec<usize>,
                    unloaded_group: &mut bool,
                    load: &mut Option<Set>,
                    max_rep: &mut f64| {
        if *unloaded_group && !group.is_empty() {
            for &idx in group.iter() {
                sets[idx].weight = new_load.weight;
                sets[idx].unit = new_load.unit.clone();
                sets[idx].bodyweight = new_load.bodyweight;
            }
        } else {
            group.clear();
            *max_rep = 0.0;
        }
        *unloaded_group = false;
        *load = Some(new_load);
    };

    while pos < n {
        if is_ascii_ws(bytes[pos]) || matches!(bytes[pos], b',' | b';' | b':') {
            if matches!(bytes[pos], b',' | b';') {
                after_sep = true;
            }
            if bytes[pos] == b';' {
                new_group = true;
                noted = false;
            }
            pos += 1;
            continue;
        }
        let glued_comma = pos > 0 && bytes[pos - 1] == b',';
        let may_reload = load.is_none() || after_sep;
        let may_start = load.is_none() || new_group;
        let separated = std::mem::take(&mut after_sep);
        let starting_semicolon_group = std::mem::take(&mut new_group);

        // MC / BW (bodyweight), optionally "+10 kg" / "-15 kg" or compact "+10" / "-15"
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
                        let added = to_number(num_text) * if sign == b'-' { -1.0 } else { 1.0 };
                        if u_end > p_u
                            && let Some(wu) = weight_unit(&bytes[p_u..u_end])
                        {
                            bw.weight = Some(added);
                            bw.unit = Some(wu.to_string());
                            pos = u_end;
                        } else if p_num == p_sign + 1
                            && (num_end == n
                                || is_ascii_ws(bytes[num_end])
                                || matches!(bytes[num_end], b',' | b';' | b'@' | b'x' | b'X'))
                        {
                            // Without a unit: the gym's setting (docs/SYNTAX.md "Numbers").
                            bw.weight = Some(added);
                            pos = num_end;
                        }
                    }
                }
                unloaded_group &= !(separated && has_own_sets(&src, bytes, pos));
                set_load(
                    bw,
                    &mut sets,
                    &mut group,
                    &mut unloaded_group,
                    &mut load,
                    &mut max_rep_at_load,
                );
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
                        add(set, &mut sets, &mut group, &mut max_rep_at_load);
                    }
                    continue;
                }

                // N × duration ("3×60 s") or N × reps ("5×5") or unitless `<weight> × 5, 5, 4` / `<weight> × 5×5`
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
                            counted = true;
                            let secs = to_number(q_text) * mult;
                            for _ in 0..count {
                                let mut set = Set::empty(load.as_ref());
                                set.seconds = Some(secs);
                                add(set, &mut sets, &mut group, &mut max_rep_at_load);
                            }
                            pos = u_end;
                            continue;
                        } else if q_text.contains(',') {
                            let list_top = largest_listed_rep(&src, bytes, x_end);
                            let before_next_x = q_end < n && matches!(bytes[q_end], b'x' | b'X');
                            if let Some(top) = list_top
                                && !glued_comma
                                && may_start
                                && value > top
                                && (!is_integer(num_text) || value >= 10.0)
                                && !has_trailing_load_without_sets(&src, bytes, p_x + 1)
                            {
                                unloaded_group &= !separated;
                                let mut new_load = Set::empty(None);
                                new_load.weight = Some(value);
                                set_load(
                                    new_load,
                                    &mut sets,
                                    &mut group,
                                    &mut unloaded_group,
                                    &mut load,
                                    &mut max_rep_at_load,
                                );
                                counted = false;
                                pos = p_x + 1;
                                continue;
                            }
                            if (list_top.is_some() || before_next_x)
                                && let Some((first_reps, _)) = q_text.split_once(',')
                                && is_integer(first_reps)
                            {
                                if may_start {
                                    group.clear();
                                    unloaded_group = true;
                                }
                                let count = if value >= 1.0 {
                                    value.min(100.0) as usize
                                } else {
                                    0
                                };
                                counted = true;
                                let reps = to_number(first_reps) as i64;
                                for _ in 0..count {
                                    let mut set = Set::empty(load.as_ref());
                                    set.reps = Some(reps);
                                    add(set, &mut sets, &mut group, &mut max_rep_at_load);
                                }
                                pos = x_end + first_reps.len();
                                continue;
                            }
                        } else if is_integer(q_text) {
                            let q_val = to_number(q_text);
                            let trailing_load =
                                has_trailing_load_without_sets(&src, bytes, p_x + 1);
                            // Check unitless `<weight> × <rep1>, <rep2>...` (e.g. `60 × 5, 5, 4`).
                            // An integer weight requires `>= 10` so `5×3, 2` and `6×5, 4` stay counts.
                            let comma_rep_list = !glued_comma
                                && !trailing_load
                                && may_start
                                && q_end < n
                                && bytes[q_end] == b','
                                && is_bare_rep_after(&src, bytes, q_end + 1)
                                && largest_listed_rep(&src, bytes, x_end)
                                    .is_some_and(|top| value > top)
                                && (!is_integer(num_text) || value >= 10.0);
                            let has_third_x = p_u < n && (bytes[p_u] == b'x' || bytes[p_u] == b'X');
                            // Check unitless `<weight> × <sets>×<reps>` (e.g. `60 × 5×5`, `60 × 5 × 5`, `60x5x5`),
                            // deciding by which `x` has no spaces beside it, and falling back to `a > c`.
                            let ab_attached = p_x == after && x_end == p_x + 1;
                            let bc_attached = p_u == q_end && has_third_x && {
                                let r_start = skip_ws(bytes, p_u + 1);
                                r_start == p_u + 1
                                    && read_number(&src, r_start).is_some_and(|(r_end, r_text)| {
                                        is_integer(r_text) && !has_following_unit(bytes, r_end)
                                    })
                            };
                            let same_attach_weight_first =
                                ab_attached == bc_attached && has_third_x && {
                                    let r_start = skip_ws(bytes, p_u + 1);
                                    if let Some((r_end, r_text)) = read_number(&src, r_start) {
                                        is_integer(r_text)
                                            && !has_following_unit(bytes, r_end)
                                            && value > to_number(r_text)
                                    } else {
                                        false
                                    }
                                };
                            // Unitless pyramid after `;` when a weight is already in force (`72,5 × 5; 75 × 5`).
                            // A whole number below 10 stays a count after counted sets (`4 kg 3×12; 4×10`).
                            let pyramid_weight = !glued_comma
                                && !trailing_load
                                && !has_third_x
                                && starting_semicolon_group
                                && (value >= 10.0 || !counted)
                                && load.as_ref().is_some_and(|l| {
                                    !l.bodyweight
                                        && l.weight
                                            .is_some_and(|pw| is_pyramid_weight(pw, value, q_val))
                                });
                            if comma_rep_list
                                || pyramid_weight
                                || (!glued_comma
                                    && !trailing_load
                                    && may_start
                                    && ((bc_attached && !ab_attached) || same_attach_weight_first))
                            {
                                unloaded_group &= !separated;
                                let mut new_load = Set::empty(None);
                                new_load.weight = Some(value);
                                set_load(
                                    new_load,
                                    &mut sets,
                                    &mut group,
                                    &mut unloaded_group,
                                    &mut load,
                                    &mut max_rep_at_load,
                                );
                                counted = false;
                                pos = p_x + 1;
                                continue;
                            }

                            if may_start {
                                group.clear();
                                unloaded_group = true;
                            }
                            let count = if value >= 1.0 {
                                value.min(100.0) as usize
                            } else {
                                0
                            };
                            counted = true;
                            let reps = q_val as i64;
                            for _ in 0..count {
                                let mut set = Set::empty(load.as_ref());
                                set.reps = Some(reps);
                                add(set, &mut sets, &mut group, &mut max_rep_at_load);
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
                    unloaded_group &= !(separated && has_own_sets(&src, bytes, u_end));
                    set_load(
                        new_load,
                        &mut sets,
                        &mut group,
                        &mut unloaded_group,
                        &mut load,
                        &mut max_rep_at_load,
                    );
                    counted &= !group.is_empty();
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
                        add(set, &mut sets, &mut group, &mut max_rep_at_load);
                    }
                    pos = u_end;
                    continue;
                } else if let Some(mult) = distance_unit(unit_bytes) {
                    let mut set = Set::empty(load.as_ref());
                    set.meters = Some(value * mult);
                    add(set, &mut sets, &mut group, &mut max_rep_at_load);
                    pos = u_end;
                    continue;
                }
            }

            // Unambiguous unitless weight (`docs/SYNTAX.md` "Numbers"):
            // Skip compact comma lists like `5,5,4` where `after` points at `,`, and numbers
            // glued directly to a preceding comma (`5,5,4,3x8`).
            let in_compact_list = after < n && bytes[after] == b',';
            if !in_compact_list && !glued_comma {
                let next_ws = skip_ws(bytes, after);
                // (i) `<weight> <sets>×<reps>` (e.g. `60 5×5`, `72,5 5×5`)
                // After a comma with a load in force, a bare integer before `N×M` only reloads
                // when it is larger than the reps already listed at that load.
                let before_sets_x_reps = next_ws > after
                    && starts_sets_x_reps(&src, bytes, next_ws)
                    && (!is_integer(num_text)
                        || load.is_none()
                        || starting_semicolon_group
                        || max_rep_at_load == 0.0
                        || value > max_rep_at_load
                        || load.as_ref().is_some_and(|l| {
                            !l.bodyweight && l.weight.is_some_and(|pw| pw > 0.0 && value >= pw)
                        }));
                // (ii) `<decimal_weight> [x] <reps>` (e.g. `72,5 × 5, 5, 4`, `72,5 × 10`, `72,5 10`, `72,5 5,5,4`, `72,5 × 5,5`)
                // but `10,10 8,8` are repetitions in pairs.
                let decimal_before_reps = !is_integer(num_text) && {
                    let has_x = next_ws < n && (bytes[next_ws] == b'x' || bytes[next_ws] == b'X');
                    let tail = if has_x {
                        skip_ws(bytes, next_ws + 1)
                    } else {
                        next_ws
                    };
                    if let Some((t_end, t_text)) = read_number(&src, tail) {
                        let compact_list = t_text.contains(',')
                            && (has_x
                                || (t_end < n
                                    && bytes[t_end] == b','
                                    && is_bare_rep_after(&src, bytes, t_end + 1)));
                        (compact_list || is_integer(t_text))
                            && !(t_end < n && bytes[t_end] == b':')
                            && !has_following_unit(bytes, t_end)
                    } else {
                        false
                    }
                };
                let trailing_load = has_trailing_load_without_sets(&src, bytes, after);
                let in_reserve = {
                    let end = read_alpha(bytes, next_ws);
                    eq_ascii_ci(&bytes[next_ws..end], b"rir")
                        || eq_ascii_ci(&bytes[next_ws..end], b"rpe")
                };
                // (iii) retroactive `<sets>×<reps> [x] <weight>` (e.g. `5×5 60`, `5 × 5 × 60`, `5×5 72,5`)
                let retroactive_weight = unloaded_group
                    && !in_reserve
                    && !group.is_empty()
                    && !separated
                    && !noted
                    && !trailing_load
                    && (after == n
                        || is_ascii_ws(bytes[after])
                        || matches!(bytes[after], b';' | b'@'));
                if (!trailing_load && may_reload && (before_sets_x_reps || decimal_before_reps))
                    || retroactive_weight
                {
                    unloaded_group &= retroactive_weight;
                    let mut new_load = Set::empty(None);
                    new_load.weight = Some(value);
                    set_load(
                        new_load,
                        &mut sets,
                        &mut group,
                        &mut unloaded_group,
                        &mut load,
                        &mut max_rep_at_load,
                    );
                    counted &= retroactive_weight;
                    pos = after;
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
            add(set, &mut sets, &mut group, &mut max_rep_at_load);
            pos = int_end;
            continue;
        }

        // Anything else is a note token, kept as written
        let mut stop = pos;
        while stop < n && !is_ascii_ws(bytes[stop]) && bytes[stop] != b';' {
            stop += 1;
        }
        notes.push(src[pos..stop].to_string());
        noted = true;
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
        let notes = join_notes(&note_words, comment, &tags);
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
    let notes = join_notes(&note_words, comment, &tags);
    Some(Entry {
        exercise,
        label,
        linked,
        sets,
        notes,
    })
}

/// Returns `true` when an explicit weight with a unit (`kg`/`lb`/`lbs`) or `MC`/`BW` in the
/// sets portion of `text` (outside comments, tags, and metadata) ended up in no set of `entry`.
/// Used by `cmd_tidy` so an unexpected spelling never silently erases a written weight.
pub fn loses_explicit_weight(text: &str, entry: &Entry) -> bool {
    let (cleaned, _tags) = strip_meta_and_tags(text);
    let t = trim_ascii(&cleaned);
    let rest_owned: String;
    let rest: &str = if let Some(after_open) = t.strip_prefix("[[")
        && let Some(first_close) = after_open.find(']')
        && after_open.as_bytes().get(first_close + 1) == Some(&b']')
    {
        &after_open[first_close + 2..]
    } else {
        let words: Vec<&str> = t.split(' ').collect();
        let mut i = 0;
        while i < words.len() && !starts_sets(words[i]) {
            i += 1;
        }
        rest_owned = words[i..].join(" ");
        &rest_owned
    };
    let (_comment, body) = split_comment(rest);
    let bytes = body.as_bytes();
    let n = bytes.len();
    let mut pos = 0usize;
    let mut saw_bw = false;
    while pos < n {
        if bytes[pos].is_ascii_alphabetic() {
            let prev_ok = pos == 0 || !bytes[pos - 1].is_ascii_alphanumeric();
            let word_end = read_alpha(bytes, pos);
            if prev_ok && is_bodyweight_word(&bytes[pos..word_end]) {
                saw_bw = true;
                let mut end = word_end;
                let p_sign = skip_ws(bytes, end);
                if p_sign < n && matches!(bytes[p_sign], b'+' | b'-') {
                    let sign = if bytes[p_sign] == b'-' { -1.0 } else { 1.0 };
                    let p_num = skip_ws(bytes, p_sign + 1);
                    if let Some((num_end, num_text)) = read_number(body, p_num) {
                        let p_u = skip_ws(bytes, num_end);
                        let u_end = read_alpha(bytes, p_u);
                        if u_end > p_u
                            && let Some(wu) = weight_unit(&bytes[p_u..u_end])
                        {
                            let val = to_number(num_text) * sign;
                            let kept = entry.sets.iter().any(|s| {
                                s.bodyweight
                                    && s.unit.as_deref() == Some(wu)
                                    && s.weight.is_some_and(|w| (w - val).abs() < 1e-6)
                            });
                            if !kept {
                                return true;
                            }
                            end = u_end;
                        }
                    }
                }
                pos = end;
                continue;
            }
            pos = word_end;
            continue;
        }
        if bytes[pos].is_ascii_digit()
            && (pos == 0 || (!bytes[pos - 1].is_ascii_alphanumeric() && bytes[pos - 1] != b'@'))
            && let Some((num_end, num_text)) = read_number(body, pos)
        {
            let p_u = skip_ws(bytes, num_end);
            let u_end = read_alpha(bytes, p_u);
            if u_end > p_u
                && let Some(wu) = weight_unit(&bytes[p_u..u_end])
            {
                let val = to_number(num_text);
                let kept = entry.sets.iter().any(|s| {
                    !s.bodyweight
                        && s.unit.as_deref() == Some(wu)
                        && s.weight.is_some_and(|w| (w - val).abs() < 1e-6)
                });
                if !kept {
                    return true;
                }
                pos = u_end;
                continue;
            }
            pos = num_end;
            continue;
        }
        pos += 1;
    }
    saw_bw && !entry.sets.iter().any(|s| s.bodyweight)
}

/// Note words, the comment and the tags, one space apart (an empty part adds no space).
fn join_notes(note_words: &str, comment: &str, tags: &[String]) -> String {
    let mut notes = String::new();
    for part in [note_words, comment]
        .into_iter()
        .chain(tags.iter().map(String::as_str))
    {
        let part = trim_ascii(part);
        if part.is_empty() {
            continue;
        }
        if !notes.is_empty() {
            notes.push(' ');
        }
        notes.push_str(part);
    }
    notes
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
        if !load_text.is_empty() {
            parts.push(load_text);
        }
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
        if !load_text.is_empty() {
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

/// A parsed progression step (`progresja::` / `progression::`) with its optional explicit unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    pub amount: f64,
    pub unit: Option<&'static str>,
}

/// Parses a progression step such as `"+2,5 kg"`, `"+5 lb"`, `"+5 lbs"`, `"2.5"`.
pub fn parse_step(text: Option<&str>) -> Option<Step> {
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
    let amount = to_number(&s[pos..end]);
    if !amount.is_finite() {
        return None;
    }
    let p_u = skip_ws(bytes, end);
    let u_end = read_alpha(bytes, p_u);
    let unit = if u_end > p_u {
        weight_unit(&bytes[p_u..u_end])
    } else {
        None
    };
    Some(Step { amount, unit })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{WRITTEN_EN, WRITTEN_PL};

    fn entry(text: &str) -> Entry {
        parse_entry(text).unwrap_or_else(|| panic!("not an exercise line: {text:?}"))
    }

    fn reps(sets: &[Set]) -> Vec<Option<i64>> {
        sets.iter().map(|s| s.reps).collect()
    }

    fn weights(sets: &[Set]) -> Vec<Option<f64>> {
        sets.iter().map(|s| s.weight).collect()
    }

    #[test]
    fn to_number_reads_dot_and_comma_decimals() {
        assert_eq!(to_number("72,5"), 72.5);
        assert_eq!(to_number("72.5"), 72.5);
        assert_eq!(to_number("0,25"), 0.25);
        assert_eq!(to_number("100"), 100.0);
        assert_eq!(to_number("2."), 2.0);
        assert_eq!(to_number("999999999999999"), 999_999_999_999_999.0);
        // Past the 15-byte fast path: the standard parser, comma or dot.
        assert_eq!(to_number("1234567890123456"), 1_234_567_890_123_456.0);
        assert_eq!(to_number("12345678901234,5"), 12_345_678_901_234.5);
        assert_eq!(to_number(""), 0.0);
        assert_eq!(to_number("abc"), 0.0);
        assert_eq!(to_number("1,2,3"), 0.0);
    }

    #[test]
    fn read_number_is_anchored_and_takes_one_decimal_separator() {
        assert_eq!(read_number("72,5 kg", 0), Some((4, "72,5")));
        assert_eq!(read_number("72.5kg", 0), Some((4, "72.5")));
        assert_eq!(read_number("5,", 0), Some((1, "5")));
        assert_eq!(read_number("5,5,4", 0), Some((3, "5,5")));
        assert_eq!(read_number("x5", 0), None);
        assert_eq!(read_number("x5", 1), Some((2, "5")));
        assert_eq!(read_number("", 0), None);
    }

    #[test]
    fn units_are_case_insensitive() {
        assert_eq!(weight_unit(b"KG"), Some("kg"));
        assert_eq!(weight_unit(b"lbs"), Some("lb"));
        assert_eq!(weight_unit(b"Lb"), Some("lb"));
        assert_eq!(weight_unit(b"kgs"), None);
        assert_eq!(duration_unit(b"SEK"), Some(1.0));
        assert_eq!(duration_unit(b"sec"), Some(1.0));
        assert_eq!(duration_unit(b"min"), Some(60.0));
        assert_eq!(duration_unit(b"h"), Some(3600.0));
        assert_eq!(duration_unit(b"ms"), None);
        assert_eq!(distance_unit(b"KM"), Some(1000.0));
        assert_eq!(distance_unit(b"m"), Some(1.0));
        assert_eq!(distance_unit(b"mi"), None);
    }

    #[test]
    fn sets_with_decimal_comma_and_dot_weights() {
        for text in [
            "Przysiad 72,5 kg 5×5",
            "Przysiad 72.5 kg 5x5",
            "Przysiad 72,5kg 5 X 5",
        ] {
            let e = entry(text);
            assert_eq!(e.exercise, "Przysiad", "{text}");
            assert_eq!(e.sets.len(), 5, "{text}");
            assert!(e.sets.iter().all(|s| s.weight == Some(72.5)), "{text}");
            assert!(
                e.sets.iter().all(|s| s.unit.as_deref() == Some("kg")),
                "{text}"
            );
            assert!(e.sets.iter().all(|s| s.reps == Some(5)), "{text}");
            assert!(!e.linked);
        }
    }

    #[test]
    fn pounds_are_a_unit_of_their_own() {
        let e = entry("Bench press 225 lbs 3×5");
        assert_eq!(e.sets.len(), 3);
        assert_eq!(e.sets[0].weight, Some(225.0));
        assert_eq!(e.sets[0].unit.as_deref(), Some("lb"));
        let e = entry("Bench press 135 LB 8");
        assert_eq!(e.sets[0].unit.as_deref(), Some("lb"));
        assert_eq!(reps(&e.sets), vec![Some(8)]);
    }

    #[test]
    fn bare_rep_lists_and_load_changes() {
        let e = entry("[[Wyciskanie]] 80 kg 5, 5, 4; 85 kg 3");
        assert!(e.linked);
        assert_eq!(reps(&e.sets), vec![Some(5), Some(5), Some(4), Some(3)]);
        assert_eq!(
            weights(&e.sets),
            vec![Some(80.0), Some(80.0), Some(80.0), Some(85.0)]
        );
        // "5,5,4" reads "5,5" as a decimal first: still three sets of whole reps.
        let e = entry("Wiosłowanie 60 kg 5,5,4");
        assert_eq!(reps(&e.sets), vec![Some(5), Some(5), Some(4)]);
        let e = entry("Martwy ciąg 140 kg × 5, 5, 3");
        assert_eq!(reps(&e.sets), vec![Some(5), Some(5), Some(3)]);
    }

    #[test]
    fn sets_written_before_their_load_take_it() {
        let e = entry("Przysiad 3×5 100 kg");
        assert_eq!(e.sets.len(), 3);
        assert!(e.sets.iter().all(|s| s.weight == Some(100.0)));
        // Only the unloaded group takes the later load; a loaded group keeps its own.
        let e = entry("Przysiad 60 kg 2×5 100 kg 1×3");
        assert_eq!(weights(&e.sets), vec![Some(60.0), Some(60.0), Some(100.0)]);
    }

    #[test]
    fn set_counts_are_capped_and_zero_counts_add_nothing() {
        let e = entry("Przysiad 100 kg 1000×5");
        assert_eq!(e.sets.len(), 100);
        assert!(parse_entry("Przysiad 100 kg 0×5").is_none());
        let (sets, _) = parse_sets("0×60 s");
        assert!(sets.is_empty());
        let (sets, _) = parse_sets("500×30 s");
        assert_eq!(sets.len(), 100);
        assert!(sets.iter().all(|s| s.seconds == Some(30.0)));
    }

    #[test]
    fn huge_numbers_do_not_panic() {
        let e = entry("Przysiad 99999999999999999999 kg 99999999999999999999");
        assert_eq!(e.sets[0].weight, Some(1e20));
        assert_eq!(e.sets[0].reps, Some(i64::MAX));
        let e = entry("Przysiad 0 kg 0");
        assert_eq!(e.sets[0].weight, Some(0.0));
        assert_eq!(e.sets[0].reps, Some(0));
    }

    #[test]
    fn negative_numbers_are_notes_not_loads() {
        assert!(parse_entry("Przysiad -5 kg").is_none());
        let e = entry("Przysiad 5 -2");
        assert_eq!(reps(&e.sets), vec![Some(5)]);
        assert_eq!(e.notes, "-2");
    }

    #[test]
    fn bodyweight_with_and_without_added_load() {
        let e = entry("Podciąganie MC 3×8");
        assert_eq!(e.exercise, "Podciąganie");
        assert_eq!(e.sets.len(), 3);
        assert!(e.sets.iter().all(|s| s.bodyweight && s.weight.is_none()));

        let e = entry("Dips bw +10 kg 3×8");
        assert_eq!(e.exercise, "Dips");
        assert!(e.sets.iter().all(|s| s.bodyweight));
        assert!(e.sets.iter().all(|s| s.weight == Some(10.0)));
        assert_eq!(e.sets[0].unit.as_deref(), Some("kg"));

        let e = entry("Podciąganie BW-15,5 lb 5");
        assert_eq!(e.sets[0].weight, Some(-15.5));
        assert_eq!(e.sets[0].unit.as_deref(), Some("lb"));
        assert!(e.sets[0].bodyweight);

        // A sign without a unit leaves the load off and the rest as notes.
        let e = entry("Pompki MC + 5 10");
        assert!(e.sets.iter().all(|s| s.bodyweight && s.weight.is_none()));
        assert_eq!(reps(&e.sets), vec![Some(5), Some(10)]);
        assert_eq!(e.notes, "+");
    }

    #[test]
    fn rpe_applies_to_the_sets_since_the_last_marker() {
        let e = entry("Przysiad 100 kg 3×5 @8 1×3 @ 9,5");
        let rpes: Vec<_> = e.sets.iter().map(|s| s.rpe).collect();
        assert_eq!(rpes, vec![Some(8.0), Some(8.0), Some(8.0), Some(9.5)]);
        // A bare "@" with no number is a note.
        let e = entry("Przysiad 100 kg 5 @ ciężko");
        assert_eq!(e.sets[0].rpe, None);
        assert_eq!(e.notes, "@ ciężko");
        assert!(starts_sets("@8"));
    }

    #[test]
    fn durations_clocks_and_distances() {
        let (sets, notes) = parse_sets("3×60 s");
        assert_eq!(sets.len(), 3);
        assert!(
            sets.iter()
                .all(|s| s.seconds == Some(60.0) && s.reps.is_none())
        );
        assert_eq!(notes, "");

        let (sets, _) = parse_sets("2 min");
        assert_eq!(sets[0].seconds, Some(120.0));
        let (sets, _) = parse_sets("1 h");
        assert_eq!(sets[0].seconds, Some(3600.0));

        let (sets, _) = parse_sets("5 km 27:30");
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].meters, Some(5000.0));
        assert_eq!(sets[0].seconds, Some(27.0 * 60.0 + 30.0));

        let (sets, _) = parse_sets("10 km 1:05:00");
        assert_eq!(sets[0].seconds, Some(3900.0));

        let (sets, _) = parse_sets("400 m 90 s");
        assert_eq!(sets[0].meters, Some(400.0));
        assert_eq!(sets[0].seconds, Some(90.0));

        // A clock on its own is a timed set; "5:5" is no clock but two rep sets.
        let (sets, _) = parse_sets("27:30");
        assert_eq!(sets[0].seconds, Some(1650.0));
        let (sets, _) = parse_sets("5:5");
        assert_eq!(reps(&sets), vec![Some(5), Some(5)]);
        // Three digits after the colon are no clock either.
        let (sets, _) = parse_sets("1:300");
        assert_eq!(reps(&sets), vec![Some(1), Some(300)]);
    }

    #[test]
    fn notes_comments_and_supersets() {
        let e = entry("Wyciskanie sztangi leżąc 80 kg 5×5 — żółw tempo");
        assert_eq!(e.exercise, "Wyciskanie sztangi leżąc");
        assert_eq!(e.sets.len(), 5);
        assert_eq!(e.notes, "— żółw tempo");

        let e = entry("Wyciskanie sztangi leżąc — żółw 80 kg 5×5");
        assert_eq!(e.exercise, "Wyciskanie sztangi leżąc — żółw");
        assert_eq!(e.sets.len(), 5);
        assert_eq!(e.notes, "");

        let e = entry("Przysiad: 100 kg 5 (ból kolana) // jutro lżej");
        assert_eq!(e.exercise, "Przysiad");
        assert_eq!(e.notes, "(ból kolana) // jutro lżej");

        let e = entry("[[Wiosłowanie|row]] 60 kg 3×10 superseria z pompkami #plecy");
        assert_eq!(e.exercise, "Wiosłowanie");
        assert_eq!(e.label.as_deref(), Some("row"));
        assert_eq!(e.sets.len(), 3);
        assert_eq!(e.notes, "superseria z pompkami #plecy");
    }

    #[test]
    fn polish_names_survive_every_path() {
        let e = entry("[[Ćwiczenie źdźbła ąęłńóśżź]] 12,5 kg 3×12");
        assert_eq!(e.exercise, "Ćwiczenie źdźbła ąęłńóśżź");
        assert_eq!(e.sets.len(), 3);
        let e = entry("Żółć 5");
        assert_eq!(e.exercise, "Żółć");
        let e = entry("Łydki stojąc 40 kg 4×15 ✅ 2026-11-04 ^ab12-cd");
        assert_eq!(e.exercise, "Łydki stojąc");
        assert_eq!(e.sets.len(), 4);
        assert_eq!(e.notes, "");
        // A non-ASCII note after the sets is kept byte for byte.
        let e = entry("Wykroki 20 kg 3×10 ąę żółw");
        assert_eq!(e.notes, "ąę żółw");
    }

    #[test]
    fn links_aliases_and_broken_links() {
        let e = entry("[[ Przysiad | squat ]] 100 kg 5");
        assert_eq!(e.exercise, "Przysiad");
        assert_eq!(e.label.as_deref(), Some("squat"));
        let e = entry("[[Przysiad|]] 100 kg 5");
        assert_eq!(e.label, None);
        assert!(parse_entry("[[]] 100 kg 5").is_none());
        assert!(parse_entry("[[ ]] 100 kg 5").is_none());
        // "[[a]b]]" is no link: the non-link path takes the whole word as the name.
        let e = entry("[[a]b]] 5");
        assert!(!e.linked);
        assert_eq!(e.exercise, "[[a]b]]");
    }

    #[test]
    fn non_exercise_lines_are_refused() {
        for text in [
            "",
            "   ",
            "Trening B",
            "100 kg 5×5",
            "Przysiad",
            "Przysiad 100 kg",
            "Przysiad ciężko",
            "#trening",
            "[[Przysiad]]",
            "[[Przysiad]] (bez serii)",
        ] {
            assert!(parse_entry(text).is_none(), "{text:?}");
        }
        let long = format!("Przysiad 5 {}", "a".repeat(MAX_LINE));
        assert!(parse_entry(&long).is_none());
        let at_limit = format!("Przysiad 5 {}", "a".repeat(MAX_LINE - 11));
        assert_eq!(at_limit.len(), MAX_LINE);
        assert!(parse_entry(&at_limit).is_some());
    }

    #[test]
    fn meta_tags_block_ids_and_task_dates_are_stripped() {
        let (t, tags) = strip_meta_and_tags("Przysiad 5 #nogi #siła ^blk-1");
        assert_eq!(t, " Przysiad 5");
        assert_eq!(tags, vec!["#nogi", "#siła"]);
        let (t, tags) = strip_meta_and_tags("Przysiad 5");
        assert!(matches!(t, Cow::Borrowed(_)));
        assert!(tags.is_empty());
        // A caret inside a word is no block id; "#" alone is no tag.
        let (t, tags) = strip_meta_and_tags("a^b # c");
        assert_eq!(t, " a^b # c");
        assert!(tags.is_empty());
        let (t, _) = strip_meta_and_tags("Bieg 5 km 📅 2026-11-04 ⏳ 2026-1-04");
        assert_eq!(t, " Bieg 5 km ⏳ 2026-1-04");
        let e = entry("Przysiad 100 kg 5 #nogi");
        assert_eq!(e.notes, "#nogi");
    }

    #[test]
    fn step_parsing() {
        assert_eq!(
            parse_step(Some("+2,5 kg")),
            Some(Step {
                amount: 2.5,
                unit: Some("kg")
            })
        );
        assert_eq!(
            parse_step(Some("+ 5 lb")),
            Some(Step {
                amount: 5.0,
                unit: Some("lb")
            })
        );
        assert_eq!(
            parse_step(Some("+5 lbs")),
            Some(Step {
                amount: 5.0,
                unit: Some("lb")
            })
        );
        assert_eq!(
            parse_step(Some("  2.5")),
            Some(Step {
                amount: 2.5,
                unit: None
            })
        );
        assert_eq!(
            parse_step(Some("10")),
            Some(Step {
                amount: 10.0,
                unit: None
            })
        );
        assert_eq!(
            parse_step(Some("0 kg")),
            Some(Step {
                amount: 0.0,
                unit: Some("kg")
            })
        );
        assert_eq!(parse_step(Some("-2,5")), None);
        assert_eq!(parse_step(Some("kg")), None);
        assert_eq!(parse_step(Some("")), None);
        assert_eq!(parse_step(None), None);
    }

    #[test]
    fn unitless_weights_and_unloaded_lines() {
        for (text, want_w, want_reps) in [
            ("Przysiad 60 5×5", 60.0, vec![Some(5); 5]),
            ("Wyciskanie leżąc 72,5 5×5", 72.5, vec![Some(5); 5]),
            ("Przysiad 60 × 5×5", 60.0, vec![Some(5); 5]),
            ("Przysiad 60 × 5 × 5", 60.0, vec![Some(5); 5]),
            ("Przysiad 60x5x5", 60.0, vec![Some(5); 5]),
            ("Przysiad 5×5 60", 60.0, vec![Some(5); 5]),
            ("Przysiad 5 × 5 × 60", 60.0, vec![Some(5); 5]),
            ("Przysiad 5×5 × 60", 60.0, vec![Some(5); 5]),
            ("Przysiad 5x5x60", 60.0, vec![Some(5); 5]),
            ("Przysiad 3x8x60", 60.0, vec![Some(8); 3]),
            ("Przysiad 5 × 5 × 72,5", 72.5, vec![Some(5); 5]),
            ("Przysiad 5x5x72,5", 72.5, vec![Some(5); 5]),
            ("Przysiad 72,5 × 5 × 5", 72.5, vec![Some(5); 5]),
            ("Przysiad 72,5x5x5", 72.5, vec![Some(5); 5]),
            (
                "Martwy ciąg 60 × 5, 5, 4",
                60.0,
                vec![Some(5), Some(5), Some(4)],
            ),
            (
                "Martwy ciąg 60 × 5,5,4",
                60.0,
                vec![Some(5), Some(5), Some(4)],
            ),
            ("Martwy ciąg 60 × 5,5", 60.0, vec![Some(5), Some(5)]),
            (
                "Wiosłowanie 72,5 × 5,5,4",
                72.5,
                vec![Some(5), Some(5), Some(4)],
            ),
            (
                "Wiosłowanie 72,5 5, 5, 4",
                72.5,
                vec![Some(5), Some(5), Some(4)],
            ),
            ("Wyciskanie 72,5 10", 72.5, vec![Some(10)]),
            ("Wyciskanie 72,5 × 10", 72.5, vec![Some(10)]),
        ] {
            let e = entry(text);
            assert_eq!(reps(&e.sets), want_reps, "{text}");
            assert!(
                e.sets
                    .iter()
                    .all(|s| s.weight == Some(want_w) && s.unit.is_none()),
                "{text}: {:?}",
                e.sets
            );
        }

        // Unloaded lines remain unloaded.
        for (text, want_reps) in [
            ("Podciąganie 3×8", vec![Some(8); 3]),
            (
                "Podciąganie 3×8, 10",
                vec![Some(8), Some(8), Some(8), Some(10)],
            ),
            (
                "Podciąganie 2×8, 6, 5",
                vec![Some(8), Some(8), Some(6), Some(5)],
            ),
            (
                "Podciąganie 3×8,10,6",
                vec![Some(8), Some(8), Some(8), Some(10), Some(6)],
            ),
            ("Pompki 5, 5, 4", vec![Some(5), Some(5), Some(4)]),
            ("Pompki 5,5,4", vec![Some(5), Some(5), Some(4)]),
            ("Brzuszki 10", vec![Some(10)]),
            ("Przysiad 60 × 5", vec![Some(5); 60]),
        ] {
            let e = entry(text);
            assert_eq!(reps(&e.sets), want_reps, "{text}");
            assert!(
                e.sets.iter().all(|s| s.weight.is_none()),
                "{text}: {:?}",
                e.sets
            );
        }

        // Trailing words / numbers / dates must not become a weight on unloaded sets.
        for text in ["A 3×8 RIR 2", "A 3×8 tempo 3-1-2", "A 3×8 2026-12-17"] {
            let e = entry(text);
            assert!(
                e.sets.iter().all(|s| s.weight.is_none()),
                "{text} gained spurious weight: {:?}",
                e.sets
            );
        }

        // Explicit/existing load must never be replaced by a rep list or bare integer.
        let e = entry("[[A]] 100 kg 3×5, 3");
        assert_eq!(reps(&e.sets), vec![Some(5), Some(5), Some(5), Some(3)]);
        assert!(
            e.sets
                .iter()
                .all(|s| s.weight == Some(100.0) && s.unit.as_deref() == Some("kg"))
        );
        assert_eq!(
            format_entry(&e, &WRITTEN_PL, "kg", true),
            "[[A]] 100 kg × 5, 5, 5, 3"
        );

        let e = entry("[[A]] 100 kg 3×5,3");
        assert_eq!(reps(&e.sets), vec![Some(5), Some(5), Some(5), Some(3)]);
        assert!(
            e.sets
                .iter()
                .all(|s| s.weight == Some(100.0) && s.unit.as_deref() == Some("kg"))
        );

        let e = entry("A MC 3×8, 6");
        assert_eq!(reps(&e.sets), vec![Some(8), Some(8), Some(8), Some(6)]);
        assert!(e.sets.iter().all(|s| s.bodyweight && s.weight.is_none()));

        let e = entry("A 100 kg 2×5, 8 @9");
        assert_eq!(reps(&e.sets), vec![Some(5), Some(5), Some(8)]);
        assert!(e.sets.iter().all(|s| s.weight == Some(100.0)
            && s.unit.as_deref() == Some("kg")
            && s.rpe == Some(9.0)));

        let e = entry("A 100 kg 1 3×5");
        assert_eq!(reps(&e.sets), vec![Some(1), Some(5), Some(5), Some(5)]);
        assert!(
            e.sets
                .iter()
                .all(|s| s.weight == Some(100.0) && s.unit.as_deref() == Some("kg"))
        );

        // `100 kg, 10×8, 6` must not reinterpret `10` as 10 kg.
        let e = entry("A 100 kg, 10×8, 6");
        assert_eq!(e.sets.len(), 11);
        assert!(
            e.sets
                .iter()
                .all(|s| s.weight == Some(100.0) && s.unit.as_deref() == Some("kg"))
        );

        // Load after a comma applies retroactively when it has no sets of its own.
        let e = entry("[[A]] 5×5, 100 kg");
        assert_eq!(e.sets.len(), 5);
        assert!(
            e.sets
                .iter()
                .all(|s| s.weight == Some(100.0) && s.unit.as_deref() == Some("kg"))
        );
        assert_eq!(
            format_entry(&e, &WRITTEN_PL, "kg", true),
            "[[A]] 100 kg 5×5"
        );

        let e = entry("A 3x8, 60kg");
        assert_eq!(e.sets.len(), 3);
        assert!(
            e.sets
                .iter()
                .all(|s| s.weight == Some(60.0) && s.unit.as_deref() == Some("kg"))
        );

        let e = entry("A 3×8, MC");
        assert_eq!(e.sets.len(), 3);
        assert!(e.sets.iter().all(|s| s.bodyweight && s.weight.is_none()));

        let e = entry("A 5x5, 225 lb @8");
        assert_eq!(e.sets.len(), 5);
        assert!(e.sets.iter().all(|s| s.weight == Some(225.0)
            && s.unit.as_deref() == Some("lb")
            && s.rpe == Some(8.0)));

        // A load with its own sets starts a new group instead of backfilling the waiting group.
        let e = entry("A 3×8; 60 kg × 5");
        assert_eq!(e.sets.len(), 4);
        assert!(
            e.sets[..3]
                .iter()
                .all(|s| s.weight.is_none() && s.reps == Some(8))
        );
        assert_eq!(e.sets[3].weight, Some(60.0));
        assert_eq!(e.sets[3].unit.as_deref(), Some("kg"));
        assert_eq!(e.sets[3].reps, Some(5));

        let e = entry("A 3×8, 60 5×5");
        assert_eq!(e.sets.len(), 8);
        assert!(
            e.sets[..3]
                .iter()
                .all(|s| s.weight.is_none() && s.reps == Some(8))
        );
        assert!(
            e.sets[3..]
                .iter()
                .all(|s| s.weight == Some(60.0) && s.reps == Some(5))
        );

        // Multiple retroactive unitless groups.
        let e = entry("A 5×5 60; 5×5 70");
        assert_eq!(e.sets.len(), 10);
        assert!(
            e.sets[..5]
                .iter()
                .all(|s| s.weight == Some(60.0) && s.reps == Some(5))
        );
        assert!(
            e.sets[5..]
                .iter()
                .all(|s| s.weight == Some(70.0) && s.reps == Some(5))
        );

        // A new `;` group may take a trailing bare weight even if the previous group had a note.
        let e = entry("A 5×5 light; 5×5 70");
        assert_eq!(e.sets.len(), 10);
        assert!(
            e.sets[..5]
                .iter()
                .all(|s| s.weight.is_none() && s.reps == Some(5))
        );
        assert!(
            e.sets[5..]
                .iter()
                .all(|s| s.weight == Some(70.0) && s.reps == Some(5))
        );

        // `100 kg 3×5; 80 × 5, 5, 4` starts a second unitless group at 80.
        let e = entry("A 100 kg 3×5; 80 × 5, 5, 4");
        assert_eq!(e.sets.len(), 6);
        assert!(
            e.sets[..3]
                .iter()
                .all(|s| s.weight == Some(100.0) && s.unit.as_deref() == Some("kg"))
        );
        assert!(
            e.sets[3..]
                .iter()
                .all(|s| s.weight == Some(80.0) && s.unit.is_none())
        );
        assert_eq!(reps(&e.sets[3..]), vec![Some(5), Some(5), Some(4)]);

        // Compact unitless added bodyweight load (follows gym setting).
        let e = entry("Dipy MC+20 3×8");
        assert_eq!(e.sets.len(), 3);
        assert!(e.sets.iter().all(|s| s.bodyweight
            && s.weight == Some(20.0)
            && s.unit.is_none()
            && s.reps == Some(8)));

        // Item 13: compact MC±n before `,`, `;`, `@`, `×`.
        let e = entry("Dipy 3×8 MC+20; 3×6 MC+25");
        assert_eq!(e.sets.len(), 6);
        assert!(
            e.sets[..3]
                .iter()
                .all(|s| s.bodyweight && s.weight == Some(20.0) && s.reps == Some(8))
        );
        assert!(
            e.sets[3..]
                .iter()
                .all(|s| s.bodyweight && s.weight == Some(25.0) && s.reps == Some(6))
        );
        let e = entry("Dipy MC+20, 3×8");
        assert_eq!(e.sets.len(), 3);
        assert!(
            e.sets
                .iter()
                .all(|s| s.bodyweight && s.weight == Some(20.0) && s.reps == Some(8))
        );
        let e = entry("Dipy 3×8 MC+20@8");
        assert_eq!(e.sets.len(), 3);
        assert!(
            e.sets
                .iter()
                .all(|s| s.bodyweight && s.weight == Some(20.0) && s.rpe == Some(8.0))
        );
    }

    #[test]
    fn round2_review_blockers_and_pyramids() {
        // Blocker 1: bare number before trailing explicit weight / MC stays reps.
        let e = entry("A 10×5, 3 60 kg");
        assert_eq!(e.sets.len(), 11);
        assert!(
            e.sets
                .iter()
                .all(|s| s.weight == Some(60.0) && s.unit.as_deref() == Some("kg"))
        );
        assert_eq!(e.sets[10].reps, Some(3));

        for (text, want_w, want_unit, want_len, want_last_rep) in [
            ("A 5x3, 2 100kg", 100.0, "kg", 6, 2),
            ("A 6×4, 3 80 kg", 80.0, "kg", 7, 3),
        ] {
            let e = entry(text);
            assert_eq!(e.sets.len(), want_len, "{text}: {:?}", e.sets);
            assert!(
                e.sets
                    .iter()
                    .all(|s| s.weight == Some(want_w) && s.unit.as_deref() == Some(want_unit)),
                "{text}: {:?}",
                e.sets
            );
            assert_eq!(e.sets[want_len - 1].reps, Some(want_last_rep), "{text}");
        }

        let e = entry("A 10×5, 3 MC");
        assert_eq!(e.sets.len(), 11);
        assert!(e.sets.iter().all(|s| s.bodyweight && s.weight.is_none()));
        assert_eq!(e.sets[10].reps, Some(3));

        // Stopping at a prose word keeps `60` as the weight.
        let e = entry("A 60 × 5, 5 next time 65 kg");
        assert_eq!(e.sets.len(), 2);
        assert!(
            e.sets
                .iter()
                .all(|s| s.weight == Some(60.0) && s.reps == Some(5))
        );

        // Blocker 2: non-set numbers after a trailing load do not steal it from waiting sets.
        for (text, want_len, want_w) in [
            ("A 5×5, 100 kg 3 min przerwy", 5, Some(100.0)),
            ("A 5×5, 100 kg 2 RIR", 5, Some(100.0)),
            ("A 3x8, 60kg 2 min rest", 3, Some(60.0)),
            ("A 5×5, 100 kg 80%", 5, Some(100.0)),
            ("A 5×5, 100 kg 18:30", 5, Some(100.0)),
        ] {
            let e = entry(text);
            assert!(
                e.sets[..want_len].iter().all(|s| s.weight == want_w),
                "{text}: {:?}",
                e.sets
            );
        }
        let e = entry("A 5×5, MC 10 s");
        assert!(
            e.sets[..5]
                .iter()
                .all(|s| s.bodyweight && s.reps == Some(5))
        );

        // Blocker 3: comma-glued reps and reps before `N×M` never become a weight.
        let e = entry("A 100 kg 5,5,4,3x8");
        assert_eq!(
            reps(&e.sets),
            vec![Some(5), Some(5), Some(4), Some(8), Some(8), Some(8)]
        );
        assert!(
            e.sets
                .iter()
                .all(|s| s.weight == Some(100.0) && s.unit.as_deref() == Some("kg"))
        );

        let e = entry("A 100 kg 5, 5, 4 3×8");
        assert_eq!(
            reps(&e.sets),
            vec![Some(5), Some(5), Some(4), Some(8), Some(8), Some(8)]
        );
        assert!(
            e.sets
                .iter()
                .all(|s| s.weight == Some(100.0) && s.unit.as_deref() == Some("kg"))
        );

        let e = entry("A MC 10, 8 3x5");
        assert_eq!(
            reps(&e.sets),
            vec![Some(10), Some(8), Some(5), Some(5), Some(5)]
        );
        assert!(e.sets.iter().all(|s| s.bodyweight && s.weight.is_none()));

        let e = entry("A 3x8,2x10");
        assert_eq!(
            reps(&e.sets),
            vec![Some(8), Some(8), Some(8), Some(10), Some(10)]
        );
        assert!(e.sets.iter().all(|s| s.weight.is_none()));

        // `100 kg 3×5, 82,5 5×5` still splits.
        let e = entry("A 100 kg 3×5, 82,5 5×5");
        assert_eq!(e.sets.len(), 8);
        assert!(
            e.sets[..3]
                .iter()
                .all(|s| s.weight == Some(100.0) && s.unit.as_deref() == Some("kg"))
        );
        assert!(
            e.sets[3..]
                .iter()
                .all(|s| s.weight == Some(82.5) && s.unit.is_none())
        );

        // Item 4: unitless pyramids after `;` once a weight is in force.
        let e = entry("A 72,5 × 5; 75 × 5; 77,5 × 5");
        assert_eq!(e.sets.len(), 3);
        assert_eq!(weights(&e.sets), vec![Some(72.5), Some(75.0), Some(77.5)]);
        assert_eq!(reps(&e.sets), vec![Some(5), Some(5), Some(5)]);

        let e = entry("A 12,5 × 10; 15 × 8; 17,5 × 6");
        assert_eq!(e.sets.len(), 3);
        assert_eq!(weights(&e.sets), vec![Some(12.5), Some(15.0), Some(17.5)]);
        assert_eq!(reps(&e.sets), vec![Some(10), Some(8), Some(6)]);

        // Guard helper `loses_explicit_weight` protects unparsed weights in `cmd_tidy`.
        for lost in [
            "A 10,8,6 60kg",
            "A 5×5 @8 100 kg",
            "A 3x8 60kg, 3x8 70kg",
            "A 10,8 10 kg; 3×8 MC+10 kg",
        ] {
            let e = entry(lost);
            assert!(
                loses_explicit_weight(lost, &e),
                "should flag lost weight: {lost}"
            );
        }
        for kept in [
            "A 100 kg 5×5",
            "A 5×5 100 kg (before 90 kg)",
            "A 5×5, 100 kg 3 min przerwy",
            "A MC+10 kg 3×8",
            "A 60 5×5",
        ] {
            let e = entry(kept);
            assert!(
                !loses_explicit_weight(kept, &e),
                "false positive on: {kept}"
            );
        }

        // Round 3: light counted sets after `;` and small `<n> × r1, r2` stay counts.
        let e = entry("A 4 kg 3×12; 4×10");
        assert_eq!(e.sets.len(), 7);
        assert!(e.sets.iter().all(|s| s.weight == Some(4.0)));
        assert_eq!(
            reps(&e.sets),
            vec![
                Some(12),
                Some(12),
                Some(12),
                Some(10),
                Some(10),
                Some(10),
                Some(10)
            ]
        );

        let e = entry("A 2 kg 3×15; 3×15");
        assert_eq!(e.sets.len(), 6);
        assert!(e.sets.iter().all(|s| s.weight == Some(2.0)));

        let e = entry("A 100 kg 5×5; 3×8");
        assert_eq!(e.sets.len(), 8);
        assert!(e.sets.iter().all(|s| s.weight == Some(100.0)));

        // Uncounted light pyramid still works.
        let e = entry("A 2,5 × 15; 5 × 12; 7,5 × 10");
        assert_eq!(e.sets.len(), 3);
        assert_eq!(weights(&e.sets), vec![Some(2.5), Some(5.0), Some(7.5)]);
        assert_eq!(reps(&e.sets), vec![Some(15), Some(12), Some(10)]);

        // Small integer before `×` with comma reps stays a set count.
        let e = entry("A 5×3, 2");
        assert_eq!(
            reps(&e.sets),
            vec![Some(3), Some(3), Some(3), Some(3), Some(3), Some(2)]
        );
        assert!(e.sets.iter().all(|s| s.weight.is_none()));

        let e = entry("A 6×5, 4");
        assert_eq!(
            reps(&e.sets),
            vec![
                Some(5),
                Some(5),
                Some(5),
                Some(5),
                Some(5),
                Some(5),
                Some(4)
            ]
        );
        assert!(e.sets.iter().all(|s| s.weight.is_none()));

        // Compact decimal rep list (`72,5 × 5,5`).
        let e = entry("A 72,5 × 5,5");
        assert_eq!(e.sets.len(), 2);
        assert_eq!(weights(&e.sets), vec![Some(72.5), Some(72.5)]);
        assert_eq!(reps(&e.sets), vec![Some(5), Some(5)]);

        // `2 RIR` / `8 RPE` do not become retroactive weights.
        for (text, want_len, want_rep) in [("A 3×8 2 RIR", 3, 8), ("A 3×10 8 RPE", 3, 10)] {
            let e = entry(text);
            assert!(
                e.sets[..want_len]
                    .iter()
                    .all(|s| s.weight.is_none() && s.reps == Some(want_rep)),
                "{text}: {:?}",
                e.sets
            );
        }
    }

    #[test]
    fn weighing_lines() {
        let p = parse_weighing("82,5 kg 18 % rano #waga", "kg").unwrap();
        assert_eq!(p.weight, 82.5);
        assert_eq!(p.unit, "kg");
        assert_eq!(p.fat, Some(18.0));
        assert_eq!(p.notes, "rano");

        let p = parse_weighing("181 LBS #weight #Rano", "kg").unwrap();
        assert_eq!(p.weight, 181.0);
        assert_eq!(p.unit, "lb");
        assert_eq!(p.fat, None);
        assert_eq!(p.notes, "#Rano");

        let p = parse_weighing("82.5", "lb").unwrap();
        assert_eq!(p.unit, "lb");

        // Fat first, then weight; a second percentage and second number are notes.
        let p = parse_weighing("17,5% 80 kg 18 % 81 po treningu", "kg").unwrap();
        assert_eq!(p.weight, 80.0);
        assert_eq!(p.fat, Some(17.5));
        assert_eq!(p.notes, "18 % 81 po treningu");

        // Notes keep their case and Polish letters.
        let p = parse_weighing("80 kg Żółw RANO", "kg").unwrap();
        assert_eq!(p.notes, "Żółw RANO");

        for text in ["", "#waga", "0 kg", "0,0", "18 %", "rano", "-80 kg"] {
            assert!(parse_weighing(text, "kg").is_none(), "{text:?}");
        }
        assert!(parse_weighing(&"8".repeat(MAX_LINE + 1), "kg").is_none());
    }

    #[test]
    fn duration_clock_and_distance_formatting() {
        assert_eq!(format_duration(120.0, false), "2 min");
        assert_eq!(format_duration(90.0, false), "90 s");
        assert_eq!(format_duration(60.0, false), "60 s");
        assert_eq!(format_duration(150.0, false), "150 s");
        assert_eq!(format_duration(7.5, true), "7,5 s");
        assert_eq!(format_clock(1650.0), "27:30");
        assert_eq!(format_clock(3900.0), "1:05:00");
        assert_eq!(format_clock(59.5), "1:00");
        assert_eq!(format_clock(0.0), "0:00");
        assert_eq!(format_distance(5000.0, false), "5 km");
        assert_eq!(format_distance(1234.0, true), "1,23 km");
        assert_eq!(format_distance(400.0, false), "400 m");
        assert_eq!(format_distance(999.5, false), "999.5 m");
    }

    #[test]
    fn load_formatting() {
        let mut s = Set::empty(None);
        assert_eq!(format_load(&s, &WRITTEN_PL, "kg", true), "");
        s.weight = Some(72.5);
        assert_eq!(format_load(&s, &WRITTEN_PL, "kg", true), "72,5 kg");
        s.unit = Some("lb".into());
        assert_eq!(format_load(&s, &WRITTEN_EN, "kg", false), "72.5 lb");
        s.bodyweight = true;
        s.weight = Some(-10.0);
        assert_eq!(format_load(&s, &WRITTEN_PL, "kg", true), "MC-10 lb");
        s.weight = Some(0.0);
        assert_eq!(format_load(&s, &WRITTEN_PL, "kg", true), "MC");
        s.weight = None;
        assert_eq!(format_load(&s, &WRITTEN_EN, "kg", false), "BW");
    }

    #[test]
    fn entries_round_trip_to_canonical_spelling() {
        let cases = [
            ("[[Przysiad]] 100 kg 5x5", "[[Przysiad]] 100 kg 5×5"),
            (
                "[[Przysiad|squat]] 100 kg 5×5 @8",
                "[[Przysiad|squat]] 100 kg 5×5 @8",
            ),
            ("Wyciskanie 72.5 kg 5, 5, 4", "Wyciskanie 72,5 kg × 5, 5, 4"),
            ("Martwy ciąg 1 × 3 140 kg", "Martwy ciąg 140 kg × 3"),
            ("Deska 3×60 s", "Deska 3×60 s"),
            ("Deska 3 min", "Deska 3 min"),
            ("Bieg 5 km 27:30", "Bieg 5 km 27:30"),
            (
                "Podciąganie MC +10 kg 3×8 @9,5",
                "Podciąganie MC+10 kg 3×8 @9,5",
            ),
            ("Pompki MC 20, 15", "Pompki MC × 20, 15"),
            (
                "Przysiad 100 kg 3×5 110 kg 1×3 — ciężko #nogi",
                "Przysiad 100 kg 3×5; 110 kg × 3 — ciężko #nogi",
            ),
        ];
        for (text, want) in cases {
            let e = entry(text);
            let got = format_entry(&e, &WRITTEN_PL, "kg", true);
            assert_eq!(got, want, "{text}");
            // The canonical line parses back to itself.
            assert_eq!(format_entry(&entry(&got), &WRITTEN_PL, "kg", true), want);
        }
        let e = entry("Squat 100.5 kg 5×5");
        assert_eq!(
            format_entry(&e, &WRITTEN_EN, "kg", false),
            "Squat 100.5 kg 5×5"
        );
    }

    #[test]
    fn weighing_formatting() {
        assert_eq!(
            format_weighing(82.5, "kg", Some(18.25), "rano", None, &WRITTEN_PL, true),
            "82,5 kg 18,3 % rano #waga"
        );
        assert_eq!(
            format_weighing(181.0, "lb", None, "", Some("#weight"), &WRITTEN_EN, false),
            "181 lb #weight"
        );
        assert_eq!(
            format_weighing(80.0, "kg", None, "", Some(""), &WRITTEN_EN, false),
            "80 kg #weight"
        );
        let line = format_weighing(82.5, "kg", Some(18.0), "rano", None, &WRITTEN_PL, true);
        let back = parse_weighing(&line, "kg").unwrap();
        assert_eq!(
            (back.weight, back.fat, back.notes.as_str()),
            (82.5, Some(18.0), "rano")
        );
    }

    #[test]
    fn format_group_keeps_weight_on_timed_and_distance_sets() {
        let cases = [
            (
                "[[Plank z obciążeniem]] MC+10 kg 3×60 s",
                &WRITTEN_PL,
                "kg",
                true,
            ),
            (
                "[[Plank z obciążeniem]] MC+10 lb 3×60 s",
                &WRITTEN_PL,
                "lb",
                true,
            ),
            (
                "[[Plank z obciążeniem]] BW+10 lb 3×60 s",
                &WRITTEN_EN,
                "lb",
                false,
            ),
            ("[[Wyciskanie żółć]] 32 kg 40 m", &WRITTEN_PL, "kg", true),
            ("[[Wyciskanie żółć]] 50 lb 40 m", &WRITTEN_EN, "lb", false),
            (
                "[[Spacer farmera]] 32 kg 40 m 0:30",
                &WRITTEN_PL,
                "kg",
                true,
            ),
            ("[[Spacer]] MC+10 kg 40 m", &WRITTEN_PL, "kg", true),
            ("[[Deska]] 20 kg 3×60 s", &WRITTEN_PL, "kg", true),
            ("[[Deska]] MC 3×60 s", &WRITTEN_PL, "kg", true),
            ("[[Deska]] 3×60 s", &WRITTEN_PL, "kg", true),
            ("[[Bieg]] 5 km 27:30", &WRITTEN_PL, "kg", true),
        ];
        for (text, w, unit, comma) in cases {
            let e = entry(text);
            assert!(!loses_explicit_weight(text, &e), "loses weight: {text}");
            let got = format_entry(&e, w, unit, comma);
            assert_eq!(got, text, "formatted mismatch for {text}");
            assert_eq!(format_entry(&entry(&got), w, unit, comma), text);
        }
    }

    #[test]
    fn unitless_ladder_and_boundaries() {
        let e = entry("A 60 5×5, 3");
        assert_eq!(
            reps(&e.sets),
            vec![Some(5), Some(5), Some(5), Some(5), Some(5), Some(3)]
        );
        assert!(
            e.sets
                .iter()
                .all(|s| s.weight == Some(60.0) && s.unit.is_none())
        );

        let e = entry("A 10 3×12, 12 3×12, 14 3×10");
        assert_eq!(e.sets.len(), 9);
        assert!(
            e.sets[..3]
                .iter()
                .all(|s| s.weight == Some(10.0) && s.reps == Some(12))
        );
        assert!(
            e.sets[3..6]
                .iter()
                .all(|s| s.weight == Some(12.0) && s.reps == Some(12))
        );
        assert!(
            e.sets[6..]
                .iter()
                .all(|s| s.weight == Some(14.0) && s.reps == Some(10))
        );

        // Exact boundary 9 / 10 / 11 for leading `<n> × r1, r2`.
        let e9 = entry("A 9 × 5, 5");
        assert_eq!(e9.sets.len(), 10);
        assert!(e9.sets.iter().all(|s| s.weight.is_none()));
        let e10 = entry("A 10 × 5, 5");
        assert_eq!(e10.sets.len(), 2);
        assert!(e10.sets.iter().all(|s| s.weight == Some(10.0)));
        let e11 = entry("A 11 × 5, 5");
        assert_eq!(e11.sets.len(), 2);
        assert!(e11.sets.iter().all(|s| s.weight == Some(11.0)));

        // Exact boundary 9 / 10 / 11 for counted pyramid after `;`.
        let p9 = entry("A 4 kg 3×12; 9×10");
        assert_eq!(p9.sets.len(), 12);
        assert!(p9.sets.iter().all(|s| s.weight == Some(4.0)));
        let p10 = entry("A 4 kg 3×12; 10×10");
        assert_eq!(p10.sets.len(), 4);
        assert_eq!(p10.sets[3].weight, Some(10.0));
        let p11 = entry("A 4 kg 3×12; 11×10");
        assert_eq!(p11.sets.len(), 4);
        assert_eq!(p11.sets[3].weight, Some(11.0));
    }
}
