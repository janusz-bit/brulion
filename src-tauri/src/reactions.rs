//! When the reactions of the notebook's extensions run (`brulion.on`, docs/EXTENSIONS.md
//! "Hooks").
//!
//! * [`ReactionFeed`] collects what happens — the app wrote notes, the watcher or a sync brought
//!   some, the window shows another view, a day began — and says when the VM is to hear of it: a
//!   burst of changes once it is over, a saved page at once. It keeps paths and never a note's
//!   text, nothing at all while no extension listens, and one entry for "many notes" instead of
//!   thousands.
//! * [`connect`] starts the thread that waits for the feed. Before each round it asks the app whether
//!   anything may run (not while the app is locked, not in Restricted Mode, not for an extension
//!   that is switched off), and hands the round to the VM's thread. Nobody who types waits for
//!   either: the app is asked for the length of a few look-ups, and what an extension wrote is
//!   followed path by path.
//!
//! What changed in the notes and which calls that makes is the VM session's part
//! (`brulion_extensions::reactions`).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use brulion_app_shell::protocol::{ShellEvent, ToastTone};
use brulion_extensions::TimerSpec;
use brulion_extensions::events::Origin;
use brulion_qtjson::{Object as StoreObject, Value as StoreValue};
use brulion_tr::tr;
use brulion_util::paths as vault_paths;
use brulion_vault::config::VAULT_CONFIG_PATH;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::backend::AppBackend;
use crate::extensions_vm::{
    ExtensionsVmRuntime, ReactionRound, VmNotebook, ai_model_info, answer_reaction,
    show_extension_writes,
};
use crate::paths::PersistedAiConfig;
use crate::rpc::SHELL_EVENT;

/// A burst of changes is over once nothing changed for this long …
const BURST_QUIET: Duration = Duration::from_millis(600);
/// … and one that goes on (typing, a long sync) is passed on this often.
const BURST_LONGEST: Duration = Duration::from_secs(5);
/// A view is the one shown once it stayed this long.
const ROUTE_SETTLES: Duration = Duration::from_millis(150);
/// Changes the VM found on the disk and nobody told of are another program's after this long.
const UNTOLD_FOR: Duration = Duration::from_secs(2);
/// The clock is looked at this often for a new day or the end of a timer: a device that slept
/// has another time than the one waited for.
const CLOCK_CHECK: Duration = Duration::from_secs(30);
/// The local date goes back this far with a right clock: from the first time zone to the last one.
const DATE_GOES_BACK: Duration = Duration::from_secs(2 * 24 * 60 * 60);
/// More notes than this are "the notebook changed": the VM finds which.
const MAX_NAMED: usize = 2_000;

/// The view the window shows, as it tells it (docs/EXTENSIONS.md "Hooks", `"route"`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WindowRoute {
    /// The view's name (docs/UI.md "Navigation"): `journals`, `page`, `calendar` …
    pub view: String,
    /// The page on screen, "" for none.
    pub path: String,
    /// The day on screen, "" for none.
    pub date: String,
    /// Of an extension's view: the extension and the view's name.
    pub extension: String,
    pub name: String,
}

/// The moment a decision is made at.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Moment {
    now: Instant,
    /// The wall clock, in milliseconds since the epoch.
    wall_ms: i64,
    /// The local day.
    today: Date,
}

impl Moment {
    fn now() -> Self {
        let now = Timestamp::now();
        Self {
            now: Instant::now(),
            wall_ms: now.as_millisecond(),
            today: TimeZone::system().to_datetime(now).date(),
        }
    }
}

/// What the VM's session has to do with reactions, as it says after every request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct VmReport {
    /// `None`: no session.
    pub notebook: Option<VmNotebook>,
    /// The extensions the app switched on were loaded.
    pub loaded: bool,
    /// The events something reacts to.
    pub events: BTreeSet<String>,
    /// Whose switches decide what runs.
    pub extensions: BTreeSet<String>,
    /// Extensions changed notes that reactions have yet to hear of.
    pub burst: bool,
    /// Notes were found changed on the disk by nobody knows whom.
    pub untold: bool,
    /// Calls wait that can be made now.
    pub turns: bool,
    /// When the next timer of an extension that reacts to its end is over (wall clock).
    pub timer_ms: Option<i64>,
}

impl VmReport {
    fn listens(&self, event: &str) -> bool {
        self.events.contains(event)
    }

    fn follows_notes(&self) -> bool {
        ["change", "task", "journal"]
            .iter()
            .any(|event| self.listens(event))
    }
}

/// What happened since the last round.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct News {
    /// Whose the changed notes are, by path …
    pub named: BTreeMap<String, Origin>,
    /// … and all the others the VM finds, in the whole notebook.
    pub rest: Option<Origin>,
    /// The notes that changed since the last round: the reactions read them as they are now, also
    /// those they hear nothing of (yet) …
    pub pending: Vec<String>,
    /// … or all the notes are read again: many changed, or the notebook's settings did.
    pub read_all: bool,
    /// The changes the VM found and nobody told of are another program's.
    pub untold: bool,
    /// The burst is over: the reactions hear of it.
    pub settled: bool,
    /// Pages the editor saved.
    pub saved: Vec<String>,
    /// The view shown now and the name of the one before.
    pub route: Option<(WindowRoute, String)>,
    /// A new day and the one before.
    pub day: Option<(Date, Date)>,
    /// The notebook was opened, and its extensions are loaded now.
    pub opened: bool,
    /// When the notebook was opened (wall clock).
    pub opened_ms: i64,
    /// Restricted Mode was on in between: nothing of what happened until now is to run.
    pub drop_waiting: bool,
}

/// The feed's state; every decision takes its [`Moment`].
#[derive(Debug, Default)]
struct FeedState {
    notebook: Option<VmNotebook>,
    opened_ms: i64,
    /// `"open"` is still to come.
    opening: bool,
    report: VmReport,
    /// Whether the window lets the notebook's code run (Restricted Mode off); `None`: it has not
    /// said yet, and what happens waits.
    allowed: Option<bool>,
    named: BTreeMap<String, Origin>,
    rest: Option<Origin>,
    /// Notes that changed since the last round, whatever the reactions hear of: they read them …
    to_read: BTreeSet<String>,
    /// … or all.
    read_all: bool,
    /// The first and the last change of the burst.
    burst: Option<(Instant, Instant)>,
    untold_since: Option<Instant>,
    saved: Vec<String>,
    /// The view the reactions know of.
    route: Option<WindowRoute>,
    next_route: Option<(WindowRoute, Instant)>,
    day: Option<Date>,
    drop_waiting: bool,
    /// The app is locked, as it said last.
    locked: bool,
    /// An extension was switched or approved since the round that runs was asked for: it ends, and
    /// the next one asks again what may run.
    halted: bool,
    /// How often extensions were switched or approved.
    switches: u64,
    /// The extensions the user switched on since the VM asked last.
    switched_on: BTreeSet<String>,
    /// What the window was told of the view it shows: 0, that nobody wants it, or a number that
    /// asks for it (another one asks again).
    view_asked: u64,
    views_asked: u64,
}

/// Of two words on whose a change is, the one that counts: the app's own over a sync's, and the
/// watcher's "another program" — which it also says of what the app and a sync wrote — last.
fn stronger(a: Origin, b: Origin) -> Origin {
    let weight = |origin| match origin {
        Origin::App => 3,
        Origin::Extension => 2,
        Origin::Sync => 1,
        Origin::Other => 0,
    };
    if weight(b) > weight(a) { b } else { a }
}

impl FeedState {
    fn records(&self) -> bool {
        self.notebook.is_some() && self.allowed != Some(false)
    }

    fn opened(&mut self, notebook: Option<VmNotebook>, at: Moment) {
        // (The same notebook opened again: its session and what listens there stay.)
        let same = notebook.is_some() && notebook == self.notebook;
        let report = std::mem::take(&mut self.report);
        let switched_on = std::mem::take(&mut self.switched_on);
        *self = Self {
            opening: notebook.is_some() && self.allowed != Some(false),
            notebook,
            opened_ms: at.wall_ms,
            allowed: self.allowed,
            report: if same { report } else { VmReport::default() },
            views_asked: self.views_asked,
            locked: self.locked,
            switches: self.switches,
            read_all: same,
            switched_on: if same { switched_on } else { BTreeSet::new() },
            // (Of the same notebook the VM still knows what happened in Restricted Mode.)
            drop_waiting: self.drop_waiting || self.allowed == Some(false),
            ..Self::default()
        };
        self.ask_for_view();
    }

    /// `begins`: the round that begins tells the VM itself to drop what waits.
    fn may_go_on(&self, notebook: &VmNotebook, begins: bool) -> bool {
        self.allowed == Some(true)
            && (begins || !self.drop_waiting)
            && !self.locked
            && !self.halted
            && self.notebook.as_ref() == Some(notebook)
    }

