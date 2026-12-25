//! Find and replace in one note (`NoteFind`, `pagecontroller_find.cpp`): the find* and replace*
//! functions of `tst_editor_controller.cpp`, every row, plus property tests — a replace-all over
//! Polish, emoji and combining text changes exactly the matches, every other byte stays, one undo
//! gives the exact bytes back.
//!
//! Positions are bytes: the C++'s UTF-16 numbers are converted where they are not ASCII
//! (`brulion-text-offsets`); a source mode position is a byte of the text the source editor shows
//! (every line break one "\n").

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use brulion_app_editor::blocktext::shown_text;
use brulion_app_editor::controller::{ControllerEvent, PageController};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::notefind::{FindTarget, NoteFind, NoteFindEvent};
use proptest::prelude::*;

const PAGE: &str = "Notatki/Strona.md";
const NOW: &str = "2026-10-15 10:00";

struct Fixture {
    _host: Rc<FakeEditorHost>,
    page: Rc<RefCell<PageController>>,
}

impl Fixture {
    fn new(content: &str) -> Self {
        Self::with_delay(content, 0)
    }

    fn with_delay(content: &str, save_delay: u32) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(PAGE, content);
        host.set_file(
            "Inna.md",
            "- Blok z innej strony #inne ^inny1\n- Drugi blok\n",
        );
        let mut page = PageController::new();
        page.set_now(NOW);
        page.set_save_delay(save_delay);
        page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        page.set_path(PAGE);
        Fixture {
            _host: host,
            page: Rc::new(RefCell::new(page)),
        }
    }

    fn text(&self) -> String {
        self.page.borrow().text()
    }

    fn edit(&self, row: isize) -> String {
        self.page.borrow().blocks().edit_text_at(row as usize)
    }

    fn visible(&self, row: usize) -> bool {
        self.page.borrow().blocks().row(row).unwrap().visible
    }

    /// The bar open on this page with `query`, counted.
    fn find(&self, query: &str) -> NoteFind {
        let mut find = NoteFind::new();
        find.set_controller(Some(&self.page));
        find.set_active(true);
        find.set_query(query);
        find.refresh();
        find
    }
}

/// The targets requested since the events were last taken.
fn targets(find: &mut NoteFind) -> Vec<FindTarget> {
    find.take_events()
        .into_iter()
        .filter_map(|e| match e {
            NoteFindEvent::TargetRequested(t) => Some(t),
            _ => None,
        })
        .collect()
}

fn source_requests(find: &mut NoteFind) -> Vec<(Vec<Range<usize>>, String)> {
    find.take_events()
        .into_iter()
        .filter_map(|e| match e {
            NoteFindEvent::SourceReplaceRequested {
                ranges,
                replacement,
            } => Some((ranges, replacement)),
            _ => None,
        })
        .collect()
}

/// The shown text of a target's block: its edit text's range.
fn shown(f: &Fixture, t: &FindTarget) -> String {
    let l = t.location.unwrap();
    f.edit(l.row)[l.from as usize..l.to as usize].to_owned()
}

#[test]
fn find_counts_the_source_and_locates_in_blocks() {
    let content = "# Żółw\n\n- [ ] żółw na liście\n  dalej ZOLW\n- inny\n\n```js\nzolw()\n```\n";
    let f = Fixture::new(content);
    let mut find = f.find("zolw");
    assert_eq!(find.count(), 4);
    assert_eq!(find.applied_query(), "zolw");
    find.take_events();

    let next = |find: &mut NoteFind| {
        find.next();
        targets(find).pop().unwrap()
    };
    let t = next(&mut find); // the query's jump happened in refresh(): the second one now
    assert_eq!(find.current(), 1);
    let l = t.location.unwrap();
    assert_eq!(l.row, 1);
    assert!(l.editable);
    assert_eq!(shown(&f, &t), "żółw");
    let t = next(&mut find);
    assert_eq!(t.location.unwrap().row, 1); // the continuation line, without its indentation
    assert_eq!(shown(&f, &t), "ZOLW");
    let t = next(&mut find);
    assert_eq!(shown(&f, &t), "zolw"); // in the code
    let t = next(&mut find);
    assert_eq!(find.current(), 0); // round again
    assert_eq!(t.location.unwrap().row, 0);
    find.previous();
    assert_eq!(find.current(), 3);
}

