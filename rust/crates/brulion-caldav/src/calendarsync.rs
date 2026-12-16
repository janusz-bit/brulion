//! One run over a notebook's calendars (docs/UI.md "Calendars"): the subscriptions that are due
//! (all of them when asked by hand) fetched with their validators, then every CalDAV calendar —
//! the events changed here sent (If-Match / If-None-Match: a change on the server meanwhile is a
//! conflict, decided by the account's policy), the server's changes fetched (`sync-collection`, else
//! the ETags compared), the tasks reconciled with the task lines of the notes ([`crate::tasksync`])
//! — and everything logged ([`CalendarStore::log`]). Implements [`SyncRunner`] so
//! `brulion_sync::scheduler::SyncScheduler` drives it (`calendarsync.h`, `calendarsync.cpp`).
//!
//! Single-threaded (R7): the event loop ([`Post`]), HTTP transports ([`HttpTransport`]), clock,
//! device lock ([`StoreLocker`]) and zone are lent by the host.

use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::{Rc, Weak};

use brulion_index::VaultIndex;
use brulion_io::ical::{self, parse_date_time};
use brulion_log::{Level, redact};
use brulion_qt::{IsoDateTime, IsoZone, simplified};
use brulion_qurl::{Url, from_percent_encoding};
use brulion_sync::errors::{WebDavError, WebDavErrorCode, web_dav_error_code_name};
use brulion_sync::http::HttpTransport;
use brulion_sync::remote::{LockAttempt, Post, StoreLocker};
use brulion_sync::scheduler::SyncRunner;
use brulion_sync::syncengine::SyncDoneCallback;
use brulion_sync::synctypes::{
    SyncAction, SyncChange, SyncFileError, SyncReport, SyncRunOptions, SyncTrigger,
};
use brulion_text::content_hash;
use brulion_vault::Vault;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::client::{CalDavClient, Discovery};
use crate::eventchange::{
    EventIntent, EventProblem, IntentKind, add_to_outbox, inbox_folder, new_event_path,
    pending_intents, planned_change, problem_text, writable_problem,
};
use crate::events::{ParseLimits, parse_calendar_data};
use crate::feed::FeedFetcher;
use crate::freebusy::{AttendeeBusy, BusyPeriod, merged_busy};
use crate::store::{
    Account, CalendarEntry, CalendarSettings, CalendarState, CalendarStore, ConflictPolicy,
    EventChange, EventChangeKind, LogEntry, LogKind, Resource, Subscription,
};
use crate::taskmap::{TodoContext, serialize};
use crate::tasksync::{RemoteOp, RemoteOpKind, TaskReconciler, TaskSyncInput};
use crate::util::compare_ignoring_case;

type PasswordLookup = Rc<dyn Fn(&str) -> String>;
type ClockFn = Rc<dyn Fn() -> Timestamp>;
type RunWaiter = Box<dyn FnOnce(&CalendarRunReport)>;
type CalendarChangedListener = Box<dyn Fn(&str)>;
type PlainListener = Box<dyn Fn()>;
type DiagnosticListener = Box<dyn Fn(Level, &str)>;

const MAX_INBOX_INTENTS: usize = 1000;

/// What one run did (also one calendar's part of it).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CalendarRunReport {
    /// Subscriptions fetched (or found unchanged).
    pub refreshed: i32,
    /// Task lines written from the server, events received.
    pub downloaded: i32,
    /// Tasks and events written to the server.
    pub uploaded: i32,
    /// Task lines removed (deleted on the server).
    pub deleted_local: i32,
    /// Tasks and events deleted on the server.
    pub deleted_remote: i32,
    /// Tasks changed on both sides in different fields.
    pub merged: i32,
    /// Titles of tasks and events changed on both sides in the same field.
    pub conflicts: Vec<String>,
    pub changed_notes: Vec<String>,
    /// Ids whose events (as shown) changed.
    pub changed_calendars: Vec<String>,
    /// Ids of subscriptions and calendars that failed.
    pub failed: Vec<String>,
    /// The first failure (auth, network …).
    pub error: WebDavError,
    pub needs_confirmation: bool,
    /// Titles of tasks whose deletion waits for a confirmation.
    pub pending_deletions: Vec<String>,
    pub cancelled: bool,
    pub started: Option<Timestamp>,
    pub finished: Option<Timestamp>,
}

fn iso_of_timestamp(ts: Timestamp, zone: &TimeZone) -> IsoDateTime {
    let z = ts.to_zoned_datetime(zone.clone());
    let iso_zone = if zone.iana_name() == Some("UTC") && z.offset().seconds() == 0 {
        IsoZone::Utc
    } else {
        IsoZone::Local
    };
    IsoDateTime {
        year: i32::from(z.year()),
        month: z.month() as u8,
        day: z.day() as u8,
        hour: z.hour() as u8,
        minute: z.minute() as u8,
        second: z.second() as u8,
        msec: z.millisecond() as u16,
        zone: iso_zone,
    }
}

fn fatal(e: &WebDavError) -> bool {
    e.is(WebDavErrorCode::Network) || e.is(WebDavErrorCode::Timeout)
}

impl CalendarRunReport {
    /// As the scheduler and the sync history count it (`started` / `finished` in `zone`).
    pub fn to_sync_report(&self, zone: &TimeZone) -> SyncReport {
        let mut r = SyncReport {
            uploaded: self.uploaded,
            downloaded: self.downloaded + self.refreshed,
            deleted_local: self.deleted_local,
            deleted_remote: self.deleted_remote,
            merged: self.merged,
            conflicts: self.conflicts.clone(),
            needs_confirmation: self.needs_confirmation,
            cancelled: self.cancelled,
            started: self.started.map(|ts| iso_of_timestamp(ts, zone)),
            finished: self.finished.map(|ts| iso_of_timestamp(ts, zone)),
            ..SyncReport::default()
        };
        for id in &self.failed {
            r.errors.push(SyncFileError {
                path: id.clone(),
                message: self.error.message.clone(),
                code: web_dav_error_code_name(self.error.code).to_owned(),
                status: self.error.status,
            });
        }
        // Only a dead network stops the scheduler's interval (back-off); a calendar that fails is
        // a per-item error.
        if fatal(&self.error) && self.refreshed == 0 && self.downloaded == 0 && self.uploaded == 0 {
            r.remote_error = self.error.clone();
        }
        for title in &self.pending_deletions {
            r.pending_deletions.push(SyncChange {
                path: title.clone(),
                action: SyncAction::DeleteLocal,
            });
        }
        r
    }
}

/// What the event dialog shows of free/busy ([`CalendarSync::busy`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BusyCheck {
    /// "" or why nothing was asked: unknown-calendar, auth, not-ready.
    pub problem: String,
    /// The calendar's own busy periods (merged), UTC.
    pub calendar: Vec<BusyPeriod>,
    /// "" or the error code of its free-busy-query.
    pub calendar_problem: String,
    /// Each invitee's, as their servers told.
    pub attendees: Vec<AttendeeBusy>,
    /// "" or why the invitees were not asked: no-outbox, no-address, or the error code of the
    /// outbox's answer.
    pub attendees_problem: String,
}

