//! Decoding text files of unknown origin (imports, files shared from other apps): UTF-8 with or
//! without a BOM, UTF-16 with a BOM, else 8-bit Windows text — windows-1250 when Polish letters
//! dominate, otherwise windows-1252. Never fails: every byte sequence gives some text.

/// windows-1252 bytes 0x80–0x9F (0xA0–0xFF are Latin-1); undefined bytes keep their C1 code.
const CP1252_C1: [u16; 32] = [
    0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
    0x0152, 0x008D, 0x017D, 0x008F, 0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
    0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x009D, 0x017E, 0x0178,
];

/// windows-1250 bytes 0x80–0xFF.
const CP1250_HIGH: [u16; 128] = [
    0x20AC, 0x0081, 0x201A, 0x0083, 0x201E, 0x2026, 0x2020, 0x2021, 0x0088, 0x2030, 0x0160, 0x2039,
    0x015A, 0x0164, 0x017D, 0x0179, 0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
    0x0098, 0x2122, 0x0161, 0x203A, 0x015B, 0x0165, 0x017E, 0x017A, 0x00A0, 0x02C7, 0x02D8, 0x0141,
    0x00A4, 0x0104, 0x00A6, 0x00A7, 0x00A8, 0x00A9, 0x015E, 0x00AB, 0x00AC, 0x00AD, 0x00AE, 0x017B,
    0x00B0, 0x00B1, 0x02DB, 0x0142, 0x00B4, 0x00B5, 0x00B6, 0x00B7, 0x00B8, 0x0105, 0x015F, 0x00BB,
    0x013D, 0x02DD, 0x013E, 0x017C, 0x0154, 0x00C1, 0x00C2, 0x0102, 0x00C4, 0x0139, 0x0106, 0x00C7,
    0x010C, 0x00C9, 0x0118, 0x00CB, 0x011A, 0x00CD, 0x00CE, 0x010E, 0x0110, 0x0143, 0x0147, 0x00D3,
    0x00D4, 0x0150, 0x00D6, 0x00D7, 0x0158, 0x016E, 0x00DA, 0x0170, 0x00DC, 0x00DD, 0x0162, 0x00DF,
    0x0155, 0x00E1, 0x00E2, 0x0103, 0x00E4, 0x013A, 0x0107, 0x00E7, 0x010D, 0x00E9, 0x0119, 0x00EB,
    0x011B, 0x00ED, 0x00EE, 0x010F, 0x0111, 0x0144, 0x0148, 0x00F3, 0x00F4, 0x0151, 0x00F6, 0x00F7,
    0x0159, 0x016F, 0x00FA, 0x0171, 0x00FC, 0x00FD, 0x0163, 0x02D9,
];

/// ISO-8859-2 bytes 0xA0–0xFF (0x80–0x9F are C1 control characters).
const ISO8859_2_HIGH: [u16; 96] = [
    0x00A0, 0x0104, 0x02D8, 0x0141, 0x00A4, 0x013D, 0x015A, 0x00A7, 0x00A8, 0x0160, 0x015E, 0x0164,
    0x0179, 0x00AD, 0x017D, 0x017B, 0x00B0, 0x0105, 0x02DB, 0x0142, 0x00B4, 0x013E, 0x015B, 0x02C7,
    0x00B8, 0x0161, 0x015F, 0x0165, 0x017A, 0x02DD, 0x017E, 0x017C, 0x0154, 0x00C1, 0x00C2, 0x0102,
    0x00C4, 0x0139, 0x0106, 0x00C7, 0x010C, 0x00C9, 0x0118, 0x00CB, 0x011A, 0x00CD, 0x00CE, 0x010E,
    0x0110, 0x0143, 0x0147, 0x00D3, 0x00D4, 0x0150, 0x00D6, 0x00D7, 0x0158, 0x016E, 0x00DA, 0x0170,
    0x00DC, 0x00DD, 0x0162, 0x00DF, 0x0155, 0x00E1, 0x00E2, 0x0103, 0x00E4, 0x013A, 0x0107, 0x00E7,
    0x010D, 0x00E9, 0x0119, 0x00EB, 0x011B, 0x00ED, 0x00EE, 0x010F, 0x0111, 0x0144, 0x0148, 0x00F3,
    0x00F4, 0x0151, 0x00F6, 0x00F7, 0x0159, 0x016F, 0x00FA, 0x0171, 0x00FC, 0x00FD, 0x0163, 0x02D9,
];

/// Votes of a byte for windows-1250 against windows-1252: +1 for Polish letters that are rare
/// symbols in windows-1252 (ą ł ś ź Ś Ź Ą Ż), -1 for Western letters windows-1250 lacks.
fn cp1250_vote(b: u8) -> i64 {
    match b {
        0xB9 | 0xB3 | 0x9C | 0x9F | 0x8C | 0x8F | 0xA5 | 0xAF => 1,
        0xC0 | 0xC3 | 0xC5 | 0xC8 | 0xCC | 0xD2 | 0xD5 | 0xD8 | 0xD9 | 0xE0 | 0xE3 | 0xE5
        | 0xE8 | 0xEC | 0xF2 | 0xF5 | 0xF8 | 0xF9 => -1,
        _ => 0,
    }
}

