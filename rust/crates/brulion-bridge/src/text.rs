//! Positions in text across the bridge (R5): Rust counts UTF-8 bytes, QString UTF-16 units. A
//! facade converts a position once, here (brulion-text-offsets). C++: `bridge/text.h`
//! (`bridge::Utf8Text`: a QString's UTF-8 for Rust and its positions both ways).

use brulion_text_offsets as offsets;

#[cxx::bridge(namespace = "brulion::rs::text")]
mod ffi {
    extern "Rust" {
        /// The positions of one text, built once (O(n)); each lookup a binary search.
        type OffsetMap;
        fn offset_map_new(text: &str) -> Box<OffsetMap>;
        /// The byte offset of a UTF-16 offset (inside a surrogate pair: the pair's start; past
        /// the end: the end).
        fn utf8(self: &OffsetMap, utf16: usize) -> usize;
        /// The UTF-16 offset of a byte offset (inside a character: its start; past the end: the
        /// end).
        fn utf16(self: &OffsetMap, utf8: usize) -> usize;
        fn utf16_len(self: &OffsetMap) -> usize;

        /// One position without a map (O(n) each).
        fn utf8_offset(text: &str, utf16: usize) -> usize;
        fn utf16_offset(text: &str, utf8: usize) -> usize;
    }
}

/// brulion-text-offsets' map, for C++.
#[derive(Debug)]
pub struct OffsetMap(offsets::OffsetMap);

fn offset_map_new(text: &str) -> Box<OffsetMap> {
    Box::new(OffsetMap(offsets::OffsetMap::new(text)))
}

impl OffsetMap {
    fn utf8(&self, utf16: usize) -> usize {
        self.0.utf8(utf16)
    }
    fn utf16(&self, utf8: usize) -> usize {
        self.0.utf16(utf8)
    }
    fn utf16_len(&self) -> usize {
        self.0.utf16_len()
    }
}

fn utf8_offset(text: &str, utf16: usize) -> usize {
    offsets::utf8_offset(text, utf16)
}

fn utf16_offset(text: &str, utf8: usize) -> usize {
    offsets::utf16_offset(text, utf8)
}
