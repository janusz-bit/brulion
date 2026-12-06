//! `QString`'s conversions from and to bytes, `simplified()`, and the comparisons that ignore
//! letter case (on [`brulion_util::unicode::case_fold_char`], Qt's simple case folding).

use brulion_util::unicode::case_fold_char;

/// `QString::toHtmlEscaped()`: `<`, `>`, `&` and `"` as entities (the apostrophe stays).
pub fn to_html_escaped(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains(['&', '<', '>', '"']) {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    std::borrow::Cow::Owned(out)
}

/// `QString::fromUtf8()`: a leading byte order mark dropped, and every byte that is no part of a
/// whole, valid character one U+FFFD (Qt's decoder gives up on one byte at a time: "\xe2\x82" cut
/// short is two, where `String::from_utf8_lossy` writes one).
pub fn from_utf8(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        out.extend(std::iter::repeat_n('\u{fffd}', chunk.invalid().len()));
    }
    out
}

/// `QString::fromLatin1()`: every byte the character of its value.
pub fn from_latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

/// `QString::toLatin1()`: every UTF-16 unit below 256 that byte, any other `?` (a character
/// beyond the BMP is two units, so two `?`). The number parsers of `QString` read this.
pub fn to_latin1(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        match u8::try_from(u32::from(c)) {
            Ok(b) => out.push(b),
            Err(_) => out.extend(std::iter::repeat_n(b'?', c.len_utf16())),
        }
    }
    out
}

/// [`to_latin1`] of UTF-16 units (a lone surrogate is `?` too).
pub fn utf16_to_latin1(units: &[u16]) -> Vec<u8> {
    units
        .iter()
        .map(|&u| u8::try_from(u).unwrap_or(b'?'))
        .collect()
}

/// `QString::left(n)`: the first `n` UTF-16 code units. A surrogate pair the cut would split is
/// left out (Qt keeps its high half alone, which a `str` cannot hold).
pub fn left(s: &str, n: usize) -> &str {
    &s[..brulion_util::strings::cut_length(s, n)]
}

/// `QString::simplified()`: white space (`QChar::isSpace`, the same set as Rust's
/// `char::is_whitespace`) trimmed at both ends and every run of it inside one space.
pub fn simplified(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for word in s.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// `QString::compare(a, b, Qt::CaseInsensitive) == 0` (as
/// [`brulion_util::unicode::eq_ignore_case`]).
pub fn eq_ignoring_case(a: &str, b: &str) -> bool {
    brulion_util::unicode::eq_ignore_case(a, b)
}

/// `QString::startsWith(prefix, Qt::CaseInsensitive)`. Simple case folding keeps a character in
/// or out of the BMP, so comparing characters is comparing Qt's UTF-16 units.
pub fn starts_with_ignoring_case(s: &str, prefix: &str) -> bool {
    let mut chars = s.chars();
    prefix.chars().all(|p| {
        chars
            .next()
            .is_some_and(|c| case_fold_char(c) == case_fold_char(p))
    })
}

/// `QString::endsWith(suffix, Qt::CaseInsensitive)`.
pub fn ends_with_ignoring_case(s: &str, suffix: &str) -> bool {
    let mut chars = s.chars().rev();
    suffix.chars().rev().all(|p| {
        chars
            .next()
            .is_some_and(|c| case_fold_char(c) == case_fold_char(p))
    })
}

/// `s` without `suffix` when it ends with it, letter case aside ([`ends_with_ignoring_case`]);
/// `None` when it does not.
pub fn strip_suffix_ignoring_case<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    if !ends_with_ignoring_case(s, suffix) {
        return None;
    }
    let mut end = s.len();
    for _ in suffix.chars() {
        end -= s[..end].chars().next_back().map_or(0, char::len_utf8);
    }
    Some(&s[..end])
}

