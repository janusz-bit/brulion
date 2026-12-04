//! LZ-String's base64 form (pieroxy/lz-string 1.5, MIT; the algorithm re-implemented): how the
//! Obsidian Excalidraw plugin stores a drawing's scene in its `*.excalidraw.md` files. It works on
//! the UTF-16 code units of a string, as JavaScript strings hold them — lone surrogates included
//! (`drawing/lzstring.h`). The output is lz-string's, character for character.

use std::collections::HashMap;

/// The longest scene read, in bytes (`excalidraw.h` MaxSceneBytes) — also the most code units a
/// decompression gives.
pub const MAX_SCENE_BYTES: usize = 32 * 1024 * 1024;

const BASE64_CHARS: &[u8; 65] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/=";

struct CodeWidth {
    enlarge_in: i64,
    num_bits: u32,
}

impl CodeWidth {
    fn count(&mut self) {
        self.enlarge_in -= 1;
        if self.enlarge_in == 0 {
            self.enlarge_in = 1 << self.num_bits;
            self.num_bits += 1;
        }
    }
}

struct BitWriter {
    out: String,
    value: usize,
    position: u32,
}

impl BitWriter {
    fn write(&mut self, mut value: u32, bits: u32) {
        for _ in 0..bits {
            self.value = (self.value << 1) | (value & 1) as usize;
            if self.position == 5 {
                self.position = 0;
                self.out.push(char::from(BASE64_CHARS[self.value]));
                self.value = 0;
            } else {
                self.position += 1;
            }
            value >>= 1;
        }
    }

    fn finish(mut self) -> String {
        loop {
            self.value <<= 1;
            if self.position == 5 {
                self.out.push(char::from(BASE64_CHARS[self.value]));
                break;
            }
            self.position += 1;
        }
        self.out
    }
}

/// `LZString.compressToBase64` of UTF-16 code units: base64 characters padded with '=' to a
/// multiple of four.
pub fn compress_to_base64_units(input: &[u16]) -> String {
    let mut out = BitWriter {
        out: String::with_capacity(input.len() / 2 + 8),
        value: 0,
        position: 0,
    };
    let mut unit_code = vec![-1i32; 65536];
    let mut to_create = vec![false; 65536];
    let mut phrases: HashMap<u64, i32> = HashMap::new();
    let mut width = CodeWidth {
        enlarge_in: 2,
        num_bits: 2,
    };
    let mut dict_size = 3;
    let mut w: i32 = -1;
    let mut w_single = false;
    let mut w_unit: u16 = 0;
    let write_phrase = |out: &mut BitWriter,
                        width: &mut CodeWidth,
                        to_create: &mut [bool],
                        w: i32,
                        w_single: bool,
                        w_unit: u16| {
        if w_single && to_create[usize::from(w_unit)] {
            let wide = w_unit >= 256;
            out.write(u32::from(wide), width.num_bits);
            out.write(u32::from(w_unit), if wide { 16 } else { 8 });
            width.count();
            to_create[usize::from(w_unit)] = false;
        } else {
            out.write(w as u32, width.num_bits);
        }
        width.count();
    };
    for &c in input {
        if unit_code[usize::from(c)] < 0 {
            unit_code[usize::from(c)] = dict_size;
            dict_size += 1;
            to_create[usize::from(c)] = true;
        }
        if w < 0 {
            w = unit_code[usize::from(c)];
            w_single = true;
            w_unit = c;
            continue;
        }
        let key = (u64::from(w as u32) << 16) | u64::from(c);
        if let Some(&longer) = phrases.get(&key) {
            w = longer;
            w_single = false;
            continue;
        }
        write_phrase(&mut out, &mut width, &mut to_create, w, w_single, w_unit);
        phrases.insert(key, dict_size);
        dict_size += 1;
        w = unit_code[usize::from(c)];
        w_single = true;
        w_unit = c;
    }
    if w >= 0 {
        write_phrase(&mut out, &mut width, &mut to_create, w, w_single, w_unit);
    }
    out.write(2, width.num_bits); // the end mark
    let mut result = out.finish();
    while !result.len().is_multiple_of(4) {
        result.push('=');
    }
    result
}

/// `LZString.compressToBase64` of a text's UTF-16 code units.
pub fn compress_to_base64(input: &str) -> String {
    compress_to_base64_units(&input.encode_utf16().collect::<Vec<_>>())
}

