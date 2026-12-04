//! Numbers in text as Qt reads and writes them: `QString`'s and `QByteArray`'s `toInt`,
//! `toLongLong`, `toUInt` and `toDouble`, and `QString::number(double, 'f' | 'e' | 'g', precision)`.
//!
//! The integer readers are Qt's `qstrntoull`/`qstrntoll` and `checkParsed` (`qlocale_tools.cpp`,
//! `qlocale.cpp`): `QString`'s go through `toLatin1()` first (a character beyond Latin-1 is `?`,
//! so only ASCII white space is skipped, and a NUL ends the text). `QString::toDouble` is the C
//! locale's `numberToCLocale`: white space (`QChar::isSpace`) trimmed, ASCII digits only.
//!
//! The writers round as Qt does — correctly, an exact tie away from zero (0.125 → "0.13", 2.5 →
//! "3"), where Rust's formatter breaks a tie to even — and write −0 without its sign.

// ---------------------------------------------------------------------------------------------
// Reading integers.

/// Qt's `ascii_isspace`: space, `\t`, `\n`, `\v`, `\f`, `\r`.
pub fn ascii_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
}

/// Qt's `qstrntoull`: an unsigned number at the start of `s` in `base` (0: by its prefix —
/// `0x` hex, `0b` binary, `0` octal, else decimal; `0x`/`0b` also skipped when `base` is 16/2)
/// after ASCII white space and an optional `+`; its value and the offset after its last digit,
/// `None` when there is no digit or it overflows.
pub fn strntoull(s: &[u8], base: u32) -> Option<(u64, usize)> {
    let mut p = 0;
    while p < s.len() && ascii_space(s[p]) {
        p += 1;
    }
    if p >= s.len() || s[p] == b'-' {
        return None;
    }
    if s[p] == b'+' {
        p += 1;
    }
    let mut base = base;
    if p < s.len() && s[p].is_ascii_digit() {
        if s[p] == b'0' && p + 1 < s.len() && matches!(s[p + 1], b'b' | b'B' | b'x' | b'X') {
            let wanted = if matches!(s[p + 1], b'b' | b'B') {
                2
            } else {
                16
            };
            if base == 0 {
                base = wanted;
            }
            if base == wanted {
                p += 2;
            }
        } else if base == 0 {
            base = if s[p] == b'0' { 8 } else { 10 };
        }
    }
    if base == 0 || p >= s.len() {
        return None;
    }
    // std::from_chars: the digits of `base`, at least one, no overflow.
    let start = p;
    let mut value: u64 = 0;
    while p < s.len() {
        let Some(digit) = char::from(s[p]).to_digit(base) else {
            break;
        };
        value = value
            .checked_mul(u64::from(base))?
            .checked_add(u64::from(digit))?;
        p += 1;
    }
    (p > start).then_some((value, p))
}

/// What may follow a number `QByteArray` reads (`checkParsed`): ASCII white space, then the end
/// or a NUL.
fn only_space_after(s: &[u8], mut p: usize) -> bool {
    while p < s.len() && ascii_space(s[p]) {
        p += 1;
    }
    p >= s.len() || s[p] == 0
}

/// `QByteArray::toULongLong(&ok, base)`.
pub fn bytes_to_u64(s: &[u8], base: u32) -> Option<u64> {
    let (value, used) = strntoull(s, base)?;
    only_space_after(s, used).then_some(value)
}

/// `QByteArray::toUInt(&ok, base)`.
pub fn bytes_to_u32(s: &[u8], base: u32) -> Option<u32> {
    bytes_to_u64(s, base).and_then(|v| u32::try_from(v).ok())
}

/// `QByteArray::toLongLong(&ok)` (base 10): ASCII white space around, an optional sign, digits;
/// a NUL ends the text.
pub fn bytes_to_i64(s: &[u8]) -> Option<i64> {
    let mut p = 0;
    while p < s.len() && ascii_space(s[p]) {
        p += 1;
    }
    let negative = p < s.len() && s[p] == b'-';
    if negative || (p < s.len() && s[p] == b'+') {
        p += 1;
    }
    // (qstrntoll wants a digit right after the sign: no white space, no second sign.)
    if !s.get(p).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let (magnitude, used) = strntoull(&s[p..], 10)?;
    let value = if negative {
        0i64.checked_sub_unsigned(magnitude)?
    } else {
        i64::try_from(magnitude).ok()?
    };
    only_space_after(s, p + used).then_some(value)
}

