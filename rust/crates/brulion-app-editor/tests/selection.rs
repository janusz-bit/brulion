//! The block selection of PageController (`tests/app/editor/tst_editor_selection.cpp`, docs/UI.md
//! "Selecting and copying"): ranges with their subtrees (folded children too), Shift+↑/↓ steps,
//! select all (also in a zoom), the selection following edits, undo / redo and external changes,
//! copying (Markdown, the host's HTML, plain text, the size limit, exact characters of an edited
//! block; the HTML rendered only when another application asks for it), cut and delete as one
//! undo step, indenting, moving and task statuses of a range in both note modes, a paste over a
//! selection, block ids a paste must not duplicate (kept after a cut: a move) and HTML pasted
//! from other apps. A [`MemoryClipboard`] per test (the clipboard is the thread's).
//!
//! Positions are byte offsets: the C++ rows' UTF-16 positions are converted where the text before
//! them is not ASCII. Skipped: `LazyHtmlMimeData`'s `formats()` / `data()` (`MimeData` has no
//! formats list: `has_html` / `html` / `html_rendered` instead).

use std::cell::Cell;
use std::rc::Rc;

use brulion_app_editor::blockmove::BlockPlace;
use brulion_app_editor::clipboard::{
    Clipboard, ClipboardMode, MemoryClipboard, MimeData, clipboard, set_clipboard,
};
use brulion_app_editor::controller::{ControllerEvent, PageController};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_text_offsets::utf8_offset;

const PAGE: &str = "Notatki/Strona.md";
const OTHER: &str = "Inna.md";

const OUTLINE: &str = "- a\n\t- a1\n\t- a2\n- b\n\t- b1\n- c\n- d\n";
/// Rows: 0 Zażółć, 1 gęślą (its child), 2 jaźń, 3 łódź, 4 żółw (its child), 5 źdźbło.
const PICKS: &str = "- Zażółć\n\t- gęślą\n- jaźń\n- łódź\n\t- żółw\n- źdźbło\n";

struct Fixture {
    host: Rc<FakeEditorHost>,
    page: PageController,
}

impl Fixture {
    fn new(content: &str) -> Self {
        Self::with_delay(content, 0)
    }

    fn with_delay(content: &str, save_delay: u32) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(PAGE, content);
        host.set_file(OTHER, "- Blok z innej strony ^inny1\n- Drugi blok\n");
        let mut page = PageController::new();
        page.set_now("2026-10-15 10:00");
        page.set_save_delay(save_delay);
        page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        page.set_path(PAGE);
        Fixture { host, page }
    }

    fn text(&self) -> String {
        self.page.text()
    }

    fn selected(&self) -> Vec<usize> {
        self.page.selected_rows()
    }

    fn edges(&self) -> Vec<&'static str> {
        (0..self.page.blocks().count())
            .map(|r| self.page.blocks().row(r).unwrap().selection_edge.name())
            .collect()
    }

    fn edit(&self, row: usize) -> String {
        self.page.blocks().edit_text_at(row)
    }

    fn view(&self, row: usize) -> &'static str {
        self.page.blocks().view_at(row)
    }

    /// The host's signals delivered (what the C++'s event loop did by the next check).
    fn pump(&mut self) {
        loop {
            let events = self.host.take_events();
            if events.is_empty() {
                break;
            }
            for e in &events {
                self.page.handle_host_event(e);
            }
        }
    }

    /// How many of the page's events since the last call are `e`.
    fn count(&mut self, e: &ControllerEvent) -> usize {
        self.page.take_events().iter().filter(|x| *x == e).count()
    }
}

/// A clipboard of the thread's own (the C++: the offscreen platform's).
fn clip() -> Rc<MemoryClipboard> {
    let c = Rc::new(MemoryClipboard::new());
    set_clipboard(Some(c.clone() as Rc<dyn Clipboard>));
    c
}

fn clipboard_text() -> String {
    clipboard().unwrap().text(ClipboardMode::Clipboard)
}

fn set_mime(text: &str, html: &str) {
    let mime = if html.is_empty() {
        MimeData::text(text)
    } else {
        MimeData::with_html(text, html)
    };
    clipboard()
        .unwrap()
        .set_mime_data(mime, ClipboardMode::Clipboard);
}

fn clear_clipboard() {
    clipboard()
        .unwrap()
        .set_mime_data(MimeData::default(), ClipboardMode::Clipboard);
}

fn place(gap: usize, depth: usize) -> BlockPlace {
    BlockPlace { gap, depth }
}

fn escaped(s: &str) -> String {
    brulion_qt::to_html_escaped(s).into_owned()
}

// The page's and the selection's word counts (stats/textstats.h; the page footer).
#[test]
fn stats() {
    let mut f = Fixture::new(
        "---\ntags: [plan]\n---\n# Plan dnia\n\n- [ ] Kupić żółć 📅 2026-10-15\n- [[Sklep|sklep]] biało-czerwony\n```\nkod się nie liczy\n```\n",
    );
    assert!(f.page.loaded());
    let page = f.page.page_stats().unwrap();
    assert_eq!(page.words, 6);
    assert_eq!(page.characters, 9 + 10 + 20);
    assert_eq!(page.characters_no_spaces, 8 + 9 + 19);
    assert_eq!(page.reading_minutes, 1);
    assert_eq!(page.length, f.text().len());
    // Nothing selected: nothing to count; a block selection; a text selection in a block.
    assert!(f.page.selection_stats("").is_none());
    f.page.select_range(2, 3);
    assert_eq!(f.page.selection_stats("").unwrap().words, 4);
    assert_eq!(f.page.selection_stats("**Kupić** żółć").unwrap().words, 2);
    assert_eq!(
        f.page.selection_stats("**Kupić** żółć").unwrap().characters,
        10
    );
    // Source mode counts the source as it is typed.
    f.page.set_source_mode(true);
    let source = f.page.source_text() + "\nJeszcze dwa";
    f.page.set_source_text(&source);
    assert_eq!(f.page.page_stats().unwrap().words, 8);
}

// The page's counts for PageView (counted now here: the module's differences): the same as
// pageStats(), the text of the moment, the page shown now.
#[test]
fn stats_counted_on_a_worker() {
    let mut f =
        Fixture::new("# Zażółć gęślą jaźń\n\n- [ ] Kupić żółć\n- [[Sklep|sklep]] biało-czerwony\n");
    assert_eq!(f.page.count_page_stats(), f.page.page_stats());
    assert_eq!(f.page.page_stats().unwrap().words, 7);
    // The text changed: the second text's counts.
    f.page.set_source_mode(true);
    let source = f.page.source_text() + "\nJeszcze dwa słowa";
    f.page.set_source_text(&source);
    assert_eq!(f.page.count_page_stats().unwrap().words, 10);
    f.page.set_source_mode(false);
    // Another page: its counts.
    f.page.set_path(OTHER);
    assert_eq!(f.page.count_page_stats(), f.page.page_stats());
    assert_eq!(f.page.page_stats().unwrap().words, 6);
    // Not loaded: nothing.
    assert_eq!(PageController::new().count_page_stats(), None);
    assert_eq!(
        PageController::stats_of("- Zażółć gęślą\n"),
        PageController::stats_of("- Zażółć gęślą\n")
    );
}

#[test]
fn ranges_take_whole_subtrees() {
    let mut f = Fixture::new(OUTLINE);
    f.page.set_folded(3, true); // b with its child b1
    f.page.take_events();
    f.page.select_range(1, 3);
    assert_eq!(f.selected(), vec![1, 2, 3, 4]); // the folded b1 too
    assert_eq!(f.page.selection_count(), 3); // what is shown
    assert_eq!(f.page.selection_anchor_row(), 1);
    assert_eq!(f.page.selected_row(), 3);
    assert_eq!(f.page.selection_first_row(), 1);
    assert_eq!(f.page.selection_last_row(), 3);
    assert!(f.page.multi_selection());
    assert!(f.count(&ControllerEvent::SelectionChanged) >= 1);
    assert_eq!(f.edges(), vec!["", "first", "middle", "last", "", "", ""]);
    assert!(f.page.blocks().row(4).unwrap().is_selected);
    // A parent alone brings its children; the band's ends follow.
    f.page.select_range(0, 0);
    assert_eq!(f.selected(), vec![0, 1, 2]);
    assert_eq!(f.edges(), vec!["first", "middle", "last", "", "", "", ""]);
    // Backwards is the same range.
    f.page.select_range(5, 3);
    assert_eq!(f.selected(), vec![3, 4, 5]);
    assert_eq!(f.page.selected_row(), 3);
    // One block: "single"; editing ends a selection.
    f.page.set_selected_row(6);
    assert_eq!(f.edges()[6], "single");
    assert!(!f.page.multi_selection());
    f.page.start_editing(5, 0);
    assert_eq!(f.page.selected_row(), -1);
    assert_eq!(f.page.selection_count(), 0);
    assert_eq!(f.edges().concat(), "");
    // Starting a range stops editing.
    f.page.select_range(5, 6);
    assert_eq!(f.page.editing_row(), -1);
    f.page.clear_selection();
    assert_eq!(f.selected(), Vec::<usize>::new());
    f.page.select_range(-1, 2);
    assert_eq!(f.selected(), Vec::<usize>::new());
}

#[test]
fn frontmatter_is_never_in_a_range() {
    clip();
    let mut f = Fixture::new("---\ntytuł: Zakupy\n---\ntyp:: lista\n\n- mleko\n- chleb\n");
    f.page.select_range(0, 3);
    assert_eq!(f.selected(), vec![2, 3]);
    f.page.select_all();
    assert_eq!(f.selected(), vec![2, 3]);
    f.page.select_range(2, 2);
    assert!(!f.page.extend_selection(-1)); // nothing above the first block
    // A lone frontmatter can still be selected (Esc from its editor).
    f.page.set_selected_row(0);
    assert_eq!(f.selected(), vec![0]);
    assert_eq!(f.page.copy_selection(false).reason, "empty");
}

