//! `tst_qr.cpp` ported function by function, every row: codes that read back as their text (the
//! test's own reader, `qrdecode`), the smallest version and as much error correction as it allows,
//! the text of a note's codes (Markdown with its title after the frontmatter, plain text) and that
//! text cut into codes — joined again byte for byte, never inside a character.

mod qrdecode;

use brulion_qr::*;
use unicode_segmentation::UnicodeSegmentation;

fn ecc_letter(ecc: Ecc) -> char {
    match ecc {
        Ecc::Low => 'L',
        Ecc::Medium => 'M',
        Ecc::Quartile => 'Q',
        Ecc::High => 'H',
    }
}

/// `text` repeated until it is `count` UTF-16 units or more.
fn repeated(text: &str, count: usize) -> String {
    let mut out = String::new();
    while out.encode_utf16().count() < count {
        out += text;
    }
    out
}

/// The places `text` may be cut between characters (grapheme cluster boundaries).
fn grapheme_boundaries(text: &str) -> Vec<usize> {
    let mut out = vec![0];
    out.extend(text.grapheme_indices(true).map(|(i, g)| i + g.len()));
    out
}

#[test]
fn reads_back() {
    let rows = [
        ("empty", String::new()),
        ("ascii", "Ala ma kota".into()),
        ("polish", "Zażółć gęślą jaźń — ĄĆĘŁŃÓŚŹŻ".into()),
        ("emoji", "Lista 🛒: mleko, chleb ☕ 👨‍👩‍👧".into()),
        (
            "markdown",
            "# Zakupy\n\n- [ ] mleko\n- [x] chleb ✅ 2026-11-13\n  - razowy\n".into(),
        ),
        ("version 9, 8-bit count", repeated("ż", 115)),
        ("version 10, 16-bit count", repeated("ż", 116)),
        ("version 7, version information", repeated("abc", 150)),
        ("full", repeated("zażółć ", 1876)),
        ("most bytes", "x".repeat(MAX_BYTES)),
    ];
    for (name, text) in rows {
        assert!(text.len() <= MAX_BYTES, "{name}");
        let code = encode(&text).unwrap_or_else(|| panic!("{name}: no code"));
        assert_eq!(code.size, code.version * 4 + 17, "{name}");
        assert_eq!(
            code.modules.len(),
            (code.size * code.size) as usize,
            "{name}"
        );
        let decoded = qrdecode::decode(code.size, &code.modules)
            .unwrap_or_else(|why| panic!("{name}: {why}"));
        assert_eq!(decoded.bytes, text.as_bytes(), "{name}");
        assert_eq!(decoded.version, code.version, "{name}");
        assert_eq!(decoded.ecc, ecc_letter(code.ecc), "{name}");
        assert_eq!(decoded.mask, code.mask, "{name}");
        assert!((0..=7).contains(&code.mask), "{name}");
    }
}

#[test]
fn smallest_version() {
    let rows = [
        (0, 1, 'H'),
        (7, 1, 'H'),
        (8, 1, 'Q'),
        (11, 1, 'Q'),
        (12, 1, 'M'),
        (14, 1, 'M'),
        (15, 1, 'L'),
        (17, 1, 'L'),
        (18, 2, 'Q'),
        (32, 2, 'L'),
        (2953, 40, 'L'),
    ];
    for (bytes, version, ecc) in rows {
        let code = encode_bytes(&vec![b'a'; bytes]).unwrap();
        assert_eq!(code.version, version, "{bytes}");
        assert_eq!(ecc_letter(code.ecc), ecc, "{bytes}");
    }
}

#[test]
fn too_long() {
    assert!(encode_bytes(&vec![b'a'; MAX_BYTES + 1]).is_none());
    // 2 bytes a letter: 1477 letters are 2954 bytes.
    assert!(encode(&"ą".repeat(1477)).is_none());
    assert!(encode(&"ą".repeat(1476)).is_some());
    assert!(encode_bytes(&vec![b'a'; 10_000]).is_none());
    let none = Code::default();
    assert_eq!(none.size, 0);
    assert!(!none.dark(0, 0));
}

#[test]
fn outside_is_light() {
    let code = encode("Brulion").unwrap();
    assert!(code.dark(0, 0)); // a finder pattern's corner
    assert!(!code.dark(-1, 0));
    assert!(!code.dark(0, -1));
    assert!(!code.dark(code.size, 0));
    assert!(!code.dark(0, code.size));
}