/// The kind ("VEVENT", "VTODO") and UID of a member's data.
fn kind_of(data: &[u8]) -> (String, String) {
    let mut warnings = Vec::new();
    let roots = ical::parse(data, &mut warnings);
    for root in &roots {
        for c in &root.children {
            if c.name == "VEVENT" || c.name == "VTODO" {
                return (c.name.clone(), c.text("UID").trim().to_owned());
            }
        }
    }
    (String::new(), String::new())
}

fn last_modified_of(data: &[u8]) -> Option<Timestamp> {
    let mut warnings = Vec::new();
    let roots = ical::parse(data, &mut warnings);
    for root in &roots {
        for c in &root.children {
            if c.name != "VEVENT" && c.name != "VTODO" {
                continue;
            }
            for name in ["LAST-MODIFIED", "DTSTAMP"] {
                if let Some(p) = c.property(name)
                    && let Some(v) = parse_date_time(p)
                    && let Some(t) = v.time
                    && v.utc
                    && let Ok(z) = v.date.to_datetime(t).to_zoned_datetime(TimeZone::UTC)
                {
                    return Some(z.timestamp());
                }
            }
        }
    }
    None
}

fn summary_of(data: &[u8]) -> String {
    let mut warnings = Vec::new();
    let roots = ical::parse(data, &mut warnings);
    for root in &roots {
        for c in &root.children {
            if c.name == "VEVENT" || c.name == "VTODO" {
                return simplified(&c.text("SUMMARY"));
            }
        }
    }
    String::new()
}

/// `data` with every UID replaced by `uid` (a copy of an event: "keep both").
fn with_uid(data: &[u8], uid: &str) -> Vec<u8> {
    let mut warnings = Vec::new();
    let mut roots = ical::parse(data, &mut warnings);
    let escaped = ical::escape_text(uid);
    for root in &mut roots {
        for c in &mut root.children {
            for p in &mut c.properties {
                if p.name == "UID" {
                    p.value.clone_from(&escaped);
                }
            }
        }
    }
    serialize(&roots)
}

/// Why the invitees cannot be asked through `account` ("" they can, or there are none).
fn attendees_problem_of(account: &Account, attendees: &[String]) -> String {
    if attendees.is_empty() {
        return String::new();
    }
    if !account.sends_replies() {
        return "no-outbox".to_owned();
    }
    if account.addresses.is_empty() {
        "no-address".to_owned()
    } else {
        String::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IntentOutcome {
    Queued,
    Refused,
    Kept,
}

struct Run {
    /// Held while the run is active (`StoreLocker` on `<folder>/sync.lock`).
    _lock: Option<Box<dyn Any>>,
    manual: bool,
    confirm: bool,
    /// "s:<id>" subscriptions, "c:<id>" calendars.
    queue: VecDeque<String>,
    report: CalendarRunReport,
    fetcher: Option<FeedFetcher>,
}

struct ClientEntry {
    /// server | user | password hash.
    key: String,
    client: Rc<CalDavClient>,
}

#[derive(Default)]
struct Listeners {
    calendar_changed: Vec<CalendarChangedListener>,
    log_changed: Vec<PlainListener>,
    running_changed: Vec<PlainListener>,
    local_change: Vec<PlainListener>,
    diagnostics: Vec<DiagnosticListener>,
}

struct SyncInner {
    vault: Option<Weak<RefCell<Vault>>>,
    index: Option<Weak<RefCell<VaultIndex>>>,
    caldav: Option<Rc<dyn HttpTransport>>,
    feeds: Option<Rc<dyn HttpTransport>>,
    passwords: Option<PasswordLookup>,
    zone: Option<TimeZone>,
    clock: Option<ClockFn>,
    locker: Option<StoreLocker>,
    browser: bool,
    running: bool,
    cancel: bool,
    /// `take_inbox()` asked while a run ran.
    inbox_after_run: bool,
    run: Option<Run>,
    waiters: Vec<RunWaiter>,
    last: CalendarRunReport,
    clients: HashMap<String, ClientEntry>,
}

struct SyncState {
    store: Rc<RefCell<CalendarStore>>,
    post: Post,
    inner: RefCell<SyncInner>,
    listeners: RefCell<Listeners>,
}

/// One runner over a notebook's subscriptions and CalDAV calendars. Cheap to clone (shares state).
#[derive(Clone)]
pub struct CalendarSync {
    state: Rc<SyncState>,
}

impl std::fmt::Debug for CalendarSync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = self.state.inner.borrow();
        f.debug_struct("CalendarSync")
            .field("running", &inner.running)
            .field("browser", &inner.browser)
            .finish_non_exhaustive()
    }
}

impl CalendarSync {
    pub fn new(store: Rc<RefCell<CalendarStore>>, post: Post) -> CalendarSync {
        CalendarSync {
            state: Rc::new(SyncState {
                store,
                post,
                inner: RefCell::new(SyncInner {
                    vault: None,
                    index: None,
                    caldav: None,
                    feeds: None,
                    passwords: None,
                    zone: Some(TimeZone::system()),
                    clock: None,
                    locker: None,
                    browser: false,
                    running: false,
                    cancel: false,
                    inbox_after_run: false,
                    run: None,
                    waiters: Vec::new(),
                    last: CalendarRunReport::default(),
                    clients: HashMap::new(),
                }),
                listeners: RefCell::new(Listeners::default()),
            }),
        }
    }

    /// The notebook whose task lines are synced (none: only events and subscriptions). Kept as
    /// weak references so dropping the vault/index leaves the sync runner inert for tasks.
    pub fn set_vault(
        &self,
        vault: Option<&Rc<RefCell<Vault>>>,
        index: Option<&Rc<RefCell<VaultIndex>>>,
    ) {
        let mut inner = self.state.inner.borrow_mut();
        inner.vault = vault.map(Rc::downgrade);
        inner.index = index.map(Rc::downgrade);
    }

    /// HTTP of CalDAV (carries the password: same server only) and of subscriptions (redirects to
    /// other servers followed).
    pub fn set_transports(
        &self,
        caldav: Option<Rc<dyn HttpTransport>>,
        feeds: Option<Rc<dyn HttpTransport>>,
    ) {
        let mut inner = self.state.inner.borrow_mut();
        inner.caldav = caldav;
        inner.feeds = feeds;
        inner.clients.clear();
    }

    /// The password of an account ("" none: its calendars are not synced, error "auth").
    pub fn set_passwords(&self, passwords: impl Fn(&str) -> String + 'static) {
        let mut inner = self.state.inner.borrow_mut();
        inner.passwords = Some(Rc::new(passwords));
        inner.clients.clear();
    }

    /// The device's zone (wall-clock times of the notes; default the system's). `None` mirrors an
    /// invalid `QTimeZone` (floating times).
    pub fn set_zone(&self, zone: Option<TimeZone>) {
        self.state.inner.borrow_mut().zone = zone;
    }

    pub fn set_clock(&self, clock: impl Fn() -> Timestamp + 'static) {
        self.state.inner.borrow_mut().clock = Some(Rc::new(clock));
    }

    /// The device lock on `<folder>/sync.lock` (`QLockFile` on the host; `None`: no lock).
    pub fn set_locker(&self, locker: Option<StoreLocker>) {
        self.state.inner.borrow_mut().locker = locker;
    }

    pub fn set_browser(&self, browser: bool) {
        self.state.inner.borrow_mut().browser = browser;
    }

