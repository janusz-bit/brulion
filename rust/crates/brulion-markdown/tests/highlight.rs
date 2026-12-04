//! `tst_markdown_highlight.cpp`: names, styles (+ data), classes, tags (+ data), pairs, render
//! (+ data), renderedColoursArePaletteOnly, manyTagsStayLinear, findSpans, setHighlight (+ data),
//! wrappedTextRendersHighlighted. Every rendering goes through the render-parity check
//! (`render_common`).

mod render_common;

use std::time::Instant;

use brulion_markdown::{
    HIGHLIGHT_COLOR_COUNT, HighlightColor, InlineRenderer, Palette, RenderContext, find_highlights,
    find_mark_pairs, highlight_color_from_class, highlight_color_from_style, highlight_color_name,
    highlight_tint, highlight_written_color, mark_tag_at, parse_highlight_color_name,
    set_highlight,
};
use brulion_text_offsets::utf8_offset;

#[test]
fn names() {
    for color in HighlightColor::ALL {
        assert_eq!(
            parse_highlight_color_name(highlight_color_name(color)),
            Some(color)
        );
        assert_eq!(
            parse_highlight_color_name(&highlight_color_name(color).to_uppercase()),
            Some(color)
        );
        // What Brulion writes reads back as the same colour.
        if color != HighlightColor::Default {
            assert_eq!(
                highlight_color_from_style(&format!(
                    "background: {};",
                    highlight_written_color(color)
                )),
                color
            );
            assert!(highlight_tint(color).starts_with('#'));
        }
    }
    assert_eq!(HighlightColor::ALL.len(), HIGHLIGHT_COLOR_COUNT);
    assert_eq!(
        parse_highlight_color_name("gray"),
        Some(HighlightColor::Grey)
    );
    assert_eq!(parse_highlight_color_name("czerwony"), None);
    assert_eq!(parse_highlight_color_name(""), None);
    assert_eq!(highlight_written_color(HighlightColor::Default), "");
}

#[test]
fn styles() {
    use HighlightColor::*;
    let rows: &[(&str, &str, HighlightColor)] = &[
        // Highlightr's defaults (inline-css), exactly and without their alpha.
        ("pink", "background: #FFB8EBA6;", Pink),
        ("red", "background: #FF5582A6;", Red),
        ("orange", "background: #FFB86CA6;", Orange),
        ("yellow", "background: #FFF3A3A6;", Yellow),
        ("green", "background: #BBFABBA6;", Green),
        ("cyan", "background: #ABF7F7A6;", Cyan),
        ("blue", "background: #ADCCFFA6;", Blue),
        ("purple", "background: #D2B3FFA6;", Purple),
        ("grey", "background: #CACFD9A6;", Grey),
        ("lower case, no alpha", "background:#ff5582", Red),
        // Other colours by hue.
        ("background-color hex", "background-color: #00ff00", Green),
        ("short hex", "background-color:#f00", Red),
        ("short hex alpha", "background-color:#00f8", Blue),
        ("rgb", "background-color: rgb(255, 165, 0)", Orange),
        ("rgba", "background: rgba(128, 0, 255, 0.4)", Purple),
        ("rgb percent", "background: rgb(0% 100% 100%)", Cyan),
        ("named", "BACKGROUND-COLOR: Yellow", Yellow),
        ("named pink", "background: hotpink", Pink),
        ("grey hex", "background: #888888", Grey),
        ("black", "background: #000", Grey),
        (
            "gradient",
            "background: linear-gradient(to right, #FF5582A6 0%, transparent)",
            Red,
        ),
        ("last wins", "background: red; background-color: blue", Blue),
        ("other properties", "color: red; font-weight: bold", Default),
        // Malformed / hostile.
        ("empty", "", Default),
        ("no value", "background:", Default),
        ("bad hex length", "background: #12345", Default),
        (
            "url",
            "background: url(https://tracker.example/x.png)",
            Default,
        ),
        ("expression", "background: expression(alert(1))", Default),
        ("unclosed rgb", "background: rgb(1, 2", Default),
        ("unknown name", "background: zażółć", Default),
    ];
    for &(row, style, color) in rows {
        assert_eq!(highlight_color_from_style(style), color, "{row}");
    }
}

