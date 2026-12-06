//! Base64 as `QByteArray::toBase64()` writes it and `fromBase64()` / `fromBase64Encoding()` read
//! it (Qt 6.12's `fromBase64_helper`; the standard alphabet, and the URL-safe one in the tolerant
//! mode only: [`decode_lenient_url`]).
//!
//! (`brulion-crypto` has its own base64 — canonical and strict, or as a browser's `atob()` —
//! for formats with secrets, which C++ `crypto/base64.h` writes without Qt.)

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `QByteArray::toBase64()`: the standard alphabet, padded with '='.
pub fn encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn digit(ch: u8) -> Option<u32> {
    match ch {
        b'A'..=b'Z' => Some(u32::from(ch - b'A')),
        b'a'..=b'z' => Some(u32::from(ch - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(ch - b'0') + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// `QByteArray::fromBase64Encoding(…, AbortOnBase64DecodingErrors)`: `None` for a character
/// outside the alphabet, or '=' anywhere but as the last one or two of a length that is a
/// multiple of 4. (Input without padding is taken; leftover bits are dropped.)
pub fn decode_strict(input: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() / 4 * 3 + 3);
    let (mut buf, mut nbits) = (0u32, 0u32);
    let n = input.len();
    let mut i = 0;
    while i < n {
        let ch = input[i];
        match digit(ch) {
            Some(d) => {
                buf = (buf << 6) | d;
                nbits += 6;
                if nbits >= 8 {
                    nbits -= 8;
                    out.push((buf >> nbits) as u8);
                    buf &= (1 << nbits) - 1;
                }
            }
            None if ch == b'=' => {
                if !n.is_multiple_of(4) {
                    return None;
                }
                if i == n - 1 {
                } else if i == n - 2 && input[i + 1] == b'=' {
                    i += 1;
                } else {
                    return None;
                }
            }
            None => return None,
        }
        i += 1;
    }
    Some(out)
}

/// `QByteArray::fromBase64()` (the default, tolerant mode): characters outside the alphabet are
/// skipped.
pub fn decode_lenient(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() / 4 * 3 + 3);
    let (mut buf, mut nbits) = (0u32, 0u32);
    for &ch in input {
        if let Some(d) = digit(ch) {
            buf = (buf << 6) | d;
            nbits += 6;
            if nbits >= 8 {
                nbits -= 8;
                out.push((buf >> nbits) as u8);
                buf &= (1 << nbits) - 1;
            }
        }
    }
    out
}

/// `QByteArray::fromBase64(input, Base64UrlEncoding | OmitTrailingEquals)` (the tolerant mode):
/// the URL-safe alphabet ('-' and '_' for 62 and 63, as in a JWT); every other character —
/// '+', '/', '=' too — is skipped.
pub fn decode_lenient_url(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() / 4 * 3 + 3);
    let (mut buf, mut nbits) = (0u32, 0u32);
    for &ch in input {
        let d = match ch {
            b'-' => Some(62),
            b'_' => Some(63),
            b'+' | b'/' => None,
            other => digit(other),
        };
        if let Some(d) = d {
            buf = (buf << 6) | d;
            nbits += 6;
            if nbits >= 8 {
                nbits -= 8;
                out.push((buf >> nbits) as u8);
                buf &= (1 << nbits) - 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for text in ["", "a", "ab", "abc", "abcd", "Zażółć"] {
            let e = encode(text.as_bytes());
            assert_eq!(decode_strict(e.as_bytes()).unwrap(), text.as_bytes());
        }
        assert_eq!(encode(b"ab"), "YWI=");
        assert_eq!(decode_strict(b"YWI"), Some(b"ab".to_vec()));
        assert_eq!(decode_strict(b"YW=I"), None);
        assert_eq!(decode_strict(b"YWI=="), None);
        assert_eq!(decode_strict(b"YQ=="), Some(b"a".to_vec()));
        assert_eq!(decode_strict(b"Y Q=="), None);
        assert_eq!(decode_strict(b"YQ=a"), None);
        assert_eq!(decode_strict(b"=YQ="), None);
        assert_eq!(encode("jan:tajne".as_bytes()), "amFuOnRham5l");
        assert_eq!(encode(b"a"), "YQ==");
        assert_eq!(decode_lenient(b"Y Q=\n=x"), b"a\x0c".to_vec());
        assert_eq!(decode_lenient("żółw".as_bytes()), b"".to_vec());
    }

    #[test]
    fn url_alphabet_is_read_tolerantly() {
        // "\xfb\xff\xfe" is "-__-" in the URL alphabet, "+//+" in the standard one.
        assert_eq!(decode_lenient_url(b"-__-"), vec![0xfb, 0xff, 0xfe]);
        assert_eq!(decode_lenient(b"+//+"), vec![0xfb, 0xff, 0xfe]);
        assert_eq!(decode_lenient_url(b"+//+"), Vec::<u8>::new());
        assert_eq!(decode_lenient_url(b"YQ"), b"a".to_vec());
        assert_eq!(decode_lenient_url(b"YQ=="), b"a".to_vec());
        assert_eq!(decode_lenient_url(b"!!!"), Vec::<u8>::new());
    }
}
