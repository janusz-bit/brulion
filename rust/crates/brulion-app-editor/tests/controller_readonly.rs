//! `tst_editor_readonly.cpp`: reading mode — `set_read_only(true)` refuses every edit (no block
//! is edited, nothing changes the page's text or its file, every refusal says so with
//! `EditRefused`), while reading goes on: selecting blocks, folding, zooming, and changes from
//! outside reloading the page. Turning it on keeps what was being written.
//!
//! Every row of `editsRefused`, `readingWorks`, `externalChangesReload`,
//! `switchingKeepsWhatWasWritten` and `drawingOpensAsPicture`. Positions the C++ takes from
//! `indexOf` in UTF-16 are byte offsets here (the same token).

mod common;

use std::rc::Rc;

use brulion_app_editor::clipboard::{Clipboard, ClipboardMode};
use brulion_app_editor::controller::{ControllerEvent as E, PageController};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_markdown::Value;
use common::{Spy, as_host, clipboard_text, install_clipboard, pump};

const PAGE: &str = "Notatki/Czytanie.md";
const OTHER: &str = "Notatki/Inna.md";
const CONTENT: &str = "---\ntags: [praca]\n---\n\
                       - [ ] Zadanie źdźbło 📅 2026-10-20\n\
                       \x20 - dziecko ąę\n\
                       - Akapit z przypomnieniem ⏰ 2026-10-16 09:00\n\
                       - blok z id ^abc123\n\
                       - ostatni ł\n\
                       \n\
                       | Pozycja | Cena |\n|:--|--:|\n| Żółta farba | 40 |\n| Łata | 89 |\n";

struct Fixture {
    host: Rc<FakeEditorHost>,
    page: PageController,
}

impl Fixture {
    fn new(content: &str) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(PAGE, content);
        host.set_file(OTHER, "- [ ] cudze zadanie\n");
        let mut page = PageController::new();
        page.set_now("2026-10-15 10:00");
        page.set_save_delay(0);
        page.set_host(as_host(&host));
        page.set_path(PAGE);
        Fixture { host, page }
    }

    fn edit(&self, row: usize) -> String {
        self.page.blocks().edit_text_at(row)
    }

    /// The first row whose edit text contains `text` (-1: none).
    fn row_with(&self, text: &str) -> isize {
        (0..self.page.blocks().count())
            .find(|&r| self.edit(r).contains(text))
            .map_or(-1, |r| r as isize)
    }

    fn row_of_view(&self, view: &str) -> isize {
        (0..self.page.blocks().count())
            .find(|&r| self.page.blocks().view_at(r) == view)
            .map_or(-1, |r| r as isize)
    }
}

fn refused(e: &E) -> bool {
    matches!(e, E::EditRefused)
}

const EDITS: [&str; 63] = [
    "startEditing",
    "setEditingRow",
    "setBody",
    "setEditText",
    "split",
    "mergeWithPrevious",
    "mergeNext",
    "toggleList",
    "leaveList",
    "indent",
    "outdent",
    "moveUp",
    "moveDown",
    "toggleTask",
    "cycleTask",
    "setTaskStatus",
    "removeTaskMarker",
    "toggleTaskClock",
    "deleteBlock",
    "insertBlockAfter",
    "insertMarkdown",
    "appendEmptyBlock",
    "startNewPage",
    "insertToken",
    "replaceRange",
    "setHighlight",
    "pasteText",
    "ensureBlockRef",
    "setReminder",
    "setDateToken",
    "setRecurrence",
    "shiftDateToken",
    "applyTokenAction",
    "taskLink",
    "setTableCell",
    "addTableRow",
    "addTableColumn",
    "removeTableRow",
    "moveTableRow",
    "setTableColumnAlign",
    "sortTable",
    "setPageProperty",
    "addPageListItem",
    "removePageListItem",
    "setPageIcon",
    "setPageCover",
    "setMode",
    "toggleMode",
    "sourceMode",
    "setSourceText",
    "deleteSelection",
    "cutSelection",
    "pasteOverSelection",
    "indentSelection",
    "moveSelectionDown",
    "setSelectionTaskStatus",
    "cycleSelectionTasks",
    "undo",
    "redo",
    "replaceTextRanges",
    "setTaskStatusAt",
    "toggleTaskAt",
    "downloadWebPictures",
];

