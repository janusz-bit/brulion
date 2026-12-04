//! Ported from tests/core/text/tst_text.cpp (every row). Offsets in the C++ rows are UTF-16
//! units; they are converted with brulion-text-offsets where they are compared.

use brulion_text::*;
use brulion_text_offsets::utf8_offset;
use brulion_util::unicode::is_mark;
use proptest::prelude::*;
use rand::{Rng, SeedableRng};
use std::cmp::Ordering;
use unicode_normalization::UnicodeNormalization;

/// The fold as first specified: NFD of the whole string, ł/Ł → l/L, combining marks dropped.
fn whole_string_fold_diacritics(s: &str) -> String {
    s.nfd()
        .map(|c| match c {
            'ł' => 'l',
            'Ł' => 'L',
            c => c,
        })
        .filter(|&c| !is_mark(c))
        .collect()
}

fn whole_string_fold_key(s: &str) -> String {
    whole_string_fold_diacritics(&brulion_util::unicode::to_lower(s))
}

fn hex(s: &str) -> String {
    s.chars()
        .map(|c| format!("{:x}", c as u32))
        .collect::<Vec<_>>()
        .join(" ")
}

const FOLD_RANGES: &[(u32, u32)] = &[
    (0x20, 0x7E),
    (0xA0, 0x24F),
    (0x300, 0x36F),
    (0x370, 0x3FF),
    (0x400, 0x4FF),
    (0x591, 0x5C7),
    (0x1E00, 0x1EFF),
    (0x1F00, 0x1FFF),
    (0x2126, 0x212B),
    (0x3040, 0x30FF),
    (0xAC00, 0xAC40),
    (0xD7A0, 0xD7A3),
    (0x1100, 0x1112),
    (0xF900, 0xF910),
    (0xFB00, 0xFB06),
    (0xFB1D, 0xFB4E),
    (0xFF21, 0xFF5A),
    (0xFE00, 0xFE0F),
    (0x10400, 0x1044F),
    (0x1D15E, 0x1D164),
    (0x1F600, 0x1F64F),
    (0xE0100, 0xE0110),
    (0x130, 0x131),
    (0x141, 0x142),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFF),
];

#[test]
fn fold_concurrently() {
    // (The C++ fills a folding table lazily and checks four threads racing on it; here there is
    // no table, but the folds must still agree from any thread.)
    let all: String = (0x80u32..=0xFFFF).filter_map(char::from_u32).collect();
    let expected_key: String = all
        .chars()
        .map(|c| whole_string_fold_key(&c.to_string()))
        .collect();
    let expected_diacritics: String = all
        .chars()
        .map(|c| whole_string_fold_diacritics(&c.to_string()))
        .collect();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| (fold_key(&all), fold_diacritics(&all))))
            .collect();
        for h in handles {
            let (key, diacritics) = h.join().unwrap();
            assert_eq!(key, expected_key);
            assert_eq!(diacritics, expected_diacritics);
        }
    });
}

#[test]
fn fold_every_code_point() {
    // Folding one character at a time equals the whole-string NFD because NFD's canonical
    // reordering only moves characters with a non-zero combining class, all of them marks.
    for cp in 0..=0x10FFFFu32 {
        let Some(c) = char::from_u32(cp) else {
            continue;
        };
        assert!(
            unicode_normalization::char::canonical_combining_class(c) == 0 || is_mark(c),
            "U+{cp:04X} has a combining class but is no mark"
        );
    }
    let ranges = [(0u32, 0x1FFFF), (0x2F800, 0x2FA1F), (0xE0000, 0xE01EF)];
    for (first, last) in ranges {
        for cp in first..=last {
            let Some(c) = char::from_u32(cp) else {
                continue;
            };
            let one = c.to_string();
            let in_word = format!("Ab{c}Cd");
            for s in [&one, &in_word] {
                let key = fold_key(s);
                assert_eq!(
                    key,
                    whole_string_fold_key(s),
                    "fold_key U+{cp:04X}: {}",
                    hex(&key)
                );
                assert_eq!(
                    fold_diacritics(s),
                    whole_string_fold_diacritics(s),
                    "fold_diacritics U+{cp:04X}"
                );
                assert_eq!(
                    fold_key_with_map(s).text,
                    key,
                    "fold_key_with_map U+{cp:04X}"
                );
            }
        }
    }
}

