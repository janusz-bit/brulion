//! `tst_editor_controller.cpp`'s editing core: loading and roles, typing and undo, the structure
//! commands, zoom and folding, code blocks typed in, tracked blocks, undo's cost. Test functions
//! keep the C++ names (snake_case); every `_data()` row is a case.
//!
//! The C++'s UTF-16 caret positions are converted to bytes (`u8at`) where the text before them is
//! not ASCII. `QAbstractItemModelTester` and the `ViewMirror` are the fixture's mirror (see
//! `common`): every model event checked, every row a view shows compared with the model.

mod common;

use std::rc::Rc;

use brulion_app_editor::blocktext::completion_trigger_at;
use brulion_app_editor::controller::completion::CompletionItem;
use brulion_app_editor::controller::{ControllerEvent, PageController};
use brulion_app_editor::fake_host::{FakeEditorHost, SAMPLE_NOTE};
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::model::ModelEvent;
use brulion_markdown::{BlockDocument, BlockKind};
use common::*;

fn text_resets(events: &[ControllerEvent]) -> Vec<(isize, String, isize)> {
    events
        .iter()
        .filter_map(|e| match e {
            ControllerEvent::EditTextReset { row, text, cursor } => {
                Some((*row, text.clone(), *cursor))
            }
            _ => None,
        })
        .collect()
}

fn count_of(events: &[ControllerEvent], what: &ControllerEvent) -> usize {
    events.iter().filter(|e| *e == what).count()
}

fn assert_view_current(f: &Fixture) {
    let stale = f.stale();
    assert!(stale.is_empty(), "{}", stale.join("; "));
}

// --- loading and roles ------------------------------------------------------------------------------

#[test]
fn loads_and_round_trips() {
    for (name, content) in [
        ("sample", SAMPLE_NOTE),
        ("crlf", "- a\r\n\t- b\r\n\r\nAkapit\r\n"),
        ("no final newline", "- jeden\n- dwa"),
        ("empty", ""),
        ("bom", "\u{feff}# Tytuł\n\nTreść ąćęłńóśźż\n"),
        ("mixed", "1. a\n2. b\n   1) c\n+ d\n* e\n\n```\nkod\n```\n"),
    ] {
        let f = Fixture::new(content);
        assert!(f.page.loaded(), "{name}");
        assert_eq!(f.text(), content, "{name}");
        assert!(!f.page.dirty(), "{name}");
        assert_eq!(f.page.title(), "Strona", "{name}");
        assert_eq!(f.count(), f.model().document().count(), "{name}");
        // Reading every role of every row never panics and is stable.
        for r in 0..f.count() {
            let a = f.row(r);
            assert_eq!(f.row(r), a, "{name}");
        }
        assert_view_current(&f);
        assert_eq!(f.text(), content, "{name}");
    }
}

#[test]
fn sample_roles() {
    let mut f = Fixture::new(SAMPLE_NOTE);
    assert_eq!(
        f.host.save_attachment("łazienka-szkic.png", b"\x89PNG"),
        "assets/łazienka-szkic.png"
    );
    f.page.blocks_mut().invalidate_rendering();
    let mut views = std::collections::HashMap::<&str, usize>::new();
    for r in 0..f.count() {
        *views.entry(f.row(r).view).or_default() += 1;
    }
    for v in [
        "frontmatter",
        "text",
        "heading",
        "calc",
        "table",
        "callout",
        "query",
        "rule",
        "quote",
    ] {
        assert!(views.get(v).copied().unwrap_or(0) > 0, "{v}");
    }
    for r in 0..f.count() {
        let d = f.row(r);
        if d.view == "heading" {
            assert!(d.heading_level > 0);
        }
        // The typed accessors say what the row says.
        assert_eq!(f.model().view_at(r), d.view);
        assert_eq!(f.model().kind_at(r), d.kind);
        assert_eq!(f.model().task_status_at(r), d.task_status);
    }
    assert_eq!(f.model().kind_at(f.count()), "");
    assert_eq!(f.model().task_status_at(f.count() + 5), "");
    assert_eq!(f.model().view_at(f.count() + 1), "");
    // Tasks, depth and children.
    let kup = (0..f.count())
        .rev()
        .find(|&r| f.edit(r).starts_with("Kupić płytki"))
        .expect("the task");
    assert!(kup > 0);
    let d = f.row(kup);
    assert_eq!(d.task_status, "todo");
    assert_eq!(d.depth, 1);
    assert!(d.has_children);
    assert!(d.html.contains("tag:zakupy"));
    assert!(d.html.contains("📅"));
    assert!(!d.html.contains("[ ]")); // the delegate draws the checkbox
    // Calc results, table formulas, query and embeds.
    for r in 0..f.count() {
        let d = f.row(r);
        match d.view {
            "calc" => {
                assert_eq!(d.calc_results.len(), f.edit(r).matches('\n').count() + 1);
                assert_eq!(d.calc_results.last().unwrap().value, "3558,50 zł");
            }
            "table" => {
                let table = d.table_data.unwrap();
                assert_eq!(table.header.len(), 4);
                assert_eq!(table.rows.len(), 4);
                assert_eq!(table.rows[0][3].display, "578,5");
                assert_eq!(table.rows[3][3].display, "834,5");
                assert!(table.rows[3][3].formula);
            }
            "query" => assert_eq!(d.query.unwrap().filters.len(), 4),
            "frontmatter" => assert_eq!(d.properties.len(), 4),
            _ if d.only_embeds => {
                // Pictures, or embedded sections (their frames come from `transclusions`, not
                // ported: an embedded section is an embed without one here).
                assert!(
                    d.embeds.len() + d.transclusions.len() <= 1,
                    "{:?}",
                    d.embeds
                );
                if let Some(e) = d.embeds.first()
                    && let Some(brulion_markdown::Value::String(url)) = e.get("url")
                    && !url.is_empty()
                {
                    // (The C++ fake's files are local files; this one's assets are "asset:" URLs.)
                    assert!(url.starts_with("asset:assets/"), "{url}");
                }
                assert!(d.html.is_empty());
            }
            _ => {}
        }
    }
    // Inline calculation with frontmatter and calc-block variables.
    let row = (0..f.count())
        .find(|&r| f.edit(r).starts_with("Zostaje z budżetu"))
        .expect("the inline calculation");
    let html = f.row(row).html;
    assert!(html.contains("8441,5"), "{html}");
}

