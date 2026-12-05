//! `tst_editor_sourcesync.cpp`: source mode's text editor handing its edits to the controller one
//! at a time ([`SourceTextSync`], [`PageController::edit_source_text`]) — random edits, undo and
//! redo, formats, every kind of line ending, text loaded from the controller, the safety net.
//!
//! The C++'s `QTextDocument` (with the source mode's highlighter) is a test-only text editor
//! here: a `String` showing every line break as "\n" (as `QTextCursor::insertText` turns "\r\n",
//! "\r" and "\n" into block separators), its own undo and redo, and a change of formats reported
//! as Qt reports it (the range replaced by the same text). Positions are byte offsets.
//!
//! Not ported: `keystrokeCostsTheEditNotThePage`'s timing (it measures the `QTextDocument`
//! bridge against the whole-text way); its outcome — every keystroke on a 500 KB page handed
//! over as an edit, the same text as handing over whole texts — is
//! [`keystrokes_on_a_long_page_are_edits`].

mod common;

use std::rc::Rc;

use brulion_app_editor::blocktext::shown_text;
use brulion_app_editor::controller::{ControllerEvent as E, PageController, SourceEditResult};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::sourcetextsync::SourceTextSync;
use common::{as_host, pump};

const PAGE: &str = "Notatki/Źródło.md";

/// One edit of the editor's text: `removed` at `from` replaced by `inserted`.
#[derive(Debug, Clone)]
struct Edit {
    from: usize,
    removed: String,
    inserted: String,
}

/// A page in source mode with its "text editor", wired as SourceEditor.qml wires them (the
/// controller's own changes are loaded into the editor when `reloads`).
struct Fixture {
    host: Rc<FakeEditorHost>,
    page: PageController,
    doc: String,
    sync: SourceTextSync,
    reloads: bool,
    undo: Vec<Vec<Edit>>,
    redo: Vec<Vec<Edit>>,
    group: Option<Vec<Edit>>,
}

impl Fixture {
    fn new(content: &str, save_delay: u32, reloads: bool) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(PAGE, content);
        let mut page = PageController::new();
        page.set_now("2026-11-16 10:00");
        page.set_save_delay(save_delay);
        page.set_host(as_host(&host));
        page.set_path(PAGE);
        page.set_source_mode(true);
        let mut f = Fixture {
            host,
            page,
            doc: String::new(),
            sync: SourceTextSync::new(),
            reloads,
            undo: Vec::new(),
            redo: Vec::new(),
            group: None,
        };
        f.doc = shown_text(&f.page.source_text());
        f.sync.set_active(true);
        f.page.take_events();
        f
    }

    /// The editor filled from the controller (the sync inactive meanwhile; the history goes).
    fn load(&mut self) {
        self.sync.set_active(false);
        self.doc = shown_text(&self.page.source_text());
        self.undo.clear();
        self.redo.clear();
        self.sync.set_active(true);
    }

    /// The host's signals and the controller's events after something happened: the controller's
    /// own text changes are loaded into the editor; `echoes` — the events of an edit the sync
    /// handed over — are not.
    fn settle(&mut self, echoes: bool) {
        if echoes {
            self.page.take_events();
        }
        pump(&self.host, &mut self.page);
        let changed = self
            .page
            .take_events()
            .iter()
            .any(|e| matches!(e, E::SourceTextChanged));
        if changed && self.reloads && self.page.source_mode() {
            self.load();
        }
    }

    /// The editor's text changes: `from..to` replaced by `inserted` (its line breaks made
    /// "\n"), the change reported to the sync.
    fn replace(&mut self, from: usize, to: usize, inserted: &str) {
        let inserted = shown_text(inserted);
        let removed = self.doc[from..to].to_owned();
        self.doc.replace_range(from..to, &inserted);
        let edit = Edit {
            from,
            removed,
            inserted,
        };
        self.report(&edit);
        match &mut self.group {
            Some(g) => g.push(edit),
            None => self.undo.push(vec![edit]),
        }
        self.redo.clear();
    }

    fn report(&mut self, edit: &Edit) {
        let doc = self.doc.clone();
        self.sync.contents_change(
            &mut self.page,
            edit.from,
            edit.removed.len(),
            &edit.inserted,
            || doc,
        );
        self.settle(true);
    }

    fn type_at(&mut self, at: usize, text: &str) {
        self.replace(at, at, text);
    }

    /// A change of formats (highlighting, line heights): Qt reports the range replaced by itself.
    fn format(&mut self, from: usize, to: usize) {
        let same = self.doc[from..to].to_owned();
        let edit = Edit {
            from,
            removed: same.clone(),
            inserted: same,
        };
        self.report(&edit);
    }

    /// Steps of the editor's own history, undone (`back`) or redone.
    fn step(&mut self, back: bool) {
        let Some(step) = (if back {
            self.undo.pop()
        } else {
            self.redo.pop()
        }) else {
            return;
        };
        let edits: Vec<Edit> = if back {
            step.iter().rev().cloned().collect()
        } else {
            step.clone()
        };
        for e in edits {
            let (removed, inserted) = if back {
                (e.inserted, e.removed)
            } else {
                (e.removed, e.inserted)
            };
            self.doc
                .replace_range(e.from..e.from + removed.len(), &inserted);
            let edit = Edit {
                from: e.from,
                removed,
                inserted,
            };
            self.report(&edit);
        }
        if back {
            self.redo.push(step)
        } else {
            self.undo.push(step)
        }
    }

    /// The byte offset of the `n`th character of the editor's text (its end past the last).
    fn at_char(&self, n: usize) -> usize {
        self.doc
            .char_indices()
            .nth(n)
            .map_or(self.doc.len(), |(i, _)| i)
    }

    fn chars(&self) -> usize {
        self.doc.chars().count()
    }
}

