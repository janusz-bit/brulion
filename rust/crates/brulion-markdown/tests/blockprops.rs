//! Block properties (`markdown/blockprops.h`). The C++ has no markdown test of its own for them:
//! pureEdits (+ _data) is ported from `tests/core/extensions/tst_extensions_api.cpp` (it calls
//! `markdown::setBlockProperty` through a wrapper); the other functions here pin the header's
//! promises (no C++ rows exist for them).

use brulion_markdown::{block_property_text, is_block_property_key, set_block_property};

#[test]
fn pure_edits() {
    let rows: &[(&str, &str, &str)] = &[
        (
            "property after the text",
            "- a\n- b\n",
            "- a\n  k:: v\n- b\n",
        ),
        ("numbered item", "12. a\n", "12. a\n    k:: v\n"),
        (
            "after other properties",
            "- a\n  x:: 1\n  - dziecko\n",
            "- a\n  x:: 1\n  k:: v\n  - dziecko\n",
        ),
        ("tabs", "\t- a\n", "\t- a\n\t  k:: v\n"),
        ("no final break", "- a", "- a\n  k:: v"),
        ("value replaced", "- a\n  K:: stare\n", "- a\n  K:: v\n"),
    ];
    for &(name, content, expected) in rows {
        let lines = content.split('\n').count();
        assert_eq!(
            set_block_property(content, 0, lines - 1, "k", "v").as_deref(),
            Some(expected),
            "{name}"
        );
    }
}

/// (name, content, line, own end line, key, value, expected)
type SetRow = (
    &'static str,
    &'static str,
    usize,
    usize,
    &'static str,
    &'static str,
    Option<&'static str>,
);

#[test]
fn set_property_cases() {
    // (name, content, line, own end line, key, value, expected)
    let rows: &[SetRow] = &[
        (
            "crlf kept",
            "- zadanie\r\n  ilość:: 2\r\n- inne\r\n",
            0,
            1,
            "ilość",
            "3",
            Some("- zadanie\r\n  ilość:: 3\r\n- inne\r\n"),
        ),
        (
            // The C++ joins the lone "\r" and the empty line's "\n" into one "\r\n" (docs/RUST.md).
            "a removed line between a lone cr and an empty line",
            "- zadanie żółw\n  Key:: x\r  Key:: x\n\n",
            0,
            2,
            "key",
            "v",
            Some("- zadanie żółw\n  Key:: v\r\n"),
        ),
        (
            "empty value between a lone cr and an empty line",
            "- a\r  k:: 1\n\n- b",
            0,
            1,
            "k",
            "",
            Some("- a\r\n- b"),
        ),
        (
            "added with the document's break",
            "- a\r\n- b",
            1,
            1,
            "nawyk",
            "codziennie",
            Some("- a\r\n- b\r\n  nawyk:: codziennie"),
        ),
        (
            "removed",
            "- a\n  k:: 1\n  x:: 2\n",
            0,
            2,
            "K",
            "",
            Some("- a\n  x:: 2\n"),
        ),
        (
            "removed last line keeps no break",
            "- a\n  k:: 1",
            0,
            1,
            "k",
            "  ",
            Some("- a"),
        ),
        (
            "twice becomes once",
            "- a\n  k:: 1\n  k:: 2\n",
            0,
            2,
            "k",
            "3",
            Some("- a\n  k:: 3\n"),
        ),
        (
            "value trimmed",
            "- a\n",
            0,
            0,
            "k",
            "  żółw  ",
            Some("- a\n  k:: żółw\n"),
        ),
        (
            "paragraph",
            "Akapit\n",
            0,
            0,
            "typ",
            "x",
            Some("Akapit\ntyp:: x\n"),
        ),
        (
            "BOM before the text",
            "\u{feff}  tekst\n",
            0,
            0,
            "k",
            "v",
            Some("\u{feff}  tekst\n  k:: v\n"),
        ),
        (
            "Polish key",
            "- a\n",
            0,
            0,
            "ilość",
            "1",
            Some("- a\n  ilość:: 1\n"),
        ),
        ("bad key", "- a\n", 0, 0, "zły klucz", "x", None),
        ("empty key", "- a\n", 0, 0, "", "x", None),
        ("astral key", "- a\n", 0, 0, "𝐀", "x", None),
        ("line break in value", "- a\n", 0, 0, "a", "x\ny", None),
        ("carriage return in value", "- a\n", 0, 0, "a", "x\ry", None),
        ("no such line", "- a\n", 5, 5, "a", "x", None),
        (
            "end line clamped",
            "- a\n  k:: 1",
            0,
            99,
            "k",
            "2",
            Some("- a\n  k:: 2"),
        ),
    ];
    for &(name, content, line, end, key, value, expected) in rows {
        assert_eq!(
            set_block_property(content, line, end, key, value).as_deref(),
            expected,
            "{name}"
        );
    }
}

#[test]
fn property_text() {
    let content = "- a\n  Kolor:: niebieski  \n  pusty::\n  - dziecko\n";
    assert_eq!(
        block_property_text(content, 0, 2, "kolor").as_deref(),
        Some("niebieski")
    );
    assert_eq!(
        block_property_text(content, 0, 2, "pusty").as_deref(),
        Some("")
    );
    assert_eq!(block_property_text(content, 0, 2, "brak"), None);
    // Outside the block's own lines.
    assert_eq!(block_property_text(content, 0, 0, "kolor"), None);
    // The first line counts (a paragraph block).
    assert_eq!(
        block_property_text("typ:: notatka\n", 0, 0, "typ").as_deref(),
        Some("notatka")
    );
    assert_eq!(block_property_text("a\n", 3, 3, "typ"), None);
    // Not properties: "std::vector", a space-led key, ":::".
    assert_eq!(block_property_text("x\nstd::vector\n", 0, 1, "std"), None);
    assert_eq!(block_property_text("x\na::: b\n", 0, 1, "a"), None);
    assert_eq!(
        block_property_text("x\nmój klucz:: wartość\n", 0, 1, "MÓJ KLUCZ").as_deref(),
        Some("wartość")
    );
}

#[test]
fn property_keys() {
    assert!(is_block_property_key("abc-1_2"));
    assert!(is_block_property_key("K"));
    assert!(!is_block_property_key(""));
    assert!(!is_block_property_key("ilość"));
    assert!(!is_block_property_key("a b"));
}
