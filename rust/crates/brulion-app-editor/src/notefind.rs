//! [`NoteFind`] — the find bar's logic for one note (`notefind.h`, docs/UI.md "Find and
//! replace"): the matches of a query in the page's actual Markdown ([`PageController::text`], in
//! source mode its [`PageController::source_text`]), the current one, going to it, replacing. The
//! matches are recounted a moment after the text changes (longer on big notes), never touching
//! the caret: only [`NoteFind::next`], [`NoteFind::previous`] and the replaces request a target. A
//! query or option just changed goes to the nearest match from where the bar was opened. An edit
//! leaves no current match (the one shown may have moved or gone): the next one counts from its
//! place. Replace only ever replaces the match on show.
//!
//! Replacing goes through the [`PageController`]: one undo step, other blocks' bytes untouched,
//! the usual save and merge. In source mode the text belongs to the source editor, with its own
//! undo: [`NoteFindEvent::SourceReplaceRequested`] hands it the ranges (and the
//! [`NoteFind::set_source_replacer`] hook, when set, replaces them at once, as the C++'s
//! connected TextEdit did).
//!
//! Positions are byte offsets (R5): matches of the searched text, a target's `from`/`to` in its
//! row's edit text, and `source_from`/`source_to` in the text the source editor shows — the
//! file's text with every line break one "\n" ([`crate::blocktext::shown_text`]; the C++ counted
//! a TextEdit's UTF-16 units with the same rule).
//!
//! # Where it matches Qt on purpose
//!
//! * The order of state changes and signals ([`NoteFindEvent`]s, [`NoteFind::take_events`]).
//! * The recount timer is the owner's: [`NoteFind::timer_interval`] (`None`: not running) and
//!   [`NoteFind::fire_timer`]; 120 ms, 400 ms on a note over 200 Ki UTF-16 units.
//!
//! # Differences
//!
//! * The controller is shared (`Rc<RefCell<PageController>>`, held weakly as the C++'s
//!   `QPointer`): no `RefCell` borrow of it may be held across a call here.
//! * The C++ connected the controller's signals (rows, data, source text, source mode, loading)
//!   to start the recount timer. Here a text different from the one counted counts as that
//!   pending change wherever the C++ asked whether the timer ran ([`NoteFind::refresh`],
//!   [`NoteFind::stale`], the replaces), and [`NoteFind::poll`] starts the timer for an owner that
//!   wants the debounce (call it when the controller's model or source text changed).

use std::cell::RefCell;
use std::ops::Range;
use std::rc::{Rc, Weak};

use brulion_text::FindOptions;

use crate::controller::PageController;
use crate::controller::find::TextLocation;

/// Recount this long after the last change: about what a keystroke costs nobody on a usual note,
/// and on a big one (a long journal, an imported book) typing is not held up.
pub const RECOUNT_DELAY_MS: u32 = 120;
pub const RECOUNT_DELAY_BIG_MS: u32 = 400;
/// A note this long (UTF-16 units, as the C++ counted) is big.
pub const BIG_NOTE: usize = 200 * 1024;

/// Where a match is (`targetOf()`'s map).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindTarget {
    /// Positions in the source editor's text (every line break one "\n"; bytes).
    pub source_from: usize,
    pub source_to: usize,
    /// The page is in source mode: only the source positions are known.
    pub source: bool,
    /// Outside source mode: the row and range in that row's edit text, `editable`, the cell of a
    /// table ([`PageController::locate_text`]); `None` in source mode (the C++'s map had no
    /// such keys).
    pub location: Option<TextLocation>,
}

/// The signals of [`NoteFind`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteFindEvent {
    ControllerChanged,
    ActiveChanged,
    QueryChanged,
    OptionsChanged,
    /// `appliedQuery`, `count`, `current`, `linkMatches`, `frontmatterMatches` changed.
    MatchesChanged,
    /// Show this match.
    TargetRequested(FindTarget),
    /// Source mode: replace these ranges (source editor positions, ascending) in the source
    /// editor.
    SourceReplaceRequested {
        ranges: Vec<Range<usize>>,
        replacement: String,
    },
    WrapChanged,
    /// `wrap` off: there is no match after (`true`) / before the one on show in this note.
    EndReached(bool),
}

/// The source editor's side of [`NoteFindEvent::SourceReplaceRequested`], run at once: the
/// ranges (source editor positions) and the replacement.
pub type SourceReplacer = Box<dyn FnMut(&[Range<usize>], &str)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Enter {
    None,
    First,
    Last,
}