/// Beyond the C++ rows: the 80-unit limit of `rgb()` counts UTF-16 units, and the Kelvin sign
/// folds to `k` in a property name as in Qt's case-insensitive compare.
#[test]
fn styles_unicode() {
    let inside = format!("background: rgb(1, 2, 3{})", "ż".repeat(70));
    assert_eq!(highlight_color_from_style(&inside), HighlightColor::Grey);
    let longer = format!("background: rgb(1, 2, 3{})", "ż".repeat(80));
    assert_eq!(highlight_color_from_style(&longer), HighlightColor::Default);
    assert_eq!(
        highlight_color_from_style("bac\u{212A}ground: red"),
        HighlightColor::Red
    );
}

#[test]
fn classes() {
    assert_eq!(highlight_color_from_class("hltr-red"), HighlightColor::Red);
    assert_eq!(
        highlight_color_from_class("inny hltr-Purple"),
        HighlightColor::Purple
    );
    assert_eq!(
        highlight_color_from_class("hltr-gray"),
        HighlightColor::Grey
    );
    assert_eq!(highlight_color_from_class("hltr-"), HighlightColor::Default);
    assert_eq!(highlight_color_from_class("red"), HighlightColor::Default);
    assert_eq!(
        highlight_color_from_class("hltr-czerwony"),
        HighlightColor::Default
    );
}

#[test]
fn tags() {
    use HighlightColor::*;
    let too_long = format!("<mark title=\"{}\">", "a".repeat(600));
    // (row, text, to (None: no tag), closing, color); the texts are ASCII, so the C++'s UTF-16
    // positions are byte positions.
    let rows: Vec<(&str, &str, Option<usize>, bool, HighlightColor)> = vec![
        ("bare", "<mark>x", Some(6), false, Default),
        ("upper", "<MARK>x", Some(6), false, Default),
        ("closing", "</mark>", Some(7), true, Default),
        ("closing blank", "</mark  >", Some(9), true, Default),
        (
            "highlightr",
            "<mark style=\"background: #FF5582A6;\">",
            Some(37),
            false,
            Red,
        ),
        (
            "single quotes",
            "<mark style='background:#ADCCFF'>",
            Some(33),
            false,
            Blue,
        ),
        (
            "unquoted class",
            "<mark class=hltr-green>",
            Some(23),
            false,
            Green,
        ),
        (
            "style before class",
            "<mark class=\"hltr-red\" style=\"background:#ABF7F7\">",
            Some(50),
            false,
            Cyan,
        ),
        ("bare attribute", "<mark hidden>", Some(13), false, Default),
        (
            "blanks",
            "<mark  style = \"background:red\" >",
            Some(33),
            false,
            Red,
        ),
        // Not mark tags.
        ("other tag", "<marker>", None, false, Default),
        ("no blank", "<mark\"x\">", None, false, Default),
        ("self closing", "<mark/>", None, false, Default),
        ("unclosed", "<mark style=\"x", None, false, Default),
        ("unclosed tag", "<mark", None, false, Default),
        (
            "line break",
            "<mark\nstyle=\"background:red\">",
            None,
            false,
            Default,
        ),
        (
            "quote line break",
            "<mark style=\"a\nb\">",
            None,
            false,
            Default,
        ),
        (
            "closing with attribute",
            "</mark class=x>",
            None,
            false,
            Default,
        ),
        ("too long", &too_long, None, false, Default),
        ("no less than", "mark>", None, false, Default),
    ];
    for (row, text, to, closing, color) in rows {
        let tag = mark_tag_at(text, 0);
        let Some(to) = to else {
            assert!(tag.is_none(), "{row}");
            continue;
        };
        let tag = tag.unwrap_or_else(|| panic!("{row}: no tag"));
        assert_eq!(tag.to, to, "{row}");
        assert_eq!(tag.closing, closing, "{row}");
        assert_eq!(tag.color, color, "{row}");
    }
}

