//! The INI dialect's escapes and conversions, as Qt 6's `qsettings.cpp` has them: keys
//! (`iniEscapedKey` / `iniUnescapedKey`), values and lists (`iniEscapedString`,
//! `iniEscapedStringList`, `iniUnescapedStringList`) and the text of a variant
//! (`variantToString` / `stringToVariant`, `stringListToVariantList`).
//!
//! Keys and values are UTF-16 in Qt; here the text is a `String` (a lone surrogate read from a
//! `\xd800` escape becomes U+FFFD), the escapes work on UTF-16 code units as Qt's do.

use crate::stream;
use crate::value::Value;

const HEX: &[u8; 16] = b"0123456789ABCDEF";

// ---- Keys ---------------------------------------------------------------------------------------

/// `iniEscapedKey`: `/` becomes `\`; ASCII letters, digits, `_`, `-` and `.` stay; any other
/// UTF-16 unit is `%XX` (up to U+00FF) or `%UXXXX`, hexadecimal in capitals.
pub fn escaped_key(key: &str) -> String {
    let mut out = String::with_capacity(key.len() * 3 / 2);
    for unit in key.encode_utf16() {
        if unit == u16::from(b'/') {
            out.push('\\');
        } else if unit < 0x80
            && (u8::try_from(unit).is_ok_and(|b| b.is_ascii_alphanumeric())
                || unit == u16::from(b'_')
                || unit == u16::from(b'-')
                || unit == u16::from(b'.'))
        {
            out.push(char::from(u8::try_from(unit).unwrap_or(b'_')));
        } else if unit <= 0xFF {
            out.push('%');
            out.push(char::from(HEX[usize::from(unit >> 4)]));
            out.push(char::from(HEX[usize::from(unit & 15)]));
        } else {
            out.push_str("%U");
            for shift in [12u16, 8, 4, 0] {
                out.push(char::from(HEX[usize::from((unit >> shift) & 15)]));
            }
        }
    }
    out
}

/// `iniUnescapedKey`: `\` is `/`; `%XX` and `%UXXXX` are the unit; a `%` without that stays; every
/// other byte is the character of its value (Latin-1: keys are escaped, so they are ASCII).
pub fn unescaped_key(key: &[u8]) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(key.len());
    let mut i = 0;
    while i < key.len() {
        let ch = key[i];
        if ch == b'\\' {
            units.push(u16::from(b'/'));
            i += 1;
            continue;
        }
        if ch != b'%' || i == key.len() - 1 {
            units.push(u16::from(ch));
            i += 1;
            continue;
        }
        let mut digits = 2;
        let mut first = i + 1;
        if key[i + 1] == b'U' {
            first += 1;
            digits = 4;
        }
        if first + digits > key.len() {
            units.push(u16::from(b'%'));
            i += 1;
            continue;
        }
        match brulion_qt::bytes_to_u32(&key[first..first + digits], 16)
            .and_then(|v| u16::try_from(v).ok())
        {
            Some(unit) => {
                units.push(unit);
                i = first + digits;
            }
            None => {
                units.push(u16::from(b'%'));
                i += 1;
            }
        }
    }
    String::from_utf16_lossy(&units)
}

// ---- Values -------------------------------------------------------------------------------------

