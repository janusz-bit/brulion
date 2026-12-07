//! The tests' page on a fake host (`tst_editor_controller.cpp`'s `Fixture`), shared by the test
//! files. The C++ host's signals reach the page at once (direct connections); here the test hands
//! them over with [`Fixture::pump`] where the C++ emitted them.
//!
//! A fixture's [`ViewMirror`] follows the model's events as a view does (the C++'s
//! `QAbstractItemModelTester` and `ViewMirror`): the C++'s run inside each signal; here the events
//! are replayed when a test looks ([`Fixture::stale`], [`Fixture::row`], [`Fixture::model_events`]),
//! every row a view fetches read then, and each event's range checked against the rows the mirror
//! knows at that event. Tests with a mirror take the model's events only through
//! [`Fixture::model_events`] (events taken elsewhere are lost to the mirror: it starts over).
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use brulion_app_editor::clipboard::{self, MemoryClipboard};
use brulion_app_editor::controller::{ControllerEvent, MergeOutcome, PageController};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::model::{BlockListModel, ModelEvent, Role, RowData};
use brulion_markdown::{BlockDocument, VaultConfig, parse_note};

pub const PAGE: &str = "Notatki/Strona.md";
pub const NOW: &str = "2026-10-15 10:00";

/// A page controller on `content` at [`PAGE`] (and `Inna.md` beside it, as the C++ fixture).
pub struct Fixture {
    pub host: Rc<FakeEditorHost>,
    pub page: PageController,
    /// This thread's clipboard, a fresh one for each fixture.
    pub clipboard: Rc<MemoryClipboard>,
    mirror: RefCell<Option<ViewMirror>>,
    /// The model events [`Fixture::model_events`] has handed out.
    events_seen: Cell<usize>,
}

impl Fixture {
    pub fn new(content: &str) -> Self {
        Self::with_delay(content, 0)
    }

    pub fn with_delay(content: &str, save_delay: u32) -> Self {
        Self::at(content, save_delay, PAGE, &[])
    }

    /// No mirror: on pages of thousands of blocks it would take most of the time (the C++'s
    /// `NoModelTester`).
    pub fn without_tester(content: &str, save_delay: u32) -> Self {
        let f = Self::with_delay(content, save_delay);
        *f.mirror.borrow_mut() = None;
        f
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
        let mirror = ViewMirror::new(page.blocks());
        let seen = page.blocks().events().len();
        Fixture {
            host,
            page,
            clipboard,
            mirror: RefCell::new(Some(mirror)),
            events_seen: Cell::new(seen),
        }
    }