/// The 512-unit limit counts UTF-16 units; a value of Polish letters takes as many as ASCII.
#[test]
fn tags_limit_in_utf16_units() {
    let fits = format!("<mark title=\"{}\">", "ż".repeat(497));
    assert_eq!(mark_tag_at(&fits, 0).map(|t| t.to), Some(fits.len()));
    let over = format!("<mark title=\"{}\">", "ż".repeat(498));
    assert!(mark_tag_at(&over, 0).is_none());
    assert!(mark_tag_at("<mar\u{212A}>", 0).is_some());
    assert!(mark_tag_at("<ż", 0).is_none());
    assert!(mark_tag_at("x", 5).is_none());
}

#[test]
fn pairs() {
    let text = "<mark>a <mark style=\"background:red\">b</mark> c</mark> </mark> <mark>x";
    let pairs = find_mark_pairs(text);
    assert_eq!(pairs.len(), 2);
    assert_eq!(pairs[0].open.from, 0);
    assert_eq!(pairs[0].close.from, text.find("</mark> </mark>").unwrap());
    assert_eq!(pairs[1].open.color, HighlightColor::Red);
    assert_eq!(&text[pairs[1].open.to..pairs[1].close.from], "b");
}

#[test]
fn many_tags_stay_linear() {
    let text = format!("{}{}", "<mark>a ".repeat(20000), "</mark ".repeat(20000));
    let start = Instant::now();
    assert_eq!(find_mark_pairs(&text).len(), 0); // "</mark " is no tag
    let _ = render(&text);
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

#[test]
fn find_spans() {
    let text = "a ==b== `==c==` <mark class=hltr-red>d</mark> ==e";
    let spans = find_highlights(text);
    assert_eq!(spans.len(), 2);
    assert_eq!(spans[0].from, 2);
    assert_eq!(spans[0].to, 7);
    assert!(!spans[0].html);
    assert!(spans[1].html);
    assert_eq!(spans[1].color, HighlightColor::Red);
    assert_eq!(&text[spans[1].content_from..spans[1].content_to], "d");
}

/// As the C++'s QChars: an emoji next to `==` is neither space nor punctuation (a surrogate), so
/// `😀==a==` pairs like `x==a==`.
#[test]
fn find_spans_next_to_emoji() {
    let spans = find_highlights("😀==a==😀");
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].from, "😀".len());
    // A BMP symbol counts as punctuation: `⏰==a==` pairs, `a==(b)==` does not.
    assert_eq!(find_highlights("⏰==a==").len(), 1);
    assert!(find_highlights("a==(b)==").is_empty());
}

