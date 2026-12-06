//! Ported from tests/core/util/tst_unicode.cpp. The C++ compares with QString::normalized(); here
//! the reference is the `unicode-normalization` crate's NFC of the whole text, which is quadratic
//! for nothing but what [`nfc`] treats differently on purpose (a letter with too many marks).

use brulion_util::unicode::*;
use proptest::prelude::*;
use rand::{Rng, SeedableRng};
use unicode_normalization::UnicodeNormalization;

const ACUTE: &str = "\u{0301}";
const GRAVE: &str = "\u{0300}";
const CIRCUMFLEX: &str = "\u{0302}";
const DOT_ABOVE: &str = "\u{0307}";
const OGONEK: &str = "\u{0328}";
const DOT_BELOW: &str = "\u{0323}";
const GRAVE_BELOW: &str = "\u{0316}";

fn reference(s: &str) -> String {
    s.nfc().collect()
}

fn nfd(s: &str) -> String {
    s.nfd().collect()
}

#[test]
fn as_qt_normalises() {
    let polish = "Zażółć gęślą jaźń";
    let hangul = "한글";
    let rows: Vec<(&str, String)> = vec![
        ("empty", String::new()),
        ("ASCII", "Projekty/Dom.md".into()),
        ("Polish, composed", polish.into()),
        ("Polish, decomposed", nfd(polish)),
        (
            "marks out of order",
            format!("a{ACUTE}{OGONEK} o{CIRCUMFLEX}{DOT_BELOW} e{GRAVE}{GRAVE_BELOW}{ACUTE}"),
        ),
        ("a mark first", format!("{ACUTE}a{OGONEK}")),
        ("Hangul jamo", nfd(hangul)),
        (
            "a Hangul syllable and its final",
            "하\u{11AB} 가\u{11A8}".into(),
        ),
        (
            "a vowel sign that composes (Bengali)",
            "\u{0995}\u{09C7}\u{09BE} \u{0995}\u{09C7}\u{09D7}".into(),
        ),
        (
            "singleton decompositions",
            "\u{0340}a\u{0341} \u{212B} \u{2126} \u{212A}".into(),
        ),
        (
            "outside the BMP",
            "\u{1F600} \u{1D157}\u{1D165} \u{11099}\u{110BA} \u{1D15E}".into(),
        ),
        ("long, decomposed pairs", nfd("ąé ").repeat(700)),
        (
            "long, composed after one decomposed pair",
            nfd("ą") + &"ąęłżź".repeat(600),
        ),
        ("long, no space to cut at", nfd("żółw").repeat(500)),
        ("long Hangul jamo", nfd(hangul).repeat(400)),
        (
            "long, composing vowel signs",
            "\u{0995}\u{09C7}\u{09BE}".repeat(400),
        ),
        (
            "long, every letter with as many marks as fit",
            format!(
                "a{}",
                format!("{GRAVE_BELOW}{ACUTE}").repeat(MAX_MARKS / 2 - 1)
            )
            .repeat(40),
        ),
        (
            "ASCII, then one decomposed letter at the end",
            "abc def ".repeat(300) + &nfd("é"),
        ),
    ];
    for (name, text) in rows {
        assert_eq!(nfc(&text), reference(&text), "{name}");
        assert_eq!(nfc(&nfc(&text)), nfc(&text), "{name}");
    }
}

#[test]
fn as_qt_normalises_random_text() {
    let pool: &[&str] = &[
        "a",
        "e",
        "Z",
        " ",
        "/",
        "ą",
        "ż",
        "ł",
        ACUTE,
        GRAVE,
        CIRCUMFLEX,
        DOT_ABOVE,
        OGONEK,
        DOT_BELOW,
        GRAVE_BELOW,
        "\u{0344}",
        "\u{1100}",
        "\u{1161}",
        "\u{11A8}",
        "가",
        "각",
        "\u{0995}",
        "\u{09C7}",
        "\u{09BE}",
        "\u{09D7}",
        "\u{212B}",
        "\u{1F600}",
        "\u{05D0}",
        "\u{05B4}",
        "\u{05B7}",
        "\u{FB1D}",
        "\u{0F71}",
        "\u{0F72}",
        "\u{1D157}",
        "\u{1D165}",
        "\u{01C6}",
    ];
    let mut rng = rand::rngs::StdRng::seed_from_u64(20261115);
    for round in 0..400 {
        let mut text = String::new();
        let pieces = 1 + rng.random_range(0..1500);
        let mut marks = 0;
        for _ in 0..pieces {
            let piece = pool[rng.random_range(0..pool.len())];
            let first = piece.chars().next().unwrap();
            let mark = is_mark(first) || ('\u{1161}'..='\u{11C2}').contains(&first);
            marks = if mark { marks + 1 } else { 0 };
            if marks <= 12 {
                text.push_str(piece);
            }
        }
        assert_eq!(nfc(&text), reference(&text), "round {round}");
    }
}

