//! End-to-end Wave 9 integration tests for `brulion-app-shell` over `MemFs` + `FixedClock`:
//! - Natural-language date/time/reminder phrase parsing (`dates.parse` via `brulion-dates`)
//! - Stateful Vim modal editing (`vim.feed`, `vim.reset` via `brulion-vim`)
//! - Threaded note comments under `.brulion/comments/` (`comments.*` via `brulion-comments`)
//! - Custom theme pages (`themes.list`, `themes.apply` via `brulion-extensions::themepage`)
//! - Interactive SVG drawings & Obsidian Excalidraw import (`drawing.*` via `brulion-drawing`)

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, CommentListResult, DatesParseResult, DrawingElementKind,
    DrawingImportExcalidrawResult, DrawingListResult, DrawingSaveResult, DrawingSceneDto,
    PageDetail, PlatformKind, ShellConfig, ShellEvent, ThemesApplyResult, ThemesListResult,
    UiLanguage, VimFeedResult, VimResetResult,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::{Value, json};

fn make_clock() -> Arc<FixedClock> {
    // Monday, 2026-12-07 14:00:00 local time
    let dt = jiff::civil::date(2026, 12, 7).at(14, 0, 0, 0);
    let utc_ms = 1_796_652_000_000_i64;
    Arc::new(FixedClock::new(dt, utc_ms))
}

fn make_shell() -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Notatka.md",
        b"- Pierwszy punkt\n- Drugi punkt\n",
        None,
    );
    fs.write_file(
        "/vault/Motyw Sepia.md",
        concat!(
            "---\n",
            "tags: [theme]\n",
            "description: Warm sepia theme\n",
            "---\n",
            "```theme\n",
            "accent: #1f8a80\n",
            "radius: 9\n",
            "light:\n",
            "  bg: #f4ecd8\n",
            "  fg: #3b2f20\n",
            "dark:\n",
            "  bg: #14110c\n",
            "  accent: #2db3a6\n",
            "```\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Szkic.excalidraw.md",
        concat!(
            "---\n",
            "excalidraw-plugin: parsed\n",
            "tags: [excalidraw]\n",
            "---\n",
            "\n",
            "%%\n",
            "## Drawing\n",
            "```json\n",
            "{\n",
            "  \"type\": \"excalidraw\",\n",
            "  \"version\": 2,\n",
            "  \"source\": \"https://github.com/zsviczian/obsidian-excalidraw-plugin\",\n",
            "  \"elements\": [\n",
            "    {\n",
            "      \"id\": \"rect-ex-1\",\n",
            "      \"type\": \"rectangle\",\n",
            "      \"x\": 40,\n",
            "      \"y\": 50,\n",
            "      \"width\": 180,\n",
            "      \"height\": 96,\n",
            "      \"angle\": 0,\n",
            "      \"strokeColor\": \"#1e1e1e\",\n",
            "      \"backgroundColor\": \"transparent\",\n",
            "      \"fillStyle\": \"solid\",\n",
            "      \"strokeWidth\": 2,\n",
            "      \"strokeStyle\": \"solid\",\n",
            "      \"roughness\": 0,\n",
            "      \"opacity\": 100,\n",
            "      \"groupIds\": [],\n",
            "      \"frameId\": null,\n",
            "      \"roundness\": null,\n",
            "      \"seed\": 1,\n",
            "      \"version\": 1,\n",
            "      \"versionNonce\": 1,\n",
            "      \"isDeleted\": false,\n",
            "      \"boundElements\": null,\n",
            "      \"updated\": 1761600000000,\n",
            "      \"link\": null,\n",
            "      \"locked\": false\n",
            "    }\n",
            "  ],\n",
            "  \"appState\": { \"viewBackgroundColor\": \"#ffffff\" },\n",
            "  \"files\": {}\n",
            "}\n",
            "```\n",
            "%%\n",
        )
        .as_bytes(),
        None,
    );

    let config = ShellConfig {
        platform: PlatformKind::Web,
        language: UiLanguage::Pl,
        vault_path: Some("/vault".to_string()),
        ..ShellConfig::default()
    };
    let shell = AppShell::new(Arc::new(fs.clone()), make_clock(), config);
    (shell, fs)
}