#[test]
fn set_highlight_rows() {
    let red = "<mark style=\"background: #FF5582A6;\">";
    let blue = "<mark style=\"background: #ADCCFFA6;\">";
    let s = |a: &str, b: &str, c: &str| format!("{a}{b}{c}");
    // (row, text, from, to, colour ("" = remove), expected, selected); from / to in UTF-16 units
    // as in the C++ rows.
    let rows: Vec<(&str, String, usize, usize, &str, String, &str)> = vec![
        (
            "wrap default",
            "Zażółć gęślą jaźń".into(),
            7,
            12,
            "default",
            "Zażółć ==gęślą== jaźń".into(),
            "gęślą",
        ),
        (
            "wrap red",
            "Zażółć gęślą jaźń".into(),
            7,
            12,
            "red",
            s("Zażółć ", red, "gęślą</mark> jaźń"),
            "gęślą",
        ),
        (
            "blanks trimmed",
            "a  bcd  e".into(),
            1,
            8,
            "default",
            "a  ==bcd==  e".into(),
            "bcd",
        ),
        (
            "reversed selection",
            "abc def".into(),
            7,
            4,
            "default",
            "abc ==def==".into(),
            "def",
        ),
        (
            "equals cannot pair",
            "a(b)c".into(),
            1,
            4,
            "default",
            "a<mark>(b)</mark>c".into(),
            "(b)",
        ),
        (
            "recolour equals",
            "x ==ważne== y".into(),
            4,
            9,
            "blue",
            s("x ", blue, "ważne</mark> y"),
            "ważne",
        ),
        (
            "recolour part",
            "x ==ważne== y".into(),
            5,
            6,
            "red",
            s("x ", red, "ważne</mark> y"),
            "ważne",
        ),
        (
            "recolour whole with markers",
            "x ==ważne== y".into(),
            2,
            11,
            "red",
            s("x ", red, "ważne</mark> y"),
            "ważne",
        ),
        (
            "mark to default",
            s("x ", red, "ważne</mark> y"),
            40,
            42,
            "default",
            "x ==ważne== y".into(),
            "ważne",
        ),
        (
            "same colour",
            "x ==a== y".into(),
            4,
            5,
            "default",
            "x ==a== y".into(),
            "a",
        ),
        (
            "remove equals",
            "x ==ważne== y".into(),
            5,
            5,
            "",
            "x ważne y".into(),
            "ważne",
        ),
        (
            "remove mark",
            s("x ", red, "ważne</mark> y"),
            41,
            41,
            "",
            "x ważne y".into(),
            "ważne",
        ),
        (
            "remove nothing",
            "x y".into(),
            0,
            3,
            "",
            "x y".into(),
            "x y",
        ),
        (
            "inner unwrapped",
            "a ==b== c ==d== e".into(),
            0,
            17,
            "red",
            s(red, "a b c d e</mark>", ""),
            "a b c d e",
        ),
        (
            "caret inserts",
            "ab".into(),
            1,
            1,
            "green",
            "a<mark style=\"background: #BBFABBA6;\"></mark>b".into(),
            "",
        ),
        (
            "cuts a highlight",
            "ab ==cd== ef".into(),
            1,
            6,
            "red",
            "ab ==cd== ef".into(),
            "b ==c",
        ),
        (
            "several lines",
            "ab\ncd".into(),
            1,
            4,
            "red",
            "ab\ncd".into(),
            "b\nc",
        ),
        (
            "caret in a marker",
            "x <mark>a</mark>".into(),
            4,
            4,
            "red",
            "x <mark>a</mark>".into(),
            "",
        ),
        (
            "code untouched",
            "`==a==` b".into(),
            8,
            9,
            "default",
            "`==a==` ==b==".into(),
            "b",
        ),
    ];
    for (row, text, from, to, color, expected, selected) in rows {
        let c = if color.is_empty() {
            None
        } else {
            parse_highlight_color_name(color)
        };
        let edit = set_highlight(&text, utf8_offset(&text, from), utf8_offset(&text, to), c);
        assert_eq!(edit.text, expected, "{row}");
        assert_eq!(edit.changed, text != expected, "{row}");
        assert_eq!(
            edit.refused,
            matches!(
                row,
                "cuts a highlight" | "several lines" | "caret in a marker"
            ),
            "{row}"
        );
        assert_eq!(&edit.text[edit.from..edit.to], selected, "{row}");
    }
}

/// An offset inside a character is moved back to its start; one past the end is the end.
#[test]
fn set_highlight_offsets_inside_characters() {
    let text = "ża ba";
    let edit = set_highlight(text, 1, 3, Some(HighlightColor::Default));
    assert_eq!(edit.text, "==ża== ba");
    let edit = set_highlight(text, 4, 100, Some(HighlightColor::Default));
    assert_eq!(edit.text, "ża ==ba==");
}

// --- the renderer's spans ----------------------------------------------------------------------

fn render(text: &str) -> String {
    let r = InlineRenderer::new(RenderContext {
        palette: Palette {
            highlight_background: "H".into(),
            link: "L".into(),
            code_background: "C".into(),
            ..Palette::default()
        },
        ..RenderContext::default()
    });
    render_common::render(&r, text)
}

fn span(color: HighlightColor, html: &str) -> String {
    let tint = if color == HighlightColor::Default {
        "H"
    } else {
        highlight_tint(color)
    };
    format!("<span style=\"background-color:{tint}\">{html}</span>")
}