/// `QByteArray::toInt(&ok)`.
pub fn bytes_to_i32(s: &[u8]) -> Option<i32> {
    bytes_to_i64(s).and_then(|v| i32::try_from(v).ok())
}

/// `QString::toLongLong(&ok)`: [`bytes_to_i64`] of the text's Latin-1 ([`crate::to_latin1`]).
pub fn string_to_i64(s: &str) -> Option<i64> {
    bytes_to_i64(&crate::to_latin1(s))
}

/// `QString::toInt(&ok)`: " 42 " is 42, "\u{a0}42" (no ASCII space) and "4x" are no number.
pub fn string_to_i32(s: &str) -> Option<i32> {
    bytes_to_i32(&crate::to_latin1(s))
}

/// `QString::toUInt(&ok, base)`.
pub fn string_to_u32(s: &str, base: u32) -> Option<u32> {
    bytes_to_u32(&crate::to_latin1(s), base)
}

/// `QString::toUInt(&ok, base)` of UTF-16 units.
pub fn utf16_to_u32(s: &[u16], base: u32) -> Option<u32> {
    bytes_to_u32(&crate::utf16_to_latin1(s), base)
}

// ---------------------------------------------------------------------------------------------
// Reading doubles.

/// `QString::toDouble(&ok)`: white space (`QChar::isSpace`) around, then a decimal number (`.5`,
/// `5.`, an exponent) in ASCII, or `inf`, `+inf`, `-inf`, `nan` in any case; `None` for anything
/// else, an overflow (`1e400`) or an underflow (`1e-400`: non-zero digits that read as 0).
pub fn to_double(s: &str) -> Option<f64> {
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

// ---------------------------------------------------------------------------------------------
// Writing doubles.

fn not_finite(v: f64) -> &'static str {
    if v.is_nan() {
        "nan"
    } else if v < 0.0 {
        "-inf"
    } else {
        "inf"
    }
}

/// The exact decimal digits of `|v|` (no trailing zeros, at least one) and the decimal point's
/// place (`decpt`: the value is 0.digits × 10^decpt). 800 digits hold any double exactly.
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
            digits.truncate(keep.max(1));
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

/// Digits that Rust's formatter wrote ("1.2345e-7"): the digits and `decpt`.
fn parse_scientific(text: &str) -> (Vec<u8>, i32) {
    let (mantissa, exponent) = text.split_once('e').unwrap_or((text, "0"));
    let digits = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|d| d - b'0')
        .collect();
    (digits, exponent.parse::<i32>().unwrap_or(0) + 1)
}

/// `|v|` (finite, not zero) rounded to `n` (≥ 1) significant digits, an exact tie away from zero:
/// exactly `n` digits and `decpt`. Rust's formatter rounds correctly but a tie to even, so the
/// digits after the `n`th are looked at first: only when they read "5" and zeros (to 25 more
/// places) can it be a tie, and the exact digits decide.
fn significant(v: f64, n: usize) -> (Vec<u8>, i32) {
    let v = v.abs();
    let (long, decpt) = parse_scientific(&format!("{:.*e}", n + 24, v));
    let maybe_tie = long[n] == 5 && long[n + 1..].iter().all(|&d| d == 0);
    let (digits, decpt) = if maybe_tie {
        exact_digits(v)
    } else {
        (long, decpt)
    };
    let (mut digits, longer) = round_digits(digits, n);
    digits.resize(n, 0);
    (digits, decpt + i32::from(longer))
}

fn text_of(digits: &[u8]) -> String {
    digits.iter().map(|d| char::from(b'0' + d)).collect()
}