#[test]
fn reported_sample_code_blocks() {
    let sample = r#"paczka llama.cpp: `github:janusz-bit/nixos#llama-cpp-prism`

```
nix shell nixpkgs#python314Packages.huggingface-hub.out -c hf download prism-ml/Ternary-Bonsai-2-27B-gguf Ternary-Bonsai-2-27B-PQ2_0.gguf --local-dir . \
                                     --ctx-size 200000 \
                                     -ctk q8_0 -ctv q8_0
```
Udało się zmieścić model na GPU!!!!

Dokumentacja mówi:

```
llama serve -m Ternary-Bonsai-2-27B-PQ2_0.gguf \
    -ngl 99 -fa on -c 32768 \
    -p "Explain quantum computing in simple terms." -n 16384
```


ja będę robić tak:

```
GGML_CUDA_ENABLE_UNIFIED_MEMORY=1 llama serve -m Ternary-Bonsai-2-27B-PTQ1_0.gguf \
-ngl 99 -fa on -c 65536 \
-ctk q8_0 -ctv q4_0 \

```
"#;
    let f = Fixture::new(sample);
    assert_eq!(f.text(), sample);
    let views: Vec<&str> = (0..f.count()).map(|r| f.row(r).view).collect();
    assert_eq!(
        views,
        ["text", "code", "text", "text", "code", "text", "code"]
    );
    assert_eq!(
        f.edit(0),
        "paczka llama.cpp: `github:janusz-bit/nixos#llama-cpp-prism`"
    );
    assert!(f.edit(1).ends_with("-ctk q8_0 -ctv q8_0"));
    assert_eq!(f.edit(2), "Udało się zmieścić model na GPU!!!!");
    assert_eq!(f.edit(3), "Dokumentacja mówi:");
    assert!(
        f.edit(4)
            .contains(r#"-p "Explain quantum computing in simple terms.""#)
    );
    assert_eq!(f.edit(5), "ja będę robić tak:");
    assert!(f.edit(6).ends_with("\\\n")); // the blank line before the closing fence
}

#[test]
fn unresolved_links_and_palette() {
    let mut f = Fixture::new("- [[Inna]] i [[Nie istnieje]]\n");
    let html = f.row(0).html.to_lowercase();
    assert!(html.contains("#2c6aa3"), "{html}");
    assert!(html.contains("#7a5ea3"), "{html}");
    let mut palette = brulion_app_editor::host::ValueMap::new();
    palette.insert(
        "link".into(),
        brulion_markdown::Value::String("#112233".into()),
    );
    palette.insert(
        "unresolved".into(),
        brulion_markdown::Value::String("#445566".into()),
    );
    f.page.set_palette(palette);
    let themed = f.row(0).html.to_lowercase();
    assert!(themed.contains("#112233"), "{themed}");
    assert!(themed.contains("#445566"), "{themed}");
    assert_view_current(&f);
}

#[test]
fn only_list_items_are_tasks() {
    // SYNTAX §5: a paragraph starting with "TODO" or "[ ]" is text, a list item a task (its marker
    // is drawn by the delegate, so it is not part of the html).
    let f = Fixture::new(
        "TODO zadzwonić do Łucji\n\n[ ] to nie zadanie\n\n- TODO zadanie\n- [ ] kupić żółty ser\n",
    );
    assert_eq!(f.count(), 4);
    assert_eq!(f.row(0).task_status, "");
    assert!(
        f.row(0).html.starts_with("TODO zadzwonić"),
        "{}",
        f.row(0).html
    );
    assert_eq!(f.edit(0), "TODO zadzwonić do Łucji");
    assert_eq!(f.row(1).task_status, "");
    assert!(f.row(1).html.starts_with("[ ] to nie"), "{}", f.row(1).html);
    assert_eq!(f.row(2).task_status, "todo");
    assert!(!f.row(2).html.contains("TODO"));
    assert_eq!(f.edit(2), "zadanie");
    assert_eq!(f.row(3).task_status, "todo");
    assert!(!f.row(3).html.contains("[ ]"));
    // A heading item's further lines are text as well.
    let h = Fixture::new("- # Plan\n  TODO nie zadanie\n");
    assert!(h.row(0).html.contains("TODO nie"), "{}", h.row(0).html);
}

#[test]
fn journal_links_show_dates() {
    // [[2026-10-13]] reads as a date in the editor (the file keeps the ISO date).
    let content = "- Wczoraj: [[2026-10-14]], potem [[2026-10-13|wtorek]] i [[Inna]]\n";
    let mut f = Fixture::new(content);
    let nb = '\u{a0}';
    let html = f.row(0).html;
    assert!(html.contains(&format!("śr{nb}14{nb}paź")), "{html}");
    // A day of the journal is a day: link (its date menu); other pages stay page: links.
    assert!(
        html.contains("href=\"day:") && !html.contains("page:2026-10-14"),
        "{html}"
    );
    assert!(html.contains("page:Inna"));
    assert!(html.contains(">wtorek<"));
    assert!(!html.contains(">2026-10-14<"));
    assert_eq!(f.text(), content);
    f.page.set_locale("en");
    let html = f.row(0).html;
    assert!(html.contains(&format!("Wed,{nb}Oct{nb}14")), "{html}");
    assert_view_current(&f);
}

#[test]
fn midnight_refreshes_an_open_page() {
    // No fixed `now`: the host's clock. A page rendered yesterday follows the day ("jutro" becomes
    // "dziś", a task due yesterday turns red) when the day changes (the C++'s DayClock signal:
    // `refresh_today`).
    let today = jiff::civil::date(2026, 11, 20);
    let host = Rc::new(FakeEditorHost::new());
    host.set_now("2026-11-20 10:00");
    let due = today.to_string();
    let past = today.yesterday().unwrap().to_string();
    host.set_file(
        PAGE,
        &format!("- [ ] Zadzwonić 📅 {due}\n- [ ] Spóźnione 📅 {past}\n"),
    );
    let mut page = PageController::new();
    page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    page.set_path(PAGE);
    let html = |page: &PageController, row: usize| page.blocks().html_at(row);
    assert!(html(&page, 0).contains("dziś"), "{}", html(&page, 0));
    page.blocks_mut()
        .set_today(Some(today.yesterday().unwrap())); // as rendered before midnight
    assert!(html(&page, 0).contains("jutro"), "{}", html(&page, 0));
    let overdue = brulion_markdown::Palette::default()
        .overdue
        .foreground
        .to_lowercase();
    assert!(!html(&page, 1).to_lowercase().contains(&overdue));
    page.take_events();
    page.take_model_events();
    // Midnight: the DayClock tells the page (its own clock, the host's, says today).
    page.refresh_today();
    let events = page.take_events();
    assert_eq!(count_of(&events, &ControllerEvent::TodayChanged), 1);
    let changed = page
        .take_model_events()
        .iter()
        .filter(|e| matches!(e, ModelEvent::Changed { .. }))
        .count();
    assert!(changed >= 1);
    assert!(html(&page, 0).contains("dziś"), "{}", html(&page, 0));
    assert!(
        html(&page, 1).to_lowercase().contains(&overdue),
        "{}",
        html(&page, 1)
    );
    page.refresh_today();
    assert_eq!(
        count_of(&page.take_events(), &ControllerEvent::TodayChanged),
        0
    ); // the same day: nothing again
}

// --- typing and undo ------------------------------------------------------------------------------------

#[test]
fn typing_is_one_undo_step_per_block() {
    let content = "- pierwszy\n- drugi\n";
    let mut f = Fixture::new(content);
    f.page.start_editing(0, 9);
    f.page.set_edit_text(0, "pierwszy!", 9);
    f.page.set_edit_text(0, "pierwszy!!", 10);
    f.page.set_edit_text(0, "pierwszy!!!", 11);
    assert_eq!(f.text(), "- pierwszy!!!\n- drugi\n");
    f.page.start_editing(1, 5);
    f.page.set_edit_text(1, "drugi?", 6);
    assert_eq!(f.text(), "- pierwszy!!!\n- drugi?\n");
    assert!(f.page.can_undo());
    f.page.undo();
    assert_eq!(f.text(), "- pierwszy!!!\n- drugi\n");
    f.page.undo();
    assert_eq!(f.text(), content);
    assert!(!f.page.can_undo());
    assert_eq!(f.page.editing_row(), 0);
    f.page.redo();
    assert_eq!(f.text(), "- pierwszy!!!\n- drugi\n");
    f.page.redo();
    assert_eq!(f.text(), "- pierwszy!!!\n- drugi?\n");
    assert!(!f.page.can_redo());
    assert_view_current(&f);
}

#[test]
fn undo_keeps_rows_and_sends_edit_text_reset() {
    let mut f = Fixture::new("- a\n- b\n- c\n");
    f.clear_model_events();
    f.page.take_events();
    f.page.start_editing(1, 1);
    f.page.set_edit_text(1, "bę", 3);
    f.page.undo();
    // Rows of unchanged blocks survive undo.
    assert!(!f.model_events().contains(&ModelEvent::Reset));
    let resets = text_resets(&f.page.take_events());
    let last = resets.last().expect("an edit text reset");
    assert_eq!(last.0, 1);
    assert_eq!(last.1, "b");
    assert_view_current(&f);
}

/// `undoOfAnInsertionAtTheStart`: a block put at the very start of a page (row 0), then undone and
/// redone: the rows a view learns about from the model's events match the model (the file line
/// numbers of the rows below too), the caret goes back to the block (and place) it was in, and
/// only that row is the edited one.
#[test]
fn undo_of_an_insertion_at_the_start() {
    let document = "---\nbrulion: document\n---\n";
    // (name, content, command, edit row, its caret (UTF-16), the text after, the row edited after,
    // its caret (UTF-16))
    #[allow(clippy::type_complexity)]
    let rows: Vec<(&str, String, &str, isize, isize, String, isize, isize)> = vec![
        (
            "enter-list",
            "- Zażółć gęślą\n- jaźń\n".into(),
            "enter",
            0,
            0,
            "- \n- Zażółć gęślą\n- jaźń\n".into(),
            1,
            0,
        ),
        (
            "enter-children",
            "- Kupić ćwikłę\n\t- dziecko\n- dalej\n".into(),
            "enter",
            0,
            0,
            "- \n- Kupić ćwikłę\n\t- dziecko\n- dalej\n".into(),
            1,
            0,
        ),
        (
            "enter-task",
            "- [ ] Kupić ćwikłę\n- dalej\n".into(),
            "enter",
            0,
            0,
            "- [ ] \n- [ ] Kupić ćwikłę\n- dalej\n".into(),
            1,
            0,
        ),
        (
            "enter-task-done",
            "- [x] Kupić ćwikłę\n- dalej\n".into(),
            "enter",
            0,
            0,
            "- [ ] \n- [x] Kupić ćwikłę\n- dalej\n".into(),
            1,
            0,
        ),
        (
            "enter-task-children",
            "- [ ] Kupić ćwikłę\n\t- dziecko\n".into(),
            "enter",
            0,
            0,
            "- [ ] \n- [ ] Kupić ćwikłę\n\t- dziecko\n".into(),
            1,
            0,
        ),
        (
            "enter-task-logseq",
            "- DONE łódź\n".into(),
            "enter",
            0,
            0,
            "- TODO \n- DONE łódź\n".into(),
            1,
            0,
        ),
        (
            "enter-task-crlf",
            "- [x] źdźbło\r\n- b\r\n".into(),
            "enter",
            0,
            0,
            "- [ ] \r\n- [x] źdźbło\r\n- b\r\n".into(),
            1,
            0,
        ),
        (
            "enter-paragraph",
            "Pierwszy akapit źdźbła\n\nDrugi\n".into(),
            "enter",
            0,
            0,
            "\n\nPierwszy akapit źdźbła\n\nDrugi\n".into(),
            1,
            0,
        ),
        (
            "enter-title",
            "# Strona\n- treść\n".into(),
            "enter",
            0,
            0,
            "\n\n# Strona\n- treść\n".into(),
            1,
            0,
        ),
        (
            "enter-ordered",
            "1. jeden\n2. dwa\n3. trzy\n".into(),
            "enter",
            0,
            0,
            "1. \n2. jeden\n3. dwa\n4. trzy\n".into(),
            1,
            0,
        ),
        (
            "enter-empty-first",
            "- \n- \n- b\n".into(),
            "enter",
            0,
            0,
            "- \n- \n- \n- b\n".into(),
            1,
            0,
        ),
        (
            "enter-after-properties",
            "---\ntags: [dom]\n---\n- Zażółć gęślą\n".into(),
            "enter",
            1,
            0,
            "---\ntags: [dom]\n---\n- \n- Zażółć gęślą\n".into(),
            2,
            0,
        ),
        (
            "enter-crlf",
            "- ąę\r\n- b\r\n".into(),
            "enter",
            0,
            0,
            "- \r\n- ąę\r\n- b\r\n".into(),
            1,
            0,
        ),
        (
            "insert-nothing-edited",
            "- a\n- b\n".into(),
            "insert",
            -1,
            -1,
            "- \n- a\n- b\n".into(),
            0,
            0,
        ),
        (
            "insert-editing-below",
            "- a\n- bęben\n".into(),
            "insert",
            1,
            3,
            "- \n- a\n- bęben\n".into(),
            0,
            0,
        ),
        (
            "insert-same-as-first",
            "- \n- b\n".into(),
            "insert",
            0,
            0,
            "- \n- \n- b\n".into(),
            0,
            0,
        ),
        // In document mode a frontmatter with nothing but the mode is hidden: row 0 is invisible.
        (
            "document-enter",
            format!("{document}Pierwszy akapit źdźbła\n\nDrugi\n"),
            "enter",
            1,
            0,
            format!("{document}\n\nPierwszy akapit źdźbła\n\nDrugi\n"),
            2,
            0,
        ),
        (
            "document-enter-task",
            format!("{document}- [x] zadanie żółwia\n"),
            "enter",
            1,
            0,
            format!("{document}- [ ] \n- [x] zadanie żółwia\n"),
            2,
            0,
        ),
        (
            "document-insert",
            format!("{document}Pierwszy akapit źdźbła\n"),
            "insert",
            -1,
            -1,
            format!("{document}\n\nPierwszy akapit źdźbła\n"),
            1,
            0,
        ),
        (
            "document-up",
            format!("{document}Pierwszy\n\nDrugi łęg\n"),
            "up",
            2,
            3,
            format!("{document}Drugi łęg\n\nPierwszy\n"),
            1,
            3,
        ),
        // Several blocks pasted at the start of the first one: the first joins the text before the
        // caret (none), the text after the caret goes to the end of the last one.
        (
            "paste-list",
            "- Zażółć gęślą\n- jaźń\n".into(),
            "paste",
            0,
            0,
            "- wklejone ą\n- drugie ęZażółć gęślą\n- jaźń\n".into(),
            1,
            8,
        ),
        (
            "paste-crlf",
            "- ąę\r\n- b\r\n".into(),
            "paste",
            0,
            0,
            "- wklejone ą\r\n- drugie ęąę\r\n- b\r\n".into(),
            1,
            8,
        ),
        (
            "up-list",
            "- pierwszy\n- Zażółć gęślą\n- trzeci\n".into(),
            "up",
            1,
            4,
            "- Zażółć gęślą\n- pierwszy\n- trzeci\n".into(),
            0,
            4,
        ),
        (
            "up-children",
            "- pierwszy\n- Zażółć\n\t- dziecko ść\n- trzeci\n".into(),
            "up",
            1,
            2,
            "- Zażółć\n\t- dziecko ść\n- pierwszy\n- trzeci\n".into(),
            0,
            2,
        ),
        (
            "up-after-properties",
            "---\ntags: [dom]\n---\n- pierwszy\n- Zażółć\n".into(),
            "up",
            2,
            1,
            "---\ntags: [dom]\n---\n- Zażółć\n- pierwszy\n".into(),
            1,
            1,
        ),
    ];
    for (name, content, command, edit_row, edit_cursor16, inserted, row_after, cursor_after16) in
        rows
    {
        let mut f = Fixture::new(&content);
        let edit_cursor = if edit_row >= 0 {
            u8at(&f.edit(edit_row as usize), edit_cursor16)
        } else {
            edit_cursor16
        };
        if edit_row >= 0 {
            f.page.start_editing(edit_row, edit_cursor);
        }
        assert_view_current(&f);
        f.page.take_events();
        let blocks = |f: &Fixture| -> Vec<String> {
            (0..f.count())
                .map(|r| format!("{}:{}", f.row(r).kind, f.edit(r)))
                .collect()
        };
        let blocks_before = blocks(&f);
        let edited_rows = |f: &Fixture| -> Vec<isize> {
            (0..f.count())
                .filter(|&r| f.row(r).is_editing)
                .map(|r| r as isize)
                .collect()
        };
        // A moved block keeps its text editor (the row moves): its text is not sent again.
        let check = |f: &mut Fixture, text: &str, row: isize, cursor: isize, text_reset: bool| {
            assert_eq!(f.text(), text, "{name}");
            assert_view_current(f);
            assert_eq!(f.page.editing_row(), row, "{name}");
            assert_eq!(
                edited_rows(f),
                if row >= 0 { vec![row] } else { vec![] },
                "{name}"
            );
            let resets = text_resets(&f.page.take_events());
            if row < 0 {
                return;
            }
            if cursor >= 0 {
                assert_eq!(f.page.cursor_position(), cursor, "{name}");
            }
            if !text_reset {
                return;
            }
            // The edited row's text editor gets that row's text.
            let last = resets
                .last()
                .unwrap_or_else(|| panic!("{name}: no edit text reset"));
            assert_eq!(last.0, row, "{name}");
            assert_eq!(last.1, f.edit(row as usize), "{name}");
            assert_eq!(last.2, f.page.cursor_position(), "{name}");
        };
        let uid_before = if edit_row >= 0 {
            f.uid(edit_row as usize)
        } else {
            0
        };
        let keeps_block =
            command == "enter" && edit_row >= 0 && !f.edit(edit_row as usize).is_empty();
        match command {
            "enter" => {
                f.page.split(edit_row, edit_cursor);
            }
            "paste" => {
                f.page.paste_text(
                    edit_row,
                    edit_cursor,
                    edit_cursor,
                    "- wklejone ą\n- drugie ę\n",
                );
            }
            "up" => assert!(f.page.move_up(edit_row), "{name}"),
            _ => {
                f.page.insert_block_after(-1, "");
            }
        }
        let cursor_after = if row_after >= 0 {
            u8at(&f.edit(row_after as usize), cursor_after16)
        } else {
            -1
        };
        check(&mut f, &inserted, row_after, cursor_after, command != "up");
        // Enter at the start of a text keeps the caret in the same block: its text did not move.
        if keeps_block {
            assert_eq!(f.uid(row_after as usize), uid_before, "{name}");
        }
        let after_cursor = f.page.cursor_position();
        let blocks_after = blocks(&f);
        for _round in 0..2 {
            f.page.take_events();
            f.page.undo();
            check(&mut f, &content, edit_row, edit_cursor, true);
            assert_eq!(blocks(&f), blocks_before, "{name}");
            assert!(!f.page.can_undo(), "{name}");
            f.page.take_events();
            f.page.redo();
            check(&mut f, &inserted, row_after, after_cursor, true);
            assert_eq!(blocks(&f), blocks_after, "{name}");
        }
        f.page.undo();
        // Typing goes into the block the caret is back in.
        if edit_row >= 0 {
            let typed = f.edit(edit_row as usize) + "ż";
            f.page.set_edit_text(edit_row, &typed, typed.len() as isize);
            assert_eq!(f.edit(edit_row as usize), typed, "{name}");
            assert_view_current(&f);
        }
        verify_reload(&mut f);
    }
}

/// `undoKeepsEmptyParagraphs`: empty paragraphs are blank lines in the text: every undo and redo step
/// brings back the ones of its version, so rows and the caret stay right. Steps: "enter row cursor",
/// "set row text" (typing), "insert row"; "+" merges the step with the previous one.
#[test]
fn undo_keeps_empty_paragraphs() {
    let document = "---\nbrulion: document\n---\n";
    let rows: Vec<(&str, String, Vec<&str>)> = vec![
        (
            "typing-elsewhere",
            "Pierwszy akapit źdźbła\n\nDrugi\n".into(),
            vec!["enter 0 0", "set 2 Drugi ż"],
        ),
        (
            "typed-away",
            "Ala\n\nŁąka\n\nOla\n".into(),
            vec!["set 1 Łą", "+set 1", "insert 1"],
        ),
        (
            "two-in-a-row",
            "Ala\n\nOla\n".into(),
            vec!["enter 1 0", "enter 2 0"],
        ),
        (
            "heading-then-list",
            "# Strona\n- treść\n".into(),
            vec!["enter 0 0", "enter 2 5", "set 3 ąę"],
        ),
        (
            "end-no-final-newline",
            "Ala ma kota".into(),
            vec!["enter 0 11", "set 0 Ala ma psa"],
        ),
        (
            "crlf",
            "Żółw\r\n\r\nDrugi\r\n".into(),
            vec!["enter 0 0", "set 2 Drugi ą"],
        ),
        (
            "document",
            format!("{document}Pierwszy akapit\n\nDrugi łęg\n"),
            vec!["enter 1 0", "set 3 Drugi łęgi", "enter 1 0"],
        ),
        // A line break typed into the empty paragraph (Shift+Enter): one block of two lines.
        (
            "soft-break",
            "Pierwszy akapit źdźbła\n\nDrugi\n".into(),
            vec!["enter 0 0", "set 0 \n", "set 2 Drugi ż"],
        ),
        (
            "soft-breaks-crlf",
            "Żółw\r\n\r\nDrugi\r\n".into(),
            vec!["enter 0 0", "set 0 \n\n", "set 2 Drugi ą"],
        ),
        (
            "document-soft-break",
            format!("{document}Pierwszy akapit\n\nDrugi łęg\n"),
            vec!["enter 1 0", "set 1 \n", "set 3 Drugi łęgi"],
        ),
    ];
    #[derive(Clone, Debug, PartialEq)]
    struct State {
        text: String,
        blocks: Vec<String>,
        editing: isize,
    }
    for (name, content, steps) in rows {
        let mut f = Fixture::new(&content);
        let state = |f: &Fixture| State {
            text: f.text(),
            blocks: (0..f.count())
                .map(|r| format!("{}:{}", f.row(r).kind, f.edit(r)))
                .collect(),
            editing: f.page.editing_row(),
        };
        let check = |f: &Fixture, want: &State, what: &str, step: usize| {
            let now = state(f);
            assert_eq!(now.text, want.text, "{name}: {what} of step {step}");
            assert_eq!(now.blocks, want.blocks, "{name}: {what} of step {step}");
            assert_eq!(now.editing, want.editing, "{name}: {what} of step {step}");
            assert_view_current(f);
        };
        let mut history: Vec<(State, State)> = Vec::new();
        for step in &steps {
            let merge = step.starts_with('+');
            let rest = if merge { &step[1..] } else { step };
            let (word, rest) = rest.split_once(' ').unwrap();
            let (row_text, args) = rest.split_once(' ').unwrap_or((rest, ""));
            let row: isize = row_text.parse().unwrap();
            if word == "enter" {
                let at = u8at(&f.edit(row as usize), args.parse().unwrap());
                f.page.start_editing(row, at);
            } else if word == "set" && !merge {
                f.page
                    .start_editing(row, f.edit(row as usize).len() as isize);
            }
            let before = state(&f);
            match word {
                "enter" => {
                    let at = u8at(&f.edit(row as usize), args.parse().unwrap());
                    f.page.split(row, at);
                }
                "set" => f.page.set_edit_text(row, args, args.len() as isize),
                _ => {
                    f.page.insert_block_after(row, "");
                }
            }
            if merge {
                history.last_mut().unwrap().1 = state(&f);
            } else {
                history.push((before, state(&f)));
            }
        }
        assert!(
            history
                .iter()
                .any(|h| h.1.blocks.contains(&"paragraph:".to_owned())),
            "{name}"
        );
        for _round in 0..2 {
            for k in (0..history.len()).rev() {
                f.page.undo();
                check(&f, &history[k].0, "undo", k);
            }
            assert!(!f.page.can_undo(), "{name}");
            for (k, h) in history.iter().enumerate() {
                f.page.redo();
                check(&f, &h.1, "redo", k);
            }
            assert!(!f.page.can_redo(), "{name}");
        }
        // Typing after a redo goes into the block the caret is in.
        if f.page.editing_row() >= 0 {
            let r = f.page.editing_row();
            let typed = f.edit(r as usize) + "ź";
            f.page.set_edit_text(r, &typed, typed.len() as isize);
            assert_eq!(f.edit(r as usize), typed, "{name}");
            assert_view_current(&f);
            f.page.undo();
        }
        while f.page.can_undo() {
            f.page.undo();
        }
        assert_eq!(f.text(), content, "{name}");
        verify_reload(&mut f);
    }
}

#[test]
fn undo_keeps_changed_rows_in_place() {
    // Undo and redo change the row of a block they change in place — the same block, its delegate
    // and fold stay: dataChanged for it, no removal and insertion.
    let content = "- a\n- [ ] rodzic żółw\n\t- dziecko\n- c\n";
    let mut f = Fixture::new(content);
    let first = f.uid(0);
    f.page.start_editing(0, 1);
    f.page.set_edit_text(0, "aąę", 5);
    f.clear_model_events();
    let only_row = |f: &Fixture, row: usize| {
        let events = f.model_events();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ModelEvent::Changed { .. }))
        );
        for e in events {
            match e {
                ModelEvent::Changed { first, last, .. } => assert_eq!((first, last), (row, row)),
                ModelEvent::Inserted { .. }
                | ModelEvent::Removed { .. }
                | ModelEvent::Moved { .. }
                | ModelEvent::Reset => {
                    panic!("{e:?}")
                }
                _ => {}
            }
        }
    };
    f.page.undo();
    assert_eq!(f.text(), content);
    assert_eq!(f.uid(0), first);
    only_row(&f, 0);
    f.page.redo();
    assert_eq!(f.text(), "- aąę\n- [ ] rodzic żółw\n\t- dziecko\n- c\n");
    assert_eq!(f.uid(0), first);
    only_row(&f, 0);
    f.page.undo();

    // A folded task completed and the completion undone and redone: it stays folded.
    f.page.stop_editing();
    f.page.set_folded(1, true);
    let folds = f.page.fold_state();
    assert_eq!(folds, vec![1]);
    let parent = f.uid(1);
    f.page.toggle_task(1);
    assert!(f.text().starts_with("- a\n- [x] rodzic żółw ✅"));
    f.page.take_events();
    f.clear_model_events();
    for _round in 0..2 {
        f.page.undo();
        assert_eq!(f.text(), content);
        assert_eq!(f.page.fold_state(), folds);
        assert!(f.row(1).collapsed);
        assert_eq!(f.uid(1), parent);
        f.page.redo();
        assert!(f.row(1).collapsed);
        assert_eq!(f.uid(1), parent);
    }
    // The folded lines stayed: nothing new to store.
    assert_eq!(
        count_of(&f.page.take_events(), &ControllerEvent::FoldStateChanged),
        0
    );
    for e in f.model_events() {
        assert!(
            !matches!(e, ModelEvent::Inserted { .. } | ModelEvent::Removed { .. }),
            "{e:?}"
        );
    }
    assert_view_current(&f);
}