    pub fn on_calendar_changed(&self, f: impl Fn(&str) + 'static) {
        self.state
            .listeners
            .borrow_mut()
            .calendar_changed
            .push(Box::new(f));
    }

    pub fn on_log_changed(&self, f: impl Fn() + 'static) {
        self.state
            .listeners
            .borrow_mut()
            .log_changed
            .push(Box::new(f));
    }

    pub fn on_running_changed(&self, f: impl Fn() + 'static) {
        self.state
            .listeners
            .borrow_mut()
            .running_changed
            .push(Box::new(f));
    }

    pub fn on_local_change(&self, f: impl Fn() + 'static) {
        self.state
            .listeners
            .borrow_mut()
            .local_change
            .push(Box::new(f));
    }

    pub fn on_diagnostic(&self, f: impl Fn(Level, &str) + 'static) {
        self.state
            .listeners
            .borrow_mut()
            .diagnostics
            .push(Box::new(f));
    }

    pub fn store(&self) -> Rc<RefCell<CalendarStore>> {
        Rc::clone(&self.state.store)
    }

    pub fn is_running(&self) -> bool {
        self.state.inner.borrow().running
    }

    pub fn last_report(&self) -> CalendarRunReport {
        self.state.inner.borrow().last.clone()
    }

    pub fn now(&self) -> Timestamp {
        let clock = self.state.inner.borrow().clock.clone();
        clock.map_or_else(Timestamp::now, |c| c())
    }

    fn zone_or_system(&self) -> TimeZone {
        self.state
            .inner
            .borrow()
            .zone
            .clone()
            .unwrap_or_else(TimeZone::system)
    }

    /// Ask a running run to stop; it finishes with `report.cancelled`.
    pub fn cancel(&self) {
        let mut inner = self.state.inner.borrow_mut();
        if inner.running {
            inner.cancel = true;
        }
    }

    /// One run like [`SyncRunner::start_sync`], with the report of the calendars.
    pub fn run(
        &self,
        manual: bool,
        confirm_deletions: bool,
        done: impl FnOnce(&CalendarRunReport) + 'static,
    ) {
        {
            let mut inner = self.state.inner.borrow_mut();
            inner.waiters.push(Box::new(done));
            if inner.running {
                return;
            }
        }
        if !self.begin() {
            return;
        }
        let settings = self.state.store.borrow().settings();
        let at = self.now();
        let mut queue = VecDeque::new();
        for s in &settings.subscriptions {
            let meta = self.state.store.borrow().feed_meta(&s.id);
            let last = meta.attempted_at.or(meta.fetched_at);
            let due = manual
                || last.is_none_or(|l| {
                    let secs = (at.as_millisecond() - l.as_millisecond()) / 1000;
                    secs >= i64::from(s.refresh_minutes) * 60
                        || (!meta.error.is_empty() && secs >= 15 * 60)
                });
            if due {
                queue.push_back(format!("s:{}", s.id));
            }
        }
        for c in &settings.calendars {
            queue.push_back(format!("c:{}", c.id));
        }
        {
            let mut inner = self.state.inner.borrow_mut();
            if let Some(run) = &mut inner.run {
                run.manual = manual;
                run.confirm = confirm_deletions;
                run.queue = queue;
            }
            inner.running = true;
            inner.cancel = false;
        }
        self.emit_running_changed();
        self.post_next();
    }

    /// Just one subscription or calendar now (the "Refresh" of its row).
    pub fn run_one(&self, id: &str, done: impl FnOnce(&CalendarRunReport) + 'static) {
        {
            let mut inner = self.state.inner.borrow_mut();
            inner.waiters.push(Box::new(done));
            if inner.running {
                return; // the running run covers it (or the next one will)
            }
        }
        if !self.begin() {
            return;
        }
        let settings = self.state.store.borrow().settings();
        let mut queue = VecDeque::new();
        if settings.subscription(id).is_some() {
            queue.push_back(format!("s:{id}"));
        } else if settings.calendar(id).is_some() {
            queue.push_back(format!("c:{id}"));
        }
        {
            let mut inner = self.state.inner.borrow_mut();
            if let Some(run) = &mut inner.run {
                run.manual = true;
                run.queue = queue;
            }
            inner.running = true;
            inner.cancel = false;
        }
        self.emit_running_changed();
        self.post_next();
    }

    /// An event created, changed or deleted in Brulion: shown at once (the calendar's cache), sent
    /// with the next run. `change.path` "" for a new event: one is made from its UID.
    pub fn queue_event(&self, calendar_id: &str, mut change: EventChange) -> bool {
        let settings = self.state.store.borrow().settings();
        let Some(entry) = settings.calendar(calendar_id) else {
            return false;
        };
        if entry.read_only {
            return false;
        }
        let mut state = self.state.store.borrow().state(calendar_id);
        if change.path.is_empty() {
            change.path = new_event_path(entry, &change.uid);
        }
        if change.at.is_none() {
            change.at = Some(self.now());
        }
        add_to_outbox(&mut state, change);
        let ok = self
            .state
            .store
            .borrow_mut()
            .save_state(calendar_id, &state);
        self.emit_calendar_changed(calendar_id);
        self.emit_local_change();
        ok
    }

    /// Take the changes of events brulion-cli left in the inbox ([`crate::eventchange`]): each one
    /// planned against its calendar as the device holds it now ([`planned_change`]), queued as
    /// [`Self::queue_event`] queues the event dialog's and its file deleted; one that cannot be
    /// made is logged (code "cli-change") and deleted too. Under the device's lock: a run takes
    /// them as it starts, while one runs here they wait for its end, while another process's runs
    /// for the next. The number queued.
    pub fn take_inbox(&self) -> usize {
        let folder = self.state.store.borrow().folder().to_owned();
        if folder.is_empty() {
            return 0;
        }
        {
            let mut inner = self.state.inner.borrow_mut();
            if inner.running {
                inner.inbox_after_run = true;
                return 0;
            }
        }
        let locker = self.state.inner.borrow().locker.clone();
        let _guard = if let Some(locker) = locker {
            match locker(&format!("{folder}/sync.lock")) {
                LockAttempt::Held(g) => Some(g),
                LockAttempt::Unavailable => None,
                LockAttempt::Busy => return 0, // another process syncs: the next run takes them
            }
        } else {
            None
        };
        self.state.store.borrow_mut().reload();
        self.apply_inbox()
    }

    /// Find an account's calendars (the setup dialog): discovery with these credentials.
    pub fn discover(
        &self,
        server: &str,
        user: &str,
        password: &str,
        done: impl FnOnce(Discovery) + 'static,
    ) {
        let (transport, browser) = {
            let inner = self.state.inner.borrow();
            (inner.caldav.clone(), inner.browser)
        };
        let Some(transport) = transport else {
            done(Discovery {
                error: WebDavError::make(WebDavErrorCode::Network, "no transport", ""),
                ..Discovery::default()
            });
            return;
        };
        let trimmed = server.trim();
        let address = if trimmed.contains("://") {
            trimmed.to_owned()
        } else {
            format!("https://{trimmed}")
        };
        let client = Rc::new(CalDavClient::new(
            transport,
            &Url::new(&address),
            user,
            password,
        ));
        client.set_browser(browser);
        let keep = Rc::clone(&client);
        client.discover(move |d| {
            done(d);
            drop(keep);
        });
    }

