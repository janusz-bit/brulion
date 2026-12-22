//! `tst_spell_checker.cpp` ported function by function, every row: the checker over word-list
//! backends (Polish and English at once, the personal list and ignored words with their
//! letter-case rules, hyphenated words, "np." with its dot, batches, merged suggestions), the
//! edit distance, the languages a setting means, the 8-bit encodings of Hunspell dictionaries.

#![allow(clippy::type_complexity)] // (the rows are tables)

use std::cell::RefCell;
use std::rc::Rc;

use brulion_spell::*;

/// What a counting backend saw.
#[derive(Default)]
struct Counts {
    checks: usize,
    batches: usize,
    batch_words: Vec<String>,
}

/// A backend that counts its requests and answers `check_all` in one go (as Android does).
struct CountingBackend {
    inner: WordListBackend,
    counts: Rc<RefCell<Counts>>,
}

impl SpellBackend for CountingBackend {
    fn language(&self) -> String {
        self.inner.language()
    }

    fn check(&mut self, word: &str) -> bool {
        self.counts.borrow_mut().checks += 1;
        self.inner.check(word)
    }

    fn suggest(&mut self, word: &str, max: usize) -> Vec<String> {
        self.inner.suggest(word, max)
    }

    fn check_all(&mut self, words: &[String]) -> Vec<bool> {
        let mut counts = self.counts.borrow_mut();
        counts.batches += 1;
        counts.batch_words.extend(words.iter().cloned());
        words.iter().map(|w| self.inner.check(w)).collect()
    }
}

const POLISH: &[&str] = &[
    "kot",
    "pies",
    "zażółć",
    "gęślą",
    "jaźń",
    "biało",
    "czerwony",
    "np.",
    "Kraków",
    "spotkanie",
    "z",
    "kotek",
    "kotka",
    "koty",
];
const ENGLISH: &[&str] = &[
    "cat", "dog", "don't", "team", "meeting", "e.g.", "flag", "ship",
];

fn backends(polish: bool, english: bool) -> Vec<Box<dyn SpellBackend>> {
    let mut out: Vec<Box<dyn SpellBackend>> = Vec::new();
    if polish {
        out.push(Box::new(WordListBackend::new("pl", POLISH)));
    }
    if english {
        out.push(Box::new(WordListBackend::new("en", ENGLISH)));
    }
    out
}

#[test]
fn correct() {
    let none: &[&str] = &[];
    let rows: &[(&str, &str, &[&str], &[&str], bool)] = &[
        ("polish", "zażółć", none, none, true),
        ("english", "meeting", none, none, true),
        ("unknown", "zażułć", none, none, false),
        ("capitalised at a sentence start", "Kot", none, none, true),
        ("in capitals", "KOT", none, none, true),
        ("proper noun needs its capital", "kraków", none, none, false),
        ("proper noun in capitals", "KRAKÓW", none, none, true),
        (
            "decomposed letters",
            "zaz\u{0307}o\u{0301}\u{0142}c\u{0301}",
            none,
            none,
            true,
        ),
        ("typographic apostrophe", "don’t", none, none, true),
        ("hyphenated by parts", "biało-czerwony", none, none, true),
        ("hyphenated across languages", "flag-kot", none, none, true),
        (
            "hyphenated with an unknown part",
            "biało-czrwony",
            none,
            none,
            false,
        ),
        ("hyphenated acronym", "PDF-y", none, &["y"], true),
        ("abbreviation with its dot", "np.", none, none, true),
        ("english abbreviation", "e.g.", none, none, true),
        ("word at a sentence end", "kot.", none, none, true),
        ("abbreviation needs its dot", "np", none, none, false),
        ("personal word", "Brulion", &["Brulion"], none, true),
        (
            "personal word in capitals",
            "BRULION",
            &["Brulion"],
            none,
            true,
        ),
        (
            "personal capital is kept",
            "brulion",
            &["Brulion"],
            none,
            false,
        ),
        (
            "personal small word capitalised",
            "Smartfonik",
            &["smartfonik"],
            none,
            true,
        ),
        (
            "personal word decomposed",
            "z\u{0307}uk",
            &["\u{017c}uk"],
            none,
            true,
        ),
        (
            "personal word with spaces around",
            "żuk",
            &["  żuk "],
            none,
            true,
        ),
        ("app name", "Brulion", none, none, true),
        ("app name possessive", "Brulion’s", none, none, true),
        ("app name possessive ascii", "Brulion's", none, none, true),
        ("app name german genitive", "Brulions", none, none, true),
        ("app name keeps its capital", "brulion's", none, none, false),
        ("personal possessive", "Żaneta's", &["Żaneta"], none, true),
        ("unknown possessive", "Qwrtz's", none, none, false),
        ("ignored", "blablabla", none, &["blablabla"], true),
        ("ignored part", "kot-blabla", none, &["blabla"], true),
        ("empty", "", none, none, true),
        ("only a dot", ".", none, none, true),
    ];
    for (name, word, personal, ignored, correct) in rows {
        let mut checker = SpellChecker::new();
        checker.set_backends(backends(true, true));
        checker.set_personal_words(personal);
        checker.set_ignored_words(ignored);
        assert_eq!(checker.is_correct(word), *correct, "{name}");
        // check_all decides the same.
        assert_eq!(checker.check_all(&[word]), [*correct], "{name}");
    }
}

