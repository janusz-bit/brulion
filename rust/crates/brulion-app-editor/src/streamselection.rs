//! [`StreamSelection`] — a block selection over several consecutive pages of a stream: the days of
//! the journal stream (`streamselection.h`, docs/UI.md "Selecting and copying"). Each day has its
//! own [`PageController`] (its own selection, undo history); this object spans them: from an
//! anchor block in one page to a focus block in another, every page between selected whole. It
//! copies only (Markdown with the HTML flavour, or plain text): any other change a day sees — a
//! click, an edit, its own selection changed — ends the span, the other days' parts are cleared.
//!
//! The pages are listed top to bottom ([`StreamSelection::set_days`]: each day's path and, for
//! plain-text labels, its date "YYYY-MM-DD"). The state is paths and document rows, not
//! controllers: a day destroyed while scrolled away and created again gets its part back once
//! loaded ([`StreamSelection::attach`]); a day that is not attached is copied from its file
//! ([`EditorHost::read`]). Per page in the span: the anchor page from the anchor block to its last
//! block (the focus below) or from its first block to the anchor (the focus above), the focus page
//! symmetric, the pages between whole — never the frontmatter / page properties. A page that
//! leaves the list with an end of the span ends it.
//!
//! A copy has each page's blocks (as [`PageController::copy_selection`]) preceded by the page's
//! link on a line of its own (`[[2026-10-27]]`; plain text: the long date, "wtorek, 27 października
//! 2026"), a blank line between pages; one HTML flavour rendered on request
//! ([`EditorHost::render_html`] from the first page), the same limit and read-back as
//! [`PageController::write_clipboard`].
//!
//! # Differences
//!
//! * The C++'s `QAbstractItemModel` with the roles "path" and "date" is a list of [`StreamDay`]s
//!   ([`StreamSelection::set_days`], read again on every change as the C++ reads its model).
//! * Pages are `Rc<RefCell<PageController>>` ([`PageHandle`]); the stream holds them weakly (a
//!   dropped page is the C++'s destroyed one). The C++ connects to each attached page's signals:
//!   here the stream takes the page's events itself — [`StreamSelection::pump`] hands them over
//!   (and runs at the start of every command), [`StreamSelection::take_page_events`] gives them
//!   to the owner. Events the stream's own changes of a page cause (the C++'s `applying`) are
//!   taken right after the change and never end the span.
//! * The host's `fileChanged` comes in through [`StreamSelection::handle_host_event`].
//! * The signals are [`StreamEvent`]s ([`StreamSelection::take_events`]); `focusMoved` names the
//!   page by its path.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use brulion_dates::UiLocale;
use brulion_markdown::{BlockDocument, BlockKind, PlainTextOptions, ReferenceKind};

use crate::clipboard::RenderHtml;
use crate::controller::selection::CopyResult;
use crate::controller::{ControllerEvent, PageController};
use crate::host::{EditorHost, HostEvent};
use crate::model::BlockListModel;

/// A page of the stream as its owner holds it.
pub type PageHandle = Rc<RefCell<PageController>>;

/// A row of the stream's list (the C++ model's roles "path" and "date").
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StreamDay {
    pub path: String,
    /// "YYYY-MM-DD" for a day of the journal ("" for another page).
    pub date: String,
}

/// The stream selection's signals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    HostChanged,
    ModelChanged,
    LocaleChanged,
    /// `changed()`: active, count, pages, ends, the tools' page.
    Changed,
    /// The focus end moved to `row` of the page at `path` (that day becomes the active one;
    /// `reveal`: scroll it into view — the keys; a click or drag points at it already).
    FocusMoved {
        path: String,
        row: isize,
        reveal: bool,
    },
    /// The focus end is in a page that is not attached (scrolled far away): the stream should
    /// scroll there (the next step works once it exists).
    RevealRequested(String),
}