    /// Free/busy in [`from`, `to`) for an event of calendar `calendar_id`: that calendar's own
    /// (RFC 4791 free-busy-query) and `attendees`' (e-mail addresses, through the account's
    /// outbox).
    pub fn busy(
        &self,
        calendar_id: &str,
        attendees: &[String],
        from: Timestamp,
        to: Timestamp,
        done: impl FnOnce(BusyCheck) + 'static,
    ) {
        let settings = self.state.store.borrow().settings();
        let entry = settings.calendar(calendar_id).cloned();
        let account = entry
            .as_ref()
            .and_then(|e| settings.account(&e.account).cloned());
        let (Some(entry), Some(account)) = (entry, account) else {
            done(BusyCheck {
                problem: "unknown-calendar".to_owned(),
                ..BusyCheck::default()
            });
            return;
        };
        let client = match self.client(&account) {
            Ok(c) => c,
            Err(problem) => {
                done(BusyCheck {
                    problem,
                    ..BusyCheck::default()
                });
                return;
            }
        };
        let attendees_problem = attendees_problem_of(&account, attendees);
        let ask_attendees = !attendees.is_empty() && attendees_problem.is_empty();
        let outbox = Url::new(&account.outbox_url);
        let organizer = account.addresses.first().cloned().unwrap_or_default();
        let attendees = attendees.to_vec();
        let me = self.clone();
        let client2 = Rc::clone(&client);
        client.free_busy(&Url::new(&entry.url), from, to, move |periods, error| {
            let mut result = BusyCheck {
                calendar: merged_busy(periods),
                calendar_problem: if error.is_error() {
                    web_dav_error_code_name(error.code).to_owned()
                } else {
                    String::new()
                },
                attendees_problem,
                ..BusyCheck::default()
            };
            if !ask_attendees {
                done(result);
                return;
            }
            client2.attendees_busy(
                &outbox,
                &organizer,
                &attendees,
                (from, to),
                me.now(),
                move |theirs, e| {
                    result.attendees = theirs;
                    result.attendees_problem = if e.is_error() {
                        web_dav_error_code_name(e.code).to_owned()
                    } else {
                        String::new()
                    };
                    done(result);
                },
            );
        });
    }

    // ---- internals ----------------------------------------------------------------------------

    fn post_next(&self) {
        let weak = Rc::downgrade(&self.state);
        (self.state.post)(Box::new(move || {
            if let Some(state) = weak.upgrade() {
                CalendarSync { state }.next();
            }
        }));
    }

    fn post_finish(&self) {
        let weak = Rc::downgrade(&self.state);
        (self.state.post)(Box::new(move || {
            if let Some(state) = weak.upgrade() {
                CalendarSync { state }.finish();
            }
        }));
    }

    fn begin(&self) -> bool {
        let started = self.now();
        let folder = self.state.store.borrow().folder().to_owned();
        let mut lock_guard: Option<Box<dyn Any>> = None;
        if !folder.is_empty() {
            let files = Rc::clone(self.state.store.borrow().files());
            files.make_private_folder(&folder);
            let locker = self.state.inner.borrow().locker.clone();
            if let Some(locker) = locker {
                match locker(&format!("{folder}/sync.lock")) {
                    LockAttempt::Held(guard) => lock_guard = Some(guard),
                    LockAttempt::Unavailable => {}
                    LockAttempt::Busy => {
                        {
                            let mut inner = self.state.inner.borrow_mut();
                            inner.run = Some(Run {
                                _lock: None,
                                manual: false,
                                confirm: false,
                                queue: VecDeque::new(),
                                report: CalendarRunReport {
                                    started: Some(started),
                                    error: WebDavError::make(
                                        WebDavErrorCode::Cancelled,
                                        "Another process of this device syncs the calendars",
                                        "",
                                    ),
                                    cancelled: true,
                                    ..CalendarRunReport::default()
                                },
                                fetcher: None,
                            });
                            inner.running = true;
                        }
                        self.emit_running_changed();
                        self.post_finish();
                        return false;
                    }
                }
            }
            // What another process wrote meanwhile, and what brulion-cli asked for.
            self.state.store.borrow_mut().reload();
            self.apply_inbox();
        }
        self.state.inner.borrow_mut().run = Some(Run {
            _lock: lock_guard,
            manual: false,
            confirm: false,
            queue: VecDeque::new(),
            report: CalendarRunReport {
                started: Some(started),
                ..CalendarRunReport::default()
            },
            fetcher: None,
        });
        true
    }

    fn next(&self) {
        let item = {
            let mut inner = self.state.inner.borrow_mut();
            let cancel = inner.cancel;
            let Some(run) = &mut inner.run else {
                return;
            };
            if cancel {
                run.report.cancelled = true;
                None
            } else {
                run.queue.pop_front()
            }
        };
        let Some(item) = item else {
            self.finish();
            return;
        };
        let settings = self.state.store.borrow().settings();
        if let Some(id) = item.strip_prefix("s:") {
            if let Some(sub) = settings.subscription(id).cloned() {
                self.refresh(sub);
                return;
            }
        } else if let Some(id) = item.strip_prefix("c:")
            && let Some(entry) = settings.calendar(id).cloned()
        {
            self.sync_calendar(entry);
            return;
        }
        self.post_next();
    }

    fn finish(&self) {
        let finished = self.now();
        let (report, waiters, take_after) = {
            let mut inner = self.state.inner.borrow_mut();
            // Drops `Run` (and releases its device lock) before notifying waiters or taking inbox.
            let mut report = inner.run.take().map_or_default(|r| r.report);
            report.finished = Some(finished);
            inner.running = false;
            inner.cancel = false;
            inner.last = report.clone();
            let waiters = std::mem::take(&mut inner.waiters);
            let take_after = std::mem::take(&mut inner.inbox_after_run);
            (report, waiters, take_after)
        };
        self.emit_running_changed();
        for w in waiters {
            w(&report);
        }
        if take_after {
            self.take_inbox();
        }
    }

    fn log(&self, mut entry: LogEntry) {
        if entry.at.is_none() {
            entry.at = Some(self.now());
        }
        self.state.store.borrow_mut().append(entry);
        self.emit_log_changed();
    }

    fn client(&self, account: &Account) -> Result<Rc<CalDavClient>, String> {
        let (passwords, caldav, browser) = {
            let inner = self.state.inner.borrow();
            (inner.passwords.clone(), inner.caldav.clone(), inner.browser)
        };
        let password = passwords.map_or_else(String::new, |p| p(&account.id));
        if password.is_empty() {
            return Err("auth".to_owned());
        }
        let Some(caldav) = caldav else {
            return Err("not-ready".to_owned());
        };
        let key = format!(
            "{}|{}|{}",
            account.server,
            account.user,
            content_hash(&password)
        );
        let mut inner = self.state.inner.borrow_mut();
        if let Some(existing) = inner.clients.get(&account.id)
            && existing.key == key
        {
            return Ok(Rc::clone(&existing.client));
        }
        let base_str = if account.home_url.is_empty() {
            &account.server
        } else {
            &account.home_url
        };
        let client = Rc::new(CalDavClient::new(
            caldav,
            &Url::new(base_str),
            &account.user,
            &password,
        ));
        client.set_browser(browser);
        inner.clients.insert(
            account.id.clone(),
            ClientEntry {
                key,
                client: Rc::clone(&client),
            },
        );
        Ok(client)
    }

