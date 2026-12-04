//! Small decisions about text that many modules make the same way (`util/strings.h`).

use std::cmp::Ordering;

use rand::Rng;

/// The length of `text` in UTF-16 code units (`QString::size`): its characters, plus one for each
/// outside the BMP (a surrogate pair). Counts bytes, so it vectorises: limits the C++ counts in
/// UTF-16 units are checked on long strings too.
pub fn utf16_len(text: &str) -> usize {
    let bytes = text.as_bytes();
    if bytes.is_ascii() {
        return bytes.len();
    }
    // Byte counters per 127 bytes (at most 2 each: no overflow) vectorise best.
    let units = |chunk: &[u8]| {
        chunk
            .iter()
            .map(|&b| u8::from((b & 0xC0) != 0x80) + u8::from(b >= 0xF0))
            .sum::<u8>()
    };
    bytes
        .chunks(127)
        .map(|chunk| usize::from(units(chunk)))
        .sum()
}

/// Compares as `QString`'s `operator<`: by UTF-16 code units — code point order, except that
/// characters above U+FFFF (surrogates in UTF-16) sort before U+E000..=U+FFFF. The common prefix
/// is skipped bytewise (`memcmp` in chunks), so equal long strings compare at memory speed.
pub fn utf16_cmp(a: &str, b: &str) -> Ordering {
    const CHUNK: usize = 64;
    let (x, y) = (a.as_bytes(), b.as_bytes());
    let n = x.len().min(y.len());
    let mut i = 0;
    while i + CHUNK <= n && x[i..i + CHUNK] == y[i..i + CHUNK] {
        i += CHUNK;
    }
    while i < n && x[i] == y[i] {
        i += 1;
    }
    // The shared bytes are whole characters up to the last boundary in both strings alike.
    while !a.is_char_boundary(i) {
        i -= 1;
    }
    // The first characters that differ decide: by their first UTF-16 unit (a character above
    // U+FFFF by its high surrogate), then — two characters above U+FFFF — by code point.
    let (c, d) = (a[i..].chars().next(), b[i..].chars().next());
    match (c, d) {
        (Some(c), Some(d)) if c != d => {
            let unit = |c: char| {
                let c = u32::from(c);
                if c < 0x10000 {
                    c
                } else {
                    0xD800 + ((c - 0x10000) >> 10)
                }
            };
            unit(c).cmp(&unit(d)).then(c.cmp(&d))
        }
        _ => a[i..].encode_utf16().cmp(b[i..].encode_utf16()),
    }
}

/// How many bytes of `text` to keep when it is cut to at most `max` UTF-16 units — the C++'s
/// `cutLength` counted in UTF-16 units (a limit the C++ side and its files share): all of it when it
/// fits, else the longest prefix of whole characters within `max` units (never half of a surrogate
/// pair, i.e. of an emoji). Returns a byte offset into `text`, always on a character boundary.
pub fn cut_length(text: &str, max: usize) -> usize {
    let mut units = 0;
    for (byte, c) in text.char_indices() {
        units += c.len_utf16();
        if units > max {
            return byte;
        }
    }
    text.len()
}

/// `length` characters drawn uniformly from `alphabet` with the thread's cryptographically
/// seeded generator; "" for an empty alphabet. Ids of tasks, blocks, drawings' elements: each
/// module keeps its own alphabet.
pub fn random_text(alphabet: &str, length: usize) -> String {
    random_text_with(&mut rand::rng(), alphabet, length)
}

/// [`random_text`] with a given generator (tests pass a seeded one).
pub fn random_text_with<R: Rng + ?Sized>(rng: &mut R, alphabet: &str, length: usize) -> String {
    let letters: Vec<char> = alphabet.chars().collect();
    if letters.is_empty() {
        return String::new();
    }
    (0..length)
        .map(|_| letters[rng.random_range(0..letters.len())])
        .collect()
}
