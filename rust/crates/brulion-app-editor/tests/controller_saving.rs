//! `tst_editor_controller.cpp`'s saving, background saves, external changes, conflicts, renames,
//! removed files and source mode, ported test by test (the C++ functions' names in snake_case).
//!
//! Where the C++ test waited for a timer (`QTRY_*`, `qWait`), the test fires it
//! (`fire_save_timer`, `fire_retry_timer`, `run_queued`); the host's signals are handed to the
//! page with `pump` where the C++ delivered them (at once). "Destroyed" is `close()`, the app
//! leaving the front `suspend()`, quitting `quit()`.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use brulion_app_editor::blocktext::completion_trigger_at;
use brulion_app_editor::controller::completion::CompletionItem;
use brulion_app_editor::controller::{
    ControllerEvent as E, MergeFunction, MergeOutcome, PageController,
};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::{
    BlockSuggestion, EditorHost, HostEvent, PageSuggestion, TagSuggestion, TemplateInfo, ValueMap,
};
use brulion_app_editor::model::ModelEvent;
use common::{Fixture, NOW, PAGE, Spy, as_host, merge3, pump, u8at};

fn saved(e: &E) -> bool {
    matches!(e, E::Saved)
}
fn save_failed(e: &E) -> bool {
    matches!(e, E::SaveFailed)
}
fn externally_changed(e: &E) -> bool {
    matches!(e, E::ExternallyChanged(_))
}
fn exists_changed(e: &E) -> bool {
    matches!(e, E::ExistsChanged)
}
fn file_removed(e: &E) -> bool {
    matches!(e, E::FileRemoved)
}

/// The test merge of several C++ tests: the remote appended `line` to the base → local + it.
fn append_merge(line: &'static str) -> MergeFunction {
    Box::new(move |base: &str, local: &str, remote: &str| {
        if remote == format!("{base}{line}") {
            MergeOutcome {
                text: format!("{local}{line}"),
                clean: true,
            }
        } else {
            MergeOutcome {
                text: local.to_owned(),
                clean: false,
            }
        }
    })
}

fn never_merges() -> MergeFunction {
    Box::new(|_: &str, local: &str, _: &str| MergeOutcome {
        text: local.to_owned(),
        clean: false,
    })
}

/// The conflict copies among the host's files.
fn conflict_copies(host: &FakeEditorHost) -> Vec<String> {
    host.files()
        .into_iter()
        .filter(|p| p.contains(".conflict-"))
        .collect()
}

/// A bare page on `host` (no fixture), saving at once.
fn bare_page(host: &Rc<FakeEditorHost>, save_delay: u32) -> PageController {
    let mut page = PageController::new();
    page.set_now(NOW);
    page.set_save_delay(save_delay);
    page.set_host(as_host(host));
    page
}

// --- saving ------------------------------------------------------------------------------------

#[test]
fn debounced_save() {
    let mut f = Fixture::with_delay("- a\n", 60);
    let mut spy = Spy::new(&mut f.page);
    f.page.set_edit_text(0, "ab", 2);
    f.page.set_edit_text(0, "abc", 3);
    assert!(f.page.dirty());
    assert_eq!(f.host.write_count(), 0);
    assert!(f.page.save_timer_active());
    f.page.fire_save_timer();
    f.pump();
    assert_eq!(f.host.write_count(), 1);
    assert_eq!(f.host.file(PAGE), "- abc\n");
    assert!(!f.page.dirty());
    assert_eq!(spy.count(&mut f.page, saved), 1);
    // save() flushes at once.
    f.page.set_edit_text(0, "abcd", 4);
    assert!(f.page.save());
    assert_eq!(f.host.write_count(), 2);
    // (qWait(100): no timer left to write again.)
    assert!(!f.page.save_timer_active());
    f.page.fire_save_timer();
    assert_eq!(f.host.write_count(), 2);
    // Undo back to the saved text is not dirty.
    f.page.cycle_task(0);
    assert!(f.page.dirty());
    f.page.undo();
    assert!(!f.page.dirty());
}

#[test]
fn failed_save_stays_dirty() {
    let mut f = Fixture::new("- a\n");
    let mut spy = Spy::new(&mut f.page);
    f.host.set_fail_writes(true);
    f.page.set_edit_text(0, "b", 1);
    assert_eq!(spy.count(&mut f.page, save_failed), 1);
    assert!(f.page.dirty());
    f.host.set_fail_writes(false);
    assert!(f.page.save());
    assert!(!f.page.dirty());
    assert_eq!(f.host.file(PAGE), "- b\n");
}

#[test]
fn new_page_is_created_by_content() {
    let host = Rc::new(FakeEditorHost::new());
    let mut page = PageController::new();
    page.set_save_delay(0);
    page.set_host(as_host(&host));
    page.set_path("Nowa strona.md");
    assert!(page.loaded());
    assert!(!page.exists());
    assert_eq!(page.append_empty_block(), 0);
    assert!(!page.dirty());
    assert_eq!(host.write_count(), 0); // a lone empty bullet creates no file
    page.set_edit_text(0, "Pierwsza myśl", "Pierwsza myśl".len() as isize);
    assert_eq!(host.write_count(), 1);
    assert!(page.exists());
    assert_eq!(host.file("Nowa strona.md"), "- Pierwsza myśl\n");
}

#[test]
fn start_new_page_writes_only_when_changed() {
    // A day without a note starts from the journal template, filled for that day; the note is
    // created by the first change, never by looking at the day or starting to write.
    let host = Rc::new(FakeEditorHost::new());
    host.set_file("templates/journal.md", "## {{date}} — {{weekday}}\n- \n");
    host.set_file("templates/bez punktu.md", "## Plan dnia");
    let mut page = bare_page(&host, 0);
    let day = "journals/2026-10-13.md";
    page.set_path(day);
    assert!(!page.exists());
    let row = page.start_new_page("templates/journal.md");
    assert_eq!(page.text(), "## 2026-10-13 — wtorek\n- \n");
    assert_eq!(row, 1);
    assert!(!page.dirty());
    assert!(!page.can_undo());
    assert!(page.save());
    assert_eq!(host.write_count(), 0); // looked at, started, left: nothing written
    page.start_editing(row, -1);
    page.set_edit_text(row, "Kupić żółty ser", "Kupić żółty ser".len() as isize);
    assert_eq!(host.write_count(), 1);
    assert!(page.exists());
    assert_eq!(
        host.file(day),
        "## 2026-10-13 — wtorek\n- Kupić żółty ser\n"
    );
    // Undo goes back to the template (the starting text), not to an empty page.
    page.undo();
    assert_eq!(page.text(), "## 2026-10-13 — wtorek\n- \n");
    page.redo();
    assert_eq!(
        host.file(day),
        "## 2026-10-13 — wtorek\n- Kupić żółty ser\n"
    );
    let writes = host.write_count();

    // A template without an empty bullet gets one to type into; leaving writes nothing.
    page.set_path("journals/2026-10-12.md");
    let r2 = page.start_new_page("templates/bez punktu.md");
    assert!(r2 >= 1);
    assert!(page.text().starts_with("## Plan dnia"));
    assert_eq!(page.editing_row(), -1);
    assert!(!page.dirty());
    page.set_path("journals/2026-10-11.md");
    assert!(!host.files().contains(&"journals/2026-10-12.md".to_owned()));
    assert_eq!(host.write_count(), writes);

    // No template (or a missing one): an empty bullet, as for any new page.
    assert_eq!(page.start_new_page("templates/nie ma.md"), 0);
    assert_eq!(page.start_new_page(""), 0);
    assert_eq!(page.blocks().count(), 1);
    // A page that exists keeps its text: the empty block goes at its end.
    page.set_path(day);
    assert_eq!(page.start_new_page("templates/journal.md"), 2);
    assert!(
        page.text()
            .starts_with("## 2026-10-13 — wtorek\n- Kupić żółty ser\n")
    );
}