#[test]
fn undo_redo_random_commands() {
    // Random commands (typing, Enter, Backspace, Tab, moves, tasks, deletions, Markdown pasted, the
    // note mode, a deleted selection): undone all and redone all, the page is each version again
    // and the rows a view knows match the model.
    for seed in [1u32, 7, 2026] {
        let mut seed = seed;
        let mut f = Fixture::new(
            "# Zakupy\n\n- [ ] Kupić żółty ser 📅 2026-10-30\n- [ ] Podlać kwiaty 🔁 co tydzień\n\t- notatka ąę\n- Zażółć gęślą jaźń 😀\n\nAkapit końcowy\n",
        );
        let mut rnd = |n: u32| -> u32 {
            seed = (seed.wrapping_mul(1103515245).wrapping_add(12345)) % 2147483648;
            if n == 0 { 0 } else { seed % n }
        };
        let mut texts = vec![f.text()];
        let mut token = f.page.undo_token();
        for _step in 0..40 {
            let n = f.count();
            let row = rnd(n as u32) as isize;
            let what = if n > 0 { rnd(13) } else { 12 };
            let r = row as usize;
            match what {
                0 => {
                    let t = f.edit(r) + " zażółć";
                    f.page.set_edit_text(row, &t, -1);
                }
                1 => {
                    let e = f.edit(r);
                    let at = rnd(u16len(&e) as u32 + 1) as isize;
                    f.page.split(row, u8at(&e, at));
                }
                2 => {
                    f.page.merge_with_previous(row);
                }
                3 => {
                    f.page.indent(row);
                }
                4 => {
                    f.page.outdent(row);
                }
                5 => {
                    f.page.move_up(row);
                }
                6 => {
                    f.page.move_down(row);
                }
                7 => f.page.toggle_task(row),
                8 => {
                    f.page.delete_block(row);
                }
                9 => {
                    f.page.insert_markdown(row, "- wklejony ą\n- drugi ę\n");
                }
                10 => {
                    let mode = if rnd(2) != 0 { "document" } else { "outline" };
                    f.page.set_mode(mode);
                }
                11 => {
                    f.page.select_range(row, (row + 1).min(n as isize - 1));
                    f.page.delete_selection();
                }
                _ => {
                    f.page.insert_block_after(row - 1, "nowy łoś");
                }
            }
            // A new step, or the typing of the last one continued.
            if f.page.undo_token() != token {
                texts.push(f.text());
            } else if f.text() != *texts.last().unwrap() {
                *texts.last_mut().unwrap() = f.text();
            }
            token = f.page.undo_token();
            assert_view_current(&f);
        }
        assert!(texts.len() > 10);
        for k in (0..texts.len() - 1).rev() {
            assert!(f.page.can_undo());
            f.page.undo();
            assert_eq!(f.text(), texts[k], "undo to version {k}");
            assert_view_current(&f);
        }
        assert!(!f.page.can_undo());
        for (k, text) in texts.iter().enumerate().skip(1) {
            assert!(f.page.can_redo());
            f.page.redo();
            assert_eq!(&f.text(), text, "redo to version {k}");
            assert_view_current(&f);
        }
        assert!(!f.page.can_redo());
        verify_reload(&mut f);
    }
}

#[test]
fn undo_of_only_the_edges() {
    // A step that changed only the document's edges (a BOM, blank lines before the first block),
    // also on a page with no blocks, where no row can tell of it: undo and redo change the text the
    // page has and saves.
    let bom = "\u{feff}";
    for (content, edited) in [
        (String::new(), "\n\n\n".to_owned()),
        ("\n\n".into(), String::new()),
        (bom.into(), String::new()),
        ("\r\n\r\n".into(), format!("{bom}\r\n")),
        ("- żółw ąę\n".into(), "\n\n- żółw ąę\n".into()),
        (
            format!("{bom}Zażółć gęślą jaźń\r\n"),
            "Zażółć gęślą jaźń\r\n".into(),
        ),
    ] {
        let mut f = Fixture::new(&content);
        assert_eq!(f.text(), content);
        f.page.set_source_text(&edited);
        assert_eq!(f.text(), edited);
        assert!(f.page.save());
        assert_eq!(f.host.file(PAGE), edited);
        for _round in 0..2 {
            assert!(f.page.can_undo(), "{content:?}");
            f.page.undo();
            assert_eq!(f.text(), content);
            assert_eq!(f.page.source_text(), content);
            assert!(f.page.save());
            assert_eq!(f.host.file(PAGE), content);
            f.page.redo();
            assert_eq!(f.text(), edited);
            assert!(f.page.save());
            assert_eq!(f.host.file(PAGE), edited);
        }
        assert_view_current(&f);
    }
}

#[test]
fn editor_space_joins_a_far_step() {
    // The space the editor wrote after a completed tag goes as the caret leaves the block, within
    // the last step also when that step changed a block far below (a task toggled while the block
    // was edited): no step of its own that would only bring the space back.
    let mut content = "- Kupić #zak\n".to_owned();
    for i in 0..2 * BlockDocument::MAX_COMPOSE_GAP {
        content += &format!("- [ ] zadanie {i} ąę\n");
    }
    let mut f = Fixture::new(&content);
    f.page.start_editing(0, f.edit(0).len() as isize);
    let edit = f.edit(0);
    let trigger = completion_trigger_at(&edit, edit.len()).unwrap();
    let item = CompletionItem {
        insert_text: "zakupy".into(),
        kind: "tag".into(),
        ..CompletionItem::default()
    };
    f.page.apply_completion(0, &trigger, &item);
    assert!(
        f.text()
            .starts_with("- Kupić #zakupy \n- [ ] zadanie 0 ąę\n")
    );
    let completed = f.text();
    let far = f.count() - 2;
    f.page.toggle_task(far as isize);
    assert_eq!(f.page.editing_row(), 0);
    assert!(f.text().contains(&format!("- [x] zadanie {} ąę", far - 1)));
    let token = f.page.undo_token();
    f.page.stop_editing();
    assert_eq!(f.page.undo_token(), token); // the last step, amended
    let done = f.text();
    assert!(done.starts_with("- Kupić #zakupy\n"));
    assert!(done.contains(&format!("- [x] zadanie {} ąę", far - 1)));
    assert_eq!(f.host.file(PAGE), done);
    // One undo takes the toggle back (with the space, as the step before it left the block).
    f.page.undo();
    assert_eq!(f.text(), completed);
    f.page.undo();
    assert_eq!(f.text(), content);
    assert!(!f.page.can_undo());
    f.page.redo();
    assert_eq!(f.text(), completed);
    f.page.redo();
    assert_eq!(f.text(), done);
    assert!(!f.page.can_redo());
}

#[test]
fn typing_task_marker_becomes_checkbox() {
    let mut f = Fixture::new("- zwykły\n");
    f.page.take_events();
    f.page.start_editing(0, 0);
    f.page.set_edit_text(0, "[ ] zwykły", 4);
    assert_eq!(f.text(), "- [ ] zwykły\n");
    assert_eq!(f.row(0).task_status, "todo");
    assert_eq!(f.edit(0), "zwykły");
    let resets = text_resets(&f.page.take_events());
    assert_eq!(resets.len(), 1);
    assert_eq!(resets[0].1, "zwykły");
    assert_eq!(resets[0].2, 0);
    // Typing inside a task keeps the marker.
    f.page.set_edit_text(0, "zwykły tekst", 13);
    assert_eq!(f.text(), "- [ ] zwykły tekst\n");
    assert_view_current(&f);
}

#[test]
fn crlf_is_preserved() {
    let mut f = Fixture::new("- a\r\n- b\r\n\r\nKoniec\r\n");
    f.page.start_editing(0, 1);
    f.page.set_edit_text(0, "ała\ndruga linia", 4);
    assert_eq!(f.text(), "- ała\r\n  druga linia\r\n- b\r\n\r\nKoniec\r\n");
    f.page.split(1, 1);
    assert_eq!(
        f.text(),
        "- ała\r\n  druga linia\r\n- b\r\n- \r\n\r\nKoniec\r\n"
    );
    assert_view_current(&f);
}

// --- structure commands -----------------------------------------------------------------------------

#[test]
fn split_commands() {
    let mut f = Fixture::new("- [ ] Kup mleko\n- abc\n");
    f.page.start_editing(0, 9);
    let r = f.page.split(0, 9);
    assert_eq!(f.text(), "- [ ] Kup mleko\n- [ ] \n- abc\n");
    assert_eq!(r.row, 1);
    assert_eq!(r.cursor, 0); // after the hidden marker
    assert_eq!(f.page.editing_row(), 1);
    // Enter at the start of a task's text: an empty task above, the caret stays in the text.
    let uid = f.uid(0);
    f.page.start_editing(0, 0);
    let r = f.page.split(0, 0);
    assert_eq!(f.text(), "- [ ] \n- [ ] Kup mleko\n- [ ] \n- abc\n");
    assert_eq!(r.row, 1);
    assert_eq!(r.cursor, 0);
    assert_eq!(f.uid(1), uid);
    assert_eq!(f.edit(1), "Kup mleko");
    f.page.undo();
    assert_eq!(f.text(), "- [ ] Kup mleko\n- [ ] \n- abc\n");
    f.page.start_editing(2, 1);
    let r = f.page.split(2, 1);
    assert_eq!(f.text(), "- [ ] Kup mleko\n- [ ] \n- a\n- bc\n");
    assert_eq!(r.row, 3);
    assert!(f.row(3).is_editing);
    assert!(!f.row(2).is_editing);
    f.page.undo();
    assert_eq!(f.text(), "- [ ] Kup mleko\n- [ ] \n- abc\n");
    assert_eq!(f.page.editing_row(), 2);
    assert_eq!(f.page.cursor_position(), 1);
    assert_view_current(&f);
}

#[test]
fn split_special_cases() {
    // "```calc" + Enter opens a code block.
    let mut fence = Fixture::new("- ```calc\n");
    let r = fence.page.split(0, 7);
    assert_eq!(fence.text(), "- ```calc\n\n  ```\n");
    assert_eq!(fence.row(0).view, "calc");
    assert_eq!(r.cursor, 0);
    // Any fence length and info string Markdown accepts opens a block; the closing fence matches
    // the opening one.
    let mut four = Fixture::new("````\n");
    assert_eq!(four.page.split(0, 4).row, 0);
    assert_eq!(four.text(), "````\n\n````\n");
    assert_eq!(four.row(0).view, "code");
    let mut sharp = Fixture::new("```c#\n");
    sharp.page.split(0, 5);
    assert_eq!(sharp.text(), "```c#\n\n```\n");
    assert_eq!(sharp.row(0).view, "code");
    assert_eq!(sharp.row(0).lang, "c#");
    let mut tildes = Fixture::new("~~~~ js\n");
    tildes.page.split(0, 7);
    assert_eq!(tildes.text(), "~~~~ js\n\n~~~~\n");
    assert_eq!(tildes.row(0).view, "code");
    // Enter on an empty nested item outdents it.
    let mut nested = Fixture::new("- a\n\t- \n");
    nested.page.start_editing(1, 0);
    nested.page.split(1, 0);
    assert_eq!(nested.text(), "- a\n- \n");
    // A task's text is not a fence: Enter starts the next task.
    let mut task = Fixture::new("- [ ] ```js\n");
    task.page.split(0, 5);
    assert_eq!(task.text(), "- [ ] ```js\n- [ ] \n");
    // Code blocks do not split.
    let mut code = Fixture::new("```\nx\n```\n");
    assert_eq!(code.page.split(0, 1).row, 0);
    assert_eq!(code.text(), "```\nx\n```\n");
    for f in [&fence, &four, &sharp, &tildes, &nested, &task, &code] {
        assert_view_current(f);
    }
}

#[test]
fn merge_commands() {
    let mut f = Fixture::new("- ab\n- cd\n\t- dziecko\n- \n");
    let r = f.page.merge_with_previous(1);
    assert_eq!(f.text(), "- abcd\n\t- dziecko\n- \n");
    assert_eq!((r.row, r.cursor), (0, 2));
    let r = f.page.merge_with_previous(2); // empty block: removed
    assert_eq!(f.text(), "- abcd\n\t- dziecko\n");
    assert_eq!(r.row, 1);
    assert_eq!(f.page.merge_with_previous(0).row, -1);
    // Delete at the end merges the next block in.
    let mut next = Fixture::new("- ab\n- cd\n");
    let r = next.page.merge_next(0);
    assert_eq!(next.text(), "- abcd\n");
    assert_eq!(r.cursor, 2);
    // Previous block is code: nothing merges, the caret moves there.
    let mut code = Fixture::new("```\nx\n```\n- a\n");
    let r = code.page.merge_with_previous(1);
    assert_eq!(code.text(), "```\nx\n```\n- a\n");
    assert_eq!(r.row, 0);
    for f in [&f, &next, &code] {
        assert_view_current(f);
    }
}

#[test]
fn merge_unfolds_hidden_previous() {
    let mut f = Fixture::new("- a\n\t- ukryty\n- b\n");
    f.page.set_folded(0, true);
    assert_eq!(f.visible(), [true, false, true]);
    f.page.merge_with_previous(2);
    assert_eq!(f.text(), "- a\n\t- ukrytyb\n");
    assert_eq!(f.visible(), [true, true]);
    assert_view_current(&f);
}

#[test]
fn indent_outdent_move() {
    let content = "Wstęp  \n\n- a\n- b\n\t- b1\n- c\n\nKoniec ąę\n";
    let mut f = Fixture::new(content);
    assert!(f.page.indent(2));
    assert_eq!(
        f.text(),
        "Wstęp  \n\n- a\n\t- b\n\t\t- b1\n- c\n\nKoniec ąę\n"
    );
    assert!(f.page.outdent(2));
    assert_eq!(f.text(), content);
    assert!(f.page.move_down(2));
    assert_eq!(f.text(), "Wstęp  \n\n- a\n- c\n- b\n\t- b1\n\nKoniec ąę\n");
    assert!(f.page.move_up(3));
    assert_eq!(f.text(), content);
    for _ in 0..4 {
        f.page.undo();
    }
    assert_eq!(f.text(), content);
    let mut first = Fixture::new("- a\n- b\n");
    assert!(!first.page.indent(0)); // no previous sibling
    assert!(!first.page.outdent(0));
    assert_view_current(&f);
}

#[test]
fn moving_keeps_editing_block() {
    let mut f = Fixture::new("- a\n- b\n- c\n");
    f.page.start_editing(2, 1);
    f.page.move_up(2);
    assert_eq!(f.page.editing_row(), 1);
    assert_eq!(f.edit(1), "c");
    assert_view_current(&f);
}

#[test]
fn tasks() {
    let mut f = Fixture::new("- Zadanie\n");
    f.page.cycle_task(0);
    assert_eq!(f.text(), "- [ ] Zadanie\n");
    f.page.cycle_task(0);
    assert_eq!(f.text(), "- [/] Zadanie\n");
    f.page.cycle_task(0);
    assert_eq!(f.text(), "- [x] Zadanie ✅ 2026-10-15\n");
    f.page.cycle_task(0);
    assert_eq!(f.text(), "- Zadanie\n");
    f.page.undo();
    assert_eq!(f.text(), "- [x] Zadanie ✅ 2026-10-15\n");
    f.page.toggle_task(0);
    assert_eq!(f.text(), "- [ ] Zadanie\n");
    f.page.set_task_status(0, "cancelled");
    assert_eq!(f.text(), "- [-] Zadanie ❌ 2026-10-15\n");
    f.page.remove_task_marker(0);
    assert_eq!(f.text(), "- Zadanie\n");
    assert_view_current(&f);
}

#[test]
fn recurring_task_inserts_next_occurrence() {
    let mut f = Fixture::new("- [ ] Podlać kwiaty 📅 2026-10-15 🔁 every week\n");
    f.page.start_editing(0, 3);
    f.page.toggle_task(0);
    assert_eq!(f.count(), 2);
    assert!(f.text().starts_with("- [ ] Podlać kwiaty 📅 2026-10-22"));
    assert!(
        f.text()
            .contains("- [x] Podlać kwiaty 📅 2026-10-15 🔁 every week ✅ 2026-10-15")
    );
    assert_eq!(f.page.editing_row(), 1); // still the completed block
    assert_view_current(&f);
}

#[test]
fn delete_and_insert() {
    let mut f = Fixture::new("- a\n\t- a1\n- b\n");
    f.page.start_editing(0, 0);
    let focus = f.page.delete_block(0);
    assert_eq!(f.text(), "- b\n");
    assert_eq!(focus, 0);
    let row = f.page.insert_block_after(0, "nowy ż");
    assert_eq!(row, 1);
    assert_eq!(f.text(), "- b\n- nowy ż\n");
    assert_eq!(f.page.editing_row(), 1);
    // A trailing empty block is reused.
    let mut empty = Fixture::new("- a\n- \n");
    assert_eq!(empty.page.append_empty_block(), 1);
    assert_eq!(empty.text(), "- a\n- \n");
    let mut para = Fixture::new("Akapit\n");
    assert_eq!(para.page.append_empty_block(), 1);
    assert_eq!(para.model().document().at(1).kind, BlockKind::ListItem);
    let mut none = Fixture::new("");
    assert_eq!(none.page.append_empty_block(), 0);
    assert_eq!(none.count(), 1);
    for f in [&f, &empty, &para, &none] {
        assert_view_current(f);
    }
}