#[test]
fn find_in_hidden_parts_says_the_row_only() {
    let f = Fixture::new("- [ ] zadanie\n\n```js\nkod\n```\n\n| a | b |\n|---|---|\n| kot | 2 |\n");
    let text = f.text();
    let page = f.page.borrow();
    // The task marker, the fence's language, a table cell.
    for (what, row) in [("[ ]", 0), ("```js", 1), ("kot", 2)] {
        let place = page.locate_text(text.find(what).unwrap(), what.len());
        assert_eq!(place.row, row, "{what}");
        assert!(!place.editable, "{what}");
    }
    let inside = page.locate_text(text.find("kod").unwrap(), 3);
    assert_eq!(inside.row, 1);
    assert!(inside.editable);
    assert_eq!(&f.edit(1)[inside.from as usize..inside.to as usize], "kod");
    // The list marker is the file's too.
    let marker = page.locate_text(0, 1);
    assert_eq!(marker.row, 0);
    assert!(!marker.editable);
    assert_eq!(page.locate_text(text.len(), 1).row, -1);
    assert_eq!(marker.cell_row, -2); // not in a table
    // Beyond the text, whatever the length.
    assert_eq!(page.locate_text(0, text.len() + 1).row, -1);
    assert_eq!(page.locate_text(usize::MAX, usize::MAX).row, -1);
}

// Code in a list item, with a tab that goes past the column where the item's text begins: the row
// shows the rest of the tab as blanks, which the file does not have.
#[test]
fn find_in_code_behind_a_tab_marks_what_is_shown() {
    let f = Fixture::new("1. Krok\n   ```\n\tżółw = 1\n\t  zolw = 2\n   ```\n");
    assert_eq!(f.edit(0), "Krok\n```\n żółw = 1\n   zolw = 2\n```");
    let mut find = f.find("zolw =");
    assert_eq!(find.count(), 2);
    find.take_events();
    for expected in ["zolw =", "żółw ="] {
        find.next();
        assert_eq!(shown(&f, &targets(&mut find).pop().unwrap()), expected);
    }
    let text = f.text();
    let page = f.page.borrow();
    // The file's own blanks are shown; the tab is the row's only.
    let blanks = page.locate_text(text.find("  zolw").unwrap(), "  zolw".len());
    assert_eq!(blanks.from, f.edit(0).find("  zolw").unwrap() as isize);
    let tab = page.locate_text(text.find("\tżółw").unwrap(), "\tżółw".len());
    assert_eq!((tab.row, tab.editable), (0, false));
}

// A match in a table: its cell — the header row -1, the body's rows from 0, the column by the
// unescaped pipes before it, with or without the leading pipe; the delimiter row no cell.
#[test]
fn find_in_a_table_says_the_cell() {
    let table = "| Rzecz | Cena |\n|---|--:|\n| Farba (galon) | 45 |\n| Żółw \\| kot | 7 |\n";
    let rows: &[(&str, &str, &str, isize, isize)] = &[
        ("header", table, "Cena", -1, 1),
        ("first cell", table, "Farba", 0, 0),
        ("in a cell", table, "galon", 0, 0),
        ("second column", table, "45", 0, 1),
        ("after an escaped pipe", table, "kot", 1, 0),
        ("diacritics, next row", table, "7", 1, 1),
        ("delimiter row", table, "--:", -2, -1),
        (
            "no leading pipe",
            "Rzecz | Cena\n--- | ---\nfarba | 45\n",
            "45",
            0,
            1,
        ),
        (
            "after a list",
            "- lista\n\n| a | b |\n|---|---|\n| x | żółw |\n",
            "żółw",
            0,
            1,
        ),
    ];
    for &(name, content, what, cell_row, cell_column) in rows {
        let f = Fixture::new(content);
        let text = f.text();
        let place = f
            .page
            .borrow()
            .locate_text(text.find(what).unwrap(), what.len());
        assert!(place.row >= 0, "{name}");
        assert!(!place.editable, "{name}");
        assert_eq!(place.cell_row, cell_row, "{name}");
        assert_eq!(place.cell_column, cell_column, "{name}");
        // The find bar's target says it too.
        let mut find = f.find(what);
        find.take_events();
        find.next();
        let t = targets(&mut find);
        assert!(!t.is_empty(), "{name}");
        assert_eq!(
            t.last().unwrap().location.unwrap().cell_row,
            cell_row,
            "{name}"
        );
    }
}

