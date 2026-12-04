//! StreamSelection (`tests/app/editor/tst_editor_streamselection.cpp`, docs/UI.md "Selecting and
//! copying"): a block selection over several days of the journal stream — the part each day
//! selects (anchor and focus pages, the days between whole, never page properties), Shift+↑/↓
//! across the days' edges, a tap / Shift+click / drag into another day, the span ending when a day
//! is used on its own, days destroyed and created again while scrolling (copied from their files
//! meanwhile), days leaving the stream, and the copy: each day's blocks after its [[date]] link
//! (plain text: the long date), the HTML rendered on request, the size limit, nothing edited.
//!
//! The C++'s signals reach the stream at once; here [`Stream::pump`] hands the host's and the
//! days' events over where the C++ test checks after them.

use std::cell::RefCell;
use std::rc::Rc;

use brulion_app_editor::clipboard::{
    Clipboard, ClipboardMode, MemoryClipboard, clipboard, set_clipboard,
};
use brulion_app_editor::controller::PageController;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::streamselection::{PageHandle, StreamDay, StreamEvent, StreamSelection};

// Top to bottom, as the journal stream lists them: today (no note yet), then earlier days.
const TODAY: &str = "journals/2026-10-28.md";
const DAY1: &str = "journals/2026-10-27.md";
const DAY2: &str = "journals/2026-10-26.md";
const DAY3: &str = "journals/2026-10-24.md";

/// Rows: 0 Poranek, 1 Zadania, 2 its task, 3 Wieczór.
const CONTENT1: &str =
    "- Poranek: kawa z mlekiem\n- Zadania\n\t- [ ] Zadzwonić do Łucji 📅 2026-10-28\n- Wieczór\n";
/// Rows: 0 page properties, 1 Źdźbło, 2 Gęślą.
const CONTENT2: &str = "typ:: dziennik\n\n- Źdźbło trawy\n- Gęślą jaźń\n";
/// A document. Rows: 0 frontmatter, 1 heading, 2 paragraph, 3 list item.
const CONTENT3: &str =
    "---\nbrulion: document\n---\n# Spotkanie\n\nNotatki ze spotkania 🎉.\n\n- punkt pierwszy\n";

struct Stream {
    host: Rc<FakeEditorHost>,
    days: Vec<StreamDay>,
    stream: StreamSelection,
    /// Day1, Day2, Day3 (Today has no note and no controller).
    pages: [Option<PageHandle>; 3],
    events: Vec<StreamEvent>,
}

impl Stream {
    fn new() -> Self {
        Self::with(CONTENT1, CONTENT2, CONTENT3)
    }

    fn with(c1: &str, c2: &str, c3: &str) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(DAY1, c1);
        host.set_file(DAY2, c2);
        host.set_file(DAY3, c3);
        let days: Vec<StreamDay> = [TODAY, DAY1, DAY2, DAY3]
            .iter()
            .map(|p| StreamDay {
                path: p.to_string(),
                date: p[9..19].to_owned(),
            })
            .collect();
        let mut stream = StreamSelection::new();
        stream.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        stream.set_model(&days);
        let mut s = Stream {
            host,
            days,
            stream,
            pages: [None, None, None],
            events: Vec::new(),
        };
        for i in 0..3 {
            s.open(i);
        }
        s
    }

    fn page(&self, i: usize) -> PageHandle {
        self.pages[i].clone().unwrap()
    }

    fn path(i: usize) -> &'static str {
        [DAY1, DAY2, DAY3][i]
    }

    fn open(&mut self, i: usize) {
        let mut page = PageController::new();
        page.set_now("2026-10-28 10:00");
        page.set_save_delay(0);
        page.set_host(Some(self.host.clone() as Rc<dyn EditorHost>));
        page.set_path(Self::path(i));
        let page = Rc::new(RefCell::new(page));
        self.stream.attach(&page);
        self.pages[i] = Some(page);
    }

    fn close(&mut self, i: usize) {
        let page = self.pages[i].take().unwrap();
        self.stream.detach(&page);
    }

    fn selected(&self, i: usize) -> Vec<usize> {
        self.pages[i]
            .as_ref()
            .map(|p| p.borrow().selected_rows())
            .unwrap_or_default()
    }

    /// Select from (page a, row ra) to (page f, row rf) as a tap / Shift+click there does.
    fn span(&mut self, a: usize, ra: isize, f: usize, rf: isize) {
        self.page(a).borrow_mut().select_range(ra, ra);
        assert!(self.stream.extend_to(&self.page(f), rf));
    }

    fn label(&self, i: usize) -> String {
        format!("[[{}]]", self.host.link_target(Self::path(i), ""))
    }

    /// The host's and the days' signals delivered (the host's to the stream first: it connected
    /// first).
    fn pump(&mut self) {
        loop {
            let events = self.host.take_events();
            if events.is_empty() {
                break;
            }
            for e in &events {
                self.stream.handle_host_event(e);
                for page in self.pages.iter().flatten() {
                    page.borrow_mut().handle_host_event(e);
                }
            }
        }
        self.stream.pump();
    }

    /// The stream's signals so far (a QSignalSpy from the test's start).
    fn spy(&mut self) -> &[StreamEvent] {
        self.events.extend(self.stream.take_events());
        &self.events
    }

    fn is_tools(&self, i: usize) -> bool {
        self.stream
            .tools_controller()
            .is_some_and(|t| Rc::ptr_eq(&t, &self.page(i)))
    }

    fn remove_day(&mut self, index: usize) {
        self.days.remove(index);
        let days = self.days.clone();
        self.stream.set_days(&days);
    }
}