/// Position in the source editor (every line break one "\n") of `offset` of the text with its
/// own line endings.
pub fn source_position(text: &str, offset: usize) -> usize {
    let b = text.as_bytes();
    let mut position = offset;
    let mut i = 0;
    while i + 1 < offset {
        if b[i] == b'\r' && b[i + 1] == b'\n' {
            position -= 1;
        }
        i += 1;
    }
    position
}

/// The offset of a source editor position: the inverse of [`source_position`].
pub fn offset_of_source_position(text: &str, position: usize) -> usize {
    let b = text.as_bytes();
    let mut seen = 0;
    let mut i = 0;
    while i < b.len() {
        if seen >= position {
            return i;
        }
        if b[i] == b'\r' && i + 1 < b.len() && b[i + 1] == b'\n' {
            i += 1;
        }
        i += 1;
        seen += 1;
    }
    b.len()
}

/// `text` as one line: a line break pasted into the field would never match.
pub fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

/// The index of the first of `matches` that starts at or after `origin` (their count when none
/// does).
fn first_from(matches: &[Range<usize>], origin: usize) -> usize {
    matches.partition_point(|m| m.start < origin)
}

/// The find bar of one note (see the module docs).
pub struct NoteFind {
    controller: Option<Weak<RefCell<PageController>>>,
    active: bool,
    query: String,
    applied_query: String,
    options: FindOptions,
    applied_options: FindOptions,
    /// The text `matches` are ranges of.
    text: String,
    matches: Vec<Range<usize>>,
    current: isize,
    link_matches: usize,
    frontmatter_matches: usize,
    origin: usize,
    jump: bool,
    wrap: bool,
    enter: Enter,
    timer: Option<u32>,
    events: Vec<NoteFindEvent>,
    /// The events a [`crate::streamfind::StreamFind`] connected to this bar has not seen yet.
    observed: Option<Vec<NoteFindEvent>>,
    source_replacer: Option<SourceReplacer>,
}

impl std::fmt::Debug for NoteFind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NoteFind")
            .field("query", &self.query)
            .field("count", &self.matches.len())
            .field("current", &self.current)
            .finish()
    }
}

impl Default for NoteFind {
    fn default() -> Self {
        Self::new()
    }
}

impl NoteFind {
    pub fn new() -> Self {
        NoteFind {
            controller: None,
            active: false,
            query: String::new(),
            applied_query: String::new(),
            options: FindOptions::default(),
            applied_options: FindOptions::default(),
            text: String::new(),
            matches: Vec::new(),
            current: -1,
            link_matches: 0,
            frontmatter_matches: 0,
            origin: 0,
            jump: false,
            wrap: true,
            enter: Enter::None,
            timer: None,
            events: Vec::new(),
            observed: None,
            source_replacer: None,
        }
    }

    // --- Events and the timer -------------------------------------------------------------------