fn page_of(lines: usize, eol: &str) -> String {
    let mut text = "---\ntytuł: Zażółć\n---\n".replace('\n', eol);
    for i in 0..lines {
        text += &format!(
            "- Wiersz {i}: gęślą jaźń [[Strona {}]] #tag ⏰ jutro 9:00{eol}",
            i % 7
        );
    }
    text
}

/// A small deterministic generator (the C++'s `QRandomGenerator(seed)` stream is Qt's own).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn bounded(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[test]
fn random_edits_keep_the_text_in_step() {
    // Every edit a text editor makes — typing, pastes with line breaks, deletions across lines,
    // undo and redo (several steps at once), edits of one undo step, replacing everything,
    // formats — leaves the controller's text showing exactly the editor's, without one whole
    // text handed over.
    let rows: [(&str, &str, u64); 6] = [
        ("\n", "", 1),
        ("\r\n", "", 2),
        ("\n", "\r\n", 3),
        ("\r", "", 4),
        ("\n", "\r", 5),
        ("\r\n", "", 6),
    ];
    let pieces = [
        "a",
        "ż",
        "\n",
        "zażółć\ngęślą",
        "```\n",
        " ",
        " ",
        "😀",
        "\r\n",
        "x\ry",
        "- [ ] zadanie\n\n",
        "[[link]]",
    ];
    for (eol, mixed, seed) in rows {
        let mut content = page_of(30, eol);
        if !mixed.is_empty() {
            for i in 0..5 {
                content += &format!("- inny koniec {i}{mixed}");
            }
        }
        content += "- ```\n  kod\n  ```";
        let mut f = Fixture::new(&content, 0, true);
        let mut rng = Rng::new(seed);
        for step in 0..400 {
            let n = f.chars();
            let (a, b) = (rng.bounded(n + 1), rng.bounded(n + 1));
            let (from, to) = (f.at_char(a.min(b)), f.at_char(a.max(b)));
            let before = f.page.source_text();
            let op = rng.bounded(11);
            match op {
                0..=2 => {
                    let piece = pieces[rng.bounded(pieces.len())];
                    f.replace(from, to, piece);
                }
                3 => {
                    if from < to {
                        f.replace(from, to, "");
                    }
                }
                4 => f.replace(from, to, "\n"),
                5 => f.step(true),
                6 => f.step(false),
                7 | 9 => f.format(from, to),
                8 => {
                    // The find bar's Replace all: several edits as one undo step.
                    f.group = Some(Vec::new());
                    for _ in 0..3 {
                        let s = f.chars();
                        let x = rng.bounded(s + 1);
                        let y = s.min(x + rng.bounded(5));
                        let (x, y) = (f.at_char(x), f.at_char(y));
                        let piece = pieces[rng.bounded(pieces.len())];
                        f.replace(x, y, piece);
                    }
                    let group = f.group.take().unwrap();
                    f.undo.push(group);
                }
                _ => {
                    let len = f.doc.len();
                    f.replace(0, len, &page_of(3, "\n"));
                }
            }
            assert_eq!(
                shown_text(&f.page.source_text()),
                f.doc,
                "seed {seed}, step {step}, op {op}"
            );
            if op == 7 || op == 9 {
                // Formats only: the file keeps every byte (its line endings too).
                assert_eq!(f.page.source_text(), before, "seed {seed}, step {step}");
            }
        }
        let doc = f.doc.clone();
        f.sync.verify(&mut f.page, &doc);
        assert_eq!(f.sync.differences(), 0);
        assert_eq!(f.sync.whole_texts(), 0);
        assert!(!f.sync.hands_over_whole_text());
        assert!(f.sync.edits() > 300);
        // What is saved is the controller's text, and the blocks take it when leaving.
        assert!(f.page.save());
        assert_eq!(f.host.file(PAGE), f.page.source_text());
    }
}