#[test]
fn fold_random_strings() {
    let mut rng = rand::rngs::StdRng::seed_from_u64(20261017);
    for _ in 0..20000 {
        let len = rng.random_range(1..24);
        let s: String = (0..len)
            .filter_map(|_| {
                let (a, b) = FOLD_RANGES[rng.random_range(0..FOLD_RANGES.len())];
                char::from_u32(a + rng.random_range(0..=b - a))
            })
            .collect();
        let key = fold_key(&s);
        assert_eq!(key, whole_string_fold_key(&s), "fold_key({})", hex(&s));
        assert_eq!(
            fold_diacritics(&s),
            whole_string_fold_diacritics(&s),
            "fold_diacritics({})",
            hex(&s)
        );
        // The map: one offset per folded byte, non-decreasing, each a character start of `s`,
        // then s.len().
        let f = fold_key_with_map(&s);
        assert_eq!(f.text, key);
        assert_eq!(f.map.len(), f.text.len() + 1);
        assert_eq!(*f.map.last().unwrap(), s.len());
        for u in 0..f.text.len() {
            let at = f.map[u];
            assert!(at < s.len() && s.is_char_boundary(at));
            assert!(u == 0 || f.map[u - 1] <= at);
        }
    }
}

#[test]
fn fold_long_text() {
    let paragraph =
        "Zażółć gęślą jaźń — „Środa” o 9:00 🔁 S\u{301}RODA Łódź İstanbul 한국어 ΣΊΣΥΦΟΣ\n";
    let big = paragraph.repeat(50000 / paragraph.chars().count() + 1);
    assert_eq!(fold_key(&big), whole_string_fold_key(&big));
    assert_eq!(fold_diacritics(&big), whole_string_fold_diacritics(&big));
    assert_eq!(fold_key_with_map(&big).text, whole_string_fold_key(&big));
    let huge = paragraph.repeat(2_000_000 / paragraph.chars().count() + 1);
    let start = std::time::Instant::now();
    let folded = fold_key(&huge);
    assert!(folded.len() > 1_000_000);
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

#[test]
fn fold_diacritics_rows() {
    let rows: &[(&str, &str, &str)] = &[
        ("polish", "Zażółć gęślą jaźń", "Zazolc gesla jazn"),
        ("upper", "ŁÓDŹ ĄĘ ĆŃ ŚŻ", "LODZ AE CN SZ"),
        ("nfd input", "s\u{0301}rode\u{0328}", "srode"),
        ("ascii", "Hello, World 123", "Hello, World 123"),
        ("other latin", "Crème brûlée, Ærø", "Creme brulee, Ærø"),
        ("emoji kept", "2026-10-15 🔁 ⏰", "2026-10-15 🔁 ⏰"),
        ("zero width no-break space kept", "Ą\u{FEFF}b", "A\u{FEFF}b"),
        ("empty", "", ""),
    ];
    for (name, input, expected) in rows {
        assert_eq!(fold_diacritics(input), *expected, "{name}");
    }
}

#[test]
fn fold_key_rows() {
    let rows: &[(&str, &str, &str)] = &[
        ("polish", "Zażółć Gęślą Jaźń", "zazolc gesla jazn"),
        ("upper", "ŁÓDŹ Ąę Ćń Śż", "lodz ae cn sz"),
        ("weekday", "Środę", "srode"),
        ("nfd", "S\u{0301}RODA", "sroda"),
        ("dotted I", "İstanbul", "istanbul"),
        ("tokens kept", "2026-10-15 18:30 🔁", "2026-10-15 18:30 🔁"),
        ("variation selector dropped", "⏰️ 9:00", "⏰ 9:00"),
        (
            "zero width no-break space kept",
            "\u{FEFF}Środa",
            "\u{FEFF}sroda",
        ),
    ];
    for (name, input, expected) in rows {
        assert_eq!(fold_key(input), *expected, "{name}");
        assert_eq!(fold_key_with_map(input).text, *expected, "{name}");
    }
}

#[test]
fn fold_key_with_map_slices() {
    let input = "Zadzwoń w śródę";
    let f = fold_key_with_map(input);
    assert_eq!(f.text, "zadzwon w srode");
    assert_eq!(f.map.len(), f.text.len() + 1);
    assert_eq!(*f.map.last().unwrap(), input.len());
    let start = f.text.find("srode").unwrap();
    assert_eq!(&input[f.original_range(start..start + 5)], "śródę");
}

#[test]
fn fold_key_with_map_decomposed() {
    let input = "Termin: w s\u{0301}rode\u{0328}!";
    let f = fold_key_with_map(input);
    assert_eq!(f.text, "termin: w srode!");
    let start = f.text.find("srode").unwrap();
    assert_eq!(
        &input[f.original_range(start..start + 5)],
        "s\u{0301}rode\u{0328}"
    );
}

#[test]
fn fold_key_with_map_astral() {
    let input = "🔁 Jutro";
    let f = fold_key_with_map(input);
    assert_eq!(f.text, "🔁 jutro");
    let start = f.text.find("jutro").unwrap();
    assert_eq!(
        &input[f.to_original(start)..f.to_original(start) + 5],
        "Jutro"
    );
    assert_eq!(f.to_original(0), 0);
    assert_eq!(f.to_original(1000), input.len());
    // Inside a folded character: its original start.
    assert_eq!(f.to_original(2), 0);
}

#[test]
fn fold_replacement_character_stays() {
    // (A lone surrogate cannot reach Rust; the facade's U+FFFD folds to itself.)
    let f = fold_key_with_map("\u{FFFD} Jutro");
    assert_eq!(f.text, "\u{FFFD} jutro");
    assert!(unicode_regex("jutro").is_match(&f.text).unwrap());
}

#[test]
fn is_word_char_rows() {
    for c in ['a', 'Z', 'ą', 'ł', 'Ż', 'ś', '7', '_', '\u{0301}', 'ж'] {
        assert!(is_word_char(c), "word {c}");
    }
    for c in [' ', '-', '.', '#', '\u{00A0}', '(', '–'] {
        assert!(!is_word_char(c), "non-word U+{:x}", c as u32);
    }
    assert!(is_word_char('\u{1D400}')); // MATHEMATICAL BOLD CAPITAL A
    assert!(!is_word_char('\u{1F501}')); // 🔁
}

#[test]
fn whole_word() {
    let s = "Żółw żółwia, (żółw)";
    let at = |u: usize| utf8_offset(s, u);
    assert!(is_whole_word(s, at(0), at(4)));
    assert!(!is_whole_word(s, at(5), at(9)));
    assert!(is_whole_word(s, at(14), at(18)));
    assert!(!is_whole_word(s, at(1), at(4)));
    assert!(!is_whole_word(s, at(3), 100));
    assert!(!is_whole_word(s, 1, at(4))); // (not a character boundary)
    let emoji = "🔁jutro🔁";
    assert!(is_whole_word(
        emoji,
        utf8_offset(emoji, 2),
        utf8_offset(emoji, 7)
    ));
}

#[test]
fn index_of_whole_word_rows() {
    // (name, haystack, needle, case sensitive, expected UTF-16 index or None)
    let rows: &[(&str, &str, &str, bool, Option<usize>)] = &[
        ("skip inside word", "żółwia żółw", "żółw", true, Some(7)),
        ("polish suffix", "Łódź Łódzki", "Łódź", true, Some(0)),
        ("only inside", "Łódzki", "Łódź", true, None),
        (
            "case insensitive",
            "Idę do ŁODZI i łodzi",
            "łodzi",
            false,
            Some(7),
        ),
        ("underscore is a word char", "a_b b", "b", true, Some(4)),
        ("empty needle", "abc", "", true, None),
    ];
    for (name, haystack, needle, cs, expected) in rows {
        assert_eq!(
            index_of_whole_word(haystack, needle, 0, *cs),
            expected.map(|u| utf8_offset(haystack, u)),
            "{name}"
        );
    }
    // Simple case folding as Qt's: ſ is s, and the match is as long as what it matched.
    assert_eq!(find_whole_word("x ſtół y", "STÓŁ", 0, false), Some(2..9));
}

#[test]
fn regex_word_boundaries() {
    // Unicode `\b` and `\s` (the C++ needs UCP for them; the regex crate has them on).
    let s = "Mój żółw idzie";
    assert!(unicode_regex(r"\bżółw\b").is_match(s).unwrap());
    assert!(unicode_regex(r"o\s9").is_match("o\u{00A0}9").unwrap());
    assert!(!unicode_regex(r"^abc\z").is_match("abc\n").unwrap());
    let re = unicode_regex(&whole_word_pattern("żółw"));
    let m = re.find(s).unwrap().unwrap();
    assert_eq!(m.start(), utf8_offset(s, 4));
    assert!(!re.is_match("żółwie").unwrap());
    assert!(!re.is_match("małyżółw").unwrap());
    assert!(!re.is_match("s\u{0301}żółw").unwrap()); // a combining mark is part of the word
    assert!(re.is_match("(żółw)").unwrap());
    assert!(
        unicode_regex(&whole_word_pattern("a.b"))
            .is_match("x a.b y")
            .unwrap()
    );
    assert!(
        !unicode_regex(&whole_word_pattern("a.b"))
            .is_match("x axb y")
            .unwrap()
    );
}

#[test]
fn regex_alternation_rows() {
    assert_eq!(
        regex_alternation(&["a", "abc", "ab", "a.b"]),
        r"a\.b|abc|ab|a"
    );
    assert_eq!(regex_alternation(&["b", "a", "b", ""]), "a|b");
    assert_eq!(regex_alternation::<&str>(&[]), "");
    let re = unicode_regex(&format!(
        "^(?:{})",
        regex_alternation(&["pt", "ptk", "środa"])
    ));
    assert_eq!(re.find("ptk").unwrap().unwrap().as_str(), "ptk");
    assert_eq!(re.find("środa").unwrap().unwrap().as_str(), "środa");
}

#[test]
fn split_lines_rows() {
    let lines = split_lines("a\nb\r\nc\rd");
    assert_eq!(
        lines,
        vec![
            Line {
                text: "a",
                eol: Eol::Lf,
                start: 0
            },
            Line {
                text: "b",
                eol: Eol::CrLf,
                start: 2
            },
            Line {
                text: "c",
                eol: Eol::Cr,
                start: 5
            },
            Line {
                text: "d",
                eol: Eol::None,
                start: 7
            },
        ]
    );
    let rows: &[(&str, &str, &[&str])] = &[
        ("empty", "", &[""]),
        ("trailing newline", "x\n", &["x", ""]),
        ("only crlf", "\r\n\r\n", &["", "", ""]),
        ("cr cr lf", "a\r\r\nb", &["a", "", "b"]),
        (
            "polish",
            "zażółć\r\ngęślą\njaźń",
            &["zażółć", "gęślą", "jaźń"],
        ),
    ];
    for (name, content, texts) in rows {
        let lines = split_lines(content);
        assert_eq!(
            lines.iter().map(|l| l.text).collect::<Vec<_>>(),
            *texts,
            "{name}"
        );
        assert!(lines.last().unwrap().eol.is_none(), "{name}");
    }
}

#[test]
fn round_trip_rows() {
    for content in [
        "",
        "a",
        "a\r\nb\nc\r",
        "zażółć\r\ngęślą\njaźń\n",
        "\n\n\r\r\n",
        "- [ ] Zadanie ⏰ 2026-10-15 09:00\r\n  - dziecko\r\n",
    ] {
        assert_eq!(join_lines(&split_lines(content)), content);
        for l in split_lines(content) {
            assert_eq!(&content[l.start..l.start + l.text.len()], l.text);
        }
    }
}

#[test]
fn eol() {
    assert_eq!(detect_eol("a\r\nb\nc"), Eol::CrLf);
    assert_eq!(detect_eol("a\nb\r\nc"), Eol::Lf);
    assert_eq!(detect_eol("a\rb"), Eol::Cr);
    assert_eq!(detect_eol("single"), Eol::Lf);
    assert_eq!(detect_eol(""), Eol::Lf);
    let lines = split_lines("a\r\nb");
    assert_eq!(preferred_eol(&lines, 0), Eol::CrLf);
    assert_eq!(preferred_eol(&lines, 1), Eol::CrLf);
    assert_eq!(preferred_eol(&lines, 99), Eol::CrLf);
    assert_eq!(preferred_eol(&split_lines("single"), 0), Eol::Lf);
    assert_eq!(Eol::CrLf.as_str(), "\r\n");
}

#[test]
fn split_lines_large() {
    let big = "Linia ąę\r\n".repeat(100_000);
    let lines = split_lines(&big);
    assert_eq!(lines.len(), 100_001);
    assert_eq!(join_lines(&lines), big);
}

#[test]
fn compare_names_rows() {
    let rows: &[(&str, &str, &str, i32)] = &[
        ("ć after c, before d", "Ćwiczenia", "Dom", -1),
        ("c before ć", "Cyrk", "Ćwiczenia", -1),
        ("ł before m", "Łódź", "Mama", -1),
        ("l before ł", "Lublin", "Łódź", -1),
        ("z before ż", "Zakupy", "Żagle", -1),
        ("ź before ż", "Źródła", "Żagle", -1),
        ("ś after s, before t", "Śląsk", "Tatry", -1),
        ("ś after every s", "Szczecin", "Śląsk", -1),
        ("ą after a", "Azja", "Ąb", -1),
        ("numbers by value", "Rozdział 2", "Rozdział 10", -1),
        ("leading zeros ignored", "Rozdział 007", "Rozdział 8", -1),
        ("numbers before letters", "2026", "Archiwum", -1),
        ("case-insensitive", "apple", "Banana", -1),
        ("case ties by code units", "Dom", "dom", -1),
        ("prefix first", "Dom", "Dom Jana", -1),
        ("space before letters", "Dom Jana", "Doma", -1),
        ("other accents like the base letter", "éclair", "ecz", -1),
        ("NFD like NFC", "Z\u{0307}agle", "Zakupy", 1),
        ("equal", "Żółw", "Żółw", 0),
        ("empty first", "", "a", -1),
        ("both empty", "", "", 0),
        ("emoji after letters", "😀", "Zebra", 1),
        // (The C++ row with a lone surrogate reaches Rust as U+FFFD.)
        ("replacement character after letters", "\u{FFFD}", "a", 1),
        // Ties by UTF-16 units, as QString::compare: U+FF5E before an astral letter.
        ("ties by UTF-16 units", "x\u{1D400}", "x\u{1D400}", 0),
    ];
    let sign = |o: Ordering| o as i32;
    for (name, a, b, expected) in rows {
        let ab = compare_names(a, b);
        assert_eq!(sign(ab), *expected, "{name}");
        assert_eq!(compare_names(b, a), ab.reverse(), "{name}");
        assert_eq!(
            compare_name_keys(&name_sort_key(a), a, &name_sort_key(b), b),
            ab,
            "{name}"
        );
    }
    // The tie-break: "\u{FFFD}" (one unit, 0xFFFD) after "\u{1F600}" (0xD83D …) in UTF-16.
    assert_eq!(
        compare_names("\u{1F600}", "\u{FFFD}"),
        compare_names("\u{1F600}", "\u{FFFD}")
    );
}

#[test]
fn compare_names_sorts_polish_list() {
    let mut names = vec![
        "Żagle",
        "Zakupy",
        "Łódź",
        "Śląsk",
        "Ćwiczenia",
        "Rozdział 10",
        "Rozdział 2",
        "ąb",
        "Azja",
        "lody",
        "Mama",
    ];
    names.sort_by(|a, b| compare_names(a, b));
    assert_eq!(
        names,
        [
            "Azja",
            "ąb",
            "Ćwiczenia",
            "lody",
            "Łódź",
            "Mama",
            "Rozdział 2",
            "Rozdział 10",
            "Śląsk",
            "Zakupy",
            "Żagle"
        ]
    );
}

fn reference_fnv(bytes: &[u8]) -> String {
    let mut h: u64 = 14695981039346656037;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(1099511628211);
    }
    format!("{h:016x}")
}

