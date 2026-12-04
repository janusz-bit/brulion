//! Positions in text that cross the bridge between C++ and Rust (docs/RUST.md, R5).
//!
//! Rust keeps text in UTF-8 and counts positions in bytes; `QString`, the editor and Atrament's C++
//! side count UTF-16 code units. A facade converts a position once, at the bridge, with these
//! functions — nowhere else.
//!
//! A UTF-16 position inside a surrogate pair, or a byte position inside a multi-byte character,
//! is not a character boundary: it moves back to the start of its character, so a converted
//! position always cuts the text between characters. Positions past the end clamp to the end.

#![forbid(unsafe_code)]

/// The byte offset in `text` of the UTF-16 offset `utf16`.
pub fn utf8_offset(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        let next = units + ch.len_utf16();
        if utf16 < next {
            return byte;
        }
        units = next;
    }
    text.len()
}

/// The UTF-16 offset of the byte offset `utf8` in `text`.
pub fn utf16_offset(text: &str, utf8: usize) -> usize {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if utf8 < byte + ch.len_utf8() {
            return units;
        }
        units += ch.len_utf16();
    }
    units
}

/// The length of `text` in UTF-16 code units.
pub fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// Converts many positions of one text in either direction without rescanning it for each:
/// built once per text (O(n)), each lookup is a binary search.
#[derive(Debug, Clone)]
pub struct OffsetMap {
    /// For every character: its byte offset and its UTF-16 offset, plus one entry for the end.
    starts: Vec<(usize, usize)>,
}

impl OffsetMap {
    pub fn new(text: &str) -> Self {
        let mut starts = Vec::with_capacity(text.len() + 1);
        let mut units = 0;
        for (byte, ch) in text.char_indices() {
            starts.push((byte, units));
            units += ch.len_utf16();
        }
        starts.push((text.len(), units));
        Self { starts }
    }

    /// The byte offset of a UTF-16 offset (see the module's rules for non-boundaries).
    pub fn utf8(&self, utf16: usize) -> usize {
        let i = self.starts.partition_point(|&(_, units)| units <= utf16);
        self.starts[i.saturating_sub(1)].0
    }

    /// The UTF-16 offset of a byte offset (see the module's rules for non-boundaries).
    pub fn utf16(&self, utf8: usize) -> usize {
        let i = self.starts.partition_point(|&(byte, _)| byte <= utf8);
        self.starts[i.saturating_sub(1)].1
    }

    /// The text's length in UTF-16 code units.
    pub fn utf16_len(&self) -> usize {
        self.starts.last().map_or(0, |&(_, units)| units)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // (text, utf16 offset, expected byte offset)
    const TO_UTF8: &[(&str, usize, usize)] = &[
        ("", 0, 0),
        ("", 5, 0),
        ("abc", 0, 0),
        ("abc", 2, 2),
        ("abc", 3, 3),
        ("abc", 9, 3),
        ("zażółć", 3, 4),  // 'ż' is 2 bytes, 1 unit
        ("zażółć", 6, 10), // the end
        ("ąćęłńóśźż", 4, 8),
        ("a😀b", 1, 1),
        ("a😀b", 2, 1), // inside the surrogate pair → start of 😀
        ("a😀b", 3, 5),
        ("a😀b", 4, 6),
        ("e\u{301}x", 1, 1), // combining acute: its own code point
        ("e\u{301}x", 2, 3),
        ("👩‍💻!", 5, 11), // ZWJ sequence: 2 + 1 + 2 units, 4 + 3 + 4 bytes
    ];

    #[test]
    fn utf16_to_utf8() {
        for &(text, utf16, want) in TO_UTF8 {
            assert_eq!(utf8_offset(text, utf16), want, "{text:?} @ {utf16}");
            assert_eq!(
                OffsetMap::new(text).utf8(utf16),
                want,
                "map {text:?} @ {utf16}"
            );
        }
    }

    // (text, byte offset, expected utf16 offset)
    const TO_UTF16: &[(&str, usize, usize)] = &[
        ("", 0, 0),
        ("abc", 1, 1),
        ("abc", 99, 3),
        ("zażółć", 3, 2),
        ("zażółć", 4, 3),
        ("zażółć", 5, 3), // inside 'ó' → its start
        ("zażółć", 10, 6),
        ("a😀b", 1, 1),
        ("a😀b", 3, 1), // inside 😀 → its start
        ("a😀b", 5, 3),
        ("a😀b", 6, 4),
    ];

    #[test]
    fn utf8_to_utf16() {
        for &(text, utf8, want) in TO_UTF16 {
            assert_eq!(utf16_offset(text, utf8), want, "{text:?} @ {utf8}");
            assert_eq!(
                OffsetMap::new(text).utf16(utf8),
                want,
                "map {text:?} @ {utf8}"
            );
        }
    }

    #[test]
    fn round_trip_on_every_boundary() {
        for text in [
            "",
            "Zażółć gęślą jaźń 😀 e\u{301} 👩‍💻 \r\n koniec",
            "\u{10FFFF}a",
        ] {
            let map = OffsetMap::new(text);
            assert_eq!(map.utf16_len(), utf16_len(text));
            assert_eq!(utf16_len(text), text.encode_utf16().count());
            for (byte, _) in text.char_indices().chain([(text.len(), ' ')]) {
                let units = utf16_offset(text, byte);
                assert_eq!(utf8_offset(text, units), byte, "{text:?} @ {byte}");
                assert_eq!(map.utf8(map.utf16(byte)), byte);
            }
        }
    }
}