#[test]
fn replace_all_is_one_undo_step_other_blocks_intact() {
    let content = "# Tytuł\r\n\r\n- żółw\r\n\t- ZOLW\r\n- bez zmian   \r\n\r\nakapit żółw i żółw";
    let f = Fixture::with_delay(content, 10000);
    let mut find = f.find("zolw");
    assert_eq!(find.count(), 4);
    assert_eq!(find.replace_all("kot"), 4);
    let replaced = "# Tytuł\r\n\r\n- kot\r\n\t- kot\r\n- bez zmian   \r\n\r\nakapit kot i kot";
    assert_eq!(f.text(), replaced);
    assert_eq!(find.count(), 0);
    assert!(f.page.borrow().dirty());
    f.page.borrow_mut().undo();
    assert_eq!(f.text(), content); // one Ctrl+Z
    assert!(!f.page.borrow().can_undo());
    f.page.borrow_mut().redo();
    assert_eq!(f.text(), replaced);
}

#[test]
fn replace_one_goes_on() {
    let f = Fixture::new("- a kot\n- kot kot\n");
    let mut find = f.find("kot");
    assert_eq!(find.current(), 0);
    find.take_events();
    assert!(find.replace_current("kot i pies")); // what it writes has the query: not found again at once
    assert_eq!(f.text(), "- a kot i pies\n- kot kot\n");
    assert_eq!(find.count(), 3);
    assert_eq!(find.current(), 1);
    assert_eq!(targets(&mut find).last().unwrap().location.unwrap().row, 1);
    f.page.borrow_mut().undo();
    assert_eq!(f.text(), "- a kot\n- kot kot\n");
}

#[test]
fn replace_current_shows_first_without_a_current_match() {
    let f = Fixture::new("- kot\n");
    let mut find = f.find("kot");
    find.set_active(false);
    find.set_active(true);
    find.refresh();
    // Counted without a jump: nothing shown yet, so nothing replaced.
    assert_eq!(find.count(), 1);
    assert_eq!(find.current(), -1);
    assert!(!find.replace_current("pies"));
    assert_eq!(find.current(), 0);
    assert_eq!(f.text(), "- kot\n");
}

#[test]
fn replace_while_editing_keeps_the_editor() {
    let f = Fixture::new("- kot\n- drugi\n");
    f.page.borrow_mut().start_editing(1, 2);
    f.page.borrow_mut().take_events();
    let mut find = f.find("kot");
    assert_eq!(find.replace_all("pies"), 1);
    assert_eq!(f.text(), "- pies\n- drugi\n");
    assert_eq!(f.page.borrow().editing_row(), 1);
    let resets = f
        .page
        .borrow_mut()
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, ControllerEvent::EditTextReset { .. }))
        .count();
    assert!(resets >= 1);
}

#[test]
fn find_recounts_after_edits_without_moving_the_caret() {
    let f = Fixture::new("- kot\n- drugi\n");
    let mut find = f.find("kot");
    assert_eq!(find.count(), 1);
    find.take_events();
    f.page.borrow_mut().start_editing(1, 0);
    f.page.borrow_mut().set_edit_text(1, "kot kot", 7);
    // Debounced: the owner's connection starts the timer, the count follows when it fires.
    find.poll();
    assert_eq!(
        find.timer_interval(),
        Some(brulion_app_editor::notefind::RECOUNT_DELAY_MS)
    );
    assert_eq!(find.count(), 1);
    find.fire_timer();
    assert_eq!(find.count(), 3);
    assert!(targets(&mut find).is_empty());
    assert_eq!(f.page.borrow().cursor_position(), 7);
    assert_eq!(f.page.borrow().editing_row(), 1);
}

#[test]
fn find_reveals_folded_and_zoomed_out() {
    let f = Fixture::new("- a\n\t- b\n\t\t- kot\n- c\n\t- d\n");
    f.page.borrow_mut().set_folded(0, true);
    f.page.borrow_mut().zoom_into(3);
    let find = f.find("kot");
    assert_eq!(find.count(), 1);
    let row = f
        .page
        .borrow()
        .locate_text(f.text().find("kot").unwrap(), 3)
        .row;
    assert_eq!(row, 2);
    assert!(!f.visible(row as usize));
    f.page.borrow_mut().reveal(row);
    assert!(f.visible(row as usize));
    assert_eq!(f.page.borrow().zoom_block(), -1);
}

