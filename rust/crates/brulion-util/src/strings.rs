//! Small decisions about text that many modules make the same way (`util/strings.h`).

use rand::Rng;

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
