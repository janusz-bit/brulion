//! `tst_editor_readonly.cpp`: reading mode — `set_read_only(true)` refuses every edit (no block
//! is edited, nothing changes the page's text or its file, every refusal says so with
//! `EditRefused`), while reading goes on: selecting blocks, folding, zooming, and changes from
//! outside reloading the page. Turning it on keeps what was being written.
//!
//! Not ported (the commands are not in the Rust controller yet): the `editsRefused` rows
//! toggleTaskClock, setHighlight, pasteText, ensureBlockRef, setReminder, setDateToken,
//! setRecurrence, shiftDateToken, applyTokenAction, taskLink, setTableCell, addTableRow,
//! addTableColumn, removeTableRow, moveTableRow, setTableColumnAlign, sortTable, setPageProperty,
//! addPageListItem, removePageListItem, setPageIcon, setPageCover, deleteSelection, cutSelection,
//! pasteOverSelection, indentSelection, moveSelectionDown, setSelectionTaskStatus,
//! cycleSelectionTasks, replaceTextRanges, setTaskStatusAt, toggleTaskAt, downloadWebPictures;
//! `readingWorks`' copySelection, linkText and copyLink; `drawingOpensAsPicture` (openDrawing).

mod common;

use std::rc::Rc;

use brulion_app_editor::controller::{ControllerEvent as E, PageController};
use brulion_app_editor::fake_host::FakeEditorHost;
use common::{Spy, as_host, pump};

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

const EDITS: [&str; 30] = [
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
    "deleteBlock",
    "insertBlockAfter",
    "insertMarkdown",
    "appendEmptyBlock",
    "startNewPage",
    "insertToken",
    "replaceRange",
    "setMode",
    "toggleMode",
    "sourceMode",
    "setSourceText",
    "undo",
    "redo",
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
        let mut spy = Spy::new(&mut f.page);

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
            "setMode" => assert!(!f.page.set_mode("document")),
            "toggleMode" => assert!(!f.page.toggle_mode()),
            "sourceMode" => {
                f.page.set_source_mode(true);
                assert!(!f.page.source_mode());
            }
            "setSourceText" => f.page.set_source_text("- całkiem inny tekst\n"),
            "undo" => f.page.undo(),
            "redo" => f.page.redo(),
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

// Reading goes on: the selection, folds, zoom (copying the selection and links: not ported).
#[test]
fn reading_works() {
    let mut f = Fixture::new(CONTENT);
    f.page.set_read_only(true);
    let task = f.row_with("Zadanie");
    let text = f.page.text();
    let mut spy = Spy::new(&mut f.page);

    f.page.select_range(task, task);
    assert!(f.page.selection_count() >= 1);
    f.page.clear_selection();

    f.page.toggle_fold(task);
    assert!(f.page.blocks().is_collapsed(task as usize));
    f.page.toggle_fold(task);
    assert!(!f.page.blocks().is_collapsed(task as usize));
    f.page.zoom_into(task);
    assert_eq!(f.page.zoom_block(), task);
    f.page.zoom_out();
    assert_eq!(f.page.zoom_block(), -1);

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