#[test]
fn line_endings_are_kept() {
    // A CRLF file stays CRLF: typed text and a new line between untouched lines.
    let content = "---\r\ntytuł: Zażółć\r\n---\r\n- a\r\n- b\r\n\r\nKoniec\r\n";
    let mut f = Fixture::new(content, 0, true);
    let b = f.doc.find("- b").unwrap() + 3;
    f.type_at(b, "ę");
    f.type_at(b + "ę".len(), "\n- nowa");
    let expected = "---\r\ntytuł: Zażółć\r\n---\r\n- a\r\n- bę\r\n- nowa\r\n\r\nKoniec\r\n";
    assert_eq!(f.page.source_text(), expected);
    assert_eq!(f.host.file(PAGE), expected);
    assert_eq!(f.sync.whole_texts(), 0);
    f.page.set_source_mode(false);
    assert_eq!(f.page.text(), expected);
}

#[test]
fn formats_change_nothing() {
    // Highlighting, line heights and character formats are no edits: nothing saved, no echo —
    // also over lines with other terminators than the document's.
    let content = page_of(20, "\r\n") + "- LF\n- CR\r- ąę";
    let mut f = Fixture::new(&content, 0, true);
    let all = f.doc.len();
    let report = |f: &mut Fixture, from: usize, to: usize| {
        let same = f.doc[from..to].to_owned();
        let doc = f.doc.clone();
        f.sync
            .contents_change(&mut f.page, from, same.len(), &same, || doc);
    };
    report(&mut f, 0, all);
    let (x, y) = (f.at_char(3), f.at_char(40));
    report(&mut f, x, y);
    let changed = f
        .page
        .take_events()
        .iter()
        .filter(|e| matches!(e, E::SourceTextChanged))
        .count();
    assert_eq!(changed, 0);
    assert!(!f.page.dirty());
    assert_eq!(f.host.file(PAGE), content);
    assert_eq!(f.page.source_text(), content);
}

#[test]
fn text_loaded_from_the_controller_is_no_edit() {
    // A file changed elsewhere while the page is clean: the controller reloads, the editor is
    // filled again (the sync inactive meanwhile), typing goes on in the new text.
    let mut f = Fixture::new("- a\n- b\n", 0, true);
    f.host
        .external_write(PAGE, "- a\n- b zmienione przez Syncthing\n- c\n");
    f.settle(false);
    assert_eq!(f.doc, "- a\n- b zmienione przez Syncthing\n- c\n");
    let end = f.doc.len();
    f.type_at(end, "- dopisane ąę");
    assert_eq!(
        f.page.source_text(),
        "- a\n- b zmienione przez Syncthing\n- c\n- dopisane ąę"
    );
    assert_eq!(f.host.file(PAGE), f.page.source_text());
    assert_eq!(f.sync.whole_texts(), 0);
}