fn rpc<T: serde::de::DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let val = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("RPC {method} failed: {e}"));
    serde_json::from_value(val)
        .unwrap_or_else(|e| panic!("Failed to deserialize {method} result: {e}"))
}

#[test]
fn app_shell_remains_send_with_vim_and_theme_state() {
    fn assert_send<T: Send>() {}
    assert_send::<AppShell>();
}

#[test]
fn dates_parse_understands_polish_english_and_german_phrases() {
    let (mut shell, _fs) = make_shell();

    // Polish: tomorrow at 9
    let pl: DatesParseResult = rpc(
        &mut shell,
        "dates.parse",
        json!({ "phrase": "jutro o 9", "locale": "pl" }),
    );
    assert!(pl.matched);
    assert_eq!(pl.iso_date.as_deref(), Some("2026-12-08"));
    assert_eq!(pl.time.as_deref(), Some("09:00"));
    assert_eq!(pl.markdown_token, "[[2026-12-08]]");
    assert_eq!(pl.reminder_token, "⏰ 2026-12-08 09:00");
    assert_eq!(pl.alarm_token, "⏰! 2026-12-08 09:00");
    assert!(!pl.label.is_empty());

    // English: next friday 6pm (2026-12-07 is Monday -> Friday is 2026-12-11 or 2026-12-18)
    let en: DatesParseResult = rpc(
        &mut shell,
        "dates.parse",
        json!({ "phrase": "next friday 6pm", "locale": "en" }),
    );
    assert!(en.matched);
    assert!(en.iso_date.is_some());
    assert_eq!(en.time.as_deref(), Some("18:00"));
    assert!(en.alarm_token.contains("18:00"));

    // German: morgen um 14:30
    let de: DatesParseResult = rpc(
        &mut shell,
        "dates.parse",
        json!({ "phrase": "morgen um 14:30", "locale": "de" }),
    );
    assert!(de.matched);
    assert_eq!(de.iso_date.as_deref(), Some("2026-12-08"));
    assert_eq!(de.time.as_deref(), Some("14:30"));

    // Unmatched gibberish
    let none: DatesParseResult = rpc(
        &mut shell,
        "dates.parse",
        json!({ "phrase": "hello world no date here" }),
    );
    assert!(!none.matched);
    assert!(none.iso_date.is_none());
}

#[test]
fn vim_feed_and_reset_execute_real_modal_motions_and_edits() {
    let (mut shell, _fs) = make_shell();

    // Move by word with `w` over Polish text
    let moved: VimFeedResult = rpc(
        &mut shell,
        "vim.feed",
        json!({
            "text": "Zażółć gęślą jaźń",
            "line": 0,
            "column": 0,
            "key": "w"
        }),
    );
    assert!(moved.handled);
    assert_eq!(moved.mode, "normal");
    assert_eq!(moved.line, 0);
    assert_eq!(moved.column, 7); // after "Zażółć "

    // Enter Insert mode with `i`, then leave back to Normal with `Escape`
    let ins: VimFeedResult = rpc(
        &mut shell,
        "vim.feed",
        json!({
            "text": moved.text,
            "line": moved.line,
            "column": moved.column,
            "key": "i"
        }),
    );
    assert!(ins.handled);
    assert_eq!(ins.mode, "insert");

    let esc: VimFeedResult = rpc(
        &mut shell,
        "vim.feed",
        json!({
            "text": ins.text,
            "line": ins.line,
            "column": ins.column,
            "key": "Escape"
        }),
    );
    assert!(esc.handled);
    assert_eq!(esc.mode, "normal");

    // Delete first line with `d` then `d` (`dd`)
    let d1: VimFeedResult = rpc(
        &mut shell,
        "vim.feed",
        json!({
            "text": "first line\nsecond line",
            "line": 0,
            "column": 0,
            "key": "d"
        }),
    );
    assert!(d1.handled);
    assert_eq!(d1.command_buffer, "d");

    let d2: VimFeedResult = rpc(
        &mut shell,
        "vim.feed",
        json!({
            "text": d1.text,
            "line": d1.line,
            "column": d1.column,
            "key": "d"
        }),
    );
    assert!(d2.handled);
    assert_eq!(d2.text, "second line");
    assert_eq!(d2.mode, "normal");

    // Reset back to Normal mode explicitly
    let reset: VimResetResult = rpc(&mut shell, "vim.reset", json!({}));
    assert_eq!(reset.mode, "normal");
}

