//! The tests' page on a fake host (`tst_editor_controller.cpp`'s `Fixture`), shared by the test
//! files. The C++ host's signals reach the page at once (direct connections); here the test hands
//! them over with [`Fixture::pump`] where the C++ emitted them.
#![allow(dead_code)]

use std::rc::Rc;

use brulion_app_editor::clipboard::{self, MemoryClipboard};
use brulion_app_editor::controller::{ControllerEvent, MergeOutcome, PageController};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::model::{ModelEvent, RowData};

pub const PAGE: &str = "Notatki/Strona.md";
pub const NOW: &str = "2026-10-15 10:00";

/// A page controller on `content` at [`PAGE`] (and `Inna.md` beside it, as the C++ fixture).
pub struct Fixture {
    pub host: Rc<FakeEditorHost>,
    pub page: PageController,
    /// This thread's clipboard, a fresh one for each fixture.
    pub clipboard: Rc<MemoryClipboard>,
}

impl Fixture {
    pub fn new(content: &str) -> Self {
        Self::with_delay(content, 0)
    }

    pub fn with_delay(content: &str, save_delay: u32) -> Self {
        Self::at(content, save_delay, PAGE, &[])
    }

    pub fn at(content: &str, save_delay: u32, path: &str, others: &[&str]) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(path, content);
        host.set_file(
            "Inna.md",
            "- Blok z innej strony #inne ^inny1\n- Drugi blok\n",
        );
        for other in others {
            host.set_file(other, "- inna strona o tej nazwie\n");
        }
        let clipboard = install_clipboard();
        let mut page = PageController::new();
        page.set_now(NOW);
        page.set_save_delay(save_delay);
        page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        page.set_path(path);
        host.take_events();
        page.take_events();
        Fixture {
            host,
            page,
            clipboard,
        }
    }

    /// Hands the host's signals to the page (as the C++'s connections deliver them).
    pub fn pump(&mut self) {
        pump(&self.host, &mut self.page);
    }

    pub fn text(&self) -> String {
        self.page.text()
    }

    pub fn edit(&self, row: usize) -> String {
        self.page.blocks().edit_text_at(row)
    }

    pub fn count(&self) -> usize {
        self.page.blocks().count()
    }

    /// The `html` role of `row`.
    pub fn html(&self, row: usize) -> String {
        self.page.blocks().html_at(row)
    }

    /// The `view` role of `row`.
    pub fn view(&self, row: usize) -> &'static str {
        self.page.blocks().view_at(row)
    }

    /// The body of block `row`.
    pub fn body(&self, row: usize) -> String {
        self.page.blocks().document().at(row).body.clone()
    }

    /// Another program writes the page's file and the host reports it.
    pub fn external_write(&mut self, content: &str) {
        self.host.external_write(PAGE, content);
        self.pump();
    }
}

/// Hands `host`'s signals to `page` until there are none.
pub fn pump(host: &FakeEditorHost, page: &mut PageController) {
    loop {
        let events = host.take_events();
        if events.is_empty() {
            return;
        }
        for e in &events {
            page.handle_host_event(e);
        }
    }
}

/// A fresh clipboard in memory as this thread's (`platform::clipboard()`).
pub fn install_clipboard() -> Rc<MemoryClipboard> {
    let board = Rc::new(MemoryClipboard::new());
    clipboard::set_clipboard(Some(board.clone() as Rc<dyn clipboard::Clipboard>));
    board
}

/// The text on this thread's clipboard.
pub fn clipboard_text() -> String {
    clipboard::clipboard()
        .map(|c| c.text(clipboard::ClipboardMode::Clipboard))
        .unwrap_or_default()
}

/// The byte offset in `text` of the C++ row's UTF-16 position `units`.
pub fn u8at(text: &str, units: usize) -> usize {
    brulion_text_offsets::utf8_offset(text, units)
}

/// A host for `page`.
pub fn as_host(host: &Rc<FakeEditorHost>) -> Option<Rc<dyn EditorHost>> {
    Some(host.clone() as Rc<dyn EditorHost>)
}

/// How many of `events` are `wanted` (a QSignalSpy's count).
pub fn count(events: &[ControllerEvent], wanted: fn(&ControllerEvent) -> bool) -> usize {
    events.iter().filter(|e| wanted(e)).count()
}

/// A spy on the page's events: those since the last call.
pub struct Spy {
    seen: Vec<ControllerEvent>,
}

impl Spy {
    pub fn new(page: &mut PageController) -> Self {
        page.take_events();
        Spy { seen: Vec::new() }
    }

    /// Takes the page's new events in; how many of them so far match `wanted`.
    pub fn count(
        &mut self,
        page: &mut PageController,
        wanted: fn(&ControllerEvent) -> bool,
    ) -> usize {
        self.seen.extend(page.take_events());
        count(&self.seen, wanted)
    }
}

/// The lines of `text`, each with its line break (the last one maybe without).
fn lines_of(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// A change of one side: base lines `from..to` replaced by `lines`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Hunk<'a> {
    from: usize,
    to: usize,
    lines: Vec<&'a str>,
}

