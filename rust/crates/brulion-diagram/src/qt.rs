//! The `QString`/`QChar` behaviours the module's output depends on, as Qt 6.12 has them (checked
//! against the Qt oracle, `rust/tools/qt-oracle`).
//!
//! `QChar` tests look at one UTF-16 unit: a character above U+FFFF is two surrogates there, never
//! a letter, digit or space. Lengths that limit text (`MaxLabelLength`, `MaxSourceBytes`) count
//! UTF-16 units.

use unicode_general_category::{GeneralCategory as G, get_general_category};

/// `QChar::isLetterOrNumber()` of the character's UTF-16 unit.
pub(crate) fn is_letter_or_number(c: char) -> bool {
    u32::from(c) <= 0xffff
        && matches!(
            get_general_category(c),
            G::UppercaseLetter
                | G::LowercaseLetter
                | G::TitlecaseLetter
                | G::ModifierLetter
                | G::OtherLetter
                | G::DecimalNumber
                | G::LetterNumber
                | G::OtherNumber
        )
}

/// `QChar::isDigit()`: a decimal digit of any script (in the BMP).
pub(crate) fn is_digit(c: char) -> bool {
    u32::from(c) <= 0xffff && get_general_category(c) == G::DecimalNumber
}

/// `QChar::isSpace()`: `\t` … `\r`, U+0085, U+00A0 and the separators Zs, Zl, Zp.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace()
}

/// `QChar::category(c) == QChar::Mark_NonSpacing` of a whole character.
pub(crate) fn is_nonspacing_mark(c: char) -> bool {
    get_general_category(c) == G::NonspacingMark
}

/// The same of the character's UTF-16 unit (a surrogate is none).
pub(crate) fn unit_is_nonspacing_mark(c: char) -> bool {
    u32::from(c) <= 0xffff && is_nonspacing_mark(c)
}

/// `QString::toLower()`: each character's lower case, without context.
pub(crate) fn lower(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
}

/// `QString::simplified()`.
pub(crate) fn simplified(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The length of `s` in UTF-16 units (`QString::size()`).
pub(crate) fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// The byte offset of the first `n` UTF-16 units (at a character boundary, rounded down).
pub(crate) fn utf16_prefix(s: &str, n: usize) -> usize {
    let mut units = 0;
    for (at, c) in s.char_indices() {
        if units + c.len_utf16() > n {
            return at;
        }
        units += c.len_utf16();
    }
    s.len()
}

/// The first `n` UTF-16 units of `text` and "…" (a surrogate pair is never split).
pub(crate) fn cut_to(text: &str, n: usize) -> String {
    let mut out = text[..utf16_prefix(text, n)].to_owned();
    out.push('…');
    out
}

/// The exact decimal digits of `|v|` (no leading zeros, at least one) and the decimal point's
/// place (`decpt`: the value is 0.digits × 10^decpt).
fn exact_digits(v: f64) -> (Vec<u8>, i32) {
    let text = format!("{:.800e}", v.abs());
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let mut digits: Vec<u8> = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|d| d - b'0')
        .collect();
    while digits.len() > 1 && digits.last() == Some(&0) {
        digits.pop();
    }
    (digits, exponent.parse::<i32>().unwrap_or(0) + 1)
}

/// `digits` (one per byte) rounded half away from zero to `keep` digits; the carry may lengthen
/// them (the point then moves: the returned bool).
fn round_digits(mut digits: Vec<u8>, keep: usize) -> (Vec<u8>, bool) {
    if digits.len() <= keep {
        return (digits, false);
    }
    let up = digits[keep] >= 5;
    digits.truncate(keep);
    if !up {
        return (digits, false);
    }
    let mut i = keep;
    loop {
        if i == 0 {
            digits.insert(0, 1);
            return (digits, true);
        }
        i -= 1;
        if digits[i] == 9 {
            digits[i] = 0;
        } else {
            digits[i] += 1;
            return (digits, false);
        }
    }
}

fn text_of(digits: &[u8]) -> String {
    digits.iter().map(|d| char::from(b'0' + d)).collect()
}

/// `QString::number(v, 'f', precision)`: `precision` decimals, an exact tie rounded away from
/// zero; a negative value keeps its sign even when it rounds to zero ("-0", "-0.0"), a zero is
/// never negative.
pub(crate) fn number_f(v: f64, precision: usize) -> String {
    if !v.is_finite() {
        return if v.is_nan() {
            "nan".into()
        } else if v < 0.0 {
            "-inf".into()
        } else {
            "inf".into()
        };
    }
    let negative = v < 0.0;
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if v == 0.0 {
        out.push('0');
    } else {
        let (digits, decpt) = exact_digits(v);
        // The digits from the units on (zeros before a small value's first digit).
        let mut all: Vec<u8> = Vec::new();
        let mut point = decpt;
        if decpt <= 0 {
            all.extend(std::iter::repeat_n(0, (1 - decpt) as usize));
            point = 1;
        }
        all.extend(&digits);
        let keep = point as usize + precision;
        while all.len() < keep {
            all.push(0);
        }
        let (rounded, longer) = round_digits(all, keep);
        let point = point as usize + usize::from(longer);
        out.push_str(&text_of(&rounded[..point]));
        if precision > 0 {
            out.push('.');
            out.push_str(&text_of(&rounded[point..]));
        }
        return out;
    }
    if precision > 0 {
        out.push('.');
        out.extend(std::iter::repeat_n('0', precision));
    }
    out
}