#[test]
fn find_in_source_mode_counts_text_edit_positions() {
    let content = "pierwsza\r\nżółw\r\n\r\nżółw\r\n";
    // The C++'s TextEdit positions (UTF-16 units of the shown text) in bytes of that text.
    let shown = shown_text(content);
    let at = |utf16: usize| brulion_text_offsets::utf8_offset(&shown, utf16);
    let f = Fixture::new(content);
    f.page.borrow_mut().set_source_mode(true);
    let mut find = NoteFind::new();
    find.set_controller(Some(&f.page));
    find.set_active(true);
    find.set_query("zolw");
    find.refresh();
    assert_eq!(find.count(), 2);
    let t = targets(&mut find).pop().unwrap();
    assert!(t.source);
    assert_eq!(t.location, None);
    assert_eq!(t.source_from, at(9)); // "pierwsza\n"
    assert_eq!(t.source_to, at(13));
    assert_eq!(&shown[t.source_from..t.source_to], "żółw");
    find.next();
    let t = targets(&mut find).pop().unwrap();
    assert_eq!(t.source_from, at(15));

    assert_eq!(find.replace_all("kot"), 2);
    let (ranges, replacement) = source_requests(&mut find).pop().unwrap();
    assert_eq!(replacement, "kot");
    assert_eq!(ranges.len(), 2);
    assert_eq!(ranges[0].start, at(9));
    assert_eq!(ranges[1].start, at(15));
    assert_eq!(ranges[1].end, at(19));
    let first = 0..1;
    assert!(
        !f.page
            .borrow_mut()
            .replace_text_ranges(std::slice::from_ref(&first), "x")
    ); // the TextEdit holds the text
}

#[test]
fn find_in_source_mode_with_the_source_editor_hooked() {
    // (Not in the C++: its TextEdit, connected to sourceReplaceRequested, replaced at once.) The
    // hook's edit reaches the controller before the bar counts again: the next match is shown in
    // the new text, and Replace goes on.
    let f = Fixture::new("- kot\r\n- kot i kot\r\n");
    f.page.borrow_mut().set_source_mode(true);
    let mut find = NoteFind::new();
    let page = f.page.clone();
    find.set_source_replacer(Some(Box::new(move |ranges, replacement| {
        // As SourceTextSync hands a TextEdit's edits over: back to front, one at a time.
        for r in ranges.iter().rev() {
            page.borrow_mut()
                .edit_source_text(r.start, r.len(), replacement);
        }
    })));
    find.set_controller(Some(&f.page));
    find.set_active(true);
    find.set_query("kot");
    find.refresh();
    assert_eq!(find.current(), 0);
    find.take_events();
    assert!(find.replace_current("żółw"));
    assert_eq!(f.page.borrow().source_text(), "- żółw\r\n- kot i kot\r\n");
    assert_eq!(find.count(), 2);
    assert_eq!(find.current(), 0);
    let t = targets(&mut find).pop().unwrap();
    assert_eq!(
        &shown_text(&f.page.borrow().source_text())[t.source_from..t.source_to],
        "kot"
    );
    assert_eq!(find.replace_all("pies"), 2);
    assert_eq!(f.page.borrow().source_text(), "- żółw\r\n- pies i pies\r\n");
    assert_eq!(find.count(), 0);
}

#[test]
fn find_options_and_no_controller() {
    let mut none = NoteFind::new();
    none.set_active(true);
    none.set_query("a");
    none.refresh();
    none.next();
    assert_eq!(none.count(), 0);
    assert_eq!(none.replace_all("b"), 0);

    let f = Fixture::new("- Żółw żółw zolw zółwik\n");
    let mut find = f.find("żółw");
    assert_eq!(find.count(), 4);
    find.set_whole_word(true);
    find.refresh();
    assert_eq!(find.count(), 3);
    find.set_match_diacritics(true);
    find.refresh();
    assert_eq!(find.count(), 2);
    find.set_match_case(true);
    find.refresh();
    assert_eq!(find.count(), 1);
    find.set_query("a\nb"); // pasted: one line
    assert_eq!(find.query(), "a b");
    find.set_query("a\r\nb");
    assert_eq!(find.query(), "a  b");
}

#[test]
fn find_after_an_edit_replaces_only_what_is_shown() {
    // The second match is shown; text before it goes: the third one must not become current.
    let f = Fixture::new("kot a kot b kot\n");
    let mut find = f.find("kot");
    find.next();
    assert_eq!(find.current(), 1);
    find.take_events();
    f.page.borrow_mut().set_edit_text(0, "kot kot b kot", 4);
    find.refresh();
    assert_eq!(find.count(), 3);
    assert_eq!(find.current(), -1);
    assert!(targets(&mut find).is_empty());
    // Replace shows a match first, and only the next one replaces what is shown.
    assert!(!find.replace_current("pies"));
    assert_eq!(f.text(), "kot kot b kot\n");
    let shown_first = targets(&mut find);
    assert_eq!(shown_first.len(), 1);
    assert!(find.current() >= 0);
    assert!(find.replace_current("pies"));
    assert_eq!(f.text().matches("pies").count(), 1);
    assert_eq!(
        f.text().find("pies").unwrap() as isize,
        shown_first[0].location.unwrap().from
    );
}