#[test]
fn fnv_vectors() {
    assert_eq!(fnv1a64_hex(b""), "cbf29ce484222325");
    assert_eq!(fnv1a64_hex(b"a"), "af63dc4c8601ec8c");
    assert_eq!(fnv1a64_hex(b"foobar"), "85944171f73967e8");
    assert_eq!(fnv1a64(b"a"), 0xaf63dc4c8601ec8c);
}

#[test]
fn fnv_reference() {
    let long = "x".repeat(10_000);
    for input in [
        "Zażółć gęślą jaźń",
        "ĄĆĘŁŃÓŚŹŻ ąćęłńóśźż",
        "- [ ] Zadzwonić do mamy ⏰ 2026-10-14 18:00 🔁 every week",
        "😀👍🏽 emoji + 漢字",
        long.as_str(),
    ] {
        assert_eq!(content_hash(input), reference_fnv(input.as_bytes()));
        assert_eq!(
            fnv1a64_hex(input.as_bytes()),
            reference_fnv(input.as_bytes())
        );
        assert_eq!(content_hash(input).len(), 16);
    }
}

#[test]
fn fnv_in_pieces() {
    let long = vec![b'x'; 100_000];
    let rows: &[(&[u8], usize)] = &[
        (b"", 1),
        ("Zażółć gęślą jaźń".as_bytes(), 1),
        ("Łódź, ul. Żółta 5".as_bytes(), 3),
        ("ąćęłńóśźż".as_bytes(), 1000),
        (&long, 4096),
    ];
    for (input, piece) in rows {
        let mut hash = Fnv1a64::new();
        for chunk in input.chunks(*piece) {
            hash.add(chunk);
        }
        hash.add(&[]);
        assert_eq!(hash.value(), fnv1a64(input));
        assert_eq!(hash.hex(), fnv1a64_hex(input));
    }
}