struct BitReader<'a> {
    values: &'a [u8],
    value: u32,
    position: u32,
    index: usize,
}

impl BitReader<'_> {
    fn value_at(&self, i: usize) -> u32 {
        self.values.get(i).map_or(0, |&v| u32::from(v))
    }

    fn read(&mut self, bits: u32) -> u32 {
        let mut out = 0;
        for i in 0..bits {
            let bit = u32::from(self.value & self.position != 0);
            self.position >>= 1;
            if self.position == 0 {
                self.position = 32;
                self.value = self.value_at(self.index);
                self.index += 1;
            }
            out |= bit << i;
        }
        out
    }
}

/// `LZString.decompressFromBase64` to UTF-16 code units. ASCII white space is skipped. `None` —
/// never a partial string — for empty input, a character outside "A–Z a–z 0–9 + / =", a stream
/// that ends without its end mark, a bad back-reference, more than `max_units` units of output.
pub fn decompress_from_base64_units(input: &str, max_units: usize) -> Option<Vec<u16>> {
    let mut values: Vec<u8> = Vec::with_capacity(input.len());
    for c in input.chars() {
        if matches!(c, ' ' | '\n' | '\r' | '\t' | '\x0c' | '\x0b') {
            continue;
        }
        let v = u8::try_from(u32::from(c))
            .ok()
            .and_then(|b| BASE64_CHARS.iter().position(|&x| x == b))?;
        values.push(v as u8);
    }
    if values.is_empty() {
        return None;
    }
    let length = values.len();
    let mut reader = BitReader {
        values: &values,
        value: u32::from(values[0]),
        position: 32,
        index: 1,
    };
    #[derive(Clone, Copy)]
    struct Run {
        offset: usize,
        length: usize,
    }
    let mut dictionary: Vec<Run> = vec![
        Run {
            offset: 0,
            length: 0
        };
        3
    ];
    let mut out: Vec<u16> = Vec::with_capacity(max_units.min(length * 4 + 16).min(1 << 22));
    let mut width = CodeWidth {
        enlarge_in: 4,
        num_bits: 3,
    };
    let literal = |reader: &mut BitReader<'_>,
                   out: &mut Vec<u16>,
                   dictionary: &mut Vec<Run>,
                   bits: u32|
     -> bool {
        if out.len() + 1 > max_units {
            return false;
        }
        dictionary.push(Run {
            offset: out.len(),
            length: 1,
        });
        out.push(reader.read(bits) as u16);
        true
    };
    let first = reader.read(2);
    if first == 2 {
        return Some(Vec::new());
    }
    if first == 3
        || !literal(
            &mut reader,
            &mut out,
            &mut dictionary,
            if first == 0 { 8 } else { 16 },
        )
    {
        return None;
    }
    let mut w = *dictionary.last()?;
    loop {
        if reader.index > length {
            return None; // the stream ended without its end mark (JavaScript: "")
        }
        let c = reader.read(width.num_bits) as usize;
        if c == 2 {
            return Some(out);
        }
        let entry;
        if c < 2 {
            if !literal(
                &mut reader,
                &mut out,
                &mut dictionary,
                if c == 0 { 8 } else { 16 },
            ) {
                return None;
            }
            entry = *dictionary.last()?;
            width.count();
        } else {
            let known = dictionary.len();
            if c > known {
                return None; // a code not defined yet (JavaScript: null)
            }
            let phrase = if c < known { dictionary[c] } else { w };
            let end = out.len();
            entry = Run {
                offset: end,
                length: phrase.length + usize::from(c == known),
            };
            if end + entry.length > max_units {
                return None;
            }
            out.extend_from_within(phrase.offset..phrase.offset + phrase.length);
            if c == known {
                out.push(out[w.offset]);
            }
        }
        dictionary.push(Run {
            offset: w.offset,
            length: w.length + 1,
        });
        width.count();
        w = entry;
    }
}

/// [`decompress_from_base64_units`] as text (a lone surrogate as U+FFFD).
pub fn decompress_from_base64(input: &str, max_units: usize) -> Option<String> {
    decompress_from_base64_units(input, max_units).map(|u| String::from_utf16_lossy(&u))
}
