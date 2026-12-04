//! Display names in Polish alphabetical order, the same on every platform (no ICU).

use std::cmp::Ordering;

use brulion_util::unicode::{nfc, to_lower};
use unicode_normalization::char::decompose_canonical;

use crate::words::utf16_cmp;

/// The run of ASCII digits at `*i` of `s` without its leading zeros ("007" → "7", "000" → "0");
/// `*i` moves past the run.
fn digit_run<'a>(s: &'a [u8], i: &mut usize) -> &'a [u8] {
    let mut first = *i;
    while *i < s.len() && s[*i].is_ascii_digit() {
        *i += 1;
    }
    while first + 1 < *i && s[first] == b'0' {
        first += 1;
    }
    &s[first..*i]
}

/// Primary weight of a lower-case character in Polish alphabetical order: a < ą < b < c < ć …
/// l < ł … z < ź < ż; other accented letters weigh like their base letter (é = e).
fn collation_weight(c: char) -> u32 {
    let base = |b: char, n: u32| ((b as u32) << 2) | n;
    match c {
        'ą' => base('a', 1),
        'ć' => base('c', 1),
        'ę' => base('e', 1),
        'ł' => base('l', 1),
        'ń' => base('n', 1),
        'ó' => base('o', 1),
        'ś' => base('s', 1),
        'ź' => base('z', 1),
        'ż' => base('z', 2),
        _ if c.is_ascii() => (c as u32) << 2,
        _ => {
            let mut first = None;
            decompose_canonical(c, |d| {
                first.get_or_insert(d);
            });
            // (The C++ looks at the first UTF-16 unit: a decomposition into the astral planes
            // keeps the character's own weight.)
            let base = first.filter(|d| (*d as u32) <= 0xFFFF).unwrap_or(c);
            (base as u32) << 2
        }
    }
}

/// The part of [`compare_names`] that depends on one name only (NFC, lower case): sorts compute
/// it once per name and compare with [`compare_name_keys`].
pub fn name_sort_key(name: &str) -> String {
    to_lower(&nfc(name))
}

/// [`compare_names`] given `key_a = name_sort_key(a)` and `key_b = name_sort_key(b)`.
pub fn compare_name_keys(key_a: &str, a: &str, key_b: &str, b: &str) -> Ordering {
    let (la, lb) = (key_a.as_bytes(), key_b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < la.len() && j < lb.len() {
        if la[i].is_ascii_digit() && lb[j].is_ascii_digit() {
            // Digit runs compare by value ("2" < "10"), leading zeros ignored.
            let da = digit_run(la, &mut i);
            let db = digit_run(lb, &mut j);
            match da.len().cmp(&db.len()).then_with(|| da.cmp(db)) {
                Ordering::Equal => continue,
                other => return other,
            }
        }
        let ca = key_a[i..].chars().next().unwrap_or_default();
        let cb = key_b[j..].chars().next().unwrap_or_default();
        match collation_weight(ca).cmp(&collation_weight(cb)) {
            Ordering::Equal => {}
            other => return other,
        }
        i += ca.len_utf8();
        j += cb.len_utf8();
    }
    if i < la.len() {
        return Ordering::Greater;
    }
    if j < lb.len() {
        return Ordering::Less;
    }
    utf16_cmp(a, b)
}

/// Compares display names (page titles, folders, tags) in Polish alphabetical order:
/// case-insensitive, Polish letters after their base letter (l < ł < m, z < ź < ż), other
/// accents ignored (é = e), digit runs by value ("Rozdział 2" < "Rozdział 10", leading zeros
/// ignored), NFC; ties broken by UTF-16 code units so the order is total (Equal only for
/// identical strings).
pub fn compare_names(a: &str, b: &str) -> Ordering {
    compare_name_keys(&name_sort_key(a), a, &name_sort_key(b), b)
}