fn clip() -> Rc<MemoryClipboard> {
    let c = Rc::new(MemoryClipboard::new());
    set_clipboard(Some(c.clone() as Rc<dyn Clipboard>));
    c
}

fn clipboard_text() -> String {
    clipboard().unwrap().text(ClipboardMode::Clipboard)
}

#[test]
fn span_ranges() {
    // (anchor page, anchor row, focus page, focus row, rows of each day, pages in the span)
    type Row = (
        usize,
        isize,
        usize,
        isize,
        &'static [usize],
        &'static [usize],
        &'static [usize],
        usize,
    );
    let rows: &[(&str, Row)] = &[
        // Down: the anchor to its page's end, the focus page from its first block (after the
        // page properties) to the focus — with the focus block's subtree.
        (
            "down, adjacent days",
            (0, 1, 1, 2, &[1, 2, 3], &[1, 2], &[], 2),
        ),
        (
            "down, a day between whole",
            (0, 3, 2, 2, &[3], &[1, 2], &[1, 2], 3),
        ),
        ("down to a parent", (1, 2, 2, 3, &[], &[2], &[1, 2, 3], 2)),
        // Up: the anchor page from its first block to the anchor, the focus page from the focus on.
        (
            "up, a day between whole",
            (2, 2, 0, 2, &[2, 3], &[1, 2], &[1, 2], 3),
        ),
        ("up from a heading", (2, 1, 1, 2, &[], &[2], &[1], 2)),
        ("up to a parent", (1, 1, 0, 1, &[1, 2, 3], &[1], &[], 2)),
        // An end on the page properties / frontmatter: the first block instead.
        ("focus on page properties", (0, 3, 1, 0, &[3], &[1], &[], 2)),
        ("anchor on frontmatter", (2, 0, 1, 2, &[], &[2], &[1], 2)),
    ];
    for &(name, (a, ra, f, rf, rows1, rows2, rows3, page_count)) in rows {
        let mut s = Stream::new();
        // (The frontmatter is selected alone like a block: then the span starts from it.)
        s.span(a, ra, f, rf);
        assert!(s.stream.active(), "{name}");
        assert_eq!(s.stream.anchor_path(), Stream::path(a), "{name}");
        assert_eq!(s.stream.focus_path(), Stream::path(f), "{name}");
        assert_eq!(s.stream.page_count(), page_count, "{name}");
        assert_eq!(s.selected(0), rows1, "{name}");
        assert_eq!(s.selected(1), rows2, "{name}");
        assert_eq!(s.selected(2), rows3, "{name}");
        let mut count = 0;
        for i in 0..3 {
            let p = s.page(i);
            let p = p.borrow();
            assert!(!p.can_undo(), "{name}"); // selecting edits nothing
            assert_eq!(p.editing_row(), -1, "{name}");
            count += p.selection_count();
        }
        assert_eq!(s.stream.count(), count, "{name}");
        assert!(s.is_tools(f), "{name}");
    }
}

#[test]
fn folded_children_are_counted_as_shown_and_copied() {
    let mut s = Stream::new();
    s.page(0).borrow_mut().set_folded(1, true); // Zadania with its task
    s.span(0, 1, 1, 1);
    assert_eq!(s.selected(0), vec![1, 2, 3]);
    assert_eq!(s.stream.count(), 2 + 1); // Zadania, Wieczór; Źdźbło
    assert!(s.stream.markdown().contains("Zadzwonić do Łucji"));
}

