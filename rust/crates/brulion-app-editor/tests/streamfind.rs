//! StreamFind (`tst_editor_streamfind.cpp`, every function): the find bar over the days of the
//! journal stream — matches counted in every day (attached days by their controllers' text, the
//! others from their files, a file changed elsewhere counted again), the current match over all
//! days, next / previous going on to the nearest day with a match (DayRequested, the day's first
//! or last match once it is the one written in) and round the stream, a new query with nothing
//! after the caret, Replace going on after a day's last match, Replace all over every day
//! (controllers: their undo; files: compare-and-swap) and its undo, the limit of days searched,
//! Polish letters without diacritics.
//!
//! The C++'s connections ran inside each call; here the test's `Stream` plays the view and the
//! event loop: `view()` after each stream command (a requested day becomes the one written in),
//! `pump()` after the bar or the host is changed directly, `settle()` for the queued `enter`.

use std::cell::RefCell;
use std::rc::Rc;

use brulion_app_editor::controller::PageController;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::{EditorHost, HostEvent};
use brulion_app_editor::notefind::{NoteFind, NoteFindEvent};
use brulion_app_editor::streamfind::{StreamFind, StreamFindEvent};

// Top to bottom, as the stream lists them.
const PATHS: [&str; 4] = [
    "journals/2026-11-03.md",
    "journals/2026-11-02.md",
    "journals/2026-10-30.md",
    "journals/2026-10-29.md",
];

struct Stream {
    host: Rc<FakeEditorHost>,
    days: Vec<String>,
    find: Rc<RefCell<NoteFind>>,
    stream: StreamFind,
    /// Pages of the stream that "exist" (on screen or in the list's cache), by row.
    pages: [Option<Rc<RefCell<PageController>>>; 4],
    /// The days requested (the C++ test's spy on dayRequested).
    requested: Vec<(usize, String)>,
}

impl Stream {
    fn new(contents: &[&str]) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        for (i, content) in contents.iter().enumerate() {
            host.set_file(PATHS[i], content);
        }
        let days: Vec<String> = PATHS.iter().map(|p| p.to_string()).collect();
        let find = Rc::new(RefCell::new(NoteFind::new()));
        let mut stream = StreamFind::new();
        stream.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        stream.set_days(Some(days.clone()));
        stream.set_find(Some(&find));
        Stream {
            host,
            days,
            find,
            stream,
            pages: Default::default(),
            requested: Vec::new(),
        }
    }

    fn open(&mut self, i: usize) {
        let mut page = PageController::new();
        page.set_now("2026-11-03 10:00");
        page.set_save_delay(0);
        page.set_host(Some(self.host.clone() as Rc<dyn EditorHost>));
        page.set_path(PATHS[i]);
        let page = Rc::new(RefCell::new(page));
        self.stream.attach(&page);
        self.pages[i] = Some(page);
    }

    fn close(&mut self, i: usize) {
        let page = self.pages[i].take().unwrap();
        let is_bar = self
            .find
            .borrow()
            .controller()
            .is_some_and(|c| Rc::ptr_eq(&c, &page));
        if is_bar {
            self.find.borrow_mut().set_controller(None);
        }
        self.stream.detach(&page);
    }

    fn page(&self, i: usize) -> std::cell::Ref<'_, PageController> {
        self.pages[i].as_ref().unwrap().borrow()
    }

    /// The view: the day asked for becomes the one written in (JournalsView.activateDay()).
    fn view(&mut self) {
        for e in self.stream.take_events() {
            if let StreamFindEvent::DayRequested { row, path } = e {
                self.requested.push((row, path));
                if self.pages[row].is_none() {
                    self.open(row);
                }
                let page = self.pages[row].clone().unwrap();
                self.find.borrow_mut().set_controller(Some(&page));
            }
        }
    }

    /// The host's signals to the pages and the stream, the bar's to the stream.
    fn pump(&mut self) {
        for e in self.host.take_events() {
            for page in self.pages.iter().flatten() {
                page.borrow_mut().handle_host_event(&e);
            }
            self.stream.handle_host_event(&e);
        }
        self.stream.pump();
        self.view();
    }

    /// The bar opened in day `row` with `query`, counted.
    fn search(&mut self, row: usize, query: &str) {
        if self.pages[row].is_none() {
            self.open(row);
        }
        let page = self.pages[row].clone().unwrap();
        {
            let mut find = self.find.borrow_mut();
            find.set_controller(Some(&page));
            find.set_active(true);
            find.set_origin_here(-1);
            find.set_query(query);
            find.refresh();
        }
        self.stream.refresh();
        self.view();
    }

    fn active_row(&self) -> Option<usize> {
        let bar = self.find.borrow().controller()?;
        (0..4).find(|&i| self.pages[i].as_ref().is_some_and(|p| Rc::ptr_eq(p, &bar)))
    }

    /// Wait for a day switched to by the stream to show its match (queued).
    fn settle(&mut self) {
        self.pump();
        self.pump();
    }

    fn next(&mut self) {
        self.stream.next();
        self.view();
    }

    fn previous(&mut self) {
        self.stream.previous();
        self.view();
    }

    fn current(&self) -> isize {
        self.find.borrow().current()
    }
}

