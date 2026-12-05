//! Column summaries (summary.cpp, view.h's `summarize`): sums, averages, dates, counts over cell
//! values.

use std::collections::HashSet;

use brulion_dataview::Translate;
use brulion_dataview::value::{civil_of, instant_of};
use brulion_markdown::Value;
use brulion_markdown::pageprops::parse_number_input;
use jiff::civil::{DateTime, Time};
use jiff::tz::TimeZone;

use crate::messages;

/// `QVariant`'s emptiness for cells: null, a blank string, an empty list.
pub(crate) fn is_empty_value(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::StringList(l) => l.is_empty(),
        Value::List(l) => l.is_empty(),
        _ => false,
    }
}

/// `QVariant::toDouble()` of a number variant.
pub(crate) fn number_value(v: &Value) -> Option<f64> {
    match v {
        Value::Double(d) => Some(*d),
        Value::Int(n) => Some(*n as f64),
        _ => None,
    }
}

fn number_of(v: &Value) -> Option<f64> {
    match v {
        Value::Double(_) | Value::Int(_) => number_value(v).filter(|n| n.is_finite()),
        Value::String(s) => parse_number_input(s).and_then(|n| number_value(&n)),
        _ => None,
    }
}

/// A date as a local `QDateTime` would hold it: a wall-clock time in a gap moves forward, one in
/// an overlap is the earlier. (instant, wall-clock time).
fn local(dt: DateTime, tz: &TimeZone) -> (i64, DateTime) {
    let ms = instant_of(dt, tz);
    (ms, civil_of(ms, tz).unwrap_or(dt))
}

fn date_of(v: &Value, tz: &TimeZone) -> Option<(i64, DateTime)> {
    match v {
        Value::Date(d) => return Some(local(d.to_datetime(Time::midnight()), tz)),
        Value::DateTime(dt) => return Some(local(*dt, tz)),
        Value::String(_) => {}
        _ => return None,
    }
    let s = v.as_str()?.trim();
    let units: Vec<u16> = s.encode_utf16().collect();
    if units.len() < 10 || units[4] != u16::from(b'-') || units[7] != u16::from(b'-') {
        return None;
    }
    let (y, m, d) = brulion_qt::date_from_iso(brulion_qt::left(s, 10))?;
    let date = jiff::civil::Date::new(y as i16, m as i8, d as i8).ok()?;
    if units.len() == 10 {
        return Some(local(date.to_datetime(Time::midnight()), tz));
    }
    let n = 5.min(units.len() - 11);
    let part = String::from_utf16_lossy(&units[11..11 + n]);
    let time = brulion_qt::time_from_hh_mm(&part)
        .and_then(|(h, m)| Time::new(h as i8, m as i8, 0, 0).ok())
        .unwrap_or(Time::midnight());
    Some(local(date.to_datetime(time), tz))
}

fn bool_of(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::String(s) => match brulion_util::unicode::to_lower(s.trim()).as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// A number for a summary: whole numbers as they are, others with at most two decimals.
pub(crate) fn format_number(n: f64) -> String {
    if (n - n.round()).abs() < 1e-9 && n.abs() < 1e15 {
        return (n.round() as i64).to_string();
    }
    let mut s = brulion_qt::number_f(n, 2);
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

fn format_date(d: DateTime) -> String {
    let day = brulion_dates::iso_date(d.date());
    if d.time() == Time::midnight() {
        day
    } else {
        format!("{day} {:02}:{:02}", d.hour(), d.minute())
    }
}

/// The text a value is counted by for `unique`.
fn unique_key(v: &Value) -> String {
    if let Value::StringList(l) = v {
        return brulion_text::fold_key(&l.join("\u{1f}"));
    }
    if let Some(n) = number_of(v)
        && !matches!(v, Value::String(_))
    {
        return format!("n:{}", brulion_qt::number_g(n, 15));
    }
    brulion_text::fold_key(v.to_qstring().trim())
}

/// The summary of `values` (cell values) for `function` (sum, average, median, min, max, range,
/// stddev, count, empty, filled, unique, checked, unchecked, earliest, latest): its text ("1234.5",
/// "2026-10-15", "3"), "" when nothing can be said (a sum of no numbers). Dates are read as local
/// wall-clock times in `tz`.
pub fn summarize(function: &str, values: &[Value], tr: &dyn Translate, tz: &TimeZone) -> String {
    let empty = values.iter().filter(|v| is_empty_value(v)).count();
    match function {
        "count" => return values.len().to_string(),
        "empty" => return empty.to_string(),
        "filled" => return (values.len() - empty).to_string(),
        "unique" => {
            let seen: HashSet<String> = values
                .iter()
                .filter(|v| !is_empty_value(v))
                .map(unique_key)
                .collect();
            return seen.len().to_string();
        }
        "checked" | "unchecked" => {
            let want = function == "checked";
            return values
                .iter()
                .filter(|v| bool_of(v) == Some(want))
                .count()
                .to_string();
        }
        _ => {}
    }
    let mut numbers: Vec<f64> = Vec::new();
    let mut dates: Vec<(i64, DateTime)> = Vec::new();
    for v in values {
        if let Some(d) = date_of(v, tz) {
            dates.push(d);
        } else if let Some(n) = number_of(v) {
            numbers.push(n);
        }
    }
    let date_function = function == "earliest" || function == "latest";
    if date_function
        || (numbers.is_empty() && !dates.is_empty() && matches!(function, "min" | "max" | "range"))
    {
        if dates.is_empty() {
            return String::new();
        }
        // std::ranges::minmax: the first smallest, the last largest.
        let mut lo = dates[0];
        let mut hi = dates[0];
        for d in &dates[1..] {
            if d.0 < lo.0 {
                lo = *d;
            }
            if d.0 >= hi.0 {
                hi = *d;
            }
        }
        return match function {
            "earliest" | "min" => format_date(lo.1),
            "latest" | "max" => format_date(hi.1),
            _ => {
                let n =
                    hi.1.date()
                        .since(lo.1.date())
                        .map_or(0, |s| i64::from(s.get_days()));
                messages::days(tr, n)
            }
        };
    }
    if numbers.is_empty() {
        return String::new();
    }
    let mut sum = 0.0;
    for n in &numbers {
        sum += n;
    }
    let mean = sum / numbers.len() as f64;
    let mut lo = numbers[0];
    let mut hi = numbers[0];
    for &n in &numbers[1..] {
        if n < lo {
            lo = n;
        }
        if n >= hi {
            hi = n;
        }
    }
    match function {
        "sum" => format_number(sum),
        "average" => format_number(mean),
        "min" => format_number(lo),
        "max" => format_number(hi),
        "range" => format_number(hi - lo),
        "median" => {
            let mut sorted = numbers.clone();
            sorted.sort_by(f64::total_cmp);
            let mid = sorted.len() / 2;
            format_number(if sorted.len() % 2 == 1 {
                sorted[mid]
            } else {
                (sorted[mid - 1] + sorted[mid]) / 2.0
            })
        }
        "stddev" => {
            let mut sq = 0.0;
            for n in &numbers {
                sq += (n - mean) * (n - mean);
            }
            format_number((sq / numbers.len() as f64).sqrt())
        }
        _ => String::new(),
    }
}

/// The translated name of a summary function ("Sum", "Average", …).
pub fn summary_label(function: &str, tr: &dyn Translate) -> String {
    messages::summary_name(tr, function)
}