#[test]
fn start_new_page_follows_a_note_created_elsewhere() {
    // Quick capture writes today's note while its day shows the template, untouched: the editor
    // takes the new file (it exists now) instead of the template.
    let host = Rc::new(FakeEditorHost::new());
    host.set_file("templates/journal.md", "## Plan\n- \n");
    let mut page = bare_page(&host, 0);
    page.set_path("journals/2026-10-15.md");
    page.start_new_page("templates/journal.md");
    let mut spy = Spy::new(&mut page);
    host.external_write("journals/2026-10-15.md", "- Kupić mleko\n");
    pump(&host, &mut page);
    assert_eq!(page.text(), "- Kupić mleko\n");
    assert!(page.exists());
    assert_eq!(spy.count(&mut page, exists_changed), 1);
    assert!(!page.dirty());
}

#[test]
fn save_on_destruction_and_path_change() {
    let host = Rc::new(FakeEditorHost::new());
    host.set_file(PAGE, "- a\n");
    host.set_file("B.md", "- b\n");
    {
        let mut page = PageController::new();
        page.set_save_delay(10000);
        page.set_host(as_host(&host));
        page.set_path(PAGE);
        page.set_edit_text(0, "zmiana", 6);
        assert_eq!(host.file(PAGE), "- a\n");
        page.set_path("B.md");
        assert_eq!(host.file(PAGE), "- zmiana\n");
        assert_eq!(page.text(), "- b\n");
        page.set_edit_text(0, "bb", 2);
        page.close(); // (the C++ destructor)
    }
    assert_eq!(host.file("B.md"), "- bb\n");
}

// --- background saves (save_in_background: the host's write completes later) --------------------

#[test]
fn background_save_completes_later() {
    let mut f = Fixture::with_delay("- a\n- b\n", 10000);
    f.host.set_defer_writes(true);
    let mut spy = Spy::new(&mut f.page);
    f.page
        .set_edit_text(0, "a źdźbło", "a źdźbło".len() as isize);
    assert!(f.page.dirty());
    f.page.save_in_background();
    assert!(f.page.write_in_flight());
    assert_eq!(f.host.pending_writes(), 1);
    // Until the write is done the merge base stays the file's text.
    assert_eq!(f.page.saved_text(), "- a\n- b\n");
    assert!(f.page.dirty());
    assert_eq!(spy.count(&mut f.page, saved), 0);
    f.host.complete_writes(None);
    f.pump();
    assert!(!f.page.write_in_flight());
    assert_eq!(f.page.saved_text(), "- a źdźbło\n- b\n");
    assert_eq!(f.host.file(PAGE), "- a źdźbło\n- b\n");
    assert!(!f.page.dirty());
    assert_eq!(spy.count(&mut f.page, saved), 1);
    assert_eq!(f.host.cas_refusals(), 0);
}

// The autosave timer saves in the background.
#[test]
fn autosave_timer_saves_in_the_background() {
    let mut f = Fixture::with_delay("- a\n", 30);
    f.host.set_defer_writes(true);
    f.page.set_edit_text(0, "a ąę", "a ąę".len() as isize);
    f.page.fire_save_timer();
    assert_eq!(f.host.pending_writes(), 1);
    assert!(f.page.write_in_flight());
    assert_eq!(f.host.pending_write_text(0), "- a ąę\n");
    f.host.complete_writes(None);
    f.pump();
    assert!(!f.page.dirty());
}

// Edits made while a write is in flight keep the page dirty and are saved next, over the text in
// flight; only one write is in flight at a time.
#[test]
fn edits_during_a_background_save_are_saved_next() {
    let mut f = Fixture::with_delay("- a\n", 10000);
    f.host.set_defer_writes(true);
    f.page.set_edit_text(0, "a 1", 3);
    f.page.save_in_background();
    f.page.set_edit_text(0, "a 1 2", 5);
    f.page.save_in_background(); // in flight: nothing more is sent
    assert_eq!(f.host.pending_writes(), 1);
    f.host.complete_writes(None);
    f.pump();
    assert_eq!(f.page.saved_text(), "- a 1\n");
    assert!(f.page.dirty());
    f.page.save_in_background();
    assert_eq!(f.host.pending_writes(), 1);
    f.host.complete_writes(None);
    f.pump();
    assert_eq!(f.host.file(PAGE), "- a 1 2\n");
    assert!(!f.page.dirty());
    assert_eq!(f.host.cas_refusals(), 0);
    // Edits that come back to the text in flight: clean once it is written.
    f.page.set_edit_text(0, "a 1 2 3", 7);
    f.page.save_in_background();
    f.page.set_edit_text(0, "a 1 2 3 4", 9);
    f.page.set_edit_text(0, "a 1 2 3", 7);
    f.host.complete_writes(None);
    f.pump();
    assert!(!f.page.dirty());
}

