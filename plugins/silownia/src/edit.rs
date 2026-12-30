//! Pure, zero-host-dependency Markdown parsing, non-destructive editing, and unit/number helpers
//! for the structured non-interactive `silownia` commands (`summary`, `log-set`, `start-plan`,
//! `toggle-exercise`, `exercises`, `weight`).

use brulion_plugin_sdk::Value;

use crate::parser::{loses_explicit_weight, parse_entry};
use crate::util::{FastMap, FastSet, KG_PER_LB, is_ascii_ws, trim_ascii};

pub const LB_PER_KG: f64 = 1.0 / KG_PER_LB;
pub const DEFAULT_REST_SECONDS: u32 = 120;
const MAX_EXERCISE_LINE_BYTES: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GymUnit {
    Kg,
    Lb,
}

impl GymUnit {
    pub fn as_str(self) -> &'static str {
        match self {
            GymUnit::Kg => "kg",
            GymUnit::Lb => "lb",
        }
    }

    pub fn default_step(self) -> f64 {
        match self {
            GymUnit::Kg => 2.5,
            GymUnit::Lb => 5.0,
        }
    }
}

pub fn parse_unit_str(raw: &str) -> Option<GymUnit> {
    match trim_ascii(raw).to_ascii_lowercase().as_str() {
        "kg" => Some(GymUnit::Kg),
        "lb" | "lbs" => Some(GymUnit::Lb),
        _ => None,
    }
}

pub fn parse_optional_unit(v: Option<&Value>, fallback: GymUnit) -> Result<GymUnit, &'static str> {
    match v {
        None | Some(Value::Null) => Ok(fallback),
        Some(Value::String(s)) if trim_ascii(s).is_empty() => Ok(fallback),
        Some(Value::String(s)) => parse_unit_str(s).ok_or("unit must be 'kg' or 'lb'"),
        _ => Err("unit must be a string ('kg' or 'lb')"),
    }
}

pub fn convert_weight(val: f64, from: GymUnit, to: GymUnit) -> f64 {
    match (from, to) {
        (GymUnit::Kg, GymUnit::Kg) | (GymUnit::Lb, GymUnit::Lb) => val,
        (GymUnit::Kg, GymUnit::Lb) => val * LB_PER_KG,
        (GymUnit::Lb, GymUnit::Kg) => val * KG_PER_LB,
    }
}

pub fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

pub fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

pub fn format_num_2(v: f64, comma: bool) -> String {
    let raw = (round2(v) + 0.0).to_string();
    if comma { raw.replace('.', ",") } else { raw }
}

/// Pure case- and diacritic-insensitive key folding for ASCII, Polish, and German letters,
/// avoiding host IPC on common European gym text and working natively in unit tests.
pub fn fold_key_pure(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut pending_space = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        if ch.is_ascii() {
            out.push(ch.to_ascii_lowercase());
            continue;
        }
        match ch {
            'ą' | 'Ą' | 'ä' | 'Ä' | 'á' | 'Á' | 'à' | 'À' | 'â' | 'Â' | 'ă' | 'Ă' | 'ã' | 'Ã'
            | 'ā' | 'Ā' | 'å' | 'Å' => out.push('a'),
            'ć' | 'Ć' | 'č' | 'Č' | 'ç' | 'Ç' => out.push('c'),
            'ď' | 'Ď' | 'đ' | 'Đ' => out.push('d'),
            'ę' | 'Ę' | 'é' | 'É' | 'è' | 'È' | 'ê' | 'Ê' | 'ë' | 'Ë' | 'ē' | 'Ē' | 'ė' | 'Ė' => {
                out.push('e')
            }
            'ģ' | 'Ģ' | 'ğ' | 'Ğ' => out.push('g'),
            'í' | 'Í' | 'ì' | 'Ì' | 'î' | 'Î' | 'ï' | 'Ï' | 'ī' | 'Ī' => out.push('i'),
            'ķ' | 'Ķ' => out.push('k'),
            'ł' | 'Ł' | 'ļ' | 'Ļ' | 'ľ' | 'Ľ' | 'ĺ' | 'Ĺ' => out.push('l'),
            'ń' | 'Ń' | 'ñ' | 'Ñ' | 'ň' | 'Ň' => out.push('n'),
            'ó' | 'Ó' | 'ö' | 'Ö' | 'ô' | 'Ô' | 'ő' | 'Ő' | 'õ' | 'Õ' | 'ō' | 'Ō' => {
                out.push('o')
            }
            'ř' | 'Ř' => out.push('r'),
            'ś' | 'Ś' | 'š' | 'Š' | 'ș' | 'Ș' | 'ş' | 'Ş' => out.push('s'),
            'ť' | 'Ť' | 'ț' | 'Ț' | 'ţ' | 'Ţ' => out.push('t'),
            'ú' | 'Ú' | 'ù' | 'Ù' | 'û' | 'Û' | 'ü' | 'Ü' | 'ů' | 'Ů' | 'ű' | 'Ű' | 'ũ' | 'Ũ'
            | 'ū' | 'Ū' => out.push('u'),
            'ý' | 'Ý' | 'ÿ' | 'Ÿ' => out.push('y'),
            'ź' | 'Ź' | 'ż' | 'Ż' | 'ž' | 'Ž' => out.push('z'),
            'ß' | 'ẞ' => out.push('ß'),
            other => {
                for low in other.to_lowercase() {
                    out.push(low);
                }
            }
        }
    }
    out
}

/// Parses a JSON number or decimal-dot / decimal-comma numeric string into a finite `f64`.
/// Rejects `"NaN"`, `"Infinity"`, multiple separators (`"1,2,3"`), trailing units, or non-numbers.
pub fn parse_flexible_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite()),
        Value::String(s) => parse_strict_decimal(s),
        _ => None,
    }
}

pub fn parse_strict_decimal(raw: &str) -> Option<f64> {
    let s = trim_ascii(raw);
    if s.is_empty() {
        return None;
    }
    let body = s.strip_prefix(['+', '-']).unwrap_or(s);
    if body.is_empty() {
        return None;
    }
    let mut sep_count = 0usize;
    let mut digit_count = 0usize;
    for (idx, b) in body.bytes().enumerate() {
        if b.is_ascii_digit() {
            digit_count += 1;
            continue;
        }
        if (b == b'.' || b == b',')
            && sep_count == 0
            && idx > 0
            && idx + 1 < body.len()
            && body.as_bytes()[idx + 1].is_ascii_digit()
        {
            sep_count += 1;
            continue;
        }
        return None;
    }
    if digit_count == 0 {
        return None;
    }
    let normalized = if s.contains(',') {
        s.replace(',', ".")
    } else {
        s.to_string()
    };
    normalized.parse::<f64>().ok().filter(|x| x.is_finite())
}

fn parse_float_loose(s: &str) -> Option<f64> {
    parse_strict_decimal(s)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DurationUnit {
    Sec,
    Min,
    Hour,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistanceUnit {
    Meters,
    Kilometers,
}

pub fn parse_duration_arg(v: &Value) -> Option<(u32, Option<DurationUnit>)> {
    if let Some(sec_f) = parse_flexible_f64(v) {
        if sec_f <= 0.0 || sec_f > 86_400.0 * 7.0 {
            return None;
        }
        let secs = sec_f.round() as u32;
        return (secs > 0).then_some((secs, None));
    }
    let s = trim_ascii(v.as_str()?);
    if s.is_empty() {
        return None;
    }
    if s.contains(':') {
        let secs = parse_mm_ss_strict(s)?;
        return (secs > 0).then_some((secs, None));
    }
    if let Some((_, secs, unit)) = parse_timed_spec(s) {
        return Some((secs, Some(unit)));
    }
    if let Some(secs) = parse_rest_seconds_u32(s) {
        return Some((secs, None));
    }
    None
}

pub fn parse_distance_arg(v: &Value) -> Option<(f64, Option<DistanceUnit>)> {
    if let Some(km) = parse_flexible_f64(v) {
        return (km > 0.0 && km <= 10_000.0).then_some((km, None));
    }
    let s = trim_ascii(v.as_str()?);
    if s.is_empty() {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    if let Some(num) = lower.strip_suffix("km") {
        let val = parse_strict_decimal(num)?;
        return (val > 0.0 && val <= 10_000.0).then_some((val, Some(DistanceUnit::Kilometers)));
    }
    if let Some(num) = lower.strip_suffix('m') {
        let val = parse_strict_decimal(num)?;
        return (val > 0.0 && val <= 10_000_000.0)
            .then_some((val / 1000.0, Some(DistanceUnit::Meters)));
    }
    None
}

/// Cleans a user- or RPC-supplied exercise name into a single-line link-safe target
/// (`[[Przysiad|Siady]]` -> `"Przysiad"`, `[[Przysiad]] 100 kg 3×5` -> `"Przysiad"`).
pub fn exercise_name(written: &str) -> String {
    let written = written.trim();
    let name = match written
        .strip_prefix("[[")
        .and_then(|link| link.split_once("]]"))
    {
        Some((link, _)) => link.split('|').next().unwrap_or(link),
        None => written,
    };
    name.split(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '[' | ']' | '|'))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

// ---- Line splitting, EOL preservation, & code fences ------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct RawLine<'a> {
    pub start: usize,
    pub text: &'a str,
    pub eol: &'a str,
}

pub fn split_lines_raw(content: &str) -> Vec<RawLine<'_>> {
    let mut out = Vec::new();
    let bytes = content.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            let (text_end, eol) = if i > start && bytes[i - 1] == b'\r' {
                (i - 1, "\r\n")
            } else {
                (i, "\n")
            };
            out.push(RawLine {
                start,
                text: &content[start..text_end],
                eol,
            });
            start = i + 1;
        }
        i += 1;
    }
    if start < content.len() || content.is_empty() {
        out.push(RawLine {
            start,
            text: &content[start..],
            eol: "",
        });
    }
    out
}