#[test]
fn one_language() {
    let mut checker = SpellChecker::new();
    checker.set_backends(backends(true, false));
    assert_eq!(checker.languages(), ["pl"]);
    assert!(checker.is_correct("kot"));
    assert!(!checker.is_correct("cat"));
    checker.set_backends(backends(false, true));
    assert!(checker.is_correct("cat"));
    assert!(!checker.is_correct("kot"));
}

#[test]
fn no_backends_nothing_is_wrong() {
    let mut checker = SpellChecker::new();
    assert!(!checker.has_backends());
    assert!(checker.is_correct("asdfgh"));
    assert_eq!(checker.check_all(&["asdfgh", "kot"]), [true, true]);
    assert!(checker.suggestions("asdfgh", 6).is_empty());
}

#[test]
fn personal_list_replaced() {
    let mut checker = SpellChecker::new();
    checker.set_backends(backends(true, true));
    checker.set_personal_words(&["Smartfonik"]);
    assert!(checker.is_correct("Smartfonik"));
    checker.set_personal_words(&[]);
    assert!(!checker.is_correct("Smartfonik"));
}

#[test]
fn a_normalised_personal_list_matches_as_the_words_do_and_is_shared() {
    // Decomposed "ż" (z + U+0307) and padding: normalised once, as `set_personal_words` does.
    let list = WordList::new(&["  Kowalski ", "zaz\u{307}ółć", "", "Kowalski"]);
    assert_eq!(list.len(), 2);
    assert!(!list.is_empty());
    assert!(WordList::default().is_empty());
    for (word, expected) in [
        ("Kowalski", true),
        ("KOWALSKI", true),
        ("kowalski", false),
        ("Zażółć", true),
        ("ZAŻÓŁĆ", true),
        ("zażółć", true),
        ("xyzzy", false),
    ] {
        let mut by_list = SpellChecker::new();
        by_list.set_backends(backends(true, true));
        by_list.set_personal_list(list.clone());
        let mut by_words = SpellChecker::new();
        by_words.set_backends(backends(true, true));
        by_words.set_personal_words(&["  Kowalski ", "zaz\u{307}ółć", "", "Kowalski"]);
        assert_eq!(by_list.is_correct(word), expected, "{word}");
        assert_eq!(by_words.is_correct(word), expected, "{word}");
    }
}

#[test]
fn batches() {
    let pl = Rc::new(RefCell::new(Counts::default()));
    let en = Rc::new(RefCell::new(Counts::default()));
    let mut checker = SpellChecker::new();
    checker.set_backends(vec![
        Box::new(CountingBackend {
            inner: WordListBackend::new("pl", POLISH),
            counts: pl.clone(),
        }),
        Box::new(CountingBackend {
            inner: WordListBackend::new("en", ENGLISH),
            counts: en.clone(),
        }),
    ]);
    checker.set_personal_words(&["Brulion"]);
    let result = checker.check_all(&["kot", "cat", "Brulion", "xyzzy", "biało-czerwony"]);
    assert_eq!(result, [true, true, true, false, true]);
    // One request per backend; the personal word asks neither, the second backend gets only
    // what the first did not know.
    assert_eq!(pl.borrow().batches, 1);
    assert_eq!(en.borrow().batches, 1);
    assert_eq!(
        pl.borrow().batch_words,
        ["kot", "cat", "xyzzy", "biało-czerwony"]
    );
    assert_eq!(en.borrow().batch_words, ["cat", "xyzzy", "biało-czerwony"]);
    assert!(pl.borrow().checks > 0); // the parts of the hyphenated word, one by one
}

#[test]
fn suggestions() {
    let rows: &[(&str, &str, usize, &[&str])] = &[
        ("polish typo", "zażułć", 6, &["zażółć"]),
        ("both languages in turn", "kat", 6, &["kot", "cat", "koty"]),
        ("limited", "kat", 2, &["kot", "cat"]),
        ("transposition", "pise", 6, &["pies"]),
        ("capitalised", "Kat", 2, &["Kot", "Cat"]),
        ("nothing near", "qqqqqqqq", 6, &[]),
        ("dot dropped", "kat.", 1, &["kot"]),
        ("zero", "kat", 0, &[]),
        ("empty", "", 6, &[]),
    ];
    for (name, word, max, expected) in rows {
        let mut checker = SpellChecker::new();
        checker.set_backends(backends(true, true));
        assert_eq!(checker.suggestions(word, *max), *expected, "{name}");
    }
}

