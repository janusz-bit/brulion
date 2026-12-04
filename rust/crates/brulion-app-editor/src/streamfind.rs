//! [`StreamFind`] — the find bar over the days of the journal stream (`streamfind.h`, docs/UI.md
//! "Find and replace"): the bar's [`NoteFind`] keeps searching the day being written in (its
//! current match, showing it, replacing it), this object spans the days around it. It counts the
//! query in every day of the stream — the first `day_limit` days, newest first, and no more than
//! [`MAX_SEARCHED_CHARS`] of text; a day attached here (its [`PageController`], while the stream
//! has it on screen or in its cache) by its controller's text, any other from its file
//! ([`EditorHost::read`], cached until the host says the file changed) — and moves the search
//! from day to day: next / previous at the end of a day, a new query or a replace with nothing
//! after it in that day go on to the nearest day with a match ([`StreamFindEvent::DayRequested`]:
//! the view scrolls there and makes it the day written in; [`NoteFind::enter`] then shows that
//! day's first or last match), round the stream to the first day again.
//!
//! Replace all covers every day searched: the day written in through the [`NoteFind`] (one undo
//! step in its editor), the other attached days through their controllers (an undo step each),
//! the rest written through the host — compare-and-swap against what was read, so a file changed
//! meanwhile is left alone and named. [`StreamFind::undo`] puts back what that replace changed,
//! only where the text is still what it wrote.
//!
//! The days are the owner's list of paths, top to bottom ([`StreamFind::set_days`]: the C++'s
//! model with the role "path"; `None` = no model).
//!
//! # What the owner runs (the C++'s connections and event loop)
//!
//! * The bar's signals: the stream takes its own copy of the [`NoteFind`]'s events and handles
//!   them at the start of each of its commands and in [`StreamFind::pump`]; after changing the
//!   bar directly (its query, options, controller, `active`), call `pump()` before reading the
//!   stream's counts — the C++ handled them inside the bar's call.
//! * [`StreamFindEvent::DayRequested`]: the view makes that day the bar's (attaching its
//!   controller, [`NoteFind::set_controller`]) before the stream's next call; [`StreamFind::pump`]
//!   then shows the day's first or last match (the C++'s queued call). A request the view did not
//!   follow is forgotten at the stream's next call.
//! * The host's signals: [`StreamFind::handle_host_event`].
//! * The recount timer: [`StreamFind::timer_active`] / [`StreamFind::fire_timer`] (150 ms).
//!
//! # Differences
//!
//! * The bar and the days' controllers are shared (`Rc<RefCell<…>>`, held weakly as the C++'s
//!   `QPointer`s): no `RefCell` borrow of them may be held across a call here.
//! * The C++ connected each attached controller's rows and loading to a recount. Here an
//!   attached controller whose path, loading, source mode or searched text differ from what the
//!   last count saw (or that was dropped) is that pending change, wherever the C++ asked for it
//!   (`m_dirty`); [`StreamFind::pump`] starts the timer for it.
//! * `saveOpenEditorsRequested()` is [`EditorHost::request_save_open_editors`].
//! * Replace all's and undo's results are [`ReplaceAllResult`] / [`UndoResult`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::{Rc, Weak};

use brulion_text::FindOptions;

use crate::controller::PageController;
use crate::host::{EditorHost, HostEvent, WriteResult};
use crate::notefind::{NoteFind, NoteFindEvent, one_line};

/// Text searched at most (UTF-16 units over every day, as the C++ counted): an old journal of
/// many years stops there.
pub const MAX_SEARCHED_CHARS: usize = 32 * 1024 * 1024;
pub const DEFAULT_DAY_LIMIT: usize = 1000;
/// Recount the other days this long after a change (a day's edit, a file synced in, new days).
pub const RECOUNT_DELAY_MS: u32 = 150;