    fn ask_for_view(&mut self) {
        if !self.report.listens("route") || self.allowed != Some(true) {
            self.view_asked = 0;
        } else if self.view_asked == 0 {
            self.views_asked += 1;
            self.view_asked = self.views_asked;
        }
    }

    fn changed<'a>(&mut self, paths: impl Iterator<Item = &'a str>, origin: Origin, at: Moment) {
        if !self.records() {
            return;
        }
        for path in paths {
            // (As the vault names its files: composed letters, whatever the disk has.)
            let path = vault_paths::normalize(path);
            if path == VAULT_CONFIG_PATH {
                // (Which notes are daily notes, and more, is read again with the notebook.)
                self.read_all = true;
                continue;
            }
            if path.is_empty() || vault_paths::is_ignored(&path) {
                continue;
            }
            if self.to_read.len() < MAX_NAMED {
                self.to_read.insert(path.clone());
            } else {
                self.read_all = true;
            }
            if !self.report.follows_notes() {
                continue;
            }
            if let Some(known) = self.named.get_mut(&path) {
                *known = stronger(*known, origin);
            } else if self.named.len() < MAX_NAMED {
                self.named.insert(path, origin);
            } else {
                self.add_rest(origin);
            }
            self.mark(at);
        }
    }

    fn changed_somewhere(&mut self, origin: Origin, at: Moment) {
        if !self.records() {
            return;
        }
        self.read_all = true;
        if self.report.follows_notes() {
            self.add_rest(origin);
            self.mark(at);
        }
    }

    fn add_rest(&mut self, origin: Origin) {
        self.rest = Some(self.rest.map_or(origin, |known| stronger(known, origin)));
    }

    fn mark(&mut self, at: Moment) {
        let first = self.burst.map_or(at.now, |(first, _)| first);
        self.burst = Some((first, at.now));
    }

    fn saved<'a>(&mut self, paths: impl Iterator<Item = &'a str>) {
        if !self.records() || !self.report.listens("save") {
            return;
        }
        for path in paths {
            let path = vault_paths::normalize(path);
            if vault_paths::is_markdown(&path)
                && !vault_paths::is_ignored(&path)
                && !self.saved.contains(&path)
            {
                self.saved.push(path);
            }
        }
    }

    fn shows(&mut self, route: WindowRoute, at: Moment) {
        if !self.records() || !self.report.listens("route") || route.view.is_empty() {
            return;
        }
        match &self.route {
            // The view that was there when the listening began.
            None => self.route = Some(route),
            Some(known) if *known == route => self.next_route = None,
            Some(_) if self.next_route.as_ref().is_some_and(|(r, _)| *r == route) => {}
            Some(_) => self.next_route = Some((route, at.now)),
        }
    }

    fn restricted(&mut self, on: bool, at: Moment) {
        self.allowed = Some(!on);
        // (A day that began in between is no news.)
        self.day = self.report.listens("day").then_some(at.today);
        if on {
            self.opening = false;
            self.drop_waiting = true;
            self.named.clear();
            self.rest = None;
            self.to_read.clear();
            self.read_all = false;
            self.burst = None;
            self.untold_since = None;
            self.saved.clear();
            self.route = None;
            self.next_route = None;
        }
        self.ask_for_view();
    }

    /// The user approved or switched an extension: in a notebook where none ran before, what
    /// loads now was not there when it was opened.
    fn extensions_changed(&mut self) {
        self.halted = true;
        self.switches += 1;
        if !self.report.loaded {
            self.opening = false;
        }
    }

    fn reported(&mut self, report: VmReport, at: Moment) {
        // (A request that ended after another notebook was opened tells of the last one.)
        if report.notebook.is_some() && report.notebook != self.notebook {
            return;
        }
        self.report = report;
        if self.report.loaded && !self.report.listens("open") {
            self.opening = false;
        }
        if !self.report.listens("route") {
            self.route = None;
            self.next_route = None;
        }
        if !self.report.listens("day") {
            self.day = None;
        } else if self.day.is_none() {
            self.day = Some(at.today);
        }
        if !self.report.follows_notes() {
            self.named.clear();
            self.rest = None;
            self.burst = None;
        }
        self.ask_for_view();
        if self.report.burst && self.burst.is_none() {
            self.mark(at);
        }
        if !self.report.untold {
            self.untold_since = None;
        } else if self.untold_since.is_none() {
            self.untold_since = Some(at.now);
        }
    }

    /// How long until the next round; `None`: until something happens.
    fn due_in(&self, at: Moment) -> Option<Duration> {
        // (Locked: the unlock is told, and wakes whoever waits.)
        if self.notebook.is_none()
            || self.allowed != Some(true)
            || self.locked
            || self.report.events.is_empty()
        {
            return None;
        }
        let until = |then: Instant| then.saturating_duration_since(at.now);
        let mut due: Option<Duration> = None;
        let mut by = |wait: Duration| due = Some(due.map_or(wait, |known| known.min(wait)));
        if self.drop_waiting
            || !self.saved.is_empty()
            || self.report.turns
            || (self.opening && self.report.loaded)
            || self.day_is_over(at.today)
        {
            by(Duration::ZERO);
        }
        if let Some((first, last)) = self.burst {
            by(until((last + BURST_QUIET).min(first + BURST_LONGEST)));
        }
        if let Some(since) = self.untold_since {
            // (While a burst goes on somebody may tell yet: `take` waits for its end.)
            let burst = self
                .burst
                .map(|(first, last)| (last + BURST_QUIET).min(first + BURST_LONGEST));
            by(until(burst.map_or(since + UNTOLD_FOR, |end| {
                end.max(since + UNTOLD_FOR)
            })));
        }
        if let Some((_, since)) = &self.next_route {
            by(until(*since + ROUTE_SETTLES));
        }
        if let Some(end) = self.report.timer_ms {
            let left = u64::try_from(end.saturating_sub(at.wall_ms)).unwrap_or(0);
            by(Duration::from_millis(left).min(CLOCK_CHECK));
        }
        if self.day.is_some() {
            by(CLOCK_CHECK);
        }
        due
    }

    /// Whether `today` is another day than the one the reactions know. One day back, and forward
    /// again, is a journey over the date line or a clock put right by a little: no new day. Further
    /// back the clock was wrong before.
    fn day_is_over(&self, today: Date) -> bool {
        self.day.is_some_and(|day| {
            let back = Duration::try_from(day.duration_since(today)).unwrap_or_default();
            today > day || back > DATE_GOES_BACK
        })
    }

    /// What the round made at `at` tells the VM.
    fn take(&mut self, at: Moment) -> News {
        let over = self
            .burst
            .is_some_and(|(first, last)| (last + BURST_QUIET).min(first + BURST_LONGEST) <= at.now);
        // (Of a burst that goes on somebody may tell yet.)
        let untold = (over || self.burst.is_none())
            && self
                .untold_since
                .is_some_and(|since| since + UNTOLD_FOR <= at.now);
        let mut news = News {
            settled: over || untold,
            untold,
            saved: std::mem::take(&mut self.saved),
            opened: self.opening && self.report.loaded,
            opened_ms: self.opened_ms,
            drop_waiting: self.drop_waiting,
            pending: std::mem::take(&mut self.to_read).into_iter().collect(),
            read_all: std::mem::take(&mut self.read_all),
            ..News::default()
        };
        if self.allowed == Some(true) {
            self.drop_waiting = false;
        }
        if news.opened {
            self.opening = false;
        }
        if news.settled {
            news.named = std::mem::take(&mut self.named);
            news.rest = self.rest.take();
            if news.rest.is_some() {
                // The watcher also reports what the app or a sync wrote all over the notebook,
                // and cannot tell it from another program's work.
                news.named.retain(|_, origin| *origin != Origin::Other);
            }
            self.burst = None;
        }
        if untold {
            self.untold_since = None;
        }
        if self
            .next_route
            .as_ref()
            .is_some_and(|(_, since)| *since + ROUTE_SETTLES <= at.now)
            && let Some((route, _)) = self.next_route.take()
        {
            let before = self.route.replace(route.clone()).unwrap_or_default();
            news.route = Some((route, before.view));
        }
        if let Some(day) = self.day
            && self.day_is_over(at.today)
        {
            news.day = (at.today > day).then_some((at.today, day));
            self.day = Some(at.today);
        }
        news
    }
}

/// The key of the device state that keeps the timers over a restart.
pub(crate) const TIMERS_KEY: &str = "extensions/timers";
/// A timer that ended while the app was closed is still told of for this long.
const LATE_TIMER_MS: i64 = 24 * 60 * 60 * 1000;
/// The longest a timer runs (`brulion.startTimer`), in seconds.
const LONGEST_TIMER: i64 = 24 * 60 * 60;

