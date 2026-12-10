//! Shared UTF-16 code-unit <-> UTF-8 byte offset conversions for the JSON-RPC boundary.
//!
//! Internally Brulion's Rust crates treat all strings as UTF-8 and all positions as byte offsets,
//! whereas the React/TypeScript frontend (`web/`) works with JavaScript string indices (UTF-16
//! code units, e.g. `textarea.selectionStart` and `String.prototype.slice`). Every text offset,
//! cursor, column, or span exchanged over `brulion-app-shell`'s JSON-RPC contract uses UTF-16
//! code units of the string the frontend holds, converted at the RPC boundary via these helpers.

#![forbid(unsafe_code)]

use brulion_util::strings::{cut_length, utf16_len};

/// Converts a UTF-16 code-unit offset (JavaScript string index) in `text` to a UTF-8 byte offset.
///
/// Out-of-range offsets clamp to `text.len()`. An offset landing between the high and low
/// surrogate of a non-BMP character (such as an emoji) snaps back to the start of that character,
/// so the returned index is always a valid UTF-8 character boundary in `0..=text.len()`.
pub fn utf16_to_byte_offset(text: &str, utf16_offset: usize) -> usize {
    cut_length(text, utf16_offset)
}

/// Converts a UTF-8 byte offset in `text` to a UTF-16 code-unit offset (JavaScript string index).
///
/// Out-of-range offsets clamp to `text.len()`. An offset inside a multi-byte UTF-8 character snaps
/// back to that character's start boundary before counting UTF-16 code units.
pub fn byte_to_utf16_offset(text: &str, byte_offset: usize) -> usize {
    let mut boundary = byte_offset.min(text.len());
    while boundary > 0 && !text.is_char_boundary(boundary) {
        boundary -= 1;
    }
    utf16_len(&text[..boundary])
}

#[cfg(test)]
mod tests {
    use super::{byte_to_utf16_offset, utf16_to_byte_offset};

    #[test]
    fn ascii_round_trips_and_clamps() {
        let s = "hello";
        for i in 0..=s.len() {
            assert_eq!(utf16_to_byte_offset(s, i), i);
            assert_eq!(byte_to_utf16_offset(s, i), i);
        }
        assert_eq!(utf16_to_byte_offset(s, 99), s.len());
        assert_eq!(utf16_to_byte_offset(s, usize::MAX), s.len());
        assert_eq!(byte_to_utf16_offset(s, 99), s.len());
        assert_eq!(utf16_to_byte_offset("", 0), 0);
        assert_eq!(utf16_to_byte_offset("", 5), 0);
        assert_eq!(byte_to_utf16_offset("", 5), 0);
    }

    #[test]
    fn polish_diacritics_and_em_dash_convert_accurately() {
        let s = "Zażółć gęślą jaźń — test";
        let utf16_total = s.encode_utf16().count();
        assert_eq!(utf16_total, 24);
        assert_eq!(s.len(), 35);

        assert_eq!(utf16_to_byte_offset(s, utf16_total), s.len());
        assert_eq!(byte_to_utf16_offset(s, s.len()), utf16_total);

        let dash_byte = s.find('—').unwrap();
        let dash_utf16 = s[..dash_byte].encode_utf16().count();
        assert_eq!(utf16_to_byte_offset(s, dash_utf16), dash_byte);
        assert_eq!(byte_to_utf16_offset(s, dash_byte), dash_utf16);
        assert_eq!(
            utf16_to_byte_offset(s, dash_utf16 + 1),
            dash_byte + '—'.len_utf8()
        );

        // Mid-UTF-8-char byte index snaps back to character start.
        assert_eq!(byte_to_utf16_offset(s, dash_byte + 1), dash_utf16);
        assert_eq!(byte_to_utf16_offset(s, dash_byte + 2), dash_utf16);
    }

    #[test]
    fn emoji_surrogate_pairs_and_mid_surrogate_snap_safely() {
        let s = "a😀b";
        assert_eq!(s.len(), 6);
        assert_eq!(s.encode_utf16().count(), 4);

        assert_eq!(utf16_to_byte_offset(s, 0), 0);
        assert_eq!(utf16_to_byte_offset(s, 1), 1);
        // UTF-16 offset 2 lands between high and low surrogates of '😀' -> snaps to start of '😀'.
        assert_eq!(utf16_to_byte_offset(s, 2), 1);
        assert_eq!(utf16_to_byte_offset(s, 3), 5);
        assert_eq!(utf16_to_byte_offset(s, 4), 6);
        assert_eq!(utf16_to_byte_offset(s, 50), 6);

        assert_eq!(byte_to_utf16_offset(s, 0), 0);
        assert_eq!(byte_to_utf16_offset(s, 1), 1);
        assert_eq!(byte_to_utf16_offset(s, 2), 1);
        assert_eq!(byte_to_utf16_offset(s, 3), 1);
        assert_eq!(byte_to_utf16_offset(s, 4), 1);
        assert_eq!(byte_to_utf16_offset(s, 5), 3);
        assert_eq!(byte_to_utf16_offset(s, 6), 4);
        assert_eq!(byte_to_utf16_offset(s, 50), 4);
    }
}