#[test]
fn insert_markdown_and_templates() {
    let mut f = Fixture::new("- a\n\t- a1\n- \n");
    let row = f.page.insert_markdown(2, "- [ ] x\n- [ ] y");
    assert_eq!(f.text(), "- a\n\t- a1\n- [ ] x\n- [ ] y\n");
    assert_eq!(row, 2);
    let row = f.page.insert_markdown(1, "## Sekcja");
    assert_eq!(f.text(), "- a\n\t- a1\n\n## Sekcja\n\n- [ ] x\n- [ ] y\n");
    assert_eq!(
        f.model().document().at(row as usize).kind,
        BlockKind::Heading
    );
    f.page.undo();
    f.page.undo();
    assert_eq!(f.text(), "- a\n\t- a1\n- \n");
    // Templates are filled ({{date}}, {{title}}).
    f.host
        .set_file("templates/T.md", "- Notatka {{date}} — {{title}}\n");
    f.page.insert_template(2, "templates/T.md");
    assert_eq!(f.text(), "- a\n\t- a1\n- Notatka 2026-10-15 — Strona\n");
    assert_view_current(&f);
}

// --- zoom and folding -------------------------------------------------------------------------------

fn zoom_events(f: &mut Fixture) -> usize {
    count_of(&f.page.take_events(), &ControllerEvent::ZoomChanged)
}

#[test]
fn zoom() {
    let mut f = Fixture::new("- a\n\t- a1\n\t\t- a11\n\t- a2\n- b\n");
    f.page.take_events();
    let mut zooms = 0;
    f.page.zoom_into(1);
    zooms += zoom_events(&mut f);
    assert_eq!(f.page.zoom_block(), 1);
    assert_eq!(f.visible(), [false, true, true, false, false]);
    assert_eq!(f.row(1).depth, 0);
    assert_eq!(f.row(2).depth, 1);
    assert_eq!(f.row(2).doc_depth, 2);
    assert!(f.row(1).is_zoom_root);
    let crumbs = f.page.breadcrumb();
    assert_eq!(crumbs.len(), 2);
    assert_eq!(crumbs[0].1, "a");
    assert_eq!(crumbs[1].0, 1);
    // The breadcrumb bar's entries and rows (ZoomBreadcrumb).
    assert_eq!(f.page.breadcrumb_row(0), 0);
    assert_eq!(f.page.breadcrumb_row(1), 1);
    assert_eq!(f.page.breadcrumb_row(2), -1);
    assert_eq!(f.page.breadcrumb_row(-1), -1);
    let untitled = vec![(3, String::new())];
    assert_eq!(
        f.page.breadcrumb_items("Łąka", &crumbs),
        ["Łąka", "a", "a1"]
    );
    assert_eq!(f.page.breadcrumb_items("", &untitled), ["", "…"]);
    assert_eq!(f.page.breadcrumb_items("Strona", &[]), ["Strona"]);
    // Enter at the end of the zoomed block adds a first child inside the zoom.
    f.page.start_editing(1, 2);
    let r = f.page.split(1, 2);
    assert_eq!(f.text(), "- a\n\t- a1\n\t\t- \n\t\t- a11\n\t- a2\n- b\n");
    assert_eq!(r.row, 2);
    assert!(f.row(2).visible);
    // At its start too: a block above the zoom root would be outside the zoom.
    f.page.start_editing(1, 0);
    let at_start = f.page.split(1, 0);
    assert_eq!(
        f.text(),
        "- a\n\t- a1\n\t\t- \n\t\t- \n\t\t- a11\n\t- a2\n- b\n"
    );
    assert_eq!(at_start.row, 2);
    assert_eq!(f.page.editing_row(), 2);
    assert!(f.row(2).visible);
    f.page.undo();
    assert_eq!(f.text(), "- a\n\t- a1\n\t\t- \n\t\t- a11\n\t- a2\n- b\n");
    // The zoom root cannot be moved or outdented; its children cannot leave it.
    assert!(!f.page.move_up(1));
    assert!(!f.page.outdent(2));
    zooms += zoom_events(&mut f);
    f.page.zoom_out();
    assert_eq!(f.page.zoom_block(), 0);
    f.page.zoom_out();
    assert_eq!(f.page.zoom_block(), -1);
    assert_eq!(f.visible(), [true; 6]);
    zooms += zoom_events(&mut f);
    assert!(zooms >= 3);
    assert_view_current(&f);
}

/// Enter at the start of a zoomed task: a new first child, the task keeps its text and status.
#[test]
fn zoom_root_task_enter_at_the_start() {
    let mut f = Fixture::new("- a\n\t- [x] zadanie ść\n\t\t- a11\n- b\n");
    f.page.zoom_into(1);
    f.page.start_editing(1, 0);
    let r = f.page.split(1, 0);
    assert_eq!(
        f.text(),
        "- a\n\t- [x] zadanie ść\n\t\t- \n\t\t- a11\n- b\n"
    );
    assert_eq!((r.row, r.cursor), (2, 0));
    assert_eq!(f.page.zoom_block(), 1);
    assert_eq!(f.visible(), [false, true, true, true, false]);
    assert_eq!(f.row(1).task_status, "done");
    assert_view_current(&f);
}

/// Enter at the start of a zoomed heading or paragraph (no list item, no children): the old
/// split, an empty paragraph above, and the caret stays in the zoom root, which stays shown.
#[test]
fn zoom_root_text_block_enter_at_the_start() {
    for (content, expected, root_text) in [
        (
            "# Nagłówek\n\n- a\n",
            "\n\n# Nagłówek\n\n- a\n",
            "# Nagłówek",
        ),
        (
            "Akapit źdźbła\n\n- a\n",
            "\n\nAkapit źdźbła\n\n- a\n",
            "Akapit źdźbła",
        ),
    ] {
        let mut f = Fixture::new(content);
        f.page.zoom_into(0);
        assert_eq!(f.page.zoom_block(), 0);
        f.page.start_editing(0, 0);
        let r = f.page.split(0, 0);
        let zoom = f.page.zoom_block();
        assert!(zoom >= 0);
        assert_eq!(f.edit(zoom as usize), root_text);
        assert_eq!(f.page.editing_row(), zoom);
        assert_eq!((r.row, r.cursor), (zoom, 0));
        assert!(f.row(zoom as usize).visible);
        assert_eq!(f.text(), expected);
        // Typing goes into the shown zoom root.
        let typed = format!("{root_text} ż");
        f.page.set_edit_text(zoom, &typed, typed.len() as isize);
        assert_eq!(f.page.zoom_block(), zoom);
        assert!(f.text().contains(&format!("{root_text} ż\n")));
        assert_view_current(&f);
    }
}

/// Enter at the end or in the middle of a zoomed heading or paragraph: it has no children (only
/// list items nest), so the block Enter makes below it cannot be inside the zoom. The zoom ends
/// and Enter does exactly what it does on the page (the same text, the caret in the new block,
/// never in a hidden one); undo restores the text and the zoom, redo ends it again.
#[test]
fn zoom_root_text_block_enter_leaves_zoom() {
    for (name, content, row, cursor16) in [
        ("nagłówek, Enter na końcu", "# Nagłówek\n\n- a\n", 0, -1),
        ("akapit, Enter na końcu", "Akapit źdźbła\n\n- a\n", 0, -1),
        ("nagłówek, Enter w środku", "# Nagłówek\n\n- a\n", 0, 5),
        ("akapit, Enter w środku", "Akapit źdźbła\n\n- a\n", 0, 7),
        (
            "nagłówek między listami",
            "- a\n\t- a1\n\n## Środek ąę\n\n- b\n",
            2,
            -1,
        ),
        (
            "akapit po frontmatterze",
            "---\ntags: [x]\n---\nZażółć gęślą jaźń\n\n- punkt\n",
            1,
            -1,
        ),
        ("CRLF", "Akapit ćma\r\n\r\n- a\r\n", 0, -1),
        ("CRLF, Enter w środku", "# Ćma nocą\r\n\r\n- a\r\n", 0, 5),
        (
            "akapit z łamaniem wiersza",
            "Wiersz pierwszy\nwiersz drugi ż\n\n- a\n",
            0,
            -1,
        ),
        (
            "akapit z łamaniem, Enter po pierwszym wierszu",
            "Wiersz pierwszy\nwiersz drugi ż\n\n- a\n",
            0,
            15,
        ),
        (
            "nagłówek z identyfikatorem bloku",
            "## Plan ^plan1\n\n- a\n",
            0,
            -1,
        ),
        (
            "ostatni blok bez końca wiersza",
            "- a\n\nKoniec źródła",
            1,
            -1,
        ),
        ("jedyny blok strony", "Tylko akapit ąę\n", 0, -1),
        ("nie nagłówek: #bez spacji", "#Tag na początku\n", 0, -1),
        ("nagłówek H7 (akapit)", "####### za dużo krzyżyków\n", 0, -1),
    ] {
        let mut plain = Fixture::new(content);
        let mut zoomed = Fixture::new(content);
        let view = zoomed.row(row).view;
        assert!(view == "text" || view == "heading", "{name}: {view}");
        let row = row as isize;
        zoomed.page.zoom_into(row);
        assert_eq!(zoomed.page.zoom_block(), row, "{name}");
        let edit = zoomed.edit(row as usize);
        let at = if cursor16 < 0 {
            edit.len() as isize
        } else {
            u8at(&edit, cursor16)
        };
        plain.page.start_editing(row, at);
        zoomed.page.start_editing(row, at);
        assert_eq!(zoomed.page.zoom_block(), row, "{name}"); // the zoom root is shown: editing it keeps the zoom
        zoomed.page.take_events();

        let expected = plain.page.split(row, at);
        let r = zoomed.page.split(row, at);
        let after = plain.text();
        assert_ne!(after, content, "{name}");
        assert_eq!(zoomed.text(), after, "{name}");
        assert_eq!(r, expected, "{name}");
        if content.contains("\r\n") {
            assert_eq!(
                after.matches('\n').count(),
                after.matches("\r\n").count(),
                "{name}"
            ); // CRLF kept
        }
        let focus_row = r.row;
        assert!(focus_row > row, "{name}"); // the new block below
        assert_eq!(zoomed.page.zoom_block(), -1, "{name}");
        assert!(zoom_events(&mut zoomed) > 0, "{name}");
        assert!(!zoomed.row(row as usize).is_zoom_root, "{name}");
        assert_eq!(zoomed.visible(), vec![true; zoomed.count()], "{name}");
        assert!(zoomed.page.breadcrumb().is_empty(), "{name}");
        assert_eq!(zoomed.page.editing_row(), focus_row, "{name}");
        assert_eq!(zoomed.page.cursor_position(), r.cursor, "{name}");
        assert!(zoomed.row(focus_row as usize).visible, "{name}");
        assert!(zoomed.row(focus_row as usize).is_editing, "{name}");
        assert_eq!(
            zoomed.edit(focus_row as usize),
            plain.edit(focus_row as usize),
            "{name}"
        );

        // Undo: the text and the zoom, the caret where Enter was pressed.
        zoomed.page.undo();
        assert_eq!(zoomed.text(), content, "{name}");
        assert_eq!(zoomed.page.zoom_block(), row, "{name}");
        assert!(zoomed.row(row as usize).is_zoom_root, "{name}");
        assert!(zoomed.row(row as usize).visible, "{name}");
        assert_eq!(zoomed.page.editing_row(), row, "{name}");
        assert_eq!(zoomed.page.cursor_position(), at, "{name}");
        // Redo: the zoom ends again, the caret in the new block.
        zoomed.page.redo();
        assert_eq!(zoomed.text(), after, "{name}");
        assert_eq!(zoomed.page.zoom_block(), -1, "{name}");
        assert_eq!(zoomed.visible(), vec![true; zoomed.count()], "{name}");
        assert_eq!(zoomed.page.editing_row(), focus_row, "{name}");
        assert_eq!(zoomed.page.cursor_position(), r.cursor, "{name}");
        // Undo once more: back in the zoom; typing goes into the shown zoom root.
        zoomed.page.undo();
        assert_eq!(zoomed.page.zoom_block(), row, "{name}");
        let root_text = zoomed.edit(row as usize);
        let typed = format!("{root_text}ż");
        zoomed.page.set_edit_text(row, &typed, typed.len() as isize);
        assert_eq!(zoomed.page.zoom_block(), row, "{name}");
        assert_eq!(zoomed.edit(row as usize), typed, "{name}");
        assert_view_current(&zoomed);
        assert_view_current(&plain);
    }
}

/// Enter on an empty zoomed paragraph (a blank block): the new block is below it, out of the
/// zoom — the zoom ends as for any other zoomed paragraph.
#[test]
fn zoom_root_empty_paragraph_enter() {
    let content = "Akapit ąę\n\n- a\n";
    let mut plain = Fixture::new(content);
    let mut zoomed = Fixture::new(content);
    for f in [&mut plain, &mut zoomed] {
        f.page.start_editing(0, -1);
        let made = f.page.split(0, "Akapit ąę".len() as isize);
        assert_eq!(made.row, 1);
        assert_eq!(f.edit(1), "");
    }
    let blank = zoomed.text();
    zoomed.page.zoom_into(1);
    assert_eq!(zoomed.page.zoom_block(), 1);
    assert_eq!(zoomed.page.editing_row(), 1);
    let expected = plain.page.split(1, 0);
    let r = zoomed.page.split(1, 0);
    assert_eq!(zoomed.text(), plain.text());
    assert_eq!(r, expected);
    let focus_row = r.row;
    assert_eq!(focus_row, 2);
    assert_eq!(zoomed.page.zoom_block(), -1);
    assert_eq!(zoomed.page.editing_row(), focus_row);
    assert_eq!(zoomed.visible(), vec![true; zoomed.count()]);
    zoomed.page.undo();
    assert_eq!(zoomed.text(), blank);
    assert_eq!(zoomed.page.zoom_block(), 1);
    assert_eq!(zoomed.page.editing_row(), 1);
    assert_eq!(zoomed.edit(1), "");
    assert_view_current(&zoomed);
}

/// Enter in the middle of a zoomed list item: its tail becomes the zoom root's first child, inside
/// the zoom — also when it had no children or is folded. The zoom stays, and undo / redo keep it
/// although the zoomed block's own text changed.
#[test]
fn zoom_root_list_item_enter_in_the_middle() {
    for (name, content, fold, row, cursor16, expected, focus_row, focus_edit) in [
        (
            "punkt bez dzieci",
            "- a\n\t- a1 źdźbło\n- b\n",
            false,
            1,
            3,
            "- a\n\t- a1 \n\t\t- źdźbło\n- b\n",
            2,
            "źdźbło",
        ),
        (
            "zadanie bez dzieci",
            "- [ ] kup mleko ść\n- b\n",
            false,
            0,
            4,
            "- [ ] kup \n\t- [ ] mleko ść\n- b\n",
            1,
            "mleko ść",
        ),
        (
            "zwinięty punkt z dziećmi",
            "- ab\n\t- dziecko\n",
            true,
            0,
            1,
            "- a\n\t- b\n\t- dziecko\n",
            1,
            "b",
        ),
        (
            "punkt z dziećmi (bez zmian)",
            "- ab\n\t- dziecko\n",
            false,
            0,
            1,
            "- a\n\t- b\n\t- dziecko\n",
            1,
            "b",
        ),
        (
            "punkt numerowany bez dzieci",
            "1. pierwszy drugi\n2. trzeci\n",
            false,
            0,
            9,
            "1. pierwszy \n\t1. drugi\n2. trzeci\n",
            1,
            "drugi",
        ),
        (
            "ostatni punkt bez końca wiersza",
            "- wstęp\n- ąę źć",
            false,
            1,
            3,
            "- wstęp\n- ąę \n\t- źć",
            2,
            "źć",
        ),
        (
            "CRLF",
            "- ąę źć\r\n- b\r\n",
            false,
            0,
            3,
            "- ąę \r\n\t- źć\r\n- b\r\n",
            1,
            "źć",
        ),
        // At the end and at the start: a new empty first child (as before).
        (
            "punkt, Enter na końcu",
            "- a\n\t- a1 ąę\n- b\n",
            false,
            1,
            5,
            "- a\n\t- a1 ąę\n\t\t- \n- b\n",
            2,
            "",
        ),
        (
            "punkt, Enter na początku",
            "- a\n\t- a1 ąę\n- b\n",
            false,
            1,
            0,
            "- a\n\t- a1 ąę\n\t\t- \n- b\n",
            2,
            "",
        ),
    ] {
        let mut f = Fixture::new(content);
        if fold {
            f.page.set_folded(row, true);
        }
        let status = f.row(row as usize).task_status;
        let cursor = u8at(&f.edit(row as usize), cursor16);
        f.page.zoom_into(row);
        f.page.start_editing(row, cursor);
        let r = f.page.split(row, cursor);
        assert_eq!(f.text(), expected, "{name}");
        assert_eq!(r.row, focus_row, "{name}");
        assert_eq!(f.page.editing_row(), focus_row, "{name}");
        assert_eq!(f.edit(focus_row as usize), focus_edit, "{name}");
        assert_eq!(f.page.cursor_position(), 0, "{name}");
        assert_eq!(f.page.zoom_block(), row, "{name}"); // the zoom stays
        assert!(f.row(focus_row as usize).visible, "{name}");
        assert_eq!(
            f.model().document().parent(focus_row as usize),
            Some(row as usize),
            "{name}"
        );
        assert_eq!(f.row(row as usize).task_status, status, "{name}");
        assert_eq!(f.row(focus_row as usize).task_status, status, "{name}"); // a task goes on as a task
        // One undo step.
        f.page.undo();
        assert_eq!(f.text(), content, "{name}");
        assert_eq!(f.page.zoom_block(), row, "{name}");
        assert_eq!(f.page.editing_row(), row, "{name}");
        assert_eq!(f.page.cursor_position(), cursor, "{name}");
        f.page.redo();
        assert_eq!(f.text(), expected, "{name}");
        assert_eq!(f.page.editing_row(), focus_row, "{name}");
        assert_eq!(f.page.zoom_block(), row, "{name}");
        assert_view_current(&f);
    }
}