    // ---- subscriptions ------------------------------------------------------------------------

    fn refresh(&self, subscription: Subscription) {
        let fetcher = {
            let mut inner = self.state.inner.borrow_mut();
            let Some(feeds) = inner.feeds.clone() else {
                drop(inner);
                self.post_next();
                return;
            };
            let browser = inner.browser;
            let Some(run) = &mut inner.run else {
                return;
            };
            let f = run.fetcher.get_or_insert_with(|| FeedFetcher::new(feeds));
            f.set_browser(browser);
            f.clone()
        };
        let (mut meta, have_copy) = {
            let store = self.state.store.borrow();
            (
                store.feed_meta(&subscription.id),
                !store.feed_data(&subscription.id).is_empty(),
            )
        };
        let etag = if have_copy {
            meta.etag.clone()
        } else {
            String::new()
        };
        let last_modified = if have_copy {
            meta.last_modified.clone()
        } else {
            String::new()
        };
        let id = subscription.id.clone();
        let me = self.clone();
        fetcher.fetch(
            &Url::new(&subscription.url),
            &etag,
            &last_modified,
            move |result| {
                if me.state.inner.borrow().run.is_none() {
                    return;
                }
                let mut settings = me.state.store.borrow().settings();
                let sub = settings.subscription(&id).cloned();
                let name = sub.as_ref().map_or_else(String::new, |s| s.name.clone());
                meta.attempted_at = Some(me.now());
                if !result.ok() {
                    let code = web_dav_error_code_name(result.error.code);
                    let repeated = meta.error == code;
                    meta.error = code.to_owned();
                    meta.error_text = result.error.message.clone();
                    meta.cors = result.maybe_cors;
                    me.state.store.borrow_mut().save_feed(&id, None, &meta);
                    let manual = {
                        let mut inner = me.state.inner.borrow_mut();
                        if let Some(run) = &mut inner.run {
                            run.report.failed.push(id.clone());
                            if !run.report.error.is_error() {
                                run.report.error = result.error.clone();
                            }
                            run.manual
                        } else {
                            false
                        }
                    };
                    let redacted = redact(&result.error.message);
                    if !repeated || manual {
                        me.log(LogEntry {
                            kind: LogKind::Error,
                            calendar: id.clone(),
                            name: name.clone(),
                            code: if result.maybe_cors { "cors" } else { code }.to_owned(),
                            text: redacted.clone(),
                            ..LogEntry::default()
                        });
                    }
                    me.emit_diagnostic(
                        Level::Info,
                        &format!("Calendar subscription {name} failed: {code} {redacted}"),
                    );
                    me.emit_calendar_changed(&id);
                    me.next();
                    return;
                }
                meta.error.clear();
                meta.error_text.clear();
                meta.cors = false;
                meta.fetched_at = meta.attempted_at;
                {
                    let mut inner = me.state.inner.borrow_mut();
                    if let Some(run) = &mut inner.run {
                        run.report.refreshed += 1;
                    }
                }
                if result.not_modified {
                    meta.etag = result.etag;
                    meta.last_modified = result.last_modified;
                    me.state.store.borrow_mut().save_feed(&id, None, &meta);
                    me.emit_calendar_changed(&id);
                    me.next();
                    return;
                }
                let data = parse_calendar_data(&result.data, &ParseLimits::default());
                meta.etag = result.etag;
                meta.last_modified = result.last_modified;
                meta.bytes = result.data.len() as i64;
                meta.events = data.events.len() as i32;
                me.state
                    .store
                    .borrow_mut()
                    .save_feed(&id, Some(&result.data), &meta);
                // A subscription without a name or colour of its own takes the feed's.
                if let Some(sub) = &sub {
                    let mut updated = sub.clone();
                    if updated.name.is_empty() {
                        updated.name = if data.name.is_empty() {
                            Url::new(&updated.url).host()
                        } else {
                            data.name.clone()
                        };
                    }
                    if updated.color.is_empty() && !data.color.is_empty() {
                        updated.color = data.color.clone();
                    }
                    if updated != *sub {
                        for s in &mut settings.subscriptions {
                            if s.id == id {
                                *s = updated.clone();
                            }
                        }
                        me.state.store.borrow_mut().save_settings(&settings);
                    }
                }
                {
                    let mut inner = me.state.inner.borrow_mut();
                    if let Some(run) = &mut inner.run {
                        run.report.changed_calendars.push(id.clone());
                    }
                }
                me.log(LogEntry {
                    kind: LogKind::Refreshed,
                    calendar: id.clone(),
                    name: if name.is_empty() {
                        data.name.clone()
                    } else {
                        name
                    },
                    downloaded: meta.events,
                    text: if data.truncated {
                        "truncated".to_owned()
                    } else {
                        String::new()
                    },
                    ..LogEntry::default()
                });
                me.emit_calendar_changed(&id);
                me.next();
            },
        );
    }

    // ---- CalDAV calendars ---------------------------------------------------------------------

    fn sync_calendar(&self, entry: CalendarEntry) {
        let settings = self.state.store.borrow().settings();
        let account = settings.account(&entry.account).cloned();
        let client_res = match &account {
            Some(acc) => self.client(acc),
            None => Err(String::new()),
        };
        let (account, client) = match (account, client_res) {
            (Some(acc), Ok(c)) => (acc, c),
            (_, Err(problem)) => {
                {
                    let mut inner = self.state.inner.borrow_mut();
                    if let Some(run) = &mut inner.run {
                        run.report.failed.push(entry.id.clone());
                    }
                }
                let mut state = self.state.store.borrow().state(&entry.id);
                if state.error != problem {
                    state.error = if problem.is_empty() {
                        "not-ready".to_owned()
                    } else {
                        problem
                    };
                    state.error_text = "No password for this account".to_owned();
                    self.state.store.borrow_mut().save_state(&entry.id, &state);
                    self.log(LogEntry {
                        kind: LogKind::Error,
                        calendar: entry.id.clone(),
                        name: entry.name.clone(),
                        code: state.error,
                        ..LogEntry::default()
                    });
                }
                self.post_next();
                return;
            }
            (None, Ok(_)) => unreachable!(),
        };
        let state = self.state.store.borrow().state(&entry.id);
        let job = Rc::new(RefCell::new(Job {
            entry,
            account,
            client,
            state,
            outbox_index: 0,
            keep: Vec::new(),
            tasks: None,
            ops: Vec::new(),
            op_index: 0,
            uploaded: 0,
            deleted_remote: 0,
            events: 0,
            events_changed: false,
            conflicts: Vec::new(),
            held: Vec::new(),
            error: WebDavError::default(),
        }));
        send_outbox(self.clone(), job);
    }

    // ---- inbox --------------------------------------------------------------------------------