// save() (navigation, closing, the app going to the background) waits for the write in flight,
// then writes what is left synchronously.
#[test]
fn save_waits_for_the_write_in_flight() {
    let mut f = Fixture::with_delay("- a\n", 10000);
    f.host.set_defer_writes(true);
    f.page.set_edit_text(0, "a 1", 3);
    f.page.save_in_background();
    f.page.set_edit_text(0, "a 1 ółw", "a 1 ółw".len() as isize);
    assert!(f.page.save());
    assert_eq!(f.host.pending_writes(), 0);
    assert!(!f.page.write_in_flight());
    assert_eq!(f.host.file(PAGE), "- a 1 ółw\n");
    assert_eq!(f.page.saved_text(), "- a 1 ółw\n");
    assert!(!f.page.dirty());
    assert_eq!(f.host.cas_refusals(), 0);
    assert_eq!(f.page.saved_line_at(0), 0); // (saves, waiting for nothing)
    f.pump(); // (the reports of the write, late: nothing changes)
    assert_eq!(f.page.text(), "- a 1 ółw\n");
    assert!(!f.page.dirty());
}

// Another program changed the file before the write's compare: the result arrives as Changed,
// the change is merged and the merged text saved — or a real conflict waits for the user.
#[test]
fn background_save_finds_another_programs_change() {
    let mut f = Fixture::with_delay("- a\n- b\n", 10000);
    f.page
        .set_merge_function(Some(append_merge("- od agenta: żółw\n")));
    f.host.set_defer_writes(true);
    let mut spy = Spy::new(&mut f.page);
    f.page.set_edit_text(0, "a lokalnie", 10);
    f.page.save_in_background();
    f.host.set_file(PAGE, "- a\n- b\n- od agenta: żółw\n"); // between the start and the compare
    f.host.complete_writes(None);
    f.pump();
    assert_eq!(f.host.cas_refusals(), 1);
    assert_eq!(spy.count(&mut f.page, externally_changed), 1);
    assert_eq!(f.text(), "- a lokalnie\n- b\n- od agenta: żółw\n");
    assert!(f.page.dirty());
    // The merged text goes out again by itself (outside the delivery of the result).
    assert_eq!(f.host.pending_writes(), 0);
    assert!(f.page.run_queued());
    assert_eq!(f.host.pending_writes(), 1);
    f.host.complete_writes(None);
    f.pump();
    assert_eq!(f.host.file(PAGE), "- a lokalnie\n- b\n- od agenta: żółw\n");
    assert!(!f.page.dirty());

    // A real conflict: nothing is overwritten.
    f.page.set_edit_text(1, "b lokalnie", 10);
    f.page.save_in_background();
    f.host.set_file(PAGE, "- a zdalnie\n");
    f.host.complete_writes(None);
    f.pump();
    assert!(f.page.conflict());
    assert_eq!(f.host.file(PAGE), "- a zdalnie\n");
    assert_eq!(f.host.pending_writes(), 0);
    // (qWait(20): nothing queued, no timer.)
    assert!(!f.page.run_queued());
    assert!(!f.page.save_timer_active());
    assert_eq!(f.page.retry_timer(), None);
    assert_eq!(f.host.pending_writes(), 0);
}

// A failed write is reported with its result: the page stays dirty and the next save writes it.
#[test]
fn background_save_fails() {
    let mut f = Fixture::with_delay("- a\n", 10000);
    f.host.set_defer_writes(true);
    let mut spy = Spy::new(&mut f.page);
    f.page.set_edit_text(0, "a 1", 3);
    f.page.save_in_background();
    f.host.set_fail_writes(true);
    f.host.complete_writes(None);
    f.pump();
    assert_eq!(spy.count(&mut f.page, save_failed), 1);
    assert!(f.page.dirty());
    assert!(!f.page.write_in_flight());
    assert_eq!(f.page.saved_text(), "- a\n");
    f.host.set_fail_writes(false);
    f.page.save_in_background();
    f.host.complete_writes(None);
    f.pump();
    assert_eq!(f.host.file(PAGE), "- a 1\n");
    assert!(!f.page.dirty());
}

// A failed background save is tried again a little later by itself (the user may have stopped
// typing: the edits made during the write found their timer swallowed).
#[test]
fn background_save_failure_is_retried() {
    let mut f = Fixture::with_delay("- a\n", 10000);
    f.host.set_defer_writes(true);
    let mut spy = Spy::new(&mut f.page);
    f.page.set_edit_text(0, "a 1", 3);
    f.page.save_in_background();
    f.page
        .set_edit_text(0, "a 1 żółw", "a 1 żółw".len() as isize); // during the write
    f.host.set_fail_writes(true);
    f.host.complete_writes(None);
    f.pump();
    assert_eq!(spy.count(&mut f.page, save_failed), 1);
    assert!(f.page.dirty());
    f.host.set_fail_writes(false);
    assert_eq!(f.page.retry_timer(), Some(2000)); // the retry, after 2 s
    f.page.fire_retry_timer();
    assert_eq!(f.host.pending_writes(), 1);
    f.host.complete_writes(None);
    f.pump();
    assert_eq!(f.host.file(PAGE), "- a 1 żółw\n");
    assert!(!f.page.dirty());
}

// The backoff of failed saves belongs to the page: after two failures of one page, the next
// page's first failure is retried after 2 s again (not 8 s).
#[test]
fn failed_saves_count_per_page() {
    let mut f = Fixture::with_delay("- a\n", 10000);
    f.host.set_file("Inna.md", "- inna\n");
    f.host.set_defer_writes(true);
    f.page.set_edit_text(0, "a 1", 3);
    f.page.save_in_background();
    f.host.set_fail_writes(true);
    f.host.complete_writes(None); // the first failure: tried again after 2 s
    f.pump();
    assert_eq!(f.page.retry_timer(), Some(2000));
    f.page.fire_retry_timer();
    assert_eq!(f.host.pending_writes(), 1);
    f.host.complete_writes(None); // the second: next after 4 s
    f.pump();
    assert_eq!(f.page.retry_timer(), Some(4000));
    f.host.set_fail_writes(false);
    f.page.set_path("Inna.md"); // (saved on the way)
    assert_eq!(f.host.file(PAGE), "- a 1\n");
    f.page
        .set_edit_text(0, "inna źdźbło", "inna źdźbło".len() as isize);
    f.page.save_in_background();
    f.host.set_fail_writes(true);
    f.host.complete_writes(None);
    f.pump();
    f.host.set_fail_writes(false);
    // After 2 s, not the 8 s of a backoff shared by the pages.
    assert_eq!(f.page.retry_timer(), Some(2000));
    f.page.fire_retry_timer();
    assert_eq!(f.host.pending_writes(), 1);
    f.host.complete_writes(None);
    f.pump();
    assert_eq!(f.host.file("Inna.md"), "- inna źdźbło\n");
}