/// A timer an extension started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RunningTimer {
    pub spec: TimerSpec,
    /// When it is over (wall clock).
    pub end_ms: i64,
}

/// The timers whose end an extension reacts to (`"timer"`), one for each extension; kept in the
/// device state, so one that ends while the app is closed is told of at the next start.
#[derive(Debug, Default)]
pub(crate) struct ReactionTimers {
    running: BTreeMap<String, RunningTimer>,
}

impl ReactionTimers {
    /// The timers as [`Self::to_store`] kept them. What is damaged, too far away to be true or
    /// was over more than a day ago is left out.
    pub fn from_store(kept: &StoreValue, now_ms: i64) -> Self {
        let mut running = BTreeMap::new();
        for (extension, kept) in kept.as_object().into_iter().flat_map(StoreObject::iter) {
            let Some(kept) = kept.as_object() else {
                continue;
            };
            let timer = RunningTimer {
                spec: TimerSpec {
                    seconds: kept.value("seconds").to_integer().clamp(1, LONGEST_TIMER),
                    label: kept.value("label").to_qstring(),
                    message: kept.value("message").to_qstring(),
                },
                end_ms: kept.value("end").to_integer(),
            };
            if timer.end_ms > now_ms - LATE_TIMER_MS
                && timer.end_ms <= now_ms + LONGEST_TIMER * 1000 + 60_000
            {
                running.insert(extension.as_str().to_string(), timer);
            }
        }
        Self { running }
    }

    /// `None`: nothing to keep.
    pub fn to_store(&self) -> Option<StoreValue> {
        let mut kept = StoreObject::new();
        for (extension, timer) in &self.running {
            let mut item = StoreObject::new();
            item.insert("label", timer.spec.label.as_str());
            item.insert("message", timer.spec.message.as_str());
            item.insert("seconds", timer.spec.seconds);
            item.insert("end", timer.end_ms);
            kept.insert(extension.as_str(), StoreValue::Object(item));
        }
        (!kept.is_empty()).then_some(StoreValue::Object(kept))
    }

    /// `extension` started a timer: a new one replaces the one it has.
    pub fn start(&mut self, extension: &str, spec: TimerSpec, now_ms: i64) {
        let end_ms = now_ms + spec.seconds.clamp(1, LONGEST_TIMER) * 1000;
        self.running
            .insert(extension.to_owned(), RunningTimer { spec, end_ms });
    }

    pub fn stop(&mut self, extension: &str) -> bool {
        self.running.remove(extension).is_some()
    }

    /// When the next timer of an extension that `reacts` is over.
    pub fn next_end(&self, reacts: impl Fn(&str) -> bool) -> Option<i64> {
        self.running
            .iter()
            .filter(|(extension, _)| reacts(extension))
            .map(|(_, timer)| timer.end_ms)
            .min()
    }

    /// Takes out the timers that are over, of the extensions that `react`, the first ended first.
    pub fn take_ended(
        &mut self,
        now_ms: i64,
        reacts: impl Fn(&str) -> bool,
    ) -> Vec<(String, RunningTimer)> {
        let ended: Vec<String> = self
            .running
            .iter()
            .filter(|(extension, timer)| timer.end_ms <= now_ms && reacts(extension))
            .map(|(extension, _)| extension.clone())
            .collect();
        let mut out: Vec<(String, RunningTimer)> = ended
            .into_iter()
            .filter_map(|extension| self.running.remove_entry(&extension))
            .collect();
        out.sort_by_key(|(_, timer)| timer.end_ms);
        out
    }
}

/// The Tauri event that tells the main window whether the view it shows is wanted: a number, 0
/// for no (`FeedState::view_asked`).
pub const VIEW_WANTED_EVENT: &str = "brulion://view-wanted";

/// What the feed needs of the app.
struct Links {
    /// Starts the thread that waits for the feed.
    start: Box<dyn Fn() + Send + Sync>,
    ask_for_view: Box<dyn Fn(u64) + Send + Sync>,
}

/// What happens in the open notebook, for the extensions that react to it: see the module's
/// documentation. Cheap to call from anywhere, also under the app's lock: nothing here waits.
#[derive(Default)]
pub struct ReactionFeed {
    state: Mutex<FeedState>,
    wake: Condvar,
    /// Whether anything listens: what the app's requests look at before anything else.
    listening: AtomicBool,
    links: OnceLock<Links>,
    /// What the window was told last.
    told_view: Mutex<u64>,
}

impl fmt::Debug for ReactionFeed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReactionFeed")
            .field("listening", &self.listening)
            .finish_non_exhaustive()
    }
}

impl ReactionFeed {
    fn state(&self) -> MutexGuard<'_, FeedState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn with(&self, change: impl FnOnce(&mut FeedState)) {
        let asked = {
            let mut state = self.state();
            let before = state.view_asked;
            change(&mut state);
            let listening = state.report.notebook.is_some() && !state.report.events.is_empty();
            self.listening.store(listening, Ordering::Release);
            state.view_asked != before
        };
        self.wake.notify_all();
        if asked && let Some(links) = self.links.get() {
            // (Two threads may come here at once: whoever tells last tells what holds.)
            let mut told = self.told_view.lock().unwrap_or_else(|e| e.into_inner());
            let now = self.state().view_asked;
            if *told != now {
                *told = now;
                (links.ask_for_view)(now);
            }
        }
    }

    /// `notebook` was opened (`None`: closed).
    pub fn notebook_opened(&self, notebook: Option<VmNotebook>) {
        self.with(|state| state.opened(notebook, Moment::now()));
    }

    /// The files at `paths` changed (relative to the notebook's folder), by `origin`.
    pub fn changed<'a>(&self, paths: impl Iterator<Item = &'a str>, origin: Origin) {
        if self.listening.load(Ordering::Acquire) {
            self.with(|state| state.changed(paths, origin, Moment::now()));
        }
    }

    /// The notebook changed, nobody says where.
    pub fn changed_somewhere(&self, origin: Origin) {
        if self.listening.load(Ordering::Acquire) {
            self.with(|state| state.changed_somewhere(origin, Moment::now()));
        }
    }

    /// The editor saved the pages at `paths`.
    pub fn saved<'a>(&self, paths: impl Iterator<Item = &'a str>) {
        if self.listening.load(Ordering::Acquire) {
            self.with(|state| state.saved(paths));
        }
    }

    /// The user approved an extension or turned its switch.
    pub fn extensions_changed(&self) {
        self.with(FeedState::extensions_changed);
    }

    /// The user switched the extension on: reactions of it that were stopped may run again.
    pub fn switched_on(&self, extension: &str) {
        self.state().switched_on.insert(extension.to_owned());
    }

    pub(crate) fn take_switched_on(&self) -> BTreeSet<String> {
        std::mem::take(&mut self.state().switched_on)
    }

    /// What the window says: whether Restricted Mode is on, and the view it shows. Answers
    /// whether the view is wanted ([`VIEW_WANTED_EVENT`]).
    pub fn window(&self, restricted: bool, route: Option<WindowRoute>) -> u64 {
        self.with(|state| {
            if state.allowed != Some(!restricted) {
                state.restricted(restricted, Moment::now());
            }
            if let Some(route) = route {
                state.shows(route, Moment::now());
            }
        });
        self.state().view_asked
    }

    /// The app was locked or unlocked.
    pub fn locked(&self, locked: bool) {
        if self.state().locked != locked {
            self.with(|state| {
                state.locked = locked;
            });
        }
    }

    /// What the VM's session says after a request.
    pub(crate) fn reported(&self, report: VmReport) {
        self.with(|state| state.reported(report, Moment::now()));
        if self.is_listening()
            && let Some(links) = self.links.get()
        {
            (links.start)();
        }
    }

    /// Whether the window lets reactions run: it said that Restricted Mode is off, and no round
    /// has yet to drop what waits because it was on in between.
    pub fn may_run(&self) -> bool {
        let state = self.state();
        state.allowed == Some(true) && !state.drop_waiting
    }

    /// Whether the round that runs in `notebook` may call one more reaction: what the app said
    /// when it began still holds.
    pub(crate) fn may_go_on(&self, notebook: &VmNotebook) -> bool {
        self.state().may_go_on(notebook, false)
    }

    /// Whether anything listens.
    pub fn is_listening(&self) -> bool {
        self.listening.load(Ordering::Acquire)
    }

    /// Waits until a round is due; the notebook and the extensions whose switches it needs.
    fn wait(&self) -> (VmNotebook, BTreeSet<String>) {
        let mut state = self.state();
        loop {
            state = match state.due_in(Moment::now()) {
                Some(Duration::ZERO) => {
                    if let Some(notebook) = state.notebook.clone() {
                        return (notebook, state.report.extensions.clone());
                    }
                    state
                }
                Some(wait) => {
                    self.wake
                        .wait_timeout(state, wait)
                        .unwrap_or_else(|e| e.into_inner())
                        .0
                }
                None => self.wake.wait(state).unwrap_or_else(|e| e.into_inner()),
            };
        }
    }

    /// The news of a round in `notebook`, taken by the VM's thread as it begins; `None`: no
    /// reaction may run there (any more), and what happened stays here.
    pub(crate) fn take_for(&self, notebook: &VmNotebook) -> Option<News> {
        let mut state = self.state();
        state
            .may_go_on(notebook, true)
            .then(|| state.take(Moment::now()))
    }

    /// The notes the app was told to have written since the news were taken: a scan of the whole
    /// notebook may have come upon them, and they are not whose it was made for.
    pub(crate) fn written_by_app(&self) -> Vec<String> {
        let state = self.state();
        let named = state.named.iter();
        named
            .filter(|(_, origin)| **origin == Origin::App)
            .map(|(path, _)| path.clone())
            .collect()
    }

    /// How often extensions were switched or approved: a call that waited is asked about again
    /// ([`Self::may_use_answer`]).
    pub(crate) fn switches(&self) -> u64 {
        self.state().switches
    }

    /// Whether a reaction in `notebook` may go on with an answer of the model that was brought
    /// after `switches` were looked at.
    pub(crate) fn may_use_answer(&self, notebook: &VmNotebook, switches: u64) -> bool {
        let state = self.state();
        state.switches == switches
            && state.allowed == Some(true)
            && !state.drop_waiting
            && !state.locked
            && state.notebook.as_ref() == Some(notebook)
    }

    /// The news of a round that begins now, as [`round`] takes them.
    #[cfg(test)]
    pub(crate) fn next_news(&self) -> News {
        let mut state = self.state();
        state.halted = false;
        state.take(Moment::now())
    }

    /// What was told until now, as though the burst were over.
    #[cfg(test)]
    fn told(&self) -> News {
        let mut at = Moment::now();
        at.now += BURST_LONGEST;
        self.state().take(at)
    }
}

