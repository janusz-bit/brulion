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
            // The line before takes over the removed line's "\n": a lone "\r" before the empty
            // line's "\n" would read back as one "\r\n" ending.
            "a removed line between a lone cr and an empty line",
            "- zadanie żółw\n  Key:: x\r  Key:: x\n\n",
            0,
            2,
            "key",
            "v",
            Some("- zadanie żółw\n  Key:: v\n\n"),
        ),
        (
            "empty value between a lone cr and an empty line",
            "- a\r  k:: 1\n\n- b",
            0,
            1,
            "k",
            "",
            Some("- a\n\n- b"),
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

/// Removing a property line keeps every other line a line of its own, whatever the line endings:
/// "\n", "\r\n", a lone "\r", and a removed last line. Where a lone "\r" ending would meet an
/// empty line ending in "\n" (one "\r\n" when read again), the line before takes over the removed
/// line's ending.
#[test]
fn removed_property_lines_keep_line_boundaries() {
    // (name, content, own end line, key, value, expected)
    let rows: &[(&str, &str, usize, &str, &str, &str)] = &[
        (
            "lf",
            "- zażółć gęślą\n  jaźń:: ćma\n\n- inne\n",
            1,
            "jaźń",
            "",
            "- zażółć gęślą\n\n- inne\n",
        ),
        (
            "crlf",
            "- zażółć gęślą\r\n  jaźń:: ćma\r\n\r\n- inne\r\n",
            1,
            "jaźń",
            "",
            "- zażółć gęślą\r\n\r\n- inne\r\n",
        ),
        (
            "lone cr before an empty lf line",
            "- zażółć gęślą\r  jaźń:: ćma\n\n- inne\n",
            1,
            "jaźń",
            "",
            "- zażółć gęślą\n\n- inne\n",
        ),
        (
            "lone cr before an empty crlf line (no join: kept as is)",
            "- zażółć gęślą\r  jaźń:: ćma\r\n\r\n- inne",
            1,
            "jaźń",
            "",
            "- zażółć gęślą\r\r\n- inne",
        ),
        (
            "lone cr before a non-empty line (no join: kept as is)",
            "- zażółć gęślą\r  jaźń:: ćma\n- inne\n",
            1,
            "jaźń",
            "",
            "- zażółć gęślą\r- inne\n",
        ),
        (
            "lone cr everywhere",
            "- zażółć gęślą\r  jaźń:: ćma\r\r- inne",
            1,
            "jaźń",
            "",
            "- zażółć gęślą\r\r- inne",
        ),
        (
            "last line",
            "- zażółć gęślą\r  jaźń:: ćma",
            1,
            "jaźń",
            "",
            "- zażółć gęślą",
        ),
        (
            "line before the final break (the empty last line keeps it apart)",
            "- zażółć gęślą\r  jaźń:: ćma\n",
            1,
            "jaźń",
            "",
            "- zażółć gęślą\r",
        ),
        (
            "two lines removed between a lone cr and an empty line",
            "- ąćęłńóśźż\r  k:: 1\r  K:: 2\n\n  - dziecko",
            2,
            "k",
            "",
            "- ąćęłńóśźż\n\n  - dziecko",
        ),
        (
            "after an empty lone-cr line (CI's proptest case): the breaks before turn to lf",
            "- zadanie żółw\r\r  ilość:: 3\n\n",
            2,
            "ilość",
            "",
            "- zadanie żółw\n\n\n",
        ),
        (
            "after a run of empty lone-cr lines",
            "- ąćęłńóśźż\r\r\r  k:: 1\n\n- inne",
            3,
            "k",
            "",
            "- ąćęłńóśźż\n\n\n\n- inne",
        ),
        (
            "the run of empty lone-cr lines stops at a non-empty line",
            "- a\r\rtekst\r\r  k:: 1\n\n",
            4,
            "k",
            "",
            "- a\r\rtekst\n\n\n",
        ),
        (
            "duplicates removed across empty lone-cr lines",
            "- żółw\r  k:: 1\r\r  K:: 2\n\n",
            3,
            "k",
            "",
            "- żółw\n\n\n",
        ),
        (
            "a duplicate collapsed across empty lone-cr lines",
            "- żółw\r  k:: 1\r\r  K:: 2\n\n",
            3,
            "k",
            "v",
            "- żółw\r  k:: v\n\n\n",
        ),
        (
            "last line after empty lone-cr lines",
            "- żółw\r\r\r  k:: 1",
            3,
            "k",
            "",
            "- żółw\r\r",
        ),
        (
            "line before the final break after empty lone-cr lines",
            "- żółw\r\r  k:: 1\n",
            2,
            "k",
            "",
            "- żółw\r\r",
        ),
        (
            "a key given twice: the second line removed (docs/RUST.md's case)",
            "- a\n  Key:: x\r  Key:: x\n\n",
            2,
            "key",
            "v",
            "- a\n  Key:: v\n\n",
        ),
    ];
    for &(name, content, end, key, value, expected) in rows {
        let out = set_block_property(content, 0, end, key, value);
        assert_eq!(out.as_deref(), Some(expected), "{name}");
        // Lines read again: only the removed ones are gone.
        let texts = |s: &str| {
            brulion_text::split_lines(s)
                .iter()
                .map(|l| l.text.to_string())
                .filter(|t| !t.contains("::"))
                .collect::<Vec<_>>()
        };
        assert_eq!(texts(&out.unwrap()), texts(content), "{name}");
    }
}

/// Sets `key` twice on the whole block at line 0 and checks the property reads back and the
/// second call changes nothing (no line added inside a multiline `%%comment%%`).
fn set_reads_back(content: &str, key: &str, value: &str) -> String {
    let whole = usize::MAX;
    let once = set_block_property(content, 0, whole, key, value).unwrap();
    assert_eq!(
        block_property_text(&once, 0, whole, key).as_deref(),
        Some(value.trim()),
        "{content:?} -> {once:?}"
    );
    let twice = set_block_property(&once, 0, whole, key, value).unwrap();
    assert_eq!(
        twice, once,
        "{content:?}: setting it again changed the text"
    );
    once
}

#[test]
fn new_property_never_inside_a_multiline_comment() {
    // The CI proptest case (proptests_tokens, set_block_property_keeps_other_bytes).
    assert_eq!(
        set_reads_back("- zadanie żółw\nk:: %%🔐γ \n%%", "key", "v"),
        "- zadanie żółw\nk:: %%🔐γ \n%%\nkey:: v"
    );
    // A comment opened by a property's value, closed two lines further.
    assert_eq!(
        set_reads_back(
            "- zadanie\n  ilość:: 3 %%uwaga\n  ąćęłńóśźż\n  koniec%%\n  - dziecko\n",
            "żółw",
            "x"
        )
        .lines()
        .collect::<Vec<_>>(),
        vec![
            "- zadanie",
            "  ilość:: 3 %%uwaga",
            "  ąćęłńóśźż",
            "  koniec%%",
            "  żółw:: x",
            "  - dziecko",
        ]
    );
    // Properties around comments, CRLF endings kept.
    assert_eq!(
        set_reads_back(
            "- zadanie żółw\r\n  a:: 1\r\n  b:: %%ąć\r\n  ę%% %%ł\r\n  ń%%\r\n",
            "k",
            "żółw"
        ),
        "- zadanie żółw\r\n  a:: 1\r\n  b:: %%ąć\r\n  ę%% %%ł\r\n  ń%%\r\n  k:: żółw\r\n"
    );
    // The block's first line opens the comment: the property goes after it closes.
    assert_eq!(
        set_reads_back("- zadanie %%ukryte\nżółw%%\n", "k", "v"),
        "- zadanie %%ukryte\nżółw%%\n  k:: v\n"
    );
    // A comment that stays open is no comment: the property goes after the line as usual.
    assert_eq!(
        set_reads_back("- zadanie\n  k:: %%otwarty\n  dalej\n", "ilość", "2"),
        "- zadanie\n  k:: %%otwarty\n  ilość:: 2\n  dalej\n"
    );
}

#[test]
fn new_property_before_a_comment_running_past_the_block() {
    // The comment opened by the last property closes after the block's own lines: the new line
    // goes after the last line of the block where no comment runs.
    let content = "- zadanie\n  a:: 1\n  k:: %%żółw\n- inny\n  %%\n";
    let out = set_block_property(content, 0, 2, "ilość", "ą").unwrap();
    assert_eq!(
        out,
        "- zadanie\n  a:: 1\n  ilość:: ą\n  k:: %%żółw\n- inny\n  %%\n"
    );
    assert_eq!(
        block_property_text(&out, 0, 3, "ilość").as_deref(),
        Some("ą")
    );
}

#[test]
fn updating_a_value_with_comment_marks() {
    let content = "- zadanie\n  k:: %%stare\n  %%\n";
    assert_eq!(
        set_reads_back(content, "k", "nowe %%ąę%%"),
        "- zadanie\n  k:: nowe %%ąę%%\n  %%\n"
    );
}