#[test]
fn copy_across_days() {
    let c = clip();
    let mut s = Stream::new();
    s.span(0, 3, 2, 3);
    let expected = format!(
        "{}\n\n- Wieczór\n\n{}\n\n- Źdźbło trawy\n- Gęślą jaźń\n\n{}\n\n# Spotkanie\n\nNotatki ze spotkania 🎉.\n\n- punkt pierwszy",
        s.label(0),
        s.label(1),
        s.label(2)
    );
    assert!(s.label(0).contains("2026-10-27"));
    assert_eq!(s.stream.markdown(), expected);
    let calls = s.host.render_calls();
    let r = s.stream.copy(false);
    assert!(r.ok);
    assert_eq!(r.count, 1 + 2 + 3);
    assert_eq!(r.pages, 3);
    assert_eq!(clipboard_text(), expected);
    // The HTML flavour: offered, rendered once when asked for.
    let mime = c.mime_data(ClipboardMode::Clipboard).unwrap();
    assert!(mime.has_html());
    assert_eq!(s.host.render_calls(), calls);
    assert_eq!(
        mime.html().unwrap(),
        format!("<pre>{}</pre>", brulion_qt::to_html_escaped(&expected))
    );
    let _ = mime.html();
    assert_eq!(s.host.render_calls(), calls + 1);
    // A paste of it in a day is this app's own copy: the Markdown, never converted back.
    assert_eq!(s.page(0).borrow().clipboard_text(), expected);
    // Plain text: the long dates.
    assert!(s.stream.copy(true).ok);
    assert_eq!(
        clipboard_text(),
        "wtorek, 27 października 2026\n• Wieczór\n\n\
         poniedziałek, 26 października 2026\n• Źdźbło trawy\n• Gęślą jaźń\n\n\
         sobota, 24 października 2026\nSpotkanie\n\nNotatki ze spotkania 🎉.\n\n• punkt pierwszy"
    );
    assert!(!c.mime_data(ClipboardMode::Clipboard).unwrap().has_html());
    s.stream.set_locale("en");
    assert!(
        s.stream
            .plain_text()
            .starts_with("Tuesday, October 27, 2026\n• Wieczór\n\nMonday, October 26, 2026\n")
    );
    // Copying edits nothing and keeps the span.
    assert!(s.stream.active());
    for i in 0..3 {
        assert!(!s.page(i).borrow().can_undo());
    }
    assert_eq!(s.host.file(DAY1), CONTENT1);
    assert_eq!(s.host.file(DAY2), CONTENT2);
    assert_eq!(s.host.file(DAY3), CONTENT3);
}

#[test]
fn no_span_nothing_to_copy() {
    clip();
    let mut s = Stream::new();
    assert_eq!(s.stream.copy(false).reason, "empty");
    assert_eq!(s.stream.markdown(), "");
    // No other day holds a selection: a Shift+click selects in its own day.
    assert!(!s.stream.extend_to(&s.page(1), 1));
    assert!(!s.stream.active());
    assert!(!s.stream.others_selected(&s.page(1)));
    s.page(0).borrow_mut().select_range(0, 0);
    assert!(s.stream.others_selected(&s.page(1)));
    assert!(!s.stream.others_selected(&s.page(0)));
}

#[test]
fn detached_days_still_copy() {
    clip();
    let mut s = Stream::new();
    s.span(0, 3, 2, 3);
    let markdown = s.stream.markdown();
    let plain = s.stream.plain_text();
    let count = s.stream.count();
    // Scrolled far away: the anchor day and the day between are destroyed.
    s.close(1);
    s.close(0);
    assert!(s.stream.active());
    assert_eq!(s.stream.markdown(), markdown);
    assert_eq!(s.stream.plain_text(), plain);
    assert_eq!(s.stream.count(), count);
    assert!(s.is_tools(2));
    // The focus day goes too: nothing shows the tools; still copied from the files.
    s.close(2);
    assert!(s.stream.tools_controller().is_none());
    assert!(s.stream.copy(false).ok);
    assert_eq!(clipboard_text(), markdown);
    // Created again (scrolled back): each day takes its part once loaded.
    s.open(1);
    assert_eq!(s.selected(1), vec![1, 2]);
    s.open(0);
    assert_eq!(s.selected(0), vec![3]);
    assert!(s.is_tools(0));
    s.open(2);
    assert_eq!(s.selected(2), vec![1, 2, 3]);
    assert!(s.is_tools(2));
    assert!(s.stream.active());
    assert_eq!(s.stream.markdown(), markdown);
}

