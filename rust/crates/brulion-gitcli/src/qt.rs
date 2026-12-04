//! The `QString`/`QByteArray`/`QUrl`/`QDir` behaviours the parsers rely on, as Qt 6.12 has them
//! (the differential test `tests/qt_oracle.rs` runs them through the C++ module).

/// `QString::fromUtf8()`: a leading byte order mark dropped, and every byte that is no part of
/// a whole, valid character one U+FFFD (Qt's decoder gives up on one byte at a time: "\xe2\x82"
/// cut short is two, where `String::from_utf8_lossy` writes one).
pub(crate) fn text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        out.extend(std::iter::repeat_n('\u{fffd}', chunk.invalid().len()));
    }
    out
}

/// `QString::fromLatin1()`.
pub(crate) fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

/// Qt's `ascii_isspace`: space, `\t`, `\n`, `\v`, `\f`, `\r`.
pub(crate) fn ascii_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
}

/// Qt's `qstrntoull`: an unsigned number at the start of `s` in `base` (0: by its prefix —
/// `0x` hex, `0b` binary, `0` octal, else decimal; `0x`/`0b` also taken when `base` is 16/2)
/// after ASCII white space and an optional `+`; its value and how many bytes it took, `None`
/// when there is none or it overflows.
pub(crate) fn strntoull(s: &[u8], base: u32) -> Option<(u64, usize)> {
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

/// `QIPAddressUtils::parseIp4()` (QUrl's and QHostAddress's): one to four parts, each decimal,
/// octal (0…) or hex (0x…), as `inet_aton` reads them ("1" is 0.0.0.1, "0x7f.1" 127.0.0.1).
pub(crate) fn parse_ip4(text: &str) -> Option<u32> {
    if text.bytes().any(|b| b >= 0x7f) {
        return None;
    }
    // (A C string: a NUL ends it.)
    let mut buffer = text.as_bytes().to_vec();
    if let Some(nul) = buffer.iter().position(|&b| b == 0) {
        buffer.truncate(nul);
    }
    buffer.push(0);
    let stop = buffer.len() - 1;
    let mut at = 0;
    let mut address: u32 = 0;
    let mut dot_count = 0;
    while dot_count < 4 {
        let (ll, used) = strntoull(&buffer[at..stop], 0)?;
        let x = u32::try_from(ll).ok()?;
        let next = buffer[at + used];
        if next == b'.' || dot_count == 3 {
            if x & !0xff != 0 {
                return None;
            }
            address <<= 8;
        } else if dot_count == 2 {
            if x & !0xffff != 0 {
                return None;
            }
            address <<= 16;
        } else if dot_count == 1 {
            if x & !0xff_ffff != 0 {
                return None;
            }
            address <<= 24;
        }
        address |= x;
        if dot_count == 3 || next == 0 {
            return (next == 0).then_some(address);
        }
        if next != b'.' {
            return None;
        }
        dot_count += 1;
        at += used + 1;
    }
    None
}

/// What may follow a number `QByteArray` reads: ASCII white space, then the end or a NUL.
fn only_space_after(s: &[u8], mut p: usize) -> bool {
    while p < s.len() && ascii_space(s[p]) {
        p += 1;
    }
    p >= s.len() || s[p] == 0
}

/// `QByteArrayView::toUInt(&ok, base)`.
pub(crate) fn bytes_to_u32(s: &[u8], base: u32) -> Option<u32> {
    let (value, used) = strntoull(s, base)?;
    if !only_space_after(s, used) {
        return None;
    }
    u32::try_from(value).ok()
}

/// `QByteArrayView::toLongLong(&ok)` (base 10): ASCII white space around, an optional sign,
/// digits; a NUL ends the text.
pub(crate) fn bytes_to_i64(s: &[u8]) -> Option<i64> {
    let mut p = 0;
    while p < s.len() && ascii_space(s[p]) {
        p += 1;
    }
    let negative = p < s.len() && s[p] == b'-';
    if negative || (p < s.len() && s[p] == b'+') {
        p += 1;
    }
    let (magnitude, used) = strntoull(&s[p..], 10)?;
    // (strntoull would take white space or a second sign after the first one: not here.)
    if !s[p].is_ascii_digit() {
        return None;
    }
    let value = if negative {
        0i64.checked_sub_unsigned(magnitude)?
    } else {
        i64::try_from(magnitude).ok()?
    };
    only_space_after(s, p + used).then_some(value)
}

/// `QByteArrayView::toInt(&ok)`.
pub(crate) fn bytes_to_i32(s: &[u8]) -> Option<i32> {
    bytes_to_i64(s).and_then(|v| i32::try_from(v).ok())
}

/// `QString::toInt(&ok)`: as [`bytes_to_i32`] on ASCII text; anything else fails.
pub(crate) fn string_to_i32(s: &str) -> Option<i32> {
    if !s.is_ascii() {
        return None;
    }
    bytes_to_i32(s.as_bytes())
}

/// The number of UTF-16 code units (`QString::size()`).
pub(crate) fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// `QString::left(n)`: the first `n` UTF-16 code units. A surrogate pair the cut would split is
/// left out (Qt keeps its high half alone, which a `String` cannot hold).
pub(crate) fn left_utf16(s: &str, n: usize) -> &str {
    let mut units = 0;
    for (at, c) in s.char_indices() {
        units += c.len_utf16();
        if units > n {
            return &s[..at];
        }
    }
    s
}

/// `QString::toLower()`: each character's own lower case, without context (Σ is always σ).
pub(crate) fn lower(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
}

/// `QString::simplified()`: white space (`QChar::isSpace`, the same set as Rust's) trimmed and
/// every inner run of it one space.
pub(crate) fn simplified(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A character's simple case folding (`QChar::toCaseFolded`): its lower case, except where
/// Unicode folds otherwise (ſ → s, ς → σ, µ → μ …) or lowers to more than one character (İ
/// folds to itself).
fn fold(c: char) -> char {
    match c {
        'ſ' => 's',
        'ς' => 'σ',
        'µ' => 'μ',
        '\u{345}' | '\u{1fbe}' => 'ι',
        'ϐ' => 'β',
        'ϑ' => 'θ',
        'ϕ' => 'φ',
        'ϖ' => 'π',
        'ϰ' => 'κ',
        'ϱ' => 'ρ',
        'ϵ' => 'ε',
        'ẛ' => 'ṡ',
        'ẞ' => 'ß',
        _ => {
            let mut lowered = c.to_lowercase();
            match (lowered.next(), lowered.next()) {
                (Some(l), None) => l,
                _ => c,
            }
        }
    }
}

/// `QString::compare(a, b, Qt::CaseInsensitive) == 0`.
pub(crate) fn equal_ignoring_case(a: &str, b: &str) -> bool {
    a.chars().map(fold).eq(b.chars().map(fold))
}

/// `QString::startsWith(prefix, Qt::CaseInsensitive)` (simple case folding keeps a character in
/// or out of the BMP, so characters stand for UTF-16 units here).
pub(crate) fn starts_with_ignoring_case(s: &str, prefix: &str) -> bool {
    let mut chars = s.chars();
    prefix
        .chars()
        .all(|p| chars.next().is_some_and(|c| fold(c) == fold(p)))
}

/// `QString::endsWith(suffix, Qt::CaseInsensitive)`.
pub(crate) fn ends_with_ignoring_case(s: &str, suffix: &str) -> bool {
    let mut chars = s.chars().rev();
    suffix
        .chars()
        .rev()
        .all(|p| chars.next().is_some_and(|c| fold(c) == fold(p)))
}

/// What `s` is without `suffix` when it ends with it ignoring case.
pub(crate) fn strip_suffix_ignoring_case<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    if !ends_with_ignoring_case(s, suffix) {
        return None;
    }
    let count = suffix.chars().count();
    let cut = s
        .char_indices()
        .rev()
        .nth(count - 1)
        .map_or(0, |(at, _)| at);
    Some(&s[..cut])
}

/// `QUrl::toPercentEncoding(s, "-._~")` read back as text: every byte of the UTF-8 but ASCII
/// letters, digits and `-._~` as `%XX` (upper-case).
pub(crate) fn percent_encoded(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `QUrl::fromPercentEncoding(s.toUtf8())`: a `%` with two characters after it is the byte they
/// make — not checked ("GIGO", Qt says: a character that is no hex digit counts as -1, so "%zz"
/// is 0xFF) —, the bytes read as `QString::fromUtf8()` reads them.
pub(crate) fn percent_decoded(s: &str) -> String {
    let b = s.as_bytes();
    let hex = |c: u8| char::from(c).to_digit(16).map_or(-1, |d| d as i32);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let (high, low) = (hex(b[i + 1]), hex(b[i + 2]));
            out.push(((high << 4) as u8) | (low as u8));
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    text(&out)
}

/// `QDir::cleanPath()` on Linux and Android (`qt_normalizePathSegments` for local paths, then
/// the trailing '/' cut): repeated separators one, "." parts gone, ".." taking the part before
/// it (kept where nothing is left to take: "a/../.." is "..", "/.." is "/..").
pub(crate) fn clean_path(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let mut buf: Vec<char> = path.chars().collect();
    normalize_segments(&mut buf);
    if buf.len() > 1 && buf.last() == Some(&'/') {
        buf.pop();
    }
    buf.into_iter().collect()
}

/// Where the first "." or ".." part or "//" starts (Qt's `findStartOfNonNormalizedPath`).
fn non_normalized_start(buf: &[char], mut i: usize) -> usize {
    let n = buf.len();
    let mut last_was_slash = true;
    while i < n {
        if last_was_slash && buf[i] == '.' {
            if i + 1 == n || buf[i + 1] == '/' {
                break;
            }
            if buf[i + 1] == '.' && (i + 2 == n || buf[i + 2] == '/') {
                break;
            }
        }
        if last_was_slash && buf[i] == '/' && i > 0 {
            return i - 1;
        }
        last_was_slash = buf[i] == '/';
        i += 1;
    }
    i
}

/// Qt's `qt_normalizePathSegments` for a local path (not a URL's), in place.
fn normalize_segments(buf: &mut Vec<char>) {
    #[derive(PartialEq)]
    enum Segment {
        Other,
        Dot,
        DotDot,
    }
    let prefix = usize::from(buf.first() == Some(&'/'));
    let end = buf.len();
    let i = non_normalized_start(buf, prefix);
    if i == end {
        return;
    }
    // (Past the end reads as the NUL after a QString's characters.)
    let at = |buf: &Vec<char>, k: usize| buf.get(k).copied().unwrap_or('\0');
    let mut start = prefix;
    let (mut out, mut inp) = (i, i);
    let mut first = true;
    while first || inp < end {
        first = false;
        if at(buf, inp) == '/' {
            buf[out] = '/';
            out += 1;
            inp += 1;
            while inp < end && buf[inp] == '/' {
                inp += 1;
            }
        }
        let mut segment = Segment::Other;
        if at(buf, inp) == '.' {
            if inp + 1 == end || at(buf, inp + 1) == '/' {
                segment = Segment::Dot;
            } else if at(buf, inp + 1) == '.' && (inp + 2 == end || at(buf, inp + 2) == '/') {
                segment = Segment::DotDot;
            }
        }
        if segment == Segment::Other {
            while inp < end && buf[inp] != '/' {
                buf[out] = buf[inp];
                out += 1;
                inp += 1;
            }
            continue;
        }
        if segment == Segment::DotDot {
            if out == start {
                // Nothing to go up from: "re-root" after this "..".
                buf[out] = '.';
                buf[out + 1] = '.';
                out += 2;
                if inp + 2 != end {
                    buf[out] = '/';
                    out += 1;
                    inp += 1;
                }
                start = out;
                inp += 2;
                continue;
            }
            if out > start {
                out -= 1;
            }
            while out > start && buf[out - 1] != '/' {
                out -= 1;
            }
            inp += 2;
        } else {
            inp += 1;
        }
        if inp != end && out > start && buf[out - 1] == '/' {
            out -= 1;
        }
        if out == start {
            if inp != end && buf[inp] == '/' {
                inp += 1;
            }
            while prefix == 0 && inp != end && buf[inp] == '/' {
                inp += 1;
            }
        }
    }
    buf.truncate(out);
    if buf.is_empty() {
        buf.push('.');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(bytes_to_i32(b"12"), Some(12));
        assert_eq!(bytes_to_i32(b" +3 "), Some(3));
        assert_eq!(bytes_to_i32(b"-1"), Some(-1));
        assert_eq!(bytes_to_i32(b"+-1"), None);
        assert_eq!(bytes_to_i32(b"- 1"), None);
        assert_eq!(bytes_to_i32(b"2147483648"), None);
        assert_eq!(bytes_to_i32(b"1x"), None);
        assert_eq!(bytes_to_i32(b""), None);
        assert_eq!(bytes_to_u32(b"100644", 8), Some(0o100644));
        assert_eq!(bytes_to_u32(b"1o0644", 8), None);
        assert_eq!(bytes_to_u32(b"0x10", 8), None);
        assert_eq!(bytes_to_u32(b"8", 8), None);
        assert_eq!(bytes_to_i64(b"1700000000"), Some(1_700_000_000));
    }

    #[test]
    fn case_and_paths() {
        assert!(starts_with_ignoring_case("HTTPS://x", "https://"));
        assert!(starts_with_ignoring_case("httpſ://x", "https://"));
        assert!(!starts_with_ignoring_case("http", "https"));
        assert_eq!(strip_suffix_ignoring_case("Repo.GIT", ".git"), Some("Repo"));
        assert_eq!(strip_suffix_ignoring_case("żółw.git", ".git"), Some("żółw"));
        assert_eq!(strip_suffix_ignoring_case("git", ".git"), None);
        assert_eq!(clean_path("/a//b/./c/../d/"), "/a/b/d");
        assert_eq!(clean_path("/../a"), "/../a");
        assert_eq!(clean_path("./a//b/"), "a/b");
        assert_eq!(clean_path("."), ".");
        assert_eq!(clean_path("a/.."), ".");
        assert_eq!(clean_path("a/../.."), "..");
        assert_eq!(percent_encoded("zespół a"), "zesp%C3%B3%C5%82%20a");
        assert_eq!(percent_decoded("%C5%BC%c3%b3%"), "żó%");
        assert_eq!(percent_decoded("a%zz%4"), "a\u{fffd}%4");
        assert_eq!(percent_decoded("%EF%BB%BFx"), "x");
    }
}