#[test]
fn shift_arrows_step_over_selected_subtrees() {
    let mut f = Fixture::new(OUTLINE);
    f.page.start_editing(1, 0); // a1
    assert!(f.page.extend_selection(1));
    assert_eq!(f.page.editing_row(), -1);
    assert_eq!(f.selected(), vec![1, 2]);
    assert!(f.page.extend_selection(1));
    assert_eq!(f.selected(), vec![1, 2, 3, 4]);
    assert!(f.page.extend_selection(1)); // over b1, inside b's subtree
    assert_eq!(f.page.selected_row(), 5);
    assert_eq!(f.selected(), vec![1, 2, 3, 4, 5]);
    assert!(f.page.extend_selection(-1));
    assert_eq!(f.page.selected_row(), 4);
    assert_eq!(f.selected(), vec![1, 2, 3, 4]);
    assert!(f.page.extend_selection(-1)); // b1 -> b changes nothing: on to a2
    assert_eq!(f.selected(), vec![1, 2]);
    assert!(f.page.extend_selection(-1));
    assert_eq!(f.selected(), vec![1]);
    assert!(f.page.extend_selection(-1)); // past the anchor: a, with its subtree
    assert_eq!(f.page.selected_row(), 0);
    assert_eq!(f.selected(), vec![0, 1, 2]);
    assert!(!f.page.extend_selection(-1));
    // Down from a parent jumps past its children.
    f.page.select_range(0, 0);
    assert!(f.page.extend_selection(1));
    assert_eq!(f.page.selected_row(), 3);
    // Shrinking from the top.
    f.page.select_range(5, 3);
    assert!(f.page.extend_selection(1));
    assert_eq!(f.selected(), vec![4, 5]);
    // Hidden rows are stepped over.
    f.page.set_folded(3, true);
    f.page.select_range(2, 2);
    assert!(f.page.extend_selection(1));
    assert_eq!(f.page.selected_row(), 3);
    assert!(f.page.extend_selection(1));
    assert_eq!(f.page.selected_row(), 5);
    assert!(f.page.extend_selection(1));
    assert!(!f.page.extend_selection(1));
    assert!(!PageController::new().extend_selection(1));
}

#[test]
fn select_all_and_zoom() {
    let mut f = Fixture::new(OUTLINE);
    f.page.select_all();
    assert_eq!(f.selected().len(), 7);
    assert_eq!(f.page.selection_count(), 7);
    f.page.zoom_into(3); // b
    assert_eq!(f.page.selected_row(), -1); // a zoom ends a selection
    f.page.select_all();
    assert_eq!(f.selected(), vec![3, 4]);
    // The zoomed block cannot be indented, moved, outdented or replaced.
    assert!(!f.page.indent_selection());
    assert!(!f.page.move_selection_up());
    assert!(!f.page.outdent_selection());
    f.page.select_range(4, 4);
    assert!(!f.page.outdent_selection()); // out of the zoom
    f.page.zoom_to(-1);
    assert_eq!(f.page.selected_row(), -1);
}

#[test]
fn selection_follows_edits_undo_and_other_devices() {
    let mut f = Fixture::new(OUTLINE);
    f.page.select_range(3, 5);
    // An edit of another block, then undo / redo.
    f.page.set_body(0, "a zmienione");
    assert_eq!(f.selected(), vec![3, 4, 5]);
    f.page.undo();
    assert_eq!(f.selected(), vec![3, 4, 5]);
    // A change from another device inserts a block above: the rows move with their blocks.
    f.host
        .external_write(PAGE, &format!("- nowy z telefonu\n{}", f.text()));
    f.pump();
    assert!(f.text().starts_with("- nowy z telefonu\n"));
    assert_eq!(f.selected(), vec![4, 5, 6]);
    assert_eq!(f.page.selection_anchor_row(), 4);
    // The selected blocks deleted elsewhere: nothing selected.
    f.host.external_write(PAGE, "- a\n");
    f.pump();
    assert_eq!(f.page.selected_row(), -1);
    assert_eq!(f.page.selection_count(), 0);
}

#[test]
fn copy_puts_markdown_and_html() {
    let c = clip();
    let mut f = Fixture::new(
        "# Plan\n\n- [ ] Kupić żółć i\u{a0}źdźbło\n\t- [x] mleko ✅ 2026-10-15\n- chleb\n\nKoniec\n",
    );
    f.page.select_range(1, 3);
    let r = f.page.copy_selection(false);
    assert!(r.ok);
    assert_eq!(r.count, 3);
    let md = "- [ ] Kupić żółć i\u{a0}źdźbło\n\t- [x] mleko ✅ 2026-10-15\n- chleb";
    assert_eq!(clipboard_text(), md);
    let mime = c.mime_data(ClipboardMode::Clipboard).unwrap();
    assert!(mime.has_html());
    assert_eq!(mime.html().unwrap(), format!("<pre>{}</pre>", escaped(md)));
    assert_eq!(f.page.selection_markdown(), md);
    // As plain text: no markup, no HTML.
    assert!(f.page.copy_selection(true).ok);
    let plain = "☐ Kupić żółć i\u{a0}źdźbło\n  ☑ mleko ✅ 2026-10-15\n• chleb";
    assert_eq!(clipboard_text(), plain);
    assert!(!c.mime_data(ClipboardMode::Clipboard).unwrap().has_html());
    // Nothing selected: nothing copied, the clipboard keeps what it had.
    f.page.clear_selection();
    assert_eq!(f.page.copy_selection(false).reason, "empty");
    assert_eq!(clipboard_text(), plain);
    // The page is untouched by copying.
    assert!(!f.page.can_undo());
}

#[test]
fn copy_renders_html_only_when_asked() {
    for content in [
        "- Zażółć\n\t- gęślą jaźń\n- łódź\n",
        "---\nbrulion: document\n---\n# Nagłówek\n\nAkapit o\u{a0}źdźble.\n\n- punkt\n",
        "| Imię | Wiek |\n|---|---|\n| Łucja | 7 |\n",
        "- <b>nie HTML</b> & \"cudzysłów\" 📅 2026-10-28\n",
    ] {
        let c = clip();
        let mut f = Fixture::new(content);
        assert!(!c.reads_at_once()); // as desktops
        f.page.select_all();
        let md = f.page.selection_markdown();
        assert!(!md.is_empty(), "{content}");
        let calls = f.host.render_calls();
        assert!(f.page.copy_selection(false).ok);
        assert_eq!(f.host.render_calls(), calls);
        let mime = c.mime_data(ClipboardMode::Clipboard).unwrap();
        assert!(mime.text.is_some());
        assert!(mime.has_html());
        assert_eq!(mime.text.as_deref(), Some(md.as_str()));
        assert_eq!(clipboard_text(), md);
        assert_eq!(f.host.render_calls(), calls); // offered, not made
        assert!(!mime.html_rendered());
        let html = format!("<pre>{}</pre>", escaped(&md));
        assert_eq!(mime.html().unwrap(), html);
        assert_eq!(f.host.render_calls(), calls + 1);
        assert!(mime.html_rendered());
        assert_eq!(mime.html().unwrap(), html);
        assert_eq!(f.host.render_calls(), calls + 1); // once
    }
}

// A clipboard that takes every flavour at once (Android, the browser): the HTML now, kept only
// while both flavours fit the limit.
#[test]
fn copy_to_a_clipboard_reading_at_once() {
    let c = Rc::new(MemoryClipboard::reading_at_once());
    set_clipboard(Some(c.clone() as Rc<dyn Clipboard>));
    let mut f = Fixture::new("- Zażółć\n- gęślą jaźń\n");
    f.page.select_all();
    let calls = f.host.render_calls();
    assert!(f.page.copy_selection(false).ok);
    assert_eq!(f.host.render_calls(), calls + 1);
    let mime = c.mime_data(ClipboardMode::Clipboard).unwrap();
    assert!(mime.html_rendered());
    assert_eq!(mime.html().unwrap(), "<pre>- Zażółć\n- gęślą jaźń</pre>");
    // The primary selection where there is one (X11, Wayland).
    let s = Rc::new(MemoryClipboard::with_selection());
    set_clipboard(Some(s.clone() as Rc<dyn Clipboard>));
    assert!(f.page.copy_selection(false).ok);
    assert_eq!(s.text(ClipboardMode::Selection), "- Zażółć\n- gęślą jaźń");
    // A clipboard that takes nothing: never "copied" (what it still holds is read back).
    s.set_refuses(true);
    f.page.select_range(0, 0);
    assert_eq!(f.page.copy_selection(false).reason, "noClipboard");
    set_clipboard(None);
    assert_eq!(f.page.copy_selection(false).reason, "noClipboard");
}

#[test]
fn pasting_own_copy_does_not_render() {
    clip();
    let mut f = Fixture::new("- Zażółć\n- gęślą\n- jaźń\n");
    f.page.select_range(0, 1);
    assert!(f.page.copy_selection(false).ok);
    let calls = f.host.render_calls();
    assert_eq!(f.page.clipboard_text(), "- Zażółć\n- gęślą");
    let at = utf8_offset("jaźń", 4) as isize;
    f.page.start_editing(2, at);
    assert!(f.page.paste_clipboard(2, at, at).row >= 0);
    assert_eq!(f.host.render_calls(), calls);
}

#[test]
fn host_gone_leaves_the_markdown() {
    let c = clip();
    let host = Rc::new(FakeEditorHost::new());
    host.set_file(PAGE, "- Zażółć gęślą jaźń\n");
    let mut page = PageController::new();
    page.set_save_delay(0);
    page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    page.set_path(PAGE);
    page.select_range(0, 0);
    assert!(page.copy_selection(false).ok);
    // The notebook closed before another app asked for the HTML.
    drop(page);
    drop(host);
    let mime = c.mime_data(ClipboardMode::Clipboard).unwrap();
    assert!(mime.has_html());
    assert_eq!(mime.html().unwrap(), "");
    assert_eq!(mime.text.as_deref(), Some("- Zażółć gęślą jaźń"));
}