/// Does 8-bit text look like windows-1250 rather than windows-1252 (more votes for it)?
fn looks_like_cp1250(data: &[u8]) -> bool {
    data.iter().map(|&b| cp1250_vote(b)).sum::<i64>() > 0
}

#[derive(Clone, Copy)]
enum Legacy {
    Cp1250,
    Cp1252,
    Iso8859_2,
}

fn decode_legacy_as(data: &[u8], kind: Legacy) -> String {
    data.iter()
        .map(|&b| {
            let unit = if b < 0x80 {
                u16::from(b)
            } else {
                match kind {
                    Legacy::Cp1250 => CP1250_HIGH[usize::from(b - 0x80)],
                    Legacy::Cp1252 if b < 0xA0 => CP1252_C1[usize::from(b - 0x80)],
                    Legacy::Cp1252 => u16::from(b),
                    Legacy::Iso8859_2 if b < 0xA0 => u16::from(b),
                    Legacy::Iso8859_2 => ISO8859_2_HIGH[usize::from(b - 0xA0)],
                }
            };
            char::from_u32(u32::from(unit)).unwrap_or('\u{FFFD}')
        })
        .collect()
}

/// UTF-8 as Qt's decoder reads it: one byte order mark at the start skipped, one U+FFFD for
/// every byte of an invalid or cut sequence ("\xE2\x82A" → "\u{FFFD}\u{FFFD}A").
fn decode_utf8_qt(data: &[u8]) -> String {
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    let mut out = String::with_capacity(data.len());
    let mut rest = data;
    loop {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                out.push_str(s);
                return out;
            }
            Err(e) => {
                let (valid, bad) = rest.split_at(e.valid_up_to());
                out.push_str(std::str::from_utf8(valid).unwrap_or_default());
                out.push('\u{FFFD}');
                rest = &bad[1..];
            }
        }
    }
}

/// UTF-16 as Qt's decoder reads it: one byte order mark at the start skipped, a cut last byte
/// becomes U+FFFD; a lone surrogate (which Qt keeps) becomes U+FFFD.
fn decode_utf16_qt(data: &[u8], little_endian: bool) -> String {
    let units = data.as_chunks::<2>().0.iter().map(|p| {
        if little_endian {
            u16::from_le_bytes([p[0], p[1]])
        } else {
            u16::from_be_bytes([p[0], p[1]])
        }
    });
    let mut out: String = char::decode_utf16(units.skip_while({
        let mut first = true;
        move |&u| std::mem::take(&mut first) && u == 0xFEFF
    }))
    .map(|r| r.unwrap_or('\u{FFFD}'))
    .collect();
    if data.len() % 2 == 1 {
        out.push('\u{FFFD}');
    }
    out
}

/// Text of a file: UTF-8 (BOM skipped), UTF-16 LE/BE with BOM (BOM skipped), else 8-bit Windows
/// text (windows-1250 when it looks Polish, else windows-1252). Line endings are kept.
pub fn decode_text(data: &[u8]) -> String {
    if let Some(rest) = data.strip_prefix(b"\xEF\xBB\xBF") {
        return decode_utf8_qt(rest);
    }
    if let Some(rest) = data.strip_prefix(b"\xFF\xFE") {
        return decode_utf16_qt(rest, true);
    }
    if let Some(rest) = data.strip_prefix(b"\xFE\xFF") {
        return decode_utf16_qt(rest, false);
    }
    match std::str::from_utf8(data) {
        Ok(text) => text.to_string(),
        Err(_) => decode_legacy_as(
            data,
            if looks_like_cp1250(data) {
                Legacy::Cp1250
            } else {
                Legacy::Cp1252
            },
        ),
    }
}

/// The encodings a user can choose for an imported text (the CSV import's mapping).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextEncoding {
    Utf8,
    Utf16Le,
    Utf16Be,
    /// Polish (Central European) Windows, old Excel exports.
    Windows1250,
    /// Western Windows.
    Windows1252,
    /// Latin-2 (old Unix and web exports).
    Iso8859_2,
}

/// What [`detect_encoding`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DetectedEncoding {
    pub encoding: TextEncoding,
    /// A byte order mark starts the data.
    pub bom: bool,
}

/// Bytes looked at by [`detect_encoding`].
const DETECT_BYTES: usize = 64 * 1024;

/// UTF-16 without a BOM: in mostly ASCII text every second byte is zero.
fn utf16_without_bom(head: &[u8]) -> Option<TextEncoding> {
    let pairs = head.len() / 2;
    if pairs < 2 {
        return None;
    }
    let (mut even_zeros, mut odd_zeros) = (0, 0);
    for pair in head.as_chunks::<2>().0 {
        even_zeros += usize::from(pair[0] == 0);
        odd_zeros += usize::from(pair[1] == 0);
    }
    // Text in UTF-8 or an 8-bit code page has no zero bytes at all.
    if odd_zeros * 10 >= pairs * 4 && even_zeros * 20 < pairs {
        return Some(TextEncoding::Utf16Le);
    }
    if even_zeros * 10 >= pairs * 4 && odd_zeros * 20 < pairs {
        return Some(TextEncoding::Utf16Be);
    }
    None
}

