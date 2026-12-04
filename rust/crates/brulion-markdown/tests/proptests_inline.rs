// Properties of the inline lexer (inlines.rs) on random text of the dialect's syntax, Polish
// letters, emoji (ZWJ sequences, variation selectors), combining marks and every line break:
// nothing panics, every range lies on character boundaries inside the text, links come in order
// without overlaps.

use brulion_markdown::inlines::{InlineItem, lex_inline, lex_inline_outside_math};
use brulion_markdown::{
    extract_inline, find_math_spans, find_tags, link_path_parts, markdown_destination,
    mask_inline_code, tag_syntax,
};
use brulion_text::split_lines;
use proptest::prelude::*;

const PIECES: &[&str] = &[
    "[[",
    "]]",
    "![",
    "](",
    "((",
    "))",
    "#",
    "<",
    ">",
    "http://",
    "https://",
    "HTTPS://",
    "|",
    "^",
    "\\",
    "`",
    "``",
    "$",
    "$$",
    "%%",
    "<!--",
    "-->",
    "[",
    "]",
    "(",
    ")",
    "!",
    "\"",
    "'",
    "/",
    ".",
    "@",
    ":",
    " ",
    "\t",
    "\n",
    "\r\n",
    "\r",
    "a",
    "x.pl",
    "Page",
    "abc-1",
    "#tag",
    "ą",
    "ż",
    "Łódź",
    "ſ",
    "\u{a0}",
    "\u{3000}",
    "😀",
    "👨\u{200d}👩\u{200d}👧",
    "❤\u{fe0f}",
    "1\u{fe0f}\u{20e3}",
    "e\u{301}",
    "\u{0307}",
    "🇵🇱",
    "٣",
    "１",
    "mailto:",
    "jan@example.com",
];

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(PIECES), 0..40).prop_map(|v| v.concat())
}

fn assert_range(text: &str, from: usize, to: usize) {
    assert!(from <= to && to <= text.len(), "{from}..{to} in {text:?}");
    assert!(
        text.is_char_boundary(from) && text.is_char_boundary(to),
        "{from}..{to} in {text:?}"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn extract_inline_ranges(text in text(), base in 0usize..1000, line in 0usize..50) {
        let scan = extract_inline(&text, base, line);
        let lines = split_lines(&text);
        let mut prev_to = base;
        for l in &scan.links {
            prop_assert!(l.from >= prev_to, "overlap in {:?}", text);
            prop_assert!(l.from < l.to);
            assert_range(&text, l.from - base, l.to - base);
            // The line is the one the link starts on.
            let k = lines.iter().rposition(|x| x.start <= l.from - base).unwrap_or(0);
            prop_assert_eq!(l.line, line + k);
            prev_to = l.to;
        }
        // Tags are deduplicated and each is found by find_tags too.
        let spans = find_tags(&text);
        for t in &scan.tags {
            prop_assert!(spans.iter().any(|s| &s.name == t));
        }
    }

    #[test]
    fn find_tags_ranges(text in text()) {
        let mut prev_to = 0;
        for t in find_tags(&text) {
            assert_range(&text, t.from, t.to);
            prop_assert!(t.from >= prev_to);
            prop_assert!(text[t.from..].starts_with('#'));
            prop_assert!(!t.name.is_empty());
            prev_to = t.to;
        }
    }

    #[test]
    fn lex_inline_ranges(text in text()) {
        let masked = mask_inline_code(&text);
        prop_assert_eq!(masked.len(), text.len());
        let mut items: Vec<InlineItem> = Vec::new();
        lex_inline(&text, &masked, &mut |item: &InlineItem| items.push(item.clone()));
        let mut prev_to = 0;
        for item in &items {
            assert_range(&text, item.from, item.to);
            prop_assert!(item.from >= prev_to && item.from < item.to);
            assert_range(&text, item.md.text_from, item.md.text_to);
            assert_range(&text, item.md.dest_from, item.md.dest_to);
            prev_to = item.to;
        }
        // Outside formulas: a subset of the items, and the formulas kept do not overlap them.
        let formulas = find_math_spans(&masked);
        let mut kept = Vec::new();
        let mut outside: Vec<InlineItem> = Vec::new();
        lex_inline_outside_math(&text, &masked, &formulas, &mut |item: &InlineItem| outside.push(item.clone()), Some(&mut kept));
        for item in &outside {
            prop_assert!(items.contains(item));
            for f in &kept {
                prop_assert!(item.to <= f.from || item.from >= f.to);
            }
        }
    }

    #[test]
    fn link_path_parts_ranges(target in text()) {
        let parts = link_path_parts(&target);
        prop_assert!(parts.is_empty() || (2..=16).contains(&parts.len()));
        let mut prev_to = 0;
        for p in &parts {
            assert_range(&target, p.from, p.to);
            prop_assert!(p.from >= prev_to && p.from < p.to);
            prev_to = p.to;
        }
    }

    #[test]
    fn markdown_destination_ranges(text in text()) {
        for source in [text.clone(), format!("[{text}]({text})"), format!("![a](<{text}>)")] {
            if let Some(d) = markdown_destination(&source) {
                assert_range(&source, d.from, d.to);
            }
        }
    }

    #[test]
    fn tag_syntax_never_panics(name in text()) {
        let tag = tag_syntax(&name);
        prop_assert!(tag.is_empty() || tag.starts_with('#'));
    }
}
