//! Ported from tests/core/util/tst_strings.cpp: the cut counts UTF-16 units and returns a byte
//! offset.

use brulion_util::strings::*;
use rand::SeedableRng;
use std::collections::HashSet;

#[test]
fn cut_length_rows() {
    let emoji = "ab😀cd"; // a b <pair> c d: 6 units
    // (name, text, max units, kept units)
    let rows: &[(&str, &str, usize, usize)] = &[
        ("shorter", "zażółć", 10, 6),
        ("exact", "zażółć", 6, 6),
        ("polish letters are one unit each", "zażółć gęślą", 4, 4),
        ("before the pair", emoji, 2, 2),
        ("inside the pair: before it", emoji, 3, 2),
        ("after the pair", emoji, 4, 4),
        ("only a pair, cut inside", "😀", 1, 0),
        ("zero", emoji, 0, 0),
        ("empty", "", 3, 0),
    ];
    for (name, text, max, kept) in rows {
        let bytes = cut_length(text, *max);
        let units: usize = text[..bytes].chars().map(char::len_utf16).sum();
        assert_eq!(units, *kept, "{name}");
    }
}

#[test]
fn cut_never_splits_a_pair_anywhere() {
    let s = "😀ą😀😀ę1😀";
    let total: usize = s.chars().map(char::len_utf16).sum();
    for max in 0..=total + 1 {
        let n = cut_length(s, max);
        assert!(s.is_char_boundary(n));
        let units: usize = s[..n].chars().map(char::len_utf16).sum();
        assert!(units <= max);
        assert!(max >= total || units + 1 >= max, "{max}");
    }
}

#[test]
fn random_text_uses_only_the_alphabet_and_the_length() {
    let alphabet = "abcdef0123456789";
    let mut seen = HashSet::new();
    let mut used = HashSet::new();
    for _ in 0..200 {
        let id = random_text(alphabet, 12);
        assert_eq!(id.chars().count(), 12);
        for c in id.chars() {
            assert!(alphabet.contains(c), "{id}");
            used.insert(c);
        }
        seen.insert(id);
    }
    assert_eq!(seen.len(), 200);
    assert_eq!(used.len(), alphabet.len());
    // Polish letters are drawn whole.
    let id = random_text("ąę", 5);
    assert_eq!(id.chars().count(), 5);
    assert!(id.chars().all(|c| c == 'ą' || c == 'ę'));
}

#[test]
fn random_text_of_nothing() {
    assert_eq!(random_text("ab", 0), "");
    assert_eq!(random_text("x", 3), "xxx");
    assert_eq!(random_text("", 3), "");
    let mut a = rand::rngs::StdRng::seed_from_u64(7);
    let mut b = rand::rngs::StdRng::seed_from_u64(7);
    assert_eq!(
        random_text_with(&mut a, "abc", 20),
        random_text_with(&mut b, "abc", 20)
    );
}
