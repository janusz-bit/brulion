//! `pasted_html_to_markdown`: HTML from the clipboard (untrusted) to Markdown for the editor.
//! Malicious links and pictures, dropped elements, escaping, malformed and deep documents, Polish
//! text, and HTML in the shapes office suites and browsers put on the clipboard.

use brulion_io::htmlmarkdown::{PastedMarkdown, pasted_html_to_markdown};
use proptest::prelude::*;

fn md(html: &str) -> String {
    pasted_html_to_markdown(html).markdown
}

#[test]
fn polish_text_keeps_its_letters_and_emphasis() {
    assert_eq!(
        md("<p><b>Zażółć</b> <i>gęślą</i> jaźń</p>"),
        "**Zażółć** *gęślą* jaźń\n"
    );
    assert_eq!(md("<p>ĄĆĘŁŃÓŚŹŻ ąćęłńóśźż</p>"), "ĄĆĘŁŃÓŚŹŻ ąćęłńóśźż\n");
}

#[test]
fn lists_headings_and_links_become_markdown() {
    let out = md(concat!(
        "<h2>Zakupy</h2>",
        "<ul><li><a href=\"https://example.pl\">Zażółć</a></li><li>gęślą <b>jaźń</b></li></ul>",
        "<ol><li>pierwszy</li><li>drugi</li></ol>",
    ));
    assert_eq!(
        out,
        "## Zakupy\n\n- [Zażółć](https://example.pl)\n- gęślą **jaźń**\n1. pierwszy\n2. drugi\n"
    );
}

#[test]
fn only_http_https_and_mailto_links_keep_their_target() {
    for href in [
        "javascript:alert(1)",
        "JaVaScRiPt:alert(1)",
        "java&#9;script:alert(1)",
        "java&#10;script:alert(1)",
        " javascript:alert(1)",
        "vbscript:msgbox(1)",
        "data:text/html,<script>alert(1)</script>",
        "data:text/html;base64,PHNjcmlwdD4=",
        "file:///etc/passwd",
        "/x",
        "../Notatki/sekret.md",
        "notatka.md",
        "#rozdział",
        "obsidian://open?vault=a",
        "ftp://example.pl/plik",
        "tel:+48123456789",
        "brulion-img:0",
        "",
    ] {
        let html = format!("<p>Przed <a href=\"{href}\">Zażółć</a> po</p>");
        assert_eq!(md(&html), "Przed Zażółć po\n", "href {href:?}");
    }
    assert_eq!(
        md("<p><a href=\"https://example.pl/ścieżka\">ąę</a></p>"),
        "[ąę](https://example.pl/ścieżka)\n"
    );
    assert_eq!(
        md("<p><a href=\"HTTP://example.pl/\">strona</a></p>"),
        "[strona](HTTP://example.pl/)\n"
    );
    assert_eq!(
        md("<p><a href=\"mailto:jan@example.pl\">Jan</a></p>"),
        "[Jan](mailto:jan@example.pl)\n"
    );
    assert_eq!(
        md("<p><a href=\"mailto:jan@example.pl\">jan@example.pl</a></p>"),
        "<mailto:jan@example.pl>\n"
    );
    assert_eq!(
        md("<p><a href=\"https://example.pl/\">https://example.pl/</a></p>"),
        "<https://example.pl/>\n"
    );
}

#[test]
fn a_link_target_cannot_break_out_of_its_destination() {
    let out = md("<p><a href=\"https://example.pl/a b)(c<d>\">x</a></p>");
    assert_eq!(out, "[x](https://example.pl/a%20b%29%28c%3Cd%3E)\n");
}

#[test]
fn only_absolute_http_pictures_stay_and_the_rest_are_counted() {
    let PastedMarkdown {
        markdown,
        dropped_images,
    } = pasted_html_to_markdown(concat!(
        "<p><img src=\"https://example.pl/żółw.png\" alt=\"Żółw\"></p>",
        "<p><img src=\"x\" onerror=\"alert(1)\">",
        "<img src=\"data:image/png;base64,iVBORw0KGgo=\">",
        "<img src=\"/obrazy/a.png\">",
        "<img src=\"file:///C:/Users/x/clip_image001.png\">",
        "<img src=\"cid:image001.png@01D\">",
        "<img src=\"javascript:alert(1)\">",
        "<img src=\"\">tekst</p>",
    ));
    assert_eq!(markdown, "![Żółw](https://example.pl/żółw.png)\n\ntekst\n");
    assert_eq!(dropped_images, 7);
    assert!(!markdown.contains("onerror"));
}