// The page goes (destroyed, another path or host) while its write is in flight: the write
// completes first and nothing of it lands on the next page.
#[test]
fn page_goes_during_a_background_save() {
    for how in ["destroyed", "path", "host", "discarded"] {
        let host = Rc::new(FakeEditorHost::new());
        let other = Rc::new(FakeEditorHost::new());
        host.set_file(PAGE, "- a\n");
        host.set_file("Inna.md", "- inna\n");
        other.set_file(PAGE, "- w innym\n");
        host.set_defer_writes(true);
        let mut page = PageController::new();
        page.set_save_delay(10000);
        page.set_host(as_host(&host));
        page.set_path(PAGE);
        page.set_edit_text(0, "a ostatnie", 10);
        page.save_in_background();
        assert!(page.write_in_flight(), "{how}");
        match how {
            "destroyed" => {
                page.close();
                drop(page);
                assert_eq!(host.file(PAGE), "- a ostatnie\n");
            }
            "path" => {
                page.set_path("Inna.md");
                assert_eq!(host.file(PAGE), "- a ostatnie\n");
                assert_eq!(page.text(), "- inna\n");
                assert!(!page.dirty());
                assert_eq!(page.saved_text(), "- inna\n");
                pump(&host, &mut page);
                assert_eq!(page.text(), "- inna\n");
            }
            "host" => {
                page.set_host(as_host(&other));
                assert_eq!(host.file(PAGE), "- a ostatnie\n");
                assert_eq!(page.text(), "- w innym\n");
                assert_eq!(other.file(PAGE), "- w innym\n");
            }
            _ => {
                page.handle_host_event(&HostEvent::EditsDiscarded(PAGE.into()));
                assert!(!page.dirty());
                host.complete_writes(None);
                pump(&host, &mut page);
                assert!(!page.dirty());
                assert!(!page.write_in_flight());
            }
        }
        assert_eq!(host.pending_writes(), 0, "{how}");
        assert_eq!(host.cas_refusals(), 0, "{how}");
    }
}

// --- external changes --------------------------------------------------------------------------

#[test]
fn external_change_reloads_when_clean() {
    let mut f = Fixture::new("- a\n- b\n- c\n");
    f.page.take_model_events();
    let mut spy = Spy::new(&mut f.page);
    f.page.start_editing(2, 1);
    f.external_write("- a\n- b zmienione przez Syncthing\n- c\n");
    assert_eq!(f.text(), "- a\n- b zmienione przez Syncthing\n- c\n");
    let resets = f
        .page
        .take_model_events()
        .iter()
        .filter(|e| matches!(e, ModelEvent::Reset))
        .count();
    assert_eq!(resets, 0);
    assert_eq!(spy.count(&mut f.page, externally_changed), 1);
    assert_eq!(f.page.editing_row(), 2);
    assert!(!f.page.dirty());
    assert!(!f.page.can_undo());
    // Our own write coming back is ignored.
    f.page.set_edit_text(2, "c!", 2);
    f.page.save();
    let file = f.host.file(PAGE);
    f.external_write(&file);
    assert_eq!(spy.count(&mut f.page, externally_changed), 1);
}

#[test]
fn external_change_merges_when_dirty() {
    let mut f = Fixture::with_delay("- a\n- b\n- c\n", 10000);
    f.page
        .set_merge_function(Some(Box::new(|_base: &str, local: &str, remote: &str| {
            // Test merge: the remote added a line at the end, the local changed the first line.
            if remote == "- a\n- b\n- c\n- d\n" {
                MergeOutcome {
                    text: format!("{local}- d\n"),
                    clean: true,
                }
            } else {
                MergeOutcome {
                    text: local.to_owned(),
                    clean: false,
                }
            }
        })));
    f.page.set_edit_text(0, "a lokalnie", 10);
    assert!(f.page.dirty());
    f.external_write("- a\n- b\n- c\n- d\n");
    assert_eq!(f.text(), "- a lokalnie\n- b\n- c\n- d\n");
    assert!(f.page.dirty());
    assert!(!f.page.conflict());
    assert!(f.page.save());
    assert_eq!(f.host.file(PAGE), "- a lokalnie\n- b\n- c\n- d\n");
    // A conflict keeps the local text and blocks saving until resolved.
    f.page.set_edit_text(1, "b lokalnie", 10);
    f.external_write("- a zdalnie\n- b\n- c\n- d\n");
    assert!(f.page.conflict());
    assert_eq!(f.page.conflict_text(), "- a zdalnie\n- b\n- c\n- d\n");
    assert_eq!(f.text(), "- a lokalnie\n- b lokalnie\n- c\n- d\n");
    assert!(!f.page.save());
    assert_eq!(f.host.file(PAGE), "- a zdalnie\n- b\n- c\n- d\n");
    f.page
        .resolve_conflict("- a obie\n- b lokalnie\n- c\n- d\n");
    assert!(!f.page.conflict());
    assert_eq!(f.host.file(PAGE), "- a obie\n- b lokalnie\n- c\n- d\n");
    assert_eq!(f.text(), "- a obie\n- b lokalnie\n- c\n- d\n");
}

/// The C++ default merge is `sync::merge3` (not in Rust: without a merge function the page has a
/// conflict, as the C++'s `BRULION_TEST_NO_SYNC` build); with the tests' line merge
/// ([`merge3`]) set, the C++'s expectations.
#[test]
fn default_merge_is_three_way() {
    let mut f = Fixture::with_delay("- a\n- b\n- c\n", 10000);
    f.page.set_edit_text(0, "a lokalnie", 10);
    f.external_write("- a\n- b\n- c zdalnie\n");
    assert!(f.page.conflict()); // (BRULION_TEST_NO_SYNC)

    let mut f = Fixture::with_delay("- a\n- b\n- c\n", 10000);
    f.page.set_merge_function(Some(Box::new(merge3)));
    f.page.set_edit_text(0, "a lokalnie", 10);
    f.external_write("- a\n- b\n- c zdalnie\n");
    assert!(!f.page.conflict());
    assert_eq!(f.text(), "- a lokalnie\n- b\n- c zdalnie\n");
}

// The last block of today's journal being edited while an agent (brulion-cli journal append)
// adds a block after it: both, no conflict banner (diff3 alone calls adjacent changes one).
#[test]
fn edited_last_block_merges_with_an_append_after_it() {
    for with_merge in [false, true] {
        let mut f = Fixture::with_delay("- kawa\n- zadzwonić do hydraulika\n", 10000);
        if with_merge {
            f.page.set_merge_function(Some(Box::new(merge3)));
        }
        f.page.start_editing(1, -1);
        let typed = "zadzwonić do hydraulika — pilne";
        f.page.set_edit_text(1, typed, typed.len() as isize);
        assert_eq!(f.page.editing_row(), 1);
        f.external_write("- kawa\n- zadzwonić do hydraulika\n- Agent: kupić uszczelki 15 mm\n");
        if !with_merge {
            assert!(f.page.conflict()); // (BRULION_TEST_NO_SYNC)
            continue;
        }
        assert!(!f.page.conflict());
        assert_eq!(
            f.text(),
            "- kawa\n- zadzwonić do hydraulika — pilne\n- Agent: kupić uszczelki 15 mm\n"
        );
        assert_eq!(f.page.editing_row(), 1); // the typing goes on in the same block
        assert!(f.page.save());
        assert_eq!(
            f.host.file(PAGE),
            "- kawa\n- zadzwonić do hydraulika — pilne\n- Agent: kupić uszczelki 15 mm\n"
        );
    }
}