/// What a copy of the span did (`copy()`'s `{ok, count, pages, reason}`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamCopyResult {
    pub ok: bool,
    /// "" on success; "empty", "tooLarge" or "noClipboard".
    pub reason: &'static str,
    /// Blocks copied.
    pub count: usize,
    /// Pages copied.
    pub pages: usize,
}

impl StreamCopyResult {
    fn failure(reason: &'static str) -> Self {
        StreamCopyResult {
            ok: false,
            reason,
            count: 0,
            pages: 0,
        }
    }
}

/// One page's part of a copy.
#[derive(Debug, Default)]
struct Part {
    path: String,
    markdown: String,
    plain_text: String,
    count: usize,
}

/// An attached page and its events for the owner.
#[derive(Debug)]
struct Attached {
    page: Weak<RefCell<PageController>>,
    /// The page's events taken by the stream, not handed to the owner yet.
    outbox: Vec<ControllerEvent>,
    /// Events the page had before a change of the stream's own, not looked at yet.
    inbox: Vec<ControllerEvent>,
}

/// The first row a range may start at (after the frontmatter / page properties) and the last
/// row; `None` for a page with no blocks to select.
fn document_edges(doc: &BlockDocument) -> Option<(isize, isize)> {
    let mut first = 0;
    while first < doc.count() && doc.at(first).kind == BlockKind::Frontmatter {
        first += 1;
    }
    (first < doc.count()).then(|| (first as isize, doc.count() as isize - 1))
}

fn visible_edges(model: &BlockListModel) -> Option<(isize, isize)> {
    let doc = model.document();
    let mut first = model.first_visible_row();
    while let Some(f) = first
        && doc.at(f).kind == BlockKind::Frontmatter
    {
        first = model.next_visible_row(f as isize);
    }
    let first = first? as isize;
    let last = model.last_visible_row().map_or(-1, |l| l as isize);
    (last >= first).then_some((first, last))
}

/// The file name without its folder and `.md`.
fn stem_of(path: &str) -> &str {
    let stem = &path[path.rfind('/').map_or(0, |s| s + 1)..];
    if stem.len() >= 3 && stem[stem.len() - 3..].eq_ignore_ascii_case(".md") {
        &stem[..stem.len() - 3]
    } else {
        stem
    }
}

/// A block selection over several days of the journal stream (see the module docs).
pub struct StreamSelection {
    host: Option<Rc<dyn EditorHost>>,
    paths: Vec<String>,
    dates: Vec<String>,
    locale: UiLocale,
    pages: Vec<Attached>,
    active: bool,
    anchor_path: String,
    anchor_row: isize,
    focus_path: String,
    focus_row: isize,
    count: usize,
    applying: u32,
    tools: Option<Weak<RefCell<PageController>>>,
    /// Block counts of pages in the span that are not attached (read once per ends and
    /// direction; dropped when the file changes).
    file_counts: HashMap<String, usize>,
    events: Vec<StreamEvent>,
}

impl std::fmt::Debug for StreamSelection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamSelection")
            .field("paths", &self.paths)
            .field("active", &self.active)
            .field("anchor", &(&self.anchor_path, self.anchor_row))
            .field("focus", &(&self.focus_path, self.focus_row))
            .field("count", &self.count)
            .field("pages", &self.pages.len())
            .finish()
    }
}

impl Default for StreamSelection {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamSelection {
    pub fn new() -> Self {
        StreamSelection {
            host: None,
            paths: Vec::new(),
            dates: Vec::new(),
            locale: UiLocale::Polish,
            pages: Vec::new(),
            active: false,
            anchor_path: String::new(),
            anchor_row: -1,
            focus_path: String::new(),
            focus_row: -1,
            count: 0,
            applying: 0,
            tools: None,
            file_counts: HashMap::new(),
            events: Vec::new(),
        }
    }

    /// The signals since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<StreamEvent> {
        std::mem::take(&mut self.events)
    }

    fn emit(&mut self, e: StreamEvent) {
        self.events.push(e);
    }