#[test]
fn lazy_mime_data() {
    let calls = Rc::new(Cell::new(0));
    let counter = calls.clone();
    let mime = MimeData::lazy_html(
        "Zażółć",
        Rc::new(move || {
            counter.set(counter.get() + 1);
            "<p>gęślą jaźń</p>".to_owned()
        }),
    );
    assert!(mime.has_html());
    assert!(!mime.has_image());
    assert_eq!(mime.text.as_deref(), Some("Zażółć"));
    assert_eq!(calls.get(), 0);
    assert!(!mime.html_rendered());
    let _ = mime.html(); // the app quits: made while the notebook is open
    assert_eq!(calls.get(), 1);
    assert!(mime.html_rendered());
    assert_eq!(mime.html().unwrap(), "<p>gęślą jaźń</p>");
    assert_eq!(calls.get(), 1);
    // No render function: no HTML at all.
    let plain = MimeData::text("łódź");
    assert!(!plain.has_html());
    assert_eq!(plain.html(), None);
    // One that renders nothing: offered, but no data.
    let empty = MimeData::lazy_html("łódź", Rc::new(String::new));
    assert!(empty.has_html());
    assert_eq!(empty.html().unwrap(), "");
}

fn too_large_content() -> String {
    let line = format!("- {}\n", "ż".repeat(200)); // 403 bytes in UTF-8
    line.repeat(PageController::CLIPBOARD_LIMIT / 403 + 10)
}

#[test]
fn too_large_is_refused_not_cut() {
    let c = clip();
    let content = too_large_content();
    let mut f = Fixture::new(&content);
    c.set_text("poprzednie", ClipboardMode::Clipboard);
    f.page.select_all();
    let r = f.page.copy_selection(false);
    assert!(!r.ok);
    assert_eq!(r.reason, "tooLarge");
    assert_eq!(clipboard_text(), "poprzednie");
    // A cut that cannot copy deletes nothing.
    assert_eq!(f.page.cut_selection().reason, "tooLarge");
    assert_eq!(f.text(), content);
}

#[test]
fn cut_is_one_undo_step() {
    clip();
    let content = "Wstęp\r\n\r\n- a\r\n\t- a1\r\n- b\r\n- c\r\n";
    let mut f = Fixture::new(content);
    f.page.select_range(1, 3);
    let r = f.page.cut_selection();
    assert!(r.ok);
    assert_eq!(r.count, 3);
    assert_eq!(clipboard_text(), "- a\n\t- a1\n- b");
    assert_eq!(f.text(), "Wstęp\r\n\r\n- c\r\n");
    assert_eq!(f.page.selected_row(), 0); // the block before
    assert_eq!(r.row, Some(0));
    f.page.undo();
    assert_eq!(f.text(), content); // byte for byte, CRLF too
    assert_eq!(f.selected(), vec![1, 2, 3]);
    f.page.redo();
    assert_eq!(f.text(), "Wstęp\r\n\r\n- c\r\n");
    assert_eq!(f.page.selected_row(), 0);
}

#[test]
fn delete_selects_the_block_before() {
    let mut f = Fixture::new(OUTLINE);
    f.page.select_range(3, 5);
    assert_eq!(f.page.delete_selection(), 2);
    assert_eq!(f.text(), "- a\n\t- a1\n\t- a2\n- d\n");
    assert_eq!(f.page.selected_row(), 2);
    f.page.undo();
    assert_eq!(f.text(), OUTLINE);
    assert_eq!(f.selected(), vec![3, 4, 5]);
    // From the top: the new first block.
    f.page.select_range(0, 0);
    assert_eq!(f.page.delete_selection(), 0);
    assert_eq!(f.text(), "- b\n\t- b1\n- c\n- d\n");
    // Everything.
    f.page.select_all();
    assert_eq!(f.page.delete_selection(), -1);
    assert_eq!(f.text(), "");
    assert_eq!(f.page.selected_row(), -1);
    f.page.undo();
    assert_eq!(f.text(), "- b\n\t- b1\n- c\n- d\n");
}

// The toasts' "Undo" after deleting or cutting blocks: undo_step() undoes exactly the edit its
// token names, only while that is the last step of the history.
#[test]
fn toast_undo_names_its_edit() {
    clip();
    let content = "- Zażółć\r\n\t- gęślą\r\n- jaźń\r\n- łódź\r\n";
    let mut f = Fixture::new(content);
    assert!(!f.page.undo_step(&f.page.undo_token())); // nothing to undo yet
    assert!(!f.page.undo_step(""));
    f.page.select_range(0, 2);
    let before = f.page.undo_token();
    f.page.delete_selection();
    let token = f.page.undo_token();
    assert_ne!(token, before);
    assert_eq!(f.text(), "- łódź\r\n");
    assert!(f.page.undo_step(&token));
    assert_eq!(f.text(), content); // byte for byte, CRLF too
    assert_eq!(f.selected(), vec![0, 1, 2]);
    assert!(!f.page.undo_step(&token)); // undone already
    assert_eq!(f.text(), content);
    // Redone: the same edit is the last step again.
    f.page.redo();
    assert!(f.page.undo_step(&token));
    assert_eq!(f.text(), content);

    // Undone with Ctrl+Z, then another edit in its place: the toast's Cofnij undoes nothing.
    f.page.select_range(0, 2);
    f.page.delete_selection();
    let replaced = f.page.undo_token();
    f.page.undo();
    assert_eq!(f.text(), content);
    f.page.set_edit_text(3, "łódka", -1);
    let retyped = f.text();
    assert_ne!(retyped, content);
    assert_ne!(f.page.undo_token(), replaced);
    assert!(!f.page.undo_step(&replaced));
    assert_eq!(f.text(), retyped);
    f.page.undo();
    assert_eq!(f.text(), content);

    // Another edit after it: the toast's Cofnij undoes nothing (not even that edit).
    f.page.select_range(0, 2);
    f.page.delete_selection();
    let stale = f.page.undo_token();
    f.page.set_edit_text(0, "łódka", -1);
    let edited = f.text();
    assert_ne!(edited, "- łódź\r\n");
    assert_ne!(f.page.undo_token(), stale);
    assert!(!f.page.undo_step(&stale));
    assert_eq!(f.text(), edited);

    // Cut: the same.
    let mut g = Fixture::new(content);
    g.page.select_range(2, 3);
    assert!(g.page.cut_selection().ok);
    let cut = g.page.undo_token();
    assert_eq!(g.text(), "- Zażółć\r\n\t- gęślą\r\n");
    // Source mode: no block edits.
    g.page.set_source_mode(true);
    assert!(!g.page.undo_step(&cut));
    g.page.set_source_mode(false);
    assert!(g.page.undo_step(&cut));
    assert_eq!(g.text(), content);

    // A reload resets the history: an old token never undoes a new edit at the same position.
    let mut h = Fixture::new(content);
    h.page.select_range(0, 0);
    h.page.delete_selection();
    let old = h.page.undo_token();
    assert!(h.page.save());
    h.host.external_write(PAGE, "- inna treść\n- druga\n");
    h.pump();
    assert_eq!(h.text(), "- inna treść\n- druga\n");
    h.page.select_range(0, 0);
    h.page.delete_selection();
    assert!(!h.page.undo_step(&old));
    assert_eq!(h.text(), "- druga\n");
}

#[test]
fn indent_outdent_and_move() {
    let mut f = Fixture::new(OUTLINE);
    f.page.select_range(5, 6); // c, d
    assert!(f.page.indent_selection());
    assert_eq!(f.text(), "- a\n\t- a1\n\t- a2\n- b\n\t- b1\n\t- c\n\t- d\n");
    assert_eq!(f.selected(), vec![5, 6]);
    assert!(f.page.outdent_selection());
    assert_eq!(f.text(), OUTLINE);
    // All or nothing.
    f.page.select_range(0, 3);
    assert!(!f.page.indent_selection());
    assert_eq!(f.text(), OUTLINE);
    // Moving a run of siblings with their children; one undo step each.
    f.page.select_range(3, 5);
    assert!(f.page.move_selection_up());
    assert_eq!(f.text(), "- b\n\t- b1\n- c\n- a\n\t- a1\n\t- a2\n- d\n");
    assert_eq!(f.selected(), vec![0, 1, 2]);
    assert!(!f.page.move_selection_up());
    assert!(f.page.move_selection_down());
    assert_eq!(f.text(), OUTLINE);
    f.page.undo();
    assert_eq!(f.text(), "- b\n\t- b1\n- c\n- a\n\t- a1\n\t- a2\n- d\n");
    // A folded parent that gets new children shows them.
    let mut folded = Fixture::new("- a\n\t- a1\n- b\n- c\n");
    folded.page.set_folded(0, true);
    folded.page.select_range(2, 3);
    assert!(folded.page.indent_selection());
    assert!(!folded.page.blocks().row(0).unwrap().collapsed);
}

#[test]
fn document_mode_indents_list_items_only() {
    clip();
    let mut f = Fixture::new("---\nbrulion: document\n---\n# Plan\n\nAkapit\n\n- a\n- b\n- c\n");
    assert!(f.page.document_mode());
    f.page.select_range(2, 4); // a paragraph and list items
    assert!(!f.page.indent_selection());
    f.page.select_range(4, 5);
    assert!(f.page.indent_selection());
    assert_eq!(
        f.text(),
        "---\nbrulion: document\n---\n# Plan\n\nAkapit\n\n- a\n\t- b\n\t- c\n"
    );
    assert!(f.page.outdent_selection());
    assert_eq!(
        f.text(),
        "---\nbrulion: document\n---\n# Plan\n\nAkapit\n\n- a\n- b\n- c\n"
    );
    f.page.select_range(1, 2);
    assert!(f.page.copy_selection(false).ok);
    assert_eq!(clipboard_text(), "# Plan\n\nAkapit");
    // The selection tools offer indenting only where it can happen.
    assert!(!f.page.can_indent_selection());
    f.page.select_range(4, 5);
    assert!(f.page.can_indent_selection());
    f.page.select_range(2, 3); // a paragraph and a list item
    assert!(!f.page.can_indent_selection());
    f.page.clear_selection();
    assert!(!f.page.can_indent_selection());
    let mut outline = Fixture::new(OUTLINE);
    outline.page.select_range(0, 3);
    assert!(outline.page.can_indent_selection());
}