/// `iniEscapedString`: a value as it stands after the `=`; ASCII control characters (`< 0x20`)
/// as `\xhh` (hexadecimal in small letters, the hexadecimal digit after one escaped too), `\0`
/// `\a` `\b` `\f` `\n` `\r` `\t` `\v` `\"` `\\`; for `@ByteArray(`, `@Variant(` and `@DateTime(`
/// every UTF-16 unit `>= 0x7f` is also `\xhh` (Qt's `!useCodec` path); every other character as
/// UTF-8 (including `0x7f`); the whole in quotes when it holds `;`, `,` or `=`, or begins or ends
/// with a space.
pub fn escaped_string(text: &str, out: &mut String) {
    let start = out.len();
    let mut needs_quotes = false;
    let mut escape_next_if_hex = false;
    let force_ascii = text.starts_with("@ByteArray(")
        || text.starts_with("@Variant(")
        || text.starts_with("@DateTime(");
    if force_ascii {
        for unit in text.encode_utf16() {
            if matches!(unit, 0x3b | 0x2c | 0x3d) {
                needs_quotes = true;
            }
            if escape_next_if_hex && u8::try_from(unit).is_ok_and(|b| b.is_ascii_hexdigit()) {
                push_hex_escape(u32::from(unit), out);
                continue;
            }
            escape_next_if_hex = false;
            match unit {
                0 => {
                    out.push_str("\\0");
                    escape_next_if_hex = true;
                }
                7 => out.push_str("\\a"),
                8 => out.push_str("\\b"),
                12 => out.push_str("\\f"),
                10 => out.push_str("\\n"),
                13 => out.push_str("\\r"),
                9 => out.push_str("\\t"),
                11 => out.push_str("\\v"),
                0x22 => out.push_str("\\\""),
                0x5c => out.push_str("\\\\"),
                u if !(0x20..0x7f).contains(&u) => {
                    push_hex_escape(u32::from(u), out);
                    escape_next_if_hex = true;
                }
                u => out.push(char::from(u as u8)),
            }
        }
    } else {
        for ch in text.chars() {
            if matches!(ch, ';' | ',' | '=') {
                needs_quotes = true;
            }
            if escape_next_if_hex && ch.is_ascii_hexdigit() {
                push_hex_escape(u32::from(ch), out);
                continue;
            }
            escape_next_if_hex = false;
            match ch {
                '\0' => {
                    out.push_str("\\0");
                    escape_next_if_hex = true;
                }
                '\u{7}' => out.push_str("\\a"),
                '\u{8}' => out.push_str("\\b"),
                '\u{c}' => out.push_str("\\f"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                '\u{b}' => out.push_str("\\v"),
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                c if u32::from(c) < 0x20 => {
                    push_hex_escape(u32::from(c), out);
                    escape_next_if_hex = true;
                }
                c => out.push(c),
            }
        }
    }
    let written = &out[start..];
    if needs_quotes || written.starts_with(' ') || written.ends_with(' ') {
        out.insert(start, '"');
        out.push('"');
    }
}

fn push_hex_escape(unit: u32, out: &mut String) {
    out.push_str("\\x");
    out.push_str(&format!("{unit:x}"));
}

/// `iniEscapedStringList`: the strings, each escaped and quoted as it needs, separated by `, `;
/// no string at all is `@Invalid()` (so that it differs from a list of one empty string).
pub fn escaped_string_list(strings: &[String], out: &mut String) {
    if strings.is_empty() {
        out.push_str("@Invalid()");
        return;
    }
    for (i, s) in strings.iter().enumerate() {
        if i != 0 {
            out.push_str(", ");
        }
        escaped_string(s, out);
    }
}

/// What [`unescape_string_list`] read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unescaped {
    /// The value as one string (a list: its last element).
    pub string: String,
    /// The elements when the value holds a comma outside quotes.
    pub list: Vec<String>,
    /// The value is a list.
    pub is_list: bool,
}

fn escape_code(ch: u8) -> Option<u16> {
    Some(match ch {
        b'a' => 7,
        b'b' => 8,
        b'f' => 12,
        b'n' => 10,
        b'r' => 13,
        b't' => 9,
        b'v' => 11,
        b'"' | b'?' | b'\'' | b'\\' => u16::from(ch),
        _ => return None,
    })
}

fn hex_value(ch: u8) -> u32 {
    match ch {
        b'0'..=b'9' => u32::from(ch - b'0'),
        b'a'..=b'f' => u32::from(ch - b'a') + 10,
        _ => u32::from(ch - b'A') + 10,
    }
}

/// `iniChopTrailingSpaces`: spaces and tabs off the end, down to `limit` units.
fn chop_trailing_spaces(units: &mut Vec<u16>, limit: usize) {
    while units.len() > limit && matches!(units.last(), Some(&u) if u == 0x20 || u == 0x09) {
        units.pop();
    }
}