/// The signals of [`StreamFind`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamFindEvent {
    HostChanged,
    ModelChanged,
    FindChanged,
    DayLimitChanged,
    /// The counts changed.
    Changed,
    /// Make the day at `row` (`path`) of the days the one written in: the search continues there.
    DayRequested {
        row: usize,
        path: String,
    },
}

/// What [`StreamFind::replace_all`] did (`{count, days, token, changed, failed}`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReplaceAllResult {
    pub count: usize,
    pub days: usize,
    /// For [`StreamFind::undo`]; 0: nothing replaced.
    pub token: u32,
    /// Paths left alone: they changed since they were read.
    pub changed: Vec<String>,
    pub failed: Vec<String>,
}

/// What [`StreamFind::undo`] did (`{restored, left}`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UndoResult {
    /// Days put back.
    pub restored: usize,
    /// Paths that changed since the replace.
    pub left: Vec<String>,
}

#[derive(Debug, Clone, Default)]
struct Day {
    path: String,
    matches: usize,
    links: usize,
    frontmatter: usize,
}

struct UndoFile {
    path: String,
    before: String,
    after: String,
}

struct UndoEdit {
    controller: Weak<RefCell<PageController>>,
    path: String,
    token: String,
}

struct Attached {
    page: Weak<RefCell<PageController>>,
    /// What the last count saw of it ([`page_state`]); `None`: not counted yet.
    seen: Option<u64>,
}

/// A fingerprint of what a count reads of a controller: its path, loading, source mode and text.
fn page_state(page: &PageController) -> u64 {
    let mut h = DefaultHasher::new();
    page.path().hash(&mut h);
    page.loaded().hash(&mut h);
    page.source_mode().hash(&mut h);
    if page.loaded() {
        if page.source_mode() {
            page.source_text()
        } else {
            page.text()
        }
        .hash(&mut h);
    }
    h.finish()
}

/// The find bar over the journal stream (see the module docs).
pub struct StreamFind {
    host: Option<Rc<dyn EditorHost>>,
    model: Option<Vec<String>>,
    find: Option<Weak<RefCell<NoteFind>>>,
    pages: Vec<Attached>,
    /// File texts (`None`: unreadable).
    cache: HashMap<String, Option<String>>,
    day_limit: usize,
    /// The days searched, top to bottom (the day written in: counted by the bar).
    days: Vec<Day>,
    /// What `days` were counted for.
    query: String,
    options: FindOptions,
    limited: bool,
    dirty: bool,
    timer: bool,
    token: u32,
    undo_edits: Vec<UndoEdit>,
    undo_files: Vec<UndoFile>,
    /// A day requested: `enter(forward)` once the bar's controller is that day's.
    awaiting: Option<(String, bool)>,
    /// The queued `enter` ([`StreamFind::pump`]).
    queued_enter: Option<(String, bool)>,
    events: Vec<StreamFindEvent>,
}

impl std::fmt::Debug for StreamFind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamFind")
            .field("query", &self.query)
            .field("days", &self.days.len())
            .finish()
    }
}

impl Default for StreamFind {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamFind {
    pub fn new() -> Self {
        StreamFind {
            host: None,
            model: None,
            find: None,
            pages: Vec::new(),
            cache: HashMap::new(),
            day_limit: DEFAULT_DAY_LIMIT,
            days: Vec::new(),
            query: String::new(),
            options: FindOptions::default(),
            limited: false,
            dirty: true,
            timer: false,
            token: 0,
            undo_edits: Vec::new(),
            undo_files: Vec::new(),
            awaiting: None,
            queued_enter: None,
            events: Vec::new(),
        }
    }

    // --- Events, timer, the owner's loop ------------------------------------------------------

    /// The signals since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<StreamFindEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn events(&self) -> &[StreamFindEvent] {
        &self.events
    }

    fn emit(&mut self, e: StreamFindEvent) {
        self.events.push(e);
    }

    pub fn timer_active(&self) -> bool {
        self.timer
    }