#[test]
fn misplaced_edit_hands_over_whole_texts() {
    // An edit the controller cannot place (its text shorter than the editor's, as if an edit had
    // been lost): the editor's whole text is handed over, now and for the rest of the session.
    let mut f = Fixture::new("- a\n- b\n", 0, false);
    assert_eq!(f.page.edit_source_text(0, 4, ""), SourceEditResult::Applied);
    f.settle(false);
    let end = f.doc.len();
    f.type_at(end, "- c ąę");
    assert!(f.sync.hands_over_whole_text());
    assert_eq!(f.sync.whole_texts(), 1);
    assert_eq!(f.page.source_text(), "- a\n- b\n- c ąę");
    f.type_at(0, "#");
    assert_eq!(f.sync.whole_texts(), 2);
    assert_eq!(f.page.source_text(), "#- a\n- b\n- c ąę");
    assert_eq!(f.host.file(PAGE), f.page.source_text());
    // Text loaded from the controller starts a new session: edits one by one again.
    f.load();
    assert!(!f.sync.hands_over_whole_text());
    f.type_at(1, "!");
    assert_eq!(f.sync.whole_texts(), 2);
    assert_eq!(f.page.source_text(), "#!- a\n- b\n- c ąę");
}

#[test]
fn differences_are_repaired() {
    // The safety net: a controller text that no longer matches the editor's (none is known to
    // happen) is found once typing pauses or before a save, and repaired.
    // (A save delay longer than the sync's: the pause comes first.)
    let mut f = Fixture::new("- a\n- b\n", 4 * SourceTextSync::VERIFY_DELAY_MS, false);
    f.type_at(3, "ą");
    // A wrong report, as if Qt had placed an edit elsewhere.
    assert_eq!(
        f.page.edit_source_text(0, 0, "X"),
        SourceEditResult::Applied
    );
    assert!(f.sync.verify_timer_active());
    let doc = f.doc.clone();
    f.sync.fire_verify_timer(&mut f.page, &doc); // after VERIFY_DELAY_MS
    assert_eq!(f.sync.differences(), 1);
    assert_eq!(f.page.source_text(), "- aą\n- b\n");
    assert!(f.page.save());
    assert_eq!(f.host.file(PAGE), "- aą\n- b\n");
    assert!(f.sync.hands_over_whole_text());

    // Before a save that comes first (no pause in between): the owner verifies, then saves.
    let mut g = Fixture::new("- a\n- b\n", 100000, false);
    g.type_at(3, "ę");
    assert_eq!(
        g.page.edit_source_text(0, 0, "Y"),
        SourceEditResult::Applied
    );
    let doc = g.doc.clone();
    g.sync.verify(&mut g.page, &doc);
    assert!(g.page.save());
    assert_eq!(g.sync.differences(), 1);
    assert_eq!(g.host.file(PAGE), "- aę\n- b\n");

    // And before leaving source mode with it.
    let mut h = Fixture::new("- a\n- b\n", 100000, false);
    h.type_at(7, "ó");
    assert_eq!(h.page.edit_source_text(0, 1, ""), SourceEditResult::Applied);
    let doc = h.doc.clone();
    h.sync.verify(&mut h.page, &doc);
    h.page.set_source_mode(false);
    assert_eq!(h.sync.differences(), 1);
    assert_eq!(h.page.text(), "- a\n- bó\n");
}

#[test]
fn outside_source_mode_nothing_is_handed_over() {
    let mut f = Fixture::new("- a\n", 0, false);
    f.page.set_source_mode(false);
    assert_eq!(f.page.edit_source_text(0, 0, "x"), SourceEditResult::Unfit);
    assert_eq!(f.page.text(), "- a\n");
}

/// `keystrokeCostsTheEditNotThePage` without its timing: a 500 KB page, 60 keystrokes, each
/// handed over as an edit, the same text as handing over the whole text each time.
#[test]
fn keystrokes_on_a_long_page_are_edits() {
    let mut f = Fixture::new(&page_of(9000, "\r\n"), 100000, false);
    assert!(f.page.source_text().len() > 500_000);
    let middle = f.at_char(f.chars() / 2);
    const KEYS: usize = 60;
    for k in 0..KEYS {
        f.type_at(middle + k * "ż".len(), "ż");
    }
    assert_eq!(f.sync.whole_texts(), 0);
    assert!(f.sync.edits() >= KEYS);
    assert_eq!(shown_text(&f.page.source_text()), f.doc);

    // The old way: the editor's whole text on every change.
    let mut old = Fixture::new(&page_of(9000, "\r\n"), 100000, false);
    old.sync.set_active(false);
    for k in 0..KEYS {
        old.type_at(middle + k * "ż".len(), "ż");
        let text = old.doc.clone();
        old.page.set_source_text(&text);
    }
    assert_eq!(old.page.source_text(), f.page.source_text());
}
