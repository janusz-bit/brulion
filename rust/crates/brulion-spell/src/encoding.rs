//! The character encodings of Hunspell dictionaries (C++ `spell/dictencoding.h`; the `SET` line
//! of a .aff file): Hunspell compares bytes in the dictionary's own encoding. The Polish
//! dictionary is ISO8859-2, the English ones UTF-8 or ISO8859-1.

#[derive(Clone, Copy, PartialEq, Eq)]
enum Encoding {
    Unknown,
    Utf8,
    Latin1,
    Latin2,
    Latin9,
}

/// ISO8859-2 bytes 0xA0…0xFF as Unicode (bytes below 0xA0 are the same as in Latin-1).
const LATIN2_HIGH: [u16; 96] = [
    0x00A0, 0x0104, 0x02D8, 0x0141, 0x00A4, 0x013D, 0x015A, 0x00A7, 0x00A8, 0x0160, 0x015E, 0x0164,
    0x0179, 0x00AD, 0x017D, 0x017B, 0x00B0, 0x0105, 0x02DB, 0x0142, 0x00B4, 0x013E, 0x015B, 0x02C7,
    0x00B8, 0x0161, 0x015F, 0x0165, 0x017A, 0x02DD, 0x017E, 0x017C, 0x0154, 0x00C1, 0x00C2, 0x0102,
    0x00C4, 0x0139, 0x0106, 0x00C7, 0x010C, 0x00C9, 0x0118, 0x00CB, 0x011A, 0x00CD, 0x00CE, 0x010E,
    0x0110, 0x0143, 0x0147, 0x00D3, 0x00D4, 0x0150, 0x00D6, 0x00D7, 0x0158, 0x016E, 0x00DA, 0x0170,
    0x00DC, 0x00DD, 0x0162, 0x00DF, 0x0155, 0x00E1, 0x00E2, 0x0103, 0x00E4, 0x013A, 0x0107, 0x00E7,
    0x010D, 0x00E9, 0x0119, 0x00EB, 0x011B, 0x00ED, 0x00EE, 0x010F, 0x0111, 0x0144, 0x0148, 0x00F3,
    0x00F4, 0x0151, 0x00F6, 0x00F7, 0x0159, 0x016F, 0x00FA, 0x0171, 0x00FC, 0x00FD, 0x0163, 0x02D9,
];

/// The bytes where ISO8859-15 differs from Latin-1.
const LATIN9: [(u8, u16); 8] = [
    (0xA4, 0x20AC),
    (0xA6, 0x0160),
    (0xA8, 0x0161),
    (0xB4, 0x017D),
    (0xB8, 0x017E),
    (0xBC, 0x0152),
    (0xBD, 0x0153),
    (0xBE, 0x0178),
];

fn encoding_of(name: &[u8]) -> Encoding {
    let n: Vec<u8> = name
        .iter()
        .map(u8::to_ascii_uppercase)
        .filter(|c| !matches!(c, b'-' | b'_' | b' '))
        .collect();
    match n.as_slice() {
        b"UTF8" => Encoding::Utf8,
        b"ISO88591" | b"LATIN1" => Encoding::Latin1,
        b"ISO88592" | b"LATIN2" => Encoding::Latin2,
        b"ISO885915" | b"LATIN9" => Encoding::Latin9,
        _ => Encoding::Unknown,
    }
}

fn decode_byte(b: u8, e: Encoding) -> char {
    if b < 0xA0 {
        return char::from(b);
    }
    let code = match e {
        Encoding::Latin2 => LATIN2_HIGH[usize::from(b - 0xA0)],
        Encoding::Latin9 => LATIN9
            .iter()
            .find(|(byte, _)| *byte == b)
            .map_or(u16::from(b), |&(_, code)| code),
        _ => u16::from(b),
    };
    char::from_u32(u32::from(code)).expect("a BMP character")
}

fn encode_char(c: char, e: Encoding) -> Option<u8> {
    let code = u32::from(c);
    if code < 0xA0 {
        return Some(code as u8);
    }
    if e == Encoding::Latin2 {
        return LATIN2_HIGH
            .iter()
            .position(|&x| u32::from(x) == code)
            .map(|i| 0xA0 + i as u8);
    }
    if e == Encoding::Latin9 {
        for &(byte, latin9) in &LATIN9 {
            if u32::from(latin9) == code {
                return Some(byte);
            }
            if u32::from(byte) == code {
                return None; // replaced by another character in Latin-9
            }
        }
    }
    u8::try_from(code).ok()
}

/// True for the encodings below: UTF-8, ISO8859-1, ISO8859-2, ISO8859-15 — written as in .aff
/// files and in any letter case, with or without '-' and '_' ("ISO-8859-2", "iso8859_2", "utf8").
pub fn is_known_dictionary_encoding(encoding: &[u8]) -> bool {
    encoding_of(encoding) != Encoding::Unknown
}

/// `text` in `encoding`; `None` when a character cannot be written in it (a Polish dictionary
/// cannot know "voilà": the word is not in it) or the encoding is unknown.
pub fn encode_dictionary_text(text: &str, encoding: &[u8]) -> Option<Vec<u8>> {
    match encoding_of(encoding) {
        Encoding::Unknown => None,
        Encoding::Utf8 => Some(text.as_bytes().to_vec()),
        e => text.chars().map(|c| encode_char(c, e)).collect(),
    }
}

/// `bytes` read in `encoding` (invalid UTF-8 as `QString::fromUtf8` reads it; an unknown
/// encoding as UTF-8).
pub fn decode_dictionary_text(bytes: &[u8], encoding: &[u8]) -> String {
    match encoding_of(encoding) {
        Encoding::Utf8 | Encoding::Unknown => brulion_qt::from_utf8(bytes),
        e => bytes.iter().map(|&b| decode_byte(b, e)).collect(),
    }
}