/// `QString::number(v, 'f', precision)`: `precision` decimals, an exact tie rounded away from
/// zero; a negative value keeps its sign when it rounds to zero ("-0", "-0.00"), −0 does not.
pub fn number_f(v: f64, precision: usize) -> String {
    // The fast path: Rust's formatting is exact but breaks a tie to even; a tie (the exact value
    // ends with a 5 right after the kept digits) takes the exact path below.
    if v.is_finite() && v.abs() < 1e15 && precision <= 20 {
        let v = if v == 0.0 { 0.0 } else { v };
        let exact = format!("{:.60}", v.abs());
        let fraction = exact.split_once('.').map_or("", |(_, f)| f).as_bytes();
        let tie = fraction.len() > precision
            && fraction[precision] == b'5'
            && fraction[precision + 1..].iter().all(|&b| b == b'0');
        if !tie {
            return format!("{v:.precision$}");
        }
    }
    number_f_exact(v, precision)
}

fn number_f_exact(v: f64, precision: usize) -> String {
    if !v.is_finite() {
        return not_finite(v).into();
    }
    let mut out = String::new();
    if v < 0.0 {
        out.push('-');
    }
    let (digits, decpt) = if v == 0.0 {
        (vec![0], 1)
    } else {
        exact_digits(v)
    };
    // The digits from the units on (zeros before a small value's first digit).
    let mut all: Vec<u8> = Vec::new();
    let mut point = decpt;
    if decpt <= 0 {
        all.extend(std::iter::repeat_n(0, (1 - decpt) as usize));
        point = 1;
    }
    all.extend(&digits);
    let keep = point as usize + precision;
    if all.len() < keep {
        all.resize(keep, 0);
    }
    let up = all.len() > keep && all[keep] >= 5;
    all.truncate(keep);
    let mut longer = false;
    if up {
        let mut i = keep;
        loop {
            if i == 0 {
                all.insert(0, 1);
                longer = true;
                break;
            }
            i -= 1;
            if all[i] == 9 {
                all[i] = 0;
            } else {
                all[i] += 1;
                break;
            }
        }
    }
    let point = point as usize + usize::from(longer);
    out += &text_of(&all[..point]);
    if precision > 0 {
        out.push('.');
        out += &text_of(&all[point..]);
    }
    out
}

/// `QString::number(v, 'e', precision)`: one digit, `precision` decimals, the exponent with its
/// sign and at least two digits ("1.250000000e-07", "3e+00", "0.00e+00").
pub fn number_e(v: f64, precision: usize) -> String {
    if !v.is_finite() {
        return not_finite(v).into();
    }
    let (digits, decpt) = if v == 0.0 {
        (vec![0; precision + 1], 1)
    } else {
        significant(v, precision + 1)
    };
    let mut out = String::new();
    if v < 0.0 {
        out.push('-');
    }
    out.push_str(&text_of(&digits[..1]));
    if precision > 0 {
        out.push('.');
        out.push_str(&text_of(&digits[1..]));
    }
    push_exponent(&mut out, decpt - 1);
    out
}

fn push_exponent(out: &mut String, exponent: i32) {
    out.push('e');
    out.push(if exponent < 0 { '-' } else { '+' });
    out.push_str(&format!("{:02}", exponent.abs()));
}

/// `QString::number(v, 'g', precision)`: `precision` significant digits (0 counts as 1, an exact
/// tie away from zero), trailing zeros dropped, the exponent form ("1e+12", "2e-07") when the
/// point would lie before −4 or after the digits.
pub fn number_g(v: f64, precision: usize) -> String {
    if !v.is_finite() {
        return not_finite(v).into();
    }
    if v == 0.0 {
        return "0".into();
    }
    let precision = precision.max(1);
    let (mut digits, decpt) = significant(v, precision);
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
        push_exponent(&mut out, decpt - 1);
    }
    out
}