#[test]
fn selection_moved_to_another_place() {
    // Drag to move's drop (blockmove.rs): between any two rows, deeper or shallower; one undo
    // step, the blocks still selected where they went.
    let mut f = Fixture::new(OUTLINE);
    f.page.select_range(5, 5); // c
    assert!(f.page.can_move_selection_to(place(5, 2))); // a child of b1
    assert!(!f.page.can_move_selection_to(place(5, 0))); // where it is
    assert!(f.page.move_selection_to(place(2, 1))); // between a1 and a2
    assert_eq!(f.text(), "- a\n\t- a1\n\t- c\n\t- a2\n- b\n\t- b1\n- d\n");
    assert_eq!(f.selected(), vec![2]);
    assert!(f.page.can_undo());
    f.page.undo();
    assert_eq!(f.text(), OUTLINE);
    assert_eq!(f.selected(), vec![5]);
    // A parent with its children, out of nothing into a folded block: it opens (only that one is
    // a change of folds), the selection counting the blocks shown again.
    f.page.take_events();
    f.page.set_folded(3, true); // b
    let mut folds = f.count(&ControllerEvent::FoldStateChanged);
    assert_eq!(folds, 1);
    f.page.select_range(0, 0); // a with a1, a2
    assert!(f.page.move_selection_to(place(5, 1)));
    assert_eq!(
        f.text(),
        "- b\n\t- b1\n\t- a\n\t\t- a1\n\t\t- a2\n- c\n- d\n"
    );
    assert!(!f.page.blocks().row(0).unwrap().collapsed);
    folds += f.count(&ControllerEvent::FoldStateChanged);
    assert_eq!(folds, 2);
    assert_eq!(f.selected(), vec![2, 3, 4]);
    assert_eq!(f.page.selection_count(), 3);
    // Into a parent that is open: no change of folds.
    f.page.select_range(5, 5); // c
    assert!(f.page.move_selection_to(place(2, 1)));
    assert_eq!(f.count(&ControllerEvent::FoldStateChanged), 0);
    f.page.undo();
    // Picked blocks with gaps, reading mode: nothing.
    let mut picks = Fixture::new(PICKS);
    picks.page.toggle_selected(0);
    picks.page.toggle_selected(3);
    assert!(!picks.page.can_move_selection_to(place(6, 0)));
    assert!(!picks.page.move_selection_to(place(6, 0)));
    f.page.select_range(5, 5);
    f.page.set_read_only(true);
    assert!(!f.page.can_move_selection_to(place(0, 0)));
    assert!(!f.page.move_selection_to(place(0, 0)));
}

#[test]
fn selection_moved_inside_a_zoom() {
    // Zoomed into a block: only inside it, below it; the zoomed block itself never.
    let mut f = Fixture::new(OUTLINE);
    f.page.zoom_into(0); // a
    f.page.select_range(2, 2); // a2
    assert!(f.page.can_move_selection_to(place(1, 1))); // before a1
    assert!(f.page.can_move_selection_to(place(2, 2))); // a child of a1
    assert!(!f.page.can_move_selection_to(place(3, 0))); // out of the zoom
    assert!(!f.page.can_move_selection_to(place(6, 0)));
    assert!(f.page.move_selection_to(place(1, 1)));
    assert_eq!(f.text(), "- a\n\t- a2\n\t- a1\n- b\n\t- b1\n- c\n- d\n");
    f.page.select_range(0, 0);
    assert!(!f.page.can_move_selection_to(place(7, 0)));
    // The zoom's edges: not before the zoomed block (under the child before it), down to its end.
    let mut g = Fixture::new("- a\n\t- a1\n\t\t- a1x\n\t- a2\n\t\t- a2x\n\t\t- a2y\n");
    g.page.zoom_into(3); // a2
    g.page.select_range(4, 4); // a2x
    assert!(!g.page.can_move_selection_to(place(3, 2)));
    assert!(g.page.can_move_selection_to(place(6, 2)));
    assert!(g.page.move_selection_to(place(6, 2)));
    assert_eq!(
        g.text(),
        "- a\n\t- a1\n\t\t- a1x\n\t- a2\n\t\t- a2y\n\t\t- a2x\n"
    );
    // The zoomed block itself never moves.
    g.page.select_range(3, 3);
    assert!(!g.page.can_move_selection_to(place(6, 2)));
    assert!(!g.page.can_move_selection_to(place(4, 2)));
}

#[test]
fn blocks_inserted_from_another_page() {
    // Blocks moved here from another day of the stream: at a place, their nesting below its
    // depth, their block ids kept (the page they leave deletes them); one undo step.
    let mut f = Fixture::new("- poniedziałek\n\t- pranie\n- wtorek\n");
    assert!(f.host.block_id_taken("inny1")); // (Inna.md has it: the page they come from)
    assert!(f.page.can_insert_blocks_at(place(2, 1)));
    assert!(!f.page.can_insert_blocks_at(place(0, 1))); // under nothing
    assert!(!f.page.can_insert_blocks_at(place(1, 0))); // the next block's parent taken away
    let rows = f
        .page
        .insert_blocks_at(place(2, 1), "- zakupy ^inny1\n\t- mleko\n\t- [ ] chleb\n");
    assert_eq!((rows.first, rows.count), (2, 3));
    assert_eq!(
        f.text(),
        "- poniedziałek\n\t- pranie\n\t- zakupy ^inny1\n\t\t- mleko\n\t\t- [ ] chleb\n- wtorek\n"
    );
    f.page.undo();
    assert_eq!(f.text(), "- poniedziałek\n\t- pranie\n- wtorek\n");
    // At the top level, at the page's end; an id this page has already is left out.
    let mut g = Fixture::new("- środa ^sr1\n");
    let end = g
        .page
        .insert_blocks_at(place(1, 0), "- czwartek ^sr1\n- piątek\n");
    assert_eq!((end.first, end.count), (1, 2));
    assert_eq!(g.text(), "- środa ^sr1\n- czwartek\n- piątek\n");
    // At the page's start, in order; redone, they are selected.
    let start = g
        .page
        .insert_blocks_at(place(0, 0), "- poniedziałek\n- wtorek\n");
    assert_eq!((start.first, start.count), (0, 2));
    assert_eq!(
        g.text(),
        "- poniedziałek\n- wtorek\n- środa ^sr1\n- czwartek\n- piątek\n"
    );
    g.page.undo();
    g.page.redo();
    assert_eq!(g.page.editing_row(), -1);
    assert_eq!(g.page.selected_row(), 0);
    // A paragraph at the top level only, never as a child (not even after a list item).
    assert_eq!(
        g.page
            .insert_blocks_at(place(5, 0), "Akapit o łodzi.\n")
            .count,
        1
    );
    assert_eq!(g.page.insert_blocks_at(place(5, 1), "Akapit.\n").count, 0);
    assert_eq!(
        g.page
            .insert_blocks_at(place(5, 1), "Akapit.\n\n- lista\n")
            .count,
        0
    );
    // Nothing to insert, a place it does not take, reading mode.
    assert_eq!(g.page.insert_blocks_at(place(0, 0), "  \n").count, 0);
    assert_eq!(g.page.insert_blocks_at(place(0, 2), "- x\n").count, 0);
    g.page.set_read_only(true);
    assert!(!g.page.can_insert_blocks_at(place(1, 0)));
    assert_eq!(g.page.insert_blocks_at(place(1, 0), "- x\n").count, 0);
}

#[test]
fn task_statuses_of_a_selection() {
    let mut f = Fixture::new("- mleko\n- [x] chleb ✅ 2026-10-14\n\nAkapit\n\n# Nagłówek\n");
    f.page.select_range(0, 3);
    f.page.cycle_selection_tasks(); // the first has none: todo for all that can have one
    assert_eq!(
        f.text(),
        "- [ ] mleko\n- [ ] chleb\n\n- [ ] Akapit\n\n# Nagłówek\n"
    );
    assert_eq!(f.selected(), vec![0, 1, 2, 3]);
    f.page.cycle_selection_tasks();
    assert_eq!(
        f.text(),
        "- [/] mleko\n- [/] chleb\n\n- [/] Akapit\n\n# Nagłówek\n"
    );
    f.page.set_selection_task_status("");
    assert_eq!(f.text(), "- mleko\n- chleb\n\n- Akapit\n\n# Nagłówek\n");
    f.page.undo();
    assert_eq!(
        f.text(),
        "- [/] mleko\n- [/] chleb\n\n- [/] Akapit\n\n# Nagłówek\n"
    );
}

#[test]
fn task_statuses_take_the_rows_between_the_ends() {
    // A parent selected alone (Esc) brings its children along, but Ctrl+Enter changes only it:
    // their statuses and completion dates stay.
    let content =
        "- [ ] Rodzic\n\t- [x] dziecko ✅ 2026-10-01\n\t- [ ] drugie\n- [ ] inny\n\t- [ ] jego\n";
    let mut f = Fixture::new(content);
    f.page.set_selected_row(0);
    assert_eq!(f.page.selection_count(), 3);
    f.page.cycle_selection_tasks();
    assert_eq!(
        f.text(),
        "- [/] Rodzic\n\t- [x] dziecko ✅ 2026-10-01\n\t- [ ] drugie\n- [ ] inny\n\t- [ ] jego\n"
    );
    f.page.set_selection_task_status("todo");
    assert_eq!(f.text(), content);
    // A range: the rows from one end to the other (children between them too), not the
    // children the last block brings along; in either direction.
    f.page.select_range(3, 2);
    assert_eq!(f.selected(), vec![2, 3, 4]);
    f.page.cycle_selection_tasks();
    assert_eq!(
        f.text(),
        "- [ ] Rodzic\n\t- [x] dziecko ✅ 2026-10-01\n\t- [/] drugie\n- [/] inny\n\t- [ ] jego\n"
    );
    f.page.undo();
    f.page.select_all();
    f.page.set_selection_task_status("doing");
    assert_eq!(f.text().matches("[/]").count(), 5);
}