#[test]
fn comments_full_crud_threads_replies_resolve_and_delete() {
    let (mut shell, fs) = make_shell();

    let empty: CommentListResult = rpc(
        &mut shell,
        "comments.list",
        json!({ "pageId": "Notatka.md" }),
    );
    assert_eq!(empty.open_count, 0);
    assert!(empty.threads.is_empty());

    // Add root comment with author and quote
    let added: CommentListResult = rpc(
        &mut shell,
        "comments.add",
        json!({
            "pageId": "Notatka.md",
            "author": "Ania",
            "body": "Czy ten punkt zostaje?",
            "quote": "Pierwszy punkt"
        }),
    );
    assert_eq!(added.open_count, 1);
    assert_eq!(added.threads.len(), 1);
    let root_id = added.threads[0].root.id.clone();
    assert_eq!(added.threads[0].root.author, "Ania");
    assert_eq!(
        added.threads[0].root.quote.as_deref(),
        Some("Pierwszy punkt")
    );
    assert!(
        fs.file(&format!("/vault/.brulion/comments/{root_id}.md"))
            .is_some()
    );

    // Reply in thread
    let replied: CommentListResult = rpc(
        &mut shell,
        "comments.add",
        json!({
            "pageId": "Notatka.md",
            "author": "Jan",
            "parentId": root_id,
            "body": "Tak, doprecyzujmy go."
        }),
    );
    assert_eq!(replied.threads.len(), 1);
    assert_eq!(replied.threads[0].replies.len(), 1);
    assert_eq!(replied.threads[0].replies[0].author, "Jan");

    // Resolve thread (and ensure quote survives rewrite)
    let resolved: CommentListResult = rpc(
        &mut shell,
        "comments.resolve",
        json!({
            "pageId": "Notatka.md",
            "commentId": root_id,
            "resolved": true
        }),
    );
    assert_eq!(resolved.open_count, 0);
    assert!(resolved.threads[0].resolved);
    assert_eq!(
        resolved.threads[0].root.quote.as_deref(),
        Some("Pierwszy punkt")
    );

    // Delete root comment
    let after_del: CommentListResult = rpc(
        &mut shell,
        "comments.delete",
        json!({
            "pageId": "Notatka.md",
            "commentId": root_id
        }),
    );
    assert!(after_del.threads.iter().all(|t| t.root.id != root_id));
}

/// The one file under `.brulion/comments/` and its text.
fn only_comment_file(fs: &MemFs) -> (String, String) {
    let files: Vec<String> = fs
        .files_below("/vault/.brulion/comments")
        .into_iter()
        .filter(|path| path.ends_with(".md"))
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let path = format!("/vault/.brulion/comments/{}", files[0]);
    let text = String::from_utf8(fs.file(&path).expect("the comment's file")).expect("UTF-8");
    (path, text)
}