#[test]
fn a_letter_with_too_many_marks_stays_as_written() {
    let heap = format!("a{}{}", ACUTE.repeat(40), GRAVE_BELOW.repeat(40));
    let text = format!("{}{}{}", nfd("żółw "), heap, nfd(" gęś"));
    assert_eq!(nfc(&text), format!("żółw {heap} gęś"));
    assert_eq!(nfc(&heap), heap);
    assert_ne!(reference(&heap), heap); // (the reference puts the marks below first)
    let fits = format!("a{}{}", ACUTE.repeat(31), GRAVE_BELOW.repeat(32));
    assert_eq!(fits.chars().map(char::len_utf16).sum::<usize>(), MAX_MARKS);
    assert_eq!(nfc(&fits), reference(&fits));
    assert_eq!(
        nfc(&format!("x {fits} y")),
        format!("x {} y", reference(&fits))
    );
}

#[test]
fn time_is_linear() {
    let rows: Vec<(&str, String)> = vec![
        (
            "a tag of marks out of order",
            format!("a{}{}", ACUTE.repeat(200_000), GRAVE_BELOW.repeat(200_000)),
        ),
        (
            "many letters with their marks out of order",
            format!("a{ACUTE}{GRAVE_BELOW}{OGONEK}").repeat(150_000),
        ),
        (
            "letters after one decomposed pair",
            nfd("ą") + &"ą".repeat(400_000),
        ),
        (
            "a tone mark, then letters",
            "\u{0340}".to_string() + &"żółw".repeat(100_000),
        ),
        ("decomposed pairs", nfd("ą").repeat(300_000)),
        ("Hangul jamo", nfd("한").repeat(150_000)),
        (
            "marks and nothing else",
            format!("{GRAVE_BELOW}{ACUTE}").repeat(200_000),
        ),
    ];
    for (name, text) in rows {
        let start = std::time::Instant::now();
        let result = nfc(&text);
        assert!(!result.is_empty());
        // (Generous for debug builds; quadratic, the first row alone would take minutes.)
        assert!(
            start.elapsed().as_secs() < 20,
            "{name}: {:?}",
            start.elapsed()
        );
    }
}

#[test]
fn digits_and_case_insensitive_equality() {
    use brulion_util::unicode::{eq_ignore_case, is_digit};
    for c in ['0', '9', '٣', '५', '７'] {
        assert!(is_digit(c), "{c}");
    }
    for c in ['a', '½', '²', 'Ⅻ', ' ', 'ż'] {
        assert!(!is_digit(c), "{c}");
    }
    assert!(eq_ignore_case("ZAŻÓŁĆ", "zażółć"));
    assert!(eq_ignore_case("MOD", "mod"));
    assert!(eq_ignore_case("ſ", "S")); // simple folding: long s is s
    assert!(!eq_ignore_case("straße", "STRASSE")); // no full folding (ß stays)
    assert!(!eq_ignore_case("abc", "ab"));
    assert!(eq_ignore_case("", ""));
}

proptest! {
    // NFC of text whose letters carry few marks equals the reference, and is idempotent.
    #[test]
    fn nfc_matches_the_reference(s in "(\\PC|[\u{0300}-\u{036F}]){0,40}") {
        prop_assert_eq!(nfc(&s), reference(&s));
        let once = nfc(&s).into_owned();
        prop_assert_eq!(nfc(&once), once.as_str());
    }
}

#[test]
fn simple_upper_case_of_a_character() {
    // QChar::toUpper: the simple mapping; a character whose upper case is several stays.
    for (lower, upper) in [
        ('a', 'A'),
        ('ą', 'Ą'),
        ('ż', 'Ż'),
        ('ж', 'Ж'),
        ('\u{01C6}', '\u{01C4}'),
        ('ß', 'ß'),
        ('\u{0149}', '\u{0149}'),
        ('1', '1'),
        ('中', '中'),
        (' ', ' '),
    ] {
        assert_eq!(to_upper_char(lower), upper, "{lower}");
    }
    // Where the full mapping has one character the simple one is it.
    for c in "zażółć gęślą jaźń".chars() {
        let full = to_upper(&c.to_string());
        assert_eq!(full.chars().count(), 1);
        assert_eq!(to_upper_char(c).to_string(), full);
    }
}