// Ctrl+click / the touch tools' "One by one": single blocks picked into or out of the selection,
// gaps allowed (bullets 1, 3 and 5).
#[test]
fn blocks_picked_one_by_one() {
    clip();
    let mut f = Fixture::new(PICKS);
    assert_eq!(f.page.toggle_selected(0), "added"); // Zażółć with gęślą
    assert_eq!(f.selected(), vec![0, 1]);
    assert!(!f.page.selection_picked()); // one block: a range of one
    assert_eq!(f.page.toggle_selected(2), "added");
    assert_eq!(f.selected(), vec![0, 1, 2]);
    assert!(f.page.selection_picked());
    assert!(f.page.selection_contiguous()); // no gap between them
    assert_eq!(f.page.toggle_selected(5), "added");
    assert_eq!(f.selected(), vec![0, 1, 2, 5]);
    assert!(!f.page.selection_contiguous());
    assert_eq!(f.page.selection_count(), 4);
    assert_eq!(f.page.selection_first_row(), 0);
    assert_eq!(f.page.selection_last_row(), 5);
    assert_eq!(f.page.selected_row(), 5); // both ends on the block picked last
    assert_eq!(f.page.selection_anchor_row(), 5);
    assert!(f.page.multi_selection());
    // A band for each run.
    assert_eq!(f.edges(), vec!["first", "middle", "last", "", "", "single"]);
    // A child of a picked block goes with it.
    assert_eq!(f.page.toggle_selected(1), "inParent");
    assert_eq!(f.selected(), vec![0, 1, 2, 5]);
    // Copied in document order, each with its subtree.
    assert!(f.page.copy_selection(false).ok);
    assert_eq!(clipboard_text(), "- Zażółć\n\t- gęślą\n- jaźń\n- źdźbło");
    assert_eq!(f.page.copy_selection(false).count, 4);
    assert!(f.page.copy_selection(true).ok);
    assert_eq!(clipboard_text(), "• Zażółć\n  • gęślą\n• jaźń\n• źdźbło");
    // Out again: the ends go to the block picked last before it.
    assert_eq!(f.page.toggle_selected(2), "removed");
    assert_eq!(f.selected(), vec![0, 1, 5]);
    assert_eq!(f.page.selected_row(), 5);
    // Gaps: neither indented nor moved, nothing changes.
    assert!(!f.page.indent_selection());
    assert!(!f.page.outdent_selection());
    assert!(!f.page.move_selection_up());
    assert!(!f.page.move_selection_down());
    assert_eq!(f.text(), PICKS);
    assert!(!f.page.can_undo());
    // A range (Shift+click) replaces the picked blocks, from the one picked last.
    f.page.extend_selection_to(3);
    assert_eq!(f.selected(), vec![3, 4, 5]);
    assert!(!f.page.selection_picked());
    assert_eq!(f.page.selection_anchor_row(), 5);
    // A block of a range picked out: the range's other blocks stay.
    assert_eq!(f.page.toggle_selected(5), "removed");
    assert_eq!(f.selected(), vec![3, 4]);
    assert_eq!(f.page.toggle_selected(3), "removed");
    assert_eq!(f.page.selection_count(), 0);
    assert_eq!(f.page.selected_row(), -1);
    // Esc / one block selected again, Shift+↓: ranges as before.
    f.page.toggle_selected(0);
    f.page.toggle_selected(5);
    f.page.set_selected_row(2);
    assert_eq!(f.selected(), vec![2]);
    assert!(!f.page.selection_picked());
    assert_eq!(f.page.toggle_selected(-1), "");
}

#[test]
fn picked_blocks_are_copied_cut_deleted_and_pasted_over() {
    clip();
    let mut f = Fixture::new(PICKS);
    f.page.set_selected_row(0);
    f.page.toggle_selected(3); // Zażółć and łódź with their children
    assert_eq!(f.selected(), vec![0, 1, 3, 4]);
    // Delete: one undo step, which brings them back picked.
    assert_eq!(f.page.delete_selection(), 0);
    assert_eq!(f.text(), "- jaźń\n- źdźbło\n");
    assert_eq!(f.page.selected_row(), 0);
    assert!(!f.page.selection_picked());
    f.page.undo();
    assert_eq!(f.text(), PICKS);
    assert_eq!(f.selected(), vec![0, 1, 3, 4]);
    assert!(f.page.selection_picked());
    assert!(!f.page.selection_contiguous());
    f.page.redo();
    assert_eq!(f.text(), "- jaźń\n- źdźbło\n");
    f.page.undo();
    // Cut.
    let r = f.page.cut_selection();
    assert!(r.ok);
    assert_eq!(r.count, 4);
    assert_eq!(clipboard_text(), "- Zażółć\n\t- gęślą\n- łódź\n\t- żółw");
    assert_eq!(f.text(), "- jaźń\n- źdźbło\n");
    f.page.undo();
    assert_eq!(f.text(), PICKS);
    // A paste over them goes where the first one was.
    let r = f.page.replace_selection("- nowy");
    assert_eq!(r.row, 0);
    assert_eq!(f.text(), "- nowy\n- jaźń\n- źdźbło\n");
    assert_eq!(f.selected(), vec![0]);
    f.page.undo();
    assert_eq!(f.text(), PICKS);
    // Task statuses: the picked blocks, not the children they bring along.
    f.page.cycle_selection_tasks();
    assert_eq!(
        f.text(),
        "- [ ] Zażółć\n\t- gęślą\n- jaźń\n- [ ] łódź\n\t- żółw\n- źdźbło\n"
    );
    f.page.undo();
    assert_eq!(f.text(), PICKS);
}

#[test]
fn picked_blocks_without_gaps_move() {
    let mut f = Fixture::new(OUTLINE);
    f.page.toggle_selected(5); // c
    f.page.toggle_selected(6); // d
    assert!(f.page.selection_picked());
    assert!(f.page.selection_contiguous());
    assert!(f.page.indent_selection());
    assert_eq!(f.text(), "- a\n\t- a1\n\t- a2\n- b\n\t- b1\n\t- c\n\t- d\n");
    assert_eq!(f.selected(), vec![5, 6]);
    f.page.undo();
    assert_eq!(f.text(), OUTLINE);
    assert!(f.page.move_selection_up());
    assert_eq!(f.text(), "- a\n\t- a1\n\t- a2\n- c\n- d\n- b\n\t- b1\n");
    assert_eq!(f.selected(), vec![3, 4]);
    // Picking a parent takes in its picked children.
    let mut g = Fixture::new(OUTLINE);
    g.page.toggle_selected(1); // a1
    g.page.toggle_selected(4); // b1
    assert!(!g.page.selection_contiguous());
    assert_eq!(g.page.toggle_selected(0), "added"); // a, with a1
    assert_eq!(g.selected(), vec![0, 1, 2, 4]);
    assert_eq!(g.page.toggle_selected(0), "removed"); // a1 is not picked on its own any more
    assert_eq!(g.selected(), vec![4]);
}

#[test]
fn the_edited_block_joins_picked_blocks() {
    let mut f = Fixture::new(PICKS);
    f.page.start_editing(2, 1);
    assert_eq!(f.page.toggle_selected(5), "added");
    assert_eq!(f.page.editing_row(), -1);
    assert_eq!(f.selected(), vec![2, 5]);
    assert!(f.page.selection_picked());
    // A picked block deleted on another device: the other one stays, alone.
    f.host
        .external_write(PAGE, "- Zażółć\n\t- gęślą\n- jaźń\n- łódź\n\t- żółw\n");
    f.pump();
    assert_eq!(f.selected(), vec![2]);
    assert!(!f.page.selection_picked());
    // A child of the block being edited: that block is selected (with the child).
    f.page.start_editing(0, 0);
    assert_eq!(f.page.toggle_selected(1), "inParent");
    assert_eq!(f.page.editing_row(), -1);
    assert_eq!(f.selected(), vec![0, 1]);
    // Editing ends the picked selection.
    f.page.toggle_selected(3);
    assert!(f.page.selection_picked());
    f.page.start_editing(2, 0);
    assert_eq!(f.page.selection_count(), 0);
    assert!(!f.page.selection_picked());
    // The page's properties are never picked.
    let mut props = Fixture::new("---\ntytuł: Lista\n---\n- mleko\n- chleb\n");
    assert_eq!(props.page.toggle_selected(0), "");
    assert_eq!(props.page.selection_count(), 0);
}

#[test]
fn paste_over_a_selection_needs_something_to_paste() {
    // A pasted note's YAML frontmatter alone: nothing to paste, nothing deleted.
    let mut f = Fixture::new("- a\n- b\n- c\n");
    f.page.select_range(1, 1);
    let r = f.page.replace_selection("---\ntytuł: x\n---");
    assert_eq!(r.row, -1);
    assert_eq!(f.text(), "- a\n- b\n- c\n");
    assert!(!f.page.can_undo());
    assert_eq!(f.selected(), vec![1]);
    // With blocks after it: only the frontmatter is left out.
    let r = f.page.replace_selection("---\ntytuł: x\n---\n- nowy\n");
    assert_eq!(f.text(), "- a\n- nowy\n- c\n");
    assert_eq!(r.row, 1);
    // Logseq page properties are text: a block of their own (as pasted into a block).
    f.page.select_range(1, 1);
    let r = f.page.replace_selection("status:: done");
    assert!(
        r.row == 1 && f.text().contains("status:: done") && !f.text().contains("nowy"),
        "{}",
        f.text()
    );
}

#[test]
fn the_page_properties_are_never_replaced() {
    // Selected alone (↑ from the first block), they stay: the paste goes in below them.
    let mut f = Fixture::new("---\ntytuł: Zakupy\n---\n- mleko\n");
    f.page.set_selected_row(0);
    assert_eq!(f.selected(), vec![0]);
    let r = f.page.replace_selection("- chleb\n- masło");
    assert_eq!(
        f.text(),
        "---\ntytuł: Zakupy\n---\n- chleb\n- masło\n- mleko\n"
    );
    assert_eq!(r.row, 2);
    assert_eq!(f.selected(), vec![1, 2]);
    f.page.undo();
    assert_eq!(f.text(), "---\ntytuł: Zakupy\n---\n- mleko\n");
    // Logseq page properties too.
    let mut logseq = Fixture::new("typ:: lista\n\n- mleko\n");
    logseq.page.set_selected_row(0);
    logseq.page.replace_selection("- chleb");
    let text = logseq.text();
    let chleb = text.find("- chleb\n");
    assert!(
        text.starts_with("typ:: lista\n")
            && chleb.is_some_and(|c| c > 0 && c < text.find("- mleko\n").unwrap()),
        "{text}"
    );
}