#[test]
fn utf8_size_rows() {
    // (The C++ rows with lone surrogates have no counterpart: a `&str` cannot hold one; the
    // bridge's U+FFFD is what the C++ code holds for one.)
    for text in [
        "",
        "abc",
        "żółć",
        "€ 10",
        "🛒☕",
        "a\u{0328}",
        "\u{fffd}a",
        "a\u{fffd}",
    ] {
        assert_eq!(utf8_size(text), text.len());
        let code = encode(text).unwrap();
        let decoded = qrdecode::decode(code.size, &code.modules).unwrap();
        assert_eq!(decoded.bytes, text.as_bytes());
    }
}

#[test]
fn note_text_rows() {
    let list = "- mleko\n- [ ] chleb\n- [x] masło\n  - zagnieżdżone\n";
    let rows: Vec<(&str, String, bool, &str, &str)> = vec![
        (
            "title",
            "- mleko\n- chleb\n".into(),
            false,
            "Zakupy",
            "# Zakupy\n\n- mleko\n- chleb",
        ),
        (
            "no title",
            "- mleko\n- chleb\n".into(),
            false,
            "",
            "- mleko\n- chleb",
        ),
        (
            "own title",
            "# Lista na sobotę\n\n- mleko\n".into(),
            false,
            "Zakupy",
            "# Lista na sobotę\n\n- mleko",
        ),
        (
            "own setext title",
            "Lista\n=====\n\n- mleko\n".into(),
            false,
            "Zakupy",
            "Lista\n=====\n\n- mleko",
        ),
        (
            "second level heading",
            "## Sobota\n- mleko\n".into(),
            false,
            "Zakupy",
            "# Zakupy\n\n## Sobota\n- mleko",
        ),
        (
            "frontmatter",
            "---\ntags: dom\n---\n- mleko\n".into(),
            false,
            "Zakupy",
            "---\ntags: dom\n---\n# Zakupy\n\n- mleko",
        ),
        (
            "frontmatter, blank line",
            "---\ntags: dom\n---\n\n- mleko\n".into(),
            false,
            "Zakupy",
            "---\ntags: dom\n---\n\n# Zakupy\n\n- mleko",
        ),
        (
            "frontmatter, own title",
            "---\ntags: dom\n---\n# Plan\n".into(),
            false,
            "Zakupy",
            "---\ntags: dom\n---\n# Plan",
        ),
        (
            "page properties",
            "tags:: dom\nicon:: 🛒\n\n- mleko\n".into(),
            false,
            "Zakupy",
            "tags:: dom\nicon:: 🛒\n\n# Zakupy\n\n- mleko",
        ),
        ("crlf", "- a\r\n- b\r\n".into(), false, "", "- a\n- b"),
        ("cr", "- a\r- b\r".into(), false, "T", "# T\n\n- a\n- b"),
        ("bom", "\u{feff}- a\n".into(), false, "", "- a"),
        (
            "blank lines around",
            "\n\n  \n- a\n\n\n  ".into(),
            false,
            "",
            "- a",
        ),
        (
            "indented first line",
            "\n    kod\n".into(),
            false,
            "",
            "    kod",
        ),
        (
            "title on one line",
            "- a\n".into(),
            false,
            "  Dwa\nwiersze  ",
            "# Dwa wiersze\n\n- a",
        ),
        ("empty", String::new(), false, "Zakupy", ""),
        ("blank", "  \n\n\t\n".into(), false, "Zakupy", ""),
        (
            "frontmatter only",
            "---\ntags: dom\n---\n".into(),
            false,
            "Zakupy",
            "",
        ),
        (
            "page properties only",
            "tags:: dom\n".into(),
            true,
            "Zakupy",
            "",
        ),
        (
            "plain",
            list.into(),
            true,
            "",
            "• mleko\n☐ chleb\n☑ masło\n  • zagnieżdżone",
        ),
        (
            "plain, title",
            list.into(),
            true,
            "Zakupy",
            "Zakupy\n\n• mleko\n☐ chleb\n☑ masło\n  • zagnieżdżone",
        ),
        (
            "plain, own title",
            "# Lista\n\nTekst **pogrubiony** i [[Strona|link]].\n".into(),
            true,
            "Zakupy",
            "Lista\n\nTekst pogrubiony i link.",
        ),
        (
            "plain, frontmatter",
            "---\na: b\n---\nTreść\n".into(),
            true,
            "T",
            "T\n\nTreść",
        ),
        (
            "plain, block id",
            "- zadanie ^abc123\n".into(),
            true,
            "",
            "• zadanie",
        ),
        ("plain, crlf", "- a\r\n- b\r\n".into(), true, "", "• a\n• b"),
    ];
    for (name, markdown, plain, title, expected) in rows {
        let options = NoteTextOptions {
            format: if plain {
                TextFormat::PlainText
            } else {
                TextFormat::Markdown
            },
            title: title.into(),
            block_text: None,
        };
        assert_eq!(note_text(&markdown, &options), expected, "{name}");
    }
}