#[test]
fn scripts_styles_frames_and_svg_leave_nothing() {
    let out = md(concat!(
        "<script>alert('x')</script>",
        "<style>p{color:red}</style>",
        "<p>Treść</p>",
        "<iframe src=\"javascript:alert(1)\"></iframe>",
        "<svg onload=\"alert(1)\"><text>svg</text></svg>",
        "<object data=\"x.swf\"></object><embed src=\"y\">",
        "<noscript>bez skryptów</noscript>",
        "<template><p>szablon</p></template>",
    ));
    assert_eq!(out, "Treść\n");
}

#[test]
fn an_embedded_player_becomes_a_link_but_never_a_javascript_one() {
    let out = md("<iframe src=\"https://www.youtube.com/embed/abc123\" title=\"Film\"></iframe>");
    assert_eq!(out, "[Film](https://www.youtube.com/watch?v=abc123)\n");
}

#[test]
fn html_text_is_escaped_never_raw() {
    let out = md("<p>&lt;img src=x onerror=alert(1)&gt; &lt;script&gt;alert(1)&lt;/script&gt;</p>");
    assert_eq!(
        out,
        "\\<img src=x onerror=alert(1)> \\<script>alert(1)\\</script>\n"
    );
    let out = md("<p>&lt;!-- komentarz --&gt; &lt;?php ?&gt;</p>");
    assert_eq!(out, "\\<!-- komentarz --> \\<?php ?>\n");
}

#[test]
fn markdown_looking_text_stays_text() {
    assert_eq!(md("<p># nie nagłówek</p>"), "\\# nie nagłówek\n");
    assert_eq!(md("<p>- nie lista</p>"), "\\- nie lista\n");
    assert_eq!(md("<p>2025. rok</p>"), "2025\\. rok\n");
    assert_eq!(md("<p>[[nie link]]</p>"), "\\[\\[nie link\\]\\]\n");
}

#[test]
fn malformed_html_never_panics_and_keeps_its_text() {
    // Misnested tags: the parser closes the inner one; the text survives in order.
    assert_eq!(
        md("<p><b>gruby <i>oba</b> pochyły</i>"),
        "**gruby** ***oba*** pochyły\n"
    );
    assert_eq!(md("<ul><li>a<li>b</ul>"), "- a\n- b\n");
    for html in [
        "<",
        "<<<>>>",
        "<a href=\"",
        "<a href='javascript:x'>bez końca",
        "</p></p></div>",
        "<img",
        "<table><tr><td>a<td>b",
        "&#xD800; &#0; &bogus;",
    ] {
        let _ = pasted_html_to_markdown(html);
    }
}

#[test]
fn a_very_deep_document_is_capped_not_overflowing_the_stack() {
    let depth = 10_000;
    let html = format!("{}głęboko{}", "<div>".repeat(depth), "</div>".repeat(depth));
    let out = md(&html);
    assert!(out.len() < 64, "{out:?}");
    let nested_lists = format!(
        "{}lista{}",
        "<ul><li>".repeat(5_000),
        "</li></ul>".repeat(5_000)
    );
    let _ = pasted_html_to_markdown(&nested_lists);
}

#[test]
fn private_use_markers_in_the_input_cannot_forge_checkboxes_or_pictures() {
    let out = md("<p>\u{E000}\u{E001}\u{E002}x\u{E003} brulion-img:0</p>");
    assert_eq!(out, "x brulion-img:0\n");
}

#[test]
fn google_docs_wrapper_does_not_bold_everything() {
    let html = concat!(
        "<meta charset=\"utf-8\"><b style=\"font-weight:normal;\" id=\"docs-internal-guid-1a2b\">",
        "<p dir=\"ltr\" style=\"line-height:1.38;margin-top:0pt;margin-bottom:0pt;\">",
        "<span style=\"font-size:11pt;font-family:Arial;font-weight:700;\">Ważne</span>",
        "<span style=\"font-size:11pt;font-family:Arial;font-weight:400;\"> zadanie</span></p>",
        "<ul><li dir=\"ltr\"><p dir=\"ltr\"><span style=\"font-weight:400;\">gęś</span></p></li></ul>",
        "</b>",
    );
    assert_eq!(md(html), "**Ważne** zadanie\n\n- gęś\n");
}

#[test]
fn word_markup_leaves_no_residue() {
    let html = concat!(
        "<html xmlns:o=\"urn:schemas-microsoft-com:office:office\"><head>",
        "<meta name=Generator content=\"Microsoft Word 15\"><style><!-- p.MsoNormal {mso-style-parent:\"\";} --></style>",
        "</head><body lang=PL><!--StartFragment-->",
        "<p class=MsoNormal><b>Żółta</b> łódź<o:p></o:p></p>",
        "<!--[if gte vml 1]><v:shape><v:imagedata src=\"file:///C:/x.png\"/></v:shape><![endif]-->",
        "<![if !vml]><img width=10 height=10 src=\"file:///C:/Users/x/clip_image001.png\"><![endif]>",
        "<p class=MsoListParagraph style='mso-list:l0 level1 lfo1'><![if !supportLists]><span>·<span>&nbsp;&nbsp;</span></span><![endif]>punkt<o:p></o:p></p>",
        "<!--EndFragment--></body></html>",
    );
    let out = pasted_html_to_markdown(html);
    assert!(!out.markdown.contains("mso"), "{:?}", out.markdown);
    assert!(!out.markdown.contains("o:p"), "{:?}", out.markdown);
    assert!(!out.markdown.contains("if gte"), "{:?}", out.markdown);
    assert!(!out.markdown.contains("file:"), "{:?}", out.markdown);
    assert!(
        out.markdown.starts_with("**Żółta** łódź\n"),
        "{:?}",
        out.markdown
    );
    assert!(out.markdown.contains("punkt"), "{:?}", out.markdown);
    assert_eq!(out.dropped_images, 1);
}

