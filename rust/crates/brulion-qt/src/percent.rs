//! Percent-encoding as `QByteArray::toPercentEncoding()` writes it and `fromPercentEncoding()`
//! reads it (`QUrl::toPercentEncoding()` and `QUrl::fromPercentEncoding()` are these on the text's
//! UTF-8).

/// `QByteArray::toPercentEncoding(exclude, include)`: every byte but the unreserved `A-Z a-z 0-9
/// - . _ ~` and those in `exclude` as `%XX` (upper-case hex); a byte in `include` always is, and
/// so is `%`.
pub fn to_percent_encoding(bytes: &[u8], exclude: &[u8], include: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        let kept = b != b'%'
            && (b.is_ascii_alphanumeric()
                || matches!(b, b'-' | b'.' | b'_' | b'~')
                || exclude.contains(&b))
            && !include.contains(&b);
        if kept {
            out.push(char::from(b));
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.push('%');
            out.push(char::from(HEX[usize::from(b >> 4)]));
            out.push(char::from(HEX[usize::from(b & 15)]));
        }
    }
    out
}

/// `QUrl::toPercentEncoding(text)`: [`to_percent_encoding`] of the UTF-8, nothing excluded or
/// included.
pub fn percent_encoded(text: &str) -> String {
    to_percent_encoding(text.as_bytes(), b"", b"")
}

/// `QByteArray::fromPercentEncoding()`: a `%` with two bytes after it is the byte they make — not
/// checked ("GIGO", Qt says: a byte that is no hex digit counts as −1, so "%zz" is 0xFF) —; a `%`
/// nearer the end stays.
pub fn from_percent_encoding(bytes: &[u8]) -> Vec<u8> {
    let hex = |c: u8| char::from(c).to_digit(16).map_or(-1, |d| d as i32);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let (high, low) = (hex(bytes[i + 1]), hex(bytes[i + 2]));
            out.push(((high << 4) as u8) | (low as u8));
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

/// `QUrl::fromPercentEncoding(text.toUtf8())`: [`from_percent_encoding`], the bytes then read as
/// `QString::fromUtf8()` reads them ([`crate::from_utf8`]).
pub fn percent_decoded(text: &str) -> String {
    crate::from_utf8(&from_percent_encoding(text.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_qt() {
        assert_eq!(percent_encoded("zespół a-~"), "zesp%C3%B3%C5%82%20a-~");
        assert_eq!(percent_encoded("100%"), "100%25");
        assert_eq!(to_percent_encoding(b"a/b c%", b"/%", b"a"), "%61/b%20c%25");
        assert_eq!(percent_decoded("%C5%BC%c3%b3%"), "żó%");
        assert_eq!(percent_decoded("a%zz%4"), "a\u{fffd}%4");
        assert_eq!(percent_decoded("%EF%BB%BFx"), "x");
        assert_eq!(from_percent_encoding(b"%4"), b"%4");
        assert_eq!(from_percent_encoding(b"%41%"), b"A%");
        assert_eq!(from_percent_encoding(b"%g1"), vec![0xf1]);
    }
}