#[test]
fn render_rows() {
    use HighlightColor as C;
    let rows: Vec<(&str, &str, String)> = vec![
        ("equals", "==ważne==", span(C::Default, "ważne")),
        ("bare mark", "<mark>ważne</mark>", span(C::Default, "ważne")),
        (
            "highlightr red",
            "Zażółć <mark style=\"background: #FF5582A6;\">gęślą</mark> jaźń",
            format!("Zażółć {} jaźń", span(C::Red, "gęślą")),
        ),
        (
            "class",
            "<mark class=\"hltr-blue\">niebieski</mark>",
            span(C::Blue, "niebieski"),
        ),
        (
            "markdown inside",
            "<mark style=\"background:#BBFABB\">**pogrubione** i [[Dom]]</mark>",
            span(
                C::Green,
                "<b>pogrubione</b> i\u{a0}<a href=\"page:Dom\" style=\"color:L;text-decoration:none\">Dom</a>",
            ),
        ),
        (
            "nested",
            "<mark>a <mark style=\"background:red\">b</mark> c</mark>",
            span(C::Default, &format!("a {} c", span(C::Red, "b"))),
        ),
        (
            "equals inside mark",
            "<mark class=hltr-pink>==a==</mark>",
            span(C::Pink, &span(C::Default, "a")),
        ),
        // Unpaired or not a highlight: text.
        ("unclosed", "<mark>otwarte", "&lt;mark&gt;otwarte".into()),
        ("lone closing", "tekst</mark>", "tekst&lt;/mark&gt;".into()),
        (
            "in code",
            "`<mark>x</mark>`",
            "<code style=\"background-color:C\">&lt;mark&gt;x&lt;/mark&gt;</code>".into(),
        ),
        ("in comment", "a %%<mark>x</mark>%% b", "a  b".into()),
        (
            "partner inside a link",
            "<mark>a [b</mark>](https://e.pl)",
            "&lt;mark&gt;a <a href=\"ext:https://e.pl\" style=\"color:L;text-decoration:none\">b&lt;/mark&gt;</a>".into(),
        ),
        (
            "marker tag",
            "<marker>x</marker>",
            "&lt;marker&gt;x&lt;/marker&gt;".into(),
        ),
        // Hostile CSS and HTML: never passed on, only the palette.
        (
            "css injection",
            "<mark style=\"background:red;position:fixed;top:0\">x</mark>",
            span(C::Red, "x"),
        ),
        (
            "quote breakout",
            "<mark style='background:red\" onmouseover=\"alert(1)'>x</mark>",
            span(C::Red, "x"),
        ),
        (
            "url background",
            "<mark style=\"background:url(https://t.example/p.gif)\">x</mark>",
            span(C::Default, "x"),
        ),
        (
            "script inside",
            "<mark><script>alert(1)</script></mark>",
            span(C::Default, "&lt;script&gt;alert(1)&lt;/script&gt;"),
        ),
        (
            "event handler",
            "<mark onclick=\"alert(1)\">x</mark>",
            span(C::Default, "x"),
        ),
    ];
    for (name, input, expected) in rows {
        assert_eq!(render(input), expected, "{name}");
    }
}

#[test]
fn rendered_colours_are_palette_only() {
    // Whatever a note writes, the only colours in the output are the palette's.
    let html = render(
        "<mark style=\"background: #123456; color: #fff\">a</mark><mark style=\"background: rgb(1,2,3)\">b</mark>",
    );
    assert!(!html.contains("#123456"));
    assert!(!html.contains("#fff"));
    assert!(!html.contains("rgb"));
    assert!(html.contains(highlight_tint(HighlightColor::Blue)));
}

#[test]
fn wrapped_text_renders_highlighted() {
    for &color in &HighlightColor::ALL[1..] {
        let edit = set_highlight("jeden dwa trzy", 6, 9, Some(color));
        assert_eq!(
            render(&edit.text),
            format!("jeden {} trzy", span(color, "dwa")),
            "{color:?}"
        );
    }
}