    /// The signals since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<NoteFindEvent> {
        std::mem::take(&mut self.events)
    }

    /// The signals not taken yet.
    pub fn events(&self) -> &[NoteFindEvent] {
        &self.events
    }

    fn emit(&mut self, e: NoteFindEvent) {
        if let Some(observed) = &mut self.observed {
            observed.push(e.clone());
        }
        self.events.push(e);
    }

    /// A stream search listens to this bar (its own copy of the events).
    pub(crate) fn set_observed(&mut self, on: bool) {
        self.observed = on.then(Vec::new);
    }

    pub(crate) fn take_observed(&mut self) -> Vec<NoteFindEvent> {
        self.observed
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// The source editor's replacing, run when source mode's ranges are handed over (see
    /// [`SourceReplacer`]); the event is emitted either way.
    pub fn set_source_replacer(&mut self, replacer: Option<SourceReplacer>) {
        self.source_replacer = replacer;
    }

    /// The recount timer's interval while it runs.
    pub fn timer_interval(&self) -> Option<u32> {
        self.timer
    }

    /// The recount timer's timeout.
    pub fn fire_timer(&mut self) {
        if self.timer.take().is_some() {
            self.recount();
        }
    }

    /// What the C++'s connections to the controller did: a change of the text searched (or of
    /// source mode, or loading) starts the recount timer.
    pub fn poll(&mut self) {
        if self.active && self.timer.is_none() && self.text != self.source_of_search() {
            self.schedule(false);
        }
    }

    // --- Properties -----------------------------------------------------------------------------

    /// The note searched (a day of the journal stream: the day being written in).
    pub fn controller(&self) -> Option<Rc<RefCell<PageController>>> {
        self.controller.as_ref().and_then(Weak::upgrade)
    }

    pub fn set_controller(&mut self, controller: Option<&Rc<RefCell<PageController>>>) {
        let same = match (self.controller(), controller) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(&a, b),
            _ => false,
        };
        if same {
            return;
        }
        self.controller = controller.map(Rc::downgrade);
        self.current = -1;
        self.emit(NoteFindEvent::ControllerChanged);
        self.schedule(false);
    }

    /// The bar is open: only then the matches are kept up to date.
    pub fn active(&self) -> bool {
        self.active
    }

    pub fn set_active(&mut self, active: bool) {
        if self.active == active {
            return;
        }
        self.active = active;
        self.emit(NoteFindEvent::ActiveChanged);
        if self.active {
            self.schedule(false);
            return;
        }
        self.timer = None;
        self.enter = Enter::None;
        self.text.clear();
        self.matches.clear();
        self.current = -1;
        self.applied_query.clear();
        self.emit(NoteFindEvent::MatchesChanged);
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn set_query(&mut self, query: &str) {
        let line = one_line(query);
        if self.query == line {
            return;
        }
        self.query = line;
        self.emit(NoteFindEvent::QueryChanged);
        self.schedule(true);
    }

    pub fn match_case(&self) -> bool {
        self.options.match_case
    }

    pub fn set_match_case(&mut self, on: bool) {
        self.set_option(|o| &mut o.match_case, on);
    }

    pub fn match_diacritics(&self) -> bool {
        self.options.match_diacritics
    }

    pub fn set_match_diacritics(&mut self, on: bool) {
        self.set_option(|o| &mut o.match_diacritics, on);
    }

    pub fn whole_word(&self) -> bool {
        self.options.whole_word
    }

    pub fn set_whole_word(&mut self, on: bool) {
        self.set_option(|o| &mut o.whole_word, on);
    }

    /// The query the matches are for (settles after typing stops): what the views highlight.
    pub fn applied_query(&self) -> &str {
        &self.applied_query
    }

    pub fn count(&self) -> usize {
        self.matches.len()
    }

    /// The match shown, -1: none yet.
    pub fn current(&self) -> isize {
        self.current
    }

    /// Of the matches: those inside links ([`brulion_text::is_inside_link`]; a replace makes the
    /// link point elsewhere).
    pub fn link_matches(&self) -> usize {
        self.link_matches
    }

    /// Of the matches: those in the YAML frontmatter, which the block view hides in its panel.
    pub fn frontmatter_matches(&self) -> usize {
        self.frontmatter_matches
    }

    pub fn options(&self) -> FindOptions {
        self.options
    }

    /// Next and previous go round the note (default). Off (the journal stream: StreamFind), the
    /// note's end is [`NoteFindEvent::EndReached`] instead — also a new query or a replace with
    /// nothing after it.
    pub fn wrap(&self) -> bool {
        self.wrap
    }

    pub fn set_wrap(&mut self, wrap: bool) {
        if self.wrap == wrap {
            return;
        }
        self.wrap = wrap;
        self.emit(NoteFindEvent::WrapChanged);
    }

    /// The matches as counted (in the text searched at the last recount).
    pub fn matches(&self) -> &[Range<usize>] {
        &self.matches
    }

    /// A recount is pending (the text, the query or the options changed since).
    pub fn stale(&self) -> bool {
        self.timer.is_some()
            || self.jump
            || self.applied_query != self.query
            || self.applied_options != self.options
            || self.text != self.source_of_search()
    }

    // --- Commands -------------------------------------------------------------------------------

    /// Show the note's first (`first`) or last match as soon as the note is loaded and counted —
    /// the journal stream moving to another day; the controller may change before that. A note
    /// without a match then: [`NoteFindEvent::EndReached`]`(first)`.
    pub fn enter(&mut self, first: bool) {
        self.enter = if first { Enter::First } else { Enter::Last };
        self.jump = false;
        if !self.active || !self.controller().is_some_and(|c| c.borrow().loaded()) {
            return; // once the note is loaded (recount())
        }
        self.timer = None;
        self.recount();
    }

    /// The next match goes from where the caret is: `source_position` in source mode's editor
    /// (-1: its start), else the block being edited or selected (the bar was just opened).
    pub fn set_origin_here(&mut self, source_position: isize) {
        let Some(controller) = self.controller() else {
            return;
        };
        let c = controller.borrow();
        if c.source_mode() {
            self.origin = if source_position >= 0 {
                offset_of_source_position(&c.source_text(), source_position as usize)
            } else {
                0
            };
            return;
        }
        let row = if c.editing_row() >= 0 {
            c.editing_row()
        } else {
            c.selected_row()
        };
        self.origin = if row >= 0 {
            c.text_offset_of_row(row)
        } else {
            0
        };
    }

    /// Count again now (what is pending goes first in next(), previous() and the replaces too).
    pub fn refresh(&mut self) {
        if self.timer.is_some()
            || self.applied_query != self.query
            || self.applied_options != self.options
            || self.text_changed()
        {
            self.timer = None;
            self.recount();
        }
    }

    pub fn next(&mut self) {
        self.refresh();
        let index = if self.current >= 0 {
            self.current as usize + 1
        } else {
            first_from(&self.matches, self.origin)
        };
        self.show_forward(index);
    }

    pub fn previous(&mut self) {
        self.refresh();
        // The match before the current one, else the last one before the origin.
        let at = if self.current >= 0 {
            self.current as usize
        } else {
            first_from(&self.matches, self.origin)
        };
        if at == 0 && !self.wrap {
            self.emit(NoteFindEvent::EndReached(false));
        } else if at > 0 {
            self.show(at as isize - 1);
        } else {
            self.show(self.matches.len() as isize - 1);
        }
    }

    /// The current match replaced, the one after it shown. No current match, or a recount still
    /// pending (the text or the options changed): a match is shown first and nothing is replaced
    /// — what is replaced has been seen. The same text as the match's: nothing to replace, the
    /// next one is shown. True when something was replaced.
    pub fn replace_current(&mut self, replacement: &str) -> bool {
        let Some(controller) = self.controller() else {
            return false;
        };
        // Something changed under a pending recount: the current match is not what is on show.
        if self.jump
            || self.applied_query != self.query
            || self.applied_options != self.options
            || self.text != self.source_of_search()
        {
            self.timer = None;
            self.recount();
            if self.current < 0 {
                self.next();
            }
            return false;
        }
        self.timer = None;
        if self.matches.is_empty() {
            return false;
        }
        if self.current < 0 {
            self.next();
            return false;
        }
        let range = self.matches[self.current as usize].clone();
        let line = one_line(replacement);
        if self.text[range.clone()] == line {
            self.show_forward(self.current as usize + 1);
            return false;
        }
        if self.source_mode() {
            let shown =
                source_position(&self.text, range.start)..source_position(&self.text, range.end);
            self.request_source_replace(vec![shown], &line);
        } else if !controller
            .borrow_mut()
            .replace_text_ranges(std::slice::from_ref(&range), &line)
        {
            return false;
        }
        self.origin = range.start + line.len();
        self.jump = true;
        self.timer = None;
        self.recount();
        true
    }

    /// Every match replaced as one undo step. How many (0: none, or the same text).
    pub fn replace_all(&mut self, replacement: &str) -> usize {
        let Some(controller) = self.controller() else {
            return 0;
        };
        self.timer = None;
        self.jump = false;
        self.recount();
        let ranges = self.matches.clone();
        if ranges.is_empty() {
            return 0;
        }
        let line = one_line(replacement);
        if brulion_text::replace_matches(&self.text, &ranges, &line) == self.text {
            return 0;
        }
        if self.source_mode() {
            let b = self.text.as_bytes();
            let mut positions = Vec::with_capacity(ranges.len());
            let mut removed = 0; // "\r\n" pairs passed: one step through the text, not one per match
            let mut scanned = 0;
            for range in &ranges {
                let mut i = scanned;
                while i + 1 < range.start {
                    if b[i] == b'\r' && b[i + 1] == b'\n' {
                        removed += 1;
                    }
                    i += 1;
                }
                scanned = scanned.max(range.start.saturating_sub(1));
                positions.push(range.start - removed..range.end - removed);
            }
            self.request_source_replace(positions, &line);
        } else if !controller.borrow_mut().replace_text_ranges(&ranges, &line) {
            return 0;
        }
        self.current = -1;
        self.origin = 0;
        self.timer = None;
        self.recount();
        ranges.len()
    }

    // --- Inside ---------------------------------------------------------------------------------

    fn request_source_replace(&mut self, ranges: Vec<Range<usize>>, line: &str) {
        self.emit(NoteFindEvent::SourceReplaceRequested {
            ranges: ranges.clone(),
            replacement: line.to_owned(),
        });
        if let Some(replacer) = &mut self.source_replacer {
            replacer(&ranges, line);
        }
    }

    fn set_option(&mut self, option: fn(&mut FindOptions) -> &mut bool, on: bool) {
        if *option(&mut self.options) == on {
            return;
        }
        *option(&mut self.options) = on;
        self.emit(NoteFindEvent::OptionsChanged);
        self.schedule(true);
    }

    fn schedule(&mut self, jump: bool) {
        self.jump = self.jump || jump;
        if !self.active {
            return;
        }
        self.timer = Some(if brulion_util::strings::utf16_len(&self.text) > BIG_NOTE {
            RECOUNT_DELAY_BIG_MS
        } else {
            RECOUNT_DELAY_MS
        });
    }

    fn source_mode(&self) -> bool {
        self.controller().is_some_and(|c| c.borrow().source_mode())
    }

    fn source_of_search(&self) -> String {
        let Some(controller) = self.controller() else {
            return String::new();
        };
        let c = controller.borrow();
        if !c.loaded() {
            return String::new();
        }
        if c.source_mode() {
            c.source_text()
        } else {
            c.text()
        }
    }

    /// The controller's text changed since the last count while the bar is open: what started
    /// the C++'s timer (see the module docs).
    fn text_changed(&self) -> bool {
        self.active && self.text != self.source_of_search()
    }

    fn recount(&mut self) {
        let text = self.source_of_search();
        let enter = self.enter;
        if enter != Enter::None {
            // Entering a note (the journal stream): its first or last match once it is loaded.
            if !self.controller().is_some_and(|c| c.borrow().loaded()) {
                return;
            }
            self.enter = Enter::None;
            self.jump = false;
        } else if self.applied_query == self.query
            && self.applied_options == self.options
            && text == self.text
            && !self.jump
        {
            return;
        }
        let keep = (self.current >= 0 && (self.current as usize) < self.matches.len())
            .then(|| self.matches[self.current as usize].start);
        self.text = text;
        self.matches = brulion_text::find_matches(&self.text, &self.query, self.options, None);
        self.applied_query = self.query.clone();
        self.applied_options = self.options;
        self.count_risks();
        self.current = -1;
        let jump = std::mem::take(&mut self.jump);
        // After an edit no match is current: which one is on show is not known any more (the
        // caret is left alone), and replacing must not hit one nobody has seen. The next goes
        // from here.
        if enter == Enter::None
            && !jump
            && let Some(keep) = keep
        {
            self.origin = keep;
        }
        self.emit(NoteFindEvent::MatchesChanged);
        if enter != Enter::None {
            if self.matches.is_empty() {
                self.emit(NoteFindEvent::EndReached(enter == Enter::First));
            } else {
                self.show(if enter == Enter::First {
                    0
                } else {
                    self.matches.len() as isize - 1
                });
            }
        } else if jump {
            self.show_forward(first_from(&self.matches, self.origin));
        }
    }

    fn count_risks(&mut self) {
        self.link_matches = 0;
        self.frontmatter_matches = 0;
        if self.matches.is_empty() {
            return;
        }
        let body_start = brulion_markdown::find_frontmatter(&self.text).map_or(0, |f| f.body_start);
        for range in &self.matches {
            if range.start < body_start {
                self.frontmatter_matches += 1;
            } else if brulion_text::is_inside_link(&self.text, range.clone()) {
                self.link_matches += 1;
            }
        }
    }

    fn target_of(&self, range: &Range<usize>) -> FindTarget {
        let source = self.source_mode();
        let mut target = FindTarget {
            source_from: source_position(&self.text, range.start),
            source_to: source_position(&self.text, range.end),
            source,
            location: None,
        };
        if !source && let Some(controller) = self.controller() {
            target.location = Some(controller.borrow().locate_text(range.start, range.len()));
        }
        target
    }

    fn show(&mut self, index: isize) {
        if self.controller().is_none() || index < 0 || index as usize >= self.matches.len() {
            return;
        }
        self.current = index;
        self.emit(NoteFindEvent::MatchesChanged);
        let target = self.target_of(&self.matches[index as usize]);
        self.emit(NoteFindEvent::TargetRequested(target));
    }

    /// Shows match `index` going forward: past the last one the first (wrap), else
    /// [`NoteFindEvent::EndReached`]`(true)`.
    fn show_forward(&mut self, index: usize) {
        if index >= self.matches.len() && !self.wrap {
            self.emit(NoteFindEvent::EndReached(true)); // nothing from here on in this note
        } else {
            // (no match at all: nothing to show)
            self.show(if index < self.matches.len() {
                index as isize
            } else {
                0
            });
        }
    }
}