    fn apply_inbox(&self) -> usize {
        let (folder, files) = {
            let store = self.state.store.borrow();
            (store.folder().to_owned(), Rc::clone(store.files()))
        };
        let pending = pending_intents(files.as_ref(), &folder, MAX_INBOX_INTENTS);
        if pending.is_empty() {
            return 0;
        }
        let settings = self.state.store.borrow().settings();
        let zone = self.state.inner.borrow().zone.clone();
        let tz = zone.clone().unwrap_or_else(TimeZone::system);
        let context = TodoContext::new(self.now().to_zoned_datetime(tz), zone);
        let inbox = inbox_folder(&folder);
        let mut queued = 0;
        for p in pending {
            let outcome = match &p.intent {
                Some(intent) => self.apply_intent(&settings, intent, &context),
                None => {
                    self.log_refused(
                        "",
                        "",
                        &format!("The file is no change of an event: {}", p.file),
                    );
                    IntentOutcome::Refused
                }
            };
            if outcome == IntentOutcome::Kept {
                continue; // not saved: taken again later
            }
            if outcome == IntentOutcome::Queued {
                queued += 1;
            }
            files.remove(&format!("{inbox}/{}", p.file));
        }
        queued
    }

    fn apply_intent(
        &self,
        settings: &CalendarSettings,
        intent: &EventIntent,
        context: &TodoContext,
    ) -> IntentOutcome {
        let entry = settings.calendar(&intent.calendar_id);
        let (planned, why) = match entry {
            Some(entry) => {
                let state = self.state.store.borrow().state(&entry.id);
                match planned_change(entry, &state, intent, context) {
                    Ok(p) => (Some(p.change), EventProblem::None),
                    Err(why) => (None, why),
                }
            }
            None => (None, writable_problem(settings, &intent.calendar_id)),
        };
        if let Some(change) = planned
            && let Some(entry) = entry
        {
            return if self.queue_event(&entry.id, change) {
                IntentOutcome::Queued
            } else {
                IntentOutcome::Kept
            };
        }
        // Nothing left to delete is done; anything else is told in the log.
        let gone = matches!(why, EventProblem::NotFound | EventProblem::NoOccurrence);
        if intent.kind != IntentKind::Delete || !gone {
            self.log_refused(
                &intent.calendar_id,
                entry.map_or("", |e| e.name.as_str()),
                &format!("{} ({})", problem_text(why), intent.uid),
            );
        }
        IntentOutcome::Refused
    }

    fn log_refused(&self, calendar_id: &str, name: &str, text: &str) {
        self.log(LogEntry {
            kind: LogKind::Error,
            calendar: calendar_id.to_owned(),
            name: name.to_owned(),
            code: "cli-change".to_owned(),
            text: text.to_owned(),
            ..LogEntry::default()
        });
    }

    // ---- listener notifications ---------------------------------------------------------------

    fn emit_calendar_changed(&self, id: &str) {
        let listeners = self.state.listeners.borrow();
        for f in &listeners.calendar_changed {
            f(id);
        }
    }

    fn emit_log_changed(&self) {
        let listeners = self.state.listeners.borrow();
        for f in &listeners.log_changed {
            f();
        }
    }

    fn emit_running_changed(&self) {
        let listeners = self.state.listeners.borrow();
        for f in &listeners.running_changed {
            f();
        }
    }

    fn emit_local_change(&self) {
        let listeners = self.state.listeners.borrow();
        for f in &listeners.local_change {
            f();
        }
    }

    fn emit_diagnostic(&self, level: Level, text: &str) {
        let listeners = self.state.listeners.borrow();
        for f in &listeners.diagnostics {
            f(level, text);
        }
    }
}

impl SyncRunner for CalendarSync {
    fn start_sync(&self, options: SyncRunOptions, done: SyncDoneCallback) {
        let manual = matches!(
            options.trigger,
            SyncTrigger::Manual | SyncTrigger::Confirmation
        );
        let me = self.clone();
        self.run(
            manual,
            options.confirm_deletions || options.allow_empty_side,
            move |report| {
                let zone = me.zone_or_system();
                done(&report.to_sync_report(&zone));
            },
        );
    }

    fn cancel_sync(&self) {
        self.cancel();
    }
}

// ---- CalDAV job pipeline ------------------------------------------------------------------------

struct Job {
    entry: CalendarEntry,
    account: Account,
    client: Rc<CalDavClient>,
    state: CalendarState,
    outbox_index: usize,
    /// Outbox entries not sent (failed: retried next run).
    keep: Vec<EventChange>,
    tasks: Option<TaskReconciler>,
    ops: Vec<RemoteOp>,
    op_index: usize,
    uploaded: i32,
    deleted_remote: i32,
    events: i32,
    events_changed: bool,
    conflicts: Vec<String>,
    /// Summaries of the resources an empty listing would have removed, held back for a
    /// confirmation (`fetch_changes`'s `empty_guard`), sorted.
    held: Vec<String>,
    error: WebDavError,
}

/// 1. The events changed here.
fn send_outbox(me: CalendarSync, job: Rc<RefCell<Job>>) {
    let (change, client, url, policy) = loop {
        let (has_run, cancel) = {
            let inner = me.state.inner.borrow();
            (inner.run.is_some(), inner.cancel)
        };
        if !has_run {
            return;
        }
        let mut j = job.borrow_mut();
        if j.outbox_index >= j.state.outbox.len() || cancel {
            let mut outbox = std::mem::take(&mut j.keep);
            outbox.extend_from_slice(&j.state.outbox[j.outbox_index..]);
            j.state.outbox = outbox;
            drop(j);
            fetch_changes(me, job);
            return;
        }
        let change = j.state.outbox[j.outbox_index].clone();
        j.outbox_index += 1;
        if j.entry.read_only {
            j.events_changed = true; // dropped: the server's version shows again
            continue;
        }
        let client = Rc::clone(&j.client);
        let url = Url::new(&j.entry.url);
        let policy = j.account.conflicts;
        break (change, client, url, policy);
    };

    if change.kind == EventChangeKind::Delete {
        let job2 = Rc::clone(&job);
        let path = change.path.clone();
        let if_match = change.if_match.clone();
        client.remove(&path, &if_match, move |e| {
            {
                let mut j = job2.borrow_mut();
                if !e.is_error() {
                    j.deleted_remote += 1;
                } else if e.is(WebDavErrorCode::Precondition) {
                    // Changed on the server meanwhile: the change wins over the deletion.
                    j.conflicts.push(summary_of(&change.data));
                } else {
                    j.keep.push(change);
                }
            }
            send_outbox(me, job2);
        });
        return;
    }

    let path = change.path.clone();
    let data = change.data.clone();
    let if_match = if change.kind == EventChangeKind::Create {
        String::new()
    } else {
        change.if_match.clone()
    };
    let job2 = Rc::clone(&job);
    client.put(&path, &data, &if_match, move |r| {
        if !r.error.is_error() {
            {
                let mut j = job2.borrow_mut();
                j.state.resources.insert(
                    r.path,
                    Resource {
                        etag: r.etag,
                        uid: change.uid,
                        kind: "VEVENT".to_owned(),
                        data: change.data,
                    },
                );
                j.uploaded += 1;
            }
            send_outbox(me, job2);
            return;
        }
        if !r.error.is(WebDavErrorCode::Precondition) {
            job2.borrow_mut().keep.push(change);
            send_outbox(me, job2);
            return;
        }
        // Changed on the server since: the account's policy decides.
        let client2 = Rc::clone(&job2.borrow().client);
        let job3 = Rc::clone(&job2);
        let fetch_path = change.path.clone();
        client2.fetch(&url, std::slice::from_ref(&fetch_path), move |got, _| {
            if me.state.inner.borrow().run.is_none() {
                return;
            }
            let title = summary_of(&change.data);
            let (cal_id, cal_name) = {
                let mut j = job3.borrow_mut();
                j.conflicts.push(title.clone());
                (j.entry.id.clone(), j.entry.name.clone())
            };
            me.log(LogEntry {
                kind: LogKind::Conflict,
                calendar: cal_id,
                name: cal_name,
                code: if policy == ConflictPolicy::KeepBoth {
                    "both"
                } else {
                    "newer"
                }
                .to_owned(),
                text: title,
                ..LogEntry::default()
            });
            if got.is_empty() {
                // Deleted on the server meanwhile: written again as new.
                let mut again = change;
                again.kind = EventChangeKind::Create;
                again.if_match.clear();
                job3.borrow_mut().keep.push(again);
                send_outbox(me, job3);
                return;
            }
            let server = &got[0];
            let server_time = last_modified_of(&server.data);
            {
                let mut j = job3.borrow_mut();
                if policy == ConflictPolicy::KeepBoth {
                    j.state.resources.insert(
                        server.path.clone(),
                        Resource {
                            etag: server.etag.clone(),
                            uid: change.uid.clone(),
                            kind: "VEVENT".to_owned(),
                            data: server.data.clone(),
                        },
                    );
                    let id_suffix = CalendarStore::new_id('e');
                    let uid = format!("{}-{}", change.uid, &id_suffix[2..]);
                    let copy = EventChange {
                        kind: EventChangeKind::Create,
                        uid: uid.clone(),
                        path: new_event_path(&j.entry, &uid),
                        data: with_uid(&change.data, &uid),
                        if_match: String::new(),
                        at: change.at,
                    };
                    j.state.resources.insert(
                        copy.path.clone(),
                        Resource {
                            etag: String::new(),
                            uid,
                            kind: "VEVENT".to_owned(),
                            data: copy.data.clone(),
                        },
                    );
                    j.keep.push(copy);
                } else if let Some(st) = server_time
                    && change.at.is_some_and(|ca| st > ca)
                {
                    j.state.resources.insert(
                        server.path.clone(),
                        Resource {
                            etag: server.etag.clone(),
                            uid: change.uid,
                            kind: "VEVENT".to_owned(),
                            data: server.data.clone(),
                        },
                    );
                } else {
                    let mut again = change;
                    again.if_match = server.etag.clone();
                    j.keep.push(again);
                }
                j.events_changed = true;
            }
            send_outbox(me, job3);
        });
    });
}