// An agent (brulion-cli) or Syncthing writes the page while an edit waits for its debounced save,
// and the host has not reported that write yet: the save never overwrites it.
#[test]
fn save_keeps_an_unreported_external_append() {
    let mut f = Fixture::with_delay("- a\n- b\n", 10000);
    f.page
        .set_merge_function(Some(append_merge("- od agenta: żółw\n")));
    f.page.set_edit_text(0, "a lokalnie", 10);
    assert!(f.page.dirty());
    f.host.set_file(PAGE, "- a\n- b\n- od agenta: żółw\n"); // no signal: not reported yet
    let mut spy = Spy::new(&mut f.page);
    assert!(f.page.save());
    assert_eq!(f.host.cas_refusals(), 1);
    assert_eq!(spy.count(&mut f.page, externally_changed), 1);
    assert_eq!(f.host.file(PAGE), "- a lokalnie\n- b\n- od agenta: żółw\n");
    assert_eq!(f.text(), f.host.file(PAGE));
    assert!(!f.page.dirty());
    // The file reported afterwards changes nothing.
    let file = f.host.file(PAGE);
    f.external_write(&file);
    assert_eq!(spy.count(&mut f.page, externally_changed), 1);
}

#[test]
fn save_with_an_unreported_conflict_writes_nothing() {
    let mut f = Fixture::with_delay("- a\n", 10000);
    f.page.set_merge_function(Some(never_merges()));
    f.page.set_edit_text(0, "lokalnie", 8);
    f.host.set_file(PAGE, "- zdalnie\n");
    assert!(!f.page.save());
    assert!(f.page.conflict());
    assert_eq!(f.host.file(PAGE), "- zdalnie\n");
    assert_eq!(f.page.conflict_text(), "- zdalnie\n");
    // The user decides; then it is saved.
    f.page.keep_local();
    assert_eq!(f.host.file(PAGE), "- lokalnie\n");
}

// The page goes (another page, another host, the editor closing, the app sent to the background)
// and its last save finds another program's change nobody has reported yet, one that does not
// merge: the local text goes to a conflict copy — never lost, never written over the other
// version.
#[test]
fn flush_with_an_unreported_conflict_keeps_the_local_text() {
    for how in ["setPath", "destroy", "setHost", "background"] {
        let host = Rc::new(FakeEditorHost::new());
        let other = Rc::new(FakeEditorHost::new());
        host.set_file(PAGE, "- a\n");
        host.set_file("Inna.md", "- inna\n");
        let mut page = PageController::new();
        page.set_save_delay(10000);
        page.set_merge_function(Some(never_merges()));
        page.set_host(as_host(&host));
        page.set_path(PAGE);
        let typed = "LOKALNIE ważny tekst";
        page.set_edit_text(0, typed, typed.len() as isize);
        assert!(page.dirty());
        host.set_file(PAGE, "- zdalnie\n"); // brulion-cli or Syncthing, not reported yet
        match how {
            "setPath" => page.set_path("Inna.md"),
            "destroy" => page.close(),
            "setHost" => page.set_host(as_host(&other)),
            _ => page.suspend(),
        }
        assert_eq!(host.file(PAGE), "- zdalnie\n", "{how}");
        let copies = conflict_copies(&host);
        assert_eq!(copies.len(), 1, "{how}");
        assert_eq!(host.file(&copies[0]), "- LOKALNIE ważny tekst\n", "{how}");
        assert!(other.files().is_empty(), "{how}");
    }
}

#[test]
fn save_of_a_clean_page_after_an_unreported_change_reloads() {
    // Typed back to the saved text while the file changed: nothing to save, nothing written (the
    // other version arrives with the host's report, as for any clean page).
    let mut f = Fixture::with_delay("- a\n", 10000);
    f.page.set_edit_text(0, "a2", 2);
    f.host.set_file(PAGE, "- a\n- b z Syncthinga\n");
    f.page.set_edit_text(0, "a", 1); // as saved: clean again
    assert!(!f.page.dirty());
    assert!(f.page.save());
    assert_eq!(f.host.file(PAGE), "- a\n- b z Syncthinga\n");
    assert_eq!(f.host.cas_refusals(), 0);
}

#[test]
fn conflict_copy_on_destruction() {
    let host = Rc::new(FakeEditorHost::new());
    host.set_file(PAGE, "- a\n");
    {
        let mut page = PageController::new();
        page.set_save_delay(10000);
        page.set_merge_function(Some(never_merges()));
        page.set_host(as_host(&host));
        page.set_path(PAGE);
        page.set_edit_text(0, "lokalnie", 8);
        host.external_write(PAGE, "- zdalnie\n");
        pump(&host, &mut page);
        assert!(page.conflict());
        page.close();
    }
    assert_eq!(host.file(PAGE), "- zdalnie\n");
    let copies = conflict_copies(&host);
    assert!(!copies.is_empty());
    for p in copies {
        assert_eq!(host.file(&p), "- lokalnie\n");
    }
}