#[test]
fn find_replace_right_after_an_option_shows_first() {
    let f = Fixture::new("Kot kot\n");
    let mut find = f.find("kot");
    assert_eq!(find.current(), 0);
    find.take_events();
    find.set_match_case(true); // the recount has not run yet
    assert!(!find.replace_current("pies"));
    assert_eq!(f.text(), "Kot kot\n");
    assert_eq!(find.count(), 1);
    assert_eq!(targets(&mut find).len(), 1);
    assert!(find.replace_current("pies"));
    assert_eq!(f.text(), "Kot pies\n");
}

#[test]
fn find_replace_with_the_same_text_goes_on() {
    let f = Fixture::new("- kot kot\n");
    let mut find = f.find("kot");
    assert_eq!(find.current(), 0);
    assert!(!find.replace_current("kot"));
    assert_eq!(find.current(), 1);
    assert!(!f.page.borrow().can_undo());
    assert_eq!(find.replace_all("kot"), 0);
    assert!(!f.page.borrow().can_undo());

    // Source mode: nothing reaches the text area either.
    let source = Fixture::new("- kot kot\n");
    source.page.borrow_mut().set_source_mode(true);
    let mut in_source = source.find("kot");
    in_source.take_events();
    assert!(!in_source.replace_current("kot"));
    assert_eq!(in_source.current(), 1);
    assert_eq!(in_source.replace_all("kot"), 0);
    assert!(source_requests(&mut in_source).is_empty());
}

#[test]
fn find_counts_matches_in_links_and_frontmatter() {
    let f = Fixture::new(
        "---\ntytul: kot\ntagi: [kot]\n---\n- kot\n- [[Kot]] i [x](kot.md)\n- [[inny]] kot\n",
    );
    let mut find = f.find("kot");
    assert_eq!(find.count(), 6);
    assert_eq!(find.frontmatter_matches(), 2);
    assert_eq!(find.link_matches(), 2);
    find.set_query("inny");
    find.refresh();
    assert_eq!(find.frontmatter_matches(), 0);
    assert_eq!(find.link_matches(), 1);
    find.set_query("zadnego");
    find.refresh();
    assert_eq!(find.link_matches(), 0);
}

#[test]
fn origin_here_and_source_positions() {
    // (Not a C++ test function: the origin the bar starts from, in blocks and in source mode.)
    let f = Fixture::new("- kot\r\n- żółw kot\r\n- kot\r\n");
    f.page.borrow_mut().start_editing(1, 0);
    let mut find = NoteFind::new();
    find.set_controller(Some(&f.page));
    find.set_active(true);
    find.set_origin_here(-1);
    find.set_query("kot");
    find.refresh();
    assert_eq!(find.current(), 1); // the first from the block being edited
    f.page.borrow_mut().stop_editing();
    f.page.borrow_mut().set_source_mode(true);
    find.set_active(false);
    find.set_active(true);
    // The source editor's caret after "- kot\n- żółw " (bytes of the shown text).
    find.set_origin_here("- kot\n- żółw ".len() as isize);
    find.set_query("ko");
    find.set_query("kot");
    find.refresh();
    assert_eq!(find.current(), 1);
    assert_eq!(
        brulion_app_editor::notefind::source_position("a\r\nb\rc\r\n", 8),
        6
    );
    assert_eq!(
        brulion_app_editor::notefind::offset_of_source_position("a\r\nb\rc\r\n", 6),
        8
    );
    assert_eq!(
        brulion_app_editor::notefind::offset_of_source_position("a\r\nb", 2),
        3
    );
    assert_eq!(
        brulion_app_editor::notefind::offset_of_source_position("ab", 9),
        2
    );
}