/// The shortest digits that read back as `|v|` (finite, not zero) and the decimal point's place
/// (`decpt`: the value is 0.digits × 10^decpt), as double-conversion's SHORTEST mode gives them
/// (Qt's `QLocale::FloatingPointShortest`). Rust's formatter finds the same length, but where two
/// candidates of that length are equally near (`|v|` lies exactly halfway between them: 0.25 apart
/// at 2^50, e.g. 1926970321485366.25) it takes the upper one; double-conversion takes the one
/// with the even last digit ("-1926970321485366.2").
pub fn shortest_digits(v: f64) -> (Vec<u8>, i32) {
    let v = v.abs();
    let (digits, decpt) = parse_scientific(&format!("{v:e}"));
    let k = digits.len();
    let (exact, exact_decpt) = exact_digits(v);
    // A tie: the exact value has one digit more than the shortest form, a 5.
    if exact.len() != k + 1 || exact[k] != 5 {
        return (digits, decpt);
    }
    let down = exact[..k].to_vec();
    let (up, longer) = round_digits(exact.clone(), k);
    let up_decpt = exact_decpt + i32::from(longer);
    let reads_back = |d: &[u8], p: i32| {
        format!("0.{}e{}", text_of(d), p)
            .parse::<f64>()
            .is_ok_and(|x| x == v)
    };
    if !reads_back(&down, exact_decpt) || !reads_back(&up, up_decpt) {
        return (digits, decpt);
    }
    let mut chosen = if down[k - 1] % 2 == 0 {
        (down, exact_decpt)
    } else {
        (up, up_decpt)
    };
    while chosen.0.len() > 1 && chosen.0.last() == Some(&0) {
        chosen.0.pop();
    }
    chosen
}

/// `QString::number(v, 'f', QLocale::FloatingPointShortest)`: the fewest digits that read back as
/// `v` ([`shortest_digits`]), in the fixed form without an exponent ("0.000001", "123.456", "-1.5",
/// "100000000000000000000"); `nan`, `inf`, `-inf` as Qt writes them.
pub fn number_f_shortest(v: f64) -> String {
    if !v.is_finite() {
        return not_finite(v).into();
    }
    if v == 0.0 {
        return "0".into();
    }
    let (digits, decpt) = shortest_digits(v);
    let mut out = String::new();
    if v < 0.0 {
        out.push('-');
    }
    let length = digits.len() as i32;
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
    out
}