#[test]
fn fnv_bytes() {
    let random: Vec<u8> = (0..4096u32)
        .map(|i| ((i * 7919 + 13) & 0xff) as u8)
        .collect();
    assert_eq!(fnv1a64_hex(&random), reference_fnv(&random));
}

#[test]
fn fnv_distinguishes() {
    assert_ne!(content_hash("notatka"), content_hash("notatk\u{0430}"));
    assert_ne!(content_hash("\u{017C}"), content_hash("z\u{0307}"));
    assert_ne!(content_hash("a\nb"), content_hash("a\r\nb"));
    assert_eq!(content_hash("0").len(), 16);
}

#[test]
fn decode_text_rows() {
    let mut bom = b"\xEF\xBB\xBF".to_vec();
    bom.extend_from_slice("ćma\r\n".as_bytes());
    let rows: Vec<(&str, Vec<u8>, &str)> = vec![
        (
            "utf-8",
            "Zażółć gęślą jaźń".as_bytes().to_vec(),
            "Zażółć gęślą jaźń",
        ),
        ("utf-8 bom", bom, "ćma\r\n"),
        ("utf-16 le bom", b"\xFF\xFE\x7C\x01".to_vec(), "ż"),
        ("utf-16 be bom", b"\xFE\xFF\x01\x7A".to_vec(), "ź"),
        ("windows-1250", b"\xA3\xF3d\x9F".to_vec(), "Łódź"),
        (
            "windows-1252",
            b"na\xEFve \x93q\x94".to_vec(),
            "naïve \u{201C}q\u{201D}",
        ),
        ("lone continuation byte", b"a\x80".to_vec(), "a\u{20AC}"),
    ];
    for (name, bytes, expected) in rows {
        assert_eq!(decode_text(&bytes), expected, "{name}");
    }
}