/// The encoding of `data` (looks at the first 64 KiB): a BOM decides; UTF-16 without a BOM by
/// its zero bytes; valid UTF-8; else 8-bit text — ISO-8859-2 when its Polish letters outnumber
/// windows-1250's and no byte 0x80–0x9F occurs, windows-1250 when it looks Polish, else
/// windows-1252.
pub fn detect_encoding(data: &[u8]) -> DetectedEncoding {
    let found = |encoding, bom| DetectedEncoding { encoding, bom };
    if data.starts_with(b"\xEF\xBB\xBF") {
        return found(TextEncoding::Utf8, true);
    }
    if data.starts_with(b"\xFF\xFE") {
        return found(TextEncoding::Utf16Le, true);
    }
    if data.starts_with(b"\xFE\xFF") {
        return found(TextEncoding::Utf16Be, true);
    }
    let head = &data[..data.len().min(DETECT_BYTES)];
    if let Some(utf16) = utf16_without_bom(head) {
        return found(utf16, false);
    }
    // A cut in the middle of a character at the end of the sample is no error.
    let mut sample = head;
    if head.len() < data.len() {
        let mut end = head.len();
        let mut back = 0;
        while back < 3 && end > 0 && head[end - 1] & 0xC0 == 0x80 {
            end -= 1;
            back += 1;
        }
        if end > 0 && head[end - 1] >= 0xC0 {
            end -= 1;
        }
        sample = &head[..end];
    }
    if std::str::from_utf8(sample).is_ok() {
        return found(TextEncoding::Utf8, false);
    }
    // ISO-8859-2 against windows-1250: their Polish letters ą ś ź (Ą Ś Ź) sit at different bytes,
    // and ISO-8859-2 has control characters where windows-1250 has ś, ź, Ś, Ź, „ ” – …
    let (mut iso, mut cp, mut c1) = (0, 0, false);
    for &b in sample {
        c1 |= (0x80..0xA0).contains(&b);
        match b {
            0xB1 | 0xB6 | 0xBC | 0xA1 | 0xA6 | 0xAC => iso += 1,
            0xB9 | 0x9C | 0x9F | 0xA5 | 0x8C | 0x8F => cp += 1,
            _ => {}
        }
    }
    if !c1 && iso > cp {
        return found(TextEncoding::Iso8859_2, false);
    }
    found(
        if looks_like_cp1250(sample) {
            TextEncoding::Windows1250
        } else {
            TextEncoding::Windows1252
        },
        false,
    )
}

/// `data` decoded as `encoding` (a BOM of that encoding skipped). Invalid UTF-8 / UTF-16 gives
/// U+FFFD for the bad bytes; never fails.
pub fn decode_text_as(data: &[u8], encoding: TextEncoding) -> String {
    match encoding {
        TextEncoding::Utf8 => decode_utf8_qt(data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data)),
        TextEncoding::Utf16Le => {
            decode_utf16_qt(data.strip_prefix(b"\xFF\xFE").unwrap_or(data), true)
        }
        TextEncoding::Utf16Be => {
            decode_utf16_qt(data.strip_prefix(b"\xFE\xFF").unwrap_or(data), false)
        }
        TextEncoding::Windows1250 => decode_legacy_as(data, Legacy::Cp1250),
        TextEncoding::Windows1252 => decode_legacy_as(data, Legacy::Cp1252),
        TextEncoding::Iso8859_2 => decode_legacy_as(data, Legacy::Iso8859_2),
    }
}

/// "utf-8", "utf-16le", "utf-16be", "windows-1250", "windows-1252", "iso-8859-2".
pub fn encoding_name(encoding: TextEncoding) -> &'static str {
    match encoding {
        TextEncoding::Utf8 => "utf-8",
        TextEncoding::Utf16Le => "utf-16le",
        TextEncoding::Utf16Be => "utf-16be",
        TextEncoding::Windows1250 => "windows-1250",
        TextEncoding::Windows1252 => "windows-1252",
        TextEncoding::Iso8859_2 => "iso-8859-2",
    }
}

/// The encoding a name means (case-insensitive, also "utf8", "cp1250", "latin2", "iso8859-2");
/// None when unknown.
pub fn encoding_from_name(name: &str) -> Option<TextEncoding> {
    let n: String = brulion_util::unicode::to_lower(name.trim())
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | ' '))
        .collect();
    Some(match n.as_str() {
        "utf8" => TextEncoding::Utf8,
        "utf16le" | "utf16" | "unicode" => TextEncoding::Utf16Le,
        "utf16be" => TextEncoding::Utf16Be,
        "windows1250" | "cp1250" | "win1250" => TextEncoding::Windows1250,
        "windows1252" | "cp1252" | "win1252" | "latin1" | "iso88591" => TextEncoding::Windows1252,
        "iso88592" | "latin2" | "l2" => TextEncoding::Iso8859_2,
        _ => return None,
    })
}
