//! `tst_markdown_richtext.cpp`: the InlineRenderer's output as Qt's rich-text engine sees it.
//! The C++ reads the HTML with `QTextDocument`, which Rust cannot run; here every input of its
//! functions (links, chipsAndTags, formatting, formulas, escapedInputStaysText,
//! lineBreaksAndPolishText) is a row with the C++'s exact HTML for it (taken from a C++ oracle
//! run), and the same properties are checked through [`RenderedText`] — the Rust reading of that
//! HTML (runs for Qt's fragments, style bits for the font, the palette's colour strings, the shown
//! text for `toPlainText()`). Every rendering goes through the render-parity check
//! (`render_common`).
//!
//! Not ported (Qt's own reading, which RenderedText stands in for): `QColor`'s parsing of the
//! palette's strings (here the strings are compared, and the tag's `#AARRGGBB` alpha is read off
//! the string), font resolution (`fontWeight() == Bold`, `fontFixedPitch()` or a "mono" family:
//! here the Bold / Code style bits), and the exact boundaries of `QTextFragment`s (here maximal
//! runs of one look).

mod render_common;

use std::rc::Rc;

use brulion_markdown::{InlineRenderer, Palette, RenderContext, RenderedRun, RenderedText};
use jiff::civil::date;

fn renderer() -> InlineRenderer<'static> {
    InlineRenderer::new(RenderContext {
        today: Some(date(2026, 10, 14)),
        resolve_page: Some(Rc::new(|target: &str| {
            (target != "Brak").then(|| target.to_string())
        })),
        ..RenderContext::default()
    })
}

/// The HTML of `text` (asserted to be the C++'s) and its RenderedText.
fn rendered(text: &str, cpp_html: &str) -> RenderedText {
    let r = renderer();
    let html = render_common::render(&r, text);
    assert_eq!(html, cpp_html, "{text:?}");
    let t = r.render_runs(text);
    assert!(t.valid, "{text:?}");
    t
}

/// The text of a run.
fn run_text<'t>(t: &'t RenderedText, r: &RenderedRun) -> &'t str {
    &t.text[r.from..r.to]
}

/// The first run whose text contains `text` (`find` of the C++).
fn find<'t>(t: &'t RenderedText, text: &str) -> &'t RenderedRun {
    t.runs
        .iter()
        .find(|r| run_text(t, r).contains(text))
        .unwrap_or_else(|| panic!("no run with {text:?} in {:?}", t.text))
}

/// The run whose text is exactly `text` (`findExact` of the C++).
fn find_exact<'t>(t: &'t RenderedText, text: &str) -> &'t RenderedRun {
    t.runs
        .iter()
        .find(|r| run_text(t, r) == text)
        .unwrap_or_else(|| panic!("no run {text:?} in {:?}", t.text))
}

#[test]
fn links() {
    let p = Palette::default();
    let t = rendered(
        "Zobacz [[Strona]] i [[Brak]] oraz https://example.com/a?b=c&d=e",
        "Zobacz <a href=\"page:Strona\" style=\"color:#2c6aa3;text-decoration:none\">Strona</a> i\u{a0}<a href=\"page:Brak\" style=\"color:#7a5ea3;text-decoration:none\">Brak</a> oraz <a href=\"ext:https://example.com/a?b=c&amp;d=e\" style=\"color:#2c6aa3;text-decoration:none\">https://example.com/a?b=c&amp;d=e</a>",
    );
    let page = find(&t, "Strona");
    assert_eq!(page.href, "page:Strona");
    assert_eq!(page.foreground, p.link);
    assert_eq!(page.style & RenderedRun::UNDERLINE, 0);
    let missing = find(&t, "Brak");
    assert_eq!(missing.foreground, p.unresolved);
    let url = find(&t, "example.com");
    assert_eq!(url.href, "ext:https://example.com/a?b=c&d=e");
}