/// `QString::contains(needle, Qt::CaseInsensitive)`.
pub fn contains_ignoring_case(haystack: &str, needle: &str) -> bool {
    let haystack: String = haystack.chars().map(case_fold_char).collect();
    let needle: String = needle.chars().map(case_fold_char).collect();
    haystack.contains(&needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_to_text() {
        assert_eq!(from_utf8(b"\xef\xbb\xbfza\xc5\xbc\xc3\xb3"), "zażó");
        assert_eq!(from_utf8(b"\xe2\x82"), "\u{fffd}\u{fffd}");
        assert_eq!(from_utf8(b"a\xffb"), "a\u{fffd}b");
        assert_eq!(from_utf8(b"\xef\xbb\xbf\xef\xbb\xbf"), "\u{feff}");
        assert_eq!(from_latin1(b"\xb3\xf3d\xbf"), "³ód¿");
        assert_eq!(to_latin1("żółw é"), b"?\xf3?w \xe9");
        assert_eq!(to_latin1("😀1"), b"??1");
        assert_eq!(utf16_to_latin1(&[0x31, 0xd800, 0xe9]), b"1?\xe9");
    }

    #[test]
    fn left_in_utf16_units() {
        assert_eq!(left("żółw", 2), "żó");
        assert_eq!(left("a😀b", 2), "a");
        assert_eq!(left("a😀b", 3), "a😀");
        assert_eq!(left("abc", 10), "abc");
        assert_eq!(left("abc", 0), "");
    }

    #[test]
    fn simplified_as_qt() {
        assert_eq!(
            simplified("  zażółć \t\n gęślą\u{a0}jaźń  "),
            "zażółć gęślą jaźń"
        );
        assert_eq!(simplified(" \u{2003} "), "");
        assert_eq!(simplified("a"), "a");
    }

    #[test]
    fn ignoring_case() {
        assert!(eq_ignoring_case("ŻÓŁW", "żółw"));
        assert!(eq_ignoring_case("ᲀ", "в")); // (U+1C80 folds to в: Qt does, Rust's lower case not)
        assert!(!eq_ignoring_case("straße", "STRASSE")); // (simple folding: ß stays)
        assert!(starts_with_ignoring_case("HTTPS://x", "https://"));
        assert!(starts_with_ignoring_case("httpſ://x", "https://"));
        assert!(!starts_with_ignoring_case("http", "https"));
        assert!(ends_with_ignoring_case("Notatka.MD", ".md"));
        assert!(!ends_with_ignoring_case("md", ".md"));
        assert_eq!(strip_suffix_ignoring_case("Repo.GIT", ".git"), Some("Repo"));
        assert_eq!(strip_suffix_ignoring_case("żółw.Git", ".git"), Some("żółw"));
        assert_eq!(strip_suffix_ignoring_case("ŻÓŁW", "ółw"), Some("Ż"));
        assert_eq!(strip_suffix_ignoring_case("git", ".git"), None);
        assert!(contains_ignoring_case("Błąd: NO MATCH found", "no match"));
        assert!(contains_ignoring_case("ŹDŹBŁO", "dźb"));
        assert!(contains_ignoring_case("x", ""));
        assert!(!contains_ignoring_case("", "x"));
    }
}

/// `QByteArray::fromHex(hexEncoded)`: the digits read from the end, two to a byte; what is no
/// hexadecimal digit is skipped, and an odd first digit is a byte of its own (low nibble) — "ABC"
/// is 0x0A 0xBC, "A?B" is 0xAB.
pub fn from_hex(hex: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(hex.len().div_ceil(2));
    let mut low: Option<u8> = None;
    for &c in hex.iter().rev() {
        let Some(digit) = char::from(c).to_digit(16) else {
            continue;
        };
        match low.take() {
            None => low = Some(digit as u8),
            Some(l) => bytes.push(((digit as u8) << 4) | l),
        }
    }
    if let Some(l) = low {
        bytes.push(l);
    }
    bytes.reverse();
    bytes
}

/// `QByteArray::toHex()`: two lower-case digits a byte.
pub fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}