    pub fn fire_timer(&mut self) {
        self.handle_find_events(true);
        if std::mem::take(&mut self.timer) {
            self.recount();
        }
    }

    /// A turn of the event loop: the bar's signals, the attached controllers' changes (the
    /// timer starts), the queued `enter` of a day switched to.
    pub fn pump(&mut self) {
        self.handle_find_events(true);
        if !self.dirty && self.pages_changed() {
            self.schedule();
        }
        if let Some((path, forward)) = self.queued_enter.take()
            && let Some(find) = self.find()
        {
            let here = find
                .borrow()
                .controller()
                .is_some_and(|c| c.borrow().path() == path);
            if here {
                find.borrow_mut().enter(forward);
            }
            self.handle_find_events(false);
        }
    }

    /// The host's signal `event`.
    pub fn handle_host_event(&mut self, event: &HostEvent) {
        if let HostEvent::FileChanged(path) = event {
            self.on_file_changed(path);
        }
    }

    // --- Properties ---------------------------------------------------------------------------

    pub fn host(&self) -> Option<&Rc<dyn EditorHost>> {
        self.host.as_ref()
    }

    pub fn set_host(&mut self, host: Option<Rc<dyn EditorHost>>) {
        let same = match (&self.host, &host) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            _ => false,
        };
        if same {
            return;
        }
        self.host = host;
        self.cache.clear();
        self.emit(StreamFindEvent::HostChanged);
        self.schedule();
    }

    /// The days top to bottom (their paths); `None`: no model.
    pub fn days(&self) -> Option<&[String]> {
        self.model.as_deref()
    }

    /// The model set, or its rows changed (inserted, removed, moved, reset, data).
    pub fn set_days(&mut self, days: Option<Vec<String>>) {
        let changed = self.model.is_some() != days.is_some();
        let rows_changed = self.model != days;
        if !rows_changed {
            return;
        }
        self.model = days;
        if changed {
            self.emit(StreamFindEvent::ModelChanged);
        }
        self.schedule();
    }

    /// The bar's search in the day written in.
    pub fn find(&self) -> Option<Rc<RefCell<NoteFind>>> {
        self.find.as_ref().and_then(Weak::upgrade)
    }

    pub fn set_find(&mut self, find: Option<&Rc<RefCell<NoteFind>>>) {
        let old = self.find();
        let same = match (&old, find) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            _ => false,
        };
        if same {
            return;
        }
        if let Some(old) = old {
            let mut old = old.borrow_mut();
            old.set_observed(false);
            old.set_wrap(true);
        }
        self.find = find.map(Rc::downgrade);
        if let Some(find) = find {
            let mut f = find.borrow_mut();
            f.set_wrap(false);
            f.set_observed(true);
        }
        self.emit(StreamFindEvent::FindChanged);
        self.recount();
    }

    /// How many days (from the top) are searched; 0: all of them.
    pub fn day_limit(&self) -> usize {
        self.day_limit
    }

    pub fn set_day_limit(&mut self, limit: usize) {
        if self.day_limit == limit {
            return;
        }
        self.day_limit = limit;
        self.emit(StreamFindEvent::DayLimitChanged);
        self.schedule();
    }

    /// Matches in every day searched.
    pub fn count(&self) -> usize {
        self.find().map_or(0, |f| f.borrow().count())
            + self.days.iter().map(|d| d.matches).sum::<usize>()
    }

    /// The match shown, counted over the days from the top; -1: none.
    pub fn current(&self) -> isize {
        let Some(find) = self.find() else { return -1 };
        let current = find.borrow().current();
        if current < 0 {
            return -1;
        }
        let active = self.active_path();
        let mut before = 0;
        for d in &self.days {
            if d.path == active {
                return before + current;
            }
            before += d.matches as isize;
        }
        current // (a day the stream does not list: counted on its own)
    }

    /// Days with a match.
    pub fn day_count(&self) -> usize {
        let here = self.find().is_some_and(|f| f.borrow().count() > 0);
        usize::from(here) + self.days.iter().filter(|d| d.matches > 0).count()
    }

    /// Days searched.
    pub fn searched_days(&self) -> usize {
        self.days.len()
    }

    /// The stream has more days than were searched (day limit, [`MAX_SEARCHED_CHARS`]).
    pub fn limited(&self) -> bool {
        self.limited
    }

    /// Of the matches: those inside links (Replace all's warnings).
    pub fn link_matches(&self) -> usize {
        self.find().map_or(0, |f| f.borrow().link_matches())
            + self.days.iter().map(|d| d.links).sum::<usize>()
    }

    /// Of the matches: those in the YAML frontmatter.
    pub fn frontmatter_matches(&self) -> usize {
        self.find().map_or(0, |f| f.borrow().frontmatter_matches())
            + self.days.iter().map(|d| d.frontmatter).sum::<usize>()
    }

    /// Matches in the day at `path` (the day written in: the bar's count); 0 when not searched.
    pub fn count_in(&self, path: &str) -> usize {
        if let Some(find) = self.find()
            && path == self.active_path()
        {
            return find.borrow().count();
        }
        self.day_index(path).map_or(0, |i| self.days[i].matches)
    }

    // --- Commands -------------------------------------------------------------------------------

    /// A day's controller while the stream has it (its live text is searched instead of its
    /// file).
    pub fn attach(&mut self, page: &Rc<RefCell<PageController>>) {
        if self
            .pages
            .iter()
            .any(|a| std::ptr::eq(a.page.as_ptr(), Rc::as_ptr(page)))
        {
            return;
        }
        self.pages.push(Attached {
            page: Rc::downgrade(page),
            seen: None,
        });
        self.schedule();
    }

    pub fn detach(&mut self, page: &Rc<RefCell<PageController>>) {
        let Some(i) = self
            .pages
            .iter()
            .position(|a| std::ptr::eq(a.page.as_ptr(), Rc::as_ptr(page)))
        else {
            return;
        };
        self.pages.remove(i);
        self.pages.retain(|a| a.page.strong_count() > 0);
        // Its edits are in its file now (or soon: the file's change comes through fileChanged()).
        self.schedule();
    }

    /// Count again now (what is pending goes first).
    pub fn refresh(&mut self) {
        self.handle_find_events(true);
        if let Some(find) = self.find() {
            find.borrow_mut().refresh();
            self.handle_find_events(false);
        }
        if self.is_dirty() || self.timer || self.query_changed() {
            self.recount();
        }
    }

    /// The next match: in the day written in, else in the nearest day after it that has one
    /// (round the stream).
    pub fn next(&mut self) {
        self.handle_find_events(true);
        let Some(find) = self.find() else { return };
        self.refresh();
        find.borrow_mut().next(); // at the day's end: EndReached → move_to_day()
        self.handle_find_events(false);
    }

    /// The previous match: in the day written in, else in the nearest day before it.
    pub fn previous(&mut self) {
        self.handle_find_events(true);
        let Some(find) = self.find() else { return };
        self.refresh();
        find.borrow_mut().previous();
        self.handle_find_events(false);
    }

    /// The day written in's current match replaced ([`NoteFind::replace_current`]), then the next
    /// one shown — in a later day when it was that day's last.
    pub fn replace_current(&mut self, replacement: &str) -> bool {
        self.handle_find_events(true);
        let Some(find) = self.find() else {
            return false;
        };
        self.refresh();
        let nothing_here = {
            let f = find.borrow();
            f.count() == 0 && !f.stale()
        };
        if nothing_here {
            find.borrow_mut().next(); // nothing in this day: show the next day's first match, replace nothing
            self.handle_find_events(false);
            return false;
        }
        let replaced = find.borrow_mut().replace_current(replacement);
        self.handle_find_events(false);
        replaced
    }

    /// Every match of every day searched replaced.
    pub fn replace_all(&mut self, replacement: &str) -> ReplaceAllResult {
        self.handle_find_events(true);
        let mut out = ReplaceAllResult::default();
        let (Some(find), Some(host)) = (self.find(), self.host.clone()) else {
            return out;
        };
        // Reading mode (the stream's days share it): no day is changed, not even one only on disk.
        if let Some(page) = find.borrow().controller() {
            let read_only = page.borrow().read_only();
            if read_only {
                page.borrow_mut()
                    .emit(crate::controller::ControllerEvent::EditRefused);
                return out;
            }
        }
        self.refresh();
        let line = one_line(replacement);
        let mut edits = Vec::new();
        let mut files = Vec::new();
        // The day written in: one undo step in its editor (in source mode its source editor's).
        let page = find.borrow().controller();
        if let Some(page) = page {
            let before = page.borrow().undo_token();
            let n = find.borrow_mut().replace_all(&line);
            self.handle_find_events(false);
            if n > 0 {
                out.count += n;
                out.days += 1;
                let p = page.borrow();
                if !p.source_mode() && p.undo_token() != before {
                    edits.push(UndoEdit {
                        controller: Rc::downgrade(&page),
                        path: p.path().to_owned(),
                        token: p.undo_token(),
                    });
                }
            }
        }
        // Editors elsewhere (the side panel) save what they hold before files are written.
        host.request_save_open_editors();
        let active = self.active_path();
        let days = self.days.clone();
        for day in &days {
            if day.path == active || day.matches == 0 {
                continue;
            }
            let page = self.attached(&day.path).filter(|p| {
                let p = p.borrow();
                p.loaded() && !p.source_mode()
            });
            if let Some(page) = page {
                let text = page.borrow().text();
                let matches = brulion_text::find_matches(&text, &self.query, self.options, None);
                if matches.is_empty() || !page.borrow_mut().replace_text_ranges(&matches, &line) {
                    continue;
                }
                out.count += matches.len();
                out.days += 1;
                let p = page.borrow();
                edits.push(UndoEdit {
                    controller: Rc::downgrade(&page),
                    path: p.path().to_owned(),
                    token: p.undo_token(),
                });
                continue;
            }
            let Some(before) = host.read(&day.path) else {
                out.failed.push(day.path.clone());
                continue;
            };
            let matches = brulion_text::find_matches(&before, &self.query, self.options, None);
            let after = brulion_text::replace_matches(&before, &matches, &line);
            if matches.is_empty() || after == before {
                continue;
            }
            match host.write_if_unchanged(&day.path, &after, &before) {
                WriteResult::Written => {
                    out.count += matches.len();
                    out.days += 1;
                    files.push(UndoFile {
                        path: day.path.clone(),
                        before,
                        after,
                    });
                    self.cache.remove(&day.path);
                }
                WriteResult::Changed => out.changed.push(day.path.clone()),
                WriteResult::Failed => out.failed.push(day.path.clone()),
            }
        }
        if out.count > 0 {
            self.undo_edits = edits;
            self.undo_files = files;
            self.token += 1;
            out.token = self.token;
        }
        self.recount();
        out
    }

    /// Put back the replace `token`.
    pub fn undo(&mut self, token: u32) -> UndoResult {
        self.handle_find_events(true);
        let mut out = UndoResult::default();
        let Some(host) = self.host.clone() else {
            return out;
        };
        if token == 0 || token != self.token {
            return out;
        }
        for e in std::mem::take(&mut self.undo_edits) {
            let page = e.controller.upgrade();
            let undone = page.is_some_and(|p| {
                let same = p.borrow().path() == e.path;
                same && p.borrow_mut().undo_step(&e.token)
            });
            if undone {
                out.restored += 1;
            } else {
                out.left.push(e.path);
            }
        }
        for f in std::mem::take(&mut self.undo_files) {
            if host.write_if_unchanged(&f.path, &f.before, &f.after) == WriteResult::Written {
                out.restored += 1;
                self.cache.remove(&f.path);
            } else {
                out.left.push(f.path);
            }
        }
        self.token += 1; // undone once
        self.recount();
        out
    }

    // --- Inside ---------------------------------------------------------------------------------

    /// What the C++'s connections to the bar did, for its events since the last look. `entry`: a
    /// new call of the owner — a day request the view did not follow since is forgotten.
    fn handle_find_events(&mut self, entry: bool) {
        // A day requested before this call: the view has switched to it by now (its
        // ControllerChanged comes first), or could not (no such day on screen) — then nothing
        // waits for it any more.
        let mut requested_before = if entry { self.awaiting.take() } else { None };
        while let Some(find) = self.find() {
            let events = find.borrow_mut().take_observed();
            if events.is_empty() {
                break;
            }
            for e in events {
                match e {
                    NoteFindEvent::MatchesChanged => {
                        // A new query or new options: every day again (a day's edit: its own count).
                        if self.is_dirty() || self.query_changed() {
                            self.recount();
                        } else {
                            self.emit(StreamFindEvent::Changed);
                        }
                    }
                    NoteFindEvent::ActiveChanged => self.recount(),
                    NoteFindEvent::ControllerChanged => {
                        self.emit(StreamFindEvent::Changed);
                        // Once that day's controller is the bar's (the view switches the day
                        // written in): its first match going down, its last going up. Queued:
                        // the bar's editor follows the day too.
                        if let Some(awaiting) =
                            requested_before.take().or_else(|| self.awaiting.take())
                        {
                            self.queued_enter = Some(awaiting);
                        }
                    }
                    NoteFindEvent::EndReached(forward) => self.move_to_day(forward),
                    _ => {}
                }
            }
        }
    }

    fn schedule(&mut self) {
        self.dirty = true;
        if self.find().is_some_and(|f| f.borrow().active()) {
            self.timer = true;
        }
    }

    /// `m_dirty`, with the attached controllers' changes the C++'s connections reported.
    fn is_dirty(&self) -> bool {
        self.dirty || self.pages_changed()
    }

    fn pages_changed(&self) -> bool {
        self.pages.iter().any(|a| match a.page.upgrade() {
            None => true,
            Some(p) => a.seen != Some(page_state(&p.borrow())),
        })
    }

    fn active_path(&self) -> String {
        self.find()
            .and_then(|f| f.borrow().controller())
            .map(|c| c.borrow().path().to_owned())
            .unwrap_or_default()
    }

    /// The bar's query or options are not those `days` were counted for.
    fn query_changed(&self) -> bool {
        self.find().is_some_and(|f| {
            let f = f.borrow();
            f.applied_query() != self.query || f.options() != self.options
        })
    }

    fn attached(&self, path: &str) -> Option<Rc<RefCell<PageController>>> {
        self.pages
            .iter()
            .filter_map(|a| a.page.upgrade())
            .find(|p| p.borrow().path() == path)
    }

    /// The row of the day at `path` in `days`; `None` when it is not searched.
    fn day_index(&self, path: &str) -> Option<usize> {
        self.days.iter().position(|d| d.path == path)
    }

    /// The text of a day not written in: its attached controller's, else its file's (cached);
    /// `None` when the file cannot be read.
    fn text_of(&mut self, path: &str) -> Option<String> {
        if let Some(page) = self.attached(path) {
            let p = page.borrow();
            if p.loaded() {
                return Some(if p.source_mode() {
                    p.source_text()
                } else {
                    p.text()
                });
            }
        }
        if let Some(cached) = self.cache.get(path) {
            return cached.clone();
        }
        let text = self.host.as_ref().and_then(|h| h.read(path));
        self.cache.insert(path.to_owned(), text.clone());
        text
    }

    fn count_day(&self, day: &mut Day, text: &str) {
        let matches = brulion_text::find_matches(text, &self.query, self.options, None);
        day.matches = matches.len();
        day.links = 0;
        day.frontmatter = 0;
        if matches.is_empty() {
            return;
        }
        let body_start = brulion_markdown::find_frontmatter(text).map_or(0, |f| f.body_start);
        for range in matches {
            if range.start < body_start {
                day.frontmatter += 1;
            } else if brulion_text::is_inside_link(text, range) {
                day.links += 1;
            }
        }
    }

    fn recount(&mut self) {
        self.timer = false;
        self.dirty = false;
        self.days.clear();
        self.limited = false;
        self.pages.retain(|a| a.page.strong_count() > 0);
        for a in &mut self.pages {
            a.seen = a.page.upgrade().map(|p| page_state(&p.borrow()));
        }
        let find = self.find();
        let active_find = find.as_ref().is_some_and(|f| f.borrow().active());
        let (Some(find), true, Some(model)) = (find, active_find, self.model.clone()) else {
            self.query.clear();
            self.emit(StreamFindEvent::Changed);
            return;
        };
        {
            let f = find.borrow();
            self.query = f.applied_query().to_owned();
            self.options = f.options();
        }
        let rows = model.len();
        let limit = if self.day_limit > 0 {
            rows.min(self.day_limit)
        } else {
            rows
        };
        self.limited = limit < rows;
        let active = self.active_path();
        let mut searched = 0;
        // Texts of days that left the stream go from the cache.
        let mut kept: HashMap<String, Option<String>> = HashMap::new();
        for path in &model[..limit] {
            let mut day = Day {
                path: path.clone(),
                ..Day::default()
            };
            if day.path != active && !self.query.is_empty() && !day.path.is_empty() {
                let text = self.text_of(&day.path);
                if let Some(cached) = self.cache.get(&day.path) {
                    kept.insert(day.path.clone(), cached.clone());
                }
                searched += text.as_deref().map_or(0, brulion_util::strings::utf16_len);
                if searched > MAX_SEARCHED_CHARS {
                    self.limited = true;
                    break;
                }
                if let Some(text) = text {
                    self.count_day(&mut day, &text);
                }
            }
            self.days.push(day);
        }
        if !self.query.is_empty() {
            self.cache = kept;
        }
        self.emit(StreamFindEvent::Changed);
    }

    /// Go on to the nearest day after (`forward`) / before the day written in that has a match.
    fn move_to_day(&mut self, forward: bool) {
        let Some(find) = self.find() else { return };
        if !find.borrow().active() {
            return;
        }
        if self.is_dirty() || self.timer {
            self.recount();
        }
        let n = self.days.len();
        let active_row = self.day_index(&self.active_path());
        for step in 1..=n {
            let i = match active_row {
                None => {
                    if forward {
                        step - 1
                    } else {
                        n - step
                    }
                }
                Some(a) => {
                    if forward {
                        (a + step) % n
                    } else {
                        (a + n - step % n) % n
                    }
                }
            };
            if Some(i) == active_row {
                // Round the stream back to this day: its first / last match, if it has one.
                if find.borrow().count() > 0 {
                    find.borrow_mut().enter(forward);
                }
                return;
            }
            if self.days[i].matches == 0 {
                continue;
            }
            let path = self.days[i].path.clone();
            self.awaiting = Some((path.clone(), forward));
            self.emit(StreamFindEvent::DayRequested { row: i, path });
            return;
        }
        // Only this day has matches, or none at all.
        if active_row.is_none() && find.borrow().count() > 0 {
            find.borrow_mut().enter(forward);
        }
    }

    fn on_file_changed(&mut self, path: &str) {
        self.cache.remove(path);
        if self.day_index(path).is_some() {
            self.schedule();
        }
    }
}