#[test]
fn counts_every_day() {
    let mut s = Stream::new(&[
        "- kawa rano\n- herbata\n",
        "- Kawa z mlekiem\n- kawa bez cukru\n",
        "- nic\n",
        "- ostatnia kawa\n",
    ]);
    s.open(0);
    s.open(1); // attached; days 2 and 3 only on disk
    s.search(0, "kawa");
    assert_eq!(s.find.borrow().count(), 1);
    assert_eq!(s.stream.count(), 4);
    assert_eq!(s.stream.day_count(), 3);
    assert_eq!(s.stream.searched_days(), 4);
    assert!(!s.stream.limited());
    assert_eq!(s.stream.count_in(PATHS[1]), 2);
    assert_eq!(s.stream.count_in(PATHS[2]), 0);
    assert_eq!(s.stream.count_in(PATHS[3]), 1);
    assert_eq!(s.stream.count_in(PATHS[0]), 1); // the day written in: the bar's count
    assert_eq!(s.stream.count_in("journals/1999-01-01.md"), 0);
    // The first match on show: the first over all days.
    assert_eq!(s.current(), 0);
    assert_eq!(s.stream.current(), 0);
}

#[test]
fn diacritics_and_options() {
    let mut s = Stream::new(&["- dziś\n", "- Gęślą jaźń\n", "- GESLA\n"]);
    s.search(0, "gesla");
    assert_eq!(s.stream.count(), 2);
    s.find.borrow_mut().set_match_diacritics(true);
    s.find.borrow_mut().refresh();
    s.stream.refresh();
    assert_eq!(s.stream.count(), 1); // "GESLA" only
    s.find.borrow_mut().set_match_case(true);
    s.find.borrow_mut().refresh();
    s.stream.refresh();
    assert_eq!(s.stream.count(), 0);
}

#[test]
fn next_goes_on_to_the_next_day() {
    let mut s = Stream::new(&["- kawa\n", "- nic\n", "- kawa i kawa\n", "- kawa\n"]);
    s.search(0, "kawa");
    s.find.borrow_mut().take_events();
    assert_eq!(s.stream.current(), 0);
    s.next(); // day 0 has no more: day 2 (day 1 has none)
    assert_eq!(s.requested.len(), 1);
    assert_eq!(s.requested[0].0, 2);
    s.settle();
    assert_eq!(s.active_row(), Some(2));
    assert_eq!(s.current(), 0);
    assert_eq!(s.stream.current(), 1);
    let targets = s.find.borrow_mut().take_events();
    assert!(
        targets
            .iter()
            .any(|e| matches!(e, NoteFindEvent::TargetRequested(_)))
    );
    s.next(); // within day 2
    assert_eq!(s.active_row(), Some(2));
    assert_eq!(s.stream.current(), 2);
    s.next(); // day 3
    s.settle();
    assert_eq!(s.active_row(), Some(3));
    assert_eq!(s.stream.current(), 3);
    s.next(); // round the stream: day 0 again
    s.settle();
    assert_eq!(s.active_row(), Some(0));
    assert_eq!(s.stream.current(), 0);
}

#[test]
fn previous_goes_to_the_last_match_of_the_day_before() {
    let mut s = Stream::new(&["- kawa\n", "- kawa, kawa, kawa\n", "- nic\n"]);
    s.search(0, "kawa");
    s.previous(); // round the stream backwards: the last day with matches is day 1
    s.settle();
    assert_eq!(s.active_row(), Some(1));
    assert_eq!(s.current(), 2); // its last match
    assert_eq!(s.stream.current(), 3);
    s.previous();
    assert_eq!(s.stream.current(), 2);
    s.previous();
    s.previous(); // day 0
    s.settle();
    assert_eq!(s.active_row(), Some(0));
    assert_eq!(s.stream.current(), 0);
}

#[test]
fn only_this_day_rounds_within_it() {
    let mut s = Stream::new(&["- kawa\n- kawa\n", "- nic\n"]);
    s.search(0, "kawa");
    s.next();
    assert_eq!(s.current(), 1);
    s.next(); // no other day has one: the first match of this day
    assert!(s.requested.is_empty());
    assert_eq!(s.current(), 0);
    s.previous();
    assert_eq!(s.current(), 1);
}