/// Enter that edits the zoomed block in place keeps the zoom: "```js" + Enter opens a code block
/// in it; a quote does not split.
#[test]
fn zoom_root_enter_keeps_zoom_for_in_place_edits() {
    let mut fence = Fixture::new("- a\n\n```js\n");
    assert_eq!(fence.row(1).view, "text");
    fence.page.zoom_into(1);
    fence.page.start_editing(1, -1);
    let r = fence.page.split(1, 5);
    assert_eq!(fence.text(), "- a\n\n```js\n\n```\n");
    assert_eq!(r.row, 1);
    assert_eq!(fence.page.zoom_block(), 1);
    assert_eq!(fence.page.editing_row(), 1);
    assert_eq!(fence.row(1).view, "code");
    fence.page.undo();
    assert_eq!(fence.text(), "- a\n\n```js\n");
    assert_eq!(fence.page.zoom_block(), 1);

    let mut quote = Fixture::new("> cytat ąę\n\n- a\n");
    quote.page.zoom_into(0);
    quote.page.start_editing(0, 3);
    quote.page.split(0, 3);
    assert_eq!(quote.text(), "> cytat ąę\n\n- a\n");
    assert_eq!(quote.page.zoom_block(), 0);
    assert_view_current(&fence);
    assert_view_current(&quote);
}

/// Undo / redo of the other steps leave the zoom as it is (it follows its block): only a step
/// that ended a zoom brings it back.
#[test]
fn zoom_undo_of_other_steps() {
    let mut f = Fixture::new("# Nagłówek\n\n- a\n- b\n");
    f.page.split(1, 1); // a new item below "a", on the whole page (no block edited before)
    assert_eq!(f.text(), "# Nagłówek\n\n- a\n- \n- b\n");
    f.page.stop_editing();
    f.page.zoom_into(3);
    f.page.undo();
    assert_eq!(f.text(), "# Nagłówek\n\n- a\n- b\n");
    assert_eq!(f.page.zoom_block(), 2); // still "- b", not the page the split was made on
    assert!(f.row(2).is_zoom_root);

    let mut typed = Fixture::new("- a\n\t- a1\n- b\n");
    typed.page.zoom_into(0);
    typed.page.start_editing(1, -1);
    typed.page.set_edit_text(1, "a1 ąę", 6);
    typed.page.stop_editing();
    typed.page.zoom_to(-1);
    typed.page.undo();
    assert_eq!(typed.text(), "- a\n\t- a1\n- b\n");
    assert_eq!(typed.page.zoom_block(), -1); // not the zoom the typing was done in
    assert_eq!(typed.visible(), [true; 3]);
    assert_view_current(&f);
    assert_view_current(&typed);
}

/// Undo / redo never leave the caret in a hidden block. Enter made in a zoom brings its zoom back;
/// the step next to it, made on the page after the breadcrumb, then ends that zoom again.
#[test]
fn zoom_undo_redo_never_hide_the_caret() {
    let caret_shown = |f: &Fixture| {
        let row = f.page.editing_row();
        row >= 0 && f.row(row as usize).visible && f.row(row as usize).is_editing
    };
    // Redo: Enter in a zoom, the breadcrumb, typing on the page; undo both, redo both.
    let mut f = Fixture::new("- a\n- b\n\nAkapit C ąę\n");
    f.page.zoom_into(0);
    f.page.start_editing(0, -1);
    f.page.split(0, 1);
    assert_eq!(f.text(), "- a\n\t- \n- b\n\nAkapit C ąę\n");
    f.page.zoom_to(-1);
    f.page.start_editing(3, -1);
    f.page
        .set_edit_text(3, "Akapit C ąęż", "Akapit C ąęż".len() as isize);
    f.page.undo(); // the typing
    assert_eq!(f.page.zoom_block(), -1);
    assert_eq!(f.page.editing_row(), 3);
    assert!(caret_shown(&f));
    f.page.undo(); // Enter: back in its zoom
    assert_eq!(f.text(), "- a\n- b\n\nAkapit C ąę\n");
    assert_eq!(f.page.zoom_block(), 0);
    assert_eq!(f.page.editing_row(), 0);
    assert!(caret_shown(&f));
    f.page.redo(); // Enter again, in its zoom
    assert_eq!(f.page.zoom_block(), 0);
    assert_eq!(f.page.editing_row(), 1);
    assert!(caret_shown(&f));
    f.page.take_events();
    f.page.redo(); // the typing on the page: the zoom on "a" ends
    assert_eq!(f.text(), "- a\n\t- \n- b\n\nAkapit C ąęż\n");
    assert_eq!(f.page.editing_row(), 3);
    assert_eq!(f.page.zoom_block(), -1);
    assert!(caret_shown(&f));
    assert_eq!(f.visible(), [true; 4]);
    assert!(zoom_events(&mut f) > 0);
    assert_eq!(f.page.cursor_position(), "Akapit C ąęż".len() as isize);
    f.page
        .set_edit_text(3, "Akapit C ąężź", "Akapit C ąężź".len() as isize);
    assert_eq!(f.text(), "- a\n\t- \n- b\n\nAkapit C ąężź\n");

    // Undo: typing on the page, Enter in a zoom, the breadcrumb; undo both.
    let mut g = Fixture::new("- L\n\nAkapit P\n");
    g.page.start_editing(1, -1);
    g.page
        .set_edit_text(1, "Akapit P źdźbło", "Akapit P źdźbło".len() as isize);
    g.page.zoom_into(0);
    g.page.start_editing(0, -1);
    g.page.split(0, 1);
    assert_eq!(g.text(), "- L\n\t- \n\nAkapit P źdźbło\n");
    g.page.zoom_to(-1);
    g.page.undo(); // Enter: back in its zoom
    assert_eq!(g.page.zoom_block(), 0);
    assert_eq!(g.page.editing_row(), 0);
    assert!(caret_shown(&g));
    g.page.undo(); // the typing on the page: the zoom ends
    assert_eq!(g.text(), "- L\n\nAkapit P\n");
    assert_eq!(g.page.editing_row(), 1);
    assert_eq!(g.page.zoom_block(), -1);
    assert!(caret_shown(&g));
    g.page.redo();
    assert_eq!(g.page.editing_row(), 1);
    assert_eq!(g.page.zoom_block(), -1);
    assert!(caret_shown(&g));

    // Without Enter: typing on the page, a zoom elsewhere, undo.
    let mut h = Fixture::new("- a\n\t- a1\n- b\n");
    h.page.start_editing(2, -1);
    h.page.set_edit_text(2, "b ść", "b ść".len() as isize);
    h.page.stop_editing();
    h.page.zoom_into(0);
    h.page.undo();
    assert_eq!(h.text(), "- a\n\t- a1\n- b\n");
    assert_eq!(h.page.editing_row(), 2);
    assert_eq!(h.page.zoom_block(), -1);
    assert!(caret_shown(&h));

    // A zoom that holds the block stays: undo inside it.
    let mut inside = Fixture::new("- a\n\t- a1\n- b\n");
    inside.page.start_editing(1, -1);
    inside
        .page
        .set_edit_text(1, "a1 żółw", "a1 żółw".len() as isize);
    inside.page.zoom_into(0);
    inside.page.undo();
    assert_eq!(inside.page.zoom_block(), 0);
    assert_eq!(inside.page.editing_row(), 1);
    assert!(caret_shown(&inside));

    // A fold made after the step: undo opens it (as editing a hidden block does).
    let mut folded = Fixture::new("- a\n\t- a1\n- b\n");
    folded.page.start_editing(1, -1);
    folded
        .page
        .set_edit_text(1, "a1 ść", "a1 ść".len() as isize);
    folded.page.set_folded(0, true);
    assert_eq!(folded.page.editing_row(), 0); // the caret left the folded subtree
    folded.page.undo();
    assert_eq!(folded.text(), "- a\n\t- a1\n- b\n");
    assert_eq!(folded.page.editing_row(), 1);
    assert!(caret_shown(&folded));
    assert!(folded.page.fold_state().is_empty());
    for f in [&f, &g, &h, &inside, &folded] {
        assert_view_current(f);
    }
}

/// `zoomUndoRedoNeverHideTheSelection`.
#[test]
fn zoom_undo_redo_never_hide_the_selection() {
    let mut f = Fixture::new("- a\n- b\n\nAkapit C\n\nAkapit D ąę\n");
    f.page.zoom_into(0);
    f.page.start_editing(0, -1);
    f.page.split(0, 1);
    assert_eq!(f.text(), "- a\n\t- \n- b\n\nAkapit C\n\nAkapit D ąę\n");
    f.page.zoom_to(-1);
    f.page.stop_editing();
    f.page.select_range(4, 4);
    assert_eq!(f.edit(4), "Akapit D ąę");
    f.page.delete_selection();
    let deleted = f.text();
    assert!(!deleted.contains("Akapit D"));
    assert_eq!(f.page.selected_row(), 3);
    f.page.undo(); // the deletion: the paragraph is back, selected
    assert_eq!(f.page.selected_row(), 4);
    assert_eq!(f.page.selection_count(), 1);
    f.page.undo(); // Enter: back in its zoom
    assert_eq!(f.page.zoom_block(), 0);
    f.page.redo(); // Enter again, in its zoom
    assert_eq!(f.page.zoom_block(), 0);
    assert_eq!(f.page.editing_row(), 1);
    f.page.redo(); // the deletion made on the page: "Akapit C" selected, shown
    assert_eq!(f.text(), deleted);
    assert_eq!(f.page.editing_row(), -1);
    assert_eq!(f.page.zoom_block(), -1);
    assert_eq!(f.page.selected_row(), 3);
    assert_eq!(f.page.selection_count(), 1);
    assert!(f.row(3).visible);
    assert_view_current(&f);

    // Undo: a deletion on the page, Enter in a zoom; undo both.
    let mut g = Fixture::new("- a\n- b\n\nAkapit C\n\nAkapit D ąę\n");
    g.page.select_range(3, 3);
    g.page.delete_selection();
    g.page.zoom_into(0);
    g.page.start_editing(0, -1);
    g.page.split(0, 1);
    g.page.undo();
    assert_eq!(g.page.zoom_block(), 0);
    g.page.undo(); // the deletion: "Akapit D ąę" selected again, the zoom ends
    assert_eq!(g.text(), "- a\n- b\n\nAkapit C\n\nAkapit D ąę\n");
    assert_eq!(g.page.zoom_block(), -1);
    assert_eq!(g.page.selected_row(), 3);
    assert_eq!(g.page.selection_count(), 1);
    assert!(g.row(3).visible);
    assert_view_current(&g);
}

/// Zooming out (the breadcrumb's arrow or one of its entries) keeps the edited block shown: the
/// zoom root's children are shown whatever its fold, so leaving a folded zoom root (or one below a
/// fold) opens the folds over the block. A zoom that does not hold it stops editing.
#[test]
fn zoom_out_keeps_the_edited_block_shown() {
    // (name, content, rows folded before zooming, the row zoomed into, the row edited in it, >= 0:
    // Enter in the zoom root there instead, -2: zoomOut() else zoomTo(target), zoom after, editing
    // after, the folded lines after)
    #[allow(clippy::type_complexity)]
    let rows: [(
        &str,
        &str,
        &[isize],
        isize,
        isize,
        isize,
        isize,
        isize,
        isize,
        &[usize],
    ); 8] = [
        (
            "zwinięty korzeń, strzałka",
            "- ab\n\t- dziecko ąę\n- c\n",
            &[0],
            0,
            1,
            -1,
            -2,
            -1,
            1,
            &[],
        ),
        (
            "zwinięty korzeń, okruszek strony",
            "- ab\n\t- dziecko ąę\n- c\n",
            &[0],
            0,
            1,
            -1,
            -1,
            -1,
            1,
            &[],
        ),
        (
            "Enter w środku zwiniętego korzenia",
            "- ab\n\t- dziecko\n- c\n",
            &[0],
            0,
            -1,
            1,
            -2,
            -1,
            1,
            &[],
        ),
        (
            "zwinięty rodzic korzenia, okruszek strony",
            "- p\n\t- q\n\t\t- r źdźbło\n- c\n",
            &[1, 0],
            1,
            2,
            -1,
            -1,
            -1,
            2,
            &[],
        ),
        (
            "o poziom wyżej: rodzic zostaje zwinięty",
            "- p\n\t- q\n\t\t- r źdźbło\n- c\n",
            &[1, 0],
            1,
            2,
            -1,
            -2,
            0,
            2,
            &[0],
        ),
        (
            "bez zwinięć",
            "- a\n\t- a1 ść\n- b\n",
            &[],
            0,
            1,
            -1,
            -2,
            -1,
            1,
            &[],
        ),
        (
            "przybliżenie bez edytowanego bloku",
            "- a\n\t- a1\n- b\n\t- b1\n",
            &[],
            0,
            1,
            -1,
            2,
            2,
            -1,
            &[],
        ),
        (
            "zwinięcie poza blokiem zostaje",
            "- a\n\t- a1 ść\n- b\n\t- b1\n",
            &[2],
            0,
            1,
            -1,
            -2,
            -1,
            1,
            &[2],
        ),
    ];
    for (
        name,
        content,
        folds,
        zoom,
        edit,
        enter_at,
        target,
        zoom_after,
        editing_after,
        folds_after,
    ) in rows
    {
        let mut f = Fixture::new(content);
        for &row in folds {
            f.page.set_folded(row, true);
        }
        f.page.zoom_into(zoom);
        assert_eq!(f.page.zoom_block(), zoom, "{name}");
        if enter_at >= 0 {
            f.page.start_editing(zoom, enter_at);
            f.page.split(zoom, enter_at);
            assert_eq!(f.page.zoom_block(), zoom, "{name}");
        } else {
            f.page.start_editing(edit, -1);
            assert_eq!(f.page.zoom_block(), zoom, "{name}"); // shown in the zoom: editing it keeps the zoom
        }
        let edited = f.page.editing_row();
        assert!(f.row(edited as usize).visible, "{name}");
        let text = f.text();
        f.page.take_events();
        if target == -2 {
            f.page.zoom_out();
        } else {
            f.page.zoom_to(target);
        }
        assert_eq!(f.page.zoom_block(), zoom_after, "{name}");
        assert_eq!(zoom_events(&mut f), 1, "{name}");
        assert_eq!(f.page.editing_row(), editing_after, "{name}");
        if editing_after >= 0 {
            assert!(f.row(editing_after as usize).visible, "{name}");
            assert!(f.row(editing_after as usize).is_editing, "{name}");
        }
        assert_eq!(f.page.fold_state(), folds_after, "{name}");
        assert_eq!(f.text(), text, "{name}"); // view state only: no edit
        assert_view_current(&f);
    }
}

#[test]
fn zoom_follows_undo() {
    let mut f = Fixture::new("- a\n\t- a1\n- b\n");
    f.page.zoom_into(0);
    f.page.set_edit_text(1, "a1 zmienione", 12);
    f.page.undo();
    assert_eq!(f.page.zoom_block(), 0);
    assert_eq!(f.visible(), [true, true, false]);
    assert_view_current(&f);
}