/// 2. The server's changes.
fn fetch_changes(me: CalendarSync, job: Rc<RefCell<Job>>) {
    let (client, url, sync_token) = {
        let j = job.borrow();
        (
            Rc::clone(&j.client),
            Url::new(&j.entry.url),
            j.state.sync_token.clone(),
        )
    };
    let job2 = Rc::clone(&job);
    let url2 = url.clone();
    client.changes(&url, &sync_token, move |cs| {
        if me.state.inner.borrow().run.is_none() {
            return;
        }
        if cs.error.is_error() {
            job2.borrow_mut().error = cs.error;
            finish_job(me, job2);
            return;
        }
        let confirm = me
            .state
            .inner
            .borrow()
            .run
            .as_ref()
            .is_some_and(|r| r.confirm);
        let mut to_fetch = Vec::new();
        let mut removed = cs.removed.clone();
        let mut listed = HashSet::new();
        let empty_guard = {
            let j = job2.borrow();
            for r in &cs.changed {
                listed.insert(r.path.clone());
                let known = j.state.resources.get(&r.path);
                if known.is_none_or(|k| k.etag != r.etag) || r.etag.is_empty() {
                    to_fetch.push(r.path.clone());
                }
            }
            if cs.complete {
                for path in j.state.resources.keys() {
                    if !listed.contains(path) {
                        removed.push(path.clone());
                    }
                }
                // A calendar that is suddenly empty: a wrong address, a broken server — nothing is
                // deleted here until the user confirms.
                //
                // Deliberately narrower than the task lines' guard (`tasksync`: more than
                // `5.max(tracked / 2)` deletions wait): `resources` is only this device's copy of
                // the server's members, which the next good listing restores, so a listing that
                // keeps 1 of 500 events is believed. What the user wrote — the task lines of the
                // notes — is still guarded there, VTODOs dropped here included
                // (`tests/incremental_sync.rs`).
                listed.is_empty() && j.state.resources.len() > 5 && !confirm
            } else {
                false
            }
        };
        if empty_guard {
            // Held like the task lines' guard: reported as `needs_confirmation` with what would
            // go, not as an error. The copy and the sync token stay as they are, so the next run
            // lists the calendar again; a confirmed run believes the empty listing.
            {
                let mut j = job2.borrow_mut();
                let mut held: Vec<String> = j
                    .state
                    .resources
                    .iter()
                    .map(|(path, r)| {
                        let summary = summary_of(&r.data);
                        if summary.is_empty() {
                            from_percent_encoding(
                                path.rsplit('/').find(|p| !p.is_empty()).unwrap_or(path),
                            )
                        } else {
                            summary
                        }
                    })
                    .collect();
                held.sort_by(|a, b| compare_ignoring_case(a, b).then_with(|| a.cmp(b)));
                j.held = held;
            }
            finish_job(me, job2);
            return;
        }
        let client2 = Rc::clone(&job2.borrow().client);
        let job3 = Rc::clone(&job2);
        let next_token = cs.sync_token;
        let asked = to_fetch.clone();
        client2.fetch(&url2, &asked, move |got, e| {
            if me.state.inner.borrow().run.is_none() {
                return;
            }
            {
                let mut j = job3.borrow_mut();
                // Changed, then gone before it could be fetched (404, 410): removed as well.
                let gone: Vec<&String> = if e.is_error() {
                    Vec::new()
                } else {
                    to_fetch
                        .iter()
                        .filter(|p| !got.iter().any(|r| &r.path == *p))
                        .collect()
                };
                for path in removed.iter().chain(gone) {
                    if let Some(res) = j.state.resources.remove(path)
                        && res.kind == "VEVENT"
                    {
                        j.events_changed = true;
                        j.events += 1;
                    }
                }
                for r in got {
                    let (kind, uid) = kind_of(&r.data);
                    if kind == "VEVENT" {
                        j.events_changed = true;
                        j.events += 1;
                    }
                    j.state.resources.insert(
                        r.path,
                        Resource {
                            etag: r.etag,
                            uid,
                            kind,
                            data: r.data,
                        },
                    );
                }
                if e.is_error() {
                    // What arrived is kept, the token is not: the rest comes next time.
                    j.error = e;
                } else {
                    j.state.sync_token = next_token;
                }
            }
            reconcile(me, job3);
        });
    });
}