/// What the app says to a round.
enum Gate {
    /// It may run, with these switches and this model to ask.
    Open(Vec<(String, bool)>, Box<PersistedAiConfig>),
    /// The app is locked: later.
    Locked,
    /// Another notebook is open, or none.
    Elsewhere(Option<VmNotebook>),
}

fn gate<R: Runtime>(app: &AppHandle<R>, notebook: &VmNotebook, ids: &BTreeSet<String>) -> Gate {
    let state = app.state::<Mutex<AppBackend>>();
    let backend = state.lock().unwrap_or_else(|e| e.into_inner());
    backend.tell_lock();
    if backend.is_locked() {
        return Gate::Locked;
    }
    let open = VmNotebook::of_backend(&backend);
    if open.as_ref() != Some(notebook) {
        return Gate::Elsewhere(open);
    }
    Gate::Open(
        ids.iter()
            .map(|id| (id.clone(), backend.is_extension_enabled(id)))
            .collect(),
        Box::new(backend.ai_config()),
    )
}

/// Connects `feed` with the app: once an extension listens, a thread waits for what happens and
/// has the VM run the reactions to it. Without one there is no thread.
pub fn connect<R: Runtime>(app: &AppHandle<R>, feed: &Arc<ReactionFeed>) {
    let started = AtomicBool::new(false);
    let windows = app.clone();
    let ask_for_view = Box::new(move |asked: u64| {
        if let Err(e) = windows.emit(VIEW_WANTED_EVENT, asked) {
            log::warn!("cannot emit {VIEW_WANTED_EVENT}: {e}");
        }
    });
    let (app, waiting) = (app.clone(), Arc::downgrade(feed));
    let start = Box::new(move || {
        let Some(feed) = waiting.upgrade() else {
            return;
        };
        if started.swap(true, Ordering::AcqRel) {
            return;
        }
        let app = app.clone();
        let spawned = std::thread::Builder::new()
            .name("brulion-reactions".to_owned())
            .spawn(move || {
                loop {
                    let (notebook, ids) = feed.wait();
                    round(&app, &feed, notebook, &ids);
                }
            });
        if let Err(e) = spawned {
            started.store(false, Ordering::Release);
            log::error!("the extensions' reactions cannot run: no thread: {e}");
        }
    });
    let links = Links {
        start,
        ask_for_view,
    };
    if feed.links.set(links).is_err() {
        log::warn!("the extensions' reactions were connected twice");
    }
}

fn round<R: Runtime>(
    app: &AppHandle<R>,
    feed: &ReactionFeed,
    notebook: VmNotebook,
    ids: &BTreeSet<String>,
) {
    // (From here on: what is switched while the round is on its way ends it.)
    feed.state().halted = false;
    let (switches, ai_config) = match gate(app, &notebook, ids) {
        Gate::Open(switches, ai_config) => (switches, ai_config),
        // (The feed was told, and begins no round before the unlock.)
        Gate::Locked => return,
        Gate::Elsewhere(open) => return feed.notebook_opened(open),
    };
    let vm = app.state::<ExtensionsVmRuntime>();
    vm.set_ai_model(ai_model_info(app, &ai_config));
    match vm.react_blocking(&notebook, switches) {
        Ok(done) => deliver(app, &notebook, done),
        Err(e) => {
            log::error!("the extensions' reactions did not run: {e}");
            feed.reported(VmReport::default());
        }
    }
}

/// Shows what a round of reactions did, and has the model asked for those that wait for it.
fn deliver<R: Runtime>(app: &AppHandle<R>, notebook: &VmNotebook, done: ReactionRound) {
    show_extension_writes(app, &notebook.root, &done.mutated_paths);
    show_notices(app, done.notices);
    for waiting in done.waiting {
        let (app, notebook) = (app.clone(), notebook.clone());
        tauri::async_runtime::spawn(async move {
            let notices = answer_reaction(&app, &notebook, waiting).await;
            show_notices(&app, notices);
        });
    }
}

/// Shows what reactions tell the user (`brulion.notify`, `brulion.app.toast`).
fn show_notices<R: Runtime>(app: &AppHandle<R>, notices: Vec<String>) {
    static NUMBER: AtomicU64 = AtomicU64::new(1);
    for notice in notices {
        let shown = ShellEvent::Toast {
            id: format!("reaction-{}", NUMBER.fetch_add(1, Ordering::Relaxed)),
            message: notice,
            tone: Some(ToastTone::Neutral),
            action_label: None,
            action_command_id: None,
        };
        if let Err(e) = app.emit(SHELL_EVENT, shown) {
            log::warn!("cannot show an extension's message: {e}");
        }
    }
}

// ---- what the console says (`brulion-tr`'s catalog has the translations) -------------------------

/// Extensions answering each other were stopped.
pub(crate) fn chain_stopped(rounds: i64, changes: usize) -> String {
    tr!(
        "brulion::reactions",
        "Extensions answering each other's changes stopped after %1 rounds. Changes not passed on: %2.",
        rounds,
        changes
    )
}

/// An extension here and another device, or another program, went on writing a note in turns.
pub(crate) fn written_in_turns(most: u32, changes: usize) -> String {
    tr!(
        "brulion::reactions",
        "An extension here and another device or program changed the same note in turns more than %1 times. Changes not passed on: %2.",
        most,
        changes
    )
}

/// Why the reactions of an extension were stopped on this device, until the user switches it on
/// again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stopped {
    /// They wrote all they may in an hour.
    Writes,
    /// They asked the model as often as they may in an hour.
    Asks,
    /// They made pages in answer to another device or program again and again.
    Answers,
}

impl Stopped {
    /// As the notebook's device state keeps it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Writes => "writes",
            Self::Asks => "model",
            Self::Answers => "answers",
        }
    }
}

/// The reactions of the extension `title` were stopped.
pub(crate) fn stopped(title: &str, why: Stopped) -> String {
    match why {
        Stopped::Writes => tr!(
            "brulion::reactions",
            "%1: its reactions wrote more than they may in an hour. They are off on this device until you switch the extension off and on.",
            title
        ),
        Stopped::Asks => tr!(
            "brulion::reactions",
            "%1: its reactions asked the AI model more often than they may in an hour. They are off on this device until you switch the extension off and on.",
            title
        ),
        Stopped::Answers => tr!(
            "brulion::reactions",
            "%1: its reactions kept making pages in answer to changes from another device or program. They are off on this device until you switch the extension off and on.",
            title
        ),
    }
}

/// A burst was longer than what a reaction hears of.
pub(crate) fn too_many_at_once(most: usize, left_out: usize) -> String {
    tr!(
        "brulion::reactions",
        "Too much happened at once: a reaction hears of at most %1 events. Not passed on: %2.",
        most,
        left_out
    )
}

