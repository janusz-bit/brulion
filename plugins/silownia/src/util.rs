//! Shared utilities: number formatting, locale folding, civil ISO date math, and JSON helpers.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

use brulion_plugin_sdk::prelude::*;

pub const KG_PER_LB: f64 = 0.453_592_37;

/// Fast non-cryptographic FNV-1a hasher to avoid SipHash overhead in fuel-metered WASM.
#[derive(Default)]
pub struct FnvHasher(u64);

impl Hasher for FnvHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.0 == 0 {
            0xcbf2_9ce4_8422_2325
        } else {
            self.0
        };
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        self.0 = h;
    }
}

pub type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FnvHasher>>;
pub type FastSet<T> = HashSet<T, BuildHasherDefault<FnvHasher>>;

pub fn decimal_comma(lang: &str) -> bool {
    let head = lang.trim().split(['-', '_', '.', '@']).next().unwrap_or("");
    head.eq_ignore_ascii_case("pl") || head.eq_ignore_ascii_case("de")
}

/// Rounds `x` to `decimals` decimal places using Luau's `math.floor(x * 10^d + 0.5) / 10^d`.
pub fn round_decimals(x: f64, decimals: i32) -> f64 {
    let f = 10_f64.powi(decimals);
    (x * f + 0.5).floor() / f
}

/// Formats `value` identically to host `brulion.formatNumber(value, decimals)`, avoiding host IPC
/// except on exact half-way decimal ties where Qt's half-away-from-zero differs from Rust's
/// half-to-even.
pub fn format_number(value: f64, decimals: Option<i64>, comma: bool) -> String {
    if !value.is_finite() {
        return if value.is_nan() {
            "—".into()
        } else if value > 0.0 {
            "∞".into()
        } else {
            "−∞".into()
        };
    }
    let d = decimals.unwrap_or(2).clamp(0, 10) as usize;
    let v = if value == 0.0 { 0.0 } else { value };
    if v.fract() == 0.0 && v.abs() < 1e15 {
        return (v as i64).to_string();
    }
    if v.abs() < 1e15 {
        // Exact dyadic tie at decimal place `d` iff `v * 2^(d+1)` is an odd integer.
        let scale_pow2 = (1u64 << (d + 1)) as f64;
        let scaled = v.abs() * scale_pow2;
        let is_tie = scaled < 1e15 && scaled.fract() == 0.0 && ((scaled as i64) & 1) == 1;
        let mut s = if is_tie {
            let p = 10_f64.powi(d as i32);
            let rounded = (v.abs() * p + 0.5).floor() / p;
            let signed = if v < 0.0 { -rounded } else { rounded };
            format!("{signed:.d$}")
        } else {
            format!("{v:.d$}")
        };
        if s.contains('.') {
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
        }
        if s == "-0" {
            s = "0".into();
        }
        if comma {
            s = s.replace('.', ",");
        }
        return s;
    }
    brulion::format_number(v, Some(d as i64)).unwrap_or_else(|_| "—".into())
}

pub fn shown(kg: f64, unit: &str) -> f64 {
    if unit == "lb" { kg / KG_PER_LB } else { kg }
}

pub fn format_mass(kg: f64, decimals: Option<i64>, unit: &str, comma: bool) -> String {
    let d = decimals.unwrap_or(1);
    format!("{} {unit}", format_number(shown(kg, unit), Some(d), comma))
}

pub fn signed_mass(kg: f64, unit: &str, comma: bool) -> String {
    let value = shown(kg, unit);
    let text = format_number(value.abs(), Some(1), comma);
    if text == "0" {
        return format!("±0 {unit}");
    }
    let sign = if value > 0.0 { "+" } else { "−" };
    format!("{sign}{text} {unit}")
}

/// Case- and diacritic-insensitive simplified folding matching host `brulion.fold`.
/// Uses a fast zero-IPC path for ASCII + Polish diacritics and falls back to `brulion::fold`
/// for any other Unicode characters.
pub fn fold_text(s: &str) -> Result<String, String> {
    if s.is_ascii() {
        let mut out = String::with_capacity(s.len());
        let mut pending_space = false;
        for &b in s.as_bytes() {
            if is_ascii_ws(b) {
                if !out.is_empty() {
                    pending_space = true;
                }
                continue;
            }
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(b.to_ascii_lowercase() as char);
        }
        return Ok(out);
    }
    let mut out = String::with_capacity(s.len());
    let mut pending_space = false;
    for ch in s.chars() {
        let mapped = if ch.is_ascii() {
            if is_ascii_ws(ch as u8) {
                if !out.is_empty() {
                    pending_space = true;
                }
                continue;
            }
            ch.to_ascii_lowercase()
        } else {
            match ch {
                'ą' | 'Ą' => 'a',
                'ć' | 'Ć' => 'c',
                'ę' | 'Ę' => 'e',
                'ł' | 'Ł' => 'l',
                'ń' | 'Ń' => 'n',
                'ó' | 'Ó' => 'o',
                'ś' | 'Ś' => 's',
                'ź' | 'Ź' | 'ż' | 'Ż' => 'z',
                _ => return brulion::fold(s),
            }
        };
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(mapped);
    }
    Ok(out)
}