fn skip_spaces(s: &[u8], i: &mut usize) {
    while *i < s.len() && (s[*i] == b' ' || s[*i] == b'\t') {
        *i += 1;
    }
}

/// `iniUnescapedStringList`: what follows the `=` of a line — leading and trailing white space
/// off (not inside quotes), `"…"` quoting, the escapes of [`escaped_string`] and `\ooo` octal
/// ones, an unknown escape dropped, a backslash before a line break joining the lines, a comma
/// outside quotes separating the elements of a list; text that is not an escape is UTF-8.
pub fn unescape_string_list(s: &[u8]) -> Unescaped {
    let n = s.len();
    let mut result: Vec<u16> = Vec::new();
    let mut list: Vec<Vec<u16>> = Vec::new();
    let mut is_list = false;
    let mut in_quoted = false;
    let mut current_quoted = false;
    let mut first_utf8 = true;
    let mut i = 0;
    skip_spaces(s, &mut i);
    let mut chop_limit;
    'run: loop {
        chop_limit = result.len();
        while i < n {
            match s[i] {
                b'\\' => {
                    i += 1;
                    if i >= n {
                        break 'run;
                    }
                    let ch = s[i];
                    i += 1;
                    if let Some(unit) = escape_code(ch) {
                        result.push(unit);
                        continue 'run;
                    }
                    if ch == b'x' {
                        if i >= n {
                            break 'run;
                        }
                        if s[i].is_ascii_hexdigit() {
                            let mut value: u32 = 0;
                            while i < n && s[i].is_ascii_hexdigit() {
                                value = value.wrapping_shl(4).wrapping_add(hex_value(s[i]));
                                i += 1;
                            }
                            result.push((value & 0xFFFF) as u16);
                            continue 'run;
                        }
                    } else if (b'0'..=b'7').contains(&ch) {
                        let mut value = u32::from(ch - b'0');
                        while i < n && (b'0'..=b'7').contains(&s[i]) {
                            value = value.wrapping_shl(3).wrapping_add(u32::from(s[i] - b'0'));
                            i += 1;
                        }
                        result.push((value & 0xFFFF) as u16);
                        continue 'run;
                    } else if (ch == b'\n' || ch == b'\r') && i < n {
                        // \n, \r, \r\n and \n\r are all line breaks.
                        let ch2 = s[i];
                        if (ch2 == b'\n' || ch2 == b'\r') && ch2 != ch {
                            i += 1;
                        }
                    }
                    // Any other escape: the character is dropped.
                }
                b'"' => {
                    i += 1;
                    current_quoted = true;
                    in_quoted = !in_quoted;
                    if !in_quoted {
                        skip_spaces(s, &mut i);
                        continue 'run;
                    }
                }
                b',' if !in_quoted => {
                    if !current_quoted {
                        chop_trailing_spaces(&mut result, chop_limit);
                    }
                    if !is_list {
                        is_list = true;
                        list.clear();
                    }
                    list.push(std::mem::take(&mut result));
                    current_quoted = false;
                    i += 1;
                    skip_spaces(s, &mut i);
                    continue 'run;
                }
                _ => {
                    let mut j = i + 1;
                    while j < n && !matches!(s[j], b'\\' | b'"' | b',') {
                        j += 1;
                    }
                    let chunk = &s[i..j];
                    if first_utf8 {
                        first_utf8 = false;
                        result.extend(brulion_qt::from_utf8(chunk).encode_utf16());
                    } else if let Some(rest) = chunk.strip_prefix(b"\xef\xbb\xbf") {
                        result.push(0xFEFF);
                        result.extend(brulion_qt::from_utf8(rest).encode_utf16());
                    } else {
                        result.extend(brulion_qt::from_utf8(chunk).encode_utf16());
                    }
                    i = j;
                }
            }
        }
        break;
    }
    if !current_quoted {
        chop_trailing_spaces(&mut result, chop_limit);
    }
    let to_string = |u: &Vec<u16>| String::from_utf16_lossy(u);
    if is_list {
        list.push(result.clone());
    }
    Unescaped {
        string: to_string(&result),
        list: list.iter().map(to_string).collect(),
        is_list,
    }
}