// A day dropped without detaching (the C++'s destroyed()): it leaves the span's pages.
#[test]
fn a_dropped_day_leaves() {
    let mut s = Stream::new();
    s.span(0, 3, 2, 3);
    let markdown = s.stream.markdown();
    s.pages[2] = None;
    s.pump();
    assert!(s.is_tools(0)); // the anchor day shows the tools now
    assert!(s.stream.active());
    assert_eq!(s.stream.markdown(), markdown);
    assert_eq!(s.stream.count(), 1 + 2 + 3);
}

#[test]
fn file_changed_while_away() {
    let mut s = Stream::new();
    s.span(0, 3, 2, 3);
    s.close(2);
    // Sync shortens the focus day: its rows are clamped to what is there.
    s.host.external_write(DAY3, "- tylko jeden punkt\n");
    s.pump();
    assert!(
        s.stream
            .markdown()
            .ends_with(&format!("{}\n\n- tylko jeden punkt", s.label(2)))
    );
    s.open(2);
    assert_eq!(s.selected(2), vec![0]);
}

#[test]
fn count_of_day_changed_while_away() {
    clip();
    let mut s = Stream::new();
    s.span(0, 3, 2, 3);
    s.close(2);
    assert_eq!(s.stream.count(), 1 + 2 + 3);
    // Sync rewrites the day scrolled away: the count follows its file, and so does the copy's.
    s.host.external_write(DAY3, "- tylko jeden punkt\n");
    s.pump();
    assert_eq!(s.stream.count(), 1 + 2 + 1);
    let r = s.stream.copy(false);
    assert!(r.ok);
    assert_eq!(r.count, 1 + 2 + 1);
    // Another file changing keeps the span as it is.
    s.host.external_write("Źródła.md", "- źdźbło\n");
    s.pump();
    assert!(s.stream.active());
    assert_eq!(s.stream.count(), 1 + 2 + 1);
}

#[test]
fn count_of_anchor_day_away_when_the_direction_turns() {
    clip();
    let mut s = Stream::new();
    // Down from Źdźbło (Day2 row 1) into Day3: Day2 gives Źdźbło and Gęślą.
    s.span(1, 1, 2, 3);
    assert_eq!(s.stream.count(), 2 + 3);
    s.close(1);
    assert_eq!(s.stream.count(), 2 + 3);
    // The anchor day scrolled away, the focus goes above it: Day2 now gives Źdźbło alone.
    assert!(s.stream.extend_to(&s.page(0), 1));
    assert_eq!(s.selected(0), vec![1, 2, 3]);
    assert_eq!(s.stream.count(), 3 + 1);
    assert_eq!(s.stream.copy(false).count, 3 + 1);
    // And back below it.
    assert!(s.stream.extend_to(&s.page(2), 3));
    assert_eq!(s.stream.count(), 2 + 3);
}

#[test]
fn day_used_on_its_own_ends_the_span() {
    // (A day selected whole already changes nothing: the editor ends the span first.)
    for (action, day) in [
        ("edit", 1),
        ("select", 1),
        ("selectAll", 0),
        ("pick", 1),
        ("fold", 0),
    ] {
        let mut s = Stream::new();
        s.span(0, 1, 2, 1);
        s.spy();
        let changed_before = s
            .spy()
            .iter()
            .filter(|e| **e == StreamEvent::Changed)
            .count();
        {
            let page = s.page(day);
            let mut page = page.borrow_mut();
            match action {
                "edit" => page.start_editing(1, 0),
                "select" => page.select_range(2, 2),
                "selectAll" => page.select_all(),
                "pick" => {
                    page.toggle_selected(1);
                }
                _ => page.set_folded(1, true), // the selected rows shown change
            }
        }
        s.pump();
        assert!(!s.stream.active(), "{action}");
        let changed = s
            .spy()
            .iter()
            .filter(|e| **e == StreamEvent::Changed)
            .count();
        assert!(changed > changed_before, "{action}");
        for i in 0..3 {
            if i != day {
                assert_eq!(s.selected(i), Vec::<usize>::new(), "{action}: day {i}");
            }
        }
        assert!(s.stream.tools_controller().is_none(), "{action}");
        assert_eq!(s.stream.count(), 0, "{action}");
        if action == "edit" {
            assert_eq!(s.page(day).borrow().editing_row(), 1);
        } else {
            assert!(!s.selected(day).is_empty(), "{action}");
        }
    }
}