#[test]
fn new_query_goes_to_the_nearest_day() {
    // Nothing in the day written in: the search goes down to the first day that has a match.
    let mut s = Stream::new(&["- herbata\n", "- nic\n", "- żółw\n"]);
    s.search(0, "herbata");
    assert_eq!(s.active_row(), Some(0));
    s.find.borrow_mut().set_query("żółw");
    s.find.borrow_mut().refresh();
    s.settle();
    assert_eq!(s.active_row(), Some(2));
    assert_eq!(s.current(), 0);
    assert_eq!(s.stream.current(), 0);
    // Nothing anywhere: it stays.
    s.find.borrow_mut().set_query("słoń");
    s.find.borrow_mut().refresh();
    s.settle();
    assert_eq!(s.active_row(), Some(2));
    assert_eq!(s.stream.count(), 0);
}

#[test]
fn days_on_disk_follow_changes() {
    let mut s = Stream::new(&["- kawa\n", "- nic\n"]);
    s.search(0, "kawa");
    assert_eq!(s.stream.count(), 1);
    // Synced in: a day's file changes on disk.
    s.host.external_write(PATHS[1], "- kawa i kawa\n");
    s.pump();
    s.stream.refresh();
    assert_eq!(s.stream.count(), 3);
    // A day attached: its unsaved text counts.
    s.open(1);
    s.pages[1]
        .as_ref()
        .unwrap()
        .borrow_mut()
        .set_edit_text(0, "kawa", -1);
    s.stream.refresh();
    assert_eq!(s.stream.count(), 2);
    // A new day at the top of the stream.
    s.host.set_file("journals/2026-11-04.md", "- kawa\n");
    s.days.insert(0, "journals/2026-11-04.md".into());
    s.stream.set_days(Some(s.days.clone()));
    s.stream.refresh();
    assert_eq!(s.stream.count(), 3);
    assert_eq!(s.stream.current(), 1); // one match above the day written in now
    s.days.remove(0);
    s.stream.set_days(Some(s.days.clone()));
    s.stream.refresh();
    assert_eq!(s.stream.count(), 2);
}

#[test]
fn day_limit() {
    let mut s = Stream::new(&["- kawa\n", "- kawa\n", "- kawa\n", "- kawa\n"]);
    s.stream.set_day_limit(2);
    s.search(0, "kawa");
    assert_eq!(s.stream.searched_days(), 2);
    assert!(s.stream.limited());
    assert_eq!(s.stream.count(), 2);
    s.stream.set_day_limit(0);
    s.stream.refresh();
    assert!(!s.stream.limited());
    assert_eq!(s.stream.count(), 4);
}

#[test]
fn replace_goes_on_after_the_days_last() {
    let mut s = Stream::new(&["- kawa\n", "- kawa\n"]);
    s.search(0, "kawa");
    assert_eq!(s.current(), 0);
    assert!(s.stream.replace_current("herbata"));
    s.view();
    s.settle();
    // Day 0 has none left: day 1's match is on show, nothing replaced there yet.
    assert_eq!(s.page(0).text(), "- herbata\n");
    assert_eq!(s.active_row(), Some(1));
    assert_eq!(s.current(), 0);
    assert_eq!(s.host.file(PATHS[1]), "- kawa\n");
    assert_eq!(s.stream.count(), 1);
}

#[test]
fn replace_all_and_undo() {
    let mut s = Stream::new(&["- kawa\n", "- kawa, kawa\n", "- nic\n", "- zimna kawa\r\n"]);
    s.open(1); // attached: its controller replaces (its own undo)
    s.search(0, "kawa");
    assert_eq!(s.stream.count(), 4);
    let r = s.stream.replace_all("herbata");
    assert_eq!(r.count, 4);
    assert_eq!(r.days, 3);
    assert!(r.token > 0);
    assert!(r.changed.is_empty() && r.failed.is_empty());
    assert_eq!(s.page(0).text(), "- herbata\n");
    assert_eq!(s.page(1).text(), "- herbata, herbata\n");
    // Day 3 on disk only: written with its own line ending.
    assert_eq!(s.host.file(PATHS[3]), "- zimna herbata\r\n");
    assert_eq!(s.stream.count(), 0);
    // Editors elsewhere were asked to save first.
    assert!(
        s.host
            .take_events()
            .contains(&HostEvent::SaveOpenEditorsRequested)
    );
    let u = s.stream.undo(r.token);
    assert_eq!(u.restored, 3);
    assert!(u.left.is_empty());
    assert_eq!(s.page(0).text(), "- kawa\n");
    assert_eq!(s.page(1).text(), "- kawa, kawa\n");
    assert_eq!(s.host.file(PATHS[3]), "- zimna kawa\r\n");
    s.stream.refresh(); // (the day written in recounts a moment after its undo)
    assert_eq!(s.stream.count(), 4);
    // Once only.
    assert_eq!(s.stream.undo(r.token).restored, 0);
}