// ---- Variants as text ---------------------------------------------------------------------------

/// `variantToString`: the text a value is written as (before [`escaped_string`]).
pub fn variant_to_string(value: &Value) -> String {
    match value {
        Value::Invalid => "@Invalid()".to_owned(),
        Value::ByteArray(bytes) => format!("@ByteArray({})", brulion_qt::from_latin1(bytes)),
        Value::String(_)
        | Value::NullString
        | Value::Bool(_)
        | Value::Int(_)
        | Value::UInt(_)
        | Value::LongLong(_)
        | Value::ULongLong(_)
        | Value::Double(_) => {
            let text = value.to_qstring();
            if text.contains('\0') {
                format!("@String({text})")
            } else if text.starts_with('@') {
                format!("@{text}")
            } else {
                text
            }
        }
        Value::Raw(text) => text.clone(),
        Value::StringList(_) | Value::List(_) | Value::Map(_) => {
            let mut data = Vec::new();
            stream::write_variant(value, &mut data);
            format!("@Variant({})", brulion_qt::from_latin1(&data))
        }
    }
}

/// `stringToVariant`: a text read back as the value it stands for.
pub fn string_to_variant(s: &str) -> Value {
    if let Some(rest) = s.strip_prefix('@') {
        if s.ends_with(')') {
            if let Some(inner) = s.strip_prefix("@ByteArray(") {
                return Value::ByteArray(brulion_qt::to_latin1(&inner[..inner.len() - 1]));
            }
            if let Some(inner) = s.strip_prefix("@String(") {
                return Value::String(inner[..inner.len() - 1].to_owned());
            }
            if let Some(inner) = s.strip_prefix("@Variant(") {
                // (Qt hands the stream the closing parenthesis too; the stream ends before it.)
                return stream::read_variant(&brulion_qt::to_latin1(inner))
                    .unwrap_or_else(|| Value::Raw(s.to_owned()));
            }
            if s.starts_with("@DateTime(")
                || s.starts_with("@Rect(")
                || s.starts_with("@Size(")
                || s.starts_with("@Point(")
            {
                return Value::Raw(s.to_owned());
            }
            if s == "@Invalid()" {
                return Value::Invalid;
            }
        }
        if rest.starts_with('@') {
            return Value::String(rest.to_owned());
        }
    }
    Value::String(s.to_owned())
}

/// `stringListToVariantList`: a list of strings, or — when one starts with a single `@` — a list
/// of what each string stands for. (`@@x` is the string `@x`.)
pub fn string_list_to_value(list: &[String]) -> Value {
    let mut out: Vec<String> = list.to_vec();
    for s in out.iter_mut() {
        if let Some(rest) = s.strip_prefix('@') {
            if rest.starts_with('@') {
                *s = rest.to_owned();
            } else {
                return Value::List(list.iter().map(|x| string_to_variant(x)).collect());
            }
        }
    }
    Value::StringList(out)
}

/// What follows the `=` of a line for `value` (`writeIniFile`): a string list — or a list of any
/// other count than one — as comma separated elements; anything else as one escaped string.
pub fn escaped_value(value: &Value) -> String {
    let mut out = String::new();
    match value {
        Value::StringList(list) => {
            // (Qt turns the list into a `QVariantList` of strings first: `@` and NUL are handled.)
            let strings: Vec<String> = list
                .iter()
                .map(|s| variant_to_string(&Value::String(s.clone())))
                .collect();
            escaped_string_list(&strings, &mut out);
        }
        Value::List(list) if list.len() != 1 => {
            let strings: Vec<String> = list.iter().map(variant_to_string).collect();
            escaped_string_list(&strings, &mut out);
        }
        _ => escaped_string(&variant_to_string(value), &mut out),
    }
    out
}

/// The value a text after the `=` stands for (`readIniSection`).
pub fn unescaped_value(raw: &[u8]) -> Value {
    let read = unescape_string_list(raw);
    if read.is_list {
        string_list_to_value(&read.list)
    } else {
        string_to_variant(&read.string)
    }
}
