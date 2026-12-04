//! Base64 and base32 as formats with secrets write them (C++ `crypto/base64.h`).
//!
//! The decoders read characters (Unicode scalar values), as the C++ reads UTF-16 code units: a
//! non-ASCII character counts as one character of the text and is refused, so lengths and results
//! agree with the C++ for every input.

/// How [`decode_base64`] reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Base64Mode {
    /// The standard alphabet (RFC 4648 §4), padded to a multiple of 4, nothing else, and canonical:
    /// the bytes encode back to exactly the text (no stray bits in the last character). What a
    /// format that authenticates its metadata needs (Meld Encrypt's v3).
    #[default]
    Strict,
    /// As a browser's `atob()` (the "forgiving-base64 decode" of the HTML standard): ASCII white
    /// space ignored, padding optional, the last character's unused bits ignored; still only the
    /// standard alphabet.
    Forgiving,
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The value of a Base64 character, `None` for any other.
fn value_of(c: char) -> Option<u32> {
    match c {
        'A'..='Z' => Some(c as u32 - 'A' as u32),
        'a'..='z' => Some(c as u32 - 'a' as u32 + 26),
        '0'..='9' => Some(c as u32 - '0' as u32 + 52),
        '+' => Some(62),
        '/' => Some(63),
        _ => None,
    }
}

fn is_ascii_whitespace(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0c' | '\r')
}

/// `bytes` in the standard alphabet, padded.
pub fn encode_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let sextet = |v: u32, shift: u32| char::from(ALPHABET[(v >> shift & 63) as usize]);
    let (triples, rest) = bytes.as_chunks::<3>();
    for &[a, b, c] in triples {
        let v = u32::from(a) << 16 | u32::from(b) << 8 | u32::from(c);
        out.extend([sextet(v, 18), sextet(v, 12), sextet(v, 6), sextet(v, 0)]);
    }
    match *rest {
        [a] => {
            let v = u32::from(a) << 16;
            out.extend([sextet(v, 18), sextet(v, 12), '=', '=']);
        }
        [a, b] => {
            let v = u32::from(a) << 16 | u32::from(b) << 8;
            out.extend([sextet(v, 18), sextet(v, 12), sextet(v, 6), '=']);
        }
        _ => {}
    }
    out
}

/// The bytes `text` encodes, `None` when it is not Base64 by `mode`'s rules.
pub fn decode_base64(text: &str, mode: Base64Mode) -> Option<Vec<u8>> {
    let mut input: Vec<char> = match mode {
        Base64Mode::Forgiving => text.chars().filter(|&c| !is_ascii_whitespace(c)).collect(),
        Base64Mode::Strict => text.chars().collect(),
    };
    let strip_padding = |input: &mut Vec<char>| {
        if input.ends_with(&['=', '=']) {
            input.truncate(input.len() - 2);
        } else if input.ends_with(&['=']) {
            input.truncate(input.len() - 1);
        }
    };
    match mode {
        Base64Mode::Forgiving => {
            if input.len().is_multiple_of(4) {
                strip_padding(&mut input);
            }
            if input.len() % 4 == 1 {
                return None;
            }
        }
        Base64Mode::Strict => {
            if !input.len().is_multiple_of(4) {
                return None;
            }
            strip_padding(&mut input);
        }
    }
    let mut out = Vec::with_capacity(input.len() * 3 / 4 + 3);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for &c in &input {
        buffer = buffer << 6 | value_of(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits & 0xff) as u8);
        }
    }
    // Leftover bits of the last character: zero in canonical Base64.
    if mode == Base64Mode::Strict && bits > 0 && buffer & ((1 << bits) - 1) != 0 {
        return None;
    }
    if mode == Base64Mode::Strict && input.len() % 4 == 1 {
        return None;
    }
    Some(out)
}

const BASE32_ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// The value of a letter of lowercase base32, `None` for any other character.
fn base32_value(c: char) -> Option<u32> {
    match c {
        'a'..='z' => Some(c as u32 - 'a' as u32),
        '2'..='7' => Some(c as u32 - '2' as u32 + 26),
        _ => None,
    }
}

/// `bytes` in RFC 4648's base32 alphabet in lower case, without padding: names that survive file
/// systems which ignore case (docs/SYNC-ENCRYPTION.md "Names"), keys people type.
pub fn encode_base32(bytes: &[u8]) -> String {
    let mut out = String::with_capacity((bytes.len() * 8).div_ceil(5));
    let mut bits: u32 = 0;
    let mut count = 0;
    for &b in bytes {
        bits = bits << 8 | u32::from(b);
        count += 8;
        while count >= 5 {
            count -= 5;
            out.push(char::from(BASE32_ALPHABET[(bits >> count & 31) as usize]));
        }
    }
    if count > 0 {
        out.push(char::from(
            BASE32_ALPHABET[(bits << (5 - count) & 31) as usize],
        ));
    }
    out
}

/// The bytes of canonical lowercase unpadded base32 (as [`encode_base32`] writes it: no stray bits
/// in the last letter); `None` for anything else.
pub fn decode_base32(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 5 / 8);
    let mut bits: u32 = 0;
    let mut count = 0;
    for c in text.chars() {
        bits = bits << 5 | base32_value(c)?;
        count += 5;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count & 0xff) as u8);
        }
    }
    // A length no bytes give (5 bits or more left), or left bits that are not zero: not canonical.
    if count >= 5 || bits & ((1 << count) - 1) != 0 {
        return None;
    }
    Some(out)
}