pub fn lower_text(s: &str) -> Result<String, String> {
    if s.is_ascii() {
        return Ok(s.to_ascii_lowercase());
    }
    brulion::lower(s)
}

#[inline]
pub fn is_ascii_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

pub fn trim_ascii(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut start = 0;
    let mut end = bytes.len();
    while start < end && is_ascii_ws(bytes[start]) {
        start += 1;
    }
    while end > start && is_ascii_ws(bytes[end - 1]) {
        end -= 1;
    }
    &s[start..end]
}

pub fn val_to_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

pub fn val_to_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

pub fn ctx_arg(params: &Value, index: usize) -> &str {
    params
        .get("args")
        .and_then(Value::as_array)
        .and_then(|arr| arr.get(index))
        .and_then(Value::as_str)
        .unwrap_or("")
}

// ---- ISO Date Arithmetic (proleptic Gregorian, Howard Hinnant's algorithm) --------------------

pub fn parse_iso_date(s: &str) -> Option<(i32, u32, u32)> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y: i32 = s[0..4].parse().ok()?;
    let m: u32 = s[5..7].parse().ok()?;
    let d: u32 = s[8..10].parse().ok()?;
    if !(1..=12).contains(&m) || d == 0 || d > days_in_month(y, m) {
        return None;
    }
    Some((y, m, d))
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = i64::from(m) + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);
    (year as i32, m as u32, d as u32)
}

pub fn days_between_iso(a: &str, b: &str) -> Result<i64, String> {
    if let (Some((y1, m1, d1)), Some((y2, m2, d2))) = (parse_iso_date(a), parse_iso_date(b)) {
        return Ok(days_from_civil(y2, m2, d2) - days_from_civil(y1, m1, d1));
    }
    brulion::days_between(a, b)
}

pub fn add_days_iso(date: &str, n: i64) -> Result<String, String> {
    if let Some((y, m, d)) = parse_iso_date(date) {
        let (ny, nm, nd) = civil_from_days(days_from_civil(y, m, d) + n);
        if (1..=9999).contains(&ny) {
            return Ok(format!("{ny:04}-{nm:02}-{nd:02}"));
        }
    }
    brulion::add_days(date, n)
}

/// ISO weekday: 1 = Monday .. 7 = Sunday.
pub fn weekday_iso(date: &str) -> Result<i64, String> {
    if let Some((y, m, d)) = parse_iso_date(date) {
        let days = days_from_civil(y, m, d);
        return Ok((days + 3).rem_euclid(7) + 1);
    }
    brulion::weekday(date)
}

/// First day of the week containing `date`, given `week_start` (1..=7).
pub fn week_of_iso(date: &str, week_start: i64) -> Result<String, String> {
    let wd = weekday_iso(date)?;
    let delta = (wd - week_start + 7) % 7;
    add_days_iso(date, -delta)
}

/// `"17.11"` (Polish), `"17.11."` (German), `"Nov 17"` (English).
pub fn short_date(date: &str, ui_lang: &str, month_cache: &mut [Option<String>; 12]) -> String {
    let day: u32 = date.get(8..10).and_then(|s| s.parse().ok()).unwrap_or(0);
    let mm_str = date.get(5..7).unwrap_or("01");
    if ui_lang == "pl" {
        return format!("{day}.{mm_str}");
    }
    if ui_lang == "de" {
        return format!("{day}.{mm_str}.");
    }
    let m: usize = mm_str.parse().unwrap_or(1).clamp(1, 12);
    let name = month_cache[m - 1].get_or_insert_with(|| {
        brulion::month_name(m as i64, Some("short")).unwrap_or_else(|_| mm_str.to_string())
    });
    format!("{name} {day}")
}

/// Strips inline `#tags` from a heading line (preserving internal words).
pub fn strip_inline_tags(text: &str) -> String {
    let padded = format!(" {text}");
    let bytes = padded.as_bytes();
    let mut out = String::with_capacity(padded.len());
    let mut i = 0;
    while i < bytes.len() {
        if is_ascii_ws(bytes[i]) && i + 1 < bytes.len() && bytes[i + 1] == b'#' {
            let mut j = i + 2;
            while j < bytes.len() && !is_ascii_ws(bytes[j]) && bytes[j] != b'#' {
                j += 1;
            }
            if j > i + 2 {
                i = j;
                continue;
            }
        }
        let ch = padded[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    trim_ascii(&out).to_string()
}