#[test]
fn conflict_follows_later_changes() {
    // A conflict is not frozen: when the other side changes again and the change now merges (or
    // equals the local text, or goes back to the base), the conflict is over — and "Use the other
    // version" never writes an outdated remote text over a newer file.
    let mut f = Fixture::with_delay("- a\n- b\n- c\n", 10000);
    f.page
        .set_merge_function(Some(Box::new(|_base: &str, local: &str, remote: &str| {
            if remote.ends_with("- d\n") && remote.starts_with("- a\n") {
                MergeOutcome {
                    text: format!("{local}- d\n"),
                    clean: true,
                }
            } else {
                MergeOutcome {
                    text: local.to_owned(),
                    clean: false,
                }
            }
        })));
    f.page.set_edit_text(0, "a lokalnie", 10);
    f.external_write("- a zdalnie\n- b\n- c\n");
    assert!(f.page.conflict());
    // The other device reverts its change and adds a line: merges cleanly now.
    f.external_write("- a\n- b\n- c\n- d\n");
    assert!(!f.page.conflict());
    assert_eq!(f.text(), "- a lokalnie\n- b\n- c\n- d\n");
    assert!(f.page.save());
    assert_eq!(f.host.file(PAGE), "- a lokalnie\n- b\n- c\n- d\n");

    // Conflict, then the other side writes exactly our text: nothing to resolve.
    f.page.set_edit_text(1, "b lokalnie", 10);
    f.external_write("- a lokalnie\n- b zdalnie\n- c\n- d\n");
    assert!(f.page.conflict());
    f.external_write("- a lokalnie\n- b lokalnie\n- c\n- d\n");
    assert!(!f.page.conflict());
    assert!(!f.page.dirty());

    // Conflict, then the other side goes back to the common base: ours can be saved.
    f.page.set_edit_text(2, "c lokalnie", 10);
    let base = f.host.file(PAGE);
    f.external_write("- inne\n");
    assert!(f.page.conflict());
    f.external_write(&base);
    assert!(!f.page.conflict());
    assert!(f.page.save());
    assert_eq!(
        f.host.file(PAGE),
        "- a lokalnie\n- b lokalnie\n- c lokalnie\n- d\n"
    );

    // A second conflicting change replaces the other version shown in the merge view.
    f.page.set_edit_text(0, "a jeszcze raz", 13);
    f.external_write("- x\n");
    f.external_write("- y\n");
    assert!(f.page.conflict());
    assert_eq!(f.page.conflict_text(), "- y\n");
    f.page.take_remote();
    assert_eq!(f.host.file(PAGE), "- y\n");
    assert_eq!(f.text(), "- y\n");
    assert!(!f.page.dirty());

    // The other side emptied the page and we take that version: the file stays empty.
    f.page.set_edit_text(0, "y lokalnie", 10);
    f.external_write("");
    assert!(f.page.conflict());
    f.page.take_remote();
    assert_eq!(f.host.file(PAGE), "");
    assert_eq!(f.text(), "");
    assert!(!f.page.dirty());
}

#[test]
fn conflict_copy_when_suspended() {
    // Android may kill a suspended app without running destructors: an unresolved conflict keeps
    // the local text only in memory, so suspending writes it to a conflict copy (one file per
    // conflict, updated, never a new one per suspend).
    let host = Rc::new(FakeEditorHost::new());
    host.set_file(PAGE, "- a\n");
    let mut page = PageController::new();
    page.set_save_delay(10000);
    page.set_merge_function(Some(never_merges()));
    page.set_host(as_host(&host));
    page.set_path(PAGE);
    page.set_edit_text(0, "lokalnie", 8);
    host.external_write(PAGE, "- zdalnie\n");
    pump(&host, &mut page);
    assert!(page.conflict());
    page.suspend();
    assert_eq!(conflict_copies(&host).len(), 1);
    assert_eq!(host.file(&conflict_copies(&host)[0]), "- lokalnie\n");
    assert_eq!(host.file(PAGE), "- zdalnie\n"); // the other version is not overwritten
    page.set_edit_text(0, "lokalnie 2", 10);
    page.suspend();
    assert_eq!(conflict_copies(&host).len(), 1);
    assert_eq!(host.file(&conflict_copies(&host)[0]), "- lokalnie 2\n");
    // Resolving ends the conflict; a later conflict gets a copy of its own.
    page.keep_local();
    assert_eq!(host.file(PAGE), "- lokalnie 2\n");
}

#[test]
fn follows_renames() {
    // The page is renamed (shell dialog, sync) while it has unsaved edits: they go to the new
    // path; the old path is never written again (it would come back as a duplicate page).
    let mut f = Fixture::with_delay("- a\n- b\n", 10000);
    f.page.start_editing(1, 1);
    f.page.set_edit_text(1, "b zmienione", 11);
    assert!(f.page.dirty());
    let renamed = "Notatki/Nowa nazwa.md";
    f.host.set_file(renamed, &f.host.file(PAGE)); // what the vault's rename did
    f.host.remove_file(PAGE);
    f.pump();
    f.page.follow_rename(PAGE, renamed);
    assert_eq!(f.page.path(), renamed);
    assert_eq!(f.page.title(), "Nowa nazwa");
    assert_eq!(f.page.editing_row(), 1); // still editing, undo kept
    assert!(f.page.can_undo());
    f.page.set_path(renamed); // the route follows too: no effect
    assert!(f.page.save());
    assert!(!f.host.has_file(PAGE));
    assert_eq!(f.host.file(renamed), "- a\n- b zmienione\n");
    // Other renames are not ours.
    f.page.follow_rename("Inna.md", "Inna2.md");
    assert_eq!(f.page.path(), renamed);
    // Renamed while clean, and the new file differs (sync): it is loaded.
    f.host
        .set_file("C.md", "- a\n- b zmienione\n- c z telefonu\n");
    f.host.remove_file(renamed);
    f.pump();
    f.page.follow_rename(renamed, "C.md");
    assert_eq!(f.text(), "- a\n- b zmienione\n- c z telefonu\n");
    assert!(!f.page.dirty());
}

/// A host recording which pages editors report as shown and closed (the C++ test's
/// `RecordingHost`); everything else is the fake's.
struct RecordingHost {
    fake: FakeEditorHost,
    events: RefCell<Vec<String>>,
}

impl RecordingHost {
    fn new() -> Rc<Self> {
        Rc::new(RecordingHost {
            fake: FakeEditorHost::new(),
            events: RefCell::new(Vec::new()),
        })
    }
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.events.borrow_mut())
    }
    fn events(&self) -> Vec<String> {
        self.events.borrow().clone()
    }
}

impl EditorHost for RecordingHost {
    fn read(&self, path: &str) -> Option<String> {
        self.fake.read(path)
    }
    fn write(&self, path: &str, content: &str) -> bool {
        self.fake.write(path, content)
    }
    fn editor_opened(&self, path: &str) {
        self.events.borrow_mut().push(format!("+{path}"));
    }
    fn editor_closed(&self, path: &str) {
        self.events.borrow_mut().push(format!("-{path}"));
    }
    fn suggest_pages(&self, prefix: &str, limit: usize) -> Vec<PageSuggestion> {
        self.fake.suggest_pages(prefix, limit)
    }
    fn suggest_blocks(&self, text: &str, limit: usize) -> Vec<BlockSuggestion> {
        self.fake.suggest_blocks(text, limit)
    }
    fn suggest_tags(&self, prefix: &str, limit: usize) -> Vec<TagSuggestion> {
        self.fake.suggest_tags(prefix, limit)
    }
    fn resolve_link(&self, target: &str, from_path: &str) -> String {
        self.fake.resolve_link(target, from_path)
    }
    fn block_text(&self, block_id: &str) -> String {
        self.fake.block_text(block_id)
    }
    fn ensure_block_id(&self, path: &str, line: usize) -> String {
        self.fake.ensure_block_id(path, line)
    }
    fn templates(&self) -> Vec<TemplateInfo> {
        self.fake.templates()
    }
    fn asset_url(&self, path: &str) -> String {
        self.fake.asset_url(path)
    }
    fn save_attachment(&self, file_name: &str, data: &[u8]) -> String {
        self.fake.save_attachment(file_name, data)
    }
    fn now(&self) -> jiff::civil::DateTime {
        self.fake.now()
    }
    fn vault_config(&self) -> ValueMap {
        self.fake.vault_config()
    }
    fn navigate(&self, route: &ValueMap, new_pane: bool) {
        self.fake.navigate(route, new_pane)
    }
    fn open_url(&self, url: &str) {
        self.fake.open_url(url)
    }
}

