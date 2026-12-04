//! The `QString` behaviours the drawing module relies on beyond `brulion-util`'s (copied from
//! `brulion-diagram`'s and `brulion-gitcli`'s checked ones; see the crate documentation).

/// `QString::fromUtf8()`: a leading byte order mark dropped, one U+FFFD per bad byte.
pub(crate) fn from_utf8(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        out.extend(std::iter::repeat_n('\u{fffd}', chunk.invalid().len()));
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