#[test]
fn no_empty_selection_in_between() {
    // Deleting, cutting or pasting over a selection goes from it to the next one at once: an empty
    // one in between would end the touch selection mode. (The C++ records the count at each
    // selectionChanged: one signal, its count the one after.)
    clip();
    let mut f = Fixture::new(OUTLINE);
    f.page.select_range(3, 5);
    f.page.take_events();
    f.page.delete_selection();
    assert_eq!(f.count(&ControllerEvent::SelectionChanged), 1);
    assert_eq!(f.page.selection_count(), 1);
    f.page.select_range(1, 2);
    f.page.take_events();
    assert!(f.page.cut_selection().ok);
    assert_eq!(f.count(&ControllerEvent::SelectionChanged), 1);
    assert_eq!(f.page.selection_count(), 1); // a: the block before the cut
    f.page.select_range(1, 1);
    f.page.take_events();
    f.page.replace_selection("- x\n- y");
    assert_eq!(f.count(&ControllerEvent::SelectionChanged), 1);
    assert_eq!(f.page.selection_count(), 2);
}

#[test]
fn undo_bringing_a_selection_back_stops_editing() {
    let mut f = Fixture::new(OUTLINE);
    f.page.select_range(5, 6);
    assert!(f.page.indent_selection());
    f.page.start_editing(0, 1); // another block edited meanwhile
    assert_eq!(f.page.selection_count(), 0);
    f.page.take_events();
    f.page.undo();
    assert_eq!(f.text(), OUTLINE);
    assert_eq!(f.page.editing_row(), -1);
    assert!(f.count(&ControllerEvent::EditingRowChanged) >= 1);
    assert_eq!(f.selected(), vec![5, 6]);
    f.page.start_editing(0, 1);
    f.page.redo();
    assert_eq!(f.page.editing_row(), -1);
    assert_eq!(f.selected(), vec![5, 6]);
    // Typing is undone into its block, as before.
    f.page.start_editing(0, -1);
    f.page.set_edit_text(0, "a!", 2);
    f.page.undo();
    assert_eq!(f.page.editing_row(), 0);
    assert_eq!(f.page.selection_count(), 0);
}

#[test]
fn paste_replaces_the_selection() {
    let c = clip();
    let mut f = Fixture::new(OUTLINE);
    f.page.select_range(3, 5); // b, b1, c
    let r = f.page.replace_selection("- nowy\r\n\t- pod nowym\r\n");
    assert_eq!(
        f.text(),
        "- a\n\t- a1\n\t- a2\n- nowy\n\t- pod nowym\n- d\n"
    );
    assert_eq!(r.row, 4);
    assert_eq!(f.selected(), vec![3, 4]);
    f.page.undo();
    assert_eq!(f.text(), OUTLINE);
    // Into a nested position: the pasted blocks take the depth of the first selected one.
    f.page.select_range(2, 2); // a2
    f.page.replace_selection("- x\n- y");
    assert_eq!(
        f.text(),
        "- a\n\t- a1\n\t- x\n\t- y\n- b\n\t- b1\n- c\n- d\n"
    );
    // Nothing to paste: nothing happens.
    f.page.select_range(0, 0);
    assert_eq!(f.page.replace_selection("\n\n").row, -1);
    // From the clipboard.
    c.set_text("Akapit z zewnątrz", ClipboardMode::Clipboard);
    f.page.select_range(7, 7);
    f.page.paste_over_selection();
    assert!(
        f.text().ends_with("- c\n- Akapit z zewnątrz\n"),
        "{}",
        f.text()
    );
}

#[test]
fn copy_then_paste_round_trips() {
    clip();
    let content = "- [ ] Kupić\n\t- [x] mleko\n\t\t- 2% ✅ 2026-10-15\n\t- chleb\n- **Pogrubione** [[Strona|link]]\n";
    let mut from = Fixture::new(content);
    from.page.select_all();
    assert!(from.page.copy_selection(false).ok);
    let mut to = Fixture::new("- \n");
    to.page.start_editing(0, 0);
    to.page.paste_clipboard(0, 0, 0);
    assert_eq!(to.text(), content);
    // Into a nested empty item: the structure keeps its relative depths.
    let mut nested = Fixture::new("- x\n\t- \n");
    nested
        .page
        .paste_text(1, 0, 0, &from.page.selection_markdown());
    assert_eq!(
        nested.text(),
        "- x\n\t- [ ] Kupić\n\t\t- [x] mleko\n\t\t\t- 2% ✅ 2026-10-15\n\t\t- chleb\n\t- **Pogrubione** [[Strona|link]]\n"
    );
}

#[test]
fn pasted_ids_are_never_duplicated() {
    clip();
    // A copy: an id another page has (or this one) is dropped.
    let mut f = Fixture::with_delay("- tu ^tu1\n- \n", 100000);
    f.page.paste_text(
        1,
        0,
        0,
        "- Blok z innej strony ^inny1\n- nowy ^wolny1\n- kopia ^tu1\n",
    );
    assert_eq!(
        f.text(),
        "- tu ^tu1\n- Blok z innej strony\n- nowy ^wolny1\n- kopia\n"
    );
    // A cut and paste is a move: the ids go with the blocks (the vault still lists them).
    let mut mv = Fixture::with_delay("- jeden ^id1\n- dwa ^id2\n- trzy\n- \n", 100000);
    mv.page.select_range(0, 1);
    assert!(mv.page.cut_selection().ok);
    assert_eq!(mv.text(), "- trzy\n- \n");
    assert!(mv.host.block_id_taken("id1")); // not saved yet
    mv.page.start_editing(1, 0);
    mv.page.paste_clipboard(1, 0, 0);
    assert_eq!(mv.text(), "- trzy\n- jeden ^id1\n- dwa ^id2\n");
    // A second paste of the same cut is a copy.
    let row = mv.page.insert_block_after(2, "");
    mv.page.paste_text(row, 0, 0, "- jeden ^id1\n- dwa ^id2");
    assert_eq!(
        mv.text(),
        "- trzy\n- jeden ^id1\n- dwa ^id2\n- jeden\n- dwa\n"
    );
    // Pasting a selection over itself keeps its ids.
    let mut own = Fixture::with_delay("- a ^aa1\n- b\n", 100000);
    own.page.save();
    own.page.select_range(0, 0);
    assert!(own.page.copy_selection(false).ok);
    own.page.paste_over_selection();
    assert_eq!(own.text(), "- a ^aa1\n- b\n");
}

#[test]
fn an_in_block_cut_moves_its_id() {
    clip();
    // Ctrl+X of a block's text with its id, Ctrl+V right away: the id goes with it (the saved
    // page and the index still have it).
    let mut f = Fixture::with_delay("- Zadanie ^abc\n- \n", 100000);
    assert!(f.host.block_id_taken("abc"));
    f.page.start_editing(0, 0);
    let length = f.edit(0).len() as isize;
    assert!(f.page.copy_edit_text(0, 0, length, true).ok);
    f.page.set_edit_text(0, "", 0); // the editor removes the cut text
    f.page.start_editing(1, 0);
    f.page.paste_clipboard(1, 0, 0);
    assert_eq!(f.text(), "- \n- Zadanie ^abc\n");
    // A copy (no cut) of it is a copy: the id is not duplicated.
    assert!(f.page.copy_edit_text(1, 0, 12, false).ok);
    f.page.start_editing(0, 0);
    f.page.paste_clipboard(0, 0, 0);
    assert_eq!(f.text(), "- Zadanie\n- Zadanie ^abc\n");
}

#[test]
fn an_undone_cut_is_a_copy() {
    clip();
    let host = Rc::new(FakeEditorHost::new());
    host.set_file(PAGE, "- jeden ^id1\n- dwa\n");
    host.set_file("Nowa.md", "- \n- \n- \n");
    let open = |path: &str| {
        let mut p = PageController::new();
        p.set_save_delay(100000);
        p.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        p.set_path(path);
        p
    };
    let mut a = open(PAGE);
    let mut b = open("Nowa.md");
    a.select_range(0, 0);
    assert!(a.cut_selection().ok);
    a.undo(); // ^id1 is on page A again
    b.start_editing(0, 0);
    b.paste_clipboard(0, 0, 0);
    assert_eq!(b.text(), "- jeden\n- \n- \n");
    // Redone, the cut is a move again.
    a.redo();
    b.start_editing(1, 0);
    b.paste_clipboard(1, 0, 0);
    assert_eq!(b.text(), "- jeden\n- jeden ^id1\n- \n");
    // The cut page closed (saved) after the cut was undone: its file has the id again.
    host.set_file("Trzeci.md", "- trzy ^id3\n");
    let mut c = open("Trzeci.md");
    c.select_range(0, 0);
    assert!(c.cut_selection().ok);
    c.undo();
    c.save();
    drop(c);
    assert!(host.file("Trzeci.md").contains("^id3"));
    b.start_editing(2, 0);
    b.paste_clipboard(2, 0, 0);
    assert_eq!(b.text(), "- jeden\n- jeden ^id1\n- trzy\n");
    drop(a);
}

#[test]
fn pasting_one_list_item() {
    // (content, from, to, pasted, expected): a copied block is its line of Markdown, its marker
    // is not pasted again ("- - jeden").
    let rows: &[(&str, isize, isize, &str, &str)] = &[
        ("- \n", 0, 0, "- jeden", "- jeden\n"),
        (
            "- \n",
            0,
            0,
            "- [ ] Skuć stare płytki 📅 2026-10-13",
            "- [ ] Skuć stare płytki 📅 2026-10-13\n",
        ),
        (
            "- [ ] \n",
            0,
            0,
            "- [x] mleko ✅ 2026-10-15",
            "- [x] mleko ✅ 2026-10-15\n",
        ),
        ("- [ ] \n", 0, 0, "- mleko", "- [ ] mleko\n"),
        // A numbered line from elsewhere may be text ("2025. rok"): as it is.
        ("- \n", 0, 0, "2025. rok", "- 2025. rok\n"),
        ("- \n", 0, 0, "- żółć\r\n", "- żółć\n"),
        ("- ab\n", 1, 1, "- [ ] Skuć", "- aSkućb\n"),
        ("- abc\n", 1, 2, "* dwa", "- adwac\n"),
        ("- x\n\t- \n", 0, 0, "- a1", "- x\n\t- a1\n"),
        ("- \n", 0, 0, "- jeden\n  dalej", "- jeden\n  dalej\n"),
        ("Akapit\n", 0, 6, "- [ ] zadanie", "- [ ] zadanie\n"),
    ];
    for &(content, from, to, pasted, expected) in rows {
        clip();
        let mut f = Fixture::new(content);
        let row = f.page.blocks().count() as isize - 1;
        f.page.start_editing(row, from);
        f.page.paste_text(row, from, to, pasted);
        assert_eq!(f.text(), expected, "{pasted:?} into {content:?}");
        f.page.undo();
        assert_eq!(f.text(), content, "{pasted:?} into {content:?} undone");
    }
}