    /// A fixture over a host and a page made elsewhere (a fresh clipboard; the mirror starts
    /// from the model as it is).
    pub fn from_parts(host: Rc<FakeEditorHost>, page: PageController) -> Self {
        let clipboard = install_clipboard();
        let mirror = ViewMirror::new(page.blocks());
        let seen = page.blocks().events().len();
        Fixture {
            host,
            page,
            clipboard,
            mirror: RefCell::new(Some(mirror)),
            events_seen: Cell::new(seen),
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

    pub fn model(&self) -> &BlockListModel {
        self.page.blocks()
    }

    /// Every role of row `r` (the mirror follows the events first).
    pub fn row(&self, r: usize) -> RowData {
        self.follow();
        self.model().row(r).unwrap_or_else(|| panic!("no row {r}"))
    }

    pub fn visible(&self) -> Vec<bool> {
        (0..self.count())
            .map(|r| self.model().is_row_visible(r))
            .collect()
    }

    pub fn uid(&self, r: usize) -> u64 {
        self.model().uid_at(r)
    }

    /// The mirror's checks of the events so far.
    pub fn follow(&self) {
        if let Some(m) = self.mirror.borrow_mut().as_mut() {
            m.follow(self.model());
        }
    }

    /// What the mirror of the model shows wrongly (`view.stale()`; empty: the view is current).
    pub fn stale(&self) -> Vec<String> {
        match self.mirror.borrow_mut().as_mut() {
            Some(m) => m.stale(self.model()),
            None => Vec::new(),
        }
    }

    /// The model's events since the last call (a `QSignalSpy` on its signals), checked by the
    /// mirror first.
    pub fn model_events(&self) -> Vec<ModelEvent> {
        self.follow();
        let events = self.model().events();
        let seen = self.events_seen.get().min(events.len());
        self.events_seen.set(events.len());
        events[seen..].to_vec()
    }

    /// Forgets the model events so far (`spy.clear()`).
    pub fn clear_model_events(&self) {
        let _ = self.model_events();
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
pub fn byte_at(text: &str, units: usize) -> usize {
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

// --- the view's mirror ------------------------------------------------------------------------------

/// A UTF-16 position of `text` (the C++ row's) as a byte offset; below 0 stays.
pub fn u8at(text: &str, utf16: isize) -> isize {
    if utf16 < 0 {
        return utf16;
    }
    brulion_text_offsets::utf8_offset(text, utf16 as usize) as isize
}

/// `text`'s length in UTF-16 units (`QString::size()`).
pub fn u16len(text: &str) -> usize {
    brulion_text_offsets::utf16_len(text)
}

/// Every role a view reads (`roleNames()` without `uid`: no view shows it; `display` as well).
pub const VIEW_ROLES: [Role; 43] = [
    Role::Raw,
    Role::Body,
    Role::EditText,
    Role::EditOffset,
    Role::Html,
    Role::Depth,
    Role::DocDepth,
    Role::Kind,
    Role::View,
    Role::HeadingLevel,
    Role::Lang,
    Role::HasChildren,
    Role::Collapsed,
    Role::Visible,
    Role::TaskStatus,
    Role::BlockId,
    Role::IsEditing,
    Role::IsSelected,
    Role::IsZoomRoot,
    Role::CalcResults,
    Role::TableData,
    Role::ChartData,
    Role::Embeds,
    Role::OnlyEmbeds,
    Role::Properties,
    Role::Query,
    Role::CalloutType,
    Role::CalloutFolded,
    Role::Line,
    Role::PlainText,
    Role::Transclusions,
    Role::ListMarker,
    Role::PrevKind,
    Role::NoteModeOnly,
    Role::SelectionEdge,
    Role::PropertiesInfo,
    Role::TaskDated,
    Role::Shown,
    Role::TagTint,
    Role::TagTintMode,
    Role::MarginTicks,
    Role::HiddenCount,
    Role::Display,
];

/// The value of `role` in a row's data, as text.
pub fn role_value(d: &RowData, role: Role) -> String {
    match role {
        Role::Display | Role::PlainText => format!("{:?}", d.plain_text),
        Role::Raw => format!("{:?}", d.raw),
        Role::Body => format!("{:?}", d.body),
        Role::EditText => format!("{:?}", d.edit_text),
        Role::EditOffset => d.edit_offset.to_string(),
        Role::Html => d.html.clone(),
        Role::Depth => d.depth.to_string(),
        Role::DocDepth => d.doc_depth.to_string(),
        Role::Kind => d.kind.to_owned(),
        Role::View => d.view.to_owned(),
        Role::HeadingLevel => d.heading_level.to_string(),
        Role::Lang => d.lang.clone(),
        Role::HasChildren => d.has_children.to_string(),
        Role::Collapsed => d.collapsed.to_string(),
        Role::HiddenCount => d.hidden_count.to_string(),
        Role::Visible | Role::Shown => d.visible.to_string(),
        Role::TaskStatus => d.task_status.to_owned(),
        Role::BlockId => d.block_id.clone(),
        Role::IsEditing => d.is_editing.to_string(),
        Role::IsSelected => d.is_selected.to_string(),
        Role::IsZoomRoot => d.is_zoom_root.to_string(),
        Role::CalcResults => format!("{:?}", d.calc_results),
        Role::TableData => format!("{:?}", d.table_data),
        Role::ChartData => format!("{:?}", d.chart_data),
        Role::Embeds => format!("{:?}", d.embeds),
        Role::OnlyEmbeds => d.only_embeds.to_string(),
        Role::Properties => format!("{:?}", d.properties),
        Role::Query => format!("{:?}", d.query),
        Role::CalloutType => d.callout_type.clone(),
        Role::CalloutFolded => d.callout_folded.to_string(),
        Role::Line => d.line.to_string(),
        Role::Uid => d.uid.to_string(),
        Role::Transclusions => format!("{:?}", d.transclusions),
        Role::ListMarker => d.list_marker.clone(),
        Role::PrevKind => d.prev_kind.to_owned(),
        Role::NoteModeOnly => d.note_mode_only.to_string(),
        Role::SelectionEdge => d.selection_edge.name().to_owned(),
        Role::PropertiesInfo => format!("{:?}", d.properties_info),
        Role::TaskDated => d.task_dated.to_string(),
        Role::TagTint => d.tag_tint.clone(),
        Role::TagTintMode => d.tag_tint_mode.to_string(),
        Role::MarginTicks => format!("{:?}", d.margin_ticks),
        _ => String::new(),
    }
}

/// Every view role of `row`.
pub fn row_values(model: &BlockListModel, row: usize) -> Vec<String> {
    let d = model.row(row).expect("a row of the model");
    VIEW_ROLES.iter().map(|r| role_value(&d, *r)).collect()
}

fn role_index(role: Role) -> Option<usize> {
    VIEW_ROLES.iter().position(|r| *r == role)
}

/// What a view knows of the model from its events (`ViewMirror`), and the checks
/// `QAbstractItemModelTester` makes of each event's range.
pub struct ViewMirror {
    /// The values a view shows; `None`: (re)fetched at the next look.
    rows: Vec<Vec<Option<String>>>,
    seen: usize,
}

impl ViewMirror {
    pub fn new(model: &BlockListModel) -> Self {
        let mut m = ViewMirror {
            rows: Vec::new(),
            seen: model.events().len(),
        };
        m.reset(model.count());
        m.fetch(model);
        m
    }

    fn reset(&mut self, count: usize) {
        self.rows = vec![vec![None; VIEW_ROLES.len()]; count];
    }

    fn fetch(&mut self, model: &BlockListModel) {
        for (r, row) in self.rows.iter_mut().enumerate() {
            if row.iter().all(Option::is_some) || r >= model.count() {
                continue;
            }
            let values = row_values(model, r);
            for (k, v) in values.into_iter().enumerate() {
                if row[k].is_none() {
                    row[k] = Some(v);
                }
            }
        }
    }

    /// Replays the model's events since the last look; panics on an event no model may send.
    pub fn follow(&mut self, model: &BlockListModel) {
        let events = model.events();
        if self.seen > events.len() {
            // Taken elsewhere: what the view was told is unknown, it starts over.
            *self = ViewMirror::new(model);
            return;
        }
        for e in &events[self.seen..] {
            let n = self.rows.len();
            match *e {
                ModelEvent::Reset => self.reset(model.count()),
                ModelEvent::Inserted { first, last } => {
                    assert!(
                        first <= n && first <= last,
                        "rowsInserted({first}, {last}) with {n} rows"
                    );
                    for r in first..=last {
                        self.rows.insert(r, vec![None; VIEW_ROLES.len()]);
                    }
                }
                ModelEvent::Removed { first, last } => {
                    assert!(
                        first <= last && last < n,
                        "rowsRemoved({first}, {last}) with {n} rows"
                    );
                    self.rows.drain(first..=last);
                }
                ModelEvent::Moved {
                    first,
                    last,
                    destination,
                } => {
                    assert!(
                        first <= last && last < n && destination <= n,
                        "rowsMoved({first}, {last}, {destination})"
                    );
                    assert!(
                        destination < first || destination > last + 1,
                        "rowsMoved onto itself"
                    );
                    let part: Vec<_> = self.rows.drain(first..=last).collect();
                    let dest = if destination > first {
                        destination - part.len()
                    } else {
                        destination
                    };
                    for (k, row) in part.into_iter().enumerate() {
                        self.rows.insert(dest + k, row);
                    }
                }
                ModelEvent::Changed { first, last, roles } => {
                    assert!(
                        first <= last && last < n,
                        "dataChanged({first}, {last}) with {n} rows"
                    );
                    for row in &mut self.rows[first..=last] {
                        if roles.is_all() {
                            row.iter_mut().for_each(|v| *v = None);
                        } else {
                            for role in roles.roles() {
                                if let Some(k) = role_index(role) {
                                    row[k] = None;
                                }
                            }
                        }
                    }
                }
                ModelEvent::CountChanged | ModelEvent::VisibleCountChanged => {}
            }
        }
        self.seen = events.len();
        self.fetch(model);
    }

    /// "row/role: shown → actual" for every stale value (empty: the view is current).
    pub fn stale(&mut self, model: &BlockListModel) -> Vec<String> {
        self.follow(model);
        let mut out = Vec::new();
        if self.rows.len() != model.count() {
            out.push(format!("rows: {} → {}", self.rows.len(), model.count()));
        }
        for (r, shown) in self.rows.iter().enumerate().take(model.count()) {
            let actual = row_values(model, r);
            for (k, v) in actual.iter().enumerate() {
                if shown[k].as_deref() != Some(v.as_str()) {
                    out.push(format!("{r}/{:?}: {:?} → {v}", VIEW_ROLES[k], shown[k]));
                }
            }
        }
        out
    }
}

// --- what the controller tests compare ----------------------------------------------------------------

/// The blocks of a document: kind, depth, block id and body of each.
pub fn blocks_of(doc: &BlockDocument) -> Vec<String> {
    (0..doc.count())
        .map(|i| {
            let e = doc.at(i);
            format!(
                "{}/{}/{}/{}",
                brulion_app_editor::blocktext::kind_name(e.kind),
                e.depth,
                e.block_id,
                e.body
            )
        })
        .collect()
}

pub fn parse(content: &str) -> brulion_markdown::ParsedNote {
    parse_note(
        PAGE,
        content,
        &VaultConfig::default(),
        &jiff::tz::TimeZone::UTC,
    )
}

/// What the index takes from a note: tasks, block ids, links, tags and reminders.
pub fn indexed_of(content: &str) -> String {
    let n = parse(content);
    let tasks: Vec<&str> = n.tasks.iter().map(|t| t.text.as_str()).collect();
    let ids: Vec<&str> = n.block_ids.keys().map(String::as_str).collect();
    let links: Vec<&str> = n.links.iter().map(|l| l.target.as_str()).collect();
    let reminders: Vec<&str> = n.reminders.iter().map(|r| r.text.as_str()).collect();
    format!(
        "tasks={} ids={} links={} tags={} reminders={}",
        tasks.join("|"),
        ids.join(","),
        links.join(","),
        n.tags.join(","),
        reminders.join("|")
    )
}

/// The page saved and opened again in a new controller: its blocks are the ones the editor had.
pub fn verify_reload(f: &mut Fixture) {
    assert!(f.page.save());
    let saved = f.host.file(PAGE);
    assert_eq!(saved, f.text());
    assert_eq!(
        blocks_of(&BlockDocument::new(&saved)),
        blocks_of(f.model().document())
    );
    let mut reopened = PageController::new();
    reopened.set_now(NOW);
    reopened.set_host(Some(f.host.clone() as Rc<dyn EditorHost>));
    reopened.set_path(PAGE);
    assert_eq!(reopened.blocks().count(), f.count());
    for r in 0..f.count() {
        assert_eq!(reopened.blocks().edit_text_at(r), f.edit(r));
    }
}

// --- a three-way merge for the tests ------------------------------------------------------------------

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