#[test]
fn clear_clears_every_day() {
    clip();
    let mut s = Stream::new();
    s.span(2, 2, 0, 0);
    s.close(1);
    s.stream.clear();
    assert!(!s.stream.active());
    assert_eq!(s.selected(0), Vec::<usize>::new());
    assert_eq!(s.selected(2), Vec::<usize>::new());
    s.open(1);
    assert_eq!(s.selected(1), Vec::<usize>::new());
    assert_eq!(s.stream.copy(false).reason, "empty");
}

#[test]
fn back_in_the_anchor_day_is_that_day_alone() {
    let mut s = Stream::new();
    s.span(0, 1, 2, 2);
    assert!(s.stream.extend_to(&s.page(0), 3)); // Shift+click back in the anchor day
    assert!(!s.stream.active());
    assert_eq!(s.selected(0), vec![1, 2, 3]);
    assert_eq!(s.selected(1), Vec::<usize>::new());
    assert_eq!(s.selected(2), Vec::<usize>::new());
    assert_eq!(s.page(0).borrow().selection_anchor_row(), 1);
    // From there again into another day: the same anchor.
    assert!(s.stream.extend_to(&s.page(1), 1));
    assert_eq!(s.stream.anchor_row(), 1);
    assert_eq!(s.selected(0), vec![1, 2, 3]);
    assert_eq!(s.selected(1), vec![1]);
}

#[test]
fn from_an_edited_block() {
    let mut s = Stream::new();
    s.page(1).borrow_mut().start_editing(2, 0);
    assert!(s.stream.extend_to(&s.page(2), 1)); // Shift+click in the next day
    assert_eq!(s.page(1).borrow().editing_row(), -1);
    assert_eq!(s.selected(1), vec![2]);
    assert_eq!(s.selected(2), vec![1]);
    // Shift+↓ on the last line of the last block of a day.
    s.stream.clear();
    s.page(0).borrow_mut().start_editing(3, 0);
    assert!(s.stream.extend_by(&s.page(0), 1));
    assert_eq!(s.page(0).borrow().editing_row(), -1);
    assert_eq!(s.selected(0), vec![3]);
    assert_eq!(s.selected(1), vec![1]);
}

#[test]
fn drag_into_another_day() {
    let mut s = Stream::new();
    // Pressed on Poranek, dragged into the second day and on into the third.
    assert!(s.stream.extend_from(&s.page(0), 0, &s.page(1), 2));
    assert_eq!(s.selected(0), vec![0, 1, 2, 3]);
    assert_eq!(s.selected(1), vec![1, 2]);
    assert!(s.stream.extend_from(&s.page(0), 0, &s.page(2), 2));
    assert_eq!(s.selected(1), vec![1, 2]);
    assert_eq!(s.selected(2), vec![1, 2]);
    // Back up into the second day: the third leaves the span.
    assert!(s.stream.extend_from(&s.page(0), 0, &s.page(1), 1));
    assert_eq!(s.selected(1), vec![1]);
    assert_eq!(s.selected(2), Vec::<usize>::new());
    // Within the pressed day: not the stream's (the day selects itself).
    assert!(!s.stream.extend_from(&s.page(0), 0, &s.page(0), 2));
}

fn moved(events: &[StreamEvent]) -> Vec<(String, isize, bool)> {
    events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::FocusMoved { path, row, reveal } => Some((path.clone(), *row, *reveal)),
            _ => None,
        })
        .collect()
}