#[test]
fn block_references() {
    let block_text = |id: &str| {
        if id == "abc123" {
            "tekst bloku".to_owned()
        } else {
            String::new()
        }
    };
    let mut options = NoteTextOptions {
        format: TextFormat::PlainText,
        title: String::new(),
        block_text: Some(&block_text),
    };
    let text = note_text("- Zobacz ((abc123)) i ((nieznany))\n", &options);
    assert!(text.contains("tekst bloku"), "{text}");
    assert!(!text.contains("((abc123))"), "{text}");
    // Markdown keeps the references as written.
    options.format = TextFormat::Markdown;
    assert_eq!(
        note_text("- Zobacz ((abc123))\n", &options),
        "- Zobacz ((abc123))"
    );
}

#[test]
fn has_own_title_rows() {
    let rows = [
        ("heading", "# Plan\n", true),
        ("setext", "Plan\n===\n", true),
        ("after frontmatter", "---\na: b\n---\n# Plan\n", true),
        ("after page properties", "tags:: dom\n\n# Plan\n", true),
        ("second level", "## Plan\n", false),
        ("later", "Tekst\n\n# Plan\n", false),
        ("in a list", "- # Plan\n", false),
        ("empty", "", false),
    ];
    for (name, markdown, own) in rows {
        assert_eq!(has_own_title(markdown), own, "{name}");
    }
}

#[test]
fn split_small() {
    assert!(split_text("", MAX_BYTES).is_empty());
    assert_eq!(split_text("abc", MAX_BYTES), ["abc"]);
    let full = "x".repeat(MAX_BYTES);
    assert_eq!(split_text(&full, MAX_BYTES), std::slice::from_ref(&full));
    assert_eq!(split_text(&(full + "x"), MAX_BYTES).len(), 2);
}

#[test]
fn split_joins() {
    let rows: Vec<(&str, String, usize, i64)> = vec![
        ("sentences", repeated("Ala ma kota. ", 13_000), 2953, 5),
        (
            "lines",
            repeated("Linia: zażółć gęślą jaźń\n", 9000),
            2953,
            -1,
        ),
        ("one word", "x".repeat(5000), 2953, 2),
        ("polish letters", "ż".repeat(3000), 2953, 3),
        ("emoji", repeated("🛒", 2000), 2953, 2),
        ("combining marks", repeated("a\u{0328}", 4000), 2953, 3),
        ("emoji sequences", repeated("👨‍👩‍👧", 3000), 2953, -1),
        ("small codes", repeated("Zażółć gęślą jaźń. ", 500), 100, 8),
        // "a🛒b" in 4 bytes a part (1 is taken as 4): no two parts hold it.
        ("tiny codes", "a🛒b".into(), 1, 3),
        (
            "a cluster too large",
            format!("a{}", "\u{0301}".repeat(3000)),
            2953,
            3,
        ),
    ];
    for (name, text, max_bytes, parts) in rows {
        let split = split_text(&text, max_bytes);
        assert_eq!(split.concat(), text, "{name}");
        let limit = max_bytes.max(4);
        let fewest = text.len().div_ceil(limit);
        let want = if parts < 0 { fewest } else { parts as usize };
        assert_eq!(split.len(), want, "{name}");
        let boundaries = grapheme_boundaries(&text);
        let mut at = 0;
        for part in &split {
            assert!(!part.is_empty(), "{name}");
            assert!(part.len() <= limit, "{name}: {}", part.len());
            if name != "a cluster too large" {
                assert!(
                    boundaries.contains(&at),
                    "{name}: a part starts inside a character at {at}"
                );
            }
            at += part.len();
        }
    }
}