#[test]
fn decoders_as_qt() {
    // Printed by Qt 6.12's QStringDecoder: one U+FFFD per bad byte, a BOM at the start skipped,
    // a cut UTF-16 unit is U+FFFD.
    let utf8 = |b: &[u8]| decode_text_as(b, TextEncoding::Utf8);
    assert_eq!(
        utf8(b"\xE2\x82\x41\xF0\x9F\x98\xC3"),
        "\u{FFFD}\u{FFFD}A\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}"
    );
    assert_eq!(utf8(b"\xED\xA0\x80\xC0\xAF\xFF"), "\u{FFFD}".repeat(6));
    assert_eq!(utf8(b"\xE0\x80\x80"), "\u{FFFD}".repeat(3));
    assert_eq!(utf8(b"\xF4\x90\x80\x80"), "\u{FFFD}".repeat(4));
    assert_eq!(utf8(b"\xE2\x28\xA1"), "\u{FFFD}(\u{FFFD}");
    assert_eq!(utf8(b"\xF0\x28\x8C\xBC"), "\u{FFFD}(\u{FFFD}\u{FFFD}");
    assert_eq!(utf8(b"a\xEF\xBB\xBFb"), "a\u{FEFF}b");
    assert_eq!(utf8(b"\xEF\xBB\xBF\xEF\xBB\xBFb"), "b");
    let le = |b: &[u8]| decode_text_as(b, TextEncoding::Utf16Le);
    assert_eq!(le(b"\x41\x00\x42"), "A\u{FFFD}");
    assert_eq!(le(b"\x3D\xD8\x41\x00"), "\u{FFFD}A"); // (Qt keeps the lone surrogate)
    assert_eq!(le(b"\xFF\xFE\xFF\xFE\x41\x00"), "A");
    assert_eq!(
        decode_text_as(b"\x00\x41\xFE\xFF\x00\x42", TextEncoding::Utf16Be),
        "A\u{FEFF}B"
    );
    assert_eq!(
        decode_text_as(b"\xB1\xB6\xBC", TextEncoding::Iso8859_2),
        "ąśź"
    );
    assert_eq!(
        decode_text_as(b"\xB9\x9C\x9F", TextEncoding::Windows1250),
        "ąśź"
    );
}