#[test]
fn pasting_one_copied_numbered_item() {
    clip();
    let mut f = Fixture::new("1. pierwszy\n2. drugi\n\n- \n");
    f.page.select_range(1, 1);
    assert!(f.page.copy_selection(false).ok);
    assert_eq!(clipboard_text(), "2. drugi");
    f.page.start_editing(2, 0);
    f.page.paste_clipboard(2, 0, 0);
    assert_eq!(f.text(), "1. pierwszy\n2. drugi\n\n- drugi\n");
}

#[test]
fn pasting_one_code_item_into_an_empty_bullet() {
    let mut f = Fixture::new("- \n");
    f.page.start_editing(0, 0);
    f.page.paste_text(0, 0, 0, "- ```js\n  let a = 1;\n  ```");
    assert_eq!(f.view(0), "code");
    assert!(
        !f.text().contains("- -") && f.text().contains("let a = 1;"),
        "{}",
        f.text()
    );
}

#[test]
fn html_from_other_apps_becomes_markdown() {
    clip();
    let mut f = Fixture::new("- \n");
    let html = "<h2>Zakupy</h2><ul><li>mleko</li><li><b>chleb</b></li></ul>";
    f.host
        .set_html_to_markdown(html, "## Zakupy\n\n- mleko\n- **chleb**");
    set_mime("Zakupy\nmleko\nchleb", html);
    let converted = f.page.clipboard_text();
    assert!(
        converted.contains("## Zakupy")
            && converted.contains("- mleko")
            && converted.contains("**chleb**"),
        "{converted}"
    );
    // Markdown-looking text is pasted as it is (Obsidian, an editor).
    f.host
        .set_html_to_markdown("<p>- [ ] zadanie</p>", "\\- [ ] zadanie");
    set_mime("- [ ] zadanie\n- **ważne**", "<p>- [ ] zadanie</p>");
    assert_eq!(f.page.clipboard_text(), "- [ ] zadanie\n- **ważne**");
    // This app's own copy: its text is the Markdown.
    let mut source = Fixture::new("Zwykły akapit\n");
    source.page.select_range(0, 0);
    source.page.copy_selection(false);
    assert_eq!(f.page.clipboard_text(), "Zwykły akapit");
    clear_clipboard();
    assert_eq!(f.page.clipboard_text(), "");
    assert_eq!(f.page.paste_clipboard(0, 0, 0).row, -1);
}

// A browser's "Copy image address": the address alone, by its form (no network).
#[test]
fn paste_picture_address() {
    let rows: &[(&str, &str)] = &[
        ("https://example.com/kot.jpg", "https://example.com/kot.jpg"),
        (
            "https://example.com/Zdj%C4%99cie%20%C5%82%C4%85ki.PNG",
            "https://example.com/Zdj%C4%99cie%20%C5%82%C4%85ki.PNG",
        ),
        ("http://x.pl/a.webp?w=200", "http://x.pl/a.webp?w=200"),
        (
            "  https://example.com/łąka.gif \n",
            "https://example.com/łąka.gif",
        ),
        ("https://example.com/strona", ""),
        ("ftp://x.pl/a.png", ""),
        ("https://x.pl/a.png https://x.pl/b.png", ""),
        ("zobacz https://x.pl/a.png", ""),
        ("data:image/png;base64,iVBORw0KGgo=", ""),
        ("https://x.pl/a.png\nhttps://x.pl/b.png", ""),
    ];
    for &(pasted, url) in rows {
        let c = clip();
        let mut f = Fixture::new("- Zdjęcie: \n- dalej\n");
        let at = utf8_offset("Zdjęcie: ", 9) as isize;
        f.page.start_editing(0, at);
        c.set_text(pasted, ClipboardMode::Clipboard);
        let r = f.page.paste_clipboard(0, at, at);
        assert_eq!(r.row, 0, "{pasted:?}");
        assert_eq!(
            r.picture.as_ref().map_or("", |p| p.url.as_str()),
            url,
            "{pasted:?}"
        );
        assert!(r.web_pictures.is_empty());
        let Some(picture) = r.picture else { continue };
        // Pasted as it is: a bare address until the user says otherwise.
        assert_eq!(&f.edit(0)[picture.from..picture.to], url);
        let text = f.text();
        assert!(text.contains(url) && !text.contains("]("), "{text}");
        // "Save to notebook": the picture `![](url)`, one undo step (stored once fetched).
        let (from, to) = (picture.from as isize, picture.to as isize);
        let done = f.page.url_to_picture(0, from, to, url, false);
        assert_eq!(done.row, 0);
        let t = f.text();
        assert!(
            t.starts_with("- Zdjęcie: ")
                && t.contains(&format!("![]({url})"))
                && t.ends_with("\n- dalej\n"),
            "{t}"
        );
        assert_eq!(f.page.web_picture_urls(), vec![url.to_owned()]);
        f.page.undo();
        assert_eq!(f.text(), text);
    }
}

#[test]
fn pasted_picture_address_into_a_link_or_code() {
    let c = clip();
    // Into a link's parentheses: it is a picture (or a link) already.
    let mut f = Fixture::new("- Zdjęcie ![]() i [tu]()\n- ```\n  kod\n  ```\n");
    c.set_text("https://example.com/kot.jpg", ClipboardMode::Clipboard);
    let at = utf8_offset("Zdjęcie ![]() i [tu]()", 12) as isize;
    f.page.start_editing(0, at);
    let r = f.page.paste_clipboard(0, at, at);
    assert!(
        f.text()
            .starts_with("- Zdjęcie ![](https://example.com/kot.jpg) i"),
        "{}",
        f.text()
    );
    assert!(r.picture.is_none());
    // A code block shows no pictures.
    let r = f.page.paste_clipboard(1, 0, 0);
    assert!(r.picture.is_none());
}

// Pasted where the text does not read it as a bare address: nothing is offered (accepting would
// rewrite code, a formula, a comment or an autolink).
#[test]
fn pasted_picture_address_not_bare() {
    let rows: &[(&str, &str)] = &[
        ("Użyj `curl ", "` tutaj"),
        ("Przykład: `", "`"),
        ("Źródło <", "> koniec"),
        ("Wzór $x = ", "$ żółw"),
        ("Ślad %%", "%% dalej"),
        ("Łąka <!-- ", " -->"),
        ("zdjęcie:", ""),
    ];
    let url = "https://example.com/kot.jpg";
    for &(before, after) in rows {
        let c = clip();
        let mut f = Fixture::new(&format!("- {before}{after}\n"));
        let at = before.len() as isize;
        assert_eq!(f.edit(0), format!("{before}{after}"));
        c.set_text(url, ClipboardMode::Clipboard);
        f.page.start_editing(0, at);
        let r = f.page.paste_clipboard(0, at, at);
        assert_eq!(r.row, 0);
        assert_eq!(f.edit(0), format!("{before}{url}{after}"));
        assert!(r.picture.is_none(), "{}", f.text());
    }
}

// A quote and a callout show pictures: the pasted address is offered where it is.
#[test]
fn paste_picture_address_into_a_quote() {
    for page in [
        "> Cytat: \n\nDalej\n",
        "> [!note] Uwaga\n> Zdjęcie żółwia: \n\nDalej\n",
    ] {
        let c = clip();
        let url = "https://example.com/żółw.png";
        let mut f = Fixture::new(page);
        let edit = f.edit(0);
        let at = edit.len() as isize;
        c.set_text(url, ClipboardMode::Clipboard);
        f.page.start_editing(0, at);
        let r = f.page.paste_clipboard(0, at, at);
        let picture = r.picture.expect(page);
        assert_eq!(picture.url, url);
        assert_eq!(&f.edit(0)[picture.from..picture.to], url);
        assert_eq!(f.edit(0), format!("{edit}{url}"));
        let rows = f.page.blocks().count();
        let pasted = f.text();
        let done = f
            .page
            .url_to_picture(0, picture.from as isize, picture.to as isize, url, false);
        assert_eq!(done.row, 0);
        assert_eq!(f.page.blocks().count(), rows);
        assert_eq!(f.edit(0), format!("{edit}![]({url})"));
        assert_eq!(f.text().matches(url).count(), 1);
        assert!(f.text().ends_with("\n\nDalej\n"), "{}", f.text());
        f.page.undo();
        assert_eq!(f.text(), pasted);
    }
}

#[test]
fn url_to_picture_checks_the_text() {
    let mut f = Fixture::new("- Adres https://example.com/kot.jpg i dalej\n");
    let url = "https://example.com/kot.jpg";
    let before = f.text();
    let to = 6 + url.len() as isize;
    // Edited since: the range no longer holds the address — nothing changes.
    assert_eq!(f.page.url_to_picture(0, 7, to + 1, url, false).row, -1);
    assert_eq!(f.page.url_to_picture(0, 6, to - 1, url, false).row, -1);
    assert_eq!(
        f.page
            .url_to_picture(0, 6, to, "https://example.com/pies.jpg", false)
            .row,
        -1
    );
    assert_eq!(f.page.url_to_picture(0, 6, 400, url, false).row, -1);
    assert_eq!(f.page.url_to_picture(5, 6, to, url, false).row, -1);
    assert_eq!(f.page.url_to_picture(0, 0, 5, "Adres", false).row, -1);
    assert_eq!(f.text(), before);
    assert_eq!(f.page.url_to_picture(0, 6, to, url, false).row, 0);
    assert_eq!(
        f.text(),
        "- Adres ![](https://example.com/kot.jpg) i dalej\n"
    );
    // An address with blanks or parentheses goes between angle brackets.
    let mut g = Fixture::new("- x\n");
    let odd = "https://example.com/zdjęcie (1).jpg";
    g.page.replace_range(0, 1, 1, &format!(" {odd}"));
    assert_eq!(
        g.page
            .url_to_picture(0, 2, 2 + odd.len() as isize, odd, false)
            .row,
        0
    );
    assert_eq!(g.text(), "- x ![](<https://example.com/zdjęcie (1).jpg>)\n");
}