/// The changes turning `base` into `side` (a longest common subsequence of lines).
fn hunks<'a>(base: &[&'a str], side: &[&'a str]) -> Vec<Hunk<'a>> {
    let (n, m) = (base.len(), side.len());
    let mut lcs = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if base[i] == side[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    let (mut from, mut start) = (0, 0);
    loop {
        let matched = i < n && j < m && base[i] == side[j];
        if matched || (i == n && j == m) {
            if from < i || start < j {
                out.push(Hunk {
                    from,
                    to: i,
                    lines: side[start..j].to_vec(),
                });
            }
            if !matched {
                return out;
            }
            i += 1;
            j += 1;
            from = i;
            start = j;
        } else if j < m && (i == n || lcs[i][j + 1] >= lcs[i + 1][j]) {
            j += 1;
        } else {
            i += 1;
        }
    }
}

/// A test-only line-based three-way merge (the C++ default merge is `sync::merge3`, not in
/// Rust): changes of one side are taken, the same change of both sides once, lines one side
/// inserted right before or after lines the other side changed go with them (the C++'s adjacency
/// rule); anything else — overlapping changes, changes of both sides that touch, different
/// insertions at one place (`sync::merge3` unions those) — is a conflict, `text` the local side.
pub fn merge3(base: &str, local: &str, remote: &str) -> MergeOutcome {
    let conflict = || MergeOutcome {
        text: local.to_owned(),
        clean: false,
    };
    if local == remote || remote == base {
        return MergeOutcome {
            text: local.to_owned(),
            clean: true,
        };
    }
    if local == base {
        return MergeOutcome {
            text: remote.to_owned(),
            clean: true,
        };
    }
    let b = lines_of(base);
    let (l, r) = (lines_of(local), lines_of(remote));
    let mut all = hunks(&b, &l);
    for h in hunks(&b, &r) {
        if !all.contains(&h) {
            all.push(h);
        }
    }
    all.sort_by_key(|h| (h.from, h.to));
    for (k, a) in all.iter().enumerate() {
        for c in &all[k + 1..] {
            let a_inserts = a.from == a.to;
            let c_inserts = c.from == c.to;
            let overlap = c.from < a.to;
            let same_place = a_inserts && c_inserts && a.from == c.from;
            let touching_changes = !a_inserts && !c_inserts && a.to == c.from;
            if overlap || same_place || touching_changes {
                return conflict();
            }
        }
    }
    let mut text = String::new();
    let mut at = 0;
    for h in &all {
        text.extend(b[at..h.from].iter().copied());
        text.extend(h.lines.iter().copied());
        at = h.to;
    }
    text.extend(b[at..].iter().copied());
    MergeOutcome { text, clean: true }
}

/// A controller on one page of its own host, the path, clock and vault chosen by the test (the
/// C++ fixtures of tst_editor_pageprops, _notemode, _noteoptions and _look); saved at once (no
/// save delay). The events of loading are taken.
pub struct PageFixture {
    pub host: Rc<FakeEditorHost>,
    pub page: PageController,
    pub path: String,
}

impl PageFixture {
    /// The page `path` holding `content`, the clock fixed at `now` ("" = none).
    pub fn new(path: &str, content: &str, now: &str) -> Self {
        Self::with(path, content, now, |_, _| {})
    }

    /// [`PageFixture::new`] with `prepare` run before the host is set (the vault's settings, the
    /// controller's locale).
    pub fn with(
        path: &str,
        content: &str,
        now: &str,
        prepare: impl FnOnce(&FakeEditorHost, &mut PageController),
    ) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(path, content);
        let mut page = PageController::new();
        if !now.is_empty() {
            page.set_now(now);
        }
        page.set_save_delay(0);
        prepare(&host, &mut page);
        page.set_host(as_host(&host));
        page.set_path(path);
        let mut f = PageFixture {
            host,
            page,
            path: path.to_owned(),
        };
        f.page.take_events();
        f.page.take_model_events();
        f
    }

    pub fn text(&self) -> String {
        self.page.text()
    }

    /// The page's file as the host has it.
    pub fn file(&self) -> String {
        self.host.file(&self.path)
    }

    pub fn row(&self, row: usize) -> RowData {
        self.page
            .blocks()
            .row(row)
            .unwrap_or_else(|| panic!("no row {row}"))
    }

    pub fn count(&self) -> usize {
        self.page.blocks().count()
    }

    /// Hands the host's signals to the page.
    pub fn pump(&mut self) {
        pump(&self.host, &mut self.page);
    }

    /// Another program wrote the page's file (the host's signal handed over).
    pub fn external_write(&mut self, content: &str) {
        self.host.external_write(&self.path, content);
        self.pump();
    }

    /// How many of the controller's events since the last call `matches` picks.
    pub fn count_events(&mut self, matches: impl Fn(&ControllerEvent) -> bool) -> usize {
        self.page
            .take_events()
            .iter()
            .filter(|e| matches(e))
            .count()
    }

    /// The model's events since the last call.
    pub fn model_events(&mut self) -> Vec<ModelEvent> {
        self.page.take_model_events()
    }
}