// Every edit refused: the text, the file and the history stay as they were, and each refusal
// says so (EditRefused).
#[test]
fn edits_refused() {
    assert!(CONTENT.contains("| Łata |")); // (the table the edits below aim at)
    assert!(CONTENT.contains("\n  - dziecko ąę\n"));
    for edit in EDITS {
        let mut f = Fixture::new(CONTENT);
        let task = f.row_with("Zadanie");
        let child = f.row_with("dziecko");
        let reminder = f.row_with("przypomnieniem");
        let last = f.row_with("ostatni");
        let table = f.row_of_view("table");
        assert!(task >= 0 && child > task && reminder > child && last > reminder && table > last);
        // An undo step and a redo step to refuse (made before reading mode).
        f.page.set_body(last, "ostatni łabędź");
        f.page.set_body(last, "ostatni łoś");
        f.page.undo();
        assert!(f.page.can_undo() && f.page.can_redo());
        f.page.select_range(child, reminder);

        let mut spy = Spy::new(&mut f.page);
        f.page.set_read_only(true);
        assert_eq!(
            spy.count(&mut f.page, |e| matches!(e, E::ReadOnlyChanged)),
            1
        );
        assert!(f.page.read_only());
        let text = f.page.text();
        let file = f.host.file(PAGE);
        let other = f.host.file(OTHER);
        let writes = f.host.write_count();
        let board = install_clipboard();
        board.set_text("- wklejony ż\n", ClipboardMode::Clipboard);
        let mut spy = Spy::new(&mut f.page);
        let other_line = 0;

        match edit {
            "startEditing" => f.page.start_editing(last, 0),
            "setEditingRow" => f.page.set_editing_row(last),
            "setBody" => f.page.set_body(last, "zmieniony"),
            "setEditText" => f.page.set_edit_text(last, "zmieniony", 3),
            "split" => assert!(!f.page.split(last, 3).ok()),
            "mergeWithPrevious" => assert!(!f.page.merge_with_previous(last).ok()),
            "mergeNext" => assert!(!f.page.merge_next(reminder).ok()),
            "toggleList" => assert!(!f.page.toggle_list(last).ok()),
            "leaveList" => assert!(!f.page.leave_list(last).ok()),
            "indent" => assert!(!f.page.indent(last)),
            "outdent" => assert!(!f.page.outdent(child)),
            "moveUp" => assert!(!f.page.move_up(last)),
            "moveDown" => assert!(!f.page.move_down(task)),
            "toggleTask" => f.page.toggle_task(task),
            "cycleTask" => f.page.cycle_task(task),
            "setTaskStatus" => f.page.set_task_status(task, "done"),
            "removeTaskMarker" => f.page.remove_task_marker(task),
            "toggleTaskClock" => assert!(!f.page.toggle_task_clock(task)),
            "deleteBlock" => assert_eq!(f.page.delete_block(last), -1),
            "insertBlockAfter" => assert_eq!(f.page.insert_block_after(last, "nowy"), -1),
            "insertMarkdown" => assert_eq!(f.page.insert_markdown(last, "- wstawiony\n"), -1),
            "appendEmptyBlock" => assert_eq!(f.page.append_empty_block(), -1),
            "startNewPage" => assert_eq!(f.page.start_new_page(""), -1),
            "insertToken" => {
                f.page.insert_token(last, 0, "📅 2026-10-30");
            }
            "replaceRange" => {
                f.page.replace_range(last, 0, 3, "x");
            }
            "setHighlight" => {
                let r = f.page.set_highlight(last, 0, 3, "red");
                assert_eq!(r.reason, "readingMode"); // the C++'s `ok: false`
                assert!(!r.changed);
            }
            "pasteText" => {
                f.page.paste_text(last, 0, 0, "a\nb");
            }
            "ensureBlockRef" => assert_eq!(f.page.ensure_block_ref(last), ""),
            "setReminder" => f
                .page
                .set_reminder(last, "2026-10-16 18:00", false, "", -1, -1),
            "setDateToken" => f.page.set_date_token(task, "due", "2026-10-21"),
            "setRecurrence" => f.page.set_recurrence(task, "every day"),
            "shiftDateToken" => {
                let body = f.edit(task as usize);
                let from = body.find("📅").unwrap() as isize;
                f.page
                    .shift_date_token_at(task, from, body.len() as isize, 1, 0);
            }
            "applyTokenAction" => {
                let body = f.edit(reminder as usize);
                let from = body.find("⏰").unwrap() as isize;
                assert!(!f.page.apply_token_action(
                    reminder,
                    from,
                    body.len() as isize,
                    "remove",
                    &Value::Null,
                    &Value::Null
                ));
            }
            "taskLink" => {
                f.page.activate_link(task, &format!("task:{task}"), false);
            }
            "setTableCell" => f.page.set_table_cell(table, 0, 1, "41", false),
            "addTableRow" => f.page.add_table_row(table),
            "addTableColumn" => f.page.add_table_column(table),
            "removeTableRow" => f.page.remove_table_row(table, 0),
            "moveTableRow" => f.page.move_table_row(table, 0, 1),
            "setTableColumnAlign" => f.page.set_table_column_align(table, 0, "center"),
            "sortTable" => assert!(!f.page.sort_table(table, 1, true)),
            "setPageProperty" => assert!(
                !f.page
                    .set_page_property("", "status", &Value::String("w toku".into()), "text")
                    .ok
            ),
            "addPageListItem" => assert!(!f.page.add_page_list_item("tags", "dom").ok),
            "removePageListItem" => assert!(!f.page.remove_page_list_item("tags", "praca").ok),
            "setPageIcon" => assert!(!f.page.set_page_icon("emoji", "📚").ok),
            "setPageCover" => assert!(!f.page.set_page_cover("assets/okładka.png").ok),
            "setMode" => assert!(!f.page.set_mode("document")),
            "toggleMode" => assert!(!f.page.toggle_mode()),
            "sourceMode" => {
                f.page.set_source_mode(true);
                assert!(!f.page.source_mode());
            }
            "setSourceText" => f.page.set_source_text("- całkiem inny tekst\n"),
            "deleteSelection" => assert_eq!(f.page.delete_selection(), -1),
            "cutSelection" => assert!(!f.page.cut_selection().ok),
            "pasteOverSelection" => {
                assert_eq!(f.page.paste_over_selection().row, -1)
            }
            "indentSelection" => assert!(!f.page.indent_selection()),
            "moveSelectionDown" => assert!(!f.page.move_selection_down()),
            "setSelectionTaskStatus" => f.page.set_selection_task_status("done"),
            "cycleSelectionTasks" => f.page.cycle_selection_tasks(),
            "undo" => f.page.undo(),
            "redo" => f.page.redo(),
            "replaceTextRanges" => assert!(
                !f.page
                    .replace_text_ranges(std::slice::from_ref(&(0..3)), "x")
            ),
            "setTaskStatusAt" => assert!(!f.page.set_task_status_at(OTHER, other_line, "done")),
            "toggleTaskAt" => assert!(!f.page.toggle_task_at(OTHER, other_line, "todo")),
            "downloadWebPictures" => assert_eq!(f.page.download_web_pictures(""), -1),
            _ => unreachable!(),
        }

        assert_eq!(f.page.text(), text, "{edit}");
        assert_eq!(f.host.file(PAGE), file, "{edit}");
        assert_eq!(f.host.file(OTHER), other, "{edit}");
        assert_eq!(f.host.write_count(), writes, "{edit}");
        assert_eq!(f.page.editing_row(), -1, "{edit}");
        assert!(f.page.can_undo() && f.page.can_redo(), "{edit}");
        assert!(!f.page.dirty(), "{edit}");
        assert!(spy.count(&mut f.page, refused) >= 1, "{edit}");
    }
}