#[test]
fn comments_on_a_block_round_trip_polish_text_and_escaped_quotes() {
    let (mut shell, fs) = make_shell();
    let quote = r#"Powiedział "tak" i c:\dom\żółw\"#;
    let body = "Czy ten punkt zostaje?\nZażółć gęślą jaźń — ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ";

    let added: CommentListResult = rpc(
        &mut shell,
        "comments.add",
        json!({
            "pageId": "Notatka.md",
            "author": "Żaneta Gęślą",
            "body": body,
            "quote": quote,
            // As a note writes it: the caret is not part of the id.
            "blockId": "^k3f9ab"
        }),
    );
    assert_eq!(added.open_count, 1);
    let root = &added.threads[0].root;
    assert_eq!(root.block_id.as_deref(), Some("k3f9ab"));
    assert_eq!(root.quote.as_deref(), Some(quote));
    assert_eq!(root.body, body);
    assert_eq!(root.author, "Żaneta Gęślą");
    let root_id = root.id.clone();

    // The file names the block and the quote as docs/SYNTAX.md "Comments" has them.
    let (_, text) = only_comment_file(&fs);
    assert_eq!(
        text,
        concat!(
            "---\n",
            "note: Notatka.md\n",
            "block: k3f9ab\n",
            "author: Żaneta Gęślą\n",
            "created: 2026-12-07T14:00:00\n",
            "quote: \"Powiedział \\\"tak\\\" i c:\\\\dom\\\\żółw\\\\\"\n",
            "---\n",
            "Czy ten punkt zostaje?\n",
            "Zażółć gęślą jaźń — ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ\n",
        )
    );

    // Listed again (read from the file), the same comment.
    let listed: CommentListResult = rpc(
        &mut shell,
        "comments.list",
        json!({ "pageId": "Notatka.md" }),
    );
    assert_eq!(listed, added);

    // An answer about the same block, and a comment on the page itself.
    let replied: CommentListResult = rpc(
        &mut shell,
        "comments.add",
        json!({
            "pageId": "Notatka.md",
            "author": "Zenon",
            "parentId": root_id,
            "body": "Zostaje — „na razie”.",
            "blockId": "k3f9ab"
        }),
    );
    assert_eq!(
        replied.threads[0].replies[0].block_id.as_deref(),
        Some("k3f9ab")
    );
    let with_page: CommentListResult = rpc(
        &mut shell,
        "comments.add",
        json!({ "pageId": "Notatka.md", "body": "O całej stronie.", "blockId": "  " }),
    );
    assert_eq!(with_page.threads.len(), 2);
    let page_thread = with_page
        .threads
        .iter()
        .find(|t| t.root.body == "O całej stronie.")
        .expect("the page's comment");
    assert_eq!(page_thread.root.block_id, None);
    // Not `"blockId": null` on the wire: the key is left out.
    let raw = shell
        .handle_rpc("comments.list", json!({ "pageId": "Notatka.md" }))
        .expect("comments.list");
    let roots: Vec<&Value> = raw["threads"]
        .as_array()
        .expect("threads")
        .iter()
        .map(|t| &t["root"])
        .collect();
    assert_eq!(
        roots
            .iter()
            .filter(|root| root.get("blockId").is_some())
            .count(),
        1,
        "{raw}"
    );
    assert!(
        roots
            .iter()
            .all(|root| root.get("blockId") != Some(&Value::Null))
    );

    // Resolved (the file written again), the block and the quote are still the comment's.
    let resolved: CommentListResult = rpc(
        &mut shell,
        "comments.resolve",
        json!({ "pageId": "Notatka.md", "commentId": root_id, "resolved": true }),
    );
    let root = &resolved
        .threads
        .iter()
        .find(|t| t.root.id == root_id)
        .expect("the block's thread")
        .root;
    assert!(root.resolved);
    assert_eq!(root.block_id.as_deref(), Some("k3f9ab"));
    assert_eq!(root.quote.as_deref(), Some(quote));
}