#[test]
fn big_note_waits_longer() {
    let line = "- zażółć gęślą jaźń kot\n";
    let f = Fixture::new(&line.repeat(200 * 1024 / 23 + 1));
    let mut find = f.find("kot");
    assert!(find.count() > 8000);
    f.page.borrow_mut().set_edit_text(0, "pies", 4);
    find.poll();
    assert_eq!(
        find.timer_interval(),
        Some(brulion_app_editor::notefind::RECOUNT_DELAY_BIG_MS)
    );
    // Closed: nothing is counted, nothing waits.
    find.set_active(false);
    assert_eq!(find.timer_interval(), None);
    assert_eq!(find.count(), 0);
    assert_eq!(find.applied_query(), "");
}

// --- Property tests ----------------------------------------------------------------------------

const PIECES: &[&str] = &[
    "kot",
    "Kot",
    "KOT",
    "żółw",
    "zolw",
    "ŻÓŁW",
    "gęślą",
    "jaźń",
    "🦕",
    "👩‍👩‍👧",
    "a\u{301}",
    "e\u{328}",
    "z\u{307}o\u{301}l\u{335}w",
    " ",
    "\u{a0}",
    "[[kot]]",
    "[x](kot.md)",
    "ą",
];

fn page_text() -> impl Strategy<Value = String> {
    let line = (
        prop::sample::select(vec![
            "- ", "\t- ", "- [ ] ", "", "# ", "1. ", "  ~~~", "\t", " \t ",
        ]),
        prop::collection::vec(prop::sample::select(PIECES.to_vec()), 1..6),
        prop::sample::select(vec!["\n", "\r\n"]),
    );
    prop::collection::vec(line, 1..8).prop_map(|lines| {
        let mut out = String::new();
        for (marker, words, eol) in lines {
            out.push_str(marker);
            out.push_str(&words.join(" "));
            out.push_str(eol);
        }
        out
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 200, ..ProptestConfig::default() })]

    #[test]
    fn replace_all_changes_exactly_the_matches(
        content in page_text(),
        query in prop::sample::select(vec!["kot", "zolw", "żółw", "ą", "a", "🦕", "e\u{328}", "w kot", "o"]),
        replacement in prop::sample::select(vec!["pies", "", "żaba", "🐸", "kot", "Ę\u{301}", "a\nb"]),
        match_case in any::<bool>(),
        match_diacritics in any::<bool>(),
        whole_word in any::<bool>(),
    ) {
        let f = Fixture::with_delay(&content, 10000);
        let before = f.text();
        prop_assume!(before == content);
        let mut find = NoteFind::new();
        find.set_controller(Some(&f.page));
        find.set_active(true);
        find.set_query(query);
        find.set_match_case(match_case);
        find.set_match_diacritics(match_diacritics);
        find.set_whole_word(whole_word);
        find.refresh();
        let matches = find.matches().to_vec();
        let line = brulion_app_editor::notefind::one_line(replacement);
        let expected = brulion_text::replace_matches(&before, &matches, &line);
        let n = find.replace_all(replacement);
        let after = f.text();
        if expected == before {
            prop_assert_eq!(n, 0);
            prop_assert_eq!(&after, &before);
            prop_assert!(!f.page.borrow().can_undo());
        } else {
            prop_assert_eq!(n, matches.len());
            prop_assert_eq!(&after, &expected);
            // Untouched bytes stay: between the matches, the text is the same.
            let mut done = 0;
            let mut shift: isize = 0;
            for m in &matches {
                let gap = &before[done..m.start];
                let at = (done as isize + shift) as usize;
                prop_assert_eq!(&after[at..at + gap.len()], gap);
                shift += line.len() as isize - m.len() as isize;
                done = m.end;
            }
            prop_assert_eq!(&after[(done as isize + shift) as usize..], &before[done..]);
            f.page.borrow_mut().undo();
            prop_assert_eq!(f.text(), before.clone());
            prop_assert!(!f.page.borrow().can_undo());
            f.page.borrow_mut().redo();
            prop_assert_eq!(f.text(), expected);
        }
    }

    #[test]
    fn located_matches_show_their_text(
        content in page_text(),
        query in prop::sample::select(vec!["kot", "zolw", "ą", "🦕", "w"]),
    ) {
        let f = Fixture::new(&content);
        prop_assume!(f.text() == content);
        let find = f.find(query);
        let text = f.text();
        for m in find.matches() {
            let place = f.page.borrow().locate_text(m.start, m.len());
            prop_assert!(place.row >= 0);
            if place.editable {
                let edit = f.edit(place.row);
                prop_assert_eq!(&edit[place.from as usize..place.to as usize], &text[m.clone()]);
            } else {
                prop_assert_eq!(place.from, -1);
            }
        }
    }
}
