//! Property tests of `render_math` and `find_math_spans`: random text — LaTeX commands, braces,
//! `^ _`, `\\`, `&`, Polish letters, emoji, combining marks, `<>&"'`, line breaks — never panics,
//! `render_math`'s output holds no markup but the tags it builds itself (escaping holds), and the
//! spans are ordered, in range and on character boundaries.

use brulion_markdown::{find_math_spans, render_math};
use proptest::prelude::*;

mod math_common;
use math_common::foreign_markup;

const TOKENS: &[&str] = &[
    "{",
    "}",
    "{",
    "}",
    "^",
    "_",
    "\\\\",
    "&",
    "[",
    "]",
    "(",
    ")",
    "<",
    ">",
    "\"",
    "'",
    "$",
    "$$",
    "|",
    ".",
    ",",
    ";",
    ":",
    "+",
    "-",
    "=",
    "~",
    "!",
    "%",
    "#",
    " ",
    " ",
    "\n",
    "\r\n",
    "\r",
    "\t",
    "\\",
    "\\frac",
    "\\sqrt",
    "\\sqrt[",
    "\\cfrac[",
    "\\left",
    "\\right",
    "\\middle",
    "\\big",
    "\\Bigl",
    "\\biggr",
    "\\bigcup",
    "\\text{",
    "\\textbf{",
    "\\texttt{",
    "\\textsc{",
    "\\operatorname{",
    "\\mathrm{",
    "\\mathbb{",
    "\\mathbf{",
    "\\mathsf{",
    "\\mathtt{",
    "\\begin{matrix}",
    "\\end{matrix}",
    "\\begin{pmatrix}",
    "\\end{pmatrix}",
    "\\begin{cases}",
    "\\end{cases}",
    "\\begin{aligned}",
    "\\end{aligned}",
    "\\begin{array}{cc}",
    "\\end{array}",
    "\\begin{",
    "\\end{",
    "\\{",
    "\\}",
    "\\&",
    "\\<",
    "\\>",
    "\\|",
    "\\.",
    "\\,",
    "\\;",
    "\\!",
    "\\ ",
    "\\'",
    "\\%",
    "\\$",
    "\\\"",
    "\\not",
    "\\hat",
    "\\vec",
    "\\overline",
    "\\underline",
    "\\overset",
    "\\underset",
    "\\genfrac",
    "\\binom",
    "\\pmod",
    "\\color{",
    "\\textcolor{",
    "\\tag{",
    "\\limits",
    "\\alpha",
    "\\Omega",
    "\\sum",
    "\\int",
    "\\sin",
    "\\to",
    "\\leq",
    "\\infty",
    "\\langle",
    "\\rangle",
    "\\foo",
    "\\href{",
    "x",
    "y",
    "ab",
    "1",
    "2",
    "10",
    "3.14",
    "2,5",
    "ą",
    "ę",
    "Ż",
    "źdźbło",
    "ść",
    "😀",
    "👍🏽",
    "𝔸",
    "𝟏",
    "٣",
    "\u{0328}",
    "\u{0301}",
    "\u{00A0}",
    "\u{2003}",
    "\u{FFFD}",
    "img src=x",
    "a href=y",
    "&amp;",
    "&lt;",
    "&#60;",
    "<b>",
    "</i>",
    "<span>",
];

fn formula() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(TOKENS), 0..40).prop_map(|t| t.concat())
}

fn check_render(latex: &str) -> Result<(), TestCaseError> {
    for display in [false, true] {
        let html = render_math(latex, display);
        prop_assert_eq!(foreign_markup(&html), None, "{:?} -> {}", latex, html);
        if !display {
            prop_assert!(!html.contains("<br/>"), "{:?} -> {}", latex, html);
        }
    }
    Ok(())
}

fn check_spans(text: &str) -> Result<(), TestCaseError> {
    let mut last = 0;
    for s in find_math_spans(text) {
        prop_assert!(
            last <= s.from
                && s.from < s.content_from
                && s.content_from < s.content_to
                && s.content_to < s.to
                && s.to <= text.len(),
            "{:?}: {:?}",
            text,
            s
        );
        for at in [s.from, s.content_from, s.content_to, s.to] {
            prop_assert!(text.is_char_boundary(at), "{:?}: {:?}", text, s);
        }
        prop_assert_eq!(text.as_bytes()[s.from], b'$');
        prop_assert_eq!(text.as_bytes()[s.to - 1], b'$');
        prop_assert!(!text[s.content_from..s.content_to].trim().is_empty());
        last = s.to;
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn render_math_emits_only_own_markup(latex in formula()) {
        check_render(&latex)?;
    }

    #[test]
    fn render_math_on_any_text(latex in any::<String>()) {
        check_render(&latex)?;
    }

    #[test]
    fn math_spans_are_ordered_and_on_boundaries(text in formula()) {
        check_spans(&text)?;
    }

    #[test]
    fn math_spans_on_any_text(text in any::<String>()) {
        check_spans(&text)?;
    }

    #[test]
    fn rendering_every_span_of_a_note(text in formula()) {
        // As the editor does: each span's content rendered (inline or display).
        for s in find_math_spans(&text) {
            let html = render_math(&text[s.content_from..s.content_to], s.display);
            prop_assert_eq!(foreign_markup(&html), None, "{:?} -> {}", text, html);
        }
    }
}