#[test]
fn comments_add_writes_the_comment_file_once() {
    let (mut shell, fs) = make_shell();
    // Counts every write that lands on a Markdown file (none is refused).
    fs.refuse_replaces(Some(".md"), 0, false, "", None);
    let added: CommentListResult = rpc(
        &mut shell,
        "comments.add",
        json!({
            "pageId": "Notatka.md",
            "author": "Ania",
            "body": "Czy ten punkt zostaje?",
            "quote": "Pierwszy \"punkt\" \\ drugi",
            "blockId": "k3f9ab"
        }),
    );
    assert_eq!(
        fs.replace_calls(),
        1,
        "the comment's file is written once, with its block and its quote"
    );
    let root = &added.threads[0].root;
    assert_eq!(root.block_id.as_deref(), Some("k3f9ab"));
    assert_eq!(root.quote.as_deref(), Some("Pierwszy \"punkt\" \\ drugi"));
    // The note itself is not touched by a comment.
    assert_eq!(
        fs.file("/vault/Notatka.md").as_deref(),
        Some(b"- Pierwszy punkt\n- Drugi punkt\n".as_slice())
    );
}

#[test]
fn comments_add_refuses_a_block_id_that_is_none() {
    let (mut shell, fs) = make_shell();
    for bad in [
        "k3f9ab\nresolved: true",
        "dwa słowa",
        "zażółć",
        "a b",
        "k3:f9",
        "^",
        "^^k3f9ab",
    ] {
        let refused = shell.handle_rpc(
            "comments.add",
            json!({ "pageId": "Notatka.md", "body": "Uwaga", "blockId": bad }),
        );
        assert!(refused.is_err(), "{bad:?} was taken for a block id");
    }
    assert!(
        fs.files_below("/vault/.brulion/comments").is_empty(),
        "a refused comment wrote a file"
    );
}

#[test]
fn themes_list_and_apply_parse_themepage_and_emit_theme_changed() {
    let (mut shell, _fs) = make_shell();

    let listed: ThemesListResult = rpc(&mut shell, "themes.list", json!({}));
    assert!(listed.active_theme_path.is_none());
    assert_eq!(listed.pages.len(), 1);
    let sepia = &listed.pages[0];
    assert_eq!(sepia.path, "Motyw Sepia.md");
    assert!(sepia.token_count >= 5);
    assert!(sepia.issues.is_empty());
    assert_eq!(
        sepia.css_variables.get("--brulion-bg").map(String::as_str),
        Some("#14110c")
    );
    assert_eq!(
        sepia
            .css_variables
            .get("--brulion-accent")
            .map(String::as_str),
        Some("#2db3a6")
    );

    // Apply Sepia theme
    let applied: ThemesApplyResult = rpc(
        &mut shell,
        "themes.apply",
        json!({ "themePath": "Motyw Sepia.md" }),
    );
    assert_eq!(applied.active_theme_path.as_deref(), Some("Motyw Sepia.md"));
    assert!(applied.applied_tokens >= 5);
    assert_eq!(
        applied
            .css_variables
            .get("--brulion-bg")
            .map(String::as_str),
        Some("#14110c")
    );
    let events = shell.drain_events();
    assert!(events.iter().any(|ev| matches!(
        ev,
        ShellEvent::ThemeChanged { css_vars, .. }
            if css_vars.get("--brulion-bg").map(String::as_str) == Some("#14110c")
    )));

    // Clear active theme back to Nocny 2 defaults
    let cleared: ThemesApplyResult = rpc(&mut shell, "themes.apply", json!({}));
    assert!(cleared.active_theme_path.is_none());
    assert_eq!(cleared.applied_tokens, 0);
    assert_eq!(
        cleared
            .css_variables
            .get("--brulion-bg")
            .map(String::as_str),
        Some("#000000")
    );
}

