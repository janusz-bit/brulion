//! The `QString`/`QUrlQuery` behaviours only this module uses, as Qt 6.12 has them (checked against
//! the Qt oracle, `rust/tools/qt-oracle`); the ones it shares with the other ports are
//! `brulion-qt`'s and `brulion-util`'s.

/// `QString::section(sep, 0, 0)`: what comes before the first `sep`.
pub(crate) fn first_section(s: &str, sep: char) -> &str {
    s.split(sep).next().unwrap_or_default()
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