/// `QString::number(v, 'g', precision)`: `precision` significant digits (an exact tie away from
/// zero), trailing zeros dropped, the exponent form ("1e+12", "2e-07") when the point would lie
/// before -4 or after the digits.
pub(crate) fn number_g(v: f64, precision: usize) -> String {
    if !v.is_finite() {
        return if v.is_nan() {
            "nan".into()
        } else if v < 0.0 {
            "-inf".into()
        } else {
            "inf".into()
        };
    }
    if v == 0.0 {
        return "0".into();
    }
    let precision = precision.max(1);
    let (digits, decpt) = exact_digits(v);
    let (mut digits, longer) = round_digits(digits, precision);
    let decpt = decpt + i32::from(longer);
    while digits.len() > 1 && digits.last() == Some(&0) {
        digits.pop();
    }
    let mut out = String::new();
    if v < 0.0 {
        out.push('-');
    }
    let length = digits.len() as i32;
    if decpt > -4 && decpt <= precision as i32 {
        if decpt <= 0 {
            out.push_str("0.");
            out.extend(std::iter::repeat_n('0', (-decpt) as usize));
            out.push_str(&text_of(&digits));
        } else if decpt >= length {
            out.push_str(&text_of(&digits));
            out.extend(std::iter::repeat_n('0', (decpt - length) as usize));
        } else {
            out.push_str(&text_of(&digits[..decpt as usize]));
            out.push('.');
            out.push_str(&text_of(&digits[decpt as usize..]));
        }
    } else {
        out.push_str(&text_of(&digits[..1]));
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&text_of(&digits[1..]));
        }
        let exponent = decpt - 1;
        out.push('e');
        out.push(if exponent < 0 { '-' } else { '+' });
        out.push_str(&format!("{:02}", exponent.abs()));
    }
    out
}

/// `QString::toDouble(&ok)`: white space around, then a decimal number (`.5`, `5.`, an
/// exponent), `inf` or `nan` (any case); `None` for anything else, an overflow or an underflow.
pub(crate) fn to_double(s: &str) -> Option<f64> {
    let t = s.trim();
    if !t.is_ascii() || t.is_empty() {
        return None;
    }
    let lower = t.to_ascii_lowercase();
    match lower.as_str() {
        "inf" | "+inf" => return Some(f64::INFINITY),
        "-inf" => return Some(f64::NEG_INFINITY),
        "nan" => return Some(f64::NAN),
        _ => {}
    }
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int_digits = i - int_start;
    let mut frac_digits = 0;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        frac_digits = i - start;
    }
    if int_digits + frac_digits == 0 {
        return None;
    }
    let mantissa_end = i;
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return None;
        }
    }
    if i != b.len() {
        return None;
    }
    let v: f64 = t.parse().ok()?;
    let underflow = v == 0.0
        && t[..mantissa_end]
            .bytes()
            .any(|c| (b'1'..=b'9').contains(&c));
    (v.is_finite() && !underflow).then_some(v)
}

/// `QString::toInt(&ok)`: white space around, an optional sign, decimal digits, in `int`'s
/// range; `None` for anything else.
pub(crate) fn to_int(s: &str) -> Option<i32> {
    let t = s.trim();
    let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    t.strip_prefix('+').unwrap_or(t).parse().ok()
}

/// `QString::toInt()` without `ok`: 0 for anything that is no number.
pub(crate) fn to_int_or_zero(s: &str) -> i32 {
    to_int(s).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_qt_writes_them() {
        // From the Qt oracle (QString::number).
        let g = [
            (1.5, "1.5"),
            (100.0, "100"),
            (1234567890125.0, "1.23456789013e+12"),
            (1234567890135.0, "1.23456789014e+12"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (1e12, "1e+12"),
            (1e11, "100000000000"),
            (123456789012.5, "123456789013"),
            (0.1, "0.1"),
            (33.333333333333336, "33.3333333333"),
            (-0.0, "0"),
            (2e-7, "2e-07"),
        ];
        for (v, text) in g {
            assert_eq!(number_g(v, 12), text, "{v}");
        }
        let f = [
            (0.25, 1, "0.3"),
            (0.75, 1, "0.8"),
            (12.35, 1, "12.3"),
            (12.5, 0, "13"),
            (13.5, 0, "14"),
            (-0.4, 0, "-0"),
            (-0.04, 1, "-0.0"),
            (0.0, 1, "0.0"),
            (-0.0, 2, "0.00"),
            (99.95, 1, "100.0"),
            (0.005, 2, "0.01"),
        ];
        for (v, p, text) in f {
            assert_eq!(number_f(v, p), text, "{v} {p}");
        }
    }

    #[test]
    fn strings_to_numbers_as_qt_reads_them() {
        let ok = [
            ("42", 42.0),
            (" 42 ", 42.0),
            ("1e3", 1000.0),
            ("+5", 5.0),
            ("-.5", -0.5),
            ("5.", 5.0),
            ("\u{a0}42", 42.0),
        ];
        for (text, v) in ok {
            assert_eq!(to_double(text), Some(v), "{text}");
        }
        assert!(to_double("inf").is_some_and(f64::is_infinite));
        assert!(to_double("nan").is_some_and(f64::is_nan));
        for text in [
            "Infinity", "0x10", "1,5", "1 000", "١٢", "1e400", "1e-400", "12abc", "", "4.2e", "--1",
        ] {
            assert_eq!(to_double(text), None, "{text}");
        }
        let ints = [
            ("42", Some(42)),
            (" 42 ", Some(42)),
            ("+7", Some(7)),
            ("-3", Some(-3)),
            ("4x", None),
            ("", None),
            ("99999999999", None),
            ("0x10", None),
            ("012", Some(12)),
            ("١", None),
        ];
        for (text, v) in ints {
            assert_eq!(to_int(text), v, "{text}");
        }
    }
}