#[test]
fn undo_leaves_what_changed_since() {
    let mut s = Stream::new(&["- kawa\n", "- kawa\n"]);
    s.search(0, "kawa");
    let r = s.stream.replace_all("mleko");
    assert_eq!(r.count, 2);
    // Day 1 edited elsewhere after the replace: its undo would lose that.
    s.host.external_write(PATHS[1], "- mleko i miód\n");
    s.pump();
    let u = s.stream.undo(r.token);
    assert_eq!(u.restored, 1);
    assert_eq!(u.left, vec![PATHS[1].to_string()]);
    assert_eq!(s.host.file(PATHS[1]), "- mleko i miód\n");
    assert_eq!(s.page(0).text(), "- kawa\n");
}

#[test]
fn closed_bar_counts_nothing() {
    let mut s = Stream::new(&["- kawa\n", "- kawa\n"]);
    s.search(0, "kawa");
    assert_eq!(s.stream.count(), 2);
    s.find.borrow_mut().set_active(false);
    s.pump();
    assert_eq!(s.stream.count(), 0);
    assert_eq!(s.stream.current(), -1);
    assert_eq!(s.stream.searched_days(), 0);
    // A day destroyed while scrolled away: counted from its file again.
    s.find.borrow_mut().set_active(true);
    s.close(0);
    s.find.borrow_mut().set_controller(None);
    s.stream.refresh();
    assert_eq!(s.stream.count(), 2);
}

// --- Not in the C++ test: what the Rust's owner-driven loop adds --------------------------------

#[test]
fn a_page_dropped_without_detach_is_counted_from_its_file() {
    // The C++'s QPointer and destroyed(): a controller gone is no attached day any more.
    let mut s = Stream::new(&["- kawa\n", "- kawa\n"]);
    s.open(1);
    s.search(0, "kawa");
    s.pages[1]
        .as_ref()
        .unwrap()
        .borrow_mut()
        .set_edit_text(0, "bez", -1);
    s.stream.refresh();
    assert_eq!(s.stream.count(), 1);
    // Dropped before its edit was saved anywhere but in its file (save delay 0: saved).
    s.pages[1] = None;
    s.stream.pump();
    assert!(s.stream.timer_active());
    s.stream.fire_timer();
    assert_eq!(s.stream.count(), 1);
    assert_eq!(s.host.file(PATHS[1]), "- bez\n");
}

#[test]
fn a_day_request_the_view_does_not_follow_is_forgotten() {
    let mut s = Stream::new(&["- kawa\n", "- kawa\n"]);
    s.search(0, "kawa");
    s.stream.next();
    // The view cannot switch: the request is dropped, and a later switch to that day by hand
    // shows no match by itself.
    assert!(matches!(
        s.stream.take_events().last(),
        Some(StreamFindEvent::DayRequested { row: 1, .. })
    ));
    s.stream.refresh();
    s.open(1);
    let page = s.pages[1].clone().unwrap();
    s.find.borrow_mut().set_controller(Some(&page));
    s.stream.pump();
    s.stream.pump();
    assert_eq!(s.current(), -1);
}

#[test]
fn reading_mode_replaces_nothing() {
    let mut s = Stream::new(&["- kawa\n", "- kawa\n"]);
    s.search(0, "kawa");
    s.pages[0]
        .as_ref()
        .unwrap()
        .borrow_mut()
        .set_read_only(true);
    s.pages[0].as_ref().unwrap().borrow_mut().take_events();
    let r = s.stream.replace_all("herbata");
    assert_eq!(r.count, 0);
    assert_eq!(r.token, 0);
    assert_eq!(s.host.file(PATHS[1]), "- kawa\n");
    let refused = s.pages[0].as_ref().unwrap().borrow_mut().take_events();
    assert!(refused.contains(&brulion_app_editor::controller::ControllerEvent::EditRefused));
}

#[test]
fn files_changed_since_read_are_named() {
    // Compare-and-swap: a file that cannot be read is named as failed.
    let mut s = Stream::new(&["- kawa\n", "- kawa\n", "- kawa\n"]);
    s.search(0, "kawa");
    assert_eq!(s.stream.count(), 3);
    s.host.remove_file(PATHS[2]);
    // (No pump: the stream still has day 2 counted.)
    let r = s.stream.replace_all("herbata");
    assert_eq!(r.count, 2);
    assert_eq!(r.failed, vec![PATHS[2].to_string()]);
}
