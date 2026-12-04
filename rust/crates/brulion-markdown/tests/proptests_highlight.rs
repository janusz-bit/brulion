//! Property tests of highlights: no text — Polish, emoji, combining marks, line endings, `<mark …>`
//! tags, `==`, code spans — makes the scanners panic or give a position off a character boundary,
//! and set_highlight is a pure edit that keeps every byte outside the highlights it touches.

use brulion_markdown::{
    HighlightColor, find_highlights, find_mark_pairs, lines::mask_inline_code, mark_tag_at,
    set_highlight,
};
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
    "\u{212A}",
    " ",
    "  ",
    "\t",
    "\n",
    "\r\n",
    "\r",
    "==",
    "=",
    "===",
    "\\",
    "`",
    "%%",
    "<!--",
    "-->",
    "<",
    ">",
    "\"",
    "'",
    "/",
    "<mark>",
    "</mark>",
    "<MARK ",
    "</mark >",
    "<mark style=\"background: #FF5582A6;\">",
    "<mark class=hltr-red>",
    "<mark style='background:rgb(1, 2, 3)'>",
    "<mark hidden>",
    "style=",
    "class=\"",
    "hltr-",
    "#ABF7F7",
    "rgb(",
    ")",
    "(",
    "*",
    "_",
    "[[",
    "]]",
    "{{",
    "}}",
];

fn text() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..40).prop_map(|v| v.concat())
}

fn color() -> impl Strategy<Value = Option<HighlightColor>> {
    proptest::option::of(proptest::sample::select(HighlightColor::ALL.to_vec()))
}

proptest! {
    #[test]
    fn scanners_never_panic(t in text()) {
        for s in find_highlights(&t) {
            for p in [s.from, s.content_from, s.content_to, s.to] {
                prop_assert!(t.is_char_boundary(p));
            }
            prop_assert!(s.from <= s.content_from && s.content_from <= s.content_to && s.content_to <= s.to);
        }
        let masked = mask_inline_code(&t);
        for p in find_mark_pairs(&masked) {
            prop_assert!(p.open.to <= p.close.from);
            prop_assert!(t.is_char_boundary(p.open.from) && t.is_char_boundary(p.close.to));
        }
        for (i, _) in t.char_indices() {
            if let Some(tag) = mark_tag_at(&t, i) {
                prop_assert!(tag.to > i && t.is_char_boundary(tag.to));
            }
        }
    }

    #[test]
    fn set_highlight_is_pure(t in text(), a in 0usize..200, b in 0usize..200, c in color()) {
        let edit = set_highlight(&t, a, b, c);
        prop_assert_eq!(&edit, &set_highlight(&t, a, b, c));
        prop_assert!(edit.from <= edit.to && edit.to <= edit.text.len());
        prop_assert!(edit.text.is_char_boundary(edit.from) && edit.text.is_char_boundary(edit.to));
        if edit.refused || !edit.changed {
            prop_assert_eq!(&edit.text, &t);
        }
        // Only the selection and the highlights it touches change.
        let floor = |i: usize| (0..=i.min(t.len())).rev().find(|&k| t.is_char_boundary(k)).unwrap();
        let (from, to) = (floor(a.min(b)), floor(a.max(b)));
        let mut lo = from;
        let mut hi = to;
        for s in find_highlights(&t) {
            if s.to >= from && s.from <= to {
                lo = lo.min(s.from);
                hi = hi.max(s.to);
            }
        }
        prop_assert!(edit.text.starts_with(&t[..lo]), "{:?} → {:?}", t, edit.text);
        prop_assert!(edit.text.ends_with(&t[hi..]), "{:?} → {:?}", t, edit.text);
    }

}
