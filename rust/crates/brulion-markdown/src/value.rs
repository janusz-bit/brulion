//! [`Value`] — the `QVariant`s the dialect deals in: YAML frontmatter values (`parseYaml`'s value
//! mapping) and property values (`QString` / `QStringList`), with `QVariant`'s conversions to
//! text pinned against Qt 6.12 (`tests/value.rs`).

use std::collections::BTreeMap;

use brulion_dates::{Date, iso_date};
use jiff::civil::DateTime;

/// A `QVariant` of the types the dialect uses.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Value {
    /// The invalid `QVariant()` (YAML `null`, `~`, an empty value).
    #[default]
    Null,
    Bool(bool),
    /// `qlonglong`.
    Int(i64),
    Double(f64),
    String(String),
    /// `QStringList` (property values with several names).
    StringList(Vec<String>),
    /// `QVariantList` (YAML sequences).
    List(Vec<Value>),
    /// `QVariantMap` (YAML mappings), ordered by key.
    Map(BTreeMap<String, Value>),
    /// `QDate` (only ever written, never read: dates in YAML stay strings).
    Date(Date),
    /// `QDateTime` in local wall-clock time.
    DateTime(DateTime),
}

impl Value {
    /// `QVariant::isValid()` negated.
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    /// A `QVariantList` or `QStringList`.
    pub fn is_list(&self) -> bool {
        matches!(self, Value::List(_) | Value::StringList(_))
    }

    /// A `QVariantMap`.
    pub fn is_map(&self) -> bool {
        matches!(self, Value::Map(_))
    }

    /// The string of a [`Value::String`], else `None`.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }

    /// `QVariant::toString()`: a string as it is, booleans "true" / "false", numbers as
    /// `QString::number` writes them ([`qt_number`]), a date "yyyy-MM-dd", a date-time
    /// "yyyy-MM-ddTHH:mm:ss.zzz", a string list of exactly one item that item; "" for anything
    /// else (null, other lists, maps).
    pub fn to_qstring(&self) -> String {
        match self {
            Value::Null | Value::List(_) | Value::Map(_) => String::new(),
            Value::Bool(b) => if *b { "true" } else { "false" }.into(),
            Value::Int(n) => n.to_string(),
            Value::Double(d) => qt_number(*d),
            Value::String(s) => s.clone(),
            Value::StringList(l) if l.len() == 1 => l[0].clone(),
            Value::StringList(_) => String::new(),
            Value::Date(d) => iso_date(*d),
            Value::DateTime(dt) => format!(
                "{}T{:02}:{:02}:{:02}.{:03}",
                iso_date(dt.date()),
                dt.hour(),
                dt.minute(),
                dt.second(),
                dt.subsec_nanosecond() / 1_000_000
            ),
        }
    }

    /// `QVariant::toStringList()`: a string list as it is, a list's items through
    /// [`Value::to_qstring`] (a nested list or map gives no list at all), a string as a list of
    /// itself; empty for anything else.
    pub fn to_string_list(&self) -> Vec<String> {
        match self {
            Value::StringList(l) => l.clone(),
            Value::List(items) => {
                if items.iter().any(|v| v.is_list() || v.is_map()) {
                    return Vec::new();
                }
                items.iter().map(Value::to_qstring).collect()
            }
            Value::String(s) => vec![s.clone()],
            _ => Vec::new(),
        }
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value::String(s.into())
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Value::String(s)
    }
}

impl From<Vec<String>> for Value {
    fn from(l: Vec<String>) -> Self {
        Value::StringList(l)
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Value::Bool(b)
    }
}

impl From<i64> for Value {
    fn from(n: i64) -> Self {
        Value::Int(n)
    }
}

impl From<f64> for Value {
    fn from(d: f64) -> Self {
        Value::Double(d)
    }
}

/// `QString::number(d)` / `QVariant(d).toString()` (format 'g', `QLocale::FloatingPointShortest`):
/// the shortest digits that read back as `d`, written in decimal unless the exponential form is
/// shorter ("100000" → "1e+05", "0.0001" stays, "1e-05"); the exponent has a sign and at least
/// two digits; "inf", "-inf", "nan".
pub fn qt_number(d: f64) -> String {
    if d.is_nan() {
        return "nan".into();
    }
    if d.is_infinite() {
        return if d < 0.0 { "-inf" } else { "inf" }.into();
    }
    if d == 0.0 {
        return if d.is_sign_negative() { "-0" } else { "0" }.into();
    }
    // Rust's `{:e}` gives the shortest round-trip digits: "1.2345e17", "-5e-7".
    let sci = format!("{:e}", d);
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let negative = mantissa.starts_with('-');
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let exp: i64 = exp.parse().unwrap_or(0);
    // Qt's decpt: the position of the decimal point relative to the digits.
    let decpt = exp + 1;
    let count = digits.len() as i64;
    let bias = 4; // "e+" and two exponent digits
    let decimal = if decpt <= 0 {
        1 - decpt <= bias
    } else if decpt <= count {
        true
    } else {
        decpt <= count + bias
    };
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if decimal {
        if decpt <= 0 {
            out.push_str("0.");
            for _ in 0..(-decpt) {
                out.push('0');
            }
            out.push_str(&digits);
        } else if decpt >= count {
            out.push_str(&digits);
            for _ in 0..(decpt - count) {
                out.push('0');
            }
        } else {
            out.push_str(&digits[..decpt as usize]);
            out.push('.');
            out.push_str(&digits[decpt as usize..]);
        }
    } else {
        out.push_str(&digits[..1]);
        if count > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if exp < 0 { '-' } else { '+' });
        out.push_str(&format!("{:02}", exp.abs()));
    }
    out
}
