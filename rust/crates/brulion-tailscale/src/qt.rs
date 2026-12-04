//! The few `QString`/`QByteArray` behaviours the module relies on, as Qt 6.12 has them (each
//! checked against the Qt oracle, `rust/tools/qt-oracle`).

/// Qt's `ascii_isspace`: space, `\t`, `\n`, `\v`, `\f`, `\r`.
pub(crate) fn ascii_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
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

/// `QString::toLower()`: each character's own lower case, without context (Σ is always σ, never
/// a final ς, unlike `str::to_lowercase`).
pub(crate) fn lower(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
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

/// `QString::section(sep, 0, 0)`: what comes before the first `sep`.
pub(crate) fn first_section(s: &str, sep: char) -> &str {
    s.split(sep).next().unwrap_or_default()
}

/// `QString::simplified()`: white space (`QChar::isSpace`, the same set as Rust's) trimmed and
/// every inner run of it one space.
pub(crate) fn simplified(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A character's simple case folding (`QChar::toCaseFolded`): its lower case, except where
/// Unicode folds otherwise (ſ → s, ς → σ, µ → μ, ϐ → β …) or lowers to more than one character
/// (İ folds to itself).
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

/// `QString::contains(needle, Qt::CaseInsensitive)`.
pub(crate) fn contains_ignoring_case(haystack: &str, needle: &str) -> bool {
    let haystack: String = haystack.chars().map(fold).collect();
    let needle: String = needle.chars().map(fold).collect();
    haystack.contains(&needle)
}

/// Qt's `qstrntoull`: an unsigned number at the start of `s` in `base` (0: by its prefix —
/// `0x` hex, `0b` binary, `0` octal, else decimal) after ASCII white space and an optional `+`;
/// its value and how many bytes it took, `None` when there is none or it overflows.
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

/// `QByteArray::toLongLong()` (base 10): ASCII white space around, an optional sign, digits; a
/// NUL ends the text.
pub(crate) fn bytes_to_i64(s: &[u8]) -> Option<i64> {
    let mut p = 0;
    while p < s.len() && ascii_space(s[p]) {
        p += 1;
    }
    let negative = p < s.len() && s[p] == b'-';
    if negative || (p < s.len() && s[p] == b'+') {
        p += 1;
    }
    if p >= s.len() || !s[p].is_ascii_digit() {
        return None;
    }
    let start = p;
    while p < s.len() && s[p].is_ascii_digit() {
        p += 1;
    }
    let digits = std::str::from_utf8(&s[start..p]).ok()?;
    let magnitude: u64 = digits.parse().ok()?;
    let value = if negative {
        0i64.checked_sub_unsigned(magnitude)?
    } else {
        i64::try_from(magnitude).ok()?
    };
    // (Trailing white space is allowed, then the end or a NUL.)
    while p < s.len() && ascii_space(s[p]) {
        p += 1;
    }
    (p >= s.len() || s[p] == 0).then_some(value)
}

/// `QString::toLongLong()`: as [`bytes_to_i64`]; anything that is not ASCII fails.
pub(crate) fn string_to_i64(s: &str) -> Option<i64> {
    if !s.is_ascii() {
        return None;
    }
    bytes_to_i64(s.as_bytes())
}

/// A value as `QUrlQuery::addQueryItem()` takes it and `toString(QUrl::FullyEncoded)` writes it:
/// when every `%` already starts an escape, the escapes stay (upper-case, an unreserved
/// character's decoded); else every `%` is a character. Control characters, space,
/// `"#%&<=>\^`{|}`, DEL and everything beyond ASCII (as UTF-8) are escaped.
pub(crate) fn encode_query_value(value: &str) -> String {
    let bytes = value.as_bytes();
    let hex = |c: u8| c.is_ascii_hexdigit();
    let encoded = bytes
        .iter()
        .enumerate()
        .filter(|&(_, &c)| c == b'%')
        .all(|(i, _)| {
            bytes.get(i + 1).is_some_and(|&c| hex(c)) && bytes.get(i + 2).is_some_and(|&c| hex(c))
        });
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'%' && encoded {
            let byte = u8::from_str_radix(
                std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("00"),
                16,
            )
            .unwrap_or(0);
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                out.push(char::from(byte));
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
            i += 3;
            continue;
        }
        let escape = !(0x20..0x7f).contains(&c)
            || matches!(
                c,
                b' ' | b'"'
                    | b'#'
                    | b'%'
                    | b'&'
                    | b'<'
                    | b'='
                    | b'>'
                    | b'\\'
                    | b'^'
                    | b'`'
                    | b'{'
                    | b'|'
                    | b'}'
            );
        if escape {
            out.push_str(&format!("%{c:02X}"));
        } else {
            out.push(char::from(c));
        }
        i += 1;
    }
    out
}