    // --- Properties --------------------------------------------------------------------------

    pub fn host(&self) -> Option<&Rc<dyn EditorHost>> {
        self.host.as_ref()
    }

    pub fn set_host(&mut self, host: Option<Rc<dyn EditorHost>>) {
        let same = match (&self.host, &host) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.host = host;
        self.file_counts.clear();
        self.emit(StreamEvent::HostChanged);
    }

    /// The host's signal `event` (a day not attached changed on disk: its count is read again).
    pub fn handle_host_event(&mut self, event: &HostEvent) {
        if let HostEvent::FileChanged(path) = event {
            let prefix = format!("{path}\n");
            let before = self.file_counts.len();
            self.file_counts.retain(|key, _| !key.starts_with(&prefix));
            if self.file_counts.len() < before && self.active {
                self.update();
            }
        }
    }

    /// The pages top to bottom (the C++'s model: read again whenever it changes).
    pub fn set_days(&mut self, days: &[StreamDay]) {
        let paths: Vec<String> = days.iter().map(|d| d.path.clone()).collect();
        let dates: Vec<String> = days.iter().map(|d| d.date.clone()).collect();
        if paths == self.paths && dates == self.dates {
            return;
        }
        self.pump();
        self.paths = paths;
        self.dates = dates;
        self.file_counts.clear();
        // An end of the span left the stream: the span ends (what is left stays where it is).
        if self.active
            && (self.index_of(&self.anchor_path).is_none()
                || self.index_of(&self.focus_path).is_none())
        {
            self.clear();
            return;
        }
        if self.active {
            self.apply();
        }
        self.update();
    }

    /// A new list of days (the C++'s `setModel`): read as [`Self::set_days`] reads it.
    pub fn set_model(&mut self, days: &[StreamDay]) {
        self.set_days(days);
        self.emit(StreamEvent::ModelChanged);
    }