/// The reaction of the extension `title` to `event` failed three times in a row.
pub(crate) fn taken_off(title: &str, event: &str) -> String {
    tr!(
        "brulion::reactions",
        "%1: the reaction to “%2” failed three times in a row. It is off until the extension loads again.",
        title,
        event
    )
}

/// The main window says whether Restricted Mode is on (at its start, and when it is switched) and,
/// while that is wanted, the view it shows. Answers whether it is ([`VIEW_WANTED_EVENT`]).
#[tauri::command]
pub fn ext_vm_report_window(
    window: tauri::WebviewWindow,
    vm: tauri::State<'_, ExtensionsVmRuntime>,
    restricted: bool,
    route: Option<WindowRoute>,
) -> Result<u64, String> {
    // (A note's own window has a switch of its own in memory, and shows no view.)
    if window.label() != crate::tray::MAIN_WINDOW {
        return Err("only the main window says what reactions may run".to_owned());
    }
    Ok(vm.feed().window(restricted, route))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use brulion_tr::CatalogLanguage;
    use jiff::civil::date;
    use serde_json::json;

    use super::*;
    use crate::watch::{FsEventDto, FsEventType};

    const START_MS: i64 = 1_790_000_000_000;

    /// A feed at a clock of its own.
    struct Feed {
        state: FeedState,
        at: Moment,
    }

    fn notebook(name: &str) -> VmNotebook {
        VmNotebook {
            root: format!("/notatniki/{name}"),
            device_state: format!("/stan/{name}"),
        }
    }

    fn listening(events: &[&str]) -> VmReport {
        VmReport {
            notebook: Some(notebook("Żółw")),
            loaded: true,
            events: events.iter().map(|&event| event.to_owned()).collect(),
            ..VmReport::default()
        }
    }

    impl Feed {
        /// A notebook opened in an app whose window lets extensions run.
        fn open() -> Self {
            let at = Moment {
                now: Instant::now(),
                wall_ms: START_MS,
                today: date(2026, 12, 23),
            };
            let mut state = FeedState::default();
            state.opened(Some(notebook("Żółw")), at);
            state.restricted(false, at);
            Self { state, at }
        }

        /// … in which something reacts to `events`, and `"open"` was told of.
        fn listens(events: &[&str]) -> Self {
            let mut feed = Self::open();
            feed.report(listening(events));
            feed.state.opening = false;
            feed
        }

        fn report(&mut self, report: VmReport) {
            self.state.reported(report, self.at);
        }

        fn wait(&mut self, ms: u64) {
            self.at.now += Duration::from_millis(ms);
            self.at.wall_ms += i64::try_from(ms).unwrap();
        }

        fn changed(&mut self, paths: &[&str], origin: Origin) {
            self.state.changed(paths.iter().copied(), origin, self.at);
        }

        fn shows(&mut self, view: &str) {
            let route = WindowRoute {
                view: view.to_owned(),
                ..WindowRoute::default()
            };
            self.state.shows(route, self.at);
        }

        fn due(&self) -> Option<u64> {
            self.state
                .due_in(self.at)
                .map(|wait| u64::try_from(wait.as_millis()).unwrap())
        }

        /// The news of the round that is due now.
        fn round(&mut self) -> News {
            assert_eq!(self.due(), Some(0), "a round is due");
            self.state.take(self.at)
        }
    }

    fn named(news: &News) -> Vec<(&str, Origin)> {
        news.named.iter().map(|(p, o)| (p.as_str(), *o)).collect()
    }

    #[test]
    fn a_burst_of_changes_is_told_once_it_is_over() {
        let mut feed = Feed::listens(&["change"]);
        assert_eq!(feed.due(), None);
        for _ in 0..4 {
            feed.changed(&["Żółw.md"], Origin::App);
            assert_eq!(feed.due(), Some(600));
            feed.wait(500);
        }
        assert_eq!(feed.due(), Some(100), "it goes on");
        feed.wait(100);
        let news = feed.round();
        assert!(news.settled);
        assert_eq!(named(&news), [("Żółw.md", Origin::App)]);
        assert_eq!(feed.due(), None, "nothing is left");
    }

    #[test]
    fn a_burst_that_never_ends_is_told_every_five_seconds() {
        let mut feed = Feed::listens(&["change"]);
        for _ in 0..10 {
            feed.changed(&["Żółw.md"], Origin::App);
            feed.wait(500);
        }
        assert!(feed.round().settled);
        feed.changed(&["Żółw.md"], Origin::App);
        assert_eq!(feed.due(), Some(600), "the next one begins anew");
    }

    #[test]
    fn a_sync_of_thousands_of_files_is_one_round_that_keeps_no_list_of_them() {
        let mut feed = Feed::listens(&["change", "task", "journal"]);
        for n in 0..5_000 {
            let path = format!("Zsynchronizowane/{n}.md");
            feed.changed(&[path.as_str()], Origin::Sync);
        }
        assert_eq!(feed.state.named.len(), MAX_NAMED);
        feed.wait(600);
        let news = feed.round();
        assert_eq!(news.rest, Some(Origin::Sync));
        assert_eq!(feed.due(), None, "one round");
    }

    #[test]
    fn the_app_counts_over_a_sync_and_the_watcher_last() {
        let mut feed = Feed::listens(&["change"]);
        feed.changed(&["a.md", "b.md"], Origin::Other);
        feed.changed(&["a.md", "b.md"], Origin::Sync);
        feed.changed(&["a.md"], Origin::App);
        feed.changed(&["a.md", "b.md"], Origin::Other);
        feed.wait(600);
        assert_eq!(
            named(&feed.round()),
            [("a.md", Origin::App), ("b.md", Origin::Sync)]
        );
        // A sync that names no files: what the watcher saw of it is the sync's too.
        feed.changed(&["a.md"], Origin::App);
        feed.changed(&["a.md", "b.md"], Origin::Other);
        feed.state.changed_somewhere(Origin::Sync, feed.at);
        feed.wait(600);
        let news = feed.round();
        assert_eq!(named(&news), [("a.md", Origin::App)]);
        assert_eq!(news.rest, Some(Origin::Sync));
    }

    #[test]
    fn the_apps_own_files_are_no_change_and_the_notebooks_settings_may_be_any() {
        let mut feed = Feed::listens(&["change"]);
        feed.changed(
            &[".brulion/state/store.json", ".trash/Żółw.md", ""],
            Origin::App,
        );
        assert_eq!(feed.due(), None);
        feed.changed(&[VAULT_CONFIG_PATH], Origin::App);
        assert_eq!(feed.due(), None, "no note changed");
        feed.changed(&["Żółw.md"], Origin::Other);
        feed.wait(600);
        let news = feed.round();
        assert_eq!(named(&news), [("Żółw.md", Origin::Other)]);
        assert!(news.read_all);
        assert_eq!(
            news.rest, None,
            "whose the notes are that changed meanwhile it does not say"
        );
    }

    #[test]
    fn a_saved_page_is_told_at_once_and_only_to_who_listens() {
        let mut feed = Feed::listens(&["save"]);
        feed.changed(&["Żółw.md"], Origin::App);
        feed.state
            .saved(["Żółw.md", "Żółw.md", "Skrytka.mdenc", "assets/a.png"].into_iter());
        let news = feed.round();
        assert_eq!(news.saved, ["Żółw.md"]);
        assert!(!news.settled && news.named.is_empty());

        let mut feed = Feed::listens(&["change"]);
        feed.state.saved(["Żółw.md"].into_iter());
        assert_eq!(feed.due(), None);
    }

    #[test]
    fn without_a_listener_nothing_is_kept_and_nothing_is_due() {
        let mut feed = Feed::listens(&[]);
        feed.changed(&["Żółw.md"], Origin::App);
        feed.state.changed_somewhere(Origin::Sync, feed.at);
        feed.state.saved(["Żółw.md"].into_iter());
        feed.shows("calendar");
        feed.at.today = date(2026, 12, 24);
        assert!(feed.state.named.is_empty() && feed.state.saved.is_empty());
        assert_eq!(feed.state.view_asked, 0);
        assert_eq!(feed.due(), None);
    }

    #[test]
    fn restricted_mode_runs_nothing_and_what_happened_in_it_is_no_news() {
        let all = &["change", "save", "day", "route", "open"];
        let mut feed = Feed::listens(all);
        feed.changed(&["Przed.md"], Origin::App);
        feed.state.saved(["Przed.md"].into_iter());
        feed.shows("journals");
        feed.shows("calendar");
        feed.state.restricted(true, feed.at);
        assert_eq!(feed.state.view_asked, 0, "the window need not say");
        feed.changed(&["W trakcie.md"], Origin::App);
        feed.state.saved(["W trakcie.md"].into_iter());
        feed.shows("tasks");
        feed.at.today = date(2026, 12, 24);
        feed.report(VmReport {
            turns: true,
            untold: true,
            burst: true,
            ..listening(all)
        });
        feed.wait(60_000);
        assert_eq!(feed.due(), None);
        // (A round that was on its way when it was switched on.)
        assert!(feed.state.take(feed.at).drop_waiting);

        feed.state.restricted(false, feed.at);
        let news = feed.round();
        assert!(news.drop_waiting, "the VM forgets what it knows of it");
        assert!(!feed.state.take(feed.at).drop_waiting, "once");
        assert!(news.named.is_empty() && news.saved.is_empty());
        assert_eq!((news.day, news.route), (None, None));
        assert!(!news.opened);
        assert_ne!(feed.state.view_asked, 0);
    }

    #[test]
    fn nothing_runs_before_the_window_said_that_it_may() {
        let mut feed = Feed::open();
        feed.state.allowed = None;
        feed.report(listening(&["open", "change"]));
        feed.changed(&["Żółw.md"], Origin::App);
        feed.wait(1_000);
        assert_eq!(feed.due(), None);
        feed.state.restricted(false, feed.at);
        let news = feed.round();
        assert!(news.opened);
        assert_eq!(named(&news), [("Żółw.md", Origin::App)]);
    }

    #[test]
    fn a_notebook_is_opened_once_and_not_for_an_extension_approved_later() {
        let mut feed = Feed::open();
        feed.report(VmReport {
            loaded: false,
            ..listening(&["open"])
        });
        assert_eq!(feed.due(), None, "not every extension is loaded");
        feed.report(listening(&["open"]));
        let news = feed.round();
        assert!(news.opened);
        assert_eq!(news.opened_ms, START_MS);
        assert_eq!(feed.due(), None);

        // Loaded with none that listens: one approved later was not there.
        let mut feed = Feed::open();
        feed.report(listening(&[]));
        feed.report(listening(&["open"]));
        assert_eq!(feed.due(), None);

        // The first extension of the notebook, approved while it is open.
        let mut feed = Feed::open();
        feed.state.extensions_changed();
        feed.report(listening(&["open"]));
        assert_eq!(feed.due(), None);

        // Restricted Mode was on as it was opened.
        let mut feed = Feed::open();
        feed.state.restricted(true, feed.at);
        feed.state.restricted(false, feed.at);
        feed.report(listening(&["open"]));
        assert!(!feed.round().opened);
    }

    #[test]
    fn another_notebook_forgets_the_last_one() {
        let mut feed = Feed::listens(&["change", "route"]);
        feed.changed(&["Żółw.md"], Origin::App);
        let asked = feed.state.view_asked;
        feed.state.opened(Some(notebook("Łąka")), feed.at);
        assert!(feed.state.named.is_empty());
        assert_eq!(feed.state.view_asked, 0);
        // The last request of the notebook before ends late.
        feed.report(listening(&["change"]));
        feed.changed(&["Żaba.md"], Origin::App);
        assert_eq!(feed.due(), None);
        feed.report(VmReport {
            notebook: Some(notebook("Łąka")),
            ..listening(&["change", "route"])
        });
        assert!(
            feed.state.view_asked > asked,
            "the window says its view again"
        );
    }

    #[test]
    fn a_view_is_told_once_it_settled_with_the_one_before() {
        let mut feed = Feed::listens(&["route"]);
        feed.shows("journals");
        assert_eq!(feed.due(), None, "it was there before");
        feed.shows("calendar");
        feed.wait(100);
        feed.shows("page");
        assert_eq!(feed.due(), Some(150), "another one: the wait begins anew");
        feed.wait(150);
        let (route, previous) = feed.round().route.expect("a view");
        assert_eq!(
            (route.view.as_str(), previous.as_str()),
            ("page", "journals")
        );

        // There and back again is no change.
        feed.shows("tasks");
        feed.shows("page");
        assert_eq!(feed.due(), None);
    }

    #[test]
    fn a_new_day_is_told_with_the_one_before() {
        let mut feed = Feed::listens(&["day"]);
        assert_eq!(feed.due(), Some(30_000), "the clock is looked at");
        // The device slept over two midnights.
        feed.at.today = date(2026, 12, 25);
        let news = feed.round();
        assert_eq!(news.day, Some((date(2026, 12, 25), date(2026, 12, 23))));
        assert_eq!(feed.due(), Some(30_000));
    }

    #[test]
    fn a_timer_is_waited_for_and_one_that_ended_is_due() {
        let mut feed = Feed::listens(&["timer"]);
        feed.report(VmReport {
            timer_ms: Some(START_MS + 2_000),
            ..listening(&["timer"])
        });
        assert_eq!(feed.due(), Some(2_000));
        feed.wait(2_000);
        assert_eq!(feed.due(), Some(0));
        feed.report(VmReport {
            timer_ms: Some(feed.at.wall_ms + 3_600_000),
            ..listening(&["timer"])
        });
        assert_eq!(feed.due(), Some(30_000), "a clock may be set");
    }

    #[test]
    fn a_change_nobody_told_of_is_another_programs() {
        let mut feed = Feed::listens(&["change"]);
        let untold = VmReport {
            untold: true,
            ..listening(&["change"])
        };
        feed.report(untold.clone());
        feed.wait(1_500);
        feed.report(untold);
        assert_eq!(feed.due(), Some(500));
        feed.wait(500);
        let news = feed.round();
        assert!(news.settled && news.untold);
        assert_eq!(news.rest, None, "the VM knows which: nothing is read again");
    }

    #[test]
    fn a_long_burst_of_pages_that_are_saved_is_told_as_seldom() {
        let events = &["change", "save"];
        let mut feed = Feed::listens(events);
        for half_seconds in 0..10 {
            feed.changed(&["Żółw.md"], Origin::App);
            feed.state.saved(["Żółw.md"].into_iter());
            let news = feed.round();
            assert_eq!(news.saved, ["Żółw.md"]);
            assert!(!news.settled, "after {half_seconds} half seconds");
            assert_eq!(news.pending, ["Żółw.md"], "it is read, and told of later");
            // (The VM read the page for its `"save"`, and nobody has named the change yet.)
            feed.report(VmReport {
                untold: true,
                ..listening(events)
            });
            feed.wait(500);
        }
        let news = feed.round();
        assert!(news.settled);
        assert_eq!(named(&news), [("Żółw.md", Origin::App)]);
        assert_eq!(news.rest, None, "the notebook is not read again");
    }

    #[test]
    fn no_round_after_the_other_while_a_long_burst_brings_what_nobody_named() {
        let mut feed = Feed::listens(&["change"]);
        let untold = VmReport {
            untold: true,
            ..listening(&["change"])
        };
        let mut rounds = 0;
        // Twenty seconds of a sync by another program, a file every 0.3 s.
        for n in 0..67 {
            feed.changed(&[format!("Zdjęcia/{n}.md").as_str()], Origin::Other);
            feed.report(untold.clone());
            for _ in 0..3 {
                feed.wait(100);
                if feed.due() == Some(0) {
                    feed.round();
                    rounds += 1;
                    feed.report(untold.clone());
                    assert_ne!(feed.due(), Some(0), "at once again, after {n}");
                }
            }
        }
        assert!((3..=5).contains(&rounds), "{rounds}");
    }

    #[test]
    fn a_notebook_opened_again_in_restricted_mode_still_forgets_what_happened_in_it() {
        let mut feed = Feed::listens(&["change"]);
        feed.state.restricted(true, feed.at);
        feed.state.opened(Some(notebook("Żółw")), feed.at);
        feed.report(VmReport {
            untold: true,
            ..listening(&["change"])
        });
        feed.state.restricted(false, feed.at);
        assert!(feed.round().drop_waiting);
    }

    #[test]
    fn an_answer_is_used_only_as_long_as_what_the_app_said_holds() {
        let here = notebook("Żółw");
        let feed = ReactionFeed::default();
        feed.notebook_opened(Some(here.clone()));
        feed.window(false, None);
        let switches = feed.switches();
        assert!(feed.may_use_answer(&here, switches));
        assert!(!feed.may_use_answer(&notebook("Inny"), switches));
        feed.locked(true);
        assert!(!feed.may_use_answer(&here, switches), "locked");
        assert_eq!(feed.take_for(&here), None, "nor does a round begin");
        feed.locked(false);
        assert!(feed.may_use_answer(&here, switches));
        feed.extensions_changed();
        assert!(!feed.may_use_answer(&here, switches), "switched");
        // (A round that begins afterwards has asked again which are on.)
        feed.next_news();
        assert!(!feed.may_use_answer(&here, switches));
        assert!(feed.may_use_answer(&here, feed.switches()));
        assert!(feed.take_for(&here).is_some());
    }

    #[test]
    fn what_changed_is_read_also_when_nobody_hears_of_changes() {
        let mut feed = Feed::listens(&["day"]);
        feed.changed(&["Żółw.md"], Origin::App);
        assert_ne!(feed.due(), Some(0), "it makes no round");
        feed.at.today = date(2026, 12, 24);
        let news = feed.round();
        assert_eq!(news.pending, ["Żółw.md"]);
        assert!(news.named.is_empty() && !news.read_all);
        feed.state.changed_somewhere(Origin::Sync, feed.at);
        feed.at.today = date(2026, 12, 25);
        let news = feed.round();
        assert!(news.read_all && news.rest.is_none() && news.pending.is_empty());
    }

    #[test]
    fn a_name_in_decomposed_letters_is_the_vaults() {
        let mut feed = Feed::listens(&["change", "save"]);
        let decomposed = "Z\u{307}o\u{301}łw.md";
        feed.changed(&[decomposed], Origin::Other);
        feed.state.saved([decomposed].into_iter());
        feed.wait(600);
        let news = feed.round();
        assert_eq!(named(&news), [("Żółw.md", Origin::Other)]);
        assert_eq!(news.saved, ["Żółw.md"]);
    }

    #[test]
    fn what_extensions_wrote_is_a_burst_of_its_own_and_calls_that_wait_are_made() {
        let mut feed = Feed::listens(&["change"]);
        feed.report(VmReport {
            burst: true,
            ..listening(&["change"])
        });
        assert_eq!(feed.due(), Some(600));
        feed.report(VmReport {
            turns: true,
            ..listening(&["change"])
        });
        assert_eq!(feed.due(), Some(0));
    }

    #[test]
    fn a_locked_app_waits_for_the_unlock_and_loses_nothing() {
        let mut feed = Feed::listens(&["change", "day"]);
        feed.changed(&["Żółw.md"], Origin::App);
        feed.state.locked = true;
        feed.wait(600);
        assert_eq!(feed.due(), None, "nobody wakes up meanwhile");
        feed.changed(&["Żaba.md"], Origin::App);
        feed.wait(3_600_000);
        assert_eq!(feed.due(), None);
        feed.state.locked = false;
        let news = feed.round();
        assert_eq!(
            named(&news),
            [("Żaba.md", Origin::App), ("Żółw.md", Origin::App)]
        );
    }

    #[test]
    fn a_day_back_and_forward_again_is_no_new_day() {
        let mut feed = Feed::listens(&["day"]);
        feed.at.today = date(2026, 12, 24);
        assert!(feed.round().day.is_some());
        for today in [date(2026, 12, 23), date(2026, 12, 22), date(2026, 12, 24)] {
            feed.at.today = today;
            assert_eq!(feed.due(), Some(30_000), "{today}");
        }
        feed.at.today = date(2026, 12, 25);
        let news = feed.round();
        assert_eq!(news.day, Some((date(2026, 12, 25), date(2026, 12, 24))));

        // A clock that was a year ahead is no reason to be silent for a year.
        feed.state.day = Some(date(2027, 12, 25));
        assert_eq!(feed.round().day, None);
        feed.at.today = date(2026, 12, 26);
        assert!(feed.round().day.is_some());
    }

    #[test]
    fn many_changed_notes_nobody_hears_of_are_read_as_all() {
        let mut feed = Feed::listens(&["day"]);
        for n in 0..=MAX_NAMED {
            feed.changed(&[format!("Żółwie/{n}.md").as_str()], Origin::Sync);
        }
        assert_eq!(feed.state.to_read.len(), MAX_NAMED);
        feed.at.today = date(2026, 12, 24);
        assert!(feed.round().read_all);
        feed.changed(&["Żółw.md"], Origin::App);
        feed.state.opened(Some(notebook("Łąka")), feed.at);
        assert!(feed.state.to_read.is_empty() && !feed.state.read_all);
        feed.state.opened(Some(notebook("Łąka")), feed.at);
        assert!(
            feed.state.read_all,
            "the same one again: whatever was to be read"
        );
    }

    /// The app with a notebook in which something reacts to `events`.
    struct Shell {
        backend: AppBackend,
        feed: Arc<ReactionFeed>,
        root: String,
        _dir: tempfile::TempDir,
    }

    impl Shell {
        fn new(events: &[&str]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let folder = dir.path().join("Notatnik");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("Żółw.md"), "- [ ] Nakarmić żółwia\n").unwrap();
            let mut backend = AppBackend::with_state_path_and_default_vault(
                Some(dir.path().join("config").join("shell-state.json")),
                Some(folder.clone()),
            );
            let feed = Arc::<ReactionFeed>::default();
            backend.set_reactions(Arc::clone(&feed));
            feed.window(false, None);
            let mut shell = Self {
                backend,
                feed,
                root: folder.to_string_lossy().into_owned(),
                _dir: dir,
            };
            shell.rpc("vault.open", json!({ "path": shell.root }));
            shell.report(events);
            shell.feed.told();
            shell
        }

        fn report(&self, events: &[&str]) {
            self.feed.reported(VmReport {
                notebook: VmNotebook::of_backend(&self.backend),
                ..listening(events)
            });
        }

        fn rpc(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
            self.backend
                .dispatch(method, params)
                .unwrap_or_else(|e| panic!("{method}: {e:?}"))
        }

        /// Another program — or a sync — writes `text` into the note at `path`.
        fn write(&mut self, path: &str, text: &str) {
            std::fs::write(Path::new(&self.root).join(path), text).unwrap();
            let event = FsEventDto::new(FsEventType::Modify, path);
            self.backend.on_watcher_events(&self.root, &[event], false);
        }
    }

    #[test]
    fn what_the_app_writes_is_the_apps_and_what_the_editor_does_is_a_save_too() {
        let mut shell = Shell::new(&["change", "save"]);
        shell.rpc(
            "page.write",
            json!({ "pageId": "Żółw.md", "content": "- [ ] Nakarmić żółwia dziś\n" }),
        );
        let news = shell.feed.told();
        assert_eq!(named(&news), [("Żółw.md", Origin::App)]);
        assert_eq!(news.saved, ["Żółw.md"]);

        // A capture is no page saved in the editor.
        let (captured, _) = shell.backend.quick_capture("Zażółć gęślą jaźń").unwrap();
        let news = shell.feed.told();
        assert_eq!(named(&news), [(captured.path.as_str(), Origin::App)]);
        assert!(news.saved.is_empty());

        // The watcher's word of the app's own write is no other program's.
        let event = FsEventDto::new(FsEventType::Modify, &captured.path);
        shell
            .backend
            .on_watcher_events(&shell.root, &[event], false);
        assert_eq!(
            shell.feed.told(),
            News {
                opened_ms: shell.feed.state().opened_ms,
                settled: false,
                ..News::default()
            }
        );
    }

    #[test]
    fn a_property_set_is_a_save_and_more_files_than_are_kept_are_a_change_somewhere() {
        let mut shell = Shell::new(&["change", "save"]);
        shell.rpc(
            "page.setProperty",
            json!({ "pageId": "Żółw.md", "key": "wiek", "value": "sto lat" }),
        );
        let news = shell.feed.told();
        assert_eq!((news.saved.len(), news.rest), (1, None), "{news:?}");

        // A page that hundreds link to gets another name.
        for n in 0..600 {
            let link = Path::new(&shell.root).join(format!("Odnośnik {n}.md"));
            std::fs::write(link, "- [[Żółw]]\n").unwrap();
        }
        shell.rpc("vault.open", json!({ "path": shell.root }));
        shell.report(&["change", "save"]);
        shell.feed.told();
        shell.rpc(
            "page.rename",
            json!({ "pageId": "Żółw.md", "title": "Żaba" }),
        );
        assert_eq!(shell.feed.told().rest, Some(Origin::App));
    }

    #[test]
    fn what_another_program_a_sync_and_an_extension_write_is_told_as_theirs() {
        let mut shell = Shell::new(&["change", "save"]);
        shell.write("Żółw.md", "- inny program\n");
        let news = shell.feed.told();
        assert_eq!(named(&news), [("Żółw.md", Origin::Other)]);
        assert!(news.saved.is_empty());

        shell.backend.on_external_change(&shell.root, Origin::Sync);
        assert_eq!(shell.feed.told().rest, Some(Origin::Sync));
        shell
            .backend
            .on_external_change("/inny/notatnik", Origin::Sync);
        assert_eq!(shell.feed.told().rest, None);

        // The VM knows what its extensions wrote: the app shows it and tells nobody.
        std::fs::write(Path::new(&shell.root).join("Indeks.md"), "- żółw\n").unwrap();
        shell.backend.drain_events();
        shell
            .backend
            .on_extension_writes(&shell.root, &["Indeks.md".to_owned()]);
        assert!(
            shell
                .backend
                .drain_events()
                .iter()
                .any(|e| matches!(e, ShellEvent::VaultChanged { .. }))
        );
        let shown = shell.rpc("page.read", json!({ "pageId": "Indeks.md" }));
        assert_eq!(shown["content"], "- żółw\n");
        let news = shell.feed.told();
        assert!(news.named.is_empty() && news.rest.is_none(), "{news:?}");
    }

    #[test]
    fn a_habit_is_a_change_of_its_days_page_and_an_agents_message_and_an_encrypted_page_are_none() {
        let mut shell = Shell::new(&["change", "save"]);
        let made = shell.rpc(
            "habits.create",
            json!({ "name": "Podlać żółte kwiaty", "scheduleKind": "daily" }),
        );
        shell.feed.told();
        let habit = made["habit"]["id"].as_str().expect("the habit").to_owned();
        shell.rpc("habits.toggle", json!({ "habitId": habit }));
        let news = shell.feed.told();
        let mut told = named(&news);
        told.retain(|(path, _)| path.ends_with(".md"));
        assert!(
            told.iter()
                .all(|(path, origin)| path.starts_with("journals/") && *origin == Origin::App),
            "{told:?}"
        );
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(news.saved.is_empty(), "no page saved in the editor");

        // A conversation is a file of the app's own folder.
        shell.rpc("agents.send", json!({ "message": "Zażółć gęślą jaźń" }));
        let news = shell.feed.told();
        assert!(news.named.is_empty() && news.rest.is_none(), "{news:?}");

        // Encrypting takes the plain page away; what is saved into it afterwards nobody hears of.
        shell.rpc(
            "encryption.encryptNote",
            json!({ "pageId": "Żółw.md", "password": "hasło żółwia" }),
        );
        let news = shell.feed.told();
        assert!(news.named.contains_key("Żółw.md"), "{news:?}");
        assert!(news.saved.is_empty());
        shell.rpc(
            "page.write",
            json!({ "pageId": "Żółw.mdenc", "content": "- tajne\n" }),
        );
        let news = shell.feed.told();
        assert!(news.saved.is_empty(), "{news:?}");
        assert!(
            news.named.keys().all(|path| !path.ends_with(".md")),
            "{news:?}"
        );
    }

    #[test]
    fn a_change_right_after_an_extensions_slow_call_is_seen_though_the_extension_wrote_the_page() {
        let mut shell = Shell::new(&["change"]);
        let shown = |shell: &mut Shell| {
            let changed = |e: &ShellEvent| matches!(e, ShellEvent::VaultChanged { .. });
            shell.backend.drain_events().iter().any(changed)
        };
        let page = |shell: &mut Shell| {
            shell.rpc("page.read", json!({ "pageId": "Żółw.md" }))["content"].clone()
        };
        // The watcher tells of the extension's write while its call goes on …
        shell.write("Żółw.md", "- od rozszerzenia\n");
        shell.feed.told();
        shell.backend.drain_events();
        // … and of another program's once the app has heard of the call's end.
        shell
            .backend
            .on_extension_writes(&shell.root, &["Żółw.md".to_owned()]);
        shell.backend.drain_events();
        shell.write("Żółw.md", "- od rozszerzenia\n- z telefonu: gęś\n");
        assert!(shown(&mut shell), "the views follow");
        assert_eq!(page(&mut shell), "- od rozszerzenia\n- z telefonu: gęś\n");
        assert_eq!(named(&shell.feed.told()), [("Żółw.md", Origin::Other)]);

        // The write alone is no news to the app; whether it was alone, the VM knows.
        let text = "- od rozszerzenia: drugi raz\n";
        std::fs::write(Path::new(&shell.root).join("Żółw.md"), text).unwrap();
        shell
            .backend
            .on_extension_writes(&shell.root, &["Żółw.md".to_owned()]);
        assert!(shown(&mut shell));
        let event = FsEventDto::new(FsEventType::Modify, "Żółw.md");
        shell
            .backend
            .on_watcher_events(&shell.root, &[event], false);
        assert!(!shown(&mut shell), "an echo refreshes nothing");
        assert_eq!(named(&shell.feed.told()), [("Żółw.md", Origin::Other)]);
    }

    #[test]
    fn a_day_only_opened_is_no_change() {
        let mut shell = Shell::new(&["change", "journal", "save"]);
        shell.rpc("journal.dayPage", json!({ "date": "2024-02-29" }));
        let news = shell.feed.told();
        assert!(news.named.is_empty() && news.saved.is_empty(), "{news:?}");
    }

    #[test]
    fn a_lock_is_told_at_once_and_an_unlock_too() {
        let mut shell = Shell::new(&["change"]);
        let here = VmNotebook::of_backend(&shell.backend).expect("a notebook");
        shell.rpc("lock.configure", json!({ "newPassphrase": "4829" }));
        assert!(shell.feed.may_go_on(&here));
        shell.rpc("lock.lock", json!({}));
        assert!(!shell.feed.may_go_on(&here));
        shell.rpc("lock.unlock", json!({ "passphrase": "4829" }));
        assert!(shell.feed.may_go_on(&here));
    }

    #[test]
    fn a_notebook_opened_starts_anew_and_the_same_one_keeps_its_listeners() {
        let mut shell = Shell::new(&["change", "route"]);
        assert!(shell.feed.is_listening());
        shell.rpc("vault.open", json!({ "path": shell.root }));
        assert!(shell.feed.is_listening());
        let other = tempfile::tempdir().unwrap();
        shell.rpc("vault.open", json!({ "path": other.path() }));
        assert!(!shell.feed.is_listening());
        assert_eq!(
            shell.feed.state().notebook,
            VmNotebook::of_backend(&shell.backend)
        );
        // What the VM still says of the last one counts for nothing.
        shell.feed.reported(listening(&["change"]));
        assert!(!shell.feed.is_listening());
    }

    #[test]
    fn timers_are_kept_and_the_damaged_the_far_and_the_old_are_not() {
        let spec = |label: &str, seconds| TimerSpec {
            seconds,
            label: label.to_owned(),
            message: "Czas na przerwę".to_owned(),
        };
        let mut timers = ReactionTimers::default();
        timers.start("skupienie", spec("Skupienie", 1_500), START_MS);
        timers.start("herbata", spec("Herbata", 180), START_MS);
        timers.start("herbata", spec("Żółta herbata", 120), START_MS);
        timers.start("pranie", spec("Pranie", 60), START_MS);
        assert!(timers.stop("pranie") && !timers.stop("pranie"));
        let kept = timers.to_store().expect("two run");
        let again = ReactionTimers::from_store(&kept, START_MS);
        assert_eq!(again.running, timers.running);
        assert_eq!(again.next_end(|_| true), Some(START_MS + 120_000));
        assert_eq!(
            again.next_end(|id| id == "skupienie"),
            Some(START_MS + 1_500_000)
        );

        // A day later: the tea's end is forgotten, the longer one is still told of.
        let late = START_MS + LATE_TIMER_MS + 130_000;
        let mut later = ReactionTimers::from_store(&kept, late);
        let ended = later.take_ended(late, |_| true);
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].1.spec.label, "Skupienie");
        assert_eq!(later.to_store(), None);
        // A clock set back by years, and a store that is no store.
        assert_eq!(ReactionTimers::from_store(&kept, 0).to_store(), None);
        for damaged in [StoreValue::from("żółw"), StoreValue::Null] {
            assert_eq!(ReactionTimers::from_store(&damaged, 0).to_store(), None);
        }
    }

    #[test]
    fn what_was_switched_on_waits_through_a_sync_and_not_for_another_notebook() {
        let feed = ReactionFeed::default();
        let notebook = |root: &str| {
            Some(VmNotebook {
                root: root.to_owned(),
                device_state: String::new(),
            })
        };
        feed.notebook_opened(notebook("/Żółw"));
        feed.switched_on("page:Moje.md");
        // (A sync opens the notebook anew.)
        feed.notebook_opened(notebook("/Żółw"));
        assert_eq!(feed.take_switched_on().len(), 1);
        feed.switched_on("page:Moje.md");
        feed.notebook_opened(notebook("/Gęś"));
        assert!(feed.take_switched_on().is_empty());
    }

    #[test]
    fn every_text_of_the_console_is_in_the_catalog() {
        let keys = brulion_tr::source_keys(include_str!("reactions.rs"));
        assert_eq!(keys.len(), 7, "{keys:#?}");
        for key in &keys {
            for language in CatalogLanguage::ALL {
                assert!(
                    key.translation(language)
                        .is_some_and(|t| !t.is_empty() && t != key.text),
                    "{}: no translation of {:?} in rust/crates/brulion-tr/src/catalog.rs",
                    language.code(),
                    key.text
                );
            }
        }
    }
}
