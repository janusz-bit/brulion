//! Qt's number text: `QString::number(double, 'f' | 'e', precision)` and `QString::toDouble`,
//! pinned against Qt 6.12. Qt rounds correctly and breaks exact ties away from zero (0.125 →
//! "0.13", 2.5 → "3"); Rust's formatter breaks them to even ("0.12", "2"), so ties are found and
//! rounded here. Qt's exponent has a sign and at least two digits ("1.25e-07").

/// Digits beyond the precision looked at to tell an exact tie from a near one: far more than a
/// double's 17 significant digits, so a value just below or above a tie never reads as one.
const TIE_DIGITS: usize = 40;

/// Adds one to the last digit of a run of ASCII digits (with a '.' inside, kept); returns whether
/// the carry ran off the front.
fn increment(digits: &mut [u8]) -> bool {
    for d in digits.iter_mut().rev() {
        match *d {
            b'.' => continue,
            b'9' => *d = b'0',
            _ => {
                *d += 1;
                return false;
            }
        }
    }
    true
}

/// `QString::number(value, 'f', precision)`.
pub fn fixed(value: f64, precision: usize) -> String {
    if !value.is_finite() {
        return if value.is_nan() {
            "nan".into()
        } else if value > 0.0 {
            "inf".into()
        } else {
            "-inf".into()
        };
    }
    let long = format!("{:.*}", precision + TIE_DIGITS, value.abs());
    let dot = long.find('.').unwrap_or(long.len());
    let tail = &long[dot + 1 + precision..];
    let sign = if value.is_sign_negative() { "-" } else { "" };
    if tail.starts_with('5') && tail[1..].bytes().all(|b| b == b'0') {
        // An exact tie: away from zero.
        let mut head = long[..dot + 1 + precision]
            .trim_end_matches('.')
            .as_bytes()
            .to_vec();
        if precision == 0 {
            head.truncate(dot);
        }
        let carried = increment(&mut head);
        let mut out = String::from(sign);
        if carried {
            out.push('1');
        }
        out.push_str(std::str::from_utf8(&head).unwrap_or(""));
        return out;
    }
    format!("{sign}{:.*}", precision, value.abs())
}

/// `QString::number(value, 'e', precision)`: "1.250000000e-07".
pub fn exponential(value: f64, precision: usize) -> String {
    if !value.is_finite() {
        return fixed(value, precision);
    }
    let sign = if value.is_sign_negative() { "-" } else { "" };
    let long = format!("{:.*e}", precision + TIE_DIGITS, value.abs());
    let (mantissa, exp) = long.split_once('e').unwrap_or((&long, "0"));
    let mut exponent: i32 = exp.parse().unwrap_or(0);
    let cut = if precision == 0 { 1 } else { 2 + precision };
    let tail = &mantissa[cut.min(mantissa.len())..];
    let tail = tail.strip_prefix('.').unwrap_or(tail);
    let mut digits: String = if tail.starts_with('5') && tail[1..].bytes().all(|b| b == b'0') {
        let mut head = mantissa.as_bytes()[..cut].to_vec();
        if increment(&mut head) {
            // 9.99… → 10.0…: one digit more on the left, one exponent up.
            exponent += 1;
            let mut shifted = vec![b'1'];
            shifted.extend(head.iter().filter(|&&b| b != b'.'));
            shifted.truncate(1 + precision);
            let mut s = String::from_utf8(shifted).unwrap_or_default();
            if precision > 0 {
                s.insert(1, '.');
            }
            s
        } else {
            String::from_utf8(head).unwrap_or_default()
        }
    } else {
        let short = format!("{:.*e}", precision, value.abs());
        let (m, e) = short.split_once('e').unwrap_or((&short, "0"));
        exponent = e.parse().unwrap_or(0);
        m.to_string()
    };
    if digits.is_empty() {
        digits.push('0');
    }
    let exp_sign = if exponent < 0 { '-' } else { '+' };
    format!("{sign}{digits}e{exp_sign}{:02}", exponent.abs())
}

/// `QString::toDouble`: white space around it allowed; None when it is no number, overflows to
/// infinity or underflows to zero from non-zero digits (Qt says not ok for both).
pub fn to_double(text: &str) -> Option<f64> {
    let t = text.trim();
    if t.is_empty()
        || t.bytes()
            .any(|b| b.is_ascii_alphabetic() && b != b'e' && b != b'E')
    {
        return None;
    }
    let value: f64 = t.parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    if value == 0.0 {
        let mantissa = t.split(['e', 'E']).next().unwrap_or("");
        if mantissa.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
            return None;
        }
    }
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_qt() {
        // Printed by Qt 6.12.
        let rows: &[(f64, usize, &str, &str)] = &[
            (0.125, 0, "0", "1e-01"),
            (0.125, 1, "0.1", "1.3e-01"),
            (0.125, 2, "0.13", "1.25e-01"),
            (0.125, 9, "0.125000000", "1.250000000e-01"),
            (2.5, 0, "3", "3e+00"),
            (2.5, 2, "2.50", "2.50e+00"),
            (0.5, 0, "1", "5e-01"),
            (1.5, 0, "2", "2e+00"),
            (3.5, 0, "4", "4e+00"),
            (0.0625, 1, "0.1", "6.3e-02"),
            (0.0625, 3, "0.063", "6.250e-02"),
            (1.005, 2, "1.00", "1.00e+00"),
            (2.675, 2, "2.67", "2.67e+00"),
            (1e-7, 9, "0.000000100", "1.000000000e-07"),
            (123456789.125, 2, "123456789.13", "1.23e+08"),
            (123456789.125, 9, "123456789.125000000", "1.234567891e+08"),
            (9.5, 0, "10", "1e+01"),
            (99.95, 1, "100.0", "1.0e+02"),
            (-2.5, 0, "-3", "-3e+00"),
        ];
        for (v, p, f, e) in rows {
            assert_eq!(fixed(*v, *p), *f, "{v} f {p}");
            assert_eq!(exponential(*v, *p), *e, "{v} e {p}");
        }
        assert_eq!(to_double("1e400"), None);
        assert_eq!(to_double("1e-400"), None);
        assert_eq!(to_double(" 12"), Some(12.0));
        assert_eq!(to_double("12."), Some(12.0));
        assert_eq!(to_double(".5"), Some(0.5));
        assert_eq!(to_double("0e5"), Some(0.0));
        assert_eq!(to_double("inf"), None);
    }
}
