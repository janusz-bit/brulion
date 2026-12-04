//! Properties of blocktext's text-in / text-out functions on random notes of Polish words, emoji
//! (with skin tones, flags, ZWJ sequences), combining marks and the dialect's markers: the inline
//! edit mapping round-trips, positions stay on characters, line endings come back.

use brulion_app_editor::blocktext::*;
use brulion_markdown::BlockDocument;
use proptest::prelude::*;

const PIECES: &[&str] = &[
    "Zażółć",
    "gęślą",
    "jaźń",
    "żółw",
    "ŁÓDŹ",
    "e\u{301}",
    "a\u{308}\u{301}",
    "😀",
    "👍🏽",
    "🇵🇱",
    "👨\u{200d}👩\u{200d}👧",
    "\u{a0}",
    " ",
    "  ",
    "\t",
    "\n",
    "\n",
    "\n",
    "\r\n",
    "\r",
    "- ",
    "  - ",
    "\t- ",
    "[ ] ",
    "[x] ",
    "TODO ",
    "```",
    "```js",
    "````",
    "~~~",
    "> ",
    "> [!tip] ",
    "# ",
    "## ",
    "| a | b |\n|---|---|\n| 1 | 2 |",
    "[[",
    "]]",
    "![[",
    "((",
    "))",
    "!((",
    "#",
    "#tag",
    "/",
    "@",
    "📅 2026-10-16",
    "⏰ 2026-10-15 09:00",
    "⏰! ",
    "🔁 every week",
    "{{",
    "}}",
    "`",
    "$$",
    "^kod123",
    "id:: 650f1c2a-0000-4000-8000-000000000001",
    "---",
    "tytuł: x",
    "![a](https://example.com/a.png)",
    "![[a.png]]",
    "x",
    "|",
    "(@2026-10-15 09:00)",
];

fn note() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(PIECES), 0..40).prop_map(|p| p.concat())
}

/// A text as an editor gives it back: no "\r".
fn editor_text() -> impl Strategy<Value = String> {
    note().prop_map(|t| shown_text(&t))
}

fn uniform(eol: &'static str) -> impl Strategy<Value = String> {
    editor_text().prop_map(move |t| t.replace('\n', eol))
}

fn eol() -> impl Strategy<Value = &'static str> {
    prop::sample::select(&["\n", "\r\n", "\r"][..])
}

/// The character boundaries of `s` (with its end).
fn boundaries(s: &str) -> Vec<usize> {
    s.char_indices().map(|(i, _)| i).chain([s.len()]).collect()
}