#[test]
fn detect_encodings() {
    let d = |b: &[u8]| detect_encoding(b);
    assert_eq!(
        d(b"\xEF\xBB\xBFx"),
        DetectedEncoding {
            encoding: TextEncoding::Utf8,
            bom: true
        }
    );
    assert_eq!(
        d(b"\xFF\xFEx\x00"),
        DetectedEncoding {
            encoding: TextEncoding::Utf16Le,
            bom: true
        }
    );
    assert_eq!(
        d(b"\xFE\xFF\x00x"),
        DetectedEncoding {
            encoding: TextEncoding::Utf16Be,
            bom: true
        }
    );
    assert_eq!(d(b"a\x00b\x00c\x00").encoding, TextEncoding::Utf16Le);
    assert_eq!(d(b"\x00a\x00b\x00c").encoding, TextEncoding::Utf16Be);
    assert_eq!(d("Zażółć".as_bytes()).encoding, TextEncoding::Utf8);
    assert_eq!(
        d(b"\xB1\xB6\xBC wsz\xB1d").encoding,
        TextEncoding::Iso8859_2
    );
    assert_eq!(
        d(b"\xB9\x9C\x9F \xB3\xF3d\x9F").encoding,
        TextEncoding::Windows1250
    );
    assert_eq!(d(b"caf\xE9 cr\xE8me").encoding, TextEncoding::Windows1252);
    // A sample cut inside a character is still UTF-8.
    let mut long = "ą".repeat(40_000).into_bytes();
    long.truncate(65_537);
    long.extend_from_slice("żółw".as_bytes());
    assert_eq!(d(&long).encoding, TextEncoding::Utf8);
}