#[test]
fn edit_distance_rows() {
    let rows = [
        ("same", "kot", "kot", 0),
        ("substitution", "kot", "kat", 1),
        ("insertion", "kot", "kotek", 2),
        ("transposition", "pies", "pise", 1),
        ("diacritic", "zazolc", "zażółć", 3), // over the limit of 2: 3
        ("empty", "", "ab", 2),
        ("far", "a", "abcdef", 3),
    ];
    for (name, a, b, distance) in rows {
        assert_eq!(edit_distance(a, b, 2), distance, "{name}");
    }
}

#[test]
fn languages() {
    let both: &[&str] = &["pl_PL", "en_US"];
    let rows: &[(&str, &str, &str, &str, &[&str], &[&str])] = &[
        (
            "auto, polish ui",
            "auto",
            "pl",
            "pl_PL",
            both,
            &["pl", "en"],
        ),
        ("auto, english ui", "auto", "en", "en_US", both, &["en"]),
        (
            "auto, english ui, polish system",
            "auto",
            "en",
            "pl-PL",
            both,
            &["en", "pl"],
        ),
        (
            "auto, only english available",
            "auto",
            "pl",
            "pl_PL",
            &["en_GB"],
            &["en"],
        ),
        ("auto, nothing available", "auto", "pl", "pl", &[], &[]),
        ("empty is auto", "", "pl", "C", both, &["pl", "en"]),
        ("polish only", "pl", "en", "en", both, &["pl"]),
        ("english only", "en", "pl", "pl", both, &["en"]),
        ("both", "pl,en", "en", "en", both, &["pl", "en"]),
        (
            "both, english first",
            " EN , pl ",
            "pl",
            "pl",
            both,
            &["en", "pl"],
        ),
        ("unavailable left out", "pl,de", "pl", "pl", both, &["pl"]),
        ("duplicates", "pl,pl_PL,pl", "pl", "pl", both, &["pl"]),
        ("garbage is auto", ",,,!!", "pl", "pl", both, &["pl", "en"]),
    ];
    for (name, setting, ui, system, available, languages) in rows {
        assert_eq!(
            resolve_languages(setting, ui, system, available),
            *languages,
            "{name}"
        );
    }
}

#[test]
fn primary_language_rows() {
    let rows = [
        ("pl_PL", "pl_PL", "pl"),
        ("en-US", "en-US", "en"),
        ("en_GB-ise", "en_GB-ise", "en"),
        ("upper", "PL", "pl"),
        ("three letters", "csb_PL", "csb"),
        ("posix", "pl_PL.UTF-8", "pl"),
        ("C", "C", ""),
        ("empty", "", ""),
        ("too long", "polski", ""),
    ];
    for (name, input, language) in rows {
        assert_eq!(primary_language(input), language, "{name}");
    }
}

#[test]
fn encodings() {
    let rows: &[(&[u8], &str, &[u8])] = &[
        (
            b"ISO8859-2",
            "zażółć gęślą jaźń ŻÓŁĆ ĘŚĄŹŃ",
            b"za\xbf\xf3\xb3\xe6 g\xea\xb6l\xb1 ja\xbc\xf1 \xaf\xd3\xa3\xc6 \xca\xa6\xa1\xac\xd1",
        ),
        (b"iso-8859_2", "ą", b"\xb1"),
        (b"ISO8859-1", "café", b"caf\xe9"),
        (b"ISO8859-15", "€Š", b"\xa4\xa6"),
        (b"UTF-8", "żółw", b"\xc5\xbc\xc3\xb3\xc5\x82w"),
        (b"ISO8859-2", "don't", b"don't"),
    ];
    for (encoding, text, bytes) in rows {
        assert!(is_known_dictionary_encoding(encoding));
        assert_eq!(
            encode_dictionary_text(text, encoding).as_deref(),
            Some(*bytes)
        );
        assert_eq!(decode_dictionary_text(bytes, encoding), *text);
    }
}

#[test]
fn unencodable() {
    assert!(encode_dictionary_text("voilà", b"ISO8859-2").is_none());
    assert!(encode_dictionary_text("ż", b"ISO8859-1").is_none());
    assert!(encode_dictionary_text("¤", b"ISO8859-15").is_none()); // € took its byte
    assert!(encode_dictionary_text("😀", b"ISO8859-2").is_none());
    assert!(encode_dictionary_text("kot", b"KOI8-R").is_none());
    assert!(!is_known_dictionary_encoding(b"KOI8-R"));
    assert!(!is_known_dictionary_encoding(b""));
    // Unknown encodings and broken UTF-8 are read as UTF-8.
    assert_eq!(decode_dictionary_text(b"kot", b"KOI8-R"), "kot");
    assert_eq!(decode_dictionary_text(b"\xff", b"UTF-8"), "\u{FFFD}");
}

#[test]
fn latin2_round_trip() {
    let all: Vec<u8> = (0x20u8..=0xff)
        .filter(|&b| b != 0x7f && !(0x80..0xa0).contains(&b))
        .collect();
    let text = decode_dictionary_text(&all, b"ISO8859-2");
    assert_eq!(text.chars().count(), all.len());
    assert_eq!(encode_dictionary_text(&text, b"ISO8859-2"), Some(all));
}