#[test]
fn folding() {
    let mut f = Fixture::new("- a\n\t- a1\n\t\t- a11\n- b\n\t- b1\n");
    f.page.take_events();
    let mut folds = 0;
    f.page.start_editing(2, 1);
    f.page.toggle_fold(0);
    assert_eq!(f.visible(), [true, false, false, true, true]);
    assert!(f.row(0).collapsed);
    // What the fold hides, counted (the muted "· 2" after the block's text): its descendants.
    assert_eq!(f.row(0).hidden_count, 2);
    assert_eq!(f.row(3).hidden_count, 0); // not collapsed
    assert_eq!(f.page.editing_row(), 0); // the caret moved out of the folded subtree
    assert_eq!(f.page.fold_state(), [0]);
    assert_eq!(f.page.next_visible_row(0), 3);
    assert_eq!(f.page.previous_visible_row(3), 0);
    // The shown rows the scroll bar counts (RowScroll): a, b, b1.
    let m = f.model();
    assert_eq!(m.visible_count(), 3);
    assert_eq!(m.visible_rows_before(0), 0);
    assert_eq!(m.visible_rows_before(1), 1);
    assert_eq!(m.visible_rows_before(3), 1);
    assert_eq!(m.visible_rows_before(4), 2);
    assert_eq!(m.visible_rows_before(5), 3);
    assert_eq!(m.visible_row_at(0), Some(0));
    assert_eq!(m.visible_row_at(1), Some(3));
    assert_eq!(m.visible_row_at(2), Some(4));
    assert_eq!(m.visible_row_at(3), None);
    f.page.toggle_fold(1); // hidden but has children: folds too
    assert_eq!(f.row(1).hidden_count, 1);
    f.page.toggle_fold(0);
    assert_eq!(f.row(0).hidden_count, 0); // unfolded
    assert_eq!(f.visible(), [true, true, false, true, true]);
    assert_eq!(f.page.fold_state(), [1]);
    f.page.toggle_fold(4); // no children: nothing
    assert_eq!(f.page.fold_state(), [1]);
    f.page.fold_all(true);
    assert_eq!(f.visible(), [true, false, false, true, false]);
    f.page.fold_all(false);
    assert_eq!(f.visible(), [true; 5]);
    assert_eq!(f.model().visible_rows_before(4), 4);
    assert_eq!(f.model().visible_row_at(4), Some(4));
    f.page.set_fold_state(&[3, 99]);
    assert_eq!(f.visible(), [true, true, true, true, false]);
    folds += count_of(&f.page.take_events(), &ControllerEvent::FoldStateChanged);
    assert!(folds >= 5, "{folds}");
    // Editing a hidden block unfolds it.
    f.page.start_editing(4, 0);
    assert_eq!(f.visible(), [true; 5]);
    // Split of a folded block puts the new block after its subtree.
    f.page.set_folded(0, true);
    f.page.split(0, 1);
    assert_eq!(f.text(), "- a\n\t- a1\n\t\t- a11\n- \n- b\n\t- b1\n");
    assert_view_current(&f);
}

#[test]
fn reveal_and_lookups() {
    let mut f = Fixture::new("- a ^ida\n\t- a1\n\t\t- a11 ^deep\n- b\n");
    assert_eq!(f.page.row_of_block_id("deep"), 2);
    assert_eq!(f.page.row_of_block_id("nope"), -1);
    assert_eq!(f.page.row_of_line(3), 3);
    assert_eq!(f.page.row_of_line(99), -1);
    f.page.set_folded(0, true);
    f.page.set_folded(1, true);
    f.page.zoom_into(3);
    assert!(!f.row(2).visible);
    f.page.reveal(2);
    assert!(f.row(2).visible);
    assert_eq!(f.page.zoom_block(), -1);
    assert!(f.page.fold_state().is_empty());
    assert_view_current(&f);
}

#[test]
fn collapsed_property_folds_initially() {
    let f = Fixture::new("- a\n  collapsed:: true\n\t- a1\n- b\n");
    assert_eq!(f.visible(), [true, false, true]);
    assert!(!f.row(0).html.contains("collapsed"));
}

// --- code blocks typed in ----------------------------------------------------------------------------

#[test]
fn editing_code_blocks_with_fence_lines_inside() {
    // Two code blocks one after another, edited from the block view: the fence lines are hidden,
    // so ``` typed as content must not close either block (a reload would split it into extra
    // blocks and swallow the text after it).
    let mut f = Fixture::new("```\nfirst\n```\n\n```\nsecond\n```\n\nPo\n");
    assert_eq!(f.count(), 3);
    assert_eq!(f.row(0).view, "code");
    assert_eq!(f.row(1).view, "code");
    f.page.set_edit_text(0, "first\n```\nstill code", -1);
    assert_eq!(
        f.text(),
        "````\nfirst\n```\nstill code\n````\n\n```\nsecond\n```\n\nPo\n"
    );
    assert_eq!(f.count(), 3);
    // The widened fences are part of the edit and undo as one step.
    f.page.undo();
    assert_eq!(f.text(), "```\nfirst\n```\n\n```\nsecond\n```\n\nPo\n");
    f.page.redo();
    assert_eq!(
        f.text(),
        "````\nfirst\n```\nstill code\n````\n\n```\nsecond\n```\n\nPo\n"
    );
    f.page.set_edit_text(1, "second\n```\nstill code too", -1);
    assert_eq!(
        f.text(),
        "````\nfirst\n```\nstill code\n````\n\n````\nsecond\n```\nstill code too\n````\n\nPo\n"
    );
    assert_eq!(f.count(), 3);
    // A fresh parse (reopening the page) sees exactly the same blocks.
    let reloaded = BlockDocument::new(&f.text());
    assert_eq!(reloaded.count(), 3);
    assert_eq!(reloaded.at(0).kind, BlockKind::Code);
    assert_eq!(reloaded.at(1).kind, BlockKind::Code);
    assert_eq!(reloaded.at(2).kind, BlockKind::Paragraph);
    assert_eq!(reloaded.at(2).body, "Po");
    assert_eq!(f.edit(0), "first\n```\nstill code");
    assert_eq!(f.edit(1), "second\n```\nstill code too");
    // Fences are enough of a separator themselves: no blank line between two code blocks is not a
    // reason to merge them or insert one when one of them is edited.
    let mut adjacent = Fixture::new("```\nfirst\n```\n```\nsecond\n```\n\nPo\n");
    assert_eq!(adjacent.count(), 3);
    assert_eq!(adjacent.row(0).view, "code");
    assert_eq!(adjacent.row(1).view, "code");
    adjacent.page.set_edit_text(0, "first\n```\nstill code", -1);
    assert_eq!(
        adjacent.text(),
        "````\nfirst\n```\nstill code\n````\n```\nsecond\n```\n\nPo\n"
    );
    assert_eq!(adjacent.count(), 3);
    assert_view_current(&f);
    assert_view_current(&adjacent);
}

/// One keystroke in the code of a code block followed by its block id, properties or more text of
/// its list item changes that character in the file and nothing else: the tasks, ids, links and
/// reminders after the code stay in the index, and a reload sees the blocks the editor has.
#[test]
fn typing_in_code_keeps_what_follows_it() {
    for (name, content, row, edit_text) in [
        (
            "code with id, task after",
            "```js\nlet a = 1;\n```\n^kod123\n\n- [ ] Zadzwonić do mamy #praca ⏰ 2026-10-22 09:00\n- Spotkanie [[Inna]]\n",
            0,
            "let a = 1;",
        ),
        (
            "id after a blank line",
            "```js\nlet a = 1;\n```\n\n^kod123\n\n- [ ] zadanie ⏰ 2026-10-22 09:00\n",
            0,
            "let a = 1;",
        ),
        (
            "logseq id:: and a child task",
            "- ```js\n  let a = 1;\n  ```\n  id:: 650f1c2a-0000-4000-8000-000000000001\n  - [ ] dziecko #ważne ⏰ 2026-10-22 09:00\n- dalej [[Inna]]\n",
            0,
            "let a = 1;",
        ),
        (
            "item with id and a child",
            "- ```js\n  let a = 1;\n  ```\n  ^kod123\n  - [ ] dziecko #ważne\n- dalej\n",
            0,
            "let a = 1;",
        ),
        (
            "item text after code",
            "- ```js\n  let a = 1;\n  ```\n  opis [[Inna]] #tag\n  - [ ] dziecko ⏰ 2026-10-22 09:00\n- dalej\n",
            0,
            "let a = 1;\n```\nopis [[Inna]] #tag",
        ),
        (
            "item with two fences",
            "- ```js\n  let a = 1;\n  ```\n  #tag\n  ```py\n  b = 2\n  ```\n  - [ ] dziecko\n- dalej\n",
            0,
            "let a = 1;\n```\n#tag\n```py\nb = 2\n```",
        ),
        (
            "crlf",
            "```js\r\nlet a = 1;\r\n```\r\n^kod123\r\n\r\n- [ ] zadanie #praca\r\n- [[Inna]]\r\n",
            0,
            "let a = 1;",
        ),
        (
            "tabs",
            "- rodzic\n\t- ```js\n\t  let a = 1;\n\t  ```\n\t  ^kod123\n\t\t- [ ] wnuk #praca\n\t- dalej [[Inna]]\n",
            1,
            "let a = 1;",
        ),
        (
            "tildes with info",
            "~~~python {.numberLines}\nlet a = 1;\n~~~\n^kod123\n\n- [ ] zadanie\n",
            0,
            "let a = 1;",
        ),
    ] {
        let mut f = Fixture::new(content);
        let indexed = indexed_of(content);
        assert!(!parse(content).tasks.is_empty(), "{name}");
        f.page.start_editing(row, 9);
        let typed = f.edit(row as usize).replace("let a = 1;", "let a = 2;");
        f.page.set_edit_text(row, &typed, 9);
        assert_eq!(
            f.text(),
            content.replace("let a = 1;", "let a = 2;"),
            "{name}"
        );
        assert_eq!(indexed_of(&f.text()), indexed, "{name}");
        verify_reload(&mut f);
        // The code editor shows the code: no fence lines, no block id or properties.
        assert_eq!(
            f.edit(row as usize),
            edit_text.replace("1;", "2;"),
            "{name}"
        );
        assert_view_current(&f);
    }
}

#[test]
fn display_formula_left_open_keeps_the_items_after_it() {
    // Deleting the closing `$$` of a formula in an outline (or Enter inside it) saved a page whose
    // `$$` line ran on to the `$$` line of a later item: reopened, the items between were formula
    // text, their task and reminder gone from the index.
    let content = "- Wzór:\n  $$\n  a^2\n  $$\n- [ ] Zadanie ąę ⏰ 2026-10-22 09:00\n- Drugi:\n  $$\n  b\n  $$\n";
    let mut f = Fixture::new(content);
    assert_eq!(f.count(), 3);
    let indexed = indexed_of(content);
    f.page.start_editing(0, 0);
    let t = "Wzór:\n$$\na^2";
    f.page.set_edit_text(0, t, u8at(t, 12));
    assert_eq!(f.count(), 3);
    assert_eq!(indexed_of(&f.text()), indexed);
    verify_reload(&mut f);
    let t = "Wzór:\n$$\na^2\n$$";
    f.page.set_edit_text(0, t, u8at(t, 15));
    assert_eq!(indexed_of(&f.text()), indexed);
    verify_reload(&mut f);
    // Enter inside the second formula: two items, the formula's lines as text.
    f.page.start_editing(2, 0);
    f.page.split(2, 10);
    assert_eq!(f.count(), 4);
    assert_eq!(indexed_of(&f.text()), indexed);
    verify_reload(&mut f);
    assert_view_current(&f);
}

/// `codeBlockReferenceThenTyping`.
#[test]
fn code_block_reference_then_typing() {
    // "Copy block reference" writes the id on its own line after the closing fence; typing in the
    // code afterwards — a fence-like line too — keeps it and the task after the block.
    let mut f = Fixture::new("```js\nlet a = 1;\n```\n\n- [ ] zadanie ąę ⏰ 2026-10-22 09:00\n");
    let id = f.page.ensure_block_ref(0);
    assert!(!id.is_empty());
    let id = id.as_str();
    assert_eq!(
        f.text(),
        format!("```js\nlet a = 1;\n```\n^{id}\n\n- [ ] zadanie ąę ⏰ 2026-10-22 09:00\n")
    );
    let typed = format!("// komentarz\n{}", f.edit(0));
    f.page.set_edit_text(0, &typed, -1);
    assert_eq!(
        f.text(),
        format!(
            "```js\n// komentarz\nlet a = 1;\n```\n^{id}\n\n- [ ] zadanie ąę ⏰ 2026-10-22 09:00\n"
        )
    );
    assert_eq!(f.edit(0), "// komentarz\nlet a = 1;");
    f.page.set_edit_text(0, "// komentarz\nlet a = 1;\n```", -1);
    assert_eq!(
        f.text(),
        format!(
            "````js\n// komentarz\nlet a = 1;\n```\n````\n^{id}\n\n- [ ] zadanie ąę ⏰ 2026-10-22 09:00\n"
        )
    );
    assert_eq!(f.edit(0), "// komentarz\nlet a = 1;\n```");
    let n = parse(&f.text());
    assert!(n.block_ids.contains_key(id));
    assert_eq!(n.tasks.len(), 1);
    assert_eq!(n.reminders.len(), 1);
    verify_reload(&mut f);
    assert_view_current(&f);
}

#[test]
fn typed_closing_fence_closes_unclosed_code() {
    // A code block whose fence was never closed (a file written elsewhere) runs on over the task
    // after it; typing the closing fence closes it, as before widening existed.
    let mut f = Fixture::new("Akapit\n\n```js\nkod\n\n- [ ] zadanie\n");
    assert_eq!(f.count(), 2);
    assert_eq!(f.edit(1), "kod\n\n- [ ] zadanie");
    f.page.set_edit_text(1, "kod\n```\n\n- [ ] zadanie", -1);
    assert_eq!(f.text(), "Akapit\n\n```js\nkod\n```\n\n- [ ] zadanie\n");
    let reloaded = BlockDocument::new(&f.text());
    assert_eq!(reloaded.count(), 3);
    assert_eq!(reloaded.at(2).kind, BlockKind::ListItem);
    assert_eq!(parse(&f.text()).tasks.len(), 1);
    // At the end of the page: the typed fence becomes the hidden closing fence.
    let mut end = Fixture::new("Akapit\n\n```js\nkod\n");
    end.page.start_editing(1, 3);
    end.page.set_edit_text(1, "kod\n```", 7);
    assert_eq!(end.text(), "Akapit\n\n```js\nkod\n```\n");
    assert_eq!(end.edit(1), "kod");
    assert_eq!(end.page.cursor_position(), 3);
    verify_reload(&mut end);
    // In a list item (where the fence ended at the next item).
    let mut item = Fixture::new("- ```\n  code\n- next\n");
    item.page.set_edit_text(0, "code\n```", -1);
    assert_eq!(item.text(), "- ```\n  code\n  ```\n- next\n");
    assert_eq!(item.edit(0), "code");
    verify_reload(&mut item);
    for f in [&f, &end, &item] {
        assert_view_current(f);
    }
}

#[test]
fn fence_like_line_in_a_display_formula_is_no_fence() {
    // A ``` or ~~~ line typed inside a formula between `$$` lines got a closing fence after the
    // formula, and that one opened a code block running over every block after it.
    let content = "$$\na\nb\n$$\n\n- [ ] Zadanie ąę ⏰ 2026-10-22 09:00\n";
    let mut f = Fixture::new(content);
    let indexed = indexed_of(content);
    f.page.start_editing(0, 4);
    f.page.set_edit_text(0, "$$\na\n~~~\nb\n$$", 7);
    assert_eq!(
        f.text(),
        "$$\na\n~~~\nb\n$$\n\n- [ ] Zadanie ąę ⏰ 2026-10-22 09:00\n"
    );
    assert_eq!(indexed_of(&f.text()), indexed);
    verify_reload(&mut f);
    // In a list item too: the task after it stays a task.
    let mut item = Fixture::new("- Wzór:\n  $$\n  a\n  $$\n- [ ] Zadanie ⏰ 2026-10-22 09:00\n");
    item.page.start_editing(0, 0);
    let t = "Wzór:\n$$\na\n```\n$$";
    item.page.set_edit_text(0, t, u8at(t, 14));
    assert_eq!(
        item.text(),
        "- Wzór:\n  $$\n  a\n  ```\n  $$\n- [ ] Zadanie ⏰ 2026-10-22 09:00\n"
    );
    assert_eq!(parse(&item.text()).tasks.len(), 1);
    verify_reload(&mut item);
    assert_view_current(&f);
    assert_view_current(&item);
}

