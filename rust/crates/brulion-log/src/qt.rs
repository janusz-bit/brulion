//! The few `QString`/`QUrl`/`QByteArray` behaviours the module relies on, as Qt 6.12 has them
//! (the differential test `tests/qt_oracle.rs` runs them through the C++ module).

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

/// `QString::fromUtf8()`: a leading byte order mark dropped, every byte that is no part of a
/// whole, valid character one U+FFFD (Qt gives up on one byte at a time, where
/// `String::from_utf8_lossy` writes one U+FFFD for a sequence cut short).
pub(crate) fn from_utf8(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        out.extend(std::iter::repeat_n('\u{fffd}', chunk.invalid().len()));
    }
    out
}

/// `QUrl::toPercentEncoding(text)`: the UTF-8 bytes, every one but the unreserved `A-Z a-z
/// 0-9 - . _ ~` as `%XX` (upper-case hex).
pub(crate) fn percent_encoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `QByteArray::toBase64()`: the standard alphabet with padding.
pub(crate) fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(to_int(" 36 "), Some(36));
        assert_eq!(to_int("+3"), Some(3));
        assert_eq!(to_int("3x"), None);
        assert_eq!(to_int("99999999999"), None);
        assert_eq!(percent_encoded("ż a-~"), "%C5%BC%20a-~");
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"a"), "YQ==");
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(b"abc"), "YWJj");
        assert_eq!(base64("jan:tajne".as_bytes()), "amFuOnRham5l");
    }
}
