//! `QJsonDocument::toJson()`: Qt 6.12's `QJsonPrivate::Writer` and its number format.

use crate::value::{JsonString, Value};

/// `QJsonDocument::JsonFormat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum JsonFormat {
    /// Four spaces a level, `"key": value`, a newline after the document.
    #[default]
    Indented,
    /// No white space at all.
    Compact,
}

/// The text of a document (`QJsonDocument::toJson()`): `value` is its object or array; any
/// other value is written as Qt writes a value (without the document's final newline).
pub fn to_json(value: &Value, format: JsonFormat) -> String {
    let compact = format == JsonFormat::Compact;
    let mut out = String::new();
    write_value(value, &mut out, 0, compact);
    if !compact && (value.is_object() || value.is_array()) {
        out.push('\n');
    }
    out
}

fn indent(out: &mut String, level: usize) {
    out.extend(std::iter::repeat_n(' ', 4 * level));
}

/// A container being written: its members still to come, its own level, whether one was written.
enum Open<'a> {
    Array(std::slice::Iter<'a, Value>, usize, bool),
    Object(std::slice::Iter<'a, (JsonString, Value)>, usize, bool),
}

/// Qt's `objectContentToJson()` / `arrayContentToJson()` walk, with its own stack of open
/// containers instead of the thread's (the deepest document Qt reads fits any thread's stack).
fn write_value(root: &Value, out: &mut String, level: usize, compact: bool) {
    let mut open: Vec<Open<'_>> = Vec::new();
    let mut next = Some((root, level));
    loop {
        if let Some((v, level)) = next.take() {
            match v {
                Value::Array(a) => {
                    out.push_str(if compact { "[" } else { "[\n" });
                    open.push(Open::Array(a.iter(), level, false));
                }
                Value::Object(o) => {
                    out.push_str(if compact { "{" } else { "{\n" });
                    open.push(Open::Object(o.entries().iter(), level, false));
                }
                scalar => write_scalar(scalar, out),
            }
        }
        let Some(container) = open.last_mut() else {
            return;
        };
        let (member, level, started) = match container {
            Open::Array(items, level, started) => {
                (items.next().map(|v| (None, v)), *level, started)
            }
            Open::Object(members, level, started) => {
                (members.next().map(|(k, v)| (Some(k), v)), *level, started)
            }
        };
        let inner = level + usize::from(!compact);
        match member {
            Some((key, v)) => {
                if *started {
                    out.push_str(if compact { "," } else { ",\n" });
                }
                *started = true;
                indent(out, inner);
                if let Some(key) = key {
                    out.push('"');
                    escape_into(key, out);
                    out.push_str(if compact { "\":" } else { "\": " });
                }
                next = Some((v, inner));
            }
            None => {
                if *started && !compact {
                    out.push('\n');
                }
                indent(out, level);
                out.push(match open.pop() {
                    Some(Open::Object(..)) => '}',
                    _ => ']',
                });
            }
        }
    }
}

fn write_scalar(v: &Value, out: &mut String) {
    match v {
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Integer(i) => out.push_str(&i.to_string()),
        Value::Double(d) => {
            if d.is_finite() {
                out.push_str(&format_double(*d));
            } else {
                out.push_str("null"); // +INF || -INF || NaN (see RFC4627#section2.4)
            }
        }
        Value::String(s) => {
            out.push('"');
            escape_into(s, out);
            out.push('"');
        }
        Value::Null | Value::Undefined | Value::Array(_) | Value::Object(_) => out.push_str("null"),
    }
}

fn escape_char(c: char, out: &mut String) {
    match c {
        '"' => out.push_str("\\\""),
        '\\' => out.push_str("\\\\"),
        '\u{8}' => out.push_str("\\b"),
        '\u{c}' => out.push_str("\\f"),
        '\n' => out.push_str("\\n"),
        '\r' => out.push_str("\\r"),
        '\t' => out.push_str("\\t"),
        c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
        c => out.push(c),
    }
}

/// Qt's `escapedString()`: a lone surrogate as `\udXXX` (lowercase), the rest as UTF-8.
fn escape_into(s: &JsonString, out: &mut String) {
    match s.lone_surrogates() {
        None => s.as_str().chars().for_each(|c| escape_char(c, out)),
        Some(units) => {
            for unit in char::decode_utf16(units.iter().copied()) {
                match unit {
                    Ok(c) => escape_char(c, out),
                    Err(lone) => out.push_str(&format!("\\u{:04x}", lone.unpaired_surrogate())),
                }
            }
        }
    }
}

/// A finite double as `QByteArray::number(d, 'g', QLocale::FloatingPointShortest)` writes it:
/// the shortest digits that read back the same, in decimal or exponent form, whichever Qt's
/// `resolveFormat()` finds shorter (`0.0025`, `1e-05`, `1e+20`, `12345678901234567000`); never
/// "-0".
pub fn format_double(d: f64) -> String {
    if !d.is_finite() {
        return if d.is_nan() {
            "nan".to_owned()
        } else if d < 0.0 {
            "-inf".to_owned()
        } else {
            "inf".to_owned()
        };
    }
    if d == 0.0 {
        return "0".to_owned();
    }
    // The shortest round-trip digits and the decimal point's place (Rust's shortest form is the
    // same digit string as double-conversion's SHORTEST mode).
    let scientific = format!("{:e}", d.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let decpt = exponent.parse::<i32>().unwrap_or(0) + 1;
    let length = digits.len() as i32;

    // resolveFormat() for FloatingPointShortest.
    let mut bias = 2 + 2;
    if length <= decpt && length > 1 {
        bias += 1;
    } else if length == 1 && decpt <= 0 {
        bias -= 1;
    }
    let use_decimal = if decpt <= 0 {
        1 - decpt <= bias
    } else if decpt <= length {
        true
    } else {
        decpt <= length + bias
    };

    let mut out = String::new();
    if d < 0.0 {
        out.push('-');
    }
    if use_decimal {
        if decpt < 0 {
            out.push_str("0.0");
            out.extend(std::iter::repeat_n('0', (-decpt - 1) as usize));
            out.push_str(&digits);
        } else if decpt as usize >= digits.len() {
            out.push_str(&digits);
            out.extend(std::iter::repeat_n('0', decpt as usize - digits.len()));
        } else if decpt > 0 {
            out.push_str(&digits[..decpt as usize]);
            out.push('.');
            out.push_str(&digits[decpt as usize..]);
        } else {
            out.push_str("0.");
            out.push_str(&digits);
        }
    } else {
        out.push_str(&digits[..1]);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let exponent = decpt - 1;
        out.push('e');
        out.push(if exponent < 0 { '-' } else { '+' });
        out.push_str(&format!("{:02}", exponent.abs()));
    }
    out
}