pub fn preferred_eol(lines: &[RawLine<'_>], near_idx: usize) -> &'static str {
    if let Some(line) = lines.get(near_idx)
        && !line.eol.is_empty()
    {
        return if line.eol == "\r\n" { "\r\n" } else { "\n" };
    }
    for l in lines.iter().take(near_idx + 1).rev() {
        if !l.eol.is_empty() {
            return if l.eol == "\r\n" { "\r\n" } else { "\n" };
        }
    }
    for l in lines {
        if !l.eol.is_empty() {
            return if l.eol == "\r\n" { "\r\n" } else { "\n" };
        }
    }
    "\n"
}

pub fn leading_indent(line: &str) -> usize {
    let line = line.strip_prefix('\u{feff}').unwrap_or(line);
    let mut n = 0usize;
    for b in line.bytes() {
        match b {
            b' ' => n += 1,
            b'\t' => n += 2,
            _ => break,
        }
    }
    n
}

fn child_fence_open(line: &str) -> Option<(u8, usize)> {
    let line = line.strip_prefix('\u{feff}').unwrap_or(line);
    let trimmed = line.trim_start();
    let bytes = trimmed.as_bytes();
    let after_marker = match bytes.first() {
        Some(b'-' | b'*' | b'+') if bytes.get(1).is_some_and(u8::is_ascii_whitespace) => {
            trimmed[1..].trim_start()
        }
        Some(b) if b.is_ascii_digit() => {
            let digits = bytes.iter().take_while(|c| c.is_ascii_digit()).count();
            if digits <= 9
                && bytes.get(digits).is_some_and(|&c| c == b'.' || c == b')')
                && bytes.get(digits + 1).is_some_and(u8::is_ascii_whitespace)
            {
                trimmed[digits + 1..].trim_start()
            } else {
                trimmed
            }
        }
        _ => trimmed,
    };
    let fb = after_marker.as_bytes();
    let &marker = fb.first()?;
    if !matches!(marker, b'`' | b'~') {
        return None;
    }
    let len = fb.iter().take_while(|&&b| b == marker).count();
    if len < 3 {
        return None;
    }
    if marker == b'`' && after_marker[len..].contains('`') {
        return None;
    }
    Some((marker, len))
}

fn is_child_fence_close(line: &str, marker: u8, min_len: usize) -> bool {
    let t = line.strip_prefix('\u{feff}').unwrap_or(line).trim();
    t.len() >= min_len && t.len() >= 3 && t.bytes().all(|b| b == marker)
}

/// Returns 0-based line indices inside closed YAML frontmatter or fenced (including unclosed)
/// code blocks, ignoring an optional leading UTF-8 BOM.
pub fn code_lines(content: &str) -> FastSet<usize> {
    let lines = split_lines_raw(content);
    let mut out = FastSet::default();
    if lines.is_empty() {
        return out;
    }
    let mut idx = 0usize;
    let first = lines[0]
        .text
        .strip_prefix('\u{feff}')
        .unwrap_or(lines[0].text);
    if first.trim() == "---"
        && let Some(close_rel) = lines[1..]
            .iter()
            .position(|l| matches!(l.text.trim(), "---" | "..."))
    {
        let close_idx = 1 + close_rel;
        for k in 0..=close_idx {
            out.insert(k);
        }
        idx = close_idx + 1;
    }
    let mut fence: Option<(u8, usize)> = None;
    while idx < lines.len() {
        let text = lines[idx].text;
        if let Some((fc, flen)) = fence {
            out.insert(idx);
            if is_child_fence_close(text, fc, flen) {
                fence = None;
            }
            idx += 1;
            continue;
        }
        if let Some(open) = child_fence_open(text) {
            out.insert(idx);
            fence = Some(open);
        }
        idx += 1;
    }
    out
}

fn skip_indented_subtree(
    lines: &[RawLine<'_>],
    code: &FastSet<usize>,
    start_idx: usize,
    parent_indent: usize,
) -> usize {
    let mut k = start_idx + 1;
    let mut child_fence: Option<(u8, usize)> = None;
    while let Some(child) = lines.get(k).map(|line| line.text) {
        if let Some((fc, flen)) = child_fence {
            if is_child_fence_close(child, fc, flen) {
                child_fence = None;
            }
            k += 1;
            continue;
        }
        if child.trim().is_empty() || leading_indent(child) <= parent_indent {
            break;
        }
        if code.contains(&k) {
            child_fence = child_fence_open(child);
        }
        k += 1;
    }
    k
}

// ---- Bullet & Task Marker Parsing -------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulletTaskStatus {
    Todo,
    Doing,
    Done,
    Cancelled,
}

#[derive(Debug, Clone, Copy)]
pub struct MatchedMarker {
    pub is_keyword: bool,
    pub status: BulletTaskStatus,
    /// Byte offset of marker start inside the full line.
    pub from: usize,
    /// Byte offset of marker end inside the full line.
    pub to: usize,
}

pub fn parse_bullet_line(line: &str) -> Option<(Option<MatchedMarker>, &str)> {
    let bom_len = if line.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    };
    let after_bom = &line[bom_len..];
    let indent_bytes = after_bom.len() - after_bom.trim_start().len();
    let item = &after_bom[indent_bytes..];
    let bullet_bytes = if matches!(item.as_bytes().first(), Some(b'-' | b'*' | b'+'))
        && matches!(item.as_bytes().get(1), Some(b' ' | b'\t'))
    {
        2
    } else {
        return None;
    };
    let after_bullet_raw = &item[bullet_bytes..];
    let ws_after_bullet = after_bullet_raw.len() - after_bullet_raw.trim_start().len();
    let marker_pos = bom_len + indent_bytes + bullet_bytes + ws_after_bullet;
    let candidate = &line[marker_pos..];

    // Checkbox: `[ ]`, `[x]`, `[X]`, `[/]`, `[>]`, `[-]` followed by whitespace or EOL.
    let cb = candidate.as_bytes();
    if cb.len() >= 3 && cb[0] == b'[' && cb[2] == b']' {
        let status = match cb[1] {
            b' ' => Some(BulletTaskStatus::Todo),
            b'x' | b'X' => Some(BulletTaskStatus::Done),
            b'/' | b'>' => Some(BulletTaskStatus::Doing),
            b'-' => Some(BulletTaskStatus::Cancelled),
            _ => None,
        };
        let boundary_ok = cb.len() == 3 || cb[3].is_ascii_whitespace();
        if let Some(st) = status
            && boundary_ok
        {
            let rest_raw = &candidate[3..];
            let ws_after = rest_raw.len() - rest_raw.trim_start().len();
            let content_start = marker_pos + 3 + ws_after;
            return Some((
                Some(MatchedMarker {
                    is_keyword: false,
                    status: st,
                    from: marker_pos,
                    to: marker_pos + 3,
                }),
                &line[content_start..],
            ));
        }
    }

    // Logseq keyword (uppercase exact match followed by whitespace or EOL).
    for (kw, st) in [
        ("TODO", BulletTaskStatus::Todo),
        ("DONE", BulletTaskStatus::Done),
        ("DOING", BulletTaskStatus::Doing),
        ("LATER", BulletTaskStatus::Todo),
        ("NOW", BulletTaskStatus::Doing),
        ("WAITING", BulletTaskStatus::Todo),
        ("CANCELLED", BulletTaskStatus::Cancelled),
        ("CANCELED", BulletTaskStatus::Cancelled),
    ] {
        if let Some(after_kw) = candidate.strip_prefix(kw)
            && (after_kw.is_empty() || after_kw.as_bytes()[0].is_ascii_whitespace())
        {
            let ws_after = after_kw.len() - after_kw.trim_start().len();
            let content_start = marker_pos + kw.len() + ws_after;
            return Some((
                Some(MatchedMarker {
                    is_keyword: true,
                    status: st,
                    from: marker_pos,
                    to: marker_pos + kw.len(),
                }),
                &line[content_start..],
            ));
        }
    }

    Some((None, candidate))
}

pub fn is_cancelled_list_item(line: &str) -> bool {
    matches!(
        parse_bullet_line(line),
        Some((
            Some(MatchedMarker {
                status: BulletTaskStatus::Cancelled,
                ..
            }),
            _
        ))
    )
}

/// Whether an exercise line currently counts as done (`[x]`, `[X]`, `DONE`, or a plain bullet).
pub fn line_is_done(line: &str) -> Option<bool> {
    let (marker, _) = parse_bullet_line(line)?;
    match marker.map(|m| m.status) {
        Some(BulletTaskStatus::Cancelled) => None,
        Some(BulletTaskStatus::Done) | None => Some(true),
        Some(BulletTaskStatus::Todo | BulletTaskStatus::Doing) => Some(false),
    }
}

fn exercise_text(line: &str) -> Option<(bool, &str)> {
    let (marker, text) = parse_bullet_line(line)?;
    match marker.map(|m| m.status) {
        Some(BulletTaskStatus::Cancelled) => None,
        Some(BulletTaskStatus::Done) | None => Some((true, text)),
        Some(BulletTaskStatus::Todo | BulletTaskStatus::Doing) => Some((false, text)),
    }
}

// ---- Sets, Rest, Workout, Plan, & Weigh-In Parsing --------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GymSet {
    pub weight: Option<f64>,
    pub reps: Option<u32>,
    pub rpe: Option<f64>,
    pub bodyweight: bool,
    pub duration_sec: Option<u32>,
    pub distance_km: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct LoadMeta {
    target_weight: Option<f64>,
    raw_weight: Option<f64>,
    source_unit: Option<GymUnit>,
    bodyweight: bool,
    bw_label: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DetailedSet {
    pub dto: GymSet,
    pub raw_weight: Option<f64>,
    pub weight_unit: Option<GymUnit>,
    pub bw_label: Option<&'static str>,
    pub duration_unit: Option<DurationUnit>,
    pub distance_unit: Option<DistanceUnit>,
}

impl DetailedSet {
    fn from_load(
        load: LoadMeta,
        reps: Option<u32>,
        rpe: Option<f64>,
        duration_sec: Option<u32>,
        duration_unit: Option<DurationUnit>,
        distance_km: Option<f64>,
        distance_unit: Option<DistanceUnit>,
    ) -> Self {
        Self {
            dto: GymSet {
                weight: load.target_weight,
                reps,
                rpe,
                bodyweight: load.bodyweight,
                duration_sec,
                distance_km,
            },
            raw_weight: load.raw_weight,
            weight_unit: load.source_unit,
            bw_label: load.bw_label,
            duration_unit,
            distance_unit,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedExerciseEntry {
    pub id: String,
    pub name: String,
    pub page_id: String,
    pub line: usize,
    pub done: bool,
    pub linked: bool,
    pub raw_summary: String,
    pub sets: Vec<GymSet>,
    pub volume: f64,
    pub est_1rm: Option<f64>,
    pub last_weight: Option<f64>,
    pub last_reps: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedNoteWorkout {
    pub date: String,
    pub page_id: String,
    pub title: String,
    pub plan_name: Option<String>,
    pub explicit_rest_seconds: Option<u32>,
    pub exercises: Vec<ParsedExerciseEntry>,
    pub total_sets: usize,
    pub total_volume: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedPlanExercise {
    pub name: String,
    pub target_sets: u32,
    pub target_reps: u32,
    pub suggested_weight: Option<f64>,
    pub progression_step: f64,
    pub target_duration_sec: Option<u32>,
    pub target_distance_km: Option<f64>,
    pub sets: Vec<GymSet>,
    pub sets_summary: Option<String>,
    pub template_set: Option<GymSet>,
}

pub fn has_tag(line: &str, tag: &str) -> bool {
    line.split_whitespace().any(|tok| {
        tok.trim_end_matches([',', '.', ';', ':', ')', ']'])
            .strip_prefix('#')
            .is_some_and(|t| t.eq_ignore_ascii_case(tag))
    })
}

fn is_workout_header_line(line: &str) -> bool {
    let trimmed = line.strip_prefix('\u{feff}').unwrap_or(line).trim();
    (trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ "))
        && (has_tag(trimmed, "trening") || has_tag(trimmed, "workout"))
}

fn is_weigh_in_line(line: &str) -> bool {
    let trimmed = line.strip_prefix('\u{feff}').unwrap_or(line).trim();
    trimmed.len() <= MAX_EXERCISE_LINE_BYTES
        && (has_tag(trimmed, "waga") || has_tag(trimmed, "weight"))
}

fn clean_workout_title(line: &str) -> String {
    let s = parse_bullet_line(line)
        .map(|(_, text)| text.trim())
        .unwrap_or_else(|| line.trim());
    let cleaned: Vec<&str> = s
        .split_whitespace()
        .filter(|tok| {
            !tok.strip_prefix('#').is_some_and(|t| {
                t.eq_ignore_ascii_case("trening") || t.eq_ignore_ascii_case("workout")
            })
        })
        .collect();
    let title = cleaned.join(" ");
    if title.is_empty() {
        "Workout".to_string()
    } else {
        title
    }
}

fn parse_mm_ss_strict(raw: &str) -> Option<u32> {
    let parts: Vec<&str> = raw.trim().split(':').collect();
    let valid_clock = match parts.as_slice() {
        [m, s] => {
            !m.is_empty()
                && m.bytes().all(|b| b.is_ascii_digit())
                && s.len() == 2
                && s.bytes().all(|b| b.is_ascii_digit())
        }
        [h, m, s] => {
            !h.is_empty()
                && h.bytes().all(|b| b.is_ascii_digit())
                && m.len() == 2
                && m.bytes().all(|b| b.is_ascii_digit())
                && s.len() == 2
                && s.bytes().all(|b| b.is_ascii_digit())
        }
        _ => false,
    };
    if !valid_clock {
        return None;
    }
    parse_mm_ss(raw.trim())
}

fn parse_mm_ss(tok: &str) -> Option<u32> {
    let parts: Vec<u32> = tok
        .split(':')
        .filter_map(|p| p.parse::<u32>().ok())
        .collect();
    match parts.as_slice() {
        [m, s] => Some(m * 60 + s),
        [h, m, s] => Some(h * 3600 + m * 60 + s),
        _ => None,
    }
}

pub fn parse_rest_seconds_u32(raw: &str) -> Option<u32> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if lower.contains(':') {
        return parse_mm_ss_strict(&lower)
            .and_then(|secs| (secs > 0).then(|| secs.clamp(1, 86_400)));
    }
    let bytes = lower.as_bytes();
    let n = bytes.len();
    let mut pos = 0usize;
    let mut total = 0.0_f64;
    let mut parts = 0usize;
    let mut saw_unitless = false;
    while pos < n {
        while pos < n && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= n {
            break;
        }
        let num_start = pos;
        while pos < n && (bytes[pos].is_ascii_digit() || bytes[pos] == b',' || bytes[pos] == b'.') {
            pos += 1;
        }
        if pos == num_start {
            return None;
        }
        let val = parse_float_loose(&lower[num_start..pos]).filter(|&v| v > 0.0)?;
        while pos < n && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let u_start = pos;
        while pos < n && bytes[pos].is_ascii_alphabetic() {
            pos += 1;
        }
        if pos > u_start {
            let scale = match &lower[u_start..pos] {
                "h" => 3600.0,
                "min" => 60.0,
                "s" | "sec" | "sek" => 1.0,
                _ => return None,
            };
            total += val * scale;
            parts += 1;
        } else {
            saw_unitless = true;
            total += val;
            parts += 1;
        }
    }
    if parts == 0 || (saw_unitless && parts > 1) || !total.is_finite() || total <= 0.0 {
        return None;
    }
    Some(total.round().clamp(1.0, 86_400.0) as u32)
}

pub fn top_level_rest_in_note(content: &str) -> Option<u32> {
    let code = code_lines(content);
    for (idx, line) in split_lines_raw(content).into_iter().enumerate() {
        if code.contains(&idx) || leading_indent(line.text) > 0 {
            continue;
        }
        let trimmed = line
            .text
            .strip_prefix('\u{feff}')
            .unwrap_or(line.text)
            .trim();
        let lower = trimmed.to_ascii_lowercase();
        if let Some(rest) = lower
            .strip_prefix("przerwa::")
            .or_else(|| lower.strip_prefix("rest::"))
        {
            let start = trimmed.len() - rest.len();
            if let Some(secs) = parse_rest_seconds_u32(&trimmed[start..]) {
                return Some(secs);
            }
        }
    }
    None
}

/// Parses the day's last valid `#waga` / `#weight` line outside code blocks, returning
/// `(weight_in_kg, body_fat_pct, note_text)`.
pub fn parse_note_weigh_in(
    content: &str,
    default_unit: GymUnit,
) -> Option<(f64, Option<f64>, String)> {
    let code = code_lines(content);
    let mut last: Option<(f64, Option<f64>, String)> = None;
    for (idx, line) in split_lines_raw(content).into_iter().enumerate() {
        if code.contains(&idx) || !is_weigh_in_line(line.text) {
            continue;
        }
        if let Some(parsed) = parse_weigh_in_line(line.text, default_unit) {
            last = Some(parsed);
        }
    }
    last
}

fn parse_weigh_in_line(line: &str, default_unit: GymUnit) -> Option<(f64, Option<f64>, String)> {
    let mut body = line.strip_prefix('\u{feff}').unwrap_or(line).trim();
    if let Some(rest) = body
        .strip_prefix("- ")
        .or_else(|| body.strip_prefix("* "))
        .or_else(|| body.strip_prefix("+ "))
    {
        body = rest.trim();
    }
    let tokens: Vec<&str> = body.split_whitespace().collect();
    let mut weight_kg: Option<f64> = None;
    let mut body_fat: Option<f64> = None;
    let mut note_parts: Vec<&str> = Vec::new();

    let mut i = 0usize;
    while i < tokens.len() {
        let tok = tokens[i];
        if tok.starts_with('#') {
            i += 1;
            continue;
        }
        let lower = tok.to_ascii_lowercase();
        if let Some(num_s) = lower.strip_suffix("kg")
            && let Some(v) = parse_float_loose(num_s)
            && v > 0.0
        {
            weight_kg = Some(v);
            i += 1;
            continue;
        }
        if let Some(num_s) = lower
            .strip_suffix("lbs")
            .or_else(|| lower.strip_suffix("lb"))
            && let Some(v) = parse_float_loose(num_s)
            && v > 0.0
        {
            weight_kg = Some(convert_weight(v, GymUnit::Lb, GymUnit::Kg));
            i += 1;
            continue;
        }
        if let Some(num_s) = lower.strip_suffix('%')
            && let Some(v) = parse_float_loose(num_s)
            && (1.0..=75.0).contains(&v)
        {
            body_fat = Some(v);
            i += 1;
            continue;
        }
        if let Some(v) = parse_float_loose(tok)
            && v > 0.0
        {
            let next_lower = tokens.get(i + 1).map(|s| s.to_ascii_lowercase());
            match next_lower.as_deref() {
                Some("kg") => {
                    weight_kg = Some(v);
                    i += 2;
                    continue;
                }
                Some("lb") | Some("lbs") => {
                    weight_kg = Some(convert_weight(v, GymUnit::Lb, GymUnit::Kg));
                    i += 2;
                    continue;
                }
                Some("%") if (1.0..=75.0).contains(&v) => {
                    body_fat = Some(v);
                    i += 2;
                    continue;
                }
                _ if weight_kg.is_none() => {
                    weight_kg = Some(convert_weight(v, default_unit, GymUnit::Kg));
                    i += 1;
                    continue;
                }
                _ => {}
            }
        }
        note_parts.push(tok);
        i += 1;
    }

    Some((weight_kg?, body_fat, note_parts.join(" ")))
}

fn unlinked_name_end(text: &str) -> usize {
    for (idx, _) in text.match_indices(char::is_whitespace) {
        let first = text[idx..].split_whitespace().next().unwrap_or("");
        let fl = first.to_ascii_lowercase();
        if first.chars().next().is_some_and(|c| c.is_ascii_digit())
            || first.starts_with('@')
            || fl == "mc"
            || fl == "bw"
            || fl.starts_with("mc+")
            || fl.starts_with("mc-")
            || fl.starts_with("bw+")
            || fl.starts_with("bw-")
        {
            return idx;
        }
    }
    text.trim_end().len()
}

pub fn strip_exercise_trailing_meta(spec: &str) -> &str {
    let mut end = spec.len();
    for marker in [
        "✅", "❌", "📅", "⏳", "🛫", "⏰", "🔁", "//", " — ", " (", " ^", " #",
    ] {
        if let Some(pos) = spec.find(marker) {
            end = end.min(pos);
        }
    }
    spec[..end].trim()
}

fn has_explicit_set_multiplier(spec: &str) -> bool {
    let bytes = spec.as_bytes();
    for (idx, ch) in spec.char_indices() {
        if ch == '×' || ch == '*' {
            return true;
        }
        if ch == 'x' || ch == 'X' {
            let prev_alpha = idx > 0 && bytes[idx - 1].is_ascii_alphabetic();
            let next_alpha = idx + 1 < bytes.len() && bytes[idx + 1].is_ascii_alphabetic();
            if !prev_alpha && !next_alpha {
                return true;
            }
        }
    }
    false
}

pub fn is_single_line_exercise(entry: &ParsedExerciseEntry) -> bool {
    if entry.sets.is_empty() {
        return false;
    }
    if entry.linked || entry.sets.len() > 1 {
        return true;
    }
    let only = &entry.sets[0];
    if only.weight.is_some() || only.bodyweight || only.distance_km.is_some() || only.rpe.is_some()
    {
        return true;
    }
    has_explicit_set_multiplier(strip_exercise_trailing_meta(&entry.raw_summary))
}

pub fn parse_exercise_line(
    line: &str,
    line_idx: usize,
    page_id: &str,
    default_unit: GymUnit,
    target_unit: GymUnit,
    bodyweight_in_target: Option<f64>,
) -> Option<ParsedExerciseEntry> {
    if line.len() > MAX_EXERCISE_LINE_BYTES {
        return None;
    }
    let (done, s) = exercise_text(line)?;

    let s_owned: String = s
        .split_whitespace()
        .filter(|tok| {
            !tok.strip_prefix('#').is_some_and(|t| {
                t.eq_ignore_ascii_case("trening") || t.eq_ignore_ascii_case("workout")
            })
        })
        .collect::<Vec<_>>()
        .join(" ");
    let s = s_owned.trim();

    let link = s
        .strip_prefix("[[")
        .and_then(|after_open| after_open.split_once("]]"));
    let linked = link.is_some();
    let (name, rest) = match link {
        Some((inner, rest)) => {
            let target = inner.split('|').next().unwrap_or(inner);
            (target.trim().to_string(), rest.trim())
        }
        None => {
            let (name, rest) = s.split_at(unlinked_name_end(s));
            (name.trim().to_string(), rest.trim())
        }
    };
    if name.is_empty() {
        return None;
    }

    let sets = parse_sets_spec(rest, default_unit, target_unit);
    let mut volume = 0.0_f64;
    let mut best_1rm: Option<f64> = None;
    let mut last_weight: Option<f64> = None;
    let mut last_reps: Option<u32> = None;

    for set in &sets {
        let effective_w = if set.bodyweight {
            bodyweight_in_target.map(|bw| (bw + set.weight.unwrap_or(0.0)).max(0.0))
        } else {
            set.weight
        };
        if let Some(w) = set.weight {
            last_weight = Some(round2(w));
        }
        if let Some(r) = set.reps {
            last_reps = Some(r);
        }
        if let (Some(w), Some(r)) = (effective_w, set.reps) {
            volume += w * f64::from(r);
            if !set.bodyweight && (1..=12).contains(&r) {
                let epley = if r == 1 {
                    w
                } else {
                    w * (1.0 + f64::from(r) / 30.0)
                };
                best_1rm = Some(best_1rm.map_or(epley, |cur| cur.max(epley)));
            }
        }
    }

    Some(ParsedExerciseEntry {
        id: format!("{page_id}#L{line_idx}"),
        name,
        page_id: page_id.to_string(),
        line: line_idx,
        done,
        linked,
        raw_summary: rest.to_string(),
        sets,
        volume: round1(volume),
        est_1rm: best_1rm.map(round1),
        last_weight,
        last_reps,
    })
}

pub fn parse_note_workouts(
    content: &str,
    page_id: &str,
    date_iso: &str,
    default_unit: GymUnit,
    target_unit: GymUnit,
    bodyweight_in_target: Option<f64>,
) -> Vec<ParsedNoteWorkout> {
    let code = code_lines(content);
    let lines = split_lines_raw(content);
    let mut workouts = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let line = lines[i].text;
        if code.contains(&i) {
            i += 1;
            continue;
        }
        if is_cancelled_list_item(line) {
            i = skip_indented_subtree(&lines, &code, i, leading_indent(line));
            continue;
        }
        if !is_workout_header_line(line) {
            i += 1;
            continue;
        }
        let base_indent = leading_indent(line);
        let title = clean_workout_title(line);
        let mut plan_name: Option<String> = None;
        let mut explicit_rest_seconds: Option<u32> = None;
        let mut exercises = Vec::new();

        let mut k = i + 1;
        let mut child_fence: Option<(u8, usize)> = None;
        while k < lines.len() {
            let child = lines[k].text;
            if let Some((fc, flen)) = child_fence {
                if is_child_fence_close(child, fc, flen) {
                    child_fence = None;
                }
                k += 1;
                continue;
            }
            if child.trim().is_empty() || leading_indent(child) <= base_indent {
                break;
            }
            if code.contains(&k) {
                child_fence = child_fence_open(child);
                k += 1;
                continue;
            }
            if is_cancelled_list_item(child) {
                k = skip_indented_subtree(&lines, &code, k, leading_indent(child));
                continue;
            }
            let ct = child.trim();
            let cl = ct.to_ascii_lowercase();
            if let Some(rest) = cl.strip_prefix("plan::") {
                let raw = ct[ct.len() - rest.len()..].trim();
                let target = if let Some(at) = raw.find("[[") {
                    raw[at + 2..].split(['|', ']']).next().unwrap_or("")
                } else {
                    raw
                }
                .trim();
                if !target.is_empty() {
                    plan_name = Some(target.to_string());
                }
            } else if let Some(rest) = cl
                .strip_prefix("przerwa::")
                .or_else(|| cl.strip_prefix("rest::"))
            {
                let start = ct.len() - rest.len();
                if let Some(secs) = parse_rest_seconds_u32(&ct[start..]) {
                    explicit_rest_seconds = Some(secs);
                }
            } else if (ct.starts_with("- ") || ct.starts_with("* ") || ct.starts_with("+ "))
                && let Some(entry) = parse_exercise_line(
                    child,
                    k,
                    page_id,
                    default_unit,
                    target_unit,
                    bodyweight_in_target,
                )
            {
                exercises.push(entry);
            }
            k += 1;
        }

        if exercises.is_empty()
            && let Some(entry) = parse_exercise_line(
                line,
                i,
                page_id,
                default_unit,
                target_unit,
                bodyweight_in_target,
            )
            && is_single_line_exercise(&entry)
        {
            exercises.push(entry);
        }

        let total_sets: usize = exercises.iter().map(|e| e.sets.len()).sum();
        let total_volume: f64 = round1(exercises.iter().map(|e| e.volume).sum());
        workouts.push(ParsedNoteWorkout {
            date: date_iso.to_string(),
            page_id: page_id.to_string(),
            title,
            plan_name,
            explicit_rest_seconds,
            exercises,
            total_sets,
            total_volume,
        });
        i = k;
    }

    workouts
}

// ---- Detailed set spec parser -----------------------------------------------------------------

fn is_pyramid_weight(prev_w: f64, a: f64, b: f64) -> bool {
    prev_w > 0.0 && (a >= prev_w || (a >= prev_w * 0.5 && a > b && a >= 20.0))
}

fn rest_strip_ascii_x(s: &str) -> Option<&str> {
    let first = *s.as_bytes().first()?;
    matches!(first, b'x' | b'X' | b'*').then(|| &s[1..])
}

fn remainder_has_own_sets(after_load: &str) -> bool {
    let mut s = after_load.trim_start();
    if let Some(rest) = s.strip_prefix('×').or_else(|| rest_strip_ascii_x(s)) {
        s = rest.trim_start();
    }
    let digits_len = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_len == 0 {
        return false;
    }
    let after_digits = &s[digits_len..];
    if after_digits.starts_with([':', '%', '/', '-', '.']) {
        return false;
    }
    let trimmed = after_digits.trim_start();
    if trimmed.starts_with(|c: char| c.is_ascii_alphabetic()) {
        let word_end = trimmed
            .bytes()
            .take_while(|b| b.is_ascii_alphabetic())
            .count();
        let word = trimmed[..word_end].to_ascii_lowercase();
        if matches!(
            word.as_str(),
            "s" | "sec" | "sek" | "min" | "h" | "m" | "km"
        ) {
            return false;
        }
        return word == "x";
    }
    if trimmed.starts_with('×') {
        return true;
    }
    trimmed.is_empty()
        || trimmed.starts_with([',', ';', '@'])
        || trimmed.as_bytes()[0].is_ascii_digit()
}

fn parse_nonneg_weight(tok: &str) -> Option<f64> {
    let bytes = tok.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_digit() {
        return None;
    }
    parse_strict_decimal(tok).filter(|&v| v >= 0.0)
}

fn is_pos_int(tok: &str) -> bool {
    tok.parse::<u32>().is_ok_and(|v| v > 0)
}

fn is_comma_rep_list(tokens: &[&str]) -> bool {
    let joined = tokens.join(" ");
    let parts: Vec<&str> = joined
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    joined.contains(',') && parts.len() >= 2 && parts.iter().all(|p| is_pos_int(p))
}

fn split_weight_tokens(norm: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in norm.split_whitespace() {
        let mut start = 0usize;
        for (idx, ch) in part.char_indices() {
            if ch == 'x' {
                if idx > start {
                    out.push(part[start..idx].to_string());
                }
                out.push("x".to_string());
                start = idx + 1;
            }
        }
        if start < part.len() {
            out.push(part[start..].to_string());
        }
    }
    out
}

fn is_unit_word(token: Option<&String>) -> bool {
    token.is_some_and(|t| {
        matches!(
            t.trim_end_matches('.').to_ascii_lowercase().as_str(),
            "s" | "sec"
                | "sek"
                | "min"
                | "h"
                | "m"
                | "km"
                | "kg"
                | "lb"
                | "lbs"
                | "rir"
                | "rpe"
                | "%"
        )
    })
}

fn starts_new_load_group(tail: &str, has_load: bool, max_rep: u32, prev_w: Option<f64>) -> bool {
    let s = tail.trim_start();
    if s.is_empty() {
        return false;
    }
    if let Some(head) = s.get(..2)
        && (head.eq_ignore_ascii_case("mc") || head.eq_ignore_ascii_case("bw"))
    {
        let mut rest = &s[2..];
        let next_ok = rest
            .as_bytes()
            .first()
            .is_none_or(|b| !b.is_ascii_alphabetic());
        if next_ok {
            let rs = rest.trim_start();
            if let Some(after_sign) = rs.strip_prefix('+').or_else(|| rs.strip_prefix('-')) {
                let ns = after_sign.trim_start();
                let num_end = ns
                    .bytes()
                    .take_while(|b| b.is_ascii_digit() || *b == b',' || *b == b'.')
                    .count();
                if num_end > 0 {
                    let after_num = ns[num_end..].trim_start();
                    let u_end = after_num
                        .bytes()
                        .take_while(|b| b.is_ascii_alphabetic())
                        .count();
                    let unit = after_num[..u_end].to_ascii_lowercase();
                    if matches!(unit.as_str(), "kg" | "lb" | "lbs") {
                        rest = &after_num[u_end..];
                    } else if after_sign.len() == ns.len() {
                        rest = &ns[num_end..];
                    }
                }
            }
            return remainder_has_own_sets(rest);
        }
    }
    let num_end = s
        .bytes()
        .take_while(|b| b.is_ascii_digit() || *b == b',' || *b == b'.')
        .count();
    if num_end == 0 {
        return false;
    }
    let raw_num = s[..num_end].trim_end_matches([',', '.']);
    if raw_num.is_empty() {
        return false;
    }
    let Some(val) = parse_nonneg_weight(raw_num) else {
        return false;
    };
    let after_num = &s[raw_num.len()..];
    let after_ws = after_num.trim_start();
    let u_end = after_ws
        .bytes()
        .take_while(|b| b.is_ascii_alphabetic())
        .count();
    if u_end > 0 {
        let unit = after_ws[..u_end].to_ascii_lowercase();
        if matches!(unit.as_str(), "kg" | "lb" | "lbs") {
            return remainder_has_own_sets(&after_ws[u_end..]);
        }
        return false;
    }
    if raw_num.contains([',', '.']) && remainder_has_own_sets(after_num) {
        return true;
    }
    if after_num.len() != after_ws.len()
        && (!has_load
            || max_rep == 0
            || val > f64::from(max_rep)
            || prev_w.is_some_and(|pw| pw > 0.0 && val >= pw))
    {
        let norm = after_ws.replace(['×', 'X', '*'], "x");
        let toks = split_weight_tokens(&norm);
        if toks.len() >= 3
            && toks[1] == "x"
            && is_pos_int(&toks[0])
            && is_pos_int(toks[2].trim_end_matches(','))
        {
            return true;
        }
    }
    false
}

fn track_group_chunk(
    chunk: &str,
    has_load: &mut bool,
    max_rep: &mut u32,
    prev_w: &mut Option<f64>,
) {
    let norm = chunk.replace(['×', 'X', '*'], "x");
    let toks = split_weight_tokens(&norm);
    for (idx, tok) in toks.iter().enumerate() {
        let lower = tok.to_ascii_lowercase();
        if lower == "mc"
            || lower == "bw"
            || lower.starts_with("mc+")
            || lower.starts_with("mc-")
            || lower.starts_with("bw+")
            || lower.starts_with("bw-")
        {
            *has_load = true;
            *max_rep = 0;
            *prev_w = None;
            continue;
        }
        if let Some(num) = lower
            .strip_suffix("kg")
            .or_else(|| lower.strip_suffix("lbs"))
            .or_else(|| lower.strip_suffix("lb"))
        {
            *has_load = true;
            *max_rep = 0;
            *prev_w = if num.is_empty() {
                idx.checked_sub(1)
                    .and_then(|p| parse_nonneg_weight(toks[p].trim_end_matches(',')))
            } else {
                parse_nonneg_weight(num)
            };
            continue;
        }
        if tok == "x" {
            if idx + 1 < toks.len()
                && let Ok(r) = toks[idx + 1].trim_end_matches(',').parse::<u32>()
            {
                *max_rep = (*max_rep).max(r);
            }
            continue;
        }
        if let Ok(r) = tok.trim_end_matches(',').parse::<u32>() {
            if idx + 1 < toks.len() && toks[idx + 1] == "x" {
                continue;
            }
            if idx + 2 < toks.len() && toks[idx + 2] == "x" {
                *has_load = true;
                *max_rep = 0;
                *prev_w = Some(f64::from(r));
                continue;
            }
            *max_rep = (*max_rep).max(r);
        } else if let Some(w) = parse_nonneg_weight(tok.trim_end_matches(','))
            && tok.contains([',', '.'])
        {
            *has_load = true;
            *max_rep = 0;
            *prev_w = Some(w);
        }
    }
}

fn split_set_groups(spec: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for segment in spec.split(';') {
        let seg = segment.trim();
        if seg.is_empty() {
            continue;
        }
        let mut start = 0usize;
        let mut chunk_start = 0usize;
        let mut has_load = false;
        let mut max_rep = 0u32;
        let mut prev_w: Option<f64> = None;
        let bytes = seg.as_bytes();
        for (idx, &b) in bytes.iter().enumerate() {
            if b == b',' && idx + 1 < bytes.len() && bytes[idx + 1].is_ascii_whitespace() {
                track_group_chunk(
                    &seg[chunk_start..idx],
                    &mut has_load,
                    &mut max_rep,
                    &mut prev_w,
                );
                chunk_start = idx + 1;
                if starts_new_load_group(&seg[idx + 1..], has_load, max_rep, prev_w) {
                    let part = seg[start..idx].trim();
                    if !part.is_empty() {
                        out.push(part);
                    }
                    start = idx + 1;
                    has_load = false;
                    max_rep = 0;
                    prev_w = None;
                }
            }
        }
        let tail = seg[start..].trim();
        if !tail.is_empty() {
            out.push(tail);
        }
    }
    out
}

fn is_bw_token(tok: &str) -> bool {
    let tl = tok.trim_end_matches(',').to_ascii_lowercase();
    tl == "mc"
        || tl == "bw"
        || tl.starts_with("mc+")
        || tl.starts_with("mc-")
        || tl.starts_with("bw+")
        || tl.starts_with("bw-")
}

fn split_trailing_bw(tokens: &[&str]) -> Option<(String, String)> {
    let len = tokens.len();
    if len == 0 {
        return None;
    }
    let last = tokens[len - 1].trim_end_matches(',');
    let last_low = last.to_ascii_lowercase();
    let is_unit = matches!(last_low.as_str(), "kg" | "lb" | "lbs");
    if is_bw_token(last) {
        let rest = tokens[..len - 1].join(" ");
        return Some((last.to_string(), rest));
    }
    if is_unit && len >= 2 {
        let prev = tokens[len - 2].trim_end_matches(',');
        if is_bw_token(prev) && (prev.contains('+') || prev.contains('-')) {
            let rest = tokens[..len - 2].join(" ");
            return Some((format!("{prev} {last}"), rest));
        }
        if len >= 3
            && (prev.starts_with('+') || prev.starts_with('-'))
            && is_bw_token(tokens[len - 3])
            && !tokens[len - 3].contains('+')
            && !tokens[len - 3].contains('-')
        {
            let bw = tokens[len - 3].trim_end_matches(',');
            let rest = tokens[..len - 3].join(" ");
            return Some((format!("{bw}{prev} {last}"), rest));
        }
    }
    if len >= 2
        && (last.starts_with('+') || last.starts_with('-'))
        && is_bw_token(tokens[len - 2])
        && !tokens[len - 2].contains('+')
        && !tokens[len - 2].contains('-')
    {
        let bw = tokens[len - 2].trim_end_matches(',');
        let rest = tokens[..len - 2].join(" ");
        return Some((format!("{bw}{last}"), rest));
    }
    None
}

fn extract_bw_load_and_rest(
    clean: &str,
    default_unit: GymUnit,
    target_unit: GymUnit,
) -> (LoadMeta, String) {
    let bw_label = if clean
        .get(..2)
        .is_some_and(|head| head.eq_ignore_ascii_case("bw"))
    {
        Some("BW")
    } else {
        Some("MC")
    };
    let after_bw = clean[2..].trim();
    if let Some(first) = after_bw.chars().next()
        && (first == '+' || first == '-')
    {
        let tokens: Vec<&str> = after_bw.split_whitespace().collect();
        if let Some(first_tok) = tokens.first() {
            let trimmed_tok = first_tok.trim_end_matches(',');
            let lower = trimmed_tok.to_ascii_lowercase();
            if let Some(num) = lower.strip_suffix("kg")
                && let Some(v) = parse_float_loose(num)
            {
                return (
                    LoadMeta {
                        target_weight: Some(convert_weight(v, GymUnit::Kg, target_unit)),
                        raw_weight: Some(v),
                        source_unit: Some(GymUnit::Kg),
                        bodyweight: true,
                        bw_label,
                    },
                    tokens[1..].join(" "),
                );
            }
            if let Some(num) = lower
                .strip_suffix("lbs")
                .or_else(|| lower.strip_suffix("lb"))
                && let Some(v) = parse_float_loose(num)
            {
                return (
                    LoadMeta {
                        target_weight: Some(convert_weight(v, GymUnit::Lb, target_unit)),
                        raw_weight: Some(v),
                        source_unit: Some(GymUnit::Lb),
                        bodyweight: true,
                        bw_label,
                    },
                    tokens[1..].join(" "),
                );
            }
            if let Some(v) = parse_float_loose(trimmed_tok) {
                if tokens.get(1).is_some_and(|u| u.eq_ignore_ascii_case("kg")) {
                    return (
                        LoadMeta {
                            target_weight: Some(convert_weight(v, GymUnit::Kg, target_unit)),
                            raw_weight: Some(v),
                            source_unit: Some(GymUnit::Kg),
                            bodyweight: true,
                            bw_label,
                        },
                        tokens[2..].join(" "),
                    );
                }
                if tokens
                    .get(1)
                    .is_some_and(|u| u.eq_ignore_ascii_case("lb") || u.eq_ignore_ascii_case("lbs"))
                {
                    return (
                        LoadMeta {
                            target_weight: Some(convert_weight(v, GymUnit::Lb, target_unit)),
                            raw_weight: Some(v),
                            source_unit: Some(GymUnit::Lb),
                            bodyweight: true,
                            bw_label,
                        },
                        tokens[2..].join(" "),
                    );
                }
                return (
                    LoadMeta {
                        target_weight: Some(convert_weight(v, default_unit, target_unit)),
                        raw_weight: Some(v),
                        source_unit: None,
                        bodyweight: true,
                        bw_label,
                    },
                    tokens[1..].join(" "),
                );
            }
        }
    }
    (
        LoadMeta {
            target_weight: None,
            raw_weight: None,
            source_unit: None,
            bodyweight: true,
            bw_label,
        },
        after_bw.to_string(),
    )
}

fn extract_explicit_load_and_rest(
    clean: &str,
    tokens: &[&str],
    default_unit: GymUnit,
    target_unit: GymUnit,
) -> (Option<LoadMeta>, String) {
    if tokens.first().is_some_and(|t| is_bw_token(t)) {
        let (load, rest) = extract_bw_load_and_rest(clean, default_unit, target_unit);
        return (Some(load), rest);
    }
    if let Some((bw_text, rest)) = split_trailing_bw(tokens) {
        let (load, _) = extract_bw_load_and_rest(&bw_text, default_unit, target_unit);
        return (Some(load), rest);
    }
    for (idx, tok) in tokens.iter().enumerate() {
        let lower = tok.to_ascii_lowercase();
        if let Some(num) = lower.strip_suffix("kg")
            && let Some(v) = parse_float_loose(num)
        {
            let mut rest: Vec<&str> = tokens[..idx].to_vec();
            rest.extend_from_slice(&tokens[idx + 1..]);
            return (
                Some(LoadMeta {
                    target_weight: Some(convert_weight(v, GymUnit::Kg, target_unit)),
                    raw_weight: Some(v),
                    source_unit: Some(GymUnit::Kg),
                    bodyweight: false,
                    bw_label: None,
                }),
                rest.join(" "),
            );
        }
        if let Some(num) = lower
            .strip_suffix("lbs")
            .or_else(|| lower.strip_suffix("lb"))
            && let Some(v) = parse_float_loose(num)
        {
            let mut rest: Vec<&str> = tokens[..idx].to_vec();
            rest.extend_from_slice(&tokens[idx + 1..]);
            return (
                Some(LoadMeta {
                    target_weight: Some(convert_weight(v, GymUnit::Lb, target_unit)),
                    raw_weight: Some(v),
                    source_unit: Some(GymUnit::Lb),
                    bodyweight: false,
                    bw_label: None,
                }),
                rest.join(" "),
            );
        }
        if (lower == "kg" || lower == "lb" || lower == "lbs")
            && idx > 0
            && let Some(v) = parse_float_loose(tokens[idx - 1])
        {
            let src = if lower == "kg" {
                GymUnit::Kg
            } else {
                GymUnit::Lb
            };
            let mut rest: Vec<&str> = tokens[..idx - 1].to_vec();
            rest.extend_from_slice(&tokens[idx + 1..]);
            return (
                Some(LoadMeta {
                    target_weight: Some(convert_weight(v, src, target_unit)),
                    raw_weight: Some(v),
                    source_unit: Some(src),
                    bodyweight: false,
                    bw_label: None,
                }),
                rest.join(" "),
            );
        }
    }
    (None, clean.to_string())
}

fn extract_unitless_weight_and_rest(
    clean: &str,
    default_unit: GymUnit,
    target_unit: GymUnit,
) -> Option<(f64, String)> {
    let norm = clean.replace(['×', 'X', '*'], "x");
    let owned = split_weight_tokens(&norm);
    let toks: Vec<&str> = owned.iter().map(String::as_str).collect();
    let convert = |w: f64| convert_weight(w, default_unit, target_unit);

    if toks.len() >= 4
        && toks[2] == "x"
        && let Some(val) = parse_nonneg_weight(toks[0])
        && is_pos_int(toks[1])
    {
        let r_head = toks[3].split(',').next().unwrap_or("");
        if toks.len() == 4 && is_pos_int(toks[3]) {
            return Some((convert(val), format!("{}x{}", toks[1], toks[3])));
        }
        if is_pos_int(r_head)
            && (toks[3].contains(',') || toks.get(4).is_some_and(|t| t.starts_with(',')))
            && let Some((_, rest)) = clean.split_once(char::is_whitespace)
        {
            return Some((convert(val), rest.trim().to_string()));
        }
    }
    if let [s, "x", r, w] = toks.as_slice()
        && is_pos_int(s)
        && is_pos_int(r)
        && let Some(val) = parse_nonneg_weight(w)
    {
        return Some((convert(val), format!("{s}x{r}")));
    }

    if let [a, "x", b, "x", c] = toks.as_slice()
        && is_pos_int(b)
    {
        let a_lead_decimal = a.contains('.') || a.contains(',');
        let c_trail_decimal = c.contains('.') || c.contains(',');
        let attached: Vec<bool> = norm
            .match_indices('x')
            .map(|(at, _)| {
                !norm[..at].ends_with(char::is_whitespace)
                    && !norm[at + 1..].starts_with(char::is_whitespace)
            })
            .collect();
        let (ab_attached, bc_attached) = (attached[0], attached[1]);

        let a_is_weight = if bc_attached && !ab_attached {
            true
        } else if ab_attached && !bc_attached {
            false
        } else if a_lead_decimal && !c_trail_decimal {
            true
        } else if c_trail_decimal && !a_lead_decimal {
            false
        } else if let (Some(av), Some(cv)) = (parse_nonneg_weight(a), parse_nonneg_weight(c)) {
            av > cv
        } else {
            false
        };

        if a_is_weight
            && let Some(val) = parse_nonneg_weight(a)
            && is_pos_int(c)
        {
            return Some((convert(val), format!("{b}x{c}")));
        }
        if !a_is_weight
            && is_pos_int(a)
            && let Some(val) = parse_nonneg_weight(c)
        {
            return Some((convert(val), format!("{a}x{b}")));
        }
    }

    if toks.len() >= 3
        && toks[1] == "x"
        && let Some(val) = parse_nonneg_weight(toks[0])
        && (val >= 10.0 || !is_pos_int(toks[0]))
        && is_comma_rep_list(&toks[2..])
        && toks[2..]
            .join(" ")
            .split(',')
            .filter_map(|p| p.trim().parse::<u32>().ok())
            .all(|r| val > f64::from(r))
    {
        return Some((convert(val), toks[2..].join(" ")));
    }

    if toks.len() >= 2
        && (toks[0].contains('.') || toks[0].contains(','))
        && let Some(val) = parse_nonneg_weight(toks[0])
    {
        let tail = if toks[1] == "x" {
            &toks[2..]
        } else {
            &toks[1..]
        };
        let pairs = !tail.is_empty()
            && toks[1] != "x"
            && tail[0].matches(',').count() == 1
            && !tail[0].ends_with(',');
        if (tail.len() == 1 && is_pos_int(tail[0])) || (!pairs && is_comma_rep_list(tail)) {
            return Some((convert(val), tail.join(" ")));
        }
    }

    None
}

fn extract_load_and_rest(
    clean: &str,
    default_unit: GymUnit,
    target_unit: GymUnit,
) -> (Option<LoadMeta>, String) {
    let tokens: Vec<&str> = clean.split_whitespace().collect();
    let (exp, exp_rest) = extract_explicit_load_and_rest(clean, &tokens, default_unit, target_unit);
    if exp.is_some() {
        return (exp, exp_rest);
    }
    if let Some((w, rest)) = extract_unitless_weight_and_rest(clean, default_unit, target_unit) {
        return (
            Some(LoadMeta {
                target_weight: Some(w),
                raw_weight: Some(convert_weight(w, target_unit, default_unit)),
                source_unit: None,
                bodyweight: false,
                bw_label: None,
            }),
            rest,
        );
    }
    (None, clean.to_string())
}

fn parse_distance_spec(exp_body: &str) -> Option<(u32, f64, DistanceUnit, Option<u32>)> {
    let mut s = exp_body.trim();
    let mut dur = None;
    while !s.is_empty() {
        let Some((first, rest)) = s.split_once(char::is_whitespace) else {
            break;
        };
        if first.starts_with('#') {
            s = rest.trim_start();
            continue;
        }
        if first.contains(':') && dur.is_none() {
            dur = Some(parse_mm_ss(first)?);
            s = rest.trim_start();
            continue;
        }
        break;
    }
    if s.is_empty() {
        return None;
    }
    let mut sets_n = 1u32;
    let count_end = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if count_end > 0 {
        let after_count = s[count_end..].trim_start();
        let after_x = after_count
            .strip_prefix('×')
            .or_else(|| rest_strip_ascii_x(after_count));
        if let Some(rest) = after_x {
            let n = s[..count_end].parse::<u32>().ok()?;
            if n == 0 {
                return None;
            }
            sets_n = n.min(100);
            s = rest.trim_start();
        }
    }
    let num_end = s
        .bytes()
        .take_while(|b| b.is_ascii_digit() || *b == b',' || *b == b'.')
        .count();
    if num_end == 0 {
        return None;
    }
    let val = parse_float_loose(&s[..num_end]).filter(|&v| v > 0.0)?;
    let after_num = s[num_end..].trim_start();
    let unit_end = after_num
        .bytes()
        .take_while(|b| b.is_ascii_alphabetic())
        .count();
    let unit_str = after_num[..unit_end].to_ascii_lowercase();
    let (km, dist_unit) = match unit_str.as_str() {
        "km" => (val, DistanceUnit::Kilometers),
        "m" => (val / 1000.0, DistanceUnit::Meters),
        _ => return None,
    };
    for tok in after_num[unit_end..].split_whitespace() {
        if tok.starts_with('#') {
            continue;
        }
        if dur.is_none() && tok.contains(':') {
            dur = Some(parse_mm_ss(tok)?);
            continue;
        }
        return None;
    }
    Some((sets_n, km, dist_unit, dur))
}

fn parse_timed_spec(exp_body: &str) -> Option<(u32, u32, DurationUnit)> {
    let body = exp_body.trim();
    let body_lower = body.to_ascii_lowercase();
    let (suf, scale, dur_unit) = [
        ("min", 60.0_f64, DurationUnit::Min),
        ("sek", 1.0, DurationUnit::Sec),
        ("sec", 1.0, DurationUnit::Sec),
        ("h", 3600.0, DurationUnit::Hour),
        ("s", 1.0, DurationUnit::Sec),
    ]
    .into_iter()
    .find(|(suf, _, _)| {
        body_lower
            .strip_suffix(suf)
            .and_then(|prefix| prefix.as_bytes().last())
            .is_some_and(|b| b.is_ascii_whitespace() || b.is_ascii_digit())
    })?;
    let without_unit = body[..body.len() - suf.len()].trim();
    let norm_x = without_unit.replace(['×', 'X', '*'], "x");
    if let Some((a, b)) = norm_x.split_once('x') {
        let sets_n = a.trim().parse::<u32>().ok().filter(|&n| n > 0)?;
        let val = parse_float_loose(b).filter(|&v| v > 0.0)?;
        let secs = (val * scale).round() as u32;
        (secs > 0).then_some((sets_n.min(100), secs, dur_unit))
    } else {
        let val = parse_float_loose(without_unit).filter(|&v| v > 0.0)?;
        let secs = (val * scale).round() as u32;
        (secs > 0).then_some((1, secs, dur_unit))
    }
}

pub fn parse_sets_spec(spec: &str, default_unit: GymUnit, target_unit: GymUnit) -> Vec<GymSet> {
    parse_sets_detailed(spec, default_unit, target_unit)
        .into_iter()
        .map(|s| s.dto)
        .collect()
}

pub fn parse_sets_detailed(
    spec: &str,
    default_unit: GymUnit,
    target_unit: GymUnit,
) -> Vec<DetailedSet> {
    let empty_load = LoadMeta {
        target_weight: None,
        raw_weight: None,
        source_unit: None,
        bodyweight: false,
        bw_label: None,
    };
    let spec = strip_exercise_trailing_meta(spec);
    let mut out = Vec::new();
    let mut prev_load: Option<LoadMeta> = None;
    let mut counted = false;
    for seg in split_set_groups(spec) {
        let mut rpe: Option<f64> = None;
        let mut clean_tokens: Vec<&str> = Vec::new();
        for tok in seg.split_whitespace() {
            if let Some(r_str) = tok.strip_prefix('@')
                && let Some(v) = parse_float_loose(r_str)
            {
                rpe = Some(v);
                continue;
            }
            if let Some((head, r_str)) = tok.split_once('@')
                && !head.is_empty()
                && let Some(v) = parse_float_loose(r_str)
            {
                rpe = Some(v);
                clean_tokens.push(head);
                continue;
            }
            clean_tokens.push(tok);
        }
        let clean = clean_tokens.join(" ");
        let (exp_load, exp_body) =
            extract_explicit_load_and_rest(&clean, &clean_tokens, default_unit, target_unit);

        if let Some((sets_n, km, dist_unit, dur)) = parse_distance_spec(&exp_body) {
            let load = exp_load.unwrap_or(empty_load);
            if exp_load.is_some() {
                prev_load = Some(load);
            }
            for _ in 0..sets_n {
                out.push(DetailedSet::from_load(
                    load,
                    None,
                    rpe,
                    dur,
                    None,
                    Some(km),
                    Some(dist_unit),
                ));
            }
            continue;
        }

        if let Some((sets_n, secs, dur_unit)) = parse_timed_spec(&exp_body) {
            let load = exp_load.unwrap_or(empty_load);
            if exp_load.is_some() {
                prev_load = Some(load);
            }
            for _ in 0..sets_n {
                out.push(DetailedSet::from_load(
                    load,
                    None,
                    rpe,
                    Some(secs),
                    Some(dur_unit),
                    None,
                    None,
                ));
            }
            continue;
        }

        let (own_load, reps_part) = if let Some(load) = exp_load {
            (Some(load), exp_body)
        } else {
            extract_load_and_rest(&clean, default_unit, target_unit)
        };
        if let Some(load) = own_load {
            prev_load = Some(load);
        }

        let norm_reps = reps_part.replace(['×', 'X', '*'], "x");
        let norm_reps = norm_reps
            .trim()
            .trim_start_matches('x')
            .trim_end_matches('x')
            .trim();

        let counted_before = counted;
        counted = norm_reps.contains('x') || (counted && own_load.is_none());

        let eff_load = own_load.or(prev_load).unwrap_or(empty_load);

        let single_toks = split_weight_tokens(norm_reps);
        if !norm_reps.contains(',')
            && let [a, x, b] = single_toks.as_slice()
            && x == "x"
            && let (Ok(sets_n), Ok(r)) = (a.parse::<u32>(), b.parse::<u32>())
            && sets_n > 0
            && r > 0
        {
            if own_load.is_none()
                && let Some(pl) = prev_load
                && !pl.bodyweight
                && let Some(pw) = pl.target_weight
                && (sets_n >= 10 || !counted_before)
                && is_pyramid_weight(
                    convert_weight(pw, target_unit, default_unit),
                    f64::from(sets_n),
                    f64::from(r),
                )
            {
                counted = false;
                let load = LoadMeta {
                    target_weight: Some(convert_weight(
                        f64::from(sets_n),
                        default_unit,
                        target_unit,
                    )),
                    raw_weight: Some(f64::from(sets_n)),
                    source_unit: None,
                    bodyweight: false,
                    bw_label: None,
                };
                prev_load = Some(load);
                out.push(DetailedSet::from_load(
                    load,
                    Some(r),
                    rpe,
                    None,
                    None,
                    None,
                    None,
                ));
                continue;
            }
            for _ in 0..sets_n.min(100) {
                out.push(DetailedSet::from_load(
                    eff_load,
                    Some(r),
                    rpe,
                    None,
                    None,
                    None,
                    None,
                ));
            }
            continue;
        }

        if norm_reps.contains(',') || norm_reps.contains(' ') {
            for part in norm_reps.split(',') {
                let toks = split_weight_tokens(part);
                let mut ti = 0usize;
                while ti < toks.len() {
                    if toks[ti] == "x" {
                        ti += 1;
                        continue;
                    }
                    if ti + 2 < toks.len()
                        && toks[ti + 1] == "x"
                        && let (Ok(count), Ok(r)) =
                            (toks[ti].parse::<u32>(), toks[ti + 2].parse::<u32>())
                    {
                        if is_unit_word(toks.get(ti + 3)) {
                            break;
                        }
                        let count = if r > 0 { count.min(100) } else { 0 };
                        for _ in 0..count {
                            out.push(DetailedSet::from_load(
                                eff_load,
                                Some(r),
                                rpe,
                                None,
                                None,
                                None,
                                None,
                            ));
                        }
                        ti += 3;
                        continue;
                    }
                    let Ok(r) = toks[ti].parse::<u32>() else {
                        break;
                    };
                    if is_unit_word(toks.get(ti + 1)) {
                        break;
                    }
                    if r > 0 {
                        out.push(DetailedSet::from_load(
                            eff_load,
                            Some(r),
                            rpe,
                            None,
                            None,
                            None,
                            None,
                        ));
                    }
                    ti += 1;
                }
            }
            continue;
        }

        if let Ok(r) = norm_reps.parse::<u32>()
            && r > 0
        {
            out.push(DetailedSet::from_load(
                eff_load,
                Some(r),
                rpe,
                None,
                None,
                None,
                None,
            ));
        }
    }
    out
}

// ---- Formatting sets & plans ------------------------------------------------------------------

fn format_clock_u32(sec: u32) -> String {
    let h = sec / 3600;
    let m = (sec / 60) % 60;
    let s = sec % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn format_duration_val(sec: u32, unit: Option<DurationUnit>, comma: bool) -> String {
    match unit {
        Some(DurationUnit::Hour) if sec.is_multiple_of(3600) => format!("{} h", sec / 3600),
        Some(DurationUnit::Hour) => format!("{} h", format_num_2(f64::from(sec) / 3600.0, comma)),
        Some(DurationUnit::Min) if sec.is_multiple_of(60) => format!("{} min", sec / 60),
        Some(DurationUnit::Min) => format!("{} min", format_num_2(f64::from(sec) / 60.0, comma)),
        Some(DurationUnit::Sec) => format!("{sec} s"),
        None if sec >= 120 && sec.is_multiple_of(60) => format!("{} min", sec / 60),
        None => format!("{sec} s"),
    }
}

fn format_distance_val(km: f64, unit: Option<DistanceUnit>, comma: bool) -> String {
    match unit {
        Some(DistanceUnit::Meters) => format!("{} m", format_num_2(km * 1000.0, comma)),
        Some(DistanceUnit::Kilometers) => format!("{} km", format_num_2(km, comma)),
        None if km < 1.0 => format!("{} m", format_num_2(km * 1000.0, comma)),
        None => format!("{} km", format_num_2(km, comma)),
    }
}

fn format_load_prefix(
    set: &DetailedSet,
    default_unit: GymUnit,
    comma: bool,
    polish_bw: bool,
) -> String {
    if set.dto.bodyweight {
        let bw = set.bw_label.unwrap_or(if polish_bw { "MC" } else { "BW" });
        let unit = set.weight_unit.unwrap_or(default_unit);
        match set.raw_weight.filter(|v| v.is_finite() && v.abs() > 0.01) {
            Some(delta) if delta > 0.0 => {
                format!("{bw}+{} {}", format_num_2(delta, comma), unit.as_str())
            }
            Some(delta) => format!("{bw}{} {}", format_num_2(delta, comma), unit.as_str()),
            None => bw.to_string(),
        }
    } else if let Some(w) = set.raw_weight.filter(|v| v.is_finite() && *v > 0.0) {
        let unit = set.weight_unit.unwrap_or(default_unit);
        format!("{} {}", format_num_2(w, comma), unit.as_str())
    } else {
        String::new()
    }
}

fn same_plan_set_group(a: &DetailedSet, b: &DetailedSet) -> bool {
    let same_load = a.dto.bodyweight == b.dto.bodyweight
        && a.bw_label == b.bw_label
        && a.raw_weight == b.raw_weight
        && a.weight_unit == b.weight_unit
        && a.dto.rpe == b.dto.rpe;
    if !same_load {
        return false;
    }
    if a.dto.distance_km.is_some() || b.dto.distance_km.is_some() {
        a.dto.distance_km == b.dto.distance_km
            && a.distance_unit == b.distance_unit
            && a.dto.duration_sec == b.dto.duration_sec
    } else if a.dto.reps.is_some() || b.dto.reps.is_some() {
        a.dto.reps.is_some()
            && b.dto.reps.is_some()
            && a.dto.duration_sec.is_none()
            && b.dto.duration_sec.is_none()
    } else {
        a.dto.duration_sec == b.dto.duration_sec && a.duration_unit == b.duration_unit
    }
}

fn format_plan_set_group(
    group: &[DetailedSet],
    default_unit: GymUnit,
    comma: bool,
    polish_bw: bool,
) -> String {
    let first = &group[0];
    let load_text = format_load_prefix(first, default_unit, comma, polish_bw);
    let mut parts: Vec<String> = Vec::new();
    if let Some(km) = first.dto.distance_km {
        if !load_text.is_empty() {
            parts.push(load_text);
        }
        let mut d = format_distance_val(km, first.distance_unit, comma);
        if let Some(sec) = first.dto.duration_sec.filter(|&v| v > 0) {
            d.push(' ');
            d.push_str(&format_clock_u32(sec));
        }
        if group.len() > 1 {
            d = format!("{}×{d}", group.len());
        }
        parts.push(d);
    } else if let Some(first_reps) = first.dto.reps {
        if !load_text.is_empty() {
            parts.push(load_text);
        }
        let all_same = group.iter().all(|s| s.dto.reps == Some(first_reps));
        if all_same && group.len() > 1 {
            parts.push(format!("{}×{first_reps}", group.len()));
        } else {
            let list = group
                .iter()
                .map(|s| s.dto.reps.unwrap_or(0).to_string())
                .collect::<Vec<_>>()
                .join(", ");
            parts.push(format!("× {list}"));
        }
    } else if let Some(sec) = first.dto.duration_sec {
        if !load_text.is_empty() {
            parts.push(load_text);
        }
        let d = format_duration_val(sec, first.duration_unit, comma);
        if group.len() > 1 {
            parts.push(format!("{}×{d}", group.len()));
        } else {
            parts.push(d);
        }
    }
    if let Some(rpe) = first.dto.rpe.filter(|v| v.is_finite()) {
        parts.push(format!("@{}", format_num_2(rpe, comma)));
    }
    parts.join(" ")
}

pub fn format_plan_sets(
    sets: &[DetailedSet],
    default_unit: GymUnit,
    comma: bool,
    polish_bw: bool,
) -> String {
    let mut groups: Vec<String> = Vec::new();
    let mut start = 0usize;
    while start < sets.len() {
        let mut end = start + 1;
        while end < sets.len() && same_plan_set_group(&sets[start], &sets[end]) {
            end += 1;
        }
        groups.push(format_plan_set_group(
            &sets[start..end],
            default_unit,
            comma,
            polish_bw,
        ));
        start = end;
    }
    groups.join("; ")
}

#[allow(clippy::too_many_arguments)]
pub fn format_set_fragment(
    weight: Option<f64>,
    reps: Option<u32>,
    sets_count: Option<u32>,
    rpe: Option<f64>,
    bodyweight: bool,
    duration: Option<(u32, Option<DurationUnit>)>,
    distance: Option<(f64, Option<DistanceUnit>)>,
    unit: GymUnit,
    comma: bool,
    polish_bw: bool,
) -> String {
    let sets_n = sets_count.unwrap_or(1).clamp(1, 50);
    let load = if bodyweight {
        let bw = if polish_bw { "MC" } else { "BW" };
        match weight.filter(|v| v.is_finite() && v.abs() > 0.01) {
            Some(delta) if delta > 0.0 => {
                format!("{bw}+{} {}", format_num_2(delta, comma), unit.as_str())
            }
            Some(delta) => format!("{bw}{} {}", format_num_2(delta, comma), unit.as_str()),
            None => bw.to_string(),
        }
    } else if let Some(w) = weight.filter(|v| v.is_finite() && *v > 0.0) {
        format!("{} {}", format_num_2(w, comma), unit.as_str())
    } else {
        String::new()
    };

    let mut out = if let Some((km, dist_u)) = distance.filter(|(v, _)| v.is_finite() && *v > 0.0) {
        let mut s = format_distance_val(km, dist_u, comma);
        if let Some((sec, _)) = duration.filter(|&(v, _)| v > 0) {
            s.push(' ');
            s.push_str(&format_clock_u32(sec));
        }
        if sets_n > 1 {
            s = format!("{sets_n}×{s}");
        }
        if load.is_empty() {
            s
        } else {
            format!("{load} {s}")
        }
    } else if let Some((sec, dur_u)) = duration.filter(|&(v, _)| v > 0) {
        let d = format_duration_val(sec, dur_u, comma);
        let s = if sets_n > 1 {
            format!("{sets_n}×{d}")
        } else {
            d
        };
        if load.is_empty() {
            s
        } else {
            format!("{load} {s}")
        }
    } else {
        let reps_n = reps.unwrap_or(8).max(1);
        if !load.is_empty() {
            if sets_n > 1 {
                format!("{load} {sets_n}×{reps_n}")
            } else {
                format!("{load} × {reps_n}")
            }
        } else if sets_n > 1 {
            format!("{sets_n}×{reps_n}")
        } else {
            format!("1×{reps_n}")
        }
    };

    if let Some(rpe_val) = rpe.filter(|v| v.is_finite() && (1.0..=10.0).contains(v)) {
        out.push_str(&format!(" @{}", format_num_2(rpe_val, comma)));
    }
    out
}

// ---- Plan parsing & auto-progression ----------------------------------------------------------

pub fn parse_progression_step(raw: &str) -> Option<(f64, Option<GymUnit>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }
    let lower = trimmed
        .strip_prefix('+')
        .unwrap_or(trimmed)
        .trim()
        .to_ascii_lowercase();
    let (num_str, unit) = if let Some(n) = lower.strip_suffix("kg") {
        (n, Some(GymUnit::Kg))
    } else if let Some(n) = lower
        .strip_suffix("lbs")
        .or_else(|| lower.strip_suffix("lb"))
    {
        (n, Some(GymUnit::Lb))
    } else {
        (lower.as_str(), None)
    };
    let val = parse_float_loose(num_str).filter(|&v| v >= 0.0)?;
    Some((val, unit))
}

pub fn is_weighted_rep_set(set: &DetailedSet) -> bool {
    set.dto.reps.is_some()
        && !set.dto.bodyweight
        && set.dto.duration_sec.is_none()
        && set.dto.distance_km.is_none()
}

pub fn build_last_perf_map(
    workouts: &[ParsedNoteWorkout],
    default_unit: GymUnit,
    target_unit: GymUnit,
) -> FastMap<String, (String, Vec<DetailedSet>)> {
    let mut last_perf: FastMap<String, (String, Vec<DetailedSet>)> = FastMap::default();
    for w in workouts {
        for ex in &w.exercises {
            if !ex.done {
                continue;
            }
            let detailed = parse_sets_detailed(&ex.raw_summary, default_unit, target_unit);
            let weighted: Vec<DetailedSet> = detailed
                .into_iter()
                .filter(|s| is_weighted_rep_set(s) && s.raw_weight.is_some_and(|v| v > 0.0))
                .collect();
            if weighted.is_empty() {
                continue;
            }
            let key = fold_key_pure(&ex.name);
            match last_perf.get_mut(&key) {
                Some((prev_date, prev_sets)) if *prev_date == w.date => {
                    prev_sets.extend(weighted);
                }
                _ => {
                    last_perf.insert(key, (w.date.clone(), weighted));
                }
            }
        }
    }
    last_perf
}

#[allow(clippy::too_many_arguments)]
pub fn parse_plan_page_exercises(
    content: &str,
    page_id: &str,
    default_unit: GymUnit,
    target_unit: GymUnit,
    comma: bool,
    polish_bw: bool,
    last_perf: &FastMap<String, (String, Vec<DetailedSet>)>,
) -> Vec<(ParsedPlanExercise, String)> {
    let code = code_lines(content);
    let lines = split_lines_raw(content);
    let mut out = Vec::new();

    for (idx, line) in lines.iter().enumerate() {
        if code.contains(&idx) {
            continue;
        }
        let raw = line.text;
        let trimmed = raw.strip_prefix('\u{feff}').unwrap_or(raw).trim();
        if leading_indent(raw) != 0
            || !(trimmed.starts_with("- ")
                || trimmed.starts_with("* ")
                || trimmed.starts_with("+ "))
        {
            continue;
        }
        let Some(parsed) = parse_exercise_line(raw, idx, page_id, default_unit, target_unit, None)
        else {
            continue;
        };

        let mut planned_sets = parse_sets_detailed(&parsed.raw_summary, default_unit, target_unit);
        let mut step_spec: Option<(f64, Option<GymUnit>)> = None;
        let mut j = idx + 1;
        while j < lines.len() {
            if code.contains(&j) {
                j += 1;
                continue;
            }
            if leading_indent(lines[j].text) == 0 {
                break;
            }
            let sub_trimmed = lines[j].text.trim();
            let sub = sub_trimmed.to_ascii_lowercase();
            if let Some(rest) = sub
                .strip_prefix("progresja::")
                .or_else(|| sub.strip_prefix("progression::"))
            {
                let start = sub_trimmed.len() - rest.len();
                if let Some(parsed_step) = parse_progression_step(&sub_trimmed[start..]) {
                    step_spec = Some(parsed_step);
                }
            }
            j += 1;
        }

        let step_in_target = match step_spec {
            Some((val, parsed_unit)) => {
                let s_unit = parsed_unit.unwrap_or(default_unit);
                convert_weight(val, s_unit, target_unit)
            }
            None => target_unit.default_step(),
        };

        let mut planned_rep_targets: Vec<u32> = planned_sets
            .iter()
            .filter(|s| is_weighted_rep_set(s))
            .filter_map(|s| s.dto.reps)
            .collect();
        let target_sets = u32::try_from(planned_sets.len()).unwrap_or(3).max(1);
        let target_reps = planned_sets
            .iter()
            .find_map(|s| {
                if s.dto.duration_sec.is_none() && s.dto.distance_km.is_none() {
                    s.dto.reps
                } else {
                    None
                }
            })
            .unwrap_or(0);
        let target_duration_sec = planned_sets.iter().find_map(|s| s.dto.duration_sec);
        let target_distance_km = planned_sets.iter().find_map(|s| s.dto.distance_km);

        let has_weighted_rep = !planned_rep_targets.is_empty();
        let suggested_weight = if !has_weighted_rep {
            None
        } else if let Some((_, last_sets)) = last_perf.get(&fold_key_pure(&parsed.name)) {
            let top = last_sets
                .iter()
                .filter_map(|s| {
                    let raw_w = s.raw_weight?;
                    let eff_unit = s.weight_unit.unwrap_or(default_unit);
                    let kg = convert_weight(raw_w, eff_unit, GymUnit::Kg);
                    Some((raw_w, s.weight_unit, eff_unit, kg))
                })
                .max_by(|a, b| a.3.total_cmp(&b.3));
            if let Some((top_w, top_explicit_unit, top_eff_unit, _)) = top {
                let mut done_reps: Vec<u32> = last_sets
                    .iter()
                    .filter(|s| {
                        s.raw_weight == Some(top_w)
                            && s.weight_unit.unwrap_or(default_unit) == top_eff_unit
                    })
                    .filter_map(|s| s.dto.reps)
                    .collect();
                done_reps.sort_unstable_by(|a, b| b.cmp(a));
                planned_rep_targets.sort_unstable_by(|a, b| b.cmp(a));
                let success = done_reps.len() >= planned_rep_targets.len()
                    && planned_rep_targets
                        .iter()
                        .zip(done_reps.iter())
                        .all(|(want, got)| got >= want);
                let next_raw = if success {
                    match step_spec {
                        Some((val, parsed_unit)) => {
                            let s_unit = parsed_unit.unwrap_or(default_unit);
                            let converted = s_unit != top_eff_unit;
                            let inc = convert_weight(val, s_unit, top_eff_unit);
                            if converted {
                                round1(top_w + inc)
                            } else {
                                round2(top_w + inc)
                            }
                        }
                        None => round2(top_w + top_eff_unit.default_step()),
                    }
                } else {
                    round2(top_w)
                };
                let applied_unit = top_explicit_unit.unwrap_or(top_eff_unit);
                let next_target = convert_weight(next_raw, applied_unit, target_unit);
                for set in &mut planned_sets {
                    if is_weighted_rep_set(set) {
                        set.raw_weight = Some(next_raw);
                        set.weight_unit = Some(applied_unit);
                        set.dto.weight = Some(next_target);
                    }
                }
                Some(round2(next_target))
            } else {
                planned_sets
                    .iter()
                    .filter(|s| is_weighted_rep_set(s))
                    .filter_map(|s| s.dto.weight)
                    .next_back()
                    .map(round2)
            }
        } else {
            planned_sets
                .iter()
                .filter(|s| is_weighted_rep_set(s))
                .filter_map(|s| s.dto.weight)
                .next_back()
                .map(round2)
        };

        for set in &mut planned_sets {
            if let Some(w) = set.dto.weight {
                set.dto.weight = Some(round2(w));
            }
            if let Some(rw) = set.raw_weight {
                set.raw_weight = Some(round2(rw));
            }
            if let Some(d) = set.dto.distance_km {
                set.dto.distance_km = Some(round3(d));
            }
        }

        let counted = planned_sets.iter().rfind(|s| s.dto.reps.is_some());
        let template_set = counted.or(planned_sets.last()).map(|set| {
            let mut s = set.dto;
            s.rpe = None;
            s
        });
        let sets_summary = (!planned_sets.is_empty())
            .then(|| format_plan_sets(&planned_sets, default_unit, comma, polish_bw));
        let md_line = match sets_summary.as_deref() {
            Some(spec) if !spec.is_empty() => format!("  - [ ] [[{}]] {spec}", parsed.name),
            _ => format!("  - [ ] [[{}]]", parsed.name),
        };
        let dto_sets: Vec<GymSet> = planned_sets.iter().map(|s| s.dto).collect();

        out.push((
            ParsedPlanExercise {
                name: parsed.name,
                target_sets,
                target_reps,
                suggested_weight,
                progression_step: round2(step_in_target),
                target_duration_sec,
                target_distance_km: target_distance_km.map(round3),
                sets: dto_sets,
                sets_summary,
                template_set,
            },
            md_line,
        ));
    }

    out
}

// ---- Non-destructive `log-set` editing & `loses_explicit_weight` guard ------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetEditError {
    EmptyExercise,
    GuardedWeight,
    NotExerciseLine,
}

#[derive(Debug, Clone)]
pub struct LogSetEditSpec {
    pub exercise: String,
    pub set_spec: String,
    pub note: Option<String>,
    pub done: bool,
    pub task_keyword: bool,
    pub unit: GymUnit,
    pub german_plan_word: bool,
}

impl LogSetEditSpec {
    pub fn new_line_marker(&self) -> &'static str {
        match (self.task_keyword, self.done) {
            (true, true) => "DONE ",
            (true, false) => "TODO ",
            (false, true) => "[x] ",
            (false, false) => "[ ] ",
        }
    }

    pub fn formatted_new_bullet(&self, indent: &str) -> String {
        let marker = self.new_line_marker();
        match self
            .note
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(n) => format!(
                "{indent}- {marker}[[{}]] {} {n}",
                self.exercise, self.set_spec
            ),
            None => format!("{indent}- {marker}[[{}]] {}", self.exercise, self.set_spec),
        }
    }
}

/// Checks whether `raw_line` contains an explicit weight (`kg`/`lb`/`lbs` or `MC`/`BW`) in its
/// sets portion that failed to attach to any parsed set (`loses_explicit_weight`).
pub fn line_loses_explicit_weight(raw_line: &str) -> bool {
    let Some((_, body)) = exercise_text(raw_line) else {
        return false;
    };
    if let Some(entry) = parse_entry(body) {
        return loses_explicit_weight(body, &entry);
    }
    // Even if `parse_entry` returned `None` (0 sets), check if the sets portion outside comments/meta
    // carries an explicit `<number> kg/lb/lbs` that would be lost or corrupted.
    let (_, sets_slice, _) = split_sets(raw_line, body.trim_start().starts_with("[["));
    has_raw_weight_unit(sets_slice)
}

fn has_raw_weight_unit(s: &str) -> bool {
    let bytes = s.as_bytes();
    let n = bytes.len();
    let mut pos = 0usize;
    while pos < n {
        if bytes[pos].is_ascii_digit() {
            let start = pos;
            while pos < n && (bytes[pos].is_ascii_digit() || matches!(bytes[pos], b'.' | b',')) {
                pos += 1;
            }
            if pos > start {
                while pos < n && is_ascii_ws(bytes[pos]) {
                    pos += 1;
                }
                let u_start = pos;
                while pos < n && bytes[pos].is_ascii_alphabetic() {
                    pos += 1;
                }
                if pos > u_start {
                    let u = s[u_start..pos].to_ascii_lowercase();
                    if matches!(u.as_str(), "kg" | "lb" | "lbs") {
                        return true;
                    }
                }
            }
            continue;
        }
        pos += 1;
    }
    false
}

fn split_sets(line: &str, linked: bool) -> (&str, &str, &str) {
    let text = exercise_text(line).map_or(line, |(_, text)| text);
    let name_end = match text.find("]]") {
        Some(close) if linked => close + 2,
        _ => unlinked_name_end(text),
    };
    let (name, rest) = line.split_at(line.len() - text.len() + name_end);
    let sets = strip_exercise_trailing_meta(rest);
    let sets_end = match sets {
        "" => 0,
        _ => rest.len() - rest.trim_start().len() + sets.len(),
    };
    (name, sets, &rest[sets_end..])
}

fn mark_task_done_prefix(name: &str) -> String {
    if let Some((Some(marker), _)) = parse_bullet_line(name) {
        let replacement = if marker.is_keyword { "DONE" } else { "[x]" };
        let mut out = String::with_capacity(name.len() + 2);
        out.push_str(&name[..marker.from]);
        out.push_str(replacement);
        out.push_str(&name[marker.to..]);
        return out;
    }
    name.replacen("[ ]", "[x]", 1)
}

fn with_set(line: &str, entry: &ParsedExerciseEntry, spec: &LogSetEditSpec) -> String {
    let (name, sets, ending) = split_sets(line, entry.linked);
    let note_part = match spec
        .note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(n) if !ending.contains(n) => format!(" {n}"),
        _ => String::new(),
    };
    if spec.done && !entry.done {
        let name = mark_task_done_prefix(name);
        let plan = match (sets, spec.german_plan_word) {
            ("", _) => String::new(),
            (_, true) => format!(" (Plan: {sets})"),
            (_, false) => format!(" (plan: {sets})"),
        };
        return format!("{name} {}{plan}{note_part}{ending}", spec.set_spec);
    }
    let before = if sets.is_empty() { " " } else { "; " };
    let end = line.len() - ending.len();
    format!(
        "{}{before}{}{note_part}{ending}",
        &line[..end],
        spec.set_spec
    )
}

struct WorkoutTarget {
    end_idx: usize,
    base_indent: usize,
    matched: Option<(usize, ParsedExerciseEntry)>,
}

fn find_workout_target(
    content: &str,
    lines: &[RawLine<'_>],
    path: &str,
    unit: GymUnit,
    ex_key: &str,
) -> Result<Option<WorkoutTarget>, SetEditError> {
    let read = |idx: usize| parse_exercise_line(lines[idx].text, idx, path, unit, unit, None);
    let matches_name =
        |entry: &ParsedExerciseEntry| fold_key_pure(&exercise_name(&entry.name)) == ex_key;
    let sets_before_tags = |idx: usize, entry: &ParsedExerciseEntry| {
        parse_sets_spec(split_sets(lines[idx].text, entry.linked).1, unit, unit) == entry.sets
    };

    let code = code_lines(content);
    let (mut with_exercise, mut heading, mut link) = (None, None, None);
    let mut guarded_hit = false;
    let mut end_idx = 0usize;

    while end_idx < lines.len() {
        let header_idx = end_idx;
        let header = lines[header_idx].text;
        if code.contains(&header_idx) {
            end_idx += 1;
            continue;
        }
        if is_cancelled_list_item(header) {
            end_idx = skip_indented_subtree(lines, &code, header_idx, leading_indent(header));
            continue;
        }
        end_idx += 1;
        if !is_workout_header_line(header) {
            continue;
        }
        let base_indent = leading_indent(header);
        let mut has_plan = false;
        let mut has_exercises = false;
        let mut matched = None;
        let mut workout_guarded = false;
        let mut narrow_cancelled_idx: Option<usize> = None;
        let mut child_fence: Option<(u8, usize)> = None;

        while let Some(child) = lines.get(end_idx).map(|line| line.text) {
            if let Some((fc, flen)) = child_fence {
                if is_child_fence_close(child, fc, flen) {
                    child_fence = None;
                }
                end_idx += 1;
                continue;
            }
            if child.trim().is_empty() || leading_indent(child) <= base_indent {
                break;
            }
            if code.contains(&end_idx) {
                child_fence = child_fence_open(child);
                end_idx += 1;
                continue;
            }
            let child_indent = leading_indent(child);
            if is_cancelled_list_item(child) {
                if child_indent < base_indent + 2 && narrow_cancelled_idx.is_none() {
                    narrow_cancelled_idx = Some(end_idx);
                }
                end_idx = skip_indented_subtree(lines, &code, end_idx, child_indent);
                continue;
            }
            has_plan |= child.trim().to_ascii_lowercase().starts_with("plan::");
            if let Some(entry) = read(end_idx) {
                has_exercises = true;
                if matches_name(&entry) {
                    if line_loses_explicit_weight(lines[end_idx].text) {
                        workout_guarded = true;
                    } else if sets_before_tags(end_idx, &entry) {
                        matched = Some((end_idx, entry));
                        workout_guarded = false;
                    }
                }
            }
            end_idx += 1;
        }

        if workout_guarded && matched.is_none() {
            guarded_hit = true;
        }

        let insert_idx = narrow_cancelled_idx.unwrap_or(end_idx);
        let own = (!has_exercises).then(|| read(header_idx)).flatten();
        let place = match own {
            Some(own) if is_single_line_exercise(&own) => {
                if matches_name(&own) {
                    if line_loses_explicit_weight(lines[header_idx].text) {
                        guarded_hit = true;
                        continue;
                    }
                    if sets_before_tags(header_idx, &own) {
                        matched = Some((header_idx, own));
                        guarded_hit = false;
                        &mut with_exercise
                    } else {
                        continue;
                    }
                } else {
                    continue;
                }
            }
            Some(own) if own.linked && own.sets.is_empty() && !has_plan => {
                if matches_name(&own) && sets_before_tags(header_idx, &own) {
                    matched = Some((header_idx, own));
                    guarded_hit = false;
                    &mut with_exercise
                } else {
                    &mut link
                }
            }
            _ if matched.is_some() => {
                guarded_hit = false;
                &mut with_exercise
            }
            _ => &mut heading,
        };
        *place = Some(WorkoutTarget {
            end_idx: insert_idx,
            base_indent,
            matched,
        });
    }

    if with_exercise.is_none() && guarded_hit {
        return Err(SetEditError::GuardedWeight);
    }
    Ok(with_exercise.or(heading).or(link))
}

/// Applies `spec` to an existing journal note text in place, preserving EOLs, BOM, trailing
/// whitespace, and untouched lines byte-for-byte. Returns `Ok(None)` when no workout block in
/// `existing` can accept the set (so the caller should append a new workout block).
pub fn apply_log_set_to_note(
    existing: &str,
    path: &str,
    spec: &LogSetEditSpec,
) -> Result<Option<(String, usize, String)>, SetEditError> {
    if spec.exercise.is_empty() {
        return Err(SetEditError::EmptyExercise);
    }
    let lines = split_lines_raw(existing);
    let ex_key = fold_key_pure(&spec.exercise);
    let Some(target) = find_workout_target(existing, &lines, path, spec.unit, &ex_key)? else {
        return Ok(None);
    };

    let mut out = existing.to_owned();
    let (set_line, formatted) = if let Some((ex_idx, entry)) = target.matched {
        let line = lines[ex_idx];
        let updated = with_set(line.text, &entry, spec);
        out.replace_range(line.start..line.start + line.text.len(), &updated);
        (ex_idx, updated)
    } else {
        let child_indent = " ".repeat(target.base_indent + 2);
        let new_line = spec.formatted_new_bullet(&child_indent);
        let eol = preferred_eol(&lines, target.end_idx.saturating_sub(1));
        match lines.get(target.end_idx) {
            Some(next) => {
                out.insert_str(next.start, &format!("{new_line}{eol}"));
            }
            None => {
                if out.ends_with('\n') {
                    out.push_str(&new_line);
                    out.push_str(eol);
                } else {
                    // `existing` did not end with a newline: keep it without a trailing newline!
                    out.push_str(eol);
                    out.push_str(&new_line);
                }
            }
        }
        (target.end_idx, new_line)
    };
    Ok(Some((out, set_line, formatted)))
}

/// Applies `spec` directly to a single raw line targeted via `blockRef`.
pub fn apply_log_set_to_line(
    raw_line: &str,
    spec: &LogSetEditSpec,
) -> Result<String, SetEditError> {
    if line_loses_explicit_weight(raw_line) {
        return Err(SetEditError::GuardedWeight);
    }
    let Some(entry) = parse_exercise_line(raw_line, 0, "", spec.unit, spec.unit, None) else {
        return Err(SetEditError::NotExerciseLine);
    };
    Ok(with_set(raw_line, &entry, spec))
}

#[cfg(test)]
mod tests {
    use brulion_plugin_sdk::json;

    use super::*;

    #[test]
    fn clean_exercise_names_strip_link_syntax_and_control_chars() {
        assert_eq!(
            exercise_name("[[Przysiad ze sztangą]]"),
            "Przysiad ze sztangą"
        );
        assert_eq!(exercise_name(" [[Przysiad|Siady]] "), "Przysiad");
        assert_eq!(
            exercise_name("[[Wyciskanie leżąc]] 80 kg 3×5"),
            "Wyciskanie leżąc"
        );
        assert_eq!(exercise_name("Żuraw [z gumą]"), "Żuraw z gumą");
        assert_eq!(exercise_name("Martwy\n  - [x] ciąg"), "Martwy - x ciąg");
        for empty in ["", "   ", "[[]]", "[[ |Siady]]", "|"] {
            assert_eq!(exercise_name(empty), "", "{empty:?}");
        }
    }

    #[test]
    fn flexible_f64_and_unit_parsing_handle_decimal_comma_and_reject_non_finite() {
        assert_eq!(parse_flexible_f64(&json!(82.5)), Some(82.5));
        assert_eq!(parse_flexible_f64(&json!("82,5")), Some(82.5));
        assert_eq!(parse_flexible_f64(&json!(" -12,25 ")), Some(-12.25));
        for bad in [
            json!("NaN"),
            json!("Infinity"),
            json!("-inf"),
            json!("1,2,3"),
            json!("80 kg"),
            json!(""),
            json!(true),
            json!(null),
        ] {
            assert_eq!(parse_flexible_f64(&bad), None, "{bad}");
        }
        assert_eq!(parse_unit_str("kg"), Some(GymUnit::Kg));
        assert_eq!(parse_unit_str("LB"), Some(GymUnit::Lb));
        assert_eq!(parse_unit_str("lbs"), Some(GymUnit::Lb));
        assert_eq!(parse_unit_str("stones"), None);
    }

    #[test]
    fn format_set_fragment_handles_comma_lb_bodyweight_timed_distance_and_rpe() {
        assert_eq!(
            format_set_fragment(
                Some(61.25),
                Some(5),
                None,
                Some(8.5),
                false,
                None,
                None,
                GymUnit::Kg,
                true,
                true,
            ),
            "61,25 kg × 5 @8,5"
        );
        assert_eq!(
            format_set_fragment(
                Some(-20.0),
                Some(6),
                Some(3),
                None,
                true,
                None,
                None,
                GymUnit::Lb,
                false,
                false,
            ),
            "BW-20 lb 3×6"
        );
        assert_eq!(
            format_set_fragment(
                None,
                None,
                Some(3),
                None,
                false,
                None,
                Some((0.4, None)),
                GymUnit::Kg,
                true,
                true,
            ),
            "3×400 m"
        );
        assert_eq!(
            format_set_fragment(
                None,
                None,
                None,
                None,
                false,
                Some((1650, None)),
                Some((5.25, None)),
                GymUnit::Kg,
                true,
                true,
            ),
            "5,25 km 27:30"
        );
    }

    #[test]
    fn log_set_splices_preserve_crlf_bom_no_trailing_newline_and_guard_weights() {
        let crlf = "\u{feff}- Trening #trening\r\n  ćwiczenie:: główne\r\n  - [ ] [[Przysiad]] 60 kg 5×5\r\n- Zażółć gęślą jaźń";
        let spec1 = LogSetEditSpec {
            exercise: "Przysiad".into(),
            set_spec: "70 kg × 5".into(),
            note: None,
            done: true,
            task_keyword: false,
            unit: GymUnit::Kg,
            german_plan_word: false,
        };
        let (after1, line1, _) = apply_log_set_to_note(crlf, "journals/2026-12-17.md", &spec1)
            .expect("edit ok")
            .expect("matched");
        assert_eq!(line1, 2);
        assert_eq!(
            after1,
            "\u{feff}- Trening #trening\r\n  ćwiczenie:: główne\r\n  - [x] [[Przysiad]] 70 kg × 5 (plan: 60 kg 5×5)\r\n- Zażółć gęślą jaźń"
        );

        // Appending a brand-new exercise to a note WITHOUT trailing newline keeps it without trailing newline!
        let eof_no_nl = "- Zażółć\r\n- Trening #trening\r\n  - [x] [[Przysiad]] 70 kg × 5";
        let spec_new = LogSetEditSpec {
            exercise: "Wiosłowanie ąćęłńóśźż".into(),
            set_spec: "60 kg × 8".into(),
            note: None,
            done: true,
            task_keyword: false,
            unit: GymUnit::Kg,
            german_plan_word: false,
        };
        let (after_eof, _, _) =
            apply_log_set_to_note(eof_no_nl, "journals/2026-12-17.md", &spec_new)
                .expect("eof ok")
                .expect("eof matched");
        assert_eq!(
            after_eof,
            "- Zażółć\r\n- Trening #trening\r\n  - [x] [[Przysiad]] 70 kg × 5\r\n  - [x] [[Wiosłowanie ąćęłńóśźż]] 60 kg × 8"
        );

        // Appending a brand-new exercise to a note WITH trailing CRLF keeps trailing CRLF!
        let eof_with_nl = "- Trening #trening\r\n  - [x] [[Przysiad]] 70 kg × 5\r\n";
        let (after_with_nl, _, _) =
            apply_log_set_to_note(eof_with_nl, "journals/2026-12-17.md", &spec_new)
                .expect("eof nl ok")
                .expect("eof nl matched");
        assert_eq!(
            after_with_nl,
            "- Trening #trening\r\n  - [x] [[Przysiad]] 70 kg × 5\r\n  - [x] [[Wiosłowanie ąćęłńóśźż]] 60 kg × 8\r\n"
        );

        let guarded = "- Trening #trening\n  - [x] [[Przysiad]] 10,8,6 60kg\n";
        assert_eq!(
            apply_log_set_to_note(guarded, "journals/2026-12-17.md", &spec1),
            Err(SetEditError::GuardedWeight)
        );
        assert_eq!(
            apply_log_set_to_line("  - [x] [[Przysiad]] 10,8,6 60kg", &spec1),
            Err(SetEditError::GuardedWeight)
        );
    }

    #[test]
    fn parse_note_workouts_ignores_fences_cancelled_subtrees_and_empty_numeric_headings() {
        let note = concat!(
            "- Dzień 1 #trening\n",
            "- Siłownia #trening\n",
            "  przerwa:: 3 min 30 s\n",
            "  - [x] [[Przysiad ze sztangą]] 100 kg 5×5\n",
            "  - [-] Trening B #trening\n",
            "    - [x] [[Martwy ciąg]] 180 kg 1×5\n",
            "```md\n",
            "- W kodzie #trening\n",
            "  - [x] [[Wyciskanie leżąc]] 200 kg 5×5\n",
            "```\n",
        );
        let workouts = parse_note_workouts(
            note,
            "journals/2026-12-17.md",
            "2026-12-17",
            GymUnit::Kg,
            GymUnit::Kg,
            None,
        );
        assert_eq!(workouts.len(), 2);
        assert_eq!(workouts[0].exercises.len(), 0);
        assert_eq!(workouts[1].explicit_rest_seconds, Some(210));
        assert_eq!(workouts[1].exercises.len(), 1);
        assert_eq!(workouts[1].exercises[0].name, "Przysiad ze sztangą");
        assert_eq!(workouts[1].exercises[0].volume, 2500.0);
    }

    #[test]
    fn rest_seconds_weigh_ins_and_plan_progression_cover_polish_german_and_units() {
        // Rest duration forms
        assert_eq!(parse_rest_seconds_u32("90"), Some(90));
        assert_eq!(parse_rest_seconds_u32("3 min 30 s"), Some(210));
        assert_eq!(parse_rest_seconds_u32("2,5 min"), Some(150));
        assert_eq!(parse_rest_seconds_u32("1:30"), Some(90));
        assert_eq!(parse_rest_seconds_u32("1 h 30 min"), Some(5400));
        assert_eq!(parse_rest_seconds_u32("0 s"), None);
        assert_eq!(parse_rest_seconds_u32("1:2"), None);

        // Weigh-in parsing (last weigh-in of day wins, fenced ignored, 0 kg and % alone ignored)
        let day_note = concat!(
            "- 81,5 kg 19 % rano #waga\n",
            "- 18 % #waga\n",
            "- 0 kg #waga\n",
            "- 181 lb 18,5% wieczorem #weight\n",
            "```\n",
            "- 120 kg #waga\n",
            "```\n",
        );
        let (kg, bf, note) = parse_note_weigh_in(day_note, GymUnit::Kg).expect("weigh-in");
        assert!((kg - 181.0 * KG_PER_LB).abs() < 0.01);
        assert_eq!(bf, Some(18.5));
        assert_eq!(note, "wieczorem");

        // Plan auto-progression across units + hold sets + zero step
        let history = parse_note_workouts(
            "- Trening #trening\n  - [x] [[Przysiad]] 225 lb 3×5\n  - [x] [[Martwy ciąg]] 100 kg 3×5; 30 s\n",
            "journals/2026-11-09.md",
            "2026-11-09",
            GymUnit::Kg,
            GymUnit::Kg,
            None,
        );
        let last_perf = build_last_perf_map(&history, GymUnit::Kg, GymUnit::Kg);
        let plan_md = concat!(
            "tags:: plan-treningowy\n\n",
            "- [[Przysiad]] 3×5\n  progresja:: +5 lb\n",
            "- [[Martwy ciąg]] 3×5; 30 s\n  progresja:: +2,5 kg\n",
        );
        let plan_exs = parse_plan_page_exercises(
            plan_md,
            "Plan.md",
            GymUnit::Kg,
            GymUnit::Kg,
            true,
            true,
            &last_perf,
        );
        assert_eq!(plan_exs.len(), 2);
        assert_eq!(plan_exs[0].1, "  - [ ] [[Przysiad]] 230 lb 3×5");
        assert_eq!(plan_exs[1].1, "  - [ ] [[Martwy ciąg]] 102,5 kg 3×5; 30 s");
    }

    #[test]
    fn multi_workout_routing_and_german_plan_comment() {
        let multi = concat!(
            "- [[Bieg]] 5 km 27:30 #trening\n",
            "- Trening A #trening\n",
            "  - [ ] [[Kniebeuge]] 80 kg 3×5\n",
        );
        let spec_de = LogSetEditSpec {
            exercise: "Kniebeuge".into(),
            set_spec: "82,5 kg × 5".into(),
            note: None,
            done: true,
            task_keyword: false,
            unit: GymUnit::Kg,
            german_plan_word: true,
        };
        let (after, idx, line) = apply_log_set_to_note(multi, "journals/2026-12-17.md", &spec_de)
            .expect("ok")
            .expect("matched");
        assert_eq!(idx, 2);
        assert_eq!(line, "  - [x] [[Kniebeuge]] 82,5 kg × 5 (Plan: 80 kg 3×5)");
        assert!(after.starts_with("- [[Bieg]] 5 km 27:30 #trening\n"));
    }
}