/// `fenceTypedInTextBlockIsClosed`.
#[test]
fn fence_typed_in_text_block_is_closed() {
    // ``` typed on a new line of a paragraph (Shift+Enter) opens a fence: its closing fence is
    // added at the end of the block, so the task after it stays a task in the file.
    let mut f = Fixture::new("Akapit\n\n- [ ] zadanie ⏰ 2026-10-22 09:00\n");
    f.page.take_events();
    f.page.start_editing(0, 6);
    f.page.set_edit_text(0, "Akapit\n```", 10);
    assert_eq!(
        f.text(),
        "Akapit\n```\n```\n\n- [ ] zadanie ⏰ 2026-10-22 09:00\n"
    );
    assert_eq!(f.edit(0), "Akapit\n```\n```");
    // The caret stays where the user typed, before the added fence.
    let resets = text_resets(&f.page.take_events());
    assert_eq!(resets.len(), 1);
    assert_eq!(resets[0].1, "Akapit\n```\n```");
    assert_eq!(resets[0].2, 10);
    assert_eq!(f.page.cursor_position(), 10);
    // The pair follows the opening fence: one backtick more, then Backspace over all three.
    f.page.set_edit_text(0, "Akapit\n````\n```", 11);
    assert_eq!(f.edit(0), "Akapit\n````\n````");
    assert_eq!(f.page.cursor_position(), 11);
    f.page.set_edit_text(0, "Akapit\n```\n````", 10);
    f.page.set_edit_text(0, "Akapit\n``\n````", 9);
    assert_eq!(f.edit(0), "Akapit\n``");
    assert_eq!(f.page.cursor_position(), 9);
    f.page.set_edit_text(0, "Akapit\n```", 10);
    assert_eq!(f.edit(0), "Akapit\n```\n```");
    f.page.set_edit_text(0, "Akapit\n```js\n```", 12);
    assert_eq!(
        f.text(),
        "Akapit\n```js\n```\n\n- [ ] zadanie ⏰ 2026-10-22 09:00\n"
    );
    let n = parse(&f.text());
    assert_eq!(n.tasks.len(), 1);
    assert_eq!(n.reminders.len(), 1);
    assert_eq!(BlockDocument::new(&f.text()).count(), 3);
    // A whole block typed as a fenced snippet becomes a code block.
    let mut code = Fixture::new("Akapit\n\n- [ ] zadanie\n");
    code.page.set_edit_text(0, "```js\nkod", -1);
    assert_eq!(code.text(), "```js\nkod\n```\n\n- [ ] zadanie\n");
    assert_eq!(code.row(0).view, "code");
    assert_eq!(code.edit(0), "kod");
    verify_reload(&mut code);
    // A lone opening fence stays text while it is typed; the next line makes it a code block.
    let mut lone = Fixture::new("Akapit\n\n- [ ] zadanie\n");
    lone.page.set_edit_text(0, "```js", -1);
    assert_eq!(lone.text(), "```js\n\n- [ ] zadanie\n");
    assert_eq!(lone.row(0).view, "text");
    lone.page.set_edit_text(0, "```js\n", -1);
    assert_eq!(lone.text(), "```js\n\n```\n\n- [ ] zadanie\n");
    assert_eq!(lone.row(0).view, "code");
    verify_reload(&mut lone);
    // In a list item the fence would take the item's children.
    let mut item = Fixture::new("- a\n  - [ ] dziecko ⏰ 2026-10-22 09:00\n- b\n");
    item.page.set_edit_text(0, "a\n```", -1);
    assert_eq!(
        item.text(),
        "- a\n  ```\n  ```\n  - [ ] dziecko ⏰ 2026-10-22 09:00\n- b\n"
    );
    assert_eq!(parse(&item.text()).reminders.len(), 1);
    assert_eq!(blocks_of(&BlockDocument::new(&item.text())).len(), 3);
    // Pasted fenced text without its closing fence gets one too.
    let mut paste = Fixture::new("Akapit\n\nx\n\n- [ ] zadanie\n");
    paste.page.start_editing(1, 1);
    paste.page.paste_text(1, 0, 1, "```js\nkod");
    assert_eq!(paste.text(), "Akapit\n\n```js\nkod\n```\n\n- [ ] zadanie\n");
    assert_eq!(BlockDocument::new(&paste.text()).count(), 3);
    let mut mid = Fixture::new("- abc\n- z\n");
    mid.page.start_editing(0, 1);
    mid.page.paste_text(0, 1, 1, "x\n\n```js\nkod ąę");
    assert_eq!(mid.text(), "- ax\n- ```js\n  kod ąę\n  ```\n- bc\n- z\n");
    verify_reload(&mut mid);
    for f in [&f, &code, &lone, &item, &paste, &mid] {
        assert_view_current(f);
    }
}

/// `enterBetweenFenceLinesOfTextBlock`.
#[test]
fn enter_between_fence_lines_of_text_block() {
    // Shift+Enter, ```js (its closing fence is added), then Enter: a line break between the fence
    // lines, as in a code block.
    let mut f = Fixture::new("Akapit\n\n- [ ] zadanie ⏰ 2026-10-22 09:00\n");
    f.page.start_editing(0, 6);
    f.page.set_edit_text(0, "Akapit\n```", 10);
    f.page.set_edit_text(0, "Akapit\n```js\n```", 12);
    let r = f.page.split(0, 12);
    assert_eq!((r.row, r.cursor), (0, 13));
    assert_eq!(f.count(), 2);
    assert_eq!(f.edit(0), "Akapit\n```js\n\n```");
    assert_eq!(f.page.cursor_position(), 13);
    f.page.set_edit_text(0, "Akapit\n```js\nkod\n```", 16);
    // Enter in the code adds a line too.
    f.page.split(0, 16);
    assert_eq!(f.edit(0), "Akapit\n```js\nkod\n\n```");
    let t = "Akapit\n```js\nkod\nżółw\n```";
    f.page.set_edit_text(0, t, u8at(t, 21));
    assert_eq!(
        f.text(),
        "Akapit\n```js\nkod\nżółw\n```\n\n- [ ] zadanie ⏰ 2026-10-22 09:00\n"
    );
    assert_eq!(parse(&f.text()).reminders.len(), 1);
    // Enter after the closing fence starts the next block.
    assert_eq!(f.page.split(0, f.edit(0).len() as isize).row, 1);
    assert_eq!(f.count(), 3);
    assert_eq!(parse(&f.text()).reminders.len(), 1);
    // Each Enter is one undo step.
    f.page.undo(); // the new block
    f.page.undo(); // "żółw"
    assert_eq!(
        f.text(),
        "Akapit\n```js\nkod\n\n```\n\n- [ ] zadanie ⏰ 2026-10-22 09:00\n"
    );
    f.page.undo(); // the line break
    assert_eq!(
        f.text(),
        "Akapit\n```js\nkod\n```\n\n- [ ] zadanie ⏰ 2026-10-22 09:00\n"
    );
    // Enter before the opening fence splits the code off into a code block of its own.
    let mut start = Fixture::new("Akapit\n");
    start.page.set_edit_text(0, "Akapit\n```js\nkod\n```", -1);
    start.page.split(0, 7);
    assert_eq!(start.count(), 2);
    assert_eq!(start.row(1).view, "code");
    assert_eq!(start.edit(1), "kod");
    verify_reload(&mut start);
    // In a list item the child task stays a child.
    let mut item = Fixture::new("- Przykład:\n  - [ ] dziecko ⏰ 2026-10-22 09:00\n- dalej #tag\n");
    item.page.start_editing(0, u8at("Przykład:", 9));
    let t = "Przykład:\n```";
    item.page.set_edit_text(0, t, u8at(t, 13));
    let t = "Przykład:\n```js\n```";
    item.page.set_edit_text(0, t, u8at(t, 15));
    assert_eq!(item.page.split(0, u8at(t, 15)).row, 0);
    let t = "Przykład:\n```js\nkod\n```";
    item.page.set_edit_text(0, t, u8at(t, 19));
    assert_eq!(
        item.text(),
        "- Przykład:\n  ```js\n  kod\n  ```\n  - [ ] dziecko ⏰ 2026-10-22 09:00\n- dalej #tag\n"
    );
    assert_eq!(parse(&item.text()).reminders.len(), 1);
    verify_reload(&mut item);
    // A snippet pasted between the fence lines goes in as code, blank lines and all.
    let mut paste = Fixture::new("- Przykład:\n- dalej\n");
    paste.page.start_editing(0, u8at("Przykład:", 9));
    let t = "Przykład:\n```py\n```";
    paste.page.set_edit_text(0, t, u8at(t, 15));
    paste.page.split(0, u8at(t, 15));
    let at = u8at(&paste.edit(0), 16);
    assert_eq!(paste.page.cursor_position(), at);
    assert_eq!(paste.edit(0), "Przykład:\n```py\n\n```");
    paste.page.paste_text(0, at, at, "a = 1\n\nb = 2");
    assert_eq!(paste.count(), 2);
    assert_eq!(paste.edit(0), "Przykład:\n```py\na = 1\n\nb = 2\n```");
    assert_eq!(paste.page.cursor_position(), u8at(&paste.edit(0), 28));
    verify_reload(&mut paste);
    // A fence that was open in the file already (it ends at the next item): Enter splits.
    let mut open = Fixture::new("- a\n  ```\n  b\n- c\n");
    assert_eq!(open.page.split(0, 7).row, 1);
    assert_eq!(open.count(), 3);
    for f in [&f, &start, &item, &paste, &open] {
        assert_view_current(f);
    }
}

#[test]
fn lone_fence_closed_when_left() {
    // "```js" typed in a block without Enter stays text while the block has the caret, but the
    // saved file never leaves it open. Leaving the block gives it its closing fence.
    let task = "- [ ] zadanie ⏰ 2026-10-22 09:00\n";
    let mut f = Fixture::new(&format!("Akapit\n\n{task}"));
    f.page.start_editing(0, 6);
    f.page.set_edit_text(0, "```js", 5);
    assert_eq!(f.edit(0), "```js");
    assert_eq!(f.row(0).view, "text");
    f.page.set_edit_text(0, "```json", 7);
    assert_eq!(f.edit(0), "```json");
    assert_eq!(f.text(), format!("```json\n\n{task}"));
    // Saved while it is edited (save timer, the app going to the background): closed.
    assert!(f.page.save());
    assert_eq!(f.host.file(PAGE), format!("```json\n```\n\n{task}"));
    assert_eq!(parse(&f.host.file(PAGE)).reminders.len(), 1);
    // The caret moves on: the block itself gets the closing fence.
    f.page.start_editing(1, 0);
    assert_eq!(f.page.editing_row(), 1);
    assert_eq!(f.count(), 2);
    assert_eq!(f.row(0).view, "code");
    assert_eq!(f.text(), format!("```json\n```\n\n{task}"));
    verify_reload(&mut f);
    // One undo step with the typing: the text before it, with the caret there; redo gives the
    // closed fence.
    f.page.undo();
    assert_eq!(f.text(), format!("Akapit\n\n{task}"));
    assert_eq!(f.page.editing_row(), 0);
    assert_eq!(parse(&f.host.file(PAGE)).reminders.len(), 1);
    f.page.redo();
    assert_eq!(f.text(), format!("```json\n```\n\n{task}"));
    assert_eq!(f.count(), 2);
    assert_eq!(parse(&f.host.file(PAGE)).reminders.len(), 1);

    // A list item: its children would become code. Editing stopped closes it too, with the
    // children kept.
    let mut item = Fixture::new("- a\n  - [ ] dziecko ⏰ 2026-10-22 09:00\n- c\n");
    item.page.start_editing(0, 1);
    item.page.set_edit_text(0, "```py", 5);
    assert!(item.page.save());
    assert_eq!(
        item.host.file(PAGE),
        "- ```py\n  ```\n  - [ ] dziecko ⏰ 2026-10-22 09:00\n- c\n"
    );
    item.page.stop_editing();
    assert_eq!(
        item.text(),
        "- ```py\n  ```\n  - [ ] dziecko ⏰ 2026-10-22 09:00\n- c\n"
    );
    assert_eq!(parse(&item.text()).reminders.len(), 1);
    verify_reload(&mut item);

    // Followed by a sibling only: nothing runs on, the file keeps the line while it is edited;
    // leaving the edited block still closes it.
    let mut sibling = Fixture::new("- a\n- b ⏰ 2026-10-22 09:00\n");
    sibling.page.start_editing(0, 1);
    sibling.page.set_edit_text(0, "~~~", 3);
    assert!(sibling.page.save());
    assert_eq!(sibling.host.file(PAGE), "- ~~~\n- b ⏰ 2026-10-22 09:00\n");
    assert_eq!(parse(&sibling.host.file(PAGE)).reminders.len(), 1);
    sibling.page.start_editing(1, 0);
    assert_eq!(sibling.text(), "- ~~~\n  ~~~\n- b ⏰ 2026-10-22 09:00\n");
    verify_reload(&mut sibling);

    // At the end of the page: typed and left, it is closed; a fence line that came with the file
    // and was only looked at stays as it is.
    let mut last = Fixture::new("Akapit\n");
    last.page.start_editing(0, 6);
    last.page.set_edit_text(0, "```", 3);
    last.page.stop_editing();
    assert_eq!(last.text(), "```\n```\n");
    verify_reload(&mut last);
    let mut file = Fixture::new("Akapit\n\n```js\n");
    file.page.start_editing(1, 2);
    file.page.start_editing(0, 0);
    file.page.stop_editing();
    assert_eq!(file.text(), "Akapit\n\n```js\n");
    assert!(file.page.save());
    assert_eq!(file.host.file(PAGE), "Akapit\n\n```js\n");

    // A task's text that starts with a fence is no fence.
    let mut task_text = Fixture::new("- [ ] a\n- b\n");
    task_text.page.start_editing(0, 1);
    task_text.page.set_edit_text(0, "```js", 5);
    task_text.page.start_editing(1, 0);
    assert_eq!(task_text.text(), "- [ ] ```js\n- b\n");
    for f in [&f, &item, &sibling, &last, &file, &task_text] {
        assert_view_current(f);
    }
}

#[test]
fn lone_fence_compared_and_merged_as_saved() {
    // While "```js" is typed the page's text is compared with the file, merged with an external
    // change and offered to the merge dialog as it is saved: closed.
    let task = "- [ ] zadanie ⏰ 2026-10-22 09:00\n";
    let mut f = Fixture::with_delay(&format!("Akapit\n\n{task}- c\n"), 10000);
    let merged_local = Rc::new(std::cell::RefCell::new(String::new()));
    let seen = merged_local.clone();
    f.page.set_merge_function(Some(Box::new(
        move |_base: &str, local: &str, remote: &str| {
            *seen.borrow_mut() = local.to_owned();
            brulion_app_editor::controller::MergeOutcome {
                text: local.replace("- c\n", "- c zdalnie\n"),
                clean: remote.ends_with("- c zdalnie\n"),
            }
        },
    )));
    f.page.start_editing(0, 6);
    f.page.set_edit_text(0, "```js", 5);
    assert!(f.page.save());
    let saved = format!("```js\n```\n\n{task}- c\n");
    assert_eq!(f.host.file(PAGE), saved);
    assert_eq!(f.page.source_text(), saved);
    // Typed away from the saved text and back: nothing to save.
    f.page.set_edit_text(0, "```jsx", 6);
    assert!(f.page.dirty());
    f.page.set_edit_text(0, "```js", 5);
    assert!(!f.page.dirty());
    // Dirty when the other device's change comes in: merged closed.
    f.page.set_edit_text(0, "```json", 7);
    assert!(f.page.dirty());
    f.external_write(&format!("```js\n```\n\n{task}- c zdalnie\n"));
    assert!(!f.page.conflict());
    assert_eq!(
        *merged_local.borrow(),
        format!("```json\n```\n\n{task}- c\n")
    );
    assert_eq!(f.text(), format!("```json\n```\n\n{task}- c zdalnie\n"));
    assert_eq!(parse(&f.text()).reminders.len(), 1);
    assert!(f.page.save());
    assert_eq!(
        f.host.file(PAGE),
        format!("```json\n```\n\n{task}- c zdalnie\n")
    );
    assert_view_current(&f);
}

#[test]
fn merge_keeps_closing_fence_on_its_line() {
    // Backspace at the start of the block after code written in a text block: the text goes on
    // the line after the closing fence ("```b" closes nothing: the task after it would become code).
    let mut f = Fixture::new("Akapit\n\nb\n\n- [ ] zadanie ⏰ 2026-10-22 09:00\n");
    f.page.start_editing(0, 6);
    f.page.set_edit_text(0, "Akapit\n```js\nkod\n```", 20);
    f.page.start_editing(1, 0);
    let r = f.page.merge_with_previous(1);
    assert_eq!((r.row, r.cursor), (0, 21));
    assert_eq!(f.edit(0), "Akapit\n```js\nkod\n```\nb");
    assert_eq!(f.page.cursor_position(), 21);
    assert_eq!(
        f.text(),
        "Akapit\n```js\nkod\n```\nb\n\n- [ ] zadanie ⏰ 2026-10-22 09:00\n"
    );
    assert_eq!(parse(&f.text()).reminders.len(), 1);
    f.page.undo(); // one step
    assert_eq!(
        f.text(),
        "Akapit\n```js\nkod\n```\n\nb\n\n- [ ] zadanie ⏰ 2026-10-22 09:00\n"
    );
    // Delete at the end of a list item whose code (from the file) ends it.
    let mut item =
        Fixture::new("- a\n  ```\n  kod\n  ```\n- b\n  - [ ] dziecko ⏰ 2026-10-22 09:00\n- c\n");
    item.page.start_editing(0, 13);
    assert_eq!(item.page.merge_next(0).cursor, 14);
    assert_eq!(item.edit(0), "a\n```\nkod\n```\nb");
    assert_eq!(parse(&item.text()).reminders.len(), 1);
    verify_reload(&mut item);
    // Other text joins as before.
    let mut plain = Fixture::new("- a ```\n- b\n");
    plain.page.merge_with_previous(1);
    assert_eq!(plain.text(), "- a ```b\n");
    for f in [&f, &item, &plain] {
        assert_view_current(f);
    }
}