#[test]
fn code_from_a_page_becomes_a_fenced_block() {
    let out = md("<pre><code class=\"language-rust\">fn main() {\n    let ż = 1;\n}</code></pre>");
    assert_eq!(out, "```rust\nfn main() {\n    let ż = 1;\n}\n```\n");
}

#[test]
fn empty_and_whitespace_only_html_gives_nothing() {
    for html in [
        "",
        "   ",
        "<p></p>",
        "<div><br></div>",
        "<script>x</script>",
    ] {
        let out = pasted_html_to_markdown(html);
        assert_eq!(out.markdown.trim(), "", "{html:?}");
        assert_eq!(out.dropped_images, 0);
    }
}

/// Whether a line holds `<` followed by a letter, `/`, `!` or `?` with no backslash in front of
/// it: what a renderer could read as a raw HTML tag.
fn has_raw_tag(line: &str) -> bool {
    let chars: Vec<char> = line.chars().collect();
    let mut code = false;
    for (i, &c) in chars.iter().enumerate() {
        if c == '`' {
            code = !code;
            continue;
        }
        if code || c != '<' {
            continue;
        }
        let escaped = i > 0 && chars[i - 1] == '\\';
        let next = chars.get(i + 1).copied();
        let autolink = line[line.char_indices().nth(i).map_or(0, |(b, _)| b)..]
            .starts_with("<http")
            || line[line.char_indices().nth(i).map_or(0, |(b, _)| b)..].starts_with("<mailto:");
        if !escaped
            && !autolink
            && next.is_some_and(|n| n.is_alphabetic() || matches!(n, '/' | '!' | '?'))
        {
            return true;
        }
    }
    false
}

#[test]
fn the_raw_tag_check_itself_works() {
    assert!(has_raw_tag("a <b> c"));
    assert!(has_raw_tag("</p>"));
    assert!(!has_raw_tag("a \\<b> c"));
    assert!(!has_raw_tag("`<b>`"));
    assert!(!has_raw_tag("<https://example.pl>"));
    assert!(!has_raw_tag("a < b"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Whatever text an HTML document carries, no line of the Markdown holds a raw tag outside
    /// code: the text `<x>` is always escaped.
    #[test]
    fn no_raw_html_tag_in_the_output(
        text in "[a-zA-Ząćęłńóśźż <>/!?&;#=\"'-]{0,40}",
        tag in prop::sample::select(vec!["p", "b", "i", "li", "div", "span", "h1", "td"]),
    ) {
        let escaped = text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let html = format!("<{tag}>{escaped}</{tag}><p>&lt;{text}</p>");
        let out = pasted_html_to_markdown(&html).markdown;
        let mut fence = false;
        for line in out.lines() {
            if line.starts_with("```") || line.starts_with("~~~") {
                fence = !fence;
                continue;
            }
            prop_assert!(fence || !has_raw_tag(line), "{line:?} in {out:?}");
        }
    }

    /// Arbitrary input never panics.
    #[test]
    fn arbitrary_input_never_panics(input in ".{0,200}") {
        let _ = pasted_html_to_markdown(&input);
    }
}

#[test]
fn css_backgrounds_are_not_highlights_but_mark_is() {
    // A dark code editor and a light page as Chromium copies them: their computed background on
    // every element.
    assert_eq!(
        md(concat!(
            "<div style=\"color:#d4d4d4;background-color:#1e1e1e;font-family:Consolas\">",
            "<div><span style=\"color:#569cd6\">let</span> żółw = 1;</div></div>",
        )),
        "`let żółw = 1;`\n"
    );
    assert_eq!(
        md(
            "<p style=\"background-color: rgb(255, 255, 255); BACKGROUND: #0d1117\">gęś <span style=\"background:yellow\">ąę</span></p>"
        ),
        "gęś ąę\n"
    );
    assert_eq!(md("<p>to <mark>ważne</mark></p>"), "to ==ważne==\n");
    // Text that talks about CSS is left alone.
    assert_eq!(
        md("<p>background-color: red;</p>"),
        "background-color: red;\n"
    );
}