#[test]
fn keys_across_the_days_edges() {
    let mut s = Stream::new();
    s.spy();
    s.events.clear();
    s.page(0).borrow_mut().select_range(3, 3); // Wieczór, the day's last block
    assert!(!s.page(0).borrow_mut().extend_selection(1)); // the day's own step: nowhere to go
    assert!(s.stream.extend_by(&s.page(0), 1));
    assert_eq!(s.selected(0), vec![3]);
    assert_eq!(s.selected(1), vec![1]); // past the page properties
    let m = moved(s.spy());
    assert_eq!(m.len(), 1);
    // The second day at row 1, scrolled into view (keys).
    assert_eq!(m[0], (DAY2.to_owned(), 1, true));
    assert!(s.stream.extend_by(&s.page(0), 1));
    assert_eq!(s.selected(1), vec![1, 2]);
    assert!(s.stream.extend_by(&s.page(1), 1));
    assert_eq!(s.selected(2), vec![1]); // the document's heading
    assert_eq!(s.stream.page_count(), 3);
    // Back up: the third day leaves, then the second shrinks.
    assert!(s.stream.extend_by(&s.page(2), -1));
    assert_eq!(s.selected(2), Vec::<usize>::new());
    assert_eq!(s.selected(1), vec![1, 2]);
    assert_eq!(s.stream.focus_row(), 2);
    assert!(s.stream.extend_by(&s.page(1), -1));
    assert_eq!(s.selected(1), vec![1]);
    // Into the anchor day again: that day alone.
    assert!(s.stream.extend_by(&s.page(1), -1));
    assert!(!s.stream.active());
    assert_eq!(s.selected(0), vec![3]);
    assert_eq!(s.selected(1), Vec::<usize>::new());
    // The stream's ends: today has no note, nothing above it.
    s.page(0).borrow_mut().select_range(0, 0);
    assert!(!s.stream.extend_by(&s.page(0), -1));
    s.page(2).borrow_mut().select_range(3, 3);
    assert!(!s.stream.extend_by(&s.page(2), 1));
    assert!(!s.stream.active());
    // Nothing selected or edited: no span.
    s.page(2).borrow_mut().clear_selection();
    assert!(!s.stream.extend_by(&s.page(2), -1));
}

#[test]
fn focus_day_away_keys_scroll_there_first() {
    let mut s = Stream::new();
    s.span(0, 3, 2, 1);
    s.close(2);
    s.spy();
    s.events.clear();
    assert!(s.stream.extend_by(&s.page(0), 1));
    let reveal: Vec<&StreamEvent> = s
        .spy()
        .iter()
        .filter(|e| matches!(e, StreamEvent::RevealRequested(_)))
        .collect();
    assert_eq!(reveal, vec![&StreamEvent::RevealRequested(DAY3.to_owned())]);
    assert_eq!(s.stream.focus_row(), 1); // unchanged until the day exists
}

#[test]
fn days_leaving_the_stream() {
    let mut s = Stream::new();
    s.span(0, 3, 2, 3);
    // The day between leaves the list (its note deleted): the span goes on without it.
    s.remove_day(2); // Day2
    assert!(s.stream.active());
    assert_eq!(s.stream.page_count(), 2);
    assert!(!s.stream.markdown().contains("Źdźbło"));
    assert_eq!(s.selected(1), Vec::<usize>::new()); // no longer in the stream's span
    // An end of the span leaves: the span ends.
    s.remove_day(2); // Day3
    assert!(!s.stream.active());
    assert_eq!(s.selected(0), Vec::<usize>::new());
}

#[test]
fn too_large_is_refused() {
    let c = clip();
    let line = format!("- {}\n", "ż".repeat(200)); // 403 bytes in UTF-8
    let big = line.repeat(PageController::CLIPBOARD_LIMIT / 403 + 10);
    let mut s = Stream::with(CONTENT1, &big, CONTENT3);
    s.span(0, 3, 2, 1);
    s.close(1); // the big day between, from its file
    c.set_text("poprzednie", ClipboardMode::Clipboard);
    let r = s.stream.copy(false);
    assert!(!r.ok);
    assert_eq!(r.reason, "tooLarge");
    assert_eq!(clipboard_text(), "poprzednie");
    assert!(s.stream.active());
}

// The days' events reach their owner through the stream: the stream's own changes of a day are
// there too, and never end the span.
#[test]
fn the_days_events_go_to_their_owner() {
    use brulion_app_editor::controller::ControllerEvent;
    let mut s = Stream::new();
    for i in 0..3 {
        s.stream.take_page_events(&s.page(i));
    }
    s.span(0, 3, 2, 1);
    let day2 = s.stream.take_page_events(&s.page(1));
    assert!(day2.contains(&ControllerEvent::SelectionChanged));
    assert!(s.stream.active());
    assert!(s.stream.take_page_events(&s.page(1)).is_empty());
    // A day's own change: its events too, and the span ends.
    s.page(1).borrow_mut().start_editing(1, 0);
    let events = s.stream.take_page_events(&s.page(1));
    assert!(events.contains(&ControllerEvent::EditingRowChanged));
    assert!(!s.stream.active());
    // A detached day's events go back to it.
    s.page(2).borrow_mut().select_range(1, 1);
    s.stream.pump();
    let page = s.page(2);
    s.close(2);
    assert!(
        page.borrow_mut()
            .take_events()
            .contains(&ControllerEvent::SelectionChanged)
    );
}