/// `QString::number(v, 'e', QLocale::FloatingPointShortest)`: the fewest digits that read back as
/// `v` ([`shortest_digits`]), one before the point, the exponent with its sign and at least two
/// digits ("1.5e-07", "1e+21", "-2.5e+300").
pub fn number_e_shortest(v: f64) -> String {
    if !v.is_finite() {
        return not_finite(v).into();
    }
    let (digits, decpt) = if v == 0.0 {
        (vec![0], 1)
    } else {
        shortest_digits(v)
    };
    let mut out = String::new();
    if v < 0.0 {
        out.push('-');
    }
    out.push_str(&text_of(&digits[..1]));
    if digits.len() > 1 {
        out.push('.');
        out.push_str(&text_of(&digits[1..]));
    }
    push_exponent(&mut out, decpt - 1);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    // The values are exact (halfway between two 17-digit forms): written out on purpose.
    #[allow(clippy::excessive_precision)]
    fn shortest() {
        assert_eq!(number_f_shortest(1.5), "1.5");
        assert_eq!(number_f_shortest(-0.25), "-0.25");
        assert_eq!(number_f_shortest(1e-6), "0.000001");
        assert_eq!(number_f_shortest(0.1 + 0.2), "0.30000000000000004");
        assert_eq!(number_f_shortest(1e20), "100000000000000000000");
        assert_eq!(number_e_shortest(1.5e-7), "1.5e-07");
        assert_eq!(number_e_shortest(1e21), "1e+21");
        assert_eq!(number_e_shortest(-2.5e300), "-2.5e+300");
        assert_eq!(number_e_shortest(f64::NAN), "nan");
        // A tie between two shortest forms: the even last digit, as double-conversion.
        assert_eq!(
            number_f_shortest(-1926970321485366.25),
            "-1926970321485366.2"
        );
        assert_eq!(number_f_shortest(1926970321485366.75), "1926970321485366.8");
        assert_eq!(number_f_shortest(0.5), "0.5");
        assert_eq!(
            number_e_shortest(1926970321485366.25),
            "1.9269703214853662e+15"
        );
    }

    #[test]
    fn integers() {
        assert_eq!(bytes_to_i32(b"12"), Some(12));
        assert_eq!(bytes_to_i32(b" +3 "), Some(3));
        assert_eq!(bytes_to_i32(b"-1"), Some(-1));
        assert_eq!(bytes_to_i32(b"+-1"), None);
        assert_eq!(bytes_to_i32(b"- 1"), None);
        assert_eq!(bytes_to_i32(b"2147483648"), None);
        assert_eq!(bytes_to_i32(b"1x"), None);
        assert_eq!(bytes_to_i32(b""), None);
        assert_eq!(bytes_to_i32(b"-"), None);
        assert_eq!(bytes_to_i32(b"7\0x"), Some(7));
        assert_eq!(bytes_to_i64(b"-9223372036854775808"), Some(i64::MIN));
        assert_eq!(bytes_to_i64(b"9223372036854775808"), None);
        assert_eq!(bytes_to_u32(b"100644", 8), Some(0o100644));
        assert_eq!(bytes_to_u32(b"1o0644", 8), None);
        assert_eq!(bytes_to_u32(b"0x10", 8), None);
        assert_eq!(bytes_to_u32(b"0x10", 16), Some(16));
        assert_eq!(bytes_to_u32(b"0x10", 0), Some(16));
        assert_eq!(bytes_to_u32(b"010", 0), Some(8));
        assert_eq!(bytes_to_u32(b"0b101", 0), Some(5));
        assert_eq!(bytes_to_u32(b"8", 8), None);
        assert_eq!(bytes_to_u32(b"4294967296", 10), None);
        assert_eq!(string_to_i32(" 42 "), Some(42));
        assert_eq!(string_to_i32("\u{a0}42"), None);
        assert_eq!(string_to_i32("42\0ż"), Some(42));
        assert_eq!(string_to_i32("١"), None);
        assert_eq!(string_to_i64("-12"), Some(-12));
        assert_eq!(string_to_u32("ff", 16), Some(255));
        assert_eq!(utf16_to_u32(&[0x31, 0x30], 10), Some(10));
    }

    #[test]
    fn doubles_read() {
        for (text, v) in [
            ("42", 42.0),
            (" 42 ", 42.0),
            ("1e3", 1000.0),
            ("+5", 5.0),
            ("-.5", -0.5),
            ("5.", 5.0),
            ("\u{a0}42", 42.0),
            ("0e5", 0.0),
        ] {
            assert_eq!(to_double(text), Some(v), "{text}");
        }
        assert!(to_double("INF").is_some_and(f64::is_infinite));
        assert!(to_double("nan").is_some_and(f64::is_nan));
        for text in [
            "Infinity", "0x10", "1,5", "1 000", "١٢", "1e400", "1e-400", "12abc", "", "4.2e",
            "--1", "zł",
        ] {
            assert_eq!(to_double(text), None, "{text}");
        }
    }

    #[test]
    fn doubles_written() {
        // Printed by Qt 6.12 (more in tests/qt_oracle.txt).
        let rows: &[(f64, usize, &str, &str)] = &[
            (0.125, 0, "0", "1e-01"),
            (0.125, 1, "0.1", "1.3e-01"),
            (0.125, 2, "0.13", "1.25e-01"),
            (2.5, 0, "3", "3e+00"),
            (9.5, 0, "10", "1e+01"),
            (99.95, 1, "100.0", "1.0e+02"),
            (-2.5, 0, "-3", "-3e+00"),
            (-0.0, 2, "0.00", "0.00e+00"),
            (-0.04, 1, "-0.0", "-4.0e-02"),
        ];
        for &(v, p, f, e) in rows {
            assert_eq!(number_f(v, p), f, "{v} f {p}");
            assert_eq!(number_e(v, p), e, "{v} e {p}");
        }
        assert_eq!(number_g(1234567890125.0, 12), "1.23456789013e+12");
        assert_eq!(number_g(0.00001, 12), "1e-05");
        assert_eq!(number_g(-0.0, 6), "0");
        assert_eq!(number_g(0.5, 0), "0.5");
        assert_eq!(number_f(f64::NAN, 2), "nan");
        assert_eq!(number_e(f64::NEG_INFINITY, 2), "-inf");
    }
}