fn replaced(text: &str, from: usize, removed: usize, inserted: &str) -> String {
    format!("{}{inserted}{}", &text[..from], &text[from + removed..])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn the_edit_mapping_round_trips(content in note()) {
        let doc = BlockDocument::new(&content);
        for i in 0..doc.count() {
            let e = doc.at(i);
            let s = shape_of(e);
            prop_assert!(s.edit_offset + s.edit_suffix <= e.body.len());
            let head = &e.body[..s.edit_offset];
            let tail = &e.body[e.body.len() - s.edit_suffix..];
            prop_assert_eq!(format!("{head}{}{tail}", s.edit_text), e.body.clone());
            prop_assert_eq!(body_with_edit_text(e, &s.edit_text), e.body.clone());
            // Any edit gives a body that never panics and reads back as one block's text.
            let edited = body_with_edit_text(e, &format!("{}ż\n```", s.edit_text));
            prop_assert!(!edited.is_empty());
            let _ = plain_text_of(e, 20);
            let _ = without_task_marker(e);
        }
        let _ = document_headings_with_rows(&doc);
    }

    #[test]
    fn plain_text_stays_within_its_limit(content in note(), max in 1usize..40) {
        let doc = BlockDocument::new(&content);
        for i in 0..doc.count() {
            let t = plain_text_of(doc.at(i), max);
            prop_assert!(t.encode_utf16().count() <= max, "{:?}", t);
        }
    }

    #[test]
    fn snapped_positions_are_characters(text in note(), pos in 0usize..400) {
        let p = snap_to_character(&text, pos);
        prop_assert!(p <= text.len());
        prop_assert!(text.is_char_boundary(p));
        prop_assert!(p >= pos.min(text.len()));
        // The nearest one: no boundary between the position and the result.
        prop_assert!((pos.min(text.len())..p).all(|i| !text.is_char_boundary(i)));
    }

    #[test]
    fn line_endings_come_back(original in note(), eol in eol()) {
        // Nothing edited: the original itself.
        prop_assert_eq!(restore_line_endings(&original, &shown_text(&original), eol), original.clone());
    }

    #[test]
    fn restored_text_shows_the_edit(original in note(), edited in editor_text(), eol in eol()) {
        let restored = restore_line_endings(&original, &edited, eol);
        // Without a lone "\r" the restored text shows what was edited (a lone "\r" before an
        // inserted line break merges with it: source_edit_of() keeps the two apart).
        if !original.replace("\r\n", "").contains('\r') && eol != "\r" {
            prop_assert_eq!(shown_text(&restored), edited.clone());
        }
        // The unchanged start keeps its bytes.
        let shown = shown_text(&original);
        let d = TextDelta::between(&shown, &edited);
        let kept = &shown[..d.from];
        prop_assert!(shown_text(&restored).starts_with(kept));
    }

    #[test]
    fn source_edits_show_what_the_editor_shows(
        original in note(),
        inserted in editor_text(),
        eol in eol(),
        a in 0usize..1000,
        b in 0usize..1000,
    ) {
        let shown = shown_text(&original);
        let bounds = boundaries(&shown);
        let (x, y) = (bounds[a % bounds.len()], bounds[b % bounds.len()]);
        let (from, to) = (x.min(y), x.max(y));
        let edit = source_edit_of(&original, from, to - from, &inserted, eol).expect("an edit");
        let result = replaced(&original, edit.from, edit.removed, &edit.inserted);
        prop_assert_eq!(shown_text(&result), replaced(&shown, from, to - from, &inserted));
    }

    #[test]
    fn source_edits_agree_with_restored_line_endings(
        eol in eol(),
        seed in (uniform("\n"), editor_text(), 0usize..1000, 0usize..1000),
    ) {
        // A text whose every line ends with `eol`: one edit placed in it is what restoring the
        // line endings of the whole edited text gives.
        let (text, inserted, a, b) = seed;
        let original = text.replace('\n', eol);
        let shown = shown_text(&original);
        let bounds = boundaries(&shown);
        let (x, y) = (bounds[a % bounds.len()], bounds[b % bounds.len()]);
        let (from, to) = (x.min(y), x.max(y));
        let edited = replaced(&shown, from, to - from, &inserted);
        let edit = source_edit_of(&original, from, to - from, &inserted, eol).expect("an edit");
        let result = replaced(&original, edit.from, edit.removed, &edit.inserted);
        prop_assert_eq!(result, restore_line_endings(&original, &edited, eol));
    }

    #[test]
    fn source_edits_outside_the_text_are_none(original in note(), extra in 1usize..5) {
        let shown = shown_text(&original);
        prop_assert!(source_edit_of(&original, shown.len() + extra, 0, "x", "\n").is_none());
        prop_assert!(source_edit_of(&original, 0, shown.len() + extra, "x", "\n").is_none());
    }

    #[test]
    fn deltas_turn_one_version_into_the_other(before in note(), after in note()) {
        let d = TextDelta::between(&before, &after);
        prop_assert_eq!(replaced(&before, d.from, d.removed.len(), &d.inserted), after.clone());
        prop_assert_eq!(replaced(&after, d.from, d.inserted.len(), &d.removed), before.clone());
        prop_assert!(before.is_char_boundary(d.from));
    }

    #[test]
    fn triggers_name_ranges_of_the_line(text in note()) {
        for cursor in boundaries(&text) {
            if let Some(t) = completion_trigger_at(&text, cursor) {
                prop_assert!(t.from <= cursor && cursor <= t.to && t.to <= text.len());
                prop_assert!(text.is_char_boundary(t.from) && text.is_char_boundary(t.to));
                prop_assert!(!text[t.from..cursor].contains('\n'));
                prop_assert!(text[..cursor].ends_with(&t.filter));
            }
        }
        prop_assert!(completion_trigger_at(&text, text.len() + 1).is_none());
    }

    #[test]
    fn tokens_go_in_with_their_spaces(text in note(), cursor in 0usize..400) {
        let (out, after) = insert_token_at(&text, cursor, "📅 2026-10-16");
        prop_assert!(out.contains("📅 2026-10-16"));
        prop_assert!(out.is_char_boundary(after) && after <= out.len());
        // Only the token and at most a space on each side came in; the text around is kept.
        let c = snap_to_character(&text, cursor);
        let added = out.len() - text.len();
        prop_assert!(("📅 2026-10-16".len()..="📅 2026-10-16".len() + 2).contains(&added));
        prop_assert!(out.starts_with(&text[..c]) && out.ends_with(&text[c..]));
        // The cursor lands after the token (and its space): what followed it comes next.
        prop_assert_eq!(&out[after..], &text[c..]);
    }

    #[test]
    fn fences_and_embeds_never_panic(text in note()) {
        let _ = parse_fence(&text);
        let _ = missing_closing_fence(&text);
        let _ = embeds_of(&text);
        let _ = transclusions_of(&text);
        let _ = only_embeds(&text, true);
        let _ = retarget_web_picture(&text, "https://example.com/a.png", "assets/Mój kot.png");
        let _ = has_filing_date(&text);
        let _ = table_cell_lines(&text);
        let _ = query_info(&text, |_| true);
        let _ = frontmatter_properties(&text);
        let _ = only_note_mode_key(&text);
    }
}