// --- the title row, calculations, rendering ------------------------------------------------------------

#[test]
fn title_row() {
    let mut f = Fixture::new("---\ntags: [a]\n---\n# Strona\n\nTreść\n");
    assert_eq!(f.page.title_row(), 1);
    f.page.take_events();
    f.page.set_body(1, "# Inny tytuł");
    assert_eq!(f.page.title_row(), -1);
    f.page.undo();
    assert_eq!(f.page.title_row(), 1);
    assert!(count_of(&f.page.take_events(), &ControllerEvent::TitleRowChanged) >= 2);
    // Diacritics and case do not matter, a Logseq "- # Title" item counts; a level-2 heading or a
    // heading after other blocks is no title.
    let folded = Fixture::new("# STRONA\n- a\n");
    assert_eq!(folded.page.title_row(), 0);
    let h2 = Fixture::new("---\na: 1\n---\n## Strona\n");
    assert_eq!(h2.page.title_row(), -1);
    let item = Fixture::new("---\na: 1\n---\n- # Strona\n\t- dziecko\n");
    assert_eq!(item.page.title_row(), 1);
    let later = Fixture::new("Wstęp\n\n# Strona\n");
    assert_eq!(later.page.title_row(), -1);
    let mut polish = Fixture::new("# zazolc gesla\n- treść\n");
    assert_eq!(polish.page.title_row(), -1);
    polish.page.follow_rename(PAGE, "Notatki/Zażółć gęślą.md"); // diacritics folded
    assert_eq!(polish.page.title_row(), 0);
    // While zoomed there is no title row.
    let mut zoom = Fixture::new("---\na: 1\n---\n# Strona\n- rodzic\n\t- dziecko\n");
    assert_eq!(zoom.page.title_row(), 1);
    zoom.page.zoom_into(2);
    assert_eq!(zoom.page.title_row(), -1);
    zoom.page.zoom_out();
    assert_eq!(zoom.page.title_row(), 1);
}

#[test]
fn calc_results_follow_edits() {
    let mut f = Fixture::new("```calc\na = 2\nb = a * 3\n```\n\n```calc\nb + 1\n```\n");
    assert_eq!(f.row(1).calc_results[0].value, "7");
    f.page.set_edit_text(0, "a = 5\nb = a * 3", 5);
    assert_eq!(f.row(0).calc_results[1].value, "15");
    assert_eq!(f.row(1).calc_results[0].value, "16");
    assert_eq!(
        f.text(),
        "```calc\na = 5\nb = a * 3\n```\n\n```calc\nb + 1\n```\n"
    );
    assert_view_current(&f);
}

/// Code that the note's file leaves open in an item is closed there by a line of the note, not of
/// the row, once the item has a child: a copy of the rows has that line, and what comes in place
/// of the row comes in place of it too.
#[test]
fn the_line_that_closes_an_items_code_goes_with_its_row() {
    let mut f = Fixture::new("- ```js\n  let ż = 1;\n- Ryba\n- Pies\n");
    f.page.indent(1);
    let rows = "- ```js\n  let ż = 1;\n  ```\n\t- Ryba";
    assert_eq!(f.text(), format!("{rows}\n- Pies\n"));
    assert_eq!(
        f.model().document().block_source(0),
        "- ```js\n  let ż = 1;"
    );
    assert_eq!(f.page.vim_rows_markdown(0, 1), rows);
    assert_view_current(&f);

    f.page.set_edit_text(0, "", 0);
    assert_eq!(f.text(), "- ```js\n\n  ```\n\t- Ryba\n- Pies\n");
    assert_eq!(f.page.insert_markdown(0, "- nowy ą"), 0);
    assert_eq!(f.text(), "- nowy ą\n\t- Ryba\n- Pies\n");
    assert_view_current(&f);
}

#[test]
fn raw_html_is_never_rendered() {
    // Notes come from anywhere: markup in a note is shown as text, never interpreted by Text.
    let evil = "<img src=\"https://tracker.example/p.png\"> <b>pogrubione</b> <a href=\"javascript:alert(1)\">x</a>";
    for content in [
        format!("- {evil}\n"),
        format!("- [ ] {evil}\n"),
        format!("{evil}\n"),
        format!("# {evil}\n"),
        format!("- ## {evil}\n  druga linia {evil}\n"),
        format!("> {evil}\n"),
        format!("> [!warning] {evil}\n> {evil}\n"),
        format!("<div>\n{evil}\n</div>\n"),
        "- [<img src=x onerror=alert(1)>](https://example.com) [[<b>strona</b>]]\n".to_owned(),
    ] {
        let f = Fixture::new(&content);
        for r in 0..f.count() {
            let html = f.row(r).html;
            let lower = html.to_lowercase();
            assert!(!lower.contains("<img"), "{html}");
            assert!(!html.contains("<b>pogrubione"), "{html}");
            assert!(!lower.contains("<div"), "{html}");
            assert!(
                !lower.contains("javascript:") || html.contains("&lt;a href=&quot;javascript:"),
                "{html}"
            );
            assert!(
                !html.contains("onerror=alert") || html.contains("&lt;img"),
                "{html}"
            );
        }
    }
}

/// `cursorsNeverSplitSurrogatePairs`: positions inside a character (a stale position after the
/// text changed, a computed one) never cut it — here every byte inside the emoji's four.
#[test]
fn cursors_never_split_surrogate_pairs() {
    let content = "- a😀b\n- 📅 jutro\n";
    let mut f = Fixture::new(content);
    assert_eq!(f.edit(0), "a😀b");
    for inside in [2, 3, 4] {
        f.page.split(0, inside); // inside the emoji
        assert!(
            f.text() == "- a😀\n- b\n- 📅 jutro\n" || f.text() == "- a\n- 😀b\n- 📅 jutro\n",
            "{}",
            f.text()
        );
        f.page.undo();
        assert_eq!(f.text(), content);
        f.page.replace_range(0, inside, inside, "X");
        assert!(
            f.text().starts_with("- a😀X") || f.text().starts_with("- aX😀"),
            "{}",
            f.text()
        );
        f.page.undo();
        f.page.insert_token(1, inside - 1, "⏰ 2026-10-16 09:00");
        assert!(f.text().contains("📅"), "{}", f.text());
        f.page.undo();
        assert_eq!(f.text(), content);
        f.page.paste_text(0, inside, inside, "x\ny");
        assert!(f.text().contains("😀"), "{}", f.text());
        f.page.undo();
        assert_eq!(f.text(), content);
        f.page.start_editing(0, inside);
        let c = f.page.cursor_position();
        assert!(c == 1 || c == 5, "{c}");
    }
    // Every row's text is valid (Rust strings are: they would not split otherwise).
    for r in 0..f.count() {
        assert!(std::str::from_utf8(f.edit(r).as_bytes()).is_ok());
    }
    assert_view_current(&f);
}

#[test]
fn tracked_blocks_follow_changes() {
    // A dialog opened for a block acts on that block even when the page changed meanwhile.
    let mut f = Fixture::with_delay("- a\n- b ąę\n- c\n", 10000);
    let handle = f.page.track_block(1);
    assert!(handle > 0);
    assert_eq!(f.page.tracked_row(handle), 1);
    f.external_write("- nowy z telefonu\n- a\n- b ąę\n- c\n"); // reload (not dirty)
    assert_eq!(f.page.tracked_row(handle), 2);
    f.page.split(0, -1);
    assert_eq!(f.page.tracked_row(handle), 3);
    f.page.undo();
    assert_eq!(f.page.tracked_row(handle), 2);
    // Undo and redo of a change to the tracked block keep it: the same block.
    f.page
        .set_edit_text(2, "b ąę zmienione", "b ąę zmienione".len() as isize);
    assert_eq!(f.page.tracked_row(handle), 2);
    f.page.undo();
    assert_eq!(f.page.tracked_row(handle), 2);
    assert_eq!(f.edit(2), "b ąę");
    f.page.redo();
    assert_eq!(f.page.tracked_row(handle), 2);
    f.page.undo();
    assert!(f.page.save());
    f.external_write("- nowy z telefonu\n- a\n- c\n"); // the block is gone
    assert_eq!(f.page.tracked_row(handle), -1);
    let other = f.page.track_block(2);
    assert_eq!(f.page.tracked_row(other), 2);
    f.page.set_path("Inna.md");
    assert_eq!(f.page.tracked_row(other), -1);
    f.page.untrack(other);
    assert_eq!(f.page.tracked_row(other), -1);
    assert_eq!(f.page.track_block(99), 0);
}

// --- what undo and typing cost ------------------------------------------------------------------------

#[test]
fn undo_stores_changes_not_pages() {
    // Every undo step used to keep two copies of the whole page: on a long page a few hundred
    // commands held hundreds of megabytes. Steps store the change.
    let mut content = String::new();
    for i in 0..3000 {
        content += &format!("- Blok numer {i} z tekstem zażółć gęślą jaźń\n");
    }
    let mut f = Fixture::without_tester(&content, 100000);
    for k in 0..60 {
        f.page.start_editing(k * 10, -1);
        f.page.split(k * 10, -1);
        let t = format!("nowy {k}");
        f.page.set_edit_text(k * 10 + 1, &t, 6);
    }
    assert!(f.page.can_undo());
    let held = f.page.undo_history_size();
    assert!(
        held < content.len() / 4,
        "the undo history holds {held} bytes for a {} byte page",
        content.len()
    );
    while f.page.can_undo() {
        f.page.undo();
    }
    assert_eq!(f.text(), content);
    while f.page.can_redo() {
        f.page.redo();
    }
    assert!(f.text().contains("- nowy 59\n"));
    assert_eq!(f.count(), 3000 + 60);
}

#[test]
fn large_page_touches_one_row() {
    // 5000 blocks (with calc and table blocks and inline calculations that depend on the page):
    // typing in one block changes only that row — no resets, no inserts/removes, no dataChanged
    // for other rows.
    let mut content = "# Dziennik budowy\n\n".to_owned();
    for i in 0..5000 {
        if i % 1000 == 500 {
            content += &format!("- ```calc\n  cena = {i} zł\n  cena * 2\n  ```\n");
        } else if i % 1000 == 700 {
            content += "- Koszt `= cena * 3` łącznie #budowa\n";
        } else {
            content += &format!(
                "- Wpis {i}: zażółć gęślą jaźń [[Strona {}]] #tag{} 📅 2026-10-{}\n",
                i % 50,
                i % 7,
                10 + i % 18
            );
        }
    }
    let mut f = Fixture::without_tester(&content, 100000);
    let row = 2500usize;
    assert!(f.edit(row).starts_with("Wpis"));
    f.page.start_editing(row as isize, -1);
    f.clear_model_events();
    let mut text = f.edit(row);
    let letters: Vec<char> = "ąćęłńóśźż".chars().collect();
    for k in 0..50 {
        text.push(letters[k % 9]);
        f.page
            .set_edit_text(row as isize, &text, text.len() as isize);
    }
    for e in f.model_events() {
        match e {
            ModelEvent::Changed { first, last, .. } => assert_eq!((first, last), (row, row)),
            ModelEvent::Reset | ModelEvent::Inserted { .. } | ModelEvent::Removed { .. } => {
                panic!("{e:?}")
            }
            _ => {}
        }
    }
    f.page.split(row as isize, -1);
    f.page.indent(row as isize + 1);
    let edited = f.uid(row);
    let inserted = |events: &[ModelEvent]| {
        events
            .iter()
            .filter(|e| matches!(e, ModelEvent::Inserted { .. }))
            .count()
    };
    assert_eq!(inserted(&f.model_events()), 1); // the block Enter made
    f.page.undo();
    f.page.undo();
    // Undo keeps the rows of the blocks it changes: only the block Enter made goes.
    let events = f.model_events();
    assert_eq!(inserted(&events), 0);
    let removed: Vec<usize> = events
        .iter()
        .filter_map(|e| match e {
            ModelEvent::Removed { first, .. } => Some(*first),
            _ => None,
        })
        .collect();
    assert_eq!(removed, [row + 1]);
    assert_eq!(f.uid(row), edited);
    // (The rows below learn their new file lines, the calculations their results.)
    use brulion_app_editor::model::Role;
    for e in &events {
        if let ModelEvent::Changed { first, last, roles } = *e {
            let own = roles.is_all()
                || roles
                    .roles()
                    .iter()
                    .any(|r| !matches!(r, Role::Line | Role::CalcResults | Role::Html));
            if own {
                assert!(first >= row && last <= row + 1, "{e:?}");
            }
        }
    }
    f.page.undo();
    assert_eq!(f.text(), content);
    assert!(!f.model_events().contains(&ModelEvent::Reset));

    // Undo and redo cost about what the command costs (they used to read the whole page again):
    // medians of five, compared as a ratio.
    let (mut splits, mut undos, mut redos) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..5 {
        let t = std::time::Instant::now();
        f.page.split(row as isize, -1);
        splits.push(t.elapsed());
        let t = std::time::Instant::now();
        f.page.undo();
        undos.push(t.elapsed());
        let t = std::time::Instant::now();
        f.page.redo();
        redos.push(t.elapsed());
        f.page.undo();
    }
    assert_eq!(f.text(), content);
    let median = |mut v: Vec<std::time::Duration>| {
        v.sort();
        v[v.len() / 2]
    };
    let enter = median(splits);
    let slack = std::time::Duration::from_millis(2);
    assert!(
        median(undos) <= 3 * enter + slack,
        "undo costs much more than the command"
    );
    assert!(
        median(redos) <= 3 * enter + slack,
        "redo costs much more than the command"
    );
    assert!(!f.model_events().contains(&ModelEvent::Reset));
}

#[test]
fn typing_after_a_far_change_is_a_step_of_its_own() {
    // A keystroke that also changed a block far away (typing at the top of a page renumbers a
    // loose ordered list at its end) is a step of its own: typing on merges into the next one, so
    // a keystroke costs its block, not the blocks in between.
    let mut filler = String::new();
    for i in 0..300 {
        filler += &format!("Akapit {i} zażółć\n\n");
    }
    let content = format!("Początek\n\n{filler}1. jeden\n2. dwa\n\n1. trzy\n");
    let mut f = Fixture::without_tester(&content, 100000);
    f.page.start_editing(0, -1);
    f.page
        .set_edit_text(0, "Początekx", "Początekx".len() as isize);
    let first = f.text();
    assert!(first.ends_with("\n\n3. trzy\n"));
    for t in ["Początekxy", "Początekxyż"] {
        f.page.set_edit_text(0, t, t.len() as isize);
    }
    assert!(
        f.page.undo_history_size() < 100,
        "{}",
        f.page.undo_history_size()
    );
    f.page.undo();
    assert_eq!(f.text(), first);
    f.page.undo();
    assert_eq!(f.text(), content);
    assert!(!f.page.can_undo());
    f.page.redo();
    f.page.redo();
    assert!(f.text().starts_with("Początekxyż\n"));
    assert!(f.text().ends_with("\n\n3. trzy\n"));
}

#[test]
fn external_reload_keeps_uids_of_kept_blocks() {
    // Another device changed one block: the others stay the same blocks (rows, folds, tracked).
    let mut f = Fixture::with_delay("- a\n\t- a1\n- b ąę\n- c\n", 10000);
    let a = f.uid(0);
    let c = f.uid(3);
    let handle = f.page.track_block(3);
    f.page.set_folded(0, true);
    f.clear_model_events();
    f.external_write("- a\n\t- a1\n- b zmienione na telefonie\n- c\n");
    assert_eq!(f.text(), "- a\n\t- a1\n- b zmienione na telefonie\n- c\n");
    assert_eq!(f.uid(0), a);
    assert_eq!(f.uid(3), c);
    assert_eq!(f.page.tracked_row(handle), 3);
    assert!(f.row(0).collapsed);
    let removed: Vec<usize> = f
        .model_events()
        .iter()
        .filter_map(|e| match e {
            ModelEvent::Removed { first, .. } => Some(*first),
            _ => None,
        })
        .collect();
    assert_eq!(removed, [2]); // the changed block only
    assert_view_current(&f);
}