/// 3. The tasks reconciled with the notes.
fn reconcile(me: CalendarSync, job: Rc<RefCell<Job>>) {
    let (sync_tasks, entry, policy) = {
        let j = job.borrow();
        (j.entry.sync_tasks, j.entry.clone(), j.account.conflicts)
    };
    let (vault, index, zone, confirm_deletions) = {
        let inner = me.state.inner.borrow();
        (
            inner.vault.as_ref().and_then(Weak::upgrade),
            inner.index.as_ref().and_then(Weak::upgrade),
            inner.zone.clone(),
            inner.run.as_ref().is_some_and(|r| r.confirm),
        )
    };
    if !sync_tasks || vault.is_none() {
        finish_job(me, job);
        return;
    }
    let mut claimed_ids = HashSet::new();
    {
        let store = me.state.store.borrow();
        for other in &store.settings().calendars {
            if other.id == entry.id {
                continue;
            }
            for t in store.state(&other.id).tasks.values() {
                claimed_ids.insert(t.block_id.clone());
            }
        }
    }
    let input = TaskSyncInput {
        entry,
        policy,
        vault,
        index,
        zone,
        now: me.now(),
        confirm_deletions,
        claimed_ids,
    };
    let mut reconciler = TaskReconciler::new(input);
    {
        let mut j = job.borrow_mut();
        reconciler.run(&mut j.state);
        j.ops = reconciler.remote_ops();
        j.tasks = Some(reconciler);
    }
    send_ops(me, job);
}

/// 4. The tasks' writes to the server, one by one.
fn send_ops(me: CalendarSync, job: Rc<RefCell<Job>>) {
    let (has_run, cancel) = {
        let inner = me.state.inner.borrow();
        (inner.run.is_some(), inner.cancel)
    };
    if !has_run {
        return;
    }
    let (op, client) = {
        let mut j = job.borrow_mut();
        if j.op_index >= j.ops.len() || cancel {
            drop(j);
            finish_job(me, job);
            return;
        }
        let op = j.ops[j.op_index].clone();
        j.op_index += 1;
        (op, Rc::clone(&j.client))
    };
    if op.kind == RemoteOpKind::Delete {
        let job2 = Rc::clone(&job);
        let path = op.path.clone();
        let if_match = op.if_match.clone();
        client.remove(&path, &if_match, move |e| {
            {
                let mut j = job2.borrow_mut();
                let Job {
                    state,
                    tasks,
                    deleted_remote,
                    ..
                } = &mut *j;
                if let Some(tasks) = tasks {
                    tasks.remote_done(state, &op, "", "", !e.is_error(), e.status);
                }
                if !e.is_error() {
                    *deleted_remote += 1;
                }
            }
            send_ops(me, job2);
        });
        return;
    }
    let path = op.path.clone();
    let data = op.data.clone();
    let if_match = if op.kind == RemoteOpKind::Create {
        String::new()
    } else {
        op.if_match.clone()
    };
    let job2 = Rc::clone(&job);
    client.put(&path, &data, &if_match, move |r| {
        {
            let mut j = job2.borrow_mut();
            let Job {
                state,
                tasks,
                uploaded,
                error,
                ..
            } = &mut *j;
            if let Some(tasks) = tasks {
                tasks.remote_done(
                    state,
                    &op,
                    &r.etag,
                    &r.path,
                    !r.error.is_error(),
                    r.error.status,
                );
            }
            if !r.error.is_error() {
                *uploaded += 1;
            } else if fatal(&r.error) && !error.is_error() {
                *error = r.error;
            }
        }
        send_ops(me, job2);
    });
}

/// 5. Save the calendar's state, log everything and continue the run.
fn finish_job(me: CalendarSync, job: Rc<RefCell<Job>>) {
    if me.state.inner.borrow().run.is_none() {
        return;
    }
    let synced_at = me.now();
    let mut logs: Vec<LogEntry> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let (cal_id, events_changed, saved_state) = {
        let mut j = job.borrow_mut();
        let mut inner = me.state.inner.borrow_mut();
        let Some(run) = &mut inner.run else {
            return;
        };
        let report = &mut run.report;
        j.state.synced_at = Some(synced_at);
        if j.error.is_error() {
            j.state.error = web_dav_error_code_name(j.error.code).to_owned();
            j.state.error_text = redact(&j.error.message);
            report.failed.push(j.entry.id.clone());
            if !report.error.is_error() {
                report.error = j.error.clone();
            }
            logs.push(LogEntry {
                kind: LogKind::Error,
                calendar: j.entry.id.clone(),
                name: j.entry.name.clone(),
                code: j.state.error.clone(),
                text: j.state.error_text.clone(),
                ..LogEntry::default()
            });
        } else {
            j.state.error.clear();
            j.state.error_text.clear();
        }
        if !j.held.is_empty() {
            report.needs_confirmation = true;
            report.pending_deletions.extend(j.held.iter().cloned());
            logs.push(LogEntry {
                kind: LogKind::Deleted,
                calendar: j.entry.id.clone(),
                name: j.entry.name.clone(),
                code: "held".to_owned(),
                text: j.held.join(", "),
                deleted: j.held.len() as i32,
                ..LogEntry::default()
            });
        }
        let mut downloaded = j.events;
        let mut deleted_local = 0;
        if let Some(tasks) = &j.tasks {
            let t = tasks.report();
            downloaded += t.downloaded;
            deleted_local = t.deleted_local;
            report.merged += t.merged;
            report.changed_notes.extend(t.changed_notes.iter().cloned());
            if t.needs_confirmation {
                report.needs_confirmation = true;
                report
                    .pending_deletions
                    .extend(t.pending_deletions.iter().cloned());
                logs.push(LogEntry {
                    kind: LogKind::Deleted,
                    calendar: j.entry.id.clone(),
                    name: j.entry.name.clone(),
                    code: "held".to_owned(),
                    text: t.pending_deletions.join(", "),
                    deleted: t.pending_deletions.len() as i32,
                    ..LogEntry::default()
                });
            }
            for c in &t.conflicts {
                logs.push(LogEntry {
                    kind: LogKind::Conflict,
                    calendar: j.entry.id.clone(),
                    name: j.entry.name.clone(),
                    code: if j.account.conflicts == ConflictPolicy::KeepBoth {
                        "both"
                    } else {
                        "newer"
                    }
                    .to_owned(),
                    text: c.clone(),
                    ..LogEntry::default()
                });
                report.conflicts.push(c.clone());
            }
            for r in &t.restored {
                logs.push(LogEntry {
                    kind: LogKind::Conflict,
                    calendar: j.entry.id.clone(),
                    name: j.entry.name.clone(),
                    code: "restored".to_owned(),
                    text: r.clone(),
                    ..LogEntry::default()
                });
            }
            for err in &t.errors {
                warnings.push(format!("Calendar {}: {err}", j.entry.name));
            }
        }
        report.conflicts.extend(j.conflicts.iter().cloned());
        report.downloaded += downloaded;
        report.uploaded += j.uploaded;
        report.deleted_local += deleted_local;
        report.deleted_remote += j.deleted_remote;
        if j.events_changed {
            report.changed_calendars.push(j.entry.id.clone());
        }
        if downloaded != 0 || j.uploaded != 0 || deleted_local != 0 || j.deleted_remote != 0 {
            logs.push(LogEntry {
                kind: LogKind::Synced,
                calendar: j.entry.id.clone(),
                name: j.entry.name.clone(),
                downloaded,
                uploaded: j.uploaded,
                deleted: deleted_local + j.deleted_remote,
                ..LogEntry::default()
            });
        }
        (j.entry.id.clone(), j.events_changed, j.state.clone())
    };
    me.state
        .store
        .borrow_mut()
        .save_state(&cal_id, &saved_state);
    for w in warnings {
        me.emit_diagnostic(Level::Warning, &w);
    }
    for entry in logs {
        me.log(entry);
    }
    if events_changed {
        me.emit_calendar_changed(&cal_id);
    }
    me.next();
}
