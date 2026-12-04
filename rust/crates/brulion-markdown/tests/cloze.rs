//! Clozes (`markdown/cloze.h`). The C++ has no direct test of findClozes (the renderer's and the
//! flashcards' tests reach it); these rows pin the header's example and promises.

use brulion_markdown::{ClozeSpan, find_clozes};

/// An answer, its number and its hint.
type Answer = (&'static str, u32, Option<&'static str>);

fn texts(s: &str) -> Vec<(&str, u32, Option<&str>)> {
    find_clozes(s)
        .iter()
        .map(|c| {
            (
                &s[c.text_from..c.text_to],
                c.number,
                c.hint.map(|(f, t)| &s[f..t]),
            )
        })
        .collect()
}

#[test]
fn header_example() {
    // The C++'s {{20, 44, 26, 34, 1, 36, 42}} in UTF-16 units; "ą" is one byte longer.
    assert_eq!(
        find_clozes("Stolicą Polski jest {{c1::Warszawa::miasto}}."),
        vec![ClozeSpan {
            from: 21,
            to: 45,
            text_from: 27,
            text_to: 35,
            number: 1,
            hint: Some((37, 43)),
        }]
    );
}

#[test]
fn kinds() {
    let rows: &[(&str, &str, &[Answer])] = &[
        ("anki", "{{c1::żółw}}", &[("żółw", 1, None)]),
        ("capital C", "{{C12::a}}", &[("a", 12, None)]),
        ("three digits", "{{c123::a}}", &[("a", 123, None)]),
        ("four digits", "{{c1234::a}}", &[]),
        ("no digits", "{{c::a}}", &[]),
        (
            "hint",
            "{{c2::kot::zwierzę}}",
            &[("kot", 2, Some("zwierzę"))],
        ),
        ("logseq", "{{cloze Warszawa}}", &[("Warszawa", 0, None)]),
        ("logseq colon", "{{cloze:x}}", &[("x", 0, None)]),
        ("logseq tab", "{{cloze\t \tx y}}", &[("x y", 0, None)]),
        ("logseq no hint", "{{cloze a::b}}", &[("a::b", 0, None)]),
        ("Logseq capital", "{{Cloze x}}", &[]),
        ("clozed word", "{{clozex}}", &[]),
        (
            "two",
            "{{c1::a}} i {{c2::b}}",
            &[("a", 1, None), ("b", 2, None)],
        ),
        ("empty", "{{c1::}}", &[]),
        ("blank", "{{c1:: \t}}", &[]),
        ("unclosed", "{{c1::a", &[]),
        ("across lines", "{{c1::a\nb}}", &[]),
        ("across crlf", "{{c1::a\r\nb}}", &[]),
        ("nested open", "{{c1::a {{c2::b}}", &[("b", 2, None)]),
        ("other macro", "{{embed [[x]]}}", &[]),
        ("single brace", "{c1::a}", &[]),
        ("emoji answer", "{{c1::😀}}", &[("😀", 1, None)]),
        ("empty text", "", &[]),
    ];
    for &(name, text, expected) in rows {
        assert_eq!(texts(text), expected, "{name}");
    }
}

#[test]
fn hostile_input_is_linear() {
    let s = "{{c1::".repeat(50_000) + &"{{cloze ".repeat(50_000);
    let t = std::time::Instant::now();
    assert!(find_clozes(&s).is_empty());
    assert!(t.elapsed() < std::time::Duration::from_secs(10));
}