#[test]
fn chips_and_tags() {
    let p = Palette::default();
    let t = rendered(
        "#praca 📅 2026-10-15 ⏰! 2026-10-15 06:30",
        "<a href=\"tag:praca\" style=\"color:#2b5f8f;background-color:#299fc3e6;text-decoration:none\">&nbsp;#praca&nbsp;</a> <span style=\"background-color:#299fc3e6;color:#2b5f8f\">&nbsp;📅&nbsp;jutro&nbsp;</span> <a href=\"reminder:21-40\" style=\"text-decoration:none\"><span style=\"background-color:#f2b33d;color:#1f2430\">&nbsp;🔔&nbsp;jutro&nbsp;06:30&nbsp;</span></a>",
    );
    let tag = find(&t, "#praca");
    assert_eq!(tag.href, "tag:praca");
    assert_eq!(tag.background_color, p.tag.background);
    // (#AARRGGBB: the alpha 0x29.)
    assert!(tag.background_color.starts_with("#29"));
    // Inside the tint, a no-break space on both sides.
    assert_eq!(run_text(&t, tag), "\u{a0}#praca\u{a0}");
    let due = find(&t, "jutro");
    assert!(run_text(&t, due).starts_with('\u{a0}'));
    assert_eq!(due.background_color, p.due.background);
    assert_eq!(due.foreground, p.due.foreground);
    let alarm = find(&t, "06:30");
    assert!(alarm.href.starts_with("reminder:"));
    assert_eq!(alarm.background_color, p.alarm.background);
    assert_eq!(alarm.foreground, p.alarm.foreground);
    assert_eq!(alarm.style & RenderedRun::UNDERLINE, 0);
}

#[test]
fn formatting() {
    let p = Palette::default();
    let t = rendered(
        "**gruby** *pochyły* ~~skreślony~~ ==ważny== `kod`",
        "<b>gruby</b> <i>pochyły</i> <s>skreślony</s> <span style=\"background-color:#61f2b33d\">ważny</span> <code style=\"background-color:#f3eee2\">kod</code>",
    );
    assert_ne!(find(&t, "gruby").style & RenderedRun::BOLD, 0);
    assert_ne!(find(&t, "pochyły").style & RenderedRun::ITALIC, 0);
    assert_ne!(find(&t, "skreślony").style & RenderedRun::STRIKE, 0);
    assert_eq!(find(&t, "ważny").background_color, p.highlight_background);
    let code = find(&t, "kod");
    assert_eq!(code.background_color, p.code_background);
    assert_ne!(code.style & RenderedRun::CODE, 0);
}

#[test]
fn formulas() {
    // A formula: Unicode symbols, italic variables (lowercase Greek too), raised scripts, an
    // overline for a radical; no delimiters and no LaTeX source left.
    let t = rendered(
        "Pole: $\\pi r^2$ i $\\sqrt{x}$ oraz $\\frac{a}{b}$",
        "Pole: <i>π</i><i>r</i><sup>2</sup> i\u{a0}√<span style=\"text-decoration:overline\"><i>x</i></span> oraz <sup><i>a</i></sup>&#8260;<sub><i>b</i></sub>",
    );
    assert_ne!(find(&t, "π").style & RenderedRun::ITALIC, 0);
    assert_ne!(find(&t, "r").style & RenderedRun::ITALIC, 0);
    assert_ne!(find(&t, "2").style & RenderedRun::SUP, 0);
    find(&t, "√");
    assert_ne!(find(&t, "x").style & RenderedRun::OVERLINE, 0);
    assert_ne!(find_exact(&t, "a").style & RenderedRun::SUP, 0);
    assert_ne!(find_exact(&t, "b").style & RenderedRun::SUB, 0);
    let t = rendered("$\\alpha \\le \\beta$", "<i>α</i> ≤ <i>β</i>");
    assert_eq!(t.text, "α ≤ β");
}

#[test]
fn escaped_input_stays_text() {
    let hostile = "<script>alert(1)</script> <img src=x onerror=alert(1)> <b>nie</b> &amp;";
    let t = rendered(
        hostile,
        "&lt;script&gt;alert(1)&lt;/script&gt; &lt;img src=x onerror=alert(1)&gt; &lt;b&gt;nie&lt;/b&gt; &amp;amp;",
    );
    assert_eq!(t.text, hostile);
    for r in &t.runs {
        assert!(r.href.is_empty());
        assert_eq!(r.style & RenderedRun::BOLD, 0);
    }
    let t = rendered("[x](javascript:alert(1))", "[x](javascript:alert(1))");
    assert_eq!(t.text, "[x](javascript:alert(1))");
}

#[test]
fn line_breaks_and_polish_text() {
    let t = rendered("Zażółć gęślą\njaźń", "Zażółć gęślą<br/>jaźń");
    assert_eq!(t.text, "Zażółć gęślą\njaźń");
}