    /// Language of plain-text labels: "pl" (default), "en", "de".
    pub fn locale(&self) -> &'static str {
        brulion_dates::language_code(self.locale)
    }

    pub fn set_locale(&mut self, locale: &str) {
        let language = brulion_dates::ui_locale_or(locale);
        if language == self.locale {
            return;
        }
        self.locale = language;
        self.emit(StreamEvent::LocaleChanged);
    }

    /// The selection spans two or more pages.
    pub fn active(&self) -> bool {
        self.active
    }

    /// Visible blocks selected over every page of the span (pages not attached: their blocks).
    pub fn count(&self) -> usize {
        self.count
    }

    /// Pages in the span.
    pub fn page_count(&self) -> usize {
        self.bounds().map_or(0, |(lo, hi)| hi - lo + 1)
    }

    pub fn anchor_path(&self) -> &str {
        if self.active { &self.anchor_path } else { "" }
    }

    pub fn anchor_row(&self) -> isize {
        if self.active { self.anchor_row } else { -1 }
    }

    pub fn focus_path(&self) -> &str {
        if self.active { &self.focus_path } else { "" }
    }

    pub fn focus_row(&self) -> isize {
        if self.active { self.focus_row } else { -1 }
    }

    /// The attached page that shows the span's tools (the focus page, else the anchor page, else
    /// another one in the span); `None` while not active.
    pub fn tools_controller(&self) -> Option<PageHandle> {
        self.tools.as_ref().and_then(Weak::upgrade)
    }

    /// The span is being applied to its pages.
    pub fn applying(&self) -> bool {
        self.applying > 0
    }

    /// The pages top to bottom.
    pub fn paths(&self) -> &[String] {
        &self.paths
    }

    // --- Pages ---------------------------------------------------------------------------------

    fn index_of(&self, path: &str) -> Option<usize> {
        self.paths.iter().position(|p| p == path)
    }

    fn position(&self, page: &PageHandle) -> Option<usize> {
        self.pages
            .iter()
            .position(|a| a.page.upgrade().is_some_and(|p| Rc::ptr_eq(&p, page)))
    }

    fn alive(&self) -> Vec<PageHandle> {
        self.pages.iter().filter_map(|a| a.page.upgrade()).collect()
    }

    fn attached(&self, path: &str) -> Option<PageHandle> {
        self.alive().into_iter().find(|p| p.borrow().path() == path)
    }

    /// A page of the stream exists (its controller): it takes its part of the span (now, or once
    /// loaded). Pages not attached are read from their files.
    pub fn attach(&mut self, page: &PageHandle) {
        if self.position(page).is_some() {
            return;
        }
        self.pump();
        self.pages.push(Attached {
            page: Rc::downgrade(page),
            outbox: page.borrow_mut().take_events(),
            inbox: Vec::new(),
        });
        let ready = {
            let p = page.borrow();
            p.loaded() && !p.loading()
        };
        if self.active && ready {
            self.apply_to(page);
        }
        self.update();
    }

    /// The page leaves the stream (destroyed while scrolled away).
    pub fn detach(&mut self, page: &PageHandle) {
        if self.position(page).is_none() {
            return;
        }
        self.pump();
        let Some(i) = self.position(page) else { return };
        let gone = self.pages.remove(i);
        // (Its events the owner did not take yet go back to the page, in their order.)
        let mut p = page.borrow_mut();
        let rest = p.take_events();
        for e in gone.outbox.into_iter().chain(gone.inbox).chain(rest) {
            p.emit(e);
        }
        drop(p);
        self.update();
    }

    /// The events of an attached page (the stream takes them from the page): those since the last
    /// call. For a page not attached, its own events.
    pub fn take_page_events(&mut self, page: &PageHandle) -> Vec<ControllerEvent> {
        self.pump();
        match self.position(page) {
            Some(i) => std::mem::take(&mut self.pages[i].outbox),
            None => page.borrow_mut().take_events(),
        }
    }

    /// The attached pages' signals since the last call reach the stream (the C++'s connections:
    /// `selectionChanged` / `editingRowChanged` end the span, `loadingChanged` applies it to a
    /// page loaded later, `pathChanged` applies it again), and dropped pages leave it.
    pub fn pump(&mut self) {
        let before = self.pages.len();
        self.pages.retain(|a| a.page.strong_count() > 0);
        if self.pages.len() != before {
            self.update(); // (a page destroyed)
        }
        for page in self.alive() {
            let fresh = page.borrow_mut().take_events();
            let Some(i) = self.position(&page) else {
                continue;
            };
            let mut pending = std::mem::take(&mut self.pages[i].inbox);
            pending.extend(fresh);
            for e in pending {
                if let Some(i) = self.position(&page) {
                    self.pages[i].outbox.push(e.clone());
                }
                match e {
                    ControllerEvent::SelectionChanged | ControllerEvent::EditingRowChanged => {
                        self.page_changed(&page);
                    }
                    ControllerEvent::LoadingChanged => {
                        let ready = {
                            let p = page.borrow();
                            p.loaded() && !p.loading()
                        };
                        if self.active && ready {
                            self.apply_to(&page);
                            self.update();
                        }
                    }
                    ControllerEvent::PathChanged if self.active => {
                        self.apply();
                        self.update();
                    }
                    _ => {}
                }
            }
        }
    }

    /// The user selected, edited or clicked in a day: it alone keeps its selection.
    fn page_changed(&mut self, page: &PageHandle) {
        if self.applying > 0 || !self.active {
            return;
        }
        self.end(Some(page), -1);
    }

    /// Runs `change` on `page` as the stream's own: the page's events before it wait to be looked
    /// at, those it causes are handed to the owner only.
    fn change_page(&mut self, page: &PageHandle, change: impl FnOnce(&mut PageController)) {
        let before = page.borrow_mut().take_events();
        self.applying += 1;
        change(&mut page.borrow_mut());
        self.applying -= 1;
        let own = page.borrow_mut().take_events();
        if let Some(i) = self.position(page) {
            self.pages[i].inbox.extend(before);
            self.pages[i].outbox.extend(own);
        }
    }

    // --- The span ------------------------------------------------------------------------------

    /// The span's first and last page index.
    fn bounds(&self) -> Option<(usize, usize)> {
        if !self.active {
            return None;
        }
        let a = self.index_of(&self.anchor_path)?;
        let f = self.index_of(&self.focus_path)?;
        Some((a.min(f), a.max(f)))
    }

    /// The rows (anchor, focus) page `path` selects when its blocks to select run from `first` to
    /// `last`; `None` when it selects nothing.
    fn rows_in(&self, path: &str, edges: Option<(isize, isize)>) -> Option<(isize, isize)> {
        let index = self.index_of(path)?;
        let (lo, hi) = self.bounds()?;
        let (first, last) = edges?;
        if index < lo || index > hi || first < 0 || last < first {
            return None;
        }
        let down = self.index_of(&self.anchor_path) < self.index_of(&self.focus_path);
        let clamp = |row: isize| row.clamp(first, last);
        if path == self.anchor_path {
            return Some((clamp(self.anchor_row), if down { last } else { first }));
        }
        if path == self.focus_path {
            return Some((if down { first } else { last }, clamp(self.focus_row)));
        }
        Some((first, last))
    }

    fn rows_in_page(&self, page: &PageController) -> Option<(isize, isize)> {
        if !page.loaded() {
            return None;
        }
        self.rows_in(page.path(), visible_edges(page.blocks()))
    }

    /// `page`'s part of the span.
    fn apply_to(&mut self, page: &PageHandle) {
        if !page.borrow().loaded() {
            return;
        }
        let rows = self.rows_in_page(&page.borrow());
        self.change_page(page, |p| match rows {
            Some((anchor, focus)) => p.select_range(anchor, focus),
            None => p.clear_selection(),
        });
    }

    fn apply(&mut self) {
        for page in self.alive() {
            self.apply_to(&page);
        }
    }

    /// The span ends; every attached page but `keep` loses its selection, and `keep` selects from
    /// the anchor to `row` when `row` >= 0.
    fn end(&mut self, keep: Option<&PageHandle>, row: isize) {
        self.active = false;
        self.applying += 1;
        for page in self.alive() {
            if keep.is_some_and(|k| Rc::ptr_eq(k, &page)) {
                continue;
            }
            self.change_page(&page, PageController::clear_selection);
        }
        if let Some(keep) = keep
            && row >= 0
        {
            let anchor = self.anchor_row;
            self.change_page(keep, |p| p.select_range(anchor, row));
        }
        self.applying -= 1;
        self.file_counts.clear();
        self.update();
    }

    /// End the span: every attached page's selection cleared.
    pub fn clear(&mut self) {
        self.pump();
        self.end(None, -1);
    }

    /// Back in the anchor page: that page alone, from the anchor to `row`.
    fn collapse_to(&mut self, row: isize) {
        let anchor_page = self.attached(&self.anchor_path);
        self.end(anchor_page.as_ref(), row);
        if let Some(page) = anchor_page {
            let (path, row) = {
                let p = page.borrow();
                (p.path().to_owned(), p.selected_row())
            };
            self.emit(StreamEvent::FocusMoved {
                path,
                row,
                reveal: true,
            });
        }
    }

    fn set_focus(&mut self, path: &str, row: isize, reveal: bool) {
        if self.active && path == self.focus_path && row == self.focus_row {
            return;
        }
        self.focus_path = path.to_owned();
        self.focus_row = row;
        self.active = true;
        self.apply();
        self.update();
        if self.attached(path).is_some_and(|p| p.borrow().loaded()) {
            self.emit(StreamEvent::FocusMoved {
                path: path.to_owned(),
                row,
                reveal,
            });
        } else if reveal {
            self.emit(StreamEvent::RevealRequested(path.to_owned()));
        }
    }

    /// Shift+click, a tap in the touch selection mode: the selection's end goes to `row` of
    /// `page`, from the span's anchor — or, without a span, from the block selected or being
    /// edited in another attached page (its anchor end). Back in the anchor page: a selection of
    /// that page alone (the span ends). False when nothing else holds a selection.
    pub fn extend_to(&mut self, page: &PageHandle, row: isize) -> bool {
        self.pump();
        let path = {
            let p = page.borrow();
            if !p.loaded()
                || row < 0
                || row as usize >= p.blocks().count()
                || self.index_of(p.path()).is_none()
            {
                return false;
            }
            p.path().to_owned()
        };
        if !self.active {
            let mut from: Option<(String, isize)> = None;
            for other in self.alive() {
                if Rc::ptr_eq(&other, page) {
                    continue;
                }
                let o = other.borrow();
                if self.index_of(o.path()).is_none() {
                    continue;
                }
                // Its selection's anchor end, else the block being edited.
                let selected = o.selection_count() > 0 && o.selection_anchor_row() >= 0;
                let from_row = if selected {
                    o.selection_anchor_row()
                } else {
                    o.editing_row()
                };
                if from_row >= 0 {
                    from = Some((o.path().to_owned(), from_row));
                    break;
                }
            }
            let Some((from_path, from_row)) = from else {
                return false;
            };
            self.anchor_path = from_path;
            self.anchor_row = from_row;
        } else if path == self.anchor_path {
            self.collapse_to(row);
            return true;
        }
        self.set_focus(&path, row, false);
        true
    }

    /// A drag from `from_row` of `from` (where it was pressed) to `row` of `page`; `page` ==
    /// `from`: that page alone (not the stream's: false).
    pub fn extend_from(
        &mut self,
        from: &PageHandle,
        from_row: isize,
        page: &PageHandle,
        row: isize,
    ) -> bool {
        self.pump();
        if Rc::ptr_eq(from, page) || from_row < 0 || row < 0 {
            return false;
        }
        let from_path = from.borrow().path().to_owned();
        let path = {
            let p = page.borrow();
            if !p.loaded() || row as usize >= p.blocks().count() {
                return false;
            }
            p.path().to_owned()
        };
        if self.index_of(&from_path).is_none() || self.index_of(&path).is_none() {
            return false;
        }
        if !self.active || self.anchor_path != from_path || self.anchor_row != from_row {
            self.active = false; // a new anchor: set_focus() applies it
            self.anchor_path = from_path;
            self.anchor_row = from_row;
        }
        self.set_focus(&path, row, false);
        true
    }

    /// The edge row a step into page `index` reaches (its first block going down, its last one
    /// going up), passing pages with nothing to select.
    fn edge_of(&self, index: isize, dir: isize) -> Option<(String, isize)> {
        let mut index = index;
        while index >= 0 && (index as usize) < self.paths.len() {
            let path = &self.paths[index as usize];
            let edges = match self.attached(path) {
                Some(p) if p.borrow().loaded() => visible_edges(p.borrow().blocks()),
                _ => self
                    .host
                    .as_ref()
                    .and_then(|h| h.read(path))
                    .and_then(|text| document_edges(&BlockDocument::new(&text))),
            };
            if let Some((first, last)) = edges {
                return Some((path.clone(), if dir > 0 { first } else { last }));
            }
            index += dir;
        }
        None
    }

    /// Shift+↓ (`step` 1) / Shift+↑ (-1): the focus end one block further (the page's own step
    /// inside the focus page), past a page's edge into the next / previous page. Without a span,
    /// from `page` at its edge (its own step changed nothing): the span starts. False when there
    /// is nowhere to go.
    pub fn extend_by(&mut self, page: &PageHandle, step: i32) -> bool {
        self.pump();
        if step == 0 {
            return false;
        }
        let dir: isize = if step > 0 { 1 } else { -1 };
        if !self.active {
            let (path, anchor) = {
                let p = page.borrow();
                let anchor = if p.selection_anchor_row() >= 0 {
                    p.selection_anchor_row()
                } else {
                    p.editing_row()
                };
                (p.path().to_owned(), anchor)
            };
            let Some(index) = self.index_of(&path) else {
                return false;
            };
            if anchor < 0 {
                return false;
            }
            let Some((to, row)) = self.edge_of(index as isize + dir, dir) else {
                return false;
            };
            self.anchor_path = path;
            self.anchor_row = anchor;
            self.set_focus(&to, row, true);
            return true;
        }
        let focus_page = self
            .attached(&self.focus_path)
            .filter(|p| p.borrow().loaded());
        let Some(focus_page) = focus_page else {
            let path = self.focus_path.clone();
            self.emit(StreamEvent::RevealRequested(path));
            return true;
        };
        let mut moved = false;
        self.change_page(&focus_page, |p| moved = p.extend_selection(dir as i32));
        if moved {
            self.focus_row = focus_page.borrow().selected_row();
            self.update();
            let (path, row) = (self.focus_path.clone(), self.focus_row);
            self.emit(StreamEvent::FocusMoved {
                path,
                row,
                reveal: true,
            });
            return true;
        }
        let Some(index) = self.index_of(&self.focus_path) else {
            return false;
        };
        let Some((to, row)) = self.edge_of(index as isize + dir, dir) else {
            return false;
        };
        if to == self.anchor_path {
            self.collapse_to(row);
        } else {
            self.set_focus(&to, row, true);
        }
        true
    }

    /// Another attached page than `page` has a block selection (a tap there extends it on touch
    /// UIs).
    pub fn others_selected(&self, page: &PageHandle) -> bool {
        self.alive()
            .iter()
            .any(|other| !Rc::ptr_eq(other, page) && other.borrow().selection_count() > 0)
    }

    // --- Copying -------------------------------------------------------------------------------

    fn part_of(&self, path: &str, with_text: bool) -> Part {
        let mut part = Part {
            path: path.to_owned(),
            ..Part::default()
        };
        if let Some(page) = self.attached(path)
            && page.borrow().loaded()
        {
            let p = page.borrow();
            if with_text {
                part.markdown = p.selection_markdown();
                part.plain_text = p.selection_plain_text();
            }
            part.count = p.selection_count();
            return part;
        }
        let Some(text) = self.host.as_ref().and_then(|h| h.read(path)) else {
            return part;
        };
        let doc = BlockDocument::new(&text);
        let Some((anchor, focus)) = self.rows_in(path, document_edges(&doc)) else {
            return part;
        };
        let rows: Vec<usize> = (anchor.min(focus) as usize..=anchor.max(focus) as usize).collect();
        let tops = brulion_markdown::top_rows(&doc, &rows);
        part.count = tops
            .iter()
            .map(|&t| doc.subtree_range(t).map_or(0, |r| r.count))
            .sum();
        if with_text {
            part.markdown = brulion_markdown::blocks_markdown(&doc, &tops);
            let host = self.host.clone();
            let block_text =
                move |id: &str| host.as_ref().map(|h| h.block_text(id)).unwrap_or_default();
            let options = PlainTextOptions {
                block_text: Some(&block_text),
            };
            part.plain_text = brulion_markdown::blocks_plain_text(&doc, &tops, &options);
        }
        part
    }

    fn label(&self, path: &str, plain_text: bool) -> String {
        if plain_text {
            let date = self
                .index_of(path)
                .and_then(|i| brulion_dates::parse_iso_date(&self.dates[i]));
            return match date {
                // As the day's heading in the stream (DatesHelper.formatLong).
                Some(d) => brulion_dates::long_date(d, self.locale),
                None => stem_of(path).to_owned(),
            };
        }
        let mut target = self
            .host
            .as_ref()
            .map(|h| h.link_target(path, ""))
            .unwrap_or_default();
        if target.is_empty() {
            target = stem_of(path).to_owned();
        }
        brulion_markdown::format_reference(ReferenceKind::PageLink, &target, "", "")
    }

    /// The copy's text and the blocks in it.
    fn joined(&self, plain_text: bool) -> (String, usize) {
        let Some((lo, hi)) = self.bounds() else {
            return (String::new(), 0);
        };
        let mut count = 0;
        let mut parts = Vec::new();
        for i in lo..=hi {
            let part = self.part_of(&self.paths[i], true);
            count += part.count;
            let text = if plain_text {
                &part.plain_text
            } else {
                &part.markdown
            };
            if text.is_empty() {
                continue;
            }
            let gap = if plain_text { "\n" } else { "\n\n" };
            parts.push(format!("{}{gap}{text}", self.label(&part.path, plain_text)));
        }
        (parts.join("\n\n"), count)
    }

    /// The span as Markdown (labels and every page's blocks); "" without one.
    pub fn markdown(&self) -> String {
        self.joined(false).0
    }

    /// The span as plain text; "" without one.
    pub fn plain_text(&self) -> String {
        self.joined(true).0
    }

    /// Copy the span (Markdown with the HTML flavour, or `plain_text`).
    pub fn copy(&mut self, plain_text: bool) -> StreamCopyResult {
        self.pump();
        if !self.active {
            return StreamCopyResult::failure("empty");
        }
        // The count of what is copied now (the cached count of a day not attached may be older).
        let (text, copied) = self.joined(plain_text);
        if text.is_empty() {
            return StreamCopyResult::failure("empty");
        }
        let html: Option<RenderHtml> = match (&self.host, plain_text, self.bounds()) {
            (Some(host), false, Some((lo, _))) => {
                // All journal days share a folder: links resolve the same from the first one.
                let host = Rc::downgrade(host);
                let (markdown, path) = (text.clone(), self.paths[lo].clone());
                Some(Rc::new(move || {
                    host.upgrade()
                        .map(|h| h.render_html(&markdown, &path))
                        .unwrap_or_default()
                }))
            }
            _ => None,
        };
        let CopyResult { ok, reason, .. } = PageController::write_clipboard(&text, html);
        if !ok {
            return StreamCopyResult::failure(reason);
        }
        StreamCopyResult {
            ok,
            reason,
            count: copied.max(1),
            pages: self.page_count(),
        }
    }

    fn update(&mut self) {
        let mut count = 0;
        if let Some((lo, hi)) = self.bounds() {
            let anchor_index = self.index_of(&self.anchor_path);
            let focus_index = self.index_of(&self.focus_path);
            for i in lo..=hi {
                let path = self.paths[i].clone();
                if let Some(page) = self.attached(&path)
                    && page.borrow().loaded()
                {
                    count += page.borrow().selection_count();
                    continue;
                }
                // The rows of its ends and the direction decide what a page selects.
                let key = format!(
                    "{path}\n{},{}{}",
                    if Some(i) == anchor_index {
                        self.anchor_row
                    } else {
                        -1
                    },
                    if Some(i) == focus_index {
                        self.focus_row
                    } else {
                        -1
                    },
                    if anchor_index < focus_index { 'v' } else { '^' }
                );
                let n = match self.file_counts.get(&key) {
                    Some(&n) => n,
                    None => {
                        let n = self.part_of(&path, false).count;
                        self.file_counts.insert(key, n);
                        n
                    }
                };
                count += n;
            }
        }
        let mut tools = None;
        if self.active {
            tools = self
                .attached(&self.focus_path)
                .or_else(|| self.attached(&self.anchor_path));
            if let Some((lo, hi)) = self.bounds() {
                for i in lo..=hi {
                    if tools.is_some() {
                        break;
                    }
                    tools = self.attached(&self.paths[i]);
                }
            }
        }
        self.count = count;
        self.tools = tools.as_ref().map(Rc::downgrade);
        self.emit(StreamEvent::Changed);
    }
}
