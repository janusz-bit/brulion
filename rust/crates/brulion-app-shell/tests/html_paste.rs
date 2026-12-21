//! `editor.pasteHtml`: every outcome, the 4 MiB boundary, invalid params, and that it needs no
//! open notebook.

use std::sync::Arc;

use brulion_app_shell::html_paste::MAX_PASTE_HTML_BYTES;
use brulion_app_shell::{AppShell, EditorPasteHtmlResult, PasteHtmlOutcome, ShellConfig};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::json;

/// A shell with no notebook open: the method must work without one.
fn shell() -> AppShell {
    let dt = jiff::civil::date(2026, 12, 21).at(9, 0, 0, 0);
    AppShell::new(
        Arc::new(MemFs::new()),
        Arc::new(FixedClock::new(dt, 1_797_843_600_000)),
        ShellConfig::default(),
    )
}

fn paste(html: &str, text: &str) -> EditorPasteHtmlResult {
    let value = shell()
        .handle_rpc("editor.pasteHtml", json!({ "html": html, "text": text }))
        .expect("editor.pasteHtml answers");
    serde_json::from_value(value).expect("an EditorPasteHtmlResult")
}

#[test]
fn a_web_list_with_a_link_is_converted() {
    let out = paste(
        "<ul><li><a href=\"https://example.pl\">Zażółć</a></li><li>gęślą <b>jaźń</b></li></ul>",
        "Zażółć\ngęślą jaźń",
    );
    assert_eq!(out.outcome, PasteHtmlOutcome::Converted);
    assert_eq!(
        out.markdown.as_deref(),
        Some("- [Zażółć](https://example.pl)\n- gęślą **jaźń**")
    );
    assert_eq!(out.dropped_images, 0);
}

#[test]
fn malicious_links_keep_only_their_label_and_pictures_are_counted() {
    let out = paste(
        "<p><a href=\"javascript:alert(1)\">kliknij</a> i <b>gęś</b><img src=\"data:image/png;base64,AA==\"></p>",
        "kliknij i gęś",
    );
    assert_eq!(out.outcome, PasteHtmlOutcome::Converted);
    assert_eq!(out.markdown.as_deref(), Some("kliknij i **gęś**"));
    assert_eq!(out.dropped_images, 1);
}

#[test]
fn brulions_own_copy_keeps_its_text() {
    let out = paste(
        "<meta name=\"generator\" content=\"Brulion\"><ul><li>ą</li></ul>",
        "- ą",
    );
    assert_eq!(out.outcome, PasteHtmlOutcome::OwnCopy);
    assert_eq!(out.markdown, None);
}

#[test]
fn text_that_already_reads_as_markdown_is_what_was_meant() {
    let out = paste(
        "<div><span>**gruby** i [[Strona]]</span></div>",
        "**gruby** i [[Strona]]",
    );
    assert_eq!(out.outcome, PasteHtmlOutcome::TextIsMarkdown);
    assert_eq!(out.markdown, None);
}

#[test]
fn a_code_editors_coloured_spans_add_nothing() {
    let html = concat!(
        "<div style=\"color:#d4d4d4;background-color:#1e1e1e\">",
        "<div><span style=\"color:#569cd6\">let</span> <span>żółw</span> = 1;</div>",
        "<div>&nbsp;&nbsp;&nbsp;&nbsp;<span>wynik</span>(żółw);</div></div>",
    );
    let out = paste(html, "let żółw = 1;\n    wynik(żółw);");
    assert_eq!(out.outcome, PasteHtmlOutcome::NoStructure);
    assert_eq!(out.markdown, None);
}

#[test]
fn html_without_text_is_empty() {
    let out = paste("<script>alert(1)</script><img src=\"file:///x.png\">", "");
    assert_eq!(out.outcome, PasteHtmlOutcome::Empty);
    assert_eq!(out.dropped_images, 1);
}

#[test]
fn html_and_text_up_to_four_mebibytes_are_converted_and_one_byte_more_is_too_large() {
    let body = |len: usize| {
        let inner = len - "<p></p>".len();
        format!("<p>{}{}</p>", "ż".repeat(inner / 2), "a".repeat(inner % 2))
    };
    let exact = body(MAX_PASTE_HTML_BYTES);
    assert_eq!(exact.len(), MAX_PASTE_HTML_BYTES);
    assert_eq!(paste(&exact, "").outcome, PasteHtmlOutcome::Converted);

    let over = format!("{exact} ");
    assert_eq!(over.len(), MAX_PASTE_HTML_BYTES + 1);
    let out = paste(&over, "");
    assert_eq!(out.outcome, PasteHtmlOutcome::TooLarge);
    assert_eq!(out.markdown, None);

    let text = "a".repeat(MAX_PASTE_HTML_BYTES + 1);
    assert_eq!(paste("<b>a</b>", &text).outcome, PasteHtmlOutcome::TooLarge);
}

#[test]
fn html_is_required() {
    let err = shell()
        .handle_rpc("editor.pasteHtml", json!({}))
        .expect_err("html is required");
    assert_eq!(err.code, "invalid_params");
    let err = shell()
        .handle_rpc("editor.pasteHtml", json!({ "html": 5 }))
        .expect_err("html is a string");
    assert_eq!(err.code, "invalid_params");
}

#[test]
fn text_is_optional() {
    let value = shell()
        .handle_rpc("editor.pasteHtml", json!({ "html": "<i>ąę</i>" }))
        .expect("text defaults to empty");
    let out: EditorPasteHtmlResult = serde_json::from_value(value).unwrap();
    assert_eq!(out.outcome, PasteHtmlOutcome::Converted);
    assert_eq!(out.markdown.as_deref(), Some("*ąę*"));
}

#[test]
fn the_wire_names_are_camel_case() {
    let value = shell()
        .handle_rpc(
            "editor.pasteHtml",
            json!({ "html": "<p>x</p>", "text": "" }),
        )
        .unwrap();
    assert_eq!(
        value,
        json!({ "outcome": "converted", "markdown": "x", "droppedImages": 0 })
    );
    let value = shell()
        .handle_rpc(
            "editor.pasteHtml",
            json!({ "html": "<p>x</p>", "text": "x" }),
        )
        .unwrap();
    assert_eq!(
        value,
        json!({ "outcome": "noStructure", "droppedImages": 0 })
    );
}
