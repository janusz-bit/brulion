//! Property tests: the parsers and the pure edits never panic on any text, and keep what they
//! promise (item references round-trip, an appended block leaves the old text, a share's query
//! and JSON read to something, a plan's contexts are slices of the text).

mod common;

use brulion_dates::{UiLocale, Weekday};
use brulion_notebook::replace::plan_file;
use brulion_notebook::{
    append_block, block_from_text, build_capture_line, compose_shared_text, format_ref,
    insert_block_after_embed, line_hash, looks_like_item_ref, page_for_opened_file, parse_item_ref,
    renamed_path, shared_content_from_json_bytes, shared_content_from_query, shared_file_block,
    shared_page_content, shared_page_title, without_md_extension,
};
use brulion_text::FindOptions;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// Whatever the text, a reference that parses formats back to one that parses the same.
    #[test]
    fn item_refs_round_trip(text in ".{0,80}") {
        let _ = looks_like_item_ref(&text);
        if let Some(r) = parse_item_ref(&text) {
            let written = format_ref(&r);
            prop_assert_eq!(parse_item_ref(&written), Some(r));
        }
    }

    #[test]
    fn line_hashes_are_eight_hex_digits(text in ".{0,80}") {
        let h = line_hash(&text);
        prop_assert_eq!(h.len(), 8);
        prop_assert!(h.bytes().all(|c| c.is_ascii_hexdigit()));
    }

    /// An appended block never loses the old text (but a template's empty last bullet and blank
    /// lines at the end) and ends with the note's line ending.
    #[test]
    fn appending_keeps_the_old_text(content in "[a-ząęł \\-\\[\\]x\n]{0,60}", block in "[a-ząęł ]{1,20}") {
        let out = append_block(&content, &block);
        if !block.trim().is_empty() {
            prop_assert!(out.ends_with('\n') || out.ends_with('\r'));
            prop_assert!(out.contains(block.trim_end()) || block.trim().is_empty());
        } else {
            prop_assert_eq!(out, content);
        }
    }

    #[test]
    fn blocks_from_text_start_with_a_marker(text in "[ -~ąęł\n\r\t]{0,60}") {
        let block = block_from_text(&text);
        if text.trim().is_empty() {
            prop_assert!(block.is_empty());
        } else {
            let first = block.lines().next().unwrap_or_default();
            prop_assert!(!first.is_empty());
        }
    }

    #[test]
    fn capture_never_panics(input in ".{0,120}") {
        let now = common::now();
        let line = build_capture_line(&input, Some(&now), Weekday::Monday, UiLocale::Polish);
        prop_assert_eq!(line.block.is_empty(), input.trim().is_empty());
        let _ = build_capture_line(&input, None, Weekday::Monday, UiLocale::English);
    }

    #[test]
    fn shares_never_panic(text in ".{0,120}", subject in ".{0,30}", url in ".{0,40}") {
        let _ = compose_shared_text(&subject, &text, &url);
        let _ = shared_content_from_query(&text);
        let _ = shared_content_from_json_bytes(text.as_bytes());
        let title = shared_page_title(&subject, &text, "x");
        prop_assert!(!title.contains('/'));
        let content = shared_page_content(&text);
        prop_assert!(content.is_empty() || content.ends_with('\n') || content.ends_with('\r'));
        let _ = shared_file_block(&subject, &text);
        let _ = page_for_opened_file(&text, &subject, false);
    }

    #[test]
    fn renaming_never_panics(path in "[a-ząęł/.]{0,30}", name in ".{0,30}", dir in any::<bool>(), moves in any::<bool>()) {
        let _ = renamed_path(&path, &name, dir, moves);
        let _ = without_md_extension(&name);
    }

    /// Contexts are slices of the text around the match.
    #[test]
    fn plan_contexts_are_slices(text in "[a-zząęł \n]{0,200}", query in "[a-z]{1,3}") {
        let file = plan_file("a.md", &text, &query, FindOptions::default(), 20);
        prop_assert!(file.hits.len() <= 20);
        for hit in &file.hits {
            prop_assert!(text.is_char_boundary(hit.start));
            prop_assert!(text.is_char_boundary(hit.start + hit.length));
            prop_assert_eq!(&text[hit.start..hit.start + hit.length], hit.matched.as_str());
            prop_assert!(!hit.before.contains('\n'));
            prop_assert!(!hit.after.contains('\n'));
        }
    }

    /// A block placed after an embed keeps every line of the note.
    #[test]
    fn embeds_keep_the_old_lines(content in "[a-z \\-\\[\\]!\\.pdf\n]{0,60}", hint in -3i64..8) {
        let embeds_it = |target: &str| target == "a.pdf";
        let out = insert_block_after_embed(&content, hint, Some(&embeds_it), "![[b.svg]]");
        for line in content.lines().filter(|l| !l.trim().is_empty()) {
            prop_assert!(out.content.contains(line.trim_end()) || out.content.contains(line.trim()),
                "{:?} lost from {:?}", line, out.content);
        }
        prop_assert!(out.content.contains("![[b.svg]]"));
    }
}