#[test]
fn split_evenly() {
    // About the same size each, not one full code and a few bytes left.
    let two = split_text(&"x".repeat(5000), MAX_BYTES);
    assert_eq!(two.len(), 2);
    assert_eq!(two[0].len(), 2500);
    assert_eq!(two[1].len(), 2500);
    let three = split_text(&"x".repeat(MAX_BYTES * 2 + 3), MAX_BYTES);
    assert_eq!(three.len(), 3);
    for part in &three {
        assert!((1960..=1975).contains(&part.len()));
    }
}

#[test]
fn split_at_line_breaks() {
    // After a line break near the even share, else after a space.
    let lines = repeated("Pozycja listy zakupów numer sto.\n", 5000); // 34 bytes a line
    let parts = split_text(&lines, MAX_BYTES);
    assert_eq!(parts.len(), 2);
    assert!(parts[0].ends_with('\n'));
    assert!(parts[0].len().abs_diff(parts[1].len()) <= 2 * 34);

    let words = repeated("słowo ", 5000).trim().to_owned();
    let cut = split_text(&words, MAX_BYTES);
    assert_eq!(cut.len(), 2);
    assert!(cut[0].ends_with(' '));

    // A line break far from the share does not make the parts uneven: a space near it wins.
    let mixed = format!("Krótki wiersz\n{}", repeated("wyraz ", 4000));
    let even = split_text(&mixed, MAX_BYTES);
    assert_eq!(even.len(), 2);
    assert!(even[0].ends_with(' '));
    assert!(even[0].len().abs_diff(even[1].len()) < 600);
}

#[test]
fn note_in_codes() {
    // A long note: its text in codes that read back and join into the note.
    let note: String = (1..=120)
        .map(|i| format!("- [ ] Zadanie {i}: zadzwonić do pani Łucji w sprawie żółtej ściany 🎨\n"))
        .collect();
    let options = NoteTextOptions {
        title: "Remont".into(),
        ..NoteTextOptions::default()
    };
    let text = note_text(&note, &options);
    assert!(text.starts_with("# Remont\n\n- [ ] Zadanie 1:"));
    let parts = split_text(&text, MAX_BYTES);
    assert_eq!(parts.len(), text.len().div_ceil(MAX_BYTES));
    assert!(parts.len() >= 3);
    let mut joined = Vec::new();
    for part in &parts {
        let code = encode(part).unwrap();
        joined.extend(qrdecode::decode(code.size, &code.modules).unwrap().bytes);
    }
    assert_eq!(joined, text.as_bytes());
}

#[test]
fn qt_grapheme_bugs_not_copied() {
    // (Rust only) where Qt 6.12's grapheme finder cuts a character next to a Devanagari consonant
    // (the crate's docs), the parts here keep it whole: the emoji, the CR LF.
    for (text, max) in [("☕😀क", 4), ("😀 क😀क्ष", 9), ("द\r\nद\r\n", 4)] {
        let parts = split_text(text, max);
        assert_eq!(parts.concat(), text);
        let boundaries = grapheme_boundaries(text);
        let mut at = 0;
        for part in &parts {
            assert!(part.len() <= max, "{text:?}: {part:?}");
            assert!(boundaries.contains(&at), "{text:?}: {parts:?}");
            at += part.len();
        }
    }
    // A Devanagari conjunct is one cluster (UAX #29's GB9c, as Qt has it).
    assert_eq!(split_text("क्षक्ष", 9), ["क्ष", "क्ष"]);
}

#[test]
fn flags_after_an_emoji_pair_as_qt_pairs_them() {
    // Qt's finder pairs regional indicators after an emoji from the second one ("☕🇵🇱" is ☕, 🇵,
    // 🇱): a part may end between a flag's indicators there, as in the C++.
    assert_eq!(brulion_qt::graphemes("☕🇵🇱").count(), 3);
    assert_eq!(split_text("☕🇵🇱", 7), ["☕🇵", "🇱"]);
    // Elsewhere a flag stays whole.
    assert_eq!(split_text("a🇵🇱b", 9), ["a", "🇵🇱b"]);
}
