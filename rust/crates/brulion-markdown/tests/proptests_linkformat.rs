//! Property tests of heading fragments (`linkformat`) and `strip_inline_markup`
//! (`blockclipboard`): no text — Polish, emoji, combining marks, `\r\n` / `\r`, markup, links,
//! tags, code spans, `<mark>` tags, private-use characters — makes them panic; a fragment never
//! holds what splits or ends a wiki link; a unique fragment leads back to its heading; stripping
//! keeps the lines and leaves text without markup as it is.

use brulion_markdown::*;
use proptest::prelude::*;

const PIECES: &[&str] = &[
    "#",
    "## ",
    " ##",
    "#praca",
    "#[[Dział sprzedaży]]",
    "[[",
    "]]",
    "[[Ania|Anią]]",
    "![[obraz.png]]",
    "[[Projekty/Dom#Plan]]",
    "[opis](https://example.com/a:b)",
    "![alt](b.png)",
    "[",
    "]",
    "(",
    ")",
    "|",
    "^",
    " ^abc123",
    ":",
    "\\",
    "**",
    "*",
    "__",
    "_",
    "~~",
    "==",
    "`",
    "``",
    "%%",
    "<mark>",
    "</mark>",
    "<mark style=\"background: #FF5582A6;\">",
    "((abc123))",
    "\u{e000}",
    "\u{e001}",
    "🔐",
    "💡",
    "Zażółć",
    "gęślą jaźń",
    "😀",
    "👍🏽",
    "e\u{301}",
    "Z\u{307}",
    "\u{301}",
    "x",
    "2",
    "\n",
    "\r\n",
    "\r",
    "\t",
    " ",
    " ",
    "\u{a0}",
    "\u{3000}",
];

fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => proptest::collection::vec(proptest::sample::select(PIECES), 0..24).prop_map(|v| v.concat()),
        1 => any::<String>(),
    ]
}

fn headings() -> impl Strategy<Value = Vec<Heading>> {
    proptest::collection::vec(
        (
            1usize..7,
            prop_oneof![
                proptest::sample::select(
                    &[
                        "Plan",
                        "plan",
                        "Zadania",
                        "Budżet **2026**",
                        "#",
                        "C# i C++",
                        "A B",
                        "A",
                        "B"
                    ][..]
                )
                .prop_map(String::from),
                text(),
            ],
        ),
        0..10,
    )
    .prop_map(|v| {
        v.into_iter()
            .enumerate()
            .map(|(line, (level, text))| Heading { level, text, line })
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(500))]

    #[test]
    fn heading_fragments_are_link_safe(heading in text()) {
        let fragment = heading_fragment(&heading);
        prop_assert!(!fragment.chars().any(|c| "#|^[]\\:".contains(c)), "{fragment:?}");
        prop_assert_eq!(fragment.trim(), fragment.as_str());
        prop_assert!(!fragment.contains("  "));
        let _ = heading_key(&heading);
        let _ = heading_matches(&heading, &heading);
        let _ = pdf_fragment_page(&heading);
        prop_assert!(pdf_fragment_page(&heading) <= MAX_PDF_FRAGMENT_PAGE);
    }

    /// A unique fragment leads back to its heading, also as a copied link.
    #[test]
    fn unique_fragments_lead_back(headings in headings(), fragment in text()) {
        let _ = find_heading(&headings, &fragment);
        for index in 0..headings.len() {
            let unique = unique_heading_fragment(&headings, index);
            if !unique.is_empty() {
                prop_assert_eq!(find_heading(&headings, &unique), Some(index), "{:?}", unique);
            }
        }
    }

    #[test]
    fn strip_keeps_lines(text in text()) {
        let out = strip_inline_markup(&text);
        prop_assert_eq!(out.matches('\n').count(), text.matches('\n').count(), "{:?} → {:?}", text, out);
    }

    /// Text without any markup character stays as it is.
    #[test]
    fn plain_text_unchanged(text in "[a-zA-Z0-9ąćęłńóśźżĄĆĘŁŃÓŚŹŻ .,;:!?()#@\n\t😀]{0,40}") {
        prop_assert_eq!(strip_inline_markup(&text), text);
    }
}