#[test]
fn url_to_picture_stores_in_the_notebook() {
    let png = brulion_qt::base64::decode_strict(
        b"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR42mNgAAIAAAUAAen63NgAAAAASUVORK5CYII=",
    )
    .unwrap();
    let c = clip();
    let mut f = Fixture::new("- \n");
    let url = "https://example.com/%C5%82%C4%85ka.png";
    f.host.set_web_picture(url, &png);
    c.set_text(url, ClipboardMode::Clipboard);
    f.page.start_editing(0, 0);
    let r = f.page.paste_clipboard(0, 0, 0);
    let picture = r.picture.expect("a picture's address");
    assert_eq!(picture.url, url);
    f.page.take_events();
    assert_eq!(
        f.page
            .url_to_picture(0, picture.from as isize, picture.to as isize, url, true)
            .row,
        0
    );
    let mut done = Vec::new();
    for _ in 0..3 {
        f.pump();
        f.host.complete_fetches();
        f.pump();
        done.extend(f.page.take_events().into_iter().filter_map(|e| match e {
            ControllerEvent::WebPicturesDownloaded { stored, .. } => Some(stored),
            _ => None,
        }));
    }
    assert_eq!(done, vec![1]);
    assert_eq!(f.text(), "- ![](assets/łąka.png)\n");
}

// A link pasted brings no picture: whatever the page holds already, as plain text, as the HTML
// a browser's address bar gives, as a page's link around a thumbnail.
#[test]
fn pasted_link_offers_no_pictures() {
    let url = "https://www.amazon.pl/dp/B0DBM1CTLM";
    let page = "- Rano ![](https://example.com/kawa.jpg)\n- \n";
    let bar = format!("<meta charset='utf-8'><a href=\"{url}\">{url}</a>");
    let link = format!("<a href=\"{url}\"><span>Słuchawki</span></a>");
    let rows: Vec<(&str, usize, &str, &str)> = vec![
        (page, 1, url, ""),
        (page, 1, url, &bar),
        (page, 1, "Słuchawki", &link),
        // A picture in a code block is no picture; a paste that ends the code block shows it — yet
        // it was not pasted.
        (
            "- ```\n  ![](https://example.com/kod.png)\n- \n",
            1,
            url,
            "",
        ),
        (page, 0, url, ""),
    ];
    for (content, row, text, html) in rows {
        clip();
        let mut f = Fixture::new(content);
        f.host.set_html_to_markdown(&bar, &format!("<{url}>"));
        f.host
            .set_html_to_markdown(&link, &format!("[Słuchawki]({url})"));
        set_mime(text, html);
        let end = f.edit(row).len() as isize;
        f.page.start_editing(row as isize, 0);
        let r = f.page.paste_clipboard(row as isize, end, end);
        assert!(f.text().contains("amazon.pl"), "{}", f.text());
        assert!(
            r.web_pictures.is_empty(),
            "{:?} in: {}",
            r.web_pictures,
            f.text()
        );
        assert!(r.picture.is_none());
    }
}

// A day of the journal (its own controller among the stream's days) with a picture from the
// internet in another day: a link pasted offers none.
#[test]
fn pasted_link_in_a_journal_day() {
    clip();
    let mut f = Fixture::new("- Wpis bez obrazów\n- \n");
    f.host.set_file(
        "journals/2026-10-14.md",
        "- Wczoraj ![](https://example.com/wczoraj.jpg)\n",
    );
    let mut yesterday = PageController::new();
    yesterday.set_host(Some(f.host.clone() as Rc<dyn EditorHost>));
    yesterday.set_path("journals/2026-10-14.md");
    assert_eq!(yesterday.web_picture_urls().len(), 1);
    set_mime("https://www.amazon.pl/dp/B0DBM1CTLM", "");
    f.page.start_editing(1, 0);
    assert!(f.page.paste_clipboard(1, 0, 0).web_pictures.is_empty());
}

// HTML of a web page with pictures: they come as `![alt](https://…)`; the paste names the new
// ones (not data: pictures, not those on the page already) for "Save to notebook".
#[test]
fn pasted_html_names_its_web_pictures() {
    clip();
    let mut f = Fixture::new("- Już jest ![](https://example.com/stary.png)\n- \n");
    let html = "<p>Kot <img src=\"https://example.com/kot.jpg\" alt=\"Mój kot\"> i pies \
                <img src=\"https://example.com/pies.webp\"> <img src=\"data:image/png;base64,iVBORw0KGgo=\"> \
                <img src=\"https://example.com/stary.png\"></p>";
    f.host.set_html_to_markdown(
        html,
        "Kot ![Mój kot](https://example.com/kot.jpg) i pies \n![image](https://example.com/pies.webp) \n\
         ![image](data:image/png;base64,iVBORw0KGgo=) \n![image](https://example.com/stary.png)",
    );
    set_mime("Kot i pies", html);
    f.page.start_editing(1, 0);
    let r = f.page.paste_clipboard(1, 0, 0);
    assert!(
        f.text().contains("![Mój kot](https://example.com/kot.jpg)"),
        "{}",
        f.text()
    );
    assert_eq!(
        r.web_pictures,
        vec![
            "https://example.com/kot.jpg",
            "https://example.com/pies.webp"
        ]
    );
    assert!(r.picture.is_none());
    // This app's own copy brings nothing new to offer.
    let mut source = Fixture::new("- ![](https://example.com/inny.png)\n");
    source.page.select_range(0, 0);
    source.page.copy_selection(false);
    let mut g = Fixture::new("- \n");
    assert!(g.page.paste_clipboard(0, 0, 0).web_pictures.is_empty());
    // Over selected blocks: the same.
    let html2 = "<p>Kot <img src=\"https://example.com/kot2.jpg\"></p>";
    let mut h = Fixture::new("- a\n- b\n");
    h.host
        .set_html_to_markdown(html2, "Kot ![image](https://example.com/kot2.jpg)");
    set_mime("Kot", html2);
    h.page.select_range(1, 1);
    assert_eq!(
        h.page.paste_over_selection().web_pictures,
        vec!["https://example.com/kot2.jpg"]
    );
}

#[test]
fn own_copies_are_their_markdown() {
    let rows: &[(&str, &str)] = &[
        // This app's HTML (io::clipboardHtml marks it): also after a restart.
        (
            "Zwykły akapit po restarcie",
            "<meta charset=\"utf-8\"><meta name=\"generator\" content=\"Brulion\"><p>Inny tekst</p>",
        ),
        // What only Markdown says (an HTML rendering loses it): the text is pasted.
        ("Akapit ^abc123", "<p>Akapit</p>"),
        ("Akapit\ntyp:: plan", "<p>Akapit typ plan</p>"),
        ("Zadanie 📅 2026-10-20", "<p>Zadanie</p>"),
        ("Lekarz ⏰ 2026-10-20 09:00", "<p>Lekarz</p>"),
        (
            "Wzór $$x^2$$ i przypis[^1]",
            "<p>Wzór <i>x</i>2 i przypis1</p>",
        ),
    ];
    for &(text, html) in rows {
        clip();
        let f = Fixture::new("- \n");
        // (QTextDocument's Markdown of the HTML: what a conversion would give instead.)
        f.host.set_html_to_markdown(html, "skonwertowany HTML");
        set_mime(text, html);
        assert_eq!(f.page.clipboard_text(), text);
    }
}

#[test]
fn the_last_copy_is_recognised_with_other_line_breaks() {
    clip();
    let mut f = Fixture::new("Pierwszy akapit\n\nDrugi akapit\n");
    f.host.set_html_to_markdown("<p>Pierwszy</p>", "Pierwszy");
    f.page.select_all();
    assert!(f.page.copy_selection(false).ok);
    // Through a Windows clipboard.
    set_mime("Pierwszy akapit\r\n\r\nDrugi akapit\r\n", "<p>Pierwszy</p>");
    assert_eq!(
        f.page.clipboard_text(),
        "Pierwszy akapit\r\n\r\nDrugi akapit\r\n"
    );
}

#[test]
fn copy_edit_text_keeps_every_character() {
    let c = clip();
    let mut f = Fixture::new("- [ ] Jadę w\u{a0}góry z\u{a0}Anią 📅 2026-10-20\n");
    let edit = f.edit(0);
    assert_eq!(edit, "Jadę w\u{a0}góry z\u{a0}Anią 📅 2026-10-20");
    let (from, to) = (
        utf8_offset(&edit, 5) as isize,
        utf8_offset(&edit, 18) as isize,
    );
    assert!(f.page.copy_edit_text(0, from, to, false).ok);
    assert_eq!(clipboard_text(), "w\u{a0}góry z\u{a0}Anią");
    assert!(f.page.copy_edit_text(0, to, from, false).ok); // either order
    assert_eq!(clipboard_text(), "w\u{a0}góry z\u{a0}Anią");
    assert_eq!(f.page.copy_edit_text(0, 3, 3, false).reason, "empty");
    assert_eq!(f.page.copy_edit_text(9, 0, 3, false).reason, "empty");
    assert!(!c.mime_data(ClipboardMode::Clipboard).unwrap().has_html()); // characters: no HTML
    // Inside a character: it is never cut (the end of "ę" stands after it).
    assert!(f.page.copy_edit_text(0, 0, 4, false).ok);
    assert_eq!(clipboard_text(), "Jadę");
}

#[test]
fn read_only_pages_refuse_edits_of_the_selection() {
    clip();
    let mut f = Fixture::new(OUTLINE);
    f.page.select_range(3, 5);
    f.page.set_read_only(true);
    f.page.take_events();
    assert_eq!(
        f.page.cut_selection(),
        brulion_app_editor::controller::selection::CopyResult {
            ok: false,
            reason: "readingMode",
            count: 0,
            row: Some(-1)
        }
    );
    assert_eq!(f.page.delete_selection(), -1);
    assert!(!f.page.indent_selection());
    assert_eq!(f.page.replace_selection("- x").reason, "readingMode");
    assert_eq!(f.page.paste_text(0, 0, 0, "x").reason, "readingMode");
    assert_eq!(f.page.paste_clipboard(0, 0, 0).reason, "readingMode");
    assert!(f.count(&ControllerEvent::EditRefused) >= 6);
    // Copying reads only.
    assert!(f.page.copy_selection(false).ok);
    assert_eq!(f.text(), OUTLINE);
}