fn recording(host: &Rc<RecordingHost>) -> Option<Rc<dyn EditorHost>> {
    Some(host.clone() as Rc<dyn EditorHost>)
}

#[test]
fn tells_the_host_which_page_it_shows() {
    // The host watches the pages editors show (Workspace: in-place rewrites by other programs);
    // every page reported as shown is reported as closed again.
    let host = RecordingHost::new();
    let other = RecordingHost::new();
    host.fake.set_file(PAGE, "- a\n");
    {
        let mut page = PageController::new();
        page.set_host(recording(&host)); // no page yet
        assert!(host.events().is_empty());
        page.set_path(PAGE);
        assert_eq!(host.events(), vec![format!("+{PAGE}")]);
        page.set_path(PAGE);
        page.follow_rename("Inna.md", "Inna2.md"); // not ours
        assert_eq!(host.events().len(), 1);
        host.take();
        page.follow_rename(PAGE, "Notatki/Zażółć.md");
        assert_eq!(
            host.events(),
            vec![format!("-{PAGE}"), "+Notatki/Zażółć.md".to_owned()]
        );
        page.set_path("B.md");
        assert_eq!(
            host.events()[2..],
            ["-Notatki/Zażółć.md".to_owned(), "+B.md".to_owned()]
        );
        host.take();
        page.set_host(recording(&other));
        assert_eq!(host.events(), vec!["-B.md".to_owned()]);
        assert_eq!(other.events(), vec!["+B.md".to_owned()]);
        page.set_path("");
        page.set_path("C.md");
        page.set_host(None);
        page.set_host(recording(&other));
        assert_eq!(
            other.events()[1..],
            ["-B.md", "+C.md", "-C.md", "+C.md"].map(String::from)
        );
        other.take();
        page.close(); // (destroyed)
    }
    assert_eq!(other.events(), vec!["-C.md".to_owned()]);
    assert_eq!(host.events(), vec!["-B.md".to_owned()]);

    // (The C++'s "a host destroyed first is not told anything" has no Rust form: the page holds
    // its host, which lives as long as the page does.) The page goes on with the next host.
    let gone = RecordingHost::new();
    let mut page = PageController::new();
    page.set_host(recording(&gone));
    page.set_path(PAGE);
    page.set_path("D.md");
    page.set_host(recording(&host));
    assert_eq!(host.events().last().map(String::as_str), Some("+D.md"));
    assert_eq!(
        gone.events(),
        vec![
            format!("+{PAGE}"),
            format!("-{PAGE}"),
            "+D.md".into(),
            "-D.md".into()
        ]
    );
}

#[test]
fn removed_file_shows_empty_page() {
    // Moved to the trash with nothing unsaved (a journal day stays on screen): the deleted text
    // goes, the page is one not written yet, and nothing writes the file again.
    let mut f = Fixture::new("- Zażółć gęślą jaźń\n  - dziecko\n");
    let mut spy = Spy::new(&mut f.page);
    assert!(f.page.exists());
    let writes = f.host.write_count();
    f.host.remove_file(PAGE);
    f.pump();
    assert_eq!(spy.count(&mut f.page, file_removed), 1);
    assert_eq!(spy.count(&mut f.page, exists_changed), 1);
    assert!(!f.page.exists());
    assert!(!f.page.dirty());
    assert_eq!(f.text(), "");
    assert!(!f.page.can_undo());
    assert!(f.page.save());
    assert_eq!(f.host.write_count(), writes);
    assert!(!f.host.has_file(PAGE));
    // Typed into afterwards: a new file.
    f.page.insert_block_after(-1, "nowy");
    assert!(f.page.save());
    assert!(f.page.exists());
    assert_eq!(f.host.file(PAGE), "- nowy\n");
}

#[test]
fn removed_file_keeps_unsaved_text() {
    // Deleted elsewhere while edits wait to be saved: they are kept and saved again.
    let mut f = Fixture::with_delay("- a\n", 60_000);
    f.page.set_edit_text(0, "ał", "ał".len() as isize);
    assert!(f.page.dirty());
    let mut spy = Spy::new(&mut f.page);
    f.host.remove_file(PAGE);
    f.pump();
    assert_eq!(spy.count(&mut f.page, file_removed), 1);
    assert_eq!(f.text(), "- ał\n");
    assert!(f.page.dirty());
    assert!(f.page.save());
    assert_eq!(f.host.file(PAGE), "- ał\n");
}

// --- source mode ---------------------------------------------------------------------------------

#[test]
fn source_mode() {
    let mut f = Fixture::new("- a\n- b\n");
    f.page.start_editing(0, 0);
    f.page.set_source_mode(true);
    assert_eq!(f.page.editing_row(), -1);
    assert_eq!(f.page.source_text(), "- a\n- b\n");
    f.page.set_source_text("- a\n- b\n- c ąę\n");
    assert_eq!(f.host.file(PAGE), "- a\n- b\n- c ąę\n"); // saved while in source mode
    assert_eq!(f.count(), 2); // blocks follow when leaving
    f.page.set_source_mode(false);
    assert_eq!(f.count(), 3);
    assert_eq!(f.text(), "- a\n- b\n- c ąę\n");
    assert!(!f.page.dirty());
    f.page.undo();
    assert_eq!(f.text(), "- a\n- b\n");
}