#[test]
fn drawing_save_read_list_import_excalidraw_and_reject_path_traversal() {
    let (mut shell, fs) = make_shell();

    // Save a multi-element SVG drawing with dark backing and insert link into Notatka.md
    let saved: DrawingSaveResult = rpc(
        &mut shell,
        "drawing.save",
        json!({
            "name": "Architektura szkic",
            "width": 800.0,
            "height": 500.0,
            "darkBacking": true,
            "insertIntoPageId": "Notatka.md",
            "elements": [
                {
                    "id": "pen-1",
                    "kind": "freedraw",
                    "x": 10.0,
                    "y": 10.0,
                    "width": 60.0,
                    "height": 30.0,
                    "points": [
                        { "x": 10.0, "y": 10.0, "pressure": 0.5 },
                        { "x": 40.0, "y": 25.0, "pressure": 0.6 },
                        { "x": 70.0, "y": 40.0, "pressure": 0.5 }
                    ],
                    "strokeColor": "#ff7a66",
                    "strokeWidth": 3.0
                },
                {
                    "id": "rect-1",
                    "kind": "rect",
                    "x": 100.0,
                    "y": 80.0,
                    "width": 160.0,
                    "height": 90.0,
                    "points": [],
                    "strokeColor": "#4dabf7",
                    "fillColor": "#1e3a5f",
                    "strokeWidth": 2.0
                },
                {
                    "id": "txt-1",
                    "kind": "text",
                    "x": 120.0,
                    "y": 110.0,
                    "width": 120.0,
                    "height": 30.0,
                    "points": [],
                    "strokeColor": "#ffffff",
                    "strokeWidth": 3.0,
                    "text": "Brulion"
                }
            ]
        }),
    );
    assert_eq!(saved.path, "assets/Architektura-szkic.svg");
    assert_eq!(saved.element_count, 3);
    assert!(saved.size_bytes > 100);
    assert!(fs.file("/vault/assets/Architektura-szkic.svg").is_some());

    // Confirm link was inserted into Notatka.md
    let note: PageDetail = rpc(&mut shell, "page.read", json!({ "pageId": "Notatka.md" }));
    assert!(note.content.contains("![[assets/Architektura-szkic.svg]]"));

    // Read the saved SVG back and verify lossless round-trip
    let scene: DrawingSceneDto = rpc(&mut shell, "drawing.read", json!({ "path": saved.path }));
    assert!(scene.dark_backing);
    assert_eq!(scene.elements.len(), 3);
    assert_eq!(scene.elements[0].kind, DrawingElementKind::Freedraw);
    assert!(
        scene.elements[0]
            .svg_path
            .as_deref()
            .is_some_and(|d| d.starts_with('M'))
    );
    assert_eq!(scene.elements[1].kind, DrawingElementKind::Rect);
    assert_eq!(scene.elements[2].kind, DrawingElementKind::Text);
    assert_eq!(scene.elements[2].text.as_deref(), Some("Brulion"));

    // List drawings sees BOTH the saved SVG and the seeded Excalidraw file
    let list: DrawingListResult = rpc(&mut shell, "drawing.list", json!({}));
    assert!(
        list.drawings
            .iter()
            .any(|d| d.path == saved.path && !d.is_excalidraw)
    );
    assert!(
        list.drawings
            .iter()
            .any(|d| d.path == "Szkic.excalidraw.md" && d.is_excalidraw)
    );

    // Import the Obsidian *.excalidraw.md file into native SVG under assets/
    let imported: DrawingImportExcalidrawResult = rpc(
        &mut shell,
        "drawing.importExcalidraw",
        json!({ "sourcePath": "Szkic.excalidraw.md", "targetName": "Zaimportowany" }),
    );
    assert_eq!(imported.path, "assets/Zaimportowany.svg");
    assert_eq!(imported.element_count, 1);

    let imported_scene: DrawingSceneDto =
        rpc(&mut shell, "drawing.read", json!({ "path": imported.path }));
    assert_eq!(imported_scene.elements.len(), 1);
    assert_eq!(imported_scene.elements[0].kind, DrawingElementKind::Rect);

    // Security: path traversal and outside-assets writes MUST be rejected
    assert!(
        shell
            .handle_rpc(
                "drawing.save",
                json!({
                    "path": "assets/../../escape.svg",
                    "width": 400.0,
                    "height": 300.0,
                    "darkBacking": false,
                    "elements": []
                })
            )
            .is_err()
    );
    assert!(
        shell
            .handle_rpc(
                "drawing.save",
                json!({
                    "path": "/etc/passwd.svg",
                    "width": 400.0,
                    "height": 300.0,
                    "darkBacking": false,
                    "elements": []
                })
            )
            .is_err()
    );
    assert!(
        shell
            .handle_rpc("drawing.read", json!({ "path": "../outside.svg" }))
            .is_err()
    );
}