// Reading goes on: the selection, copying it, folds, zoom, links to what has an id already;
// a link that would add an id is refused with its own reason, and nothing is written.
#[test]
fn reading_works() {
    let mut f = Fixture::new(CONTENT);
    let _board = install_clipboard();
    f.page.set_read_only(true);
    let task = f.row_with("Zadanie");
    let with_id = f.row_with("blok z id");
    let last = f.row_with("ostatni");
    let text = f.page.text();
    let mut spy = Spy::new(&mut f.page);

    f.page.select_range(task, task);
    assert!(f.page.selection_count() >= 1);
    assert!(f.page.copy_selection(true).ok);
    assert!(clipboard_text().contains("dziecko ąę"));
    f.page.clear_selection();

    f.page.toggle_fold(task);
    assert!(f.page.blocks().is_collapsed(task as usize));
    f.page.toggle_fold(task);
    assert!(!f.page.blocks().is_collapsed(task as usize));
    f.page.zoom_into(task);
    assert_eq!(f.page.zoom_block(), task);
    f.page.zoom_out();
    assert_eq!(f.page.zoom_block(), -1);

    let link = f.page.link_text(with_id, "blockRef");
    assert!(link.ok);
    assert_eq!(link.text, "((abc123))");
    let needs_id = f.page.link_text(last, "blockRef");
    assert!(!needs_id.ok);
    assert_eq!(needs_id.reason, "readingMode");
    assert!(f.page.copy_link(-1, "page").ok);

    assert_eq!(f.page.text(), text);
    assert_eq!(spy.count(&mut f.page, refused), 0);
    assert!(!f.page.can_undo());
}