#[test]
fn encoding_names() {
    for e in [
        TextEncoding::Utf8,
        TextEncoding::Utf16Le,
        TextEncoding::Utf16Be,
        TextEncoding::Windows1250,
        TextEncoding::Windows1252,
        TextEncoding::Iso8859_2,
    ] {
        assert_eq!(encoding_from_name(encoding_name(e)), Some(e));
    }
    assert_eq!(
        encoding_from_name(" CP1250 "),
        Some(TextEncoding::Windows1250)
    );
    assert_eq!(encoding_from_name("Latin-2"), Some(TextEncoding::Iso8859_2));
    assert_eq!(encoding_from_name("UTF_8"), Some(TextEncoding::Utf8));
    assert_eq!(encoding_from_name("koi8-r"), None);
}

proptest! {
    #[test]
    fn lines_round_trip(s in "[a-zą\r\n ]{0,40}") {
        prop_assert_eq!(join_lines(&split_lines(&s)), s);
    }

    #[test]
    fn fold_map_stays_on_boundaries(s in "\\PC{0,30}") {
        let f = fold_key_with_map(&s);
        prop_assert_eq!(&f.text, &fold_key(&s));
        prop_assert_eq!(f.map.len(), f.text.len() + 1);
        for &at in &f.map {
            prop_assert!(s.is_char_boundary(at));
        }
    }

    #[test]
    fn names_order_is_total(a in "[a-zA-ZąćęłńóśźżĄĆĘŁŃÓŚŹŻ0-9 ]{0,12}", b in "[a-zA-ZąćęłńóśźżĄĆĘŁŃÓŚŹŻ0-9 ]{0,12}") {
        let ab = compare_names(&a, &b);
        prop_assert_eq!(compare_names(&b, &a), ab.reverse());
        prop_assert_eq!(ab == Ordering::Equal, a == b);
    }

    #[test]
    fn decoding_never_fails(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
        let _ = decode_text(&bytes);
        for e in [TextEncoding::Utf8, TextEncoding::Utf16Le, TextEncoding::Utf16Be, TextEncoding::Iso8859_2] {
            let _ = decode_text_as(&bytes, e);
        }
    }
}
