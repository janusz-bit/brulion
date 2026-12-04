//! Property tests of macros and templates: no text — Polish, emoji, combining marks, line endings,
//! `{{`, `}}`, half macros, code spans — makes them panic or give a position off a character
//! boundary; replace_macros keeps every byte outside the macros it replaces; what macro_source
//! writes is found again.

use brulion_dates::UiLocale;
use brulion_markdown::{
    TemplateVars, apply_template, find_macros, find_macros_in_note, is_macro_name, macro_arguments,
    macro_source, parse_view_block, replace_macros,
};
use jiff::civil::datetime;
use proptest::prelude::*;

const PIECES: &[&str] = &[
    "a",
    "x",
    "ż",
    "Ł",
    "é",
    "😀",
    "📅",
    "\u{301}",
    "\u{A0}",
    " ",
    "  ",
    "\t",
    "\n",
    "\r\n",
    "\r",
    "{{",
    "}}",
    "{",
    "}",
    "ext:",
    "EXT:",
    "a/b",
    "silownia/",
    "rekord",
    "/",
    "\\",
    "`",
    "```",
    "~~~",
    "%%",
    "- ",
    ",",
    "\"",
    ":",
    "{{ext:a/b ",
    "{{ext:a/b}}",
    "{{date:",
    "{{cursor}}",
    "{{title}}",
    "{{ Week }}",
    "{{a/b c}}",
    "{{time:h:mm AP}}",
    "'",
    "dddd",
    "MMMM",
    "view:",
    "#",
    "//",
];

fn text() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..40).prop_map(|v| v.concat())
}

fn name() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        proptest::sample::select(&["a", "Z", "7", "ż", "ł", "-", "_", ".", "é"][..]),
        1..12,
    )
    .prop_map(|v| v.concat())
}

proptest! {
    #[test]
    fn find_never_panics(t in text()) {
        let mut last = 0;
        for m in find_macros(&t) {
            prop_assert!(m.from >= last && m.from < m.to && m.to <= t.len());
            prop_assert!(t.is_char_boundary(m.from) && t.is_char_boundary(m.to));
            prop_assert!(t[m.from..m.to].starts_with("{{") && t[m.from..m.to].ends_with("}}"));
            prop_assert!(!m.name.is_empty());
            last = m.to;
        }
        for m in find_macros_in_note(&t) {
            prop_assert!(t.is_char_boundary(m.from) && t.is_char_boundary(m.to));
            prop_assert!(t[m.from..m.to].starts_with("{{"));
        }
        let _ = macro_arguments(&t);
        let _ = parse_view_block(&t);
    }

    #[test]
    fn replace_keeps_the_rest(t in text()) {
        let macros = find_macros_in_note(&t);
        let replaced = replace_macros(&t, |_| Some("§".to_string()));
        // Every macro is one "§"; everything else as it was.
        let mut expected = String::new();
        let mut last = 0;
        for m in &macros {
            expected.push_str(&t[last..m.from]);
            expected.push('§');
            last = m.to;
        }
        expected.push_str(&t[last..]);
        prop_assert_eq!(replaced, expected);
        prop_assert_eq!(replace_macros(&t, |_| None), t);
    }

    #[test]
    fn source_is_found_again(extension in "[a-z0-9_-]{1,10}", n in name(), arguments in "[a-zA-Ząż ,\"]{0,20}") {
        let arguments = arguments.trim().to_string();
        let source = macro_source(&extension, &n, &arguments);
        let found = find_macros(&source);
        prop_assert_eq!(found.len(), 1);
        prop_assert_eq!((found[0].from, found[0].to), (0, source.len()));
        prop_assert_eq!(&found[0].extension, &extension);
        prop_assert_eq!(&found[0].name, &n);
        prop_assert_eq!(&found[0].arguments, &arguments);
        prop_assert_eq!(is_macro_name(&n), n.chars().next().is_some_and(char::is_alphanumeric));
    }

    #[test]
    fn templates_never_panic(t in text(), title in text()) {
        let vars = TemplateVars {
            now: datetime(2026, 10, 14, 9, 5, 0, 0),
            title: &title,
            locale: UiLocale::Polish,
            end: None,
            variable: Some(&|_: &str, name: &str, _: &str| name.len().is_multiple_of(2).then(|| "v".to_string())),
        };
        let r = apply_template(&t, &vars);
        if let Some(cursor) = r.cursor {
            prop_assert!(r.text.is_char_boundary(cursor));
        }
        // Without variables the text stays as written.
        if !t.contains("{{") {
            prop_assert_eq!(r.text, t);
        }
    }
}
