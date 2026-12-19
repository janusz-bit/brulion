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

/// A finite number from a JSON number or numeric text. Text such as `"NaN"`, `"inf"` or `"1e999"`
/// parses to a non-finite `f64`, which slips through `clamp` (`NaN.clamp(a, b)` is NaN, and
/// `NaN as usize` is 0), so it counts as no number at all.
pub fn val_to_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|x| x.is_finite())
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
        let Some(ch) = padded[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    trim_ascii(&out).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_comma_follows_the_language_head() {
        for lang in ["pl", "PL", "pl-PL", "de_DE.UTF-8", " de@euro "] {
            assert!(decimal_comma(lang), "{lang}");
        }
        for lang in ["en", "en-PL", "", "plx", "fr"] {
            assert!(!decimal_comma(lang), "{lang}");
        }
    }

    #[test]
    fn round_decimals_rounds_half_up() {
        assert_eq!(round_decimals(1.25, 1), 1.3);
        assert_eq!(round_decimals(1.24, 1), 1.2);
        assert_eq!(round_decimals(-1.25, 1), -1.2);
        assert_eq!(round_decimals(2.5, 0), 3.0);
        assert_eq!(round_decimals(80.0, 2), 80.0);
    }

    #[test]
    fn format_number_trims_and_localises() {
        assert_eq!(format_number(80.0, None, false), "80");
        assert_eq!(format_number(72.5, None, true), "72,5");
        assert_eq!(format_number(72.5, None, false), "72.5");
        assert_eq!(format_number(1.0 / 3.0, None, false), "0.33");
        assert_eq!(format_number(1.0 / 3.0, Some(4), true), "0,3333");
        assert_eq!(format_number(2.999, Some(2), false), "3");
        assert_eq!(format_number(1.10, Some(2), false), "1.1");
        assert_eq!(format_number(-72.5, None, true), "-72,5");
        assert_eq!(format_number(1234.5, None, false), "1234.5");
        // Decimals are clamped to 0..=10.
        assert_eq!(format_number(1.6, Some(-3), false), "2");
        assert_eq!(
            format_number(0.123_456_789_06, Some(99), false),
            "0.1234567891"
        );
    }

    #[test]
    fn format_number_rounds_exact_ties_away_from_zero() {
        // 0.125 and 2.5 are exact binary ties: Rust alone would round them to even.
        assert_eq!(format_number(0.125, Some(2), false), "0.13");
        assert_eq!(format_number(-0.125, Some(2), false), "-0.13");
        assert_eq!(format_number(2.5, Some(0), false), "3");
        assert_eq!(format_number(0.375, Some(2), true), "0,38");
        assert_eq!(format_number(18.25, Some(1), true), "18,3");
        // 0.15 is no exact tie (0.1499…): plain formatting.
        assert_eq!(format_number(0.15, Some(1), false), "0.1");
    }

    #[test]
    fn format_number_never_shows_negative_zero_or_bare_non_finite() {
        assert_eq!(format_number(-0.0, None, false), "0");
        assert_eq!(format_number(-0.001, None, false), "0");
        assert_eq!(format_number(-0.004, Some(2), true), "0");
        assert_eq!(format_number(f64::NAN, None, false), "—");
        assert_eq!(format_number(f64::INFINITY, None, false), "∞");
        assert_eq!(format_number(f64::NEG_INFINITY, None, true), "−∞");
    }

    #[test]
    fn format_number_of_whole_numbers_near_the_fast_path_limit() {
        assert_eq!(
            format_number(999_999_999_999_999.0, None, false),
            "999999999999999"
        );
        assert_eq!(format_number(-5.0, None, false), "-5");
        // Past 1e15 the host formats: natively there is no host.
        assert_eq!(format_number(1e15, None, false), "—");
    }

    #[test]
    fn mass_conversions_and_signs() {
        assert_eq!(shown(100.0, "kg"), 100.0);
        assert!((shown(KG_PER_LB, "lb") - 1.0).abs() < 1e-12);
        assert!((shown(100.0, "lb") - 220.462_262_185).abs() < 1e-6);
        assert_eq!(format_mass(100.0, None, "lb", false), "220.5 lb");
        assert_eq!(format_mass(72.54, None, "kg", true), "72,5 kg");
        assert_eq!(format_mass(72.54, Some(2), "kg", true), "72,54 kg");
        assert_eq!(signed_mass(1.25, "kg", true), "+1,3 kg");
        assert_eq!(signed_mass(-0.5, "kg", false), "−0.5 kg");
        assert_eq!(signed_mass(-0.04, "kg", false), "±0 kg");
        assert_eq!(signed_mass(0.0, "lb", false), "±0 lb");
        assert_eq!(signed_mass(-KG_PER_LB, "lb", false), "−1 lb");
    }

    #[test]
    fn fold_text_handles_ascii_and_polish_without_the_host() {
        assert_eq!(
            fold_text("  Wyciskanie\t SZTANGI  ").unwrap(),
            "wyciskanie sztangi"
        );
        assert_eq!(
            fold_text("Wyciskanie sztangi leżąc — żółw").map_err(|_| ()),
            Err(()),
            "an em dash is outside the fast path"
        );
        assert_eq!(
            fold_text("ĄĆĘŁŃÓŚŹŻ ąćęłńóśźż").unwrap(),
            "acelnoszz acelnoszz"
        );
        assert_eq!(
            fold_text("Żółw  łapie\nźdźbło").unwrap(),
            "zolw lapie zdzblo"
        );
        assert_eq!(fold_text("").unwrap(), "");
        assert_eq!(fold_text("   ").unwrap(), "");
        assert!(fold_text("Übung").is_err());
    }

    #[test]
    fn lower_trim_and_whitespace() {
        assert_eq!(lower_text("ABC Def").unwrap(), "abc def");
        assert!(lower_text("ŻÓŁW").is_err());
        assert_eq!(trim_ascii(" \t\r\nżółw \x0b\x0c"), "żółw");
        assert_eq!(trim_ascii("   "), "");
        assert_eq!(trim_ascii(""), "");
        // Non-ASCII whitespace stays.
        assert_eq!(trim_ascii("\u{a0}a\u{a0}"), "\u{a0}a\u{a0}");
        assert!(is_ascii_ws(0x0b) && is_ascii_ws(0x0c) && !is_ascii_ws(0));
    }

    #[test]
    fn json_value_conversions() {
        assert_eq!(val_to_f64(&json!(72.5)), Some(72.5));
        assert_eq!(val_to_f64(&json!(12)), Some(12.0));
        assert_eq!(val_to_f64(&json!(" 72.5 ")), Some(72.5));
        assert_eq!(val_to_f64(&json!("72,5")), None);
        assert_eq!(val_to_f64(&json!("")), None);
        assert_eq!(val_to_f64(&json!(true)), None);
        assert_eq!(val_to_f64(&Value::Null), None);
        assert_eq!(val_to_str(&json!("ąę")), "ąę");
        assert_eq!(val_to_str(&json!(5)), "5");
        assert_eq!(val_to_str(&json!(false)), "false");
        assert_eq!(val_to_str(&json!([1])), "");
        let params = json!({ "args": ["Przysiad", 5] });
        assert_eq!(ctx_arg(&params, 0), "Przysiad");
        assert_eq!(ctx_arg(&params, 1), "");
        assert_eq!(ctx_arg(&params, 2), "");
        assert_eq!(ctx_arg(&json!({}), 0), "");
    }

    #[test]
    fn val_to_f64_refuses_non_finite_strings() {
        // Rust parses these spellings to NaN/±inf; `NaN.clamp(..)` stays NaN and casts to 0.
        for text in [
            "NaN",
            "nan",
            "inf",
            "-inf",
            "+infinity",
            "Infinity",
            "1e400",
            "-1e400",
        ] {
            assert_eq!(val_to_f64(&json!(text)), None, "{text}");
        }
        assert_eq!(val_to_f64(&json!("1e3")), Some(1000.0));
        assert_eq!(val_to_f64(&json!(-0.0)), Some(0.0));
    }

    #[test]
    fn iso_dates_are_validated() {
        assert_eq!(parse_iso_date("2028-02-29"), Some((2028, 2, 29)));
        assert_eq!(parse_iso_date("2000-02-29"), Some((2000, 2, 29)));
        assert_eq!(parse_iso_date("2027-02-29"), None);
        assert_eq!(parse_iso_date("1900-02-29"), None);
        assert_eq!(parse_iso_date("2026-04-31"), None);
        assert_eq!(parse_iso_date("2026-12-31"), Some((2026, 12, 31)));
        for bad in [
            "2026-13-01",
            "2026-00-10",
            "2026-01-00",
            "2026-1-01",
            "2026/01/01",
            "20260101xx",
            "",
            "2026-01-01 ",
            "ąą-01-01xx",
            "2026-0ą-1",
        ] {
            assert_eq!(parse_iso_date(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn day_arithmetic_across_months_years_and_leap_days() {
        assert_eq!(days_between_iso("2026-11-01", "2026-11-08").unwrap(), 7);
        assert_eq!(days_between_iso("2026-11-08", "2026-11-01").unwrap(), -7);
        assert_eq!(days_between_iso("2028-02-28", "2028-03-01").unwrap(), 2);
        assert_eq!(days_between_iso("2027-02-28", "2027-03-01").unwrap(), 1);
        assert_eq!(
            days_between_iso("1970-01-01", "2000-01-01").unwrap(),
            10_957
        );
        assert_eq!(add_days_iso("2028-02-28", 1).unwrap(), "2028-02-29");
        assert_eq!(add_days_iso("2028-02-29", 1).unwrap(), "2028-03-01");
        assert_eq!(add_days_iso("2026-12-31", 1).unwrap(), "2027-01-01");
        assert_eq!(add_days_iso("2026-01-01", -1).unwrap(), "2025-12-31");
        assert_eq!(add_days_iso("2028-03-01", -366).unwrap(), "2027-03-01");
        assert_eq!(add_days_iso("0001-01-01", 0).unwrap(), "0001-01-01");
        // Leaving years 1..=9999, or an invalid date, goes to the host (absent natively).
        assert!(add_days_iso("9999-12-31", 1).is_err());
        assert!(add_days_iso("2026-02-30", 1).is_err());
        assert!(days_between_iso("2026-02-30", "2026-03-01").is_err());
    }

    #[test]
    fn weekdays_and_week_starts() {
        assert_eq!(weekday_iso("2026-11-16").unwrap(), 1); // Monday
        assert_eq!(weekday_iso("2026-11-22").unwrap(), 7); // Sunday
        assert_eq!(weekday_iso("2028-02-29").unwrap(), 2); // Tuesday
        assert_eq!(weekday_iso("1970-01-01").unwrap(), 4); // Thursday
        assert_eq!(week_of_iso("2026-11-19", 1).unwrap(), "2026-11-16");
        assert_eq!(week_of_iso("2026-11-16", 1).unwrap(), "2026-11-16");
        assert_eq!(week_of_iso("2026-11-21", 7).unwrap(), "2026-11-15");
        assert_eq!(week_of_iso("2026-11-15", 7).unwrap(), "2026-11-15");
        assert_eq!(week_of_iso("2026-03-01", 1).unwrap(), "2026-02-23");
        assert!(weekday_iso("2026-02-30").is_err());
    }

    #[test]
    fn short_dates_per_language() {
        let mut cache: [Option<String>; 12] = Default::default();
        assert_eq!(short_date("2026-11-07", "pl", &mut cache), "7.11");
        assert_eq!(short_date("2026-11-07", "de", &mut cache), "7.11.");
        assert_eq!(short_date("2028-02-29", "pl", &mut cache), "29.02");
        // English needs the host's month names: natively the month number stands in and is cached.
        assert_eq!(short_date("2026-11-17", "en", &mut cache), "11 17");
        assert_eq!(cache[10].as_deref(), Some("11"));
        assert_eq!(short_date("2026-11-18", "en", &mut cache), "11 18");
        // Malformed dates neither panic nor index out of the cache.
        assert_eq!(short_date("", "pl", &mut cache), "0.01");
        assert_eq!(short_date("2026-1", "de", &mut cache), "0.01.");
        assert_eq!(
            short_date("2026-00-05", "en", &mut Default::default()),
            "00 5"
        );
        assert_eq!(
            short_date("2026-99-05", "en", &mut Default::default()),
            "99 5"
        );
        assert_eq!(short_date("2026-ąę", "en", &mut Default::default()), "ą 0");
    }

    #[test]
    fn inline_tags_are_stripped() {
        assert_eq!(strip_inline_tags("Trening B #trening #siła"), "Trening B");
        assert_eq!(strip_inline_tags("#trening Nogi"), "Nogi");
        assert_eq!(strip_inline_tags("C# i F#"), "C# i F#");
        assert_eq!(strip_inline_tags("Żółw # ąę"), "Żółw # ąę");
        assert_eq!(strip_inline_tags(""), "");
    }

    #[test]
    fn fnv_hasher_is_fnv1a() {
        let mut h = FnvHasher::default();
        h.write(b"");
        assert_eq!(h.finish(), 0xcbf2_9ce4_8422_2325);
        let mut h = FnvHasher::default();
        h.write(b"a");
        assert_eq!(h.finish(), 0xaf63_dc4c_8601_ec8c);
        let mut set: FastSet<String> = FastSet::default();
        assert!(set.insert("żółw".into()));
        assert!(!set.insert("żółw".into()));
    }
}