/// What the line-wise Vim keys do to the lines the outliner feeds the engine (one per block): the
/// outliner turns each change of the lines into block commands (`BlockOutliner`'s Vim handler,
/// `vimLineDiff.ts`), so the shape of these answers is a contract.
#[test]
fn vim_feed_line_keys_change_the_lines_as_the_outliner_expects() {
    fn press(shell: &mut AppShell, from: &VimFeedResult, key: &str) -> VimFeedResult {
        rpc(
            shell,
            "vim.feed",
            json!({
                "text": from.text,
                "line": from.line,
                "column": from.column,
                "mode": from.mode,
                "key": key,
            }),
        )
    }
    fn keys(
        shell: &mut AppShell,
        text: &str,
        line: usize,
        column: usize,
        seq: &[&str],
    ) -> VimFeedResult {
        let _: VimResetResult = rpc(shell, "vim.reset", json!({}));
        let mut at: VimFeedResult = rpc(
            shell,
            "vim.feed",
            json!({ "text": text, "line": line, "column": column, "key": "Escape" }),
        );
        for key in seq {
            at = press(shell, &at, key);
        }
        at
    }
    let (mut shell, _fs) = make_shell();
    let abc = "Wiersz A\nWiersz B\nWiersz C";

    // `o` opens an empty line below and goes to Insert; `O` opens one above.
    let o = keys(&mut shell, abc, 1, 0, &["o"]);
    assert_eq!(
        (o.text.as_str(), o.line, o.mode.as_str()),
        ("Wiersz A\nWiersz B\n\nWiersz C", 2, "insert")
    );
    let big_o = keys(&mut shell, abc, 0, 0, &["O"]);
    assert_eq!(
        (big_o.text.as_str(), big_o.line, big_o.mode.as_str()),
        ("\nWiersz A\nWiersz B\nWiersz C", 0, "insert")
    );

    // `yy` then `p` puts a copy of the line below the cursor; the cursor goes to the copy.
    let p = keys(&mut shell, abc, 0, 0, &["y", "y", "p"]);
    assert_eq!(
        (p.text.as_str(), p.line),
        ("Wiersz A\nWiersz A\nWiersz B\nWiersz C", 1)
    );

    // `dd` takes the line out and the cursor stays on the line that took its place; on the last
    // line it moves up. `2dd` takes two.
    let dd = keys(&mut shell, abc, 0, 0, &["d", "d"]);
    assert_eq!((dd.text.as_str(), dd.line), ("Wiersz B\nWiersz C", 0));
    let last = keys(&mut shell, abc, 2, 0, &["d", "d"]);
    assert_eq!((last.text.as_str(), last.line), ("Wiersz A\nWiersz B", 1));
    let two = keys(&mut shell, abc, 1, 0, &["2", "d", "d"]);
    assert_eq!((two.text.as_str(), two.line), ("Wiersz A", 0));
    let only = keys(&mut shell, "Jedyny", 0, 0, &["d", "d"]);
    assert_eq!(only.text, "");

    // `cc` and `S` empty the line and keep it.
    let cc = keys(&mut shell, abc, 1, 0, &["c", "c"]);
    assert_eq!(
        (cc.text.as_str(), cc.mode.as_str()),
        ("Wiersz A\n\nWiersz C", "insert")
    );

    // `J` joins the next line into this one.
    let j = keys(&mut shell, abc, 0, 0, &["J"]);
    assert_eq!(j.text, "Wiersz A Wiersz B\nWiersz C");

    // `3o` opens one line (Vim repeats the typed text when Insert ends).
    let three = keys(&mut shell, abc, 0, 0, &["3", "o"]);
    assert_eq!(
        (three.text.as_str(), three.line, three.mode.as_str()),
        ("Wiersz A\n\nWiersz B\nWiersz C", 1, "insert")
    );
}