// A change from outside (sync, another device) still reloads a page being read.
#[test]
fn external_changes_reload() {
    let mut f = Fixture::new("- a\n- b\n");
    f.page.set_read_only(true);
    let mut spy = Spy::new(&mut f.page);
    f.host
        .external_write(PAGE, "- a\n- b zmienione przez Syncthing ż\n");
    pump(&f.host, &mut f.page);
    assert_eq!(f.page.text(), "- a\n- b zmienione przez Syncthing ż\n");
    assert_eq!(
        spy.count(&mut f.page, |e| matches!(e, E::ExternallyChanged(_))),
        1
    );
    assert!(!f.page.dirty());
}

// Turning it on ends the editing and keeps what was typed; source mode's text is applied first.
// Off again, editing works as before.
#[test]
fn switching_keeps_what_was_written() {
    let mut f = Fixture::new("- a\n- b\n");
    f.page.start_editing(1, 1);
    f.page.set_edit_text(1, "bąk", "bąk".len() as isize);
    assert_eq!(f.page.editing_row(), 1);
    f.page.set_read_only(true);
    assert_eq!(f.page.editing_row(), -1);
    assert_eq!(f.page.text(), "- a\n- bąk\n");
    assert_eq!(f.host.file(PAGE), "- a\n- bąk\n");

    f.page.set_read_only(false);
    f.page.set_source_mode(true);
    f.page.set_source_text("- a\n- bąk\n- źródło\n");
    f.page.set_read_only(true);
    assert!(!f.page.source_mode());
    assert_eq!(f.page.text(), "- a\n- bąk\n- źródło\n");
    assert_eq!(f.host.file(PAGE), "- a\n- bąk\n- źródło\n");

    f.page.set_read_only(false);
    f.page.start_editing(0, 0);
    assert_eq!(f.page.editing_row(), 0);
    f.page.set_edit_text(0, "aż", "aż".len() as isize);
    assert_eq!(f.host.file(PAGE), "- aż\n- bąk\n- źródło\n");
}

// A drawing opens as a picture while reading (the drawing view edits it).
#[test]
fn drawing_opens_as_picture() {
    let mut f = Fixture::new("- ![[assets/szkic.svg]]\n");
    let view = |f: &Fixture, key: &str| match f
        .host
        .last_route()
        .map(|r| r.0)
        .unwrap_or_default()
        .get(key)
    {
        Some(Value::String(v)) => v.clone(),
        _ => String::new(),
    };
    f.page.open_drawing("assets/szkic.svg");
    assert_eq!(view(&f, "view"), "drawing");
    f.page.set_read_only(true);
    f.page.open_drawing("assets/szkic.svg");
    assert_eq!(view(&f, "view"), "page");
    assert_eq!(view(&f, "path"), "assets/szkic.svg");
}