#[test]
fn source_mode_keeps_line_endings() {
    // The source editor's TextEdit reports "\n" for every line break: an edit there must not
    // rewrite a CRLF file (or lone "\r" lines) into LF.
    let content = "---\r\ntytuł: Zażółć\r\n---\r\n- a\r\n- b\r\n\r\nKoniec\r\n";
    let mut f = Fixture::new(content);
    f.page.set_source_mode(true);
    let mut shown = content.replace("\r\n", "\n");
    // What a TextEdit hands back when nothing changed: the file is untouched.
    f.page.set_source_text(&shown);
    assert_eq!(f.page.source_text(), content);
    assert!(!f.page.dirty());
    // A typed character and a new line.
    shown = shown.replace("- b\n", "- bę\n- nowa\n");
    f.page.set_source_text(&shown);
    let expected = "---\r\ntytuł: Zażółć\r\n---\r\n- a\r\n- bę\r\n- nowa\r\n\r\nKoniec\r\n";
    assert_eq!(f.page.source_text(), expected);
    assert_eq!(f.host.file(PAGE), expected);
    f.page.set_source_mode(false);
    assert_eq!(f.text(), expected);
    assert_eq!(f.count(), 5);
}

#[test]
fn saves_when_the_application_quits() {
    // A page still open when the app quits is saved even before the view tears it down.
    let host = Rc::new(FakeEditorHost::new());
    host.set_file(PAGE, "- a\n");
    let mut page = PageController::new();
    page.set_save_delay(100000);
    page.set_host(as_host(&host));
    page.set_path(PAGE);
    page.set_edit_text(0, "zapisz mnie", 11);
    assert_eq!(host.file(PAGE), "- a\n");
    page.quit(); // (aboutToQuit)
    assert_eq!(host.file(PAGE), "- zapisz mnie\n");
}

/// `editorSpaceNotSaved`.
#[test]
fn editor_space_not_saved() {
    let mut f = Fixture::new("- Zadzwonić /przyp\n- Drugi\n");
    let (slash, end) = (u8at("Zadzwonić /przyp", 10), u8at("Zadzwonić /przyp", 16));
    f.page.start_editing(0, end);
    f.page.apply_slash_command(0, slash, end, "reminder");
    f.page
        .set_reminder(0, "2026-10-16 18:00", false, "", -1, -1);
    assert_eq!(f.text(), "- Zadzwonić ⏰ 2026-10-16 18:00 \n- Drugi\n");
    assert_eq!(f.page.cursor_position(), f.edit(0).len() as isize);
    assert_eq!(
        f.host.file(PAGE),
        "- Zadzwonić ⏰ 2026-10-16 18:00\n- Drugi\n"
    );
    assert!(!f.page.dirty());
    f.page.start_editing(1, -1);
    assert_eq!(f.text(), "- Zadzwonić ⏰ 2026-10-16 18:00\n- Drugi\n");
    assert_eq!(f.host.file(PAGE), f.text());
    assert!(!f.page.dirty());
    // No undo step of its own: undo takes the reminder away, redo brings it back without the space.
    f.page.undo();
    assert_eq!(f.text(), "- Zadzwonić \n- Drugi\n");
    f.page.redo();
    assert_eq!(f.text(), "- Zadzwonić ⏰ 2026-10-16 18:00\n- Drugi\n");
    assert_eq!(f.host.file(PAGE), f.text());

    // Typed after it, the space stays; typed and deleted again, it goes as the caret leaves.
    let mut typed = Fixture::new("- /przyp\n");
    typed.page.start_editing(0, 6);
    typed.page.apply_slash_command(0, 0, 6, "reminder");
    typed
        .page
        .set_reminder(0, "2026-10-16 18:00", true, "every day", -1, -1);
    let written = typed.edit(0);
    assert_eq!(typed.text(), "- ⏰! 2026-10-16 18:00 🔁 every day \n");
    assert_eq!(
        typed.host.file(PAGE),
        "- ⏰! 2026-10-16 18:00 🔁 every day\n"
    );
    let more = format!("{written}żółw");
    typed.page.set_edit_text(0, &more, more.len() as isize);
    assert_eq!(
        typed.host.file(PAGE),
        "- ⏰! 2026-10-16 18:00 🔁 every day żółw\n"
    );
    typed
        .page
        .set_edit_text(0, &written, written.len() as isize);
    typed.page.stop_editing();
    assert_eq!(typed.text(), "- ⏰! 2026-10-16 18:00 🔁 every day\n");
    assert_eq!(typed.host.file(PAGE), typed.text());
    let mut kept = Fixture::new("- /przyp\n");
    kept.page.start_editing(0, 6);
    kept.page.apply_slash_command(0, 0, 6, "reminder");
    kept.page
        .set_reminder(0, "2026-10-16 18:00", false, "", -1, -1);
    let text = format!("{}zadzwonić", kept.edit(0));
    kept.page.set_edit_text(0, &text, text.len() as isize);
    kept.page.stop_editing();
    assert_eq!(kept.host.file(PAGE), "- ⏰ 2026-10-16 18:00 zadzwonić\n");

    // A completed date and a completed tag, the same.
    let complete = |f: &mut Fixture, insert: &str, kind: &str| {
        let edit = f.edit(0);
        f.page.start_editing(0, edit.len() as isize);
        let trigger = completion_trigger_at(&edit, edit.len()).unwrap();
        let item = CompletionItem {
            insert_text: insert.into(),
            kind: kind.into(),
            ..CompletionItem::default()
        };
        f.page.apply_completion(0, &trigger, &item);
    };
    let mut date = Fixture::new("- Zadzwonić ⏰ jutro o 9\n- Drugi\n");
    complete(&mut date, "2026-10-16 09:00", "date");
    assert_eq!(date.text(), "- Zadzwonić ⏰ 2026-10-16 09:00 \n- Drugi\n");
    assert_eq!(
        date.host.file(PAGE),
        "- Zadzwonić ⏰ 2026-10-16 09:00\n- Drugi\n"
    );
    date.page.start_editing(1, -1);
    assert_eq!(date.text(), "- Zadzwonić ⏰ 2026-10-16 09:00\n- Drugi\n");
    let mut tag = Fixture::new("- Kupić #zak\n");
    complete(&mut tag, "zakupy domowe", "tag");
    assert_eq!(tag.text(), "- Kupić #[[zakupy domowe]] \n");
    assert_eq!(tag.host.file(PAGE), "- Kupić #[[zakupy domowe]]\n");
    tag.page.stop_editing();
    assert_eq!(tag.text(), "- Kupić #[[zakupy domowe]]\n");

    // A space the user typed is the user's: saved and kept.
    let mut own = Fixture::new("- Zadzwonić\n");
    own.page.start_editing(0, "Zadzwonić".len() as isize);
    own.page
        .set_edit_text(0, "Zadzwonić ", "Zadzwonić ".len() as isize);
    own.page.stop_editing();
    assert_eq!(own.host.file(PAGE), "- Zadzwonić \n");
}
